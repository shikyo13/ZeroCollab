use super::*;
use scheduler::{claim, finish};
pub(super) fn home() -> (tempfile::TempDir, Room) {
    let t = tempfile::tempdir().unwrap();
    let room = Room::open(t.path().join("Studio"), true).unwrap();
    (t, room)
}
pub(super) fn send(room: &mut Room, mut cmd: V) -> Result<String> {
    cmd["rev"] = json!(room.data.revision()?);
    cmd["room"] = json!(room.id);
    cmd["stream"] = json!(room.stream);
    room.command(&cmd)
}
pub(super) fn control(room: &mut Room, op: &str, body: V) -> Result<String> {
    send(room, json!({"action":"control","op":op,"body":body}))
}
fn ready(room: &mut Room, who: &str) -> String {
    let id=send(room,json!({"action":"create","owner":who,"title":"Check a claim","next_action":"Require a counterexample","labels":["review"]})).unwrap();
    send(
        room,
        json!({"action":"update","task_id":id,"next_action_state":"ready"}),
    )
    .unwrap();
    id
}
fn reply(f: &V, word: &str, to: &str) -> V {
    json!({"key":f["key"],"provider":f["provider"],"model":f["model"],"input_hash":providers::digest(text(f,"prompt")),"ms":100,"stream_hash":"a".repeat(64),"session_hash":"b".repeat(64),"report":{"decision":word,"accept":true,"to":to,"text":format!("Result of {word} for {to}")}})
}
fn call(room: &mut Room, n: u64, engine: &str) -> V {
    let f = claim(&mut room.data.db, n).unwrap().unwrap();
    assert_eq!(f["provider"], engine);
    f
}
fn deliver(room: &mut Room, f: &V, word: &str, to: &str) -> Result<()> {
    finish(&mut room.data.db, text(f, "key"), &reply(f, word, to))
}
fn start_project(room: &mut Room, folder: &str, brief: &str, rounds: u64) -> Result<String> {
    control(room, "repository", json!({"path":folder}))?;
    control(
        room,
        "goal",
        json!({"action":"start","folder":folder,"owner":"codex","text":brief,"max_rounds":rounds}),
    )?;
    send(room, json!({"action":"resume"}))?;
    Ok(text(&config(&room.data.db)?["goal"], "id").to_owned())
}

#[test]
fn project_handoff_recovery_steering_and_more_than_24_turns() -> Result<()> {
    let (dir, mut room) = home();
    let folder = dir.path().to_str().unwrap();
    let id = start_project(&mut room, folder, "Track an experiment", 0)?;
    assert!(claim(&mut room.data.db, 0)?.is_none());
    assert!(scheduler::claim_for(&mut room.data.db, 0, Some("elsewhere"))?.is_none());
    let next = |r: &mut Room, seq| {
        scheduler::claim_for(&mut r.data.db, seq, Some(folder))?.context("missing work")
    };
    let first = next(&mut room, 0)?;
    assert_eq!(first["project"], true);
    deliver(&mut room, &first, "handoff", "gemini")?;
    let root = room.root.clone();
    drop(room);
    let mut room = Room::open(root, false)?;
    let second = next(&mut room, 1)?;
    assert_eq!(second["provider"], "gemini");
    assert!(text(&second, "prompt").contains("Result of handoff for gemini"));
    scheduler::failure(
        &mut room.data.db,
        text(&second, "key"),
        "synthetic provider outage",
    )?;
    assert!(deliver(&mut room, &second, "finish", "").is_err());
    let recovered = next(&mut room, 2)?;
    assert_ne!(recovered["provider"], "gemini");
    assert!(text(&recovered, "prompt").contains("synthetic provider outage"));
    control(
        &mut room,
        "goal",
        json!({"action":"steer","goal_id":id,"evidence":"measure the tail"}),
    )?;
    deliver(&mut room, &recovered, "finish", "")?;
    for seq in 3..30 {
        let turn = next(&mut room, seq)?;
        assert!(text(&turn, "prompt").contains("measure the tail"));
        deliver(&mut room, &turn, "continue", "")?;
    }
    let last = next(&mut room, 30)?;
    deliver(&mut room, &last, "finish", "")?;
    assert_eq!(config(&room.data.db)?["goal"]["status"], "review");
    assert_eq!(
        room.data
            .db
            .query_row("SELECT count(*) FROM receipts WHERE task=?1", [id], |r| r
                .get::<_, i64>(
                0
            ))?,
        30
    );
    assert!(scheduler::claim_for(&mut room.data.db, 31, Some(folder))?.is_none());
    Ok(())
}

#[test]
fn local_claims_are_parallel_and_failed_jobs_do_not_strand_peers() -> Result<()> {
    let (_t, mut room) = home();
    for name in ["codex", "codex", "gemini", "opus"] {
        send(
            &mut room,
            json!({"action":"message","route":name,"update":"Check this","channel":"general"}),
        )?;
    }
    send(&mut room, json!({"action":"resume"}))?;
    let frames = (0..3)
        .map(|n| claim(&mut room.data.db, n)?.context("missing concurrent turn"))
        .collect::<Result<Vec<_>>>()?;
    let engines: BTreeSet<_> = frames.iter().map(|f| text(f, "provider")).collect();
    assert_eq!(engines.len(), 3);
    assert!(claim(&mut room.data.db, 3)?.is_none());
    for f in frames {
        if f["provider"] == "codex" {
            scheduler::failure(&mut room.data.db, text(&f, "key"), "synthetic outage")?;
        } else {
            deliver(&mut room, &f, "answer", "")?;
        }
    }
    let mut pool = LocalTeam::connect(&room, &json!({"standby":true}))?;
    pool.used = 25;
    let remaining = call(&mut room, 25, "codex");
    deliver(&mut room, &remaining, "answer", "")?;
    assert!(!pool.tick(&mut room)?);
    assert_eq!(pool.receipt()["used"], 25);
    Ok(())
}

#[test]
fn continue_at_a_checkpoint_keeps_the_same_run_and_defers_without_polling_a_model() -> Result<()> {
    let (dir, mut room) = home();
    let folder = dir.path().to_str().unwrap();
    let id = start_project(&mut room, folder, "Watch the job", 1)?;
    let mut pool = LocalTeam::connect(&room, &json!({"folder":folder}))?;
    let f = scheduler::claim_for(&mut room.data.db, 0, Some(folder))?.unwrap();
    let mut later = reply(&f, "handoff", "opus");
    later["report"]["wait_seconds"] = json!(86400);
    finish(&mut room.data.db, text(&f, "key"), &later)?;
    assert!(!pool.tick(&mut room)?);
    assert!(pool.active.is_empty());
    room.data.db.execute("UPDATE jobs SET due=0", [])?;
    assert!(scheduler::claim_for(&mut room.data.db, 1, Some(folder))?.is_none());
    control(&mut room, "retry", json!({"task_id":id}))?;
    let f = scheduler::claim_for(&mut room.data.db, 1, Some(folder))?.unwrap();
    assert_eq!(f["provider"], "opus");
    assert!(text(&f, "prompt").contains("Result of handoff for opus"));
    deliver(&mut room, &f, "block", "")?;
    control(&mut room, "goal", json!({"action":"resume","goal_id":id}))?;
    let f = scheduler::claim_for(&mut room.data.db, 2, Some(folder))?.unwrap();
    deliver(&mut room, &f, "finish", "")?;
    assert_eq!(
        room.data
            .db
            .query_row("SELECT count(DISTINCT run) FROM receipts", [], |r| r
                .get::<_, i64>(0))?,
        1
    );
    Ok(())
}

#[test]
#[ignore = "uses the three signed-in local CLIs in a disposable project"]
fn signed_in_project_handoff() -> Result<()> {
    let (_room_dir, mut room) = home();
    let dir = tempfile::tempdir()?;
    let marker = tempfile::Builder::new()
        .prefix("sample-")
        .tempdir_in(dir.path())?;
    let stem = marker.path().file_name().unwrap().to_str().unwrap();
    let folder = dir.path().to_str().unwrap();
    start_project(
        &mut room,
        folder,
        "Isolated local tooling check. Each participant must use their own local tool to list the current folder (including directories, e.g. PowerShell Get-ChildItem -Directory). Report the exact name of the sample- subdirectory in text. Codex, use decision handoff to gemini. Gemini, independently verify it, then handoff to opus. Opus, verify it and finish. No other tasks, network, delegation or file changes.",
        3,
    )?;
    let mut team = LocalTeam::connect(&room, &json!({"folder":folder}))?;
    loop {
        if team.tick(&mut room)? {
            break;
        }
        if let Some(job) = team.active.first() {
            // Wake on receipt without polling a CLI or replaying it.
            let answer = job.rx.recv_timeout(Duration::from_secs(240))??;
            let rep = &answer["report"];
            eprintln!(
                "provider={} requested={} reported={} tools={} decision={}",
                answer["provider"],
                answer["model"],
                answer["reported_model"],
                answer["tools"],
                rep["decision"]
            );
            ensure!(
                text(rep, "text").contains(stem),
                "Missing project observation"
            );
            ensure!(
                answer["tools"].as_array().is_some_and(|t| !t.is_empty()),
                "No reported tool use"
            );
            scheduler::finish(&mut room.data.db, &job.key, &answer)?;
            team.active.remove(0);
        }
        team.next_poll = std::time::Instant::now();
    }
    assert_eq!(config(&room.data.db)?["goal"]["status"], "review");
    assert_eq!(
        room.data
            .db
            .query_row("SELECT count(DISTINCT actor) FROM receipts", [], |r| r
                .get::<_, i64>(0))?,
        3
    );
    Ok(())
}

#[test]
fn approved_plugin_only_reaches_matching_agent_and_turn() {
    let (dir, mut r) = home();
    let skill = crate::skills::snapshot(crate::skills::BUILTINS[0].1, "review").unwrap();
    send(
        &mut r,
        json!({"action":"control","op":"skill","agent":"opus","body":skill}),
    )
    .unwrap();
    drop(r);
    let mut r = Room::open(dir.path().join("Studio"), false).unwrap();
    ready(&mut r, "codex");
    send(&mut r, json!({"action":"resume"})).unwrap();
    let f = call(&mut r, 0, "codex");
    assert!(!text(&f, "prompt").contains("Approved practice"));
    deliver(&mut r, &f, "delegate", "gemini").unwrap();
    let f = call(&mut r, 1, "gemini");
    assert!(!text(&f, "prompt").contains("Approved practice"));
    deliver(&mut r, &f, "deliver", "opus").unwrap();
    let f = call(&mut r, 2, "opus");
    assert!(text(&f, "prompt").contains(text(&skill, "source")));
    deliver(&mut r, &f, "approve", "").unwrap();
    let pin: String = r
        .data
        .db
        .query_row(
            "SELECT json_extract(data,'$.skills[0].sha256') FROM receipts WHERE actor='opus'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(pin, skill["sha256"]);
}
#[test]
fn questions_preserve_turns_and_never_stand_in_for_assignments() {
    let (dir, mut r) = home();
    let view = |r: &mut Room, tasks: usize, approvals: usize, replies: usize, jobs: usize| {
        r.present(
            &|v| {
                match text(&v, "type") {
                    "project_state" => {
                        assert_eq!(v["data"]["tasks"].as_array().unwrap().len(), tasks)
                    }
                    "runtime_state" => {
                        assert_eq!(v["data"]["approvals"].as_array().unwrap().len(), approvals);
                        assert_eq!(v["data"]["jobs"].as_array().unwrap().len(), jobs);
                    }
                    "management" => {
                        let receipts = v["data"]["receipts"].as_array().unwrap();
                        assert_eq!(
                            receipts
                                .iter()
                                .filter(|q| q["question"].is_string())
                                .count(),
                            replies
                        );
                    }
                    _ => {}
                }
                Ok(())
            },
            V::Null,
        )
        .unwrap();
    };
    send(&mut r, json!({"action":"resume"})).unwrap();
    let message = json!({"action":"message","channel":"general","update":"@codex check claim"});
    send(&mut r, message.clone()).unwrap();
    view(&mut r, 0, 0, 0, 1);
    let key: String = r
        .data
        .db
        .query_row("SELECT task FROM jobs", [], |s| s.get(0))
        .unwrap();
    assert!(
        send(
            &mut r,
            json!({"action":"update","task_id":key,"priority":4})
        )
        .is_err()
    );
    assert!(
        send(
            &mut r,
            json!({"action":"create","title":"Bad link","depends_on":[key]})
        )
        .is_err()
    );
    let f = call(&mut r, 0, "codex");
    view(&mut r, 0, 0, 0, 1);
    deliver(&mut r, &f, "answer", "").unwrap();
    view(&mut r, 0, 0, 1, 0);
    // The same owner, title, answer phase and decision on an explicitly
    // assigned task must produce exactly one request for human review.
    let task = send(&mut r, json!({"action":"create","owner":"codex","title":"@codex · check claim","details":"@codex check claim","next_action":"check claim"})).unwrap();
    send(
        &mut r,
        json!({"action":"update","task_id":task,"start":true,"direct":true}),
    )
    .unwrap();
    let f = call(&mut r, 1, "codex");
    deliver(&mut r, &f, "answer", "").unwrap();
    view(&mut r, 1, 1, 1, 0);
    send(&mut r, message.clone()).unwrap();
    let f = call(&mut r, 2, "codex");
    deliver(&mut r, &f, "answer", "").unwrap();
    send(&mut r, message).unwrap();
    // Reproduce a legacy database with one edited reply and one queued chat.
    r.data.db.execute_batch("DROP TABLE chat_dispatch").unwrap();
    activity(&r.data.db, &key, "user", "update", "retained user edit").unwrap();
    drop(r);
    let mut r = Room::open(dir.path().join("Studio"), false).unwrap();
    view(&mut r, 2, 2, 1, 1);
    let queued: String = r
        .data
        .db
        .query_row("SELECT task FROM jobs", [], |s| s.get(0))
        .unwrap();
    control(&mut r, "drop_job", json!({"task_id":queued})).unwrap();
    view(&mut r, 2, 2, 1, 0);
    assert_eq!(
        r.data
            .db
            .query_row("SELECT count(*) FROM receipts", [], |row| row
                .get::<_, i32>(0))
            .unwrap(),
        3
    );
    assert_eq!(
        r.data
            .db
            .query_row(
                "SELECT count(*) FROM work WHERE approved IS NOT NULL OR status='done'",
                [],
                |row| row.get::<_, i32>(0)
            )
            .unwrap(),
        0
    );
}

#[test]
fn queue_survives_reopen_and_is_not_its_own_retrigger() {
    let (dir, mut room) = home();
    let id = ready(&mut room, "codex");
    assert!(Room::open(room.root.clone(), false).is_err());
    assert!(claim(&mut room.data.db, 0).unwrap().is_none());
    drop(room);
    let mut room = Room::open(dir.path().join("Studio"), false).unwrap();
    send(&mut room, json!({"action":"resume"})).unwrap();
    let first = call(&mut room, 0, "codex");
    assert!(deliver(&mut room, &first, "delegate", "codex").is_err());
    let mut fake = reply(&first, "delegate", "opus");
    fake["input_hash"] = json!("wrong");
    assert!(finish(&mut room.data.db, text(&first, "key"), &fake).is_err());
    deliver(&mut room, &first, "delegate", "opus").unwrap();
    assert!(deliver(&mut room, &first, "delegate", "opus").is_err());
    assert_eq!(room.data.snapshot().unwrap()["tasks"][0]["owner"], "codex");
    drop(room);
    let mut room = Room::open(dir.path().join("Studio"), false).unwrap();
    let worker = call(&mut room, 1, "opus");
    assert!(deliver(&mut room, &worker, "deliver", "codex").is_err());
    deliver(&mut room, &worker, "deliver", "gemini").unwrap();
    assert_eq!(room.data.snapshot().unwrap()["tasks"][0]["owner"], "opus");
    let review = call(&mut room, 2, "gemini");
    assert!(text(&review, "prompt").contains("Result of deliver"));
    deliver(&mut room, &review, "revise", "").unwrap();
    let fix = call(&mut room, 3, "opus");
    assert!(text(&fix, "prompt").contains("Result of revise"));
    deliver(&mut room, &fix, "deliver", "gemini").unwrap();
    let review = call(&mut room, 4, "gemini");
    deliver(&mut room, &review, "approve", "").unwrap();
    assert!(claim(&mut room.data.db, 5).unwrap().is_none());
    let task = &room.data.snapshot().unwrap()["tasks"][0];
    assert_eq!(task["status"], "review");
    assert!(
        send(
            &mut room,
            json!({"action":"update","task_id":id,"status":"done"})
        )
        .is_err()
    );
    let digest = task["submitted"].clone();
    send(&mut room,json!({"action":"approve","reviewer":"user","task_id":id,"digest":digest,"update":"Checked"})).unwrap();
    send(
        &mut room,
        json!({"action":"update","task_id":id,"status":"done"}),
    )
    .unwrap();
    assert!(claim(&mut room.data.db, 5).unwrap().is_none());
}
#[test]
fn ambiguous_delivery_and_pause_are_held() {
    let (dir, mut r) = home();
    let id = ready(&mut r, "codex");
    send(&mut r, json!({"action":"resume"})).unwrap();
    let f = call(&mut r, 0, "codex");
    drop(r);
    let mut r = Room::open(dir.path().join("Studio"), false).unwrap();
    assert!(paused(&r.data.db).unwrap());
    send(&mut r, json!({"action":"resume"})).unwrap();
    assert!(claim(&mut r.data.db, 0).unwrap().is_none());
    assert!(deliver(&mut r, &f, "delegate", "opus").is_err());
    control(&mut r, "retry", json!({"task_id":id})).unwrap();
    let newer = call(&mut r, 1, "codex");
    assert_ne!(newer["key"], f["key"]);
    send(&mut r, json!({"action":"pause"})).unwrap();
    assert!(deliver(&mut r, &newer, "delegate", "opus").is_err());
    assert_eq!(
        r.data
            .db
            .query_row("SELECT COUNT(*) FROM receipts", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}
#[test]
fn scheduler_obeys_eligibility_delay_and_limits() {
    let (_t, mut r) = home();
    let id = ready(&mut r, "codex");
    send(&mut r, json!({"action":"resume"})).unwrap();
    control(&mut r, "limits", json!({"ready_task_wakes":0})).unwrap();
    assert!(claim(&mut r.data.db, 0).unwrap().is_none());
    control(&mut r, "limits", json!({"ready_task_wakes":1})).unwrap();
    send(
        &mut r,
        json!({"action":"update","task_id":id,"next_action_state":"ready","delay":60}),
    )
    .unwrap();
    assert!(claim(&mut r.data.db, 0).unwrap().is_none());
    send(
        &mut r,
        json!({"action":"control","op":"stop","agent":"codex"}),
    )
    .unwrap();
    control(
        &mut r,
        "lead",
        json!({"lead":"opus","checkins":{"enabled":true,"interval_minutes":15}}),
    )
    .unwrap();
    r.data.db.execute_batch("UPDATE jobs SET due=unixepoch()-1;UPDATE options SET value=json_set(value,'$.audit.next',0)").unwrap();
    assert!(scheduler::checkin(&mut r.data.db).unwrap());
    assert!(!scheduler::checkin(&mut r.data.db).unwrap());
    assert_eq!(config(&r.data.db).unwrap()["audit"]["remaining"], 7);
    send(
        &mut r,
        json!({"action":"control","op":"resume","agent":"codex"}),
    )
    .unwrap();
    let first = call(&mut r, 0, "opus");
    deliver(&mut r, &first, "delegate", "gemini").unwrap();
    control(&mut r, "limits", json!({"agent_turns":1})).unwrap();
    assert!(claim(&mut r.data.db, 1).unwrap().is_none());
    assert_eq!(r.data.snapshot().unwrap()["tasks"][0]["status"], "blocked");
}
#[test]
fn direct_answer_is_one_turn_and_project_names_do_not_leak() {
    let (_d, mut r) = home();
    send(&mut r, json!({"action":"resume"})).unwrap();
    for msg in ["quoted @codex text", "a note\n@opus"] {
        send(
            &mut r,
            json!({"action":"message","channel":"general","update":msg}),
        )
        .unwrap();
    }
    assert!(claim(&mut r.data.db, 0).unwrap().is_none());
    send(
        &mut r,
        json!({"action":"message","channel":"general","update":"@gemini answer this"}),
    )
    .unwrap();
    let f = call(&mut r, 0, "gemini");
    assert!(!text(&f, "prompt").contains("quoted @codex"));
    deliver(&mut r, &f, "answer", "").unwrap();
    assert!(claim(&mut r.data.db, 1).unwrap().is_none());
    control(&mut r, "project_add", json!({"name":"Next"})).unwrap();
    let other: String = r
        .catalog
        .db
        .query_row("SELECT id FROM projects WHERE name='Next'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert!(control(&mut r, "project_switch", json!({"id":other})).is_err());
    let old = r.stream.clone();
    send(&mut r, json!({"action":"pause"})).unwrap();
    control(&mut r, "project_switch", json!({"id":other})).unwrap();
    assert!(
        r.command(&json!({"action":"create","title":"bad","room":other,"rev":0,"stream":old}))
            .is_err()
    );
    assert!(
        r.data.snapshot().unwrap()["tasks"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    r.present(
        &|v| {
            assert!(!v.to_string().contains("answer this"));
            Ok(())
        },
        V::Null,
    )
    .unwrap();
}
#[test]
fn import_is_read_only_atomic_and_never_restarts_a_legacy_job() {
    let (dir, mut room) = home();
    let path = dir.path().join("old.db");
    let source = Connection::open(&path).unwrap();
    source.execute_batch("CREATE TABLE rec(section TEXT,ord INTEGER,doc TEXT); CREATE TABLE meta(k TEXT);CREATE TABLE section(name TEXT);").unwrap();
    let first = json!({"id":"a","owner":"gemini","title":"Prior task","status":"working","next_action_state":"ready","paths":["lib.rs"],"labels":["UI"],"depends_on":["b"],"updates":[{"by":"user","text":"note","time":1.0}]});
    source
        .execute("INSERT INTO rec VALUES('tasks',1,?1)", [first.to_string()])
        .unwrap();
    let args = json!({"path":path});
    assert!(control(&mut room, "import_legacy", args.clone()).is_err());
    assert!(
        room.data.snapshot().unwrap()["tasks"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    source
        .execute(
            "INSERT INTO rec VALUES('tasks',2,?1)",
            [json!({"id":"b","title":"Prior work","status":"done"}).to_string()],
        )
        .unwrap();
    let raw = std::fs::read(&path).unwrap();
    control(&mut room, "import_legacy", args.clone()).unwrap();
    assert!(control(&mut room, "import_legacy", args).is_err());
    assert_eq!(raw, std::fs::read(&path).unwrap());
    let v = room.data.snapshot().unwrap();
    let t = v["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == "a")
        .unwrap();
    assert_eq!(t["status"], "blocked");
    assert_eq!(t["depends_on"], json!(["b"]));
    send(&mut room, json!({"action":"resume"})).unwrap();
    assert!(claim(&mut room.data.db, 0).unwrap().is_none());
}
#[test]
fn pinned_context_is_explicit_bounded_and_frozen_when_queued() {
    let (_dir, mut r) = home();
    control(&mut r, "memory", json!({"text":"private note"})).unwrap();
    control(
        &mut r,
        "spec",
        json!({"text":"test each half open boundary"}),
    )
    .unwrap();
    control(&mut r, "pin", json!({"id":2,"enabled":true})).unwrap();
    control(&mut r, "decision", json!({"text":"X".repeat(4100)})).unwrap();
    assert!(control(&mut r, "pin", json!({"id":3,"enabled":true})).is_err());
    ready(&mut r, "codex");
    control(&mut r, "pin", json!({"id":2,"enabled":false})).unwrap();
    send(&mut r, json!({"action":"resume"})).unwrap();
    let f = call(&mut r, 0, "codex");
    let s = text(&f, "prompt");
    assert!(
        s.contains("test each half open boundary")
            && !s.contains("private note")
            && !s.contains("XXXXX")
    );
}
#[test]
fn clearing_ready_withdraws_a_pending_handoff_before_restart() {
    let (_dir, mut room) = home();
    let id = ready(&mut room, "codex");
    send(&mut room, json!({"action":"resume"})).unwrap();
    let first = call(&mut room, 0, "codex");
    deliver(&mut room, &first, "delegate", "opus").unwrap();
    let pending = |room: &mut Room| room.data.snapshot().unwrap()["tasks"][0]["recipient"].clone();
    assert_eq!(pending(&mut room), "opus");
    assert!(
        send(
            &mut room,
            json!({"action":"accept","task_id":id,"owner":"opus"})
        )
        .is_err()
    );
    send(
        &mut room,
        json!({"action":"update","task_id":id,"next_action_state":""}),
    )
    .unwrap();
    assert!(claim(&mut room.data.db, 1).unwrap().is_none());
    assert!(
        text(&room.data.snapshot().unwrap()["tasks"][0], "recipient").is_empty(),
        "A cancelled job left a pending recipient"
    );
    send(
        &mut room,
        json!({"action":"update","task_id":id,"next_action_state":"ready"}),
    )
    .unwrap();
    let restart = call(&mut room, 1, "codex");
    deliver(&mut room, &restart, "delegate", "gemini").unwrap();
    assert_eq!(pending(&mut room), "gemini");
}
#[test]
fn closing_a_conversation_keeps_its_own_window_and_protects_inflight_work() {
    let (_dir, mut room) = home();
    control(&mut room, "channel", json!({"name":"Calibration"})).unwrap();
    let name = config(&room.data.db).unwrap()["channel"].clone();
    send(
        &mut room,
        json!({"action":"message","channel":name,"update":"original evidence"}),
    )
    .unwrap();
    control(
        &mut room,
        "rename_chat",
        json!({"name":name,"title":"Results"}),
    )
    .unwrap();
    let visible = |r: &mut Room| {
        let window = std::cell::RefCell::new(Vec::new());
        r.present(
            &|v| {
                if v["type"] == "history" {
                    window.replace(v["messages"].as_array().unwrap().clone());
                }
                Ok(())
            },
            json!({}),
        )
        .unwrap();
        let rows = window.into_inner();
        assert!(rows.len() <= 256);
        assert!(
            rows.windows(2)
                .all(|p| p[0]["id"].as_i64() < p[1]["id"].as_i64())
        );
        rows.iter().any(|p| p["text"] == "original evidence")
    };
    control(&mut room, "archive_chat", json!({"name":name})).unwrap();
    assert!(!visible(&mut room));
    assert!(
        send(
            &mut room,
            json!({"action":"message","channel":name,"update":"stale"})
        )
        .is_err()
    );
    room.data.db.execute("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<300) INSERT INTO posts(channel,actor,body,kind) SELECT 'general','user',i,'chat' FROM n",[]).unwrap();
    control(&mut room, "restore_chat", json!({"name":name})).unwrap();
    assert!(visible(&mut room));
    let id = ready(&mut room, "opus");
    assert!(control(&mut room, "archive_chat", json!({"name":name})).is_err());
    control(&mut room, "drop_job", json!({"task_id":id})).unwrap();
    control(&mut room, "archive_chat", json!({"name":name})).unwrap();
    assert!(control(&mut room, "archive_chat", json!({"name":"general"})).is_err());
}
#[test]
fn team_requests_require_the_exact_roster_and_explicit_context() {
    let (_dir, mut r) = home();
    send(&mut r, json!({"action":"resume"})).unwrap();
    let mut post = json!({"action":"message","channel":"general","update":"quiet note about @all"});
    send(&mut r, post.clone()).unwrap();
    post["update"] = json!("lighthouse constant eleven");
    send(&mut r, post.clone()).unwrap();
    assert!(claim(&mut r.data.db, 0).unwrap().is_none());
    post["update"] = json!("@all: check the quoted fact");
    post["quote"] = json!(2);
    assert!(send(&mut r, post.clone()).is_err());
    post["confirmed_team"] = json!(["codex", "gemini", "opus"]);
    send(
        &mut r,
        json!({"action":"control","op":"stop","agent":"gemini","body":{}}),
    )
    .unwrap();
    assert!(send(&mut r, post.clone()).is_err());
    assert_eq!(
        r.data
            .db
            .query_row("SELECT count(*) FROM posts", [], |row| row.get::<_, i64>(0))
            .unwrap(),
        2
    );
    post["confirmed_team"] = json!(["codex", "opus"]);
    send(&mut r, post).unwrap();
    for (i, name) in ["codex", "opus"].iter().enumerate() {
        let f = call(&mut r, i as u64, name);
        let prompt = text(&f, "prompt");
        assert!(
            prompt.contains("lighthouse constant eleven")
                && !prompt.contains("quiet note")
                && !prompt.contains("Result of answer")
        );
        deliver(&mut r, &f, "answer", "").unwrap();
    }
    assert!(claim(&mut r.data.db, 2).unwrap().is_none());
    control(&mut r, "channel", json!({"name":"Another"})).unwrap();
    let key = config(&r.data.db).unwrap()["channel"].clone();
    assert!(send(&mut r,json!({"action":"message","channel":key,"update":"check this","route":"manager","quote":2})).is_err());
    send(
        &mut r,
        json!({"action":"control","op":"stop","agent":"codex","body":{}}),
    )
    .unwrap();
    send(
        &mut r,
        json!({"action":"message","channel":key,"update":"check this","route":"manager"}),
    )
    .unwrap();
    let f = call(&mut r, 2, "opus");
    assert!(!text(&f, "prompt").contains("lighthouse"));
    deliver(&mut r, &f, "answer", "").unwrap();
    assert!(claim(&mut r.data.db, 3).unwrap().is_none());
}

#[test]
fn reviewed_file_is_the_only_branch_change_and_checkout_is_untouched() -> Result<()> {
    use std::process::Command;
    let (dir, mut room) = home();
    let path = dir.path().to_str().unwrap();
    assert!(
        Command::new("git")
            .args(["init", "-q", path])
            .status()?
            .success()
    );
    let git = files::Git::open(path)?;
    git.run(&["config", "user.name", "Test"], None)?;
    git.run(&["config", "user.email", "test@example.invalid"], None)?;
    let blob = git.oid(&["hash-object", "-w", "--stdin"], Some(b"old\n"))?;
    git.run(
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            "100644",
            &blob,
            "file one.rs",
        ],
        None,
    )?;
    let tree = git.oid(&["write-tree"], None)?;
    let base = git.oid(&["commit-tree", &tree, "-m", "initial"], None)?;
    git.run(&["update-ref", "HEAD", &base], None)?;
    git.run(
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            "100644",
            &blob,
            "staged.rs",
        ],
        None,
    )?;
    let staged = git.oid(&["write-tree"], None)?;
    let before = git.run(&["status", "--porcelain"], None)?;
    control(&mut room, "repository", json!({"path":path}))?;
    let query = |r: &Room, op: &str, file: &str, task: &str| {
        r.file_query(&json!({"room":r.id,"stream":r.stream,"op":op,"path":file,"base":base,"root":path,"task_id":task}))
    };
    assert_eq!(
        query(&room, "list", "", "")?["entries"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(query(&room, "preview", "../staged.rs", "").is_err());
    let mut cmd = query(&room, "preview", "file one.rs", "")?;
    assert_eq!(cmd["source"], "old\n");
    cmd["action"] = json!("file_task");
    cmd["root"] = json!(path);
    cmd["request"] = json!("Make an edit");
    let id = send(&mut room, cmd)?;
    send(&mut room, json!({"action":"resume"}))?;
    let first = call(&mut room, 0, "codex");
    deliver(&mut room, &first, "delegate", "opus")?;
    let edit = call(&mut room, 1, "opus");
    assert!(deliver(&mut room, &edit, "deliver", "gemini").is_err());
    let mut sent = reply(&edit, "deliver", "gemini");
    let candidate = "  blue λ  \r\nlast\n";
    sent["report"]["file"] = json!(candidate);
    finish(&mut room.data.db, text(&edit, "key"), &sent)?;
    let check = call(&mut room, 2, "gemini");
    assert!(text(&check, "prompt").contains("blue λ"));
    deliver(&mut room, &check, "approve", "")?;
    let v = query(&room, "review", "", &id)?;
    assert_eq!(v["candidate"], candidate);
    let previous = v.clone();
    send(
        &mut room,
        json!({"action":"revise","task_id":id,"reviewer":"user","update":"Use green instead","digest":v["submitted"],"file_hash":v["fingerprint"]}),
    )?;
    let redo = call(&mut room, 3, "opus");
    assert!(
        text(&redo, "prompt").contains("Use green instead")
            && text(&redo, "prompt").contains("blue λ")
    );
    let candidate = "  green λ  \r\nlast\n";
    let mut fixed = reply(&redo, "deliver", "gemini");
    fixed["report"]["file"] = json!(candidate);
    finish(&mut room.data.db, text(&redo, "key"), &fixed)?;
    let recheck = call(&mut room, 4, "gemini");
    assert!(text(&recheck, "prompt").contains("green λ"));
    deliver(&mut room, &recheck, "approve", "")?;
    let v = query(&room, "review", "", &id)?;
    assert_ne!(v["fingerprint"], previous["fingerprint"]);
    assert!(send(&mut room,json!({"action":"approve","task_id":id,"reviewer":"user","update":"Stale","digest":v["submitted"],"file_hash":previous["fingerprint"]})).is_err());
    let publish =
        json!({"action":"publish_file","task_id":id,"root":path,"file_hash":v["fingerprint"]});
    assert!(send(&mut room, publish.clone()).is_err());
    let mut accept = json!({"action":"approve","task_id":id,"reviewer":"user","digest":v["submitted"],"update":"Checked"});
    assert!(send(&mut room, accept.clone()).is_err());
    accept["file_hash"] = v["fingerprint"].clone();
    send(&mut room, accept)?;
    assert!(
        send(
            &mut room,
            json!({"action":"update","task_id":id,"status":"done"})
        )
        .is_err()
    );
    room.data
        .db
        .execute("UPDATE file_edits SET candidate='swapped'", [])?;
    assert!(send(&mut room, publish.clone()).is_err());
    room.data
        .db
        .execute("UPDATE file_edits SET candidate=?1", [candidate])?;
    let moved = git.oid(
        &["commit-tree", &staged, "-p", &base, "-m", "different"],
        None,
    )?;
    git.run(&["update-ref", "HEAD", &moved, &base], None)?;
    assert!(send(&mut room, publish.clone()).is_err());
    git.run(&["update-ref", "HEAD", &base, &moved], None)?;
    let reference = format!("refs/heads/zerocollab/{id}");
    assert!(
        git.line(&["rev-parse", "--verify", &reference], None)
            .is_err()
    );
    git.run(&["update-ref", &reference, &moved], None)?;
    assert!(send(&mut room, publish.clone()).is_err());
    git.run(&["update-ref", "-d", &reference, &moved], None)?;
    let sha = files::Git::open(path)?.publish(&v, &id)?;
    send(&mut room, publish.clone())?;
    assert!(send(&mut room, publish).is_err());
    assert_eq!(query(&room, "review", "", &id)?["published"], sha);
    assert_eq!(git.oid(&["rev-parse", "--verify", &reference], None)?, sha);
    assert_eq!(git.snapshot("file one.rs", &sha)?["source"], candidate);
    assert_eq!(git.head()?, base);
    assert_eq!(git.oid(&["write-tree"], None)?, staged);
    assert_eq!(git.run(&["status", "--porcelain"], None)?, before);
    Ok(())
}

fn linked_tree(path: &str) -> Result<(files::Git<'_>, String)> {
    ensure!(
        std::process::Command::new("git")
            .args(["init", "-q", path])
            .status()?
            .success()
    );
    let git = files::Git::open(path)?;
    git.run(&["config", "user.name", "Test"], None)?;
    git.run(&["config", "user.email", "team@example.invalid"], None)?;
    let mut index = String::new();
    for (n, (body, name)) in [
        ("one = aaa\nλ two = 2\n", "src/a.rs"),
        ("test me\n", "test plan"),
        ("blue\r\n", "src/B"),
        ("blue\r\n", "also blue"),
        ("four", "4"),
        ("five", "5"),
        ("six", "6"),
        ("seven", "7"),
    ]
    .iter()
    .enumerate()
    {
        let blob = git.oid(&["hash-object", "-w", "--stdin"], Some(body.as_bytes()))?;
        index.push_str(&format!(
            "{} {blob}\t{name}\0",
            if n == 2 { "100755" } else { "100644" }
        ));
    }
    git.run(
        &["update-index", "-z", "--index-info"],
        Some(index.as_bytes()),
    )?;
    let tree = git.oid(&["write-tree"], None)?;
    let base = git.oid(&["commit-tree", &tree, "-m", "source"], None)?;
    git.run(&["update-ref", "HEAD", &base], None)?;
    Ok((git, base))
}

#[test]
fn file_permissions_are_enforced_at_dispatch() -> Result<()> {
    let (_temp, mut r) = home();
    control(&mut r, "access", json!({"mode":"browse"}))?;
    assert!(
        send(&mut r, json!({"action":"file_task"}))
            .unwrap_err()
            .to_string()
            .contains("forbid")
    );
    control(&mut r, "access", json!({"mode":"review"}))?;
    assert!(
        send(&mut r, json!({"action":"publish_file"}))
            .unwrap_err()
            .to_string()
            .contains("forbid")
    );
    send(&mut r, json!({"action":"resume"}))?;
    assert!(control(&mut r, "access", json!({"mode":"branch"})).is_err());
    Ok(())
}

#[test]
fn change_sets_protect_context_and_publish_only_reviewed_edits() -> Result<()> {
    let (dir, mut room) = home();
    let path = dir.path().to_str().unwrap();
    let (git, base) = linked_tree(path)?;
    let initial = git.oid(&["write-tree"], None)?;
    let names = ["src/a.rs", "test plan", "src/B"];
    let mut set = git.snapshots(&names, &base)?;
    for (i, e) in set.iter_mut().enumerate() {
        e["editable"] = json!(i != 1);
    }
    let cmd = json!({"action":"file_task","root":path,"base":base,"request":"update both","selection":set});
    control(&mut room, "repository", json!({"path":path}))?;
    let mut bad = cmd.clone();
    bad["selection"][2]["source"] = json!("tampered");
    assert!(send(&mut room, bad).is_err());
    assert!(git.snapshots(&["src/B", "src/B"], &base).is_err());
    let id = send(&mut room, cmd)?;
    send(&mut room, json!({"action":"resume"}))?;
    let lead = call(&mut room, 0, "codex");
    deliver(&mut room, &lead, "delegate", "opus")?;
    let editor = call(&mut room, 1, "opus");
    assert!(text(&editor, "prompt").contains("test me"));
    let mut proposed = reply(&editor, "deliver", "gemini");
    let a = json!({"path":"src/a.rs","find":"aaa","replace":"1"});
    let b = json!({"path":"src/B","find":"blue","replace":"navy"});
    for bad in [
        json!([]),
        json!([a, a]),
        json!([a,{"path":"src/a.rs","find":"one = a","replace":"foo"}]),
        json!([{"path":"src/a.rs","find":"aa","replace":"foo"}]),
        json!([{"path":"test plan","find":"test","replace":"ignore"}]),
        json!([{"path":"also blue","find":"blue","replace":"navy"}]),
        json!([{"path":"src/B","find":"blue","replace":"\u{202e}"}]),
        json!([{"path":"src/B","find":"blue","replace":"blue"}]),
        json!([b,{"path":"src/B","find":"navy","replace":"wrong"}]),
    ] {
        proposed["report"]["edits"] = bad;
        assert!(finish(&mut room.data.db, text(&editor, "key"), &proposed).is_err());
    }
    proposed["report"]["edits"] = json!([b,a,{"path":"src/a.rs","find":"λ","replace":"β"}]);
    finish(&mut room.data.db, text(&editor, "key"), &proposed)?;
    let review = call(&mut room, 2, "gemini");
    assert!(text(&review, "prompt").contains("navy"));
    deliver(&mut room, &review, "approve", "")?;
    let query = json!({"room":room.id,"stream":room.stream,"op":"review","task_id":id});
    let v = room.file_query(&query)?;
    assert_eq!(v["versions"][1]["candidate"], "test me\n");
    assert_eq!(v["versions"][2]["candidate"], "navy\r\n");
    let ok = json!({"action":"approve","task_id":id,"file_hash":v["fingerprint"],"reviewer":"user","digest":v["submitted"],"update":"Verified"});
    let old: String = room
        .data
        .db
        .query_row("SELECT selection FROM file_sets", [], |r| r.get(0))?;
    room.data.db.execute(
        "UPDATE file_sets SET selection=json_set(selection,'$[1].source','swapped')",
        [],
    )?;
    assert!(send(&mut room, ok.clone()).is_err());
    room.data
        .db
        .execute("UPDATE file_sets SET selection=?1", [old])?;
    send(&mut room, ok)?;
    send(
        &mut room,
        json!({"action":"publish_file","root":path,"task_id":id,"file_hash":v["fingerprint"]}),
    )?;
    let done = room.file_query(&query)?;
    let result = git.snapshots(&names, text(&done, "published"))?;
    assert_eq!(result[0]["source"], "one = 1\nβ two = 2\n");
    assert_eq!(
        result[1],
        json!({"base":done["published"],"kind":"preview","blob":set[1]["blob"],"mode":"100644","path":"test plan","source":"test me\n"})
    );
    assert_eq!(result[2]["source"], "navy\r\n");
    assert_eq!(result[2]["mode"], "100755");
    assert_eq!(git.head()?, base);
    assert_eq!(git.oid(&["write-tree"], None)?, initial);
    Ok(())
}

#[test]
#[ignore = "Measures actual Windows Git launches on a temporary checkout"]
fn project_read_cost() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (git, base) = linked_tree(dir.path().to_str().unwrap())?;
    let paths = [
        "src/B",
        "test plan",
        "src/a.rs",
        "also blue",
        "4",
        "5",
        "6",
        "7",
    ];
    // Independent reference mirrors the 0.5.3 three calls per path.
    let single = |p: &str| -> Result<V> {
        let record = git.line(&["ls-tree", "-z", &base, "--", p], None)?;
        let (meta, name) = record.strip_suffix('\0').unwrap().split_once('\t').unwrap();
        let mut parts = meta.split_whitespace();
        let mode = parts.next().unwrap();
        assert_eq!(parts.next(), Some("blob"));
        let blob = parts.next().unwrap();
        let size = git
            .line(&["cat-file", "-s", blob], None)?
            .parse::<usize>()?;
        let source = String::from_utf8(git.run(&["cat-file", "blob", blob], None)?)?;
        assert_eq!(source.len(), size);
        Ok(
            json!({"base":base,"path":name,"kind":"preview","mode":mode,"blob":blob,"source":source}),
        )
    };
    for n in [1, 3, 8] {
        let p = &paths[..n];
        let expected = git.snapshots(p, &base)?;
        let mut times = [vec![], vec![], vec![]];
        for i in 0..7 {
            for j in [2, i % 2, 1 - i % 2] {
                let start = std::time::Instant::now();
                let data = match j {
                    0 => p.iter().map(|v| single(v)).collect::<Result<Vec<V>>>()?,
                    1 => git.snapshots(p, &base)?,
                    _ => {
                        assert_eq!(git.head()?, base);
                        vec![]
                    }
                };
                times[j].push(start.elapsed().as_micros());
                if j != 2 {
                    assert_eq!(data, expected);
                }
            }
        }
        let med = times.clone().map(|mut t| {
            t.sort();
            t[3]
        });
        println!("files={n} median us legacy/batched/one rev-parse {med:?} raw {times:?}");
    }
    Ok(())
}
#[test]
fn multiple_folders_preserve_active_and_reject_stale_commands() -> Result<()> {
    let (tmp, mut r) = home();
    let first = tmp.path().join("folder one");
    let second = tmp.path().join("folder two");
    for dir in [&first, &second] {
        std::fs::create_dir(dir)?;
        control(&mut r, "repository", json!({"path":dir}))?;
    }
    let room_path = r.root.clone();
    drop(r);
    let mut r = Room::open(room_path, false)?;
    assert_eq!(Path::new(&r.repository()?), second);
    let old = json!({"room":r.id,"stream":r.stream,"op":"list","root":first});
    assert_eq!(r.file_query(&old).unwrap_err().to_string(), "Link changed");
    control(&mut r, "repository", json!({"path":first}))?;
    assert_eq!(Path::new(&r.repository()?), first);
    assert!(control(&mut r, "repository", json!({"path":first,"forget":true})).is_err());
    std::fs::remove_dir(&second)?;
    assert!(control(&mut r, "repository", json!({"path":second})).is_err());
    control(&mut r, "repository", json!({"path":second,"forget":true}))?;
    assert_eq!(Path::new(&r.repository()?), first);
    assert!(first.exists());
    Ok(())
}
#[test]
fn local_profile_is_explicit_and_receipts_must_match() -> Result<()> {
    let (_dir, mut room) = home();
    for (port, name) in [
        (80, "model"),
        (65536, "model"),
        (1234, ""),
        (1234, "bad\\model"),
    ] {
        assert!(
            control(
                &mut room,
                "add_member",
                json!({"engine":"local","name":"lab","model":name,"port":port})
            )
            .is_err()
        );
    }
    control(
        &mut room,
        "add_member",
        json!({"engine":"local","name":"lab","model":"org/model:1","port":12000}),
    )?;
    send(
        &mut room,
        json!({"action":"message","channel":"general","update":"@lab evaluate the sum"}),
    )?;
    assert!(claim(&mut room.data.db, 0)?.is_none());
    send(&mut room, json!({"action":"resume"}))?;
    let req = call(&mut room, 0, "local");
    assert_eq!(req["port"], 12000);
    assert_eq!(req["model"], "org/model:1");
    let mut answer = reply(&req, "answer", "");
    answer["reported_model"] = json!("other");
    assert!(finish(&mut room.data.db, text(&req, "key"), &answer).is_err());
    answer["reported_model"] = req["model"].clone();
    finish(&mut room.data.db, text(&req, "key"), &answer)?;
    assert!(claim(&mut room.data.db, 1)?.is_none());
    Ok(())
}
