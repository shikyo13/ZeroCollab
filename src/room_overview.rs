//! What a project shows of itself from outside: whether its team is running,
//! who is at work, how far it is and what waits for the owner. Home reads the
//! same facts of the open project, so a tile and Home always agree.
use super::*;

/// The turn `who` is working on.
pub(super) fn turn<'a>(jobs: &'a [V], who: &str) -> Option<&'a V> {
    jobs.iter()
        .find(|j| j["agent"] == *who && j["state"] == "running")
}

/// The condition for work `w` that is on the board: neither put away nor a
/// message, be it from the chat or between teammates. An older project may lack
/// one of these lists.
pub(super) fn on_board(db: &Connection) -> Result<String> {
    let mut sql = String::from("1");
    for list in [
        "chat_dispatch",
        "between_teammates",
        "deleted_cards",
        "archived_cards",
    ] {
        if known(db, list)? {
            sql += &format!(" AND NOT EXISTS(SELECT 1 FROM {list} l WHERE l.task=w.id)");
        }
    }
    Ok(sql)
}

/// Whether a project has this list, in its file or recalled for this connection.
pub(super) fn known(db: &Connection, list: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM (SELECT type,name FROM main.sqlite_schema UNION ALL SELECT type,name FROM temp.sqlite_schema)
         WHERE type IN ('table','view') AND name=?1)",
        [list],
        |r| r.get(0),
    )?)
}

/// The part of a project's running state that its tile needs.
fn facts(db: &Connection) -> Result<V> {
    let c = config(db)?;
    let jobs = view::rows(
        db,
        "SELECT json_object('agent',j.actor,'state',j.state,'task_id',j.task,'title',w.title)
         FROM jobs j JOIN work w ON w.id=j.task ORDER BY (j.state='running') DESC,w.priority,j.due",
    )?;
    let team = c["agents"].as_object().context("Bad team")?;
    let runs: Vec<&V> = team.keys().filter_map(|who| turn(&jobs, who)).collect();
    let (total, done): (i64, i64) = db.query_row(
        &format!(
            "SELECT count(*),count(*) FILTER(WHERE w.status='done') FROM work w WHERE {}",
            on_board(db)?
        ),
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(
        json!({"paused":paused(db)?,"members":team.len(),"looks":c["looks"],"runs":runs,"jobs":jobs,
        "waiting":waiting::list(db)?,"done":done,"total":total}),
    )
}

/// The facts of a project whose team is not connected. It is only read, so
/// looking at the projects never changes one that is closed.
fn closed(root: &Path, id: &str) -> Result<V> {
    ensure!(valid_key(id), "Unknown project ID");
    let db = Connection::open_with_flags(
        root.join(format!("project-{id}.zcwork")),
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.busy_timeout(Duration::from_millis(200))?;
    db.execute_batch("PRAGMA trusted_schema=OFF")?;
    waiting::recall(&db)?;
    facts(&db)
}

impl Room {
    /// Every project that is not archived, the one opened last first.
    pub(super) fn overview(&self) -> Result<V> {
        let mut projects = view::rows(
            &self.catalog.db,
            "SELECT json_object('id',p.id,'name',p.name,'path',p.path)
             FROM projects p LEFT JOIN opened_projects o ON o.project=p.id
             WHERE p.archived=0 ORDER BY o.at IS NULL,o.at DESC,p.name",
        )?;
        for project in &mut projects {
            let id = text(project, "id").to_owned();
            let live = if id == self.id {
                Some((&self.data, &self.workers))
            } else {
                self.background
                    .iter()
                    .find(|p| p.id == id)
                    .map(|p| (&p.data, &p.workers))
            };
            let read = match live {
                Some((data, _)) => facts(&data.db),
                None => closed(&self.root, &id),
            };
            match read {
                Ok(facts) => {
                    for (name, value) in facts.as_object().into_iter().flatten() {
                        project[name] = value.clone();
                    }
                }
                Err(e) => project["error"] = json!(format!("{e:#}")),
            }
            project["link"] = json!(live.map(|(_, workers)| workers.link()));
        }
        Ok(json!({"projects":projects}))
    }
}
