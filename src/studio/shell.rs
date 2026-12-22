use super::{design::*, *};
use egui::{pos2, vec2};
impl Studio {
    pub(super) fn open_task(&mut self, key: &str, tab: usize) {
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
    /// Pages in the order they are listed.
    fn destinations(&self) -> Vec<(Page, &'static str)> {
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
    /// History and Settings are both sections of the project page.
    fn showing(&self, page: Page, name: &str) -> bool {
        self.page == page
            && (!self.native
                || page != Page::Rooms
                || (name == "History") == matches!(self.admin.tab, 6..=10))
    }
    fn go(&mut self, page: Page, name: &str) {
        self.page = page;
        self.replay = None;
        self.turn = None;
        if page == Page::Rooms && self.hosted {
            self.admin.tab = if name == "History" { 10 } else { 0 };
            self.send(json!({"action":"management"}));
        }
        if page == Page::Board && !self.selected.is_empty() {
            self.select("");
        }
    }
    pub(super) fn first_review(&self) -> Option<String> {
        items(&self.runtime, "approvals")
            .iter()
            .find_map(V::as_str)
            .map(str::to_owned)
    }
    pub(super) fn review_count(&self) -> usize {
        items(&self.runtime, "approvals").len()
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
    pub(super) fn project_menu(&mut self, ui: &mut egui::Ui, size: f32, limit: usize) {
        let project = self.project_name();
        if !self.native {
            ui.label(title(project, size));
            return;
        }
        let short = if project.chars().count() > limit {
            project.chars().take(limit).collect::<String>() + "…"
        } else {
            project
        };
        let mut switch = None;
        ui.menu_button(title(format!("{short}  ˅"), size), |ui| {
            for item in items(&self.admin.value, "projects") {
                if item["archived"] == true {
                    continue;
                }
                let active = item["id"] == self.board.project;
                if ui.selectable_label(active, field(item, "name")).clicked() {
                    if !active {
                        switch = Some(item["id"].clone());
                    }
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Manage projects").clicked() {
                self.admin.tab = 5;
                self.page = Page::Rooms;
                ui.close();
            }
            if ui.button("Overview").clicked() {
                self.page = Page::Overview;
                ui.close();
            }
            ui.separator();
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
            if self.dirty() {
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
        let running = !paused && (!self.native || self.linked());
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
        let working = items(&self.runtime, "runs").len();
        let queued = items(&self.runtime, "jobs")
            .iter()
            .filter(|j| j["state"] == "queued")
            .count();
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
                self.crew.selected = key.clone();
                self.page = Page::Crew;
            }
        }
    }
    /// Buttons for the other look, light or dark, and motion. `words` spells
    /// out the first one, `stack` places them upwards from `at`.
    fn look_buttons(
        &mut self,
        ui: &egui::Ui,
        at: egui::Pos2,
        words: bool,
        stack: bool,
        p: Paint,
    ) {
        let first = if words { 118. } else { 34. };
        let spot = |i: f32| {
            let w = if i == 0. { first } else { 34. };
            if stack {
                rect(at.x, at.y - 40. * i, w, 32.)
            } else {
                let past = if i == 0. { 0. } else { first + 7. + (i - 1.) * 41. };
                rect(at.x + past, at.y, w, 32.)
            }
        };
        let other = self.appearance.style.other();
        let name = format!("{} look", other.name());
        if action(ui, spot(0.), &name, if words { "" } else { "Look" }, p, false) {
            self.set_appearance(Appearance {
                style: other,
                ..self.appearance
            });
        }
        let mode = if self.appearance.light {
            "Dark"
        } else {
            "Light"
        };
        if action(ui, spot(1.), mode, mode, p, false) {
            self.set_appearance(Appearance {
                light: !self.appearance.light,
                ..self.appearance
            });
        }
        let motion = if self.reduced {
            "Enable motion"
        } else {
            "Reduce motion"
        };
        if action(ui, spot(2.), motion, "Motion", p, !self.reduced) {
            self.reduced = !self.reduced;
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

/// The slanted Z, `size` points wide, with its top left at `at`.
pub(super) fn brand_mark(g: &egui::Painter, at: egui::Pos2, size: f32, colours: [C; 3]) {
    let strokes: [&[(f32, f32)]; 3] = [
        &[(1., 2.), (31., 2.), (24., 9.), (0., 9.)],
        &[(21., 5.), (31., 2.), (9., 27.), (0., 29.)],
        &[(7., 22.), (32., 22.), (30., 29.), (0., 29.)],
    ];
    for (points, c) in strokes.into_iter().zip(colours) {
        g.add(egui::Shape::convex_polygon(
            points
                .iter()
                .map(|&(x, y)| at + vec2(x, y) * (size / 32.))
                .collect(),
            c,
            egui::Stroke::NONE,
        ));
    }
}

impl Studio {
    /// Comic frame: a dark sidebar with inked buttons, and a top bar.
    fn comic_shell(
        &mut self,
        ctx: &egui::Context,
        p: Paint,
        status: &str,
        paused: bool,
        size: Room,
    ) {
        let c = comic::Palette::new(self.appearance);
        let wide = size == Room::Wide;
        let width = match size {
            Room::Compact => 48.,
            Room::Medium => 78.,
            Room::Wide => 214.,
        };
        egui::SidePanel::left("workspace_nav")
            .exact_width(width)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(c.side))
            .show(ctx, |ui| {
                let r = ui.max_rect();
                let g = ui.painter().clone();
                line(&g, r.right_top(), r.right_bottom(), c.edge, 3.);
                let badge = if size == Room::Compact { 34. } else { 44. };
                let spot = rect(
                    if wide {
                        r.left() + 14.
                    } else {
                        r.center().x - badge / 2.
                    },
                    r.top() + 12.,
                    badge,
                    badge,
                );
                let brand = hit(
                    ui,
                    if wide {
                        rect(r.left() + 6., r.top() + 6., r.width() - 16., 58.)
                    } else {
                        spot.expand(3.)
                    },
                    "Overview",
                    "brand",
                );
                // The badge is a starburst with the mark lettered on it.
                comic::burst(&g, spot.expand(3.), c.yellow, &c);
                comic::sound_effect(
                    &g,
                    spot.center() + vec2(-1., 0.),
                    "ZC",
                    badge * 0.44,
                    c.red,
                    &c,
                );
                if brand
                    .on_hover_text(if self.native { "Home" } else { "Overview" })
                    .clicked()
                {
                    self.page = Page::Overview;
                }
                let mut y = spot.bottom() + 14.;
                if wide {
                    label(
                        &g,
                        spot.right() + 13.,
                        spot.center().y,
                        "ZeroCollab",
                        comic::lettering(21.),
                        c.chrome_ink,
                    );
                    let total = self.board.all.len();
                    let done = self.board.lanes[4].len();
                    if total > 0 {
                        let x = r.left() + 16.;
                        label(
                            &g,
                            x,
                            y + 7.,
                            format!("{done} of {total} done"),
                            comic::hand(14.),
                            c.chrome_quiet,
                        );
                        done_bar(&g, rect(x, y + 20., width - 34., 13.), done, total, &c);
                        y += 46.;
                    }
                }
                let entries = self.destinations();
                let foot = if size == Room::Compact { 128. } else { 134. };
                let foot = if wide { 60. } else { foot };
                let h = ((r.bottom() - foot - y) / entries.len() as f32).clamp(
                    27.,
                    match size {
                        Room::Compact => 40.,
                        Room::Medium => 58.,
                        Room::Wide => 43.,
                    },
                );
                for (page, name) in entries {
                    let row = rect(r.left() + 9., y, width - 21., h - 6.);
                    y += h;
                    let res = hit(ui, row, name, ("nav", name)).on_hover_text(name);
                    let on = self.showing(page, name);
                    if on {
                        comic::key_face(&g, row, c.yellow, looks::Press::Main, &c);
                    } else if res.hovered() {
                        g.rect_filled(row, 7., c.raised);
                    }
                    let ink = if on {
                        c.ink
                    } else if res.hovered() {
                        c.chrome_ink
                    } else {
                        c.chrome_quiet
                    };
                    let sym = if name == "Settings" {
                        "Project settings"
                    } else {
                        name
                    };
                    let stacked = size == Room::Medium && h > 44.;
                    let at = if wide {
                        row.left_center() + vec2(20., 0.)
                    } else {
                        row.center() - vec2(0., if stacked { 8. } else { 0. })
                    };
                    icon(&g, at, sym, ink, 18.);
                    if wide {
                        label(&g, at.x + 21., at.y, name, comic::lettering(17.), ink);
                    } else if stacked {
                        center(
                            &g,
                            at.x,
                            row.bottom() - 10.,
                            name,
                            comic::lettering(12.5),
                            ink,
                        );
                    }
                    if name == "Live" && !items(&self.runtime, "runs").is_empty() {
                        let dot = if wide {
                            row.right_center() - vec2(14., 0.)
                        } else {
                            at + vec2(12., -9.)
                        };
                        g.circle(dot, 4.5, c.red, (1.5, c.ink));
                    }
                    if res.clicked() {
                        self.go(page, name);
                    }
                }
                if wide
                    && r.bottom() - 60. - y > 128.
                    && let Some(id) = self.first_review()
                {
                    let card = rect(r.left() + 12., r.bottom() - 66. - 118., width - 30., 114.);
                    let task = self
                        .board
                        .all
                        .get(&id)
                        .map(|t| field(&t.data, "title").to_owned())
                        .unwrap_or_default();
                    comic::panel(&g, card, c.caption, &c, |g| {
                        comic::halftone(g, card, alpha(c.ink, 26));
                    });
                    label(
                        &g,
                        card.left() + 12.,
                        card.top() + 18.,
                        "Needs you",
                        comic::lettering(16.),
                        c.red,
                    );
                    text_rect(
                        &g,
                        rect(
                            card.left() + 12.,
                            card.top() + 30.,
                            card.width() - 22.,
                            40.,
                        ),
                        &task,
                        comic::hand(14.),
                        c.ink,
                        2,
                    );
                    let name = format!("Review  {}", self.review_count());
                    let button = rect(card.left() + 11., card.bottom() - 41., 104., 29.);
                    if action(ui, button, &name, "", p, true) {
                        self.open_task(&id, 4);
                    }
                }
                let foot = if wide {
                    pos2(r.left() + 12., r.bottom() - 46.)
                } else {
                    pos2(r.center().x - 18., r.bottom() - 44.)
                };
                self.look_buttons(ui, foot, wide, !wide, p);
            });
        let compact = size == Room::Compact;
        egui::TopBottomPanel::top("project-head")
            .show_separator_line(false)
            .frame(Frame::new().fill(c.ground).inner_margin(Margin {
                left: if compact { 9 } else { 18 },
                right: if compact { 9 } else { 20 },
                top: 10,
                bottom: if compact { 9 } else { 4 },
            }))
            .show(ctx, |ui| {
                ui.spacing_mut().interact_size.y = 32.;
                ui.horizontal(|ui| {
                    self.project_menu(
                        ui,
                        if compact { 15. } else { 18. },
                        if compact { 14 } else { 30 },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        self.run_button(ui, p, paused);
                        if self.native {
                            let state = self.team_state(status, paused);
                            let queue = if compact {
                                state
                            } else {
                                format!("Queue  ·  {state}")
                            };
                            if ui
                                .button(queue)
                                .on_hover_text("Work queue")
                                .clicked()
                            {
                                self.open_queue();
                            }
                            if size == Room::Medium
                                && let Some(id) = self.first_review()
                                && ui
                                    .button(format!("Review  {}", self.review_count()))
                                    .clicked()
                            {
                                self.open_task(&id, 4);
                            }
                            if !compact && ui.available_width() > 300. {
                                self.roster_faces(ui, p, 5);
                            }
                        }
                        if !compact
                            && ui.available_width() > 120.
                            && ui.button("Search   Ctrl K").clicked()
                        {
                            self.finder.start();
                        }
                    });
                });
            });
    }

    /// Console frame: a brand plate, the project display and a row of keys.
    fn console_shell(
        &mut self,
        ctx: &egui::Context,
        p: Paint,
        status: &str,
        paused: bool,
        size: Room,
    ) {
        let compact = size == Room::Compact;
        let m = console::Metal::new(p.light);
        egui::TopBottomPanel::top("project-head")
            .show_separator_line(false)
            .frame(Frame::new().fill(m.bottom))
            .show(ctx, |ui| {
                let full = ui.available_rect_before_wrap();
                let height = if compact { 88. } else { 116. };
                let r = rect(full.left(), full.top(), full.width(), height);
                ui.allocate_rect(r, egui::Sense::hover());
                let g = ui.painter().clone();
                g.add(console::blend(r, m.top, m.bottom));
                g.hline(r.x_range(), r.bottom() - 1.5, (1., m.seam));
                g.hline(r.x_range(), r.bottom() - 0.5, (1., m.shine));
                let pad = if compact { 8. } else { 16. };
                let row = if compact { 42. } else { 60. };
                let deck = rect(r.left() + pad, r.top() + 6., r.width() - pad * 2., row);
                // Brand plate.
                let plate = rect(
                    deck.left(),
                    deck.top() + 4.,
                    if size == Room::Wide { 172. } else { 42. },
                    deck.height() - 8.,
                );
                let brand = hit(ui, plate, "Overview", "brand");
                let mark = if compact { 24. } else { 30. };
                brand_mark(
                    &g,
                    pos2(plate.left() + 4., plate.center().y - mark / 2.),
                    mark,
                    [console::ORANGE, rgb(0xc94700), p.ink],
                );
                if size == Room::Wide {
                    label(
                        &g,
                        plate.left() + 46.,
                        plate.center().y,
                        "ZeroCollab",
                        bold(24.),
                        p.ink,
                    );
                }
                if brand
                    .on_hover_text(if self.native { "Home" } else { "Overview" })
                    .clicked()
                {
                    self.page = Page::Overview;
                }
                // Board counts on a display.
                let mut left = plate.right() + 12.;
                if size == Room::Wide {
                    let glass = rect(left, deck.top() + 3., 372., deck.height() - 6.);
                    console::display(&g, glass);
                    let cell = glass.width() / 5.;
                    for (i, name) in crate::board::TITLES.iter().enumerate() {
                        let x = glass.left() + cell * i as f32 + 11.;
                        console::matrix(
                            &g,
                            pos2(x, glass.top() + 8.),
                            cell - 12.,
                            1.45,
                            name,
                            console::DISPLAY_DIM,
                        );
                        console::digits(
                            &g,
                            pos2(x, glass.top() + 23.),
                            24.,
                            &format!("{:2}", self.board.lanes[i].len().min(999)),
                            if i == 3 && !self.board.lanes[3].is_empty() {
                                console::ORANGE
                            } else {
                                console::AMBER
                            },
                        );
                    }
                    left = glass.right() + 12.;
                }
                let controls = rect(left, deck.top(), deck.right() - left, deck.height());
                ui.scope_builder(egui::UiBuilder::new().max_rect(controls), |ui| {
                    ui.horizontal_centered(|ui| {
                        self.project_menu(
                            ui,
                            if compact { 15. } else { 17. },
                            if compact { 12 } else { 24 },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            self.run_button(ui, p, paused);
                            if self.native {
                                let state = self.team_state(status, paused);
                                let queue = if compact {
                                    state
                                } else {
                                    format!("Queue  ·  {state}")
                                };
                                if ui.button(queue).on_hover_text("Work queue").clicked() {
                                    self.open_queue();
                                }
                                if !compact && let Some(id) = self.first_review() {
                                    if ui
                                        .add(
                                            Button::new(
                                                T::new(format!("Review  {}", self.review_count()))
                                                    .color(p.on_accent()),
                                            )
                                            .fill(p.accent()),
                                        )
                                        .clicked()
                                    {
                                        self.open_task(&id, 4);
                                    }
                                }
                                if !compact && ui.available_width() > 280. {
                                    self.roster_faces(ui, p, 5);
                                }
                            }
                            if !compact
                                && ui.available_width() > 120.
                                && ui.button("Search   Ctrl K").clicked()
                            {
                                self.finder.start();
                            }
                        });
                    });
                });
                // Page keys.
                let keys = rect(
                    deck.left(),
                    deck.bottom() + if compact { 2. } else { 4. },
                    deck.width(),
                    if compact { 32. } else { 36. },
                );
                let wide = size == Room::Wide;
                let tools = if wide { 200. } else { 116. };
                let entries = self.destinations();
                let w = ((keys.width() - tools - 14.) / entries.len() as f32).min(132.);
                for (i, (page, name)) in entries.into_iter().enumerate() {
                    let b = rect(
                        keys.left() + w * i as f32,
                        keys.top(),
                        w - 5.,
                        keys.height(),
                    );
                    let res = hit(ui, b, name, ("nav", name)).on_hover_text(name);
                    let on = self.showing(page, name);
                    let press = if on {
                        looks::Press::Chosen
                    } else if res.is_pointer_button_down_on() {
                        looks::Press::Down
                    } else if res.hovered() {
                        looks::Press::Hover
                    } else {
                        looks::Press::Up
                    };
                    key(&g, b, press, p);
                    if w > 58. {
                        center(&g, b.center().x, b.center().y - 2., name, bold(15.), p.ink);
                    } else {
                        let sym = if name == "Settings" {
                            "Project settings"
                        } else {
                            name
                        };
                        icon(&g, b.center() - vec2(0., 2.), sym, p.ink, 16.);
                    }
                    if name == "Live" && !items(&self.runtime, "runs").is_empty() {
                        console::lamp(
                            &g,
                            b.right_top() + vec2(-11., 11.),
                            3.4,
                            console::GREEN,
                            true,
                        );
                    }
                    if res.clicked() {
                        self.go(page, name);
                    }
                }
                let at = pos2(keys.right() - tools, keys.top() + 1.);
                self.look_buttons(ui, at, wide, false, p);
            });
    }
}
/// Finished tasks as inked blocks, one per task while they fit.
fn done_bar(g: &egui::Painter, r: egui::Rect, done: usize, total: usize, c: &comic::Palette) {
    const MOST_BLOCKS: usize = 24;
    let blocks = total.min(MOST_BLOCKS);
    let full = (done * blocks) / total;
    let w = r.width() / blocks as f32;
    for i in 0..blocks {
        let b = rect(r.left() + i as f32 * w, r.top(), w - 2., r.height());
        g.rect(
            b,
            2.,
            if i < full { c.green } else { c.raised },
            (1.5, c.ink),
            egui::StrokeKind::Inside,
        );
    }
}
