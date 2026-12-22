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

fn build_legacy_fixture(
    data_root: &Path,
    slug: &str,
    session_id: &str,
    decision_count: usize,
    expected_archived_scalar: i64,
    archived_rows: usize,
) -> Result<PathBuf> {
    let projects_dir = data_root.join("projects");
    let proj_dir = projects_dir.join(slug);
    std::fs::create_dir_all(&proj_dir)?;

    // 1. Legacy room.db with section, rec, meta tables.
    let db = Connection::open(proj_dir.join("room.db"))?;
    db.execute_batch(
        "CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT);
         CREATE TABLE section(name TEXT PRIMARY KEY);
         CREATE TABLE rec(ord INTEGER, section TEXT, doc TEXT);",
    )?;
    db.execute("INSERT INTO meta VALUES('version','pre-rust-0.9')", [])?;

    let active_tasks = [
        json!({
            "id": format!("{slug}-t1"),
            "title": format!("{slug} working task"),
            "owner": "@codex",
            "status": "working",
            "details": "Active pre-Rust task must not auto-start jobs",
            "next_action": "Continue verification",
            "priority": 1,
            "updated": 1700001000.0,
            "labels": ["backend", "audit"],
            "paths": ["src/room.rs", "named-reservation:gpu-lock"],
            "updates": [{"by": "codex", "text": "Initial benchmark logged", "time": 1700000900.0}]
        }),
        json!({
            "id": format!("{slug}-t2"),
            "title": format!("{slug} review task"),
            "owner": "opus",
            "status": "review",
            "details": "Awaiting review without auto-approval",
            "priority": 2,
            "updated": 1700001100.0,
            "depends_on": [format!("{slug}-t1")]
        }),
    ];
    let mut ord = 1i64;
    for t in &active_tasks {
        db.execute(
            "INSERT INTO rec(ord,section,doc) VALUES(?1,'tasks',?2)",
            params![ord, t.to_string()],
        )?;
        ord += 1;
    }
    db.execute(
        "INSERT INTO rec(ord,section,doc) VALUES(?1,'spec',?2)",
        params![
            ord,
            json!({"text": format!("{slug} architecture spec"), "by": "user", "time": 1700000100.0})
                .to_string()
        ],
    )?;
    ord += 1;
    db.execute(
        "INSERT INTO rec(ord,section,doc) VALUES(?1,'notes',?2)",
        params![
            ord,
            json!({"text": format!("{slug} historical lab note"), "by": "gemini", "time": 1700000200.0})
                .to_string()
        ],
    )?;
    ord += 1;
    db.execute(
        "INSERT INTO rec(ord,section,doc) VALUES(?1,'reviews',?2)",
        params![
            ord,
            json!({"task_id": format!("{slug}-t2"), "requested_by": "opus", "reviewer": "gemini", "request": "Check parser", "status": "pending", "time": 1700001200.0})
                .to_string()
        ],
    )?;
    ord += 1;
    db.execute(
        "INSERT INTO rec(ord,section,doc) VALUES(?1,'archived_tasks',?2)",
        params![ord, expected_archived_scalar.to_string()],
    )?;
    drop(db);

    // 2. decisions.json with >40 closed decisions in chronological order.
    let decisions: Vec<V> = (1..=decision_count)
        .map(|i| {
            json!({
                "id": format!("{slug}-dec-{i:03}"),
                "status": "closed",
                "by": if i % 2 == 0 { "opus" } else { "codex" },
                "text": format!("Decision #{i:03} for {slug}"),
                "result": format!("Outcome #{i:03}"),
                "time": 1700002000.0 + (i as f64)
            })
        })
        .collect();
    std::fs::write(
        proj_dir.join("decisions.json"),
        serde_json::to_vec(&decisions)?,
    )?;

    // 3. tasks-archive.jsonl with archived done tasks.
    let mut archive_buf = String::new();
    for i in 1..=archived_rows {
        let row = json!({
            "id": format!("{slug}-arch-{i}"),
            "title": format!("{slug} archived task {i}"),
            "owner": "gemini",
            "status": "completed",
            "details": format!("Archived detail {i}"),
            "updated": 1700000000.0 + (i as f64)
        });
        archive_buf.push_str(&row.to_string());
        archive_buf.push('\n');
    }
    std::fs::write(proj_dir.join("tasks-archive.jsonl"), archive_buf)?;

    // 4. agents.json with credentials/secrets that must NOT leak into options.
    let agents = json!({
        "codex": {
            "template": "codex",
            "name": "Codex Lead",
            "core": "Lead engineer",
            "model": "gpt-6.3-astra",
            "effort": "xhigh",
            "api_key": "sk-FAKE-DO-NOT-IMPORT-CODEX",
            "auth_token": "tok-FAKE-CODEX",
            "env_account": true
        },
        "opus": {
            "template": "claude",
            "name": "Opus Reviewer",
            "core": "Independent reviewer",
            "model": "claude-opus-5-5",
            "effort": "high",
            "api_key": "sk-ant-FAKE-DO-NOT-IMPORT-OPUS"
        },
        "mystery": {
            "template": "unsupported-engine",
            "name": "Legacy Bot",
            "api_key": "sk-FAKE-MYSTERY"
        }
    });
    std::fs::write(proj_dir.join("agents.json"), serde_json::to_vec(&agents)?)?;

    // 5. project.json tying this project to its session ID in the shared log.
    std::fs::write(
        proj_dir.join("project.json"),
        serde_json::to_vec(&json!({"name": slug, "sessions": [session_id]}))?,
    )?;

    Ok(proj_dir)
}

#[test]
fn legacy_import_preserves_55_closed_decisions_pagination_safety_and_multi_project_isolation()
-> Result<()> {
    let dir = temp_room_dir()?;
    let legacy_data = dir.path().join("legacy_data");
    std::fs::create_dir_all(&legacy_data)?;

    // Shared legacy message store containing messages for BOTH alpha and beta.
    let shared_log = [
        json!({"sender": "user", "channel": "sess-alpha", "text": "Alpha kickoff message"}),
        json!({"sender": "codex", "channel": "sess-alpha", "text": "Alpha response message"}),
        json!({"sender": "user", "channel": "sess-beta", "text": "Beta secret message"}),
    ];
    let mut log_str = String::new();
    for entry in &shared_log {
        log_str.push_str(&entry.to_string());
        log_str.push('\n');
    }
    std::fs::write(legacy_data.join("zerocollab_log.jsonl"), log_str)?;

    let alpha_dir = build_legacy_fixture(&legacy_data, "alpha", "sess-alpha", 55, 3, 3)?;
    let beta_dir = build_legacy_fixture(&legacy_data, "beta", "sess-beta", 12, 5, 2)?;

    let mut room = Room::open(dir.path().join("Studio"), true)?;
    // Room starts paused and empty -> import Alpha into Project A ("home").
    send_ctrl(
        &mut room,
        "import_legacy",
        json!({"path": alpha_dir.to_str().unwrap()}),
    )?;

    // 1. Verify NO auto-created jobs, NO auto-approvals, NO leaked credentials in options.
    let job_count: i64 = room
        .data
        .db
        .query_row("SELECT count(*) FROM jobs", [], |r| r.get(0))?;
    assert_eq!(job_count, 0, "legacy import must never auto-create runnable jobs");

    let approved_count: i64 = room.data.db.query_row(
        "SELECT count(*) FROM work WHERE approved IS NOT NULL",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(approved_count, 0, "legacy import must never auto-approve tasks");

    let options_raw: String = room
        .data
        .db
        .query_row("SELECT value FROM options WHERE id=1", [], |r| r.get(0))?;
    for secret in [
        "sk-FAKE-DO-NOT-IMPORT-CODEX",
        "tok-FAKE-CODEX",
        "sk-ant-FAKE-DO-NOT-IMPORT-OPUS",
        "sk-FAKE-MYSTERY",
    ] {
        assert!(
            !options_raw.contains(secret),
            "legacy import leaked credential {secret} into options"
        );
    }

    // 2. Verify archived tasks matched expected scalar 3 with zero mismatch notice.
    let archived_count: i64 = room
        .data
        .db
        .query_row("SELECT count(*) FROM archived_cards", [], |r| r.get(0))?;
    assert_eq!(archived_count, 3);
    let archive_mismatch: i64 = room.data.db.query_row(
        "SELECT count(*) FROM history WHERE kind='import_notice' AND body LIKE 'Restored % archived tasks%'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(archive_mismatch, 0);

    // 3. Verify named reservation preserved as historical evidence without becoming a file path.
    let scope_evidence: String = room.data.db.query_row(
        "SELECT body FROM history WHERE task='alpha-t1' AND kind='imported_scope'",
        [],
        |r| r.get(0),
    )?;
    assert!(scope_evidence.contains("named-reservation:gpu-lock"));

    // 4. Verify shared message log filtered strictly to Alpha's session (zero Beta leak).
    let alpha_posts: Vec<String> = room
        .data
        .db
        .prepare("SELECT body FROM posts ORDER BY id")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    assert_eq!(alpha_posts.len(), 2);
    assert!(alpha_posts.iter().any(|p| p.contains("Alpha kickoff")));
    assert!(
        !alpha_posts.iter().any(|p| p.contains("Beta secret")),
        "shared message log must not leak Beta messages into Alpha"
    );

    // 5. Verify ALL 55 closed decisions (>40!) are retrievable oldest-to-newest via room_read pagination.
    let workdir = dir.path().join("alpha_work");
    std::fs::create_dir_all(&workdir)?;
    send_ctrl(
        &mut room,
        "repository",
        json!({"path": workdir.to_str().unwrap()}),
    )?;
    send_ctrl(
        &mut room,
        "goal",
        json!({"action":"start","folder":workdir.to_str().unwrap(),"owner":"codex","text":"Audit imported decisions","max_rounds":3}),
    )?;
    send_cmd(&mut room, json!({"action":"resume"}))?;
    let frame = scheduler::claim_for(&mut room.data.db, 0, Some(workdir.to_str().unwrap()))?
        .context("claim turn to read imported decisions")?;
    let db_path = room.data.db.path().unwrap().to_owned();
    let key = text(&frame, "key").to_owned();

    let mut collected = Vec::new();
    for (offset, expected_len) in [(0u64, 20usize), (20, 20), (40, 15)] {
        let page = agent::call(
            Path::new(&db_path),
            &key,
            "room_read",
            &json!({"section": "decision", "offset": offset, "limit": 20}),
        )?;
        assert_eq!(page["total"], 55, "all 55 closed decisions must be preserved");
        assert_eq!(page["offset"], offset);
        let items = page["items"].as_array().context("items array")?;
        assert_eq!(items.len(), expected_len);
        for item in items {
            collected.push(text(item, "text").to_owned());
        }
    }
    assert_eq!(collected.len(), 55);
    for (idx, body) in collected.iter().enumerate() {
        let needle = format!("Decision #{:03} for alpha", idx + 1);
        assert!(
            body.contains(&needle),
            "decision index {idx} expected chronological '{needle}', got: {body}"
        );
    }

    // Verify imported legacy notes are readable via room_read section="memory".
    let mem = agent::call(
        Path::new(&db_path),
        &key,
        "room_read",
        &json!({"section": "memory"}),
    )?;
    assert_eq!(mem["total"], 1);
    assert!(
        text(&mem["items"][0], "text").contains("alpha historical lab note"),
        "legacy notes must remain readable via room_read memory section"
    );

    // Pause before switching projects.
    send_cmd(&mut room, json!({"action":"pause"}))?;

    // 6. Multi-project isolation: create Project B ("Beta"), switch to it, import Beta
    // (which has archived count mismatch 2 of 5), verify Beta notice + zero leak back into Alpha.
    send_ctrl(&mut room, "project_add", json!({"name": "Beta"}))?;
    let beta_id: String = room.catalog.db.query_row(
        "SELECT id FROM projects WHERE name='Beta'",
        [],
        |r| r.get(0),
    )?;
    send_ctrl(&mut room, "project_switch", json!({"id": beta_id}))?;
    send_ctrl(
        &mut room,
        "import_legacy",
        json!({"path": beta_dir.to_str().unwrap()}),
    )?;

    let beta_decisions: i64 = room.data.db.query_row(
        "SELECT count(*) FROM records WHERE kind='decision'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(beta_decisions, 12);

    let beta_posts: Vec<String> = room
        .data
        .db
        .prepare("SELECT body FROM posts ORDER BY id")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    assert_eq!(beta_posts, vec!["Beta secret message".to_owned()]);

    let mismatch_notice: String = room.data.db.query_row(
        "SELECT body FROM history WHERE kind='import_notice' AND body LIKE 'Restored % archived tasks%'",
        [],
        |r| r.get(0),
    )?;
    assert!(
        mismatch_notice.contains("Restored 2 of 5 archived tasks"),
        "expected archived-count mismatch notice, got: {mismatch_notice}"
    );

    // Switch back to Project A ("home") and confirm Alpha data is completely untouched.
    send_ctrl(&mut room, "project_switch", json!({"id": "home"}))?;
    let alpha_decisions_after: i64 = room.data.db.query_row(
        "SELECT count(*) FROM records WHERE kind='decision'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(alpha_decisions_after, 55);
    let alpha_has_beta: bool = room.data.db.query_row(
        "SELECT EXISTS(SELECT 1 FROM work WHERE id LIKE 'beta-%')",
        [],
        |r| r.get(0),
    )?;
    assert!(!alpha_has_beta, "Beta import must never leak into Project A");
    Ok(())
}

#[test]
fn legacy_import_preserves_typed_notes_in_records_and_management_view() -> Result<()> {
    let dir = temp_room_dir()?;
    let proj_dir = dir.path().join("typed_notes_legacy");
    std::fs::create_dir_all(&proj_dir)?;
    let db = Connection::open(proj_dir.join("room.db"))?;
    db.execute_batch(
        "CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT);
         CREATE TABLE section(name TEXT PRIMARY KEY);
         CREATE TABLE rec(ord INTEGER, section TEXT, doc TEXT);",
    )?;
    for (ord, (kind, text)) in [
        ("progress", "Phase 1 benchmark complete"),
        ("handoff", "Handed off parser audit to Opus"),
        ("blocker", "Waiting on GPU driver"),
        ("reference", "See paper section 4.2"),
        ("", "Unclassified durable note"),
    ]
    .iter()
    .enumerate()
    {
        let doc = if kind.is_empty() {
            json!({"text": text, "by": "codex", "time": 1700003000.0 + ord as f64})
        } else {
            json!({"kind": kind, "text": text, "by": "codex", "time": 1700003000.0 + ord as f64})
        };
        db.execute(
            "INSERT INTO rec(ord,section,doc) VALUES(?1,'notes',?2)",
            params![(ord + 1) as i64, doc.to_string()],
        )?;
    }
    drop(db);

    let mut room = Room::open(dir.path().join("StudioNotes"), true)?;
    send_ctrl(
        &mut room,
        "import_legacy",
        json!({"path": proj_dir.to_str().unwrap()}),
    )?;

    let mgmt = std::cell::RefCell::new(None);
    room.present(
        &|msg| {
            if msg["type"] == "management" {
                *mgmt.borrow_mut() = Some(msg["data"].clone());
            }
            Ok(())
        },
        json!({"connected": false}),
    )?;
    let records = mgmt
        .into_inner()
        .context("management message")?["records"]
        .as_array()
        .context("records array")?
        .clone();
    assert_eq!(records.len(), 5, "all 5 pre-Rust typed notes must be visible in management records");
    for expected in ["progress", "handoff", "blocker", "reference", "memory"] {
        assert!(
            records.iter().any(|r| r["kind"] == expected),
            "expected imported note kind '{expected}' in management records"
        );
    }
    Ok(())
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
    // The retry is told what the cut-off attempt already did.
    let retry_prompt = text(&f3, "prompt");
    assert!(
        retry_prompt.contains("Recorded actions: room_turn")
            && retry_prompt.contains("never repeat a completed action"),
        "retry lost the interrupted attempt's actions"
    );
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

fn snapshot_state(room: &mut Room) -> Result<V> {
    let captured = std::cell::RefCell::new(None);
    room.present(
        &|msg| {
            if msg["type"] == "project_state" {
                *captured.borrow_mut() = Some(msg["data"].clone());
            }
            Ok(())
        },
        json!({"connected": false}),
    )?;
    captured.into_inner().context("missing project_state")
}

#[test]
fn base3_single_flight_failure_preserves_concurrent_sibling_flight() -> Result<()> {
    let (dir, mut room) = open_room();
    let workdir = dir.path().join("project_a");
    std::fs::create_dir_all(&workdir)?;
    let folder = workdir.to_str().unwrap().to_owned();
    let goal = start_goal(&mut room, &folder, "Parallel fault isolation check", 6)?;

    // Claim turn 1 (codex) and delegate 2 parallel subtasks to gemini and opus.
    let f0 = scheduler::claim_for(&mut room.data.db, 0, Some(&folder))?
        .context("claim goal turn")?;
    let db_path = room.data.db.path().unwrap().to_owned();
    agent::call(
        Path::new(&db_path),
        text(&f0, "key"),
        "room_turn",
        &json!({
            "action": "delegate",
            "tasks": [
                {"to": "gemini", "title": "Subtask A", "details": "Check part A"},
                {"to": "opus", "title": "Subtask B", "details": "Check part B"}
            ]
        }),
    )?;
    scheduler::finish(&mut room.data.db, text(&f0, "key"), &raw_reply(&f0, "Delegated A and B"))?;

    // Claim both parallel child turns.
    let fa = scheduler::claim_for(&mut room.data.db, 1, Some(&folder))?
        .context("claim subtask A")?;
    let fb = scheduler::claim_for(&mut room.data.db, 2, Some(&folder))?
        .context("claim subtask B")?;
    let key_a = text(&fa, "key").to_owned();
    let key_b = text(&fb, "key").to_owned();
    let task_a: String = room
        .data
        .db
        .query_row("SELECT task FROM jobs WHERE token=?1", [&key_a], |r| r.get(0))?;
    let task_b: String = room
        .data
        .db
        .query_row("SELECT task FROM jobs WHERE token=?1", [&key_b], |r| r.get(0))?;
    assert_ne!(task_a, task_b);
    assert_ne!(task_a, goal);

    // Stage valid finish on sibling B.
    agent::call(
        Path::new(&db_path),
        &key_b,
        "room_turn",
        &json!({"action": "finish"}),
    )?;

    // Build two in-flight entries in LocalTeam: Flight A fails immediately,
    // Flight B is still running during tick 1, then succeeds on tick 2.
    let (tx_a, rx_a) = mpsc::sync_channel(1);
    let (_utx_a, tools_a) = mpsc::channel();
    let (tx_b, rx_b) = mpsc::sync_channel(1);
    let (_utx_b, tools_b) = mpsc::channel();

    tx_a.send(Err(anyhow::anyhow!("Simulated crash in flight A")))?;

    let mut team = LocalTeam {
        folder: Some(folder.clone()),
        active: vec![
            Flight {
                key: key_a.clone(),
                stop: Arc::new(AtomicBool::new(false)),
                rx: rx_a,
                tools: tools_a,
                pending_events: std::cell::RefCell::new(Vec::new()),
                received: None,
                started: std::time::Instant::now(),
                timeout: Duration::from_secs(60),
            },
            Flight {
                key: key_b.clone(),
                stop: Arc::new(AtomicBool::new(false)),
                rx: rx_b,
                tools: tools_b,
                pending_events: std::cell::RefCell::new(Vec::new()),
                received: None,
                started: std::time::Instant::now(),
                timeout: Duration::from_secs(60),
            },
        ],
        used: 3,
        standby: true,
        next_poll: std::time::Instant::now(),
    };

    // Tick 1: Flight A fails and transitions to queued retry; Flight B stays active & running!
    let done1 = team.tick(&mut room)?;
    assert!(!done1);
    assert_eq!(team.active.len(), 1, "sibling Flight B must remain active");
    assert_eq!(team.active[0].key, key_b);
    assert!(
        !team.active[0].stop.load(Ordering::Acquire),
        "sibling Flight B cancellation flag must stay false"
    );
    let state_a: String = room
        .data
        .db
        .query_row("SELECT state FROM jobs WHERE task=?1", [&task_a], |r| r.get(0))?;
    let state_b: String = room
        .data
        .db
        .query_row("SELECT state FROM jobs WHERE task=?1", [&task_b], |r| r.get(0))?;
    assert_eq!(state_a, "queued", "failed Flight A should queue for retry");
    assert_eq!(state_b, "running", "sibling Flight B must stay running");

    // Tick 2: Deliver Flight B's valid reply; it commits cleanly to receipts.
    tx_b.send(Ok(raw_reply(&fb, "Completed subtask B cleanly")))?;
    team.next_poll = std::time::Instant::now();
    let _ = team.tick(&mut room)?;
    let receipt_count_b: i64 = room.data.db.query_row(
        "SELECT count(*) FROM receipts WHERE task=?1",
        [&task_b],
        |r| r.get(0),
    )?;
    assert_eq!(
        receipt_count_b, 1,
        "sibling Flight B must commit its receipt despite Flight A failure"
    );
    Ok(())
}

#[test]
fn arbitrary_non_keyword_failure_retries_with_bounded_exponential_backoff() -> Result<()> {
    let (dir, mut room) = open_room();
    let workdir = dir.path().join("project_backoff");
    std::fs::create_dir_all(&workdir)?;
    let folder = workdir.to_str().unwrap().to_owned();
    let goal = start_goal(&mut room, &folder, "Backoff check", 5)?;

    let messages = [
        "Unhandled provider exit 42: unexpected EOF",
        "HTTP 401 unauthorized key rejected",
        "Rate limit 429 from upstream gateway",
        "Unknown error string without any keyword",
        "Transport pipe broken mid-stream",
        "Socket reset by peer",
        "Transient timeout in child",
        "Provider process killed by signal 9",
        "Ninth failure caps backoff at 1280s",
        "Tenth failure remains capped at 1280s",
    ];
    let expected_delays = [10, 20, 40, 80, 160, 320, 640, 1280, 1280, 1280];

    for (idx, (msg, expected)) in messages.iter().zip(expected_delays.iter()).enumerate() {
        // Force due=0 so claim_for claims immediately without sleeping.
        room.data
            .db
            .execute("UPDATE jobs SET due=0 WHERE task=?1", [&goal])?;
        let frame = scheduler::claim_for(&mut room.data.db, idx as u64, Some(&folder))?
            .with_context(|| format!("claim attempt {}", idx + 1))?;
        scheduler::failure(&mut room.data.db, text(&frame, "key"), msg)?;

        let (state, info_raw, hist_body): (String, String, String) = room.data.db.query_row(
            "SELECT j.state, j.info, (SELECT body FROM history WHERE task=j.task AND kind='retry' ORDER BY id DESC LIMIT 1)
             FROM jobs j WHERE j.task=?1",
            [&goal],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let info: V = serde_json::from_str(&info_raw)?;
        assert_eq!(state, "queued", "attempt {} must retry, never hard-fail", idx + 1);
        assert_eq!(info["failures"], (idx + 1) as u64);
        assert!(
            hist_body.contains(&format!("retry in {expected}s")),
            "attempt {} expected backoff {expected}s, got: {hist_body}",
            idx + 1
        );
        assert!(
            text(&info, "recovery").contains(msg),
            "recovery note must carry diagnostic evidence"
        );
    }
    Ok(())
}

#[test]
fn stashed_reply_recovers_once_on_restart_and_invalid_stash_retries() -> Result<()> {
    // Part A: valid stashed reply commits exactly once on Room::open.
    let dir = temp_room_dir()?;
    let root = dir.path().join("StudioA");
    let workdir = dir.path().join("work_a");
    std::fs::create_dir_all(&workdir)?;
    let folder = workdir.to_str().unwrap().to_owned();
    let goal;
    {
        let mut room = Room::open(root.clone(), true)?;
        goal = start_goal(&mut room, &folder, "Crash recovery test A", 5)?;
        let frame = scheduler::claim_for(&mut room.data.db, 0, Some(&folder))?
            .context("claim turn")?;
        let db_path = room.data.db.path().unwrap().to_owned();
        agent::call(
            Path::new(&db_path),
            text(&frame, "key"),
            "room_turn",
            &json!({"action": "finish"}),
        )?;
        scheduler::stash_reply(
            &room.data.db,
            text(&frame, "key"),
            &raw_reply(&frame, "Finished right before crash"),
        )?;
        // Drop room WITHOUT calling scheduler::finish!
    }

    // Reopen twice: receipt must commit once and remain idempotent.
    for reopen in 1..=2 {
        let room = Room::open(root.clone(), false)?;
        let receipts: i64 = room.data.db.query_row(
            "SELECT count(*) FROM receipts WHERE task=?1",
            [&goal],
            |r| r.get(0),
        )?;
        assert_eq!(receipts, 1, "reopen {reopen}: stashed reply must commit once");
        let status: String = room
            .data
            .db
            .query_row("SELECT status FROM work WHERE id=?1", [&goal], |r| r.get(0))?;
        assert_eq!(status, "review");
    }

    // Part B: invalid stashed reply (fails finish receipt check -> recover_received calls failure)
    // must NOT crash Room::open; it must convert the job to queued retry with saved_reply.
    let root_b = dir.path().join("StudioB");
    let workdir_b = dir.path().join("work_b");
    std::fs::create_dir_all(&workdir_b)?;
    let folder_b = workdir_b.to_str().unwrap().to_owned();
    let goal_b;
    {
        let mut room = Room::open(root_b.clone(), true)?;
        goal_b = start_goal(&mut room, &folder_b, "Crash recovery invalid stash", 5)?;
        let frame = scheduler::claim_for(&mut room.data.db, 0, Some(&folder_b))?
            .context("claim turn B")?;
        let mut bad_reply = raw_reply(&frame, "Corrupt stream hash reply");
        bad_reply["stream_hash"] = json!("not-64-hex");
        scheduler::stash_reply(&room.data.db, text(&frame, "key"), &bad_reply)?;
    }

    let reopened = Room::open(root_b, false)?;
    let (state, info_raw): (String, String) = reopened.data.db.query_row(
        "SELECT state, info FROM jobs WHERE task=?1",
        [&goal_b],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let info: V = serde_json::from_str(&info_raw)?;
    assert_eq!(state, "queued", "invalid stashed reply must convert to retry");
    assert_eq!(
        info["saved_reply"]["text"],
        "Corrupt stream hash reply",
        "saved_reply must be preserved for recovery"
    );
    Ok(())
}

#[test]
fn choose_turn_immediate_validation_rejects_malformed_and_preserves_prior_choice() -> Result<()> {
    let (dir, mut room) = open_room();
    let workdir = dir.path().join("work_validate");
    std::fs::create_dir_all(&workdir)?;
    let folder = workdir.to_str().unwrap().to_owned();
    let _goal = start_goal(&mut room, &folder, "Validate room_turn immediately", 6)?;

    // 1. Project phase validations.
    let f = scheduler::claim_for(&mut room.data.db, 0, Some(&folder))?
        .context("claim project turn")?;
    let db_path = room.data.db.path().unwrap().to_owned();
    let key = text(&f, "key").to_owned();

    // Stage a valid choice first.
    agent::call(
        Path::new(&db_path),
        &key,
        "room_turn",
        &json!({"action": "continue"}),
    )?;

    // Every malformed call must fail immediately and preserve the prior valid choice.
    for bad in [
        json!({"action": "delegate"}),
        json!({"action": "delegate", "tasks": []}),
        json!({"action": "delegate", "tasks": [{"to": "", "title": "T"}]}),
        json!({"action": "delegate", "tasks": [{"to": "gemini", "title": "", "details": "   "}]}),
        json!({"action": "handoff"}),
        json!({"action": "handoff", "to": "   "}),
        json!({"action": "handoff", "to": "@"}),
        json!({"action": "approve"}),
        json!({"action": "deliver", "accept": true, "to": "opus"}),
    ] {
        assert!(
            agent::call(Path::new(&db_path), &key, "room_turn", &bad).is_err(),
            "project phase should reject malformed room_turn: {bad}"
        );
    }

    let staged_raw: String = room
        .data
        .db
        .query_row("SELECT json_extract(info, '$.turn_action') FROM jobs WHERE token=?1", [&key], |r| r.get(0))?;
    let staged: V = serde_json::from_str(&staged_raw)?;
    assert_eq!(
        staged["report"]["decision"], "continue",
        "rejected calls must not clobber earlier valid staged choice"
    );

    // 2. Delegate -> Deliver phase validations on a non-project task.
    let task_id = send_cmd(
        &mut room,
        json!({"action": "create", "title": "Scoped build", "owner": "codex", "details": "Run build", "start": true}),
    )?;
    // Finish the project turn so the delegate task can be claimed cleanly.
    scheduler::finish(&mut room.data.db, &key, &raw_reply(&f, "Continuing"))?;
    let del_frame = loop {
        let cand = scheduler::claim(&mut room.data.db, 10)?.context("claim delegate")?;
        let ck = text(&cand, "key").to_owned();
        let cand_task: String = room
            .data
            .db
            .query_row("SELECT task FROM jobs WHERE token=?1", [&ck], |r| r.get(0))?;
        if cand_task == task_id {
            break cand;
        }
        agent::call(Path::new(&db_path), &ck, "room_turn", &json!({"action": "finish"}))?;
        scheduler::finish(&mut room.data.db, &ck, &raw_reply(&cand, "Done goal"))?;
    };
    let dk = text(&del_frame, "key").to_owned();
    assert!(agent::call(Path::new(&db_path), &dk, "room_turn", &json!({"action": "delegate"})).is_err());
    assert!(agent::call(Path::new(&db_path), &dk, "room_turn", &json!({"action": "delegate", "to": ""})).is_err());
    agent::call(
        Path::new(&db_path),
        &dk,
        "room_turn",
        &json!({"action": "delegate", "to": "gemini"}),
    )?;
    scheduler::finish(&mut room.data.db, &dk, &raw_reply(&del_frame, "Assign to gemini"))?;

    let work_frame = scheduler::claim(&mut room.data.db, 11)?.context("claim deliver")?;
    let wk = text(&work_frame, "key").to_owned();
    assert!(
        agent::call(
            Path::new(&db_path),
            &wk,
            "room_turn",
            &json!({"action": "deliver", "to": "opus"})
        )
        .is_err(),
        "deliver without accept=true must fail immediately"
    );
    assert!(
        agent::call(
            Path::new(&db_path),
            &wk,
            "room_turn",
            &json!({"action": "deliver", "accept": true, "to": ""})
        )
        .is_err(),
        "deliver without reviewer must fail immediately"
    );
    agent::call(
        Path::new(&db_path),
        &wk,
        "room_turn",
        &json!({"action": "deliver", "accept": true, "to": "opus"}),
    )?;
    Ok(())
}

#[test]
fn same_volume_folder_rename_updates_goal_jobs_and_worktree_origin() -> Result<()> {
    let (dir, mut room) = open_room();
    let dir_a = dir.path().join("repo_before");
    let dir_b = dir.path().join("repo_after");
    std::fs::create_dir_all(&dir_a)?;
    let path_a = dir_a.to_str().unwrap().to_owned();
    let path_b = dir_b.to_str().unwrap().to_owned();

    let _goal = start_goal(&mut room, &path_a, "Same-volume rename test", 5)?;
    let plan_before = files::checkout_plan(&room.data.db, &path_a, "codex")?;

    std::fs::rename(&dir_a, &dir_b)?;
    send_ctrl(&mut room, "repository", json!({"path": path_b}))?;

    let c = config(&room.data.db)?;
    assert_eq!(c["goal"]["folder"], path_b, "same-volume rename updates goal.folder");
    let claimed = scheduler::claim_for(&mut room.data.db, 0, Some(&path_b))?;
    assert!(claimed.is_some(), "same-volume rename keeps goal claimable");
    let plan_after = files::checkout_plan(&room.data.db, &path_b, "codex")?;
    assert_eq!(plan_after["path"], plan_before["path"]);
    assert_eq!(plan_after["branch"], plan_before["branch"]);
    assert_eq!(plan_after["moved"], true);
    Ok(())
}

#[test]
fn base4_room_read_succeeds_concurrently_during_active_immediate_write_tx() -> Result<()> {
    let (dir, mut room) = open_room();
    let workdir = dir.path().join("work_base4");
    std::fs::create_dir_all(&workdir)?;
    let folder = workdir.to_str().unwrap().to_owned();
    let _goal = start_goal(&mut room, &folder, "WAL concurrency check", 5)?;
    let frame = scheduler::claim_for(&mut room.data.db, 0, Some(&folder))?
        .context("claim turn")?;
    let key = text(&frame, "key").to_owned();
    let db_path = room.data.db.path().unwrap().to_owned();

    // Hold an active BEGIN IMMEDIATE write lock on a separate connection.
    let mut writer = Connection::open_with_flags(
        &db_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
    )?;
    writer.busy_timeout(Duration::from_millis(50))?;
    let tx = writer.transaction_with_behavior(TransactionBehavior::Immediate)?;

    let read_result = agent::call(
        Path::new(&db_path),
        &key,
        "room_read",
        &json!({"section": "overview"}),
    );
    drop(tx);
    assert!(
        read_result.is_ok(),
        "read-only room_read should succeed concurrently under WAL while a write tx is active, got: {:?}",
        read_result.err()
    );
    Ok(())
}

#[test]
fn u1_changes_requested_clears_after_worker_delivers_correction() -> Result<()> {
    let (_dir, mut room) = open_room();
    let task_id = send_cmd(
        &mut room,
        json!({"action": "create", "title": "Fix parser", "owner": "codex", "details": "Fix edge case", "start": true}),
    )?;
    send_cmd(&mut room, json!({"action": "resume"}))?;
    let db_path = room.data.db.path().unwrap().to_owned();

    // 1. Delegate codex -> gemini.
    let f1 = scheduler::claim(&mut room.data.db, 0)?.context("claim delegate")?;
    agent::call(
        Path::new(&db_path),
        text(&f1, "key"),
        "room_turn",
        &json!({"action": "delegate", "to": "gemini"}),
    )?;
    scheduler::finish(&mut room.data.db, text(&f1, "key"), &raw_reply(&f1, "Delegated"))?;

    // 2. Deliver gemini -> opus.
    let f2 = scheduler::claim(&mut room.data.db, 1)?.context("claim deliver")?;
    agent::call(
        Path::new(&db_path),
        text(&f2, "key"),
        "room_turn",
        &json!({"action": "deliver", "accept": true, "to": "opus"}),
    )?;
    scheduler::finish(&mut room.data.db, text(&f2, "key"), &raw_reply(&f2, "Candidate 1"))?;

    // 3. Review opus -> revise (changes requested).
    let f3 = scheduler::claim(&mut room.data.db, 2)?.context("claim review 1")?;
    agent::call(
        Path::new(&db_path),
        text(&f3, "key"),
        "room_turn",
        &json!({"action": "revise"}),
    )?;
    scheduler::finish(&mut room.data.db, text(&f3, "key"), &raw_reply(&f3, "Please fix edge case"))?;

    let state_after_revise = snapshot_state(&mut room)?;
    let card_after_revise = state_after_revise["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == task_id)
        .context("task in snapshot after revise")?;
    assert_eq!(card_after_revise["changes_requested"], 1);

    // 4. Correct gemini -> deliver back to opus.
    let f4 = scheduler::claim(&mut room.data.db, 3)?.context("claim correct")?;
    let phase4: String = room.data.db.query_row(
        "SELECT phase FROM jobs WHERE token=?1",
        [text(&f4, "key")],
        |r| r.get(0),
    )?;
    assert_eq!(phase4, "correct");
    agent::call(
        Path::new(&db_path),
        text(&f4, "key"),
        "room_turn",
        &json!({"action": "deliver", "accept": true, "to": "opus"}),
    )?;
    scheduler::finish(&mut room.data.db, text(&f4, "key"), &raw_reply(&f4, "Candidate 2 fixed"))?;

    // Snapshot should now clear changes_requested since the correction was delivered!
    let state_after_correct = snapshot_state(&mut room)?;
    let card_after_correct = state_after_correct["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == task_id)
        .context("task in snapshot after correct")?;
    assert!(
        card_after_correct["changes_requested"].is_null()
            || card_after_correct["changes_requested"] == 0,
        "changes_requested stayed stuck after worker delivered correction: {:?}",
        card_after_correct["changes_requested"]
    );
    Ok(())
}

#[test]
fn u1_sealed_panel_turns_stay_hidden_from_board_snapshot_until_reveal() -> Result<()> {
    let (dir, mut room) = open_room();
    let workdir = dir.path().join("work_panel_seal");
    std::fs::create_dir_all(&workdir)?;
    let folder = workdir.to_str().unwrap().to_owned();
    let goal = start_goal(&mut room, &folder, "Panel seal snapshot check", 5)?;

    let f0 = scheduler::claim_for(&mut room.data.db, 0, Some(&folder))?
        .context("claim goal turn")?;
    let db_path = room.data.db.path().unwrap().to_owned();
    agent::call(
        Path::new(&db_path),
        text(&f0, "key"),
        "room_decision",
        &json!({"action": "open", "question": "Check L-317 independently"}),
    )?;
    scheduler::finish(&mut room.data.db, text(&f0, "key"), &raw_reply(&f0, "Opened panel"))?;

    let sealed_task: String = room.data.db.query_row(
        "SELECT task FROM panel_turns WHERE visible=0 ORDER BY actor LIMIT 1",
        [],
        |r| r.get(0),
    )?;
    let state = snapshot_state(&mut room)?;
    let tasks = state["tasks"].as_array().unwrap();
    assert!(
        !tasks.iter().any(|t| t["id"] == sealed_task),
        "sealed panel turn must not appear in board snapshot"
    );
    let goal_card = tasks
        .iter()
        .find(|t| t["id"] == goal)
        .context("goal card in snapshot")?;
    assert!(
        goal_card["open_reviews"].is_null() || goal_card["open_reviews"] == 0,
        "sealed panel must not leak open_reviews onto parent goal card"
    );
    Ok(())
}
