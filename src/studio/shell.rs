use super::{projects::Entry, *};
use egui::vec2;
impl Studio {
    /// Opens a card where the owner can act on it: on the page of all that
    /// waits, or on the board. A message between teammates is read there too.
    pub(super) fn open_task(&mut self, key: &str, tab: usize) {
        if self.asks(key) {
            self.open_review(key);
        } else if self.board.all.contains_key(key) || !self.look_up(key, tab) {
            self.show_task(key, tab);
        }
    }
    /// Opens a card on the board.
    pub(super) fn show_task(&mut self, key: &str, tab: usize) {
        self.select(key);
        if self.selected == key {
            self.tab = tab;
            self.page = Page::Board;
            self.replay = None;
        }
    }
    pub(super) fn new_task(&mut self) {
        if self.available() {
            self.modal_project = self.board.project.clone();
            self.creating = true;
        }
    }
    /// Pages in the order they are listed. All of them belong to a project.
    pub(super) fn destinations(&self) -> Vec<(Page, &'static str)> {
        if self.closed() {
            return Vec::new();
        }
        let native = self.native;
        let mut entries = vec![
            (Page::Board, "Board"),
            (Page::Chat, if self.hosted { "Chat" } else { "Journal" }),
            (Page::Live, "Live"),
        ];
        if native {
            entries.insert(0, (Page::Overview, "Home"));
            entries.push((Page::Files, "Files"));
        }
        entries.push((Page::Crew, if native { "Team" } else { "Crew" }));
        if native {
            entries.push((Page::Rooms, "History"));
        }
        entries.push((Page::Rooms, if native { "Settings" } else { "Rooms" }));
        entries
    }
    /// History and Settings are both sections of the project page, and what
    /// waits for the owner is work from the board.
    pub(super) fn showing(&self, page: Page, name: &str) -> bool {
        (self.page == page || page == Page::Board && self.page == Page::Review)
            && (!self.native
                || page != Page::Rooms
                || (name == "History") == rooms::Tab::PAST.iter().any(|t| *t as u8 == self.admin.tab))
    }
    pub(super) fn go(&mut self, page: Page, name: &str) {
        self.page = page;
        self.replay = None;
        self.turn = None;
        if page == Page::Rooms && self.hosted {
            let first = if name == "History" {
                rooms::Tab::Timeline
            } else if self.native {
                rooms::Tab::General
            } else {
                rooms::Tab::Manager
            };
            self.admin.tab = first as u8;
            self.send(json!({"action":"management"}));
        }
        // Turns taken by each agent.
        if page == Page::Crew && self.hosted {
            self.send(json!({"action":"management"}));
        }
        if page == Page::Board && !self.selected.is_empty() {
            self.select("");
        }
    }
    /// How many cards wait for the owner.
    pub(super) fn waiting_count(&self) -> usize {
        projects::waiting(&self.runtime).len()
    }
    /// The same in words, on the way to their page. It is there when nothing
    /// waits too, because messages between teammates are read on that page.
    pub(super) fn waiting_words(&self) -> String {
        match self.waiting_count() {
            0 => "Nothing waits for you".into(),
            1 => "1 waits for you".into(),
            n => format!("{n} wait for you"),
        }
    }
    /// Where the logo leads, in words.
    pub(super) fn logo_name(&self) -> &'static str {
        if self.native {
            "All projects"
        } else {
            "Overview"
        }
    }
    pub(super) fn press_logo(&mut self) {
        self.page = if self.native {
            Page::Projects
        } else {
            Page::Overview
        };
    }
    /// The sidebar or header around every page.
    pub(super) fn navigation(&mut self, ctx: &egui::Context, p: Paint, status: &str, paused: bool) {
        let screen = ctx.content_rect();
        let size = if screen.width() < COMPACT_WIDTH || screen.height() < COMPACT_HEIGHT {
            Room::Compact
        } else if screen.width() < WIDE_WIDTH {
            Room::Medium
        } else {
            Room::Wide
        };
        match self.appearance.style {
            Style::Comic => self.comic_shell(ctx, p, status, paused, size),
            Style::Console => self.console_shell(ctx, p, status, paused, size),
        }
    }
    pub(super) fn project_name(&self) -> String {
        let name = field(&self.settings, "project_name");
        if name.is_empty() { "ZeroCollab" } else { name }.to_owned()
    }
    /// Switches project, and holds the commands for the whole app.
    /// `button` makes the control that opens it from its words.
    pub(super) fn project_menu(
        &mut self,
        ui: &mut egui::Ui,
        limit: usize,
        button: impl FnOnce(String) -> Button<'static>,
    ) {
        let project = self.project_name();
        if !self.native {
            ui.add(button(project).sense(egui::Sense::hover()));
            return;
        }
        let short = if project.chars().count() > limit {
            project.chars().take(limit).collect::<String>() + "…"
        } else {
            project
        };
        let mut switch = None;
        let words = button(format!("{short}  ⏷"));
        egui::containers::menu::MenuButton::from_button(words).ui(ui, |ui| {
            let all = items(&self.admin.value, "projects").iter();
            let listed: Vec<_> = all.filter(|q| q["archived"] != true).collect();
            for item in &listed {
                let active = item["id"] == self.board.project;
                if ui.selectable_label(active, field(item, "name")).clicked() {
                    if !active {
                        switch = Some(field(item, "id").to_owned());
                    }
                    ui.close();
                }
            }
            if !listed.is_empty() {
                ui.separator();
            }
            if !self.closed() {
                if ui.button("Manage projects").clicked() {
                    self.admin.tab = 5;
                    self.page = Page::Rooms;
                    ui.close();
                }
                let close = ui.button("Close project");
                if close
                    .on_hover_text("Its team goes on in the background")
                    .clicked()
                {
                    self.close_project();
                    ui.close();
                }
                ui.separator();
            }
            let busy = self.keep_running();
            if busy && ui.button("Keep running in background").clicked() {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                ui.close();
            }
            let label = if busy {
                "Quit and interrupt work"
            } else {
                "Quit ZeroCollab"
            };
            if ui.button(label).clicked() {
                self.quitting = true;
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                ui.close();
            }
        });
        if let Some(id) = switch {
            if self.page == Page::Projects {
                self.open_project(&id, Entry::Home);
            } else if self.dirty() {
                self.admin.tab = 5;
                self.page = Page::Rooms;
            } else {
                self.control("project_switch", "", json!({"id":id}));
            }
        }
    }
    fn linked(&self) -> bool {
        self.runtime["link"]["connected"] == true
    }
    /// The caption of the control that pauses, resumes or starts the team,
    /// whether the team is running, and whether the control can be used.
    pub(super) fn run_state(&self, paused: bool) -> (&'static str, bool, bool) {
        let running = if self.native {
            projects::running(&self.runtime)
        } else {
            !paused
        };
        let caption = if running {
            "Pause"
        } else if items(&self.runtime, "jobs")
            .iter()
            .any(|j| j["state"] == "interrupted")
        {
            "Resume"
        } else {
            "Run team"
        };
        let can = self.connected && !self.preview && (running || self.available());
        (caption, running, can)
    }
    pub(super) fn toggle_run(&mut self) {
        let paused = if self.hosted {
            self.runtime["paused"] == true
        } else {
            self.board.paused
        };
        let (_, running, can) = self.run_state(paused);
        if !can {
            return;
        }
        if running {
            self.send(json!({"action":"pause","rev":self.board.revision}));
        } else if let Some(missing) = self.team_missing() {
            self.error = missing.words().into();
        } else if self.native {
            self.control("run", "", json!({}));
        } else {
            self.change(json!({"action":"resume"}));
        }
    }
    /// The button that pauses, resumes or starts the team.
    pub(super) fn run_button(&mut self, ui: &mut egui::Ui, p: Paint, paused: bool) {
        let (caption, running, can) = self.run_state(paused);
        let button = if running {
            Button::new(caption)
        } else {
            Button::new(T::new(caption).color(p.on_accent())).fill(p.accent())
        };
        if ui.add_enabled(can, button).clicked() {
            self.toggle_run();
        }
    }
    /// What the team is doing, in a word or two.
    pub(super) fn team_state(&self, status: &str, paused: bool) -> String {
        let (working, queued) = self.workload();
        if self.pending {
            "Saving".into()
        } else if !self.connected || self.loading {
            status.into()
        } else if working > 0 {
            format!("{working} active")
        } else if queued > 0 {
            format!("{queued} queued")
        } else if paused {
            "Paused".into()
        } else if self.linked() {
            "Ready".into()
        } else {
            "Idle".into()
        }
    }
    pub(super) fn open_queue(&mut self) {
        self.page = Page::Rooms;
        self.admin.tab = 4;
    }
    /// Agent faces that open their Team page.
    pub(super) fn roster_faces(&mut self, ui: &mut egui::Ui, p: Paint, limit: usize) {
        let roster: Vec<String> = self.runtime["agents"]
            .as_object()
            .map(|m| m.keys().take(limit).cloned().collect())
            .unwrap_or_default();
        for key in roster.iter().rev() {
            let (r, res) = ui.allocate_exact_size(vec2(28., 32.), egui::Sense::click());
            let agent = &self.runtime["agents"][key];
            let look = self.crew.look(key);
            if agent["state"] == "working" {
                ui.painter()
                    .circle_stroke(r.center(), 15., (2., look.hue(p.light)));
            }
            look.draw(ui.painter(), p.face, r.center(), 28.);
            let m = &agent["controls"]["selected"];
            if res
                .on_hover_text(format!(
                    "@{key}  ·  {}  {}\n{}   {}",
                    field(m, "model"),
                    field(m, "effort"),
                    field(agent, "state"),
                    field(agent, "detail")
                ))
                .clicked()
            {
                self.open_team(key);
            }
        }
    }
    /// Buttons for the other look, light or dark, and motion. `words` spells
    /// The keys for the look, light or dark, and motion. `key` draws one from
    /// its place, name, symbol and whether it is on, and answers whether it
    /// was pressed.
    pub(super) fn look_keys(&mut self, mut key: impl FnMut(usize, &str, &str, bool) -> bool) {
        let look = self.appearance;
        let other = look.style.other();
        if key(0, &format!("{} look", other.name()), "Look", false) {
            self.set_appearance(Appearance {
                style: other,
                ..look
            });
        }
        let mode = if look.light { "Dark" } else { "Light" };
        if key(1, mode, mode, false) {
            self.set_appearance(Appearance {
                light: !look.light,
                ..look
            });
        }
        let motion = if self.reduced {
            "Enable motion"
        } else {
            "Reduce motion"
        };
        if key(2, motion, "Motion", !self.reduced) {
            self.set_motion(self.reduced);
        }
    }
}

/// Window sizes at which the frame gives up its labels, then its wide form.
const COMPACT_WIDTH: f32 = 760.;
const COMPACT_HEIGHT: f32 = 550.;
const WIDE_WIDTH: f32 = 1180.;
/// How much space there is for the frame around a page.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Room {
    Compact,
    Medium,
    Wide,
}

/// The slanted Z, `size` points wide, centred on `at` and turned by `tilt`.
pub(super) fn brand_mark(
    g: &egui::Painter,
    at: egui::Pos2,
    size: f32,
    colours: [C; 3],
    edge: egui::Stroke,
    tilt: f32,
) {
    /// The middle of the strokes' own 32 by 31 box.
    const MIDDLE: Vec2 = vec2(16., 15.5);
    let strokes: [&[(f32, f32)]; 3] = [
        &[(1., 2.), (31., 2.), (24., 9.), (0., 9.)],
        &[(21., 5.), (31., 2.), (9., 27.), (0., 29.)],
        &[(7., 22.), (32., 22.), (30., 29.), (0., 29.)],
    ];
    let turn = egui::emath::Rot2::from_angle(tilt);
    for (points, c) in strokes.into_iter().zip(colours) {
        g.add(egui::Shape::convex_polygon(
            points
                .iter()
                .map(|&(x, y)| at + turn * ((vec2(x, y) - MIDDLE) * (size / 32.)))
                .collect(),
            c,
            edge,
        ));
    }
}
