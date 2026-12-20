# Make a WiX fragment for a per-user, offline managed runtime. The engine
# shares the desktop's provider adapters. No Electron, profiles or room data.
[CmdletBinding()]
param(
 [Parameter(Mandatory)][string]$Release,
 [Parameter(Mandatory)][string]$Output,
 [string]$Resources = "$env:LOCALAPPDATA\Programs\zerocollab-desktop\resources"
)
$ErrorActionPreference='Stop'
$OutputEncoding=[Text.UTF8Encoding]::new($false)
$root=(Get-Item -LiteralPath (Join-Path $PSScriptRoot '..\..')).FullName
$manifest=[Collections.Generic.SortedDictionary[string,object]]::new([StringComparer]::OrdinalIgnoreCase)
function Register-RoomFile([string]$src,[string]$dest){
 $src=[IO.Path]::GetFullPath($src)
 if(!$dest -or $dest -match '(\.\.|[:*?])' -or [IO.Path]::IsPathRooted($dest)){throw 'Bad destination'}
 $info=Get-Item -LiteralPath $src -ErrorAction Stop
 if($info.PSIsContainer -or $info.Attributes -band [IO.FileAttributes]::ReparsePoint){throw "Invalid resource $src"}
 $manifest.Add($dest.Replace('/','\'),$src)
}
function Register-RoomTree([string]$folder,[string]$where,[string]$pattern){
 $folder=(Get-Item -LiteralPath $folder).FullName
 if((Get-Item -LiteralPath $folder).Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Invalid runtime source'}
 $paths=@(lw files --hidden --no-ignore --glob $pattern $folder)
 if ($LASTEXITCODE -or $paths.Count -lt 1){throw "Empty runtime folder $where"}
 foreach($item in $paths){
  $src=[IO.Path]::GetFullPath($item)
  $relative=[IO.Path]::GetRelativePath($folder,$src)
  if($relative -match '(^|\\)(__pycache__|\.git|node_modules|\.env)(\\|$)|\.pyc$'){continue}
  Register-RoomFile $src "$where\$relative"
 }
}
Register-RoomTree "$Resources\python" 'python' '*'
foreach($name in 'lw.exe','zc_linework.dll','LICENSE'){Register-RoomFile "$Resources\backend\linework\$name" "backend\linework\$name"}
Register-RoomFile "$Release\zc-room-mcp.exe" "backend\native\zc-room-mcp.exe"
Register-RoomTree "$root\src\zerocollab" 'backend\src\zerocollab' '*.py'
Register-RoomTree "$root\apps\desktop\renderer\static" 'backend\apps\desktop\renderer\static' '*'
foreach($name in 'agent-skills','agent-profiles'){Register-RoomTree "$root\$name" "backend\$name" '*'}
foreach($name in 'VERSION','COLLABORATION.md','run.py','supervisor.py'){Register-RoomFile "$root\$name" "backend\$name"}
foreach($name in 'desktop_host.py','backend_host.py','desktop_room_writer.py','desktop_supervisor.py','desktop_profile.py','desktop_release_pack.py'){Register-RoomFile "$root\apps\desktop\host\$name" $name}
foreach($key in 'python\python.exe','python\python313._pth','backend\apps\desktop\renderer\static\modern\workspace.js','backend\src\zerocollab\runtime\room_runtime.py'){
 if(!$manifest.ContainsKey($key)){throw "Missing $key"}
}
function ConvertTo-WixId([string]$text){
 'R'+[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($text.ToLowerInvariant()))).Substring(0,28)
}
function Protect-WixName([string]$text){[Security.SecurityElement]::Escape($text).Replace('$','$$')}
$files=@{}
$folders=@{}
foreach($rel in $manifest.Keys){
 $sub=[IO.Path]::GetDirectoryName($rel)
 if(!$files.ContainsKey($sub)){$files[$sub]=[Collections.Generic.List[string]]::new()}
 $files[$sub].Add($rel)
 while($sub){
  $up=[IO.Path]::GetDirectoryName($sub)
  if(!$folders.ContainsKey($up)){$folders[$up]=[Collections.Generic.SortedSet[string]]::new()}
  $null=$folders[$up].Add($sub)
  $sub=$up
 }
}
$refs=[Collections.Generic.List[string]]::new()
function Write-WixFolder([string]$base){
 $name=if($base){[IO.Path]::GetFileName($base)}else{'room'}
 $id=ConvertTo-WixId "dir/$base"
 $key=ConvertTo-WixId "key/$base"
 '<Directory Id="'+$id+'" Name="'+(Protect-WixName $name)+'">'
 $uuid=([guid]::new([byte[]]([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes('ZeroCollab-Managed-v1/'+$base.ToLowerInvariant()))[0..15]))).ToString('D')
 '<Component Id="'+$key+'" Guid="'+$uuid+'">'
 '<RegistryValue Root="HKCU" Key="Software\ZeroCollab\Native\Runtime" Name="'+$key+'" Type="integer" Value="1" KeyPath="yes"/>'
 '<RemoveFolder Id="'+$id+'off" On="uninstall"/>'
 $refs.Add('<ComponentRef Id="'+$key+'"/>')
 foreach($f in $files[$base]){
  '<File Id="'+(ConvertTo-WixId "file/$f")+'" Name="'+(Protect-WixName ([IO.Path]::GetFileName($f)))+'" Source="'+(Protect-WixName $manifest[$f])+'"/>'
 }
 '</Component>'
 foreach($child in $folders[$base]){Write-WixFolder $child}
 '</Directory>'
}
if((Test-Path -LiteralPath $Output) -or (Test-Path -LiteralPath ($Output+'.new-aa'))){throw 'Choose a new build path'}
& {
 '<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs"><Fragment><DirectoryRef Id="INSTALLFOLDER">'
 Write-WixFolder ''
 '</DirectoryRef><ComponentGroup Id="RoomFiles">'
 $refs
 '</ComponentGroup></Fragment></Wix>'
} | lw split -l 50000 -j 1 - ($Output+'.new-')
if($LASTEXITCODE){throw 'Generating room manifest failed'}
Move-Item -LiteralPath ($Output+'.new-aa') -Destination $Output -ErrorAction Stop
"Managed room payload includes $($manifest.Count) files in $($refs.Count) components."
