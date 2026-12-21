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
    let required_removed = [
        "CLAUDE_CODE_DISABLE_ADAPTIVE_THINKING",
        "CLAUDE_CODE_DISABLE_BACKGROUND_TASKS",
        "CLAUDE_CODE_EFFORT_LEVEL",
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
        for key in required_removed {
            assert_eq!(
                envs.get(key),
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
        !text.contains("MAX=1") && !text.contains("EFFORT=low"),
        "scrubbed override leaked into child process: {text}"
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
