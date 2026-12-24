use super::*;
use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2, pos2};
use std::time::{Duration, Instant};

pub(super) fn step(ctx: &egui::Context, app: &mut Studio, events: Vec<Event>, time: f64) -> egui::FullOutput {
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

pub(super) fn find_bounds_by_label(out: &egui::FullOutput, label: &str) -> Option<Rect> {
    let nodes = &out.platform_output.accesskit_update.as_ref()?.nodes;
    let find = |named: fn(&egui::accesskit::Node) -> Option<&str>| {
        nodes.iter().find_map(|(_, node)| {
            let b = node.bounds().filter(|_| named(node) == Some(label))?;
            Some(Rect::from_min_max(
                pos2(b.x0 as f32, b.y0 as f32),
                pos2(b.x1 as f32, b.y1 as f32),
            ))
        })
    };
    // Plain text, such as the caption of a field, has a value instead.
    find(|node| node.label()).or_else(|| find(|node| node.value()))
}

/// Where `words` are drawn, whatever a screen reader knows of them.
pub(super) fn drawn(out: &egui::FullOutput, words: &str) -> Option<Rect> {
    fn find(shape: &egui::Shape, words: &str) -> Option<Rect> {
        match shape {
            egui::Shape::Vec(all) => all.iter().find_map(|s| find(s, words)),
            egui::Shape::Text(t) if t.galley.text().contains(words) => Some(t.visual_bounding_rect()),
            _ => None,
        }
    }
    out.shapes.iter().find_map(|s| find(&s.shape, words))
}

pub(super) fn click_at(ctx: &egui::Context, app: &mut Studio, pos: Pos2, time: &mut f64) -> egui::FullOutput {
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
pub(super) const PATIENCE: Duration = Duration::from_secs(60);

pub(super) fn temporary() -> tempfile::TempDir {
    match std::env::var_os("ZC_TEST_TEMP").filter(|s| !s.is_empty()) {
        Some(root) => tempfile::tempdir_in(root).unwrap(),
        None => tempfile::tempdir().unwrap(),
    }
}
/// A window over a room in `path`, once it shows the project.
pub(super) fn open_room(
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
        app.connected && !app.channel.is_empty() && !app.board.project.is_empty() && complete(app)
    });
    app
}
/// Whether everything the room sends about the open project has arrived. It
/// comes in several parts, and a slow machine draws in between.
fn complete(app: &Studio) -> bool {
    let project = app.board.project.as_str();
    let parts = [&app.settings, &app.runtime, &app.admin.value["audit"]];
    parts.iter().all(|part| part["project_id"] == project)
}
/// Lets the window run until `reached`.
pub(super) fn until(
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
pub(super) fn press(ctx: &egui::Context, app: &mut Studio, label: &str, time: &mut f64) {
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
    only_opus(&reopen(&ctx, app, path, &mut t));
}

#[test]
fn a_room_that_was_held_says_why_and_opens_with_try_again() {
    let dir = temporary();
    let path = dir.path().join("Studio");
    crate::workspace::room::tests::with_studio(path.clone()).unwrap();
    let lock = std::fs::File::open(path.join("owner.lock")).unwrap();
    lock.try_lock().unwrap();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut t = 0.;
    let mut app = Studio::new(Source::Room { path, create: false });
    until(&ctx, &mut app, &mut t, "reason", |app| app.session.is_none() && !app.loading);
    assert_eq!(app.error, crate::workspace::room::TAKEN);
    drop(lock);
    press(&ctx, &mut app, "Try again", &mut t);
    until(&ctx, &mut app, &mut t, "project", |app| {
        app.connected && !app.board.project.is_empty() && complete(app)
    });
    assert!(app.error.is_empty());
}

/// Closes the window and opens its room in a new one.
fn reopen(ctx: &egui::Context, app: Studio, path: std::path::PathBuf, time: &mut f64) -> Studio {
    drop(app);
    // The closed window lets go of its room a moment later.
    let lock = std::fs::File::open(path.join("owner.lock")).unwrap();
    let deadline = Instant::now() + PATIENCE;
    while lock.try_lock().is_err() {
        assert!(Instant::now() < deadline, "The first window kept the room");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(lock);
    open_room(ctx, path, false, time)
}

/// Clicks into the field below a caption and types.
fn write_under(ctx: &egui::Context, app: &mut Studio, caption: &str, text: &str, time: &mut f64) {
    for _ in 0..4 {
        *time += 0.02;
        step(ctx, app, vec![], *time);
    }
    *time += 0.02;
    let out = step(ctx, app, vec![], *time);
    let above = find_bounds_by_label(&out, caption).expect("No such field");
    click_at(ctx, app, above.left_bottom() + Vec2::new(40., 18.), time);
    *time += 0.02;
    step(ctx, app, vec![Event::Text(text.into())], *time);
}

#[test]
fn a_saved_team_starts_a_new_project() {
    use super::crew::Look;
    let dir = temporary();
    let path = dir.path().join("Studio");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut t = 0.;
    let mut app = open_room(&ctx, path.clone(), true, &mut t);
    let look = |shape: u8, finish: u8| Look::read(&json!([shape, finish])).unwrap();
    let looks = [
        ("codex", look(1, 4)),
        ("gemini", look(2, 7)),
        ("opus", look(0, 9)),
    ];
    for (name, look) in looks {
        // Chosen for every project at once, as on Team, but only in memory.
        app.crew.save(name, look, true).unwrap();
    }
    let setups = [
        json!({"name":"codex","engine":"codex","model":"gpt-5.5","effort":"high"}),
        json!({"name":"opus","engine":"opus","model":"claude-opus-5-6","effort":"max"}),
    ];
    for setup in setups {
        app.control("edit_member", "", setup.clone());
        until(&ctx, &mut app, &mut t, "setup", |app| {
            let member = &app.runtime["agents"][field(&setup, "name")];
            app.available() && member["effort"] == setup["effort"]
        });
    }
    app.appearance.style = Style::Console;
    app.page = Page::Crew;
    let first = app.board.project.clone();

    press(&ctx, &mut app, "Team presets", &mut t);
    write_under(
        &ctx,
        &mut app,
        "Save the team of this project as",
        "Claude team",
        &mut t,
    );
    press(&ctx, &mut app, "Save team", &mut t);
    until(&ctx, &mut app, &mut t, "preset", |app| {
        app.available() && app.kept_teams().len() == 1
    });
    press(&ctx, &mut app, "Close", &mut t);

    app.open_projects();
    app.admin.project_name = "Next".into();
    app.admin.preset = field(&app.kept_teams()[0], "id").into();
    press(&ctx, &mut app, "Create project", &mut t);
    until(&ctx, &mut app, &mut t, "project", |app| {
        app.available() && items(&app.admin.value, "projects").len() == 2
    });
    assert!(app.admin.preset.is_empty());
    press(&ctx, &mut app, "Open Next", &mut t);
    let opened = |app: &Studio| app.available() && app.board.project != first && complete(app);
    until(&ctx, &mut app, &mut t, "new project", opened);

    let whole_team = |app: &Studio| {
        let team = &app.runtime["agents"];
        assert_eq!(app.roster(), ["codex", "gemini", "opus"]);
        assert_eq!(team["codex"]["model"], "gpt-5.5");
        assert_eq!(team["codex"]["effort"], "high");
        assert_eq!(team["opus"]["model"], "claude-opus-5-6");
        assert_eq!(team["opus"]["effort"], "max");
        let roles = &app.runtime["responders"]["configured"];
        assert_eq!(*roles, json!({"lead":"codex","backup":"opus"}));
        assert_eq!(looks.map(|(name, _)| (name, app.crew.look(name))), looks);
        assert_eq!(app.kept_teams()[0]["name"], "Claude team");
    };
    whole_team(&app);
    // Another look, chosen here, stays in this project.
    app.dress("opus", look(1, 1));
    until(&ctx, &mut app, &mut t, "look", |app| {
        app.available() && app.crew.look("opus") == look(1, 1)
    });
    app.dress("opus", look(0, 9));
    until(&ctx, &mut app, &mut t, "look", |app| {
        app.available() && app.crew.look("opus") == look(0, 9)
    });
    whole_team(&reopen(&ctx, app, path, &mut t));
}

/// The confirmation names who leaves, and only then does the team change.
#[test]
fn a_preset_replaces_the_team_of_a_project() {
    let dir = temporary();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut t = 0.;
    let mut app = open_room(&ctx, dir.path().join("Studio"), true, &mut t);
    app.appearance.style = Style::Comic;
    app.page = Page::Crew;
    app.control("preset_save", "", json!({"name":"Everyone"}));
    until(&ctx, &mut app, &mut t, "preset", |app| {
        app.available() && app.kept_teams().len() == 1
    });
    app.control("add_member", "", json!({"name":"neu","engine":"opus"}));
    until(&ctx, &mut app, &mut t, "teammate", |app| {
        app.available() && app.runtime["agents"].get("neu").is_some()
    });
    press(&ctx, &mut app, "Team presets", &mut t);
    press(&ctx, &mut app, "Use here: Everyone", &mut t);
    press(&ctx, &mut app, "Cancel", &mut t);
    assert!(app.runtime["agents"].get("neu").is_some());
    press(&ctx, &mut app, "Use here: Everyone", &mut t);
    // The key waits until the room has said what is open for neu.
    until(&ctx, &mut app, &mut t, "open work", |app| {
        app.available() && app.presets.answered()
    });
    press(&ctx, &mut app, "Use this team", &mut t);
    until(&ctx, &mut app, &mut t, "end of the dialog", |app| {
        app.available() && !app.presets.shown() && app.runtime["agents"].get("neu").is_none()
    });
    assert_eq!(app.roster(), ["codex", "gemini", "opus"]);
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

/// Every single shape of a frame that lies near `spot`.
fn shapes_near(out: &egui::FullOutput, spot: Rect) -> Vec<egui::Shape> {
    fn flat(shape: &egui::Shape, into: &mut Vec<egui::Shape>) {
        match shape {
            egui::Shape::Vec(list) => list.iter().for_each(|s| flat(s, into)),
            egui::Shape::Noop => {}
            one => into.push(one.clone()),
        }
    }
    let mut all = Vec::new();
    for clipped in &out.shapes {
        flat(&clipped.shape, &mut all);
    }
    all.retain(|s| s.visual_bounding_rect().intersects(spot));
    all
}

#[test]
fn a_field_shows_its_cursor_and_a_key_its_outline() {
    use egui::accesskit::{Action, ActionRequest, NodeId, Role};
    let focus = |target: NodeId| {
        Event::AccessKitActionRequest(ActionRequest {
            action: Action::Focus,
            target,
            data: None,
        })
    };
    for code in 0..8 {
        let mut app = Studio::new(Source::Room {
            path: Default::default(),
            create: false,
        });
        app.source = None;
        app.preview = true;
        app.reduced = true;
        app.connected = true;
        app.loading = false;
        app.appearance = Appearance::from_code(code);
        app.page = Page::Chat;
        app.board.project = "home".into();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        for i in 1..5 {
            step(&ctx, &mut app, vec![], 0.02 * f64::from(i));
        }
        // Past the half second for which egui draws the cursor of a field
        // that nobody has typed in.
        let without = step(&ctx, &mut app, vec![], 0.6);
        let nodes = &without.platform_output.accesskit_update.as_ref().unwrap().nodes;
        let find = |wanted: &dyn Fn(&egui::accesskit::Node) -> bool| {
            let (id, node) = nodes.iter().find(|(_, node)| wanted(node)).unwrap();
            let b = node.bounds().unwrap();
            let (min, max) = (pos2(b.x0 as f32, b.y0 as f32), pos2(b.x1 as f32, b.y1 as f32));
            (*id, Rect::from_min_max(min, max))
        };
        let (field, place) = find(&|n| n.role() == Role::MultilineTextInput);
        let (key, spot) = find(&|n| n.label() == Some("Just post"));
        // As far around as an outline reaches.
        let (place, spot) = (place.expand(10.), spot.expand(4.));
        let news = |out: &egui::FullOutput, near: Rect| {
            let before = shapes_near(&without, near);
            let mut now = shapes_near(out, near);
            now.retain(|s| !before.contains(s));
            now
        };

        step(&ctx, &mut app, vec![focus(field)], 0.62);
        let typing = step(&ctx, &mut app, vec![], 0.64);
        let new = news(&typing, place);
        assert!(
            matches!(&new[..], [egui::Shape::LineSegment { .. }]),
            "{code}: the field shows more or less than its cursor: {new:?}"
        );
        step(&ctx, &mut app, vec![], 1.3);
        let dark = step(&ctx, &mut app, vec![], 1.7);
        assert!(news(&dark, place).is_empty(), "{code}: the cursor never blinks");

        step(&ctx, &mut app, vec![focus(key)], 1.72);
        let reached = step(&ctx, &mut app, vec![], 1.74);
        assert!(news(&reached, place).is_empty(), "{code}: the cursor stays");
        let outline = app.appearance.paint().focus;
        assert!(
            news(&reached, spot)
                .iter()
                .any(|s| matches!(s, egui::Shape::Rect(r) if r.stroke.color == outline)),
            "{code}: the key has no outline"
        );
    }
}

#[test]
fn a_key_keeps_its_outline_where_a_field_stood() {
    let ctx = egui::Context::default();
    let paint = Appearance::from_code(0).paint();
    let mut text = String::new();
    let mut time = 0.;
    // The first widget of the page, and whether it has an outline.
    let mut show = |field: bool, reach: bool| {
        time += 0.02;
        let input = RawInput {
            time: Some(time),
            focused: true,
            ..Default::default()
        };
        let mut id = egui::Id::NULL;
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let first = if field {
                    ui.text_edit_singleline(&mut text)
                } else {
                    ui.button("Key")
                };
                if reach {
                    first.request_focus();
                }
                id = first.id;
            });
            looks::show_focus(ctx, paint);
        });
        let outlined = shapes_near(&out, Rect::EVERYTHING)
            .iter()
            .any(|s| matches!(s, egui::Shape::Rect(r) if r.stroke.color == paint.focus));
        (id, outlined)
    };
    show(true, false);
    let (field, at_once) = show(true, true);
    assert!(!at_once, "the outline flashes around a field reached after it was drawn");
    assert!(!show(true, false).1, "the field has an outline");

    // Another page, with a key in the place of the field.
    ctx.memory_mut(|m| m.surrender_focus(field));
    let (key, _) = show(false, true);
    assert_eq!(key, field, "the key has an id of its own, so this proves nothing");
    assert!(show(false, false).1, "the key has no outline");
}
