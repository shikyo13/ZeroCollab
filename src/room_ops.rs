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
    start::check(start::team(&c["agents"]))?;
    members::heir(&c["agents"], text(c, "lead"), text(c, "backup"))
        .filter(|k| enabled(c, k))
        .context("Choose a lead who is not stopped")
}
pub(super) fn agents(c: &V, name: &str) -> Result<()> {
    if !members::member(c, name) {
        // On an empty team no name helps, so the refusal says that instead.
        start::check(start::team(&c["agents"]).filter(|m| *m == start::Missing::Teammate))?;
        ensure!(!name.is_empty(), "Choose a teammate first");
        bail!("@{name} is not on the team");
    }
    Ok(())
}
pub(super) fn ticket(
    db: &Connection,
    key: &str,
    txt: &str,
    who: &str,
    recipient: &str,
    rev: &str,
    id: &str,
) -> Result<i64> {
    ensure!(!txt.is_empty(), "Enter a description");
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
pub(super) fn assignment_fields(db: &Connection, c: &V, id: &str, source: &V) -> Result<()> {
    let mut cmd = json!({"action":"update","task_id":id});
    for key in ["paths", "depends_on", "labels", "priority", "next_action"] {
        if !source[key].is_null() {
            cmd[key] = source[key].clone();
        }
    }
    if cmd.as_object().unwrap().len() > 2 {
        task(db, c, &cmd)?;
    }
    Ok(())
}

pub(super) fn message(db: &Connection, c: &V, cmd: &V) -> Result<()> {
    let channel = text(cmd, "channel");
    let msg = text(cmd, "update");
    ensure!(!msg.trim().is_empty(), "Enter a message");
    ensure!(
        channel == text(c, "channel"),
        "Chat changed. Review your message before sending."
    );
    // Only owner messages enter this route. A single post may wake several
    // agents, but a repeated name or alias must not start a second turn.
    let addresses = crate::mentions::addresses(&c["agents"], msg, text(cmd, "route"));
    let address = addresses.first().copied().unwrap_or_default();
    let mut recipients = Vec::new();
    if address == "all" {
        ensure!(c["agents"].get("all").is_none(), "Rename the existing @all profile before using a team address");
        recipients = c["agents"].as_object().context("Missing roster")?.keys()
            .map(String::as_str).filter(|k| enabled(c, k)).collect();
        // Earlier clients allowed a plain note containing @all. Only their
        // explicit team sends carried a roster. The composer supplies one
        // for a team mention at any position.
        if cmd.get("confirmed_team").is_none() && text(cmd, "route").is_empty()
            && !msg.starts_with('@') && cmd["run"] != true
        {
            recipients.clear();
        } else {
            start::check(start::team(&c["agents"]))?;
            ensure!(cmd["confirmed_team"] == json!(recipients),
                "Confirm the current team before asking everyone");
        }
    } else {
        for name in addresses {
            let who = if name == "manager" { lead(c)? } else { name };
            agents(c, who)?;
            if !recipients.contains(&who) {
                recipients.push(who);
            }
        }
    }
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
                "SELECT actor,body FROM posts WHERE id=?1 AND channel=?2 AND NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=posts.task AND t.visible=0)",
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
    let post_id = db.last_insert_rowid();
    materials::attach(db, post_id, cmd, &mut brief)?;
    activity(db, "", "user", "message", &posted)?;
    if panel {
        return decisions::start(db, c, &brief, &recipients, cmd["automatic"] == true);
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
        db.execute(
            "INSERT INTO chat_turns(task,channel,actor,post) VALUES(?1,?2,?3,?4)",
            params![id, channel, who, post_id],
        )?;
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
/// What whoever asked hears when the user removes their message.
const DROPPED: &str = "The user removed this message.";
// Called inside the room command transaction. A transfer offer belongs to
// the discarded run. Paused or interrupted runs keep it for explicit retry.
fn cancel_pending(db: &Connection, id: &str) -> Result<bool> {
    let removed = db.execute("DELETE FROM jobs WHERE task=?1 AND state!='running'", [id])? == 1;
    if removed {
        db.execute("DELETE FROM handoff WHERE task=?1", [id])?;
    }
    Ok(removed)
}
// Apply a goal action to its own descendants in the same transaction. Other
// goals, general questions and tasks sharing a worker keep their state.
fn goal_tree(db: &Connection, c: &V, root: &str, action: &str) -> Result<()> {
    let stopping = matches!(action, "complete" | "withdrawn");
    let mut q=db.prepare_cached("WITH RECURSIVE tree(id) AS (VALUES(?1) UNION SELECT s.child FROM subtasks s JOIN tree t ON s.parent=t.id) SELECT j.task,j.state,j.token FROM jobs j JOIN tree ON tree.id=j.task")?;
    let jobs = q
        .query_map([root], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (task, state, token) in jobs {
        if action == "resume" {
            if state == "goal_pause" {
                db.execute("UPDATE jobs SET state='queued',due=unixepoch(),info=json_set(info,'$.recovery','Goal resumed. Inspect current work before continuing. Preserve completed actions.') WHERE task=?1",[&task])?;
                db.execute("UPDATE work SET status='open' WHERE id=?1", [&task])?;
            }
            continue;
        }
        if state == "running" {
            db.execute(
                "UPDATE attempts SET error=?2 WHERE token=?1",
                params![token, format!("Owner goal action: {action}")],
            )?;
            db.execute("UPDATE jobs SET state='goal_pause',token='',info=json_set(info,'$.reason','Goal paused') WHERE task=?1",[&task])?;
            db.execute("UPDATE work SET status='blocked' WHERE id=?1", [&task])?;
        }
        if stopping {
            cancel_pending(db, &task)?;
            if task != root && !messages::withdraw(db, &task, "withdraw", "The user closed the goal it belongs to.")? {
                db.execute(
                    "UPDATE work SET status='open' WHERE id=?1 AND status IN ('working','blocked')",
                    [&task],
                )?;
                activity(db, &task, "user", "withdraw", "Parent goal closed")?;
            }
        }
    }
    if stopping {
        let mut panels=db.prepare_cached("WITH RECURSIVE tree(id) AS (VALUES(?1) UNION SELECT s.child FROM subtasks s JOIN tree t ON s.parent=t.id) SELECT p.channel FROM project_panels link JOIN panels p ON link.panel=p.id JOIN tree t ON t.id=link.parent WHERE p.closed=0")?;
        let chats = panels
            .query_map([root], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for channel in chats {
            let mut settings = c.clone();
            settings["channel"] = json!(channel);
            decisions::control(db, &settings, "panel_end", &decisions::state(db, &channel)?)?;
        }
    }
    Ok(())
}
/// Everything a move or a decision can change on a card, so that Undo can put
/// it back exactly.
pub(super) fn before(db: &Connection, id: &str) -> Result<V> {
    let card: String = db.query_row(
        "SELECT json_object('task',w.id,'owner',w.owner,'status',w.status,'submitted',w.submitted,'reviewer',w.reviewer,'approved',w.approved,\
         'archived',EXISTS(SELECT 1 FROM archived_cards a WHERE a.task=w.id),\
         'handoff',(SELECT recipient FROM handoff h WHERE h.task=w.id),\
         'job',(SELECT json_object('id',j.id,'phase',j.phase,'actor',j.actor,'state',j.state,'token',j.token,'due',j.due,'info',j.info) FROM jobs j WHERE j.task=w.id)) \
         FROM work w WHERE w.id=?1",
        [id],
        |r| r.get(0),
    )?;
    Ok(serde_json::from_str(&card)?)
}
/// Keeps what Undo needs for the card as it is now. `said` is the entry of the
/// owner's words, which go with it. What happens to a goal's card reaches its
/// whole tree and is changed back from the goal bar instead.
pub(super) fn keep_undo(db: &Connection, c: &mut V, mut undo: V, to: &str, said: Option<i64>) -> Result<()> {
    if c["goal"]["id"] == undo["task"] {
        c["undo_move"] = V::Null;
        return Ok(());
    }
    undo["changed"] = json!(db.query_row(
        "SELECT changed FROM work WHERE id=?1",
        [text(&undo, "task")],
        |r| r.get::<_, i64>(0),
    )?);
    undo["moved_to"] = json!(to);
    undo["said"] = json!(said);
    c["undo_move"] = undo;
    Ok(())
}
pub(super) fn existing_card(db: &Connection, id: &str) -> Result<()> {
    ensure!(!db.query_row("SELECT EXISTS(SELECT 1 FROM deleted_cards WHERE task=?1)", [id], |r| r.get::<_, bool>(0))?, "Card was deleted");
    Ok(())
}

// Issued reviews, chat and completed replies are durable history. Remove
// the live assignment and its links without deleting those records.
fn delete_card(db: &Connection, c: &mut V, id: &str, mut undo: V) -> Result<()> {
    let links: String = db.query_row(
        "SELECT json_group_array(json_array(task,dependency)) FROM edge WHERE task=?1 OR dependency=?1",
        [id], |r| r.get(0),
    )?;
    undo["edges"] = serde_json::from_str(&links)?;
    if c["goal"]["id"] == id {
        undo["goal"] = c["goal"].take();
    }
    db.execute("INSERT INTO deleted_cards(task) VALUES(?1)", [id])?;
    cancel_pending(db, id)?;
    db.execute("DELETE FROM handoff WHERE task=?1", [id])?;
    db.execute("DELETE FROM edge WHERE task=?1 OR dependency=?1", [id])?;
    db.execute("DELETE FROM archived_cards WHERE task=?1", [id])?;
    db.execute("UPDATE work SET status='blocked',owner='' WHERE id=?1", [id])?;
    activity(db, id, "user", "delete_card", "Card deleted")?;
    undo["changed"] = json!(revision(db)?);
    undo["moved_to"] = json!("deleted");
    c["undo_move"] = undo;
    Ok(())
}

pub(super) fn task(db: &Connection, c: &V, cmd: &V) -> Result<String> {
    files::guard(db, cmd)?;
    let mut op = cmd.clone();
    let a = text(cmd, "action");
    let id = text(cmd, "task_id");
    existing_card(db, id)?;
    for dependency in cmd["depends_on"].as_array().into_iter().flatten().filter_map(V::as_str) {
        existing_card(db, dependency)?;
    }
    ensure!(a != "accept", "The recipient must accept this delegation");
    if let Some(stamp) = cmd["edited_at"].as_f64() {
        ensure!(
            db.query_row(
                "SELECT EXISTS(SELECT 1 FROM work WHERE id=?1 AND updated=?2)",
                params![id, stamp],
                |r| r.get::<_, bool>(0)
            )?,
            "This card changed while you were editing. Your draft is still open."
        );
    }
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
        // Who gets a message that stood still can start on it.
        if is_owner && op["status"].is_null() && messages::is_message(db, id)? {
            op["status"] = json!("open");
        }
    }
    let id = Workspace::apply_in(db, revision(db)?, &op)?;
    if a == "revise"
        && let Some(edit) = files::load(db, &id)?
    {
        let note = text(cmd, "update");
        ensure!(!note.trim().is_empty(), "Provide feedback to the editor");
        let reviewer:String=db.query_row("SELECT actor FROM receipts WHERE task=?1 AND run=?2 AND phase='review' ORDER BY turn DESC LIMIT 1",params![id,text(&edit,"run")],|row|row.get(0))?;
        // A reviewer who left is replaced by whoever the editor hands it to.
        let reviewer = Some(reviewer).filter(|k| members::member(c, k));
        let worker = owner(db, &id)?;
        ensure!(
            reviewer.as_deref().is_none_or(|k| enabled(c, k) && k != worker)
                && scheduler::task_turns(db, c, &id)? != 1,
            "Enable the original reviewer and allow two turns to revise a file"
        );
        // Without an owner the card is open again and keeps the feedback.
        if !worker.is_empty() {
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
    }
    if cmd.get("labels").is_some() {
        let labels = strings(cmd, "labels")?;
        db.execute("DELETE FROM tags WHERE task=?1", [&id])?;
        for item in labels {
            ensure!(!item.trim().is_empty(), "Invalid area");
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
        let phase = if cmd["folder"].is_string() {
            "project"
        } else if cmd["direct"] == true {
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
            &json!({"automatic":auto,"folder":cmd["folder"],"verify":cmd["verify"]}),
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
        "steer_task" => {
            ensure!(!msg.trim().is_empty(), "Enter the new direction");
            ensure!(
                db.execute("UPDATE jobs SET due=unixepoch() WHERE task=?1", [id])? == 1,
                "Turn already finished"
            );
            waiting::takes_over(db, id)?;
            scheduler::redirect(db, id)?;
            decisions::revisit(db, c, id)?;
        }
        "pause_task" => {
            db.execute("UPDATE attempts SET error='Paused by user' WHERE token=(SELECT token FROM jobs WHERE task=?1 AND state='running')",[id])?;
            ensure!(db.execute("UPDATE jobs SET state='interrupted',token='',info=json_set(info,'$.reason','Paused by user','$.manual_pause',1) WHERE task=?1 AND state IN ('running','queued')",[id])?==1,"No active turn");
            db.execute("UPDATE work SET status='blocked' WHERE id=?1", [id])?;
        }
        "move_card" | "delete_card" | "archive_card" | "restore_card" => {
            let current: String = db
                .query_row("SELECT status FROM work WHERE id=?1", [id], |r| r.get(0))
                .optional()?
                .context("Task no longer exists")?;
            if op == "restore_card" {
                db.execute("DELETE FROM archived_cards WHERE task=?1", [id])?;
            } else {
                ensure!(!db.query_row("SELECT EXISTS(SELECT 1 FROM jobs WHERE task=?1 AND state='running' UNION ALL SELECT 1 FROM claims WHERE task=?1)",[id],|r|r.get::<_,bool>(0))?,"Pause the running turn first");
                if op == "archive_card" {
                    ensure!(current == "done", "Close the task first");
                    db.execute(
                        "INSERT OR IGNORE INTO archived_cards(task) VALUES(?1)",
                        [id],
                    )?;
                } else {
                    // Moving a card never grants file approval or publishes work.
                    let desired = text(b, "status");
                    ensure!(
                        op == "delete_card" || matches!(desired, "open" | "working" | "blocked" | "review" | "done"),
                        "Unknown column"
                    );
                    ensure!(
                        files::load(db, id)?.is_none(),
                        "Use the file review to manage this change"
                    );
                    if messages::is_message(db, id)? {
                        ensure!(
                            op == "delete_card" || desired == "done",
                            "This is a message between teammates and has no place on the board"
                        );
                        messages::withdraw(db, id, op, DROPPED)?;
                        return Ok(());
                    }
                    let undo = before(db, id)?;
                    if op == "delete_card" {
                        return delete_card(db, c, id, undo);
                    }
                    if desired == "done"
                        || (c["goal"]["id"] != id && matches!(desired, "blocked" | "review"))
                    {
                        cancel_pending(db, id)?;
                        db.execute("DELETE FROM handoff WHERE task=?1", [id])?;
                    }
                    if current == "done" {
                        db.execute("DELETE FROM archived_cards WHERE task=?1", [id])?;
                    }
                    if current == "review" && desired == "done" {
                        let (evidence, reviewer, approval): (Option<String>, Option<String>, Option<String>) =
                            db.query_row(
                                "SELECT submitted,reviewer,approved FROM work WHERE id=?1",
                                [id],
                                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                            )?;
                        let note = if msg.is_empty() {
                            "Approved by moving to Done"
                        } else {
                            msg
                        };
                        // The owner can approve work addressed to them. A status
                        // move cannot impersonate another reviewer.
                        if let Some(digest) = evidence.as_deref()
                            && (reviewer.as_deref() == Some("user") || approval == evidence)
                        {
                            if approval != evidence {
                                Workspace::apply_in(
                                    db,
                                    revision(db)?,
                                    &json!({"action":"approve","task_id":id,"reviewer":"user",
                                        "digest":digest,"update":note}),
                                )?;
                            }
                            Workspace::apply_in(
                                db,
                                revision(db)?,
                                &json!({"action":"update","task_id":id,"status":"done"}),
                            )?;
                        } else {
                            // Nothing was handed in, so the word of the owner
                            // is all there is to go by.
                            if evidence.is_none() || !msg.is_empty() {
                                activity(db, id, "user", "approve", note)?;
                            }
                            db.execute("UPDATE work SET status='done' WHERE id=?1", [id])?;
                        }
                    } else {
                        db.execute("UPDATE work SET status=?2,submitted=NULL,reviewer=NULL,approved=NULL,updated=unixepoch('subsec'),changed=?3 WHERE id=?1",params![id,desired,revision(db)?+1])?;
                    }
                    if c["goal"]["id"] == id {
                        // Working means work on the goal goes ahead; it never pauses it.
                        let action = match desired {
                            "done" => "complete",
                            "working" => "resume",
                            _ => "pause",
                        };
                        goal_tree(db, c, id, action)?;
                        if action == "resume" {
                            members::settle_goal(db, c)?;
                            db.execute("UPDATE jobs SET state='queued',due=unixepoch() WHERE task=?1 AND state='blocked'",[id])?;
                            // Resuming reopens paused cards in the tree; the goal card stays where it was put.
                            db.execute("UPDATE work SET status='working' WHERE id=?1", [id])?;
                        }
                        c["goal"]["status"] = json!(match desired {
                            "done" => "complete",
                            "working" => "active",
                            "review" => "review",
                            "blocked" => "blocked",
                            _ => "paused",
                        });
                    }
                    check_dependencies(db, id)?;
                    check_scopes(db, id)?;
                    activity(db, id, "user", op, &format!("{current} → {desired}"))?;
                    members::settle_card(db, c, id)?;
                    return keep_undo(db, c, undo, desired, None);
                }
            }
        }
        "undo_move" => {
            // Puts back exactly what the last card move changed, as long as
            // nothing has touched the task since.
            let u = c["undo_move"].take();
            ensure!(
                !id.is_empty() && text(&u, "task") == id,
                "Nothing to undo for this card"
            );
            let changed: Option<i64> = db
                .query_row("SELECT changed FROM work WHERE id=?1", [id], |r| r.get(0))
                .optional()?;
            ensure!(changed.is_some(), "Task no longer exists");
            ensure!(
                changed == u["changed"].as_i64(),
                "The card changed after the move, so it can't be undone"
            );
            ensure!(!db.query_row("SELECT EXISTS(SELECT 1 FROM jobs WHERE task=?1 AND state='running' UNION ALL SELECT 1 FROM claims WHERE task=?1)",[id],|r|r.get::<_,bool>(0))?,"Pause the running turn first");
            let status = text(&u, "status");
            if u["moved_to"] == "deleted" {
                db.execute("DELETE FROM deleted_cards WHERE task=?1", [id])?;
                db.execute("INSERT INTO edge SELECT json_extract(value,'$[0]'),json_extract(value,'$[1]') FROM json_each(?1)", [u["edges"].to_string()])?;
                if u["goal"].is_object() {
                    ensure!(c["goal"].is_null(), "Another goal has started");
                    c["goal"] = u["goal"].clone();
                }
                for link in u["edges"].as_array().into_iter().flatten() {
                    if let Some(task) = link[0].as_str().filter(|task| *task != id) {
                        existing_card(db, task)?;
                        check_dependencies(db, task)?;
                    }
                }
            }
            // An undo kept by an earlier version names the owner only for a deleted card.
            db.execute("UPDATE work SET status=?2,submitted=?3,reviewer=?4,approved=?5,owner=coalesce(?6,owner) WHERE id=?1",params![id,status,u["submitted"].as_str(),u["reviewer"].as_str(),u["approved"].as_str(),u["owner"].as_str()])?;
            db.execute("DELETE FROM jobs WHERE task=?1 AND state!='running'", [id])?;
            let j = &u["job"];
            if j.is_object() {
                db.execute("INSERT INTO jobs(id,task,phase,actor,state,token,due,info) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",params![text(j,"id"),id,text(j,"phase"),text(j,"actor"),text(j,"state"),text(j,"token"),j["due"].as_i64().unwrap_or(0),text(j,"info")])?;
            }
            db.execute("DELETE FROM handoff WHERE task=?1", [id])?;
            if let Some(recipient) = u["handoff"].as_str() {
                db.execute("INSERT INTO handoff(task,recipient) VALUES(?1,?2)", params![id, recipient])?;
            }
            if u["archived"] == 1 || u["archived"] == true {
                db.execute("INSERT OR IGNORE INTO archived_cards(task) VALUES(?1)", [id])?;
            }
            check_dependencies(db, id)?;
            check_scopes(db, id)?;
            // Words that were taken back no longer reach anyone.
            if let Some(said) = u["said"].as_i64() {
                db.execute("UPDATE history SET kind='withdrawn' WHERE id=?1 AND task=?2", params![said, id])?;
            }
            let undone = if u["reviewer"] == "user" && u["approved"].is_null() && u["submitted"].is_string() && text(&u, "moved_to") == "done" && status == "review" {
                format!("Undo: done → {status}, approval withdrawn")
            } else {
                format!("Undo: {} → {status}", text(&u, "moved_to"))
            };
            activity(db, id, "user", "move_card", &undone)?;
            members::settle_card(db, c, id)?;
            return Ok(());
        }
        "exception" => {
            let scope_key = exception_key(id);
            let scope = scope_key.as_str();
            if b["revoke"] == true {
                if let Some(map) = c["exceptions"].as_object_mut() {
                    map.remove(scope);
                }
                activity(db, id, "user", "exception_revoked", scope)?;
            } else {
                if !id.is_empty() {
                    ensure!(
                        db.query_row("SELECT EXISTS(SELECT 1 FROM work WHERE id=?1)", [id], |r| r
                            .get::<_, bool>(0))?,
                        "Unknown task"
                    );
                }
                ensure!(
                    b["approved"] == true && !msg.trim().is_empty(),
                    "Approve the exact exception for this scope"
                );
                let mut entry =
                    json!({"scope":scope,"task_id":id,"text":msg,"approved_at":now(db)?});
                for key in ["agent_turns", "turn_seconds", "input_chars"] {
                    if let Some(n) = b[key].as_i64() {
                        ensure!(n >= 0, "Use zero for unlimited");
                        entry[key] = json!(n);
                    }
                }
                activity(db, id, "user", "exception_approved", &entry.to_string())?;
                c["exceptions"][scope] = entry;
            }
            return Ok(());
        }
        "panel_next" | "panel_reveal" | "panel_end" | "panel_save" => {
            decisions::control(db, c, op, b)?
        }
        "annotate" => materials::annotate(db, b)?,
        "import_legacy" => legacy::import(db, c, text(b, "path"))?,
        "pin" => {
            let key = b["id"].as_i64().context("Pick a project entry")?;
            if b["enabled"] == true {
                ensure!(db.execute("INSERT INTO pinned(id) SELECT id FROM records WHERE id=?1 AND kind IN ('spec','decision','memory') AND state='saved' AND NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=records.task AND t.visible=0)",[key])?==1,"Choose a saved entry");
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
            ensure!(
                mins > 0
                    && mins
                        .checked_mul(60)
                        .and_then(|x| now(db).ok()?.checked_add(x))
                        .is_some(),
                "Choose a positive interval in minutes"
            );
            let on = audit["enabled"] == true;
            if on {
                start::check(start::team(&c["agents"]))?;
                ensure!(enabled(c, a), "Choose an active lead");
            }
            c["lead"] = json!(a);
            c["backup"] = json!(z);
            let generation = c["audit"]["generation"].as_i64().unwrap_or_default() + 1;
            c["audit"] = json!({"enabled":on,"config":{"interval_minutes":mins},"generation":generation,"next":now(db)?+mins*60});
        }
        "checkins" => {
            // Older clients may still send renew. There is no wake allowance.
            c["audit"]["enabled"] = json!(true);
        }
        "limits" => {
            for (k, v) in b.as_object().context("Expected limits")? {
                let n = v.as_i64().context("Expected a number")?;
                ensure!(
                    match k.as_str() {
                        "agent_turns" | "parallel_agents" | "project_seconds" | "input_chars"
                        | "turn_seconds" => n >= 0,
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
                scheduler::interrupt(db, agent, scheduler::STOPPED)?;
            }
        }
        "team_draft" => requests::draft(db, c, agent, b)?,
        "add_proposed_member" => requests::add_member(db, c, b)?,
        "add_member" | "edit_member" => {
            label(name)?;
            let engine = text(b, "engine");
            let editing = op == "edit_member";
            let unled = members::leader(c).is_none();
            let mut member = if editing {
                agents(c, name)?;
                let mut old = c["agents"][name].clone();
                old["model"] = V::Null;
                old["port"] = V::Null;
                old["engine"] = json!(engine);
                old
            } else {
                profile(engine)
            };
            member["effort"] = b["effort"].clone();
            member["env_account"] = json!(b["env_account"] == true);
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
                    && (editing || c["agents"].get(name).is_none()),
                "Use a unique lowercase handle"
            );
            if editing {
                scheduler::pin_existing(db, c, name)?;
            }
            c["agents"][name] = member;
            c["agents"][name]["role"] = json!(msg);
            if unled {
                members::first_lead(c, &V::Null);
            }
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
        "look" => {
            agents(c, agent)?;
            c["looks"][agent] = presets::look(&b["look"])?;
            return Ok(());
        }
        "role" => {
            agents(c, agent)?;
            c["agents"][agent]["role"] = json!(msg);
        }
        "channel" => {
            ensure!(!name.trim().is_empty(), "Choose a channel name");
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
                name == channel && name != "general" && !title.is_empty(),
                "Choose a chat name"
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
            if !id.is_empty() {
                db.execute(
                    "INSERT INTO subtasks(parent,child) VALUES(?1,?2)",
                    params![id, request],
                )?;
            }
            scheduler::enqueue(
                db,
                c,
                &request,
                who,
                ("answer", messages::REQUEST),
                0,
                &json!({"record":key,"channel":channel}),
            )?;
        }
        "resolve" => {
            ensure!(!db.query_row("SELECT EXISTS(SELECT 1 FROM jobs WHERE state='running' AND json_extract(info,'$.record')=?1)",[b["id"].as_i64()],|r|r.get::<_,bool>(0))?,"Stop this request before resolving it");
            ensure!(!msg.is_empty()&&db.execute("UPDATE records SET state='resolved',result=?2 WHERE id=?1 AND state='open'",params![b["id"].as_i64(),msg])?==1,"The request was resolved already or needs a result");
            db.execute(
                "DELETE FROM jobs WHERE json_extract(info,'$.record')=?1 AND state!='running'",
                [b["id"].as_i64()],
            )?;
            if let Some(record) = b["id"].as_i64() {
                messages::heard(db, record, ("user", "resolve", msg))?;
            }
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
                let budget = b["max_rounds"].as_i64().unwrap_or(0);
                ensure!(budget >= 0, "Choose a valid turn count");
                let phase = start::goal_phase(project, budget);
                c["goal"] = json!({"id":task,"owner":who,"text":msg,"status":"active","rounds":0,"max_rounds":budget,"folder":b["folder"]});
                scheduler::enqueue(
                    db,
                    c,
                    &task,
                    who,
                    (phase, "Goal started"),
                    0,
                    &json!({"folder":b["folder"],"verify":b["verify"]}),
                )?;
            } else {
                ensure!(
                    b["goal_id"] == c["goal"]["id"] && b["goal_id"].is_string(),
                    "Stale goal"
                );
                let task = text(b, "goal_id");
                if action == "steer" {
                    let note = text(b, "evidence").trim();
                    ensure!(!note.is_empty(), "Enter the new direction");
                    ensure!(
                        db.execute(
                            "UPDATE jobs SET due=unixepoch() WHERE task=?1 AND phase='project'",
                            [task]
                        )? == 1,
                        "No active project goal"
                    );
                    scheduler::redirect(db, task)?;
                    c["goal"]["direction"] = json!(note);
                    decisions::revisit(db, c, task)?;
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
                if action == "resume" {
                    members::settle_goal(db, c)?;
                }
                goal_tree(db, c, task, action)?;
                if matches!(action, "block" | "complete") {
                    ensure!(!text(b, "evidence").is_empty(), "Evidence required");
                }
                if action == "complete" {
                    db.execute("UPDATE work SET status='done' WHERE id=?1", [task])?;
                    activity(db, task, "user", "complete", text(b, "evidence"))?;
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
            info["manual_pause"] = V::Null;
            if state == "budget" {
                // The goal's initial checkpoint has already been consumed.
                // Continue under current owner settings, including explicit zero.
                let scoped = scheduler::turn_exception(db, c, id)?;
                let add = scoped
                    .or_else(|| c["limits"]["agent_turns"].as_u64())
                    .unwrap_or_default();
                info["limit"] = json!(if add == 0 {
                    0
                } else {
                    info["step"].as_u64().unwrap_or(0).saturating_add(add)
                });
                info["extended"] = json!(true);
                if c["goal"]["id"] == id && scoped.is_none() {
                    c["goal"]["max_rounds"] = info["limit"].clone();
                }
                info["extension_base"] = json!(scheduler::task_turns(db, c, id)?);
            }
            if info["folder"].is_string() {
                info["unavailable"] = json!([]);
                info["repair"] = json!(false);
                // Keep an interrupted turn's list of recorded actions.
                if info["recovery"].is_null() {
                    info["recovery"] = json!(
                        "Inspect current files and existing jobs before continuing. Do not repeat completed work."
                    );
                }
            }
            if c["goal"]["id"] == id && matches!(text(&c["goal"], "status"), "blocked" | "paused") {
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
            // A message may stand still without a turn, and the one who asked
            // must not wait for it.
            let removed = cancel_pending(db, id)?;
            if messages::is_message(db, id)? {
                ensure!(
                    !db.query_row("SELECT EXISTS(SELECT 1 FROM jobs WHERE task=?1)", [id], |r| r.get::<_, bool>(0))?,
                    "Stop the running turn first"
                );
                messages::withdraw(db, id, op, DROPPED)?;
                return Ok(());
            }
            ensure!(removed, "Stop the running turn first");
            if c["goal"]["id"] == id {
                goal_tree(db, c, id, "withdrawn")?;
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
        "worktrees" => {
            let source = text(b, "path");
            if !source.is_empty() {
                files::Git::open(source)?;
            }
            c["worktree_root"] = json!(source);
        }
        "refresh_providers" => {}
        _ => bail!("Unknown room action"),
    }
    activity(db, id, "user", op, if msg.is_empty() { op } else { msg })?;
    Ok(())
}
