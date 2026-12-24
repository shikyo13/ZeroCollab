//! The way through the start window in a real room, and what a press on a
//! tile opens.
use super::{
    interaction_tests::{PATIENCE, click_at, find_bounds_by_label, step},
    projects::Entry,
    *,
};
use std::{path::Path, time::Instant};

/// The app on the room at `root`, driven frame by frame.
struct Desk {
    ctx: egui::Context,
    app: Studio,
    time: f64,
}
impl Desk {
    fn open(root: &Path) -> Self {
        let mut desk = Self::with(Studio::new(Source::Room {
            path: root.into(),
            create: !root.exists(),
        }));
        desk.until("the room to open", |app| {
            app.available() && !app.runtime.is_null() && !app.board.stream.is_empty()
        });
        desk
    }
    /// Starts the app again on the same room.
    fn restart(self, root: &Path) -> Self {
        drop(self);
        // The room's own thread lets go of it a moment later.
        let deadline = Instant::now() + PATIENCE;
        while crate::workspace::room::Room::open(root.into(), false).is_err() {
            assert!(Instant::now() < deadline, "The room stayed open");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Self::open(root)
    }
    fn with(app: Studio) -> Self {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        Self { ctx, app, time: 0. }
    }
    fn frame(&mut self) -> egui::FullOutput {
        self.time += 0.02;
        step(&self.ctx, &mut self.app, vec![], self.time)
    }
    fn until(&mut self, what: &str, done: impl Fn(&Studio) -> bool) {
        let deadline = Instant::now() + PATIENCE;
        while !done(&self.app) {
            assert!(
                Instant::now() < deadline,
                "Waited for {what}: {}",
                self.app.error
            );
            self.frame();
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
    }
    fn shows(&mut self, label: &str) -> bool {
        self.frame();
        find_bounds_by_label(&self.frame(), label).is_some()
    }
    /// Presses what is labelled so. A tile shows once the room has told of it.
    fn click(&mut self, label: &str) {
        self.frame();
        let deadline = Instant::now() + PATIENCE;
        let r = loop {
            if let Some(r) = find_bounds_by_label(&self.frame(), label) {
                break r;
            }
            let late = Instant::now() >= deadline;
            assert!(!late, "{label} is missing: {}", self.app.error);
            std::thread::sleep(std::time::Duration::from_millis(3));
        };
        // Left of the middle, where no tile has a control of its own.
        let at = r.left_center() + egui::vec2(r.width().min(40.) / 2., 0.);
        click_at(&self.ctx, &mut self.app, at, &mut self.time);
    }
    /// Waits until the start window shows, with the projects the room told.
    fn start_window(&mut self) {
        self.until("the start window", |app| {
            app.closed() && app.page == Page::Projects && app.available() && app.projects.known
        });
        assert!(self.app.destinations().is_empty());
        assert!(!self.shows("Board") && !self.shows("Run team"));
        assert!(self.shows("Add a project"));
    }
    fn home_of(&mut self, name: &str) {
        self.until("the project to open", |app| {
            app.page == Page::Overview && field(&app.settings, "project_name") == name
        });
    }
}
fn room() -> tempfile::TempDir {
    match std::env::var_os("ZC_TEST_TEMP").filter(|s| !s.is_empty()) {
        Some(root) => tempfile::tempdir_in(root),
        None => tempfile::tempdir(),
    }
    .unwrap()
}

#[test]
fn projects_are_created_closed_and_opened_from_the_start_window() {
    let dir = room();
    let root = dir.path().join("Team");
    let mut desk = Desk::open(&root);
    desk.start_window();
    assert!(!desk.shows("Open Studio"));

    desk.click("Add a project");
    desk.app.admin.project_name = "Garden".into();
    desk.click("Create project");
    desk.home_of("Garden");
    assert!(desk.shows("Board") && !desk.shows("Create project"));

    // The logo leads to all projects and a tile back into its project.
    desk.click("All projects");
    assert!(desk.app.page == Page::Projects);
    desk.click("Open Garden");
    assert!(desk.app.page == Page::Overview);

    // A draft keeps the project open, and is still there afterwards.
    desk.app.message = "Water the".into();
    desk.app.close_project();
    desk.app.page = Page::Projects;
    desk.click("Add a project");
    assert!(desk.app.error.contains("Garden holds something"));
    assert!(!desk.shows("Create project") && !desk.app.pending);
    assert_eq!(desk.app.message, "Water the");
    desk.app.message.clear();

    desk.app.page = Page::Overview;
    desk.click("Garden  ⏷");
    assert!(!desk.shows("Overview"));
    desk.click("Close project");
    desk.start_window();

    // A closed project stays closed after a restart.
    let mut desk = desk.restart(&root);
    desk.start_window();
    desk.until("the tiles", |app| !app.projects.is_empty());
    desk.click("Open Garden");
    desk.home_of("Garden");

    // An open one opens again, and archiving the last leaves none.
    let mut desk = desk.restart(&root);
    assert_eq!(desk.app.project_name(), "Garden");
    assert!(desk.app.page == Page::Board);
    let id = desk.app.board.project.clone();
    desk.app.control("project_archive", "", json!({"id":id}));
    desk.start_window();
    desk.until("the tile to go", |app| app.projects.is_empty());
    desk.click("Add a project");
    desk.click("Restore");
    desk.until("the tile to return", |app| !app.projects.is_empty());
    assert!(desk.app.closed());
}

#[test]
fn a_folder_opens_its_project_or_starts_one() {
    let dir = room();
    let folder = dir.path().join("Greenhouse");
    std::fs::create_dir(&folder).unwrap();
    let path = folder.to_str().unwrap();
    let mut desk = Desk::open(&dir.path().join("Team"));
    desk.start_window();

    desk.click("Add a project");
    desk.app.open_folder(path);
    assert_eq!(desk.app.admin.project_name, "Greenhouse");
    assert_eq!(desk.app.admin.repo, path);
    desk.click("Create project");
    desk.home_of("Greenhouse");
    assert_eq!(desk.app.settings["repository"], path);

    desk.app.close_project();
    desk.start_window();
    desk.until("the tile", |app| !app.projects.is_empty());
    desk.click("Add a project");
    desk.app
        .open_folder(&format!("{}/", path.replace('\\', "/")));
    desk.home_of("Greenhouse");
}

/// The events of a project with one finished task that waits, and one agent.
fn arrive(app: &mut Studio, id: &str) {
    let task = json!({"id":"t","title":"Compare both runs","status":"review","owner":"opus"});
    for (kind, data) in [
        (
            "project_state",
            json!({"project_id":id,"stream_id":id,"rev":1,"tasks":[task]}),
        ),
        ("settings", json!({"project_id":id,"project_name":id})),
        (
            "runtime_state",
            json!({"project_id":id,"paused":true,"agents":{"opus":{}},"waiting":[{"id":"t","kind":"review","by":"opus"}]}),
        ),
    ] {
        app.accept(json!({"type":kind,"data":data}));
    }
}
#[test]
fn a_tile_opens_the_agent_or_the_decision_that_was_pressed() {
    let mut app = Studio::new(Source::Room {
        path: Default::default(),
        create: false,
    });
    app.source = None;
    app.loading = false;
    arrive(&mut app, "garden");
    let mut desk = Desk::with(app);

    desk.app.open_project("attic", Entry::Member("opus".into()));
    desk.frame();
    assert!(
        desk.app.page == Page::Board,
        "Nothing opens before it is here"
    );
    arrive(&mut desk.app, "attic");
    desk.frame();
    assert!(desk.app.page == Page::Crew);
    assert_eq!(desk.app.crew.selected, "opus");

    desk.app.open_project("garden", Entry::Decision);
    arrive(&mut desk.app, "garden");
    desk.frame();
    assert!(desk.app.page == Page::Review);
    assert!(desk.shows("Approve"));

    // An error of another project's team does not hold it up.
    desk.app.open_project("attic", Entry::Home);
    desk.app
        .accept(json!({"type":"room_error","text":"The folder is gone"}));
    arrive(&mut desk.app, "attic");
    desk.frame();
    assert!(desk.app.page == Page::Overview);
    desk.app.open_project("garden", Entry::Home);
    arrive(&mut desk.app, "garden");
    desk.frame();

    // What the room refused does not open later by another way.
    desk.app.open_project("attic", Entry::Decision);
    desk.app
        .accept(json!({"type":"refused","text":"Missing project"}));
    assert_eq!(desk.app.error, "Missing project");
    desk.app.page = Page::Live;
    arrive(&mut desk.app, "attic");
    desk.frame();
    assert!(desk.app.page == Page::Live);
}
#[test]
fn the_tile_of_the_open_project_says_what_home_says() {
    let mut app = Studio::new(Source::Room {
        path: Default::default(),
        create: false,
    });
    app.source = None;
    arrive(&mut app, "garden");
    // The last look at all projects is older than what Home shows.
    let row = json!({"id":"garden","name":"Garden","paused":false,"link":{"connected":true},"done":7,"total":9});
    app.accept(json!({"type":"overview","data":{"projects":[row]}}));
    let tile = &app.tiles()[0];
    assert_eq!((tile.done, tile.total), (0, 1));
    assert!(!tile.running);
    assert_eq!(tile.need.as_ref().unwrap().words, "1 to review");

    app.runtime = json!({"project_id":"garden","paused":false,"link":{"connected":true},
        "jobs":[{"agent":"opus","state":"failed","title":"Water the beds"}]});
    let tile = &app.tiles()[0];
    assert!(tile.running && app.run_state(false).1);
    assert_eq!(tile.need.as_ref().unwrap().words, "Needs attention");
    app.runtime["jobs"][0]["state"] = json!("queued");
    assert!(app.tiles()[0].need.is_none());
    // A message that nobody answers calls the owner like a question.
    app.runtime["waiting"] = json!([{"id":"m","kind":"stuck"}]);
    let words = |app: &Studio| app.tiles()[0].need.as_ref().unwrap().words.clone();
    assert_eq!(words(&app), "1 stuck message");
    app.runtime["waiting"] = json!([{"id":"m","kind":"stuck"},{"id":"q","kind":"question"}]);
    assert_eq!(words(&app), "2 for you");
}

#[test]
fn every_tile_shows_the_looks_of_its_own_project() {
    let mut app = Studio::new(Source::Room {
        path: Default::default(),
        create: false,
    });
    app.source = None;
    arrive(&mut app, "garden");
    let runs = json!([{"agent":"gardener","title":"Water the beds"}]);
    app.runtime["runs"] = runs.clone();
    app.runtime["looks"] = json!({"gardener":[1,4]});
    let rows = json!([
        {"id":"garden","name":"Garden"},
        {"id":"attic","name":"Attic","runs":runs,"looks":{"gardener":[2,5]}},
        {"id":"cellar","name":"Cellar","runs":runs},
    ]);
    app.accept(json!({"type":"overview","data":{"projects":rows}}));
    let shown: Vec<_> = app.tiles().iter().map(|t| t.crew[0].look.kept()).collect();
    let usual = crew::Look::initial("gardener").kept();
    assert_eq!(shown, [json!([1, 4]), json!([2, 5]), usual]);
}
#[test]
fn escape_closes_the_list_of_teams_before_the_form() {
    let mut app = Studio::new(Source::Room {
        path: Default::default(),
        create: false,
    });
    app.source = None;
    app.loading = false;
    arrive(&mut app, "garden");
    app.accept(json!({"type":"overview","data":{"projects":[]}}));
    app.admin.value = json!({"presets":[{"id":"main","name":"Main team","agents":{}}]});
    app.page = Page::Projects;
    let mut desk = Desk::with(app);
    let escape = |desk: &mut Desk| {
        desk.time += 0.02;
        let key = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        step(&desk.ctx, &mut desk.app, vec![key], desk.time);
    };
    desk.click("Add a project");
    desk.app.admin.project_name = "Attic".into();
    desk.click("Empty team");
    assert!(desk.shows("Main team"));
    escape(&mut desk);
    assert!(!desk.shows("Main team") && desk.shows("Create project"));
    assert_eq!(desk.app.admin.project_name, "Attic");
    escape(&mut desk);
    assert!(!desk.shows("Create project"));
    assert!(desk.app.admin.project_name.is_empty());
}
