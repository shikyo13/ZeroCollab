//! One private Chromium profile and debugging connection per shared project.
//! The user's existing browser and the private reference window are separate.
use super::*;
use std::io::ErrorKind;
use std::net::{Ipv4Addr, TcpStream};
use std::process::{Child, Command, Stdio};
use tungstenite::{Message, WebSocket, client::client_with_config, protocol::WebSocketConfig};

// Wake to observe shutdown even if a document has stopped responding.
const INTERRUPT_POLL: Duration = Duration::from_millis(100);
const STARTUP_POLL: Duration = Duration::from_millis(15);
const PROGRAMS: &[&str] = &[
    "Microsoft/Edge/Application/msedge.exe",
    "Google/Chrome/Application/chrome.exe",
    "Chromium/Application/chrome.exe",
];

fn executable() -> Result<PathBuf> {
    for program in PROGRAMS {
        for root in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"]
            .into_iter()
            .filter_map(std::env::var_os)
        {
            let path = PathBuf::from(root).join(program);
            if path.is_file() {
                return Ok(path);
            }
        }
    }
    bail!("Install Edge, Chrome or Chromium to use the shared browser")
}

struct Process {
    child: Child,
    #[cfg(windows)]
    job: Option<std::os::windows::io::OwnedHandle>,
    profile: tempfile::TempDir,
}

impl Drop for Process {
    fn drop(&mut self) {
        #[cfg(windows)]
        if let Some(job) = self.job.as_ref() {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::System::JobObjects::TerminateJobObject;
            // SAFETY: this job owns only this temporary profile's browser.
            if unsafe { TerminateJobObject(job.as_raw_handle(), 0) } != 0 {
                while self.running().unwrap_or(false) {
                    thread::park_timeout(STARTUP_POLL);
                }
            }
            drop(self.job.take());
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        // Windows can signal process termination before its mapped files are
        // released. Let the TempDir guard make the final pass after a conflict.
        if let Err(error) = fs::remove_dir_all(self.profile.path()) {
            #[cfg(windows)]
            if error.raw_os_error()
                == Some(windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION as i32)
            {
                thread::park_timeout(INTERRUPT_POLL);
                return;
            }
            eprintln!("Browser profile cleanup: {error}");
        }
    }
}

impl Process {
    // Edge can hand off to a child and exit successfully before the browser is ready.
    #[cfg(windows)]
    fn running(&self) -> Result<bool> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::*;
        let job = self.job.as_ref().context("Browser job unavailable")?;
        let mut counts = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: the job is owned here and the output size matches the structure.
        if unsafe {
            QueryInformationJobObject(
                job.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&raw mut counts).cast(),
                std::mem::size_of_val(&counts) as u32,
                std::ptr::null_mut(),
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(counts.ActiveProcesses != 0)
    }

    #[cfg(not(windows))]
    fn running(&mut self) -> Result<bool> {
        Ok(self.child.try_wait()?.is_none())
    }

    fn start(cancel: &AtomicBool) -> Result<(Self, WebSocket<TcpStream>)> {
        let profile = tempfile::Builder::new()
            .prefix("ZeroCollab-browser-")
            .tempdir()?;
        let mut cmd = Command::new(executable()?);
        cmd.args([
            "--headless=new",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-mode",
            "--remote-debugging-port=0",
            "--remote-debugging-address=127.0.0.1",
        ])
        .arg(format!("--user-data-dir={}", profile.path().display()))
        .arg("about:blank")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        let mut process = Self {
            child: cmd.spawn()?,
            #[cfg(windows)]
            job: None,
            profile,
        };
        #[cfg(windows)]
        {
            process.job = Some(crate::runner::platform::job(&process.child)?);
        }
        let marker = process.profile.path().join("DevToolsActivePort");
        loop {
            ensure!(!cancel.load(Ordering::Acquire), "Browser stopped");
            ensure!(process.running()?, "Browser exited during startup");
            if let Ok(raw) = fs::read_to_string(&marker) {
                let mut lines = raw.lines();
                if let Some(port) = lines.next().and_then(|s| s.parse::<u16>().ok())
                    && let Some(path) = lines.next().filter(|s| s.starts_with("/devtools/browser/"))
                {
                    let socket = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
                    socket.set_nodelay(true)?;
                    let config = WebSocketConfig::default()
                        .max_message_size(None)
                        .max_frame_size(None);
                    let url = format!("ws://127.0.0.1:{port}{path}");
                    let (ws, _) = client_with_config(url.as_str(), socket, Some(config))
                        .map_err(|e| anyhow::anyhow!("Browser connection failed: {e}"))?;
                    ws.get_ref().set_read_timeout(Some(INTERRUPT_POLL))?;
                    return Ok((process, ws));
                }
            }
            thread::park_timeout(STARTUP_POLL);
        }
    }
}

pub(super) struct Connection {
    ws: WebSocket<TcpStream>,
    process: Process,
    serial: u64,
    cancel: Arc<AtomicBool>,
    pub(super) dialogs: std::collections::HashMap<String, V>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        // Let Chromium release profile databases before closing its process job.
        // A wedged page cannot hold up Stop: socket reads wake on INTERRUPT_POLL.
        let shutdown = json!({"id":self.serial+1,"method":"Browser.close"});
        if self.ws.send(Message::text(shutdown.to_string())).is_ok() {
            while !self.cancel.load(Ordering::Acquire) {
                match self.ws.read() {
                    Ok(Message::Close(_)) | Err(tungstenite::Error::ConnectionClosed) => break,
                    Ok(_) => continue,
                    Err(_) => return,
                }
            }
            while !self.cancel.load(Ordering::Acquire) && self.process.running().unwrap_or(false) {
                thread::park_timeout(STARTUP_POLL);
            }
        }
    }
}

impl Connection {
    pub(super) fn open(cancel: Arc<AtomicBool>) -> Result<Self> {
        let (process, ws) = Process::start(&cancel)?;
        Ok(Self {
            ws,
            process,
            serial: 0,
            cancel,
            dialogs: Default::default(),
        })
    }

    pub(super) fn alive(&mut self) -> bool {
        self.ws.can_read() && self.ws.can_write() && self.process.running().unwrap_or(false)
    }

    pub(super) fn call(&mut self, session: &str, method: &str, params: V) -> Result<V> {
        self.serial += 1;
        let mut request = json!({"id":self.serial,"method":method,"params":params});
        if !session.is_empty() {
            request["sessionId"] = json!(session);
        }
        self.ws.send(Message::text(request.to_string()))?;
        loop {
            ensure!(!self.cancel.load(Ordering::Acquire), "Browser stopped");
            let packet = match self.ws.read() {
                Ok(Message::Text(body)) => serde_json::from_str::<V>(&body)?,
                Ok(Message::Close(_)) => bail!("Browser closed"),
                Ok(_) => continue,
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                    ) =>
                {
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            if packet["id"] == self.serial {
                if let Some(error) = packet["error"]["message"].as_str() {
                    bail!("{method}: {error}")
                }
                return Ok(packet["result"].clone());
            }
            let sender = text(&packet, "sessionId");
            match text(&packet, "method") {
                "Page.javascriptDialogOpening" => {
                    self.dialogs
                        .insert(sender.to_owned(), packet["params"].clone());
                    // A script or input action can be waiting for this very dialog.
                    if sender == session && method != "Page.handleJavaScriptDialog" {
                        return Ok(json!({"dialog":packet["params"]}));
                    }
                }
                "Page.javascriptDialogClosed" => {
                    self.dialogs.remove(sender);
                }
                "Target.detachedFromTarget" => {
                    self.dialogs.remove(text(&packet["params"], "sessionId"));
                }
                _ => {}
            }
        }
    }

    pub(super) fn evaluate(&mut self, session: &str, script: &str) -> Result<V> {
        let reply=self.call(session,"Runtime.evaluate",json!({"expression":script,"returnByValue":true,"awaitPromise":true,"userGesture":true}))?;
        if let Some(error) = reply.get("exceptionDetails") {
            bail!(
                "{}",
                error["exception"]["description"]
                    .as_str()
                    .unwrap_or("Page operation failed")
            )
        }
        Ok(reply["result"]["value"].clone())
    }
}
