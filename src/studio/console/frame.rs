//! The console's front panel: the maker's plate with the project, the team's
//! state, the board's counts, and a row of page keys.
use super::{
    super::shell::{Room, brand_mark},
    *,
};
use design::{action, center, hit, icon, label, rect};
use egui::Align2;

/// Space between modules, and between the panel and the window's edge.
const GAP: f32 = 10.;
const DESK: f32 = 12.;
/// Room between a module's edge and its parts.
const PAD: Vec2 = vec2(20., 14.);
/// Height of the panel's modules, and of the module with the page keys.
const TOP: f32 = 114.;
const KEYS: f32 = 60.;
const COMPACT_TOP: f32 = 54.;
const COMPACT_KEYS: f32 = 46.;
/// Width of the keys for searching, the look and motion.
const TOOLS: f32 = 252.;
const TOOLS_SMALL: f32 = 157.;
/// From one of these keys to the next.
const TOOL: f32 = 41.;
/// Width of the key that switches the look, when it is lettered.
const LOOK_KEY: f32 = 118.;
/// Width of the Team module's Run key alone, and with the Queue key beside it.
const RUN_KEY: f32 = 100.;
const RUN_AND_QUEUE: f32 = 174.;
/// Room the two counts need on the display to stand clear of each other.
const COUNTS: f32 = 205.;
/// The maker's mark on its dark plate.
const MARK: [C; 3] = [
    C::from_rgb(0xb0, 0x9c, 0xff),
    C::from_rgb(0x94, 0x75, 0xfe),
    C::from_rgb(0x6d, 0xea, 0xca),
];
/// Half the period of a blinking lamp, in seconds.
const BLINK: f64 = 0.5;

impl Studio {
    pub(in crate::studio) fn console_shell(
        &mut self,
        ctx: &egui::Context,
        p: Paint,
        status: &str,
        paused: bool,
        size: Room,
    ) {
        egui::TopBottomPanel::top("project-head")
            .show_separator_line(false)
            .frame(Frame::new())
            .show(ctx, |ui| {
                let full = ui.available_rect_before_wrap();
                let compact = size == Room::Compact;
                let (desk, gap) = if compact { (8., 6.) } else { (DESK, GAP) };
                if self.closed() {
                    let r = rect(
                        full.left() + desk,
                        full.top() + desk,
                        full.width() - desk * 2.,
                        COMPACT_TOP,
                    );
                    ui.allocate_rect(Rect::from_min_max(full.min, r.max), egui::Sense::hover());
                    self.closed_panel(ui, r, p, size);
                    return;
                }
                let (top, keys) = if compact {
                    (COMPACT_TOP, COMPACT_KEYS)
                } else {
                    (TOP, KEYS)
                };
                let r = rect(
                    full.left() + desk,
                    full.top() + desk,
                    full.width() - desk * 2.,
                    top,
                );
                let row = rect(r.left(), r.bottom() + gap, r.width(), keys);
                ui.allocate_rect(Rect::from_min_max(full.min, row.max), egui::Sense::hover());
                match size {
                    Room::Compact => self.short_panel(ui, r, p, status, paused),
                    Room::Medium => {
                        let w = (r.width() - GAP) / 2.;
                        self.project_module(ui, r.with_max_x(r.left() + w), p);
                        self.team_module(ui, r.with_min_x(r.right() - w), p, status, paused);
                    }
                    Room::Wide => {
                        let w = (r.width() - GAP * 2.) / 3.;
                        let part = |i: f32| rect(r.left() + i * (w + GAP), r.top(), w, r.height());
                        self.project_module(ui, part(0.), p);
                        self.team_module(ui, part(1.), p, status, paused);
                        self.counts_module(ui, part(2.), p);
                    }
                }
                self.page_keys(ui, row, p, size);
            });
    }
    /// The panel while no project is open: the maker's plate, the menu and the
    /// keys for the look.
    fn closed_panel(&mut self, ui: &mut egui::Ui, r: Rect, p: Paint, size: Room) {
        let g = ui.painter().clone();
        module(&g, r, p);
        let inner = r.shrink2(vec2(10., 8.));
        self.maker(ui, Rect::from_min_size(inner.min, Vec2::splat(38.)));
        let rest = inner.with_min_x(inner.left() + 48.);
        ui.scope_builder(egui::UiBuilder::new().max_rect(rest), |ui| {
            ui.horizontal_centered(|ui| {
                self.project_menu(ui, 12, |s| Button::new(design::title(s, 14.)));
            });
        });
        let wide = size == Room::Wide;
        let keys = if wide { TOOLS } else { TOOLS_SMALL } - TOOL;
        self.tool_keys(ui, pos2(inner.right() - keys, inner.center().y - 16.), p, wide);
    }
    /// The keys for the look, light or dark, and motion, from `at` on.
    fn tool_keys(&mut self, ui: &egui::Ui, at: Pos2, p: Paint, wide: bool) {
        self.look_keys(|i, name, symbol, on| {
            let first = if wide { LOOK_KEY } else { 34. };
            let (past, w) = if i == 0 {
                (0., first)
            } else {
                (first + 7. + (i - 1) as f32 * TOOL, 34.)
            };
            let symbol = if wide && i == 0 { "" } else { symbol };
            let purpose = if on {
                design::Use::On
            } else {
                design::Use::Plain
            };
            let at = rect(at.x + past, at.y, w, 32.);
            design::button(ui, at, name, symbol, p, purpose)
        });
    }
    /// Everything of the wide panel that still fits in one low row.
    fn short_panel(&mut self, ui: &mut egui::Ui, r: Rect, p: Paint, status: &str, paused: bool) {
        module(ui.painter(), r, p);
        let inner = r.shrink2(vec2(10., 8.));
        self.maker(ui, Rect::from_min_size(inner.min, Vec2::splat(38.)));
        let rest = inner.with_min_x(inner.left() + 48.);
        ui.scope_builder(egui::UiBuilder::new().max_rect(rest), |ui| {
            ui.horizontal_centered(|ui| {
                self.project_menu(ui, 12, |s| Button::new(design::title(s, 14.)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    self.run_button(ui, p, paused);
                    if self.native {
                        let state = self.team_state(status, paused);
                        if ui.button(state).on_hover_text("Work queue").clicked() {
                            self.open_queue();
                        }
                    }
                });
            });
        });
    }
    /// The dark plate with the slanted Z, which leads to all projects.
    fn maker(&mut self, ui: &egui::Ui, r: Rect) {
        let g = ui.painter();
        let name = self.logo_name();
        let res = hit(ui, r, name, "brand").on_hover_text(name);
        let round = r.width() * 0.15;
        g.add(
            RectShape::filled(r.translate(vec2(0., 2.)), round, C::from_black_alpha(100))
                .with_blur_width(6.),
        );
        g.rect(
            r,
            round,
            rgb(0x111214),
            (2., rgb(0x45464c)),
            StrokeKind::Inside,
        );
        // Light falls on the plate from its upper left.
        let lit = g.with_clip_rect(r.shrink(2.).intersect(g.clip_rect()));
        design::glow(
            &lit,
            r.lerp_inside(vec2(0.35, 0.28)),
            r.width() * 0.62,
            rgb(0x3a3b42),
            255,
        );
        let mark = r.width() * 0.6;
        let strength = if res.hovered() { 90 } else { 46 };
        design::glow(g, r.center(), r.width() * 0.5, MARK[0], strength);
        brand_mark(g, r.center(), mark, MARK, egui::Stroke::NONE, 0.);
        if res.clicked() {
            self.press_logo();
        }
    }
    fn project_module(&mut self, ui: &mut egui::Ui, r: Rect, p: Paint) {
        let g = ui.painter().clone();
        module(&g, r, p);
        screws(&g, r, p);
        let inner = r.shrink2(PAD);
        let plate = Rect::from_center_size(inner.left_center() + vec2(33., 0.), Vec2::splat(66.));
        self.maker(ui, plate);
        let left = plate.right() + 14.;
        let word = design::label(
            &g,
            left,
            inner.top() + 14.,
            "ZeroCollab",
            design::nameplate(24.),
            p.ink,
        );
        let menu = Rect::from_min_max(
            pos2(word + 14., inner.top() - 2.),
            pos2(inner.right(), inner.top() + 32.),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(menu), |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let limit = ((menu.width() - 40.) / 9.).max(4.) as usize;
                self.project_menu(ui, limit, |s| Button::new(design::title(s, 13.5)));
            });
        });
        let glass = Rect::from_min_max(pos2(left, inner.top() + 40.), inner.right_bottom());
        display(&g, glass, p);
        let goal = &self.runtime["goal"];
        let goal = if matches!(field(goal, "status"), "active" | "paused" | "blocked") {
            story::plain(field(goal, "text"))
        } else {
            String::new()
        };
        let done = format!("{} of {}", self.board.lane(4).len(), self.board.all.len());
        let rows = [
            ("Goal", if goal.is_empty() { "None set" } else { &goal }),
            ("Tasks done", done.as_str()),
        ];
        for (i, (name, value)) in rows.into_iter().enumerate() {
            let y = glass.top() + 14. + i as f32 * 17.;
            let name = format!("{name}: ");
            let x = lit(
                &g,
                pos2(glass.left() + 12., y),
                Align2::LEFT_CENTER,
                &name,
                12.,
                DISPLAY_INK,
            )
            .right();
            let line = rect(x, y - 9., glass.right() - 10. - x, 18.);
            lit_text(&g, line, value, 12., AMBER, 1);
        }
        ui.interact(glass, ui.id().with("goal"), egui::Sense::hover())
            .on_hover_text(if goal.is_empty() {
                "The team has no goal yet"
            } else {
                &goal
            });
    }
    /// How many agents work and how much waits, with the keys to run the team.
    fn team_module(&mut self, ui: &mut egui::Ui, r: Rect, p: Paint, status: &str, paused: bool) {
        let g = ui.painter().clone();
        module(&g, r, p);
        screws(&g, r, p);
        let inner = r.shrink2(PAD);
        let faces = if self.native { FACES } else { 0. };
        let state = self.team_state(status, paused);
        let (working, queued) = self.workload();
        let head = inner.with_max_x(inner.right() - faces - 8.);
        // The display below already says how many work or wait.
        let counted = self.connected && !self.pending && !self.loading && working + queued > 0;
        let words = if counted { "" } else { state.as_str() };
        heading(&g, head, ["", "Team", words], None, p);
        if faces > 0. {
            let row = rect(inner.right() - faces, inner.top() - 6., faces, 32.);
            ui.scope_builder(egui::UiBuilder::new().max_rect(row), |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.;
                    self.roster_faces(ui, p, 5);
                });
            });
        }
        // Where the counts would run together, their display is the Queue key.
        let lean = self.native && inner.width() - RUN_AND_QUEUE - 12. < COUNTS;
        let keys = if self.native && !lean {
            RUN_AND_QUEUE
        } else {
            RUN_KEY
        };
        let glass = Rect::from_min_max(
            pos2(inner.left(), inner.top() + 32.),
            pos2(inner.right() - keys - 12., inner.bottom()),
        );
        display(&g, glass, p);
        if lean
            && hit(ui, glass, "Queue", "counts")
                .on_hover_text("Work queue")
                .clicked()
        {
            self.open_queue();
        }
        let half = glass.width() / 2.;
        for (i, (n, name, c)) in [(working, "Working", GREEN), (queued, "Queued", AMBER)]
            .into_iter()
            .enumerate()
        {
            let x = glass.left() + 12. + i as f32 * half;
            let y = glass.center().y;
            let text = format!("{:2}", n.min(99));
            let ink = if n > 0 { DISPLAY_INK } else { DISPLAY_DIM };
            let w = digits(&g, pos2(x, y - 17.), 34., &text, ink);
            lamp(&g, pos2(x + w + 11., y - 9.), 4., c, n > 0);
            lit(
                &g,
                pos2(x + w + 5., y + 8.),
                Align2::LEFT_CENTER,
                name,
                10.5,
                DISPLAY_INK,
            );
        }
        let row = Rect::from_min_max(
            pos2(inner.right() - keys, glass.top() + 1.),
            inner.right_bottom() - vec2(0., 5.),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(row), |ui| {
            ui.spacing_mut().interact_size.y = row.height();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.run_button(ui, p, paused);
                if self.native && !lean && ui.button("Queue").on_hover_text("Work queue").clicked()
                {
                    self.open_queue();
                }
            });
        });
    }
    /// Tasks in each column, and what waits for the owner.
    fn counts_module(&mut self, ui: &mut egui::Ui, r: Rect, p: Paint) {
        let g = ui.painter().clone();
        module(&g, r, p);
        screws(&g, r, p);
        let inner = r.shrink2(PAD);
        heading(&g, inner, ["", "Board", "tasks by column"], None, p);
        let glass = rect(inner.left(), inner.top() + 26., inner.width(), 28.);
        display(&g, glass, p);
        let cell = (glass.width() - 20.) / 5.;
        for (i, name) in crate::board::TITLES.iter().enumerate() {
            let at = pos2(glass.left() + 11. + cell * i as f32, glass.center().y);
            let name = format!("{name}: ");
            let end = lit(&g, at, Align2::LEFT_CENTER, &name, 10.8, DISPLAY_INK).right();
            let n = self.board.lane(i).len().to_string();
            lit(&g, pos2(end, at.y), Align2::LEFT_CENTER, &n, 10.8, AMBER);
        }
        let n = self.waiting_count();
        let y = inner.bottom() - 11.;
        let blink = n > 0 && self.blinking(ui);
        let c = if n > 0 { ORANGE } else { GREEN };
        lamp(&g, pos2(inner.left() + 6., y), 5., c, !blink);
        let words = match n {
            0 => "Nothing waiting for you".to_owned(),
            1 => "1 thing waiting for you".to_owned(),
            n => format!("{n} things waiting for you"),
        };
        label(
            &g,
            inner.left() + 22.,
            y,
            words,
            design::caption(12.5),
            p.quiet,
        );
        // Messages between teammates are read there too, so it stays.
        let key = rect(inner.right() - 92., y - 15., 92., 28.);
        if action(ui, key, "Review", "", p, n > 0) {
            self.open_reviews();
        }
    }
    /// Whether a blinking lamp is in its dark half.
    fn blinking(&self, ui: &egui::Ui) -> bool {
        if !self.moving() {
            return false;
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(BLINK));
        (ui.input(|i| i.time) / BLINK) as u64 % 2 == 1
    }
    fn page_keys(&mut self, ui: &mut egui::Ui, r: Rect, p: Paint, size: Room) {
        let g = ui.painter().clone();
        module(&g, r, p);
        let compact = size == Room::Compact;
        if !compact {
            screws(&g, r, p);
        }
        let inner = r.shrink2(vec2(
            if compact { 8. } else { 26. },
            if compact { 6. } else { 10. },
        ));
        let wide = size == Room::Wide;
        let tools = match size {
            Room::Wide => TOOLS,
            Room::Medium => TOOLS_SMALL + TOOL,
            Room::Compact => TOOLS_SMALL,
        };
        let entries = self.destinations();
        let w = (inner.width() - tools - 12.) / entries.len() as f32;
        for (i, (page, name)) in entries.into_iter().enumerate() {
            let b = rect(
                inner.left() + w * i as f32,
                inner.top(),
                w - 8.,
                inner.height() - 4.,
            );
            let res = hit(ui, b, name, ("nav", name)).on_hover_text(name);
            let on = self.showing(page, name);
            let press = if on {
                Press::Chosen
            } else if res.is_pointer_button_down_on() {
                Press::Down
            } else if res.hovered() {
                Press::Hover
            } else {
                Press::Up
            };
            cap(&g, b, press, p);
            let sink = if matches!(press, Press::Chosen | Press::Down) {
                TRAVEL
            } else {
                0.
            };
            let at = b.center() + vec2(0., sink + 0.5);
            if w > 74. {
                center(&g, at.x, at.y, name, design::bold(KEY_WORDS), p.ink);
            } else {
                icon(&g, at, name, p.ink, 16.);
            }
            let corner = b.right_top() + vec2(-8., 8.);
            if !on && name == "Live" && !items(&self.runtime, "runs").is_empty() {
                lamp(&g, corner, 3., AMBER, true);
            }
            if !on && name == "Board" && self.waiting_count() > 0 {
                lamp(&g, corner, 3., ORANGE, !self.blinking(ui));
            }
            if res.clicked() {
                self.go(page, name);
            }
        }
        let mut x = inner.right() - tools;
        let y = inner.center().y - 18.;
        // The wide panel counts what waits, with a key of its own.
        if !wide {
            if action(ui, rect(x, y, 34., 32.), "Review", "Review", p, false) {
                self.open_reviews();
            }
            x += TOOL;
        }
        if !compact {
            if action(ui, rect(x, y, 34., 32.), "Search", "Search", p, false) {
                self.finder.start();
            }
            x += TOOL;
        }
        self.tool_keys(ui, pos2(x, y), p, wide);
    }
}
/// Room for the agents' faces on the team module.
const FACES: f32 = 150.;
