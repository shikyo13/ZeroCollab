use super::{dashboard::*, design::*, evidence::turn_report, *};
use egui::{FontId, ScrollArea, StrokeKind, Ui, pos2, vec2};
impl Studio {
    pub(super) fn run_stage(&mut self, ui: &mut Ui, p: Paint) {
        let run = self.latest.clone();
        let turns = items(&run, "turns");
        ui.horizontal_wrapped(|ui| {
            ui.label(title("Workspace activity", 24.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("History").clicked() {
                    self.page = Page::Chat;
                    self.show_history = true;
                    self.replay = None;
                }
                if self.turn.is_some() && ui.button("Follow latest").clicked() {
                    self.turn = None;
                    self.replay = None;
                }
            });
        });
        ui.add_space(10.);
        ScrollArea::vertical()
            .id_salt("live_flow")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.hero(ui, p, true, &run);
                ui.add_space(12.);
                if turns.is_empty() {
                    if !self.team.is_null() {
                        Frame::new().fill(p.surface()).stroke((1.,p.line)).corner_radius(14.).inner_margin(18).show(ui,|ui|{
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui|{
                                ui.spinner();
                                ui.label(title(if self.team["pair"].is_string(){"Connect your worker"}else{"First handoff"},18.));
                            });
                            ui.label(if self.team["pair"].is_string(){"Open the task for the one-time code. The team starts after the worker connects."}else if self.team["lab"]==true{"The lab checks the starter code before Codex edits it. Opus receives the first revision and its test results."}else{"Codex is preparing the first proposal for the team."});
                        });
                    }
                    self.recent(ui, p);
                    return;
                }
                let pos = self.turn.unwrap_or(turns.len() - 1).min(turns.len() - 1);
                let row = block(ui, 83.);
                let width = (row.width() + 10.) / turns.len() as f32;
                for (i, t) in turns.iter().enumerate() {
                    let who = id(field(t, "actor"));
                    let c = p.crew(who);
                    let b = rect(
                        row.left() + width * i as f32,
                        row.top(),
                        width - 10.,
                        row.height(),
                    );
                    let res = hit(ui, b, &format!("Go to turn {}", i + 1), ("jump", i));
                    let g = ui.painter();
                    g.rect(
                        b,
                        11.,
                        if pos == i { alpha(c, 25) } else { p.surface() },
                        (1., if pos == i || res.hovered() { c } else { p.line }),
                        StrokeKind::Inside,
                    );
                    let center_x = b.center().x;
                    if b.width() >= 109. {
                        portrait(g, p.face, b.left_top() + vec2(28., 26.), 34., who);
                        label(
                            g,
                            b.left() + 52.,
                            b.top() + 25.,
                            NAMES.get(who).unwrap_or(&"Team"),
                            bold(14.5),
                            c,
                        );
                        let msg = if b.width() >= 141. {
                            format!("{}    {}", i + 1, action_name(t))
                        } else {
                            format!("Turn {}", i + 1)
                        };
                        text_rect(
                            g,
                            rect(b.left() + 13., b.top() + 49., b.width() - 18., 21.),
                            &msg,
                            FontId::proportional(13.),
                            p.quiet,
                            1,
                        );
                    } else {
                        portrait(g, p.face, pos2(center_x, b.top() + 27.), 34., who);
                        center(
                            g,
                            center_x,
                            b.top() + 60.,
                            format!("T{}", i + 1),
                            bold(13.),
                            c,
                        );
                    }
                    if i < turns.len() - 1 {
                        line(
                            g,
                            b.right_center(),
                            b.right_center() + vec2(10., 0.),
                            if i <= pos { c } else { p.line },
                            2.,
                        );
                    }
                    if res.on_hover_text(action_name(t)).clicked() {
                        self.turn = Some(i);
                        self.replay = None;
                    }
                }
                ui.add_space(10.);
                let t = &turns[pos];
                if run["initial"].is_object() && ui.available_width() >= 895. {
                    let r = block(ui, 306.);
                    let split = r.width() * 0.564;
                    self.graph(
                        ui,
                        rect(
                            r.left() + split + 13.,
                            r.top(),
                            r.width() - split - 13.,
                            r.height(),
                        ),
                        &run,
                        p,
                        false,
                    );
                    let reply = ui.scope_builder(
                        egui::UiBuilder::new().max_rect(rect(r.left(), r.top(), split, r.height())),
                        |ui| turn_report(ui, t, p),
                    );
                    if reply.response.rect.height() > 306. {
                        ui.add_space(reply.response.rect.height() - 306.);
                    }
                } else {
                    turn_report(ui, t, p);
                    if run["initial"].is_object() {
                        ui.add_space(8.);
                        let r = block(ui, 289.);
                        self.graph(ui, r, &run, p, false);
                    }
                }
            });
    }
    pub(super) fn journal_feed(&mut self, ui: &mut Ui, p: Paint) {
        ui.horizontal(|ui| {
            ui.label(title("Journal", 25.));
            if ui.button("Notes").clicked() {
                self.show_history = false;
            }
            ui.label(title("History", 15.).color(p.accent()));
        });
        ui.add_space(9.);
        let mut pick = None;
        ScrollArea::vertical()
            .id_salt("local-activity")
            .show(ui, |ui| {
                if self.board.history.is_empty() {
                    ui.colored_label(p.quiet, "No activity recorded.");
                }
                for event in &self.board.history {
                    let actor = field(event, "actor");
                    let i = id(actor);
                    let kind = field(event, "kind");
                    let key = field(event, "task");
                    ui.push_id(event["id"].as_i64(), |ui| {
                        Frame::new()
                            .fill(p.surface())
                            .stroke((1., p.line))
                            .corner_radius(12.)
                            .inner_margin(14)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal_wrapped(|ui| {
                                    let (r, _) = ui.allocate_exact_size(
                                        Vec2::splat(34.),
                                        egui::Sense::hover(),
                                    );
                                    if i < 3 {
                                        portrait(ui.painter(), p.face, r.center(), 32., i);
                                    } else {
                                        icon(ui.painter(), r.center(), "Journal", p.quiet, 17.);
                                    }
                                    ui.label(title(sentence(actor), 15.).color(p.crew(i)));
                                    ui.label(kind.replace('_', " "));
                                    if let Some(c) = self.board.all.get(key)
                                        && ui.link(field(&c.data, "title")).clicked()
                                    {
                                        pick = Some(key.to_owned());
                                    }
                                    ui.small(format!("#{}", event["id"]));
                                });
                                let s = field(event, "body");
                                if s.len() > 210 {
                                    ui.collapsing("View entry", |ui| ui.label(s));
                                } else if !s.is_empty() {
                                    ui.label(s);
                                }
                            });
                    });
                }
            });
        if let Some(k) = pick {
            self.open_task(&k, 0);
        }
    }
}
