//! Materialize the approved Git object, not the working directory. The MSI
//! and extracted program files are both identified by content.
use super::*;
use std::process::Command;

const PAYLOAD: [&str; 4] = [
    "ZeroCollab.exe",
    "zc-provider.exe",
    "zc-room-mcp.exe",
    "Connect-ZeroCollabTeam.ps1",
];

fn hash(path: &Path) -> Result<String> {
    let bytes = fs::read(path).with_context(|| format!("Read {}", path.display()))?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

pub(super) fn payload(folder: &Path) -> Result<V> {
    let mut hashes = json!({});
    thread::scope(|scope| -> Result<()> {
        let jobs = PAYLOAD.map(|name| scope.spawn(move || hash(&folder.join(name))));
        for (name, job) in PAYLOAD.into_iter().zip(jobs) {
            hashes[name] = json!(
                job.join()
                    .map_err(|_| anyhow::anyhow!("Reading {name} failed"))??
            );
        }
        Ok(())
    })?;
    Ok(hashes)
}

fn registered_folder() -> Result<PathBuf> {
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Missing user profile")?)
            .join("Programs/ZeroCollab"),
    )
}

pub(super) fn installed(root: &Path, retain: bool) -> Result<V> {
    let (identity, source) = windows::installed()?;
    let digest = payload(&registered_folder()?)?;
    let product = text(&identity, "product");
    let stored = root.join(format!("{product}.msi"));
    let path = if stored.is_file() {
        stored.clone()
    } else {
        source
    };
    ensure!(
        windows::inspect(&path).context("Locate the installed ZeroCollab package")? == identity,
        "The source installer no longer matches the installed version"
    );
    let sha = hash(&path)?;
    if retain && path != stored {
        let scratch = tempfile::NamedTempFile::new_in(root)?;
        fs::copy(&path, scratch.path())?;
        ensure!(hash(scratch.path())? == sha, "Source package changed");
        scratch.persist(&stored)?;
    }
    Ok(json!({"identity":identity,"manifest_sha":sha,"payload":digest}))
}

pub(super) fn validated(root: &Path, package: &V) -> Result<PathBuf> {
    let product = text(&package["identity"], "product");
    ensure!(
        !product.is_empty()
            && product
                .chars()
                .all(|c| c.is_ascii_hexdigit() || matches!(c, '{' | '}' | '-')),
        "Missing product code"
    );
    let path = root.join(format!("{product}.msi"));
    ensure!(
        hash(&path)? == package["manifest_sha"] && windows::inspect(&path)? == package["identity"],
        "Release package changed"
    );
    Ok(path)
}

pub(super) fn verify_files(package: &V) -> Result<()> {
    ensure!(
        payload(&registered_folder()?)? == package["payload"],
        "Installed ZeroCollab files differ from the package"
    );
    Ok(())
}

pub(super) fn verify(package: &V) -> Result<()> {
    ensure!(
        windows::installed()?.0 == package["identity"],
        "This version is not installed"
    );
    verify_files(package)
}

fn run(cmd: Command, cwd: &Path, input: Vec<u8>, stop: &AtomicBool) -> Result<V> {
    let program = cmd.get_program().to_string_lossy().into_owned();
    let out = crate::runner::run_in(cmd, input, stop, Duration::MAX, cwd)
        .with_context(|| format!("Run {program}"))?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    ensure!(
        out.status.success(),
        "{program} failed ({})\n{stderr}\n{stdout}",
        out.status
    );
    Ok(json!({"program":program,"stdout":stdout,"stderr":stderr}))
}

pub(super) fn reviewed(db: &Connection, actor: &str, args: &V, donor: bool) -> Result<()> {
    let commit = text(args, "commit");
    let reviews = args["reviews"]
        .as_array()
        .filter(|rs| !rs.is_empty())
        .context("Supply the approved review IDs")?;
    for review in reviews {
        let id = review
            .as_i64()
            .or_else(|| review.as_str()?.parse().ok())
            .context("Expected a review number")?;
        let matched:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM records WHERE id=?1 AND kind='review' AND state='approved' AND ref=?2 AND recipient!=actor AND recipient!='' AND (?3=0 OR actor=?4) AND NOT EXISTS(SELECT 1 FROM panel_turns p WHERE p.task=records.task AND p.visible=0))",params![id,commit,donor,actor],|r|r.get(0))?;
        ensure!(matched, "Review {id} does not approve this change");
    }
    Ok(())
}

fn source(db: &Connection, args: &V) -> Result<PathBuf> {
    let file = Path::new(db.path().context("Missing project file")?);
    let id = file
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix("project-"))
        .context("Unknown project")?;
    let catalog = Connection::open_with_flags(
        file.with_file_name("Room.zcwork"),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let mut query=catalog.prepare("SELECT path FROM projects WHERE id=?1 AND archived=0 UNION ALL SELECT path FROM linked_folders WHERE project=?1")?;
    let requested = text(args, "repository");
    for row in query.query_map([id], |r| r.get::<_, String>(0))? {
        let path = PathBuf::from(row?);
        if !path.is_absolute() || !path.is_dir() {
            continue;
        }
        if requested.is_empty()
            || path == Path::new(requested)
            || path
                .file_name()
                .is_some_and(|p| p.to_string_lossy().eq_ignore_ascii_case(requested))
            || path
                .canonicalize()
                .is_ok_and(|p| Path::new(requested).canonicalize().is_ok_and(|q| q == p))
        {
            return Ok(path);
        }
    }
    bail!("Choose a linked ZeroCollab repository")
}

fn commit_id(value: &str) -> Result<&str> {
    ensure!(
        matches!(value.len(), 40 | 64) && value.bytes().all(|b| b.is_ascii_hexdigit()),
        "Use a full commit ID"
    );
    Ok(value)
}

fn checkout(db: &Connection, args: &V, dir: &Path, stop: &AtomicBool) -> Result<()> {
    let path = source(db, args)?;
    let git = files::Git::open(path.to_str().context("Invalid repository path")?)?;
    let commit = commit_id(text(args, "commit"))?;
    ensure!(
        git.line(&["cat-file", "-t", commit], None)? == "commit",
        "Expected a reviewed commit"
    );
    if args["action"] == "check" {
        let base = commit_id(text(args, "base"))?;
        git.run(&["merge-base", "--is-ancestor", base, commit], None)
            .context("Change is not based on this commit")?;
    }
    let installer = git.line(&["show", &format!("{commit}:installer.wxs")], None)?;
    ensure!(
        installer.contains("Name=\"ZeroCollab\"")
            && installer
                .to_ascii_uppercase()
                .contains(windows::FAMILY.trim_matches(['{', '}'])),
        "This tool releases ZeroCollab only"
    );
    let archive = git.run(&["archive", "--format=tar", commit], None)?;
    let mut tar = Command::new("tar.exe");
    tar.args(["-xf", "-"]);
    run(tar, dir, archive, stop)?;
    Ok(())
}

pub(super) fn build(db: &Connection, root: &Path, args: &V, stop: &AtomicBool) -> Result<V> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    checkout(db, args, dir, stop)?;
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| root.join("build"));
    let check = args["action"] == "check";
    let mut cargo = Command::new("cargo");
    cargo
        .args([
            if check { "test" } else { "build" },
            "--locked",
            "--release",
            "--target-dir",
        ])
        .arg(&target);
    let output = run(cargo, dir, vec![], stop)?;
    if check {
        return Ok(output);
    }
    let msi = dir.join("ZeroCollab.msi");
    let bin = target.join("release");
    let mut wix = Command::new("wix");
    wix.args(["build", "-arch", "x64", "-bindpath"])
        .arg(&bin)
        .args(["-bindpath", ".", "-intermediatefolder"])
        .arg(dir.join("obj"))
        .args(["-pdbtype", "none", "-o"])
        .arg(&msi)
        .arg("installer.wxs");
    run(wix, dir, vec![], stop)?;
    let identity = windows::inspect(&msi)?;
    let mut hashes = json!({});
    for name in PAYLOAD {
        let file = if name.ends_with(".ps1") {
            dir.join("scripts").join(name)
        } else {
            bin.join(name)
        };
        hashes[name] = json!(hash(&file)?);
    }
    let product = text(&identity, "product");
    let out = root.join(format!("{product}.msi"));
    let sha = hash(&msi)?;
    let staged = tempfile::NamedTempFile::new_in(root)?;
    fs::copy(&msi, staged.path())?;
    ensure!(hash(staged.path())? == sha, "Package changed while staging");
    staged.persist_noclobber(&out)?;
    Ok(json!({"identity":identity,"manifest_sha":sha,"payload":hashes}))
}

fn extracted(dir: &Path) -> Result<Option<PathBuf>> {
    if dir.join(PAYLOAD[0]).is_file() {
        return Ok(Some(dir.into()));
    }
    for e in fs::read_dir(dir)? {
        let e = e?;
        if e.file_type()?.is_dir()
            && let Some(folder) = extracted(&e.path())?
        {
            return Ok(Some(folder));
        }
    }
    Ok(None)
}

pub(super) fn rehearse(root: &Path, package: &V, stop: &AtomicBool) -> Result<V> {
    let path = validated(root, package)?;
    let isolated = tempfile::tempdir()?;
    let dir = isolated.path();
    use std::os::windows::process::CommandExt;
    let mut msi = Command::new("msiexec.exe");
    // msiexec reads PROPERTY="value"; a quoted whole token is not a property.
    msi.arg("/a")
        .arg(&path)
        .args(["/qn", "/norestart"])
        .raw_arg(format!("TARGETDIR=\"{}\"", dir.display()));
    run(msi, dir, vec![], stop)?;
    let folder = extracted(dir)?.context("Installer did not extract ZeroCollab")?;
    ensure!(
        payload(&folder)? == package["payload"],
        "Extracted files differ from the release"
    );
    let mut command = Command::new(folder.join("zc-room-mcp.exe"));
    command.arg("--tools").env("LOCALAPPDATA", dir);
    let probe = run(command, &folder, vec![], stop)?;
    let tools: V = serde_json::from_str(text(&probe, "stdout"))?;
    ensure!(
        tools
            .as_array()
            .is_some_and(|tools| tools.iter().any(|t| t["name"] == "room_release")),
        "Room tool did not start"
    );
    Ok(json!({"extracted":PAYLOAD,"tools":tools.as_array().map(Vec::len)}))
}
