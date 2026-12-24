//! Messages between teammates: they are never on the board, whoever asked hears
//! how each one ends, and what nobody moves on calls the owner.
use super::{handing_out::Goal, *};
use crate::workspace::room::{messages, waiting};

impl Goal {
    /// Sends a teammate a review or a follow-up. The request, and its card.
    fn ask(&self, turn: &V, name: &str, args: V) -> Result<(i64, String)> {
        let sent = self.tool(turn, name, args)?;
        let request = sent["id"].as_i64().context("No request")?;
        let card = self.room.data.db.query_row(
            "SELECT task FROM messages WHERE record=?1",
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
    fn task(&self, turn: &V, args: V) -> Result<V> {
        self.tool(turn, "room_task", args)
    }
    fn answer(&mut self, turn: &V, words: &str) -> Result<()> {
        let mut said = reply(turn, "answer", "");
        said["report"]["text"] = json!(words);
        finish(&mut self.room.data.db, text(turn, "key"), &said)
    }
    /// Ends a turn with a question to the owner.
    fn question(&mut self, turn: &V, words: &str) -> Result<()> {
        let mut said = reply(turn, "block", "");
        said["report"]["text"] = json!(words);
        finish(&mut self.room.data.db, text(turn, "key"), &said)
    }
    /// The next turn, which has to be this teammate's.
    fn turn_of(&mut self, who: &str) -> Result<V> {
        // What the owner did can be taken back for a moment.
        self.room
            .data
            .db
            .execute("UPDATE jobs SET due=0 WHERE state='queued'", [])?;
        let turn = self.next()?.with_context(|| format!("No turn for {who}"))?;
        assert_eq!(turn["provider"], who);
        Ok(turn)
    }
    fn owner(&mut self, op: &str, who: &str) -> Result<()> {
        let press = json!({"action":"control","op":op,"agent":who,"body":{}});
        send(&mut self.room, press).map(drop)
    }
    /// The cards on the board by title, each with its column.
    fn on_board(&mut self, titles: &[(&str, &str)]) -> Result<()> {
        let state = self.room.data.room_snapshot()?;
        let cards = state["tasks"].as_array().context("No board")?;
        let mut found: Vec<_> = cards
            .iter()
            .map(|t| (text(t, "title"), text(t, "status")))
            .collect();
        found.sort();
        let mut titles = titles.to_vec();
        titles.sort();
        assert_eq!(found, titles);
        Ok(())
    }
    /// All that waits for the owner: what it is, and what is said about it.
    fn calls(&self) -> Result<Vec<(String, String)>> {
        let all = waiting::list(&self.room.data.db)?;
        let read = |w: &V| (text(w, "kind").to_owned(), text(w, "text").to_owned());
        Ok(all.iter().map(read).collect())
    }
    fn calls_owner(&self, kinds: &[&str]) -> Result<()> {
        let found = self.calls()?;
        let found: Vec<_> = found.iter().map(|(kind, _)| kind.as_str()).collect();
        assert_eq!(found, kinds);
        Ok(())
    }
    fn says(&self, card: &str, words: &str) -> Result<bool> {
        Ok(self.room.data.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM history WHERE task=?1 AND instr(body,?2))",
            [card, words],
            |r| r.get(0),
        )?)
    }
    fn state_of(&self, request: i64) -> Result<String> {
        let find = "SELECT state FROM records WHERE id=?1";
        Ok(self.room.data.db.query_row(find, [request], |r| r.get(0))?)
    }
    /// Quits, does something to the closed project file and starts again.
    fn restart(self, meanwhile: impl FnOnce(&Connection) -> Result<()>) -> Result<Self> {
        let Goal {
            dir,
            room,
            folder,
            id,
            turns,
        } = self;
        let root = room.root.clone();
        let file = root.join("project-home.zcwork");
        drop(room);
        meanwhile(&Connection::open(file)?)?;
        Ok(Self {
            room: Room::open(root, false)?,
            dir,
            folder,
            id,
            turns,
        })
    }
}
/// Makes the file one that version 1.2.0 wrote.
const AS_BEFORE: &str = "DROP TRIGGER rewritten_message; DROP TRIGGER message_at_work;
    DROP VIEW between_teammates; DROP TABLE messages;";

const MAIN: &str = "Finish the paper";
const ONLY: [(&str, &str); 1] = [(MAIN, "working")];

#[test]
fn an_answered_request_closes_and_wakes_the_teammate_who_asked() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
    let lead = goal.next()?.unwrap();
    let (_, sum) = goal.follow_up(&lead, "gemini", "Check the sum")?;
    let (_, draft) = goal.review(&lead, "opus", "draft 1")?;
    goal.end(&lead, "continue")?;
    // Neither shows on the board: not while it waits, at work or answered.
    let only = [(MAIN, "open")];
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
    for (card, words) in [(&sum, "The sum is 42"), (&draft, "table two is wrong")] {
        assert!(text(&lead, "prompt").contains(words), "{words}");
        assert!(goal.says(card, words)? && goal.says(&main, words)?);
    }
    goal.calls_owner(&[])
}

#[test]
fn a_round_of_reviews_leaves_only_the_finished_work_to_decide() -> Result<()> {
    let mut goal = Goal::start("Build the page")?;
    for (revision, verdict) in [
        ("one", "Request changes: no margin"),
        ("two", "Approved, it is right"),
    ] {
        let builder = goal.turn_of("codex")?;
        goal.review(&builder, "opus", revision)?;
        goal.end(&builder, "continue")?;
        let checker = goal.turn_of("opus")?;
        goal.answer(&checker, verdict)?;
    }
    let builder = goal.next()?.unwrap();
    assert!(text(&builder, "prompt").contains("Approved, it is right"));
    goal.end(&builder, "finish")?;
    goal.on_board(&[("Build the page", "review")])?;
    goal.calls_owner(&["review"])
}

#[test]
fn a_request_answered_from_another_turn_closes_too() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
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
    let read = messages::open(&goal.room.data.db, &asked)?;
    assert_eq!(read["text"], "Table two is wrong");

    goal.end(&lead, "continue")?;
    goal.end(&opus, "finish")?;
    // What was handed out is work, and its result is for the owner.
    goal.on_board(&[(MAIN, "open"), ("Third run", "review")])?;
    goal.calls_owner(&["review"])?;
    goal.turn_of("codex").map(drop)
}

/// A turn can break off after its answer was sent, and is not repeated then.
#[test]
fn an_answered_request_gets_no_second_turn_when_its_first_one_fails() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
    let lead = goal.next()?.unwrap();
    let (request, card) = goal.follow_up(&lead, "gemini", "Pick a journal")?;
    goal.end(&lead, "continue")?;
    let gemini = goal.turn_of("gemini")?;
    let db = &mut goal.room.data.db;
    scheduler::failure(db, text(&gemini, "key"), "network interrupted")?;
    // Without an answer it is tried again.
    let gemini = goal.turn_of("gemini")?;
    let sent = json!({"action":"resolve","followup_id":request,"text":"The second one"});
    goal.tool(&gemini, "room_followup", sent)?;
    let db = &mut goal.room.data.db;
    scheduler::failure(db, text(&gemini, "key"), "network interrupted")?;
    assert_eq!(goal.look(&card)["status"], "done");
    let lead = goal.turn_of("codex")?;
    assert!(text(&lead, "prompt").contains("The second one"));
    assert!(goal.next()?.is_none());
    Ok(())
}

#[test]
fn a_question_to_the_owner_waits_beside_the_board_and_ends_with_the_answer() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
    let lead = goal.next()?.unwrap();
    let (request, card) = goal.follow_up(&lead, "gemini", "Pick a journal")?;
    goal.end(&lead, "continue")?;
    let gemini = goal.turn_of("gemini")?;
    goal.question(&gemini, "The first or the second one?")?;
    goal.on_board(&[(MAIN, "open")])?;
    let asks = waiting::list(&goal.room.data.db)?;
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0]["kind"], "question");
    assert_eq!(asks[0]["text"], "The first or the second one?");
    assert_eq!(
        (&asks[0]["by"], &asks[0]["asker"]),
        (&json!("gemini"), &json!("codex"))
    );
    assert_eq!(asks[0]["card"]["details"], "Pick a journal");

    let answer = json!({"task_id":card,"text":"The second one","run":true});
    control(&mut goal.room, "answer", answer)?;
    goal.on_board(&[(MAIN, "open")])?;
    goal.calls_owner(&[])?;
    let turns: i64 = goal.count("attempts");
    let gemini = loop {
        let turn = goal.turn_of_any()?;
        if turn["provider"] == "gemini" {
            break turn;
        }
        goal.end(&turn, "continue")?;
        assert!(goal.count("attempts") < turns + 5, "Gemini never went on");
    };
    assert!(text(&gemini, "prompt").contains("The second one"));
    goal.answer(&gemini, "It is the second journal")?;
    // It never asks for an approval, and whoever asked has the answer.
    assert_eq!(goal.look(&card)["status"], "done");
    assert_eq!(goal.state_of(request)?, "answered");
    goal.calls_owner(&[])?;
    let main = goal.id.clone();
    assert!(goal.says(&main, "It is the second journal")?);
    let lead = goal.turn_of("codex")?;
    assert!(text(&lead, "prompt").contains("It is the second journal"));
    Ok(())
}
impl Goal {
    fn turn_of_any(&mut self) -> Result<V> {
        let db = &self.room.data.db;
        db.execute("UPDATE jobs SET due=0 WHERE state='queued'", [])?;
        self.next()?.context("Nobody goes on")
    }
}

#[test]
fn a_released_message_calls_the_owner_and_goes_on_with_its_next_holder() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
    let lead = goal.next()?.unwrap();
    let (request, card) = goal.review(&lead, "gemini", "draft 1")?;
    let told = goal.task(&lead, json!({"action":"release","task_id":card}))?;
    assert!(text(&told, "note").contains("not a task"), "{told}");
    // Nobody has it, and it is neither lost nor on the board.
    goal.on_board(&ONLY)?;
    assert_eq!(
        goal.calls()?,
        [("stuck".into(), "Nobody has it now.".into())]
    );
    assert!(goal.next()?.is_none());

    // Opus gets it, is told how to answer, and the answer reaches the lead.
    goal.task(
        &lead,
        json!({"action":"update","task_id":card,"owner":"opus"}),
    )?;
    goal.on_board(&ONLY)?;
    goal.calls_owner(&[])?;
    goal.end(&lead, "continue")?;
    let opus = goal.turn_of("opus")?;
    let verdict = json!({"action":"respond","review_id":request,"revision":"draft 1","verdict":"approved","text":"It holds"});
    goal.tool(&opus, "room_review", verdict)?;
    goal.answer(&opus, "I sent my review")?;
    assert_eq!(goal.state_of(request)?, "approved");
    assert_eq!(goal.look(&card)["status"], "done");
    let lead = goal.turn_of("codex")?;
    assert!(text(&lead, "prompt").contains("It holds"));
    let read = messages::open(&goal.room.data.db, &card)?;
    assert_eq!(
        (&read["text"], &read["also"]),
        (&json!("It holds"), &json!("I sent my review"))
    );
    Ok(())
}

#[test]
fn a_message_given_back_ends_and_its_asker_goes_on() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
    let lead = goal.next()?.unwrap();
    goal.hand_out(&lead, json!([{"to":"gemini","title":"Third run"}]))?;
    let gemini = goal.next()?.unwrap();
    let (request, card) = goal.follow_up(&lead, "gemini", "Pick a journal")?;
    goal.end(&lead, "continue")?;
    goal.task(
        &gemini,
        json!({"action":"update","task_id":card,"owner":"codex"}),
    )?;
    assert_eq!(goal.look(&card)["status"], "done");
    assert_eq!(goal.state_of(request)?, "cancelled");
    goal.calls_owner(&[])?;
    goal.end(&gemini, "finish")?;
    let lead = goal.turn_of("codex")?;
    assert!(text(&lead, "prompt").contains("It came back without an answer."));
    Ok(())
}

#[test]
fn a_message_a_teammate_makes_work_of_is_on_the_board_at_once() -> Result<()> {
    // Renamed, rewritten, or handed out while its turn has not begun.
    for change in ["title", "details", "delegate"] {
        let mut goal = Goal::start(MAIN)?;
        let lead = goal.next()?.unwrap();
        let (request, card) = goal.follow_up(&lead, "gemini", "Pick a journal")?;
        goal.task(&lead, json!({"action":"release","task_id":card}))?;
        let mut work = json!({"action":"update","task_id":card,"owner":"opus"});
        if change == "delegate" {
            work["action"] = json!("delegate");
        } else {
            work[change] = json!("Compare the journals");
        }
        goal.task(&lead, work)?;
        let title = goal.look(&card)["title"].as_str().unwrap().to_owned();
        goal.on_board(&[(MAIN, "working"), (&title, "open")])?;
        // Whoever asked hears where it went and waits for no answer.
        assert_eq!(goal.state_of(request)?, "resolved", "{change}");
        let main = goal.id.clone();
        assert!(goal.says(&main, &format!("card {card}"))?);
        goal.calls_owner(&[])?;
        if change == "delegate" {
            let opus = goal.turn_of("opus")?;
            goal.end(&opus, "finish")?;
            goal.on_board(&[(MAIN, "working"), (&title, "review")])?;
            goal.calls_owner(&["review"])?;
        }
    }
    Ok(())
}

#[test]
fn a_message_the_owner_steers_is_work() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
    let lead = goal.next()?.unwrap();
    let (_, card) = goal.follow_up(&lead, "gemini", "Pick a journal")?;
    goal.on_board(&ONLY)?;
    let steer = json!({"task_id":card,"text":"Leave out the first one"});
    control(&mut goal.room, "steer_task", steer)?;
    let title = "followup · Pick a journal";
    goal.on_board(&[(MAIN, "working"), (title, "open")])?;
    let gemini = goal.turn_of("gemini")?;
    goal.answer(&gemini, "The second one")?;
    goal.on_board(&[(MAIN, "working"), (title, "review")])?;
    goal.calls_owner(&["review"])
}

#[test]
fn a_stopped_teammate_keeps_the_message_and_goes_on_when_resumed() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
    let lead = goal.next()?.unwrap();
    let (_, begun) = goal.follow_up(&lead, "gemini", "Pick a journal")?;
    let gemini = goal.turn_of("gemini")?;
    let (_, queued) = goal.follow_up(&lead, "gemini", "Check the sum")?;
    goal.owner("stop", "gemini")?;
    // One asked meanwhile is kept as well.
    let late = json!({"action":"create","assigned_to":"gemini","text":"Read the logs"});
    let told = goal.tool(&lead, "room_followup", late)?;
    assert!(text(&told, "note").contains("@gemini is stopped"));
    goal.on_board(&ONLY)?;
    let stopped = ("stuck".to_owned(), "@gemini is stopped.".to_owned());
    assert_eq!(goal.calls()?, vec![stopped; 3]);
    // Sending it again needs the teammate first.
    let again = json!({"task_id":begun,"text":"","run":true});
    let refusal = control(&mut goal.room, "answer", again).unwrap_err();
    assert!(refusal.to_string().contains("@gemini is stopped"));

    goal.owner("resume", "gemini")?;
    goal.calls_owner(&[])?;
    assert!(goal.answer(&gemini, "Too late").is_err());
    for _ in 0..3 {
        let turn = goal.turn_of("gemini")?;
        goal.answer(&turn, "Done")?;
    }
    for card in [begun, queued] {
        assert_eq!(goal.look(&card)["status"], "done");
    }
    goal.on_board(&ONLY)
}

#[test]
fn a_message_the_owner_paused_waits_for_the_owner() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
    let lead = goal.next()?.unwrap();
    let (_, card) = goal.follow_up(&lead, "gemini", "Pick a journal")?;
    goal.turn_of("gemini")?;
    control(&mut goal.room, "pause_task", json!({"task_id":card}))?;
    goal.on_board(&ONLY)?;
    assert_eq!(goal.calls()?, [("stuck".into(), "Paused by user".into())]);
    // It goes on with what the owner adds, and that makes no work of it.
    let again = json!({"task_id":card,"text":"Leave out the first one","run":true});
    control(&mut goal.room, "answer", again)?;
    goal.calls_owner(&[])?;
    let gemini = goal.turn_of("gemini")?;
    assert!(text(&gemini, "prompt").contains("Leave out the first one"));
    goal.answer(&gemini, "The second one")?;
    goal.on_board(&ONLY)?;
    goal.calls_owner(&[])
}

#[test]
fn messages_go_on_after_a_pause_and_a_restart() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
    let lead = goal.next()?.unwrap();
    let (_, card) = goal.follow_up(&lead, "gemini", "Pick a journal")?;
    goal.end(&lead, "continue")?;
    goal.turn_of("gemini")?;
    // While the team rests nobody has to do anything about it.
    send(&mut goal.room, json!({"action":"pause"}))?;
    goal.on_board(&[(MAIN, "open")])?;
    goal.calls_owner(&[])?;
    send(&mut goal.room, json!({"action":"resume"}))?;
    let gemini = goal.turn_of("gemini")?;
    assert!(text(&gemini, "prompt").contains("stopped before it finished"));

    // Quitting during a turn rests the team, unless it is to go on by itself.
    let mut goal = goal.restart(|_| Ok(()))?;
    goal.calls_owner(&[])?;
    send(&mut goal.room, json!({"action":"resume"}))?;
    goal.turn_of("gemini")?;
    let mut goal = goal.restart(|db| {
        db.execute("INSERT INTO local_queue VALUES(1,'',1)", [])?;
        Ok(())
    })?;
    goal.calls_owner(&[])?;
    let gemini = goal.turn_of("gemini")?;

    // It is not sent again for ever. Then the owner decides.
    send(&mut goal.room, json!({"action":"pause"}))?;
    send(&mut goal.room, json!({"action":"resume"}))?;
    goal.on_board(&[(MAIN, "open")])?;
    let calls = goal.calls()?;
    assert_eq!(calls.len(), 1);
    assert!(calls[0].1.contains("sent again 3 times"), "{calls:?}");
    assert!(goal.answer(&gemini, "Too late").is_err());
    let again = json!({"task_id":card,"text":"","run":true});
    control(&mut goal.room, "answer", again)?;
    goal.calls_owner(&[])?;
    Ok(())
}

#[test]
fn a_message_removed_by_the_owner_ends_and_the_asker_hears_it() -> Result<()> {
    for stuck in [false, true] {
        let mut goal = Goal::start(MAIN)?;
        let lead = goal.next()?.unwrap();
        let (request, card) = goal.follow_up(&lead, "gemini", "Pick a journal")?;
        if stuck {
            goal.task(&lead, json!({"action":"release","task_id":card}))?;
            goal.calls_owner(&["stuck"])?;
        }
        goal.end(&lead, "continue")?;
        control(&mut goal.room, "drop_job", json!({"task_id":card}))?;
        goal.on_board(&[(MAIN, "open")])?;
        goal.calls_owner(&[])?;
        assert_eq!(goal.state_of(request)?, "cancelled");
        let read = messages::open(&goal.room.data.db, &card)?;
        assert_eq!(read["kind"], "closed");
        // It is not started again, and the lead does not wait for it.
        let lead = goal.turn_of("codex")?;
        assert!(text(&lead, "prompt").contains("The user removed this message."));
        assert!(goal.next()?.is_none());
    }
    Ok(())
}

#[test]
fn a_message_ends_with_the_goal_it_belongs_to() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
    let lead = goal.next()?.unwrap();
    let (request, card) = goal.follow_up(&lead, "gemini", "Pick a journal")?;
    let main = goal.id.clone();
    control(&mut goal.room, "pause_task", json!({"task_id":main}))?;
    control(&mut goal.room, "drop_job", json!({"task_id":main}))?;
    assert_eq!(goal.state_of(request)?, "cancelled");
    assert_eq!(goal.look(&card)["status"], "done");
    // One about a card of a goal that is over can still start.
    let other = goal.card(json!({"title":"Next paper","owner":"codex"}))?;
    let start = json!({"action":"update","task_id":other,"start":true,"direct":true});
    send(&mut goal.room, start)?;
    let turn = goal.turn_of("codex")?;
    let about =
        json!({"action":"create","task_id":main,"assigned_to":"gemini","text":"What was left?"});
    goal.tool(&turn, "room_followup", about)?;
    goal.turn_of("gemini").map(drop)
}

#[test]
fn a_cancelled_message_closes_also_after_it_got_stuck() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
    let lead = goal.next()?.unwrap();
    let (request, card) = goal.follow_up(&lead, "gemini", "Pick a journal")?;
    let work = json!([{"to":"opus","title":"Set the margins","depends_on":[card]}]);
    let work = goal.hand_out(&lead, work)?;
    let behind = text(&work["assignments"][0], "task_id").to_owned();
    let gemini = goal.turn_of("gemini")?;
    goal.question(&gemini, "Which one?")?;
    goal.calls_owner(&["question"])?;
    let cancel = json!({"action":"cancel","followup_id":request});
    goal.tool(&lead, "room_followup", cancel)?;
    goal.on_board(&[(MAIN, "working"), ("Set the margins", "open")])?;
    goal.calls_owner(&[])?;
    // The card behind it goes on, and says what it goes on without.
    assert!(goal.says(&behind, "closed without an answer")?);
    goal.turn_of("opus").map(drop)
}

#[test]
fn an_answer_arrives_also_when_a_newer_revision_was_asked_for() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
    let lead = goal.next()?.unwrap();
    let (_, waits) = goal.review(&lead, "gemini", "draft 0")?;
    let (first, card) = goal.review(&lead, "gemini", "draft 1")?;
    // One that nobody has begun is not needed any more.
    assert_eq!(goal.look(&waits)["status"], "done");
    let gemini = goal.turn_of("gemini")?;
    goal.review(&lead, "gemini", "draft 2")?;
    goal.end(&lead, "continue")?;
    goal.answer(&gemini, "Draft 1 has a wrong sum")?;
    assert_eq!(goal.state_of(first)?, "superseded");
    assert_eq!(goal.look(&card)["status"], "done");
    let main = goal.id.clone();
    assert!(goal.says(&main, "Draft 1 has a wrong sum")?);
    let gemini = goal.turn_of("gemini")?;
    goal.answer(&gemini, "Draft 2 is right")?;
    let lead = goal.turn_of("codex")?;
    for words in ["Draft 1 has a wrong sum", "Draft 2 is right"] {
        assert!(text(&lead, "prompt").contains(words), "{words}");
    }
    Ok(())
}

#[test]
fn a_question_about_another_card_wakes_the_one_who_asked() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
    let other = goal.card(json!({"title":"Old paper"}))?;
    let lead = goal.next()?.unwrap();
    let about =
        json!({"action":"create","task_id":other,"assigned_to":"gemini","text":"What was left?"});
    goal.ask(&lead, "room_followup", about)?;
    let wait = json!({"action":"continue","wait_seconds":1800});
    goal.tool(&lead, "room_turn", wait)?;
    goal.reply(&lead)?;
    let gemini = goal.next()?.unwrap();
    assert!(goal.next()?.is_none());
    goal.answer(&gemini, "Only the index")?;
    assert!(goal.says(&other, "Only the index")?);
    let lead = goal.next()?.context("The answer ends the wait")?;
    assert_eq!(lead["provider"], "codex");
    assert!(text(&lead, "prompt").contains("Only the index"));
    Ok(())
}

#[test]
fn a_message_to_nobody_on_the_team_is_refused() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
    let lead = goal.next()?.unwrap();
    let lost = json!({"action":"create","assigned_to":"atlas","text":"Anybody there?"});
    let error = goal.tool(&lead, "room_followup", lost).unwrap_err();
    assert!(error.to_string().contains("@atlas is not on the team"));
    Ok(())
}

#[test]
fn a_teammate_who_leaves_ends_the_messages_to_them() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
    let lead = goal.next()?.unwrap();
    // It is about another card, so only the message knows who waits for it.
    let other = goal.card(json!({"title":"Old paper"}))?;
    let about =
        json!({"action":"create","task_id":other,"assigned_to":"gemini","text":"What was left?"});
    let (request, card) = goal.ask(&lead, "room_followup", about)?;
    let wait = json!({"action":"continue","wait_seconds":1800});
    goal.tool(&lead, "room_turn", wait)?;
    goal.reply(&lead)?;
    goal.owner(members::LEFT, "gemini")?;
    assert_eq!(goal.state_of(request)?, "cancelled");
    assert_eq!(goal.look(&card)["status"], "done");
    goal.on_board(&[(MAIN, "open"), ("Old paper", "open")])?;
    let lead = goal
        .next()?
        .context("The end of the message ends the wait")?;
    assert_eq!(lead["provider"], "codex");
    assert!(text(&lead, "prompt").contains("was removed from the team before answering"));
    Ok(())
}

#[test]
fn messages_are_not_among_the_tasks_a_teammate_reads() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
    let lead = goal.next()?.unwrap();
    let (request, card) = goal.follow_up(&lead, "gemini", "Pick a journal")?;
    let gemini = goal.turn_of("gemini")?;
    let read = |section: &str, of: &str| {
        goal.tool(
            &gemini,
            "room_read",
            json!({"section":section,"task_id":of}),
        )
    };
    for section in ["tasks", "journal/tasks"] {
        let tasks = read(section, "")?;
        let ids: Vec<_> = tasks["items"].as_array().unwrap().iter().collect();
        assert_eq!(
            (ids.len(), &ids[0]["id"]),
            (1, &json!(goal.id)),
            "{section}"
        );
    }
    // It is in the inbox, and its own card can be read by its id.
    let inbox = read("inbox", "")?;
    assert_eq!(inbox["items"][0]["id"], request);
    let own = goal.tool(&gemini, "room_task", json!({"action":"get"}))?;
    assert_eq!(own["items"][0]["id"], card);
    assert_eq!(own["items"][0]["message"]["by"], "codex");
    Ok(())
}

#[test]
fn closed_messages_come_in_pages_and_each_can_be_read() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
    let lead = goal.next()?.unwrap();
    let mut cards = vec![];
    for n in 0..45 {
        let (request, card) = goal.follow_up(&lead, "gemini", &format!("Question {n}"))?;
        cards.push(card);
        if n == 0 {
            // On its way it can be read as well.
            let sent = messages::open(&goal.room.data.db, &cards[0])?;
            assert_eq!((&sent["kind"], &sent["text"]), (&json!("sent"), &V::Null));
            assert_eq!(sent["card"]["details"], "Question 0");
        }
        let gemini = goal.turn_of("gemini")?;
        let done = json!({"action":"resolve","followup_id":request,"result":format!("Answer {n}")});
        goal.tool(&gemini, "room_followup", done)?;
        goal.answer(&gemini, &format!("Answer {n}"))?;
    }
    let db = &goal.room.data.db;
    let first = messages::closed(db, None)?;
    let entries = first["entries"].as_array().unwrap();
    assert_eq!((entries.len(), &first["total"]), (40, &json!(45)));
    assert_eq!(entries[0]["id"], cards[44]);
    // The words come when one is opened, so the list stays small.
    assert!(!first.to_string().contains("Answer 44"));
    let older = messages::closed(db, first["next"].as_i64())?;
    let ids = older["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| text(e, "id"));
    let last: Vec<_> = cards[..5].iter().rev().map(String::as_str).collect();
    assert_eq!(ids.collect::<Vec<_>>(), last);
    assert!(older["next"].is_null());
    let read = messages::open(db, &cards[0])?;
    assert_eq!(
        (&read["kind"], &read["text"]),
        (&json!("answered"), &json!("Answer 0"))
    );
    assert!(read["also"].is_null());
    assert_eq!(messages::open(db, &goal.id)?["none"], true);
    Ok(())
}

#[test]
fn a_card_that_only_looks_like_a_request_stays_on_the_board() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
    let lead = goal.next()?.unwrap();
    let (request, card) = goal.follow_up(&lead, "gemini", "Pick a journal")?;
    let brief = goal.look(&card)["details"].clone();
    let like = json!({"title":"followup · Pick a journal","details":"Pick one for us"});
    goal.card(like)?;
    let near = format!("{} and submit it", brief.as_str().unwrap());
    goal.card(json!({"title":format!("review · #{request}"),"details":near}))?;
    waiting::prepare(&goal.room.data.db)?;
    let shown = [
        (MAIN, "working"),
        ("followup · Pick a journal", "open"),
        (&*format!("review · #{request}"), "open"),
    ];
    goal.on_board(&shown)
}

#[test]
fn a_card_that_waits_for_an_answer_starts_with_it() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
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
        (MAIN, "working"),
        ("First", "done"),
        ("Set the margins", "open"),
    ])?;
    let gemini = goal.turn_of("gemini")?;
    assert!(goal.next()?.is_none());
    goal.answer(&gemini, "The second one")?;
    goal.turn_of("opus").map(drop)
}

#[test]
fn a_project_of_an_earlier_version_tells_the_same_before_and_after_it_opens() -> Result<()> {
    let mut goal = Goal::start(MAIN)?;
    let lead = goal.next()?.unwrap();
    let mut cards = vec![];
    for words in [
        "Answered",
        "Altered since",
        "Handed out later",
        "Lost its turn",
        "Settled elsewhere",
        "Asks the owner",
        "Closed by hand",
        "Renamed",
    ] {
        cards.push(goal.follow_up(&lead, "gemini", words)?);
    }
    for (n, (_, card)) in cards.iter().enumerate() {
        if n < 3 {
            let turn = goal.turn_of("gemini")?;
            goal.answer(&turn, "Here it is")?;
        }
        if n == 5 {
            // Only the turn that asks can run.
            let db = &goal.room.data.db;
            db.execute("UPDATE jobs SET actor='gemini',due=iif(task=?1,0,unixepoch()+900) WHERE state='queued'", [card])?;
            let turn = goal.next()?.context("No turn")?;
            goal.question(&turn, "Which one?")?;
        }
    }
    goal.end(&lead, "finish")?;
    let main = goal.id.clone();
    let ids: Vec<String> = cards.into_iter().map(|c| c.1).collect();
    control(&mut goal.room, "project_close", json!({}))?;
    let mut goal = goal.restart(|db| {
        db.execute_batch(AS_BEFORE)?;
        // As version 1.2.0 left them.
        db.execute_batch("UPDATE work SET status='review' WHERE status='done'")?;
        let set = |sql: &str, card: usize| db.execute(sql, [&ids[card]]);
        set("UPDATE history SET body='Another one' WHERE task=?1 AND kind='submit'", 1)?;
        let handed_out = format!("{} • project • turn 1", handout::ASSIGNED);
        activity(db, &ids[2], "gemini", "wake", &handed_out)?;
        for lost in [3, 4, 6, 7] {
            set("DELETE FROM jobs WHERE task=?1", lost)?;
        }
        // Another teammate got it after it was released.
        set("UPDATE work SET owner='opus' WHERE id=?1", 3)?;
        set("UPDATE records SET state='resolved',result='{\"action\":\"resolve\",\"text\":\"Settled\"}' WHERE id=(SELECT CAST(substr(details,instr(details,' #')+2) AS INTEGER) FROM work WHERE id=?1)", 4)?;
        set("UPDATE work SET status='done' WHERE id=?1", 6)?;
        set("UPDATE work SET title='Third run' WHERE id=?1", 7)?;
        Ok(())
    })?;
    // Nothing is opened yet, and the tile says what the project will say.
    let tile = |room: &Room| -> Result<V> { Ok(room.overview()?["projects"][0].clone()) };
    let before = tile(&goal.room)?;
    let file = goal.room.root.join("project-home.zcwork");
    let known = |list: &str| -> Result<bool> {
        let db = Connection::open(&file)?;
        overview::known(&db, list)
    };
    assert!(!known("messages")?, "Looking changes nothing in the file");
    control(&mut goal.room, "project_switch", json!({"id":"home"}))?;
    let after = tile(&goal.room)?;
    for fact in ["done", "total"] {
        assert_eq!(before[fact], after[fact], "{fact}");
    }
    let waits = |tile: &V| -> BTreeSet<(String, String)> {
        let list = tile["waiting"].as_array().into_iter().flatten();
        list.map(|w| (text(w, "id").into(), text(w, "kind").into()))
            .collect()
    };
    assert_eq!(waits(&before).len(), 3);
    assert_eq!(waits(&before), waits(&after));

    // Only the finished work and what became work is on the board.
    goal.on_board(&[
        (MAIN, "review"),
        ("Third run", "open"),
        ("followup · Handed out later", "review"),
    ])?;
    let calls = goal.calls()?;
    let calls: Vec<_> = calls.iter().map(|c| c.0.as_str()).collect();
    assert_eq!(calls, ["question", "review", "review"]);
    for n in [0, 1, 4, 6] {
        assert_eq!(goal.look(&ids[n])["status"], "done", "{n}");
    }
    // The one that lost its turn has another one, with whoever has it now.
    let lost = goal.look(&ids[3]);
    assert_eq!(
        (&lost["owner"], &lost["state"]),
        (&json!("opus"), &json!("queued"))
    );
    let read = messages::open(&goal.room.data.db, &ids[4])?;
    assert_eq!(
        (&read["kind"], &read["text"]),
        (&json!("answered"), &json!("Settled"))
    );
    assert_eq!(goal.look(&main)["status"], "review");
    Ok(())
}
