//! Owner decisions about linked repositories and proposed teammates.
//! The request text is for people. Only the attached operation can be applied.
use super::*;

fn propose(
    db: &Connection,
    task: &str,
    actor: &str,
    tool: &str,
    title: &str,
    target: &str,
    operation: &V,
) -> Result<i64> {
    let id = ops::ticket(db, tool, title, actor, target, "", task)?;
    db.execute(
        "INSERT INTO proposals(record,operation) VALUES(?1,?2)",
        params![id, operation.to_string()],
    )?;
    activity(db, task, actor, tool, title)?;
    Ok(id)
}

fn pending(db: &Connection, id: i64, tool: &str) -> Result<V> {
    let raw: String = db.query_row(
        "SELECT p.operation FROM proposals p JOIN records r ON r.id=p.record
         WHERE r.id=?1 AND r.kind=?2 AND r.state='open'",
        params![id, tool], |row| row.get(0),
    ).optional()?.context("Proposal is no longer open")?;
    Ok(serde_json::from_str(&raw)?)
}

fn complete(db: &Connection, id: i64, state: &str, result: &str) -> Result<()> {
    ensure!(db.execute(
        "UPDATE records SET state=?2,result=?3 WHERE id=?1 AND state='open'",
        params![id, state, result],
    )? == 1, "Proposal already handled");
    Ok(())
}

fn status(db: &Connection, c: &V) -> Result<V> {
    let proposals = view::rows(db,
        "SELECT json_object('id',r.id,'by',r.actor,'kind',r.kind,'body',r.body,
         'state',r.state,'to',r.recipient,'operation',json(p.operation),'result',r.result)
         FROM records r LEFT JOIN proposals p ON p.record=r.id
         WHERE r.kind IN ('room_repository','room_team_builder')
         AND NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=r.task AND t.visible=0)
         ORDER BY r.id")?;
    // The catalogue is authoritative even between team ticks and after reopen.
    let path = Path::new(db.path().context("No project database")?);
    let catalog = Connection::open_with_flags(
        path.with_file_name("Room.zcwork"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let project = path.file_stem().and_then(|s| s.to_str()).and_then(|s| s.strip_prefix("project-"))
        .context("Missing project identity")?;
    let primary: String = catalog.query_row("SELECT path FROM projects WHERE id=?1", [project], |r| r.get(0))?;
    let folders = catalog.prepare("SELECT path FROM linked_folders WHERE project=?1 ORDER BY path")?
        .query_map([project], |r| Ok(json!({"path":r.get::<_, String>(0)?})))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!({"team":c["agents"],"primary":primary,"folders":folders,"requests":proposals}))
}

pub(super) fn tool(
    db: &Connection, c: &V, task: &str, actor: &str, name: &str, args: &V,
) -> Result<V> {
    let action = text(args, "action");
    if matches!(action, "get" | "list" | "status") {
        return status(db, c);
    }
    if name == "room_repository" {
        let path = text(args, "path");
        ensure!(Path::new(path).is_absolute(), "Choose an absolute repository path");
        let verb = match action {
            "add" | "link" => "add",
            "replace" => "replace",
            _ => bail!("Choose add, replace or list"),
        };
        let create = args["create"] == true;
        let label = match (verb, create) {
            ("add", true) => "Create and link",
            ("add", false) => "Link",
            (_, true) => "Create and make active",
            _ => "Make active",
        };
        let title = format!("{label} {path}\n{}", text(args, "reason"));
        let id = propose(db, task, actor, name, title.trim(), "user",
            &json!({"action":verb,"path":path,"create":create}))?;
        return Ok(json!({"request":id,"state":"awaiting_owner","executed":false}));
    }

    let (members, summary, parent) = match action {
        "suggest" => (vec![args["member"].clone()], text(args, "reason"), None),
        "submit" => {
            let id = text(args, "proposal_id").parse::<i64>().context("Missing proposal ID")?;
            let request = pending(db, id, name)?;
            ensure!(
                request["action"] == "draft" && request["agent"] == actor
                    && request["revision"] == args["revision"],
                "The assignment or revision changed"
            );
            let payload = &args["payload"];
            let members = payload["members"].as_array().context("Include the proposed members")?;
            (members.clone(), text(payload, "summary"), Some(id))
        }
        _ => bail!("Choose get, suggest or submit"),
    };
    let mut ids = Vec::new();
    for member in members {
        let handle = text(&member, "id");
        label(handle)?;
        let template = text(&member, "template");
        let profile = &c["agents"][template];
        ensure!(profile.is_object(), "Select an existing teammate as the connection template");
        let mut settings = profile.clone();
        for field in ["model", "effort", "port"] {
            if !member[field].is_null() && member[field] != "" {
                settings[field] = member[field].clone();
            }
        }
        settings["role"] = member["background"].clone();
        settings["paused"] = json!(false);
        let model = providers::profile_model(&settings)?;
        let title = format!("@{handle} · {model} · @{template}\n{}\n{}\n{}",
            text(&member, "background"), text(&member, "rationale"), summary);
        let proposal = json!({"action":"member","handle":handle,"profile":settings,
            "member":member,"proposal_id":parent,"revision":args["revision"]});
        ids.push(propose(db, task, actor, name, title.trim(), "user", &proposal)?);
    }
    if let Some(id) = parent {
        complete(db, id, "submitted", &args["payload"].to_string())?;
    }
    let state = if ids.is_empty() { "submitted" } else { "awaiting_owner" };
    Ok(json!({"state":state,"request":ids.first(),"requests":ids,"executed":false}))
}

pub(super) fn draft(db: &Connection, c: &V, agent: &str, body: &V) -> Result<()> {
    let brief = text(body, "text");
    let mut context = brief.to_owned();
    let mut revision = 1;
    if let Some(previous) = body["challenge"].as_i64() {
        let prior = pending(db, previous, "room_team_builder")?;
        ensure!(prior["action"] == "member", "Select a member proposal to challenge");
        context = format!("{brief}\nReview this suggestion independently.\n{}", prior["member"]);
        revision = prior["revision"].as_i64().unwrap_or(1) + 1;
    }
    let request = json!({"action":"draft","agent":agent,"revision":revision,"challenge":body["challenge"]});
    let id = propose(db, "", "user", "room_team_builder", &context, agent, &request)?;
    let description = format!(
        "{context}\nUse room_team_builder get to inspect the project. Submit your proposal with room_team_builder action submit, proposal_id \"{id}\", revision {revision}. Include members, coverage and summary in payload. Each member has id, template, model, effort, background and rationale."
    );
    let task = ops::create(db, "Review the project team", &description, agent)?;
    scheduler::enqueue(db, c, &task, agent, ("answer", "Team proposal"), 0, &json!({"team_proposal":id}))?;
    Ok(())
}

pub(super) fn add_member(db: &Connection, c: &mut V, body: &V) -> Result<()> {
    let id = body["request"].as_i64().context("Select a teammate proposal")?;
    let proposal = pending(db, id, "room_team_builder")?;
    ensure!(proposal["action"] == "member", "Select a teammate proposal");
    let name = text(&proposal, "handle");
    let mut settings = proposal["profile"].clone();
    settings["name"] = json!(name);
    settings["text"] = settings["role"].clone();
    // Reuse the profile editor's identity and provider validation.
    ops::control(db, c, "add_member", "", &settings)?;
    c["agents"][name] = proposal["profile"].clone();
    complete(db, id, "applied", &format!("Added @{name}"))?;
    Ok(())
}

impl Room {
    pub(super) fn apply_repository(&mut self, id: i64, additional: bool) -> Result<()> {
        let proposal = pending(&self.data.db, id, "room_repository")?;
        ensure!(proposal["action"] == if additional { "add" } else { "replace" },
            "The repository action changed");
        let path = text(&proposal, "path");
        if proposal["create"] == true && !Path::new(path).try_exists()? {
            fs::create_dir_all(path).context("Could not create the proposed folder")?;
        }
        ensure!(Path::new(path).is_dir(), "The requested folder is unavailable");
        if additional {
            self.catalog.db.execute(
                "INSERT OR IGNORE INTO linked_folders(project,path)
                 SELECT id,?2 FROM projects WHERE id=?1 AND path<>?2",
                params![self.id, path],
            )?;
        } else {
            self.project("repository", &json!({"path":path}))?;
        }
        // The catalogue write is idempotent. A failure here leaves an
        // actionable proposal, never a receipt for an unapplied change.
        let tx = self.data.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        complete(&tx, id, "applied", path)?;
        activity(&tx, "", "user", "repository", path)?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::tests::{control, home, send};

    #[test]
    fn requests_apply_the_recorded_destination_and_selected_profile_once() -> Result<()> {
        let (dir, mut room) = home();
        let primary = dir.path().join("primary");
        std::fs::create_dir(&primary)?;
        control(&mut room, "repository", json!({"path":primary}))?;
        let extra = dir.path().join("extra");
        let project = PathBuf::from(room.data.db.path().unwrap());
        let task = send(&mut room, json!({"action":"create","owner":"codex","title":"Organize a team"}))?;
        send(&mut room, json!({"action":"update","task_id":task,"start":true,"direct":true}))?;
        send(&mut room, json!({"action":"resume"}))?;
        let frame = scheduler::claim(&mut room.data.db, 0)?.context("Expected task")?;
        let call = |tool: &str, args: V| {
            agent::call(&project, text(&frame,"key"), tool, &crate::protocol::arguments(tool, args)?)
        };
        let request = call("room_repository", json!({"action":"add","path":extra,
            "create":true,"reason":"Compare the replication"}))?;
        assert!(!extra.exists());
        assert_eq!(request["state"], "awaiting_owner");
        let body = json!({"request":request["request"],"path":dir.path().join("substituted")});
        assert!(control(&mut room, "repository", body.clone()).is_err());
        control(&mut room, "link_repository", body.clone())?;
        assert!(control(&mut room, "link_repository", body).is_err());
        assert!(extra.is_dir());
        assert!(!dir.path().join("substituted").exists());
        let list = call("room_repository", json!({"action":"list"}))?;
        assert_eq!(list["primary"], json!(primary));
        assert_eq!(list["folders"][0]["path"], json!(extra));
        assert_eq!(list["requests"][0]["state"], "applied");
        let replace = call("room_repository", json!({"action":"replace","path":extra,"reason":"Work here"}))?;
        control(&mut room, "repository", json!({"request":replace["request"]}))?;
        let list = call("room_repository", json!({"action":"status"}))?;
        assert_eq!(list["primary"], json!(extra));
        assert_eq!(list["folders"][0]["path"], json!(primary));

        let proposed = call("room_team_builder", json!({"action":"suggest","reason":"Independent check",
            "member":{"id":"replica","template":"opus","effort":"high","background":"Check the data independently"}}))?;
        assert!(config(&room.data.db)?["agents"]["replica"].is_null());
        let approve = json!({"request":proposed["request"],"name":"other"});
        control(&mut room, "add_proposed_member", approve.clone())?;
        assert!(control(&mut room, "add_proposed_member", approve).is_err());
        let result = call("room_team_builder", json!({}))?;
        assert_eq!(result["team"]["replica"]["engine"], "opus");
        assert_eq!(result["team"]["replica"]["role"], "Check the data independently");
        assert_eq!(result["team"]["replica"]["effort"], "high");
        assert!(result["team"]["other"].is_null());
        drop(room);
        let room = Room::open(dir.path().join("Studio"), false)?;
        assert_eq!(room.repository()?, extra.to_str().unwrap());
        assert!(config(&room.data.db)?["agents"]["replica"].is_object());
        Ok(())
    }

    #[test]
    fn only_the_assigned_drafter_can_submit_the_current_revision() -> Result<()> {
        let (_dir, mut room) = home();
        send(&mut room, json!({"action":"control","op":"team_draft","agent":"gemini",
            "body":{"text":"Find coverage gaps","run":true}}))?;
        let project = PathBuf::from(room.data.db.path().unwrap());
        let frame = scheduler::claim(&mut room.data.db, 0)?.context("Expected drafter")?;
        let key = text(&frame, "key");
        let list = agent::call(&project, key, "room_team_builder", &json!({"action":"get"}))?;
        let id = list["requests"][0]["id"].as_i64().context("Missing assignment")?;
        let mut payload = json!({"action":"submit","proposal_id":id.to_string(),"revision":2,
            "payload":{"summary":"Add a tester","coverage":[],"members":[
                {"id":"tester","template":"codex","background":"Reproduce measurements"}]}});
        let submit = |args: &V| agent::call(&project, key, "room_team_builder", args);
        assert!(submit(&payload).is_err());
        payload["revision"] = json!(1);
        let proposal = submit(&payload)?;
        assert!(submit(&payload).is_err());
        assert!(config(&room.data.db)?["agents"]["tester"].is_null());
        control(&mut room, "add_proposed_member", json!({"request":proposal["request"]}))?;
        assert_eq!(config(&room.data.db)?["agents"]["tester"]["engine"], "codex");
        Ok(())
    }
}
