#![cfg(all(windows, feature = "desktop"))]
//! Manual acceptance of the installed binary, in a disposable Windows user profile.
//! A caller launches the installed shortcut and supplies its process id, one phase,
//! and a fresh PNG path. No test-only entry point or message handler in the app.
use anyhow::{Context, Result, bail, ensure};
use std::{
    env,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::Gdi::*,
        System::Com::*,
        UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};

// Label of the network worker's invitation field in project settings.
const INVITATION: &str = "One-use invitation from a trusted worker";

struct Com;
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

struct Desktop {
    pid: u32,
    hwnd: HWND,
    api: IUIAutomation,
    title: String,
}
impl Desktop {
    fn check(&self) -> Result<()> {
        let mut id = 0;
        unsafe {
            GetWindowThreadProcessId(self.hwnd, Some(&mut id));
        }
        ensure!(self.pid == id && id != 0, "Test window changed");
        Ok(())
    }
    fn rows(&self) -> Result<Vec<(i32, String, IUIAutomationElement)>> {
        self.check()?;
        unsafe {
            let root = self.api.ElementFromHandle(self.hwnd)?;
            ensure!(root.CurrentProcessId()? as u32 == self.pid);
            let children = root.FindAll(TreeScope_Descendants, &self.api.CreateTrueCondition()?)?;
            let mut out = Vec::new();
            for n in 0..children.Length()? {
                let child = children.GetElement(n)?;
                let name = child
                    .CurrentName()?
                    .to_string()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                out.push((child.CurrentControlType()?.0, name, child));
            }
            Ok(out)
        }
    }
    fn dump(&self) {
        if let Ok(rows) = self.rows() {
            for (kind, name, el) in rows {
                if name.len() == 32 && name.bytes().all(|x| x.is_ascii_hexdigit()) {
                    continue;
                }
                if !name.is_empty() || kind == UIA_EditControlTypeId.0 {
                    let enabled = unsafe { el.CurrentIsEnabled() }.is_ok_and(|x| x.as_bool());
                    println!("{kind} {enabled} {name}");
                }
            }
        }
    }
    fn find(&self, name: &str, ty: Option<i32>) -> Result<IUIAutomationElement> {
        let alias = match name {
            "Board" => "Tasks",
            "Live" => "Live activity",
            "Crew" => "Team",
            "Room" => "Project settings",
            "Accept evidence" => "Approve result",
            v => v,
        };
        let start = Instant::now();
        let wait =
            if name == "handoff studio" || name == "review studio" || name == "Automatic check-ins"
            {
                13
            } else {
                4
            };
        while start.elapsed() < Duration::from_secs(wait) {
            if let Ok(rows) = self.rows() {
                for (kind, label, el) in rows {
                    if (label == name || (label == alias && kind == UIA_ButtonControlTypeId.0))
                        && ty.is_none_or(|t| t == kind)
                        && unsafe { el.CurrentIsEnabled() }.is_ok_and(|b| b.as_bool())
                    {
                        return Ok(el);
                    }
                }
            }
            std::thread::park_timeout(Duration::from_millis(24));
        }
        bail!("No enabled {name:?} in the installed window")
    }
    fn click(&self, name: &str) -> Result<()> {
        let el = self.find(name, None)?;
        self.check()?;
        unsafe {
            el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?
                .Invoke()?;
        }
        println!("invoked {name}");
        Ok(())
    }
    // UIA Invoke does not reproduce the editor's pointer-driven focus loss.
    fn click_with_mouse(&self, name: &str) -> Result<()> {
        let el = self.find(name, Some(UIA_ButtonControlTypeId.0))?;
        self.mouse_at(&el)?;
        println!("mouse click {name}");
        Ok(())
    }
    fn mouse_at(&self, el: &IUIAutomationElement) -> Result<()> {
        let r = unsafe { el.CurrentBoundingRectangle() }.context("Element bounds")?;
        self.click_point(POINT {
            x: (r.left + r.right) / 2,
            y: (r.top + r.bottom) / 2,
        })
    }
    // Clicks a point given in client-area pixels, for controls without an accessible name.
    fn click_client(&self, x: i32, y: i32) -> Result<()> {
        self.click_point(self.screen(x, y)?)
    }
    fn screen(&self, x: i32, y: i32) -> Result<POINT> {
        let mut pos = POINT { x, y };
        unsafe { ClientToScreen(self.hwnd, &mut pos) }
            .ok()
            .context("Client to screen")?;
        Ok(pos)
    }
    // Presses at one client point, moves in small steps so the app sees a
    // drag across several frames, and releases at the other.
    fn drag_client(&self, from: (i32, i32), to: (i32, i32)) -> Result<()> {
        const STEPS: i32 = 12;
        const STEP_PAUSE: Duration = Duration::from_millis(30);
        let (start, end) = (self.screen(from.0, from.1)?, self.screen(to.0, to.1)?);
        self.check()?;
        let button = |dwflags| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: dwflags,
                    ..Default::default()
                },
            },
        };
        unsafe {
            ensure!(
                GetForegroundWindow() == self.hwnd && WindowFromPoint(start) == self.hwnd,
                "Drag start is not in the foreground app window"
            );
            SetCursorPos(start.x, start.y).context("Move pointer")?;
            ensure!(
                SendInput(
                    &[button(MOUSEEVENTF_LEFTDOWN)],
                    std::mem::size_of::<INPUT>() as i32
                ) == 1
            );
            for i in 1..=STEPS {
                std::thread::sleep(STEP_PAUSE);
                let x = start.x + (end.x - start.x) * i / STEPS;
                let y = start.y + (end.y - start.y) * i / STEPS;
                SetCursorPos(x, y).context("Move pointer")?;
            }
            std::thread::sleep(STEP_PAUSE);
            ensure!(
                SendInput(
                    &[button(MOUSEEVENTF_LEFTUP)],
                    std::mem::size_of::<INPUT>() as i32
                ) == 1
            );
        }
        Ok(())
    }
    fn click_point(&self, pos: POINT) -> Result<()> {
        self.check()?;
        unsafe {
            ensure!(
                GetForegroundWindow() == self.hwnd && WindowFromPoint(pos) == self.hwnd,
                "Point {},{} is not in the foreground app window",
                pos.x,
                pos.y
            );
            SetCursorPos(pos.x, pos.y).context("Move pointer")?;
            let clicks = [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP].map(|dwflags| INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dwFlags: dwflags,
                        ..Default::default()
                    },
                },
            });
            ensure!(SendInput(&clicks, std::mem::size_of::<INPUT>() as i32) == 2);
        }
        Ok(())
    }
    fn type_into(&self, name: &str, value: &str) -> Result<()> {
        let el = self.find(name, Some(UIA_EditControlTypeId.0))?;
        // Password fields refuse UIA focus; a real click focuses them.
        if unsafe { el.SetFocus() }.is_err() {
            self.mouse_at(&el)?;
        }
        let now = Instant::now();
        while !unsafe { el.CurrentHasKeyboardFocus().context("Read focus")? }.as_bool() {
            ensure!(
                now.elapsed() < Duration::from_secs(2),
                "Field did not receive focus"
            );
            std::thread::park_timeout(Duration::from_millis(20));
        }
        self.type_focused(name, value, el)
    }
    fn type_focused(&self, name: &str, value: &str, el: IUIAutomationElement) -> Result<()> {
        self.check()?;
        // Windows creates the character messages for actual keyboard input.
        // Run only in the dedicated guest with the launched form in front.
        let mut keys = Vec::new();
        for b in value.bytes() {
            ensure!(b.is_ascii_graphic() || b == b' ');
            let literal = !(b.is_ascii_lowercase() || b.is_ascii_digit() || b == b' ');
            for flags in [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP] {
                keys.push(INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VIRTUAL_KEY(if literal {
                                0
                            } else {
                                b.to_ascii_uppercase() as u16
                            }),
                            wScan: if literal { b as u16 } else { 0 },
                            dwFlags: if literal {
                                flags | KEYEVENTF_UNICODE
                            } else {
                                flags
                            },
                            ..Default::default()
                        },
                    },
                });
            }
        }
        unsafe {
            ensure!(el.CurrentHasKeyboardFocus()?.as_bool() && GetForegroundWindow() == self.hwnd);
            ensure!(SendInput(&keys, std::mem::size_of::<INPUT>() as i32) == keys.len() as u32);
        }
        // The invitation field is a password field and exposes no text.
        if name == INVITATION {
            return Ok(());
        }
        let entered = Instant::now();
        let pattern: IUIAutomationTextPattern =
            unsafe { el.GetCurrentPatternAs(UIA_TextPatternId)? };
        loop {
            let content = unsafe { pattern.DocumentRange()?.GetText(-1)? }.to_string();
            if content.trim() == value {
                break;
            }
            ensure!(
                entered.elapsed() < Duration::from_secs(2),
                "Field {name} contained {content:?}"
            );
            std::thread::park_timeout(Duration::from_millis(20));
        }
        println!("entered {name}");
        Ok(())
    }
    fn inspect_window(&self, name: windows::core::PCWSTR, tag: &str) -> Result<()> {
        let start = Instant::now();
        let hwnd = loop {
            if let Ok(h) = unsafe { FindWindowW(None, name) } {
                break h;
            }
            ensure!(start.elapsed() < Duration::from_secs(5), "No {tag} window");
            std::thread::park_timeout(Duration::from_millis(24));
        };
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        ensure!(pid != 0 && hwnd != self.hwnd);
        if tag == "monitor" {
            ensure!(pid == self.pid, "Wrong monitor");
        } else {
            use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::*};
            let path = |id| -> Result<std::path::PathBuf> {
                let mut buf = [0u16; 2048];
                let mut len = buf.len() as u32;
                unsafe {
                    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
                    ensure!(!h.is_null());
                    let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
                    CloseHandle(h);
                    ensure!(ok != 0);
                }
                Ok(String::from_utf16(&buf[..len as usize])?.into())
            };
            ensure!(
                pid != self.pid && path(pid)? == path(self.pid)?,
                "Wrong browser"
            );
        }
        let child = Desktop {
            pid,
            hwnd,
            api: self.api.clone(),
            title: self.title.clone(),
        };
        let capture = (|| -> Result<()> {
            std::thread::park_timeout(Duration::from_millis(if tag == "monitor" {
                380
            } else {
                520
            }));
            child.capture_named(tag)?;
            println!("Verified {tag} pid {pid}");
            Ok(())
        })();
        child.check()?;
        unsafe {
            PostMessageW(Some(hwnd), WM_CLOSE, Default::default(), Default::default())?;
        }
        let close = Instant::now();
        while unsafe { IsWindow(Some(hwnd)).as_bool() || GetForegroundWindow() != self.hwnd } {
            ensure!(
                close.elapsed() < Duration::from_secs(3),
                "Window did not return focus"
            );
            std::thread::park_timeout(Duration::from_millis(24));
        }
        capture
    }
    fn capture(&self) -> Result<()> {
        self.capture_named("")
    }
    fn capture_named(&self, tag: &str) -> Result<()> {
        let file = std::path::PathBuf::from(env::var_os("ZC_CAPTURE").context("missing capture")?);
        let file = if tag.is_empty() {
            file
        } else {
            file.with_file_name(format!(
                "{}-{tag}.png",
                file.file_stem()
                    .context("No output stem")?
                    .to_string_lossy()
            ))
        };
        ensure!(!file.try_exists()? && file.extension().is_some_and(|s| s == "png"));
        self.check()?;
        let mut r = RECT::default();
        // Keep the acquired bitmap/DC handles private to this synchronous capture.
        let (mut bytes, w, h) = unsafe {
            ensure!(
                GetForegroundWindow() == self.hwnd,
                "Test window not foreground"
            );
            GetClientRect(self.hwnd, &mut r)?;
            let mut display = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let mon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(mon, &mut display).ok()?;
            let mut origin = POINT::default();
            ClientToScreen(self.hwnd, &mut origin).ok()?;
            let a = display.rcWork;
            println!(
                "Client {} x {} at {}, {}. Work area {} x {}.",
                r.right,
                r.bottom,
                origin.x,
                origin.y,
                a.right - a.left,
                a.bottom - a.top
            );
            ensure!(
                origin.x >= a.left
                    && origin.y >= a.top
                    && origin.x + r.right <= a.right
                    && origin.y + r.bottom <= a.bottom,
                "App extends outside display work area"
            );
            let (w, h) = (r.right, r.bottom);
            ensure!((100..=5000).contains(&w) && (100..=3000).contains(&h));
            let mut bytes = vec![0u8; (w * h * 4) as usize];
            // A swap-chain window DC can continue to show the first frame.
            // Capture only the unobscured client rectangle after composition.
            for dx in [2, w / 4, w / 2, w - 3] {
                for dy in [2, h / 2, h - 3] {
                    let at = WindowFromPoint(POINT {
                        x: origin.x + dx,
                        y: origin.y + dy,
                    });
                    ensure!(
                        at == self.hwnd || IsChild(self.hwnd, at).as_bool(),
                        "Client obscured"
                    );
                }
            }
            let (handle, x, y) = (None, origin.x, origin.y);
            let dc = GetDC(handle);
            let back = CreateCompatibleDC(Some(dc));
            let bmp = CreateCompatibleBitmap(dc, w, h);
            let old = SelectObject(back, bmp.into());
            let copied = BitBlt(back, 0, 0, w, h, Some(dc), x, y, SRCCOPY);
            SelectObject(back, old);
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let lines = GetDIBits(
                back,
                bmp,
                0,
                h as u32,
                Some(bytes.as_mut_ptr().cast()),
                &mut info,
                DIB_RGB_COLORS,
            );
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(back);
            ReleaseDC(handle, dc);
            copied?;
            ensure!(lines == h);
            (bytes, w, h)
        };
        for px in bytes.chunks_exact_mut(4) {
            px.swap(0, 2);
            px[3] = 255;
        }
        image::save_buffer(file, &bytes, w as u32, h as u32, image::ColorType::Rgba8)?;
        ensure!(
            bytes.chunks_exact(4).any(|px| px[1] > 120 && px[0] < 140),
            "Blank window"
        );
        Ok(())
    }
    // One line per step from ZC_STEPS: click:Name, clickp:Prefix, mouse:Name, at:x,y, toggle:Name,
    // clickedit:N, type:Field=Value, selectall, paste, find:Name, enter, wait:ms,
    // capture:tag or dump.
    fn steps(&self, script: &str) -> Result<()> {
        for line in script.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let (op, arg) = line.split_once(':').unwrap_or((line, ""));
            println!("step {op}");
            match op {
                "click" => self.click(arg)?,
                // Invokes the first enabled element whose name starts with the text.
                "clickp" => {
                    let el = self
                        .rows()?
                        .into_iter()
                        .find(|row| {
                            row.1.starts_with(arg)
                                && unsafe { row.2.CurrentIsEnabled() }.is_ok_and(|b| b.as_bool())
                        })
                        .with_context(|| format!("Nothing starts with {arg:?}"))?
                        .2;
                    unsafe {
                        el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?
                            .Invoke()?;
                    }
                    println!("invoked {arg}...");
                }
                "mouse" => self.click_with_mouse(arg)?,
                "at" => {
                    let (x, y) = arg.split_once(',').context("Use at:x,y")?;
                    self.click_client(x.trim().parse()?, y.trim().parse()?)?;
                    println!("clicked at {arg}");
                }
                "type" => {
                    let (field, value) = arg.split_once('=').context("Use type:Field=Value")?;
                    self.type_into(field, value)?
                }
                "find" => {
                    self.find(arg, None)?;
                    println!("found {arg}");
                }
                "toggle" => {
                    let el = self.find(arg, None)?;
                    self.check()?;
                    unsafe {
                        el.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                            .context("Not a toggle")?
                            .Toggle()?;
                    }
                    println!("toggled {arg}");
                }
                "selectall" => self.chord(VK_CONTROL, VIRTUAL_KEY(b'A' as u16))?,
                "alt" => {
                    let key = match arg {
                        "left" => VK_LEFT,
                        "right" => VK_RIGHT,
                        _ => bail!("Use alt:left or alt:right"),
                    };
                    self.chord(VK_MENU, key)?;
                    println!("pressed alt+{arg}");
                }
                "drag" => {
                    let n: Vec<i32> = arg
                        .split(',')
                        .map(|v| v.trim().parse())
                        .collect::<Result<_, _>>()?;
                    let [x1, y1, x2, y2] = n[..] else {
                        bail!("Use drag:x1,y1,x2,y2")
                    };
                    self.drag_client((x1, y1), (x2, y2))?;
                    println!("dragged {arg}");
                }
                "paste" => self.chord(VK_CONTROL, VIRTUAL_KEY(b'V' as u16))?,
                // Clicks the Nth text box counted from the top of the tree, for unlabeled fields.
                "clickedit" => {
                    let n: usize = arg.parse()?;
                    let edits: Vec<_> = self
                        .rows()?
                        .into_iter()
                        .filter(|row| row.0 == UIA_EditControlTypeId.0)
                        .collect();
                    let el = &edits.get(n).context("No such text box")?.2;
                    self.mouse_at(el)?;
                    println!("clicked text box {n}");
                }
                "enter" => {
                    self.check()?;
                    let keys = [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP].map(|flags| INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: VK_RETURN,
                                dwFlags: flags,
                                ..Default::default()
                            },
                        },
                    });
                    unsafe {
                        ensure!(
                            GetForegroundWindow() == self.hwnd,
                            "Test window not foreground"
                        );
                        ensure!(SendInput(&keys, std::mem::size_of::<INPUT>() as i32) == 2);
                    }
                    println!("pressed enter");
                }
                "wait" => std::thread::sleep(Duration::from_millis(arg.parse()?)),
                "capture" => self.capture_named(arg)?,
                "dump" => self.dump(),
                _ => bail!("Unknown step {op}"),
            }
        }
        Ok(())
    }
    // Presses modifier+key in the foreground app window.
    fn chord(&self, modifier: VIRTUAL_KEY, key: VIRTUAL_KEY) -> Result<()> {
        self.check()?;
        let press = |vk, flags| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        let keys = [
            press(modifier, KEYBD_EVENT_FLAGS(0)),
            press(key, KEYBD_EVENT_FLAGS(0)),
            press(key, KEYEVENTF_KEYUP),
            press(modifier, KEYEVENTF_KEYUP),
        ];
        unsafe {
            ensure!(
                GetForegroundWindow() == self.hwnd,
                "Test window not foreground"
            );
            ensure!(SendInput(&keys, std::mem::size_of::<INPUT>() as i32) == 4);
        }
        Ok(())
    }
    fn run(&self, phase: &str) -> Result<()> {
        if phase == "steps" {
            return self.steps(&env::var("ZC_STEPS")?);
        }
        self.find("Board", None)?;
        if !matches!(
            phase,
            "release-board"
                | "release-reopen"
                | "progress"
                | "results"
                | "browse"
                | "tour"
                | "roomchat"
                | "roomlive"
                | "duecheck"
                | "chatroute"
                | "chatcritique"
                | "chatclean"
                | "chatpromote"
                | "localviews"
                | "starthome"
                | "share"
                | "annotate"
                | "restored"
                | "backup"
                | "devices"
                | "popout"
                | "mcptools"
                | "reference"
                | "webwindow"
                | "panelstart"
                | "panelretry"
                | "panelshow"
                | "panelnext"
                | "paneldone"
                | "manyroots"
                | "switchroot"
                | "addlocal"
                | "audio-sample"
                | "skill-add"
                | "skill-open"
                | "skill-remove"
                | "netconnect"
                | "netview"
                | "batch-done"
                | "restart-batch"
                | "plugin-saved"
                | "plugin-forget"
                | "plugin-save"
                | "pyqueue"
                | "pyrun"
                | "pyfeedback"
                | "pysave"
                | "pyproof"
                | "pyconnect"
                | "guestchat"
                | "startagain"
                | "latency"
                | "homequeue"
                | "homeproof"
                | "personal"
                | "filequeue"
                | "setqueue"
                | "setinspect"
                | "setrun"
                | "setapprove"
                | "setproof"
                | "filefeedback"
                | "filecheck"
                | "filereview"
                | "fileproof"
                | "projectedit"
                | "chatcycle"
                | "lightboard"
                | "roomlist"
                | "columns"
                | "projectnotes"
                | "inbox"
                | "roomcrew"
                | "roomtask"
                | "standby"
                | "prepare"
                | "findwork"
                | "usage"
                | "goalcheck"
                | "launchlab"
                | "labwork"
                | "importcopy"
                | "reviewtabs"
                | "cycle"
                | "persisted"
                | "addprofile"
                | "scheduled"
                | "setchecks"
                | "arm"
                | "connect"
                | "managed"
                | "project"
                | "manager"
                | "chatassign"
                | "route"
                | "wake"
                | "priority"
                | "rooms"
                | "handoffs"
                | "wardrobe"
                | "restyle"
                | "savedlook"
                | "journal"
                | "overview"
                | "changes"
                | "experiment"
                | "stage"
                | "tests"
                | "shared"
                | "turn"
        ) {
            self.click("Board")?;
            self.find("Tasks", None)?;
        }
        match phase {
            "release-board" | "release-reopen" => {
                self.find("+ New task", None)?;
                let message = "replicate with a new sample";
                if phase == "release-board" {
                    self.capture_named("board")?;
                    self.click("+ New task")?;
                    self.type_into("Title", &self.title)?;
                    self.click("Create task")?;
                    self.find("Edit", None)?;
                    self.click("Edit")?;
                    self.type_into("Details", "repeat the held out test")?;
                    self.click("Save changes")?;
                    self.find("Edit", None)?;
                    self.capture_named("task")?;
                    self.click("Chat")?;
                    self.click("Just post")?;
                    self.type_into("Message", message)?;
                    self.click_with_mouse("Send")?;
                    self.find(message, None)?;
                    let edit = self.find("Message", Some(UIA_EditControlTypeId.0))?;
                    self.type_focused("Message", "check the denominator", edit)?;
                    self.click("Send")?;
                    self.find("check the denominator", None)?;
                } else {
                    self.find(&self.title, None)?;
                    self.capture_named("board")?;
                    self.click("Chat")?;
                }
                self.find(message, None)?;
                self.find("check the denominator", None)?;
                self.capture_named("chat")?;
                self.click("Live")?;
                self.find("Live", None)?;
                std::thread::park_timeout(Duration::from_millis(180));
                self.capture_named("live")?;
                self.click("Board")?;
                self.find("+ New task", None)?;
            }
            "share" => {
                self.click("Chat")?;
                self.click("Attachments")?;
                self.type_into("File path", &env::var("ZC_BRIEF")?)?;
                self.click("Add to draft")?;
                self.find("Remove file", None)?;
                self.type_into("Message", "example window for the team")?;
                self.click("Send")?;
                self.find("example window for the team", None)?;
            }
            "annotate" | "restored" => {
                self.click("Chat")?;
                self.click("Attachments")?;
                self.click("sample.txt")?;
                self.find("Review note", None)?;
                if phase == "annotate" {
                    self.type_into("Review note", "check touching intervals")?;
                    self.click("Save note")?;
                }
                self.find("Quote note", None)?;
                self.find("check touching intervals", None)?;
            }
            "backup" => {
                self.click("Room")?;
                self.click("Backups")?;
                self.click("Create verified backup")?;
                self.find("Backup verified", None)?;
                self.click("Restore a separate copy")?;
                self.find("Restored room ready", None)?;
            }
            "devices" => {
                self.click("Room")?;
                self.click("Connections")?;
                self.click("Check this PC")?;
                self.find("gpt-6.3-astra", None)?;
                self.find("gemini-4-neon-high", None)?;
                self.find("claude-opus-5-5", None)?;
            }
            "popout" => {
                self.click("Live")?;
                self.click("Pop out")?;
                self.inspect_window(w!("ZeroCollab • Team"), "monitor")?;
            }
            "mcptools" | "plugin-save" => {
                self.click("Room")?;
                self.click("Tools")?;
                self.click("Linework")?;
                self.type_into("Executable", &env::var("ZC_BRIEF")?)?;
                self.click("Trust and list tools")?;
                self.find("info", None)?;
                self.click("info")?;
                let path =
                    std::path::PathBuf::from(env::var("ZC_BRIEF")?).with_file_name("sample.txt");
                self.type_into("Tool input", &serde_json::json!({"path":path}).to_string())?;
                self.click("Run info once")?;
                self.find("Result ready", None)?;
                self.find("Quote in chat", None)?;
                if phase == "plugin-save" {
                    self.click("Save plugin")?;
                    self.find("Load lw", None)?;
                }
                std::thread::park_timeout(Duration::from_millis(270));
                println!("Linework returned file information");
            }
            "manyroots" => {
                self.click("Room")?;
                self.click("Projects")?;
                self.type_into("Local folder", &env::var("ZC_BRIEF")?)?;
                self.click("Link folder")?;
                self.find("Make active", None)?;
            }
            "switchroot" => {
                self.click("Room")?;
                self.click("Projects")?;
                self.click("Make active")?;
                self.find("Forget", None)?;
                self.find(&env::var("ZC_BRIEF")?, None)?;
            }
            "addlocal" => {
                self.click("Room")?;
                self.click("Agents")?;
                self.click("Add a teammate or edit a role")?;
                self.type_into("Handle", "analyst")?;
                self.click("Local model")?;
                self.type_into("Local port", "1234")?;
                self.type_into("Model ID", "lab-v1")?;
                self.click("Add teammate")?;
                self.find("Choose @analyst as lead", None)?;
            }
            "panelretry" => {
                self.click("Room")?;
                self.click("Queue")?;
                self.find("Retry this turn", None)?;
                self.find("Votes · @opus", None)?;
                self.capture_named("held")?;
                self.click("Retry this turn")?;
                self.find("QUEUED", None)?;
            }
            "panelstart" => {
                self.click("Chat")?;
                self.click("Team decision")?;
                self.type_into("Message", &self.title)?;
                self.click("Start (3 turns)")?;
                self.find("End discussion", None)?;
            }
            "panelshow" => {
                self.click("Chat")?;
                self.click("Reveal answers")?;
                self.find(&self.title, None)?;
                std::thread::park_timeout(Duration::from_millis(240));
            }
            "panelnext" => {
                self.click("Chat")?;
                self.click(&self.title)?;
                let start = Instant::now();
                while !self
                    .rows()?
                    .iter()
                    .any(|(_, v, _)| v.starts_with("Waiting for @"))
                {
                    ensure!(
                        start.elapsed() < Duration::from_secs(3),
                        "Round did not queue"
                    );
                    std::thread::park_timeout(Duration::from_millis(20));
                }
            }
            "paneldone" => {
                self.click("Chat")?;
                self.type_into("Your decision", &self.title)?;
                self.click("Record decision")?;
                self.find("Team decision", None)?;
            }
            "webwindow" => {
                self.click("Chat")?;
                self.click("Web research")?;
                self.type_into("Web address", "https://example.org/")?;
                let title = w!("Web reference   •   https://example.org/");
                ensure!(unsafe { FindWindowW(None, title) }.is_err());
                self.click("Open reference")?;
                self.inspect_window(title, "reference")?;
            }
            "reference" => {
                self.click("Chat")?;
                self.click("Web research")?;
                self.type_into("Web address", "https://example.org/")?;
                self.click("Cite in draft")?;
                self.find("Send", None)?;
            }
            "audio-sample" => {
                self.click("Chat")?;
                self.type_into("Message", "keep my edits")?;
                self.click("Voice")?;
                self.click("Test with sample")?;
                self.find(
                    "Sample added to draft. No microphone or speakers used.",
                    None,
                )?;
                self.capture_named("recognized")?;
                self.click("Back to draft")?;
                let el = self.find("Message", Some(UIA_EditControlTypeId.0))?;
                let input: IUIAutomationTextPattern =
                    unsafe { el.GetCurrentPatternAs(UIA_TextPatternId)? };
                let message = unsafe { input.DocumentRange()?.GetText(-1)? }
                    .to_string()
                    .to_ascii_lowercase();
                ensure!(
                    message.starts_with("keep my edits ")
                        && message.contains("fox")
                        && message.contains("dog"),
                    "Wrong transcript in draft"
                );
                println!("Sample draft: {message}");
            }
            "skill-add" | "skill-open" | "skill-remove" => {
                self.click("Room")?;
                self.click("Agents")?;
                self.click("Skill plugins")?;
                self.click("Skills for @opus")?;
                if phase == "skill-add" {
                    self.click("Preview skill")?;
                    self.find("Approve skill", None)?;
                    self.capture_named("preview")?;
                    self.click("Approve skill")?;
                }
                self.find("Remove skill", None)?;
                if phase == "skill-remove" {
                    self.click("Remove skill")?;
                    let since = Instant::now();
                    while self.rows()?.iter().any(|r| r.1 == "Remove skill") {
                        ensure!(
                            since.elapsed() < Duration::from_secs(3),
                            "Approval not cleared"
                        );
                        std::thread::park_timeout(Duration::from_millis(25));
                    }
                }
            }
            "netconnect" | "netview" => {
                self.click("Room")?;
                self.click("Queue")?;
                if self.rows()?.iter().any(|a| a.1 == "Resume project") {
                    self.click("Resume project")?;
                }
                self.click("Network worker")?;
                self.find(INVITATION, None)?;
                if phase == "netconnect" {
                    self.type_into(INVITATION, &env::var("ZC_BRIEF")?)?;
                    self.click("Connect worker")?;
                    self.click("Live")?;
                    self.find("Work in progress", None)?;
                }
            }
            "batch" | "skill-job" => {
                let tasks = if phase == "batch" {
                    vec![
                        (
                            "worker reset",
                            "In the delivery text field return only executable Python 3 code defining solve(xs), no markdown, imports, IO or extra prose. Input is a list of integers. Do not change it. Each positive x adds x units of work. A negative x drains -x units, never below zero. A zero cancels all outstanding work without counting as drained. Return a tuple of total actually drained, highest depth, and the number of positive depth runs after each event. Adjacent positive depths belong to one run.",
                            "delegate implementation and have the remaining teammate check edge cases",
                        ),
                        (
                            "delayed cancellation",
                            "In the delivery text field return only executable Python 3 code defining solve(xs), no markdown, imports, IO or extra prose. Input is a list of integers. Do not change it. A positive x opens a job with id x. Negative x closes the oldest still open job of id -x, ignoring unmatched closes. Zero cancels the newest open job globally. Return the list of original zero based indices still open in arrival order. Repeated ids are distinct.",
                            "delegate implementation and have the remaining teammate check edge cases",
                        ),
                        (
                            "best work window",
                            "In the delivery text field return only executable Python 3 code defining solve(xs), no markdown, imports, IO or extra prose. Input is a list of integers. Do not change it. Return a tuple of start and exclusive end of a longest contiguous nonempty subarray whose sum is positive and in which no two adjacent entries are both negative. Break length ties by highest sum then earliest start. Return (-1,-1) if none qualifies. Zero is neutral.",
                            "delegate implementation and have the remaining teammate check edge cases",
                        ),
                        (
                            "monotone batches",
                            "In the delivery text field return only executable Python 3 code defining solve(xs), no markdown, imports, IO or extra prose. Input is a list of integers. Do not change it. Split the input into the fewest nonempty consecutive batches. Each must be nondecreasing or nonincreasing, with at most three distinct values per batch. Return the pair of minimum batch count and number of different cut sets attaining that count. Count a constant batch only once. For empty input return (0,1).",
                            "delegate implementation and have the remaining teammate check edge cases",
                        ),
                    ]
                } else {
                    vec![(
                        "inspect handoffs",
                        "choose gemini to implement and opus to review. A factory can run two jobs at once. Jobs last 7 5 4 2 and 2 minutes with no preemption and no other constraints. Find and prove the shortest total time. Give each machine schedule and one counterexample to a bad greedy ordering.",
                        "delegate and verify the schedule",
                    )]
                };
                for (title, details, next) in tasks {
                    self.click("+ New task")?;
                    self.type_into("Title", title)?;
                    self.type_into("Details", details)?;
                    self.type_into("Owner", "codex")?;
                    self.type_into("Next action", next)?;
                    self.click("Create task")?;
                    self.find("Routing", None)?;
                    if phase == "skill-job" {
                        self.click("In 2m")?;
                    }
                    self.click("Mark next action ready")?;
                    self.find("Clear ready state", None)?;
                    self.click("Back")?;
                }
                self.click("Room")?;
                self.click("Queue")?;
                self.find("View task", None)?;
            }
            "batch-done" | "restart-batch" => {
                self.click("Board")?;
                for title in [
                    "worker reset",
                    "delayed cancellation",
                    "best work window",
                    "monotone batches",
                ] {
                    self.find(title, None)?;
                }
                self.capture_named("tasks")?;
                self.click("Live")?;
                self.find("Work in progress", None)?;
            }
            "plugin-saved" | "plugin-forget" => {
                self.click("Room")?;
                self.click("Tools")?;
                self.click("Load lw")?;
                self.click("Trust and list tools")?;
                self.find("info", None)?;
                if phase == "plugin-forget" {
                    self.click("Forget")?;
                    self.find("Saved launch removed", None)?;
                }
            }
            "pyqueue" => {
                self.click("Files")?;
                self.type_into("Local folder", &env::var("ZC_BRIEF")?)?;
                self.click("Link folder")?;
                self.click("Browse files")?;
                self.click("workload.py")?;
                self.find("workload.py", None)?;
                self.type_into("Change request", &self.title)?;
                self.click("Queue change")?;
                self.find("View task", None)?;
            }
            "pyconnect" => {
                self.click("Room")?;
                self.click("Queue")?;
                if self.rows()?.iter().any(|a| a.1 == "Resume project") {
                    self.click("Resume project")?;
                }
                self.click("Pair room")?;
                self.find("Copy code", None)?;
                let ticket = self
                    .rows()?
                    .into_iter()
                    .find_map(|(_, s, _)| {
                        (s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())).then_some(s)
                    })
                    .context("Missing pairing ticket")?;
                println!("PAIR={ticket}");
                self.click("Live")?;
                self.find("Work in progress", None)?;
            }
            "guestchat" => {
                self.click("Chat")?;
                self.type_into("Message", &self.title)?;
                self.click("Ask 1 agent")?;
                self.find("Draft task", None)?;
            }
            "pyrun" | "pysave" | "pyfeedback" | "pyproof" => {
                self.click("Files")?;
                self.click(if phase == "pyproof" {
                    "Saved workload.py"
                } else {
                    "Review workload.py"
                })?;
                self.find("Peer review", None)?;
                if phase == "pyrun" {
                    self.click("Python")?;
                    self.click("Compare tests")?;
                    self.click("Trust and run once")?;
                    self.find("Test output", None)?;
                }
                if matches!(phase, "pysave" | "pyfeedback") {
                    self.find("Test output", None)?;
                    self.type_into("Review note", &self.title)?;
                    if phase == "pysave" {
                        self.click("Approve change")?;
                        self.click("Create local branch")?;
                    } else {
                        self.click("Send back for changes")?;
                        self.find("View task", None)?;
                    }
                }
                if matches!(phase, "pyproof" | "pysave") {
                    self.find("Local branch created", None)?;
                    self.find("Test output", None)?;
                }
            }
            "chatclean" | "chatpromote" => {
                self.click("Board")?;
                self.find("No tasks yet", None)?;
                self.find("View past replies", None)?;
                std::thread::park_timeout(Duration::from_millis(200));
                self.capture_named("board")?;
                self.click("View past replies")?;
                self.find("Turn history", None)?;
                self.find("Provider usage", None)?;
                std::thread::park_timeout(Duration::from_millis(200));
                self.capture_named("turns")?;
                self.click("Board")?;
                self.click("Open chat")?;
                self.find("Draft task", None)?;
                if phase == "chatpromote" {
                    self.type_into("Message", &self.title)?;
                    self.click("Send")?;
                    self.find(&self.title, None)?;
                    self.type_into("Find in chat", &self.title)?;
                    std::thread::park_timeout(Duration::from_millis(170));
                    ensure!(
                        self.rows()?.iter().filter(|r| r.1 == "Draft task").count() == 1,
                        "Chat search did not narrow to one message"
                    );
                    self.capture_named("filtered")?;
                    self.click("Draft task")?;
                    self.type_into("Next action", "check edge cases")?;
                    self.click("Create task")?;
                    self.find("Routing", None)?;
                    self.click("To @opus")?;
                    self.click("Assign owner")?;
                    self.find("assigned to opus", None)?;
                }
            }
            "chatcritique" => {
                self.click("Chat")?;
                self.click("Quote #7")?;
                self.find("Remove quote", None)?;
                self.type_into("Message","@codex audit every claim made by the quoted peer including all boundary statements try to disprove them if any are false give the first failing input and its cost then give a corrected general rule")?;
                self.find("Ask 1 agent", None)?;
                std::thread::park_timeout(Duration::from_millis(170));
                self.capture_named("quote")?;
                self.click("Ask 1 agent")?;
                self.find("Quote #9", None)?;
                self.click("Work queue")?;
                self.find("Chat question", None)?;
            }
            "chatroute" => {
                self.click("Board")?;
                if self.rows()?.iter().any(|r| r.1 == "Resume") {
                    self.click("Resume")?;
                }
                self.find("Stop all", None)?;
                self.click("Chat")?;
                self.type_into("Message","the crate holds seven samples and each full or partial crate costs eleven credits")?;
                self.click("Send")?;
                self.find("Quote #1", None)?;
                self.type_into("Message", "an unrelated note about balloons")?;
                self.click("Send")?;
                self.find("Quote #2", None)?;
                self.click("Quote #1")?;
                self.click("Ask team")?;
                self.type_into("Message","what do 76 samples cost in credits using the quoted rule show the arithmetic and one boundary check")?;
                self.click("Ask 3 agents")?;
                self.find("Quote #3", None)?;
                self.click("Ask manager")?;
                self.type_into("Message","find the smallest positive integer divisible by both twelve and eighteen and justify it")?;
                self.click("Ask 1 agent")?;
                self.find("Quote #4", None)?;
                self.find("4 replies pending in room · Connect team", None)?;
                std::thread::park_timeout(Duration::from_millis(160));
                self.capture_named("pending")?;
                self.click("4 replies pending in room · Connect team")?;
                self.find("Chat question", None)?;
            }
            "duecheck" => {
                self.click("Room")?;
                self.click("Agents")?;
                let first = self
                    .rows()?
                    .into_iter()
                    .find(|r| r.1.starts_with('@'))
                    .context("Missing agent")?;
                ensure!(first.1 == "@analyst", "Unexpected roster order");
                self.click("Resume agent")?;
                self.find("Stop agent", None)?;
                self.click("Board")?;
                self.click("+ New task")?;
                self.type_into("Title", "count separated signals")?;
                self.type_into("Details","how many linear binary strings of length ten have exactly three ones and no adjacent ones and how many of those start with one derive both counts and independently verify them")?;
                self.type_into("Owner", "analyst")?;
                self.type_into(
                    "Next action",
                    "delegate to solve then obtain an independent review",
                )?;
                self.click("Create task")?;
                self.click("Mark next action ready")?;
                self.find("Clear ready state", None)?;
                self.click("Room")?;
                self.click("Agents")?;
                let first = self
                    .rows()?
                    .into_iter()
                    .find(|r| r.1.starts_with('@'))
                    .context("Missing agent")?;
                ensure!(first.1 == "@analyst", "Unexpected roster order");
                self.click("Stop agent")?;
                self.find("Resume agent", None)?;
                self.click("Live")?;
                self.find("Work in progress", None)?;
            }
            "starthome" | "startagain" => {
                self.find("Create a task", None)?;
                self.find("Personal workspace", None)?;
                std::thread::park_timeout(Duration::from_millis(225));
                self.capture_named("home")?;
                if phase == "starthome" {
                    self.click("Change code")?;
                    self.find("Local folder", Some(UIA_EditControlTypeId.0))?;
                    self.click("Home")?;
                    self.click("Manage work")?;
                    self.find("Resume project", None)?;
                    self.click("Home")?;
                    self.click("Ask the team")?;
                    self.find("Message", Some(UIA_EditControlTypeId.0))?;
                    self.click("Home")?;
                    self.click("Switch project")?;
                    self.find("New name", None)?;
                    self.click("Home")?;
                    self.click("Meet your team")?;
                    self.find("Silhouette", None)?;
                    self.click("Home")?;
                    self.click("Create a task")?;
                    self.find("Title", Some(UIA_EditControlTypeId.0))?;
                }
            }
            "latency" => {
                self.click("Create a task")?;
                self.type_into("Title", "interpret file latency")?;
                self.type_into("Details","a git reader used three commands per file then two commands per batch in seven alternating trials original and new median microseconds were 116602 and 73417 for one file 388405 and 77760 for three and 1062611 and 80679 for eight a single separate command took 38355 for eight compute all speedups and eight file savings then give one falsifiable follow up and name a claim this evidence cannot support")?;
                self.type_into("Owner", "codex")?;
                self.type_into(
                    "Next action",
                    "delegate the arithmetic and get an independent check of the claim",
                )?;
                self.click("Create task")?;
                self.find("Routing", None)?;
                self.click("Mark next action ready")?;
                self.find("Clear ready state", None)?;
                self.click("Home")?;
                self.find("Open work queue", None)?;
            }
            "homequeue" => {
                self.click("Open work queue")?;
                self.find("View task", None)?;
                self.click("Resume project")?;
                self.find("Pair room", None)?;
            }
            "homeproof" => {
                self.click("Home")?;
                self.find("Review result", None)?;
                std::thread::park_timeout(Duration::from_millis(210));
                self.capture_named("summary")?;
                self.click("Review result")?;
                self.find("Review decision", None)?;
            }
            "personal" => {
                self.click("Rooms")?;
                self.find("Room folder", Some(UIA_EditControlTypeId.0))?;
            }
            "localviews" => {
                let snapshot = |name: &str| -> Result<()> {
                    std::thread::park_timeout(Duration::from_millis(215));
                    self.capture_named(name)
                };
                self.find("Review changes", None)?;
                snapshot("overview")?;
                self.click("Replay run")?;
                self.find("Go to turn 3", None)?;
                self.click("Go to turn 3")?;
                snapshot("replay")?;
                self.click("Journal")?;
                self.find("History", None)?;
                snapshot("journal")?;
                self.click("Crew")?;
                self.find("Cobalt", None)?;
                snapshot("crew")?;
                self.click("Rooms")?;
                self.find("Room folder", None)?;
                snapshot("rooms")?;
                self.click("Board")?;
                self.find("Tasks", None)?;
            }
            "chatcycle" => {
                self.click("Chat")?;
                self.click("+ New chat")?;
                self.type_into("Chat name", "calibration history")?;
                self.click("Create chat")?;
                self.find("Close chat", None)?;
                self.type_into("Message", "verify this saved conversation")?;
                self.click("Send")?;
                self.find("verify this saved conversation", None)?;
                self.click("Rename chat")?;
                self.type_into("Chat name", "review history")?;
                self.click("Save name")?;
                self.find("Rename chat", None)?;
                self.click("Close chat")?;
                self.click("Closed chats (1)")?;
                self.click("Reopen review history")?;
                self.find("verify this saved conversation", None)?;
            }
            "setqueue" => {
                let repo = env::var("LOCALAPPDATA")?.to_ascii_lowercase()
                    + r"\zerocollab\examples\verified-"
                    + &env::var("ZC_BRIEF")?
                    + r"\checkout";
                self.click("Files")?;
                self.type_into("Local folder", &repo)?;
                self.click("Link folder")?;
                self.click("Browse files")?;
                self.click("src")?;
                for name in ["ready.mjs", "usage.mjs"] {
                    self.click(name)?;
                    self.find(&format!("src/{name}"), None)?;
                    self.click("Add for editing")?;
                    self.find("Team can edit", None)?;
                }
                self.click("Up")?;
                self.click("queue.test.mjs")?;
                self.find("Add as reference", None)?;
                self.click("Add as reference")?;
                self.find("Read only", None)?;
                self.type_into("Change request", &self.title)?;
                std::thread::park_timeout(Duration::from_millis(205));
                self.capture_named("selection")?;
                self.click("Queue change")?;
                self.find("View task", None)?;
            }
            "setinspect" | "setrun" | "setapprove" | "setproof" => {
                self.click("Files")?;
                self.click(if phase == "setproof" {
                    "Saved src/ready.mjs"
                } else {
                    "Review src/ready.mjs"
                })?;
                self.find("Peer review", None)?;
                if phase != "setproof" {
                    self.find("Inspect src/usage.mjs", None)?;
                    std::thread::park_timeout(Duration::from_millis(200));
                    self.capture_named("first")?;
                    self.click("Inspect src/usage.mjs")?;
                    self.find("Viewed src/usage.mjs", None)?;
                    std::thread::park_timeout(Duration::from_millis(205));
                    self.capture_named("second")?;
                    self.click("Reference queue.test.mjs")?;
                    self.find("Unchanged", None)?;
                    self.click("Viewed src/ready.mjs")?;
                }
                if phase == "setrun" {
                    self.click("Compare tests")?;
                    self.click("Trust and run once")?;
                    self.find("Test output", None)?;
                }
                if phase == "setapprove" {
                    self.find("Test output", None)?;
                    self.type_into("Review note", &self.title)?;
                    self.click("Approve change")?;
                    self.find("Create local branch", None)?;
                    self.click("Create local branch")?;
                }
                if phase == "setproof" {
                    self.find("Test output", None)?;
                }
                if matches!(phase, "setapprove" | "setproof") {
                    self.find("Local branch created", None)?;
                }
            }
            "filequeue" => {
                let repo = env::var("LOCALAPPDATA")?.to_ascii_lowercase()
                    + r"\zerocollab\examples\verified-"
                    + &env::var("ZC_BRIEF")?
                    + r"\checkout";
                self.click("Current project")?;
                self.type_into("Local folder", &repo)?;
                self.click("Link folder")?;
                self.find("Unlink folder", None)?;
                self.click("Files")?;
                self.click("Browse files")?;
                self.click("src")?;
                self.click("lib.rs")?;
                self.find("Change request", Some(UIA_EditControlTypeId.0))?;
                self.click("Draft in chat")?;
                self.find("Message", Some(UIA_EditControlTypeId.0))?;
                std::thread::park_timeout(Duration::from_millis(185));
                self.capture_named("draft")?;
                self.click("Files")?;
                self.type_into("Change request", &self.title)?;
                std::thread::park_timeout(Duration::from_millis(185));
                self.capture_named("preview")?;
                self.click("Queue change")?;
                self.find("View task", None)?;
            }
            "filefeedback" => {
                self.click("Review next task")?;
                self.click("Inspect file change")?;
                self.find("Peer review", None)?;
                self.type_into("Review note", &self.title)?;
                std::thread::park_timeout(Duration::from_millis(185));
                self.capture_named("note")?;
                self.click("Send back for changes")?;
                self.find("View task", None)?;
            }
            "filecheck" | "filereview" | "fileproof" => {
                self.click("Files")?;
                self.click(if phase == "fileproof" {
                    "Saved src/lib.rs"
                } else {
                    "Review src/lib.rs"
                })?;
                self.find("Peer review", None)?;
                if phase == "filereview" {
                    self.type_into("Review note","checked original and candidate against independent boundary cases and verified the local checkout")?;
                    self.click("Approve change")?;
                    self.find("Create local branch", None)?;
                    std::thread::park_timeout(Duration::from_millis(185));
                    self.capture_named("approval")?;
                    self.click("Create local branch")?;
                }
                if phase != "filecheck" {
                    self.find("Local branch created", None)?;
                }
            }
            "projectedit" => {
                self.click("Current project")?;
                self.type_into("New name", "evidence desk")?;
                self.click("Rename project")?;
                self.find("evidence desk", None)?;
                self.type_into(
                    "Local folder",
                    env::current_dir()?.to_str().context("Path")?,
                )?;
                self.click("Link folder")?;
                self.click("Unlink folder")?;
                self.find("No linked folder", None)?;
            }
            "lightboard" => {
                self.click("Light")?;
                self.click("Board")?;
                self.click("List")?;
                self.click("Activity")?;
                self.find("check work overlap", None)?;
            }
            "findwork" => {
                self.click("Search")?;
                self.type_into(
                    "Tasks, recent messages, project notes and shortcuts",
                    "derive batch",
                )?;
                self.find("Open derive batch cost", None)?;
                std::thread::park_timeout(Duration::from_millis(175));
                self.capture_named("results")?;
                self.click("Open derive batch cost")?;
                self.find("Submitted evidence", None)?;
                self.click("Peer review")?;
                self.find("Copy text", None)?;
            }
            "goalcheck" => {
                self.click("Room")?;
                self.click("Goals")?;
                self.type_into("Goal and success criteria", "prove a bound and check it")?;
                self.click("Start goal")?;
                self.click("Pause goal")?;
                self.click("Resume goal")?;
                self.find("Pause goal", None)?;
            }
            "usage" => {
                self.click("Room")?;
                self.click("Limits")?;
                self.find("Recorded room usage", None)?;
            }
            "launchlab" => {
                self.click("Board")?;
                if self.rows()?.iter().any(|r| r.1 == "Resume") {
                    self.click("Resume")?;
                }
                self.find("Stop all", None)?;
                self.click("+ New task")?;
                self.type_into("Title", "measure queue pressure")?;
                self.type_into("Details","the first element is the mode and the remaining signed integers are queue changes start depth at zero after each change clamp negative depth to zero mode 1 final depth mode 2 maximum depth mode 3 sum of depths after each change empty or unknown mode returns zero codex implement mode 1 opus implement mode 2 gemini implement mode 3 preserve prior work and test the full signed integer range")?;
                self.click("Create task")?;
                self.click("Rust lab")?;
                self.type_into("Lab project", "pressure7876")?;
                self.click("Pair Rust lab")?;
                self.find("Copy code", None)?;
                let ticket = self
                    .rows()?
                    .into_iter()
                    .find_map(|(_, label, _)| {
                        (label.len() == 32 && label.bytes().all(|b| b.is_ascii_hexdigit()))
                            .then_some(label)
                    })
                    .context("Missing pairing label")?;
                println!("PAIR={ticket}");
                self.click("Live")?;
            }
            "labwork" => {
                self.click("Board")?;
                self.click("List")?;
                self.click("measure queue pressure")?;
                self.find("Submitted evidence", None)?;
                self.find("Summary", None)?;
                std::thread::park_timeout(Duration::from_millis(200));
                self.capture_named("summary")?;
                for tab in ["Changes", "Source", "Experiments", "Handoffs"] {
                    self.click(tab)?;
                    std::thread::park_timeout(Duration::from_millis(175));
                    self.capture_named(&tab.to_lowercase())?;
                }
                self.click("Tests")?;
                self.find("Shared cases", None)?;
            }
            "prepare" => {
                self.click("Room")?;
                self.click("Memory")?;
                self.type_into(
                    "Remember a constraint",
                    "in this project every batch costs seven tokens and holds three work items",
                )?;
                self.click("Save entry")?;
                self.click("Pin for future work")?;
                self.find("Unpin for future work", None)?;
                self.click("Board")?;
                self.click("+ New task")?;
                self.type_into("Title", "derive batch cost")?;
                self.type_into("Details","using the pinned project constraint compute the minimum token cost of 31 work items show the lower bound and a feasible schedule")?;
                self.type_into("Owner", "opus")?;
                self.type_into(
                    "Next action",
                    "delegate and independently verify the calculation",
                )?;
                self.click("Create task")?;
                self.click("In 30s")?;
                self.click("Mark next action ready")?;
                self.find("Clear ready state", None)?;
                self.click("Room")?;
                self.click("Memory")?;
                self.click("Unpin for future work")?;
                self.find("Pin for future work", None)?;
                self.click("Queue")?;
                self.find("View task", None)?;
            }
            "importcopy" => {
                self.click("Room")?;
                self.click("Projects")?;
                self.click("Import an earlier project")?;
                let path = env::current_dir()?.join("earlier.db");
                self.type_into("Project database", path.to_str().context("Path")?)?;
                self.click("Import project")?;
                self.find("Updated in the managed room", None)?;
                self.click("Board")?;
                self.find("schedule team handoffs", None)?;
                self.click("schedule team handoffs")?;
                self.find("Mark next action ready", None)?;
            }
            "cycle" | "reviewtabs" => {
                self.click("Board")?;
                self.click("List")?;
                self.click("check work overlap")?;
                self.click("Peer review")?;
                self.click("Original brief")?;
                self.click("Full history")?;
                self.click("Deliverable")?;
                self.find("Read the peer review", None)?;
                if phase == "cycle" {
                    self.type_into(
                        "Review decision",
                        "confirmed half open coverage twelve overlap three peak three",
                    )?;
                    self.click("Accept evidence")?;
                    self.click("Mark done")?;
                    self.find("Done", None)?;
                }
            }
            "persisted" => {
                self.click("Board")?;
                self.click("List")?;
                self.click("derive batch cost")?;
                self.find("Submitted evidence", None)?;
                self.click("Peer review")?;
                self.find("Copy text", None)?;
            }
            "addprofile" => {
                self.click("Room")?;
                self.click("Agents")?;
                self.click("Add a teammate or edit a role")?;
                self.type_into("Handle", "analyst")?;
                self.type_into(
                    "Role instructions",
                    "check edge cases and give an independent calculation",
                )?;
                self.click("Add teammate")?;
                self.find("@analyst", None)?;
                self.click("Crew")?;
                self.find("Silhouette", None)?;
            }
            "scheduled" | "setchecks" => {
                if phase == "scheduled" {
                    self.click("Board")?;
                    self.click("+ New task")?;
                    self.type_into("Title", "prove the release time")?;
                    self.type_into("Details","two identical workers handle three nonpreemptive jobs taking 9 7 and 4 minutes all available now give the earliest time all can finish exhibit a schedule and prove minimality")?;
                    self.type_into("Owner", "analyst")?;
                    self.type_into(
                        "Next action",
                        "delegate to solve then obtain an independent review",
                    )?;
                    self.click("Create task")?;
                    self.click("Mark next action ready")?;
                    self.find("Clear ready state", None)?;
                    self.click("Room")?;
                    self.click("Agents")?;
                    let first = self
                        .rows()?
                        .into_iter()
                        .find(|r| r.1.starts_with('@'))
                        .context("Missing agent")?;
                    ensure!(first.1 == "@analyst", "Unexpected agent order");
                    self.click("Stop agent")?;
                    self.find("Resume agent", None)?;
                }
                self.click("Room")?;
                self.click("Manager")?;
                let check = self.find("Automatic check-ins", None)?;
                unsafe {
                    check
                        .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)?
                        .Toggle()?;
                }
                self.find("Save manager", None)?;
                self.click("Every 15 minutes")?;
                self.click("Save manager")?;
                self.find("8 manager turns left / 4 per hour", None)?;
            }
            "arm" => {
                self.find("Paused", None)?;
                for (owner, name, details) in [
                    (
                        "codex",
                        "compare wake costs",
                        "five teams each have four agents for eight hours one call per agent per five minutes versus one call per team per hour each call costs 900 input tokens at 3 dollars per million and 120 output at 15 dollars per million compute exact daily savings and a limitation",
                    ),
                    (
                        "opus",
                        "check work overlap",
                        "worker a runs minutes 0 to 5 then 8 to 12 worker b runs 3 to 8 worker c runs 4 to 6 use half open intervals find minutes of coverage and minutes of overlap for at least two and peak concurrency justify by intervals",
                    ),
                    (
                        "gemini",
                        "count reachable plans",
                        "task a before b and c task d after b task e after c list every valid serial order and independently prove completeness",
                    ),
                ] {
                    self.click("+ New task")?;
                    self.type_into("Title", name)?;
                    self.type_into("Details", details)?;
                    self.type_into("Owner", owner)?;
                    self.type_into(
                        "Next action",
                        "delegate the independent calculation and check the answer",
                    )?;
                    self.click("Create task")?;
                    self.find("Routing", None)?;
                    if owner == "gemini" {
                        self.click("In 2m")?;
                    }
                    self.click("Mark next action ready")?;
                    self.find("Clear ready state", None)?;
                    self.click("Back")?;
                }
                self.click("Room")?;
                self.click("Queue")?;
                self.find("View task", None)?;
            }
            "connect" => {
                self.click("Room")?;
                if self.rows()?.iter().any(|row| row.1 == "Resume") {
                    self.click("Resume")?;
                }
                self.find("Stop all", None)?;
                self.click("Pair room")?;
                self.find("Copy code", None)?;
                let ticket = self
                    .rows()?
                    .into_iter()
                    .find_map(|(_, label, _)| {
                        (label.len() == 32 && label.bytes().all(|x| x.is_ascii_hexdigit()))
                            .then_some(label)
                    })
                    .context("No one-time code")?;
                println!("PAIR={ticket}");
                self.click("Live")?;
                self.find("Work in progress", None)?;
            }
            "results" | "browse" | "tour" | "roomchat" | "roomlive" | "roomlist" | "columns"
            | "projectnotes" | "inbox" | "roomcrew" | "roomtask" | "standby" => match phase {
                "results" => {
                    self.click("Room")?;
                    self.click("Queue")?;
                    self.find(
                        "The queue is clear. See Activity for completed turns.",
                        None,
                    )?;
                    self.click("Turn history")?;
                    self.find("Turn history", None)?;
                    for key in [
                        "compare wake costs",
                        "check work overlap",
                        "count reachable plans",
                    ] {
                        self.find(key, None)?;
                    }
                }
                "browse" | "tour" => {
                    let snap = |name: &str| -> Result<()> {
                        if phase == "tour" {
                            std::thread::park_timeout(Duration::from_millis(185));
                            self.capture_named(name)?;
                        }
                        Ok(())
                    };
                    self.click("Room")?;
                    for (tab, expected) in [
                        ("Goals", "Shared goal"),
                        ("Agents", "Choose @codex as lead"),
                        ("Limits", "Work limits"),
                        ("Projects", "New project"),
                        ("Decisions", "Record a decision"),
                        ("Memory", "Remember a constraint"),
                        ("Spec", "Add to the project specification"),
                        (
                            "Requests",
                            "Request a review or a follow-up from a task’s routing panel.",
                        ),
                        ("Server", "Room status"),
                        ("Manager", "Project manager"),
                        ("Queue", "Team session"),
                        ("Activity", "Turn history"),
                    ] {
                        self.click(tab)?;
                        self.find(expected, None)?;
                        snap(&tab.to_lowercase())?;
                    }
                    self.click("Crew")?;
                    self.find("Silhouette", None)?;
                    snap("crew")?;
                    self.click("Chat")?;
                    self.find("Draft task", None)?;
                    snap("chat")?;
                    self.click("Live")?;
                    self.click("Pause view")?;
                    self.click("Catch up")?;
                    self.click("Transcript")?;
                    if phase == "tour" {
                        self.find("Last response", None)?;
                        snap("transcript")?;
                    }
                    self.click("Stage")?;
                    snap("stage")?;
                    self.click("Board")?;
                    self.click("List")?;
                    let include = self.find("Include done", None)?;
                    self.find("count reachable plans", None)?;
                    if !self.rows()?.iter().any(|r| r.1 == "check work overlap") {
                        self.check()?;
                        unsafe {
                            include
                                .GetCurrentPatternAs::<IUIAutomationTogglePattern>(
                                    UIA_TogglePatternId,
                                )?
                                .Toggle()?;
                        }
                        println!("Included completed work");
                    }
                    self.find("check work overlap", None)?;
                    if phase == "tour" {
                        for group in ["Activity", "Area", "Owner", "Status"] {
                            self.click(group)?;
                            self.find("check work overlap", None)?;
                            snap(&format!("list-{}", group.to_lowercase()))?;
                        }
                    }
                    self.click("Columns")?;
                    if phase == "tour" {
                        self.click("All lanes")?;
                        self.find("Fit lanes", None)?;
                        snap("all")?;
                        self.click("Fit lanes")?;
                    }
                    self.find("count reachable plans", None)?;
                }
                "roomchat" => {
                    self.click("Chat")?;
                    self.find("Draft task", None)?;
                }
                "roomcrew" => {
                    self.click("Crew")?;
                    self.find("Silhouette", None)?;
                }
                "roomlive" => {
                    self.click("Live")?;
                    self.click("Stage")?;
                    self.find("Task progress", None)?;
                }
                "standby" => {
                    self.click("Live")?;
                    self.click("Transcript")?;
                    self.find("Last response", None)?;
                }
                "inbox" => {
                    self.click("Work queue")?;
                    self.find("Team session", None)?;
                }
                "projectnotes" => {
                    self.click("Room")?;
                    for (tab, caption, note) in [
                        (
                            "Spec",
                            "Add to the project specification",
                            "each submission needs evidence",
                        ),
                        ("Decisions", "Record a decision", "check before closing"),
                        (
                            "Memory",
                            "Remember a constraint",
                            "keep the board accessible with a keyboard",
                        ),
                    ] {
                        self.click(tab)?;
                        self.type_into(caption, note)?;
                        self.click("Save entry")?;
                        self.find(note, None)?;
                    }
                }
                "roomlist" => {
                    self.click("Board")?;
                    if self.rows()?.iter().any(|r| r.1 == "List") {
                        self.click("List")?;
                    }
                    for k in ["Activity", "Area", "Status", "Owner"] {
                        self.click(k)?;
                        self.find("compare wake costs", None)?;
                    }
                }
                "roomtask" => {
                    self.click("Board")?;
                    if self.rows()?.iter().any(|r| r.1 == "List") {
                        self.click("List")?;
                    }
                    self.click("check work overlap")?;
                    self.find("Submitted evidence", None)?;
                    self.find("Review decision", Some(UIA_EditControlTypeId.0))?;
                }
                _ => {
                    self.click("Board")?;
                    self.find("count reachable plans", None)?;
                }
            },
            "rooms" => {
                self.click("Rooms")?;
                self.find("Room folder", Some(UIA_EditControlTypeId.0))?;
            }
            "project" | "manager" | "chatassign" | "route" => {
                if !self
                    .rows()?
                    .iter()
                    .any(|r| r.1 == "Paused" || r.1 == "Resume")
                {
                    self.click("Stop all")?;
                }
                self.find("Paused", None)?;
                match phase {
                    "project" => {
                        self.click("Room")?;
                        self.click("Projects")?;
                        let name = if self.rows()?.iter().any(|r| r.1 == "handoff studio") {
                            "review studio"
                        } else {
                            "handoff studio"
                        };
                        self.type_into("Project name", name)?;
                        self.click("Create project")?;
                        self.click(&format!("Open {name}"))?;
                        self.find("Automatic check-ins", None)?;
                        self.find(name, None)?;
                    }
                    "manager" => {
                        self.click("Room")?;
                        self.click("Agents")?;
                        self.click("Choose @codex as lead")?;
                        self.click("Save manager")?;
                        self.find("Assigned manager @codex", None)?;
                    }
                    "chatassign" => {
                        self.click("Chat")?;
                        self.type_into("Message", &self.title)?;
                        self.click("Send")?;
                        self.find(&self.title, None)?;
                        self.click("Draft task")?;
                        self.type_into("Next action", "verify the dependency graph")?;
                        self.click("Create task")?;
                        self.find("Routing", None)?;
                        self.click("To @opus")?;
                        self.click("Assign owner")?;
                        self.find("Release owner", None)?;
                        self.find("assigned to opus", None)?;
                    }
                    _ => {
                        self.click("Board")?;
                        if self.rows()?.iter().any(|x| x.1 == "List") {
                            self.click("List")?;
                        }
                        self.click(&self.title)?;
                        self.find("Routing", None)?;
                        self.click("To @gemini")?;
                        self.click("Reassign now")?;
                        self.find("assigned to gemini", None)?;
                        self.click("Mark next action ready")?;
                        self.find("Clear ready state", None)?;
                    }
                }
            }
            "priority" => {
                self.find("Paused", None)?;
                self.click("Board")?;
                if self.rows()?.iter().any(|x| x.1 == "List") {
                    self.click("List")?;
                }
                self.click(&self.title)?;
                self.find("Routing", None)?;
                self.find("P3", Some(UIA_TextControlTypeId.0))?;
                self.click("P1")?;
                self.find("P1", Some(UIA_TextControlTypeId.0))?;
                self.find("Saved", None)?;
            }
            "managed" | "wake" => {
                self.click("Room")?;
                self.click("Manager")?;
                self.find("Automatic check-ins", None)?;
                if phase == "wake" {
                    self.click("Turn off ready wakeups")?;
                    self.find("Turn on ready wakeups", None)?;
                    self.click("Turn on ready wakeups")?;
                    self.find("Turn off ready wakeups", None)?;
                }
            }
            "handoffs" => {
                self.click("Review changes")?;
                self.click("Handoffs")?;
                self.find("ignore duplicate edges invalid endpoints and a trailing odd value keep self loops as cycles",None)?;
                self.find("Inspect T1", None)?;
            }
            "journal" => {
                self.click("Journal")?;
                self.find("History", None)?;
            }
            "wardrobe" | "restyle" | "savedlook" => {
                self.click("Crew")?;
                self.find("Cobalt", None)?;
                if phase != "savedlook" {
                    self.click(if phase == "wardrobe" {
                        "Cobalt"
                    } else {
                        "Reset"
                    })?;
                    self.click("Apply style")?;
                    self.find("Style saved", None)?;
                } else {
                    self.find("Current finish Cobalt", None)?;
                }
            }
            "overview" => {
                self.find("Review changes", None)?;
                self.find("Replay run", None)?;
                self.find("Inspect T1", None)?;
            }
            "changes" | "experiment" | "tests" | "shared" | "turn" => {
                self.click("Review changes")?;
                self.find("Changes", None)?;
                self.find("Copy source", None)?;
                if phase == "turn" {
                    self.click("Select turn 2")?;
                    self.find("Compared with the start of this turn", None)?;
                }
                if phase == "experiment" {
                    self.click("Experiments")?;
                    self.find("Probe timings", None)?;
                } else if matches!(phase, "tests" | "shared") {
                    self.click("Tests")?;
                    self.find("Shared cases", None)?;
                }
                if !self.rows()?.iter().any(|r| r.1 == "Submitted evidence") {
                    self.click("Decision")?;
                }
                self.find("Submitted evidence", None)?;
                self.find("Review decision", Some(UIA_EditControlTypeId.0))?;
            }
            "stage" => {
                self.click("Replay run")?;
                self.find("Workspace activity", None)?;
                self.find("Pause replay", None)?;
                self.find("Go to turn 6", None)?;
                self.click("Go to turn 3")?;
                self.find("Replay run", None)?;
                self.find("Open task", None)?;
            }
            "team" | "retry" | "cancel" | "lab" | "labretry" | "dispatch" | "dispatchretry" => {
                if matches!(phase, "retry" | "labretry" | "dispatchretry") {
                    self.click("List")?;
                    self.click(&self.title)?;
                } else {
                    self.click("+ New task")?;
                    self.type_into("Title", &self.title)?;
                    let brief = env::var("ZC_BRIEF")?;
                    ensure!(brief.len() < 400);
                    self.type_into("Details", &brief)?;
                    self.click("Create task")?;
                    self.find(&self.title, None)?;
                }
                let dispatch = matches!(phase, "dispatch" | "dispatchretry");
                if dispatch {
                    if phase == "dispatch" {
                        self.type_into("Task note","ignore duplicate edges invalid endpoints and a trailing odd value keep self loops as cycles")?;
                        self.click("Save note")?;
                    }
                    self.click("Include task note")?;
                    self.find("Remove task note", None)?;
                }
                if dispatch || matches!(phase, "lab" | "labretry") {
                    self.click("Rust lab")?;
                    self.type_into("Lab project", if dispatch { "dispatch" } else { "overlap" })?;
                    self.click("Pair Rust lab")?;
                } else {
                    self.click("Pair worker")?;
                }
                self.find("Waiting for worker", None)?;
                if phase == "cancel" {
                    self.click("Stop team")?;
                    self.find("Team stopped. Earlier work is preserved.", None)?;
                } else {
                    let ticket = self
                        .rows()?
                        .into_iter()
                        .find_map(|(_, label, _)| {
                            (label.len() == 32 && label.bytes().all(|x| x.is_ascii_hexdigit()))
                                .then_some(label)
                        })
                        .context("Missing pairing label")?;
                    println!("PAIR={ticket}");
                    self.click("Live")?;
                    self.find("Workspace activity", None)?;
                }
            }
            "progress" => {
                self.click("Live")?;
                self.find("Workspace activity", None)?;
                self.dump();
            }
            "submission" | "afterrestart" | "decide" => {
                if !self.rows()?.iter().any(|x| x.1 == "Submitted evidence") {
                    if self.rows()?.iter().any(|x| x.1 == "List") {
                        self.click("List")?;
                    }
                    self.click(&self.title)?;
                }
                self.find("Submitted evidence", None)?;
                if phase == "decide" {
                    self.type_into("Review decision", "checked both calculations")?;
                    self.click("Accept evidence")?;
                    self.click("Mark done")?;
                    self.find("done team", None)?;
                } else {
                    self.find("Review decision", Some(UIA_EditControlTypeId.0))?;
                }
            }
            "inspect" => self.dump(),
            "room" => {
                self.find("Paused", None)?;
                self.click("+ New task")?;
                self.type_into("Title", &self.title)?;
                self.click("Create task")?;
                self.find(&self.title, None)?;
                self.type_into("Task note", "measured in the room")?;
                self.click("Save note")?;
                self.find("measured in the room", None)?;
                self.find("Saved", None)?;
            }
            "activity" => {
                self.click("Live")?;
                self.click("History")?;
                self.find("Workspace activity", None)?;
                self.find("Transferred to editor by user", None)?;
                self.find("reviewed the report", None)?;
            }
            "create" => {
                self.click("+ New task")?;
                self.type_into("Title", &self.title)?;
                self.type_into("Owner", "analyst")?;
                self.click("Create task")?;
                self.find(&self.title, None)?;
                self.type_into("New owner", "editor")?;
                self.click("Offer handoff")?;
                self.click("Accept handoff")?;
                self.find("Transferred to editor by user", None)?;
                self.click("Work")?;
                self.find("Task note", Some(UIA_EditControlTypeId.0))?;
                self.type_into("Task note", "checked the saved report")?;
                self.click("Submit for review")?;
                self.find("Review decision", Some(UIA_EditControlTypeId.0))?;
                self.find("Submitted evidence", None)?;
                self.find("checked the saved report", None)?;
            }
            "approve" => {
                self.click("List")?;
                self.click(&self.title)?;
                self.find("checked the saved report", None)?;
                self.type_into("Review decision", "reviewed the report")?;
                self.click("Accept evidence")?;
                self.click("Mark done")?;
                self.find("reviewed the report", None)?;
                self.find("done editor", None)?;
            }
            "reopen" => {
                self.click("List")?;
                self.click(&self.title)?;
                self.find("checked the saved report", None)?;
                self.find("reviewed the report", None)?;
                self.find("done editor", None)?;
            }
            _ => bail!("unknown phase"),
        }
        Ok(())
    }
}

#[test]
#[ignore = "manual installed acceptance on isolated zc-test only"]
fn installed_client() -> Result<()> {
    ensure!(env::var("COMPUTERNAME")?.eq_ignore_ascii_case("zc-test"));
    let pid: u32 = env::var("ZC_INSTALLED_PID")?.parse()?;
    let phase = env::var("ZC_PHASE")?;
    let title = env::var("ZC_TITLE").unwrap_or_else(|_| "measure transfer".into());
    // COM initialized and released on this test thread after all interfaces drop.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    }
    let _com = Com;
    let api: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)? };
    let hwnd = unsafe { FindWindowW(None, w!("ZeroCollab"))? };
    let app = Desktop {
        pid,
        hwnd,
        api,
        title,
    };
    let result = app.run(&phase);
    if result.is_err() && phase != "netconnect" {
        app.dump();
    }
    // UI Automation publishes a tree before the compositor presents its frame.
    std::thread::park_timeout(Duration::from_millis(120));
    let image = app.capture();
    result?;
    image
}
