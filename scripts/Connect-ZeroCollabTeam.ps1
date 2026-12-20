# Run on the signed-in PC with a PowerShell Direct session to your own VM.
# The VM owns the run. The trusted guest can direct agents with full tools on this PC.
# Example: .\Connect-ZeroCollabTeam.ps1 -Session $guest
[CmdletBinding()]
param(
    [Parameter(Mandatory)][System.Management.Automation.Runspaces.PSSession] $Session,
    [ValidatePattern('^[0-9a-f]{32}$')][string] $PairCode,
    [switch] $Room,
    [string] $Workspace = $(if ($env:ZEROCOLLAB_WORKSPACE) { $env:ZEROCOLLAB_WORKSPACE } else { (Get-Location).ProviderPath })
)
$ErrorActionPreference='Stop'
if (-not $Session.VMId -or $Session.State -ne 'Opened') {throw 'An open PowerShell Direct session to a trusted VM is required.'}
if (-not $PairCode) { $PairCode=Read-Host -Prompt 'One-time code from Pair worker in the VM' }
if ($PairCode -cnotmatch '^[0-9a-f]{32}$'){throw 'Invalid pairing code'}
$program=Join-Path $PSScriptRoot 'zc-provider.exe'
if (!(Test-Path -LiteralPath $program -PathType Leaf)) {throw 'Run the script next to the installed ZeroCollab worker.'}
$registered=$false
$started=$false
$process=New-Object System.Diagnostics.Process
try {
    Invoke-Command -Session $Session -ArgumentList $PairCode -ScriptBlock {
        param($code)
        $ErrorActionPreference='Stop'
        if ($global:ZeroCollabWorkerLink) {throw 'A worker is already attached to this session'}
        $stream=[IO.Pipes.NamedPipeClientStream]::new('.',('ZeroCollab-'+$code.Substring(0,8)),[IO.Pipes.PipeDirection]::InOut,[IO.Pipes.PipeOptions]::Asynchronous,[Security.Principal.TokenImpersonationLevel]::Identification)
        try {
            $stream.Connect(5000)
            $reader=[IO.StreamReader]::new($stream,[Text.Encoding]::ASCII,$false,8192,$true)
            $writer=[IO.StreamWriter]::new($stream,[Text.Encoding]::ASCII,8192,$true)
            $writer.AutoFlush=$true
            $writer.WriteLine($code)
            $global:ZeroCollabWorkerLink=@{Stream=$stream; Reader=$reader; Writer=$writer; Pending=$reader.ReadLineAsync()}
        } catch { $stream.Dispose(); throw }
    }
    $registered=$true
    Remove-Variable -Name PairCode -Scope Local
    $process.StartInfo.FileName=$program
    $process.StartInfo.Arguments=if($Room){'--room-stdio'}else{'--stdio'}
    $workspacePath = Get-Item -LiteralPath $Workspace -ErrorAction Stop
    if (!$workspacePath.PSIsContainer -or $workspacePath.PSProvider.Name -ne 'FileSystem') {throw 'Choose a workspace folder'}
    $process.StartInfo.WorkingDirectory=$workspacePath.FullName
    $process.StartInfo.EnvironmentVariables['ZEROCOLLAB_WORKSPACE']=$workspacePath.FullName
    $process.StartInfo.UseShellExecute=$false
    $process.StartInfo.CreateNoWindow=$true
    $process.StartInfo.RedirectStandardInput=$true
    $process.StartInfo.RedirectStandardOutput=$true
    $started=$process.Start()
    if (!$started) {throw 'Cannot launch worker'}
    $process.StandardInput.AutoFlush=$true
    for ($i=1; ; $i++) {
        $line=Invoke-Command -Session $Session -ScriptBlock {
            $conn=$global:ZeroCollabWorkerLink
            $data=$conn.Pending.GetAwaiter().GetResult()
            if ($null -ne $data) { $conn.Pending=$conn.Reader.ReadLineAsync(); $data }
        }
        if ($line -ceq 'COMMITTED') {
            Invoke-Command -Session $Session -ScriptBlock { $global:ZeroCollabWorkerLink.Writer.WriteLine('ACK') }
            if ($Room) { 'Room finished dispatching. Check the saved work and outstanding requests.' }
            else { 'Workspace committed the submission for human review.' }
            break
        }
        if ($null -eq $line) {throw 'No commit receipt. Check the task in ZeroCollab before retrying.'}
        if ($line -cnotmatch '^[A-Za-z0-9+/]+={0,2}$') {throw 'Malformed frame'}
        $timer=[Diagnostics.Stopwatch]::StartNew()
        $process.StandardInput.WriteLine([string]$line)
        $reply=$process.StandardOutput.ReadLineAsync()
        while (!$reply.Wait(800)) {
            $closed=Invoke-Command -Session $Session -ScriptBlock { $global:ZeroCollabWorkerLink.Pending.IsCompleted }
            if ($closed) {throw 'The application ended the run'}
        }
        $answer=$reply.GetAwaiter().GetResult()
        if (!$answer) {throw 'The provider worker did not complete the frame'}
        Invoke-Command -Session $Session -ArgumentList $answer -ScriptBlock {
            param($frame)
            $global:ZeroCollabWorkerLink.Writer.WriteLine($frame)
        }
        "Delivered frame $i in $($timer.ElapsedMilliseconds) ms"
    }
} finally {
    if ($started -and !$process.HasExited) {
        try { $process.StandardInput.Close() } catch {}
        if (!$process.WaitForExit(5000)) {Write-Warning 'Worker did not exit after disconnect'}
    }
    $process.Dispose()
    if ($registered) {
        Invoke-Command -Session $Session -ScriptBlock {
            $link=$global:ZeroCollabWorkerLink
            try { $link.Stream.Dispose() } finally { Remove-Variable -Name ZeroCollabWorkerLink -Scope Global }
        }
    }
}
