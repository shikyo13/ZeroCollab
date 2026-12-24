//! The release grant and installation history belong to the desktop, outside
//! project backups. Only the owner command can change the grant.
use super::*;

#[path = "release_deploy.rs"]
pub mod deploy;
#[path = "release_package.rs"]
mod package;
#[path = "release_windows.rs"]
mod windows;

fn project_key(db: &Connection) -> Result<String> {
    Ok(Path::new(db.path().context("Missing project path")?)
        .canonicalize()?
        .to_string_lossy()
        .into_owned())
}

fn root_for(db: &Connection) -> Result<PathBuf> {
    if cfg!(test) {
        return Ok(Path::new(db.path().context("Missing project")?).with_file_name("Releases"));
    }
    Ok(
        crate::data_root(std::env::var_os("LOCALAPPDATA").context("Missing user profile")?)
            .join("Releases"),
    )
}

struct Store {
    root: PathBuf,
    db: Connection,
    project: String,
}

impl Store {
    fn open(project: &Connection) -> Result<Self> {
        let root = root_for(project)?;
        fs::create_dir_all(&root)?;
        let db = Connection::open(root.join("updates.sqlite"))?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS authority(id INTEGER PRIMARY KEY CHECK(id=1),project TEXT,manager TEXT,engine TEXT,generation INTEGER);
        INSERT OR IGNORE INTO authority VALUES(1,'','','',0);
        CREATE TABLE IF NOT EXISTS entries(id TEXT PRIMARY KEY,project TEXT NOT NULL,kind TEXT NOT NULL,state TEXT NOT NULL,record TEXT NOT NULL,created REAL DEFAULT(unixepoch('subsec')));
        CREATE UNIQUE INDEX IF NOT EXISTS deploy_once ON entries(project,json_extract(record,'$.key')) WHERE kind='deployment';
        CREATE UNIQUE INDEX IF NOT EXISTS single_install ON entries(kind) WHERE kind='deployment' AND state IN ('queued','launching','installing');")?;
        Ok(Self {
            db,
            root,
            project: project_key(project)?,
        })
    }

    fn grant(&self) -> Result<(String, String, i64)> {
        Ok(self.db.query_row(
            "SELECT iif(project=?1,manager,''),engine,generation FROM authority WHERE id=1",
            [&self.project],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?)
    }

    fn authorize(&self, db: &Connection, actor: &str, manager: bool) -> Result<i64> {
        let c = config(db)?;
        ensure!(
            !paused(db)? && enabled(&c, actor) && c["agents"][actor]["archived"] != true,
            "Stopped by the owner"
        );
        let (assigned, engine, generation) = self.grant()?;
        ensure!(
            !manager || (actor == assigned && c["agents"][actor]["engine"] == engine),
            "Only the assigned ZeroCollab release manager can do this"
        );
        Ok(generation)
    }

    fn insert(&self, kind: &str, state: &str, mut record: V) -> Result<V> {
        let id = nonce()?;
        record["id"] = json!(id);
        record[match kind {
            "check" => "check_id",
            "release" => "release_id",
            "deployment" => "deployment_id",
            "handoff" => "handoff_id",
            _ => "id",
        }] = json!(id);
        record["kind"] = json!(kind);
        self.db.execute(
            "INSERT INTO entries(id,project,kind,state,record) VALUES(?1,?2,?3,?4,?5)",
            params![id, self.project, kind, state, record.to_string()],
        )?;
        record["state"] = json!(state);
        Ok(record)
    }

    fn change(&self, record: &V, state: &str, extra: V) -> Result<V> {
        let id = text(record, "id");
        ensure!(self.db.execute("UPDATE entries SET state=?1,record=json_patch(record,?2) WHERE id=?3 AND project=?4 AND state=?5",
            params![state,extra.to_string(),id,self.project,text(record,"state")])?==1,"Release state changed. Read status.");
        self.get(id, "")
    }

    fn get(&self, id: &str, kind: &str) -> Result<V> {
        let s:String=self.db.query_row("SELECT json_set(record,'$.state',state) FROM entries WHERE id=?1 AND project=?2 AND (?3='' OR kind=?3)",params![id,self.project,kind],|r|r.get(0)).optional()?.context("Unknown release record")?;
        Ok(serde_json::from_str(&s)?)
    }

    fn listing(&self, action: &str) -> Result<V> {
        let mut q=self.db.prepare("SELECT json_set(json_remove(record,'$.output'),'$.state',state,'$.created',created) FROM entries
        WHERE project=?1 AND (?2='status' OR (?2='list' AND kind='release') OR (?2='intake' AND kind IN ('check','handoff') AND state!='archived')) ORDER BY rowid DESC")?;
        let mut rows = q.query(params![self.project, action])?;
        let mut list = vec![];
        while let Some(row) = rows.next()? {
            list.push(serde_json::from_str::<V>(&row.get::<_, String>(0)?)?);
        }
        let mut answer = json!({"manager":self.grant()?.0,"entries":list});
        if action == "status" {
            match package::installed(&self.root, false) {
                Ok(current) => answer["installed"] = current,
                Err(e) => answer["installation_error"] = json!(format!("{e:#}")),
            }
        }
        Ok(answer)
    }

    fn staged(&self, args: &V) -> Result<V> {
        let item = self.get(text(args, "release_id"), "release")?;
        ensure!(
            item["manifest_sha"].is_string() && item["manifest_sha"] == args["manifest_sha"],
            "Release fingerprint does not match"
        );
        Ok(item)
    }

    fn intake(&self, actor: &str, args: &V) -> Result<V> {
        match text(args, "action") {
            "archive" => {
                let check = self.get(text(args, "check_id"), "check")?;
                ensure!(check["state"] != "running", "Check is running");
                self.change(&check, "archived", json!({"outcome":check["state"]}))
            }
            "handoff" => {
                let check = self.get(text(args, "check_id"), "check")?;
                ensure!(check["state"] == "passed", "The change has not passed");
                self.insert(
                    "handoff",
                    "open",
                    json!({"by":actor,"check_id":check["id"],"commit":check["commit"]}),
                )
            }
            "disposition" => {
                let handoff = self.get(text(args, "handoff_id"), "handoff")?;
                let state = text(args, "disposition");
                ensure!(
                    matches!(state, "open" | "deferred" | "dropped")
                        && !text(args, "reason").is_empty(),
                    "Choose a disposition and give a reason"
                );
                self.change(
                    &handoff,
                    state,
                    json!({"by":actor,"reason":args["reason"],"target":args["target"]}),
                )
            }
            _ => bail!("Unknown intake action"),
        }
    }

    fn build(&self, project: &Connection, actor: &str, args: &V, stop: &AtomicBool) -> Result<V> {
        let check = args["action"] == "check";
        package::reviewed(project, actor, args, check)?;
        for dep in args["dependencies"].as_array().into_iter().flatten() {
            let item = self.get(dep.as_str().context("Expected a dependency ID")?, "")?;
            ensure!(
                (item["kind"] == "check"
                    && (item["state"] == "passed" || item["outcome"] == "passed"))
                    || (item["kind"] == "release" && item["manifest_sha"].is_string()),
                "Unmet release dependency {dep}"
            );
        }
        let mut details = args.clone();
        details["by"] = json!(actor);
        for task in details["shipped_tasks"]
            .as_array_mut()
            .into_iter()
            .flatten()
        {
            let owner: String = project.query_row(
                "SELECT owner FROM work WHERE id=?1",
                [text(task, "task_id")],
                |r| r.get(0),
            )?;
            task["owner"] = json!(owner);
        }
        let record = self.insert(if check { "check" } else { "release" }, "running", details)?;
        let result = package::build(project, &self.root, args, stop).and_then(|out| {
            ensure!(!stop.load(Ordering::Acquire), "Release stopped");
            package::reviewed(project, actor, args, check)?;
            Ok(out)
        });
        match result {
            Ok(out) if check => self.change(&record, "passed", json!({"output":out})),
            Ok(out) => self.change(&record, "staged", out),
            Err(e) => {
                self.change(&record, "failed", json!({"error":format!("{e:#}")}))?;
                Err(e)
            }
        }
    }
}

pub(super) fn manager(db: &Connection) -> Result<String> {
    if !root_for(db)?.join("updates.sqlite").is_file() {
        return Ok(String::new());
    }
    let (agent, engine, _) = Store::open(db)?.grant()?;
    let c = config(db)?;
    Ok(if c["agents"][&agent]["engine"] == engine {
        agent
    } else {
        String::new()
    })
}

pub(super) fn assign(db: &Connection, c: &V, agent: &str) -> Result<()> {
    let store = Store::open(db)?;
    let engine = text(&c["agents"][agent], "engine");
    ensure!(
        agent.is_empty() || !engine.is_empty() && c["agents"][agent]["archived"] != true,
        "Choose a member of this team"
    );
    let tx = store.db.unchecked_transaction()?;
    tx.execute(
        "UPDATE authority SET project=?1,manager=?2,engine=?3,generation=generation+1 WHERE id=1",
        params![store.project, agent, engine],
    )?;
    tx.execute("UPDATE entries SET state='cancelled' WHERE state IN ('queued','launching') AND kind='deployment'",[])?;
    tx.commit()?;
    Ok(())
}

/// The right to release ends when its holder leaves the project.
pub(super) fn revoke(db: &Connection, c: &V, agent: &str) -> Result<()> {
    if root_for(db)?.join("updates.sqlite").is_file() && Store::open(db)?.grant()?.0 == agent {
        assign(db, c, "")?;
    }
    Ok(())
}

pub(super) fn stop(db: &Connection, actor: &str) -> Result<()> {
    if !root_for(db)?.join("updates.sqlite").is_file() {
        return Ok(());
    }
    let store = Store::open(db)?;
    let tx = store.db.unchecked_transaction()?;
    if tx.execute(
        "UPDATE authority SET generation=generation+1 WHERE project=?1 AND (?2='' OR manager=?2)",
        params![store.project, actor],
    )? != 0
    {
        tx.execute("UPDATE entries SET state='cancelled' WHERE state IN ('queued','launching') AND kind='deployment' AND project=?1",[&store.project])?;
    }
    tx.commit()?;
    Ok(())
}

// A package operation may outlive an individual tool call. Follow the live
// turn and grant without holding a project transaction during compilation.
fn supervised(
    store: &Store,
    project: &Connection,
    key: &str,
    actor: &str,
    generation: i64,
    args: &V,
) -> Result<V> {
    const STOP_CHECK: Duration = Duration::from_millis(200);
    let stop = AtomicBool::new(false);
    let done = AtomicBool::new(false);
    let manager = args["action"] != "check";
    let path = store.project.clone();
    thread::scope(|scope| -> Result<V> {
        let monitor = scope.spawn(|| {
            let watch = || -> Result<()> {
                let db = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
                let observer = Store::open(&db)?;
                while !done.load(Ordering::Acquire) {
                    ensure!(
                        db.query_row(
                            "SELECT EXISTS(SELECT 1 FROM jobs WHERE token=?1 AND state='running')",
                            [key],
                            |r| r.get::<_, bool>(0)
                        )?,
                        "Turn stopped"
                    );
                    let current = observer.authorize(&db, actor, manager)?;
                    ensure!(
                        !manager || current == generation,
                        "Release permission changed"
                    );
                    thread::park_timeout(STOP_CHECK);
                }
                Ok(())
            };
            if watch().is_err() {
                stop.store(true, Ordering::Release);
            }
        });
        let result = if args["action"] == "rehearse" {
            (|| {
                let record = store.staged(args)?;
                let report = package::rehearse(&store.root, &record, &stop)?;
                store.change(&record, "rehearsed", json!({"rehearsal":report}))
            })()
        } else {
            store.build(project, actor, args, &stop)
        };
        done.store(true, Ordering::Release);
        monitor.thread().unpark();
        monitor
            .join()
            .map_err(|_| anyhow::anyhow!("Release monitor failed"))?;
        result
    })
}

pub(super) fn tool(db: &Connection, key: &str, actor: &str, args: &V) -> Result<V> {
    let store = Store::open(db)?;
    let action = text(args, "action");
    let manager = !matches!(action, "status" | "intake" | "check");
    let generation = store.authorize(db, actor, manager)?;
    match action {
        "status" if !text(args, "id").is_empty() => store.get(text(args, "id"), ""),
        "status" | "intake" | "list" => store.listing(action),
        "archive" | "handoff" | "disposition" => store.intake(actor, args),
        "check" | "stage" | "rehearse" => supervised(&store, db, key, actor, generation, args),
        "request" | "rollback" => deploy::queue(&store, db, actor, generation, args),
        "verify" => deploy::verify(&store, args),
        _ => bail!("Unknown release action"),
    }
}
