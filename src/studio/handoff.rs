use super::{
    dashboard::{sentence, stats},
    design::*,
    *,
};
use crate::board::Card;
use egui::{FontId, ScrollArea, StrokeKind, Ui, vec2};
pub fn emblem(ui: &mut Ui, p: Paint, crew: &crew::Crew, who: &str, size: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let g = ui.painter();
    if matches!(who, "" | "user" | "you" | "team") {
        let c = if who == "team" { p.accent() } else { p.focus };
        g.circle_filled(r.center(), size * 0.47, alpha(c, 22));
        icon(
            g,
            r.center(),
            if who == "team" { "Crew" } else { "Journal" },
            c,
            size * 0.52,
        );
    } else {
        crew.look(who).draw(g, p.face, r.center(), size);
    }
}
pub fn entry_link(entry: &V) -> V {
    json!({"id":entry["id"],"kind":entry["kind"],"digest":crate::providers::digest(field(entry,"body"))})
}
fn sharable(e: &V) -> bool {
    let body = field(e, "body");
    e["actor"] == "user"
        && matches!(field(e, "kind"), "revise" | "update")
        && !body.trim().is_empty()
}
impl Studio {
    pub(super) fn attach_note(&mut self, ui: &mut Ui, p: Paint) -> V {
        let rows = &self.trail;
        let mut notes = rows.iter().filter(|e| sharable(e));
        let Some(first) = notes.next() else {
            return V::Null;
        };
        let current = rows
            .iter()
            .find(|e| self.attached.is_some() && self.attached == e["id"].as_i64() && sharable(e));
        let mut e = current
            .or_else(|| {
                rows.iter().find(|v| {
                    sharable(v)
                        && self.picked_note.is_some()
                        && self.picked_note == v["id"].as_i64()
                })
            })
            .unwrap_or(first);
        if notes.next().is_some() {
            egui::ComboBox::from_id_salt("share_entry")
                .selected_text(format!("Task note #{}", e["id"]))
                .show_ui(ui, |ui| {
                    for v in rows.iter().filter(|e| sharable(e)) {
                        if ui
                            .selectable_label(
                                v["id"] == e["id"],
                                format!(
                                    "#{}    {}",
                                    v["id"],
                                    field(v, "body").chars().take(26).collect::<String>()
                                ),
                            )
                            .clicked()
                        {
                            self.attached = None;
                            e = v;
                            self.picked_note = v["id"].as_i64();
                        }
                    }
                });
        }
        let mut selected = self.attached.is_some() && self.attached == e["id"].as_i64();
        Frame::new()
            .inner_margin(10)
            .corner_radius(10.)
            .fill(alpha(p.accent(), 18))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if ui
                    .button(if selected {
                        "Remove task note"
                    } else if e["kind"] == "revise" {
                        "Include review feedback"
                    } else {
                        "Include task note"
                    })
                    .clicked()
                {
                    selected = !selected;
                    self.attached = if selected { e["id"].as_i64() } else { None };
                }
                ui.add(egui::Label::new(T::new(field(e, "body")).small()).truncate())
                    .on_hover_text(field(e, "body"));
            });
        if selected { entry_link(e) } else { V::Null }
    }
    pub(super) fn story(&mut self, ui: &mut Ui, p: Paint) {
        let Some(c) = self.board.all.get(&self.selected).cloned() else {
            return;
        };
        ui.horizontal(|ui| {
            if ui.button("All tasks").clicked() {
                self.select("");
            }
            ui.label(title("Task workspace", 22.));
        });
        ui.add_space(10.);
        ScrollArea::vertical()
            .id_salt(("story", c.id()))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let r = block(ui, 153.);
                let g = ui.painter().with_clip_rect(r);
                let hue = p.stages[c.lane];
                g.rect(r, 17., p.surface(), (1., p.line), StrokeKind::Inside);
                let x = r.left() + 24.;
                let y = r.top();
                let space = r.width() - if r.width() > 583. { 252. } else { 56. };
                let status = if self.team["id"] == c.id() {
                    field(&self.team, "phase")
                } else {
                    crate::board::TITLES[c.lane]
                };
                text_rect(
                    &g,
                    rect(x, y + 20., space, 24.),
                    &format!("{}    /    P{}", status, c.priority),
                    bold(14.),
                    hue,
                    1,
                );
                text_rect(
                    &g,
                    rect(x, y + 54., space, 83.),
                    &sentence(field(&c.data, "title")),
                    bold(26.),
                    p.ink,
                    2,
                );
                if r.width() > 583. {
                    let pivot = r.right_center() - vec2(119., 0.);
                    if matches!(c.owner(), "team" | "") && !self.hosted {
                        for i in [0, 2, 1] {
                            let pt = pivot
                                + vec2((i as f32 - 1.) * 63., if i == 1 { -12. } else { 10. });
                            glow(&g, pt, 66., p.crew(i), 51);
                            portrait(&g, self.cast.frame(0), pt, 77., i);
                        }
                    } else if !c.owner().is_empty() {
                        let l = self.crew.look(c.owner());
                        glow(&g, pivot, 82., l.hue(p.light), 90);
                        l.draw(&g, self.cast.frame(0), pivot, 109.);
                    } else {
                        icon(&g, pivot, "Board", hue, 60.);
                    }
                }
                if self.native && c.lane == 3 {
                    self.review_work(ui, p, &c);
                    return;
                }
                ui.add_space(10.);
                Frame::new()
                    .fill(p.surface())
                    .stroke((1., p.line))
                    .corner_radius(14.)
                    .inner_margin(20)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(title("Brief", 18.));
                        let details = field(&c.data, "details");
                        ui.label(
                            T::new(if details.is_empty() {
                                "No additional instructions."
                            } else {
                                details
                            })
                            .size(16.),
                        );
                        let next = field(&c.data, "next_action");
                        if !next.is_empty() {
                            ui.separator();
                            ui.label(title("Next action", 15.).color(p.focus));
                            ui.label(next);
                        }
                    });
                if !self.hosted && matches!(c.owner(), "team" | "") {
                    ui.add_space(10.);
                    ui.label(title("How the team works", 18.));
                    let row = block(ui, 97.);
                    let width = (row.width() + 10.) / 3.;
                    for (i, (k, name, sub)) in [
                        (0, "Build", "Propose a solution"),
                        (2, "Challenge", "Find a counterexample"),
                        (1, "Verify", "Check the evidence"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let b = rect(
                            row.left() + width * i as f32,
                            row.top(),
                            width - 10.,
                            row.height(),
                        );
                        let g = ui.painter();
                        panel(g, b, p);
                        portrait(g, p.face, b.left_center() + vec2(31., -15.), 39., k);
                        label(g, b.left() + 57., b.top() + 31., name, bold(15.), p.crew(k));
                        text_rect(
                            g,
                            rect(b.left() + 14., b.top() + 56., b.width() - 24., 39.),
                            sub,
                            FontId::proportional(13.),
                            p.quiet,
                            2,
                        );
                    }
                    ui.small("Roles rotate. Your review closes the task.");
                }
                ui.add_space(12.);
                self.activity_cards(ui, p, &c);
            });
    }
    pub(super) fn activity_cards(&self, ui: &mut Ui, p: Paint, c: &Card) {
        let events = if self.hosted {
            items(&c.data, "updates")
        } else {
            &self.trail
        };
        ui.horizontal(|ui| {
            ui.label(title("Activity", 18.));
            ui.colored_label(p.quiet, format!("{}", events.len()));
        });
        for entry in events.iter().take(16) {
            let (actor, body) = if self.hosted {
                (field(entry, "by"), field(entry, "text"))
            } else {
                (field(entry, "actor"), field(entry, "body"))
            };
            Frame::new()
                .fill(p.surface())
                .corner_radius(12.)
                .inner_margin(14)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        emblem(ui, p, &self.crew, actor, 30.);
                        ui.label(title(sentence(actor), 15.).color(p.focus));
                        ui.colored_label(p.quiet, field(entry, "kind").replace('_', " "));
                        if entry["id"].is_number() {
                            ui.small(format!("#{}", entry["id"]));
                        }
                    });
                    ui.label(body);
                });
        }
    }
    pub(super) fn handoffs(&mut self, ui: &mut Ui, p: Paint, run: &V) {
        let turns = items(run, "turns");
        ScrollArea::vertical()
            .id_salt(("handoffs", field(run, "run")))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if let Some(ix) = run["packet"]["entry"]["id"].as_i64() {
                    Frame::new()
                        .fill(alpha(p.focus, 16))
                        .corner_radius(10.)
                        .inner_margin(13)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                title(format!("Shared with the team    /    Note #{ix}"), 14.)
                                    .color(p.focus),
                            );
                            if let Some(v) = self
                                .trail
                                .iter()
                                .find(|v| v["id"] == ix && entry_link(v) == run["packet"]["entry"])
                            {
                                ui.label(field(v, "body"));
                            } else {
                                ui.small("Open the matching task entry to check its contents.");
                            }
                        });
                }
                for (i, t) in turns.iter().enumerate() {
                    let who = field(t, "actor");
                    let next = field(t, "next");
                    let c = p.crew(id(who));
                    let selected = self.turn == Some(i);
                    Frame::new()
                        .fill(p.surface())
                        .stroke((1., if selected { c } else { p.line }))
                        .corner_radius(13.)
                        .inner_margin(15)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.small(format!("{:02}", i + 1));
                                emblem(ui, p, &self.crew, who, 35.);
                                ui.label(title(sentence(who), 16.).color(c));
                                let (r, _) =
                                    ui.allocate_exact_size(Vec2::splat(20.), egui::Sense::hover());
                                icon(ui.painter(), r.center(), "Next", p.quiet, 17.);
                                if next != "review" {
                                    emblem(ui, p, &self.crew, next, 35.);
                                }
                                ui.label(
                                    title(
                                        if next == "review" {
                                            "Your review".to_string()
                                        } else {
                                            sentence(next)
                                        },
                                        16.,
                                    )
                                    .color(p.crew(id(next))),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.button(format!("Inspect T{}", i + 1)).clicked() {
                                        self.turn = Some(i);
                                        self.tab = 0;
                                    }
                                });
                            });
                            if !field(t, "ask").is_empty() {
                                ui.label(T::new(field(t, "ask")).size(15.));
                            }
                            let summary = &t["summary"];
                            ui.horizontal_wrapped(|ui| {
                                if let Some((n, bad)) = stats(summary) {
                                    ui.label(
                                        title(format!("{} / {n} passed", n - bad), 14.)
                                            .color(if bad == 0 { p.high() } else { p.stages[2] }),
                                    );
                                }
                                ui.small(format!(
                                    "{} new cases   ·   {}   ·   {}",
                                    items(t, "tests").len(),
                                    dashboard::action_name(t),
                                    duration(t["ms"].as_u64().unwrap_or(0))
                                ));
                            });
                            ui.push_id(i, |ui| {
                                let label = if next == "review" {
                                    "Final assessment"
                                } else if turns.get(i + 1).is_some() {
                                    "Read response"
                                } else {
                                    "Awaiting response"
                                };
                                if next == "review" || turns.get(i + 1).is_some() {
                                    ui.collapsing(label, |ui| {
                                        ui.label(field(
                                            if next == "review" { t } else { &turns[i + 1] },
                                            "answer",
                                        ));
                                    });
                                }
                            });
                        });
                }
            });
    }
}
