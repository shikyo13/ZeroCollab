//! SQLite produces consistent standalone images, including committed WAL pages.
//! A restore is always a new room. No user path is ever replaced.
use super::*;
use std::{
    collections::BTreeMap,
    io::{BufReader, Write},
};
fn digest(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    let mut input = BufReader::with_capacity(1024 * 1024, fs::File::open(path)?);
    std::io::copy(&mut input, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}
fn checked(path: &Path) -> Result<Connection> {
    ensure!(path.is_file() && !path.is_symlink(), "Missing room data");
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
    ensure!(
        db.query_row("PRAGMA application_id", [], |r| r.get::<_, i64>(0))? == APP_ID
            && db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))? == "ok"
            && db.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
                .get::<_, i64>(
                0
            ))? == 0,
        "Backup verification failed"
    );
    Ok(db)
}
fn projects(cat: &Connection) -> Result<Vec<String>> {
    let mut out = vec!["Room.zcwork".to_string()];
    let mut q = cat.prepare("SELECT id FROM projects ORDER BY id")?;
    for id in q.query_map([], |row| row.get::<_, String>(0))? {
        let id = id?;
        ensure!(valid_key(&id), "Invalid project key");
        out.push(format!("project-{id}.zcwork"));
    }
    ensure!(out.len() > 1, "Missing projects");
    Ok(out)
}
// Traverse the actual room-owned workspace on either side. Paths in an
// imported manifest are checksums to compare, never filesystem instructions.
fn workspace(src: &Path, out: &Path) -> Result<(BTreeMap<String, String>, u64)> {
    let mut entries = BTreeMap::new();
    let mut size = 0;
    let mut pending = vec![PathBuf::from("work")];
    while let Some(relative) = pending.pop() {
        let from = src.join(&relative);
        let meta = match fs::symlink_metadata(&from) {
            Ok(m) => m,
            Err(e) if relative == Path::new("work") && e.kind() == std::io::ErrorKind::NotFound => {
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                meta.file_attributes()
                    & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
                    == 0,
                "Workspace link requires separate backup: {}",
                from.display()
            );
        }
        ensure!(
            !meta.is_symlink(),
            "Workspace link requires separate backup: {}",
            from.display()
        );
        let name = relative
            .to_str()
            .context("Expected a Unicode workspace path")?
            .replace('\\', "/");
        let dest = out.join(&relative);
        if meta.is_dir() {
            fs::create_dir(&dest)?;
            entries.insert(format!("{name}/"), "directory".into());
            for child in fs::read_dir(&from)? {
                pending.push(relative.join(child?.file_name()));
            }
        } else {
            ensure!(
                meta.is_file(),
                "Unsupported file in workspace: {}",
                from.display()
            );
            let mut file = fs::File::create_new(&dest)?;
            size += std::io::copy(&mut fs::File::open(&from)?, &mut file)?;
            file.sync_all()?;
            let sum = digest(&dest)?;
            ensure!(
                sum == digest(&from)?,
                "Workspace changed during backup: {name}"
            );
            entries.insert(name, sum);
        }
    }
    Ok((entries, size))
}

pub(super) fn copy(room: &Room, op: &str, path: &str) -> Result<V> {
    let restoring = op == "restore";
    let src = if restoring {
        Path::new(path)
    } else {
        &room.root
    };
    ensure!(
        src.is_absolute() && src.is_dir() && !src.is_symlink(),
        "Choose a backup folder"
    );
    let mut sums = BTreeMap::<String, String>::new();
    if restoring {
        let file = src.join("Manifest.json");
        ensure!(
            file.is_file() && !file.is_symlink(),
            "Choose a verified backup"
        );
        let bytes = fs::read(file)?;
        sums = serde_json::from_slice(&bytes)?;
        ensure!(
            sums.get("Room.zcwork") == Some(&digest(&src.join("Room.zcwork"))?),
            "Catalogue checksum mismatch"
        );
    }
    let list = if restoring {
        projects(&checked(&src.join("Room.zcwork"))?)?
    } else {
        projects(&room.catalog.db)?
    };
    let base = room.root.parent().context("No parent folder")?;
    let stage = tempfile::Builder::new()
        .prefix(".zc-copy-")
        .tempdir_in(base)?;
    let mut size = 0;
    for name in &list {
        let out = stage.path().join(name);
        let from = src.join(name);
        ensure!(
            !from.is_symlink() && from.is_file(),
            "A room file is missing"
        );
        if restoring {
            fs::copy(&from, &out)?;
            ensure!(
                sums.get(name) == Some(&digest(&out)?),
                "Checksum mismatch in {name}"
            );
            checked(&out)?;
            if name != "Room.zcwork" {
                let db = Connection::open_with_flags(&out, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
                db.execute_batch("PRAGMA trusted_schema=OFF;UPDATE control SET paused=1;")?;
            }
        } else {
            let db = Connection::open_with_flags(&from, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            db.execute_batch("PRAGMA trusted_schema=OFF")?;
            db.execute(
                "VACUUM INTO ?1",
                [out.to_str().context("Expected Unicode path")?],
            )?;
            checked(&out)?;
            sums.insert(name.clone(), digest(&out)?);
        }
        let f = fs::OpenOptions::new().write(true).open(&out)?;
        size += f.metadata()?.len();
        f.sync_all()?;
    }
    let (contents, bytes) = workspace(src, stage.path())?;
    size += bytes;
    if restoring {
        ensure!(
            sums.len() == list.len() + contents.len()
                && contents
                    .iter()
                    .all(|(path, sum)| sums.get(path) == Some(sum)),
            "Workspace inventory or checksum mismatch"
        );
    } else {
        sums.extend(contents);
        let mut f = fs::File::create_new(stage.path().join("Manifest.json"))?;
        f.write_all(&serde_json::to_vec_pretty(&sums)?)?;
        f.sync_all()?;
    }
    let label = if restoring { "Restored" } else { "Backup" };
    let dest = base.join(format!(
        "ZeroCollab-{label}-{}-{}",
        now(&room.data.db)?,
        &nonce()?[..10]
    ));
    ensure!(!dest.try_exists()?, "Output already exists");
    fs::rename(stage.path(), &dest)?;
    let _ = stage.keep();
    Ok(json!({"path":dest,"projects":list.len()-1,"size":size,"restored":restoring}))
}

#[test]
fn verify_saved_room_and_fail_closed_on_corruption() -> Result<()> {
    use super::tests::{control, home, send};
    let (_dir, mut r) = home();
    control(&mut r, "project_add", json!({"name":"Old work"}))?;
    send(
        &mut r,
        json!({"action":"message","channel":"general","update":"keep this"}),
    )?;
    let sample = "work/home/measurements/trial.csv";
    fs::create_dir_all(r.root.join("work/home/measurements"))?;
    fs::write(r.root.join(sample), "x,y\n2,7")?;
    let backup = copy(&r, "backup", "")?;
    assert_eq!(backup["projects"], 2);
    let src = text(&backup, "path");
    send(
        &mut r,
        json!({"action":"message","channel":"general","update":"newer message"}),
    )?;
    let restored = copy(&r, "restore", src)?;
    let open = Room::open(text(&restored, "path").into(), false)?;
    assert!(paused(&open.data.db)?);
    assert_eq!(
        open.data
            .db
            .query_row("SELECT group_concat(body) FROM posts", [], |row| row
                .get::<_, String>(0))?,
        "keep this"
    );
    assert_eq!(
        r.data
            .db
            .query_row("SELECT count(*) FROM posts", [], |row| row.get::<_, i64>(0))?,
        2
    );
    assert_eq!(fs::read_to_string(open.root.join(sample))?, "x,y\n2,7");
    fs::write(Path::new(src).join(sample), "changed")?;
    assert!(copy(&r, "restore", src).is_err());
    fs::remove_file(Path::new(src).join(sample))?;
    assert!(copy(&r, "restore", src).is_err());
    fs::write(Path::new(src).join(sample), "x,y\n2,7")?;
    fs::write(Path::new(src).join("project-home.zcwork"), "bad")?;
    assert!(copy(&r, "restore", src).is_err());
    Ok(())
}
