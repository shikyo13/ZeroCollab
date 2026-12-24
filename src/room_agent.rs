//! The in-process room and its CLI/MCP worker share the same SQLite journal.
//! Attribute each operation to the running turn, including agent-created tasks.
use super::*;

pub fn call(path: &Path, key: &str, name: &str, args: &V) -> Result<V> {
    let mut conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF")?;
    let observe = matches!(
        name,
        "room_read" | "tools_listed" | "room_plugin" | "room_release" | "room_browser"
    ) || (name == "room_task" && args["action"] == "get");
    let tx = conn.transaction_with_behavior(if observe {
        TransactionBehavior::Deferred
    } else {
        TransactionBehavior::Immediate
    })?;
    let (task, actor, raw): (String, String, String) = tx
        .query_row(
            "SELECT task,actor,info FROM jobs WHERE token=?1 AND state='running' AND token!=''",
            [key],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?
        .context("The room turn is no longer active")?;
    if observe {
        let result = match name {
            "tools_listed" => json!({"active":true}),
            "room_plugin" | "room_release" | "room_browser" => V::Null,
            "room_task" => {
                let id = args["task_id"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&task);
                read(
                    &tx,
                    &config(&tx)?,
                    &actor,
                    &json!({"section":"tasks","task_id":id}),
                )?
            }
            _ => read(&tx, &config(&tx)?, &actor, args)?,
        };
        tx.commit()?;
        // A tool may run for a long time or call back into the project. Never
        // hold a SQLite transaction open across it.
        let result = if name == "room_plugin" {
            let info: V = serde_json::from_str(&raw)?;
            let folder = info["review_root"]
                .as_str()
                .filter(|p| !p.is_empty())
                .map(Path::new)
                .or_else(|| path.parent())
                .context("Missing workspace")?;
            crate::studio::saved_plugin(args, folder)?
        } else if name == "room_browser" {
            browser::call(&conn, key, args)?
        } else if name == "room_release" {
            #[cfg(windows)]
            {
                release::tool(&conn, key, &actor, args)?
            }
            #[cfg(not(windows))]
            bail!("ZeroCollab releases require Windows")
        } else {
            result
        };
        let mut event = if name == "room_browser" {
            json!({"action":args["action"],"page":result["page"],"image_url":result["image_url"]})
        } else {
            providers::evidence(name, args)
        };
        if event.is_object() {
            event["returned_bytes"] = json!(result.to_string().len());
        }
        conn.busy_timeout(Duration::ZERO)?;
        match conn.execute(
            "INSERT INTO tool_events(token,label,event) VALUES(?1,?2,?3)",
            params![key, name, event.to_string()],
        ) {
            Ok(_) => {}
            Err(e) if matches!(e.sqlite_error_code(), Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)) => {
                // The project writer does not own the room catalogue. Save
                // this receipt there until it can join the turn journal.
                let room = path.with_file_name("Room.zcwork");
                let project = path.file_stem().and_then(|p| p.to_str())
                    .and_then(|p| p.strip_prefix("project-")).context("Missing project ID")?;
                let catalog = Connection::open_with_flags(room, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
                catalog.execute_batch("PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF")?;
                let id = nonce()?;
                if !event.is_object() {
                    event = json!({"arguments":event});
                }
                event["read_id"] = json!(id);
                catalog.execute(
                    "INSERT INTO pending_reads(id,project,token,label,event) VALUES(?1,?2,?3,?4,?5)",
                    params![id, project, key, name, event.to_string()],
                )?;
            }
            Err(e) => return Err(e.into()),
        }
        return Ok(result);
    }
    let info: V = serde_json::from_str(&raw)?;
    let result = invoke(&tx, key, name, args, (&task, &actor, &info))?;
    tx.commit()?;
    Ok(result)
}

// No write lock spans the two databases. The event includes its unique
// read ID so a crash after commit but before cleanup cannot duplicate it.
pub(super) fn flush_reads(catalog: &Connection, project: &str, db: &mut Connection) -> Result<usize> {
    let pending = catalog.prepare_cached(
        "SELECT id,token,label,event,created FROM pending_reads WHERE project=?1 ORDER BY rowid",
    )?.query_map([project], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?,
            r.get::<_, String>(3)?, r.get::<_, f64>(4)?))
    })?.collect::<rusqlite::Result<Vec<_>>>()?;
    if pending.is_empty() {
        return Ok(0);
    }
    let tx = db.transaction()?;
    {
        let mut save = tx.prepare_cached(
            "INSERT INTO tool_events(token,label,event,created)
             SELECT ?1,?2,?3,?4 WHERE NOT EXISTS(
                SELECT 1 FROM tool_events WHERE token=?1 AND label=?2 AND event=?3)",
        )?;
        for (_, key, name, event, created) in &pending {
            save.execute(params![key, name, event, created])?;
        }
    }
    tx.commit()?;
    let clear = catalog.unchecked_transaction()?;
    {
        let mut remove = clear.prepare_cached("DELETE FROM pending_reads WHERE project=?1 AND id=?2")?;
        for (id, ..) in &pending {
            remove.execute(params![project, id])?;
        }
    }
    clear.commit()?;
    Ok(pending.len())
}

// A private reviewer can request work without sending their position to
// another reviewer. Publish only actions belonging to the accepted reply.
// Keep failures as evidence. They must not unwind the panel's final vote.
pub(super) fn reveal(db: &Connection, panel: &str, stage: i64, ending: bool) -> Result<()> {
    let mut q = db.prepare("SELECT o.id,o.task,o.token,t.actor,o.tool,o.args,o.context,t.arrived=1 AND o.token=(SELECT token FROM receipts WHERE task=t.task ORDER BY id DESC LIMIT 1)
        FROM panel_outbox o JOIN panel_turns t ON o.task=t.task WHERE t.panel=?1 AND t.stage=?2 AND o.outcome IS NULL ORDER BY o.id")?;
    let items = q
        .query_map(params![panel, stage], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, bool>(7)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, task, key, actor, tool, body, context, current) in items {
        let result = if ending || !current {
            json!({"executed":false,"reason":if ending {"Discussion ended"}else{"Superseded turn"}})
        } else {
            db.execute_batch("SAVEPOINT publish_action")?;
            let args: V = serde_json::from_str(&body)?;
            let info: V = serde_json::from_str(&context)?;
            match invoke(db, &key, &tool, &args, (&task, &actor, &info)) {
                Ok(answer) => {
                    db.execute_batch("RELEASE publish_action")?;
                    json!({"delivered":true,"receipt":answer})
                }
                Err(e) => {
                    db.execute_batch("ROLLBACK TO publish_action; RELEASE publish_action")?;
                    json!({"executed":false,"error":e.to_string()})
                }
            }
        };
        db.execute(
            "UPDATE panel_outbox SET outcome=?1 WHERE id=?2",
            params![result.to_string(), id],
        )?;
        activity(
            db,
            &task,
            &actor,
            "panel_delivery",
            &format!("{tool} #{id} · {result}"),
        )?;
    }
    Ok(())
}

// The tool call is a turn-scoped choice, not an execution receipt. The
// scheduler commits it with the answer after checking identity and steering.
// Only assignments to teammates start right here.
fn choose_turn(lead: &handout::Lead, args: &V) -> Result<V> {
    let (tx, key, info) = (lead.db, lead.token, lead.info);
    let mut choice = crate::protocol::arguments("room_turn", args.clone())?;
    let action = text(&choice, "action").to_owned();
    let phase: String = tx.query_row(
        "SELECT phase FROM jobs WHERE state='running' AND token=?1",
        [key],
        |row| row.get(0),
    )?;
    let allowed = match phase.as_str() {
        "project" => matches!(action.as_str(), "continue" | "handoff" | "finish" | "delegate" | "block" | "panel"),
        "answer" if info["panel"].is_string() => {
            action == "vote" && info["round"] == 3 && choice["vote"].is_string()
        }
        "delegate" => matches!(action.as_str(), "delegate" | "block"),
        "deliver" | "correct" => matches!(action.as_str(), "deliver" | "block"),
        "review" => matches!(action.as_str(), "approve" | "revise" | "block"),
        _ => action == "block",
    };
    ensure!(allowed, "Cannot apply {action} in this {phase} turn");
    // Return incomplete calls to the caller while it can still supply the
    // missing fields. Delivery rechecks the current roster and work state.
    let recipient = text(&choice, "to").trim().trim_start_matches('@');
    match action.as_str() {
        "delegate" if phase == "project" => {
            let tasks = choice["tasks"].as_array().filter(|v| !v.is_empty())
                .context("Supply tasks for parallel work or use handoff with a recipient")?;
            for task in tasks {
                ensure!(
                    !text(task, "to").trim_start_matches('@').is_empty()
                        && ["task_id", "title", "details"].iter().any(|key| !text(task, key).is_empty()),
                    "Supply a recipient and either task_id or title and details for each assignment"
                );
            }
        }
        "finish" | "block" if phase == "project" => {
            let open = handout::open_work(tx, lead.task)?;
            ensure!(
                open.is_empty(),
                "Assignments are still at work: {}. Choose continue to wait for their results. A queued one you no longer need can be released first.",
                open.join(", ")
            );
        }
        "delegate" | "handoff" => ensure!(!recipient.is_empty(), "Choose a team handle for the 'to' field"),
        "deliver" => {
            ensure!(choice["accept"] == true, "Accept the assignment with accept=true");
            ensure!(!recipient.is_empty(), "Choose a reviewer for the 'to' field");
        }
        _ => {}
    }
    if action == "vote" {
        choice["decision"] = json!("answer");
    } else {
        choice["decision"] = json!(action);
        choice.as_object_mut().unwrap().remove("vote");
    }
    choice.as_object_mut().unwrap().remove("action");
    let mut receipt = json!({"staged":action,"executed":false,"delivery":"With your final reply"});
    if action == "delegate"
        && phase == "project"
        && let Some(work) = choice["tasks"].as_array()
    {
        let started = lead.hand_out(work)?;
        choice["started"] = started.iter().map(|card| card["task_id"].clone()).collect();
        receipt = json!({"staged":action,"executed":true,"assignments":started,
            "next":"They work while you go on. After your reply the room wakes you with their results, or at once for a new direction from the user."});
    }
    let binding = json!({"token":key,"report":choice});
    ensure!(
        tx.execute(
            "UPDATE jobs SET info=json_set(info,'$.turn_action',json(?2)) WHERE state='running' AND token=?1",
            params![key, binding.to_string()],
        )? == 1,
        "Superseded turn"
    );
    Ok(receipt)
}

fn invoke(
    tx: &Connection,
    key: &str,
    name: &str,
    args: &V,
    (task, actor, info): (&str, &str, &V),
) -> Result<V> {
    let c = config(tx)?;
    let start = revision(&tx)?;
    let channel = text(info, "channel");
    let action = text(args, "action");
    let target = text(args, "task_id");
    let target: &str = if target.is_empty() { &task } else { target };
    let sealed = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM panel_turns WHERE task=?1 AND visible=0)",
        [&task],
        |r| r.get::<_, bool>(0),
    )?;
    let mut event = providers::evidence(name, args);
    let external = match name {
        "room_task" => action != "get",
        "room_review" | "room_followup" => true,
        "room_repository" | "room_team_builder" => !matches!(action, "list" | "get" | "status"),
        "room_update" => ["supersedes", "resolves"]
            .iter()
            .any(|k| !text(args, k).is_empty() || args[*k].is_number()),
        _ => false,
    };
    let lead = handout::Lead {
        db: tx,
        c: &c,
        token: key,
        task,
        actor,
        info,
    };
    let mut standing = V::Null;
    let mut result = match name {
        _ if sealed && external => {
            let context = json!({"channel":channel,"folder":info["folder"],"review_root":info["review_root"]});
            tx.execute(
                "INSERT INTO panel_outbox(task, token, tool, args, context) VALUES(?1,?2,?3,?4,?5)",
                params![task, key, name, args.to_string(), context.to_string()],
            )?;
            json!({"sealed":true,"pending":tx.last_insert_rowid(),"executed":false,"delivery":"After reveal"})
        }
        "room_turn" => choose_turn(&lead, args)?,
        "room_update" => {
            let kind = text(args, "kind");
            let body = text(args, "text");
            ensure!(!body.trim().is_empty(), "Enter an update");
            let id = ops::ticket(tx, kind, body, &actor, "", "", &task)?;
            if !matches!(kind, "blocker" | "question") {
                tx.execute("UPDATE records SET state='saved' WHERE id=?1", [id])?;
            }
            for field in ["supersedes", "resolves"] {
                if let Some(older) = args[field]
                    .as_i64()
                    .or_else(|| text(args, field).parse().ok())
                    .filter(|n| *n > 0)
                {
                    ensure!(tx.execute(
                        "UPDATE records SET state=?1,result=?2 WHERE id=?3 AND kind=?4 AND actor!='user' AND id!=?5 AND NOT EXISTS(SELECT 1 FROM pinned WHERE id=?3) AND NOT EXISTS(SELECT 1 FROM panel_turns p WHERE p.task=records.task AND p.visible=0)",
                        params![field, id.to_string(), older, kind,id],
                    )?==1,"No matching shared record to replace. Preserve owner decisions and pins, and record the disagreement separately.");
                }
            }
            if !sealed && matches!(kind, "progress" | "handoff" | "blocker") {
                post(tx, channel, &actor, body, &task, kind)?;
            }
            activity(tx, &task, &actor, kind, body)?;
            json!({"id":id,"task_id":task,"by":actor,"sealed":sealed})
        }
        "room_task" => {
            ensure!(
                matches!(
                    action,
                    "claim" | "update" | "create" | "delegate" | "offer" | "accept" | "release"
                ),
                "Unknown task operation {action}"
            );
            let mut cmd = json!({"action":action,"task_id":target});
            for k in [
                "title",
                "owner",
                "details",
                "update",
                "status",
                "priority",
                "depends_on",
                "next_action",
                "labels",
                "paths",
                "next_action_state",
            ] {
                if !args[k].is_null() && args[k] != "" {
                    cmd[k] = args[k].clone();
                }
            }
            if let Some(owner) = args["owner"].as_str().filter(|o| !o.is_empty()) {
                cmd["owner"] = json!(owner.trim_start_matches('@'));
            }
            match action {
                "create" => {
                    cmd["task_id"] = V::Null;
                    if text(&cmd, "owner").is_empty() && text(args, "next_action_state") == "ready"
                    {
                        cmd["owner"] = json!(actor);
                    }
                }
                "claim" => {
                    ensure!(
                        tx.query_row(
                            "SELECT owner='' OR owner=?1 FROM work WHERE id=?2",
                            params![actor, target],
                            |r| r.get::<_, bool>(0)
                        )?,
                        "This task already has an owner. Use a handoff to transfer it."
                    );
                    cmd["action"] = json!("update");
                    cmd["owner"] = json!(actor);
                }
                "update" if target == task => {
                    if cmd["owner"] == actor {
                        cmd.as_object_mut().unwrap().remove("owner");
                    }
                    ensure!(
                        cmd.get("owner").is_none()
                            && cmd.get("status").is_none()
                            && cmd.get("next_action_state").is_none(),
                        "Return a handoff to change the running assignment"
                    );
                    if let Some(tags) = cmd.get("labels") {
                        tx.execute("DELETE FROM tags WHERE task=?1", [&task])?;
                        for tag in tags.as_array().into_iter().flatten() {
                            tx.execute(
                                "INSERT OR IGNORE INTO tags(task,label) VALUES(?1,?2)",
                                params![task, tag.as_str()],
                            )?;
                        }
                    }
                    Workspace::apply_in(tx, revision(&tx)?, &cmd)?;
                    cmd = V::Null;
                }
                "update" if cmd["status"] == "working" && cmd["next_action_state"] != "ready" => {
                    let (owner, has_turn): (String, bool) = tx
                        .query_row(
                            "SELECT owner,EXISTS(SELECT 1 FROM jobs WHERE task=work.id) FROM work WHERE id=?1",
                            [target],
                            |r| Ok((r.get(0)?, r.get(1)?)),
                        )
                        .optional()?
                        .context("Task no longer exists")?;
                    ensure!(
                        cmd["owner"] == actor
                            || cmd["owner"].is_null() && (owner == actor || has_turn),
                        "Nobody starts because a card stands on Working. Hand it out with action delegate, task_id and owner."
                    );
                }
                "delegate" => {
                    let mut work = args.clone();
                    work["to"] = args["owner"].clone();
                    work["task_id"] = json!(if target == task { "" } else { target });
                    if text(args, "details").is_empty() {
                        work["details"] = args["update"].clone();
                    }
                    standing = lead.hand_out(&[work])?.remove(0);
                    cmd = json!({"created":standing["task_id"]});
                }
                "accept" => {
                    cmd["owner"] = json!(actor);
                }
                _ => {}
            }
            let folder = handout::workspace(info).as_str().unwrap_or_default();
            start::work_alone(tx, &c, &mut cmd, folder)?;
            let id = if cmd.is_null() {
                task.to_owned()
            } else if let Some(id) = cmd["created"].as_str() {
                id.to_owned()
            } else if matches!(action, "offer" | "accept") {
                files::guard(tx, &cmd)?;
                ensure!(
                    members::member(&c, text(&cmd, "owner")),
                    "Choose a teammate for the transfer"
                );
                if action == "offer" {
                    cmd["action"] = json!("delegate");
                    ensure!(
                        tx.query_row(
                            "SELECT owner=?1 FROM work WHERE id=?2",
                            params![actor, target],
                            |r| r.get::<_, bool>(0)
                        )?,
                        "The current assignee can offer a transfer"
                    );
                }
                // Existing scheduled work retains its route until acceptance.
                ensure!(!tx.query_row("SELECT EXISTS(SELECT 1 FROM jobs WHERE task=?1 AND (state='running' OR phase IN ('review','correct','deliver') OR json_extract(info,'$.panel') IS NOT NULL OR json_extract(info,'$.record') IS NOT NULL))",[target],|r|r.get::<_,bool>(0))?,"Finish the running assignment or pending review first");
                let transferred = Workspace::apply_in(tx, revision(tx)?, &cmd)?;
                if action == "accept" {
                    let pending: Option<String> = tx
                        .query_row("SELECT info FROM jobs WHERE task=?1", [target], |r| {
                            r.get(0)
                        })
                        .optional()?;
                    if let Some(raw) = pending {
                        let mut info: V = serde_json::from_str(&raw)?;
                        scheduler::pin_route(&mut info, &c, actor);
                        info["lead"] = json!(actor);
                        info["model"] = V::Null;
                        info["recovery"] = json!(
                            "Accepted task transfer. Check the existing work and history before continuing."
                        );
                        tx.execute(
                            "UPDATE jobs SET actor=?1,info=?2 WHERE task=?3",
                            params![actor, info.to_string(), target],
                        )?;
                    }
                }
                if action == "accept" && c["goal"]["id"] == target {
                    let mut settings = c.clone();
                    settings["goal"]["owner"] = json!(actor);
                    save(tx, &settings)?;
                }
                transferred
            } else {
                ops::task(tx, &c, &cmd)?
            };
            if action == "create" {
                tx.execute(
                    "INSERT INTO subtasks(parent,child) VALUES(?1,?2)",
                    params![task, id],
                )?;
            }
            for key in [
                "attachments",
                "evidence",
                "acceptance",
                "wait_on",
                "close_reason",
            ] {
                if !args[key].is_null() && args[key] != "" && args[key] != json!([]) {
                    activity(tx, &id, &actor, key, &args[key].to_string())?;
                }
            }
            let pending: Option<String> = tx
                .query_row("SELECT recipient FROM handoff WHERE task=?1", [&id], |r| {
                    r.get(0)
                })
                .optional()?;
            let mut receipt = json!({"task_id":id,"by":actor,"pending":pending});
            if standing.is_object() {
                for key in ["to", "state", "note"] {
                    receipt[key] = standing[key].clone();
                }
            }
            receipt
        }
        "room_followup"
            if action == "resolve"
                && args["followup_ids"]
                    .as_array()
                    .is_some_and(|v| !v.is_empty()) =>
        {
            let mut replies = vec![];
            for id in args["followup_ids"].as_array().unwrap() {
                let mut item = args.clone();
                item.as_object_mut().unwrap().remove("followup_ids");
                item["followup_id"] = id.clone();
                replies.push(invoke(tx, key, name, &item, (task, actor, info))?);
            }
            json!({"state":"resolved","results":replies})
        }
        "room_followup" | "room_review" => {
            let review = name == "room_review";
            let kind = if review { "review" } else { "followup" };
            let body = if text(args, "text").is_empty() {
                text(args, "result")
            } else {
                text(args, "text")
            };
            if matches!(action, "request" | "create" | "open") {
                let who = text(args, if review { "reviewer" } else { "assigned_to" })
                    .trim_start_matches('@');
                let reference = text(args, "revision");
                if review {
                    ensure!(
                        !who.is_empty()
                            && !who.eq_ignore_ascii_case(actor)
                            && !reference.trim().is_empty(),
                        "Choose a different reviewer and specify the revision"
                    );
                    ensure!(
                        who == "user" || members::member(&c, who),
                        "Unknown reviewer"
                    );
                    // A fresh revision replaces the pending request, without losing
                    // its history. Its message closes unless it is being answered.
                    tx.execute("UPDATE records SET state='superseded' WHERE kind='review' AND task=?1 AND actor=?2 AND recipient=?3 AND state IN ('approved','open','answered')",params![target,actor,who])?;
                }
                ensure!(
                    matches!(who, "" | "user") || members::member(&c, who),
                    "@{who} is not on the team"
                );
                let id = ops::ticket(tx, kind, body, actor, who, reference, target)?;
                if review {
                    capture(tx, id, info, args)?;
                }
                // One to the user is theirs to read, and a quiet one waits in
                // the teammate's inbox.
                let mut receipt = json!({"id":id,"assigned_to":who});
                if args["notify"] != false && members::member(&c, who) {
                    messages::ask(tx, &c, id, (target, task), who, channel)?;
                    if !enabled(&c, who) {
                        receipt["note"] = json!(format!(
                            "@{who} is stopped and gets this once the user resumes them. The user sees that it waits."
                        ));
                    }
                }
                activity(tx, target, &actor, kind, body)?;
                receipt
            } else {
                ensure!(
                    matches!(action, "respond" | "resolve" | "cancel"),
                    "Choose request, respond, resolve or cancel"
                );
                let ident = &args[if review { "review_id" } else { "followup_id" }];
                let id = ident
                    .as_i64()
                    .or_else(|| ident.as_str()?.parse().ok())
                    .context("Request ID required")?;
                let linked: String = tx.query_row(
                    "SELECT coalesce(task,'') FROM records WHERE id=?1 AND kind=?2",
                    params![id, kind],
                    |r| r.get(0),
                )?;
                if review && action != "cancel" {
                    let (author, rev): (String, String) =
                        tx.query_row("SELECT actor,ref FROM records WHERE id=?1", [id], |r| {
                            Ok((r.get(0)?, r.get(1)?))
                        })?;
                    ensure!(
                        author != actor && !rev.is_empty() && rev == text(args, "revision"),
                        "Respond with the exact revision you inspected"
                    );
                    ensure!(!body.trim().is_empty(), "Include your review evidence");
                    if text(args, "verdict") == "approved" {
                        ensure!(
                            args["critical"].as_array().is_none_or(Vec::is_empty),
                            "Resolve outstanding critical findings before approval"
                        );
                        verify_artifacts(tx, id)?;
                    }
                }
                let state = if action == "cancel" {
                    "cancelled"
                } else if review && !text(args, "verdict").is_empty() {
                    text(args, "verdict")
                } else {
                    "resolved"
                };
                ensure!(tx.execute("UPDATE records SET state=?1,result=?2 WHERE id=?3 AND kind=?4 AND state='open' AND (recipient=?5 OR (actor=?5 AND ?1='cancelled'))",params![state,args.to_string(),id,kind,actor])?==1,"No open request");
                // The turn for it is not needed any more, unless it is this one.
                tx.execute(
                    "DELETE FROM jobs WHERE json_extract(info,'$.record')=?1 AND state!='running'",
                    [id],
                )?;
                let (kind, words) = if action == "cancel" {
                    let why = if body.is_empty() { "No reason given." } else { body };
                    ("cancelled", format!("#{id} was cancelled by @{actor}. {why}"))
                } else {
                    (kind, body.to_owned())
                };
                activity(tx, &linked, actor, kind, &words)?;
                messages::heard(tx, id, (actor, kind, &words))?;
                json!({"id":id,"state":state})
            }
        }
        "room_skill" => {
            let skills = &c["agents"][actor]["skills"];
            if action == "load" {
                skills
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|s| s["name"] == args["name"])
                    .context("Skill not installed in this room")?
                    .clone()
            } else {
                skills.clone()
            }
        }
        "room_goal" => {
            if matches!(action, "complete" | "block") {
                let goal = &c["goal"];
                ensure!(
                    goal["owner"] == actor && goal["id"] == args["goal_id"],
                    "Goal changed"
                );
                ensure!(goal["id"] == task, "Use room_turn for the current assignment");
                let op = if action == "complete" { "finish" } else { "block" };
                let staged = choose_turn(&lead, &json!({"action":op,"text":args["evidence"]}))?;
                activity(tx, task, actor, "goal_report", text(args, "evidence"))?;
                staged
            } else {
                c["goal"].clone()
            }
        }
        "room_decision" if action == "open" => {
            let mut settings = c.clone();
            settings["channel"] = json!(channel);
            let members = strings(args, "participants")?;
            let brief = format!(
                "{}\nCriteria {}\nInputs {}",
                text(args, "question"),
                args["criteria"],
                args["inputs"]
            );
            if !members.is_empty() {
                let participants: Vec<_> =
                    members.iter().map(|s| s.trim_start_matches('@')).collect();
                for who in &participants {
                    ensure!(enabled(&settings, who), "Unavailable reviewer @{who}");
                }
                settings["agents"]
                    .as_object_mut()
                    .context("Missing team")?
                    .retain(|k, _| participants.contains(&k.as_str()));
            }
            let id = decisions::project_review(tx, &settings, &task, channel, &actor, &brief)?;
            tx.execute("UPDATE jobs SET info=json_set(info,'$.panel_wait',?1,'$.panel_pending',json('true')) WHERE token=?2",params![id,key])?;
            activity(tx, &task, &actor, "panel", text(args, "question"))?;
            json!({"panel":id})
        }
        "room_decision" if action == "submit" => {
            let stage = info["round"].as_u64().context("Not a panel turn")?;
            let id = text(&info, "panel");
            ensure!(text(args, "decision_id") == id, "Stale decision");
            let current = decisions::state(tx, channel)?;
            let requested = text(args, "stage");
            ensure!(
                current["id"] == id
                    && current["stage"] == stage
                    && current["visible"] == false
                    && (requested.is_empty()
                        || requested == stage.to_string()
                        || requested.eq_ignore_ascii_case(text(&current, "name")))
                    && ["revision", "epoch"]
                        .iter()
                        .all(|k| args[*k].as_i64().unwrap_or(0) == 0),
                "Stale decision round. Read the current decision and contribute to the assigned round."
            );
            ensure!(args["payload"].is_object(), "Provide the contribution");
            // The evidence and the ballot have independent meanings. A malformed
            // ballot leaves the evidence intact and never supplies a decision.
            let ballot = if stage == 3 && let Some(vote) = args["payload"].get("vote") {
                match vote.as_str() {
                    Some("YES" | "NO" | "ABSTAIN") => {
                        choose_turn(&lead, &json!({"action":"vote","vote":vote}))?
                    }
                    _ => json!({"staged":false,"error":"Use YES, NO or ABSTAIN in the vote field"}),
                }
            } else {
                V::Null
            };
            let response = args["payload"].to_string();
            let record = ops::ticket(tx, "decision", &response, &actor, "", id, &task)?;
            activity(
                tx,
                &task,
                &actor,
                "panel_submission",
                &format!("Saved response {record}"),
            )?;
            json!({"saved":record,"stage":stage,"ballot":ballot,"next":"Include this contribution in your final answer to end your turn."})
        }
        "room_decision" if action == "get" => {
            let mut current = decisions::state(tx, channel)?;
            ensure!(
                text(args, "decision_id").is_empty() || current["id"] == args["decision_id"],
                "This chat has no matching open decision"
            );
            if current.is_object() {
                current["revealed"] = json!(decisions::visible_record(tx, text(&current, "id"))?);
                current["revision"] = json!(0);
                current["epoch"] = json!(0);
            }
            current
        }
        "room_image" => image_source(tx, text(args, "url"), actor)?,
        "room_markup" => {
            let source = text(args, "image");
            let mut material = if source.starts_with("/drafts/") || source.contains("/uploads/") {
                image_source(tx, source, actor)?
            } else {
                materials::preview(source)?
            };
            let mut notes = material["notes"].as_array().cloned().unwrap_or_default();
            for mark in args["marks"].as_array().into_iter().flatten() {
                let note = mark["note"]
                    .as_str()
                    .or_else(|| mark["text"].as_str())
                    .unwrap_or_default();
                notes.push(json!({"point":mark.to_string(),"note":note}));
            }
            if args["post"] == false {
                let id = nonce()?;
                material["notes"] = json!(notes);
                material["summary"] = args["summary"].clone();
                tx.execute(
                    "INSERT INTO markup_drafts(id,actor,material) VALUES(?1,?2,?3)",
                    params![id, actor, material.to_string()],
                )?;
                json!({"posted":false,"url":format!("/drafts/{id}")})
            } else {
                post(tx, channel, actor, text(args, "summary"), task, "markup")?;
                let id = tx.last_insert_rowid();
                materials::attach(tx, id, &json!({"attachment":material}), &mut String::new())?;
                for note in notes {
                    tx.execute(
                        "INSERT INTO remarks(post,point,note) VALUES(?1,?2,?3)",
                        params![id, text(&note, "point"), text(&note, "note")],
                    )?;
                }
                activity(tx, task, actor, "markup", text(args, "summary"))?;
                json!({"posted":true,"post":id,"url":format!("/uploads/{id}")})
            }
        }
        "room_repository" | "room_team_builder" => requests::tool(tx, &c, task, actor, name, args)?,
                _ => bail!("No connected handler for {name}"),
    };
    messages::settle(tx, &c)?;
    if name == "room_task"
        && let Some(card) = result["task_id"].as_str()
        && let Some(hint) = messages::hint(tx, card, actor)?
    {
        result["note"] = json!(hint);
    }
    // Workspace operations are also used from the owner UI. Preserve the
    // actual agent's attribution in this transaction.
    tx.execute(
        "UPDATE history SET actor=?1 WHERE id>?2 AND actor='user'",
        params![actor, start],
    )?;
    if event.is_object() {
        event["returned_bytes"] = json!(result.to_string().len());
    }
    tx.execute(
        "INSERT INTO tool_events(token,label,event) VALUES(?1,?2,?3)",
        params![key, name, event.to_string()],
    )?;
    Ok(result)
}

fn capture(db: &Connection, id: i64, info: &V, args: &V) -> Result<()> {
    for path in strings(args, "files")? {
        let root = Path::new(text(info, "review_root"));
        ensure!(
            root.is_absolute(),
            "No local checkout to capture. Supply the artifact in the linked project or use an explicit revision."
        );
        let root = root.canonicalize()?;
        let reference = root.join(&path);
        let location = reference
            .canonicalize()
            .with_context(|| format!("Cannot capture {path}"))?;
        ensure!(
            location.starts_with(&root) && location.is_file(),
            "Expected a project file: {path}"
        );
        let bytes = fs::read(&location)?;
        let hash = format!("{:x}", Sha256::digest(&bytes));
        db.execute("INSERT OR IGNORE INTO review_files(record,path,location,hash,bytes) VALUES(?1,?2,?3,?4,?5)",params![id,path,reference.to_str().context("Invalid project path")?,hash,bytes])?;
    }
    Ok(())
}

fn verify_artifacts(db: &Connection, id: i64) -> Result<()> {
    let mut q = db.prepare("SELECT path,location,hash,bytes FROM review_files WHERE record=?1")?;
    let mut it = q.query([id])?;
    while let Some(r) = it.next()? {
        let expected = r.get_ref(2)?.as_str()?;
        let bytes = fs::read(r.get_ref(1)?.as_str()?)?;
        ensure!(
            format!("{:x}", Sha256::digest(&bytes)) == expected
                && bytes == r.get_ref(3)?.as_blob()?,
            "{} changed since the request. Review the new revision.",
            r.get_ref(0)?.as_str()?
        );
    }
    Ok(())
}

fn image_source(db: &Connection, source: &str, actor: &str) -> Result<V> {
    if let Some(id) = source.strip_prefix("/drafts/") {
        let raw: String = db
            .query_row(
                "SELECT material FROM markup_drafts WHERE id=?1 AND actor=?2",
                params![id, actor],
                |r| r.get(0),
            )
            .optional()?
            .context("No matching draft for this author")?;
        return Ok(serde_json::from_str(&raw)?);
    }
    visible_material(db, attachment_id(source)?, actor)
}

fn visible_material(db: &Connection, post: i64, actor: &str) -> Result<V> {
    ensure!(!db.query_row("SELECT EXISTS(SELECT 1 FROM posts p JOIN panel_turns t ON t.task=p.task WHERE p.id=?1 AND t.visible=0 AND t.actor!=?2)",params![post,actor],|r|r.get::<_,bool>(0))?,"Sealed until this round is revealed");
    materials::get(db, post)
}

fn attachment_id(source: &str) -> Result<i64> {
    Ok(source
        .rsplit_once("/uploads/")
        .context("Select a room attachment")?
        .1
        .parse()?)
}

/// Shared by the local CLI, the MCP interface and the paired worker.
pub fn journal_sql(kind: &str) -> Result<&'static str> {
    Ok(match kind {
        "tasks" => {
            "SELECT json_object('id',w.id,'title',w.title,'owner',w.owner,'pending',(SELECT recipient FROM handoff WHERE task=w.id),'status',w.status,'details',w.details,'next',w.next,'parent',s.parent) AS doc FROM work w LEFT JOIN subtasks s ON w.id=s.child WHERE w.id NOT IN (SELECT task FROM chat_dispatch UNION ALL SELECT task FROM deleted_cards UNION ALL SELECT task FROM between_teammates)"
        }
        "history" => {
            "SELECT json_object('id',id,'task',task,'by',actor,'kind',kind,'body',body,'at',created) AS doc FROM history WHERE task NOT IN (SELECT task FROM panel_turns WHERE visible=0) ORDER BY id"
        }
        "posts" => {
            "SELECT json_object('id',id,'channel',channel,'by',actor,'kind',kind,'task',task,'body',body,'at',created) AS doc FROM posts WHERE NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=posts.task AND t.visible=0) ORDER BY id"
        }
        "records" => {
            "SELECT json_object('id',id,'by',actor,'kind',kind,'task',task,'text',body,'state',state,'result',result,'reference',ref,'at',created) AS doc FROM records WHERE NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=records.task AND t.visible=0) ORDER BY id"
        }
        "turns" => {
            "SELECT json_object('id',id,'run',run,'by',actor,'task',task,'turn',turn,'phase',phase,'reason',reason,'at',created,'data',json_remove(data,'$.reply.key')) AS doc FROM receipts WHERE task NOT IN (SELECT task FROM panel_turns WHERE visible=0) ORDER BY id"
        }
        "attempts" | "prompts" => {
            "SELECT json_object('id',rowid,'run',run,'by',actor,'model',model,'effort',effort,'task',task,'prompt',prompt,'error',error,'saved',json_remove((SELECT data FROM pending_replies p WHERE p.token=attempts.token),'$.reply.key'),'at',started) AS doc FROM attempts WHERE task NOT IN (SELECT task FROM panel_turns WHERE visible=0) ORDER BY rowid"
        }
        "tools" => {
            "SELECT json_object('id',e.id,'attempt',a.rowid,'run',a.run,'by',a.actor,'task',a.task,'tool',e.label,'event',json(e.event),'at',e.created) AS doc FROM tool_events e JOIN attempts a ON e.token=a.token WHERE a.task NOT IN (SELECT task FROM panel_turns WHERE visible=0) ORDER BY e.id"
        }
        _ => anyhow::bail!("Choose tasks, history, posts, records, turns, prompts or tools"),
    })
}

fn read(db: &Connection, c: &V, actor: &str, args: &V) -> Result<V> {
    let section = text(args, "section");
    let journal = section.strip_prefix("journal/").or_else(|| {
        matches!(
            section,
            "tools" | "turns" | "prompts" | "attempts" | "history"
        )
        .then_some(section)
    });
    let mut out = if let Some(kind) = journal {
        view::rows(db, journal_sql(kind)?)?
    } else {
        match section {
            "participants" => return Ok(c["agents"].clone()),
            "overview" | "" => {
                return Ok(
                    json!({"goal":c["goal"],"team":c["agents"],"folders":c["linked_folders"],"attachments":materials::library(db)?}),
                );
            }
            "tasks" => view::rows(
                db,
                "SELECT json_object('id',w.id,'task_id',w.id,'title',w.title,'owner',w.owner,'pending',(SELECT recipient FROM handoff WHERE task=w.id),'status',w.status,'details',w.details,'next',w.next,'execution_state',j.state,'parent',s.parent,'history',json((SELECT json_group_array(json_object('id',id,'by',actor,'kind',kind,'body',body,'at',created) ORDER BY id) FROM history WHERE task=w.id)),'depends_on',json((SELECT json_group_array(dependency) FROM edge WHERE task=w.id)),'message',json((SELECT json_object('id',r.id,'kind',r.kind,'by',r.actor,'state',r.state) FROM between_teammates m JOIN records r ON r.id=m.record WHERE m.task=w.id))) FROM work w LEFT JOIN jobs j ON j.task=w.id LEFT JOIN subtasks s ON s.child=w.id WHERE w.id NOT IN (SELECT task FROM chat_dispatch UNION ALL SELECT task FROM deleted_cards)",
            )?,
            "messages" | "posts" => view::rows(
                db,
                "SELECT json_object('id',p.id,'task_id',p.task,'by',p.actor,'channel',p.channel,'text',p.body,'at',p.created,'attachment',CASE WHEN m.hash IS NOT NULL THEN '/uploads/'||p.id END) FROM posts p LEFT JOIN material m ON m.post=p.id WHERE NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=p.task AND t.visible=0) ORDER BY p.id",
            )?,
            "review_artifact" => {
                let exact = text(args, "query")
                    .split_once(':')
                    .and_then(|(id, path)| Some((id.parse::<i64>().ok()?, path)));
                let mut q=db.prepare("SELECT f.record,f.path,f.hash,f.bytes,r.task,f.location FROM review_files f JOIN records r ON r.id=f.record WHERE (?1 IS NULL OR (f.record=?1 AND f.path=?2)) AND NOT EXISTS(SELECT 1 FROM panel_turns p WHERE p.task=r.task AND p.visible=0) ORDER BY f.record,f.path")?;
                q.query_map(params![exact.map(|(id,_)|id),exact.map(|(_,path)|path)],|r|{
                    let id:i64=r.get(0)?;
                    let path:String=r.get(1)?;
                    let bytes=r.get_ref(3)?.as_blob()?;
                    use base64::Engine;
                    let content=match std::str::from_utf8(bytes){
                        Ok(body)=>json!({"text":body}),
                        Err(_)=>json!({"encoded":base64::engine::general_purpose::STANDARD.encode(bytes)})
                    };
                    let current=fs::read(r.get_ref(5)?.as_str()?).ok().map(|b|b==bytes);
                    Ok(json!({"id":id,"matches_current_file":current,"key":format!("{id}:{path}"),"task_id":r.get::<_,String>(4)?,"path":path,"hash":r.get::<_,String>(2)?,"content":content}))
                })?.collect::<rusqlite::Result<Vec<_>>>()?
            }
            "patches" => view::rows(
                db,
                "SELECT json_object('task_id',task,'path',path,'base',base,'candidate',candidate,'published',published) FROM file_edits",
            )?,
            _ => view::rows(
                db,
                "SELECT json_object('id',id,'task_id',task,'owner',recipient,'by',actor,'kind',kind,'text',body,'result',result,'ref',ref,'status',state,'at',created) FROM records WHERE NOT EXISTS(SELECT 1 FROM panel_turns p WHERE p.task=records.task AND p.visible=0) ORDER BY id",
            )?,
        }
    };
    let query = text(args, "query").to_lowercase();
    out.retain(|v| {
        let category = match section {
            "inbox" => v["status"] == "open" && v["owner"] == actor,
            "reviews" => v["kind"] == "review",
            "followups" => v["kind"] == "followup",
            // A message is no task. Who has its card's id can still read it.
            "tasks" => v["message"].is_null() || !text(args, "task_id").is_empty(),
            "memory" | "spec" | "decision" | "reference" => v["kind"] == section,
            _ => true,
        };
        category
            && ["owner", "task_id", "status"].iter().all(|k| {
                text(args, k).is_empty()
                    || v[*k] == args[*k]
                    || (*k == "task_id" && v["task"] == args[*k])
            })
            && (query.is_empty() || v.to_string().to_lowercase().contains(&query))
            && args["after_id"]
                .as_i64()
                .is_none_or(|n| n <= 0 || v["id"].as_i64().is_none_or(|m| m > n))
    });
    let total = out.len();
    let skip = args["offset"].as_u64().unwrap_or_default() as usize;
    let mut items = out.into_iter().skip(skip).collect::<Vec<_>>();
    if let Some(n) = args["limit"].as_u64().filter(|n| *n > 0) {
        items.truncate(n as usize);
    }
    Ok(json!({"items":items,"total":total,"offset":skip}))
}
