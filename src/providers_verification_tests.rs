use super::*;
use std::collections::BTreeMap;

fn ndjson(rows: &[V]) -> Vec<u8> {
    let mut out = Vec::new();
    for row in rows {
        out.extend_from_slice(row.to_string().as_bytes());
        out.push(b'\n');
    }
    out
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
fn inherit_tools_scrubs_every_claude_restriction_override() -> Result<()> {
    // The effort variable is the client's own setting. A blank profile keeps
    // it; an explicit profile effort replaces it in the provider command.
    const EFFORT: &str = "CLAUDE_CODE_EFFORT_LEVEL";
    let required_removed = [
        "CLAUDE_CODE_DISABLE_ADAPTIVE_THINKING",
        "CLAUDE_CODE_DISABLE_BACKGROUND_TASKS",
        "CLAUDE_CODE_AUTO_COMPACT_WINDOW",
        "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
        "MAX_THINKING_TOKENS",
        "CLAUDE_CODE_MAX_TURNS",
    ];
    let mut cmd = Command::new("placeholder");
    inherit_tools(&mut cmd);
    let direct: BTreeMap<String, Option<String>> = cmd
        .get_envs()
        .map(|(k, v)| {
            (
                k.to_string_lossy().into_owned(),
                v.map(|val| val.to_string_lossy().into_owned()),
            )
        })
        .collect();
    for key in required_removed {
        assert_eq!(
            direct.get(key),
            Some(&None),
            "inherit_tools failed to explicitly env_remove {key}"
        );
    }
    assert_eq!(direct.get(EFFORT), None, "inherit_tools overrode the client's effort");

    // Verify every CLI provider command invokes inherit_tools as well.
    for (who, requested, level) in [
        ("opus", "opus", "high"),
        ("codex", "gpt-5.4", "xhigh"),
        ("gemini", "gemini-4-neon-xhigh", "xhigh"),
    ] {
        let (built, _) = command(
            PathBuf::from("placeholder"),
            who,
            requested,
            level,
            "ZeroCollab team\nNative room. Check",
            None,
            None,
        )?;
        let envs: BTreeMap<String, Option<String>> = built
            .get_envs()
            .map(|(k, v)| {
                (
                    k.to_string_lossy().into_owned(),
                    v.map(|val| val.to_string_lossy().into_owned()),
                )
            })
            .collect();
        for key in required_removed.iter().chain([&EFFORT]) {
            assert_eq!(
                envs.get(*key),
                Some(&None),
                "{who} command failed to scrub {key}"
            );
        }
    }

    // Exercise real child process execution after setting then scrubbing the overrides.
    let mut probe = if cfg!(windows) {
        let mut c = Command::new("cmd.exe");
        c.args(["/C", "echo MAX=%CLAUDE_CODE_MAX_TURNS% EFFORT=%CLAUDE_CODE_EFFORT_LEVEL%"]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", "printf 'MAX=%s EFFORT=%s' \"$CLAUDE_CODE_MAX_TURNS\" \"$CLAUDE_CODE_EFFORT_LEVEL\""]);
        c
    };
    probe
        .env("CLAUDE_CODE_MAX_TURNS", "1")
        .env("CLAUDE_CODE_EFFORT_LEVEL", "low");
    inherit_tools(&mut probe);
    let out = probe.output()?;
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        !text.contains("MAX=1") && text.contains("EFFORT=low"),
        "scrubbed override leaked or client effort was lost: {text}"
    );
    Ok(())
}

#[test]
fn all_28_examples_and_10_handoffs_stay_inert_across_codex_opus_and_gemini() -> Result<()> {
    let finish = r#"{"decision":"finish","text":"EXAMPLE only"}"#;
    let real = r#"{"decision":"finish","text":"Fixed the parser; 12 tests pass"}"#;
    let hand = r#"{"decision":"handoff","to":"opus","text":"Review the migration"}"#;

    let mut payloads = Vec::new();
    for intro in EXAMPLE_0106.iter().chain(EXAMPLE_28_NEW.iter()) {
        payloads.push(format!("Work notes so far.\n\n{intro}\n{finish}"));
        payloads.push(format!("Work notes so far.\n\n{intro}\n```json\n{finish}\n```"));
    }
    for intro in REAL_5_FINISH {
        payloads.push(format!("{intro}\n{real}"));
    }
    for intro in REAL_10_HANDOFF {
        payloads.push(format!("{intro}\n{hand}"));
        payloads.push(format!("{intro}\n```json\n{hand}\n```"));
    }
    assert_eq!(payloads.len(), (15 + 28) * 2 + 5 + 10 * 2);

    for payload in &payloads {
        // Codex stream
        let codex_rows = ndjson(&[
            json!({"type":"thread.started","thread_id":"codex-t"}),
            json!({"type":"item.completed","item":{"type":"agent_message","text":payload}}),
            json!({"type":"turn.completed"}),
        ]);
        let codex = parse("codex", &codex_rows)?;
        assert_eq!(codex["report"], json!({"decision":"note","text":payload}));

        // Opus stream
        let opus_model = model("opus")?;
        let opus_rows = ndjson(&[
            json!({"type":"system","subtype":"init","session_id":"opus-s","model":opus_model,"tools":[]}),
            json!({"type":"assistant","parent_tool_use_id":null,"message":{"model":opus_model,"content":[{"type":"text","text":payload}]}}),
            json!({"type":"result","subtype":"success","is_error":false,"session_id":"opus-s","result":payload,"usage":{"input_tokens":10,"output_tokens":10}}),
        ]);
        let opus = parse("opus", &opus_rows)?;
        assert_eq!(opus["report"], json!({"decision":"note","text":payload}));

        // Gemini stream
        let gemini_model = model("gemini")?;
        let gemini_rows = ndjson(&[
            json!({"event":"init","conversation_id":"gem-c","init":{"model":gemini_model,"tools":[]}}),
            json!({"event":"step_update","step_update":{"step_type":"agent_response","text_delta":payload}}),
            json!({"event":"result","result":{"status":"SUCCESS","conversation_id":"gem-c","response":payload,"usage":{"total_tokens":20}}}),
        ]);
        let gemini = parse("gemini", &gemini_rows)?;
        assert_eq!(gemini["report"], json!({"decision":"note","text":payload}));
    }
    Ok(())
}

#[test]
fn gemini_reply_is_the_message_after_its_last_tool_call() -> Result<()> {
    // Recorded from agy: a message, a long command, a stale progress message,
    // a runtime notice, then the answer. The client's response joins all three.
    let gemini_model = model("gemini")?;
    let step = |index: u32, kind: &str, delta: Option<&str>| {
        let mut s =
            json!({"conversation_id":"gem-c","step_index":index,"state":"DONE","step_type":kind});
        if let Some(d) = delta {
            s["text_delta"] = json!(d);
        }
        json!({"event":"step_update","step_update":s})
    };
    let joined = "Starting the wait now.\nWaiting for the 45-second sleep to complete.\ndone 2026-12-21T17:41:51-06:00\n";
    let rows = ndjson(&[
        json!({"event":"init","conversation_id":"gem-c","init":{"model":gemini_model,"tools":[]}}),
        step(0, "user_input", None),
        step(1, "agent_response", Some("Starting the wait now.")),
        step(1, "agent_response", Some("\n")),
        step(2, "tool", None),
        step(
            3,
            "agent_response",
            Some("Waiting for the 45-second sleep to complete.\n"),
        ),
        step(4, "system_message", None),
        step(5, "agent_response", Some("done 2026-1")),
        step(5, "agent_response", Some("2-21T17:41:51-06:00")),
        step(5, "agent_response", Some("\n")),
        json!({"event":"result","result":{"status":"SUCCESS","conversation_id":"gem-c","response":joined,"usage":{"total_tokens":20}}}),
    ]);
    let parsed = parse_stream("gemini", gemini_model, &rows[..], |_, _| {})?;
    assert_eq!(parsed["response"], "done 2026-12-21T17:41:51-06:00\n");
    assert_eq!(parsed["trailer"], joined);
    Ok(())
}

#[test]
fn take_team_handoff_rejects_mismatched_turn_key_and_missing_file() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let missing = dir.path().join("missing-handoff.json");
    let mut reply = json!({"response": "Primary analysis."});
    let err = take_team_handoff(&missing, "a".repeat(32).as_str(), &mut reply).unwrap_err();
    assert!(
        err.to_string().contains("No team_handoff tool call"),
        "expected missing-file diagnostic, got: {err:#}"
    );

    let path = dir.path().join("handoff.json");
    let expected_key = "a".repeat(32);
    let wrong_key = "b".repeat(32);
    std::fs::write(
        &path,
        json!({
            "key": wrong_key,
            "report": {
                "next": "review",
                "reply_to": "start",
                "ask": ""
            }
        })
        .to_string(),
    )?;
    let err = take_team_handoff(&path, &expected_key, &mut reply).unwrap_err();
    assert!(
        err.to_string().contains("Mismatched team handoff"),
        "expected key-mismatch rejection (PF-17), got: {err:#}"
    );
    assert!(
        reply.get("report").is_none(),
        "rejected handoff must not mutate reply['report']"
    );
    Ok(())
}

#[test]
fn take_team_handoff_rejects_non_object_report_and_preserves_explicit_answer() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("handoff.json");
    let key = "c".repeat(32);

    std::fs::write(&path, json!({"key": key, "report": "not-an-object"}).to_string())?;
    let mut bad = json!({"response": "Body"});
    assert!(take_team_handoff(&path, &key, &mut bad).is_err());

    std::fs::write(
        &path,
        json!({
            "key": key,
            "report": {
                "next": "gemini",
                "reply_to": "start",
                "ask": "Check assumption 1",
                "answer": "Explicit tool answer."
            }
        })
        .to_string(),
    )?;
    let mut reply = json!({"response": "Fallback text."});
    take_team_handoff(&path, &key, &mut reply)?;
    assert_eq!(reply["report"]["next"], "gemini");
    assert_eq!(reply["report"]["ask"], "Check assumption 1");
    assert_eq!(reply["report"]["answer"], "Explicit tool answer.");
    Ok(())
}

#[test]
fn take_team_handoff_uses_response_when_answer_field_omitted() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("handoff.json");
    let key = "d".repeat(32);
    std::fs::write(
        &path,
        json!({
            "key": key,
            "report": {
                "next": "review",
                "reply_to": "turn-1",
                "ask": ""
            }
        })
        .to_string(),
    )?;
    let mut reply = json!({"response": "Complete final synthesis from assistant message."});
    take_team_handoff(&path, &key, &mut reply)?;
    assert_eq!(
        reply["report"]["answer"],
        "Complete final synthesis from assistant message."
    );
    Ok(())
}

#[test]
fn opus_multi_text_blocks_with_timing_hook_preserve_all_blocks_and_separate_trailer() -> Result<()> {
    let rows = ndjson(&[
        json!({
            "type": "system",
            "subtype": "init",
            "session_id": "opus-s1",
            "model": "claude-opus-5-5",
            "tools": ["Bash"],
            "mcp_servers": []
        }),
        json!({
            "type": "assistant",
            "parent_tool_use_id": null,
            "message": {
                "model": "claude-opus-5-5",
                "content": [
                    {"type": "text", "text": "Part 1 finding.\n"},
                    {"type": "text", "text": "Part 2 evidence."}
                ]
            }
        }),
        json!({
            "type": "system",
            "subtype": "hook_started",
            "hook_event": "Stop",
            "hook_name": "timing"
        }),
        json!({
            "type": "result",
            "subtype": "success",
            "is_error": false,
            "session_id": "opus-s1",
            "result": "Part 1 finding.\nPart 2 evidence.\n\n[Hook timing: 1.2s]",
            "usage": {"input_tokens": 10, "output_tokens": 20}
        }),
    ]);
    let parsed = parse_stream("opus", "claude-opus-5-5", &rows[..], |_, _| {})?;
    assert_eq!(parsed["response"], "Part 1 finding.\nPart 2 evidence.");
    assert_eq!(
        parsed["trailer"],
        "Part 1 finding.\nPart 2 evidence.\n\n[Hook timing: 1.2s]"
    );
    assert_eq!(parsed["hooks"], 1);
    Ok(())
}

#[test]
fn opus_multi_text_blocks_without_trailing_newline_preserve_clean_result() -> Result<()> {
    let rows = ndjson(&[
        json!({
            "type": "system",
            "subtype": "init",
            "session_id": "opus-s2",
            "model": "claude-opus-5-5",
            "tools": ["Bash"],
            "mcp_servers": []
        }),
        json!({
            "type": "assistant",
            "parent_tool_use_id": null,
            "message": {
                "model": "claude-opus-5-5",
                "content": [
                    {"type": "text", "text": "First paragraph."},
                    {"type": "text", "text": "Second paragraph."}
                ]
            }
        }),
        json!({
            "type": "result",
            "subtype": "success",
            "is_error": false,
            "session_id": "opus-s2",
            "result": "First paragraph.\n\nSecond paragraph.",
            "usage": {"input_tokens": 10, "output_tokens": 20}
        }),
    ]);
    let parsed = parse_stream("opus", "claude-opus-5-5", &rows[..], |_, _| {})?;
    assert_eq!(
        parsed["response"],
        "First paragraph.\n\nSecond paragraph.",
        "multi-block assistant output without hooks must not smash blocks together"
    );
    assert!(
        parsed["trailer"].is_null(),
        "clean result without hooks must not be demoted to trailer: got {:?}",
        parsed["trailer"]
    );
    Ok(())
}

#[test]
fn codex_session_metadata_is_current_thread_specific_and_never_inferred() -> Result<()> {
    let root = tempfile::tempdir()?;
    let index = root.path().join("state_5.sqlite");
    let mut reply = json!({"session":"current","reported_model":"","model":"requested"});
    assert!(codex_identity(&index, 50, &mut reply).is_none());
    assert!(!index.exists());
    let db = rusqlite::Connection::open(&index)?;
    db.execute_batch("CREATE TABLE threads(id TEXT, model TEXT, reasoning_effort TEXT, updated_at INTEGER);
        INSERT INTO threads VALUES('different','irrelevant','low',100), ('current','measured','xhigh',60);")?;
    assert!(codex_identity(&index, 61, &mut reply).is_none());
    assert_eq!(reply["reported_model"], "");
    assert!(reply["reported_effort"].is_null());
    codex_identity(&index, 60, &mut reply).context("session metadata")?;
    assert_eq!(reply["reported_model"], "measured");
    assert_eq!(reply["reported_effort"], "xhigh");
    reply["reported_model"] = json!("stream");
    codex_identity(&index, 50, &mut reply).context("thread")?;
    assert_eq!(reply["reported_model"], "stream");
    Ok(())
}

#[test]
fn claude_effort_comes_from_this_turns_transcript_only() -> Result<()> {
    let projects = tempfile::tempdir()?;
    let folder = projects.path().join("E--work");
    std::fs::create_dir(&folder)?;
    std::fs::write(
        folder.join("current.jsonl"),
        concat!(
            "{\"type\":\"assistant\",\"effort\":\"high\"}\n",
            "{\"type\":\"user\",\"effort\":\"low\"}\n",
            "{\"type\":\"assistant\",\"effort\":\"xhigh\"}\n",
            "{\"type\":\"result\"}\n"
        ),
    )?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs() as i64;
    let mut reply = json!({"session":"current","reported_effort":null});
    assert!(claude_identity(projects.path(), now + 60, &mut reply).is_none());
    assert!(reply["reported_effort"].is_null());
    reply["session"] = json!("other");
    assert!(claude_identity(projects.path(), now - 60, &mut reply).is_none());
    reply["session"] = json!("current");
    claude_identity(projects.path(), now - 60, &mut reply).context("transcript")?;
    assert_eq!(reply["reported_effort"], "xhigh");
    Ok(())
}

#[test]
fn take_team_handoff_empty_answer_falls_back_to_response() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("handoff.json");
    let key = "e".repeat(32);
    std::fs::write(
        &path,
        json!({
            "key": key,
            "report": {
                "next": "review",
                "reply_to": "start",
                "ask": "",
                "answer": ""
            }
        })
        .to_string(),
    )?;
    let mut reply = json!({"response": "Detailed final report in assistant reply."});
    take_team_handoff(&path, &key, &mut reply)?;
    assert_eq!(
        reply["report"]["answer"],
        "Detailed final report in assistant reply.",
        "empty string answer in team_handoff must fall back to reply['response']"
    );
    Ok(())
}
