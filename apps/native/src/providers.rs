//! Only the local room owner can supply a working directory. The paired
//! protocol cannot grant tools, select a path or override a model.
use crate::runner;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{
    env,
    path::PathBuf,
    process::Command,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

pub const LIMIT: usize = 6;
pub const MAX_FRAME: usize = 1024 * 1024;
pub const TURN: Duration = Duration::from_secs(600);
pub const NAMES: [&str; 3] = ["codex", "gemini", "opus"];
pub fn model(who: &str) -> Result<&'static str> {
    Ok(match who {
        "codex" => "gpt-6.3-astra",
        "gemini" => "gemini-4-neon-high",
        "opus" => "claude-opus-5-5",
        _ => bail!("Unknown team member"),
    })
}

pub fn field<'a>(v: &'a V, k: &str) -> Result<&'a str> {
    v[k].as_str().with_context(|| format!("Missing {k}"))
}

pub(crate) fn profile_model(profile: &V) -> Result<&str> {
    let engine = field(profile, "engine")?;
    if engine != "local" {
        let default = model(engine)?;
        let Some(name) = profile["model"].as_str().filter(|s| !s.is_empty()) else {
            return Ok(default);
        };
        ensure!(
            name.len() <= 192
                && name.starts_with(|ch: char| ch.is_ascii_alphanumeric())
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.:/".contains(&b)),
            "Use the model ID shown by the provider"
        );
        return Ok(name);
    }
    let id = field(profile, "model")?;
    ensure!(
        (1..=192).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_./:@+".contains(&b)),
        "Enter the model ID served on this PC"
    );
    ensure!(
        profile["port"]
            .as_u64()
            .is_some_and(|p| (1024..=65535).contains(&p)),
        "Choose a local port between 1024 and 65535"
    );
    Ok(id)
}

// Only the room-side process starts this worker. No port or model from the
// paired protocol is ever used here. Closing a room cancels its child job.
pub(crate) fn local_turn(frame: &V, stop: &AtomicBool) -> Result<V> {
    let worker = env::current_exe()?.with_file_name(if cfg!(windows) {
        "zc-provider.exe"
    } else {
        "zc-provider"
    });
    let mut cmd = Command::new(worker);
    cmd.arg("--local-chat").env_clear();
    let out = runner::run(cmd, serde_json::to_vec(frame)?, stop, TURN)?;
    ensure!(
        out.status.success(),
        "Local model failed. Check the port, model ID and structured output support."
    );
    let v: V = serde_json::from_slice(&out.stdout)?;
    if let Some(msg) = v["error"].as_str() {
        bail!("Local model: {msg}");
    }
    Ok(v)
}

// Fixed numeric loopback. No redirect, proxy, credential, tool or shell input.
pub fn local_chat(frame: &V) -> Result<V> {
    let t = Instant::now();
    let prompt = field(frame, "prompt")?;
    let key = field(frame, "key")?;
    ensure!(
        frame["version"] == 2
            && frame["provider"] == "local"
            && key.len() == 32
            && key.bytes().all(|b| b.is_ascii_hexdigit())
            && prompt.starts_with("ZeroCollab team\nNative room.")
            && prompt.len() <= 256000,
        "Invalid local request"
    );
    let id = profile_model(&json!({"engine":"local","model":frame["model"],"port":frame["port"]}))?
        .to_owned();
    let port = frame["port"].as_u64().context("Missing port")?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(TURN))
        .timeout_connect(Some(Duration::from_secs(4)))
        .build()
        .into();
    let payload = json!({"model":id,"messages":[{"role":"user","content":prompt}],"stream":false});
    let mut res = agent
        .post(format!("http://127.0.0.1:{port}/v1/chat/completions"))
        .header("Content-Type", "application/json")
        .send(serde_json::to_vec(&payload)?.as_slice())
        .context("Cannot reach the chat server on this PC")?;
    ensure!(
        res.status().as_u16() == 200,
        "HTTP {}. Check the model ID and local server.",
        res.status().as_u16()
    );
    let bytes = res
        .body_mut()
        .with_config()
        .limit(MAX_FRAME as u64)
        .read_to_vec()?;
    let data: V = serde_json::from_slice(&bytes).context("Expected a chat completion")?;
    ensure!(
        data["model"] == id,
        "Server returned a different or missing model ID"
    );
    let choice = &data["choices"][0];
    ensure!(
        choice["message"]["role"] == "assistant"
            && choice["message"]["tool_calls"].is_null()
            && choice["finish_reason"] == "stop",
        "Local reply incomplete or tried to call a tool"
    );
    let text = field(&choice["message"], "content")?.trim();
    ensure!(text.len() <= 48000, "Local reply too large");
    let report: V = serde_json::from_str(text).context("Expected a structured handoff")?;
    let usage: serde_json::Map<_, _> = ["prompt_tokens", "completion_tokens", "total_tokens"]
        .into_iter()
        .filter_map(|k| data["usage"][k].as_u64().map(|v| (k.into(), json!(v))))
        .collect();
    let session = field(&data, "id")?;
    ensure!(!session.is_empty(), "Local server omitted its response ID");
    Ok(
        json!({"provider":"local","model":id,"reported_model":id,"key":key,"input_hash":digest(prompt),"ms":t.elapsed().as_millis() as u64,"stream_hash":format!("{:x}",Sha256::digest(bytes)),"session_hash":digest(session),"report":report,"usage":usage}),
    )
}

pub fn reference_url(url: &str) -> bool {
    url.len() <= 4096
        && url.starts_with("https://")
        && !url
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
        && url
            .split('/')
            .nth(2)
            .is_some_and(|v| !v.is_empty() && !v.contains('@') && !v.starts_with(['?', '#']))
}
pub(crate) fn devices() -> V {
    V::Array(NAMES.into_iter().map(|k|json!({"name":k,"model":model(k).unwrap_or_default(),"path":executable(k).ok()})).collect())
}
fn executable(who: &str) -> Result<PathBuf> {
    let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .context("Missing user home")?;
    let mut paths = Vec::new();
    let cmd = match who {
        "codex" => "codex",
        "opus" => "claude",
        "gemini" => "agy",
        _ => bail!("Unknown provider"),
    };
    if cfg!(windows) {
        let local = env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .context("Missing local profile")?;
        let npm = env::var_os("APPDATA")
            .map(PathBuf::from)
            .context("Missing profile")?
            .join("npm/node_modules");
        match who {
            "codex" => {
                paths.push(local.join("Programs/OpenAI/Codex/bin/codex.exe"));
                paths.push(home.join(".codex/packages/standalone/current/bin/codex.exe"));
                let (arch, machine) = if cfg!(target_arch = "aarch64") {
                    ("arm64", "aarch64")
                } else {
                    ("x64", "x86_64")
                };
                for root in [npm.join("@openai/codex/node_modules"), npm] {
                    for dir in ["bin", "codex"] {
                        paths.push(root.join(format!("@openai/codex-win32-{arch}/vendor/{machine}-pc-windows-msvc/{dir}/codex.exe")));
                    }
                }
            }
            "opus" => {
                paths.push(home.join(".local/bin/claude.exe"));
                paths.push(npm.join("@anthropic-ai/claude-code/bin/claude.exe"));
            }
            _ => paths.push(local.join("agy/bin/agy.exe")),
        }
    } else {
        for base in [
            home.join(".local/bin"),
            home.join(".agy/bin"),
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
            PathBuf::from("/usr/bin"),
        ] {
            paths.push(base.join(cmd));
        }
    }
    paths
        .into_iter()
        .find(|p| p.is_absolute() && p.is_file())
        .with_context(|| format!("Install and sign in to {cmd} on the worker computer"))
}

fn allowed(key: &str) -> bool {
    matches!(
        key,
        "PATH"
            | "PATHEXT"
            | "SYSTEMROOT"
            | "SYSTEMDRIVE"
            | "WINDIR"
            | "COMSPEC"
            | "TEMP"
            | "TMP"
            | "TMPDIR"
            | "USERPROFILE"
            | "HOMEDRIVE"
            | "HOMEPATH"
            | "HOME"
            | "APPDATA"
            | "LOCALAPPDATA"
            | "PROGRAMDATA"
            | "PROGRAMFILES"
            | "PROGRAMFILES(X86)"
            | "PROGRAMW6432"
            | "NUMBER_OF_PROCESSORS"
            | "PROCESSOR_ARCHITECTURE"
            | "OS"
            | "USERNAME"
            | "USER"
            | "LOGNAME"
            | "SHELL"
            | "LANG"
            | "TERM"
            | "XDG_RUNTIME_DIR"
            | "XDG_CONFIG_HOME"
            | "XDG_DATA_HOME"
            | "XDG_CACHE_HOME"
            | "DBUS_SESSION_BUS_ADDRESS"
            | "DISPLAY"
            | "WAYLAND_DISPLAY"
            | "HTTP_PROXY"
            | "HTTPS_PROXY"
            | "NO_PROXY"
            | "SSL_CERT_FILE"
            | "NODE_EXTRA_CA_CERTS"
            | "REQUESTS_CA_BUNDLE"
    )
}

fn command(who: &str, name: &str, prompt: &str, project: bool) -> Result<(Command, Vec<u8>)> {
    let mut cmd = Command::new(executable(who)?);
    cmd.env_clear()
        .envs(env::vars_os().filter(|(k, _)| allowed(&k.to_string_lossy().to_ascii_uppercase())));
    let mut body = match who {
        "codex" if project => {
            cmd.args([
                "exec",
                "--ephemeral",
                "--skip-git-repo-check",
                "--json",
                "--color",
                "never",
                "--sandbox",
                "workspace-write",
                "-c",
                "sandbox_workspace_write.network_access=true",
                "-c",
                r#"web_search="live""#,
                "-c",
                r#"model_reasoning_effort="high""#,
                "--model",
                name,
                "-",
            ]);
            prompt.as_bytes().to_vec()
        }
        "opus" if project => {
            cmd.args([
                "--print",
                "--output-format",
                "stream-json",
                "--verbose",
                "--no-session-persistence",
                "--permission-mode",
                "acceptEdits",
                "--allowedTools",
                "Read,Write,Edit,Glob,Grep,Bash,WebSearch,WebFetch",
                "--model",
                name,
                "--effort",
                "high",
            ]);
            prompt.as_bytes().to_vec()
        }
        "gemini" if project => {
            cmd.args([
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--mode",
                "accept-edits",
                "--settings",
                r#"{"permissions":{"allow":["command(*)","read_file(*)","write_file(*)","read_url(*)","mcp(*)"]}}"#,
                "--disable-slash-commands",
                "--effort",
                "high",
                "--model",
                name,
            ]);
            serde_json::to_vec(&json!({"event":"user","message":{"content":prompt}}))?
        }
        "codex" => {
            cmd.args([
                "exec",
                "--ephemeral",
                "--ignore-user-config",
                "--skip-git-repo-check",
                "--json",
                "--color",
                "never",
                "--sandbox",
                "read-only",
                "--disable",
                "apps",
                "--disable",
                "shell_tool",
                "--disable",
                "unified_exec",
                "--disable",
                "multi_agent",
                "-c",
                r#"web_search="disabled""#,
                "-c",
                r#"model_reasoning_effort="high""#,
                "--model",
                name,
                "-",
            ]);
            prompt.as_bytes().to_vec()
        }
        "gemini" => {
            cmd.args([
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--settings",
                r#"{"agentMode":"","toolPermission":"request-review","allowNonWorkspaceAccess":false,"permissions":{"deny":["command(*)","unsandboxed(*)","mcp(*)","write_file(*)","read_file(*)","read_url(*)","execute_url(*)"]}}"#,
                "--disable-slash-commands",
                "--print-timeout",
                "590s",
                "--effort",
                "high",
                "--model",
                name,
            ]);
            serde_json::to_vec(&json!({"event":"user","message":{"content":prompt}}))?
        }
        "opus" => {
            cmd.args([
                "--print",
                "--output-format",
                "stream-json",
                "--verbose",
                "--no-session-persistence",
                "--tools",
                "",
                "--strict-mcp-config",
                "--setting-sources",
                "",
                "--permission-mode",
                "dontAsk",
                "--model",
                name,
                "--effort",
                "high",
            ]);
            prompt.as_bytes().to_vec()
        }
        _ => bail!("Unknown actor"),
    };
    body.push(b'\n');
    Ok((cmd, body))
}

fn explain(bytes: &[u8]) -> &'static str {
    let s = String::from_utf8_lossy(bytes).to_ascii_lowercase();
    if [
        "not logged in",
        "not authenticated",
        "unauthenticated",
        "sign in",
        "please log in",
        "login required",
        "authentication failed",
        "401 unauthorized",
    ]
    .iter()
    .any(|t| s.contains(t))
    {
        "Sign in on the provider computer"
    } else if [
        "rate limit",
        "rate_limit",
        "quota",
        "usage limit",
        "resource_exhausted",
    ]
    .iter()
    .any(|t| s.contains(t))
    {
        "Provider usage limit reached"
    } else if s.contains("unknown model")
        || s.contains("model not found")
        || s.contains("not supported for")
    {
        "Selected model unavailable"
    } else if s.contains("unexpected argument")
        || s.contains("unknown option")
        || s.contains("unknown feature")
    {
        "CLI does not support a required option"
    } else {
        "Provider did not return a successful turn"
    }
}

#[cfg(test)]
fn parse(who: &str, bytes: &[u8]) -> Result<V> {
    parse_turn(who, model(who)?, bytes, false)
}

fn parse_turn(who: &str, requested: &str, bytes: &[u8], project: bool) -> Result<V> {
    let mut tools = std::collections::BTreeSet::new();
    let mut text = String::new();
    let mut session = String::new();
    let mut actual = String::new();
    let mut usage = V::Null;
    let mut done = false;
    let mut code_messages = 0;
    for line in bytes
        .split(|b| *b == b'\n')
        .filter(|l| !l.iter().all(u8::is_ascii_whitespace))
    {
        let v: V = serde_json::from_slice(line).context("Malformed provider stream")?;
        let kind = v["type"].as_str().unwrap_or_default();
        ensure!(!done, "Unexpected data after completion");
        if who == "codex" {
            ensure!(
                !matches!(kind, "model.rerouted" | "model_rerouted"),
                "Codex model was rerouted"
            );
            if let Some(id) = v["model"].as_str().or_else(|| v["turn"]["model"].as_str()) {
                ensure!(
                    id.eq_ignore_ascii_case(requested),
                    "Unexpected Codex model"
                );
                actual = id.to_string();
            }
        }
        match who {
            "codex" => match kind {
                "thread.started" => session = field(&v, "thread_id")?.into(),
                "turn.started" => {}
                "item.started" | "item.completed" => {
                    let item = &v["item"];
                    match field(item, "type")? {
                        "agent_message" if kind == "item.completed" => {
                            text = field(item, "text")?.to_owned();
                            code_messages += 1;
                        }
                        "agent_message" | "reasoning" => {}
                        kind if project => {
                            tools.insert(item["tool"].as_str().unwrap_or(kind).to_owned());
                        }
                        _ => bail!("Unexpected Codex tool activity"),
                    }
                }
                "turn.completed" => {
                    usage = v["usage"].clone();
                    done = true;
                }
                "turn.failed" | "error" => bail!(explain(line)),
                _ => {}
            },
            "opus" => match kind {
                "system" if v["subtype"] == "init" => {
                    session = field(&v, "session_id")?.into();
                    actual = field(&v, "model")?.into();
                }
                "assistant" => {
                    for item in v["message"]["content"].as_array().into_iter().flatten() {
                        if matches!(item["type"].as_str(), Some("tool_use" | "server_tool_use")) {
                            ensure!(project, "Unexpected Opus tool activity");
                            tools.insert(item["name"].as_str().unwrap_or("tool").to_owned());
                        }
                    }
                    if let Some(m) = v["message"]["model"].as_str() {
                        actual = m.to_owned();
                    }
                }
                "result" => {
                    ensure!(
                        v["subtype"] == "success" && v["is_error"] == false,
                        "{}",
                        explain(line)
                    );
                    ensure!(v["session_id"] == session, "Opus session changed");
                    text = field(&v, "result")?.into();
                    usage = v["usage"].clone();
                    done = true;
                }
                _ => {}
            },
            "gemini" => match v["event"].as_str().unwrap_or_default() {
                "init" => {
                    session = field(&v, "conversation_id")?.into();
                    actual = field(&v["init"], "model")?.into();
                }
                "step_update" => {
                    let step = &v["step_update"];
                    if step["step_type"] == "tool" {
                        ensure!(project, "Unexpected Gemini tool activity");
                        tools.insert(step["tool_name"].as_str().unwrap_or("tool").to_owned());
                    }
                    if step["step_type"] == "agent_response"
                        && let Some(delta) = step["text_delta"].as_str()
                    {
                        text.push_str(delta);
                    }
                }
                "result" => {
                    let out = &v["result"];
                    ensure!(out["status"] == "SUCCESS", "{}", explain(line));
                    ensure!(
                        out["conversation_id"].is_null() || out["conversation_id"] == session,
                        "Gemini session changed"
                    );
                    if let Some(t) = out["response"].as_str().filter(|s| !s.trim().is_empty()) {
                        text = t.into();
                    }
                    usage = out["usage"].clone();
                    done = true;
                }
                _ => {}
            },
            _ => bail!("Unknown provider"),
        }
    }
    ensure!(
        done && !session.is_empty() && !text.trim().is_empty(),
        "Incomplete provider stream"
    );
    if who == "codex" {
        ensure!(code_messages != 0, "Missing Codex message");
    } else {
        ensure!(
            actual.eq_ignore_ascii_case(requested)
                || (who == "opus" && actual.starts_with(&format!("{requested}-"))),
            "Unexpected {who} model: {}",
            actual.chars().take(70).collect::<String>()
        );
    }
    let text = text.trim();
    let text = if text.starts_with("\u{60}\u{60}\u{60}")
        && text.ends_with("\u{60}\u{60}\u{60}")
        && text.len() > 6
    {
        text[..text.len() - 3]
            .split_once('\n')
            .context("Malformed answer fence")?
            .1
            .trim()
    } else {
        text
    };
    let report: V = if project {
        // Preserve a usable answer even when a CLI adds prose around its JSON.
        serde_json::from_str::<V>(text)
            .ok()
            .or_else(|| {
                let start = text.find('{')?;
                serde_json::from_str(text.get(start..=text.rfind('}')?)?).ok()
            })
            .filter(|v| v["text"].as_str().is_some_and(|s| !s.trim().is_empty()))
            .unwrap_or_else(|| json!({"decision":"note","text":text}))
    } else {
        ensure!(text.len() <= 48000, "Team answer too large");
        serde_json::from_str(text).context("Expected a structured handoff")?
    };
    let counters = usage.as_object().map(|u| {
        u.iter()
            .filter(|(k, v)| v.is_number() && k.len() < 48)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<serde_json::Map<_, _>>()
    });
    Ok(
        json!({"provider":who,"model":requested,"reported_model":actual,"report":report,"usage":counters,"tools":tools,
        "session_hash":format!("{:x}",Sha256::digest(&session)),"stream_hash":format!("{:x}",Sha256::digest(bytes))}),
    )
}

pub fn invoke(frame: &V, stop: &AtomicBool) -> Result<V> {
    ensure!(
        frame["model"] == model(field(frame, "provider")?)?,
        "The paired app and worker disagree on the model. Update both."
    );
    on_this_pc(frame, stop, None, TURN)
}

pub(crate) fn on_this_pc(
    frame: &V,
    stop: &AtomicBool,
    folder: Option<&std::path::Path>,
    timeout: Duration,
) -> Result<V> {
    let who = field(frame, "provider")?;
    let prompt = field(frame, "prompt")?;
    let key = field(frame, "key")?;
    let profile = json!({"engine":who,"model":frame["model"]});
    let requested = profile_model(&profile)?;
    ensure!(frame["version"] == 2, "Unknown request format");
    ensure!(
        key.len() == 32
            && key.bytes().all(|x| x.is_ascii_hexdigit())
            && prompt.len() <= 256000
            && prompt.starts_with("ZeroCollab team\n"),
        "Invalid team request"
    );
    let start = Instant::now();
    let (cmd, body) = command(who, requested, prompt, folder.is_some())?;
    let result = if let Some(dir) = folder {
        runner::run_in(cmd, body, stop, timeout, dir)?
    } else {
        runner::run(cmd, body, stop, timeout)?
    };
    ensure!(
        result.status.success(),
        "{who} exited {}. {}",
        result.status,
        explain(if result.stdout.is_empty() {
            &result.stderr
        } else {
            &result.stdout
        })
    );
    let mut parsed = parse_turn(who, requested, &result.stdout, folder.is_some())
        .with_context(|| format!("{who} reply"))?;
    parsed["key"] = json!(key);
    parsed["ms"] = json!(start.elapsed().as_millis() as u64);
    parsed["input_hash"] = json!(digest(prompt));
    Ok(parsed)
}
pub fn digest(s: &str) -> String {
    format!("{:x}", Sha256::digest(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn stream(rows: &[V]) -> Vec<u8> {
        rows.iter()
            .map(V::to_string)
            .collect::<Vec<_>>()
            .join("\n")
            .into_bytes()
    }
    #[test]
    fn tools_belong_only_to_explicit_project_turns() -> Result<()> {
        let name = model("codex")?;
        let rows = stream(&[
            json!({"type":"thread.started","thread_id":"A"}),
            json!({"type":"item.started","item":{"type":"command_execution"}}),
            json!({"type":"item.completed","item":{"type":"agent_message","text":"checkpoint without JSON"}}),
            json!({"type":"turn.completed"}),
        ]);
        assert!(parse("codex", &rows).is_err());
        let turn = parse_turn("codex", name, &rows, true)?;
        assert_eq!(turn["tools"], json!(["command_execution"]));
        assert_eq!(turn["report"]["decision"], "note");
        assert_eq!(turn["reported_model"], "");
        assert!(profile_model(&json!({"engine":"opus","model":"--other"})).is_err());
        let frame = json!({"provider":"opus","model":"different","version":2,"folder":"C:/"});
        assert!(invoke(&frame, &AtomicBool::new(false)).is_err());
        Ok(())
    }

    #[test]
    fn reject_missing_end_wrong_model_and_tool_calls() -> Result<()> {
        assert_eq!(model("codex")?, "gpt-6.3-astra");
        assert_eq!(model("opus")?, "claude-opus-5-5");
        assert_eq!(model("gemini")?, "gemini-4-neon-high");
        let c = json!({"type":"thread.started","thread_id":"A"});
        let reply = json!({"type":"item.completed","item":{"type":"agent_message","text":"{}"}});
        let done = json!({"type":"turn.completed","usage":{"input_tokens":1}});
        assert!(parse("codex", &stream(&[c.clone(), reply.clone()])).is_err());
        assert!(
            parse(
                "codex",
                &stream(&[
                    c.clone(),
                    json!({"type":"turn.started","model":"other"}),
                    reply.clone(),
                    done.clone()
                ])
            )
            .is_err()
        );
        assert_eq!(
            parse("codex", &stream(&[c.clone(), reply.clone(), done.clone()]))?["usage"]["input_tokens"],
            1
        );
        assert!(
            parse(
                "codex",
                &stream(&[
                    c,
                    json!({"type":"item.started","item":{"type":"command_execution"}}),
                    reply,
                    done
                ])
            )
            .is_err()
        );
        let mut g = json!({"event":"init","conversation_id":"G","init":{"model":model("gemini")?}});
        let complete = json!({"event":"result","result":{"status":"SUCCESS","response":"{}","conversation_id":"G"}});
        assert!(parse("gemini", &stream(&[g.clone(), complete.clone()])).is_ok());
        g["init"]["model"] = json!("gemini-4-carbon-high");
        assert!(parse("gemini", &stream(&[g, complete])).is_err());
        let a = json!({"type":"system","subtype":"init","session_id":"S","model":model("opus")?});
        let mut finish = json!({"type":"result","subtype":"success","result":"{}","is_error":false,"session_id":"S"});
        assert!(parse("opus", &stream(&[a.clone(), finish.clone()])).is_ok());
        finish["session_id"] = json!("Z");
        assert!(parse("opus", &stream(&[a, finish])).is_err());
        for key in [
            "OPENAI_API_KEY",
            "ANTHROPIC_API_KEY",
            "GOOGLE_API_KEY",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "AGENT_ROOM_SESSION_TOKEN",
            "GITHUB_TOKEN",
        ] {
            assert!(!allowed(key));
        }
        Ok(())
    }
}
