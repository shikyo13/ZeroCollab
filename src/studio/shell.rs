use super::{design::*, *};
use egui::{FontId, pos2, vec2};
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
    pub(super) fn navigation(&mut self, ctx: &egui::Context, p: Paint, status: &str, paused: bool) {
        let rect_screen = ctx.content_rect();
        let compact = rect_screen.width() < 760. || rect_screen.height() < 550.;
        let width = if compact { 48. } else { 76. };
        let native = self.native;
        let roster = self.runtime["agents"]
            .as_object()
            .map(|m| m.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        let working = items(&self.runtime, "runs").len();
        let linked = self.runtime["link"]["connected"] == true;
        let first = items(&self.runtime, "approvals")
            .iter()
            .find_map(V::as_str)
            .map(str::to_owned);
        egui::SidePanel::left("workspace_nav")
            .exact_width(width)
            .resizable(false)
            .frame(Frame::new().fill(p.rail))
            .show(ctx, |ui| {
                let r = ui.max_rect();
                let g = ui.painter().clone();
                let x = r.left();
                let top = r.top();
                let w = r.width();
                line(&g, r.right_top(), r.right_bottom(), p.line, 1.);
                let anchor = pos2(r.center().x - 16., top + 14.);
                let z = |pos: &[(f32, f32)], c: C| {
                    g.add(egui::Shape::convex_polygon(
                        pos.iter().map(|&(x, y)| anchor + vec2(x, y)).collect(),
                        c,
                        egui::Stroke::NONE,
                    ));
                };
                z(&[(1., 2.), (31., 2.), (24., 9.), (0., 9.)], p.accent());
                z(&[(21., 5.), (31., 2.), (9., 27.), (0., 29.)], rgb(0x9475fe));
                z(&[(7., 22.), (32., 22.), (30., 29.), (0., 29.)], p.focus);
                let overview = hit(ui, rect(x + 4., top + 4., w - 8., 47.), "Overview", "brand");
                if overview
                    .on_hover_text(if native { "Home" } else { "Overview" })
                    .clicked()
                {
                    self.page = Page::Overview;
                }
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
                let h = ((r.height() - if compact { 98. } else { 145. }) / entries.len() as f32)
                    .clamp(31., if compact { 44. } else { 65. });
                for (idx, (page, name)) in entries.into_iter().enumerate() {
                    let row = rect(x + 5., top + 56. + idx as f32 * h, w - 10., h - 3.);
                    let sym = if name == "Settings" {
                        "Project settings"
                    } else {
                        name
                    };
                    let response = hit(ui, row, name, ("nav", name)).on_hover_text(name);
                    let selected = self.page == page
                        && (!native
                            || page != Page::Rooms
                            || (name == "History") == matches!(self.admin.tab, 6..=10));
                    let c = if selected {
                        p.focus
                    } else if response.hovered() {
                        p.ink
                    } else {
                        p.quiet
                    };
                    if selected || response.hovered() {
                        g.rect_filled(
                            row,
                            9.,
                            if selected {
                                alpha(p.focus, 23)
                            } else {
                                p.layer()
                            },
                        );
                    }
                    let labels = !compact && h > 46.;
                    let at = row.center() - vec2(0., if labels { 9. } else { 0. });
                    icon(&g, at, sym, c, 19.);
                    if labels {
                        center(
                            &g,
                            at.x,
                            row.bottom() - 13.,
                            name,
                            FontId::proportional(12.),
                            c,
                        );
                    }
                    if name == "Live" && working > 0 {
                        g.circle_filled(at + vec2(12., -10.), 3., p.focus);
                    }
                    if response.clicked() {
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
                }
                let mode = if self.appearance.light { "Dark" } else { "Light" };
                if action(
                    ui,
                    rect(x + w / 2. - 16., r.bottom() - 40., 32., 30.),
                    mode,
                    mode,
                    p,
                    false,
                ) {
                    self.set_appearance(Appearance {
                        light: !self.appearance.light,
                        ..self.appearance
                    });
                }
                if !compact
                    && action(
                        ui,
                        rect(x + w / 2. - 16., r.bottom() - 78., 32., 30.),
                        if self.reduced {
                            "Enable motion"
                        } else {
                            "Reduce motion"
                        },
                        "Motion",
                        p,
                        !self.reduced,
                    )
                {
                    self.reduced = !self.reduced;
                }
            });
        egui::TopBottomPanel::top("project-head")
            .frame(
                Frame::new()
                    .fill(p.base)
                    .inner_margin(Margin::symmetric(if compact { 9 } else { 18 }, 9)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().interact_size.y = 30.;
                ui.horizontal(|ui| {
                    let project = field(&self.settings, "project_name");
                    let project = if project.is_empty() {
                        "ZeroCollab"
                    } else {
                        project
                    }
                    .to_owned();
                    let mut switch = None;
                    if native {
                        let galley =
                            ui.painter()
                                .layout_job(egui::text::LayoutJob::simple_singleline(
                                    project.clone(),
                                    bold(if compact { 15. } else { 18. }),
                                    p.ink,
                                ));
                        let label = if galley.size().x > ui.available_width() * 0.34 {
                            format!(
                                "{}…",
                                project
                                    .chars()
                                    .take(if compact { 12 } else { 26 })
                                    .collect::<String>()
                            )
                        } else {
                            project.clone()
                        };
                        ui.menu_button(
                            title(format!("{label}  ˅"), if compact { 15. } else { 18. }),
                            |ui| {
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
                                if self.keep_running()
                                    && ui.button("Keep running in background").clicked()
                                {
                                    ui.ctx()
                                        .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                                    ui.close();
                                }
                                let label = if self.keep_running() {
                                    "Quit and interrupt work"
                                } else {
                                    "Quit ZeroCollab"
                                };
                                if ui.button(label).clicked() {
                                    self.quitting = true;
                                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                                    ui.close();
                                }
                            },
                        );
                        if let Some(id) = switch {
                            if self.dirty() {
                                self.admin.tab = 5;
                                self.page = Page::Rooms;
                            } else {
                                self.control("project_switch", "", json!({"id":id}));
                            }
                        }
                    } else {
                        ui.label(title(project, 17.));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let running = if native { !paused && linked } else { !paused };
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
                        if ui
                            .add_enabled(
                                can,
                                Button::new(T::new(caption).strong().color(if running {
                                    p.ink
                                } else {
                                    p.focus
                                })),
                            )
                            .clicked()
                        {
                            if running {
                                self.send(json!({"action":"pause","rev":self.board.revision}));
                            } else if native {
                                self.control("run", "", json!({}));
                            } else {
                                self.change(json!({"action":"resume"}));
                            }
                        }
                        if native {
                            let q = items(&self.runtime, "jobs")
                                .iter()
                                .filter(|j| j["state"] == "queued")
                                .count();
                            let msg = if self.pending {
                                "Saving".into()
                            } else if !self.connected || self.loading {
                                status.into()
                            } else if working > 0 {
                                format!("{working} active")
                            } else if q > 0 {
                                format!("{q} queued")
                            } else if paused {
                                "Paused".into()
                            } else if linked {
                                "Ready".into()
                            } else {
                                "Idle".into()
                            };
                            let queue = if compact {
                                msg
                            } else {
                                format!("Queue  ·  {msg}")
                            };
                            if ui
                                .selectable_label(false, T::new(queue).color(p.quiet))
                                .on_hover_text("Work queue")
                                .clicked()
                            {
                                self.page = Page::Rooms;
                                self.admin.tab = 4;
                            }
                            if !compact
                                && let Some(id) = first
                                && ui
                                    .button(format!(
                                        "Review  {}",
                                        items(&self.runtime, "approvals").len()
                                    ))
                                    .clicked()
                            {
                                self.open_task(&id, 4);
                            }
                            if !compact && ui.available_width() > 300. {
                                for key in roster.iter().take(5).rev() {
                                    let (r, res) = ui
                                        .allocate_exact_size(vec2(26., 30.), egui::Sense::click());
                                    let look = self.crew.look(key);
                                    let active = self.runtime["agents"][key]["state"] == "working";
                                    if active {
                                        ui.painter().circle_stroke(
                                            r.center(),
                                            14.,
                                            (1.6, look.hue(p.light)),
                                        );
                                    }
                                    look.draw(ui.painter(), p.face, r.center(), 26.);
                                    let m = &self.runtime["agents"][key]["controls"]["selected"];
                                    if res
                                        .on_hover_text(format!(
                                            "@{key}  ·  {}  {}\n{}   {}",
                                            field(m, "model"),
                                            field(m, "effort"),
                                            field(&self.runtime["agents"][key], "state"),
                                            field(&self.runtime["agents"][key], "detail")
                                        ))
                                        .clicked()
                                    {
                                        self.crew.selected = key.clone();
                                        self.page = Page::Crew;
                                    }
                                }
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
}
