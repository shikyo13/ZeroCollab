//! A new project from its empty team to the first claimed turn, and what the
//! room says while something is missing.
use super::*;
use start::Missing;

/// A project made as the window makes it, opened, with its folder.
fn new_one(folder: bool) -> Result<(tempfile::TempDir, Room, String)> {
    let (dir, mut room) = home();
    let path = if folder {
        dir.path().to_str().unwrap().to_owned()
    } else {
        String::new()
    };
    control(
        &mut room,
        "project_add",
        json!({"name":"Fresh","path":path}),
    )?;
    let sql = "SELECT id FROM projects WHERE name='Fresh'";
    let id: String = room.catalog.db.query_row(sql, [], |r| r.get(0))?;
    control(&mut room, "project_switch", json!({"id":id}))?;
    Ok((dir, room, path))
}
fn join(room: &mut Room, name: &str, engine: &str) -> Result<String> {
    control(room, "add_member", json!({"name":name,"engine":engine}))
}
fn goal(room: &mut Room, owner: &str, more: V) -> Result<String> {
    let mut body = json!({"action":"start","text":"Build the parser","owner":owner,"run":true});
    body.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    control(room, "goal", body)
}
fn says(result: Result<String>, missing: Missing) {
    assert_eq!(result.unwrap_err().to_string(), missing.words());
}
fn team(room: &Room) -> Result<(V, V, V)> {
    let c = config(&room.data.db)?;
    Ok((c["agents"].clone(), c["lead"].clone(), c["backup"].clone()))
}
fn queue(room: &Room) -> Result<V> {
    let sql = "SELECT json_group_array(json_array(actor,phase,state)) FROM jobs";
    let found: String = room.data.db.query_row(sql, [], |r| r.get(0))?;
    Ok(serde_json::from_str(&found)?)
}
fn cards(room: &Room) -> Result<i64> {
    let sql = "SELECT count(*) FROM work";
    Ok(room.data.db.query_row(sql, [], |r| r.get(0))?)
}

#[test]
fn a_new_project_has_nobody_and_says_so_until_someone_joins() -> Result<()> {
    let (_dir, mut room, folder) = new_one(true)?;
    assert_eq!(team(&room)?, (json!({}), json!(""), json!("")));

    says(control(&mut room, "run", json!({})), Missing::Teammate);
    for owner in ["", "codex"] {
        says(
            goal(&mut room, owner, json!({"folder":folder})),
            Missing::Teammate,
        );
    }
    for (text, route) in [("Who is there?", "manager"), ("@all hello", "")] {
        let post = json!({"action":"message","channel":"general","update":text,"route":route,"confirmed_team":[]});
        says(send(&mut room, post), Missing::Teammate);
    }
    let card = json!({"action":"create","title":"Read the logs","owner":"codex"});
    says(send(&mut room, card), Missing::Teammate);
    assert_eq!((cards(&room)?, queue(&room)?), (0, json!([])));
    assert!(paused(&room.data.db)?);
    // A note and a card for later need nobody.
    send(
        &mut room,
        json!({"action":"message","channel":"general","update":"First note"}),
    )?;
    send(
        &mut room,
        json!({"action":"create","title":"Read the logs"}),
    )?;

    // One teammate is enough for a goal in the project folder.
    join(&mut room, "zoe", "opus")?;
    goal(&mut room, "zoe", json!({"folder":folder}))?;
    assert!(!paused(&room.data.db)?);
    let turn = scheduler::claim_for(&mut room.data.db, 0, Some(&folder))?.unwrap();
    assert_eq!(turn["provider"], "opus");
    assert!(text(&turn, "prompt").contains("You are @zoe."));
    deliver(&mut room, &turn, "finish", "")?;
    assert_eq!(config(&room.data.db)?["goal"]["status"], "review");
    Ok(())
}

#[test]
fn whoever_joins_first_answers_and_leads() -> Result<()> {
    let (dir, mut room, _) = new_one(false)?;
    join(&mut room, "zoe", "opus")?;
    join(&mut room, "ada", "codex")?;
    assert_eq!(team(&room)?.1, "zoe");
    drop(room);
    let mut room = Room::open(dir.path().join("Studio"), false)?;
    let post = json!({"action":"message","channel":"general","update":"Where do we start?","route":"manager","run":true});
    send(&mut room, post)?;
    assert_eq!(queue(&room)?, json!([["zoe", "answer", "queued"]]));
    let turn = call(&mut room, 0, "opus");
    deliver(&mut room, &turn, "answer", "")?;

    for who in ["zoe", "ada"] {
        send(
            &mut room,
            json!({"action":"control","op":"stop","agent":who,"body":{}}),
        )?;
    }
    says(control(&mut room, "run", json!({})), Missing::Awake);
    Ok(())
}

/// What a team of one provider can start, and what it cannot.
#[test]
fn a_team_of_one_provider_hears_beforehand_what_a_goal_needs() -> Result<()> {
    for names in [&["zoe"][..], &["zoe", "ada"]] {
        let (_dir, mut room, folder) = new_one(true)?;
        for name in names {
            join(&mut room, name, "opus")?;
        }
        says(goal(&mut room, "zoe", json!({})), Missing::Checker);
        says(
            goal(&mut room, "zoe", json!({"folder":folder,"verify":true})),
            Missing::Reviewer,
        );
        let card = json!({"action":"create","title":"Read the logs","owner":"zoe"});
        let card = send(&mut room, card)?;
        let start = json!({"action":"update","task_id":card,"start":true});
        says(send(&mut room, start), Missing::Checker);
        assert_eq!((cards(&room)?, queue(&room)?), (1, json!([])));
        assert_eq!(config(&room.data.db)?["goal"], V::Null);

        // Marked ready, the card is worked on in the project folder.
        let ready = json!({"action":"update","task_id":card,"next_action_state":"ready"});
        send(&mut room, ready.clone())?;
        assert_eq!(queue(&room)?, json!([["zoe", "project", "queued"]]));
        control(&mut room, "drop_job", json!({"task_id":card}))?;
        control(&mut room, "repository", json!({"path":""}))?;
        says(send(&mut room, ready), Missing::Checker);

        // One answer needs no check, and with a second provider everything goes.
        goal(&mut room, "zoe", json!({"max_rounds":1}))?;
        assert_eq!(queue(&room)?, json!([["zoe", "answer", "queued"]]));
        let id = config(&room.data.db)?["goal"]["id"].clone();
        control(&mut room, "drop_job", json!({"task_id":id}))?;
        let done = json!({"action":"complete","goal_id":id,"evidence":"Answered"});
        control(&mut room, "goal", done)?;
        join(&mut room, "max", "codex")?;
        goal(&mut room, "zoe", json!({}))?;
        assert_eq!(queue(&room)?, json!([["zoe", "delegate", "queued"]]));

        // The other provider can still go away before the turn starts.
        send(
            &mut room,
            json!({"action":"control","op":"stop","agent":"max","body":{}}),
        )?;
        assert!(claim(&mut room.data.db, 0)?.is_none());
        let sql = "SELECT state||' '||json_extract(info,'$.reason') FROM jobs";
        let held: String = room.data.db.query_row(sql, [], |r| r.get(0))?;
        assert_eq!(held, format!("failed {}", Missing::Checker.words()));
        assert!(start::asleep(&config(&room.data.db)?["agents"]));
    }
    Ok(())
}

/// Agents write a teammate's name with or without the sign in front.
#[test]
fn an_agent_marks_a_card_ready_for_a_mentioned_teammate() -> Result<()> {
    let (_dir, mut room, folder) = new_one(true)?;
    join(&mut room, "zoe", "opus")?;
    join(&mut room, "ada", "opus")?;
    goal(&mut room, "zoe", json!({"folder":folder}))?;
    let turn = scheduler::claim_for(&mut room.data.db, 0, Some(&folder))?.unwrap();
    let path = PathBuf::from(room.data.db.path().unwrap());
    let card = json!({"action":"create","title":"Read the logs","owner":"@ada","next_action_state":"ready"});
    agent::call(&path, text(&turn, "key"), "room_task", &card)?;
    let sql = "SELECT count(*) FROM work JOIN jobs ON task=work.id WHERE owner='ada' AND actor='ada' AND state='queued'";
    assert_eq!(room.data.db.query_row(sql, [], |r| r.get::<_, i64>(0))?, 1);
    Ok(())
}

#[test]
fn an_import_into_an_empty_project_ends_with_its_lead() -> Result<()> {
    let agents = json!({
        "ada":{"template":"claude","core":"Reads","effort":"high"},
        "max":{"template":"codex","core":"Builds","effort":"high"},
        "zoe":{"template":"claude","core":"Leads","effort":"high"}});
    let tasks = json!([{"id":"t1","title":"Read the logs","status":"open"}]);
    for (wished, lead, backup) in [
        (json!({"lead":"zoe","backup":"max"}), "zoe", "max"),
        (json!({"lead":"gone","backup":"max"}), "max", ""),
        (V::Null, "ada", ""),
    ] {
        let (dir, mut room, _) = new_one(false)?;
        let old = dir.path().join("old");
        fs::create_dir(&old)?;
        fs::write(old.join("agents.json"), agents.to_string())?;
        let board = json!({"tasks":tasks,"responders":wished});
        fs::write(old.join("coordination.json"), board.to_string())?;
        control(&mut room, "import_legacy", json!({"path":old}))?;
        let (team, first, second) = team(&room)?;
        assert_eq!(team.as_object().unwrap().len(), 3);
        assert_eq!((first, second), (json!(lead), json!(backup)));
    }
    // A project that has a team keeps its lead.
    let (dir, mut room) = home();
    let old = dir.path().join("old");
    fs::create_dir(&old)?;
    fs::write(old.join("agents.json"), agents.to_string())?;
    let board = json!({"tasks":tasks,"responders":{"lead":"zoe","backup":"max"}});
    fs::write(old.join("coordination.json"), board.to_string())?;
    control(&mut room, "import_legacy", json!({"path":old}))?;
    assert_eq!(team(&room)?.1, "codex");
    Ok(())
}
