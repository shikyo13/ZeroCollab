//! The native process owns exactly one supervised managed room. Like the previous
//! desktop, it uses a private pipe, a short environment allowlist and the room writer.
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value as V;
use std::{
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};
use zerocollab::session::Source;
const DEFAULT_ROOM: &str = r#"[server]
host = "127.0.0.1"
port = 8300
data_dir = "./data"

[runtime]
automatic_tool_approvals = false

[agents.codex]
command = "codex"
managed = true
provider = "codex"
label = "Codex"
model = "gpt-6.3-astra"
effort = "high"

[agents.opus]
command = "claude"
managed = true
provider = "claude"
label = "Opus"
model = "claude-opus-5-5"
effort = "high"

[agents.gemini]
command = "agy"
managed = true
provider = "antigravity"
label = "Gemini"
model = "gemini-4-neon-high"

[routing]
default = "none"
max_agent_hops = 4

[mcp]
http_port = 8200
sse_port = 8201

[images]
upload_dir = "./uploads"
max_size_mb = 10
"#;
pub struct Owner {
    child: Child,
    closed: mpsc::Receiver<()>,
    stopped: bool,
}
impl Owner {
    pub fn start(root: PathBuf, create: bool) -> Result<(Self, Source)> {
        use std::fs;
        ensure!(
            root.is_absolute()
                && root.has_root()
                && !root.to_string_lossy().starts_with(r"\")
                && root
                    .components()
                    .all(|c| !matches!(c, std::path::Component::ParentDir)),
            "Choose an absolute local room path"
        );
        let home = std::env::current_exe()?
            .parent()
            .context("Installation directory missing")?
            .join("room");
        let python = home.join("python/python.exe");
        let packages = home.join("python/Lib/site-packages");
        let entry = home.join("desktop_host.py");
        ensure!(
            entry.is_file() && packages.is_dir() && python.is_file(),
            "Install the complete Native room runtime"
        );
        if create {
            let parent = root.parent().context("Choose a new subfolder")?;
            ensure!(parent.is_dir(), "Choose an existing parent folder");
            fs::create_dir(&root)
                .context("The requested folder already exists or cannot be created")?;
            fs::create_dir(root.join("data"))?;
            fs::create_dir(root.join("uploads"))?;
            let mut f = fs::File::create_new(root.join("config.toml"))?;
            f.write_all(DEFAULT_ROOM.as_bytes())?;
            f.sync_all()?;
        }
        ensure!(
            root.join("config.toml").is_file(),
            "Select a room with config.toml"
        );
        let profile = PathBuf::from(std::env::var_os("APPDATA").context("Missing profile")?)
            .join("ZeroCollab-Desktop/profile");
        let mut cmd = Command::new(python);
        cmd.current_dir(&home)
            .args(["-I", "-B", "-u"])
            .arg(entry)
            .arg("--owner")
            .arg(std::process::id().to_string())
            .arg("--profile")
            .arg(&profile)
            .arg("--expected-profile")
            .arg(&profile)
            .arg("--packages")
            .arg(packages)
            .arg("--room-root")
            .arg(&root)
            .env_clear();
        for k in [
            "PATH",
            "SystemRoot",
            "WINDIR",
            "TEMP",
            "TMP",
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramW6432",
            "HOME",
            "CODEX_HOME",
            "CLAUDE_CONFIG_DIR",
        ] {
            if let Some(v) = std::env::var_os(k) {
                cmd.env(k, v);
            }
        }
        let diag = profile
            .parent()
            .context("Profile folder")?
            .join("diagnostics");
        fs::create_dir_all(&diag)?;
        let log = fs::File::create_new(diag.join(format!(
                "native-{}-{}.log",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_millis()
            )))?;
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(log)
            .creation_flags(0x08000000)
            .spawn()
            .context("Cannot start the managed engine")?;
        let out = child.stdout.take().unwrap();
        let (send, ready) = mpsc::channel();
        let (finish, closed) = mpsc::channel();
        let owner = Self {
            child,
            closed,
            stopped: false,
        };
        std::thread::Builder::new()
            .name("room-supervisor".into())
            .spawn(move || {
                let mut stream = BufReader::new(out);
                let mut buf = Vec::with_capacity(1024);
                loop {
                    buf.clear();
                    let Ok(1..=4096) = stream.by_ref().take(4097).read_until(b'\n', &mut buf)
                    else {
                        break;
                    };
                    let Ok(v) = serde_json::from_slice::<V>(&buf) else {
                        break;
                    };
                    match v["type"].as_str() {
                        Some("ready") if v["mode"] == "desktop" => {
                            if let (Some(p), Some(t)) = (
                                v["port"].as_u64().and_then(|p| u16::try_from(p).ok()),
                                v["token"].as_str(),
                            ) && p >= 1024
                                && t.len() == 64
                                && t.bytes().all(|b| b.is_ascii_hexdigit())
                            {
                                let _ = send.send(Ok(Source::Hosted {
                                    port: p,
                                    token: t.to_owned(),
                                }));
                            } else {
                                let _ =
                                    send.send(Err(anyhow::anyhow!("Invalid readiness response")));
                            }
                        }
                        Some("closed")
                            if v["runtime_closed"] == true && v["supervisor_closed"] == true =>
                        {
                            let _ = finish.send(());
                        }
                        Some("failed") => {
                            let _ = send.send(Err(anyhow::anyhow!(
                                "The room refused startup. Check its selection and diagnostic log."
                            )));
                        }
                        _ => {}
                    }
                }
            })?;
        let source = ready.recv_timeout(Duration::from_secs(55)).context(
            "Managed room did not start. Check for an open room and the desktop diagnostics.",
        )??;
        Ok((owner, source))
    }
    pub fn close(&mut self) -> Result<()> {
        if self.stopped {
            return Ok(());
        }
        self.stopped = true;
        if let Some(mut input) = self.child.stdin.take() {
            let _ = input.write_all(b"quit\n");
        }
        if self.closed.recv_timeout(Duration::from_secs(15)).is_err() {
            if self.child.try_wait()?.is_none() {
                bail!("Room did not acknowledge shutdown in time");
            }
            bail!("Room exited without closing cleanly");
        }
        ensure!(self.child.wait()?.success(), "Room shutdown failed");
        Ok(())
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
