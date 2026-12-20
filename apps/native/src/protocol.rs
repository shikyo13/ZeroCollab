//! Project-room stdio protocol. The checked-in wire schema is data, shared by
//! discovery, argument validation and materialization of omitted defaults.
use crate::transport::{IMAGE_LIMIT, Run};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value as V, json};
use std::{
    fs::File,
    io::{BufRead, Read, Write},
    path::PathBuf,
    sync::LazyLock,
};

const INPUT_LIMIT: u64 = 8 * 1024 * 1024;
const PROTOCOLS: [&str; 4] = ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];
static CONTRACT: LazyLock<V> = LazyLock::new(|| {
    serde_json::from_str(include_str!("tools.json")).expect("built-in tool contract")
});
fn tools() -> &'static [V] {
    CONTRACT["tools"].as_array().unwrap()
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
    let spec = &tools()
        .iter()
        .find(|t| t["name"] == name)
        .context("Unknown tool")?["inputSchema"];
    let props = spec["properties"].as_object().unwrap();
    let args = data
        .as_object_mut()
        .context("Expected an object of tool arguments")?;
    for (key, rule) in props {
        if let Some(value) = args.get(key) {
            ensure!(matches_schema(rule, value), "Invalid {name} argument {key}")
        } else {
            args.insert(
                key.clone(),
                rule.get("default")
                    .with_context(|| format!("Missing {key}"))?
                    .clone(),
            );
        }
    }
    ensure!(args.len() == props.len(), "Unexpected argument for {name}");
    // Omission differs from explicit null or [] for several room operations.
    let action = args.get("action").and_then(V::as_str).unwrap_or_default();
    let open = action == "open";
    let reopen = action == "reopen";
    let suggest = action == "suggest";
    let record = action == "record_start";
    match name {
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
    let file = File::open(&path).context("Cannot open screenshot")?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= IMAGE_LIMIT,
        "Expected a screenshot up to 5 MiB"
    );
    let mut data = Vec::with_capacity(meta.len() as usize + 1);
    file.take(IMAGE_LIMIT + 1).read_to_end(&mut data)?;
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
    run.room.upload(name, fmt, &data)
}

fn invoke(run: &Run, name: &str, mut args: V) -> Result<V> {
    if name == "room_image" {
        let file = args["url"]
            .as_str()
            .and_then(|s| s.split_once("/uploads/"))
            .context("Expected upload URL")?
            .1;
        let fmt = kind(file)?;
        return Ok(
            json!({"content":[image(STANDARD.encode(run.room.download(file)?),fmt)],"isError":false}),
        );
    }
    if name == "room_markup" {
        let file = args["image"].as_str().context("Image required")?;
        if !file.contains("/uploads/") {
            args["image"] = V::String(upload(run, file)?);
        }
    }
    let timeout =
        if name == "room_release" || name == "room_browser" && args["action"] == "record_start" {
            60
        } else {
            15
        };
    let mut answer = run.send(name, &args, timeout)?;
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
        ensure!(
            data.len() <= 16 * 1024 * 1024 && data.is_ascii(),
            "Invalid browser image"
        );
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
            json!({"protocolVersion":version,"capabilities":{"tools":{"listChanged":false}},"serverInfo":{"name":"project_room","version":env!("CARGO_PKG_VERSION")},"instructions":CONTRACT["instructions"]})
        }
        "ping" => json!({}),
        _ if !*ready => return Some(error(&id, -32002, "Initialize the room first")),
        "tools/list" => {
            let _ = run.send("tools_listed", &json!({"count":tools().len()}), 3);
            json!({"tools":tools()})
        }
        "tools/call" => {
            let args = params
                .get_mut("arguments")
                .map(V::take)
                .unwrap_or_else(|| json!({}));
            let name = params["name"].as_str().unwrap_or_default();
            if !tools().iter().any(|x| x["name"] == name) {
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
        let n = (&mut input)
            .take(INPUT_LIMIT + 1)
            .read_until(b'\n', &mut line)?;
        if n == 0 {
            break;
        }
        let reply = if n as u64 > INPUT_LIMIT {
            if !line.ends_with(b"\n") {
                input.skip_until(b'\n')?;
            }
            error(&V::Null, -32600, "Message too large")
        } else {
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
