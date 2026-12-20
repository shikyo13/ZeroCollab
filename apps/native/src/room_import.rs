//! Import inert project material. The old application remains the source for
//! its settings, authentication, thread identities and past execution rights.
use super::*;
pub(super) fn import(dst: &Connection, file: &str) -> Result<()> {
    ensure!(paused(dst)?, "Stop the project first");
    ensure!(!dst.query_row("SELECT EXISTS(SELECT 1 FROM work UNION ALL SELECT 1 FROM posts UNION ALL SELECT 1 FROM records)",[],|r|r.get::<_,bool>(0))?,"Open an empty, stopped project before importing");
    let path = Path::new(file);
    ensure!(
        path.is_absolute()
            && path.is_file()
            && !path.is_symlink()
            && path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("db")),
        "Choose an existing project .db file"
    );
    ensure!(
        path.metadata()?.len() <= 512 * 1024 * 1024,
        "This archive exceeds the 512 MiB import limit"
    );
    let src = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    src.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF; BEGIN")?;
    ensure!(src.query_row("SELECT count(*)=3 FROM sqlite_schema WHERE type='table' AND name IN ('section','rec','meta')",[],|r|r.get::<_,bool>(0))?,"Expected a ZeroCollab project database");
    let mut read=src.prepare("SELECT section,doc FROM rec WHERE section IN ('tasks','notes','decisions','spec','memory') ORDER BY ord,rowid")?;
    let mut rows = read.query([])?;
    let mut links = vec![];
    let mut size = 0usize;
    let mut entries = 0;
    while let Some(row) = rows.next()? {
        let section = row.get_ref(0)?.as_str()?;
        let raw = row.get_ref(1)?.as_str()?;
        size += raw.len();
        ensure!(
            size <= 64 * 1024 * 1024 && raw.len() <= 2 * 1024 * 1024,
            "Project material exceeds the import limits"
        );
        let doc: V = serde_json::from_str(raw)?;
        if section != "tasks" {
            let body = doc
                .as_str()
                .or_else(|| doc.get("text").and_then(V::as_str))
                .unwrap_or(raw);
            if body.trim().is_empty() {
                continue;
            }
            let kind = match section {
                "decisions" => "decision",
                "spec" => "spec",
                _ => "memory",
            };
            dst.execute("INSERT INTO records(kind,task,actor,recipient,body,ref,state) VALUES(?1,'','archive','',?2,'Imported','saved')",params![kind,body])?;
            entries += 1;
            continue;
        }
        let id = text(&doc, "id");
        let title = text(&doc, "title");
        label(id)?;
        let owner = text(&doc, "owner").trim_start_matches('@');
        if !owner.is_empty() {
            label(owner)?;
        }
        ensure!(
            !title.is_empty() && links.len() < 10000,
            "Task lacks a title or project exceeds 10000 tasks"
        );
        let prev = text(&doc, "status");
        let state = match prev {
            "open" | "planned" | "backlog" => "open",
            "done" | "completed" => "done",
            _ => "blocked",
        };
        let priority = doc["priority"].as_i64().unwrap_or(3);
        let stamp = doc["updated"].as_f64().unwrap_or(0.);
        dst.execute("INSERT INTO work(id,title,owner,status,details,next,priority,changed,updated) VALUES(?1,?2,?3,?4,?5,?6,?7,0,?8)",params![id,title,owner,state,text(&doc,"details"),text(&doc,"next_action"),priority,stamp])?;
        for tag in strings(&doc, "labels")? {
            dst.execute("INSERT OR IGNORE INTO tags VALUES(?1,?2)", params![id, tag])?;
        }
        for e in doc["updates"].as_array().into_iter().flatten() {
            let who = text(e, "by");
            let n = activity(
                dst,
                id,
                if who.is_empty() { "archive" } else { who },
                "imported_note",
                text(e, "text"),
            )?;
            if let Some(time) = e["time"].as_f64() {
                dst.execute(
                    "UPDATE history SET created=?1 WHERE id=?2",
                    params![time, n],
                )?;
            }
        }
        activity(
            dst,
            id,
            "archive",
            "imported",
            &format!("Original status {prev}. Imported without execution rights or new approval."),
        )?;
        dst.execute("UPDATE work SET updated=?1 WHERE id=?2", params![stamp, id])?;
        links.push(doc);
    }
    ensure!(
        !links.is_empty() || entries != 0,
        "No tasks or project notes were found"
    );
    for task in &links {
        replace_links(dst, text(task, "id"), task)?;
    }
    activity(
        dst,
        "",
        "archive",
        "imported",
        &format!(
            "{} tasks and {entries} notes copied. Review assignments before resuming.",
            links.len()
        ),
    )?;
    Ok(())
}
