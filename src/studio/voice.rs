//! Offline dictation. The worker owns its own COM apartment and recognizer.
//! The UI appends finalized phrases to the current draft only. No sound is
//! written to disk, sent to a provider or routed to a playback device.
use super::{Page, Paint, Studio, design, egui};
use anyhow::{Context, Result, ensure};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Media::{Audio::WAVEFORMATEX, Speech::*},
        System::Com::*,
        UI::Shell::SHCreateMemStream,
    },
    core::{GUID, IUnknown, Interface, PCWSTR, PWSTR, w},
};

// Windows SDK sapi.h, SpeechAudioFormatGUIDWave (SPDFID_WaveFormatEx).
const WAVE_FORMAT_ID: GUID = GUID::from_u128(0xc31adbae_527f_4ff5_a230_f62bb61ff70c);

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: constructed only after successful initialization on this same thread.
        unsafe { CoUninitialize() }
    }
}

/// In-memory self check for desktops without an attached microphone (e.g. Hyper-V).
/// Never fall back to default output if an operation fails.
fn sample() -> Result<IUnknown> {
    // SAFETY: this entire synchronous operation runs inside the worker apartment.
    // The format and the stream outlive their use by SAPI. SetOutput must succeed
    // before Speak. The source buffer is UTF-16 and statically terminated.
    unsafe {
        let stream = SHCreateMemStream(None).context("Cannot create speech buffer")?;
        let fmt = WAVEFORMATEX {
            wFormatTag: 1,
            nChannels: 1,
            nSamplesPerSec: 16000,
            nAvgBytesPerSec: 32000,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let output: ISpStream = CoCreateInstance(&SpStream, None, CLSCTX_INPROC_SERVER)?;
        output.SetBaseStream(&stream, &WAVE_FORMAT_ID, &fmt)?;
        let voice: ISpVoice = CoCreateInstance(&SpVoice, None, CLSCTX_INPROC_SERVER)?;
        voice.SetOutput(&output, false)?;
        voice.Speak(w!("The quick brown fox jumps over the lazy dog."), 0, None)?;
        drop(voice);
        let mut size = 0;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut size))?;
        ensure!(size > 3200, "Speech engine returned no audio");
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        Ok(output.cast()?)
    }
}

fn phrase(event: SPEVENT) -> Result<Option<String>> {
    let tag = event._bitfield & 0xffff;
    let ty = event._bitfield >> 16;
    let ptr = event.lParam.0 as *mut std::ffi::c_void;
    if ptr.is_null() {
        return Ok(None);
    }
    // SAFETY: SAPI's GetEvents transfers one reference for object/token
    // payloads, or one COM allocation for pointer/string payloads. Consume it
    // once even for filtered events, failed casts and conversion errors.
    unsafe {
        if ty == SPET_LPARAM_IS_OBJECT.0 || ty == SPET_LPARAM_IS_TOKEN.0 {
            let obj = IUnknown::from_raw(ptr);
            if tag == SPEI_RECOGNITION.0 {
                let result: ISpRecoResult = obj.cast()?;
                let mut s = PWSTR::null();
                result.GetText(0, u32::MAX, true, &mut s, None)?;
                ensure!(!s.is_null(), "Empty speech result");
                let text = s.to_string();
                CoTaskMemFree(Some(s.0.cast()));
                return Ok(Some(text?));
            }
        } else if ty == SPET_LPARAM_IS_STRING.0 || ty == SPET_LPARAM_IS_POINTER.0 {
            CoTaskMemFree(Some(ptr));
        }
    }
    Ok(None)
}

enum Event {
    Listening,
    Words(String),
    Done(Result<()>),
}

fn recognize(example: bool, stop: &AtomicBool, notify: impl Fn(Event)) -> Result<()> {
    // SAFETY: all SAPI interfaces remain on this thread, initialized as MTA.
    // The apartment guard is declared first, so interfaces are dropped before
    // CoUninitialize. The test path never constructs a microphone.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let _apartment = Apartment;
        let engine: ISpRecognizer =
            CoCreateInstance(&SpInprocRecognizer, None, CLSCTX_INPROC_SERVER)?;
        let input: IUnknown = if example {
            sample()?
        } else {
            ensure!(!stop.load(Ordering::Acquire), "Cancelled");
            CoCreateInstance(&SpMMAudioIn, None, CLSCTX_INPROC_SERVER)?
        };
        engine
            .SetInput(&input, !example)
            .context("No usable speech input")?;
        let events = engine.CreateRecoContext()?;
        events.SetNotifyWin32Event()?;
        let mask = [
            SPEI_RESERVED1,
            SPEI_RESERVED2,
            SPEI_RECOGNITION,
            SPEI_END_SR_STREAM,
        ]
        .iter()
        .fold(0_u64, |v, id| v | (1u64 << id.0));
        events.SetInterest(mask, mask)?;
        let grammar = events.CreateGrammar(1)?;
        grammar
            .LoadDictation(PCWSTR::null(), SPLO_STATIC)
            .context("Install the Windows speech language for this account")?;
        if stop.load(Ordering::Acquire) {
            return Ok(());
        }
        grammar.SetDictationState(SPRS_ACTIVE)?;
        engine
            .SetRecoState(SPRST_ACTIVE_ALWAYS)
            .context("Check microphone access in Windows")?;
        notify(Event::Listening);
        let now = Instant::now();
        let mut ended = false;
        while !ended
            && !stop.load(Ordering::Acquire)
            && now.elapsed() < Duration::from_secs(if example { 15 } else { 300 })
        {
            events.WaitForNotifyEvent(100)?;
            loop {
                let mut got = 0;
                let mut event = SPEVENT::default();
                events.GetEvents(1, &mut event, &mut got)?;
                if got == 0 {
                    break;
                }
                if event._bitfield & 0xffff == SPEI_END_SR_STREAM.0 {
                    ended = true
                }
                if let Some(text) = phrase(event)?
                    && !text.trim().is_empty()
                    && !stop.load(Ordering::Acquire)
                {
                    notify(Event::Words(text));
                }
            }
        }
        grammar.SetDictationState(SPRS_INACTIVE)?;
        engine.SetRecoState(SPRST_INACTIVE_WITH_PURGE)?;
    }
    Ok(())
}

fn append(draft: &mut String, s: &str) {
    if !draft.is_empty() && !draft.ends_with(char::is_whitespace) {
        draft.push(' ');
    }
    draft.push_str(s.trim());
}

struct Session {
    stop: Arc<AtomicBool>,
    rx: mpsc::Receiver<Event>,
    channel: String,
    example: bool,
    heard: bool,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

#[derive(Default)]
pub(super) struct Voice {
    session: Option<Session>,
    pub show: bool,
    status: String,
}
impl Voice {
    pub fn busy(&self) -> bool {
        self.session.is_some()
    }
    pub fn cancel(&mut self) {
        if let Some(job) = self.session.as_mut() {
            job.stop.store(true, Ordering::Release);
        }
    }
    fn start(&mut self, ctx: &egui::Context, channel: String, example: bool) {
        if self.busy() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        match std::thread::Builder::new()
            .name("dictation".into())
            .spawn(move || {
                let notify = |event| {
                    let _ = tx.send(event);
                    ctx.request_repaint();
                };
                let result = recognize(example, &flag, notify);
                notify(Event::Done(result));
            }) {
            Ok(_) => {
                self.session = Some(Session {
                    stop,
                    rx,
                    channel,
                    example,
                    heard: false,
                });
                self.status = "Starting speech recognition…".into();
            }
            Err(e) => self.status = e.to_string(),
        }
    }
    fn poll(&mut self, draft: &mut String) {
        let Some(job) = &mut self.session else { return };
        loop {
            let cancelled = job.stop.load(Ordering::Acquire);
            match job.rx.try_recv() {
                Ok(Event::Listening) if !cancelled => {
                    self.status = if job.example {
                        "Checking a synthesized sentence in memory…"
                    } else {
                        "Listening…  Stop before sending."
                    }
                    .into()
                }
                Ok(Event::Words(s)) if !cancelled => {
                    job.heard = true;
                    append(draft, &s);
                }
                Ok(Event::Done(result)) => {
                    self.status = match result {
                        _ if cancelled => "Stopped. Review your draft before sending.".into(),
                        Err(e) => {
                            format!("Speech unavailable. {e:#}. Windows + H is also available.")
                        }
                        _ if !job.heard => {
                            "No speech recognized. Check your input and language.".into()
                        }
                        _ if job.example => {
                            "Sample added to draft. No microphone or speakers used.".into()
                        }
                        _ => "Dictation ended. Review your draft before sending.".into(),
                    };
                    self.session = None;
                    break;
                }
                Ok(_) => (),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    self.session = None;
                    self.status = "Speech engine closed.".into();
                    break;
                }
            }
        }
    }
}
impl Studio {
    pub(super) fn dictating(&self) -> bool {
        self.voice.busy()
    }
    pub(super) fn speech_panel(&mut self, ctx: &egui::Context, p: Paint) {
        if self.page != Page::Chat
            || self
                .voice
                .session
                .as_ref()
                .is_some_and(|s| s.channel != self.channel)
        {
            self.voice.show = false;
        }
        if !self.voice.show || !ctx.input(|i| i.focused) || self.locked {
            self.voice.cancel();
        }
        self.voice.poll(&mut self.message);
        if !self.voice.show {
            return;
        }
        design::dialog(ctx, p, "Voice typing", 420., |ui| {
            ui.label("Offline Windows dictation adds phrases to this draft. Edit as you go. Nothing sends automatically.");
            ui.add_space(6.);
            if self.voice.busy() {
                if ui.add(design::main_key(p, "Stop dictation")).clicked() {
                    self.voice.cancel();
                }
            } else {
                ui.horizontal_wrapped(|ui| {
                    if ui.add(design::main_key(p, "Start microphone")).clicked() {
                        self.voice.start(ctx, self.channel.clone(), false);
                    }
                    let sample = "Add a synthetic sentence to this draft without using the microphone or speakers";
                    if ui.button("Test with sample").on_hover_text(sample).clicked() {
                        self.voice.start(ctx, self.channel.clone(), true);
                    }
                });
                ui.colored_label(p.quiet, "Stops on leaving chat, switching windows or after five minutes.");
            }
            if !self.voice.status.is_empty() {
                ui.label(&self.voice.status);
            }
            if !self.voice.busy() && ui.button("Back to draft").clicked() {
                self.voice.show = false;
            }
        });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.voice.cancel();
            self.voice.show = false;
        }
    }
}
#[test]
fn test_recognized_phrases_preserve_manual_edits() {
    let mut draft = String::from("typed");
    append(&mut draft, "one ");
    draft.push_str(" edit ");
    append(&mut draft, "two");
    assert_eq!(draft, "typed one edit two");
}
#[test]
#[ignore = "requires installed English SAPI voice and recognizer, no playback or microphone"]
fn offline_voice_loop() -> Result<()> {
    let words = std::cell::RefCell::new(String::new());
    recognize(true, &AtomicBool::new(false), |e| {
        if let Event::Words(s) = e {
            append(&mut words.borrow_mut(), &s)
        }
    })?;
    let words = words.into_inner().to_ascii_lowercase();
    println!("In-memory transcript {words:?}");
    ensure!(
        words.contains("fox") && words.contains("dog"),
        "No matching speech"
    );
    Ok(())
}

#[test]
fn cancelled_capture_never_updates_the_next_draft() {
    let (tx, rx) = mpsc::channel();
    let job = Session {
        stop: Arc::new(AtomicBool::new(false)),
        rx,
        channel: "a".into(),
        example: false,
        heard: false,
    };
    let mut voice = Voice {
        session: Some(job),
        ..Voice::default()
    };
    voice.cancel();
    let _ = tx.send(Event::Words("stale reply".into()));
    let _ = tx.send(Event::Done(Ok(())));
    let mut other = "current".to_string();
    voice.poll(&mut other);
    assert_eq!(other, "current");
    assert!(!voice.busy());
}

#[test]
#[ignore = "Physical microphone, requires the operator's immediate ready signal"]
fn local_microphone_check() -> Result<()> {
    ensure!(
        std::env::var("ZC_VOICE_READY").as_deref() == Ok("once"),
        "Wait for operator readiness"
    );
    let stop = AtomicBool::new(false);
    let detected = std::cell::Cell::new(false);
    let (tx, rx) = mpsc::channel::<()>();
    std::thread::scope(|s| -> Result<()> {
        let flag = &stop;
        s.spawn(move || {
            let _ = rx.recv_timeout(Duration::from_secs(10));
            flag.store(true, Ordering::Release);
        });
        let result = recognize(false, &stop, |event| {
            if let Event::Words(words) = event {
                let words = words.to_ascii_lowercase();
                if words.contains("brown") && words.contains("fox") {
                    detected.set(true);
                    stop.store(true, Ordering::Release);
                }
            }
        });
        let _ = tx.send(());
        result
    })?;
    ensure!(detected.get(), "Test phrase was not recognized");
    Ok(())
}
