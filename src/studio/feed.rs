use super::board_view::secondary;
use super::*;
use egui::{ScrollArea};

impl Studio {
    pub(super) fn live_view(&mut self, ui: &mut egui::Ui, p: Paint) {
        let split = ui.available_width() >= 865.;
        if !self.hosted || self.native && !self.team.is_null() {
            self.run_stage(ui, p);
            return;
        }
        if self.still.is_some() {
            ui.colored_label(p.stages[2], "View paused. The room continues working.");
        }
        if self.bare() && !p.comic() {
            design::boxed(p, 10).show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.live_tools(ui);
            });
            ui.add_space(10.);
        } else {
            self.live_tools(ui);
            ui.add_space(8.);
        }
        if !self.transcript && !self.live.people.is_empty() {
            self.stage(ui, p);
            return;
        }
        if split {
            let width = (ui.available_width() * 0.27).clamp(276., 408.);
            egui::SidePanel::right("tool-tape")
                .resizable(false)
                .exact_width(width)
                .frame(Frame::new().fill(p.rail).inner_margin(15))
                .show_inside(ui, |ui| {
                    ui.label(
                        T::new(if self.native {
                            "Work in progress"
                        } else {
                            "Tool activity"
                        })
                        .size(19.),
                    );
                    ui.add_space(4.);
                    ScrollArea::vertical().id_salt("tools").show(ui, |ui| {
                        if self.native {
                            let work = self.session_tape(ui, p);
                            self.follow_work(work);
                            if !self.live.tools.is_empty() {
                                ui.heading("Tool activity");
                                self.activity(ui, p);
                            }
                        } else {
                            self.activity(ui, p)
                        }
                    });
                });
        }
        ScrollArea::vertical()
            .id_salt(("speech", &self.focus))
            .show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(860.));
                if !self.connected {
                    ui.colored_label(
                        p.stages[2],
                        "Connection lost. Activity below is the last received state.",
                    );
                }
                let mut count = 0;
                for voice in &self.live.speech {
                    if !self.focus.is_empty() && voice.agent != self.focus {
                        continue;
                    }
                    count += 1;
                    let running = self.connected
                        && items(&self.runtime, "runs")
                            .iter()
                            .any(|r| r["id"] == voice.run);
                    let writing = voice.draft && running;
                    ui.add_space(8.);
                    ui.horizontal_wrapped(|ui| {
                        handoff::emblem(ui, p, &self.crew, &voice.agent, 39.);
                        ui.label(
                            T::new(format!("@{}", voice.agent))
                                .color(self.crew.look(&voice.agent).hue(p.light))
                                .strong()
                                .size(19.),
                        );
                        let tag = if voice.sealed {
                            "Sealed position"
                        } else if writing {
                            "Writing"
                        } else if voice.draft {
                            "Draft"
                        } else {
                            "Last response"
                        };
                        ui.label(T::new(tag).color(p.quiet));
                        if !voice.sealed
                            && let Some(card) = items(&self.runtime, "runs")
                                .iter()
                                .find(|r| r["id"] == voice.run)
                                .and_then(|r| self.board.all.get(field(r, "task_id")))
                        {
                            ui.label(T::new(field(&card.data, "title")).color(p.quiet));
                        }
                    });
                    if voice.sealed {
                        ui.colored_label(
                            p.quiet,
                            "Content stays private until the decision is revealed.",
                        );
                    } else {
                        let n = voice
                            .text
                            .ceil_char_boundary(voice.text.len().saturating_sub(2800));
                        if n > 0 || voice.shortened {
                            ui.colored_label(p.quiet, "Latest excerpt");
                        }
                        ui.label(T::new(&voice.text[n..]).size(16.));
                        if n > 0 {
                            ui.collapsing("Earlier in this response", |ui| {
                                ui.label(&voice.text[..n]);
                            });
                        }
                    }
                    ui.add_space(8.);
                    ui.separator();
                }
                if count == 0 {
                    ui.label("No speech received for this selection.");
                }
                if !split {
                    ui.add_space(12.);
                    if self.native {
                        let work = self.session_tape(ui, p);
                            self.follow_work(work);
                        if !self.live.tools.is_empty() {
                            ui.heading("Tool activity");
                            self.activity(ui, p);
                        }
                    } else {
                        ui.heading("Tool activity");
                        self.activity(ui, p);
                    }
                }
            });
    }
    /// What to watch on Live, and how.
    fn live_tools(&mut self, ui: &mut egui::Ui) {
        let agents = self.runtime["agents"].as_object();
        ui.horizontal_wrapped(|ui| {
            ui.label(design::title("Live", 25.));
            if self.native && ui.button("Pop out").clicked() {
                self.resources.mini = true;
            }
            ui.add_space(10.);
            if ui.add(design::toggle(!self.transcript, "Stage")).clicked() {
                self.transcript = false;
            }
            if ui.add(design::toggle(self.transcript, "Transcript")).clicked() {
                self.transcript = true;
                self.still = None;
            }
            if !self.transcript {
                if ui
                    .button(if self.still.is_some() {
                        "Catch up"
                    } else {
                        "Pause view"
                    })
                    .clicked()
                {
                    self.still = if self.still.is_some() {
                        None
                    } else {
                        Some(self.live.clone())
                    };
                }
                ui.checkbox(&mut self.reduced, "Reduce motion");
            }
            ui.separator();
            if ui
                .add(design::toggle(self.focus.is_empty(), "Everyone"))
                .clicked()
            {
                self.focus.clear();
            }
            let current = if self.focus.is_empty() {
                "Filter agents".to_owned()
            } else {
                format!("@{}", self.focus)
            };
            let mut list = |ui: &mut egui::Ui| {
                for (name, agent) in agents.into_iter().flatten() {
                    if agent["archived"] == true {
                        continue;
                    }
                    let label = format!("@{name}");
                    if ui.add(design::toggle(self.focus == *name, label)).clicked() {
                        self.focus = name.to_string();
                    }
                }
            };
            if agents.is_some_and(|a| a.len() > 3) {
                egui::ComboBox::from_id_salt("live-members")
                    .selected_text(current)
                    .show_ui(ui, list);
            } else {
                list(ui);
            }
        });
    }
    pub(super) fn activity(&self, ui: &mut egui::Ui, p: Paint) {
        let mut count = 0;
        for op in &self.still.as_ref().unwrap_or(&self.live).tools {
            if !self.focus.is_empty() && self.focus != field(op, "agent") {
                continue;
            }
            count += 1;
            let name = field(op, "agent");
            let state = field(op, "status");
            let scene = self.still.as_ref().unwrap_or(&self.live);
            let sealed = scene
                .people
                .get(name)
                .is_some_and(|a| a["activity"] == "working on a team decision");
            let label = if sealed {
                "Working on a team decision"
            } else if !field(op, "label").is_empty() {
                field(op, "label")
            } else {
                field(op, "tool")
            };
            ui.horizontal_wrapped(|ui| {
                handoff::emblem(ui, p, &self.crew, name, 27.);
                ui.label(T::new(format!("@{name}")).color(self.crew.look(name).hue(p.light)));
                ui.label(T::new(state).color(
                    if state.contains("approval") || state.contains("fail") {
                        p.stages[2]
                    } else {
                        p.quiet
                    },
                ));
            });
            if !label.is_empty() {
                ui.label(label);
            }
            if !sealed && let Some(task) = self.board.all.get(field(op, "task_id")) {
                secondary(ui, field(&task.data, "title"), p.quiet);
            }
            ui.separator();
        }
        if count == 0 {
            ui.colored_label(p.quiet, "No tool events in this session.");
        }
    }
}
