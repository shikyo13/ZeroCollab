use super::*;
fn owner(db: &Connection, id: &str) -> Result<String> {
    db.query_row(
        "SELECT owner FROM work WHERE id=?1 AND status!='done'",
        [id],
        |r| r.get(0),
    )
    .optional()?
    .context("This task is no longer open")
}
pub(super) fn lead(c: &V) -> Result<&str> {
    [text(c, "lead"), text(c, "backup")]
        .into_iter()
        .chain(
            c["agents"]
                .as_object()
                .into_iter()
                .flat_map(|o| o.keys().map(String::as_str)),
        )
        .find(|k| enabled(c, k))
        .context("Choose an available manager")
}
fn agents(c: &V, name: &str) -> Result<()> {
    ensure!(
        c["agents"].get(name).is_some(),
        "Choose a member of this room"
    );
    Ok(())
}
fn ticket(
    db: &Connection,
    key: &str,
    txt: &str,
    who: &str,
    recipient: &str,
    rev: &str,
    id: &str,
) -> Result<i64> {
    ensure!(
        !txt.is_empty() && txt.len() <= 32768 && rev.len() < 1024,
        "Supply a bounded description"
    );
    let flag = if matches!(key, "decision" | "spec" | "memory" | "answer" | "reference") {
        "saved"
    } else {
        "open"
    };
    db.execute("INSERT INTO records(kind,task,actor,recipient,body,ref,state) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![key,id,who,recipient,txt,rev,flag])?;
    Ok(db.last_insert_rowid())
}
pub(super) fn create(db: &Connection, subject: &str, body: &str, who: &str) -> Result<String> {
    let title = subject.chars().take(115).collect::<String>();
    Workspace::apply_in(
        db,
        revision(db)?,
        &json!({"action":"create","title":title,"owner":who,"details":body,"next_action":"Return a concrete result with supporting evidence"}),
    )
}
pub(super) fn message(db: &Connection, c: &V, cmd: &V) -> Result<()> {
    let channel = text(cmd, "channel");
    let msg = text(cmd, "update");
    ensure!(
        !msg.trim().is_empty() && msg.len() <= 32768,
        "Message must fit in 32 KiB"
    );
    ensure!(
        channel == text(c, "channel"),
        "Chat changed. Review your message before sending."
    );
    // Only a leading user address, or an explicit one-shot composer choice,
    // routes a message. Posts from the workers never enter this function.
    let address = msg
        .split_whitespace()
        .next()
        .and_then(|s| s.strip_prefix('@'))
        .map(|s| s.trim_end_matches([',', ':']))
        .unwrap_or(text(cmd, "route"));
    let recipients: Vec<&str> = match address {
        "" => vec![],
        "manager" => vec![lead(c)?],
        "all" => {
            ensure!(
                c["agents"].get("all").is_none(),
                "Rename the existing @all profile before using a team address"
            );
            let active: Vec<_> = c["agents"]
                .as_object()
                .context("Missing roster")?
                .keys()
                .map(String::as_str)
                .filter(|k| enabled(c, k))
                .collect();
            ensure!(
                !active.is_empty() && cmd["confirmed_team"] == json!(active),
                "Confirm the current team before asking everyone"
            );
            active
        }
        who => {
            agents(c, who)?;
            vec![who]
        }
    };
    let quote = cmd["quote"].as_i64();
    let mut brief = msg.to_owned();
    let mut posted = msg.to_owned();
    if let Some(id) = quote {
        ensure!(
            !recipients.is_empty(),
            "Choose who will receive the selected message"
        );
        let (actor, body): (String, String) = db
            .query_row(
                "SELECT actor,body FROM posts WHERE id=?1 AND channel=?2",
                params![id, channel],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .context("Can only quote a message from this chat")?;
        brief = format!("{msg}\n\nQuoted message #{id} from @{actor} (reference only)\n{body}");
        posted = format!("{msg}\n\nIncludes message #{id} from @{actor}");
    }
    if !recipients.is_empty() {
        let list = recipients
            .iter()
            .map(|k| format!("@{k}"))
            .collect::<Vec<_>>()
            .join("  ");
        posted = format!("{posted}\n\nQueued for {list}");
    }
    let panel = cmd["panel"] == true;
    if panel {
        ensure!(
            address == "all",
            "Use a team decision without an individual @mention"
        );
        posted = format!("Team decision\n{posted}");
    }
    post(db, channel, "user", &posted, "", "chat")?;
    materials::attach(db, db.last_insert_rowid(), cmd, &mut brief)?;
    activity(db, "", "user", "message", &posted)?;
    if panel {
        return decisions::start(db, c, &brief, &recipients);
    }
    for who in recipients {
        let label = msg
            .split_whitespace()
            .skip(usize::from(msg.trim_start().starts_with('@')))
            .take(8)
            .collect::<Vec<_>>()
            .join(" ");
        let id = create(db, &format!("@{who} · {label}"), &brief, who)?;
        db.execute("INSERT INTO chat_dispatch(task) VALUES(?1)", [&id])?;
        let reason = match address {
            "all" => "Team question",
            "manager" => "Manager question",
            _ => "Direct mention",
        };
        scheduler::enqueue(
            db,
            c,
            &id,
            who,
            ("answer", reason),
            0,
            &json!({"channel":channel,"quote":quote}),
        )?;
    }
    Ok(())
}
// Called inside the room command transaction. A transfer offer belongs to
// the discarded run. Paused or interrupted runs keep it for explicit retry.
fn cancel_pending(db: &Connection, id: &str) -> Result<bool> {
    let removed = db.execute("DELETE FROM jobs WHERE task=?1 AND state!='running'", [id])? == 1;
    if removed {
        db.execute("DELETE FROM handoff WHERE task=?1", [id])?;
    }
    Ok(removed)
}
pub(super) fn task(db: &Connection, c: &V, cmd: &V) -> Result<String> {
    files::guard(db, cmd)?;
    let mut op = cmd.clone();
    let a = text(cmd, "action");
    let id = text(cmd, "task_id");
    ensure!(a != "accept", "The recipient must accept this delegation");
    let is_owner = matches!(a, "delegate" | "release") || cmd.get("owner").is_some();
    if is_owner && !text(cmd, "owner").is_empty() {
        agents(c, text(cmd, "owner"))?;
    }
    if a != "create" {
        let running: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM jobs WHERE task=?1 AND state='running')",
            [id],
            |r| r.get(0),
        )?;
        ensure!(!running, "Stop the active turn before editing this task");
        if matches!(a, "delegate" | "release") {
            op["action"] = json!("update");
            op["status"] = json!("open");
            if a == "release" {
                op["owner"] = json!("");
                op["update"] = json!("released");
            } else {
                agents(c, text(cmd, "owner"))?;
                op["update"] = json!(format!("assigned to {}", text(cmd, "owner")));
            }
        }
        if is_owner
            || matches!(a, "revise" | "submit")
            || cmd.get("next_action_state").is_some()
            || cmd["start"] == true
            || cmd.get("next_action").is_some()
            || cmd["status"] == "blocked"
        {
            cancel_pending(db, id)?;
        }
    }
    let id = Workspace::apply_in(db, revision(db)?, &op)?;
    if a == "revise"
        && let Some(edit) = files::load(db, &id)?
    {
        let note = text(cmd, "update");
        ensure!(
            !note.trim().is_empty() && note.len() <= 2048,
            "Provide up to 2 KiB of feedback to the editor"
        );
        let reviewer:String=db.query_row("SELECT actor FROM receipts WHERE task=?1 AND run=?2 AND phase='review' ORDER BY turn DESC LIMIT 1",params![id,text(&edit,"run")],|row|row.get(0))?;
        let worker = owner(db, &id)?;
        ensure!(
            enabled(c, &reviewer)
                && reviewer != worker
                && c["limits"]["agent_turns"].as_u64().unwrap_or_default() >= 2,
            "Enable the original reviewer and allow two turns to revise a file"
        );
        scheduler::enqueue(
            db,
            c,
            &id,
            &worker,
            ("correct", "File revision requested"),
            0,
            &json!({"worker":worker,"reviewer":reviewer,"findings":note,"replacement":edit["candidate"]}),
        )?;
    }
    if cmd.get("labels").is_some() {
        let labels = strings(cmd, "labels")?;
        ensure!(labels.len() <= 4, "Choose up to four areas");
        db.execute("DELETE FROM tags WHERE task=?1", [&id])?;
        for item in labels {
            ensure!(!item.trim().is_empty() && item.len() < 64, "Invalid area");
            db.execute(
                "INSERT OR IGNORE INTO tags VALUES(?1,?2)",
                params![id, item.trim()],
            )?;
        }
    }
    if cmd["start"] == true || cmd["next_action_state"] == "ready" {
        let who = owner(db, &id)?;
        let auto = cmd["start"] != true;
        let delay = cmd["delay"].as_i64().unwrap_or(0);
        let reason = if auto {
            "Marked ready"
        } else {
            "Started by user"
        };
        let phase = if cmd["direct"] == true {
            "answer"
        } else {
            "delegate"
        };
        scheduler::enqueue(
            db,
            c,
            &id,
            &who,
            (phase, reason),
            delay,
            &json!({"automatic":auto}),
        )?;
    }
    Ok(id)
}
pub(super) fn control(db: &Connection, c: &mut V, op: &str, agent: &str, b: &V) -> Result<()> {
    let id = text(b, "task_id");
    let name = text(b, "name");
    let msg = text(b, "text");
    let channel = text(c, "channel").to_owned();
    match op {
        "panel_next" | "panel_reveal" | "panel_end" | "panel_save" => {
            decisions::control(db, c, op, b)?
        }
        "annotate" => materials::annotate(db, b)?,
        "import_legacy" => legacy::import(db, text(b, "path"))?,
        "pin" => {
            let key = b["id"].as_i64().context("Pick a project entry")?;
            if b["enabled"] == true {
                ensure!(db.execute("INSERT INTO pinned(id) SELECT id FROM records WHERE id=?1 AND kind IN ('spec','decision','memory') AND state='saved'",[key])?==1,"Choose a saved entry");
                ensure!(db.query_row("SELECT count(*)<=8 AND sum(length(CAST(body AS BLOB)))<=4096 FROM records JOIN pinned USING(id)",[],|r|r.get::<_,bool>(0))?,"Pin up to eight entries totalling at most 4 KiB");
            } else {
                db.execute("DELETE FROM pinned WHERE id=?1", [key])?;
            }
        }
        "lead" => {
            let a = text(b, "lead");
            let z = text(b, "backup");
            ensure!(a.is_empty() || a != z, "Choose different responders");
            for key in [a, z] {
                if !key.is_empty() {
                    agents(c, key)?;
                }
            }
            let audit = &b["checkins"];
            let mins = audit["interval_minutes"].as_i64().unwrap_or(30);
            ensure!((15..=240).contains(&mins), "Choose 15 to 240 minutes");
            let on = audit["enabled"] == true;
            if on {
                ensure!(enabled(c, a), "Choose an active lead");
            }
            c["lead"] = json!(a);
            c["backup"] = json!(z);
            let generation = c["audit"]["generation"].as_i64().unwrap_or_default() + 1;
            c["audit"] = json!({"enabled":on,"config":{"interval_minutes":mins},"generation":generation,"remaining":8,"next":now(db)?+mins*60});
        }
        "checkins" => {
            ensure!(
                b["generation"] == c["audit"]["generation"] && b["action"] == "renew",
                "This budget is stale"
            );
            c["audit"]["remaining"] = json!(8);
            c["audit"]["generation"] =
                json!(c["audit"]["generation"].as_i64().unwrap_or_default() + 1);
        }
        "limits" => {
            for (k, v) in b.as_object().context("Expected limits")? {
                let n = v.as_i64().context("Expected a number")?;
                ensure!(
                    match k.as_str() {
                        "agent_turns" => (1..=1000000).contains(&n),
                        "parallel_agents" => (1..=32).contains(&n),
                        "project_seconds" => (0..=i64::from(u32::MAX)).contains(&n),
                        "input_chars" => (4000..=192000).contains(&n),
                        "turn_seconds" => (10..=600).contains(&n),
                        "ready_task_wakes" => n == 0 || n == 1,
                        _ => false,
                    },
                    "Unsupported limit or value"
                );
                c["limits"][k] = v.clone();
            }
        }
        "stop" | "resume" => {
            agents(c, agent)?;
            c["agents"][agent]["paused"] = json!(op == "stop");
            if op == "stop" {
                scheduler::interrupt(db, agent, "Teammate stopped")?;
            }
        }
        "add_member" => {
            label(name)?;
            let engine = text(b, "engine");
            let mut member = profile(engine);
            if !text(b, "model").is_empty() {
                member["model"] = b["model"].clone();
            }
            if engine == "local" {
                member["port"] = b["port"].clone();
                member["model"] = b["model"].clone();
            }
            providers::profile_model(&member)?;
            ensure!(
                name == name.to_ascii_lowercase()
                    && !matches!(name, "user" | "team" | "manager" | "room" | "all")
                    && c["agents"].get(name).is_none()
                    && c["agents"].as_object().is_some_and(|o| o.len() < 32),
                "Use a unique lowercase handle, up to 32 people"
            );
            c["agents"][name] = member;
            ensure!(msg.len() <= 1200, "Role is too long");
            c["agents"][name]["role"] = json!(msg);
        }
        "skill" => {
            agents(c, agent)?;
            crate::skills::change(&mut c["agents"][agent], b)?;
            activity(
                db,
                "",
                "user",
                "skill",
                &format!(
                    "@{agent} • {} {} ({})",
                    if b["remove"] == true {
                        "Removed"
                    } else {
                        "Approved"
                    },
                    name,
                    text(b, "phase")
                ),
            )?;
            return Ok(());
        }
        "role" => {
            agents(c, agent)?;
            ensure!(msg.len() <= 1200, "Role is too long");
            c["agents"][agent]["role"] = json!(msg);
        }
        "channel" => {
            ensure!(
                !name.trim().is_empty() && name.chars().count() <= 90,
                "Choose a channel name"
            );
            let key = nonce()?;
            db.execute(
                "INSERT INTO channels(id,title) VALUES(?1,?2)",
                params![key, name],
            )?;
            c["channel"] = json!(key);
        }
        "archive_chat" => {
            ensure!(
                decisions::state(db, &channel)?.is_null(),
                "End the team decision before closing this chat"
            );
            ensure!(
                name == channel && name != "general",
                "Keep General open. Choose another conversation first."
            );
            ensure!(
                !db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM jobs WHERE json_extract(info,'$.channel')=?1)",
                    [name],
                    |r| r.get::<_, bool>(0)
                )?,
                "Finish or cancel work in this chat before closing it"
            );
            ensure!(
                db.execute(
                    "UPDATE channels SET closed=1 WHERE id=?1 AND closed=0",
                    [name]
                )? == 1,
                "Chat was already closed"
            );
            c["channel"] = json!("general");
        }
        "restore_chat" => {
            ensure!(
                db.execute(
                    "UPDATE channels SET closed=0 WHERE id=?1 AND closed=1",
                    [name]
                )? == 1,
                "Choose a closed conversation"
            );
            c["channel"] = json!(name);
        }
        "rename_chat" => {
            let title = text(b, "title").trim();
            ensure!(
                name == channel
                    && name != "general"
                    && !title.is_empty()
                    && title.chars().count() <= 90,
                "Choose a name of up to 90 characters for a custom chat"
            );
            ensure!(
                db.execute(
                    "UPDATE channels SET title=?2 WHERE id=?1 AND closed=0",
                    params![name, title]
                )? == 1,
                "Chat is unavailable"
            );
        }
        "use_channel" => {
            ensure!(
                db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM channels WHERE id=?1 AND closed=0)",
                    [name],
                    |r| r.get::<_, bool>(0)
                )?,
                "Unknown channel"
            );
            c["channel"] = json!(name);
        }
        "spec" | "memory" | "decision" | "reference" | "blocker" => {
            ticket(db, op, msg, "user", "", text(b, "revision"), id)?;
        }
        "review" | "followup" => {
            let who = if op == "review" {
                text(b, "reviewer")
            } else {
                text(b, "assigned_to")
            };
            let rev = text(b, "revision");
            agents(c, who)?;
            if op == "review" {
                ensure!(
                    !rev.is_empty() && who != owner(db, id)?,
                    "Pick a different reviewer and supply the artifact reference"
                );
            }
            let key = ticket(db, op, msg, "user", who, rev, id)?;
            let request = create(
                db,
                &format!("{op} • {msg}"),
                &format!("Revision {rev}\n{msg}"),
                who,
            )?;
            scheduler::enqueue(
                db,
                c,
                &request,
                who,
                ("answer", "Assigned request"),
                0,
                &json!({"record":key,"channel":channel}),
            )?;
        }
        "resolve" => {
            ensure!(!db.query_row("SELECT EXISTS(SELECT 1 FROM jobs WHERE state='running' AND json_extract(info,'$.record')=?1)",[b["id"].as_i64()],|r|r.get::<_,bool>(0))?,"Stop this request before resolving it");
            ensure!(!msg.is_empty()&&msg.len()<=16000&&db.execute("UPDATE records SET state='resolved',result=?2 WHERE id=?1 AND state='open'",params![b["id"].as_i64(),msg])?==1,"The request was resolved already or needs a result");
            db.execute(
                "DELETE FROM jobs WHERE json_extract(info,'$.record')=?1 AND state!='running'",
                [b["id"].as_i64()],
            )?;
        }
        "goal" => {
            let action = text(b, "action");
            if action == "start" {
                ensure!(
                    !matches!(text(&c["goal"], "status"), "active" | "paused" | "blocked")
                        && !msg.is_empty(),
                    "Resolve the current goal first"
                );
                let who = text(b, "owner");
                agents(c, who)?;
                let task = create(db, msg, msg, who)?;
                let project = b["folder"].is_string();
                let budget = b["max_rounds"]
                    .as_i64()
                    .unwrap_or(if project { 0 } else { 6 });
                ensure!(
                    budget > 0 || project && budget == 0,
                    "Choose a valid turn count"
                );
                let phase = if project {
                    ensure!(
                        c["agents"][who]["engine"] != "local",
                        "Choose a teammate with project tools"
                    );
                    "project"
                } else if budget < 3 {
                    "answer"
                } else {
                    "delegate"
                };
                c["goal"] = json!({"id":task,"owner":who,"text":msg,"status":"active","rounds":0,"max_rounds":budget,"folder":b["folder"]});
                scheduler::enqueue(
                    db,
                    c,
                    &task,
                    who,
                    (phase, "Goal started"),
                    0,
                    &json!({"folder":b["folder"]}),
                )?;
            } else {
                ensure!(
                    b["goal_id"] == c["goal"]["id"] && b["goal_id"].is_string(),
                    "Stale goal"
                );
                let task = text(b, "goal_id");
                if action == "steer" {
                    let note = text(b, "evidence").trim();
                    ensure!(
                        !note.is_empty() && note.len() <= 32768,
                        "Enter the new direction"
                    );
                    ensure!(
                        db.execute(
                            "UPDATE jobs SET due=unixepoch() WHERE task=?1 AND phase='project'",
                            [task]
                        )? == 1,
                        "No active project goal"
                    );
                    c["goal"]["direction"] = json!(note);
                    c["goal"]["direction_id"] = json!(activity(db, task, "user", "steer", note)?);
                    return Ok(());
                }
                let state = match action {
                    "pause" => "paused",
                    "resume" => "active",
                    "complete" => "complete",
                    "block" => "blocked",
                    _ => bail!("Unsupported goal action"),
                };
                ensure!(
                    !db.query_row(
                        "SELECT EXISTS(SELECT 1 FROM jobs WHERE task=?1 AND state='running')",
                        [task],
                        |r| r.get::<_, bool>(0)
                    )?,
                    "Stop the running turn first"
                );
                if matches!(action, "block" | "complete") {
                    ensure!(!text(b, "evidence").is_empty(), "Evidence required");
                }
                if action == "complete" {
                    cancel_pending(db, task)?;
                } else if action == "resume" {
                    db.execute("UPDATE jobs SET state='queued',due=unixepoch() WHERE task=?1 AND state='blocked'",[task])?;
                }
                c["goal"]["status"] = json!(state);
                c["goal"]["evidence"] = b["evidence"].clone();
            }
        }
        "retry" => {
            let (state, raw): (String, String) = db.query_row(
                "SELECT state,info FROM jobs WHERE task=?1 AND state IN ('interrupted','failed','blocked','budget')",
                [id],|r| Ok((r.get(0)?,r.get(1)?)),
            ).optional()?.context("Choose a held turn")?;
            let mut info: V = serde_json::from_str(&raw)?;
            if state == "budget" {
                let add = c["limits"]["agent_turns"].as_u64().unwrap_or(6);
                info["limit"] = json!(info["step"].as_u64().unwrap_or(0) + add);
                info["extended"] = json!(true);
                if c["goal"]["id"] == id {
                    c["goal"]["max_rounds"] = info["limit"].clone();
                }
            }
            if info["folder"].is_string() {
                info["unavailable"] = json!([]);
                info["repair"] = json!(false);
                info["recovery"] = json!(
                    "Inspect current files and existing jobs before continuing. Do not repeat completed work."
                );
            }
            if c["goal"]["id"] == id && c["goal"]["status"] == "blocked" {
                c["goal"]["status"] = json!("active");
            }
            db.execute(
                "UPDATE jobs SET state='queued',due=unixepoch(),token='',info=?2 WHERE task=?1",
                params![id, info.to_string()],
            )?;
        }
        "drop_job" => {
            ensure!(
                !db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM panel_turns WHERE task=?1 AND visible=0)",
                    [id],
                    |r| r.get::<_, bool>(0)
                )?,
                "End the discussion from Chat to preserve missing opinions"
            );
            ensure!(cancel_pending(db, id)?, "Stop the running turn first");
            if c["goal"]["id"] == id {
                c["goal"]["status"] = json!("withdrawn");
            }
            db.execute(
                "UPDATE work SET status='open' WHERE id=?1 AND status IN ('working','blocked')",
                [id],
            )?;
        }
        "notifications" => {
            c["alerts"] = json!(b["enabled"] == true);
        }
        "access" => {
            ensure!(
                paused(db)?
                    && !db.query_row(
                        "SELECT EXISTS(SELECT 1 FROM jobs j JOIN file_edits f ON f.task=j.task)",
                        [],
                        |row| row.get::<_, bool>(0)
                    )?,
                "Pause the project and finish or withdraw file jobs before changing permissions"
            );
            let value = text(b, "mode");
            ensure!(
                matches!(value, "browse" | "review" | "branch"),
                "Choose a repository permission"
            );
            c["access"] = json!(value);
        }
        "refresh_providers" => {}
        _ => bail!("Unknown room action"),
    }
    activity(db, id, "user", op, if msg.is_empty() { op } else { msg })?;
    Ok(())
}
