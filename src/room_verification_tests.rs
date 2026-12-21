use super::*;
use crate::{bridge::network, transport::Run};

fn temp_room_dir() -> std::io::Result<tempfile::TempDir> {
    match std::env::var_os("ZC_TEST_TEMP").filter(|s| !s.is_empty()) {
        Some(root) => tempfile::tempdir_in(root),
        None => tempfile::tempdir(),
    }
}

fn open_room() -> (tempfile::TempDir, Room) {
    let dir = temp_room_dir().unwrap();
    let room = Room::open(dir.path().join("Studio"), true).unwrap();
    (dir, room)
}

fn send_cmd(room: &mut Room, mut cmd: V) -> Result<String> {
    cmd["rev"] = json!(room.data.revision()?);
    cmd["room"] = json!(room.id);
    cmd["stream"] = json!(room.stream);
    room.command(&cmd)
}

fn send_ctrl(room: &mut Room, op: &str, body: V) -> Result<String> {
    send_cmd(room, json!({"action":"control","op":op,"body":body}))
}

fn start_goal(room: &mut Room, folder: &str, brief: &str, rounds: u64) -> Result<String> {
    send_ctrl(room, "repository", json!({"path":folder}))?;
    send_ctrl(
        room,
        "goal",
        json!({"action":"start","folder":folder,"owner":"codex","text":brief,"max_rounds":rounds}),
    )?;
    send_cmd(room, json!({"action":"resume"}))?;
    Ok(text(&config(&room.data.db)?["goal"], "id").to_owned())
}

fn raw_reply(frame: &V, response: &str) -> V {
    json!({
        "key": frame["key"],
        "provider": frame["provider"],
        "model": frame["model"],
        "input_hash": providers::digest(text(frame, "prompt")),
        "ms": 25,
        "stream_hash": "a".repeat(64),
        "session_hash": "b".repeat(64),
        "response": response,
        "report": {"decision": "note", "text": response}
    })
}

const EXAMPLE_0106: &[&str] = &[
    "For instance:",
    "e.g.",
    "Like so",
    "An example would be",
    "For example:",
    "The other agent might reply like this:",
    "Something like this:",
    "Here is how it would look:",
    "A reply could be:",
    "Use this shape:",
    "Expected output:",
    "Do not send this:",
    "Such as:",
    "eg:",
    "Example reply ->",
];

const EXAMPLE_28_NEW: &[&str] = &[
    "Examples:",
    "Bad example:",
    "Counter-example:",
    "Wrong:",
    "Incorrect:",
    "The reply would be:",
    "A finish reply looks like:",
    "Something like:",
    "Like:",
    "i.e.",
    "Format:",
    "Reply format:",
    "Schema:",
    "Hypothetically:",
    "If I were done, I would send:",
    "Don't do this:",
    "Do NOT do this:",
    "Avoid:",
    "Avoid sending this:",
    "Instead of:",
    "Never send this:",
    "For illustration:",
    "Here is the expected JSON:",
    "Template for the other agent:",
    "A sample finish:",
    "Here's what a finish would look like:",
    "Mock reply:",
    "Placeholder:",
];

const REAL_5_FINISH: &[&str] = &[
    "Fixed the example parser:",
    "Final decision below:",
    "Decision, using the template:",
    "Updated the sample data. Decision:",
    "Done. All quoted strings are escaped now:",
];

const REAL_10_HANDOFF: &[&str] = &[
    "The final handoff looks like this:",
    "Do not execute the migration until reviewed:",
    "Don't use this build in production yet; handing off:",
    "Never send the report before review. Handing off:",
    "For example rows 1-300, all verified:",
    "Example reply parser fixed and verified:",
    "The remaining cause could be:",
    "Handing off, as you say:",
    "Verified the fresh sample:",
    "Handing off for review:",
];

#[test]
fn command_shaped_quotes_from_all_28_examples_and_10_handoffs_never_change_room_state() -> Result<()> {
    let (dir, mut room) = open_room();
    let folder = dir.path().to_str().unwrap();
    let goal_id = start_goal(&mut room, folder, "Verify prose never triggers operations", 0)?;

    let finish_json = r#"{"decision":"finish","text":"EXAMPLE only"}"#;
    let real_finish_json = r#"{"decision":"finish","text":"Fixed the parser; 12 tests pass"}"#;
    let handoff_json = r#"{"decision":"handoff","to":"opus","text":"Review the migration"}"#;

    let mut payloads = Vec::new();
    for intro in EXAMPLE_0106.iter().chain(EXAMPLE_28_NEW.iter()) {
        payloads.push(format!("Work notes so far.\n\n{intro}\n{finish_json}"));
        payloads.push(format!("Work notes so far.\n\n{intro}\n```json\n{finish_json}\n```"));
    }
    for intro in REAL_5_FINISH {
        payloads.push(format!("{intro}\n{real_finish_json}"));
    }
    for intro in REAL_10_HANDOFF {
        payloads.push(format!("{intro}\n{handoff_json}"));
        payloads.push(format!("{intro}\n```json\n{handoff_json}\n```"));
    }
    assert_eq!(payloads.len(), 111);

    let db = &mut room.data.db;
    for (seq, payload) in payloads.iter().enumerate() {
        db.execute("UPDATE jobs SET due=0", [])?;
        let frame = scheduler::claim_for(db, seq as u64, Some(folder))?
            .with_context(|| format!("Expected queued project turn at seq {seq}"))?;
        assert_eq!(frame["provider"], "codex", "Unstaged prose changed owner at seq {seq}");
        let token = text(&frame, "key");
        let mut fake = raw_reply(&frame, payload);
        // Even if a legacy/spoofed worker populates report.decision="finish", scheduler must ignore it.
        fake["report"]["decision"] = json!("finish");
        scheduler::finish(db, token, &fake)?;

        let cfg = config(db)?;
        assert_eq!(cfg["goal"]["status"], "active", "Prose closed goal at seq {seq}: {payload}");
        assert_eq!(cfg["goal"]["owner"], "codex", "Prose transferred owner at seq {seq}: {payload}");

        let (saved_decision, saved_text): (String, String) = db.query_row(
            "SELECT json_extract(data,'$.reply.report.decision'), json_extract(data,'$.reply.report.text') FROM receipts WHERE token=?1",
            [token],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        assert_eq!(saved_decision, "note");
        assert_eq!(saved_text, *payload);
        let child_count: i64 = db.query_row(
            "SELECT count(*) FROM subtasks WHERE parent=?1",
            [&goal_id],
            |r| r.get(0),
        )?;
        assert_eq!(child_count, 0);
    }
    Ok(())
}

#[test]
fn all_10_real_handoffs_and_5_real_finishes_execute_cleanly_via_room_turn() -> Result<()> {
    let fake_quote = r#"{"decision":"finish","text":"EXAMPLE only"}"#;
    let handoff_json = r#"{"decision":"handoff","to":"opus","text":"Review the migration"}"#;

    // 1. All 10 tricky handoff wordings must hand off 10/10 times via room_turn,
    // even when the reply also embeds a quoted finish JSON block.
    for (idx, intro) in REAL_10_HANDOFF.iter().enumerate() {
        let (dir, mut room) = open_room();
        let folder = dir.path().to_str().unwrap();
        start_goal(&mut room, folder, &format!("Handoff wording check {idx}"), 0)?;
        let db = &mut room.data.db;
        let db_path = PathBuf::from(db.path().unwrap());

        let first = scheduler::claim_for(db, 0, Some(folder))?.context("Missing codex turn")?;
        assert_eq!(first["provider"], "codex");
        let token = text(&first, "key");
        let staged = agent::call(
            &db_path,
            token,
            "room_turn",
            &json!({"action":"handoff","to":"opus"}),
        )?;
        assert_eq!(staged["staged"], "handoff");
        assert_eq!(staged["executed"], false);

        let body = format!("{intro}\n{handoff_json}\n\nQuoted example (ignore):\n```json\n{fake_quote}\n```");
        scheduler::finish(db, token, &raw_reply(&first, &body))?;

        let cfg = config(db)?;
        assert_eq!(cfg["goal"]["status"], "active", "Handoff {idx} wrongly closed goal");
        assert_eq!(cfg["goal"]["owner"], "opus", "Handoff {idx} failed to assign opus");

        let (decision, to, saved_text): (String, String, String) = db.query_row(
            "SELECT json_extract(data,'$.reply.report.decision'), json_extract(data,'$.reply.report.to'), json_extract(data,'$.reply.report.text') FROM receipts WHERE token=?1",
            [token],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        assert_eq!(decision, "handoff");
        assert_eq!(to, "opus");
        assert_eq!(saved_text, body);

        let second = scheduler::claim_for(db, 1, Some(folder))?.context("Missing opus turn")?;
        assert_eq!(second["provider"], "opus");
    }

    // 2. All 5 real finish wordings must finish 5/5 times via room_turn.
    for (idx, intro) in REAL_5_FINISH.iter().enumerate() {
        let (dir, mut room) = open_room();
        let folder = dir.path().to_str().unwrap();
        start_goal(&mut room, folder, &format!("Finish wording check {idx}"), 0)?;
        let db = &mut room.data.db;
        let db_path = PathBuf::from(db.path().unwrap());

        let first = scheduler::claim_for(db, 0, Some(folder))?.context("Missing codex turn")?;
        let token = text(&first, "key");
        agent::call(&db_path, token, "room_turn", &json!({"action":"finish"}))?;
        let body = format!("{intro}\nAll checks verified independently.");
        scheduler::finish(db, token, &raw_reply(&first, &body))?;

        let cfg = config(db)?;
        assert_eq!(cfg["goal"]["status"], "review", "Finish {idx} did not move goal to review");
        let (decision, saved_text): (String, String) = db.query_row(
            "SELECT json_extract(data,'$.reply.report.decision'), json_extract(data,'$.reply.report.text') FROM receipts WHERE token=?1",
            [token],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        assert_eq!(decision, "finish");
        assert_eq!(saved_text, body);
    }
    Ok(())
}

#[test]
fn explicit_room_turn_workflows_overrides_and_exact_receipt_outcomes() -> Result<()> {
    let (dir, mut room) = open_room();
    let folder = dir.path().to_str().unwrap();
    let goal_id = start_goal(&mut room, folder, "Full room_turn lifecycle verification", 0)?;
    let db = &mut room.data.db;
    let db_path = PathBuf::from(db.path().unwrap());

    // Turn 1: stage finish, override with continue + wait_seconds, reject invalid vote without clobbering continue.
    let t1 = scheduler::claim_for(db, 0, Some(folder))?.context("Missing t1")?;
    let k1 = text(&t1, "key");
    agent::call(&db_path, k1, "room_turn", &json!({"action":"finish"}))?;
    agent::call(&db_path, k1, "room_turn", &json!({"action":"continue","wait_seconds":120}))?;
    assert!(agent::call(&db_path, k1, "room_turn", &json!({"action":"vote","vote":"YES"})).is_err());
    scheduler::finish(db, k1, &raw_reply(&t1, "Checkpoint 1 complete, waiting 120s"))?;
    assert_eq!(config(db)?["goal"]["status"], "active");
    let due: i64 = db.query_row("SELECT due - unixepoch() FROM jobs WHERE task=?1", [&goal_id], |r| r.get(0))?;
    assert!(due >= 100, "Expected wait_seconds delay on continue, got {due}s");
    db.execute("UPDATE jobs SET due=0 WHERE task=?1", [&goal_id])?;

    // Turn 2: parallel delegate with tasks spawns subtasks; subtask cannot call room_goal complete.
    let t2 = scheduler::claim_for(db, 1, Some(folder))?.context("Missing t2")?;
    let k2 = text(&t2, "key");
    agent::call(
        &db_path,
        k2,
        "room_turn",
        &json!({
            "action": "delegate",
            "tasks": [
                {"to":"opus","title":"Audit module A","details":"Verify invariants in module A"},
                {"to":"gemini","title":"Audit module B","details":"Verify invariants in module B"}
            ]
        }),
    )?;
    scheduler::finish(db, k2, &raw_reply(&t2, "Delegated A and B in parallel"))?;
    let children: Vec<String> = {
        let mut s = db.prepare("SELECT child FROM subtasks WHERE parent=?1 ORDER BY child")?;
        s.query_map([&goal_id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?
    };
    assert_eq!(children.len(), 2);

    // Complete both child tasks; verify room_goal complete is refused on a subtask.
    for seq in 2u64..4 {
        let child_turn = scheduler::claim_for(db, seq, Some(folder))?.context("Missing child turn")?;
        let ck = text(&child_turn, "key");
        assert!(agent::call(
            &db_path,
            ck,
            "room_goal",
            &json!({"action":"complete","goal_id":goal_id,"evidence":"premature"})
        ).is_err());
        agent::call(&db_path, ck, "room_turn", &json!({"action":"finish"}))?;
        scheduler::finish(db, ck, &raw_reply(&child_turn, &format!("Child {seq} done")))?;
    }

    // Parent wakes again -> test room_goal block stages block cleanly.
    db.execute("UPDATE jobs SET due=0", [])?;
    let t5 = scheduler::claim_for(db, 4, Some(folder))?.context("Missing parent wake")?;
    assert_eq!(t5["provider"], "codex");
    let k5 = text(&t5, "key");
    let staged_block = agent::call(
        &db_path,
        k5,
        "room_goal",
        &json!({"action":"block","goal_id":goal_id,"evidence":"Waiting for hardware fixture"}),
    )?;
    assert_eq!(staged_block["staged"], "block");
    scheduler::finish(db, k5, &raw_reply(&t5, "Blocking until hardware arrives"))?;
    assert_eq!(config(db)?["goal"]["status"], "blocked");
    let block_decision: String = db.query_row(
        "SELECT json_extract(data,'$.reply.report.decision') FROM receipts WHERE token=?1",
        [k5],
        |r| r.get(0),
    )?;
    assert_eq!(block_decision, "block");

    // Structured task workflow: delegate -> deliver -> revise -> correct -> approve.
    let (_d2, mut room2) = open_room();
    let tid = send_cmd(
        &mut room2,
        json!({"action":"create","owner":"codex","title":"Implement verification check","next_action":"Require peer review","labels":["review"]}),
    )?;
    send_cmd(&mut room2, json!({"action":"update","task_id":tid,"next_action_state":"ready"}))?;
    send_cmd(&mut room2, json!({"action":"resume"}))?;
    let db2 = &mut room2.data.db;
    let db2_path = PathBuf::from(db2.path().unwrap());

    let f_del = scheduler::claim(db2, 0)?.context("Missing delegate turn")?;
    assert_eq!(f_del["provider"], "codex");
    agent::call(&db2_path, text(&f_del, "key"), "room_turn", &json!({"action":"delegate","to":"gemini"}))?;
    scheduler::finish(db2, text(&f_del, "key"), &raw_reply(&f_del, "Delegating to gemini"))?;

    let f_work = scheduler::claim(db2, 1)?.context("Missing deliver turn")?;
    assert_eq!(f_work["provider"], "gemini");
    agent::call(&db2_path, text(&f_work, "key"), "room_turn", &json!({"action":"deliver","accept":true,"to":"opus"}))?;
    scheduler::finish(db2, text(&f_work, "key"), &raw_reply(&f_work, "First candidate deliverable"))?;

    let f_rev1 = scheduler::claim(db2, 2)?.context("Missing first review turn")?;
    assert_eq!(f_rev1["provider"], "opus");
    agent::call(&db2_path, text(&f_rev1, "key"), "room_turn", &json!({"action":"revise"}))?;
    scheduler::finish(db2, text(&f_rev1, "key"), &raw_reply(&f_rev1, "Missing edge case X"))?;

    let f_corr = scheduler::claim(db2, 3)?.context("Missing correct turn")?;
    assert_eq!(f_corr["provider"], "gemini");
    // Sending correction to a different reviewer must be rejected by scheduler::finish.
    agent::call(&db2_path, text(&f_corr, "key"), "room_turn", &json!({"action":"deliver","accept":true,"to":"codex"}))?;
    assert!(scheduler::finish(db2, text(&f_corr, "key"), &raw_reply(&f_corr, "Wrong reviewer attempt")).is_err());
    // Override with the original reviewer opus and succeed.
    agent::call(&db2_path, text(&f_corr, "key"), "room_turn", &json!({"action":"deliver","accept":true,"to":"opus"}))?;
    scheduler::finish(db2, text(&f_corr, "key"), &raw_reply(&f_corr, "Corrected edge case X"))?;

    let f_rev2 = scheduler::claim(db2, 4)?.context("Missing second review turn")?;
    assert_eq!(f_rev2["provider"], "opus");
    agent::call(&db2_path, text(&f_rev2, "key"), "room_turn", &json!({"action":"approve"}))?;
    scheduler::finish(db2, text(&f_rev2, "key"), &raw_reply(&f_rev2, "Verified edge case X passes"))?;

    let (final_status, reviewer): (String, Option<String>) = db2.query_row(
        "SELECT status, reviewer FROM work WHERE id=?1",
        [&tid],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    assert_eq!(final_status, "review");
    assert_eq!(reviewer.as_deref(), Some("user"));
    let phases: Vec<(String, String, String)> = {
        let mut s = db2.prepare("SELECT phase, actor, json_extract(data,'$.reply.report.decision') FROM receipts WHERE task=?1 ORDER BY id")?;
        s.query_map([&tid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    assert_eq!(
        phases,
        vec![
            ("delegate".into(), "codex".into(), "delegate".into()),
            ("deliver".into(), "gemini".into(), "deliver".into()),
            ("review".into(), "opus".into(), "revise".into()),
            ("correct".into(), "gemini".into(), "deliver".into()),
            ("review".into(), "opus".into(), "approve".into()),
        ]
    );
    Ok(())
}

#[test]
fn genuine_peer_review_rejects_self_review_by_same_provider_engine() -> Result<()> {
    let (_dir, mut room) = open_room();
    // Add a second agent sharing the same provider engine ("gemini") as the worker.
    send_ctrl(
        &mut room,
        "add_member",
        json!({"name":"gemini_alt","engine":"gemini","effort":"xhigh","text":"Verifier"}),
    )?;
    let tid = send_cmd(
        &mut room,
        json!({"action":"create","owner":"codex","title":"Test self-review guard","next_action":"Peer review required","labels":["review"]}),
    )?;
    send_cmd(&mut room, json!({"action":"update","task_id":tid,"next_action_state":"ready"}))?;
    send_cmd(&mut room, json!({"action":"resume"}))?;
    let db = &mut room.data.db;
    let db_path = PathBuf::from(db.path().unwrap());

    let f_del = scheduler::claim(db, 0)?.context("Missing delegate")?;
    agent::call(&db_path, text(&f_del, "key"), "room_turn", &json!({"action":"delegate","to":"gemini"}))?;
    scheduler::finish(db, text(&f_del, "key"), &raw_reply(&f_del, "Assigned to gemini"))?;

    // First verify deliver itself refuses routing to a same-engine reviewer (gemini_alt).
    let f_work = scheduler::claim(db, 1)?.context("Missing deliver")?;
    agent::call(&db_path, text(&f_work, "key"), "room_turn", &json!({"action":"deliver","accept":true,"to":"gemini_alt"}))?;
    assert!(scheduler::finish(db, text(&f_work, "key"), &raw_reply(&f_work, "Same-engine reviewer attempt")).is_err());

    // Deliver normally to opus, then simulate a corrupted/rerouted review turn whose engine matches
    // the worker's delivered engine so scheduler::finish's Self review guard must fire directly.
    agent::call(&db_path, text(&f_work, "key"), "room_turn", &json!({"action":"deliver","accept":true,"to":"opus"}))?;
    scheduler::finish(db, text(&f_work, "key"), &raw_reply(&f_work, "Delivered candidate"))?;

    // Layer 2 (claim-time): a queued review rewritten to same-engine gemini_alt is held, never claimed.
    let gemini_model = providers::model("gemini")?;
    let alt_route = json!({"engine":"gemini","model":gemini_model,"effort":"xhigh","port":null,"env_account":false}).to_string();
    db.execute(
        "UPDATE jobs SET actor='gemini_alt', info=json_set(info,'$.reviewer','gemini_alt','$.routes.gemini_alt',json(?2)) WHERE task=?1",
        params![&tid, alt_route],
    )?;
    assert!(scheduler::claim(db, 2)?.is_none(), "Same-engine review must not be claimed");
    let hold_state: String = db.query_row("SELECT state FROM jobs WHERE task=?1", [&tid], |r| r.get(0))?;
    assert_eq!(hold_state, "blocked");

    // Layer 3 (finish-time Self review guard / PF-08): restore opus as reviewer, claim the review turn,
    // then make the prior deliver receipt's provider match the running reviewer's engine ("opus").
    // scheduler::finish must reject room_turn approve with "Self review".
    db.execute(
        "UPDATE jobs SET state='queued', actor='opus', due=0, info=json_set(info,'$.reviewer','opus') WHERE task=?1",
        [&tid],
    )?;
    db.execute("UPDATE work SET status='open' WHERE id=?1", [&tid])?;
    let f_rev = scheduler::claim(db, 3)?.context("Missing opus review turn")?;
    assert_eq!(f_rev["provider"], "opus");
    db.execute(
        "UPDATE receipts SET data=json_set(data,'$.reply.provider','opus') WHERE task=?1 AND phase='deliver'",
        [&tid],
    )?;
    agent::call(&db_path, text(&f_rev, "key"), "room_turn", &json!({"action":"approve"}))?;
    let err = scheduler::finish(db, text(&f_rev, "key"), &raw_reply(&f_rev, "Self-approving"))
        .expect_err("Same-provider engine approval must be rejected as Self review");
    assert!(
        err.to_string().contains("Self review"),
        "Expected 'Self review' error, got: {err:#}"
    );
    let (status, approved): (String, Option<String>) = db.query_row(
        "SELECT status, approved FROM work WHERE id=?1",
        [&tid],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    assert_ne!(status, "review");
    assert_ne!(status, "done");
    assert!(approved.is_none());
    Ok(())
}

#[test]
fn sealed_votes_require_explicit_ballot_and_never_leak_before_reveal() -> Result<()> {
    let (_dir, mut room) = open_room();
    send_cmd(
        &mut room,
        json!({"action":"message","channel":"general","update":"Should we adopt protocol V2?","panel":true,"route":"all","confirmed_team":["codex","gemini","opus"]}),
    )?;
    send_cmd(&mut room, json!({"action":"resume"}))?;

    let panel_id = text(&decisions::state(&room.data.db, "general")?, "id").to_owned();
    let db_path = PathBuf::from(room.data.db.path().unwrap());

    let mut seq = 0u64;
    for (stage, count) in [(0usize, 3usize), (1, 3), (2, 1), (3, 3)] {
        let mut active_frames = Vec::new();
        for _ in 0..count {
            let f = scheduler::claim(&mut room.data.db, seq)?.context("Missing panel turn")?;
            seq += 1;
            active_frames.push(f);
        }

        // Rounds 0..=2 must reject room_turn vote calls.
        if stage < 3 {
            for f in &active_frames {
                assert!(
                    agent::call(&db_path, text(f, "key"), "room_turn", &json!({"action":"vote","vote":"YES"})).is_err(),
                    "Stage {stage} must not accept room_turn vote"
                );
            }
            for (i, f) in active_frames.iter().enumerate() {
                scheduler::finish(
                    &mut room.data.db,
                    text(f, "key"),
                    &raw_reply(f, &format!("PRIVATE_R{stage}_{i} independent analysis")),
                )?;
            }
        } else {
            // Round 3:
            // - Member 0 casts YES via room_turn, then revises to NO via room_turn (last call wins).
            // - Member 1 casts ABSTAIN via room_decision submit payload.vote.
            // - Member 2 writes prose "YES I completely agree" WITHOUT calling room_turn -> UNCLASSIFIED.
            let k0 = text(&active_frames[0], "key");
            let k1 = text(&active_frames[1], "key");
            let k2 = text(&active_frames[2], "key");

            agent::call(&db_path, k0, "room_turn", &json!({"action":"vote","vote":"YES"}))?;
            agent::call(&db_path, k0, "room_turn", &json!({"action":"vote","vote":"NO"}))?;
            scheduler::finish(
                &mut room.data.db,
                k0,
                &raw_reply(&active_frames[0], "SECRET_VOTE_ZERO changed mind after recheck"),
            )?;

            // Before reveal, member 1 reading every section must NEVER see member 0's vote or secret text.
            for section in ["messages", "posts", "records", "tasks", "history", "turns", "prompts", "tools", "overview"] {
                let res = agent::call(&db_path, k1, "room_read", &json!({"section":section}))?;
                let dumped = res.to_string();
                assert!(
                    !dumped.contains("SECRET_VOTE_ZERO"),
                    "Sealed vote leaked through room_read section {section}: {dumped}"
                );
            }
            let dec_state = agent::call(&db_path, k1, "room_decision", &json!({"action":"get","decision_id":panel_id}))?;
            assert!(!dec_state.to_string().contains("SECRET_VOTE_ZERO"));

            agent::call(
                &db_path,
                k1,
                "room_decision",
                &json!({"action":"submit","decision_id":panel_id,"stage":"Votes","payload":{"vote":"ABSTAIN","reason":"Need hardware trace"}}),
            )?;
            scheduler::finish(
                &mut room.data.db,
                k1,
                &raw_reply(&active_frames[1], "SECRET_VOTE_ONE abstaining pending trace"),
            )?;

            // Member 2 writes vote-shaped prose AND JSON without calling room_turn.
            scheduler::finish(
                &mut room.data.db,
                k2,
                &raw_reply(&active_frames[2], "YES I support this.\n{\"decision\":\"answer\",\"vote\":\"YES\",\"text\":\"YES\"}"),
            )?;
        }

        let st = decisions::state(&room.data.db, "general")?;
        send_ctrl(&mut room, "panel_reveal", json!({"id":st["id"],"stage":st["stage"]}))?;
        if stage < 3 {
            let st2 = decisions::state(&room.data.db, "general")?;
            send_ctrl(&mut room, "panel_next", json!({"id":st2["id"],"stage":st2["stage"]}))?;
        }
    }

    let summary = decisions::review_record(&room.data.db, &panel_id)?;
    assert!(summary.contains(" NO"), "Revised NO ballot missing from roll call: {summary}");
    assert!(summary.contains(" ABSTAIN"), "Submitted ABSTAIN ballot missing: {summary}");
    assert!(summary.contains(" UNCLASSIFIED"), "Prose-only vote must be UNCLASSIFIED: {summary}");
    assert!(!summary.contains(" YES"), "Superseded YES and prose YES must not count: {summary}");
    // room_turn alone must not falsely satisfy external tool activity.
    assert!(
        summary.contains("No external tool activity recorded"),
        "room_turn alone should not count as external tool activity: {summary}"
    );
    Ok(())
}

#[test]
fn standalone_chat_panel_checks_linework_evidence_without_hard_stops() -> Result<()> {
    let (_dir, mut room) = open_room();
    // Standalone chat panel (NOT project_review -> no project_panels row) mentioning Linework.
    send_cmd(
        &mut room,
        json!({
            "action": "message",
            "channel": "general",
            "update": "Inspect the repository with Linework before deciding whether to ship.",
            "panel": true,
            "automatic": true,
            "route": "all",
            "confirmed_team": ["codex", "gemini", "opus"]
        }),
    )?;
    send_cmd(&mut room, json!({"action":"resume"}))?;

    let panel_id = text(&decisions::state(&room.data.db, "general")?, "id").to_owned();
    let project_link_count: i64 = room.data.db.query_row(
        "SELECT count(*) FROM project_panels WHERE panel=?1",
        [&panel_id],
        |r| r.get(0),
    )?;
    assert_eq!(project_link_count, 0, "Must exercise standalone chat panel path");

    let db_path = PathBuf::from(room.data.db.path().unwrap());
    let mut seq = 0u64;
    for (stage, count) in [(0usize, 3usize), (1, 3), (2, 1), (3, 3)] {
        for _ in 0..count {
            let f = scheduler::claim(&mut room.data.db, seq)?.context("Missing standalone panel turn")?;
            seq += 1;
            let key = text(&f, "key");
            let actor = text(&f, "provider");
            if stage == 0 {
                match actor {
                    "codex" => {
                        room.data.db.execute(
                            "INSERT INTO tool_events(token,label,event) VALUES(?1,'mcp__linework__outline',?2)",
                            params![key, json!({"paths":["src/lib.rs"]}).to_string()],
                        )?;
                    }
                    "gemini" => {
                        room.data.db.execute(
                            "INSERT INTO tool_events(token,label,event) VALUES(?1,'Bash',?2)",
                            params![key, json!({"command":"lw lines -n src/lib.rs 1-10","exit_code":0,"status":"completed"}).to_string()],
                        )?;
                    }
                    "opus" => {
                        // External tool activity without Linework -> must flag @opus only.
                        room.data.db.execute(
                            "INSERT INTO tool_events(token,label,event) VALUES(?1,'Bash',?2)",
                            params![key, json!({"command":"git status","exit_code":0,"status":"completed"}).to_string()],
                        )?;
                    }
                    _ => {}
                }
            }
            if stage == 3 {
                agent::call(&db_path, key, "room_turn", &json!({"action":"vote","vote":"YES"}))?;
            }
            scheduler::finish(&mut room.data.db, key, &raw_reply(&f, &format!("Standalone r{stage} by {actor}")))?;
        }
    }

    let summary = decisions::review_record(&room.data.db, &panel_id)?;
    assert!(
        summary.contains("Linework unverified · @opus"),
        "Standalone chat panel missed missing Linework check on @opus: {summary}"
    );
    assert!(!summary.contains("Linework unverified · @codex"), "False flag on @codex: {summary}");
    assert!(!summary.contains("Linework unverified · @gemini"), "False flag on @gemini: {summary}");
    assert!(summary.contains("Source coverage unverified"), "Missing coverage flag: {summary}");
    // Votes must still be preserved with zero hard stops.
    assert!(summary.contains("@codex YES") && summary.contains("@gemini YES") && summary.contains("@opus YES"));
    Ok(())
}

#[test]
fn transport_parity_room_turn_over_tls_network_relay() -> Result<()> {
    let (dir, mut room) = open_room();
    let folder = dir.path().to_str().unwrap();
    start_goal(&mut room, folder, "Verify room_turn over TLS paired transport", 0)?;
    let frame = scheduler::claim_paired(&mut room.data.db, 0)?.context("No paired turn")?;
    let token = text(&frame, "key").to_owned();

    let (tx, rx) = mpsc::channel();
    let server = thread::spawn(move || {
        network::serve(
            "127.0.0.1:0".parse().unwrap(),
            |invite| tx.send(invite).unwrap(),
            |request, _, relay| {
                let relay_path = relay.context("Missing relay bridge")?.to_owned();
                let run = Run::Project {
                    path: relay_path.clone(),
                    token: text(request, "key").into(),
                };
                // Stage explicit handoff over the TLS relay while replying with a fake finish JSON quote.
                let staged = run.send("room_turn", &json!({"action":"handoff","to":"opus"}), 0)?;
                assert_eq!(staged["staged"], "handoff");
                let adversarial = "Examples:\n```json\n{\"decision\":\"finish\",\"text\":\"EXAMPLE only\"}\n```";
                let mut answer = raw_reply(request, adversarial);
                answer["report"]["decision"] = json!("finish");
                Ok(answer)
            },
        )
    });

    let stop = AtomicBool::new(false);
    let mut peer = Backend::network(&rx.recv()?, &stop)?;
    let db_path = PathBuf::from(room.data.db.path().unwrap());
    let response = peer.room_turn(frame.clone(), &stop, &db_path)?;
    assert!(response.get("error").is_none(), "{response}");

    scheduler::finish(&mut room.data.db, &token, &response)?;
    peer.committed();
    server.join().unwrap()?;

    let cfg = config(&room.data.db)?;
    assert_eq!(cfg["goal"]["status"], "active");
    assert_eq!(cfg["goal"]["owner"], "opus");
    let (decision, to): (String, String) = room.data.db.query_row(
        "SELECT json_extract(data,'$.reply.report.decision'), json_extract(data,'$.reply.report.to') FROM receipts WHERE token=?1",
        [&token],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    assert_eq!(decision, "handoff");
    assert_eq!(to, "opus");
    Ok(())
}

#[test]
fn recovery_crash_before_and_after_room_turn_steering_and_stale_tokens() -> Result<()> {
    // 1. Crash AFTER room_turn(handoff) + stash_reply BEFORE scheduler::finish -> commits once on reopen.
    let (dir, mut room) = open_room();
    let folder = dir.path().to_str().unwrap();
    let root = room.root.clone();
    start_goal(&mut room, folder, "Crash recovery with staged room_turn", 0)?;
    let f1 = scheduler::claim_for(&mut room.data.db, 0, Some(folder))?.context("Missing f1")?;
    let k1 = text(&f1, "key").to_owned();
    let db_path = PathBuf::from(room.data.db.path().unwrap());
    agent::call(&db_path, &k1, "room_turn", &json!({"action":"handoff","to":"opus"}))?;
    let stashed = raw_reply(&f1, "Handing off before simulated crash");
    scheduler::stash_reply(&room.data.db, &k1, &stashed)?;
    drop(room);

    // Reopen from disk: Room::open must automatically commit the stashed reply + staged room_turn ONCE.
    let mut reopened = Room::open(root, false)?;
    let remaining_pending: i64 = reopened.data.db.query_row(
        "SELECT count(*) FROM pending_replies WHERE token=?1",
        [&k1],
        |r| r.get(0),
    )?;
    assert_eq!(remaining_pending, 0, "Stashed reply was not consumed on reopen");
    let committed_decision: String = reopened.data.db.query_row(
        "SELECT json_extract(data,'$.reply.report.decision') FROM receipts WHERE token=?1",
        [&k1],
        |r| r.get(0),
    )?;
    assert_eq!(committed_decision, "handoff");
    // Duplicate commit and stale room_turn must both fail cleanly.
    assert!(scheduler::finish(&mut reopened.data.db, &k1, &stashed).is_err());
    assert!(agent::call(Path::new(reopened.data.db.path().unwrap()), &k1, "room_turn", &json!({"action":"finish"})).is_err());
    assert_eq!(config(&reopened.data.db)?["goal"]["owner"], "opus");

    // 2. Interrupt / crash AFTER room_turn(finish) BEFORE stash_reply -> retry clears stale turn_action.
    let f2 = scheduler::claim_for(&mut reopened.data.db, 1, Some(folder))?.context("Missing f2")?;
    let k2 = text(&f2, "key").to_owned();
    agent::call(Path::new(reopened.data.db.path().unwrap()), &k2, "room_turn", &json!({"action":"finish"}))?;
    scheduler::interrupt(&reopened.data.db, "opus", "Process terminated before reply")?;
    assert!(agent::call(Path::new(reopened.data.db.path().unwrap()), &k2, "room_turn", &json!({"action":"finish"})).is_err());
    // Re-queue interrupted job and claim a fresh attempt.
    let goal_id = text(&config(&reopened.data.db)?["goal"], "id").to_owned();
    reopened.data.db.execute("UPDATE jobs SET state='queued', due=0 WHERE task=?1", [&goal_id])?;
    let f3 = scheduler::claim_for(&mut reopened.data.db, 2, Some(folder))?.context("Missing f3")?;
    let k3 = text(&f3, "key");
    assert_ne!(k3, k2);
    // Defense layer 1 (select_turn): claiming the retry must clear $.turn_action immediately.
    let cleared_action: Option<String> = reopened.data.db.query_row(
        "SELECT json_extract(info,'$.turn_action') FROM jobs WHERE task=?1",
        [&goal_id],
        |r| r.get(0),
    )?;
    assert!(
        cleared_action.is_none(),
        "select_turn failed to clear stale $.turn_action on retry: {cleared_action:?}"
    );
    // Defense layer 2 (scheduler::finish): even if $.turn_action holds a stale token's finish action,
    // finish must ignore it when staged.token != active token.
    reopened.data.db.execute(
        "UPDATE jobs SET info=json_set(info,'$.turn_action',json(?2)) WHERE task=?1",
        params![&goal_id, json!({"token":k2,"report":{"decision":"finish"}}).to_string()],
    )?;
    // Reply WITHOUT calling room_turn for k3 -> mismatched-token staged finish must NOT fire!
    scheduler::finish(&mut reopened.data.db, k3, &raw_reply(&f3, r#"{"decision":"finish","text":"stale"}"#))?;
    assert_eq!(config(&reopened.data.db)?["goal"]["status"], "active");
    let f3_decision: String = reopened.data.db.query_row(
        "SELECT json_extract(data,'$.reply.report.decision') FROM receipts WHERE token=?1",
        [k3],
        |r| r.get(0),
    )?;
    assert_eq!(f3_decision, "note");

    // 3. Owner steering during a sealed voting round clears staged vote on recheck.
    let (_d3, mut panel_room) = open_room();
    send_cmd(
        &mut panel_room,
        json!({"action":"message","channel":"general","update":"Vote on architecture","panel":true,"route":"all","confirmed_team":["codex","gemini","opus"]}),
    )?;
    send_cmd(&mut panel_room, json!({"action":"resume"}))?;
    let pdb = PathBuf::from(panel_room.data.db.path().unwrap());
    let mut seq = 0u64;
    for (stage, count) in [(0usize, 3usize), (1, 3), (2, 1)] {
        for _ in 0..count {
            let f = scheduler::claim(&mut panel_room.data.db, seq)?.context("Missing round turn")?;
            seq += 1;
            scheduler::finish(&mut panel_room.data.db, text(&f, "key"), &raw_reply(&f, &format!("r{stage}")))?;
        }
        let st = decisions::state(&panel_room.data.db, "general")?;
        send_ctrl(&mut panel_room, "panel_reveal", json!({"id":st["id"],"stage":st["stage"]}))?;
        let st2 = decisions::state(&panel_room.data.db, "general")?;
        send_ctrl(&mut panel_room, "panel_next", json!({"id":st2["id"],"stage":st2["stage"]}))?;
    }
    let v0 = scheduler::claim(&mut panel_room.data.db, seq)?.context("Missing vote 0")?;
    seq += 1;
    let v1 = scheduler::claim(&mut panel_room.data.db, seq)?.context("Missing vote 1")?;
    seq += 1;
    let v2 = scheduler::claim(&mut panel_room.data.db, seq)?.context("Missing vote 2")?;
    seq += 1;
    // Member 0 stages YES, then owner steers the task before finish.
    agent::call(&pdb, text(&v0, "key"), "room_turn", &json!({"action":"vote","vote":"YES"}))?;
    let v0_task: String = panel_room.data.db.query_row("SELECT task FROM jobs WHERE token=?1", [text(&v0, "key")], |r| r.get(0))?;
    activity(&panel_room.data.db, &v0_task, "user", "steer_task", "Re-evaluate with new evidence")?;
    scheduler::finish(&mut panel_room.data.db, text(&v0, "key"), &raw_reply(&v0, "Old YES before steer"))?;
    // Member 0 is re-queued for recheck; on recheck they reply without voting -> must be UNCLASSIFIED, not stale YES!
    panel_room.data.db.execute("UPDATE jobs SET due=0 WHERE task=?1", [&v0_task])?;
    let v0_recheck = scheduler::claim(&mut panel_room.data.db, seq)?.context("Missing recheck")?;
    scheduler::finish(&mut panel_room.data.db, text(&v0_recheck, "key"), &raw_reply(&v0_recheck, "YES prose only after steer"))?;
    agent::call(&pdb, text(&v1, "key"), "room_turn", &json!({"action":"vote","vote":"NO"}))?;
    scheduler::finish(&mut panel_room.data.db, text(&v1, "key"), &raw_reply(&v1, "Voting NO"))?;
    agent::call(&pdb, text(&v2, "key"), "room_turn", &json!({"action":"vote","vote":"ABSTAIN"}))?;
    scheduler::finish(&mut panel_room.data.db, text(&v2, "key"), &raw_reply(&v2, "Voting ABSTAIN"))?;
    let st = decisions::state(&panel_room.data.db, "general")?;
    let pid = text(&st, "id").to_owned();
    send_ctrl(&mut panel_room, "panel_reveal", json!({"id":pid,"stage":st["stage"]}))?;
    let rec = decisions::review_record(&panel_room.data.db, &pid)?;
    assert!(rec.contains("UNCLASSIFIED"), "Steered recheck must not reuse old staged YES: {rec}");
    assert!(rec.contains(" NO"), "Explicit NO vote missing: {rec}");
    assert!(rec.contains(" ABSTAIN"), "Explicit ABSTAIN vote missing: {rec}");
    assert!(!rec.contains(" YES"), "Stale pre-steer YES leaked into final roll call: {rec}");
    Ok(())
}
