//! Import historical project records without replaying previous actions.
use super::*;

pub(super) fn import(dst: &Connection, file: &str) -> Result<()> {
    let path = Path::new(file.trim());
    ensure!(
        path.is_absolute() && path.exists(),
        "Choose a project folder, database, export or conversation"
    );
    let extension = path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default();
    if extension.eq_ignore_ascii_case("jsonl") && path.is_file() {
        let count = conversation(dst, path)?;
        ensure!(count > 0, "No conversation messages found");
        activity(dst, "", "archive", "imported", &format!("{count} messages"))?;
        return Ok(());
    }
    ensure!(paused(dst)?, "Pause the project first");
    ensure!(!dst.query_row("SELECT EXISTS(SELECT 1 FROM work UNION ALL SELECT 1 FROM posts UNION ALL SELECT 1 FROM records)",[],|r|r.get::<_,bool>(0))?,"Choose an empty project for this import");
    let folder = path.is_dir();
    let mut links = vec![];
    let mut entries = 0usize;
    let mut messages = 0;
    let source = if folder {
        let db = path.join("room.db");
        if db.is_file() {
            db
        } else {
            path.join("coordination.json")
        }
    } else {
        path.to_path_buf()
    };
    if source
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("db"))
    {
        let src = Connection::open_with_flags(&source, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        src.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF; BEGIN")?;
        ensure!(src.query_row("SELECT count(*)=3 FROM sqlite_schema WHERE type='table' AND name IN ('section','rec','meta')",[],|r|r.get::<_,bool>(0))?,"Expected a ZeroCollab project database");
        let mut read = src.prepare("SELECT section,doc FROM rec ORDER BY ord,rowid")?;
        let mut rows = read.query([])?;
        while let Some(row) = rows.next()? {
            let section = row.get_ref(0)?.as_str()?;
            let doc: V = serde_json::from_str(row.get_ref(1)?.as_str()?)?;
            entries += material(dst, section, doc, &mut links)?;
        }
    } else if source.is_file() {
        let doc: V = serde_json::from_slice(&std::fs::read(&source)?)?;
        if let V::Object(map) = doc {
            for (section, value) in map {
                entries += material(dst, &section, value, &mut links)?;
            }
        } else if doc.is_array() {
            entries += material(dst, "decisions", doc, &mut links)?;
        } else {
            bail!("Expected an exported project or decision log");
        }
    }
    if folder {
        let decisions = path.join("decisions.json");
        if decisions.is_file() {
            entries += material(
                dst,
                "decisions",
                serde_json::from_slice(&std::fs::read(decisions)?)?,
                &mut links,
            )?;
        }
        let history = path.join("tasks-archive.jsonl");
        if history.is_file() {
            for item in serde_json::Deserializer::from_reader(std::io::BufReader::new(
                std::fs::File::open(history)?,
            ))
            .into_iter::<V>()
            {
                entries += material(dst, "archived_tasks", item?, &mut links)?;
            }
        }
        for file in ["zerocollab_log.jsonl", "room_log.jsonl", "messages.jsonl"] {
            let log = path.join(file);
            if log.is_file() {
                messages = conversation(dst, &log)?;
                break;
            }
        }
    }
    ensure!(
        !links.is_empty() || entries + messages != 0,
        "No project records found"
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
            "{} tasks, {entries} records, {messages} messages",
            links.len()
        ),
    )?;
    Ok(())
}

fn material(dst: &Connection, section: &str, doc: V, links: &mut Vec<V>) -> Result<usize> {
    if let V::Array(items) = doc {
        let mut total = 0;
        for row in items {
            total += material(dst, section, row, links)?;
        }
        return Ok(total);
    }
    if section != "tasks" {
        let kind = match section {
            "decisions" => "decision",
            "spec" => "spec",
            "notes" | "memory" => "memory",
            "reviews" | "followups" | "archived_tasks" | "receipts" | "sessions" | "goals"
            | "repositories" | "chain_records" => section,
            _ => return Ok(0),
        };
        let body = doc
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| doc.to_string());
        if doc.is_null() || body.trim().is_empty() {
            return Ok(0);
        }
        let who = doc["by"].as_str().unwrap_or("archive");
        let task = text(&doc, "task_id");
        let stamp = doc["time"].as_f64().or_else(|| doc["updated"].as_f64());
        dst.execute("INSERT INTO records(kind,task,actor,recipient,body,ref,state,created) VALUES(?1,?2,?3,'',?4,?5,'saved',coalesce(?6,unixepoch('subsec')))",params![kind,task,who,body,format!("Imported · {section}"),stamp])?;
        return Ok(1);
    }
    let id = text(&doc, "id");
    let title = text(&doc, "title");
    label(id)?;
    let owner = text(&doc, "owner").trim_start_matches('@');
    if !owner.is_empty() {
        label(owner)?;
    }
    ensure!(!title.is_empty(), "Task lacks a title");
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
    Ok(0)
}

// Accept the historical message store and native CLI exports. A tool call,
// hidden reasoning or provider account metadata is not a chat message.
fn conversation(dst: &Connection, path: &Path) -> Result<usize> {
    let input = std::io::BufReader::new(std::fs::File::open(path)?);
    let mut count = 0;
    let mut channels = std::collections::BTreeMap::new();
    for item in serde_json::Deserializer::from_reader(input).into_iter::<V>() {
        let doc = item?;
        let (actor, body) = if doc["sender"].is_string() && doc["text"].is_string() {
            let mut body = text(&doc, "text").to_owned();
            if doc["attachments"].as_array().is_some_and(|a| !a.is_empty()) {
                body.push_str(&format!("\n{}", doc["attachments"]));
            }
            (text(&doc, "sender"), body)
        } else {
            let (role, content) = match text(&doc, "type") {
                "response_item" if doc["payload"]["type"] == "message" => {
                    (text(&doc["payload"], "role"), &doc["payload"]["content"])
                }
                "user" | "assistant" if doc["isSidechain"] != true && doc["isMeta"] != true => {
                    (text(&doc, "type"), &doc["message"]["content"])
                }
                _ => continue,
            };
            if !matches!(role, "user" | "assistant") {
                continue;
            }
            let body = content.as_str().map(str::to_owned).unwrap_or_else(|| {
                content
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|v| matches!(text(v, "type"), "input_text" | "output_text" | "text"))
                    .filter_map(|v| v["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n\n")
            });
            (role, body)
        };
        if body.trim().is_empty() {
            continue;
        }
        let tag = doc["channel"].as_str().unwrap_or_else(|| {
            path.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Import")
        });
        if !channels.contains_key(tag) {
            let id = nonce()?;
            let title = format!("{tag} · imported");
            let mut candidate = title.clone();
            let mut n = 1;
            while dst.execute(
                "INSERT INTO channels(id,title) VALUES(?1,?2) ON CONFLICT(title) DO NOTHING",
                params![id, candidate],
            )? == 0
            {
                n += 1;
                candidate = format!("{title} {n}");
            }
            channels.insert(tag.to_owned(), id);
        }
        dst.execute("INSERT INTO posts(channel,actor,body,task,kind,created) VALUES(?1,?2,?3,'','imported',coalesce(?4,unixepoch(?5,'subsec'),unixepoch('subsec')))",params![channels[tag],actor,body,doc["timestamp"].as_f64(),doc["timestamp"].as_str()])?;
        count += 1;
    }
    Ok(count)
}
