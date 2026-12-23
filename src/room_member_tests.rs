//! Removing a teammate: who takes over, what waits, and what stays.
use super::*;

/// Removes someone, with the lead and backup named when they have to change.
fn remove(room: &mut Room, who: &str, roles: V) -> Result<String> {
    send(
        room,
        json!({"action":"control","op":members::LEFT,"agent":who,"body":roles}),
    )
}
fn row(room: &Room, sql: &str, key: &str) -> V {
    let found: String = room
        .data
        .db
        .query_row(sql, [key], |r| r.get(0))
        .unwrap();
    serde_json::from_str(&found).unwrap()
}
fn card(room: &Room, id: &str) -> V {
    row(
        room,
        "SELECT json_object('owner',owner,'status',status,'reviewer',reviewer,'handoff',(SELECT recipient FROM handoff WHERE task=work.id)) FROM work WHERE id=?1",
        id,
    )
}
fn job(room: &Room, id: &str) -> V {
    row(
        room,
        "SELECT coalesce((SELECT json_object('actor',actor,'phase',phase,'state',state,'info',json(info)) FROM jobs WHERE task=?1),'null')",
        id,
    )
}
fn at_work(room: &Room) -> String {
    let sql = "SELECT task FROM jobs WHERE state='running'";
    room.data.db.query_row(sql, [], |r| r.get(0)).unwrap()
}
fn last_note(room: &Room, id: &str) -> String {
    room.data
        .db
        .query_row(
            "SELECT body FROM history WHERE task=?1 AND kind=?2 ORDER BY id DESC LIMIT 1",
            [id, members::LEFT],
            |r| r.get(0),
        )
        .unwrap()
}
fn window(room: &mut Room) -> V {
    let seen = std::cell::RefCell::new(V::Null);
    room.present(
        &|event| {
            if event["type"] == "runtime_state" {
                *seen.borrow_mut() = event["data"].clone();
            }
            Ok(())
        },
        json!({}),
    )
    .unwrap();
    seen.into_inner()
}
fn refused(outcome: Result<String>, says: &str) {
    let error = outcome.unwrap_err().to_string();
    assert!(error.contains(says), "{error}");
}

#[test]
fn removed_teammates_stay_gone_after_a_restart() -> Result<()> {
    let (dir, mut room) = home();
    refused(remove(&mut room, "codex", json!({})), "Choose a new lead");
    refused(
        remove(&mut room, "codex", json!({"lead":"codex"})),
        "from the team",
    );
    remove(&mut room, "codex", json!({"lead":"opus"}))?;
    remove(&mut room, "gemini", json!({}))?;
    refused(remove(&mut room, "gemini", json!({})), "not on the team");
    drop(room);
    let mut room = Room::open(dir.path().join("Studio"), false)?;
    let seen = window(&mut room);
    let team: Vec<_> = seen["agents"].as_object().unwrap().keys().collect();
    assert_eq!(team, ["opus"]);
    assert_eq!(
        seen["responders"]["configured"],
        json!({"lead":"opus","backup":""})
    );
    assert_eq!(
        crate::mentions::choices(&seen["agents"]),
        ["opus", "manager", "all"]
    );
    let say = |text: &str| json!({"action":"message","channel":"general","update":text});
    refused(
        send(&mut room, say("@codex are you there?")),
        "@codex is not on the team",
    );
    send(&mut room, say("@manager are you there?"))?;
    // The last one can go too, and the project still opens.
    remove(&mut room, "opus", json!({"lead":"","backup":""}))?;
    assert_eq!(window(&mut room)["agents"], json!({}));
    refused(send(&mut room, say("@manager hello")), "Nobody is on the team");
    Ok(())
}

#[test]
fn a_teammate_at_work_or_in_a_decision_is_not_removed() -> Result<()> {
    let (_dir, mut room) = home();
    let id = ready(&mut room, "gemini");
    send(&mut room, json!({"action":"resume"}))?;
    call(&mut room, 0, "gemini");
    refused(remove(&mut room, "gemini", json!({})), "Stop it first");
    assert_eq!(card(&room, &id)["owner"], "gemini");
    send(
        &mut room,
        json!({"action":"control","op":"stop","agent":"gemini","body":{}}),
    )?;
    assert_eq!(members::facts(&room.data.db, "gemini")?["working"], false);
    remove(&mut room, "gemini", json!({}))?;
    assert_eq!(card(&room, &id)["owner"], "");
    assert_eq!(card(&room, &id)["status"], "open");
    assert!(job(&room, &id).is_null());

    send(
        &mut room,
        json!({"action":"message","channel":"general","update":"@all Which plan?","panel":true,"confirmed_team":["codex","opus"]}),
    )?;
    assert_eq!(
        members::facts(&room.data.db, "codex")?["decision"]["title"],
        "General"
    );
    refused(
        remove(&mut room, "codex", json!({"lead":"opus"})),
        "team decision in General",
    );
    assert_eq!(config(&room.data.db)?["lead"], "codex");
    let open = decisions::state(&room.data.db, "general")?;
    control(&mut room, "panel_end", open)?;
    remove(&mut room, "codex", json!({"lead":"opus"}))?;
    Ok(())
}

#[test]
fn open_cards_wait_for_a_new_owner_and_history_keeps_the_name() -> Result<()> {
    let (_dir, mut room) = home();
    let waiting = ready(&mut room, "gemini");
    let done = send(
        &mut room,
        json!({"action":"create","owner":"gemini","title":"Finished earlier"}),
    )?;
    control(&mut room, "move_card", json!({"task_id":done,"status":"done"}))?;
    let checked = send(
        &mut room,
        json!({"action":"create","owner":"codex","title":"Checked by a peer"}),
    )?;
    send(
        &mut room,
        json!({"action":"update","task_id":checked,"status":"working"}),
    )?;
    send(
        &mut room,
        json!({"action":"submit","task_id":checked,"reviewer":"gemini","update":"proof"}),
    )?;
    control(
        &mut room,
        "followup",
        json!({"assigned_to":"gemini","text":"Compare the numbers","task_id":waiting}),
    )?;
    send(
        &mut room,
        json!({"action":"message","channel":"general","update":"@gemini What did you find?"}),
    )?;
    let facts = members::facts(&room.data.db, "gemini")?;
    assert_eq!(
        json!([facts["cards"], facts["questions"], facts["requests"]]),
        json!([2, 1, 1])
    );
    remove(&mut room, "gemini", json!({}))?;

    assert_eq!(card(&room, &waiting)["owner"], "");
    assert!(last_note(&room, &waiting).starts_with("@gemini was removed from the team."));
    assert_eq!(card(&room, &done)["owner"], "gemini");
    assert_eq!(card(&room, &checked)["reviewer"], "user");
    let left: i64 = room.data.db.query_row(
        "SELECT (SELECT count(*) FROM jobs WHERE actor='gemini')+(SELECT count(*) FROM records WHERE recipient='gemini' AND state='open')",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(left, 0);
    let answer: String = room.data.db.query_row(
        "SELECT body FROM posts WHERE actor='room' ORDER BY id DESC LIMIT 1",
        [],
        |r| r.get(0),
    )?;
    assert!(answer.contains("@gemini was removed"));
    // A new owner picks the card up and hears what happened to it.
    send(
        &mut room,
        json!({"action":"update","task_id":waiting,"owner":"opus"}),
    )?;
    send(
        &mut room,
        json!({"action":"update","task_id":waiting,"start":true,"direct":true}),
    )?;
    send(&mut room, json!({"action":"resume"}))?;
    let turn = call(&mut room, 0, "opus");
    assert_eq!(at_work(&room), waiting);
    assert!(text(&turn, "prompt").contains("@gemini was removed"));
    Ok(())
}

#[test]
fn turns_on_other_cards_go_on_without_the_teammate() -> Result<()> {
    let (_dir, mut room) = home();
    // A review passes to the next independent teammate.
    let id = ready(&mut room, "codex");
    send(&mut room, json!({"action":"resume"}))?;
    let lead = call(&mut room, 0, "codex");
    deliver(&mut room, &lead, "delegate", "opus")?;
    let work = call(&mut room, 1, "opus");
    deliver(&mut room, &work, "deliver", "gemini")?;
    remove(&mut room, "gemini", json!({}))?;
    let turn = job(&room, &id);
    assert_eq!(
        json!([turn["phase"], turn["actor"], turn["info"]["reviewer"]]),
        json!(["review", "codex", "codex"])
    );
    // Its worker leaves while the review runs. The findings stay on the card.
    let review = call(&mut room, 2, "codex");
    remove(&mut room, "opus", json!({"backup":""}))?;
    assert_eq!(card(&room, &id)["owner"], "");
    deliver(&mut room, &review, "revise", "")?;
    assert!(job(&room, &id).is_null());
    assert_eq!(card(&room, &id)["status"], "open");
    send(
        &mut room,
        json!({"action":"update","task_id":id,"owner":"codex","start":true,"direct":true}),
    )?;
    let next = call(&mut room, 3, "codex");
    assert!(text(&next, "prompt").contains("Result of revise"));
    Ok(())
}

#[test]
fn an_offer_nobody_can_take_goes_back() -> Result<()> {
    let (_dir, mut room) = home();
    let offered = ready(&mut room, "codex");
    send(&mut room, json!({"action":"resume"}))?;
    let lead = call(&mut room, 0, "codex");
    deliver(&mut room, &lead, "delegate", "gemini")?;
    let kept = send(
        &mut room,
        json!({"action":"create","owner":"opus","title":"Offered to a peer"}),
    )?;
    room.data.db.execute(
        "INSERT INTO handoff(task,recipient) VALUES(?1,'gemini')",
        [&kept],
    )?;
    remove(&mut room, "gemini", json!({}))?;
    let turn = job(&room, &offered);
    assert_eq!(
        json!([turn["phase"], turn["actor"], turn["state"]]),
        json!(["delegate", "codex", "queued"])
    );
    for id in [&offered, &kept] {
        assert!(card(&room, id)["handoff"].is_null());
    }
    assert_eq!(card(&room, &kept)["owner"], "opus");
    assert!(text(&call(&mut room, 1, "codex"), "prompt").contains("@gemini was removed"));
    Ok(())
}

#[test]
fn the_goal_goes_to_the_new_lead_or_waits_with_a_reason() -> Result<()> {
    let (dir, mut room) = home();
    let folder = dir.path().join("Main");
    let path = folder.to_str().unwrap();
    linked_tree(path)?;
    let goal = start_project(&mut room, path, "Compare the implementations", 0)?;
    let frame = scheduler::claim_for(&mut room.data.db, 0, Some(path))?.unwrap();
    let mut fork = reply(&frame, "delegate", "");
    fork["report"]["tasks"] =
        json!([{"to":"gemini","title":"Read the logs","details":"Read the logs"}]);
    finish(&mut room.data.db, text(&frame, "key"), &fork)?;
    let child: String = room.data.db.query_row(
        "SELECT child FROM subtasks WHERE parent=?1",
        [&goal],
        |r| r.get(0),
    )?;
    scheduler::claim_for(&mut room.data.db, 1, Some(path))?.unwrap();
    assert_eq!(at_work(&room), child);
    send(
        &mut room,
        json!({"action":"control","op":"stop","agent":"gemini","body":{}}),
    )?;
    remove(&mut room, "gemini", json!({}))?;
    remove(&mut room, "codex", json!({"lead":"opus"}))?;
    let c = config(&room.data.db)?;
    assert_eq!(c["goal"]["owner"], "opus");
    assert_eq!(card(&room, &goal)["owner"], "opus");
    // The parent wakes for its new lead and learns why one part has no result.
    let next = scheduler::claim_for(&mut room.data.db, 2, Some(path))?.unwrap();
    assert_eq!(
        (text(&next, "provider"), at_work(&room)),
        ("opus", goal.clone())
    );
    for said in ["@codex was removed", "@gemini was removed"] {
        assert!(text(&next, "prompt").contains(said), "{said}");
    }
    send(
        &mut room,
        json!({"action":"control","op":"stop","agent":"opus","body":{}}),
    )?;
    remove(&mut room, "opus", json!({"lead":"","backup":""}))?;
    let c = config(&room.data.db)?;
    assert_eq!(c["goal"]["status"], "paused");
    assert!(text(&c["goal"], "evidence").contains("nobody is left"));
    window(&mut room);
    let go_on = json!({"action":"resume","goal_id":goal});
    refused(
        control(&mut room, "goal", go_on.clone()),
        "Add a teammate first",
    );
    control(
        &mut room,
        "add_member",
        json!({"name":"atlas","engine":"opus","text":"Research"}),
    )?;
    control(&mut room, "goal", go_on)?;
    scheduler::claim_for(&mut room.data.db, 3, Some(path))?.unwrap();
    assert_eq!(at_work(&room), goal);
    assert_eq!(config(&room.data.db)?["goal"]["owner"], "atlas");
    Ok(())
}

#[test]
fn the_work_folder_stays_and_the_same_name_returns_to_it() -> Result<()> {
    let (dir, mut room) = home();
    let project = dir.path().join("Main");
    let path = project.to_str().unwrap();
    linked_tree(path)?;
    control(&mut room, "repository", json!({"path":path}))?;
    control(&mut room, "worktrees", json!({"path":path}))?;
    let plan = files::checkout_plan(&room.data.db, path, "gemini")?;
    let own = files::checkout(&plan)?;
    assert_eq!(
        members::unfinished(&members::facts(&room.data.db, "gemini")?["folders"][0]),
        ""
    );
    let git = files::Git::open(text(&plan, "path"))?;
    std::fs::write(own.join("src/a.rs"), "committed")?;
    git.run(&["add", "src/a.rs"], None)?;
    git.run(&["commit", "-q", "-m", "Own work"], None)?;
    std::fs::write(own.join("src/a.rs"), "not committed")?;
    std::fs::write(own.join("new notes.txt"), "not committed either")?;
    let head = git.head()?;
    let facts = members::facts(&room.data.db, "gemini")?;
    assert_eq!(
        members::unfinished(&facts["folders"][0]),
        "2 uncommitted changes and 1 commit that is not in the project's branch"
    );
    remove(&mut room, "gemini", json!({}))?;
    assert_eq!(std::fs::read_to_string(own.join("src/a.rs"))?, "not committed");
    assert!(own.join("new notes.txt").is_file());
    assert_eq!(git.head()?, head);
    let note = last_note(&room, "");
    assert!(note.contains(text(&plan, "path")) && note.contains("2 uncommitted changes"));

    control(
        &mut room,
        "add_member",
        json!({"name":"gemini","engine":"gemini","text":"Back again"}),
    )?;
    let again = files::checkout_plan(&room.data.db, path, "gemini")?;
    assert_eq!(files::checkout(&again)?, own);
    assert_eq!(std::fs::read_to_string(own.join("src/a.rs"))?, "not committed");
    Ok(())
}

#[test]
fn undoing_a_card_move_does_not_bring_the_teammate_back() -> Result<()> {
    let (_dir, mut room) = home();
    let id = ready(&mut room, "gemini");
    control(&mut room, "delete_card", json!({"task_id":id}))?;
    remove(&mut room, "gemini", json!({}))?;
    control(&mut room, "undo_move", json!({"task_id":id}))?;
    assert_eq!(card(&room, &id)["owner"], "");
    assert!(job(&room, &id).is_null());
    Ok(())
}

#[cfg(windows)]
#[test]
fn the_right_to_release_ends_with_the_teammate() -> Result<()> {
    let (_dir, mut room) = home();
    let make = |who: &str| json!({"action":"control","op":"release_manager","agent":who,"body":{}});
    send(&mut room, make("gemini"))?;
    remove(&mut room, "codex", json!({"lead":"opus"}))?;
    assert_eq!(window(&mut room)["release_manager"], "gemini");
    remove(&mut room, "gemini", json!({}))?;
    control(
        &mut room,
        "add_member",
        json!({"name":"gemini","engine":"gemini","text":""}),
    )?;
    assert_eq!(window(&mut room)["release_manager"], "");
    Ok(())
}
