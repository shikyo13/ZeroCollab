#![cfg(feature = "preview")]
use eframe::egui::{Event, Key, Modifiers, accesskit::Role, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use rusqlite::Connection;
use serde_json::json;
use std::time::{Duration, Instant};
use zerocollab::{session::Source, studio::Studio, workspace::room::Room};

/// How long a room may take to open or save on a busy machine.
const PATIENCE: Duration = Duration::from_secs(60);

fn temp_dir() -> tempfile::TempDir {
    match std::env::var_os("ZC_TEST_TEMP").filter(|s| !s.is_empty()) {
        Some(root) => tempfile::tempdir_in(root).unwrap(),
        None => tempfile::tempdir().unwrap(),
    }
}

#[test]
fn chat_mouse_send_preserves_focus_persists_two_posts_and_bounds_composer_height() {
    let dir = temp_dir();
    let room_root = dir.path().join("Studio");
    let project = Room::open(room_root.clone(), true)
        .unwrap()
        .add_project(&json!({"name":"Studio","open":true}))
        .unwrap();
    let db_path = room_root.join(format!("project-{project}.zcwork"));
    {
        let db = Connection::open(&db_path).unwrap();
        db.execute(
            "INSERT INTO work(id,title,owner,status,details,next,priority,changed,updated) VALUES('t-kanban','Verify five Kanban columns','codex','open','Check columns','Next',2,1,1.0)",
            [],
        )
        .unwrap();
    }
    let app = Studio::new(Source::Room {
        path: room_root.clone(),
        create: false,
    });
    let mut h = Harness::builder()
        .with_size(vec2(1280., 800.))
        .build_state(|ctx, s: &mut Studio| s.draw(ctx), app);

    let deadline = Instant::now() + PATIENCE;
    while h.query_by_label("Chat").is_none()
        || h.query_all_by_label_contains("Verify five Kanban columns").next().is_none()
    {
        assert!(Instant::now() < deadline, "Studio failed to load populated room");
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }

    // 1. Default populated board tracks all 5 Kanban lanes and renders the task card.
    assert_eq!(h.state().board.lanes.len(), 5);
    assert_eq!(h.state().board.lanes[0].len(), 1);
    // At compact width, all 5 status columns also appear as accessible lane tabs.
    h.set_size(vec2(640., 540.));
    h.run_steps(3);
    for col in ["Open", "Working", "Blocked", "Review", "Done"] {
        assert!(
            h.query_all_by_label_contains(col).next().is_some(),
            "Expected Kanban column {col} tab at compact width"
        );
    }
    h.set_size(vec2(1280., 800.));
    h.run_steps(3);

    // 2. Navigate to Chat, select "Just post", type first message, click Send with pointer.
    h.get_by_label("Chat").click();
    h.run_steps(4);
    h.get_by_label("Just post").click();
    h.run_steps(3);

    let editor = h.get_by_role(eframe::egui::accesskit::Role::MultilineTextInput);
    editor.click();
    h.run_steps(2);
    h.input_mut().events.push(Event::Text("First harness message".into()));
    h.run_steps(3);

    h.get_by_label("Send").click();
    // Wait until the first post lands in SQLite while stepping UI frames cleanly.
    let wait_post = |expected: &str, h: &mut Harness<'_, Studio>| {
        let limit = Instant::now() + PATIENCE;
        loop {
            h.step();
            if let Ok(db) = Connection::open(&db_path) {
                let found: i64 = db
                    .query_row(
                        "SELECT count(*) FROM posts WHERE body=?1",
                        [expected],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                if found >= 1 {
                    return;
                }
            }
            assert!(Instant::now() < limit, "Timed out waiting for post {expected:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    wait_post("First harness message", &mut h);
    h.run_steps(3);

    // 3. Without clicking the editor again, type a second message and submit with Ctrl+Enter.
    h.input_mut().events.push(Event::Text("Second harness message".into()));
    h.run_steps(2);
    h.input_mut().events.push(Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    });
    h.run_steps(2);
    wait_post("Second harness message", &mut h);

    // 4. Verify a 40-line draft keeps the composer bounded inside the viewport (<= 25% viewport height).
    let tall = (0..40).map(|i| format!("Line {i}")).collect::<Vec<_>>().join("\n");
    h.input_mut().events.push(Event::Text(tall));
    h.run_steps(3);
    let send_bounds = h
        .get_by_label("Send")
        .rect();
    assert!(
        send_bounds.max.y <= 800.0 && send_bounds.min.y >= 550.0,
        "40-line draft overflowed or broke composer vertical bounds: send_bounds={send_bounds:?}"
    );
}

/// Steps the window until the room has answered.
fn wait_for(
    h: &mut Harness<'_, Studio>,
    what: &str,
    reached: impl Fn(&Harness<'_, Studio>) -> bool,
) {
    let deadline = Instant::now() + PATIENCE;
    while !reached(h) {
        assert!(Instant::now() < deadline, "Timed out waiting for {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    h.run_steps(3);
}

/// Types into the field that `find` picks.
fn write(h: &mut Harness<'_, Studio>, role: Role, label: Option<&str>, text: &str) {
    match label {
        Some(label) => h.get_by_role_and_label(role, label).click(),
        None => h.get_by_role(role).click(),
    }
    h.run_steps(2);
    h.input_mut().events.push(Event::Text(text.into()));
    h.run_steps(3);
}

/// The window on a new project, which has nobody on its team.
fn empty_project(room: std::path::PathBuf) -> Harness<'static, Studio> {
    Room::open(room.clone(), true)
        .unwrap()
        .add_project(&json!({"name":"Studio","open":true}))
        .unwrap();
    let app = Studio::new(Source::Room {
        path: room,
        create: false,
    });
    let mut h = Harness::builder()
        .with_size(vec2(1280., 800.))
        .build_state(|ctx, s: &mut Studio| s.draw(ctx), app);
    wait_for(&mut h, "the room", |h| {
        h.state().runtime["agents"].is_object()
    });
    h
}

fn open_page(h: &mut Harness<'_, Studio>, page: &str) {
    h.get_by_role_and_label(Role::Button, page).click();
    h.run_steps(4);
}

/// Presses the lowest key of this name: a form's own, or the one under a page.
fn press_lowest(h: &mut Harness<'_, Studio>, key: &str) {
    let lowest = h
        .query_all_by_role_and_label(Role::Button, key)
        .max_by(|a, b| a.rect().bottom().total_cmp(&b.rect().bottom()));
    lowest.unwrap().click();
    h.run_steps(4);
}

/// Fills the open form for the first teammate.
fn first_joins(h: &mut Harness<'_, Studio>, name: &str) {
    write(h, Role::TextInput, Some("Handle"), name);
    h.get_by_label("Claude").click();
    h.run_steps(3);
    press_lowest(h, "Add teammate");
    wait_for(h, "the first teammate", |h| {
        h.state().runtime["responders"]["configured"]["lead"] == name
    });
}

/// From an empty project to a goal that can start, each step reached by the key
/// beside what is missing. Starting it is left out: that would call a provider.
#[test]
fn an_empty_project_leads_to_its_first_goal() {
    let dir = temp_dir();
    let folder = dir.path().join("work");
    std::fs::create_dir(&folder).unwrap();
    let mut h = empty_project(dir.path().join("Studio"));

    open_page(&mut h, "Board");
    h.get_by_label("Run team").click();
    h.run_steps(4);
    assert_eq!(
        h.query_all_by_label("Nobody is on the team yet. Add a teammate first.")
            .count(),
        2
    );
    h.query_all_by_label("Add teammate").last().unwrap().click();
    h.run_steps(4);
    first_joins(&mut h, "zoe");

    open_page(&mut h, "Board");
    write(
        &mut h,
        Role::MultilineTextInput,
        None,
        "Write the first page",
    );
    assert!(h.get_by_label("Start goal").accesskit_node().is_disabled());
    h.get_by_label("Link folder").click();
    h.run_steps(4);
    write(
        &mut h,
        Role::TextInput,
        Some("Local folder"),
        folder.to_str().unwrap(),
    );
    h.get_by_label("Link folder").click();
    wait_for(&mut h, "the linked folder", |h| {
        h.state().settings["repository"] != ""
    });

    open_page(&mut h, "Board");
    assert!(!h.get_by_label("Start goal").accesskit_node().is_disabled());
}

/// A task that cannot start gives way to the page that fixes it, and what was
/// typed is still there afterwards.
#[test]
fn a_refused_task_makes_room_for_what_is_missing() {
    let dir = temp_dir();
    let mut h = empty_project(dir.path().join("Studio"));
    open_page(&mut h, "Team");
    press_lowest(&mut h, "Add teammate");
    first_joins(&mut h, "zoe");

    open_page(&mut h, "Board");
    h.get_by_label_contains("New task").click();
    h.run_steps(4);
    write(&mut h, Role::TextInput, Some("Title"), "Read the logs");
    h.get_by_label("Zoe").click();
    h.run_steps(3);
    for (key, field) in [("Link folder", "Local folder"), ("Add teammate", "Handle")] {
        h.get_by_label("Create and run").click();
        wait_for(&mut h, "the refusal", |h| {
            h.query_by_label("Dismiss").is_some()
        });
        press_lowest(&mut h, key);
        assert!(h.query_by_label("Create and run").is_none());
        write(&mut h, Role::TextInput, Some(field), "typed");
        let typed = h.get_by_role_and_label(Role::TextInput, field).value();
        assert_eq!(typed.as_deref(), Some("typed"));
        if field == "Handle" {
            h.get_by_label("Cancel").click();
            h.run_steps(4);
        }

        open_page(&mut h, "Board");
        h.get_by_label_contains("New task").click();
        h.run_steps(4);
        let title = h.get_by_role_and_label(Role::TextInput, "Title").value();
        assert_eq!(title.as_deref(), Some("Read the logs"));
    }
}
