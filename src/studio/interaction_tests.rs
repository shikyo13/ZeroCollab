use super::*;
use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2, pos2};
use std::time::{Duration, Instant};

fn step(ctx: &egui::Context, app: &mut Studio, events: Vec<Event>, time: f64) -> egui::FullOutput {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), Vec2::new(1280., 800.))),
        time: Some(time),
        predicted_dt: 1.0 / 60.0,
        focused: true,
        events,
        ..Default::default()
    };
    ctx.run(input, |ctx| app.draw(ctx))
}

fn find_bounds_by_label(out: &egui::FullOutput, label: &str) -> Option<Rect> {
    let update = out.platform_output.accesskit_update.as_ref()?;
    for (_, node) in &update.nodes {
        if node.label() == Some(label)
            && let Some(b) = node.bounds()
        {
            return Some(Rect::from_min_max(
                pos2(b.x0 as f32, b.y0 as f32),
                pos2(b.x1 as f32, b.y1 as f32),
            ));
        }
    }
    None
}

fn click_at(ctx: &egui::Context, app: &mut Studio, pos: Pos2, time: &mut f64) -> egui::FullOutput {
    *time += 0.02;
    step(
        ctx,
        app,
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ],
        *time,
    );
    *time += 0.02;
    step(
        ctx,
        app,
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ],
        *time,
    )
}

#[test]
fn live_agent_opens_its_task_after_a_handoff() {
    let mut app = Studio::new(Source::Room {
        path: Default::default(),
        create: false,
    });
    app.source = None;
    app.connected = true;
    app.loading = false;
    app.page = Page::Live;
    app.board
        .reset(json!({
            "project_id":"home","stream_id":"main","rev":1,
            "tasks":[{"id":"t","title":"Replicate the result","status":"working","owner":"opus"}]
        }))
        .unwrap();
    for (order, name) in ["codex", "gemini", "opus", "auditor"]
        .into_iter()
        .enumerate()
    {
        let mut person = json!({"id":name,"name":name,"order":order,"state":"idle"});
        if name == "opus" {
            person["state"] = json!("working");
            person["task_id"] = json!("t");
            person["task_title"] = json!("Replicate the result");
        }
        app.live.person(person);
    }
    app.live
        .link(json!({"id":"h","kind":"handoff","from":"codex","to":"opus","task_id":"t"}));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut time = 0.02;
    step(&ctx, &mut app, vec![], time);
    time += 0.02;
    let out = step(&ctx, &mut app, vec![], time);
    let target = find_bounds_by_label(&out, "Open task for @opus: Replicate the result").unwrap();
    click_at(&ctx, &mut app, target.center(), &mut time);
    assert!(app.page == Page::Board);
    assert_eq!(app.selected, "t");
}

#[test]
fn home_and_project_settings_open_from_the_sidebar() {
    let mut app = Studio::new(Source::Room {
        path: Default::default(),
        create: false,
    });
    app.source = None;
    app.connected = true;
    app.loading = false;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut time = 0.02;
    step(&ctx, &mut app, vec![], time);
    time += 0.02;
    let out = step(&ctx, &mut app, vec![], time);
    let home = find_bounds_by_label(&out, "Home").unwrap();
    let board = find_bounds_by_label(&out, "Board").unwrap();
    let settings = find_bounds_by_label(&out, "Settings").unwrap();
    assert!(home.bottom() <= board.top() && board.bottom() <= settings.top());
    click_at(&ctx, &mut app, home.center(), &mut time);
    assert!(app.page == Page::Overview);
    click_at(&ctx, &mut app, settings.center(), &mut time);
    assert!(app.page == Page::Rooms);
    assert_eq!(app.admin.tab, rooms::Tab::General as u8);
}

/// How long a room may take to open or save on a busy machine.
const PATIENCE: Duration = Duration::from_secs(60);

fn temporary() -> tempfile::TempDir {
    match std::env::var_os("ZC_TEST_TEMP").filter(|s| !s.is_empty()) {
        Some(root) => tempfile::tempdir_in(root).unwrap(),
        None => tempfile::tempdir().unwrap(),
    }
}
/// A window over a room in `path`, once it shows the project.
fn open_room(
    ctx: &egui::Context,
    path: std::path::PathBuf,
    create: bool,
    time: &mut f64,
) -> Studio {
    // The team is seeded here because a new project starts without one.
    if create {
        crate::workspace::room::tests::with_studio(path.clone()).unwrap();
    }
    let mut app = Studio::new(Source::Room {
        path,
        create: false,
    });
    until(ctx, &mut app, time, "the first sync", |app| {
        app.connected
            && !app.channel.is_empty()
            && app.settings["project_id"] == app.board.project
            && !app.board.project.is_empty()
    });
    app
}
/// Lets the window run until `reached`.
fn until(
    ctx: &egui::Context,
    app: &mut Studio,
    time: &mut f64,
    what: &str,
    reached: impl Fn(&Studio) -> bool,
) {
    let deadline = Instant::now() + PATIENCE;
    while !reached(app) {
        assert!(Instant::now() < deadline, "No {what}: {}", app.error);
        *time += 0.02;
        step(ctx, app, vec![], *time);
        std::thread::sleep(Duration::from_millis(5));
    }
}
/// Presses the control called `label`, once it stands still.
fn press(ctx: &egui::Context, app: &mut Studio, label: &str, time: &mut f64) {
    let mut out = None;
    for _ in 0..4 {
        *time += 0.02;
        out = Some(step(ctx, app, vec![], *time));
    }
    let at = find_bounds_by_label(&out.unwrap(), label)
        .unwrap_or_else(|| panic!("No control called {label}: {}", app.error));
    click_at(ctx, app, at.center(), time);
}

#[test]
fn removed_teammates_stay_gone_after_a_restart() {
    let dir = temporary();
    let path = dir.path().join("Studio");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut t = 0.;
    let mut app = open_room(&ctx, path.clone(), true, &mut t);
    app.appearance.style = Style::Console;
    app.page = Page::Crew;
    app.admin.lead = "codex".into();
    app.draft.owner = "gemini".into();
    for (name, key) in [("codex", "Remove Codex"), ("gemini", "Remove Gemini")] {
        press(&ctx, &mut app, &format!("Remove {name} from the team"), &mut t);
        until(&ctx, &mut app, &mut t, "facts", |app| {
            app.available() && app.leaving.as_ref().is_some_and(|l| l.known())
        });
        press(&ctx, &mut app, key, &mut t);
        until(&ctx, &mut app, &mut t, "removal", |app| {
            app.available()
                && app.leaving.is_none()
                && app.runtime["agents"].get(name).is_none()
        });
    }
    let only_opus = |app: &Studio| {
        assert_eq!(app.roster(), ["opus"]);
        let roles = &app.runtime["responders"]["configured"];
        assert_eq!(*roles, json!({"lead":"opus","backup":""}));
        let offered = crate::mentions::choices(&app.runtime["agents"]);
        for gone in ["codex", "gemini", "neon"] {
            assert!(!offered.contains(&gone), "{offered:?}");
        }
    };
    only_opus(&app);
    assert!(app.admin.lead != "codex" && app.draft.owner.is_empty());
    drop(app);
    // The closed window lets go of its room a moment later.
    let lock = std::fs::File::open(path.join("owner.lock")).unwrap();
    let deadline = Instant::now() + PATIENCE;
    while lock.try_lock().is_err() {
        assert!(Instant::now() < deadline, "The first window kept the room");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(lock);
    let app = open_room(&ctx, path, false, &mut t);
    only_opus(&app);
}

#[test]
fn mouse_click_send_restores_chat_composer_focus() {
    let dir = temporary();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut t = 0.0;
    let mut app = open_room(&ctx, dir.path().join("Studio"), true, &mut t);

    app.page = Page::Chat;
    app.desk.route = 0; // Just post: sends directly without waking external providers.
    app.message = "First message".into();

    // Let egui TopBottomPanel and ScrollArea layout stabilize before reading button bounds.
    let mut out = step(&ctx, &mut app, vec![], t + 0.02);
    t += 0.02;
    for _ in 0..3 {
        t += 0.02;
        out = step(&ctx, &mut app, vec![], t);
    }
    let send_rect = find_bounds_by_label(&out, "Send").expect("Send button missing in Chat view");
    let send_center = send_rect.center();

    // Perform a physical pointer press + release on Send.
    // On release, pointer click triggers Send and requests deferred focus restoration.
    click_at(&ctx, &mut app, send_center, &mut t);

    // Confirm Send was actually submitted (either pending or already acknowledged).
    let ack_deadline = Instant::now() + PATIENCE;
    while app.pending || app.message == "First message" {
        assert!(
            Instant::now() < ack_deadline,
            "Send was not submitted or acknowledgment timed out (pending={}, message={:?}, error={:?})",
            app.pending,
            app.message,
            app.error
        );
        t += 0.02;
        step(&ctx, &mut app, vec![], t);
        std::thread::sleep(Duration::from_millis(5));
    }
    // Step one more clean frame so deferred return_focus has applied.
    t += 0.02;
    step(&ctx, &mut app, vec![], t);

    // Verify the composer actually holds focus and receives typed text WITHOUT re-clicking it.
    t += 0.02;
    step(&ctx, &mut app, vec![Event::Text("Second message".into())], t);
    assert_eq!(
        app.message, "Second message",
        "Composer lost focus after physical mouse click on Send"
    );
    t += 0.02;
    step(&ctx, &mut app, vec![Event::Text(" 🙂 @ne".into())], t);
    t += 0.02;
    let options = step(&ctx, &mut app, vec![], t);
    let neon = find_bounds_by_label(&options, "@neon").expect("Missing mention completion");
    click_at(&ctx, &mut app, neon.center(), &mut t);
    assert_eq!(app.message, "Second message 🙂 @neon ");
}

#[test]
fn native_chat_composer_stays_enabled_during_pending_send_and_preserves_next_draft() {
    let mut app = Studio::new(Source::Room {
        path: Default::default(),
        create: false,
    });
    app.source = None;
    app.connected = true;
    app.loading = false;
    app.page = Page::Chat;
    app.channel = "general".into();
    app.board.project = "home".into();
    app.settings = json!({"project_id":"home","sessions":[{"id":"general","title":"General"}]});
    app.desk.route = 0;
    app.message = "First".into();
    app.outgoing = Some((
        "req-1".into(),
        json!({"channel":"general","action":"message","update":"First","quote":null}),
    ));
    app.pending = true;

    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut t = 0.0;

    let mut out = step(&ctx, &mut app, vec![], t + 0.02);
    t += 0.02;
    for _ in 0..3 {
        t += 0.02;
        out = step(&ctx, &mut app, vec![], t);
    }
    // Locate the multiline composer TextEdit node (labelled by "Message" caption).
    let editor_rect = out
        .platform_output
        .accesskit_update
        .as_ref()
        .and_then(|u| {
            u.nodes.iter().find_map(|(_, n)| {
                matches!(
                    n.role(),
                    egui::accesskit::Role::MultilineTextInput | egui::accesskit::Role::TextInput
                )
                .then(|| n.bounds())
                .flatten()
                .map(|b| {
                    Rect::from_min_max(
                        pos2(b.x0 as f32, b.y0 as f32),
                        pos2(b.x1 as f32, b.y1 as f32),
                    )
                })
            })
        })
        .expect("Chat composer TextInput missing");

    click_at(&ctx, &mut app, editor_rect.center(), &mut t);
    t += 0.02;
    step(
        &ctx,
        &mut app,
        vec![
            Event::Key {
                key: Key::End,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
            Event::Text(" + next draft".into()),
        ],
        t,
    );

    assert!(app.pending, "Request should still be in-flight");
    assert_eq!(
        app.message, "First + next draft",
        "Native chat composer was disabled while Send was pending"
    );

    // Deliver the saved acknowledgment and verify only the sent prefix is removed.
    app.accept(json!({"type":"saved","action":"message","request_id":"req-1"}));
    assert!(!app.pending);
    assert_eq!(
        app.message, " + next draft",
        "Saved ack wiped text typed while Send was in-flight"
    );
}
