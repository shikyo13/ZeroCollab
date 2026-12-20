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
        if self.available() && self.note.is_empty() {
            self.modal_project = self.board.project.clone();
            self.creating = true;
        } else if !self.note.is_empty() {
            self.error = "Save or discard the open task note first.".into()
        }
    }
    pub(super) fn navigation(&mut self, ctx: &egui::Context, p: Paint, status: &str, paused: bool) {
        let full = ctx.content_rect().width() >= if self.native { 1000. } else { 1200. };
        let width = if full && self.native {
            224.
        } else if full {
            205.
        } else {
            68.
        };
        let current = self.latest.clone();
        let turns = items(&current, "turns");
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
                let brand = rect(x + 18., top + 21., 31., 31.);
                let anchor = brand.min;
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
                if full {
                    label(&g, x + 59., top + 35., "ZeroCollab", bold(21.5), p.ink);
                }
                let online = if self.connected && !paused {
                    p.high()
                } else {
                    p.stages[2]
                };
                let txt = FontId::proportional;
                let hints = full && self.native && r.height() >= 765.;
                let gap = if hints {
                    55.
                } else if r.height() < 620. {
                    39.
                } else {
                    45.
                };
                let nav = |y: f32, text: &str, selected: bool, badge: usize| -> bool {
                    let hint = match text {
                        "Home" => "Start or resume a project",
                        "Tasks" => "Plan and review work",
                        "Live activity" => "Watch the agents work",
                        "Chat" => "Talk to your team",
                        "Files" => "Browse code and changes",
                        "Team" => "Profiles and roles",
                        "Project settings" => "Projects, goals and limits",
                        _ => "",
                    };
                    let detail = hints && !hint.is_empty();
                    let b = rect(x + 12., top + y, w - 24., if detail { 51. } else { 39. });
                    let response = hit(ui, b, text, ("nav", text));
                    if selected || response.hovered() {
                        g.rect_filled(
                            b,
                            9.,
                            if selected {
                                alpha(p.accent(), 36)
                            } else {
                                p.layer()
                            },
                        );
                    }
                    let c = if selected {
                        p.accent()
                    } else if response.hovered() {
                        p.ink
                    } else {
                        p.quiet
                    };
                    icon(&g, b.left_center() + vec2(22., 0.), text, c, 19.);
                    if full {
                        label(
                            &g,
                            x + 55.,
                            b.center().y - if detail { 10. } else { 1. },
                            text,
                            bold(15.),
                            if selected { p.accent() } else { p.ink },
                        );
                        if detail {
                            label(&g, x + 55., b.center().y + 10., hint, txt(12.5), p.quiet);
                        }
                        if badge > 0 {
                            g.rect_filled(
                                rect(x + w - 51., b.center().y - 10., 26., 20.),
                                6.,
                                alpha(c, 26),
                            );
                            center(&g, x + w - 38., b.center().y - 1., badge, bold(12.), c);
                        }
                    }
                    if full {
                        response.clicked()
                    } else {
                        response
                            .on_hover_text(if hint.is_empty() {
                                text.to_owned()
                            } else {
                                format!("{text}  ·  {hint}")
                            })
                            .clicked()
                    }
                };
                let tall = r.height() > 640.;
                let mut y = if tall { 104. } else { 68. };
                if full && tall {
                    if self.native {
                        let project = field(&self.settings, "project_name");
                        let b = rect(x + 12., top + 60., w - 24., 35.);
                        let response = hit(ui, b, "Current project", "pick_project");
                        g.rect_filled(
                            b,
                            9.,
                            if response.hovered() {
                                alpha(p.accent(), 45)
                            } else {
                                p.layer()
                            },
                        );
                        let at = pos2(b.left() + 16., b.center().y);
                        g.circle_filled(at, 4., online);
                        let title = if project.is_empty() {
                            "Projects"
                        } else {
                            project
                        };
                        let text = g.layout_job(egui::text::LayoutJob {
                            wrap: egui::text::TextWrapping::truncate_at_width(b.width() - 57.),
                            ..egui::text::LayoutJob::simple_singleline(
                                title.into(),
                                bold(14.),
                                p.ink,
                            )
                        });
                        g.galley(pos2(at.x + 12., at.y - text.size().y * 0.5), text, p.ink);
                        let end = pos2(b.right() - 16., at.y);
                        g.line_segment([end - vec2(3., 3.), end], (1.5, p.quiet));
                        g.line_segment([end, end + vec2(-3., 3.)], (1.5, p.quiet));
                        if response
                            .on_hover_ui(|ui| {
                                ui.label(format!("{title} · Open project controls"));
                            })
                            .clicked()
                        {
                            self.page = Page::Rooms;
                            self.admin.tab = 5;
                        }
                    } else {
                        label(&g, x + 23., top + 80., "WORKSPACE", bold(11.5), p.quiet);
                    }
                }
                if self.native && r.height() > 562. {
                    if nav(y, "Search", self.finder.visible, 0) {
                        self.finder.start();
                    }
                    if full {
                        right(&g, x + w - 21., top + y + 20., "Ctrl K", txt(12.), p.quiet);
                    }
                    y += 46.;
                }
                if full && self.native && r.height() > 615. {
                    y += 7.;
                    label(&g, x + 23., top + y, "WORK", bold(11.5), p.quiet);
                    y += 16.;
                }
                for (page, name, count) in [
                    (
                        Page::Overview,
                        if self.native { "Home" } else { "Overview" },
                        0,
                    ),
                    (
                        Page::Board,
                        if self.native { "Tasks" } else { "Board" },
                        if self.native { 0 } else { self.board.all.len() },
                    ),
                    (
                        Page::Live,
                        if self.native { "Live activity" } else { "Live" },
                        if self.native {
                            items(&self.runtime, "runs").len()
                        } else {
                            usize::from(!self.team.is_null())
                        },
                    ),
                    (Page::Chat, if self.hosted { "Chat" } else { "Journal" }, 0),
                    (Page::Files, "Files", 0),
                    (Page::Crew, if self.native { "Team" } else { "Crew" }, 0),
                    (
                        Page::Rooms,
                        if self.native {
                            "Project settings"
                        } else if self.hosted {
                            "Room"
                        } else {
                            "Rooms"
                        },
                        0,
                    ),
                ] {
                    if (self.hosted && !self.native && page == Page::Overview)
                        || (!self.native && page == Page::Files)
                    {
                        continue;
                    }
                    if self.native && page == Page::Crew && full && r.height() > 615. {
                        g.hline(x + 20. ..=x + w - 20., top + y + 1., (1., p.line));
                        y += 25.;
                        label(&g, x + 23., top + y - 8., "MANAGE", bold(11.5), p.quiet);
                        y += 14.;
                    }
                    if nav(
                        y,
                        name,
                        self.page == page
                            && !(self.native
                                && page == Page::Rooms
                                && self.admin.tab == 4
                                && full
                                && y + gap + 68. < r.height() - 106.),
                        count,
                    ) {
                        self.page = page;
                        if self.hosted && page == Page::Rooms {
                            if self.native {
                                self.admin.tab = 0;
                            }
                            self.send(json!({"action":"management"}));
                        }
                        self.replay = None;
                        self.turn = None;
                        if page == Page::Board && !self.selected.is_empty() {
                            if self.note.is_empty() {
                                self.select("");
                            } else if ctx.content_rect().width() < 1030. {
                                self.tab = 4;
                            }
                        }
                    }
                    y += gap;
                }
                if !self.hosted && r.height() > if full { 712. } else { 742. } {
                    y += 12.;
                    g.hline(x + 20. ..=x + w - 20., top + y, (1., p.line));
                    y += 27.;
                    if full {
                        label(&g, x + 23., top + y, "AGENTS", bold(11.5), p.quiet);
                    }
                    y += 18.;
                    for (j, who) in IDS.iter().enumerate() {
                        let row = rect(x + 11., top + y, w - 22., 48.);
                        let active = self.team["actor"] == *who;
                        let res = hit(ui, row, &format!("Follow {}", NAMES[j]), ("follow", j));
                        if active || res.hovered() {
                            g.rect_filled(row, 10., alpha(p.crew(j), 24));
                        }
                        let at = row.left_center() + vec2(23., 0.);
                        portrait(&g, p.face, at, 36., j);
                        if full {
                            label(&g, x + 59., at.y - 9., NAMES[j], bold(14.5), p.ink);
                            label(
                                &g,
                                x + 59.,
                                at.y + 9.,
                                if active { "Working" } else { MODELS[j] },
                                txt(12.5),
                                if active { p.crew(j) } else { p.quiet },
                            );
                            let spot = pos2(x + w - 28., at.y);
                            if active {
                                glow(&g, spot, 10., p.crew(j), 76);
                            }
                            g.circle_filled(spot, 3.2, if active { p.crew(j) } else { p.line });
                        }
                        if res
                            .on_hover_text(format!(
                                "{} · Show most recent turn",
                                crate::providers::model(who).unwrap_or_default()
                            ))
                            .clicked()
                        {
                            self.turn = turns.iter().rposition(|r| r["actor"] == *who);
                            self.replay = None;
                            self.page = Page::Live;
                        }
                        y += if tall { 55. } else { 49. };
                    }
                }
                if self.native && full && y + 68. < r.height() - 106. {
                    let ids = items(&self.runtime, "approvals");
                    let queued = items(&self.runtime, "jobs")
                        .iter()
                        .filter(|j| j["state"] == "queued")
                        .count();
                    if let Some(key) = ids.iter().find_map(V::as_str).map(str::to_owned) {
                        let b = rect(x + 13., top + y + 9., w - 26., 54.);
                        let resp = hit(ui, b, "Review next task", "attention");
                        let c = p.stages[3];
                        g.rect_filled(b, 11., alpha(c, if resp.hovered() { 46 } else { 22 }));
                        let name = self
                            .board
                            .all
                            .get(&key)
                            .map(|t| field(&t.data, "title"))
                            .unwrap_or("Review next task");
                        label(
                            &g,
                            b.left() + 12.,
                            b.top() + 15.,
                            format!("{} awaiting review", ids.len()),
                            bold(14.),
                            c,
                        );
                        text_rect(
                            &g,
                            rect(b.left() + 12., b.top() + 26., b.width() - 25., 21.),
                            name,
                            txt(13.),
                            p.ink,
                            1,
                        );
                        if resp
                            .on_hover_text("Open the next task that needs your decision")
                            .clicked()
                        {
                            self.open_task(&key, 6);
                        }
                    } else if nav(
                        y + 11.,
                        "Work queue",
                        self.page == Page::Rooms && self.admin.tab == 4,
                        queued,
                    ) {
                        self.page = Page::Rooms;
                        self.admin.tab = 4;
                    }
                }
                let bottom = r.bottom();
                let mode = if self.light { "Dark" } else { "Light" };
                let opts = if self.reduced {
                    "Enable motion"
                } else {
                    "Reduce motion"
                };
                let ctl_y = bottom - if full { 96. } else { 132. };
                if full {
                    if action(ui, rect(x + 20., ctl_y, 35., 33.), mode, mode, p, false) {
                        self.light = !self.light
                    }
                    if action(
                        ui,
                        rect(x + 62., ctl_y, 35., 33.),
                        opts,
                        "Motion",
                        p,
                        !self.reduced,
                    ) {
                        self.reduced = !self.reduced;
                    }
                } else {
                    if action(ui, rect(x + 16., ctl_y, 36., 32.), mode, mode, p, false) {
                        self.light = !self.light
                    }
                    if action(
                        ui,
                        rect(x + 16., ctl_y + 39., 36., 32.),
                        opts,
                        "Motion",
                        p,
                        !self.reduced,
                    ) {
                        self.reduced = !self.reduced;
                    }
                }
                let command = if paused { "Resume" } else { "Stop all" };
                if self.connected
                    && !self.preview
                    && (!paused || self.available())
                    && action(
                        ui,
                        rect(
                            if full { x + 104. } else { x + 16. },
                            if full { ctl_y } else { ctl_y + 78. },
                            if full { 86. } else { 36. },
                            33.,
                        ),
                        command,
                        command,
                        p,
                        false,
                    )
                {
                    if paused {
                        self.change(json!({"action":"resume"}))
                    } else {
                        self.send(json!({"action":"pause","rev":self.board.revision}));
                    }
                }
                if full {
                    g.hline(x + 20. ..=x + w - 20., bottom - 47., (1., p.line));
                    g.circle_filled(pos2(x + 26., bottom - 24.), 3.5, online);
                    label(
                        &g,
                        x + 37.,
                        bottom - 25.,
                        if self.pending { "Saving" } else { status },
                        bold(12.5),
                        p.quiet,
                    );
                    let rev = self.board.revision;
                    if rev >= 0 && !self.native {
                        right(
                            &g,
                            x + w - 18.,
                            bottom - 25.,
                            format!("rev {rev}"),
                            FontId::monospace(11.5),
                            p.quiet,
                        );
                    }
                }
            });
    }
}
