//! A native workspace has its own application id. Legacy room.db files are
//! read through the archive reader or the owning host, never opened for writes.
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, path::Path, time::Duration};

#[path = "room.rs"]
pub mod room;
#[path = "team.rs"]
pub(crate) mod team;

const APP_ID: i64 = 0x5a434e31;
const SCHEMA: &str = r#"
CREATE TABLE control(singleton INTEGER PRIMARY KEY CHECK(singleton=1),revision INTEGER NOT NULL,paused INTEGER NOT NULL);
INSERT INTO control VALUES(1,0,0);
CREATE TABLE work(
  id TEXT PRIMARY KEY,title TEXT NOT NULL,owner TEXT NOT NULL COLLATE NOCASE,status TEXT NOT NULL,
  details TEXT NOT NULL,next TEXT NOT NULL,priority INTEGER NOT NULL,
  changed INTEGER NOT NULL,updated REAL NOT NULL,submitted TEXT,reviewer TEXT,approved TEXT,
  CHECK(status IN ('open','working','blocked','review','done')),CHECK(priority BETWEEN 1 AND 5)
);
CREATE UNIQUE INDEX active_owner ON work(owner) WHERE status='working' AND owner!='';
CREATE INDEX board_order ON work(status,priority,changed DESC);
CREATE TABLE edge(task TEXT REFERENCES work(id),dependency TEXT REFERENCES work(id),PRIMARY KEY(task,dependency),CHECK(task!=dependency));
CREATE INDEX inverse_edge ON edge(dependency,task);
CREATE TABLE scope(task TEXT REFERENCES work(id),path TEXT,PRIMARY KEY(task,path));
CREATE TABLE history(id INTEGER PRIMARY KEY,task TEXT,actor TEXT NOT NULL,kind TEXT NOT NULL,body TEXT NOT NULL,created REAL NOT NULL);
CREATE INDEX trail ON history(task,id DESC);
CREATE TABLE claims(task TEXT PRIMARY KEY REFERENCES work(id),generation TEXT UNIQUE NOT NULL,expires INTEGER NOT NULL);
CREATE TABLE handoff(task TEXT PRIMARY KEY REFERENCES work(id),recipient TEXT NOT NULL);
PRAGMA application_id=1514360369;
PRAGMA user_version=1;
"#;

pub fn nonce() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("OS randomness unavailable"))?;
    Ok(format!("{:032x}", u128::from_le_bytes(bytes)))
}

fn text<'a>(data: &'a V, field: &str) -> &'a str {
    data[field].as_str().unwrap_or_default().trim()
}
fn submission_matches(digest: Option<&str>, body: Option<&str>) -> bool {
    matches!((digest,body),(Some(expected),Some(note)) if !note.trim().is_empty() && expected==format!("{:x}",Sha256::digest(note.as_bytes())))
}
fn label(value: &str) -> Result<()> {
    ensure!(
        !value.is_empty()
            && value.len() <= 64
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
        "Use a short name with letters, numbers, underscores or hyphens"
    );
    Ok(())
}
fn strings(data: &V, key: &str) -> Result<Vec<String>> {
    if data.get(key).is_none_or(V::is_null) {
        return Ok(Vec::new());
    }
    let items = data[key].as_array().context("Expected a list")?;
    items
        .iter()
        .map(|s| Ok(s.as_str().context("Expected text")?.trim().to_owned()))
        .collect()
}
fn scope(path: &str) -> Result<String> {
    let normalized = path.replace('\\', "/").to_lowercase();
    ensure!(
        normalized
            .split('/')
            .all(|part| !matches!(part, "" | "." | "..")
                && !part.ends_with(['.', ' '])
                && !part
                    .chars()
                    .any(|c| c.is_control() || ":?*<>|\"".contains(c))),
        "Expected a relative file or folder path"
    );
    Ok(normalized)
}

pub struct Workspace {
    db: Connection,
}
impl Workspace {
    pub fn open(path: &Path) -> Result<Self> {
        let new = !path.try_exists()?;
        ensure!(
            path.extension().is_some_and(|x| x == "zcwork"),
            "Choose a .zcwork file"
        );
        if !new {
            ensure!(
                path.is_file() && !path.is_symlink(),
                "Expected a regular workspace file"
            );
        }
        let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        if new {
            flags |= OpenFlags::SQLITE_OPEN_CREATE;
        }
        let mut db = Connection::open_with_flags(path, flags)?;
        db.busy_timeout(Duration::from_secs(4))?;
        db.execute_batch(
            "PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON; PRAGMA synchronous=EXTRA",
        )?;
        {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let id: i64 = tx.pragma_query_value(None, "application_id", |row| row.get(0))?;
            if new && id == 0 {
                let count: i64 =
                    tx.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?;
                ensure!(count == 0, "Refusing to initialize an existing database");
                tx.execute_batch(SCHEMA)?;
            }
            let id: i64 = tx.pragma_query_value(None, "application_id", |row| row.get(0))?;
            let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
            ensure!(
                id == APP_ID && version == 1,
                "Unknown workspace format. No conversion attempted."
            );
            tx.commit()?;
        }
        db.set_prepared_statement_cache_capacity(48);
        Ok(Self { db })
    }

    /// A workspace that is never saved.
    fn in_memory() -> Result<Self> {
        let db = Connection::open_in_memory()?;
        db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON")?;
        db.execute_batch(SCHEMA)?;
        Ok(Self { db })
    }

    pub fn revision(&self) -> Result<i64> {
        Ok(self
            .db
            .prepare_cached("SELECT revision FROM control WHERE singleton=1")?
            .query_row([], |r| r.get(0))?)
    }
    /// Atomic publication. A user action is always bound to the revision the user saw.
    pub fn apply(&mut self, revision: i64, input: &V) -> Result<String> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id = Self::apply_in(&tx, revision, input)?;
        tx.commit()?;
        Ok(id)
    }
    fn apply_in(tx: &Connection, revision: i64, input: &V) -> Result<String> {
        let actual: i64 =
            tx.query_row("SELECT revision FROM control WHERE singleton=1", [], |r| {
                r.get(0)
            })?;
        ensure!(
            actual == revision || text(input, "action") == "pause",
            "The workspace changed. Review it and try again."
        );
        let kind = text(input, "action");
        let next = actual.checked_add(1).context("Revision overflow")?;
        let mut id = text(input, "task_id").to_string();
        let title = text(input, "title");
        let mut note = text(input, "update").to_string();
        let changed = "UPDATE work SET changed=?1,updated=unixepoch('subsec') WHERE id=?2";
        match kind {
            "pause" | "resume" => {
                tx.execute(
                    "UPDATE control SET paused=?1 WHERE singleton=1",
                    [kind == "pause"],
                )?;
                if kind == "pause" {
                    tx.execute("UPDATE work SET status='blocked',changed=?1,updated=unixepoch('subsec') WHERE owner='team' AND status='working' AND id IN (SELECT task FROM claims)",[next])?;
                    tx.execute("DELETE FROM claims", [])?;
                }
            }
            "team_stop" => {
                ensure!(tx.execute("UPDATE work SET status='blocked',changed=?1,updated=unixepoch('subsec') WHERE id=?2 AND owner='team' AND status='working'",params![next,id])?==1,"No active team on this task");
                tx.execute("DELETE FROM claims WHERE task=?1", [&id])?;
                note = "Team stopped. Earlier work is preserved.".into();
            }
            "message" => {
                ensure!(!note.is_empty(), "Enter a message");
                id.clear();
            }
            "create" => {
                ensure!(!title.is_empty(), "Enter a title");
                id = nonce()?[..12].to_owned();
                let owner = text(input, "owner");
                if !owner.is_empty() {
                    label(owner)?;
                }
                let priority = input["priority"].as_i64().unwrap_or(3);
                ensure!((1..=5).contains(&priority), "Choose priority 1 to 5");
                tx.prepare_cached("INSERT INTO work(id,title,owner,status,details,next,priority,changed,updated) VALUES(?1,?2,?3,'open',?4,?5,?6,?7,unixepoch('subsec'))")?
                    .execute(params![id,title,owner,text(input,"details"),text(input,"next_action"),priority,next])?;
                note = title.to_owned();
                replace_links(tx, &id, input)?;
            }
            "update" | "delegate" | "accept" | "submit" | "approve" | "revise" => {
                let (owner, status, submitted, reviewer, approved): (
                    String,
                    String,
                    Option<String>,
                    Option<String>,
                    Option<String>,
                ) = tx
                    .prepare_cached(
                        "SELECT owner,status,submitted,reviewer,approved FROM work WHERE id=?1",
                    )?
                    .query_row([&id], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
                    })
                    .optional()?
                    .context("Task no longer exists")?;
                ensure!(
                    status != "done",
                    "Completed work is immutable. Create a follow-up."
                );
                ensure!(
                    !(owner.eq_ignore_ascii_case("team")
                        && status == "working"
                        && tx.query_row(
                            "SELECT EXISTS(SELECT 1 FROM claims WHERE task=?1)",
                            [&id],
                            |r| r.get::<_, bool>(0)
                        )?),
                    "Stop the team before editing this task"
                );
                // Recheck the evidence inside the same write transaction. A
                // matching client digest cannot attest to a missing or changed note.
                if matches!(kind, "approve" | "revise") || text(input, "status") == "done" {
                    let (submission,actor,body):(i64,String,String)=tx.prepare_cached(
                        "SELECT id,actor,body FROM history WHERE task=?1 AND kind='submit' ORDER BY id DESC LIMIT 1"
                    )?.query_row([&id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.context("The original evidence is missing or changed")?;
                    ensure!(
                        submission_matches(submitted.as_deref(), Some(&body)),
                        "The original evidence is missing or changed"
                    );
                    // Team submissions follow a handoff in the same transaction.
                    // Quoted receipt text is ordinary evidence.
                    if kind != "revise"
                        && (actor == "team"
                            || (owner == "team"
                                && tx.query_row(
                                    "SELECT EXISTS(SELECT 1 FROM history WHERE task=?1 AND id=?2 AND kind='handoff')",
                                    params![id, submission - 1],
                                    |r| r.get::<_, bool>(0),
                                )?))
                    {
                        team::verify(tx, &id, submission, &body)
                            .context("Team evidence is incomplete or changed. Request changes.")?;
                    }
                }
                match kind {
                    "delegate" => {
                        let target = text(input, "owner");
                        label(target)?;
                        ensure!(
                            !target.eq_ignore_ascii_case(&owner)
                                && !owner.is_empty()
                                && status != "review",
                            "Choose another owner outside review"
                        );
                        tx.execute(
                            "INSERT OR REPLACE INTO handoff VALUES(?1,?2)",
                            params![id, target],
                        )?;
                        note = format!("{} offered to {}", owner, target);
                    }
                    "accept" => {
                        let target: String = tx
                            .query_row("SELECT recipient FROM handoff WHERE task=?1", [&id], |r| {
                                r.get(0)
                            })
                            .optional()?
                            .context("No pending handoff")?;
                        ensure!(target == text(input, "owner"), "Handoff changed");
                        tx.execute("UPDATE work SET owner=?1,status='open',submitted=NULL,reviewer=NULL,approved=NULL WHERE id=?2",params![target,id])?;
                        tx.execute("DELETE FROM handoff WHERE task=?1", [&id])?;
                        note = format!("Transferred to {target}");
                    }
                    "submit" => {
                        let who = text(input, "reviewer");
                        label(who)?;
                        ensure!(
                            status == "working"
                                && !owner.is_empty()
                                && !who.eq_ignore_ascii_case(&owner),
                            "A different reviewer must inspect active work"
                        );
                        ensure!(!note.is_empty(), "Record concrete evidence for review");
                        let copy = format!("{:x}", Sha256::digest(note.as_bytes()));
                        tx.execute("UPDATE work SET status='review',submitted=?1,reviewer=?2,approved=NULL WHERE id=?3",params![copy,who,id])?;
                        tx.execute("DELETE FROM handoff WHERE task=?1", [&id])?;
                    }
                    "approve" | "revise" => {
                        ensure!(
                            status == "review"
                                && submitted.as_deref() == Some(text(input, "digest"))
                                && reviewer.as_deref() == Some(text(input, "reviewer")),
                            "The evidence, reviewer or status changed"
                        );
                        ensure!(
                            !note.is_empty(),
                            "Record why this evidence was accepted or returned"
                        );
                        if kind == "approve" {
                            tx.execute("UPDATE work SET approved=submitted WHERE id=?1", [&id])?;
                        } else {
                            tx.execute("UPDATE work SET status='open',approved=NULL,reviewer=NULL,submitted=NULL WHERE id=?1",[&id])?;
                        }
                    }
                    _ => {
                        let mut brief_changed = false;
                        if input.get("title").is_some() || input.get("details").is_some() {
                            if input.get("title").is_some() {
                                ensure!(!title.is_empty(), "Enter a title");
                            }
                            let before: String = tx.query_row(
                                "SELECT title||char(10)||details FROM work WHERE id=?1",
                                [&id],
                                |r| r.get(0),
                            )?;
                            brief_changed=tx.execute("UPDATE work SET title=coalesce(?2,title),details=coalesce(?3,details) WHERE id=?1 AND (title!=coalesce(?2,title) OR details!=coalesce(?3,details))",
                                params![id,input["title"].as_str().map(str::trim),input["details"].as_str()])? != 0;
                            note = format!("Previous brief\n{before}\n{note}");
                        }
                        let change_owner = input.get("owner").is_some();
                        let new_owner = if change_owner {
                            text(input, "owner")
                        } else {
                            &owner
                        };
                        if !new_owner.is_empty() {
                            label(new_owner)?;
                        }
                        // A different assignment cannot inherit the old evidence or approval.
                        let desired = if brief_changed && status == "review" {
                            ensure!(
                                text(input, "status") != "done",
                                "The new brief needs fresh evidence"
                            );
                            "open"
                        } else if text(input, "status").is_empty() {
                            &status
                        } else {
                            text(input, "status")
                        };
                        ensure!(
                            matches!(desired, "open" | "working" | "blocked" | "done")
                                || (desired == "review" && status == "review"),
                            "Submit evidence before review"
                        );
                        let change = change_owner
                            || ["paths", "depends_on", "next_action"]
                                .iter()
                                .any(|k| input.get(*k).is_some());
                        if status == "review" && !brief_changed {
                            ensure!(!change, "Return for revision before changing reviewed work");
                        }
                        if desired == "done" {
                            ensure!(
                                status == "review" && submitted.is_some() && approved == submitted,
                                "The current evidence still needs approval"
                            );
                            let pending: bool = tx.query_row(
                                "SELECT EXISTS(SELECT 1 FROM handoff WHERE task=?1)",
                                [&id],
                                |r| r.get(0),
                            )?;
                            ensure!(!pending, "Complete the pending transfer first");
                        }
                        // The board also tracks work done by the owner without an agent.
                        if change_owner {
                            tx.execute("DELETE FROM handoff WHERE task=?1", [&id])?;
                        }
                        replace_links(tx, &id, input)?;
                        if let Some(level) = input.get("priority") {
                            let n = level
                                .as_i64()
                                .filter(|n| (1..=5).contains(n))
                                .context("Choose priority 1 to 5")?;
                            tx.execute("UPDATE work SET priority=?2 WHERE id=?1", params![id, n])?;
                        }
                        let next_step = input.get("next_action").and_then(V::as_str);
                        tx.prepare_cached(
                            "UPDATE work SET owner=?1,status=?2,next=coalesce(?3,next) WHERE id=?4",
                        )?
                        .execute(params![new_owner, desired, next_step, id])
                        .context("One working task per owner")?;
                        if desired != "review" && desired != "done" {
                            tx.execute("UPDATE work SET approved=NULL,reviewer=NULL,submitted=NULL WHERE id=?1",[&id])?;
                        }
                        if note.is_empty() {
                            note = format!("{desired}  {new_owner}");
                        }
                    }
                }
                tx.execute(changed, params![next, id])?;
                tx.execute("DELETE FROM claims WHERE task=?1", [&id])?;
            }
            _ => bail!("Unknown operation"),
        }
        if !id.is_empty() {
            check_dependencies(tx, &id)?;
            check_scopes(tx, &id)?;
        }
        record(tx, next, &id, "user", kind, &note)?;
        Ok(id)
    }

    pub fn snapshot(&mut self) -> Result<V> {
        self.project_after(-1)
    }

    /// A local commit writes one event and at most one task. A gap, a global
    /// control change, or outstanding time-dependent claims requires a full view.
    /// Read the task, links and event at the same SQLite snapshot.
    pub fn project_after(&mut self, base: i64) -> Result<V> {
        self.project_snapshot(base, false)
    }

    fn room_snapshot(&mut self) -> Result<V> {
        self.project_snapshot(-1, true)
    }

    fn project_snapshot(&mut self, base: i64, managed: bool) -> Result<V> {
        let tx = self.db.transaction()?;
        let (revision, paused): (i64, bool) = tx
            .prepare_cached("SELECT revision,paused FROM control")?
            .query_row([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let mut event = None;
        if base >= 0
            && base.checked_add(1) == Some(revision)
            && !tx
                .prepare_cached("SELECT EXISTS(SELECT 1 FROM claims)")?
                .query_row([], |r| r.get::<_, bool>(0))?
        {
            event = events(&tx, None, 1)?.pop().filter(|r| {
                r["id"] == revision
                    && matches!(
                        text(r, "kind"),
                        "create"
                            | "update"
                            | "delegate"
                            | "accept"
                            | "submit"
                            | "approve"
                            | "revise"
                            | "result"
                            | "message"
                    )
            });
        }
        let target = event.as_ref().map(|row| text(row, "task"));
        let mut tasks = Vec::new();
        if target != Some("") {
            macro_rules! task_query {
                ($suffix:literal)=>{concat!("SELECT w.id,title,owner,status,details,next,priority,changed,updated,submitted,reviewer,approved,h.recipient,EXISTS(SELECT 1 FROM claims c WHERE c.task=w.id AND c.expires>unixepoch()),CASE WHEN w.status='review' THEN (SELECT body FROM history WHERE task=w.id AND kind='submit' ORDER BY id DESC LIMIT 1) END FROM work w LEFT JOIN handoff h ON h.task=w.id",$suffix)}
            }
            let mut st = tx.prepare_cached(if target.is_some() {
                task_query!(" WHERE w.id=?1")
            } else if managed {
                task_query!(" WHERE NOT EXISTS(SELECT 1 FROM chat_dispatch q WHERE q.task=w.id) AND NOT EXISTS(SELECT 1 FROM between_teammates m WHERE m.task=w.id) AND NOT EXISTS(SELECT 1 FROM deleted_cards d WHERE d.task=w.id) ORDER BY priority,changed DESC")
            } else {
                task_query!(" ORDER BY priority,changed DESC")
            })?;
            let mut rows = st.query(rusqlite::params_from_iter(target))?;
            while let Some(r) = rows.next()? {
                let s = |i| r.get::<_, String>(i);
                let opt = |i| r.get::<_, Option<String>>(i);
                let submitted = opt(9)?;
                let evidence =
                    opt(14)?.filter(|body| submission_matches(submitted.as_deref(), Some(body)));
                tasks.push(json!({"id":s(0)?,"title":s(1)?,"owner":s(2)?,"status":s(3)?,"details":s(4)?,"next_action":s(5)?,
                    "priority":r.get::<_,i64>(6)?,"changed":r.get::<_,i64>(7)?,"updated":r.get::<_,f64>(8)?,
                    "submitted":submitted,"reviewer":opt(10)?,"approved":opt(11)?,"recipient":opt(12)?,"leased":r.get::<_,bool>(13)?,
                    "paths":[],"depends_on":[]}));
                if let Some(body) = evidence {
                    tasks.last_mut().expect("just added task")["evidence"] = V::String(body);
                }
            }
        }
        if let Some(id) = target {
            if !id.is_empty() {
                let task = tasks
                    .first_mut()
                    .context("Missing task for committed event")?;
                for (sql, key) in [
                    ("SELECT dependency FROM edge WHERE task=?1", "depends_on"),
                    ("SELECT path FROM scope WHERE task=?1", "paths"),
                ] {
                    let mut st = tx.prepare_cached(sql)?;
                    let mut rows = st.query([id])?;
                    while let Some(r) = rows.next()? {
                        task[key].as_array_mut().unwrap().push(V::String(r.get(0)?));
                    }
                }
            }
        } else {
            let index = tasks
                .iter()
                .enumerate()
                .map(|(i, t)| (t["id"].as_str().unwrap().to_owned(), i))
                .collect::<std::collections::HashMap<_, _>>();
            for (sql, key) in [
                ("SELECT task,dependency FROM edge", "depends_on"),
                ("SELECT task,path FROM scope", "paths"),
            ] {
                let mut st = tx.prepare_cached(sql)?;
                let mut rows = st.query([])?;
                while let Some(r) = rows.next()? {
                    let task: String = r.get(0)?;
                    // Messages between teammates can have links too, but no
                    // place on the board.
                    let Some(i) = index.get(&task) else {
                        ensure!(managed, "Orphaned link");
                        continue;
                    };
                    tasks[*i][key]
                        .as_array_mut()
                        .unwrap()
                        .push(V::String(r.get(1)?));
                }
            }
        }
        let mut state = json!({"rev":revision,"paused":paused});
        if let Some(event) = event {
            state["base"] = V::from(base);
            state["upsert"]["tasks"] = V::Array(tasks);
            state["local_event"] = event;
        } else {
            state["tasks"] = V::Array(tasks);
            state["events"] = V::Array(events(&tx, None, 100)?);
        }
        tx.commit()?;
        Ok(state)
    }

    /// Present the latest run for one task, or the most recently started team
    /// when no task is selected. No private input, answer key or pairing token
    /// is copied out of the database. A new claim never inherits old turns.
    pub fn run_view(&self, id: &str) -> Result<V> {
        let Some((start,task))=self.db.prepare_cached(
            "SELECT id,task FROM history WHERE kind='team' AND (?1='' OR task=?1) ORDER BY id DESC LIMIT 1"
        )?.query_row([id],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?))).optional()? else {return Ok(V::Null)};
        let mut stmt=self.db.prepare_cached("SELECT t.receipt,t.step,h.actor,t.run FROM history h JOIN team_receipts t ON t.event=h.id WHERE h.task=? AND h.id>? ORDER BY h.id")?;
        let mut rows = stmt.query(params![task, start])?;
        let mut data = json!({"id":task,"start":start});
        let mut turns = Vec::with_capacity(6);
        let mut head = String::new();
        while let Some(row) = rows.next()? {
            let text: String = row.get(0)?;
            let step: i64 = row.get(1)?;
            let actor: String = row.get(2)?;
            let run: String = row.get(3)?;
            ensure!(
                step == turns.len() as i64 + 1 && text.len() <= crate::providers::MAX_FRAME,
                "Invalid turn"
            );
            let mut r: V = serde_json::from_str(&text)?;
            let chain = r
                .as_object_mut()
                .and_then(|map| map.remove("chain"))
                .context("Missing receipt")?;
            if turns.is_empty() {
                head.clone_from(&run);
                data["run"] = json!(run);
                data["packet"] = r["packet"].clone();
                if let Some(first) = r["lab"].get("initial") {
                    let initial = crate::lab::summarize(first, &[], &first["baseline"])?;
                    data["initial"] = json!({"source":first["source"],"summary":initial,"project":first["project"],"cases":first["cases"]});
                }
            }
            ensure!(
                data["run"] == run
                    && r["parent"] == head
                    && chain == crate::providers::digest(&r.to_string())
                    && r["provider"] == actor
                    && r["step"] == step,
                "Run receipt changed"
            );
            head = chain.as_str().context("Missing checksum")?.into();
            let a = &r["report"];
            let lab = &r["lab"];
            turns.push(
                json!({"step":step,"actor":actor,"model":r["model"],"ms":r["ms"],"next":a["next"],
                "answer":a["answer"],"ask":a["ask"],"source":a["source"],"tests":a["tests"],
                "verdict":a["verdict"],"probe":a["probe"],"summary":lab["summary"],
                "build_ms":lab["result"]["build_ms"],"binary":lab["result"]["wasm_hash"]}),
            );
        }
        data["turns"] = V::Array(turns);
        data["chain"] = V::String(head);
        Ok(data)
    }

    pub fn task_history(&self, id: &str) -> Result<Vec<V>> {
        events(&self.db, Some(id), 64)
    }
}

/// A single-use grant. A worktree or prompt never supplies the actor name
/// on completion. It is resolved from this grant inside the transaction.
pub struct Grant {
    pub task: String,
    pub prompt: String,
    generation: String,
}
impl Workspace {
    pub fn acquire(&mut self, owner: &str, ttl: u32) -> Result<Option<Grant>> {
        label(owner)?;
        ensure!(
            !owner.eq_ignore_ascii_case("team"),
            "Use the team scheduler"
        );
        ensure!(
            (1..=3600).contains(&ttl),
            "Choose a lease of 1 to 3600 seconds"
        );
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let candidate: Option<(String, String, String, String)> = tx
            .prepare_cached(
                "SELECT w.id,w.title,w.details,w.next FROM work w
         WHERE (SELECT paused FROM control)=0 AND w.status='working' AND w.owner=?1 COLLATE BINARY
         AND NOT EXISTS (SELECT 1 FROM handoff h WHERE h.task=w.id)
         AND NOT EXISTS (SELECT 1 FROM claims c WHERE c.task=w.id AND c.expires>unixepoch())
         LIMIT 1",
            )?
            .query_row([owner], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .optional()?;
        let Some((task, title, details, step)) = candidate else {
            return Ok(None);
        };
        check_dependencies(&tx, &task)?;
        check_scopes(&tx, &task)?;
        let generation = nonce()?;
        tx.execute(
            "INSERT OR REPLACE INTO claims VALUES(?1,?2,unixepoch()+?3)",
            params![task, generation, ttl],
        )?;
        let revision: i64 = tx.query_row("SELECT revision+1 FROM control", [], |r| r.get(0))?;
        record(&tx, revision, &task, owner, "acquire", &title)?;
        let prompt = format!("{title}\n{step}\n{details}");
        tx.commit()?;
        Ok(Some(Grant {
            task,
            prompt,
            generation,
        }))
    }

    pub fn deliver(&mut self, grant: &Grant, answer: &str) -> Result<()> {
        ensure!(!answer.trim().is_empty(), "Provide a result");
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let actor: String = tx
            .query_row(
                "SELECT owner FROM claims JOIN work ON claims.task=work.id
           WHERE task=?1 AND generation=?2 AND expires>unixepoch() AND status='working'
           AND (SELECT paused FROM control)=0",
                params![grant.task, grant.generation],
                |r| r.get(0),
            )
            .optional()?
            .context("The grant expired or was withdrawn")?;
        let rev: i64 = tx.query_row("SELECT revision+1 FROM control", [], |r| r.get(0))?;
        tx.execute("DELETE FROM claims WHERE task=?1", [&grant.task])?;
        // Return to the user. A result is neither an approval nor authority to run again.
        tx.execute(
            "UPDATE work SET status='open',changed=?1,updated=unixepoch('subsec') WHERE id=?2",
            params![rev, grant.task],
        )?;
        record(&tx, rev, &grant.task, &actor, "result", answer)?;
        tx.commit()?;
        Ok(())
    }
}

fn events(db: &Connection, id: Option<&str>, limit: i64) -> Result<Vec<V>> {
    let room = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='panel_turns' AND type='table')",
        [],
        |r| r.get::<_, bool>(0),
    )?;
    let visible = if room {
        "AND NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=history.task AND t.visible=0)"
    } else {
        ""
    };
    let sql = format!(
        "SELECT id,task,actor,kind,CASE WHEN (?1 IS NULL AND length(body)>320 AND {room}) THEN substr(body,1,320)||'…' ELSE body END,created FROM history WHERE (?1 IS NULL OR task=?1) {visible} ORDER BY id DESC LIMIT ?2"
    );
    let mut st = db.prepare_cached(&sql)?;
    let mut rows = st.query(params![id, limit])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        out.push(json!({"id":r.get::<_,i64>(0)?,"task":r.get::<_,String>(1)?,"actor":r.get::<_,String>(2)?,
            "kind":r.get::<_,String>(3)?,"body":r.get::<_,String>(4)?,"created":r.get::<_,f64>(5)?}));
    }
    Ok(out)
}
fn record(db: &Connection, rev: i64, id: &str, actor: &str, kind: &str, body: &str) -> Result<()> {
    db.prepare_cached("INSERT INTO history VALUES(?1,?2,?3,?4,?5,unixepoch('subsec'))")?
        .execute(params![rev, id, actor, kind, body])?;
    db.prepare_cached("UPDATE control SET revision=?1 WHERE singleton=1")?
        .execute([rev])?;
    Ok(())
}
fn replace_links(db: &Connection, id: &str, input: &V) -> Result<()> {
    if input.get("depends_on").is_some() {
        db.execute("DELETE FROM edge WHERE task=?1", [id])?;
        for dep in strings(input, "depends_on")?
            .into_iter()
            .collect::<BTreeSet<_>>()
        {
            db.execute("INSERT INTO edge VALUES(?1,?2)", params![id, dep])
                .context("Missing prerequisite or self-dependency")?;
        }
        let circular:bool=db.query_row("WITH RECURSIVE reachable(x) AS (SELECT dependency FROM edge WHERE task=?1 UNION SELECT dependency FROM edge JOIN reachable ON task=x) SELECT EXISTS(SELECT 1 FROM reachable WHERE x=?1)",[id],|r|r.get(0))?;
        ensure!(!circular, "Circular prerequisite");
    }
    if input.get("paths").is_some() {
        db.execute("DELETE FROM scope WHERE task=?1", [id])?;
        for p in strings(input, "paths")? {
            db.execute("INSERT INTO scope VALUES(?1,?2)", params![id, scope(&p)?])?;
        }
    }
    Ok(())
}
fn check_dependencies(db: &Connection, id: &str) -> Result<()> {
    let valid:bool=db.prepare_cached("SELECT NOT EXISTS(SELECT 1 FROM edge e JOIN work w ON e.task=w.id JOIN work d ON d.id=e.dependency WHERE e.task=?1 AND w.status IN ('working','review','done') AND d.status!='done')")?.query_row([id],|r|r.get(0))?;
    ensure!(valid, "Finish the prerequisites first");
    Ok(())
}
fn check_scopes(db: &Connection, id: &str) -> Result<()> {
    let clash:Option<String>=db.prepare_cached("SELECT b.task FROM scope a JOIN scope b ON a.task!=b.task JOIN work l ON l.id=a.task JOIN work r ON r.id=b.task WHERE a.task=?1 AND l.status!='done' AND r.status!='done' AND l.owner!='' AND r.owner!='' AND (a.path=b.path OR instr(a.path,b.path||'/')=1 OR instr(b.path,a.path||'/')=1) LIMIT 1")?.query_row([id],|r|r.get(0)).optional()?;
    ensure!(
        clash.is_none(),
        "That path is already reserved by {}",
        clash.unwrap_or_default()
    );
    Ok(())
}
