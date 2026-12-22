//! Durable, one-use installation requests. The desktop exits before the
//! updater touches its files. The updater rechecks Stop and the exact source.
use super::*;
use std::process::Command;

fn predecessor(store: &Store, current: &V) -> Result<V> {
    let record:String=store.db.query_row("SELECT record FROM entries WHERE kind='deployment' AND state IN ('installed','verified') ORDER BY rowid DESC LIMIT 1",[],|r|r.get(0)).optional()?.context("No preceding installation")?;
    let record: V = serde_json::from_str(&record)?;
    ensure!(
        record["to"]["manifest_sha"] == current["manifest_sha"],
        "The installed version changed outside the release manager"
    );
    Ok(record["from"].clone())
}

pub(super) fn queue(
    store: &Store,
    db: &Connection,
    actor: &str,
    generation: i64,
    args: &V,
) -> Result<V> {
    let key = text(args, "idempotency_key");
    ensure!(!key.is_empty(), "Specify an idempotency key");
    if let Some(id)=store.db.query_row("SELECT id FROM entries WHERE kind='deployment' AND project=?1 AND json_extract(record,'$.key')=?2",params![store.project,key],|r|r.get::<_,String>(0)).optional()?{
        let prior=store.get(&id,"deployment")?;
        ensure!(prior["request"]==*args && prior["by"]==actor,"Key already used by a different deployment");
        return Ok(prior);
    }
    let current = package::installed(&store.root, true)?;
    ensure!(
        current["manifest_sha"] == args["expected_manifest_sha"],
        "The installed package changed"
    );
    let rollback = args["action"] == "rollback";
    let target = if rollback {
        predecessor(store, &current)?
    } else {
        let stage = store.staged(args)?;
        ensure!(
            stage["state"] == "rehearsed",
            "Rehearse this release before installing"
        );
        package::reviewed(db, actor, &stage, false)?;
        stage
    };
    package::validated(&store.root, &target)?;
    let tx = store.db.unchecked_transaction()?;
    ensure!(
        store.authorize(db, actor, true)? == generation,
        "Release permission changed"
    );
    let record=store.insert("deployment","queued",json!({"by":actor,"generation":generation,"request":args,"key":key,"from":current,"to":target,"rollback":rollback}))?;
    tx.commit()?;
    activity(db, "", actor, "deployment", text(&record, "id"))?;
    Ok(record)
}

pub(super) fn verify(store: &Store, args: &V) -> Result<V> {
    let item = store.get(text(args, "deployment_id"), "deployment")?;
    ensure!(
        matches!(text(&item, "state"), "installed" | "verified"),
        "Deployment is not installed"
    );
    package::verify(&item["to"])?;
    store.change(&item, "verified", json!({"verified_at":now(&store.db)?}))
}

fn allowed(store: &Store, db: &Connection, record: &V) -> Result<()> {
    let manager = text(record, "by");
    ensure!(
        record["generation"] == store.authorize(db, manager, true)?,
        "Release was stopped or reassigned"
    );
    if record["rollback"] != true {
        package::reviewed(db, manager, &record["to"], false)?;
    }
    Ok(())
}

fn switch(store: &Store, db: &Connection, record: &V) -> Result<()> {
    allowed(store, db, record)?;
    let target = &record["to"];
    let path = package::validated(&store.root, target)?;
    let current = package::installed(&store.root, false)?;
    ensure!(
        current == record["from"],
        "Installation has changed since the request"
    );
    let rollback = record["rollback"] == true;
    if rollback {
        ensure!(
            predecessor(store, &current)? == *target,
            "Rollback target changed"
        );
    }
    windows::install(&path, &current["identity"], rollback, || {
        package::verify_files(target)?;
        allowed(store, db, record)
    })?;
    package::verify(target)
}

fn helper(root: &Path, id: &str) -> PathBuf {
    root.join(format!("install-{id}.exe"))
}

fn fail(store: &Store, record: &V, error: &anyhow::Error) -> Result<()> {
    store.change(record, "failed", json!({"error":format!("{error:#}")}))?;
    Ok(())
}

// Called by the room owner after pending tool replies have been saved.
pub(in crate::workspace::room) fn launch(db: &Connection) -> Result<bool> {
    if !root_for(db)?.join("updates.sqlite").is_file() {
        return Ok(false);
    }
    let store = Store::open(db)?;
    let id = store
        .db
        .query_row(
            "SELECT id FROM entries WHERE project=?1 AND kind='deployment' AND state='queued'",
            [&store.project],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    let Some(id) = id else { return Ok(false) };
    let item = store.get(&id, "deployment")?;
    if let Err(e) = allowed(&store, db, &item) {
        fail(&store, &item, &e)?;
        return Ok(false);
    }
    let running = store.change(&item, "launching", json!({}))?;
    let exe = helper(&store.root, &id);
    let spawn = || -> Result<()> {
        fs::copy(std::env::current_exe()?, &exe)?;
        Command::new(&exe)
            .arg("--apply-release")
            .arg(&store.project)
            .arg(&id)
            .arg(std::process::id().to_string())
            .spawn()?;
        Ok(())
    };
    if let Err(e) = spawn() {
        fail(&store, &running, &e)?;
        if exe.is_file() {
            fs::remove_file(exe)?;
        }
        return Err(e);
    }
    Ok(true)
}

fn wait_for_exit(pid: u32) -> Result<()> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, WAIT_OBJECT_0},
        System::Threading::{INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    };
    // Only synchronization access is needed. The desktop may already have exited.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !process.is_null() {
            let status = WaitForSingleObject(process, INFINITE);
            CloseHandle(process);
            ensure!(
                status == WAIT_OBJECT_0,
                "Cannot wait for ZeroCollab to exit"
            );
        }
    }
    Ok(())
}

fn install_queued(path: &Path, id: &str, pid: u32) -> Result<()> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let store = Store::open(&db)?;
    let queued = store.get(id, "deployment")?;
    ensure!(
        queued["state"] == "launching",
        "No such installation is pending"
    );
    wait_for_exit(pid)?;
    let installing = store.change(&queued, "installing", json!({}))?;
    match switch(&store, &db, &installing) {
        Ok(()) => {
            store.change(
                &installing,
                "installed",
                json!({"installed_at":now(&store.db)?}),
            )?;
            Ok(())
        }
        Err(e) => {
            fail(&store, &installing, &e)?;
            Err(e)
        }
    }
}

pub fn apply(path: &Path, id: &str, pid: u32) -> Result<()> {
    // The desktop has already exited for this update, so reopen it whatever
    // happened, including a cancelled request.
    let result = install_queued(path, id, pid);
    let app = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Missing user profile")?)
        .join("Programs/ZeroCollab/ZeroCollab.exe");
    Command::new(app)
        .arg("--managed-room")
        .arg(path.parent().context("Missing room")?)
        .env("ZEROCOLLAB_UPDATE_PARENT", std::process::id().to_string())
        .env("ZEROCOLLAB_UPDATE_ID", id)
        .spawn()?;
    result
}

pub fn cleanup() -> Result<()> {
    let (Ok(pid), Ok(id)) = (
        std::env::var("ZEROCOLLAB_UPDATE_PARENT"),
        std::env::var("ZEROCOLLAB_UPDATE_ID"),
    ) else {
        return Ok(());
    };
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(());
    }
    let root = crate::data_root(std::env::var_os("LOCALAPPDATA").context("Missing user profile")?)
        .join("Releases");
    let exe = helper(&root, &id);
    if exe.is_file() && !exe.is_symlink() {
        wait_for_exit(pid.parse()?)?;
        fs::remove_file(exe)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::{home, send};
    use super::*;

    #[test]
    fn release_manager_stop_and_previous_installation() -> Result<()> {
        let (_dir, mut room) = home();
        let task = send(
            &mut room,
            json!({"action":"create","owner":"codex","title":"Review an update"}),
        )?;
        send(
            &mut room,
            json!({"action":"update","task_id":task,"start":true,"direct":true}),
        )?;
        send(&mut room, json!({"action":"resume"}))?;
        let frame = scheduler::claim(&mut room.data.db, 0)?.context("Missing turn")?;
        let path = PathBuf::from(room.data.db.path().unwrap());
        let call = |args: V| {
            agent::call(
                &path,
                text(&frame, "key"),
                "room_release",
                &crate::protocol::arguments("room_release", args)?,
            )
        };
        assert!(
            call(json!({"action":"stage","commit":"not reviewed"}))
                .unwrap_err()
                .to_string()
                .contains("release manager")
        );
        send(
            &mut room,
            json!({"action":"control","op":"release_manager","agent":"codex","body":{}}),
        )?;
        let store = Store::open(&room.data.db)?;
        let generation = store.authorize(&room.data.db, "codex", true)?;
        assert!(store.authorize(&room.data.db, "opus", true).is_err());
        let review = ops::ticket(
            &room.data.db,
            "review",
            "Read the commit",
            "opus",
            "codex",
            "revision",
            &task,
        )?;
        let change = json!({"reviews":[review],"commit":"revision"});
        assert!(package::reviewed(&room.data.db, "opus", &change, true).is_err());
        room.data
            .db
            .execute("UPDATE records SET state='approved' WHERE id=?1", [review])?;
        package::reviewed(&room.data.db, "opus", &change, true)?;
        assert!(package::reviewed(&room.data.db, "codex", &change, true).is_err());
        assert!(
            package::reviewed(
                &room.data.db,
                "opus",
                &json!({"reviews":[review],"commit":"different"}),
                true
            )
            .is_err()
        );
        let checked = store.insert("check", "passed", json!({"commit":"revision"}))?;
        let offer = call(json!({"action":"handoff","check_id":checked["id"]}))?;
        assert_eq!(
            call(json!({"action":"status","id":offer["id"]}))?["commit"],
            "revision"
        );
        send(
            &mut room,
            json!({"action":"control","op":"release_manager","agent":"opus","body":{}}),
        )?;
        assert!(call(json!({"action":"archive","check_id":checked["id"]})).is_err());
        assert!(call(json!({"action":"intake"})).is_ok());
        let prev = json!({"manifest_sha":"previous"});
        let latest = json!({"manifest_sha":"current"});
        store.insert(
            "deployment",
            "installed",
            json!({"from":{"manifest_sha":"oldest"},"to":prev}),
        )?;
        store.insert("deployment", "verified", json!({"from":prev,"to":latest}))?;
        let queued=store.insert("deployment","queued",json!({"by":"opus","from":latest,"to":prev,"rollback":true,"generation":store.grant()?.2}))?;
        assert_eq!(predecessor(&store, &latest)?, prev);
        assert!(predecessor(&store, &prev).is_err());
        send(&mut room, json!({"action":"pause"}))?;
        send(&mut room, json!({"action":"resume"}))?;
        assert_eq!(
            store.get(text(&queued, "id"), "deployment")?["state"],
            "cancelled"
        );
        assert!(allowed(&store, &room.data.db, &queued).is_err());
        assert_ne!(generation, store.grant()?.2);
        Ok(())
    }

    #[test]
    #[ignore = "Inspects the installed ZeroCollab MSI without changing it"]
    fn inspect_installed_package() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let installed = package::installed(tmp.path(), true)?;
        package::rehearse(tmp.path(), &installed, &AtomicBool::new(false))?;
        package::verify(&installed)?;
        eprintln!("Registered package: {}", installed);
        Ok(())
    }
}
