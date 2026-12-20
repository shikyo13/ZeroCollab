//! Local, paired Hyper-V, and explicit one-use network transports.
//! No listener starts with the desktop.
#[path = "network.rs"]
pub mod network;
use crate::providers::{self, MAX_FRAME, TURN};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value as V, json};
use std::{
    io::{self, BufRead, Read, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

fn encode(v: &V) -> Result<String> {
    let s = STANDARD.encode(serde_json::to_vec(v)?);
    ensure!(s.len() < MAX_FRAME, "Worker request too large");
    Ok(s)
}
fn decode(s: &[u8]) -> Result<V> {
    ensure!(!s.is_empty() && s.len() < MAX_FRAME, "Invalid frame length");
    Ok(serde_json::from_slice(
        &STANDARD.decode(s).context("Invalid worker frame")?,
    )?)
}

/// Signed-in side. No database access, tool arguments, persisted account
/// material, or authority to change the VM's work. EOF cancels the active CLI.
pub const ROOM_LIMIT: u64 = 24;

pub fn worker() -> Result<()> {
    worker_mode(false)
}

pub fn worker_mode(room: bool) -> Result<()> {
    let stop = Arc::new(AtomicBool::new(false));
    let cancel = stop.clone();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        loop {
            let mut line = Vec::new();
            if input
                .by_ref()
                .take(MAX_FRAME as u64 + 1)
                .read_until(b'\n', &mut line)
                .is_err()
                || line.last() != Some(&b'\n')
            {
                break;
            }
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            if line == b"STOP" || tx.try_send(line).is_err() {
                break;
            }
        }
        cancel.store(true, Ordering::Release);
    });
    let mut output = io::stdout().lock();
    for seq in 0..if room {
        ROOM_LIMIT
    } else {
        providers::LIMIT as u64
    } {
        let Ok(line) = rx.recv_timeout(Duration::from_secs(if room { 1260 } else { 30 })) else {
            break;
        };
        let frame = decode(&line)?;
        ensure!(
            frame["seq"] == seq
                && frame["version"] == 2
                && (!room
                    || frame["prompt"]
                        .as_str()
                        .is_some_and(|p| p.starts_with("ZeroCollab team\nNative room."))),
            "Out of order worker frame"
        );
        let result = match providers::invoke(&frame, &stop) {
            Ok(v) => v,
            Err(e) => json!({"error":format!("{e:#}"),"key":frame["key"]}),
        };
        writeln!(output, "{}", encode(&result)?)?;
        output.flush()?;
        if result["error"].is_string() {
            break;
        }
    }
    Ok(())
}

pub enum Backend {
    Local,
    Network(Box<network::Peer>),
    #[cfg(windows)]
    Paired(std::fs::File),
}
impl Backend {
    pub fn network(invite: &str, stop: &AtomicBool) -> Result<Self> {
        Ok(Self::Network(Box::new(network::Peer::connect(
            invite, stop,
        )?)))
    }
    pub fn connect(code: Option<&str>, stop: &AtomicBool) -> Result<Self> {
        if let Some(key) = code {
            #[cfg(windows)]
            {
                return Ok(Self::Paired(pipe::accept(key, stop)?));
            }
            #[cfg(not(windows))]
            {
                let _ = (key, stop);
                bail!("Pairing requires Windows");
            }
        }
        Ok(Self::Local)
    }
    // A worker process exiting or the pipe closing is not a commit. Inform
    // the relay only after SQLite committed the final human-review state.
    pub fn committed(&mut self) {
        if let Self::Network(peer) = self {
            peer.finish()
        }
        #[cfg(windows)]
        if let Self::Paired(f) = self
            && f.write_all(b"COMMITTED\n").is_ok()
        {
            // The database is authoritative even if the remote acknowledgement
            // gets lost. Never retry a paid turn to recover an acknowledgement.
            let _ = pipe::read(f, &AtomicBool::new(false), Duration::from_secs(4), 16);
        }
    }
    pub fn exchange(&mut self, frame: &V, stop: &AtomicBool) -> Result<V> {
        match self {
            Self::Local => providers::invoke(frame, stop),
            Self::Network(peer) => peer.turn(frame, stop),
            #[cfg(windows)]
            Self::Paired(io) => {
                let mut line = encode(frame)?;
                line.push('\n');
                ensure!(
                    io.write(line.as_bytes())? == line.len(),
                    "Worker could not receive the full turn"
                );
                let response = decode(&pipe::read(
                    io,
                    stop,
                    TURN + Duration::from_secs(30),
                    MAX_FRAME,
                )?)?;
                if let Some(err) = response["error"].as_str() {
                    bail!("Worker: {}", err.chars().take(240).collect::<String>());
                }
                Ok(response)
            }
        }
    }
}

#[cfg(windows)]
mod pipe {
    use super::*;
    use std::{
        fs::File,
        os::windows::io::{AsRawHandle, FromRawHandle},
        time::Instant,
    };
    use windows_sys::Win32::{
        Foundation::{
            ERROR_NO_DATA, ERROR_PIPE_CONNECTED, ERROR_PIPE_LISTENING, INVALID_HANDLE_VALUE,
        },
        Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX},
        System::Pipes::*,
    };
    fn check(stop: &AtomicBool, until: Instant) -> Result<()> {
        ensure!(!stop.load(Ordering::Acquire), "Stopped");
        ensure!(
            Instant::now() < until,
            "Paired worker did not respond in time"
        );
        Ok(())
    }
    pub(super) fn read(
        f: &mut File,
        stop: &AtomicBool,
        timeout: Duration,
        max: usize,
    ) -> Result<Vec<u8>> {
        let until = Instant::now() + timeout;
        let mut buf = [0u8; 16384];
        let mut result = Vec::new();
        loop {
            check(stop, until)?;
            // std::fs::File can turn an empty nonblocking pipe into a
            // successful zero-byte read. Test availability separately so
            // a slow provider is distinguishable from a disconnected one.
            let mut ready = 0;
            // SAFETY: valid synchronous pipe, one live output DWORD and
            // no destination buffer. This is the sole reader.
            if unsafe {
                PeekNamedPipe(
                    f.as_raw_handle(),
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    &mut ready,
                    std::ptr::null_mut(),
                )
            } == 0
            {
                return Err(io::Error::last_os_error()).context("Paired worker disconnected");
            }
            if ready == 0 {
                std::thread::park_timeout(Duration::from_millis(40));
                continue;
            }
            match f.read(&mut buf) {
                Ok(0) => bail!("Paired worker disconnected"),
                Ok(n) => {
                    result.extend_from_slice(&buf[..n]);
                    ensure!(result.len() <= max, "Worker message too large");
                    if result.last() == Some(&b'\n') {
                        result.pop();
                        if result.last() == Some(&b'\r') {
                            result.pop();
                        }
                        return Ok(result);
                    }
                }
                Err(e) if e.raw_os_error() == Some(ERROR_NO_DATA as i32) => {
                    std::thread::park_timeout(Duration::from_millis(40))
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
    pub(super) fn accept(key: &str, stop: &AtomicBool) -> Result<File> {
        ensure!(
            key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid pairing code"
        );
        let name: Vec<u16> = format!(r"\\.\pipe\ZeroCollab-{}", &key[..8])
            .encode_utf16()
            .chain([0])
            .collect();
        // SAFETY: NUL-terminated UTF-16, no borrowed attributes, synchronous
        // local byte pipe, one instance, non-inheritable handle.
        let raw = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                MAX_FRAME as u32,
                MAX_FRAME as u32,
                0,
                std::ptr::null(),
            )
        };
        if raw == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error().into());
        }
        // SAFETY: ownership of the unique successful handle moves to File.
        let mut file = unsafe { File::from_raw_handle(raw) };
        let until = Instant::now() + Duration::from_secs(300);
        loop {
            check(stop, until)?;
            // SAFETY: file owns this synchronous handle for the entire call.
            if unsafe { ConnectNamedPipe(file.as_raw_handle(), std::ptr::null_mut()) } != 0 {
                break;
            }
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_PIPE_CONNECTED as i32) {
                break;
            }
            if err.raw_os_error() != Some(ERROR_PIPE_LISTENING as i32) {
                return Err(err.into());
            }
            std::thread::park_timeout(Duration::from_millis(80));
        }
        let hello = read(&mut file, stop, Duration::from_secs(5), 48)?;
        ensure!(
            hello.len() == key.len()
                && hello
                    .iter()
                    .zip(key.bytes())
                    .fold(0u8, |v, (a, b)| v | (a ^ b))
                    == 0,
            "Pairing failed"
        );
        Ok(file)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::io::BufReader;
    #[test]
    fn delayed_paired_response_and_disconnect() -> Result<()> {
        let code = crate::workspace::nonce()?;
        let stop = AtomicBool::new(false);
        let path = format!(r"\\.\pipe\ZeroCollab-{}", &code[..8]);
        let key = code.clone();
        let server = std::thread::spawn(move || -> Result<()> {
            let mut service = Backend::connect(Some(&code), &stop)?;
            let r = service.exchange(&json!({"key":"original"}), &stop)?;
            ensure!(r["reply"] == "received");
            ensure!(service.exchange(&V::Null, &stop).is_err());
            Ok(())
        });
        let start = std::time::Instant::now();
        let mut client = loop {
            match std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
            {
                Ok(f) => break f,
                Err(_) if start.elapsed() < Duration::from_secs(2) => {
                    std::thread::park_timeout(Duration::from_millis(10))
                }
                Err(e) => return Err(e.into()),
            }
        };
        writeln!(client, "{key}")?;
        let mut msg = String::new();
        BufReader::new(&client).read_line(&mut msg)?;
        ensure!(decode(msg.trim().as_bytes())?["key"] == "original");
        std::thread::park_timeout(Duration::from_millis(180));
        writeln!(client, "{}", encode(&json!({"reply":"received"}))?)?;
        drop(client);
        server.join().expect("server join")
    }
}
