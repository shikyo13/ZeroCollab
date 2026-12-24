//! Project-room stdio protocol. The checked-in wire schema is data, shared by
//! discovery, argument validation and materialization of omitted defaults.
use crate::transport::Run;
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value as V, json};
use std::{
    fs::File,
    io::{BufRead, Read, Write},
    path::PathBuf,
    sync::LazyLock,
};

const PROTOCOLS: [&str; 4] = ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];
static CONTRACT: LazyLock<V> = LazyLock::new(|| {
    serde_json::from_str(include_str!("tools.json")).expect("built-in tool contract")
});
fn tools() -> &'static [V] {
    CONTRACT["tools"].as_array().unwrap()
}

// Project-only operation. The archived loopback server has its own tool list.
fn turn_tool() -> V {
    json!({
        "name":"room_turn",
        "description":"Choose the next operation for your current turn. Speak normally in your final reply. The room applies the operation with the completed reply. Use handoff with to, delegate with tasks to put teammates to work, continue with optional wait_seconds, finish, block, panel, deliver, approve or revise. In a voting round use vote with YES, NO or ABSTAIN. A later call replaces this turn's previous choice. Delegate is the exception: its assignments start at once, all together, while you go on, and stay started whatever you choose later. The answer says where each one stands. If one cannot start, none does and the error says why. Repeating a call starts nothing twice.",
        "inputSchema":{
            "type":"object",
            "properties":{
                "action":{"type":"string","enum":["handoff","delegate","continue","finish","block","panel","deliver","approve","revise","vote"]},
                "to":{"type":"string","description":"Team handle for a handoff, delegation or reviewer"},
                "wait_seconds":{"type":"integer","description":"When to wake you again after continue or handoff. While assignments are open their results wake you instead."},
                "tasks":{"type":"array","description":"Assignments for delegate. Name a card that is already on the board with task_id: it gets its owner and its turn, and keeps its title, text, labels, priority and history. What you add in details is kept as the assignment. Without task_id a new card is made from title and details.","items":{"type":"object","properties":{
                    "to":{"type":"string","description":"Team handle"},
                    "task_id":{"type":"string","description":"A card on the board. Never describe an existing card as a new one."},
                    "title":{"type":"string"},
                    "details":{"type":"string"},
                    "paths":{"type":"array","items":{"type":"string"}},
                    "depends_on":{"type":"array","items":{"type":"string"},"description":"Card ids that have to be done first"},
                    "labels":{"type":"array","items":{"type":"string"},"description":"New cards only"},
                    "priority":{"type":"integer","description":"1 to 5, new cards only"},
                    "next_action":{"type":"string"}
                },"required":["to"]}},
                "accept":{"type":"boolean"},
                "vote":{"type":"string","enum":["YES","NO","ABSTAIN"]},
                "text":{"type":"string","description":"Optional explicit work result or panel question. Otherwise the final message is used."},
                "file":{"type":"string"},
                "edits":{"type":"array","items":{"type":"object"}}
            },
            "required":["action"]
        }
    })
}

fn plugin_tool() -> V {
    json!({
        "name":"room_plugin",
        "description":"Use saved MCP plugins. List returns available servers without starting them. Use tools with a server id for its schemas. Use call with the server id, tool name and arguments object.",
        "inputSchema":{"type":"object","properties":{
            "action":{"type":"string","enum":["list","tools","call"],"default":"list"},
            "server":{"type":"string","default":""},
            "tool":{"type":"string","default":""},
            "arguments":{"type":"object","default":{}}
        }}
    })
}

pub fn project_tools() -> V {
    let mut list = tools().to_vec();
    for item in &mut list {
        let name = item["name"].as_str().unwrap_or_default();
        let description = match name {
            "room_read" => {
                "Search by query, task_id, status or owner. Reviews and follow-ups to you are in inbox. They are no tasks, so tasks has only the cards on the board. Sections: overview, spec, tasks, messages, memory, participants, patches, review_artifact, inbox, reviews, followups, reference, decision, records, history, turns, tools and prompts."
            }
            "room_update" => {
                "Save progress, memory, reference, decision, spec, blocker or handoff in this project. During a private panel round your update is sealed with your position."
            }
            "room_task" => {
                "Get, create, claim, update, delegate, offer, accept or release a task. Delegate puts a teammate (owner) to work at once while your turn goes on: with task_id on that card of the board, which keeps its title, text, labels, priority and history, or without task_id on a new card from title and details. The answer says where it stands, and repeating it starts nothing twice. An owner or the status working alone starts nobody. Set next_action_state to ready to schedule a card's own owner. Offer proposes one of your cards to a teammate, who has to accept it. During an independent round, changes are held for reveal."
            }
            "room_review" => {
                "Request independent review with reviewer, text, task_id, revision and optionally files in your project. Inspect captured copies using room_read section review_artifact and query <id>:<path>. Respond with review_id, exact revision, text and verdict, or cancel. Requests during private rounds wait for reveal. A request is a message to one teammate and never a card on the board. The reviewer gets a turn for it, and the answer comes back to your card."
            }
            "room_followup" => {
                "Create a follow-up using assigned_to and text. Use resolve or cancel with followup_id, or resolve a group atomically with followup_ids. Set notify for a new turn. Private rounds deliver requests after reveal. A follow-up is a message to one teammate and never a card on the board. Work for the board is handed out with room_task instead."
            }
            "room_decision" => {
                "Open a panel with a question, criteria and inputs, get panel status, or submit evidence to your current panel. Give your conclusion in your final reply to finish your turn."
            }
            "room_goal" => {
                "Read goal status. The owner agent may request completion or blocking with goal_id and evidence. The change applies on delivery."
            }
            "room_image" => "Read /uploads/<post id> or your /drafts/<id>.",
            "room_markup" => {
                "Annotate an image using a file path, /uploads/<post id> or /drafts/<id> and marks. Use post=false for a draft visible to you."
            }
            "room_skill" => {
                "List or load a project skill by name. Provider skills are also available."
            }
            "room_browser" => {
                "Use this project's shared browser. status shows tabs and control. claim takes control, release leaves the pages open for the team. open takes url. inspect returns page text and element refs. click and type take ref or x/y. type inserts text, select uses ref and option text or value in text. key takes key and modifiers (Alt 1, Ctrl 2, Meta 4, Shift 8). scroll uses delta. back, forward, reload and dialog (accept, text) act on the selected page. screenshot returns pixels and an image_url for room_image or room_markup. new_page takes optional url, select_page and close_page take page ID. An optional page targets a specific tab. stop closes the shared browser."
            }
            "room_release" => {
                "ZeroCollab updates only. Use status (optional id) or intake to read results. Use check with repository, full commit, base and reviews to test your reviewed change. Only the owner-selected release manager can handoff or archive a check_id, set disposition on a handoff_id, list, stage a reviewed commit with repository and reviews, rehearse a release_id and manifest_sha, request its installation with those fields plus expected_manifest_sha and idempotency_key, verify a deployment_id, or rollback with expected_manifest_sha and idempotency_key to the immediately preceding installation. A queued deployment restarts ZeroCollab when turns finish. Stop cancels it."
            }
            "room_repository" => {
                "List linked repositories and request status with action list. Suggest an absolute path with action add (secondary) or replace (primary), reason and optional create. The owner can apply it from Requests. Check state applied before relying on the change."
            }
            "room_team_builder" => {
                "Use get for members, assigned drafts and proposals. Use suggest with reason and member {id, template: existing teammate handle, model, effort, background, rationale}. Submit assigned drafts or challenges with action submit, proposal_id, revision and payload {members, coverage, summary}. The owner can add each teammate from Requests."
            }
            _ => continue,
        };
        item["description"] = json!(description);
        if item["name"] == "room_browser"
            && let Some(fields) = item["inputSchema"]["properties"].as_object_mut()
        {
            fields.retain(|key, _| !matches!(key.as_str(), "fps" | "max_seconds" | "recording_id"));
        }
        if item["name"] == "room_repository" {
            item["inputSchema"]["required"] = json!([]);
        }
        if item["name"] == "room_read" {
            item["inputSchema"]["properties"]["limit"]["default"] = json!(0);
        }
    }
    list.push(turn_tool());
    list.push(plugin_tool());
    V::Array(list)
}

fn matches_schema(rule: &V, val: &V) -> bool {
    if let Some(choices) = rule["anyOf"].as_array() {
        return choices.iter().any(|r| matches_schema(r, val));
    }
    if let Some(options) = rule["enum"].as_array() {
        return options.contains(val);
    }
    match rule["type"].as_str() {
        Some("string") => val.is_string(),
        Some("number") => val.is_number(),
        Some("integer") => val.is_i64() || val.is_u64(),
        Some("boolean") => val.is_boolean(),
        Some("object") => val.is_object(),
        Some("array") => val
            .as_array()
            .is_some_and(|a| a.iter().all(|i| matches_schema(&rule["items"], i))),
        Some("null") => val.is_null(),
        None => rule.as_object().is_some_and(|v| v.is_empty()),
        _ => false,
    }
}
pub fn arguments(name: &str, mut data: V) -> Result<V> {
    let project_turn;
    let spec = if matches!(name, "room_turn" | "room_plugin") {
        project_turn = if name == "room_turn" {
            turn_tool()
        } else {
            plugin_tool()
        };
        &project_turn["inputSchema"]
    } else {
        &tools()
            .iter()
            .find(|t| t["name"] == name)
            .context("Unknown tool")?["inputSchema"]
    };
    let data_has_limit = data.get("limit").is_some();
    let props = spec["properties"].as_object().unwrap();
    let args = data
        .as_object_mut()
        .context("Expected an object of tool arguments")?;
    // SQLite project receipts return numeric IDs. The older wire contract
    // used string IDs. Accept either form on a reply.
    let normalize = |v: &mut V| {
        if let Some(id) = v.as_u64() {
            *v = json!(id.to_string());
        }
    };
    if name == "room_release"
        && let Some(ids) = args.get_mut("reviews").and_then(V::as_array_mut)
    {
        ids.iter_mut().for_each(normalize);
    }
    if matches!(name, "room_review" | "room_followup") {
        for field in ["review_id", "followup_id"] {
            if let Some(id) = args.get_mut(field) {
                normalize(id);
            }
        }
        if let Some(ids) = args.get_mut("followup_ids").and_then(V::as_array_mut) {
            ids.iter_mut().for_each(normalize);
        }
    }
    for (key, rule) in props {
        if let Some(value) = args.get(key) {
            ensure!(matches_schema(rule, value), "Invalid {name} argument {key}")
        } else if (name == "room_turn" && key != "action")
            || (name == "room_repository" && matches!(key.as_str(), "reason" | "path"))
        {
            continue;
        } else {
            args.insert(
                key.clone(),
                rule.get("default")
                    .with_context(|| format!("Missing {key}"))?
                    .clone(),
            );
        }
    }
    ensure!(
        args.keys().all(|key| props.contains_key(key)),
        "Unexpected argument for {name}"
    );
    // Omission differs from explicit null or [] for several room operations.
    let action = args.get("action").and_then(V::as_str).unwrap_or_default();
    let open = action == "open";
    let reopen = action == "reopen";
    let suggest = action == "suggest";
    let record = action == "record_start";
    match name {
        "room_read" if !data_has_limit => {
            args.insert("limit".into(), json!(0));
        }
        "room_task" => {
            if args["close_reason"].is_null() && args["close_pointer"] == "" {
                args.remove("close_reason");
                args.remove("close_pointer");
            } else if args["close_reason"].is_null() {
                args.insert("close_reason".into(), json!(""));
            }
            args.retain(|k, v| !matches!(&**k, "acceptance" | "wait_on") || !v.is_null());
        }
        "room_update" => {
            if args["release_checks"].is_null() {
                args.remove("release_checks");
            }
        }
        "room_review" => args.retain(|k, v| !matches!(&**k, "critical" | "notes") || !v.is_null()),
        "room_followup" => {
            if args["followup_ids"].as_array().is_none_or(Vec::is_empty) {
                args.remove("followup_ids");
            }
        }
        "room_release" => args.retain(|_, v| !v.is_null() && v != ""),
        "room_team_builder" => args.retain(|k, _| suggest || !matches!(&**k, "member" | "reason")),
        "room_decision" => {
            args.retain(|k, _| match &**k {
                "reason" => reopen,
                "message_id" | "question" | "criteria" | "participants" | "inputs" | "task_id" => {
                    open
                }
                _ => true,
            });
            if open {
                for k in ["criteria", "participants", "inputs"] {
                    if args[k].is_null() {
                        args.insert(k.into(), json!([]));
                    }
                }
            }
        }
        "room_browser" => args.retain(|k, v| match &**k {
            "page" | "recording_id" => v != "",
            "x" | "y" => !v.is_null(),
            "fps" | "max_seconds" => record && !v.is_null(),
            _ => true,
        }),
        "room_markup" => {
            if args["marks"].is_null() {
                args.insert("marks".into(), json!([]));
            }
        }
        _ => {}
    }
    Ok(data)
}

fn kind(name: &str) -> Result<&'static str> {
    let ext = name.rsplit_once('.').context("Image extension required")?.1;
    match ext.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => Ok("jpeg"),
        "png" => Ok("png"),
        "gif" => Ok("gif"),
        "webp" => Ok("webp"),
        _ => bail!("Expected PNG, GIF, WebP or JPEG"),
    }
}
fn image(data: String, kind: &str) -> V {
    json!({"type":"image","data":data,"mimeType":format!("image/{kind}")})
}
fn upload(run: &Run, path: &str) -> Result<String> {
    let path = if let Some(rest) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        PathBuf::from(
            std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                .context("Home unavailable")?,
        )
        .join(rest)
    } else {
        PathBuf::from(path)
    };
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .context("Invalid filename")?;
    let fmt = kind(name)?;
    let mut file = File::open(&path).context("Cannot open screenshot")?;
    let meta = file.metadata()?;
    ensure!(meta.is_file(), "Choose an image file");
    let mut data = Vec::new();
    data.try_reserve(usize::try_from(meta.len())?)?;
    file.read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 == meta.len(),
        "Screenshot changed while reading"
    );
    ensure!(
        match fmt {
            "png" => data.starts_with(b"\x89PNG\r\n\x1a\n"),
            "jpeg" => data.starts_with(b"\xff\xd8\xff"),
            "gif" => data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a"),
            "webp" => data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP"),
            _ => false,
        },
        "Screenshot contents disagree with extension"
    );
    run.loopback()?.upload(name, fmt, &data)
}

fn invoke(run: &Run, name: &str, mut args: V) -> Result<V> {
    if run.project() && name == "room_image" {
        let answer = run.send(name, &args, 0)?;
        ensure!(answer["kind"] == "image", "Attachment is not an image");
        let data = answer["encoded"].as_str().context("No image data")?;
        let fmt = if data.starts_with("/9j/") {
            "jpeg"
        } else if data.starts_with("R0lG") {
            "gif"
        } else if data.starts_with("UklG") {
            "webp"
        } else {
            "png"
        };
        return Ok(
            json!({"content":[image(data.into(),fmt),{"type":"text","text":answer["notes"].to_string()}],"isError":false}),
        );
    }
    if name == "room_image" {
        let file = args["url"]
            .as_str()
            .and_then(|s| s.split_once("/uploads/"))
            .context("Expected upload URL")?
            .1;
        let fmt = kind(file)?;
        return Ok(
            json!({"content":[image(STANDARD.encode(run.loopback()?.download(file)?),fmt)],"isError":false}),
        );
    }
    if !run.project() && name == "room_markup" {
        let file = args["image"].as_str().context("Image required")?;
        if !file.contains("/uploads/") {
            args["image"] = V::String(upload(run, file)?);
        }
    }
    let timeout = 0;
    let mut answer = run.send(name, &args, timeout)?;
    if name == "room_plugin" && args["action"] == "call" && answer["content"].is_array() {
        return Ok(answer);
    }
    let pixels = if name == "room_browser" {
        answer.as_object_mut().and_then(|o| o.remove("image"))
    } else {
        None
    };
    let failed = answer.get("error").is_some_and(|v| !v.is_null() && v != "");
    let mut content = vec![json!({"type":"text","text":serde_json::to_string(&answer)?})];
    if let Some(V::String(data)) = pixels
        && !data.is_empty()
    {
        ensure!(data.is_ascii(), "Invalid browser image");
        content.push(image(data, "jpeg"));
    }
    Ok(json!({"content":content,"isError":failed}))
}

fn error(id: &V, code: i32, message: &str) -> V {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
fn dispatch(run: &Run, mut req: V, ready: &mut bool) -> Option<V> {
    if !req.is_object() {
        return Some(error(&V::Null, -32600, "Invalid Request"));
    }
    let id = req["id"].take();
    if req["jsonrpc"] != "2.0" || !req["method"].is_string() {
        return Some(error(&V::Null, -32600, "Invalid Request"));
    }
    if id.is_null() {
        return None;
    }
    if !id.is_string() && !id.is_i64() && !id.is_u64() {
        return Some(error(&V::Null, -32600, "Invalid request ID"));
    }
    let mut params = req["params"].take();
    let result = match req["method"].as_str()? {
        "initialize" => {
            let proposed = params["protocolVersion"].as_str().unwrap_or_default();
            let version = if PROTOCOLS.contains(&proposed) {
                proposed
            } else {
                PROTOCOLS[3]
            };
            *ready = true;
            json!({"protocolVersion":version,"capabilities":{"tools":{"listChanged":false}},"serverInfo":{"name":"project_room","version":env!("CARGO_PKG_VERSION")},"instructions":if run.project(){json!("Coordinate work in the current project. The acting identity comes from the active turn. All your usual tools remain available.")}else{CONTRACT["instructions"].clone()}})
        }
        "ping" => json!({}),
        _ if !*ready => return Some(error(&id, -32002, "Initialize the room first")),
        "tools/list" => {
            let available = if run.project() { project_tools() } else { json!(tools()) };
            let count = available.as_array().map_or(0, Vec::len);
            let _ = run.send("tools_listed", &json!({"count":count}), 3);
            json!({"tools":available})
        }
        "tools/call" => {
            let args = params
                .get_mut("arguments")
                .map(V::take)
                .unwrap_or_else(|| json!({}));
            let name = params["name"].as_str().unwrap_or_default();
            if !(run.project() && name == "room_turn") && !tools().iter().any(|x| x["name"] == name) {
                return Some(error(&id, -32602, "Unknown tool"));
            }
            match arguments(name, args).and_then(|inbound| invoke(run, name, inbound)) {
                Ok(value) => value,
                Err(e) => json!({"content":[{"type":"text","text":e.to_string()}],"isError":true}),
            }
        }
        _ => return Some(error(&id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

pub fn serve(run: &Run, mut input: impl BufRead, mut output: impl Write) -> Result<()> {
    let mut line = Vec::with_capacity(4096);
    let mut encoded = Vec::with_capacity(4096);
    let mut ready = false;
    loop {
        line.clear();
        let n = input.read_until(b'\n', &mut line)?;
        if n == 0 {
            break;
        }
        let reply = {
            match serde_json::from_slice(&line) {
                Err(_) => error(&V::Null, -32700, "Invalid JSON"),
                Ok(req) => match dispatch(run, req, &mut ready) {
                    Some(reply) => reply,
                    None => continue,
                },
            }
        };
        encoded.clear();
        serde_json::to_writer(&mut encoded, &reply)?;
        encoded.push(b'\n');
        output.write_all(&encoded)?;
        output.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn room_turn_is_available_through_project_tools_and_cli_arguments() {
        let list = project_tools();
        assert!(list.as_array().unwrap().iter().any(|t| t["name"] == "room_turn"));
        let handoff = json!({"action":"handoff","to":"opus"});
        assert_eq!(arguments("room_turn", handoff.clone()).unwrap(), handoff);
        assert!(arguments("room_turn", json!({})).is_err());
        assert!(arguments("room_turn", json!({"action":"vote","vote":"maybe"})).is_err());
        let hand_out = json!({"action":"delegate","tasks":[{"to":"opus","task_id":"d68905b1178a"}]});
        assert_eq!(arguments("room_turn", hand_out.clone()).unwrap(), hand_out);
    }

    #[test]
    fn all_descriptors_validate() {
        assert_eq!(tools().len(), 14);
        for spec in tools() {
            let mut args = json!({});
            for k in spec["inputSchema"]["required"]
                .as_array()
                .into_iter()
                .flatten()
            {
                args[k.as_str().unwrap()] = json!("present");
            }
            arguments(spec["name"].as_str().unwrap(), args).unwrap();
        }
    }
    #[test]
    fn omission_vs_clear() {
        let omitted = arguments("room_task", json!({"action":"get"})).unwrap();
        assert!(omitted.get("wait_on").is_none());
        let clear = arguments("room_task", json!({"action":"update","wait_on":[]})).unwrap();
        assert_eq!(clear["wait_on"], json!([]));
        assert!(arguments("room_task", json!({"action":"claim","paths":[4]})).is_err());
        assert!(
            arguments(
                "room_task",
                json!({"action":"accept","owner":"me","authority":"admin"})
            )
            .is_err()
        );
        assert!(arguments("room_release", json!({"action":"invent"})).is_err());
        assert!(
            arguments("room_decision", json!({"action":"get"}))
                .unwrap()
                .get("inputs")
                .is_none()
        );
    }
}
