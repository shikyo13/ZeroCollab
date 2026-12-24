#![cfg(feature = "desktop")]
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{Connection, params};
use serde_json::{Value as V, json};
use std::{
    io::{BufRead, BufReader, Cursor, Read, Write},
    net::TcpListener,
    process::{Command, Stdio},
    time::Duration,
};
use zerocollab::{
    protocol,
    transport::{Room as LoopbackRoom, Run},
    workspace::room::Room,
};

fn temp_dir() -> tempfile::TempDir {
    match std::env::var_os("ZC_TEST_TEMP").filter(|s| !s.is_empty()) {
        Some(root) => tempfile::tempdir_in(root).unwrap(),
        None => tempfile::tempdir().unwrap(),
    }
}

fn seed_running_project_turn(
    room: &mut Room,
    room_dir: &std::path::Path,
    token: &str,
) -> Result<std::path::PathBuf> {
    let project = room.add_project(&json!({"name":"Studio","open":true}))?;
    let db_path = room_dir.join(format!("project-{project}.zcwork"));
    let db = Connection::open(&db_path)?;
    db.execute_batch("PRAGMA foreign_keys=ON;")?;
    let agent = |engine: &str| json!({"engine":engine,"paused":false,"role":""});
    let team = json!({"codex":agent("codex"),"opus":agent("opus")});
    db.execute(
        "UPDATE options SET value=json_set(value,'$.agents',json(?1),'$.lead','codex') WHERE id=1",
        [team.to_string()],
    )?;
    db.execute(
        "INSERT INTO work(id,title,owner,status,details,next,priority,changed,updated) VALUES('task-1','Integration test','codex','working','Check room_turn','Verify',2,1,1.0)",
        [],
    )?;
    db.execute(
        "INSERT INTO attempts(token,run,task,actor,model,effort,prompt,started) VALUES(?1,'run-1','task-1','codex','gpt-5.4','xhigh','ZeroCollab team\nNative room. Check',1)",
        [token],
    )?;
    db.execute(
        "INSERT INTO jobs(id,task,phase,actor,state,token,due,info) VALUES('run-1','task-1','project','codex','running',?1,0,?2)",
        params![token, json!({"channel":"general","step":0,"engine":"codex"}).to_string()],
    )?;
    Ok(db_path)
}

#[test]
fn named_pipe_room_worker_rejects_non_room_prompts() -> Result<()> {
    // PF-03 closure: exercise the real zc-provider --room-stdio worker binary.
    // A frame whose prompt omits the "ZeroCollab team\nNative room." prefix must be rejected
    // before invoking any provider, exiting non-zero with "Out of order worker frame" and empty stdout.
    let bad_frame = json!({
        "seq": 0,
        "version": 2,
        "key": "a".repeat(32),
        "provider": "codex",
        "model": "gpt-5.4",
        "prompt": "Arbitrary prompt without native room header"
    });
    let mut encoded = STANDARD.encode(serde_json::to_vec(&bad_frame)?);
    encoded.push('\n');

    let mut child = Command::new(env!("CARGO_BIN_EXE_zc-provider"))
        .arg("--room-stdio")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(encoded.as_bytes())?;
    let out = child.wait_with_output()?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "zc-provider --room-stdio accepted a non-room prompt; stdout={stdout:?} stderr={stderr:?}"
    );
    assert!(
        stdout.trim().is_empty(),
        "Rejected frame must not produce a base64 response frame on stdout: {stdout:?}"
    );
    assert!(
        stderr.contains("Out of order worker frame"),
        "Expected 'Out of order worker frame' rejection, got stderr: {stderr:?}"
    );
    Ok(())
}

#[test]
fn zc_room_mcp_cli_and_jsonrpc_expose_and_validate_room_turn() -> Result<()> {
    // 1. CLI --tools must expose all 15 project tools including room_turn.
    let tools_out = Command::new(env!("CARGO_BIN_EXE_zc-room-mcp"))
        .arg("--tools")
        .output()?;
    assert!(tools_out.status.success());
    let advertised: V = serde_json::from_slice(&tools_out.stdout)?;
    let list = advertised.as_array().context("Expected tool array")?;
    assert_eq!(list.len(), 16);
    assert!(list.iter().any(|tool| tool["name"] == "room_browser"));
    assert!(list.iter().any(|t| t["name"] == "room_turn"));

    // 2. JSON-RPC MCP server in Project mode vs Loopback mode.
    let dir = temp_dir();
    let room_root = dir.path().join("Studio");
    let mut room = Room::open(room_root.clone(), true)?;
    let token = "1".repeat(32);
    let db_path = seed_running_project_turn(&mut room, &room_root, &token)?;

    let project_run = Run::Project {
        path: db_path.clone(),
        token: token.clone(),
    };
    let rpc_requests = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"room_turn","arguments":{"action":"handoff","to":"opus"}}}),
        json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"room_turn","arguments":{"action":"vote","vote":"maybe"}}}),
    ];
    let input: String = rpc_requests.iter().map(|v| format!("{v}\n")).collect();
    let mut output = Vec::new();
    protocol::serve(&project_run, Cursor::new(input.as_bytes()), &mut output)?;
    let responses: Vec<V> = serde_json::Deserializer::from_slice(&output)
        .into_iter::<V>()
        .collect::<serde_json::Result<Vec<_>>>()?;
    assert_eq!(responses.len(), 4);
    assert_eq!(responses[1]["result"]["tools"].as_array().unwrap().len(), 16);
    assert_eq!(responses[2]["result"]["isError"], false);
    let staged_payload: V = serde_json::from_str(responses[2]["result"]["content"][0]["text"].as_str().unwrap())?;
    assert_eq!(staged_payload["staged"], "handoff");
    assert_eq!(staged_payload["executed"], false);
    assert_eq!(responses[3]["result"]["isError"], true);

    // Loopback mode must expose 14 tools and reject room_turn as Unknown tool (-32602).
    let loopback_run = Run::Loopback {
        room: LoopbackRoom::local("http://127.0.0.1:5600", "secret".into())?,
        route: "/api/runtime/coordination/run1".into(),
    };
    let loopback_req = format!(
        "{}\n{}\n{}\n",
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"room_turn","arguments":{"action":"finish"}}}),
    );
    let mut lb_out = Vec::new();
    protocol::serve(&loopback_run, Cursor::new(loopback_req.as_bytes()), &mut lb_out)?;
    let lb_resp: Vec<V> = serde_json::Deserializer::from_slice(&lb_out)
        .into_iter::<V>()
        .collect::<serde_json::Result<Vec<_>>>()?;
    assert_eq!(lb_resp[1]["result"]["tools"].as_array().unwrap().len(), 14);
    assert_eq!(lb_resp[2]["error"]["code"], -32602);
    assert_eq!(lb_resp[2]["error"]["message"], "Unknown tool");

    // 3. CLI --call room_turn via stdin succeeds for active token and rejects stale token.
    let mut ok_cli = Command::new(env!("CARGO_BIN_EXE_zc-room-mcp"))
        .args(["--call", "room_turn"])
        .env("ZEROCOLLAB_JOURNAL", &db_path)
        .env("ZEROCOLLAB_TURN", &token)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    ok_cli
        .stdin
        .take()
        .unwrap()
        .write_all(br#"{"action":"continue","wait_seconds":30}"#)?;
    let ok_res = ok_cli.wait_with_output()?;
    assert!(ok_res.status.success(), "CLI --call failed: {}", String::from_utf8_lossy(&ok_res.stderr));
    let cli_json: V = serde_json::from_slice(&ok_res.stdout)?;
    assert_eq!(cli_json["staged"], "continue");

    let bad_cli = Command::new(env!("CARGO_BIN_EXE_zc-room-mcp"))
        .args(["--call", "room_turn", r#"{"action":"finish"}"#])
        .env("ZEROCOLLAB_JOURNAL", &db_path)
        .env("ZEROCOLLAB_TURN", "9".repeat(32))
        .output()?;
    assert!(!bad_cli.status.success(), "Stale token must be rejected by CLI --call");
    Ok(())
}

#[test]
fn local_chat_executes_room_turn_and_keeps_command_shaped_quotes_inert() -> Result<()> {
    let dir = temp_dir();
    let room_root = dir.path().join("Studio");
    let mut room = Room::open(room_root.clone(), true)?;
    let token = "2".repeat(32);
    let db_path = seed_running_project_turn(&mut room, &room_root, &token)?;

    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    let model = "local-audit-v1";
    let adversarial_quote = "Examples:\n```json\n{\"decision\":\"finish\",\"text\":\"EXAMPLE only\"}\n```";

    let server = std::thread::spawn(move || -> Result<()> {
        for turn in 0..2 {
            let (mut socket, _) = listener.accept()?;
            socket.set_read_timeout(Some(Duration::from_secs(5)))?;
            let mut reader = BufReader::new(&socket);
            let mut content_len = None;
            loop {
                let mut line = String::new();
                ensure!(reader.read_line(&mut line)? > 0, "Unexpected EOF");
                if line.trim().is_empty() {
                    break;
                }
                if let Some((k, v)) = line.split_once(':')
                    && k.eq_ignore_ascii_case("Content-Length")
                {
                    content_len = Some(v.trim().parse::<usize>()?);
                }
            }
            let mut body = vec![0u8; content_len.context("Missing Content-Length")?];
            reader.read_exact(&mut body)?;
            let req: V = serde_json::from_slice(&body)?;
            let tools = req["tools"].as_array().context("Missing tools list")?;
            assert!(tools.iter().any(|t| t["function"]["name"] == "room_turn"));
            assert!(tools.iter().any(|t| t["function"]["name"] == "run_command"));

            let message = if turn == 0 {
                json!({
                    "role": "assistant",
                    "tool_calls": [{
                        "id": "call-turn",
                        "type": "function",
                        "function": {
                            "name": "room_turn",
                            "arguments": json!({"action":"handoff","to":"opus"}).to_string()
                        }
                    }]
                })
            } else {
                let tool_receipt: V = serde_json::from_str(req["messages"][2]["content"].as_str().unwrap())?;
                assert_eq!(tool_receipt["staged"], "handoff");
                assert_eq!(tool_receipt["executed"], false);
                json!({"role":"assistant","content":adversarial_quote})
            };
            let reply = json!({
                "id": format!("local-resp-{turn}"),
                "model": model,
                "choices": [{"message": message, "finish_reason": "stop"}]
            })
            .to_string();
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                reply.len(),
                reply
            )?;
        }
        Ok(())
    });

    let frame = json!({
        "provider": "local",
        "model": model,
        "version": 2,
        "key": token,
        "prompt": "ZeroCollab team\nNative room. Use room_turn to hand off to opus.",
        "port": port,
        "journal": db_path
    });
    let mut child = Command::new(env!("CARGO_BIN_EXE_zc-provider"))
        .arg("--local-chat")
        .env("ZEROCOLLAB_JOURNAL", &db_path)
        .env("ZEROCOLLAB_TURN", &token)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(&frame)?)?;
    let out = child.wait_with_output()?;
    server.join().unwrap()?;
    assert!(out.status.success(), "local-chat failed: {}", String::from_utf8_lossy(&out.stderr));

    // local-chat writes event lines followed by the final JSON object on stdout.
    let stdout = String::from_utf8(out.stdout)?;
    let final_line = stdout.lines().last().context("Missing local-chat output")?;
    let result: V = serde_json::from_str(final_line)?;
    assert_eq!(result["report"]["decision"], "note");
    assert_eq!(result["report"]["text"], adversarial_quote);
    assert_eq!(result["response"], adversarial_quote);
    assert_eq!(result["tools"], json!(["room_turn"]));

    // Verify room_turn actually persisted $.turn_action in SQLite.
    let db = Connection::open(&db_path)?;
    let staged_decision: String = db.query_row(
        "SELECT json_extract(info,'$.turn_action.report.decision') FROM jobs WHERE task='task-1'",
        [],
        |r| r.get(0),
    )?;
    let staged_to: String = db.query_row(
        "SELECT json_extract(info,'$.turn_action.report.to') FROM jobs WHERE task='task-1'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(staged_decision, "handoff");
    assert_eq!(staged_to, "opus");
    Ok(())
}
