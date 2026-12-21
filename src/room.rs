//! A room is a local catalogue and one independent SQLite work file per project.
//! Only the room owner has a writer. Transport does not own the queue.
use super::*;
use crate::{bridge::Backend, providers};
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
};
#[path = "room_agent.rs"]
pub mod agent;
#[path = "room_backup.rs"]
mod backup;
#[path = "room_checks.rs"]
mod checks;
#[path = "room_decisions.rs"]
mod decisions;
#[path = "room_files.rs"]
mod files;
#[path = "room_import.rs"]
mod legacy;
#[path = "room_materials.rs"]
pub(crate) mod materials;
#[path = "room_ops.rs"]
mod ops;
#[cfg(windows)]
#[path = "room_release.rs"]
pub mod release;
#[path = "room_requests.rs"]
mod requests;
#[path = "room_scheduler.rs"]
mod scheduler;
#[cfg(test)]
#[path = "room_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "room_verification_tests.rs"]
mod verification_tests;
#[path = "room_view.rs"]
mod view;

const ROOM_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS imported_messages(source TEXT PRIMARY KEY, post INTEGER NOT NULL REFERENCES posts(id) ON DELETE CASCADE);
CREATE TABLE IF NOT EXISTS imported(id INTEGER PRIMARY KEY,section TEXT NOT NULL,doc TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS local_queue(singleton INTEGER PRIMARY KEY CHECK(singleton=1),folder TEXT NOT NULL,standby INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS options(id INTEGER PRIMARY KEY CHECK(id=1),value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS channels(id TEXT PRIMARY KEY,title TEXT UNIQUE NOT NULL,closed INTEGER NOT NULL DEFAULT 0);
INSERT OR IGNORE INTO channels(id,title) VALUES('general','General');
CREATE TABLE IF NOT EXISTS posts(id INTEGER PRIMARY KEY,channel TEXT NOT NULL REFERENCES channels,actor TEXT NOT NULL,body TEXT NOT NULL,task TEXT,kind TEXT NOT NULL,created REAL NOT NULL DEFAULT(unixepoch('subsec')));
CREATE INDEX IF NOT EXISTS posts_by_channel ON posts(channel,id DESC);
CREATE TABLE IF NOT EXISTS records(id INTEGER PRIMARY KEY,kind TEXT,task TEXT,actor TEXT,recipient TEXT,body TEXT,ref TEXT,state TEXT,result TEXT,created REAL NOT NULL DEFAULT(unixepoch('subsec')));
CREATE TABLE IF NOT EXISTS proposals(record INTEGER PRIMARY KEY REFERENCES records(id),operation TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS markup_drafts(id TEXT PRIMARY KEY, actor TEXT NOT NULL, material TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS review_files(record INTEGER NOT NULL REFERENCES records(id), path TEXT NOT NULL, location TEXT NOT NULL, hash TEXT NOT NULL, bytes BLOB NOT NULL, PRIMARY KEY(record,path));
CREATE TRIGGER IF NOT EXISTS updated_brief AFTER UPDATE OF title,details ON work
WHEN NEW.title!=OLD.title OR NEW.details!=OLD.details BEGIN
 UPDATE records SET state='superseded' WHERE task=NEW.id AND kind='review' AND state IN ('open','approved','answered');
END;
CREATE INDEX IF NOT EXISTS pending_records ON records(state,recipient);
CREATE TABLE IF NOT EXISTS pinned(id INTEGER PRIMARY KEY REFERENCES records(id));
CREATE TABLE IF NOT EXISTS jobs(id TEXT PRIMARY KEY,task TEXT NOT NULL UNIQUE REFERENCES work,phase TEXT NOT NULL,actor TEXT NOT NULL,state TEXT NOT NULL,token TEXT NOT NULL DEFAULT '',due INTEGER NOT NULL,info TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS message_receipts(request TEXT PRIMARY KEY, fingerprint TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS chat_turns(task TEXT PRIMARY KEY REFERENCES work(id),channel TEXT NOT NULL REFERENCES channels(id),actor TEXT NOT NULL,post INTEGER NOT NULL REFERENCES posts(id));
CREATE INDEX IF NOT EXISTS chat_recipient ON chat_turns(channel,actor,post DESC);
CREATE INDEX IF NOT EXISTS due_work ON jobs(state,due);
CREATE TABLE IF NOT EXISTS receipts(id INTEGER PRIMARY KEY,task TEXT NOT NULL REFERENCES work,run TEXT NOT NULL,turn INTEGER NOT NULL,token TEXT UNIQUE NOT NULL,actor TEXT NOT NULL,phase TEXT NOT NULL,reason TEXT NOT NULL,created REAL NOT NULL DEFAULT(unixepoch('subsec')),data TEXT NOT NULL,UNIQUE(run,turn));
CREATE INDEX IF NOT EXISTS task_results ON receipts(task,id DESC);
CREATE TABLE IF NOT EXISTS attempts(token TEXT PRIMARY KEY,run TEXT,task TEXT,actor TEXT,model TEXT,effort TEXT,prompt TEXT,started INTEGER,error TEXT);
CREATE TABLE IF NOT EXISTS turn_routes(token TEXT PRIMARY KEY REFERENCES attempts(token) ON DELETE CASCADE,identity TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS attempts_by_task ON attempts(task);
CREATE INDEX IF NOT EXISTS attempts_by_profile ON attempts(actor,model,effort);
CREATE TABLE IF NOT EXISTS pending_replies(token TEXT PRIMARY KEY REFERENCES attempts(token),data TEXT NOT NULL,created REAL NOT NULL DEFAULT(unixepoch('subsec')));
CREATE TABLE IF NOT EXISTS tool_events(id INTEGER PRIMARY KEY, token TEXT NOT NULL REFERENCES attempts(token), label TEXT NOT NULL, event TEXT NOT NULL, created REAL NOT NULL DEFAULT(unixepoch('subsec')));
CREATE INDEX IF NOT EXISTS events_by_turn ON tool_events(token,id);
CREATE TABLE IF NOT EXISTS archived_cards(task TEXT PRIMARY KEY REFERENCES work(id), archived REAL NOT NULL DEFAULT(unixepoch('subsec')));
CREATE TABLE IF NOT EXISTS deleted_cards(task TEXT PRIMARY KEY REFERENCES work(id), deleted REAL NOT NULL DEFAULT(unixepoch('subsec')));
CREATE TABLE IF NOT EXISTS subtasks(parent TEXT REFERENCES work(id),child TEXT PRIMARY KEY REFERENCES work(id));
CREATE INDEX IF NOT EXISTS children_by_parent ON subtasks(parent);
DROP INDEX IF EXISTS active_owner;
CREATE INDEX IF NOT EXISTS work_by_owner ON work(owner,status);
CREATE TABLE IF NOT EXISTS tags(task TEXT REFERENCES work,label TEXT,PRIMARY KEY(task,label));
"#;
fn now(db: &Connection) -> Result<i64> {
    Ok(db.query_row("SELECT unixepoch()", [], |r| r.get(0))?)
}
fn paused(db: &Connection) -> Result<bool> {
    Ok(db.query_row("SELECT paused FROM control", [], |r| r.get(0))?)
}
fn revision(db: &Connection) -> Result<i64> {
    Ok(db.query_row("SELECT revision FROM control", [], |r| r.get(0))?)
}
pub(crate) fn exception_key(task: &str) -> String {
    if task.is_empty() {
        "project".to_owned()
    } else {
        format!("task:{task}")
    }
}
fn config(db: &Connection) -> Result<V> {
    let value: String = db.query_row("SELECT value FROM options WHERE id=1", [], |r| r.get(0))?;
    let mut c: V = serde_json::from_str(&value)?;
    // Before namespacing, a legacy task with id "project" could collide
    // with the project-wide exception. Recover the scope from the owner log.
    if c["exception_keys"] != 2 {
        let previous = c["exceptions"].take();
        c["exceptions"] = json!({});
        for (old, mut entry) in previous.as_object().cloned().unwrap_or_default() {
            let task = if old == "project" {
                db.query_row("SELECT coalesce(task,'') FROM history WHERE actor='user' AND kind='exception_approved' AND (task='' OR task='project' OR task IS NULL) ORDER BY id DESC LIMIT 1",[],|r|r.get::<_,String>(0)).optional()?.unwrap_or_default()
            } else {
                old
            };
            entry["task_id"] = json!(task);
            c["exceptions"][exception_key(&task)] = entry;
        }
        c["exception_keys"] = json!(2);
    }
    // Retire the previous shipped defaults while retaining custom settings.
    if c["limits"]["version"] != 2 {
        for (key, old) in [
            ("parallel_agents", 3),
            ("agent_turns", 6),
            ("input_chars", 48000),
            ("turn_seconds", 600),
            ("project_seconds", 0),
        ] {
            if c["limits"][key].is_null() || c["limits"][key] == old {
                c["limits"][key] = json!(0);
            }
        }
        c["limits"]["version"] = json!(2);
    }
    Ok(c)
}
fn save(db: &Connection, c: &V) -> Result<()> {
    db.execute("UPDATE options SET value=?1 WHERE id=1", [c.to_string()])?;
    Ok(())
}
fn enabled(c: &V, who: &str) -> bool {
    c["agents"].get(who).is_some_and(|m| m["paused"] == false)
}
fn profile(who: &str) -> V {
    json!({"engine":who,"paused":false,"role":""})
}
fn defaults() -> V {
    let mut v = json!({"lead":"codex","backup":"opus","channel":"general","agents":{},"goal":null,
        "limits":{"version":2,"ready_task_wakes":1,"agent_turns":0,"input_chars":0,"turn_seconds":0,"parallel_agents":0,"project_seconds":0},
        "exceptions":{},"exception_keys":2,"audit":{"enabled":false,"config":{"interval_minutes":30},"generation":0,"next":0}});
    for k in providers::NAMES {
        v["agents"][k] = profile(k);
    }
    v
}
fn activity(db: &Connection, id: &str, who: &str, kind: &str, msg: &str) -> Result<i64> {
    let n = revision(db)?.checked_add(1).context("Revision overflow")?;
    if !id.is_empty() {
        db.execute(
            "UPDATE work SET changed=?1, updated=unixepoch('subsec') WHERE id=?2",
            params![n, id],
        )?;
    }
    record(db, n, id, who, kind, msg)?;
    Ok(n)
}
fn post(
    db: &Connection,
    channel: &str,
    actor: &str,
    body: &str,
    id: &str,
    kind: &str,
) -> Result<()> {
    ensure!(db.execute("INSERT INTO posts(channel,actor,body,task,kind) SELECT id,?2,?3,?4,?5 FROM channels WHERE id=?1 AND closed=0", params![channel,actor,body,id,kind])?==1,"Open a current channel first");
    Ok(())
}
fn valid_key(id: &str) -> bool {
    id == "home" || id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit())
}
fn new_project(root: &Path, id: &str, initial: Option<&V>) -> Result<Workspace> {
    ensure!(valid_key(id), "Unknown project ID");
    let path = root.join(format!("project-{id}.zcwork"));
    ensure!(
        initial.is_some() != path.try_exists()?,
        "Missing project or duplicate ID"
    );
    let mut d = Workspace::open(&path)?;
    // A journal reader can take a long snapshot while agents keep writing.
    // SQLite reports the selected mode if this volume requires a fallback.
    let mode: String =
        d.db.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
    if !mode.eq_ignore_ascii_case("wal") {
        eprintln!("Project uses SQLite journal {mode}");
    }
    let tx =
        d.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(ROOM_SCHEMA)?;
    // Index display metadata once per open room. The original receipts are
    // immutable and remain the source for inspection, search and delegation.
    tx.execute_batch("CREATE TEMP TABLE turn_headers(id INTEGER PRIMARY KEY,attempt INTEGER,actor TEXT,ms INTEGER,bytes INTEGER,reported INTEGER,preview TEXT)")?;
    tx.execute_batch(files::SCHEMA)?;
    tx.execute_batch(materials::SCHEMA)?;
    tx.execute_batch(decisions::SCHEMA)?;
    // Chat uses the same durable queue and receipt foreign keys as tasks.
    // Keep its rows for audit and retry, outside the board and approval inbox.
    // Import only unmodified legacy questions, never an assignment with a
    // single "answer" turn. Do not rewrite a user's decisions on old work.
    if !tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='chat_dispatch')",
        [],
        |row| row.get::<_, bool>(0),
    )? {
        tx.execute_batch(
            "CREATE TABLE chat_dispatch(task TEXT PRIMARY KEY REFERENCES work(id));
             INSERT INTO chat_dispatch(task)
             SELECT w.id FROM work w
             WHERE w.approved IS NULL AND w.status!='done'
             AND (EXISTS(SELECT 1 FROM receipts r WHERE r.task=w.id AND r.phase='answer'
                  AND r.reason IN ('Direct mention','Team question','Manager question'))
               OR EXISTS(SELECT 1 FROM jobs j WHERE j.task=w.id AND j.phase='answer'
                  AND json_extract(j.info,'$.reason') IN ('Direct mention','Team question','Manager question')))
             AND NOT EXISTS(SELECT 1 FROM history h WHERE h.task=w.id AND h.kind NOT IN ('create','wake','submit'))
             AND NOT EXISTS(SELECT 1 FROM edge WHERE task=w.id)
             AND NOT EXISTS(SELECT 1 FROM edge WHERE dependency=w.id)
             AND NOT EXISTS(SELECT 1 FROM scope WHERE task=w.id)
             AND NOT EXISTS(SELECT 1 FROM tags WHERE task=w.id)
             AND NOT EXISTS(SELECT 1 FROM records WHERE task=w.id)
             AND NOT EXISTS(SELECT 1 FROM handoff WHERE task=w.id);",
        )?;
    }
    // Keep private queue identifiers out of project dependency graphs.
    tx.execute_batch(
        "CREATE TEMP TRIGGER no_chat_dependency BEFORE INSERT ON main.edge
         WHEN EXISTS(SELECT 1 FROM chat_dispatch WHERE task IN (NEW.task,NEW.dependency))
         BEGIN SELECT RAISE(ABORT,'Create a task from this message first'); END;",
    )?;
    if let Some(init) = initial {
        tx.execute("INSERT INTO options VALUES(1,?1)", [init.to_string()])?;
        tx.execute("UPDATE control SET paused=1", [])?;
    }
    if !tx.query_row(
        "SELECT COALESCE(json_extract(value,'$.scoped_skills'),0) FROM options WHERE id=1",
        [],
        |r| r.get::<_, bool>(0),
    )? {
        let mut c = config(&tx)?;
        crate::skills::migrate_scopes(&mut c);
        c["scoped_skills"] = json!(true);
        save(&tx, &c)?;
    }
    tx.commit()?;
    // Commit a durably received turn before deciding which calls need user recovery.
    scheduler::recover_received(&mut d.db)?;
    let tx =
        d.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // A paid call may have finished before the crash. Never infer non-delivery.
    tx.execute("UPDATE attempts SET error='Interrupted before receipt' WHERE token IN (SELECT token FROM jobs WHERE state='running') AND error IS NULL",[])?;
    // Local clients with a recorded thread can reconcile progress there.
    // A partial remote response has no such handle. Keep that job visible
    // for recovery without freezing another actor's ready work.
    let online = !paused(&tx)?
        && tx.query_row("SELECT EXISTS(SELECT 1 FROM local_queue)", [], |r| {
            r.get::<_, bool>(0)
        })?;
    if online {
        let resumed=tx.execute("UPDATE jobs SET state='queued',token='',due=unixepoch(),
            info=json_set(info,'$.reason','Continuing after restart','$.recovery','The room restarted during this turn. Check the prior session, tool results, files and running processes. Reconcile unfinished work with the latest direction. Never repeat a completed action.')
            WHERE state='running' AND EXISTS(SELECT 1 FROM tool_events e WHERE e.token=jobs.token AND e.label='Session' AND length(json_extract(e.event,'$.session'))>0)",[])?;
        if resumed > 0 {
            activity(
                &tx,
                "",
                "room",
                "recovery",
                &format!("Reconnecting {resumed} interrupted sessions"),
            )?;
        }
    }
    let stale = tx.execute(
        "UPDATE jobs SET state='interrupted',token='' WHERE state='running'",
        [],
    )?;
    if stale != 0 {
        if !online {
            tx.execute("UPDATE control SET paused=1", [])?;
        }
        tx.execute("UPDATE work SET status='blocked' WHERE id IN (SELECT task FROM jobs WHERE state='interrupted')",[])?;
        activity(
            &tx,
            "",
            "room",
            "recovery",
            "Interrupted turns without a saved session are in the queue.",
        )?;
    }
    tx.commit()?;
    Ok(d)
}
pub struct Room {
    root: PathBuf,
    catalog: Workspace,
    data: Workspace,
    id: String,
    stream: String,
    _lock: fs::File,
}
impl Room {
    pub fn open(root: PathBuf, create: bool) -> Result<Self> {
        ensure!(root.is_absolute(), "Choose an absolute room folder");
        if create {
            fs::create_dir(&root).context("Choose a new folder inside an existing directory")?;
        }
        ensure!(
            root.is_dir() && !root.is_symlink(),
            "Expected a real room folder"
        );
        let file = root.join("Room.zcwork");
        ensure!(
            create != file.try_exists()?,
            "No ZeroCollab room here. Use Import for an earlier ZeroCollab project."
        );
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(root.join("owner.lock"))?;
        lock.try_lock().context("This room is already open")?;
        let mut catalog = Workspace::open(&file)?;
        if create {
            let tx = catalog.db.transaction()?;
            tx.execute_batch("CREATE TABLE projects(id TEXT PRIMARY KEY,name TEXT NOT NULL UNIQUE COLLATE NOCASE,path TEXT NOT NULL,active INTEGER NOT NULL,archived INTEGER NOT NULL DEFAULT 0);CREATE UNIQUE INDEX active_project ON projects(active) WHERE active=1; INSERT INTO projects VALUES('home','Studio','',1,0);")?;
            tx.commit()?;
        }
        // The original projects.path remains authoritative for all file operations.
        // Other roots are bookmarks only. Old catalogues need no path migration.
        catalog.db.execute_batch("CREATE TABLE IF NOT EXISTS linked_folders(project TEXT NOT NULL REFERENCES projects(id), path TEXT NOT NULL CHECK(path<>''), PRIMARY KEY(project,path)) WITHOUT ROWID;")?;
        catalog.db.execute_batch(
            "CREATE TABLE IF NOT EXISTS pending_reads(
                id TEXT PRIMARY KEY, project TEXT NOT NULL REFERENCES projects(id), token TEXT NOT NULL,
                label TEXT NOT NULL, event TEXT NOT NULL, created REAL NOT NULL DEFAULT(unixepoch('subsec')));
             CREATE INDEX IF NOT EXISTS pending_by_project ON pending_reads(project);",
        )?;
        let id: String = catalog.db.query_row(
            "SELECT id FROM projects WHERE active=1 AND archived=0",
            [],
            |r| r.get(0),
        )?;
        let data = new_project(&root, &id, create.then(defaults).as_ref())?;
        Ok(Self {
            root,
            catalog,
            data,
            id,
            stream: nonce()?,
            _lock: lock,
        })
    }
    fn project(&mut self, op: &str, b: &V) -> Result<()> {
        let name = text(b, "name");
        let folder = text(b, "path");
        let id = text(b, "id");
        let tx = self
            .catalog
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        match op {
            "project_add" | "project_rename" => {
                ensure!(!name.is_empty(), "Choose a unique project name");
                if op == "project_rename" {
                    ensure!(
                        tx.execute("UPDATE projects SET name=?1 WHERE id=?2", params![name, id])?
                            == 1,
                        "Missing project"
                    );
                } else {
                    if !folder.is_empty() {
                        ensure!(
                            Path::new(folder).is_absolute() && Path::new(folder).is_dir(),
                            "Choose a local project directory"
                        );
                    }
                    let key = nonce()?;
                    tx.execute(
                        "INSERT INTO projects VALUES(?1,?2,?3,0,0)",
                        params![key, name, folder],
                    )?;
                    let mut init = defaults();
                    let current = config(&self.data.db)?;
                    if b["team"] == "current" {
                        for key in ["agents", "lead", "backup"] {
                            init[key] = current[key].clone();
                        }
                        if let Some(agents) = init["agents"].as_object_mut() {
                            for agent in agents.values_mut() {
                                if let Some(p) = agent.as_object_mut() {
                                    p.remove("skills");
                                    p.remove("env_account");
                                    if b["include_roles"] != true {
                                        p.insert("role".into(), json!(""));
                                    }
                                }
                            }
                        }
                    }
                    new_project(&self.root, &key, Some(&init))?;
                }
            }
            "project_switch" => {
                ensure!(
                    paused(&self.data.db)? && self.id != id,
                    "Stop the room before switching"
                );
                tx.execute("UPDATE projects SET active=0 WHERE active=1", [])?;
                ensure!(
                    tx.execute(
                        "UPDATE projects SET active=1 WHERE id=?1 AND archived=0",
                        [id]
                    )? == 1,
                    "Missing project"
                );
                let mut next = new_project(&self.root, id, None)?;
                if !paused(&next.db)? {
                    let rev = next.revision()?;
                    next.apply(rev, &json!({"action":"pause"}))?;
                }
                let stream = nonce()?;
                tx.commit()?;
                self.id = id.into();
                self.data = next;
                self.stream = stream;
                return Ok(());
            }
            "project_archive" => {
                ensure!(
                    tx.execute(
                        "UPDATE projects SET archived=1-archived WHERE id=?1 AND active=0",
                        [id]
                    )? == 1,
                    "Switch projects first"
                );
            }
            "repository" => {
                if !folder.is_empty() && b["forget"] != true {
                    ensure!(
                        Path::new(folder).is_absolute() && Path::new(folder).is_dir(),
                        "Expected an existing local folder"
                    );
                }
                if b["forget"] == true {
                    ensure!(
                        !folder.is_empty()
                            && tx.execute(
                                "DELETE FROM linked_folders WHERE project=?1 AND path=?2",
                                params![self.id, folder]
                            )? == 1,
                        "Folder no longer linked"
                    );
                } else {
                    if !folder.is_empty() {
                        tx.execute("INSERT OR IGNORE INTO linked_folders SELECT id,path FROM projects WHERE active=1 AND path<>'' AND path<>?1",[folder])?;
                        let data = self
                            .data
                            .db
                            .transaction_with_behavior(TransactionBehavior::Immediate)?;
                        let from = text(b, "relocate_from");
                        if !from.is_empty() {
                            ensure!(
                                tx.query_row(
                                    "SELECT EXISTS(SELECT 1 FROM projects WHERE active=1 AND path=?1
                                     UNION ALL SELECT 1 FROM linked_folders WHERE project=?2 AND path=?1)",
                                    params![from, self.id],
                                    |r| r.get::<_, bool>(0),
                                )?,
                                "The folder to reconnect is no longer linked"
                            );
                        }
                        if let Some(old) = files::link_folder(&data, folder, from)? {
                            tx.execute(
                                "DELETE FROM linked_folders WHERE project=?1 AND path=?2",
                                params![self.id, old],
                            )?;
                        }
                        data.commit()?;
                        tx.execute(
                            "DELETE FROM linked_folders WHERE project=?1 AND path=?2",
                            params![self.id, folder],
                        )?;
                    }
                    tx.execute("UPDATE projects SET path=?1 WHERE active=1", [folder])?;
                }
            }
            _ => bail!("Unsupported project action"),
        }
        tx.commit()?;
        Ok(())
    }

    fn command(&mut self, cmd: &V) -> Result<String> {
        let action = text(cmd, "action");
        let op = text(cmd, "op");
        let b = &cmd["body"];
        let append =
            action == "message" || action == "control" && op == "goal" && b["action"] == "steer";
        if action != "pause" {
            ensure!(
                cmd["room"] == self.id
                    && cmd["stream"] == self.stream
                    && (append || cmd["rev"] == self.data.revision()?),
                "The project changed. Check your draft and try again."
            );
        }
        if matches!(action, "file_task" | "publish_file") {
            return self.file_command(cmd);
        }
        if action == "control" && matches!(op, "link_repository" | "repository")
            && let Some(id) = b["request"].as_i64()
        {
            self.apply_repository(id, op == "link_repository")?;
            return Ok(String::new());
        }
        if action == "control" && (op.starts_with("project_") || op == "repository") {
            self.project(op, b)?;
            return Ok(String::new());
        }
        if action == "control" && op == "goal" && b["action"] == "start" && b["folder"].is_string()
        {
            let root = self.repository()?;
            ensure!(
                b["folder"] == root && Path::new(&root).is_absolute() && Path::new(&root).is_dir(),
                "Link this project folder first"
            );
        }
        if cmd["folder"].is_string() {
            ensure!(
                cmd["folder"] == self.repository()?,
                "Project folder changed"
            );
        }
        let tx = self
            .data
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if action != "pause" && !append {
            ensure!(cmd["rev"] == revision(&tx)?, "Stale action");
        }
        if !matches!(op, "retry" | "drop_job") || action != "control" {
            let key = text(if action == "control" { b } else { cmd }, "task_id");
            if !key.is_empty() {
                ensure!(
                    !tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM chat_dispatch WHERE task=?1)",
                        [key],
                        |r| r.get::<_, bool>(0)
                    )?,
                    "Use Draft task on the message before assigning work"
                );
                if op != "undo_move" {
                    ops::existing_card(&tx, key)?;
                }
            }
        }
        let mut c = config(&tx)?;
        #[cfg(windows)]
        if action == "control" && op == "release_manager" {
            let agent = text(cmd, "agent");
            release::assign(&tx, &c, agent)?;
            activity(&tx, "", "user", op, agent)?;
            tx.commit()?;
            return Ok(String::new());
        }
        let id = match action {
            "control" => {
                if op != "run" {
                    ops::control(&tx, &mut c, op, text(cmd, "agent"), b)?;
                }
                String::new()
            }
            "message" => {
                if let Some(request) = cmd["request_id"].as_str().filter(|s| !s.is_empty()) {
                    let mut content = cmd.clone();
                    if let Some(map) = content.as_object_mut() {
                        map.remove("stream");
                        map.remove("rev");
                    }
                    let fingerprint = providers::digest(&content.to_string());
                    if tx.execute(
                        "INSERT OR IGNORE INTO message_receipts(request,fingerprint) VALUES(?1,?2)",
                        params![request, fingerprint],
                    )? == 0
                    {
                        let prior: String = tx.query_row(
                            "SELECT fingerprint FROM message_receipts WHERE request=?1",
                            [request],
                            |r| r.get(0),
                        )?;
                        ensure!(
                            prior == fingerprint,
                            "The same send ID already names a different message"
                        );
                        return Ok(String::new());
                    }
                }
                ops::message(&tx, &c, cmd)?;
                String::new()
            }
            "pause" | "resume" => {
                let result = Workspace::apply_in(&tx, revision(&tx)?, cmd)?;
                if action == "pause" {
                    scheduler::interrupt(&tx, "", "Room stopped during a turn")?;
                    tx.execute("DELETE FROM local_queue", [])?;
                }
                result
            }
            _ => ops::task(&tx, &c, cmd)?,
        };
        if starts_team(cmd) {
            if paused(&tx)? {
                Workspace::apply_in(&tx, revision(&tx)?, &json!({"action":"resume"}))?;
            }
            if op == "run" {
                let ids = {
                    let mut q = tx.prepare("SELECT task FROM jobs WHERE state='interrupted' AND json_extract(info,'$.manual_pause') IS NOT 1")?;
                    q.query_map([], |r| r.get::<_, String>(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()?
                };
                for key in ids {
                    ops::control(&tx, &mut c, "retry", "", &json!({"task_id":key}))?;
                }
                activity(&tx, "", "user", "resume", "Team resumed")?;
            }
        }
        save(&tx, &c)?;
        tx.commit()?;
        #[cfg(windows)]
        if action == "pause" || (action == "control" && op == "stop") {
            release::stop(&self.data.db, if action == "pause" { "" } else { text(cmd, "agent") })?;
        }
        Ok(id)
    }
}

fn starts_team(cmd: &V) -> bool {
    match text(cmd, "action") {
        "control" => {
            cmd["op"] == "run"
                || (matches!(text(cmd, "op"), "goal" | "retry" | "team_draft") && cmd["body"]["run"] == true)
        }
        "create" | "update" | "message" => cmd["run"] == true,
        _ => false,
    }
}

enum Work {
    Turn(V, PathBuf),
    Complete,
}
struct Link {
    stop: Arc<AtomicBool>,
    tx: mpsc::SyncSender<Work>,
    rx: mpsc::Receiver<Result<V>>,
    key: String,
    status: String,
    ticket: Option<String>,
    start: std::time::Instant,
    seq: u64,
    ready: bool,
    closing: bool,
    standby: bool,
    turn_timeout: Duration,
    next_poll: std::time::Instant,
}
impl Drop for Link {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
impl Link {
    fn begin(paired: bool, standby: bool, invite: Option<String>) -> Result<Self> {
        ensure!(!(paired && invite.is_some()), "Choose one transport");
        let ticket = paired.then(nonce).transpose()?;
        let code = ticket.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let (tx, jobs) = mpsc::sync_channel(1);
        let (out, rx) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("room-worker".into())
            .spawn(move || {
                let serve = || -> Result<()> {
                    let mut worker = if let Some(invite) = invite {
                        Backend::network(&invite, &flag)?
                    } else {
                        Backend::connect(code.as_deref(), &flag)?
                    };
                    out.send(Ok(V::Null))
                        .map_err(|_| anyhow::anyhow!("Closed"))?;
                    let mut remote_seq = 0u64;
                    while let Ok(job) = jobs.recv() {
                        if flag.load(Ordering::Acquire) {
                            break;
                        }
                        match job {
                            Work::Turn(mut req, path) => {
                                let reply = if req["provider"] == "local" {
                                    req["journal"] = json!(path);
                                    providers::local_turn(&req, &flag, path.parent(), |_, _| {})
                                        .unwrap_or_else(|e| json!({"error":format!("{e:#}")}))
                                } else {
                                    // Local calls consume the room's budget without
                                    // creating gaps in the paired worker sequence.
                                    req["seq"] = json!(remote_seq);
                                    remote_seq += 1;
                                    worker.room_turn(req, &flag, &path)?
                                };
                                if reply["error"].is_null() {
                                    let save = || -> Result<()> {
                                        let db = Connection::open_with_flags(
                                            &path,
                                            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
                                        )?;
                                        scheduler::stash_reply(&db, text(&reply, "key"), &reply)
                                    };
                                    if let Err(error) = save() {
                                        eprintln!("Could not stage paired reply: {error:#}");
                                    }
                                }
                                if out.send(Ok(reply)).is_err() {
                                    break;
                                }
                            }
                            Work::Complete => {
                                worker.committed();
                                break;
                            }
                        }
                    }
                    Ok(())
                };
                if let Err(e) = serve() {
                    let _ = out.try_send(Err(e));
                }
            })?;
        Ok(Self {
            stop,
            tx,
            rx,
            key: String::new(),
            status: "Connecting".into(),
            ticket,
            start: std::time::Instant::now(),
            seq: 0,
            ready: false,
            closing: false,
            standby,
            turn_timeout: Duration::MAX,
            next_poll: std::time::Instant::now(),
        })
    }
    fn receipt(&self) -> V {
        json!({"connected":self.ready,"ticket":self.ticket,"status":self.status,"used":self.seq})
    }
    fn tick(&mut self, room: &mut Room) -> Result<bool> {
        let db = &mut room.data.db;
        match self.rx.try_recv() {
            Ok(result) => {
                let v = result?;
                if !self.ready {
                    self.ready = true;
                    self.ticket = None;
                } else {
                    let result = if let Some(error) = v["error"].as_str() {
                        Err(anyhow::anyhow!("Provider failed: {error}"))
                    } else {
                        scheduler::finish(db, &self.key, &v)
                    };
                    if let Err(e) = result {
                        scheduler::failure(db, &self.key, &format!("{e:#}"))?;
                    }
                    self.key.clear();
                }
                self.start = std::time::Instant::now();
                self.status = "Ready".into();
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                ensure!(self.closing, "Worker disconnected");
                return Ok(true);
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if !self.key.is_empty() {
            ensure!(
                self.start.elapsed() < self.turn_timeout,
                "Turn timed out. Review it before retrying."
            );
            return Ok(false);
        }
        if self.closing || !self.ready {
            return Ok(false);
        }
        if self.next_poll > std::time::Instant::now() {
            return Ok(false);
        }
        let before = revision(db)?;
        if let Some(frame) = scheduler::claim_paired(db, self.seq)? {
            let seconds = frame["timeout"].as_u64().unwrap_or_default();
            self.turn_timeout = if seconds == 0 {
                Duration::MAX
            } else {
                Duration::from_secs(seconds)
            };
            self.seq += 1;
            self.key = text(&frame, "key").into();
            self.status = format!("{} • turn {}", text(&frame, "provider"), self.seq);
            self.start = std::time::Instant::now();
            self.tx
                .try_send(Work::Turn(
                    frame,
                    PathBuf::from(db.path().context("Missing project journal")?),
                ))
                .map_err(|_| anyhow::anyhow!("Disconnected before delivery"))?;
            return Ok(false);
        }
        if revision(db)? != before {
            return Ok(false);
        }
        if self.standby {
            self.status = "Listening for ready work".into();
            self.next_poll = std::time::Instant::now() + Duration::from_secs(1);
            return Ok(false);
        }
        let future: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM jobs WHERE state='queued' AND due>unixepoch())",
            [],
            |r| r.get(0),
        )?;
        let checkin:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM options o JOIN jobs j JOIN json_each(o.value,'$.agents') a WHERE j.actor=a.key AND json_extract(a.value,'$.paused')=1 AND j.state='queued' AND j.phase='delegate' AND json_extract(j.info,'$.automatic')=1 AND j.due<=unixepoch() AND json_extract(o.value,'$.audit.enabled')=1 AND json_extract(o.value,'$.limits.ready_task_wakes')=1)",[],|r|r.get(0))?;
        if future || checkin {
            self.next_poll = std::time::Instant::now() + Duration::from_secs(1);
            self.status = if checkin {
                "Waiting for a manager check-in"
            } else {
                "Waiting for scheduled work"
            }
            .into();
            return Ok(false);
        }
        self.tx
            .try_send(Work::Complete)
            .map_err(|_| anyhow::anyhow!("Worker disconnected"))?;
        self.closing = true;
        self.status = "Closing".into();
        Ok(false)
    }
}
// One SQLite writer claims and commits turns. Each in-flight CLI owns its
// cancellation flag. A disconnected provider cannot disconnect its peers.
struct Flight {
    key: String,
    stop: Arc<AtomicBool>,
    rx: Receiver<Result<V>>,
    tools: Receiver<(String, String)>,
    pending_events: std::cell::RefCell<Vec<(String, String)>>,
    received: Option<Result<V>>,
    started: std::time::Instant,
    timeout: Duration,
}

impl Drop for Flight {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

impl Flight {
    fn drain(&self, db: &mut Connection) -> Result<()> {
        let mut events = self.pending_events.borrow_mut();
        events.extend(self.tools.try_iter());
        if !events.is_empty() {
            let tx = db.transaction()?;
            {
                let mut write = tx.prepare_cached(
                    "INSERT INTO tool_events(token,label,event) VALUES(?1,?2,?3)",
                )?;
                for (label, event) in events.iter() {
                    write.execute(params![self.key, label, event])?;
                }
            }
            tx.commit()?;
            events.clear();
        }
        Ok(())
    }

    // Retain channel deliveries across database errors. A different turn
    // can still finish even when this turn's events cannot be written yet.
    fn poll(&mut self, db: &mut Connection) -> Result<bool> {
        if !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM jobs WHERE token=?1 AND state='running')",
            [&self.key],
            |r| r.get::<_, bool>(0),
        )? {
            self.drain(db)?;
            return Ok(true);
        }
        if self.received.is_none() {
            self.received = match self.rx.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(anyhow::anyhow!("Provider disconnected"))),
                Err(mpsc::TryRecvError::Empty) if self.started.elapsed() >= self.timeout => {
                    Some(Err(anyhow::anyhow!("Turn timed out")))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            };
        }
        self.drain(db)?;
        match &self.received {
            None => return Ok(false),
            Some(Ok(result)) => {
                if let Err(error) = scheduler::finish(db, &self.key, result) {
                    scheduler::failure(db, &self.key, &format!("{error:#}"))?;
                }
            }
            Some(Err(error)) => scheduler::failure(db, &self.key, &format!("{error:#}"))?,
        }
        Ok(true)
    }

    fn launch(frame: V, folder: Option<PathBuf>, seconds: u64) -> Result<Self> {
        let timeout = if seconds == 0 {
            Duration::MAX
        } else {
            Duration::from_secs(seconds)
        };
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let key = text(&frame, "key").to_owned();
        let (tx, rx) = mpsc::sync_channel(1);
        let (updates, tools) = mpsc::channel();
        thread::Builder::new()
            .name("project-turn".into())
            .spawn(move || {
                let progress = |name: &str, event: &V| {
                    let _ = updates.send((
                        name.to_string(),
                        providers::evidence(name, event).to_string(),
                    ));
                };
                let folder = if frame["checkout"].is_object() {
                    match files::checkout(&frame["checkout"]) {
                        Ok(path) => Some(path),
                        Err(error) => {
                            let _ = tx.send(Err(error.context("Preparing the agent worktree")));
                            return;
                        }
                    }
                } else {
                    folder
                };
                if let Some(root) = &folder {
                    progress(
                        "Workspace",
                        &json!({"path":root,"checkout":frame["checkout"]}),
                    );
                }
                let result = if frame["provider"] == "local" {
                    providers::local_turn(&frame, &flag, folder.as_deref(), progress)
                } else {
                    providers::on_this_pc(&frame, &flag, folder.as_deref(), timeout, progress)
                };
                if let (Ok(answer), Some(path)) = (&result, frame["journal"].as_str()) {
                    // The UI may be busy or closing. Save directly from this thread.
                    // The consumer retries this write as part of normal delivery.
                    let save = || -> Result<()> {
                        let db = Connection::open_with_flags(
                            path,
                            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
                        )?;
                        scheduler::stash_reply(&db, text(&frame, "key"), answer)
                    };
                    if let Err(error) = save() {
                        eprintln!("Could not stage completed turn: {error:#}");
                    }
                }
                let _ = tx.send(result);
            })?;
        Ok(Self {
            key,
            stop,
            rx,
            tools,
            pending_events: Default::default(),
            received: None,
            started: std::time::Instant::now(),
            timeout,
        })
    }
}

struct LocalTeam {
    folder: Option<String>,
    active: Vec<Flight>,
    used: u64,
    standby: bool,
    next_poll: std::time::Instant,
}

impl LocalTeam {
    fn remember(&self, room: &Room) -> Result<()> {
        room.data.db.execute(
            "INSERT OR REPLACE INTO local_queue VALUES(1,?1,?2)",
            params![self.folder, self.standby],
        )?;
        Ok(())
    }
    fn reconnect(room: &Room) -> Result<Option<Self>> {
        if paused(&room.data.db)? {
            return Ok(None);
        }
        let saved: Option<(String, bool)> = room
            .data
            .db
            .query_row(
                "SELECT folder,standby FROM local_queue WHERE singleton=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        saved
            .map(|(folder, standby)| {
                Self::connect(room, &json!({"folder":folder,"standby":standby}))
            })
            .transpose()
    }
    fn connect(room: &Room, body: &V) -> Result<Self> {
        let path = room.repository()?;
        let folder = if path.is_empty() {
            let root = room.root.join("work").join(&room.id);
            std::fs::create_dir_all(&root)?;
            Some(root.to_str().context("Invalid workspace path")?.to_owned())
        } else {
            ensure!(
                Path::new(&path).is_dir(),
                "Linked folder unavailable: {path}"
            );
            Some(path)
        };
        if let Some(requested) = body["folder"].as_str() {
            ensure!(
                folder.as_deref() == Some(requested),
                "Choose the current project folder"
            );
        }
        Ok(Self {
            folder,
            active: Vec::new(),
            used: 0,
            standby: body["standby"] == true,
            next_poll: std::time::Instant::now(),
        })
    }

    fn receipt(&self) -> V {
        let status = if self.active.is_empty() {
            "Listening for ready work".to_owned()
        } else {
            format!("{} active locally", self.active.len())
        };
        json!({"connected":true,"status":status,"used":self.used,"folder":self.folder})
    }

    fn tick(&mut self, room: &mut Room) -> Result<bool> {
        if self.next_poll > std::time::Instant::now() {
            return Ok(false);
        }
        let db = &mut room.data.db;
        let mut i = 0;
        let mut poll_error = None;
        while i < self.active.len() {
            match self.active[i].poll(db) {
                Ok(true) => {
                    self.active.swap_remove(i);
                }
                Ok(false) => i += 1,
                Err(e) => {
                    poll_error.get_or_insert(e);
                    i += 1;
                }
            }
        }
        let c = config(db)?;
        let slots = c["limits"]["parallel_agents"].as_u64().unwrap_or_default() as usize;
        let parallel = if slots == 0 {
            c["agents"].as_object().map_or(0, |m| m.len())
        } else {
            slots
        };
        if self.active.len() < parallel {
            let folders = view::rows(
                &room.catalog.db,
                "SELECT json_object('path',f.path) FROM linked_folders f JOIN projects p ON f.project=p.id WHERE p.active=1 ORDER BY f.path",
            )?;
            if c["linked_folders"] != json!(folders) {
                db.execute("UPDATE options SET value=json_set(value,'$.linked_folders',json(?1)) WHERE id=1",[json!(folders).to_string()])?;
            }
        }
        while self.active.len() < parallel {
            let before = revision(db)?;
            let Some(mut frame) = scheduler::claim_for(db, self.used, self.folder.as_deref())?
            else {
                if revision(db)? != before {
                    continue;
                }
                break;
            };
            let dir = frame["working_directory"]
                .as_str()
                .or(self.folder.as_deref())
                .map(PathBuf::from);
            frame["journal"] = json!(db.path());
            let seconds = frame["timeout"].as_u64().unwrap_or_default();
            let key = text(&frame, "key").to_owned();
            self.used += 1;
            match Flight::launch(frame, dir, seconds) {
                Ok(turn) => self.active.push(turn),
                Err(e) => scheduler::failure(db, &key, &format!("{e:#}"))?,
            }
        }
        if !self.active.is_empty() {
            self.next_poll = std::time::Instant::now() + Duration::from_millis(120);
            return poll_error.map_or(Ok(false), Err);
        }
        let future: Option<i64> = db.query_row("SELECT min(due-unixepoch()) FROM jobs WHERE state='queued' AND due>unixepoch() AND (phase!='project' OR json_extract(info,'$.folder')=?1)",[self.folder.as_deref()],|r|r.get(0))?;
        let checkins = c["audit"]["enabled"] == true && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM jobs WHERE state='queued' AND phase='delegate' AND json_extract(info,'$.automatic')=1)",
            [], |r|r.get::<_,bool>(0))?;
        self.next_poll = std::time::Instant::now()
            + Duration::from_secs(future.unwrap_or(30).clamp(1, 30) as u64);
        let waiting_for_folder:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM jobs WHERE phase='project' AND state='queued' AND json_extract(info,'$.folder') IS NOT ?1)",[self.folder.as_deref()],|r|r.get(0))?;
        Ok(!self.standby && future.is_none() && !checkins && !waiting_for_folder)
    }
}

pub(crate) fn run(
    root: PathBuf,
    create: bool,
    rx: Receiver<V>,
    publish: &impl Fn(V) -> Result<()>,
) -> Result<()> {
    let mut room = Room::open(root, create)?;
    let mut worker: Option<Link> = None;
    let mut status = String::from("Disconnected");
    let mut local = match LocalTeam::reconnect(&room) {
        Ok(team) => team,
        Err(error) => {
            status = format!("Reconnect folder · {error:#}");
            None
        }
    };
    let mut checking: Option<checks::Pending> = None;
    let mut lab: Option<super::team::Run> = None;
    let mut refresh = true;
    let mut seen = -1;
    let mut next_check = std::time::Instant::now();
    loop {
        if checking.as_ref().is_some_and(checks::Pending::ready)
            && let Some(job) = checking.take()
        {
            let message = match job.finish(&room) {
                Ok(data) => json!({"type":"files","data":data,"stream":room.stream}),
                Err(e) => json!({"type":"refused","text":format!("{e:#}")}),
            };
            publish(message)?;
        }
        if let Some(run) = lab.as_mut()
            && run.tick(&room.data, publish)?
        {
            lab = None;
            refresh = true;
        }
        if lab.is_none() && next_check <= std::time::Instant::now() {
            refresh |= scheduler::checkin(&mut room.data.db)?;
            next_check = std::time::Instant::now() + Duration::from_secs(30);
        }
        if let Some(team) = local.as_mut() {
            let before = (team.used, team.active.len(), room.data.db.total_changes());
            match team.tick(&mut room) {
                Ok(true) => {
                    room.data.db.execute("DELETE FROM local_queue", [])?;
                    status = format!("Local queue finished • {} turns", team.used);
                    local = None;
                    refresh = true;
                }
                Ok(false) => {
                    refresh |=
                        before != (team.used, team.active.len(), room.data.db.total_changes())
                }
                Err(e) => {
                    let detail = format!("Local queue retrying. {e:#}");
                    if status != detail {
                        status = detail;
                        publish(json!({"type":"room_error","text":status}))?;
                    }
                    refresh = true;
                }
            }
        }
        if let Some(link) = worker.as_mut() {
            let before = link.status.clone();
            match link.tick(&mut room) {
                Ok(true) => {
                    status = format!("Session closed • {} turns", link.seq);
                    worker = None;
                    refresh = true;
                }
                Ok(false) => refresh |= link.status != before,
                Err(e) => {
                    status = format!("Session stopped. {e:#}");
                    if !link.key.is_empty() {
                        scheduler::failure(&mut room.data.db, &link.key, &status)?;
                    }
                    worker = None;
                    publish(json!({"type":"room_error","text":status}))?;
                    refresh = true;
                }
            }
        }
        match agent::flush_reads(&room.catalog.db, &room.id, &mut room.data.db) {
            Ok(n) => refresh |= n > 0,
            Err(e) => {
                let detail = format!("Read receipts are pending. {e:#}");
                if status != detail {
                    status = detail;
                    publish(json!({"type":"room_error","text":status}))?;
                }
            }
        }
        let rev = room.data.revision()?;
        if refresh || rev != seen {
            #[cfg(windows)]
            if lab.is_none() && checking.is_none()
                && local.as_ref().is_none_or(|t| t.active.is_empty())
                && worker.as_ref().is_none_or(|link| link.key.is_empty())
                && !paused(&room.data.db)?
            {
                match release::deploy::launch(&room.data.db) {
                    Ok(true) => {
                        publish(json!({"type":"install_release"}))?;
                        return Ok(());
                    }
                    Ok(false) => {}
                    Err(e) => publish(json!({"type":"room_error","text":format!("{e:#}")}))?,
                }
            }
            let state = worker
                .as_ref()
                .map(Link::receipt)
                .or_else(|| local.as_ref().map(LocalTeam::receipt))
                .unwrap_or_else(|| json!({"status":status}));
            room.present(publish, state)?;
            seen = rev;
            refresh = false;
        }
        let wait = if lab.is_some() || checking.is_some() {
            Duration::from_millis(120)
        } else if let Some(team) = &local {
            team.next_poll
                .min(next_check)
                .saturating_duration_since(std::time::Instant::now())
        } else if let Some(link) = &worker {
            link.next_poll
                .saturating_duration_since(std::time::Instant::now())
                .max(Duration::from_millis(120))
        } else {
            next_check.saturating_duration_since(std::time::Instant::now())
        };
        let input = match rx.recv_timeout(wait) {
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Ok(v) => v,
        };
        let a = text(&input, "action");
        let op = text(&input, "op");
        if a == "project_check" {
            match checks::Pending::start(&room, &input) {
                Ok(job) => checking = Some(job),
                Err(e) => publish(json!({"type":"refused","text":format!("{e:#}")}))?,
            }
            continue;
        }
        if a == "pause" && checking.take().is_some() {
            publish(json!({"type":"refused","text":"Local tests stopped"}))?;
        }
        if a == "resource" {
            let response = (|| -> Result<V> {
                ensure!(
                    input["stream"] == room.stream && input["room"] == room.id,
                    "Choose this project again"
                );
                let b = &input["body"];
                match op {
                    "devices" => Ok(providers::devices()),
                    "journal" => view::journal(&room.data.db, b),
                    "message" => view::message(&room.data.db, b),
                    "page_messages" => view::page_messages(&room.data.db, b),
                    "preview" => materials::preview(text(b, "path")),
                    "open" => {
                        let post = b["post"].as_i64().context("Choose a message")?;
                        ensure!(!room.data.db.query_row("SELECT EXISTS(SELECT 1 FROM posts p JOIN panel_turns t ON t.task=p.task WHERE p.id=?1 AND t.visible=0)",[post],|r|r.get::<_,bool>(0))?,"Attachment sealed until reveal");
                        materials::get(&room.data.db, post)
                    }
                    "backup" | "restore" => {
                        ensure!(
                            lab.is_none()
                                && checking.is_none()
                                && worker.is_none()
                                && local.is_none()
                                && paused(&room.data.db)?,
                            "Stop the team before copying a room"
                        );
                        backup::copy(&room, op, text(b, "path"))
                    }
                    _ => bail!("Unknown file action"),
                }
            })();
            publish(match response {
                Ok(data) => json!({"type":"resource","op":op,"stream":room.stream,"data":data}),
                Err(e) => json!({"type":"refused","text":format!("{e:#}")}),
            })?;
            continue;
        }
        if a == "files" {
            let event = match room.file_query(&input) {
                Ok(data) => json!({"type":"files","data":data,"stream":room.stream}),
                Err(e) => json!({"type":"refused","text":format!("{e:#}")}),
            };
            publish(event)?;
            continue;
        }
        if a == "trail" {
            if input["stream"] == room.stream {
                let id = text(&input, "task_id");
                let run = room
                    .data
                    .run_view(id)
                    .unwrap_or_else(|_| json!({"invalid":true}));
                publish(
                    json!({"type":"trail","stream":room.stream,"task_id":id,"data":room.data.task_history(id)?,"run":run}),
                )?;
            }
            continue;
        }
        if a == "composing" {
            continue;
        }
        if matches!(a, "refresh" | "management") {
            refresh = true;
            continue;
        }
        let result = (|| -> Result<String> {
            if a == "team_start" {
                ensure!(
                    lab.is_none()
                        && worker.is_none()
                        && local.is_none()
                        && input["room"] == room.id
                        && input["stream"] == room.stream
                        && input["rev"] == rev,
                    "Stop the current worker or reopen this task"
                );
                let c = config(&room.data.db)?;
                ensure!(
                    providers::NAMES.into_iter().all(|name| enabled(&c, name))
                        && !matches!(
                            scheduler::task_turns(&room.data.db, &c, text(&input, "task_id"))?,
                            1..=5
                        ),
                    "Enable all three providers and allow six turns for a lab"
                );
                let id = text(&input, "task_id");
                ensure!(
                    files::load(&room.data.db, id)?.is_none(),
                    "File tasks use the project review workflow"
                );
                let name = text(&input, "project");
                ensure!(
                    !name.is_empty() && input["paired"] == true,
                    "Choose a paired lab"
                );
                let path = room.root.join(format!("project-{}.zcwork", room.id));
                lab = Some(super::team::Run::start(
                    &mut room.data,
                    &path,
                    rev,
                    id,
                    true,
                    Some(name.to_owned()),
                    &input["entry"],
                )?);
                return Ok(id.to_owned());
            }
            if lab.is_some() && a == "control" {
                ensure!(
                    !matches!(op, "project_switch" | "connect" | "limits" | "stop"),
                    "Stop the lab before changing its session"
                );
            }
            if a == "control" && op == "connect" {
                ensure!(
                    input["room"] == room.id
                        && input["stream"] == room.stream
                        && input["rev"] == rev,
                    "Stale project"
                );
                ensure!(
                    local.is_none() && worker.is_none() && !paused(&room.data.db)?,
                    "Resume the room or disconnect the current worker first"
                );
                let standby = input["body"]["standby"] == true;
                ensure!(
                    standby
                        || room.data.db.query_row(
                            "SELECT EXISTS(SELECT 1 FROM jobs WHERE state='queued')",
                            [],
                            |r| r.get::<_, bool>(0)
                        )?,
                    "Mark work ready before connecting"
                );
                if input["body"]["paired"] == true || input["body"]["invite"].is_string() {
                    room.data.db.execute("DELETE FROM local_queue", [])?;
                    worker = Some(Link::begin(
                        input["body"]["paired"] == true,
                        standby,
                        input["body"]["invite"].as_str().map(str::to_owned),
                    )?);
                } else {
                    let team = LocalTeam::connect(&room, &input["body"])?;
                    team.remember(&room)?;
                    local = Some(team);
                }
                return Ok(String::new());
            }
            let reconnect = a == "control"
                && op == "repository"
                && input["body"]["forget"] != true
                && local.as_ref().is_some_and(|t| t.active.is_empty());
            if a == "control"
                && op == "project_switch"
                && local.as_ref().is_some_and(|t| t.active.is_empty())
            {
                room.data.db.execute("DELETE FROM local_queue", [])?;
                local = None;
            }
            if a == "control" && op == "project_switch" {
                ensure!(
                    worker.is_none() && local.is_none(),
                    "Pause the team before switching"
                );
            }
            if a == "control"
                && op == "repository"
                && !reconnect
                && local.as_ref().is_some_and(|t| t.folder.is_some())
            {
                ensure!(
                    input["body"]["forget"] == true,
                    "Stop the folder session before switching repositories"
                );
            }
            let launch = if starts_team(&input) && local.is_none() && worker.is_none() {
                Some(LocalTeam::connect(&room, &json!({"standby":true}))?)
            } else {
                None
            };
            let id = room.command(&input)?;
            if reconnect {
                let standby = local.as_ref().is_some_and(|t| t.standby);
                let team = LocalTeam::connect(&room, &json!({"standby":standby}))?;
                team.remember(&room)?;
                local = Some(team);
            }
            if let Some(team) = launch {
                team.remember(&room)?;
                local = Some(team);
            }
            if let Some(team) = local.as_mut() {
                team.next_poll = std::time::Instant::now();
            }
            if a == "control" && matches!(op, "project_switch" | "lead") {
                next_check = std::time::Instant::now();
            }
            if a == "control" && op == "project_switch" {
                status = "Disconnected".into();
            }
            if let Some(link) = worker.as_mut() {
                link.next_poll = std::time::Instant::now();
            }
            if a == "pause"
                || a == "control"
                    && op == "stop"
                    && worker.as_ref().is_some_and(|link| {
                        !link.key.is_empty()
                            && room
                                .data
                                .db
                                .query_row(
                                    "SELECT NOT EXISTS(SELECT 1 FROM jobs WHERE token=?1)",
                                    [&link.key],
                                    |r| r.get::<_, bool>(0),
                                )
                                .unwrap_or(true)
                    })
            {
                local = None;
                worker = None;
                status = "Stopped".into();
            }
            Ok(id)
        })();
        let event = match result {
            Ok(_) if a == "control" => json!({"type":"control_saved","op":op}),
            Ok(id) => json!({"type":"saved","id":id,"action":a,"request_id":input["request_id"]}),
            Err(e) => json!({"type":"refused","text":format!("{e:#}")}),
        };
        publish(event)?;
        refresh = true;
    }
}
