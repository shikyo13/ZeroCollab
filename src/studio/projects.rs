//! The start window and overview of all projects: a tile for each one, and a
//! last tile that adds one. Each look draws the tiles and answers with what
//! was pressed.
use super::{
    crew::{Crew, Look},
    design::subhead,
    home::FRAME,
    team::{Grid, place},
    *,
};
use egui::{Key, ScrollArea, Ui};
use std::path::Path;

/// Seconds from the room's answer to the next look at all projects.
const EVERY: f64 = 2.;
/// Tiles are as high as they are drawn, however few there are.
const TILES: Grid = Grid {
    narrowest: 300.,
    gap: 16.,
    shortest: 172.,
    tallest: 172.,
};
/// Width of the dialog that adds a project.
const DIALOG: f32 = 480.;
/// What the last tile does. It says so while there is no other tile.
pub const ADD: &str = "Create or open a project";

// What a project's running state says. Home, the frame and the tiles all
// read it here, so they always agree.

/// Whether the team of a project in the room takes up work.
pub fn running(runtime: &V) -> bool {
    runtime["paused"] != true && runtime["link"]["connected"] == true
}
/// What waits for the owner, the next first: questions, then finished work. The
/// room keeps this list, and everything that calls the owner reads it here.
pub fn waiting(runtime: &V) -> &[V] {
    items(runtime, "waiting")
}
/// Work that stopped and goes on only once the owner has looked at it.
pub fn stuck(runtime: &V) -> impl Iterator<Item = &V> {
    items(runtime, "jobs")
        .iter()
        .filter(|j| !matches!(field(j, "state"), "queued" | "running"))
}

/// An agent at work, and what on.
pub struct Worker {
    pub name: String,
    pub look: Look,
    pub doing: String,
}
impl Worker {
    pub fn about(&self) -> String {
        format!("@{}\n{}", self.name, self.doing)
    }
}
/// A row of round faces.
pub struct Faces<'a> {
    pub shown: &'a [Worker],
    /// Agents that have no room. The place after the last face says how many.
    pub more: usize,
    size: f32,
    step: f32,
}
impl<'a> Faces<'a> {
    /// Fits faces of `size` in `width`, `gap` apart or closer together.
    pub fn fit(crew: &'a [Worker], width: f32, size: f32, gap: f32) -> Self {
        /// Least part of a face that the next one leaves in view.
        const SEEN: f32 = 0.7;
        let room = (width - size).max(0.);
        let most = 1 + (room / (size * SEEN)) as usize;
        let shown = if crew.len() > most {
            most - 1
        } else {
            crew.len()
        };
        let places = crew.len().min(most);
        Self {
            shown: &crew[..shown],
            more: crew.len() - shown,
            size,
            step: (room / places.saturating_sub(1).max(1) as f32).min(size + gap),
        }
    }
    /// Middle of the `i`th place in a row that starts at `left`.
    pub fn place(&self, left: egui::Pos2, i: usize) -> egui::Pos2 {
        left + egui::vec2(self.size / 2. + i as f32 * self.step, 0.)
    }
}
/// What waits for the owner, in a word or two and in a sentence.
pub struct Need {
    pub words: String,
    pub about: String,
}
impl Need {
    fn read(runtime: &V) -> Option<Self> {
        let of = |kind: &str| waiting(runtime).iter().filter(|w| w["kind"] == kind).count();
        let stuck_messages = of("stuck");
        let (words, about) = match (of("question") + stuck_messages, of("review")) {
            (0, 0) => {
                let job = stuck(runtime).next()?;
                let about = format!("Needs attention: {}", field(job, "title"));
                ("Needs attention".into(), about)
            }
            (0, 1) => ("1 to review".into(), "Finished work waits for you".into()),
            (0, n) => (
                format!("{n} to review"),
                format!("{n} finished tasks wait for you"),
            ),
            (1, 0) if stuck_messages == 1 => (
                "1 stuck message".into(),
                "One of your agents gets no answer from another".into(),
            ),
            (n, 0) if stuck_messages > 0 => (
                format!("{n} for you"),
                format!("{n} questions and stuck messages wait for you"),
            ),
            (1, 0) => ("1 question".into(), "An agent waits for your answer".into()),
            (n, 0) => (
                format!("{n} questions"),
                format!("{n} questions wait for your answer"),
            ),
            (asked, done) => (
                format!("{} for you", asked + done),
                format!("Waiting for you: {asked} to answer, {done} to review"),
            ),
        };
        Some(Self { words, about })
    }
}
/// One project.
pub struct Tile {
    pub id: String,
    pub name: String,
    pub running: bool,
    pub crew: Vec<Worker>,
    pub done: usize,
    pub total: usize,
    pub need: Option<Need>,
    /// Why the room cannot read the project.
    pub fault: String,
}
impl Tile {
    fn read(row: &V, runtime: &V, (done, total): (usize, usize), crew: &Crew) -> Self {
        let runs = items(runtime, "runs").iter();
        Self {
            id: field(row, "id").into(),
            name: field(row, "name").into(),
            running: running(runtime),
            crew: runs
                .map(|run| Worker {
                    name: field(run, "agent").into(),
                    look: crew.look_in(&runtime["looks"], field(run, "agent")),
                    doing: field(run, "title").into(),
                })
                .collect(),
            done,
            total,
            need: Need::read(runtime),
            fault: field(row, "error").into(),
        }
    }
    pub fn share(&self) -> f32 {
        self.done as f32 / self.total.max(1) as f32
    }
    pub fn progress(&self) -> String {
        match self.total {
            0 => "No tasks yet".into(),
            n => format!("{} of {n} tasks done", self.done),
        }
    }
    /// The whole tile in words.
    pub fn about(&self) -> String {
        let team = if self.running {
            "Team running"
        } else {
            "Team stopped"
        };
        if self.fault.is_empty() {
            format!("{}\n{team}, {}", self.name, self.progress().to_lowercase())
        } else {
            format!("{}\n{}", self.name, self.fault)
        }
    }
}

/// Where a project opens.
pub enum Entry {
    Home,
    Member(String),
    /// What waits for the owner.
    Decision,
}
/// What was pressed.
pub enum Choice {
    Open(String, Entry),
    Add,
}
/// A project on its way to the screen.
struct Arrival {
    /// The project that was open when it was chosen.
    from: String,
    at: Entry,
}
#[derive(Default)]
pub struct Projects {
    /// The projects as the room last told them, the one opened last first.
    rows: Vec<V>,
    /// The room answered at least once.
    pub known: bool,
    asked: bool,
    /// When to ask again.
    due: f64,
    arrival: Option<Arrival>,
    adding: bool,
    /// The chosen folder belongs to no project yet.
    unused: bool,
}
impl Projects {
    pub fn receive(&mut self, data: &V, now: f64) {
        self.rows = items(data, "projects").to_vec();
        self.known = true;
        self.asked = false;
        self.due = now + EVERY;
    }
    /// Something about the projects changed, so what is shown is old.
    pub fn outdated(&mut self) {
        self.asked = false;
        self.due = 0.;
    }
    /// The room refused something, or is gone.
    pub fn stay(&mut self, now: f64) {
        self.arrival = None;
        self.ask_later(now);
    }
    /// The last question may have gone unanswered.
    pub fn ask_later(&mut self, now: f64) {
        self.asked = false;
        self.due = now + EVERY;
    }
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
    /// The project that uses `folder`.
    fn at_folder(&self, folder: &str) -> Option<&str> {
        let wanted = normal(folder);
        self.rows
            .iter()
            .find(|row| !field(row, "path").is_empty() && normal(field(row, "path")) == wanted)
            .map(|row| field(row, "id"))
    }
}
/// A folder's path in one spelling, however it was written.
fn normal(folder: &str) -> String {
    let path = folder.trim().replace('\\', "/");
    let path = path.trim_end_matches('/');
    if cfg!(windows) {
        path.to_lowercase()
    } else {
        path.into()
    }
}

impl Studio {
    /// Whether no project is open. The room then shows its start window.
    pub(super) fn closed(&self) -> bool {
        self.native
            && self.connected
            && self.board.project.is_empty()
            && !self.board.stream.is_empty()
    }
    /// Says that the open project holds a draft, which leaving it would lose.
    fn mention_draft(&mut self) {
        self.error = format!(
            "{} holds something you have not sent or saved yet. Finish or clear it first.",
            self.project_name()
        );
    }
    /// Opens a project, unless that would lose a draft.
    pub(super) fn open_project(&mut self, id: &str, at: Entry) {
        if id == self.board.project {
            self.arrive(at);
        } else if self.dirty() {
            self.mention_draft();
        } else {
            self.change_project("project_switch", json!({"id":id}), at);
        }
    }
    pub(super) fn close_project(&mut self) {
        if self.dirty() {
            self.mention_draft();
        } else {
            self.control("project_close", "", json!({}));
        }
    }
    /// Sends a change that opens another project.
    pub(super) fn change_project(&mut self, op: &str, body: V, at: Entry) {
        let ready = self.available();
        self.control(op, "", body);
        if ready {
            let from = self.board.project.clone();
            self.projects.arrival = Some(Arrival { from, at });
        }
    }
    /// Goes to where the project was meant to open, once all of it is here.
    pub(super) fn finish_arrival(&mut self) {
        let here = &self.board.project;
        let ready = self.available() && !here.is_empty() && !self.runtime.is_null();
        if ready && let Some(arrival) = self.projects.arrival.take_if(|a| a.from != *here) {
            self.arrive(arrival.at);
        }
    }
    fn arrive(&mut self, at: Entry) {
        self.projects.adding = false;
        self.go(Page::Overview, "Home");
        match at {
            Entry::Home => {}
            Entry::Member(name) => self.open_team(&name),
            Entry::Decision => match self.waiting() {
                Some(w) => self.look_closer(&w),
                None if stuck(&self.runtime).next().is_some() => self.open_queue(),
                None => {}
            },
        }
    }
    fn ask_for_projects(&mut self, ctx: &egui::Context) {
        if !self.connected || self.preview || ctx.input(|i| i.viewport().minimized == Some(true)) {
            return;
        }
        let left = self.projects.due - self.clock;
        if left > 0. {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        } else if !self.projects.asked {
            self.projects.asked = self.send(json!({"action":"overview"}));
        }
    }
    pub(super) fn tiles(&self) -> Vec<Tile> {
        let tile = |row: &V| {
            if row["id"] == self.board.project {
                // What is on screen is newer than the last look at all.
                let counts = (self.board.lane(4).len(), self.board.all.len());
                return Tile::read(row, &self.runtime, counts, &self.crew);
            }
            let count = |name: &str| row[name].as_u64().unwrap_or_default() as usize;
            Tile::read(row, row, (count("done"), count("total")), &self.crew)
        };
        self.projects.rows.iter().map(tile).collect()
    }
    pub(super) fn projects_page(&mut self, ui: &mut Ui, p: Paint) {
        self.ask_for_projects(ui.ctx());
        if self.projects.known {
            let tiles = self.tiles();
            let mut choice = None;
            ScrollArea::vertical()
                .id_salt("projects")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut places = place(ui, &TILES, tiles.len() + 1);
                    let last = places.pop();
                    for (tile, r) in tiles.iter().zip(places) {
                        if !ui.is_rect_visible(r) {
                            continue;
                        }
                        let pressed = match p.look.style {
                            Style::Comic => comic::projects::tile(ui, r, tile, &self.art(), p),
                            Style::Console => console::projects::tile(ui, r, tile, &self.art(), p),
                        };
                        choice = pressed.or(choice.take());
                    }
                    let alone = tiles.is_empty();
                    let add = last.is_some_and(|r| match p.look.style {
                        Style::Comic => comic::projects::add(ui, r, alone, p),
                        Style::Console => console::projects::add(ui, r, alone, p),
                    });
                    if add {
                        choice = Some(Choice::Add);
                    }
                });
            if self.moving() && tiles.iter().any(|t| !t.crew.is_empty()) {
                ui.ctx().request_repaint_after(FRAME);
            }
            match choice {
                Some(Choice::Open(id, at)) => self.open_project(&id, at),
                Some(Choice::Add) if self.drafts() => self.mention_draft(),
                Some(Choice::Add) => self.start_adding(),
                None => {}
            }
        }
        if self.projects.adding {
            self.add_window(ui.ctx(), p);
        }
    }
    fn start_adding(&mut self) {
        self.error.clear();
        self.projects.adding = true;
        self.projects.unused = false;
    }
    fn stop_adding(&mut self) {
        self.projects.adding = false;
        self.admin.project_name.clear();
        self.admin.repo.clear();
        self.admin.preset.clear();
        self.error.clear();
    }
    /// Opens the project that uses `folder`, or fills in the form for a new
    /// one there.
    pub(super) fn open_folder(&mut self, folder: &str) {
        if let Some(id) = self.projects.at_folder(folder).map(str::to_owned) {
            self.stop_adding();
            self.open_project(&id, Entry::Home);
            return;
        }
        let name = Path::new(folder).file_name().unwrap_or_default();
        self.admin.project_name = name.to_string_lossy().into();
        self.admin.repo = folder.trim().into();
        self.projects.unused = true;
    }
    /// Creates a project, opens a folder as one, or brings one back.
    fn add_window(&mut self, ctx: &egui::Context, p: Paint) {
        // The first Escape closes a list that is open in the form.
        let list = egui::Popup::is_any_open(ctx);
        let mut close = !list && ctx.input(|i| i.key_pressed(Key::Escape));
        let mut restore = None;
        design::dialog(ctx, p, "Add a project", DIALOG, |ui| {
            let room = (ctx.content_rect().height() - 170.).max(96.);
            let fields = ScrollArea::vertical().max_height(room);
            fields.auto_shrink([false, true]).show(ui, |ui| {
                if ui
                    .button("Open folder…")
                    .on_hover_text("Opens the project that uses the folder, or starts one there")
                    .clicked()
                    && let Some(folder) = resources::choose_folder()
                {
                    self.open_folder(&folder);
                }
                if self.projects.unused {
                    ui.label("No project uses this folder yet. Create one for it here.");
                }
                ui.add_space(4.);
                self.new_project(ui, p);
                if !self.error.is_empty() {
                    ui.colored_label(p.stages[2], &self.error);
                }
                let archived = items(&self.admin.value, "projects").iter();
                let archived: Vec<_> = archived.filter(|q| q["archived"] == true).collect();
                if !archived.is_empty() {
                    subhead(ui, "Archived projects");
                }
                for row in archived {
                    ui.horizontal(|ui| {
                        let name = field(row, "name");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let key = Button::new("Restore");
                            let res = ui.add(key).on_hover_text(format!("Restore {name}"));
                            if res.clicked() {
                                restore = Some(field(row, "id").to_owned());
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.add(egui::Label::new(name).truncate());
                            });
                        });
                    });
                }
            });
            ui.add_space(6.);
            close |= ui.button("Cancel").clicked();
        });
        if let Some(id) = restore {
            self.stop_adding();
            self.control("project_archive", "", json!({"id":id}));
        } else if close {
            self.stop_adding();
        }
    }
}
