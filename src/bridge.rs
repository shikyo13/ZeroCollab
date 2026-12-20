//! Local, paired Hyper-V, and explicit one-use network transports.
//! No listener starts with the desktop.
#[path = "network.rs"]
pub mod network;
use crate::providers::{self, MAX_FRAME};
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

/// A provider worker can call back into the running turn over the existing
/// authenticated transport. Only the room process knows the owner's DB path.
fn dispatch(
    frame: &V,
    stop: &AtomicBool,
    invoke: &(impl Fn(&V, &AtomicBool, Option<&std::path::Path>) -> Result<V> + Sync),
    mut exchange: impl FnMut(Option<&V>) -> Result<V>,
) -> Result<V> {
    let dir = (frame["room_tools"] == 1)
        .then(tempfile::tempdir)
        .transpose()?;
    let path = dir.as_ref().map(|d| d.path().join("turn.zc-relay"));
    let relay = path.as_ref().map(rusqlite::Connection::open).transpose()?;
    if let Some(db) = &relay {
        db.execute_batch("CREATE TABLE calls(id INTEGER PRIMARY KEY AUTOINCREMENT,name TEXT,args TEXT,reply TEXT); CREATE INDEX pending_calls ON calls(id) WHERE reply IS NULL")?;
    }
    std::thread::scope(|scope| {
        let (tx, rx) = std::sync::mpsc::channel();
        let relay_path = path.as_deref();
        scope.spawn(move || {
            let _ = tx.send(invoke(frame, stop, relay_path));
        });
        let result = (|| -> Result<Result<V>> {
            loop {
                let done = match rx.recv_timeout(Duration::from_millis(if relay.is_some() {
                    25
                } else {
                    250
                })) {
                    Ok(answer) => Some(answer),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                    Err(_) => bail!("Worker stopped"),
                };
                ensure!(!stop.load(Ordering::Acquire), "Session ended during turn");
                if let Some(db) = &relay {
                    use rusqlite::OptionalExtension;
                    loop {
                        let next:Option<(i64,String,String)>=db.prepare_cached("SELECT id,name,args FROM calls WHERE reply IS NULL ORDER BY id LIMIT 1")?.query_row([],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?))).optional()?;
                        let Some((id, name, args)) = next else { break };
                        let call = json!({"callback":name,"id":id,"args":serde_json::from_str::<V>(&args)?});
                        let answer = exchange(Some(&call))?;
                        ensure!(answer["callback_id"] == id, "Out of order room reply");
                        if name.is_empty() {
                            db.execute("DELETE FROM calls WHERE id=?1", [id])?;
                        } else {
                            db.execute(
                                "UPDATE calls SET reply=?2 WHERE id=?1",
                                rusqlite::params![id, answer.to_string()],
                            )?;
                        }
                    }
                }
                if let Some(answer) = done {
                    return Ok(answer);
                }
                exchange(None)?;
            }
        })();
        if result.is_err() {
            stop.store(true, Ordering::Release);
            if let Some(db) = relay {
                let _ = db.execute(
                    "UPDATE calls SET reply=?1 WHERE reply IS NULL",
                    [json!({"error":"Disconnected"}).to_string()],
                );
            }
        }
        result?
    })
}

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
            if input.read_until(b'\n', &mut line).is_err() || line.last() != Some(&b'\n') {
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
    for seq in 0u64.. {
        let Ok(line) = rx.recv() else {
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
        let result = match dispatch(&frame, &stop, &providers::paired, |request| {
            let Some(request) = request else {
                return Ok(V::Null);
            };
            writeln!(output, "{}", encode(request)?)?;
            output.flush()?;
            decode(&rx.recv().context("Room disconnected")?)
        }) {
            Ok(v) => v,
            Err(e) => json!({"error":format!("{e:#}"),"key":frame["key"]}),
        };
        writeln!(output, "{}", encode(&result)?)?;
        output.flush()?;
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
    pub(crate) fn room_turn(
        &mut self,
        mut frame: V,
        stop: &AtomicBool,
        path: &std::path::Path,
    ) -> Result<V> {
        let key = providers::field(&frame, "key")?.to_owned();
        frame["room_tools"] = json!(1);
        let mut response = self.exchange(&frame, stop)?;
        while let Some(name) = response["callback"].as_str() {
            let args = &response["args"];
            let result = (|| -> Result<V> {
                if name.is_empty() {
                    let db = rusqlite::Connection::open_with_flags(
                        path,
                        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
                    )?;
                    ensure!(db.execute("INSERT INTO tool_events(token,label,event) SELECT token,?2,?3 FROM jobs WHERE token=?1 AND state='running'",
                        rusqlite::params![key,providers::field(args,"label")?,args["event"].to_string()])?==1,"Turn ended");
                    Ok(V::Null)
                } else {
                    crate::workspace::room::agent::call(path, &key, name, args)
                }
            })();
            let mut ack = match result {
                Ok(result) => json!({"result":result}),
                Err(e) => json!({"error":format!("{e:#}")}),
            };
            ack["callback_id"] = response["id"].clone();
            response = self.exchange(&ack, stop)?;
        }
        Ok(response)
    }
    pub fn exchange(&mut self, frame: &V, stop: &AtomicBool) -> Result<V> {
        match self {
            Self::Local => providers::invoke(frame, stop),
            Self::Network(peer) => peer.turn(frame, stop),
            #[cfg(windows)]
            Self::Paired(io) => {
                let mut line = encode(frame)?;
                line.push('\n');
                let mut unsent = line.as_bytes();
                while !unsent.is_empty() {
                    ensure!(!stop.load(Ordering::Acquire), "Stopped");
                    match io.write(&unsent[..unsent.len().min(65536)]) {
                        Ok(0) => std::thread::park_timeout(Duration::from_millis(20)),
                        Ok(n) => unsent = &unsent[n..],
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            std::thread::park_timeout(Duration::from_millis(20))
                        }
                        Err(e) => return Err(e.into()),
                    }
                }
                let response = decode(&pipe::read(io, stop, Duration::MAX, MAX_FRAME)?)?;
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
        let until = Instant::now().checked_add(timeout);
        let mut buf = [0u8; 16384];
        let mut result = Vec::new();
        loop {
            ensure!(!stop.load(Ordering::Acquire), "Stopped");
            if let Some(until) = until {
                check(stop, until)?;
            }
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
                1 << 20,
                1 << 20,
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
