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
    use std::{
        os::windows::{
            io::{AsRawHandle, FromRawHandle, OwnedHandle},
            process::CommandExt,
        },
        process::Child,
    };
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        System::{Diagnostics::ToolHelp::*, JobObjects::*, Threading::*},
    };

    /// Starts a program for an agent, without a window: under the limit for all
    /// agents, and in a job of its own that ends it with everything it started.
    /// It stands still until both hold it, so nothing gets past them.
    pub fn launch(cmd: &mut Command) -> Result<(Child, OwnedHandle)> {
        let mut child = cmd
            .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED | crate::limit::leaving())
            .spawn()?;
        crate::limit::hold(&child);
        match job(&child).and_then(|job| resume(&child).map(|()| job)) {
            Ok(job) => Ok((child, job)),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(e.context("Cannot supervise the started program"))
            }
        }
    }
    /// Lets a program run that was started standing still.
    fn resume(child: &Child) -> Result<()> {
        // SAFETY: both handles are checked and closed once, and the entry
        // carries its own size as the calls expect.
        unsafe {
            let list = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
            if list == INVALID_HANDLE_VALUE {
                return Err(std::io::Error::last_os_error().into());
            }
            let list = OwnedHandle::from_raw_handle(list);
            let mut entry = THREADENTRY32 {
                dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
                ..Default::default()
            };
            let mut found = false;
            let mut more = Thread32First(list.as_raw_handle(), &mut entry);
            while more != 0 {
                if entry.th32OwnerProcessID == child.id() {
                    let thread = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID);
                    if thread.is_null() {
                        return Err(std::io::Error::last_os_error().into());
                    }
                    let thread = OwnedHandle::from_raw_handle(thread);
                    if ResumeThread(thread.as_raw_handle()) == u32::MAX {
                        return Err(std::io::Error::last_os_error().into());
                    }
                    found = true;
                }
                more = Thread32Next(list.as_raw_handle(), &mut entry);
            }
            ensure!(found, "The started program has no thread");
        }
        Ok(())
    }
    fn job(child: &Child) -> Result<OwnedHandle> {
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

    // Even a descendant with redirected stdio can inherit a second copy
    // of an anonymous pipe on Windows. EOF alone would wait for its exit.
    pub struct Drain<'a, T>(pub T, pub &'a AtomicBool, pub Option<usize>);
    impl<T: Read + AsRawHandle> Read for Drain<'_, T> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if buf.is_empty() {
                return Ok(0);
            }
            loop {
                if let Some(left) = self.2 {
                    if left == 0 {
                        return Ok(0);
                    }
                    let n = left.min(buf.len());
                    let got = self.0.read(&mut buf[..n])?;
                    self.2 = Some(left - got);
                    return Ok(got);
                }
                let done = self.1.load(Ordering::Acquire);
                let mut bytes = 0;
                // SAFETY: the reader owns the pipe, and bytes is a valid
                // output DWORD. No input data is copied by the peek.
                if unsafe {
                    windows_sys::Win32::System::Pipes::PeekNamedPipe(
                        self.0.as_raw_handle(),
                        std::ptr::null_mut(),
                        0,
                        std::ptr::null_mut(),
                        &mut bytes,
                        std::ptr::null_mut(),
                    )
                } == 0
                {
                    let e = std::io::Error::last_os_error();
                    if e.kind() == std::io::ErrorKind::BrokenPipe {
                        return Ok(0);
                    }
                    return Err(e);
                }
                // Snapshot after process exit or the protocol terminator. A
                // grandchild writing later cannot prolong this turn.
                if done {
                    self.2 = Some(bytes as usize);
                    continue;
                }
                if bytes == 0 {
                    thread::park_timeout(Duration::from_millis(20));
                    continue;
                }
                let n = buf.len().min(bytes as usize);
                return self.0.read(&mut buf[..n]);
            }
        }
    }

    pub fn release(job: &OwnedHandle) -> Result<()> {
        // The provider and its stdio have completed. A detached process may
        // still be serving a preview, compiling code or running an experiment.
        crate::limit::stay_with(job);
        let limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        // SAFETY: the handle and correctly sized, initialized value live
        // until SetInformationJobObject has copied the structure.
        if unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                std::mem::size_of_val(&limits) as u32,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(())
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
    let (status, stdout, stderr) = stream(cmd, body, stop, timeout, cwd, |pipe| collect(pipe))?;
    Ok(Output {
        status,
        stdout: stdout?,
        stderr,
    })
}

pub(crate) fn stream<T: Send>(
    cmd: Command,
    body: Vec<u8>,
    stop: &AtomicBool,
    timeout: Duration,
    cwd: &std::path::Path,
    consume: impl FnOnce(&mut dyn Read) -> T + Send,
) -> Result<(std::process::ExitStatus, T, Vec<u8>)> {
    let (status, output, diagnostic) =
        stream_until(cmd, body, stop, timeout, cwd, |pipe, _| consume(pipe))?;
    Ok((
        status.context("Missing process status")?,
        output,
        diagnostic,
    ))
}

// A signed-in client can keep its process and pipes open during cleanup
// after an explicit protocol terminator. None means exit is unobserved.
// Normal commands still need an exit status. Never signal on partial text.
pub(crate) fn stream_until<T: Send>(
    mut cmd: Command,
    body: Vec<u8>,
    stop: &AtomicBool,
    timeout: Duration,
    cwd: &std::path::Path,
    consume: impl FnOnce(&mut dyn Read, &AtomicBool) -> T + Send,
) -> Result<(Option<std::process::ExitStatus>, T, Vec<u8>)> {
    ensure!(!stop.load(Ordering::Acquire), "Team stopped");
    cmd.current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    const FAILED: &str = "Could not launch the signed-in provider CLI";
    #[cfg(windows)]
    let (mut child, guard) = platform::launch(&mut cmd).context(FAILED)?;
    #[cfg(not(windows))]
    let mut child = cmd.spawn().context(FAILED)?;
    let mut input = child.stdin.take().context("Missing input pipe")?;
    let out = child.stdout.take().context("Missing output pipe")?;
    let err = child.stderr.take().context("Missing diagnostic pipe")?;
    let start = Instant::now();
    #[cfg(windows)]
    let closed = AtomicBool::new(false);
    #[cfg(windows)]
    let (out, err) = (
        platform::Drain(out, &closed, None),
        platform::Drain(err, &closed, None),
    );
    let finished = AtomicBool::new(false);
    thread::scope(|s| {
        let mut out = out;
        let signal = &finished;
        let stdout = s.spawn(move || consume(&mut out, signal));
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
                Ok(Some(st)) => break Ok(Some(st)),
                #[cfg(windows)]
                Ok(None) if finished.load(Ordering::Acquire) && sent.is_finished() => {
                    // Drain remaining bytes, then let the client and its jobs
                    // exit normally. Dropping a Windows Child closes a handle.
                    break Ok(None);
                }
                Ok(None) => thread::park_timeout(Duration::from_millis(25)),
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(e.into());
                }
            }
        };
        #[cfg(windows)]
        {
            closed.store(true, Ordering::Release);
            // A CLI can fail after successfully starting a service. An
            // explicit stop or owner timeout still tears down the tree.
            if status.is_ok() {
                platform::release(&guard).context("Could not detach background jobs")?;
            }
            drop(guard);
        }
        let status = status?;
        let joined = |e: Box<dyn std::any::Any + Send>| {
            drop(e);
            anyhow::anyhow!("Provider pipe failed")
        };
        let write = sent.join().map_err(joined)?;
        if status.as_ref().is_none_or(|s| s.success()) && write.is_err() {
            bail!("Provider closed its input");
        }
        Ok((
            status,
            stdout.join().map_err(joined)?,
            stderr.join().map_err(joined)??,
        ))
    })
}

#[cfg(all(windows, test))]
#[test]
fn a_detached_experiment_survives_its_launching_turn() -> Result<()> {
    use std::{
        net::{TcpListener, TcpStream},
        os::windows::process::CommandExt,
    };
    let role = std::env::var("ZC_TEST_DETACHED").unwrap_or_default();
    let test = thread::current();
    let mut command = Command::new(std::env::current_exe()?);
    command.args(["--exact", test.name().context("test name")?]);
    if role == "experiment" {
        let mut stream = TcpStream::connect(std::env::var("ZC_TEST_OBSERVER")?)?;
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        TcpStream::connect(std::env::var("ZC_TEST_PARENT")?)?.write_all(b"!")?;
        let mut buf = [0; 4];
        stream.read_exact(&mut buf)?;
        stream.write_all(&buf)?;
        return Ok(());
    }
    let listener = TcpListener::bind("127.0.0.1:0")?;
    if role == "provider" {
        // Redirect every pipe, as a detached background worker does.
        let _experiment = command
            .creation_flags(0x08000000)
            .current_dir(std::env::temp_dir())
            .env("ZC_TEST_DETACHED", "experiment")
            .env("ZC_TEST_PARENT", listener.local_addr()?.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        listener.accept()?.0.read_exact(&mut [0])?;
        if std::env::var_os("ZC_TEST_PROVIDER_FAILED").is_some() {
            std::process::exit(7);
        }
        return Ok(());
    }
    for failed in [false, true] {
        let mut launcher = Command::new(std::env::current_exe()?);
        launcher.args(["--exact", test.name().context("test name")?]);
        if failed {
            launcher.env("ZC_TEST_PROVIDER_FAILED", "1");
        }
        launcher
            .env("ZC_TEST_DETACHED", "provider")
            .env("ZC_TEST_OBSERVER", listener.local_addr()?.to_string());
        let output = run(
            launcher,
            vec![],
            &AtomicBool::new(false),
            Duration::from_secs(20),
        )?;
        assert_eq!(output.status.code(), Some(if failed { 7 } else { 0 }));
        listener.set_nonblocking(true)?;
        let (mut stream, _) = listener.accept()?;
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        stream.write_all(b"ping")?;
        let mut response = [0; 4];
        stream.read_exact(&mut response)?;
        assert_eq!(&response, b"ping");
    }
    Ok(())
}
