//! The in-process room and its CLI/MCP worker share the same SQLite journal.
//! Attribute each operation to the running turn, including agent-created tasks.
use super::*;

pub fn call(path: &Path, key: &str, name: &str, args: &V) -> Result<V> {
    let mut conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF")?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (task, actor, raw): (String, String, String) = tx
        .query_row(
            "SELECT task,actor,info FROM jobs WHERE token=?1 AND state='running' AND token!=''",
            [key],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?
        .context("The room turn is no longer active")?;
    let info: V = serde_json::from_str(&raw)?;
    let c = config(&tx)?;
    let start = revision(&tx)?;
    let channel = text(&info, "channel");
    let action = text(args, "action");
    let target = text(args, "task_id");
    let target: &str = if target.is_empty() { &task } else { target };
    let sealed = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM panel_turns WHERE task=?1 AND visible=0)",
        [&task],
        |r| r.get::<_, bool>(0),
    )?;
    let mut event = providers::evidence(name, args);
    let result = match name {
        "tools_listed" => json!({"active":true}),
        "room_read" => read(&tx, &c, &actor, args)?,
        "room_update" => {
            let kind = text(args, "kind");
            let body = text(args, "text");
            ensure!(!body.trim().is_empty(), "Enter an update");
            let id = ops::ticket(&tx, kind, body, &actor, "", "", &task)?;
            if !matches!(kind, "blocker" | "question") {
                tx.execute("UPDATE records SET state='saved' WHERE id=?1", [id])?;
            }
            for field in ["supersedes", "resolves"] {
                if let Some(older) = args[field]
                    .as_i64()
                    .or_else(|| text(args, field).parse().ok())
                    .filter(|n| *n > 0)
                {
                    tx.execute(
                        "UPDATE records SET state=?1,result=?2 WHERE id=?3 AND kind=?4",
                        params![field, id.to_string(), older, kind],
                    )?;
                }
            }
            if !sealed && matches!(kind, "progress" | "handoff" | "blocker") {
                post(&tx, channel, &actor, body, &task, kind)?;
            }
            activity(&tx, &task, &actor, kind, body)?;
            json!({"id":id,"task_id":task,"by":actor,"sealed":sealed})
        }
        "room_task" if action == "get" => read(
            &tx,
            &c,
            &actor,
            &json!({"section":"tasks","task_id":target}),
        )?,
        "room_task" => {
            ensure!(
                matches!(
                    action,
                    "claim" | "update" | "create" | "delegate" | "accept" | "release"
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
            match action {
                "create" => {
                    cmd["task_id"] = V::Null;
                    if text(&cmd, "owner").is_empty() && text(args, "next_action_state") == "ready"
                    {
                        cmd["owner"] = json!(actor);
                    }
                }
                "claim" => {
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
                    Workspace::apply_in(&tx, revision(&tx)?, &cmd)?;
                    cmd = V::Null;
                }
                "delegate" if target == task => {
                    let to = text(args, "owner");
                    let body = if text(args, "details").is_empty() {
                        text(args, "update")
                    } else {
                        text(args, "details")
                    };
                    let title = text(args, "title");
                    let subject = if title.is_empty() { body } else { title };
                    let child = if subject.is_empty() {
                        let (title, details): (String, String) = tx.query_row(
                            "SELECT title,details FROM work WHERE id=?1",
                            [&task],
                            |r| Ok((r.get(0)?, r.get(1)?)),
                        )?;
                        ops::create(&tx, &title, &details, to)?
                    } else {
                        ops::create(&tx, subject, body, to)?
                    };
                    tx.execute(
                        "INSERT INTO subtasks(parent,child) VALUES(?1,?2)",
                        params![task, child],
                    )?;
                    let mut extra = json!({"parent":task,"channel":channel,"scope_warning":providers::scope_warning(body)});
                    extra["folder"] = info["folder"].clone();
                    let phase = if extra["folder"].is_string() {
                        "project"
                    } else {
                        "answer"
                    };
                    scheduler::enqueue(
                        &tx,
                        &c,
                        &child,
                        to,
                        (phase, "Agent assignment"),
                        0,
                        &extra,
                    )?;
                    activity(&tx, &task, &actor, "delegate", &format!("@{to} · {child}"))?;
                    cmd = json!({"created":child});
                }
                "accept" => {
                    cmd["owner"] = json!(actor);
                }
                _ => {}
            }
            let id = if cmd.is_null() {
                task.clone()
            } else if let Some(id) = cmd["created"].as_str() {
                id.to_owned()
            } else if action == "accept" {
                Workspace::apply_in(&tx, revision(&tx)?, &cmd)?
            } else {
                ops::task(&tx, &c, &cmd)?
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
                    activity(&tx, &id, &actor, key, &args[key].to_string())?;
                }
            }
            json!({"task_id":id,"by":actor})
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
                let id = ops::ticket(&tx, kind, body, &actor, who, text(args, "revision"), target)?;
                if args["notify"] != false && enabled(&c, who) {
                    let brief =
                        format!("Original task {target}. {}\n{body}", text(args, "revision"));
                    let child = ops::create(&tx, &format!("{kind} · {body}"), &brief, who)?;
                    tx.execute(
                        "INSERT INTO subtasks(parent,child) VALUES(?1,?2)",
                        params![target, child],
                    )?;
                    scheduler::enqueue(
                        &tx,
                        &c,
                        &child,
                        who,
                        ("answer", "Assigned request"),
                        0,
                        &json!({"record":id,"channel":channel,"scope_warning":providers::scope_warning(body)}),
                    )?;
                }
                activity(&tx, target, &actor, kind, body)?;
                json!({"id":id,"assigned_to":who})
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
                let state = if action == "cancel" {
                    "cancelled"
                } else if review && !text(args, "verdict").is_empty() {
                    text(args, "verdict")
                } else {
                    "resolved"
                };
                ensure!(tx.execute("UPDATE records SET state=?1,result=?2 WHERE id=?3 AND kind=?4 AND state='open' AND (recipient=?5 OR (actor=?5 AND ?1='cancelled'))",params![state,args.to_string(),id,kind,actor])?==1,"No open request");
                tx.execute(
                    "DELETE FROM jobs WHERE json_extract(info,'$.record')=?1 AND state!='running'",
                    [id],
                )?;
                activity(&tx, target, &actor, kind, body)?;
                json!({"id":id,"state":state})
            }
        }
        "room_skill" => {
            let skills = &c["agents"][&actor]["skills"];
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
                activity(&tx, &task, &actor, "goal_report", text(args, "evidence"))?;
                json!({"evidence_saved":true,"next":"Return the result in your handoff with decision finish or block."})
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
            let id = decisions::project_review(&tx, &settings, &task, channel, &actor, &brief)?;
            tx.execute("UPDATE jobs SET info=json_set(info,'$.panel_wait',?1,'$.panel_pending',json('true')) WHERE token=?2",params![id,key])?;
            activity(&tx, &task, &actor, "panel", text(args, "question"))?;
            json!({"panel":id})
        }
        "room_decision" if action == "submit" => {
            let stage = info["round"].as_u64().context("Not a panel turn")?;
            let id = text(&info, "panel");
            ensure!(text(args, "decision_id") == id, "Stale decision");
            let response = args["payload"].to_string();
            let record = ops::ticket(&tx, "decision", &response, &actor, "", id, &task)?;
            activity(
                &tx,
                &task,
                &actor,
                "panel_submission",
                &format!("Saved response {record}"),
            )?;
            json!({"saved":record,"stage":stage,"next":"Include this contribution in your final answer to end your turn."})
        }
        "room_decision" if action == "get" => decisions::state(&tx, channel)?,
        "room_image" => visible_material(&tx, attachment_id(text(args, "url"))?, &actor)?,
        "room_markup" => {
            let source = text(args, "image");
            let material = if let Ok(id) = attachment_id(source) {
                visible_material(&tx, id, &actor)?
            } else {
                materials::preview(source)?
            };
            post(&tx, channel, &actor, text(args, "summary"), &task, "markup")?;
            let id = tx.last_insert_rowid();
            materials::attach(&tx, id, &json!({"attachment":material}), &mut String::new())?;
            for mark in args["marks"].as_array().into_iter().flatten() {
                tx.execute(
                    "INSERT INTO remarks(post,point,note) VALUES(?1,?2,?3)",
                    params![id, mark.to_string(), text(mark, "text")],
                )?;
            }
            activity(&tx, &task, &actor, "markup", text(args, "summary"))?;
            json!({"post":id,"url":format!("/uploads/{id}")})
        }
        "room_repository" | "room_team_builder" | "room_release" | "room_browser" => {
            if matches!(action, "list" | "get" | "status") {
                json!({"team":c["agents"],"folders":c["linked_folders"],"requests":view::rows(&tx,"SELECT json_object('id',id,'by',actor,'kind',kind,'body',body,'state',state) FROM records WHERE kind IN ('room_release','room_team_builder','room_repository','room_browser') AND NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=records.task AND t.visible=0) ORDER BY id")?})
            } else {
                let id = ops::ticket(&tx, name, &event.to_string(), &actor, "user", "", &task)?;
                activity(
                    &tx,
                    &task,
                    &actor,
                    name,
                    &format!("Request {id} · {action}"),
                )?;
                json!({"request":id,"state":"open","executed":false})
            }
        }
        _ => bail!("No connected handler for {name}"),
    };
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
    tx.commit()?;
    Ok(result)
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
            "SELECT json_object('id',w.id,'title',w.title,'owner',w.owner,'status',w.status,'details',w.details,'next',w.next,'parent',s.parent) AS doc FROM work w LEFT JOIN subtasks s ON w.id=s.child WHERE w.id NOT IN (SELECT task FROM chat_dispatch)"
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
                "SELECT json_object('id',w.id,'task_id',w.id,'title',w.title,'owner',w.owner,'status',w.status,'details',w.details,'next',w.next,'execution_state',j.state,'parent',s.parent,'history',json((SELECT json_group_array(json_object('by',actor,'kind',kind,'body',body,'at',created)) FROM history WHERE task=w.id)),'depends_on',json((SELECT json_group_array(dependency) FROM edge WHERE task=w.id))) FROM work w LEFT JOIN jobs j ON j.task=w.id LEFT JOIN subtasks s ON s.child=w.id WHERE w.id NOT IN (SELECT task FROM chat_dispatch)",
            )?,
            "messages" | "posts" => view::rows(
                db,
                "SELECT json_object('id',p.id,'task_id',p.task,'by',p.actor,'channel',p.channel,'text',p.body,'at',p.created,'attachment',CASE WHEN m.hash IS NOT NULL THEN '/uploads/'||p.id END) FROM posts p LEFT JOIN material m ON m.post=p.id WHERE NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=p.task AND t.visible=0) ORDER BY p.id",
            )?,
            "patches" | "review_artifact" => view::rows(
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
