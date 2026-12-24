//! Handing out work: who starts, when, and what never starts twice.
use super::*;

/// A project goal led by codex, with gemini and opus on the team.
pub(super) struct Goal {
    pub(super) dir: tempfile::TempDir,
    pub(super) room: Room,
    pub(super) folder: String,
    pub(super) id: String,
    pub(super) turns: u64,
}
impl Goal {
    pub(super) fn start(brief: &str) -> Result<Self> {
        let (dir, mut room) = home();
        let folder = dir.path().to_str().unwrap().to_owned();
        let id = start_project(&mut room, &folder, brief, 0)?;
        Ok(Self {
            dir,
            room,
            folder,
            id,
            turns: 0,
        })
    }
    pub(super) fn card(&mut self, mut card: V) -> Result<String> {
        card["action"] = json!("create");
        send(&mut self.room, card)
    }
    /// The next turn that can start right now.
    pub(super) fn next(&mut self) -> Result<Option<V>> {
        self.turns += 1;
        scheduler::claim_for(&mut self.room.data.db, self.turns, Some(&self.folder))
    }
    /// Everyone who can start right now, by provider.
    pub(super) fn everyone(&mut self) -> Result<std::collections::BTreeMap<String, V>> {
        let mut team = std::collections::BTreeMap::new();
        while let Some(turn) = self.next()? {
            team.insert(text(&turn, "provider").to_owned(), turn);
        }
        Ok(team)
    }
    pub(super) fn tool(&self, turn: &V, name: &str, args: V) -> Result<V> {
        let path = PathBuf::from(self.room.data.db.path().unwrap());
        agent::call(&path, text(turn, "key"), name, &args)
    }
    pub(super) fn hand_out(&self, turn: &V, tasks: V) -> Result<V> {
        self.tool(
            turn,
            "room_turn",
            json!({"action":"delegate","tasks":tasks}),
        )
    }
    /// Ends a turn with the choice it has already made.
    pub(super) fn reply(&mut self, turn: &V) -> Result<()> {
        deliver(&mut self.room, turn, "note", "")
    }
    pub(super) fn end(&mut self, turn: &V, choice: &str) -> Result<()> {
        deliver(&mut self.room, turn, choice, "")
    }
    pub(super) fn steer(&mut self, words: &str) -> Result<()> {
        let body = json!({"action":"steer","goal_id":self.id,"evidence":words});
        control(&mut self.room, "goal", body).map(|_| ())
    }
    pub(super) fn count(&self, table: &str) -> i64 {
        let sql = format!("SELECT count(*) FROM {table}");
        self.room.data.db.query_row(&sql, [], |r| r.get(0)).unwrap()
    }
    pub(super) fn look(&self, id: &str) -> V {
        let found: String = self
            .room
            .data
            .db
            .query_row(
                "SELECT json_object('title',title,'details',details,'owner',owner,'status',status,'priority',priority,
                 'labels',(SELECT group_concat(label) FROM tags WHERE task=work.id),
                 'parent',(SELECT parent FROM subtasks WHERE child=work.id),
                 'state',(SELECT state FROM jobs WHERE task=work.id)) FROM work WHERE id=?1",
                [id],
                |r| r.get(0),
            )
            .unwrap();
        serde_json::from_str(&found).unwrap()
    }
}
fn refused(outcome: Result<V>, says: &str) {
    let error = outcome.unwrap_err().to_string();
    assert!(error.contains(says), "{error}");
}

#[test]
fn cards_on_the_board_start_at_once_and_stay_one_card() -> Result<()> {
    let mut goal = Goal::start("Finish the open cards")?;
    let logs = goal.card(json!({"title":"Read the logs","details":"Every log of May","labels":["logs"],"priority":2}))?;
    let chart = goal.card(json!({"title":"Draw the chart","details":"One line per day"}))?;
    let cards = goal.count("work");
    let lead = goal.next()?.unwrap();
    goal.hand_out(
        &lead,
        json!([{"to":"gemini","task_id":logs,"details":"Start with the newest"},{"to":"@opus","task_id":chart}]),
    )?;
    // Both start while the lead is still at work.
    let team = goal.everyone()?;
    assert_eq!(team.keys().collect::<Vec<_>>(), ["gemini", "opus"]);
    assert_eq!(goal.count("work"), cards);
    let told = text(&team["gemini"], "prompt");
    for words in [
        "Finish the open cards",
        "Every log of May",
        "Start with the newest",
    ] {
        assert!(told.contains(words), "{words}");
    }
    assert_eq!(
        goal.look(&logs),
        json!({"title":"Read the logs","details":"Every log of May","owner":"gemini","status":"working",
            "priority":2,"labels":"logs","parent":goal.id,"state":"running"})
    );
    // The other tool does the same.
    let third = goal.card(json!({"title":"Check the axis"}))?;
    goal.tool(
        &lead,
        "room_task",
        json!({"action":"delegate","task_id":third,"owner":"gemini"}),
    )?;
    assert_eq!(goal.count("work"), cards + 1);
    goal.reply(&lead)?;
    goal.end(&team["opus"], "finish")?;
    goal.end(&team["gemini"], "finish")?;
    let last = goal.next()?.unwrap();
    assert_eq!(goal.look(&third)["state"], "running");
    assert!(
        goal.next()?.is_none(),
        "The lead waits for every assignment"
    );
    goal.end(&last, "finish")?;
    assert_eq!(goal.next()?.unwrap()["provider"], "codex");
    Ok(())
}

#[test]
fn a_new_direction_keeps_the_hand_out_and_reaches_the_lead_at_once() -> Result<()> {
    let mut goal = Goal::start("Compare both runs")?;
    let lead = goal.next()?.unwrap();
    goal.hand_out(
        &lead,
        json!([{"to":"gemini","title":"First run","details":"Read it"},{"to":"opus","title":"Second run","details":"Read it"}]),
    )?;
    goal.steer("Leave out the warm-up")?;
    goal.reply(&lead)?;
    assert_eq!(goal.count("subtasks"), 2);
    let team = goal.everyone()?;
    assert_eq!(team.keys().collect::<Vec<_>>(), ["codex", "gemini", "opus"]);
    assert!(text(&team["codex"], "prompt").contains("Leave out the warm-up"));
    // The extra turn goes back to waiting, however it ends.
    refused(
        goal.tool(&team["codex"], "room_turn", json!({"action":"finish"})),
        "still at work",
    );
    goal.end(&team["codex"], "continue")?;
    assert!(goal.next()?.is_none());
    // A direction that comes while the lead waits wakes it as well.
    goal.steer("Report the median")?;
    let again = goal.next()?.unwrap();
    assert_eq!(again["provider"], "codex");
    assert!(text(&again, "prompt").contains("Report the median"));
    goal.reply(&again)?;
    assert!(goal.next()?.is_none());
    // The teammates hear both directions before their results count.
    for turn in [&team["gemini"], &team["opus"]] {
        goal.end(turn, "finish")?;
    }
    let team = goal.everyone()?;
    assert_eq!(team.keys().collect::<Vec<_>>(), ["gemini", "opus"]);
    for turn in team.values() {
        assert!(text(turn, "prompt").contains("Report the median"));
        goal.end(turn, "finish")?;
    }
    assert_eq!(goal.next()?.unwrap()["provider"], "codex");
    assert_eq!(goal.count("subtasks"), 2);
    Ok(())
}

#[test]
fn the_same_work_never_starts_twice() -> Result<()> {
    let mut goal = Goal::start("Finish the open cards")?;
    let logs = goal.card(json!({"title":"Read the logs"}))?;
    let work = json!([{"to":"gemini","task_id":logs},{"to":"opus","title":"Draw the chart","details":"One line per day"}]);
    let lead = goal.next()?.unwrap();
    goal.hand_out(&lead, work.clone())?;
    let team = goal.everyone()?;
    let (cards, turns) = (goal.count("work"), goal.count("attempts"));
    let again = goal.hand_out(&lead, work.clone())?;
    assert_eq!(again["assignments"][0]["state"], "running");
    // One of them is done before the lead's turn breaks off.
    goal.end(&team["opus"], "finish")?;
    let key = text(&lead, "key");
    scheduler::failure(&mut goal.room.data.db, key, "network interrupted")?;
    goal.room.data.db.execute("UPDATE jobs SET due=0", [])?;
    let lead = goal
        .next()?
        .context("The lead goes on while gemini works")?;
    assert_eq!(lead["provider"], "codex");
    goal.hand_out(&lead, work.clone())?;
    goal.tool(
        &lead,
        "room_task",
        json!({"action":"delegate","task_id":logs,"owner":"gemini","update":"Now with the errors"}),
    )?;
    // A later choice neither takes the work back nor repeats it.
    goal.end(&lead, "continue")?;
    assert!(goal.next()?.is_none());
    assert_eq!(
        (goal.count("work"), goal.count("attempts")),
        (cards, turns + 1)
    );
    goal.end(&team["gemini"], "finish")?;
    let lead = goal.next()?.unwrap();
    assert_eq!(lead["provider"], "codex");
    refused(
        goal.hand_out(&lead, json!([{"to":"gemini","task_id":logs}])),
        "waits for review",
    );
    Ok(())
}

#[test]
fn a_hand_out_that_cannot_start_says_why() -> Result<()> {
    let mut goal = Goal::start("Finish the open cards")?;
    let done = goal.card(json!({"title":"Old card"}))?;
    control(
        &mut goal.room,
        "move_card",
        json!({"task_id":done,"status":"done"}),
    )?;
    let busy = goal.card(json!({"title":"Busy card"}))?;
    let first = goal.card(json!({"title":"First step"}))?;
    let later = goal.card(json!({"title":"Second step","depends_on":[first]}))?;
    let open = goal.card(json!({"title":"Open card"}))?;
    let stop = json!({"action":"control","op":"stop","agent":"opus","body":{}});
    send(&mut goal.room, stop)?;
    let lead = goal.next()?.unwrap();
    goal.hand_out(&lead, json!([{"to":"gemini","task_id":busy}]))?;
    let (jobs, id) = (goal.count("jobs"), goal.id.clone());
    for (work, says) in [
        (json!({"to":"gemini","task_id":done}), "“Old card” is done"),
        (
            json!({"to":"codex","task_id":busy}),
            "“Busy card” is already with @gemini",
        ),
        (json!({"to":"opus","task_id":open}), "@opus is stopped"),
        (
            json!({"to":"atlas","task_id":open}),
            "@atlas is not on the team",
        ),
        (
            json!({"to":"gemini","task_id":"nothing"}),
            "There is no card nothing",
        ),
        (
            json!({"to":"gemini","task_id":id}),
            "“Finish the open cards” is the card this work belongs to",
        ),
    ] {
        // Nothing of the call starts, so the lead can correct and repeat it.
        let tasks = json!([{"to":"gemini","task_id":open}, work]);
        refused(
            goal.hand_out(&lead, tasks),
            &format!("Nothing was started. Assignment 2: {says}"),
        );
        assert_eq!(goal.count("jobs"), jobs);
    }
    let told = goal.hand_out(&lead, json!([{"to":"gemini","task_id":later}]))?;
    assert_eq!(told["assignments"][0]["state"], "waiting");
    assert!(text(&told["assignments"][0], "note").contains("First step"));
    // A card does not reach Working by hand while nobody works on it.
    let mut by_hand = json!({"action":"update","task_id":open,"status":"working"});
    refused(
        goal.tool(&lead, "room_task", by_hand.clone()),
        "Hand it out",
    );
    by_hand["owner"] = json!("gemini");
    refused(goal.tool(&lead, "room_task", by_hand), "Hand it out");
    Ok(())
}

#[test]
fn a_question_in_chat_can_start_a_card() -> Result<()> {
    let mut goal = Goal::start("Finish the open cards")?;
    let card = goal.card(json!({"title":"Read the logs","details":"Every log of May"}))?;
    send(
        &mut goal.room,
        json!({"action":"message","channel":"general","update":"@opus Please give the logs to Gemini"}),
    )?;
    let team = goal.everyone()?;
    goal.tool(
        &team["opus"],
        "room_task",
        json!({"action":"delegate","task_id":card,"owner":"gemini"}),
    )?;
    let started = goal.next()?.unwrap();
    assert_eq!(
        (&started["provider"], &started["project"]),
        (&json!("gemini"), &json!(true))
    );
    // The question is not a card, so nothing on the board belongs to it.
    assert!(goal.look(&card)["parent"].is_null());
    Ok(())
}

#[test]
fn a_card_marked_ready_runs_in_a_team_from_one_provider() -> Result<()> {
    let mut goal = Goal::start("Finish the open cards")?;
    let card = goal.card(json!({"title":"Read the logs","owner":"gemini"}))?;
    let alone = json!({"name":"gemini","engine":"codex","text":""});
    control(&mut goal.room, "edit_member", alone)?;
    let stop = json!({"action":"control","op":"stop","agent":"opus","body":{}});
    send(&mut goal.room, stop)?;
    let lead = goal.next()?.unwrap();
    goal.tool(
        &lead,
        "room_task",
        json!({"action":"update","task_id":card,"next_action_state":"ready"}),
    )?;
    let started = goal.next()?.context("Nobody started")?;
    assert_eq!(started["project"], true);
    assert_eq!(goal.look(&card)["state"], "running");
    Ok(())
}

#[test]
fn queues_from_version_1_1_1_go_on() -> Result<()> {
    let mut goal = Goal::start("Compare both runs")?;
    let lead = goal.next()?.unwrap();
    // That version kept the hand-out until the reply and wrote none of the new marks.
    let choice = json!({"token":lead["key"],"report":{"decision":"delegate",
        "tasks":[{"to":"gemini","title":"First run","details":"Read it"},{"to":"opus","title":"Second run"}]}});
    let forget = |room: &Room| {
        room.data.db.execute_batch(
            "DROP TABLE hand_outs; UPDATE jobs SET info=json_remove(info,'$.unfinished','$.workspace')",
        )
    };
    goal.room.data.db.execute(
        "UPDATE jobs SET info=json_set(info,'$.turn_action',json(?2)) WHERE token=?1",
        params![text(&lead, "key"), choice.to_string()],
    )?;
    goal.steer("Leave out the warm-up")?;
    let saved = reply(&lead, "note", "");
    scheduler::stash_reply(&goal.room.data.db, text(&lead, "key"), &saved)?;
    forget(&goal.room)?;
    let Goal {
        dir,
        room,
        folder,
        id,
        turns,
    } = goal;
    drop(room);
    let room = Room::open(dir.path().join("Studio"), false)?;
    let mut goal = Goal {
        dir,
        room,
        folder,
        id,
        turns,
    };
    let team = goal.everyone()?;
    assert_eq!(team.keys().collect::<Vec<_>>(), ["codex", "gemini", "opus"]);
    goal.end(&team["codex"], "continue")?;
    // A lead that already waits goes on waiting, and wakes with the results.
    goal.room
        .data
        .db
        .execute_batch("UPDATE jobs SET info=json_remove(info,'$.unfinished','$.workspace')")?;
    assert!(goal.next()?.is_none());
    goal.end(&team["gemini"], "finish")?;
    goal.end(&team["opus"], "finish")?;
    assert_eq!(goal.next()?.unwrap()["provider"], "codex");
    Ok(())
}

#[test]
fn results_wake_the_lead_before_its_own_wait_is_over() -> Result<()> {
    // The teammate may finish after the lead's turn or while it still runs.
    for during in [false, true] {
        let mut goal = Goal::start("Compare both runs")?;
        let lead = goal.next()?.unwrap();
        goal.hand_out(&lead, json!([{"to":"gemini","title":"First run"}]))?;
        let worker = goal.next()?.unwrap();
        if during {
            goal.end(&worker, "finish")?;
        }
        let wait = json!({"action":"continue","wait_seconds":1800});
        goal.tool(&lead, "room_turn", wait.clone())?;
        goal.reply(&lead)?;
        if !during {
            assert!(goal.next()?.is_none());
            goal.end(&worker, "finish")?;
        }
        let lead = goal.next()?.context("The result wakes the lead")?;
        assert_eq!(lead["provider"], "codex");
        // Once it knows every result, its own wait counts again.
        goal.tool(&lead, "room_turn", wait)?;
        goal.reply(&lead)?;
        assert!(goal.next()?.is_none());
    }
    Ok(())
}

#[test]
fn a_lead_cannot_block_the_goal_while_assignments_are_at_work() -> Result<()> {
    let mut goal = Goal::start("Compare both runs")?;
    let lead = goal.next()?.unwrap();
    // This choice is older than the hand-out and still must not count.
    goal.tool(
        &lead,
        "room_turn",
        json!({"action":"block","text":"Waiting for gemini"}),
    )?;
    for title in ["First run", "Second run"] {
        goal.tool(
            &lead,
            "room_task",
            json!({"action":"delegate","owner":"gemini","title":title}),
        )?;
    }
    goal.reply(&lead)?;
    let first = goal.next()?.unwrap();
    goal.steer("Report the median")?;
    let lead = goal.next()?.context("The direction reaches the lead")?;
    assert_eq!(lead["provider"], "codex");
    refused(
        goal.tool(&lead, "room_turn", json!({"action":"block"})),
        "still at work",
    );
    goal.reply(&lead)?;
    assert_eq!(config(&goal.room.data.db)?["goal"]["status"], "active");
    goal.end(&first, "finish")?;
    // The first run goes on with the direction, then the second one starts.
    for _ in 0..2 {
        let turn = goal.next()?.context("The assignments go on")?;
        assert_eq!(turn["provider"], "gemini");
        goal.end(&turn, "finish")?;
    }
    assert_eq!(goal.next()?.unwrap()["provider"], "codex");
    Ok(())
}

#[test]
fn a_planning_turn_gives_its_card_away_and_starts_nothing_else() -> Result<()> {
    let mut goal = Goal::start("Finish the open cards")?;
    let card = goal.card(json!({"title":"Read the logs","owner":"opus"}))?;
    send(
        &mut goal.room,
        json!({"action":"update","task_id":card,"next_action_state":"ready"}),
    )?;
    let plan = goal.everyone()?.remove("opus").unwrap();
    let cards = goal.count("work");
    goal.tool(
        &plan,
        "room_turn",
        json!({"action":"delegate","to":"gemini","tasks":[{"to":"gemini","title":"Read the logs of May"}]}),
    )?;
    goal.reply(&plan)?;
    assert_eq!(goal.count("work"), cards);
    assert_eq!(goal.next()?.unwrap()["provider"], "gemini");
    assert_eq!(goal.look(&card)["state"], "running");
    Ok(())
}

#[test]
fn a_card_handed_out_from_a_request_stays_with_its_lead() -> Result<()> {
    let mut goal = Goal::start("Finish the open cards")?;
    let lead = goal.next()?.unwrap();
    let card = goal.hand_out(&lead, json!([{"to":"opus","title":"Third run"}]))?;
    let card = text(&card["assignments"][0], "task_id").to_owned();
    let worker = goal.next()?.unwrap();
    goal.end(&worker, "block")?;
    goal.tool(
        &lead,
        "room_followup",
        json!({"action":"create","assigned_to":"gemini","text":"Can you get the third run going?"}),
    )?;
    let helper = goal.next()?.unwrap();
    assert_eq!(helper["provider"], "gemini");
    goal.tool(
        &helper,
        "room_task",
        json!({"action":"delegate","task_id":card,"owner":"opus"}),
    )?;
    assert_eq!(goal.look(&card)["parent"], goal.id);
    goal.reply(&helper)?;
    goal.end(&lead, "continue")?;
    let worker = goal.next()?.unwrap();
    assert_eq!(worker["provider"], "opus");
    assert!(goal.next()?.is_none(), "The lead waits for the card");
    goal.end(&worker, "finish")?;
    assert_eq!(goal.next()?.unwrap()["provider"], "codex");
    Ok(())
}
