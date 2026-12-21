#![cfg(feature = "desktop")]
use serde_json::{Value as V, json};
use zerocollab::workspace::Workspace;

#[test]
fn transport_preserves_task_revisions() {
    // Imported task records use epoch seconds as a version. A one-bit drift can
    // invalidate an otherwise current task or alias a different revision.
    let epoch = 1_798_000_000.0_f64.to_bits();
    for i in 0..65536 {
        let stamp = f64::from_bits(epoch + i);
        let message = stamp.to_string();
        let read: serde_json::Value = serde_json::from_str(&message).unwrap();
        assert_eq!(
            read.as_f64().unwrap().to_bits(),
            stamp.to_bits(),
            "round trip of {message}"
        );
    }
}

#[test]
fn upgrades_keep_the_existing_data_root() {
    let base = tempfile::tempdir().unwrap();
    assert_eq!(zerocollab::data_root(&base), base.path().join("ZeroCollab"));
    let previous = base.path().join("ZeroCollab-Native");
    std::fs::create_dir(&previous).unwrap();
    assert_eq!(zerocollab::data_root(&base), previous);
}

fn change(x: &mut Workspace, v: V) -> String {
    let r = x.revision().unwrap();
    x.apply(r, &v).unwrap()
}
fn refuse(x: &mut Workspace, v: V) {
    let before = x.snapshot().unwrap();
    let rev = x.revision().unwrap();
    assert!(x.apply(rev, &v).is_err());
    assert_eq!(before, x.snapshot().unwrap());
}
#[test]
fn rollback_concurrent_edit_stop_and_replay() {
    let root = tempfile::tempdir().unwrap();
    let p = root.path().join("trial.zcwork");
    let mut a = Workspace::open(&p).unwrap();
    let mut b = Workspace::open(&p).unwrap();
    let t = change(
        &mut a,
        json!({"action":"create","owner":"alice","title":"Verify claim","paths":["src/Room"]}),
    );
    assert!(
        b.apply(0, &json!({"action":"create","title":"stale"}))
            .is_err()
    );
    refuse(
        &mut b,
        json!({"action":"create","title":"overlap","owner":"bob","paths":["src\\room\\x.rs"]}),
    );
    refuse(
        &mut b,
        json!({"action":"create","title":"parent","owner":"bob","paths":["src"]}),
    );
    refuse(
        &mut b,
        json!({"action":"create","title":"escape","owner":"bob","paths":["src/../out"]}),
    );
    let s = change(
        &mut b,
        json!({"action":"create","title":"Publish","paths":["src/roommate"],"owner":"bob","depends_on":[t]}),
    );
    refuse(
        &mut a,
        json!({"action":"update","task_id":s,"status":"working"}),
    );
    refuse(
        &mut a,
        json!({"action":"update","task_id":t,"depends_on":[s]}),
    );
    change(
        &mut b,
        json!({"action":"update","task_id":t,"status":"working"}),
    );
    let old = a.acquire("alice", 60).unwrap().unwrap();
    assert!(b.acquire("alice", 60).unwrap().is_none());
    change(&mut b, json!({"action":"pause"}));
    assert!(a.acquire("alice", 60).unwrap().is_none());
    change(&mut b, json!({"action":"resume"}));
    let grant = b.acquire("alice", 60).unwrap().unwrap();
    assert!(a.deliver(&old, "late").is_err());
    a.deliver(&grant, "first reply").unwrap();
    assert!(b.deliver(&grant, "duplicate").is_err());
    let expected = b.snapshot().unwrap();
    drop(a);
    drop(b);
    let mut c = Workspace::open(&p).unwrap();
    assert_eq!(expected, c.snapshot().unwrap());
    assert_eq!(c.task_history(&t).unwrap()[0]["body"], "first reply");
    assert!(Workspace::open(&root.path().join("room.db")).is_err());
    assert!(!root.path().join("room.db").exists());
}

#[test]
fn local_updates_equal_fresh_reads() {
    use zerocollab::board::Board;
    fn read(db: &mut Workspace, base: i64) -> V {
        let mut packet = db.project_after(base).unwrap();
        packet["project_id"] = json!("local");
        packet["stream_id"] = json!("native");
        packet
    }
    fn compare(db: &mut Workspace, board: &mut Board, delta: bool) {
        let packet = read(db, board.revision);
        assert_eq!(packet.get("base").is_some(), delta);
        if delta {
            let mut bad = packet.clone();
            bad["local_event"]["id"] = json!(board.revision);
            let rev = board.revision;
            assert!(board.delta(bad).is_err());
            assert_eq!(board.revision, rev);
            board.delta(packet).unwrap();
        } else {
            board.reset(packet).unwrap();
        }
        let mut fresh = Board::default();
        fresh.reset(read(db, -1)).unwrap();
        assert_eq!(board.revision, fresh.revision);
        assert_eq!(board.paused, fresh.paused);
        assert_eq!(board.history, fresh.history);
        assert_eq!(board.all.len(), fresh.all.len());
        for (a, b) in board.lanes.iter().zip(&fresh.lanes) {
            assert!(a.iter().map(|c| &c.data).eq(b.iter().map(|c| &c.data)));
        }
    }
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("local.zcwork");
    let mut reader = Workspace::open(&path).unwrap();
    let mut writer = Workspace::open(&path).unwrap();
    let mut board = Board::default();
    board.reset(read(&mut reader, -1)).unwrap();
    let t = change(
        &mut writer,
        json!({"action":"create","owner":"alice","title":"Verify","paths":["src/main.rs"]}),
    );
    compare(&mut reader, &mut board, true);
    change(
        &mut writer,
        json!({"action":"create","owner":"kim","title":"Ship","depends_on":[t]}),
    );
    compare(&mut reader, &mut board, true);
    for cmd in [
        json!({"action":"delegate","task_id":t,"owner":"bob"}),
        json!({"action":"accept","task_id":t,"owner":"bob"}),
        json!({"action":"update","task_id":t,"status":"working"}),
    ] {
        change(&mut writer, cmd);
        compare(&mut reader, &mut board, true);
    }
    let grant = writer.acquire("bob", 60).unwrap().unwrap();
    compare(&mut reader, &mut board, false);
    writer.deliver(&grant, "confirmed").unwrap();
    compare(&mut reader, &mut board, true);
    for op in ["pause", "resume"] {
        change(&mut writer, json!({"action":op}));
        compare(&mut reader, &mut board, false);
    }
    for i in 0..102 {
        change(
            &mut writer,
            json!({"action":"message","update":i.to_string()}),
        );
    }
    compare(&mut reader, &mut board, false);
    change(&mut writer, json!({"action":"message","update":"last"}));
    compare(&mut reader, &mut board, true);
    assert_eq!(board.history.len(), 100);
}

/// Replay the actual installed lab run without touching the user's decision.
/// Point ZC_LAB_SAMPLE at a closed workspace on the machine with its artifacts.
#[test]
#[ignore = "requires a completed, closed lab run in the test VM"]
fn installed_lab_review() {
    use rusqlite::Connection;
    let path = std::path::PathBuf::from(std::env::var_os("ZC_LAB_SAMPLE").unwrap());
    assert!(path.is_file());
    assert!(!path.with_extension("zcwork-wal").exists());
    let temp = tempfile::tempdir().unwrap();
    let copy = temp.path().join("trial.zcwork");
    std::fs::copy(&path, &copy).unwrap();
    let cx = Connection::open(&copy).unwrap();
    let (id, hash): (String, String) = cx.query_row(
        "SELECT id,submitted FROM work WHERE owner='team' AND status='review' AND approved IS NULL ORDER BY changed DESC LIMIT 1",
        [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    let (event, original): (i64, String) = cx.query_row(
        "SELECT tr.event,tr.receipt FROM team_receipts tr JOIN history h ON tr.event=h.id WHERE h.task=?1 AND tr.step=6 ORDER BY tr.event DESC LIMIT 1",
        [&id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    let mut fake: V = serde_json::from_str(&original).unwrap();
    assert_eq!(fake["lab"]["summary"]["pass"], true);
    fake["lab"]["result"]["run"]["values"][0] = json!("1234567890");
    let mut db = Workspace::open(&copy).unwrap();
    let decision = json!({"task_id":id,"action":"approve","reviewer":"user","digest":hash,"update":"Disposable review replay"});
    let done = json!({"task_id":id,"action":"update","status":"done"});
    refuse(&mut db, done.clone());
    let set = |text: &str| {
        assert_eq!(
            cx.execute(
                "UPDATE team_receipts SET receipt=?1 WHERE event=?2",
                rusqlite::params![text, event]
            )
            .unwrap(),
            1
        );
    };
    set(&fake.to_string());
    refuse(&mut db, decision.clone());
    set(&original);
    let begin = std::time::Instant::now();
    let start = cycles();
    change(&mut db, decision);
    let cpu = cycles() - start;
    println!(
        "Verified six turns and exported files on a disposable copy in {:?}, {cpu} thread cycles",
        begin.elapsed()
    );
    set(&fake.to_string());
    refuse(&mut db, done.clone());
    set(&original);
    change(&mut db, done);
    drop(db);
    drop(cx);
    temp.close().unwrap();
}

// Manual release measurements. No pass/fail thresholds depend on the clock.
#[cfg(windows)]
fn cycles() -> u64 {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryThreadCycleTime(h: *mut std::ffi::c_void, n: *mut u64) -> i32;
        fn GetCurrentThread() -> *mut std::ffi::c_void;
    }
    let mut n = 0;
    // SAFETY: the pseudo handle is used on this same thread, with a live out parameter.
    assert_ne!(
        unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut n) },
        0
    );
    n
}
#[cfg(not(windows))]
fn cycles() -> u64 {
    0
}

fn measure<T>(what: &str, n: u64, mut op: impl FnMut() -> T) {
    let mut samples = Vec::new();
    for batch in 0..6 {
        let begin = std::time::Instant::now();
        let first = cycles();
        for _ in 0..n {
            std::hint::black_box(op());
        }
        let cpu = cycles() - first;
        let ns = begin.elapsed().as_nanos() as u64;
        if batch != 0 {
            samples.push((ns / n, cpu / n));
        }
    }
    println!("{what}\t{n}\t{samples:?}");
}
#[test]
#[ignore = "release comparison of the native chat ingestion step"]
fn chat_history_cost() {
    use zerocollab::live::Live;
    let rows=(1..=256).map(|i|json!({"id":i,"channel":"general","sender":"codex","text":"A checked answer with a short explanation."})).collect::<Vec<_>>();
    let mut times = [vec![], vec![], vec![]];
    for trial in 0..8 {
        for k in [2, trial % 2, 1 - trial % 2] {
            let mut batches = vec![rows.clone(); 64];
            let mut out = vec![Live::default(); 64];
            let start = std::time::Instant::now();
            let c = cycles();
            for (target, batch) in out.iter_mut().zip(batches.drain(..)) {
                match k {
                    0 => {
                        for row in batch {
                            target.chat(row);
                        }
                    }
                    1 => assert!(target.replace_history(batch)),
                    _ => target.messages = batch.into(),
                }
            }
            let used = cycles() - c;
            let ns = start.elapsed().as_nanos() / 64;
            for v in &out {
                assert_eq!(v.messages, rows);
            }
            if trial > 0 {
                times[k].push((ns, used / 64));
            }
        }
    }
    println!(
        "256 messages, 64 per batch, ns & cycles per snapshot (scan, ordered, move floor) {times:?}"
    );
}

#[ignore = "exclusive, optimized machine-local timing run"]
#[test]
fn costs() {
    use zerocollab::{board::Board, live::Live, protocol};
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("bench.zcwork");
    let mut w = Workspace::open(&path).unwrap();
    let mut revision = 0;
    let mut target = String::new();
    for num in 0..1000 {
        let cmd = json!({"action":"create","owner":format!("actor{num}"),"title":format!("Review sample {num}"),
            "next_action":"Repeat a blinded run","priority":(num%5)+1,"details":"Check a frozen result on the same inputs and inspect the trace."});
        target = w.apply(revision, &cmd).unwrap();
        revision += 1;
    }
    let mut state = w.snapshot().unwrap();
    assert_eq!(state["tasks"].as_array().unwrap().len(), 1000);
    state["stream_id"] = json!("stream");
    state["project_id"] = json!("local");
    let mut board = Board::default();
    board.reset(state.clone()).unwrap();
    measure("empty", 50_000, || std::hint::black_box(1));
    measure("revision", 200, || w.revision().unwrap());
    measure("workspace_open", 5, || Workspace::open(&path).unwrap());
    measure("workspace_full_1k", 6, || w.snapshot().unwrap());
    assert_eq!(
        w.project_after(revision - 1).unwrap()["upsert"]["tasks"][0]["id"],
        target
    );
    measure("workspace_one_1k", 200, || {
        w.project_after(revision - 1).unwrap()
    });
    measure("clone_1k", 8, || state.clone());
    measure("reset_including_clone_1k", 8, || {
        board.reset(state.clone()).unwrap()
    });
    let mut query = true;
    measure("search_1k", 150, || {
        query = !query;
        board.set_filter(if query { "sample 777" } else { "blinded" });
    });
    board.set_filter("");
    measure("single_delta_1k", 180, || {
        let rev = board.revision;
        let packet = json!({"stream_id":"stream","project_id":"local","rev":rev+1,"base":rev,
            "upsert":{"tasks":[{"id":target,"title":"Inspect","owner":"actor999","status":if rev%2==0{"working"}else{"review"}}]}});
        board.delta(packet).unwrap();
    });
    assert_eq!(board.all.len(), 1000);
    let input = json!({"action":"update","task_id":target,"update":"Review check"});
    measure("durable_update_1k", 12, || {
        let v = w.apply(revision, &input).unwrap();
        revision += 1;
        v
    });
    assert_eq!(revision, w.revision().unwrap());
    measure("trail_64", 100, || w.task_history(&target).unwrap());
    let mut live = Live::default();
    let mut end = 0;
    measure("speech_chunk", 1000, || {
        end += 4;
        assert!(live.say(
            &json!({"run":"r","agent":"a","message":"m","end":end,"text":"𐐀abc"}),
            false
        ));
    });
    assert_eq!(live.speech[0].end, end);
    let spec: V = serde_json::from_str(include_str!("../src/tools.json")).unwrap();
    for tool in spec["tools"].as_array().unwrap() {
        let name = tool["name"].as_str().unwrap();
        let mut args = json!({});
        for key in tool["inputSchema"]["required"]
            .as_array()
            .into_iter()
            .flatten()
        {
            args[key.as_str().unwrap()] = json!("value")
        }
        measure(name, 1000, || {
            protocol::arguments(name, args.clone()).unwrap()
        });
    }
}

#[test]
fn quoted_receipt_does_not_create_a_team_run() {
    let root = tempfile::tempdir().unwrap();
    let mut db = Workspace::open(&root.path().join("review.zcwork")).unwrap();
    let id = change(&mut db, json!({"action":"create","owner":"team","title":"Read the example"}));
    change(&mut db, json!({"action":"update","task_id":id,"status":"working"}));
    change(&mut db, json!({"action":"submit","task_id":id,"reviewer":"user","update":"Example\nReceipt 001"}));
    let digest = db.snapshot().unwrap()["tasks"][0]["submitted"].clone();
    change(&mut db, json!({"action":"approve","task_id":id,"reviewer":"user","digest":digest,"update":"Verified"}));
    change(&mut db, json!({"action":"update","task_id":id,"status":"done"}));
    assert_eq!(db.snapshot().unwrap()["tasks"][0]["status"], "done");
}

#[test]
fn altered_history_cannot_be_approved_or_closed() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("review.zcwork");
    let mut db = Workspace::open(&path).unwrap();
    let t = change(
        &mut db,
        json!({"action":"create","owner":"anne","title":"Receipt"}),
    );
    refuse(
        &mut db,
        json!({"action":"delegate","task_id":t,"owner":"Anne"}),
    );
    change(
        &mut db,
        json!({"action":"update","task_id":t,"status":"working"}),
    );
    change(
        &mut db,
        json!({"action":"submit","task_id":t,"reviewer":"user","update":"verified bytes"}),
    );
    let row = db.project_after(2).unwrap()["upsert"]["tasks"][0].take();
    assert_eq!(row["evidence"], "verified bytes");
    let review = json!({"action":"approve","task_id":t,"reviewer":"user","digest":row["submitted"],"update":"accepted"});
    // Simulate damage to the note, leaving the version and stored digest intact.
    let damage = rusqlite::Connection::open(&path).unwrap();
    let write = |value: &str| {
        assert_eq!(
            damage
                .execute("UPDATE history SET body=?1 WHERE kind='submit'", [value])
                .unwrap(),
            1
        )
    };
    write("unverified bytes");
    assert!(db.snapshot().unwrap()["tasks"][0]["evidence"].is_null());
    refuse(&mut db, review.clone());
    write("verified bytes");
    change(&mut db, review);
    write("unverified bytes");
    refuse(
        &mut db,
        json!({"action":"update","task_id":t,"status":"done"}),
    );
}
#[test]
fn human_gate_and_evidence_identity() {
    let root = tempfile::tempdir().unwrap();
    let mut a = Workspace::open(&root.path().join("a.zcwork")).unwrap();
    let t = change(
        &mut a,
        json!({"action":"create","owner":"alpha","title":"Inspect"}),
    );
    let t2 = change(
        &mut a,
        json!({"action":"create","owner":"Alpha","title":"Inspect another"}),
    );
    change(
        &mut a,
        json!({"action":"update","task_id":t,"status":"working"}),
    );
    refuse(
        &mut a,
        json!({"action":"update","task_id":t2,"status":"working"}),
    );
    let done = json!({"action":"update","task_id":t,"status":"done"});
    refuse(&mut a, done.clone());
    refuse(
        &mut a,
        json!({"action":"submit","task_id":t,"reviewer":"Alpha","update":"self review"}),
    );
    change(
        &mut a,
        json!({"action":"submit","task_id":t,"reviewer":"user","update":"Receipt #10"}),
    );
    let v = a.snapshot().unwrap();
    let digest = v["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|z| z["id"] == t)
        .unwrap()["submitted"]
        .clone();
    refuse(
        &mut a,
        json!({"action":"approve","task_id":t,"digest":"bad","reviewer":"user","update":"stale"}),
    );
    refuse(
        &mut a,
        json!({"action":"update","task_id":t,"paths":["other"]}),
    );
    refuse(&mut a, done.clone());
    change(
        &mut a,
        json!({"action":"approve","task_id":t,"reviewer":"user","update":"verified","digest":digest}),
    );
    change(&mut a, done);
    change(
        &mut a,
        json!({"action":"delegate","task_id":t2,"owner":"beta"}),
    );
    let v = a.snapshot().unwrap();
    assert!(
        v["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["owner"] == "Alpha" && t["recipient"] == "beta")
    );
    refuse(
        &mut a,
        json!({"action":"accept","task_id":t2,"owner":"gamma"}),
    );
    change(
        &mut a,
        json!({"action":"accept","task_id":t2,"owner":"beta"}),
    );
}
#[test]
fn team_handoff_is_explicit_and_isolated_from_the_answer() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("handoff.json");
    let data = json!({"reply_to":"start","next":"opus","ask":"Inspect the source"});
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_zc-room-mcp"))
        .env("ZEROCOLLAB_TURN", "a".repeat(32))
        .env("ZEROCOLLAB_HANDOFF", &path)
        .args(["--call","team_handoff",&data.to_string()])
        .output()?;
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let saved: V = serde_json::from_slice(&std::fs::read(&path)?)?;
    assert_eq!(saved, json!({"key":"a".repeat(32),"report":data}));
    Ok(())
}

#[test]
fn local_worker_uses_only_the_selected_loopback_model() -> anyhow::Result<()> {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        process::{Command, Stdio},
        time::Duration,
    };
    for model in ["lab-v1", "wrong"] {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let mut child = Command::new(env!("CARGO_BIN_EXE_zc-provider"))
            .arg("--local-chat")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let frame = json!({"provider":"local","model":"lab-v1","version":2,"key":"a".repeat(32),"prompt":"ZeroCollab team\nNative room. Return 7","port":port});
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&serde_json::to_vec(&frame)?)?;
        listener.set_nonblocking(true)?;
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut socket = loop {
            if let Ok((s, addr)) = listener.accept() {
                assert!(addr.ip().is_loopback());
                break s;
            }
            if child.try_wait()?.is_some() || std::time::Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                anyhow::bail!("Worker failed to connect");
            }
            std::thread::park_timeout(Duration::from_millis(12));
        };
        socket.set_nonblocking(false)?;
        socket.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut input = BufReader::new(&socket);
        let mut lines = (&mut input).lines();
        assert_eq!(lines.next().unwrap()?, "POST /v1/chat/completions HTTP/1.1");
        let mut len = 0;
        for raw in lines {
            let line = raw?.to_ascii_lowercase();
            assert!(!line.starts_with("authorization:"));
            if let Some(v) = line.strip_prefix("content-length:") {
                len = v.trim().parse::<usize>()?;
            }
            if line.is_empty() {
                break;
            }
        }
        assert!((1..=4096).contains(&len));
        let mut body = vec![0; len];
        input.read_exact(&mut body)?;
        let mut sent: V = serde_json::from_slice(&body)?;
        let tools = sent.as_object_mut().unwrap().remove("tools").unwrap();
        assert_eq!(tools[0]["function"]["name"], "run_command");
        assert_eq!(
            tools[0]["function"]["parameters"]["required"],
            json!(["command"])
        );
        assert_eq!(
            sent,
            json!({"model":"lab-v1","stream":false,"messages":[{"role":"user","content":frame["prompt"]}]})
        );
        let answer=json!({"id":"sample","model":model,"choices":[{"message":{"role":"assistant","content":json!({"decision":"answer","accept":true,"to":"","text":"seven"}).to_string()},"finish_reason":"stop"}]}).to_string();
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            answer.len(),
            answer
        )?;
        drop(socket);
        let out = child.wait_with_output()?;
        assert!(out.status.success());
        let result: V = serde_json::from_slice(&out.stdout)?;
        if model == "wrong" {
            assert!(result["error"].as_str().unwrap().contains("different"));
        } else {
            assert_eq!(result["reported_model"], model);
            let message = json!({"decision":"answer","accept":true,"to":"","text":"seven"}).to_string();
            assert_eq!(result["response"], message);
            assert_eq!(result["report"], json!({"decision":"note","text":message}));
        }
    }
    Ok(())
}
