//! The share of the processor that all agents may use together, with every
//! build and test they start, in every project.
//!
//! One Windows job holds them all and Windows keeps it to its share. Each
//! window of this user opens the same job by its name, and the job a turn has
//! of its own lies inside it. ZeroCollab itself stays outside.
//!
//! A job takes nothing from two jobs that have nothing to do with each other,
//! and Explorer starts every window in another one. So the agents leave that of
//! their window first.

/// Percent of the processor until another share is chosen.
pub const USUAL: u8 = 25;
/// The least share, and what one press adds or takes.
pub const STEP: u8 = 5;
/// Where the chosen share is kept among the display settings.
pub(crate) const KEPT_AS: &str = "processor_share";

/// The share after a step up or down. The whole processor is no limit.
pub fn stepped(share: u8, up: bool) -> u8 {
    let next = if up {
        (share / STEP + 1) * STEP
    } else {
        share.div_ceil(STEP).saturating_sub(1) * STEP
    };
    next.clamp(STEP, 100)
}
#[cfg(windows)]
fn kept() -> Option<u8> {
    let path = crate::display_store().ok()?;
    use rusqlite::{Connection, OpenFlags};
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let read = "SELECT value FROM preferences WHERE name=?1";
    db.query_row(read, [KEPT_AS], |r| r.get(0))
        .ok()
        .filter(|share| (STEP..=100).contains(share))
}

/// Other systems have no such limit yet, and Settings does not offer one.
#[cfg(not(windows))]
mod job {
    pub fn trouble() -> Option<&'static str> {
        None
    }
    pub fn share() -> u8 {
        100
    }
    pub fn choose(_: u8) -> anyhow::Result<()> {
        Ok(())
    }
    pub fn threads() -> u32 {
        0
    }
}
pub use job::*;
#[cfg(windows)]
mod job {
    use super::*;
    use anyhow::{Context, Result};
    use std::{
        io::Error,
        mem::{offset_of, size_of},
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        path::Path,
        process::Child,
        ptr::{null, null_mut},
        sync::{
            OnceLock,
            atomic::{AtomicBool, AtomicU8, Ordering},
        },
    };
    use windows_sys::Win32::{
        Foundation::{DuplicateHandle, ERROR_MORE_DATA, HANDLE},
        System::{JobObjects::*, SystemServices::JOB_OBJECT_QUERY, Threading::*},
    };

    /// What Windows is told for one percent, in its hundredths of a percent.
    /// Programs get one to three percent more than it is told, and the agents
    /// are to stay under their share.
    const RATE: u32 = 96;

    /// The job around everything the agents start.
    struct Limit(OwnedHandle);
    impl Limit {
        /// Opens the job of that name, or makes it while nobody has it.
        fn open(name: &str) -> Result<Self> {
            let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
            // SAFETY: the name ends with a zero and outlives the call.
            let raw = unsafe { CreateJobObjectW(null(), name.as_ptr()) };
            if raw.is_null() {
                return Err(Error::last_os_error().into());
            }
            // SAFETY: a new handle that nothing else owns.
            Ok(Self(unsafe { OwnedHandle::from_raw_handle(raw) }))
        }
        /// Counts at once for all that is running in the job.
        fn set(&self, share: u8) -> Result<()> {
            let mut rate = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION::default();
            if share < 100 {
                rate.ControlFlags =
                    JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP;
                rate.Anonymous.CpuRate = u32::from(share) * RATE;
            }
            // SAFETY: the information class and the structure match.
            unsafe { self.tell(JobObjectCpuRateControlInformation, &rate) }
        }
        /// # Safety
        /// `T` has to be the structure of this information class.
        unsafe fn tell<T>(&self, class: JOBOBJECTINFOCLASS, about: &T) -> Result<()> {
            let (job, size) = (self.0.as_raw_handle(), size_of::<T>() as u32);
            // SAFETY: the structure outlives the call, and the caller vouches for it.
            done(unsafe { SetInformationJobObject(job, class, (&raw const *about).cast(), size) })
        }
        fn share(&self) -> Result<u8> {
            // SAFETY: the information class and the structure match.
            let rate: JOBOBJECT_CPU_RATE_CONTROL_INFORMATION =
                unsafe { ask(self.0.as_raw_handle(), JobObjectCpuRateControlInformation)? };
            if rate.ControlFlags & JOB_OBJECT_CPU_RATE_CONTROL_ENABLE == 0 {
                return Ok(100);
            }
            // SAFETY: with a hard cap Windows fills in this field.
            Ok((unsafe { rate.Anonymous.CpuRate } / RATE) as u8)
        }
        fn hold(&self, child: &Child) -> Result<()> {
            // SAFETY: both handles are open during the call.
            done(unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), child.as_raw_handle()) })
        }
        /// Leaves a handle to this job in every program of `turn`. The job
        /// loses its name with its last handle, even while programs run in it,
        /// and after a restart ZeroCollab could not find it again: what is
        /// still running would then come on top of the share.
        fn stay_with(&self, turn: &OwnedHandle) {
            for id in programs(turn) {
                // SAFETY: a process handle of its own is closed here. The copy
                // belongs to the other program, may only look at the job and
                // is passed on to what that program starts.
                unsafe {
                    let raw = OpenProcess(PROCESS_DUP_HANDLE, 0, id);
                    if raw.is_null() {
                        continue; // It has just ended.
                    }
                    let program = OwnedHandle::from_raw_handle(raw);
                    DuplicateHandle(
                        GetCurrentProcess(),
                        self.0.as_raw_handle(),
                        program.as_raw_handle(),
                        &mut null_mut(),
                        JOB_OBJECT_QUERY,
                        1,
                        0,
                    );
                }
            }
        }
    }
    fn done(result: i32) -> Result<()> {
        if result == 0 {
            return Err(Error::last_os_error().into());
        }
        Ok(())
    }
    /// Asks a job, or without one the job this program itself is in.
    /// # Safety
    /// `T` has to be the structure of this information class.
    unsafe fn ask<T: Default>(job: HANDLE, class: JOBOBJECTINFOCLASS) -> Result<T> {
        let (mut about, size) = (T::default(), size_of::<T>() as u32);
        let to = (&raw mut about).cast();
        // SAFETY: the structure outlives the call, and the caller vouches for it.
        done(unsafe { QueryInformationJobObject(job, class, to, size, null_mut()) })?;
        Ok(about)
    }
    /// The programs in a job, those in jobs inside it included.
    fn programs(job: &OwnedHandle) -> Vec<u32> {
        const HEAD: usize =
            offset_of!(JOBOBJECT_BASIC_PROCESS_ID_LIST, ProcessIdList) / size_of::<usize>();
        let mut room = 256;
        loop {
            let mut list = vec![0usize; HEAD + room];
            // SAFETY: the buffer is aligned like the structure, larger than it
            // and passed with its size in bytes.
            let read = done(unsafe {
                QueryInformationJobObject(
                    job.as_raw_handle(),
                    JobObjectBasicProcessIdList,
                    list.as_mut_ptr().cast(),
                    (list.len() * size_of::<usize>()) as u32,
                    null_mut(),
                )
            });
            match read {
                Ok(()) => {
                    // SAFETY: Windows has filled in the start of the buffer.
                    let head = unsafe { &*list.as_ptr().cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>() };
                    let count = head.NumberOfProcessIdsInList as usize;
                    return list[HEAD..]
                        .iter()
                        .take(count)
                        .map(|id| *id as u32)
                        .collect();
                }
                Err(e)
                    if e.downcast_ref::<Error>().and_then(Error::raw_os_error)
                        == Some(ERROR_MORE_DATA as i32) =>
                {
                    room *= 4;
                }
                Err(_) => return vec![],
            }
        }
    }

    /// The share in force when the job itself cannot be asked.
    static CHOSEN: AtomicU8 = AtomicU8::new(USUAL);
    /// Why the limit is not in force, and whether that was said.
    static TROUBLE: OnceLock<String> = OnceLock::new();
    static SAID: AtomicBool = AtomicBool::new(false);

    /// The job of this user's ZeroCollab. A copy that keeps its files somewhere
    /// else, as tests do, has a job of its own.
    fn agents() -> Option<&'static Limit> {
        static AGENTS: OnceLock<Option<Limit>> = OnceLock::new();
        AGENTS
            .get_or_init(|| {
                let share = kept().unwrap_or(USUAL);
                CHOSEN.store(share, Ordering::Relaxed);
                let open = || Limit::open(&name(&crate::local_data()?));
                let limit = open().map_err(missed).ok()?;
                let _ = limit.set(share).map_err(missed);
                Some(limit)
            })
            .as_ref()
    }
    fn name(home: &Path) -> String {
        let home = home.to_string_lossy().to_lowercase();
        format!(
            "Local\\ZeroCollab-agents-{}",
            &crate::providers::digest(&home)[..16]
        )
    }
    fn missed(e: anyhow::Error) {
        let _ = TROUBLE.set(format!(
            "The processor limit for agents does not work, so they run without it: {e:#}"
        ));
    }
    /// Why agents run without the limit. Said once.
    pub fn trouble() -> Option<&'static str> {
        TROUBLE
            .get()
            .filter(|_| !SAID.swap(true, Ordering::Relaxed))
            .map(String::as_str)
    }
    /// Percent of the processor the agents may use now, whichever window chose it.
    pub fn share() -> u8 {
        agents()
            .and_then(|limit| limit.share().ok())
            .unwrap_or_else(|| CHOSEN.load(Ordering::Relaxed))
    }
    pub fn choose(share: u8) -> Result<()> {
        let limit = agents();
        CHOSEN.store(share, Ordering::Relaxed);
        limit
            .context("Windows did not set up the limit")?
            .set(share)
    }
    /// Threads the processor of this PC runs at the same time.
    pub fn threads() -> u32 {
        // SAFETY: takes no pointers.
        unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }
    }
    /// How an agent starts so that it leaves the job around this window. Not
    /// every job lets go: that of a turn does not, so nothing gets out of one.
    pub(crate) fn leaving() -> PROCESS_CREATION_FLAGS {
        // SAFETY: the information class and the structure match.
        let around: Result<JOBOBJECT_EXTENDED_LIMIT_INFORMATION> =
            unsafe { ask(null_mut(), JobObjectExtendedLimitInformation) };
        let flags = around.map_or(0, |job| job.BasicLimitInformation.LimitFlags);
        if flags & JOB_OBJECT_LIMIT_BREAKAWAY_OK == 0 {
            return 0;
        }
        CREATE_BREAKAWAY_FROM_JOB
    }
    /// Puts a program under the limit before it runs. One that cannot be
    /// limited runs all the same.
    pub(crate) fn hold(child: &Child) {
        if let Some(limit) = agents() {
            let _ = limit.hold(child).map_err(missed);
        }
    }
    /// Keeps what outlives its turn under the same limit, also after a restart.
    pub(crate) fn stay_with(turn: &OwnedHandle) {
        if let Some(limit) = agents() {
            limit.stay_with(turn);
        }
    }

    /// Two windows, one after the other and as Explorer starts them, each with an
    /// agent that leaves a program behind, and a third that cannot have the
    /// limit. The test starts itself again for every part.
    #[cfg(test)]
    #[test]
    fn one_limit_holds_what_outlives_its_turn_and_a_restart() -> Result<()> {
        use std::{
            io::{Read, Write},
            net::{TcpListener, TcpStream},
            process::{Command, Stdio},
            time::{Duration, Instant},
        };
        const ROLE: &str = "ZC_TEST_LIMIT";
        const OBSERVER: &str = "ZC_TEST_LIMIT_OBSERVER";
        const PATIENCE: Duration = Duration::from_secs(60);
        let test = std::thread::current();
        let test = test.name().context("test name")?;
        let part = |role: &str| -> Result<Command> {
            let mut part = Command::new(std::env::current_exe()?);
            part.args(["--exact", test]).env(ROLE, role);
            Ok(part)
        };
        match std::env::var(ROLE).unwrap_or_default().as_str() {
            "window" => {
                std::io::stdin().read_to_end(&mut vec![])?;
                let stop = AtomicBool::new(false);
                let turn = crate::runner::run(part("agent")?, vec![], &stop, PATIENCE)?;
                anyhow::ensure!(turn.status.success(), "The turn failed");
                return Ok(());
            }
            "agent" => {
                let mut work = part("work")?;
                work.current_dir(std::env::temp_dir());
                work.stdin(Stdio::null()).stdout(Stdio::null());
                work.stderr(Stdio::null()).spawn()?;
                return Ok(());
            }
            "work" => {
                let mut observer = TcpStream::connect(std::env::var(OBSERVER)?)?;
                observer.set_read_timeout(Some(PATIENCE))?;
                observer.write_all(&std::process::id().to_le_bytes())?;
                // It works until the observer has seen enough.
                let _ = observer.read(&mut [0]);
                return Ok(());
            }
            "stranger" => {
                let stop = AtomicBool::new(false);
                let turn = crate::runner::run(part("nothing")?, vec![], &stop, PATIENCE)?;
                anyhow::ensure!(turn.status.success(), "The turn failed");
                anyhow::ensure!(trouble().is_some(), "Nobody hears why");
                anyhow::ensure!(trouble().is_none(), "It is said twice");
                return Ok(());
            }
            "nothing" => return Ok(()),
            _ => {}
        }
        let home = tempfile::tempdir()?;
        let data = crate::data_root(home.path());
        let observer = TcpListener::bind("127.0.0.1:0")?;
        observer.set_nonblocking(true)?;
        let mut left = vec![];
        for share in [USUAL, 40] {
            if share != USUAL {
                std::fs::create_dir_all(&data)?;
                let store = rusqlite::Connection::open(data.join("portraits.sqlite"))?;
                store.execute_batch("CREATE TABLE preferences(name TEXT PRIMARY KEY,value INTEGER NOT NULL) WITHOUT ROWID;")?;
                store.execute("INSERT INTO preferences VALUES(?1,?2)", (KEPT_AS, share))?;
            }
            let mut window = part("window")?
                .env("LOCALAPPDATA", home.path())
                .env(OBSERVER, observer.local_addr()?.to_string())
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            // Explorer has a job for each window, and lets go of what it starts.
            let explorer = Limit::open(&format!("{}-window-{share}", name(&data)))?;
            let mut lets_go = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            lets_go.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_BREAKAWAY_OK;
            // SAFETY: the information class and the structure match.
            unsafe { explorer.tell(JobObjectExtendedLimitInformation, &lets_go)? };
            explorer.hold(&window)?;
            drop(window.stdin.take());
            let ended = window.wait()?;
            assert!(ended.success(), "The window with {share} percent failed");
            let start = Instant::now();
            let mut work = loop {
                match observer.accept() {
                    Ok((work, _)) => break work,
                    Err(_) if start.elapsed() < PATIENCE => {
                        std::thread::park_timeout(Duration::from_millis(20));
                    }
                    Err(e) => return Err(e.into()),
                }
            };
            work.set_nonblocking(false)?;
            work.set_read_timeout(Some(PATIENCE))?;
            let mut id = [0; 4];
            work.read_exact(&mut id)?;
            left.push((work, u32::from_le_bytes(id)));
            // The window is gone. Its job must still be found by its name, with
            // all that was left behind so far and the share chosen last. The
            // handle is closed before the next window opens.
            let limit = Limit::open(&name(&data))?;
            assert_eq!(limit.share()?, share);
            let held = programs(&limit.0);
            for (_, id) in &left {
                assert!(held.contains(id), "{id} is not among {held:?}");
            }
        }
        // Windows refuses the limit to a window that something else started in
        // a job of its own. Its agents work all the same.
        let mut stranger = part("stranger")?;
        stranger.env("LOCALAPPDATA", home.path());
        let (mut stranger, _job) = crate::runner::platform::launch(&mut stranger)?;
        assert!(stranger.wait()?.success());
        Ok(())
    }
}

#[test]
fn a_press_goes_to_the_next_whole_step() {
    for (share, up, next) in [
        (25, true, 30),
        (25, false, 20),
        (33, true, 35),
        (33, false, 30),
        (STEP, false, STEP),
        (100, true, 100),
    ] {
        assert_eq!(stepped(share, up), next);
    }
}
