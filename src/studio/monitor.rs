//! The small team window that stays above other programs, and the taskbar
//! flash when something new needs the owner.
use super::{dashboard::sentence, design::*, *};
use egui::{Button, ScrollArea, Ui, vec2};

const SIZE: [f32; 2] = [382., 300.];
const LEAST: [f32; 2] = [310., 165.];
const FACE: f32 = 34.;

/// What was pressed in the team window.
#[derive(Default)]
struct Pressed {
    open: bool,
    stop: bool,
    close: bool,
}

impl Studio {
    pub(super) fn monitor(&mut self, ctx: &egui::Context, p: Paint) {
        let waiting = projects::waiting(&self.runtime);
        let stopped = self.stopped_jobs();
        let first = waiting.first().map_or("", |w| field(w, "id"));
        let event = ((stopped + waiting.len()) as i64, first.to_owned());
        let news = self
            .resources
            .last
            .as_ref()
            .is_some_and(|last| event.0 > last.0 || !first.is_empty() && last.1 != first);
        if self.connected
            && news
            && self.settings["alerts"] != false
            && !self.preview
            && !ctx.input(|i| i.focused)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
        }
        let key = first.to_owned();
        self.resources.last = Some(event);
        if !self.resources.mini || self.preview {
            return;
        }
        let mut pressed = Pressed::default();
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("team-monitor"),
            egui::ViewportBuilder::default()
                .with_title("ZeroCollab • Team")
                .with_always_on_top()
                .with_inner_size(SIZE)
                .with_min_inner_size(LEAST),
            |ctx, class| {
                if class == egui::ViewportClass::Embedded {
                    egui::Window::new("Team monitor")
                        .title_bar(false)
                        .default_size(SIZE)
                        .show(ctx, |ui| {
                            self.team_now(ui, p, &mut pressed);
                            if ui.button("Close monitor").clicked() {
                                pressed.close = true;
                            }
                        });
                } else {
                    egui::CentralPanel::default()
                        .frame(boxed(p, 14))
                        .show(ctx, |ui| self.team_now(ui, p, &mut pressed));
                    pressed.close = ctx.input(|i| i.viewport().close_requested());
                }
            },
        );
        if pressed.open {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            if key.is_empty() {
                self.page = Page::Rooms;
                self.admin.tab = rooms::Tab::Queue as u8;
            } else {
                self.open_task(&key, 6);
            }
        }
        if pressed.stop {
            self.send(json!({"action":"pause"}));
        }
        if pressed.close {
            self.resources.mini = false;
        }
    }
    /// Jobs that stopped and are not among what waits for the owner.
    fn stopped_jobs(&self) -> usize {
        let waits = |j: &&V| !self.waits(field(j, "task_id"));
        projects::stuck(&self.runtime).filter(waits).count()
    }
    /// Everyone on the team with what they do now.
    fn team_now(&self, ui: &mut Ui, p: Paint, pressed: &mut Pressed) {
        let waiting = self.waiting_count();
        let paused = self.runtime["paused"] == true;
        let name = field(&self.settings, "project_name");
        section(ui, p, name, if paused { "paused" } else { "" });
        let mut facts = Vec::new();
        for (n, one, many) in [
            (waiting, "card waits for you", "cards wait for you"),
            (self.stopped_jobs(), "job stopped", "jobs stopped"),
        ] {
            if n > 0 {
                facts.push(format!("{n} {}", if n == 1 { one } else { many }));
            }
        }
        if !facts.is_empty() {
            ui.colored_label(p.stages[2], facts.join(", "));
        }
        ui.horizontal_wrapped(|ui| {
            pressed.open = if waiting > 0 {
                ui.add(main_key(p, "Review next")).clicked()
            } else {
                ui.button("Open queue").clicked()
            };
            pressed.stop = ui.add_enabled(!paused, Button::new("Stop all")).clicked();
        });
        ui.separator();
        ScrollArea::vertical().show(ui, |ui| {
            let team = self.runtime["agents"].as_object().into_iter().flatten();
            for (who, info) in team.filter(|(_, info)| info["archived"] != true) {
                let member = self.member(who, info);
                ui.horizontal(|ui| {
                    let (r, _) =
                        ui.allocate_exact_size(vec2(FACE + 6., FACE + 6.), egui::Sense::hover());
                    member.look.draw(ui.painter(), p.face, r.center(), FACE);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        ui.add(egui::Label::new(title(&member.doing, 14.5)).truncate());
                        let line = format!("{}: {}", sentence(who), member.status());
                        ui.add(egui::Label::new(T::new(line).color(p.quiet)).truncate());
                    });
                });
            }
        });
    }
}
