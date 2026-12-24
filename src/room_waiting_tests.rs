//! What waits for the owner, and what the owner's word does to a card.
use super::*;

const LONG: &str = "Which of the two layouts should I keep? ";

fn card(room: &mut Room, title: &str) -> Result<String> {
    send(
        room,
        json!({"action":"create","owner":"opus","title":title}),
    )
}
/// A finished card on which nothing was handed in.
fn finished(room: &mut Room, title: &str) -> Result<String> {
    let id = card(room, title)?;
    control(room, "move_card", json!({"task_id":id,"status":"review"}))?;
    Ok(id)
}
/// A finished card with a result, and the result's digest.
fn handed_in(room: &mut Room, title: &str, result: &str) -> Result<(String, String)> {
    let id = card(room, title)?;
    control(room, "move_card", json!({"task_id":id,"status":"working"}))?;
    let submit = json!({"action":"submit","task_id":id,"reviewer":"user","update":result});
    send(room, submit)?;
    Ok((id, providers::digest(result)))
}
fn decide(
    room: &mut Room,
    id: &str,
    digest: Option<&str>,
    verdict: &str,
    words: &str,
) -> Result<()> {
    let body = json!({"task_id":id,"digest":digest,"verdict":verdict,"text":words});
    control(room, "decide", body).map(|_| ())
}
fn answer(room: &mut Room, id: &str, words: &str) -> Result<()> {
    control(
        room,
        "answer",
        json!({"task_id":id,"text":words,"run":true}),
    )
    .map(|_| ())
}
fn undo(room: &mut Room, id: &str) -> Result<()> {
    control(room, "undo_move", json!({"task_id":id})).map(|_| ())
}
fn status(room: &Room, id: &str) -> Result<String> {
    let find = "SELECT status FROM work WHERE id=?1";
    Ok(room.data.db.query_row(find, [id], |r| r.get(0))?)
}
/// The kinds of the owner's entries in a card's history, the oldest first.
fn by_owner(room: &Room, id: &str) -> Result<Vec<String>> {
    let mut q = room
        .data
        .db
        .prepare("SELECT kind FROM history WHERE task=?1 AND actor='user' ORDER BY id")?;
    Ok(q.query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}
fn waiting(room: &Room) -> Result<Vec<V>> {
    super::super::waiting::list(&room.data.db)
}
fn ids(list: &[V]) -> Vec<&str> {
    list.iter().map(|v| text(v, "id")).collect()
}
/// The time in which a decision can be taken back is over.
fn later(room: &Room) -> Result<()> {
    room.data
        .db
        .execute("UPDATE jobs SET due=0 WHERE state='queued'", [])?;
    Ok(())
}
fn refused(outcome: Result<()>, says: &str) {
    let why = outcome.unwrap_err().to_string();
    assert!(why.contains(says), "{why}");
}

#[test]
fn a_card_without_a_result_is_decided_by_the_owner_alone() -> Result<()> {
    let (_dir, mut room) = home();
    let id = finished(&mut room, "Compare the layouts")?;
    assert_eq!(waiting(&room)?[0]["kind"], "review");

    decide(&mut room, &id, None, "approve", "")?;
    assert_eq!(status(&room, &id)?, "done");
    assert!(by_owner(&room, &id)?.contains(&"approve".to_owned()));
    assert!(waiting(&room)?.is_empty());
    undo(&mut room, &id)?;
    assert_eq!(status(&room, &id)?, "review");
    assert_eq!(ids(&waiting(&room)?), [&id]);

    refused(
        decide(&mut room, &id, None, "changes", " "),
        "Write what should change",
    );
    let resume = json!({"action":"resume"});
    send(&mut room, resume)?;
    decide(&mut room, &id, None, "changes", "Use the second layout")?;
    assert_eq!(status(&room, &id)?, "open");
    // It can be taken back until the agent starts, and then nobody hears it.
    assert!(claim(&mut room.data.db, 0)?.is_none());
    undo(&mut room, &id)?;
    assert_eq!(status(&room, &id)?, "review");
    assert!(claim(&mut room.data.db, 0)?.is_none());
    assert!(!by_owner(&room, &id)?.contains(&"revise".to_owned()));

    decide(&mut room, &id, None, "changes", "Use the first layout")?;
    later(&room)?;
    let turn = claim(&mut room.data.db, 1)?.context("Nobody started")?;
    assert!(text(&turn, "prompt").contains("Use the first layout"));
    assert!(!text(&turn, "prompt").contains("Use the second layout"));
    assert_eq!(turn["provider"], "opus");
    refused(undo(&mut room, &id), "changed after the move");
    Ok(())
}

#[test]
fn a_card_without_a_result_shows_the_whole_last_word() -> Result<()> {
    let (_dir, mut room) = home();
    let id = card(&mut room, "Compare the layouts")?;
    ready(&mut room, "codex");
    send(&mut room, json!({"action":"resume"}))?;
    let turn = call(&mut room, 0, "codex");
    let path = PathBuf::from(room.data.db.path().unwrap());
    let long = LONG.repeat(40);
    let report = json!({"action":"update","task_id":id,"update":long});
    agent::call(&path, text(&turn, "key"), "room_task", &report)?;
    control(
        &mut room,
        "move_card",
        json!({"task_id":id,"status":"review"}),
    )?;
    let open = waiting(&room)?;
    assert_eq!(open[0]["text"], long.trim());
    // The card is opus's, and codex wrote on it.
    assert_eq!(
        (&open[0]["by"], &open[0]["wrote"]),
        (&json!("opus"), &json!("codex"))
    );
    Ok(())
}

#[test]
fn a_change_without_a_word_is_not_shown_as_one() -> Result<()> {
    let (_dir, mut room) = home();
    let done = card(&mut room, "Compare the layouts")?;
    let asked = card(&mut room, "Choose a colour")?;
    ready(&mut room, "codex");
    send(&mut room, json!({"action":"resume"}))?;
    let turn = call(&mut room, 0, "codex");
    let path = PathBuf::from(room.data.db.path().unwrap());
    let update = |id: &str, change: V| {
        let mut body = change;
        body["action"] = json!("update");
        body["task_id"] = json!(id);
        agent::call(&path, text(&turn, "key"), "room_task", &body)
    };
    for id in [&done, &asked] {
        update(id, json!({"priority":2}))?;
        let line: String = room.data.db.query_row(
            "SELECT body FROM history WHERE task=?1 AND actor='codex' ORDER BY id DESC LIMIT 1",
            [id],
            |r| r.get(0),
        )?;
        assert_eq!(line, "open  opus");
    }
    update(&asked, json!({"status":"blocked"}))?;
    control(
        &mut room,
        "move_card",
        json!({"task_id":done,"status":"review"}),
    )?;
    let open = waiting(&room)?;
    assert_eq!(ids(&open), [&asked, &done]);
    assert_eq!(
        (&open[0]["by"], &open[0]["text"]),
        (&json!("codex"), &json!(""))
    );
    assert!(open[1]["text"].is_null() && open[1]["wrote"].is_null());

    // Words still count when such a line follows them.
    update(&asked, json!({"update":"Red or blue?"}))?;
    update(&asked, json!({"priority":3}))?;
    assert_eq!(waiting(&room)?[0]["text"], "Red or blue?");
    let release = json!({"action":"release","task_id":asked});
    agent::call(&path, text(&turn, "key"), "room_task", &release)?;
    update(&asked, json!({"status":"blocked"}))?;
    assert_eq!(waiting(&room)?[0]["text"], "Red or blue?");
    Ok(())
}

#[test]
fn a_result_that_fails_its_check_can_only_be_sent_back() -> Result<()> {
    let (_dir, mut room) = home();
    let (sound, digest) = handed_in(&mut room, "Sound", "Trial A")?;
    refused(
        decide(&mut room, &sound, None, "approve", ""),
        "result changed since you opened it",
    );
    decide(
        &mut room,
        &sound,
        Some(&digest),
        "approve",
        "Checked by hand",
    )?;
    assert_eq!(status(&room, &sound)?, "done");
    let approved: String = room.data.db.query_row(
        "SELECT body FROM history WHERE task=?1 AND kind='approve'",
        [&sound],
        |r| r.get(0),
    )?;
    assert_eq!(approved, "Checked by hand");

    let (broken, digest) = handed_in(&mut room, "Broken", "Trial B")?;
    room.data.db.execute(
        "UPDATE history SET body='Trial C' WHERE task=?1 AND kind='submit'",
        [&broken],
    )?;
    assert_eq!(waiting(&room)?[0]["text"], "Trial C");
    refused(
        decide(&mut room, &broken, Some(&digest), "approve", ""),
        "not the one that was handed in",
    );
    assert_eq!(status(&room, &broken)?, "review");
    decide(
        &mut room,
        &broken,
        Some(&digest),
        "changes",
        "Hand it in again",
    )?;
    assert_eq!(status(&room, &broken)?, "open");
    Ok(())
}

#[test]
fn an_answer_starts_the_agent_that_asked() -> Result<()> {
    let (_dir, mut room) = home();
    let id = card(&mut room, "Draft the table")?;
    let start = json!({"action":"update","task_id":id,"start":true,"direct":true,"run":true});
    send(&mut room, start)?;
    let turn = call(&mut room, 0, "opus");
    let question = LONG.repeat(40);
    let mut block = reply(&turn, "block", "");
    block["report"]["text"] = json!(question);
    finish(&mut room.data.db, text(&turn, "key"), &block)?;

    let open = waiting(&room)?;
    assert_eq!(open[0]["kind"], "question");
    assert_eq!(open[0]["by"], "opus");
    assert_eq!(open[0]["text"], question.trim());
    refused(answer(&mut room, &id, ""), "Write your answer first");
    answer(&mut room, &id, "Keep the second one")?;
    assert!(waiting(&room)?.is_empty());
    undo(&mut room, &id)?;
    assert_eq!(waiting(&room)?, open);

    send(&mut room, json!({"action":"pause"}))?;
    answer(&mut room, &id, "Keep the first one")?;
    later(&room)?;
    let turn = call(&mut room, 1, "opus");
    let prompt = text(&turn, "prompt");
    assert!(prompt.contains("Keep the first one") && !prompt.contains("Keep the second one"));
    refused(answer(&mut room, &id, "Once more"), "no longer waits");
    Ok(())
}

#[test]
fn blocked_cards_wait_for_the_owner_only_when_an_agent_asked() -> Result<()> {
    let (_dir, mut room) = home();
    let asked = card(&mut room, "Choose a colour")?;
    let own = card(&mut room, "Put aside")?;
    let behind = card(&mut room, "Behind another card")?;
    let first = card(&mut room, "First")?;
    let edit = json!({"action":"update","task_id":behind,"depends_on":[first]});
    send(&mut room, edit)?;
    // Someone else's turn puts the cards on Blocked.
    let lead = ready(&mut room, "codex");
    send(&mut room, json!({"action":"resume"}))?;
    let turn = call(&mut room, 0, "codex");
    let path = PathBuf::from(room.data.db.path().unwrap());
    for id in [&asked, &own, &behind] {
        let block =
            json!({"action":"update","task_id":id,"status":"blocked","update":"Red or blue?"});
        agent::call(&path, text(&turn, "key"), "room_task", &block)?;
    }
    assert_eq!(waiting(&room)?.len(), 2);
    for lane in ["open", "blocked"] {
        control(&mut room, "move_card", json!({"task_id":own,"status":lane}))?;
    }
    let open = waiting(&room)?;
    assert_eq!(ids(&open), [&asked]);
    assert_eq!(
        (&open[0]["by"], &open[0]["text"]),
        (&json!("codex"), &json!("Red or blue?"))
    );

    // What is taken back changes neither: the question waits again, and what
    // the owner put aside stays there.
    answer(&mut room, &asked, "Green")?;
    assert!(waiting(&room)?.is_empty());
    undo(&mut room, &asked)?;
    assert_eq!(waiting(&room)?, open);
    for id in [&asked, &own] {
        control(&mut room, "move_card", json!({"task_id":id,"status":"open"}))?;
        undo(&mut room, id)?;
        control(&mut room, "delete_card", json!({"task_id":id}))?;
        undo(&mut room, id)?;
    }
    assert_eq!(waiting(&room)?, open);

    // The card has no turn of its own yet. Its owner starts with the answer.
    answer(&mut room, &asked, "Blue")?;
    later(&room)?;
    let next = call(&mut room, 1, "opus");
    assert!(text(&next, "prompt").contains("Blue"));
    assert_eq!(status(&room, &lead)?, "working");
    Ok(())
}

#[test]
fn the_owner_of_a_card_goes_on_with_what_a_teammate_asked() -> Result<()> {
    let (_dir, mut room) = home();
    let owned = card(&mut room, "Choose a colour")?;
    let free = send(
        &mut room,
        json!({"action":"create","title":"Choose a font"}),
    )?;
    let left = send(
        &mut room,
        json!({"action":"create","owner":"gemini","title":"Choose a size"}),
    )?;
    let work = ready(&mut room, "codex");
    send(&mut room, json!({"action":"resume"}))?;
    let turn = call(&mut room, 0, "codex");
    let path = PathBuf::from(room.data.db.path().unwrap());
    for id in [&owned, &free, &left] {
        let block =
            json!({"action":"update","task_id":id,"status":"blocked","update":"Red or blue?"});
        agent::call(&path, text(&turn, "key"), "room_task", &block)?;
    }
    let goes_on = |room: &Room, id: &str| -> Result<V> {
        let open = waiting(room)?;
        let entry = open
            .iter()
            .find(|e| e["id"] == id)
            .context("Nothing waits")?;
        assert_eq!(entry["by"], "codex");
        Ok(entry["goes_on"].clone())
    };
    assert_eq!(goes_on(&room, &owned)?, "opus");
    assert_eq!(goes_on(&room, &left)?, "gemini");
    let gone = json!({"action":"control","op":members::LEFT,"agent":"gemini","body":{}});
    send(&mut room, gone)?;
    assert!(goes_on(&room, &left)?.is_null() && goes_on(&room, &free)?.is_null());
    control(&mut room, "pause_task", json!({"task_id":work}))?;

    answer(&mut room, &owned, "Blue")?;
    later(&room)?;
    let next = call(&mut room, 1, "opus");
    let prompt = text(&next, "prompt");
    assert!(prompt.contains("@codex asked the user") && prompt.contains("Red or blue?"));
    assert!(prompt.contains("Blue") && !prompt.contains("You asked the user"));
    // Without its owner a card goes on with the one who asked.
    for (n, id) in [(2, &free), (3, &left)] {
        answer(&mut room, id, "Blue")?;
        later(&room)?;
        let next = call(&mut room, n, "codex");
        assert!(text(&next, "prompt").contains("You asked the user"));
        deliver(&mut room, &next, "answer", "")?;
    }
    Ok(())
}

#[test]
fn answers_between_teammates_do_not_wait_for_the_owner() -> Result<()> {
    let (_dir, mut room) = home();
    let id = ready(&mut room, "codex");
    send(&mut room, json!({"action":"resume"}))?;
    let turn = call(&mut room, 0, "codex");
    let path = PathBuf::from(room.data.db.path().unwrap());
    let ask = json!({"action":"create","task_id":id,"assigned_to":"opus","text":"Check the sum"});
    agent::call(&path, text(&turn, "key"), "room_followup", &ask)?;
    let own = json!({"task_id":"","assigned_to":"gemini","text":"Summarise the week"});
    control(&mut room, "followup", own)?;
    for (n, who) in [(1, "opus"), (2, "gemini")] {
        let turn = call(&mut room, n, who);
        deliver(&mut room, &turn, "answer", "")?;
    }
    let open = waiting(&room)?;
    assert_eq!((open.len(), &open[0]["by"]), (1, &json!("gemini")));

    // With the owner's word on such a request its answer is for the owner.
    let ask = json!({"action":"create","task_id":id,"assigned_to":"opus","text":"Check the mean"});
    agent::call(&path, text(&turn, "key"), "room_followup", &ask)?;
    let first = call(&mut room, 3, "opus");
    assert!(text(&first, "prompt").contains("Check the mean"));
    let card: String = room.data.db.query_row(
        "SELECT task FROM jobs WHERE state='running' AND actor='opus'",
        [],
        |r| r.get(0),
    )?;
    let steer = json!({"task_id":card,"text":"Show the steps"});
    control(&mut room, "steer_task", steer)?;
    deliver(&mut room, &first, "answer", "")?;
    let again = call(&mut room, 4, "opus");
    deliver(&mut room, &again, "answer", "")?;
    assert!(ids(&waiting(&room)?).contains(&card.as_str()));
    Ok(())
}
