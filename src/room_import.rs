//! Import historical project records without replaying previous actions.
use super::*;

pub(super) fn import(dst: &Connection, c: &mut V, file: &str) -> Result<()> {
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
        let count = conversation(dst, path, shared_log(path))?;
        ensure!(count > 0, "No conversation messages found");
        activity(dst, "", "archive", "imported", &format!("{count} messages"))?;
        return Ok(());
    }
    ensure!(paused(dst)?, "Pause the project first");
    ensure!(!dst.query_row("SELECT EXISTS(SELECT 1 FROM work UNION ALL SELECT 1 FROM posts UNION ALL SELECT 1 FROM records)",[],|r|r.get::<_,bool>(0))?,"Choose an empty project for this import");
    let unled = members::leader(c).is_none();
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
    let project = if folder {
        Some(path)
    } else {
        match path.file_name().and_then(|v| v.to_str()) {
            Some("room.db" | "coordination.json") => path.parent(),
            _ => None,
        }
    };
    if let Some(path) = project {
        for (file, section) in [
            ("agents.json", "agents"),
            ("project.json", "project"),
            ("goal.json", "goals"),
            ("team-builder.json", "team-builder"),
        ] {
            let file = path.join(file);
            if file.is_file() {
                let value: V = serde_json::from_slice(&fs::read(&file)?)
                    .with_context(|| format!("Reading {}", file.display()))?;
                if section == "agents" {
                    roster(dst, c, &value)?;
                }
                if section == "goals" {
                    entries += material(dst, section, value, &mut links)?;
                } else {
                    source_record(dst, section, &value)?;
                }
            }
        }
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
                messages = conversation(dst, &log, false)?;
                break;
            }
        }
        // The old desktop shared one message store across project folders.
        // Only sessions recorded in this project's manifest belong here.
        if messages == 0
            && let Some(projects) = path.parent().filter(|p| p.ends_with("projects"))
            && let Some(data) = projects.parent()
        {
            if let Some(log) = ["zerocollab_log.jsonl", "room_log.jsonl"]
                .into_iter()
                .map(|name| data.join(name))
                .find(|f| f.is_file())
                && project_sessions(dst)?.is_some()
            {
                messages = conversation(dst, &log, true)?;
            }
        }
    }
    ensure!(
        !links.is_empty() || entries + messages != 0,
        "No project records found"
    );
    if unled {
        members::first_lead(c, &chosen_lead(dst)?);
    }
    let (saved,expected):(i64,Option<i64>)=dst.query_row(
        "SELECT (SELECT count(*) FROM archived_cards), max(CAST(doc AS INTEGER)) FROM imported WHERE section='archived_tasks' AND json_type(doc)='integer'",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
    if let Some(expected) = expected.filter(|n| *n != saved) {
        activity(
            dst,
            "",
            "archive",
            "import_notice",
            &format!("Restored {saved} of {expected} archived tasks. Check tasks-archive.jsonl."),
        )?;
    }
    for task in &mut links {
        let id = text(task, "id").to_owned();
        // The old board also accepted named reservations and repository-qualified
        // paths. Keep those as historical evidence, never turn a label into a file.
        let mut files = BTreeSet::new();
        let mut named = Vec::new();
        for path in strings(task, "paths")? {
            match scope(&path) {
                Ok(path) => {
                    files.insert(path);
                }
                Err(_) => named.push(path),
            }
        }
        if !named.is_empty() {
            let rev = revision(dst)? + 1;
            record(
                dst,
                rev,
                &id,
                "archive",
                "imported_scope",
                &json!(named).to_string(),
            )?;
        }
        task["paths"] = json!(files);
        replace_links(dst, &id, task)
            .with_context(|| format!("Task {id} · dependencies {}", task["depends_on"]))?;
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

// Keep the original JSON, including historical revisions and scheduler state.
// Old session handles and wake records are evidence, never live jobs or credentials.
fn source_record(dst: &Connection, section: &str, doc: &V) -> Result<()> {
    dst.execute(
        "INSERT INTO imported(section,doc) VALUES(?1,?2)",
        params![section, doc.to_string()],
    )?;
    Ok(())
}

/// The lead and backup its owner had chosen, if the project recorded any.
fn chosen_lead(dst: &Connection) -> Result<V> {
    let doc: Option<String> = dst
        .query_row(
            "SELECT doc FROM imported WHERE section='responders' ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    Ok(doc.and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default())
}

fn roster(dst: &Connection, c: &mut V, doc: &V) -> Result<()> {
    let mut retained = Vec::new();
    for (id, agent) in doc.as_object().into_iter().flatten() {
        let engine = match text(agent, "template") {
            "codex" => "codex",
            "claude" | "opus" => "opus",
            "gemini" | "antigravity" => "gemini",
            "local-llamacpp" | "local" => "local",
            _ => {
                retained.push(id.clone());
                continue;
            }
        };
        let mut member = profile(engine);
        member["role"] = agent["core"].clone();
        member["name"] = agent["name"].clone();
        member["effort"] = agent["effort"].clone();
        member["model"] = agent["model"].clone();
        member["port"] = agent["port"].clone();
        member["paused"] = json!(agent["paused"] == true || agent["archived"] == true);
        if providers::profile_model(&member).is_err()
            || label(id).is_err()
            || matches!(id.as_str(), "user" | "team" | "manager" | "room" | "all")
        {
            retained.push(id.clone());
            continue;
        }
        let mut skills = vec![];
        for pin in agent["skills"].as_array().into_iter().flatten() {
            if let Some(skill) = crate::skills::BUILTINS
                .iter()
                .find(|(name, _)| pin["name"] == *name)
                .and_then(|(_, s)| crate::skills::snapshot(s, "all").ok())
                .filter(|s| s["sha256"] == pin["sha256"])
            {
                skills.push(skill);
            } else {
                retained.push(format!("{id}/{}", text(pin, "name")));
            }
        }
        member["skills"] = V::Array(skills);
        c["agents"][id] = member;
    }
    if !retained.is_empty() {
        activity(
            dst,
            "",
            "archive",
            "import_notice",
            &format!(
                "Kept in original project records. Check configuration for {}",
                retained.join(", ")
            ),
        )?;
    }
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
    if doc.is_null() || doc.as_str().is_some_and(|s| s.trim().is_empty()) {
        return Ok(0);
    }
    source_record(dst, section, &doc)?;
    // The database also stores a scalar count under this key. The records
    // themselves are in tasks-archive.jsonl.
    if section == "archived_tasks" && doc.is_number() {
        return Ok(0);
    }
    if !matches!(section, "tasks" | "archived_tasks") {
        let kind = match section {
            "decisions" => "decision",
            "spec" => "spec",
            "notes" | "memory" => match text(&doc, "kind") {
                "" => "memory",
                k => k,
            },
            "reviews" => "review",
            "followups" => "followup",
            "goals" | "repositories" | "chain_records" => section,
            _ => return Ok(0),
        };
        let first = |keys: &[&str]| {
            keys.iter()
                .map(|k| text(&doc, k))
                .find(|v| !v.is_empty())
                .unwrap_or_default()
        };
        let mut body = doc
            .as_str()
            .unwrap_or_else(|| first(&["text", "request"]))
            .to_owned();
        if body.trim().is_empty() || section == "decisions" {
            body = doc.to_string()
        }
        let who = first(&["by", "requested_by", "created_by", "owner"]);
        let recipient = first(&["reviewer", "assigned_to"]);
        let result = first(&["result", "findings"]);
        let task = text(&doc, "task_id");
        let state = match text(&doc, "status") {
            "pending" if section == "reviews" => "open",
            "active" | "" => "saved",
            s => s,
        };
        let stamp = doc["time"]
            .as_f64()
            .or_else(|| doc["updated"].as_f64())
            .or_else(|| doc["created"].as_f64());
        dst.execute("INSERT INTO records(kind,task,actor,recipient,body,ref,state,created,result) VALUES(?1,?2,?3,?4,?5,?6,?7,coalesce(?8,unixepoch('subsec')),?9)",params![kind,task,if who.is_empty(){"archive"}else{who},recipient,body,format!("Imported · {section}"),state,stamp,result])?;
        return Ok(1);
    }
    let id = text(&doc, "id");
    let title = text(&doc, "title");
    label(id).with_context(|| format!("Invalid historical task ID {id}"))?;
    let owner = text(&doc, "owner").trim_start_matches('@');
    if !owner.is_empty() {
        label(owner)?;
    }
    ensure!(!title.is_empty(), "Task lacks a title");
    let prev = text(&doc, "status");
    let state = match prev {
        "open" | "planned" | "backlog" => "open",
        "done" | "completed" => "done",
        "working" => "working",
        "review" => "review",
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
    if section == "archived_tasks" {
        dst.execute(
            "INSERT INTO archived_cards(task,archived) VALUES(?1,?2)",
            params![id, stamp],
        )?;
    }
    links.push(doc);
    Ok(0)
}

// Accept the historical message store and native CLI exports. A tool call,
// hidden reasoning or provider account metadata is not a chat message.
fn shared_log(path: &Path) -> bool {
    (path.ends_with("zerocollab_log.jsonl") || path.ends_with("room_log.jsonl"))
        && path
            .parent()
            .is_some_and(|root| root.join("projects").is_dir())
}

fn project_sessions(dst: &Connection) -> Result<Option<BTreeSet<String>>> {
    let raw: Option<String> = dst
        .query_row(
            "SELECT doc FROM imported WHERE section='project' ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let Some(raw) = raw else { return Ok(None) };
    let manifest: V = serde_json::from_str(&raw)?;
    let mut sessions = BTreeSet::new();
    for s in manifest["sessions"].as_array().into_iter().flatten() {
        let tag = s.as_str().unwrap_or_else(|| text(s, "id"));
        if !tag.is_empty() {
            sessions.insert(tag.to_owned());
        }
    }
    Ok(Some(sessions))
}

fn conversation(dst: &Connection, path: &Path, shared: bool) -> Result<usize> {
    let allowed = if shared { project_sessions(dst)? } else { None };
    let mut occurrence = std::collections::HashMap::new();
    let source = providers::digest(&path.canonicalize()?.to_string_lossy());
    let input = std::io::BufReader::new(std::fs::File::open(path)?);
    let mut count = 0;
    let mut channels = std::collections::BTreeMap::new();
    for item in serde_json::Deserializer::from_reader(input).into_iter::<V>() {
        let doc = item?;
        if allowed
            .as_ref()
            .is_some_and(|sessions| !sessions.contains(text(&doc, "channel")))
        {
            continue;
        }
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
        // Hash only the visible message, its provenance and occurrence.
        // Repeated identical messages within a transcript are intentional.
        let signature = providers::digest(
            &json!([source, tag, doc["id"], doc["timestamp"], actor, body]).to_string(),
        );
        let index = occurrence.entry(signature.clone()).or_insert(0usize);
        *index += 1;
        let key = format!("{signature}:{index}");
        let previous:Option<String>=dst.query_row("SELECT p.channel FROM imported_messages m JOIN posts p ON p.id=m.post WHERE m.source=?1",[&key],|row|row.get(0)).optional()?;
        if let Some(channel) = previous {
            channels.insert(tag.to_owned(), channel);
            count += 1;
            continue;
        }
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
        dst.execute(
            "INSERT INTO imported_messages(source,post) VALUES(?1,?2)",
            params![key, dst.last_insert_rowid()],
        )?;
        count += 1;
    }
    Ok(count)
}
