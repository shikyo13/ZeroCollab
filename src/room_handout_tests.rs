//! Handing out work: who starts, when, and what never starts twice.
use super::*;

/// A project goal led by codex, with gemini and opus on the team.
struct Goal {
    dir: tempfile::TempDir,
    room: Room,
    folder: String,
    id: String,
    turns: u64,
}
impl Goal {
    fn start(brief: &str) -> Result<Self> {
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
    fn card(&mut self, mut card: V) -> Result<String> {
        card["action"] = json!("create");
        send(&mut self.room, card)
    }
    /// The next turn that can start right now.
    fn next(&mut self) -> Result<Option<V>> {
        self.turns += 1;
        scheduler::claim_for(&mut self.room.data.db, self.turns, Some(&self.folder))
    }
    /// Everyone who can start right now, by provider.
    fn everyone(&mut self) -> Result<std::collections::BTreeMap<String, V>> {
        let mut team = std::collections::BTreeMap::new();
        while let Some(turn) = self.next()? {
            team.insert(text(&turn, "provider").to_owned(), turn);
        }
        Ok(team)
    }
    fn tool(&self, turn: &V, name: &str, args: V) -> Result<V> {
        let path = PathBuf::from(self.room.data.db.path().unwrap());
        agent::call(&path, text(turn, "key"), name, &args)
    }
    fn hand_out(&self, turn: &V, tasks: V) -> Result<V> {
        self.tool(
            turn,
            "room_turn",
            json!({"action":"delegate","tasks":tasks}),
        )
    }
    /// Ends a turn with the choice it has already made.
    fn reply(&mut self, turn: &V) -> Result<()> {
        deliver(&mut self.room, turn, "note", "")
    }
    fn end(&mut self, turn: &V, choice: &str) -> Result<()> {
        deliver(&mut self.room, turn, choice, "")
    }
    fn steer(&mut self, words: &str) -> Result<()> {
        let body = json!({"action":"steer","goal_id":self.id,"evidence":words});
        control(&mut self.room, "goal", body).map(|_| ())
    }
    fn count(&self, table: &str) -> i64 {
        let sql = format!("SELECT count(*) FROM {table}");
        self.room.data.db.query_row(&sql, [], |r| r.get(0)).unwrap()
    }
    fn look(&self, id: &str) -> V {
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

// Requests between teammates: who hears the answer, and what the owner sees.

impl Goal {
    /// Sends a teammate a review or a follow-up. The request, and its card.
    fn ask(&self, turn: &V, name: &str, args: V) -> Result<(i64, String)> {
        let sent = self.tool(turn, name, args)?;
        let request = sent["id"].as_i64().context("No request")?;
        let card = self.room.data.db.query_row(
            "SELECT task FROM jobs WHERE json_extract(info,'$.record')=?1",
            [request],
            |r| r.get(0),
        )?;
        Ok((request, card))
    }
    fn follow_up(&self, turn: &V, to: &str, words: &str) -> Result<(i64, String)> {
        let args = json!({"action":"create","assigned_to":to,"text":words});
        self.ask(turn, "room_followup", args)
    }
    fn review(&self, turn: &V, to: &str, revision: &str) -> Result<(i64, String)> {
        let args = json!({"action":"request","reviewer":to,"revision":revision,"text":"Read it"});
        self.ask(turn, "room_review", args)
    }
    fn answer(&mut self, turn: &V, words: &str) -> Result<()> {
        let mut said = reply(turn, "answer", "");
        said["report"]["text"] = json!(words);
        finish(&mut self.room.data.db, text(turn, "key"), &said)
    }
    /// The cards on the board by title, each with its column.
    fn board(&mut self) -> Result<Vec<(String, String)>> {
        let state = self.room.data.room_snapshot()?;
        let cards = state["tasks"].as_array().context("No board")?;
        let read = |t: &V| (text(t, "title").to_owned(), text(t, "status").to_owned());
        let mut cards: Vec<_> = cards.iter().map(read).collect();
        cards.sort();
        Ok(cards)
    }
    fn on_board(&mut self, titles: &[(&str, &str)]) -> Result<()> {
        let found = self.board()?;
        let found: Vec<_> = found
            .iter()
            .map(|(t, s)| (t.as_str(), s.as_str()))
            .collect();
        assert_eq!(found, titles);
        Ok(())
    }
    /// The kinds of all that waits for the owner.
    fn calls_owner(&self) -> Result<Vec<String>> {
        let all = super::super::waiting::list(&self.room.data.db)?;
        Ok(all.iter().map(|w| text(w, "kind").to_owned()).collect())
    }
    fn says(&self, card: &str, words: &str) -> Result<bool> {
        Ok(self.room.data.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM history WHERE task=?1 AND instr(body,?2))",
            [card, words],
            |r| r.get(0),
        )?)
    }
}

#[test]
fn an_answered_request_closes_and_wakes_the_teammate_who_asked() -> Result<()> {
    let mut goal = Goal::start("Finish the paper")?;
    let lead = goal.next()?.unwrap();
    let (_, sum) = goal.follow_up(&lead, "gemini", "Check the sum")?;
    let (_, draft) = goal.review(&lead, "opus", "draft 1")?;
    goal.end(&lead, "continue")?;
    // Neither shows on the board: not while it waits, at work or answered.
    let only = [("Finish the paper", "open")];
    goal.on_board(&only)?;
    let team = goal.everyone()?;
    assert_eq!(team.keys().collect::<Vec<_>>(), ["gemini", "opus"]);
    goal.on_board(&only)?;
    goal.answer(&team["gemini"], "The sum is 42")?;
    assert_eq!(goal.look(&sum)["status"], "done");
    assert!(
        goal.next()?.is_none(),
        "The lead waits for the review as well"
    );
    goal.answer(&team["opus"], "Changes requested: table two is wrong")?;
    assert_eq!(goal.look(&draft)["status"], "done");
    goal.on_board(&only)?;

    // Both answers reach the one who asked, and stay where they can be read.
    let lead = goal.next()?.unwrap();
    assert_eq!(lead["provider"], "codex");
    let main = goal.id.clone();
    for (card, words) in [(sum, "The sum is 42"), (draft, "table two is wrong")] {
        assert!(text(&lead, "prompt").contains(words), "{words}");
        assert!(goal.says(&card, words)? && goal.says(&main, words)?);
    }
    assert!(goal.calls_owner()?.is_empty());
    // The owner finds them between teammates, the newest first.
    let read = super::super::waiting::answered(&goal.room.data.db)?;
    let read: Vec<_> = read
        .iter()
        .map(|w| ["asker", "by", "text"].map(|k| text(w, k)))
        .collect();
    let draft = "Changes requested: table two is wrong";
    assert_eq!(
        read,
        [
            ["codex", "opus", draft],
            ["codex", "gemini", "The sum is 42"]
        ]
    );
    Ok(())
}

#[test]
fn a_round_of_reviews_leaves_only_the_finished_work_to_decide() -> Result<()> {
    let mut goal = Goal::start("Build the page")?;
    for (revision, verdict) in [
        ("one", "Request changes: no margin"),
        ("two", "Approved, it is right"),
    ] {
        let builder = goal.next()?.unwrap();
        assert_eq!(builder["provider"], "codex");
        goal.review(&builder, "opus", revision)?;
        goal.end(&builder, "continue")?;
        let checker = goal.next()?.unwrap();
        assert_eq!(checker["provider"], "opus");
        goal.answer(&checker, verdict)?;
    }
    let builder = goal.next()?.unwrap();
    assert!(text(&builder, "prompt").contains("Approved, it is right"));
    goal.end(&builder, "finish")?;
    goal.on_board(&[("Build the page", "review")])?;
    assert_eq!(goal.calls_owner()?, ["review"]);
    Ok(())
}

#[test]
fn a_request_answered_from_another_turn_closes_too() -> Result<()> {
    let mut goal = Goal::start("Finish the paper")?;
    let lead = goal.next()?.unwrap();
    goal.hand_out(&lead, json!([{"to":"opus","title":"Third run"}]))?;
    let opus = goal.next()?.unwrap();
    // Opus is at work, so the review waits and is answered on the way.
    let (request, asked) = goal.review(&lead, "opus", "draft 1")?;
    let verdict = json!({"action":"respond","review_id":request,"revision":"draft 1",
        "verdict":"changes_requested","text":"Table two is wrong"});
    goal.tool(&opus, "room_review", verdict)?;
    assert_eq!(goal.look(&asked)["status"], "done");
    assert!(goal.says(&asked, "Table two is wrong")?);

    goal.end(&lead, "continue")?;
    goal.end(&opus, "finish")?;
    // What was handed out is work, and its result is for the owner.
    goal.on_board(&[("Finish the paper", "open"), ("Third run", "review")])?;
    assert_eq!(goal.calls_owner()?, ["review"]);
    assert_eq!(goal.next()?.unwrap()["provider"], "codex");
    Ok(())
}

#[test]
fn a_request_that_ends_in_a_question_waits_for_the_owner() -> Result<()> {
    let mut goal = Goal::start("Finish the paper")?;
    let lead = goal.next()?.unwrap();
    goal.follow_up(&lead, "gemini", "Pick a journal")?;
    let gemini = goal.next()?.unwrap();
    goal.end(&gemini, "block")?;
    goal.on_board(&[
        ("Finish the paper", "working"),
        ("followup · Pick a journal", "blocked"),
    ])?;
    assert_eq!(goal.calls_owner()?, ["question"]);
    Ok(())
}

#[test]
fn a_card_that_only_looks_like_a_request_stays_on_the_board() -> Result<()> {
    let mut goal = Goal::start("Finish the paper")?;
    let lead = goal.next()?.unwrap();
    let (request, card) = goal.follow_up(&lead, "gemini", "Pick a journal")?;
    let brief = goal.look(&card)["details"].clone();
    let like = json!({"title":"followup · Pick a journal","details":"Pick one for us"});
    goal.card(like)?;
    let near = format!("{} and submit it", brief.as_str().unwrap());
    goal.card(json!({"title":format!("review · #{request}"),"details":near}))?;
    super::super::waiting::enlist(&goal.room.data.db)?;
    let shown = [
        ("Finish the paper", "working"),
        ("followup · Pick a journal", "open"),
        (&*format!("review · #{request}"), "open"),
    ];
    goal.on_board(&shown)
}

#[test]
fn a_card_that_waits_for_an_answer_starts_with_it() -> Result<()> {
    let mut goal = Goal::start("Finish the paper")?;
    let lead = goal.next()?.unwrap();
    let (_, card) = goal.follow_up(&lead, "gemini", "Pick a journal")?;
    // A link of the message itself has no place on the board either.
    let first = goal.card(json!({"title":"First"}))?;
    let db = &goal.room.data.db;
    db.execute("INSERT INTO scope VALUES(?1,'notes')", [&card])?;
    db.execute("UPDATE work SET status='done' WHERE id=?1", [&first])?;
    db.execute("INSERT INTO edge VALUES(?1,?2)", [&card, &first])?;
    let next = json!([{"to":"opus","title":"Set the margins","depends_on":[card]}]);
    goal.hand_out(&lead, next)?;
    goal.on_board(&[
        ("Finish the paper", "working"),
        ("First", "done"),
        ("Set the margins", "open"),
    ])?;
    let gemini = goal.next()?.unwrap();
    assert_eq!(gemini["provider"], "gemini");
    assert!(goal.next()?.is_none());
    goal.answer(&gemini, "The second one")?;
    assert_eq!(goal.next()?.unwrap()["provider"], "opus");
    Ok(())
}

#[test]
fn answers_from_before_close_when_the_project_opens() -> Result<()> {
    let mut goal = Goal::start("Finish the paper")?;
    let lead = goal.next()?.unwrap();
    let mut cards = vec![];
    for words in ["Check the sum", "Check the mean", "Do the third run"] {
        cards.push(goal.follow_up(&lead, "gemini", words)?.1);
        let turn = goal.next()?.unwrap();
        goal.answer(&turn, words)?;
    }
    goal.end(&lead, "finish")?;
    // As version 1.2.0 left them. One result was altered since, and one card
    // was handed out as work after its answer.
    let db = &goal.room.data.db;
    db.execute("UPDATE work SET status='review' WHERE status='done'", [])?;
    db.execute_batch("DROP VIEW off_board; DROP VIEW between_teammates; DROP TABLE messages")?;
    db.execute(
        "UPDATE history SET body='Another mean' WHERE task=?1 AND kind='submit'",
        [&cards[1]],
    )?;
    let handed_out = format!("{} • project • turn 1", super::super::handout::ASSIGNED);
    activity(db, &cards[2], "gemini", "wake", &handed_out)?;
    assert_eq!(goal.calls_owner()?.len(), 4);

    let root = goal.room.root.clone();
    let Goal { dir, room, .. } = goal;
    drop(room);
    let (room, folder) = (Room::open(root, false)?, String::new());
    let mut goal = Goal {
        dir,
        room,
        folder,
        id: String::new(),
        turns: 0,
    };
    assert_eq!(goal.look(&cards[0])["status"], "done");
    // Finished work and whatever is in doubt stays, and calls the owner.
    goal.on_board(&[
        ("Finish the paper", "review"),
        ("followup · Check the mean", "review"),
        ("followup · Do the third run", "review"),
    ])?;
    assert_eq!(goal.calls_owner()?, ["review"; 3]);
    Ok(())
}
