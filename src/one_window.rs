//! One window for each room folder. A start that finds the folder open in
//! another program brings that window to the front and ends.
//!
//! The first program keeps a name made from the folder and answers a bell under
//! that name. The bell has a thread of its own, so it also answers while the
//! window is still being made, and can tell when the window hangs.
use eframe::wgpu::rwh::HasWindowHandle;
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicIsize, Ordering},
    },
    time::{Duration, Instant},
};

/// How a program ends that brought another one's window to the front.
pub const SHOWN_ALREADY: i32 = 3;
/// How long a start waits for a window that is busy or just closing.
const PATIENCE: Duration = Duration::from_secs(10);
/// Time between two tries.
const PAUSE: Duration = Duration::from_millis(50);
/// A window learns that it is to close with its next picture. A start that was
/// told in the meantime that the window is there has ended by then, so a close
/// this soon after it does not count.
const MEANWHILE: Duration = Duration::from_secs(1);

/// What a start finds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Start {
    /// The room belongs to this program now.
    First,
    /// The room's window was open already and is in front now.
    Shown,
    /// Another program keeps the room and does not come to the front.
    Held,
}

/// What the program that has the room answers.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// Its window is in front.
    Shown,
    /// Its window is still being made.
    Opening,
    /// It hangs, closes just now or has no bell.
    Nothing,
}

/// What the bell knows about the window of its program.
#[derive(Default)]
struct Window {
    /// The system's handle, or 0 until there is a window.
    handle: AtomicIsize,
    stay: Mutex<Stay>,
}
#[derive(Clone, Copy, Default)]
enum Stay {
    #[default]
    Open,
    /// A start was told that the window is there.
    Wanted(Instant),
    Leaving,
}
impl Window {
    fn stay(&self) -> MutexGuard<'_, Stay> {
        self.stay.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Promises a start that the window stays, unless it closes already.
    fn promise(&self) -> bool {
        let mut stay = self.stay();
        if matches!(*stay, Stay::Leaving) {
            return false;
        }
        *stay = Stay::Wanted(Instant::now());
        true
    }
}

pub struct OneWindow {
    folder: PathBuf,
    window: Arc<Window>,
    kept: Mutex<Option<system::Kept>>,
}
impl OneWindow {
    pub fn of(folder: &Path) -> Arc<Self> {
        Arc::new(Self {
            folder: folder.to_owned(),
            window: Default::default(),
            kept: Default::default(),
        })
    }
    /// Takes the room for this program, or shows the window that has it. A
    /// program that has the room already keeps it.
    pub fn take(&self) -> Start {
        self.take_within(PATIENCE)
    }
    fn take_within(&self, patience: Duration) -> Start {
        let until = Instant::now() + patience;
        loop {
            let name = name(&self.folder);
            let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
            if kept.is_none() {
                *kept = system::Kept::new(&name, &self.window);
            }
            if kept.is_some() {
                return Start::First;
            }
            drop(kept);
            let left = until.saturating_duration_since(Instant::now());
            match system::ring(&name, left) {
                Answer::Shown => return Start::Shown,
                // The click that started this program took the front from the
                // first one, so its window has to be brought there once it is
                // made. One that takes longer opens by itself.
                Answer::Opening if left.is_zero() => return Start::Shown,
                Answer::Nothing if left.is_zero() => return Start::Held,
                _ => std::thread::sleep(PAUSE.min(left)),
            }
        }
    }
    /// Says which window a second start brings to the front.
    pub fn shown_in(&self, window: &impl HasWindowHandle) {
        if let Some(handle) = system::handle(window) {
            self.window.handle.store(handle, Ordering::Release);
        }
    }
    /// The window closes now. A start from here on waits for its end and opens
    /// the room itself.
    pub fn leave(&self) {
        *self.window.stay() = Stay::Leaving;
    }
    /// The same, unless a start was sent to this window just now. Then it has
    /// to stay open.
    pub fn may_leave(&self) -> bool {
        let mut stay = self.window.stay();
        if matches!(*stay, Stay::Wanted(at) if at.elapsed() < MEANWHILE) {
            return false;
        }
        *stay = Stay::Leaving;
        true
    }
    #[cfg(test)]
    pub fn leaving(&self) -> bool {
        matches!(*self.window.stay(), Stay::Leaving)
    }
    #[cfg(test)]
    pub fn promise(&self) -> bool {
        self.window.promise()
    }
}

/// The same for every way to write the folder, also before it exists.
fn name(folder: &Path) -> String {
    let real = folder.canonicalize().or_else(|e| {
        let (Some(parent), Some(last)) = (folder.parent(), folder.file_name()) else {
            return Err(e);
        };
        Ok(parent.canonicalize()?.join(last))
    });
    let path = real.unwrap_or_else(|_| folder.to_owned());
    let digest = Sha256::digest(path.as_os_str().as_encoded_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("ZeroCollab room {hex}")
}

#[cfg(windows)]
mod system {
    use super::*;
    use eframe::wgpu::rwh::RawWindowHandle;
    use std::{
        cell::OnceCell,
        ptr::{null, null_mut},
        sync::mpsc,
        thread::JoinHandle,
    };
    use windows_sys::Win32::{
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, WPARAM,
        },
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::WindowsAndMessaging::*,
    };

    const CLASS: &str = "ZeroCollab bell";
    /// Asks the program behind a bell to show its window.
    const RING: u32 = WM_APP + 1;
    /// The answers. A bell that is gone or too slow leaves the 0 of `Nothing`.
    const SHOWN: LRESULT = 1;
    const OPENING: LRESULT = 2;
    const NOTHING: LRESULT = 0;
    /// How long a window may take to answer before it counts as busy.
    const ANSWER_MS: u32 = 1000;

    thread_local! {
        /// The window that the bell of this thread shows.
        static WINDOW: OnceCell<Arc<Window>> = const { OnceCell::new() };
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    pub fn handle(window: &impl HasWindowHandle) -> Option<isize> {
        match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
            _ => None,
        }
    }

    /// The name of a room, for as long as this lives. The system frees it when
    /// the program ends in any other way.
    pub struct Kept {
        name: HANDLE,
        bell: isize,
        thread: Option<JoinHandle<()>>,
    }
    // SAFETY: both handles belong to the process and not to the thread that made
    // them. The bell is only sent a message through its handle.
    unsafe impl Send for Kept {}
    impl Kept {
        /// Nothing when another program has the name.
        pub fn new(name: &str, window: &Arc<Window>) -> Option<Self> {
            // SAFETY: the name is a live string that ends with zero. The handle
            // is closed once, here or in `drop`.
            let mutex = unsafe {
                let mutex = CreateMutexW(null(), 0, wide(name).as_ptr());
                let taken = GetLastError() == ERROR_ALREADY_EXISTS;
                // One of an elevated program cannot even be opened.
                if mutex.is_null() {
                    return None;
                }
                if taken {
                    CloseHandle(mutex);
                    return None;
                }
                mutex
            };
            let (ready, made) = mpsc::channel();
            let (name, window) = (name.to_owned(), window.clone());
            let thread = std::thread::Builder::new()
                .name("one-window".into())
                .spawn(move || listen(&name, window, ready))
                .ok();
            Some(Self {
                name: mutex,
                // Without a bell the room is still this program's own.
                bell: made.recv().unwrap_or_default(),
                thread,
            })
        }
    }
    impl Drop for Kept {
        fn drop(&mut self) {
            // The bell goes first, so that the next owner's is the only one.
            // SAFETY: closing a bell that is gone already does nothing, and this
            // is the only place that closes the name.
            unsafe {
                if self.bell != 0 {
                    PostMessageW(self.bell as HWND, WM_CLOSE, 0, 0);
                }
                if let Some(thread) = self.thread.take() {
                    let _ = thread.join();
                }
                CloseHandle(self.name);
            }
        }
    }

    /// Makes the bell and answers it until it is closed.
    fn listen(name: &str, window: Arc<Window>, ready: mpsc::Sender<isize>) {
        WINDOW.with(|w| w.set(window).ok());
        let class = wide(CLASS);
        // SAFETY: the strings outlive the calls, `answer` has the signature the
        // system expects, and the window is used on the thread that makes it.
        unsafe {
            let program = GetModuleHandleW(null());
            // It fails when an earlier bell registered it, which is as good.
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(answer),
                hInstance: program,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            });
            let bell = CreateWindowExW(
                0,
                class.as_ptr(),
                wide(name).as_ptr(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                program,
                null(),
            );
            if bell.is_null() {
                return;
            }
            // A start with ordinary rights may ring a program with more.
            ChangeWindowMessageFilterEx(bell, RING, MSGFLT_ALLOW, null_mut());
            let _ = ready.send(bell as isize);
            let mut message = MSG::default();
            while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        }
    }

    unsafe extern "system" fn answer(bell: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match message {
            RING => WINDOW.with(|w| w.get().map_or(NOTHING, |w| come_forward(w))),
            WM_DESTROY => {
                // SAFETY: ends the loop of this thread.
                unsafe { PostQuitMessage(0) };
                0
            }
            // SAFETY: passes on what the system sent.
            _ => unsafe { DefWindowProcW(bell, message, w, l) },
        }
    }

    /// Sends a message and says whether it was handled in time.
    fn send(to: HWND, message: u32, w: WPARAM, wait: u32, answer: &mut usize) -> bool {
        // SAFETY: the system checks the window, and the answer is a live number.
        unsafe { SendMessageTimeoutW(to, message, w, 0, SMTO_ABORTIFHUNG, wait, answer) != 0 }
    }

    fn come_forward(window: &Window) -> LRESULT {
        let main = window.handle.load(Ordering::Acquire) as HWND;
        // A window that hangs must not count as open.
        let answers = main.is_null() || send(main, WM_NULL, 0, ANSWER_MS, &mut 0);
        if !answers || !window.promise() {
            return NOTHING;
        }
        // SAFETY: the system checks the window. Nothing else is passed.
        unsafe {
            // It appears together with its first picture.
            if main.is_null() || IsWindowVisible(main) == 0 {
                return OPENING;
            }
            // What the taskbar sends, so a maximized window comes back
            // maximized. An open window would lose its size by it.
            if IsIconic(main) != 0 {
                send(main, WM_SYSCOMMAND, SC_RESTORE as WPARAM, ANSWER_MS, &mut 0);
            }
            SetForegroundWindow(GetLastActivePopup(main));
        }
        SHOWN
    }

    /// Asks the program that has `name` to show its window.
    pub fn ring(name: &str, patience: Duration) -> Answer {
        let mut said = 0;
        // SAFETY: the strings live through the call. The bell may be gone by the
        // time it is rung, which only fails.
        unsafe {
            let bell = FindWindowExW(
                HWND_MESSAGE,
                null_mut(),
                wide(CLASS).as_ptr(),
                wide(name).as_ptr(),
            );
            if bell.is_null() {
                return Answer::Nothing;
            }
            // Windows lets only the program that was just started pass the
            // front on.
            let mut program = 0;
            GetWindowThreadProcessId(bell, &mut program);
            AllowSetForegroundWindow(program);
            let wait = (patience.as_millis() as u32).max(ANSWER_MS);
            send(bell, RING, 0, wait, &mut said);
        }
        match said as LRESULT {
            SHOWN => Answer::Shown,
            OPENING => Answer::Opening,
            _ => Answer::Nothing,
        }
    }
}

/// Elsewhere the lock on the room alone keeps a second program out.
#[cfg(not(windows))]
mod system {
    use super::*;
    pub struct Kept;
    impl Kept {
        pub fn new(_: &str, _: &Arc<Window>) -> Option<Self> {
            Some(Self)
        }
    }
    pub fn ring(_: &str, _: Duration) -> Answer {
        Answer::Nothing
    }
    pub fn handle(_: &impl HasWindowHandle) -> Option<isize> {
        None
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::workspace::room::Room;
    use std::{
        os::windows::process::CommandExt,
        process::{Child, Command, Stdio},
        ptr::{null, null_mut},
        sync::mpsc,
    };
    use windows_sys::Win32::{
        System::Threading::CREATE_NO_WINDOW,
        UI::WindowsAndMessaging::{CreateWindowExW, HWND_MESSAGE},
    };

    /// The folder and the patience in seconds of the program below.
    const FOLDER: &str = "ZC_TEST_SECOND_START";
    const WAIT: &str = "ZC_TEST_SECOND_PATIENCE";

    /// The second program of the tests below. Alone it has nothing to do.
    #[test]
    fn second_program() {
        let Some(folder) = std::env::var_os(FOLDER).map(PathBuf::from) else {
            return;
        };
        let wait = std::env::var(WAIT).unwrap().parse().unwrap();
        let start = OneWindow::of(&folder).take_within(Duration::from_secs(wait));
        println!("found {start:?}");
        if start == Start::First {
            Room::open(folder, false).unwrap();
            println!("opened");
        }
    }
    fn start(folder: &Path, patience: u64) -> Child {
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "one_window::tests::second_program",
                "--nocapture",
            ])
            .env(FOLDER, folder)
            .env(WAIT, patience.to_string())
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap()
    }
    fn said(program: Child) -> String {
        let out = program.wait_with_output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    #[test]
    fn a_second_start_shows_the_first_and_opens_once_it_has_left() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Room");
        // The first one is found before its folder exists.
        let first = OneWindow::of(&folder);
        assert_eq!(first.take(), Start::First);
        let room = Room::open(folder.clone(), true).unwrap();
        assert_eq!(first.take(), Start::First);
        let other_way = dir.path().join("room").join("..").join("ROOM");
        for path in [&folder, &other_way] {
            let out = said(start(path, 1));
            assert!(
                out.contains("found Shown") && !out.contains("opened"),
                "{out}"
            );
        }

        // Closing, but not gone yet.
        first.leave();
        assert!(said(start(&folder, 1)).contains("found Held"));
        let second = start(&folder, 30);
        std::thread::sleep(Duration::from_millis(1500));
        drop(first);
        // The room is let go of last.
        std::thread::sleep(Duration::from_millis(300));
        drop(room);
        let out = said(second);
        assert!(
            out.contains("found First") && out.contains("opened"),
            "{out}"
        );
    }

    #[test]
    fn another_room_opens_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        let first = OneWindow::of(&dir.path().join("One"));
        assert_eq!(first.take(), Start::First);
        let other = dir.path().join("Two");
        drop(Room::open(other.clone(), true).unwrap());
        assert!(said(start(&other, 10)).contains("opened"));
    }

    #[test]
    fn a_window_that_hangs_does_not_count_as_shown() {
        let dir = tempfile::tempdir().unwrap();
        let first = OneWindow::of(dir.path());
        assert_eq!(first.take(), Start::First);
        // A window whose thread never looks at its messages.
        let (made, handle) = mpsc::channel();
        let (end, ended) = mpsc::channel::<()>();
        let hangs = std::thread::spawn(move || {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            // SAFETY: a system class, and the string outlives the call.
            let window = unsafe {
                CreateWindowExW(
                    0,
                    class.as_ptr(),
                    null(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    null_mut(),
                    null_mut(),
                    null(),
                )
            };
            made.send(window as isize).unwrap();
            let _ = ended.recv();
        });
        first
            .window
            .handle
            .store(handle.recv().unwrap(), Ordering::Release);
        assert!(said(start(dir.path(), 2)).contains("found Held"));
        drop(end);
        hangs.join().unwrap();
    }

    #[test]
    fn a_room_kept_without_a_window_says_what_is_going_on() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Room");
        let room = Room::open(folder.clone(), true).unwrap();
        let Err(why) = Room::open(folder, false) else {
            panic!("Opened twice");
        };
        assert_eq!(why.to_string(), crate::workspace::room::TAKEN);
        drop(room);
    }
}
