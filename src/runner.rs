//! A turn owns its child process tree. Drain both pipes concurrently and
//! deliver provider events as they arrive, including for long-running jobs.
use anyhow::{Context, Result, bail, ensure};
use std::{
    io::{Read, Write},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

#[cfg(windows)]
pub(crate) mod platform {
    use super::*;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::*;
    pub fn job(child: &std::process::Child) -> Result<OwnedHandle> {
        // SAFETY: no name or security attributes. A non-null newly-created
        // handle belongs exclusively to this guard and is closed once.
        let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if raw.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: checked above, no other owner.
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: both handles live through the two calls and the information
        // class, aligned struct and byte count match.
        if unsafe {
            SetInformationJobObject(
                raw,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                std::mem::size_of_val(&limits) as u32,
            ) == 0
                || AssignProcessToJobObject(raw, child.as_raw_handle()) == 0
        } {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(handle)
    }
}

fn collect(mut pipe: impl Read) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    pipe.read_to_end(&mut buf)?;
    Ok(buf)
}
pub fn run(cmd: Command, body: Vec<u8>, stop: &AtomicBool, timeout: Duration) -> Result<Output> {
    let cwd = tempfile::Builder::new()
        .prefix("zerocollab-turn-")
        .tempdir()?;
    run_in(cmd, body, stop, timeout, cwd.path())
}

pub fn run_in(
    cmd: Command,
    body: Vec<u8>,
    stop: &AtomicBool,
    timeout: Duration,
    cwd: &std::path::Path,
) -> Result<Output> {
    let (status, stdout, stderr) = stream(cmd, body, stop, timeout, cwd, collect)?;
    Ok(Output {
        status,
        stdout: stdout?,
        stderr,
    })
}

pub(crate) fn stream<T: Send>(
    mut cmd: Command,
    body: Vec<u8>,
    stop: &AtomicBool,
    timeout: Duration,
    cwd: &std::path::Path,
    consume: impl FnOnce(std::process::ChildStdout) -> T + Send,
) -> Result<(std::process::ExitStatus, T, Vec<u8>)> {
    ensure!(!stop.load(Ordering::Acquire), "Team stopped");
    cmd.current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut child = cmd
        .spawn()
        .context("Could not launch the signed-in provider CLI")?;
    #[cfg(windows)]
    let guard = match platform::job(&child) {
        Ok(g) => g,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e.context("Cannot supervise the provider process"));
        }
    };
    let mut input = child.stdin.take().context("Missing input pipe")?;
    let out = child.stdout.take().context("Missing output pipe")?;
    let err = child.stderr.take().context("Missing diagnostic pipe")?;
    let start = Instant::now();
    thread::scope(|s| {
        let stdout = s.spawn(move || consume(out));
        let stderr = s.spawn(move || collect(err));
        let sent = s.spawn(move || input.write_all(&body));
        let status = loop {
            if stop.load(Ordering::Acquire) || start.elapsed() >= timeout {
                let _ = child.kill();
                let _ = child.wait();
                if stop.load(Ordering::Acquire) {
                    break Err(anyhow::anyhow!("Team stopped"));
                }
                break Err(anyhow::anyhow!("Provider response timed out"));
            }
            match child.try_wait() {
                Ok(Some(st)) => break Ok(st),
                Ok(None) => thread::park_timeout(Duration::from_millis(25)),
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(e.into());
                }
            }
        };
        #[cfg(windows)]
        drop(guard);
        let status = status?;
        let joined = |e: Box<dyn std::any::Any + Send>| {
            drop(e);
            anyhow::anyhow!("Provider pipe failed")
        };
        let write = sent.join().map_err(joined)?;
        if status.success() && write.is_err() {
            bail!("Provider closed its input");
        }
        Ok((
            status,
            stdout.join().map_err(joined)?,
            stderr.join().map_err(joined)??,
        ))
    })
}
