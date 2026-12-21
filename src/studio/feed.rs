use super::board_view::secondary;
use super::*;
use egui::{ScrollArea, TextEdit};

fn complete_address(ui: &mut egui::Ui, edit: &egui::Response, message: &mut String, agents: &V) {
    if !edit.has_focus() && !ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
        return;
    }
    let Some(mut state) = TextEdit::load_state(ui.ctx(), edit.id) else { return };
    let Some(cursor) = state.cursor.char_range().filter(|r| r.is_empty()) else { return };
    let Some((span, typed)) = crate::mentions::fragment(message, cursor.primary.index) else { return };
    let prefix = typed.to_ascii_lowercase();
    let names: Vec<_> = crate::mentions::choices(agents).into_iter()
        .filter(|n| n.starts_with(&prefix) && *n != prefix)
        .collect();
    let Some(first) = names.first() else { return };
    let mut selected = (edit.has_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)))
        .then_some(*first);
    egui::Area::new(edit.id.with("mentions"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::LEFT_BOTTOM)
        .fixed_pos(edit.rect.left_top())
        .show(ui.ctx(), |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(edit.rect.width());
                ui.horizontal_wrapped(|ui| {
                    for name in names {
                        if ui.button(format!("@{name}")).clicked() {
                            selected = Some(name);
                        }
                    }
                });
            });
        });
    if let Some(name) = selected {
        let space = if span.end == message.len() { " " } else { "" };
        let replacement = format!("@{name}{space}");
        let index = message[..span.start].chars().count() + replacement.chars().count();
        message.replace_range(span, &replacement);
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(index))));
        state.store(ui.ctx(), edit.id);
        edit.request_focus();
    }
}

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
        let agents = self.runtime["agents"].as_object();
        ui.horizontal_wrapped(|ui| {
            ui.label(T::new("Live").size(25.).strong());
            if self.native && ui.button("Pop out").clicked() {
                self.resources.mini = true;
            }
            ui.add_space(10.);
            if ui.selectable_label(!self.transcript, "Stage").clicked() {
                self.transcript = false;
            }
            if ui.selectable_label(self.transcript, "Transcript").clicked() {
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
                .selectable_label(self.focus.is_empty(), "Everyone")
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
                    let running = items(&self.runtime, "runs")
                        .iter()
                        .any(|r| r["agent"] == *name);
                    let t = format!(
                        "@{name}    {}",
                        if running {
                            "running"
                        } else {
                            field(agent, "state")
                        }
                    );
                    let label = T::new(t).color(if running { p.focus } else { p.quiet });
                    if ui.selectable_label(self.focus == *name, label).clicked() {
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
        ui.separator();
        let split = split && (self.transcript || ui.available_width() > 1050.);
        if !split && !self.transcript && !self.live.people.is_empty() {
            ui.collapsing(
                if self.native {
                    "Work in progress"
                } else {
                    "Tool activity"
                },
                |ui| {
                    ScrollArea::vertical()
                        .id_salt("tools-narrow")
                        .max_height(147.)
                        .show(ui, |ui| {
                            if self.native {
                                self.session_tape(ui, p);
                                if !self.live.tools.is_empty() {
                                    ui.heading("Tool activity");
                                    self.activity(ui, p);
                                }
                            } else {
                                self.activity(ui, p)
                            }
                        });
                },
            );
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
                            self.session_tape(ui, p);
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
        if !self.transcript && !self.live.people.is_empty() {
            self.stage(ui, p);
            return;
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
                        self.session_tape(ui, p);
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
    fn activity(&self, ui: &mut egui::Ui, p: Paint) {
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

    fn panel_progress(&mut self, ui: &mut egui::Ui, p: Paint, available: bool) {
        let panel = &self.settings["panel"];
        if panel["channel"] != self.channel {
            return;
        }
        let shown = panel["visible"] == true;
        let stage = panel["stage"].as_u64().unwrap_or(4);
        let count = panel["members"].as_u64().unwrap_or(0);
        let left = items(panel, "missing");
        let mut submit = None;
        ui.horizontal_wrapped(|ui| {
            ui.strong("Team decision")
                .on_hover_text(field(panel, "title"));
            for (i, name) in ["Positions", "Critiques", "Proposal", "Votes"]
                .iter()
                .enumerate()
            {
                if i > 0 {
                    ui.small("›");
                }
                if stage == i as u64 {
                    ui.colored_label(p.high(), *name);
                } else {
                    ui.weak(*name);
                }
            }
            ui.separator();
            if !shown {
                if left.is_empty() {
                    if ui
                        .add_enabled(available, Button::new("Reveal answers"))
                        .clicked()
                    {
                        submit = Some("panel_reveal");
                    }
                } else {
                    ui.label(format!(
                        "Waiting for {}",
                        left.iter()
                            .filter_map(V::as_str)
                            .map(|v| format!("@{v}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
            } else if stage < 3 {
                let next = match stage {
                    0 => format!("Request critiques ({count} turns)"),
                    1 => format!("Ask @{} to propose (1 turn)", field(panel, "lead")),
                    _ => format!("Request votes ({count} turns)"),
                };
                if ui.add_enabled(available, Button::new(next)).clicked() {
                    submit = Some("panel_next");
                }
            }
            if self.desk.end_round {
                if ui
                    .add_enabled(available, Button::new("End and reveal partial answers"))
                    .clicked()
                {
                    submit = Some("panel_end");
                }
                if ui.button("Keep open").clicked() {
                    self.desk.end_round = false;
                }
            } else if ui
                .add_enabled(
                    available && self.desk.verdict.is_empty(),
                    Button::new("End discussion"),
                )
                .clicked()
            {
                self.desk.end_round = true;
            }
        });
        if stage == 3 && shown {
            ui.strong(field(panel, "votes")).on_hover_text(
                "Recorded votes. Check the evidence and any unresolved objections before deciding.",
            );
            ui.horizontal_wrapped(|ui| {
                let cap = ui.label("Your decision");
                ui.add(
                    TextEdit::singleline(&mut self.desk.verdict)
                        .desired_width(360.)
                        .hint_text("Explain what you chose and why"),
                )
                .labelled_by(cap.id);
                if ui
                    .add_enabled(
                        available && !self.desk.verdict.trim().is_empty(),
                        Button::new("Record decision"),
                    )
                    .clicked()
                {
                    submit = Some("panel_save");
                }
            });
        }
        ui.separator();
        if let Some(op) = submit {
            self.control(op,"",json!({"id":panel["id"],"stage":stage,"text":if op=="panel_save"{self.desk.verdict.trim()}else{""}}));
        }
    }

    pub(super) fn chat_view(&mut self, ui: &mut egui::Ui, p: Paint) {
        let native = self.native;
        let mut chosen = self.channel.clone();
        let mut restore = None;
        let editing = self.desk.chat_editor;
        let ready = self.available() && !self.dictating() && editing == 0;
        let mut archive = false;
        let mut show_search = false;
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
            self.find_chat = true;
            show_search = true;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(design::title(
                if self.hosted { "Chat" } else { "Journal" },
                25.,
            ));
            if self.hosted {
                let sessions = items(&self.settings, "sessions");
                let title = sessions
                    .iter()
                    .find(|s| s["id"] == self.channel)
                    .map(|s| field(s, "title"))
                    .unwrap_or("Choose a chat");
                ui.add_enabled_ui(ready && (native || self.message.is_empty()), |ui| {
                    egui::ComboBox::from_id_salt("channel")
                        .selected_text(title)
                        .width(180.)
                        .show_ui(ui, |ui| {
                            for row in sessions {
                                let id = field(row, "id");
                                let label = field(row, "title");
                                let label = if self.conversations.get(id).is_some_and(|d| {
                                    !d.message.is_empty() || !d.attachment.is_null()
                                }) {
                                    format!("{label} · Draft")
                                } else {
                                    label.into()
                                };
                                ui.selectable_value(&mut chosen, id.into(), label);
                            }
                        });
                });
            }
            if native && editing == 0 {
                if ui
                    .add_enabled(ready, Button::new("+ New chat").fill(p.layer()))
                    .clicked()
                {
                    self.desk.chat_editor = 1;
                }
                let pending = items(&self.runtime, "jobs")
                    .iter()
                    .filter(|j| j["chat"] == 1);
                let count = pending.clone().count();
                if count > 0 {
                    let label = if pending
                        .clone()
                        .any(|j| !matches!(field(j, "state"), "queued" | "running"))
                    {
                        "Interrupted"
                    } else if self.runtime["paused"] == true {
                        "Paused"
                    } else if self.runtime["link"]["used"].is_null() {
                        "Connect team"
                    } else {
                        "Pending"
                    };
                    if ui
                        .button(format!("{label} · {count}"))
                        .on_hover_text("Open the team queue")
                        .clicked()
                    {
                        self.page = Page::Rooms;
                        self.admin.tab = 4;
                    }
                }
            }
            if ui
                .selectable_label(self.find_chat || !self.chat_query.is_empty(), "Find")
                .on_hover_text("Ctrl+F")
                .clicked()
            {
                self.find_chat = !self.find_chat;
                show_search = self.find_chat;
                if !self.find_chat {
                    self.chat_query.clear();
                    self.chat_filter.clear();
                }
            }
            if native {
                ui.menu_button("More", |ui| {
                    if ui.button("Attachments").clicked() {
                        self.resources.drawer = true;
                        self.resources.tab = 0;
                        ui.close();
                    }
                    if ui.button("Shared browser").clicked() {
                        self.resources.drawer = true;
                        self.resources.tab = 3;
                        ui.close();
                    }
                    if ui.button("Web research").clicked() {
                        self.resources.drawer = true;
                        self.resources.tab = 2;
                        ui.close();
                    }
                    if self.channel != "general" {
                        ui.separator();
                        if ui.add_enabled(ready, Button::new("Rename chat")).clicked() {
                            self.desk.chat_editor = 2;
                            self.desk.channel = items(&self.settings, "sessions")
                                .iter()
                                .find(|s| s["id"] == self.channel)
                                .map(|s| field(s, "title"))
                                .unwrap_or_default()
                                .to_owned();
                            ui.close();
                        }
                        if ui
                            .add_enabled(ready, Button::new("Close chat"))
                            .on_hover_text("Keep messages and drafts")
                            .clicked()
                        {
                            archive = true;
                            ui.close();
                        }
                    }
                    let closed = items(&self.settings, "closed_chats");
                    if !closed.is_empty() {
                        ui.separator();
                        for c in closed {
                            if ui
                                .add_enabled(
                                    ready,
                                    Button::new(format!("Reopen {}", field(c, "title"))),
                                )
                                .clicked()
                            {
                                restore = Some(c["id"].clone());
                                ui.close();
                            }
                        }
                    }
                });
            } else if !self.hosted && ui.button("History").clicked() {
                self.show_history = true;
            }
        });
        if archive {
            self.control("archive_chat", "", json!({"name":self.channel}));
        }
        if let Some(id) = restore {
            self.control("restore_chat", "", json!({"name":id}));
        }
        if editing != 0 && native {
            let can = self.available();
            ui.horizontal_wrapped(|ui| {
                let cap = ui.label("Chat name");
                let edit = ui
                    .add(TextEdit::singleline(&mut self.desk.channel).desired_width(240.))
                    .labelled_by(cap.id);
                let save = can && !self.desk.channel.trim().is_empty();
                if ui
                    .add_enabled(
                        save,
                        Button::new(if editing == 1 {
                            "Create chat"
                        } else {
                            "Save name"
                        }),
                    )
                    .clicked()
                    || save && edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
                {
                    if editing == 1 {
                        self.control("channel", "", json!({"name":self.desk.channel.trim()}));
                    } else {
                        self.control(
                            "rename_chat",
                            "",
                            json!({"name":self.channel,"title":self.desk.channel.trim()}),
                        );
                    }
                }
                if ui.button("Cancel").clicked() {
                    self.desk.channel.clear();
                    self.desk.chat_editor = 0;
                }
            });
        }
        if chosen != self.channel {
            if native {
                self.control("use_channel", "", json!({"name":chosen}));
            } else {
                self.channel = chosen;
                self.scroll_to_end = true;
            }
        }
        if self.find_chat || !self.chat_query.is_empty() {
            ui.horizontal_wrapped(|ui| {
                let search = ui.add(
                    TextEdit::singleline(&mut self.chat_query)
                        .desired_width(240.)
                        .hint_text("Sender or message"),
                );
                if show_search {
                    search.request_focus();
                }
                if search.changed() {
                    self.chat_filter = self.chat_query.trim().to_lowercase();
                }
                if ui.small_button("Clear").clicked()
                    || search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    self.chat_query.clear();
                    self.chat_filter.clear();
                    self.find_chat = false;
                }
            });
        }
        ui.add_space(8.);
        let available = self.available()
            && (!self.hosted
                || (!self.channel.is_empty()
                    && self.settings["project_id"] == self.board.project
                    && items(&self.settings, "sessions")
                        .iter()
                        .any(|s| s["id"] == self.channel)));
        if self.native && self.settings["panel"].is_object() {
            self.panel_progress(ui, p, available);
        }
        egui::TopBottomPanel::bottom("compose-message")
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(p.surface())
                    .stroke((1., p.line))
                    .corner_radius(14.)
                    .inner_margin(16),
            )
            .show_inside(ui, |ui| {
                if self.native{
                    ui.horizontal_wrapped(|ui|{

                        let manager=self.runtime["responders"]["lead"].as_str().map(|n|format!("Ask @{n}")).unwrap_or_else(||"Ask manager".to_owned());
                        for (id,label) in [(1,manager.as_str()),(2,"Ask team"),(3,"Team decision"),(0,"Just post")]{
                            if ui.add_enabled(!self.pending && (id!=3||self.settings["panel"].is_null()),Button::selectable(self.desk.route==id,label)).clicked(){
                                if id==0{self.desk.quote=None;}
                                self.desk.route=id;
                            }
                        }
                        if self.desk.route==3{
ui.checkbox(&mut self.desk.manual_rounds,"Pause between rounds");
                        }

                        if let Some(n)=self.desk.quote{
                            ui.colored_label(p.high(),format!("Context  #{n}"));
                            if ui.small_button("Remove quote").clicked(){self.desk.quote=None;}
                        }
                    });
                }
                if self.native{self.attachment_controls(ui,p);}
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - if self.native{226.}else{168.}).max(150.);
                    let hint = if self.native{"Message or @mention"}else if self.hosted {
                        "Message this room. Mentions can wake teammates."
                    } else {
                        "Save a local note about this workspace"
                    };
                    let caption = ui.small(if self.hosted { "Message" } else { "Note" });
                    let editor = ui.make_persistent_id(("message", &self.channel));
                    let return_focus = editor.with("after-send");
                    // The pointer release on Send can surrender editor focus later
                    // in that same pass. Restore it before processing the next input.
                    if ui.data_mut(|data| data.remove_temp::<bool>(return_focus)) == Some(true)
                        && !ui.input(|i| i.pointer.any_pressed())
                    {
                        ui.memory_mut(|m| m.request_focus(editor));
                    }
                    let edit = ScrollArea::vertical()
                        .id_salt(("compose", &self.channel))
                        .max_width(width)
                        .max_height((ui.ctx().content_rect().height() * 0.2).max(72.))
                        .show(ui, |ui| {
                            ui.add_enabled(
                                !self.locked && (self.native || !self.pending),
                                TextEdit::multiline(&mut self.message)
                                    .id(editor)
                                    .return_key(egui::KeyboardShortcut::new(
                                        if self.native { egui::Modifiers::SHIFT } else { egui::Modifiers::NONE },
                                        egui::Key::Enter,
                                    ))
                                    .desired_width(width)
                                    .desired_rows(3)
                                    .hint_text(hint),
                            )
                        }).inner.labelled_by(caption.id);
                    #[cfg(windows)]
                    if self.native && ui.add_enabled(!self.pending && !self.locked,Button::new(if self.dictating(){"Stop mic"}else{"Voice"})).on_hover_text("Type by voice on this PC").clicked(){
                        edit.request_focus();
                        if self.dictating(){self.voice.cancel();}else{self.voice.show=true;}
                    }
                    let addresses = if self.native {
                        complete_address(ui, &edit, &mut self.message, &self.runtime["agents"]);
                        crate::mentions::addresses(&self.runtime["agents"], &self.message, ["", "manager", "all", "all"][self.desk.route])
                    } else { Vec::new() };
                    let address = addresses.first().copied().unwrap_or_default();
                    let broadcast=address=="all";
                    let roster:Vec<_>=self.runtime["agents"].as_object().into_iter().filter(|_|broadcast)
                        .flat_map(|a|a.iter()).filter(|(_,a)|a["paused"]==false).map(|(n,_)|n.as_str()).collect();
                    let quote=self.desk.quote;
                    let panel=self.native&&self.desk.route==3;
                    let ready=available&&!self.dictating()&&(!panel||broadcast&&roster.len()>=2)&&(!self.resources.share||!address.is_empty())&&!self.message.trim().is_empty() && (!broadcast||!roster.is_empty()) && (quote.is_none()||!address.is_empty());
                    let caption=if panel{format!("Start · {} agents",roster.len())}else if addresses.len()>1{format!("Ask {} agents",addresses.len())}else if broadcast&&roster.len()!=1{format!("Ask {} agents",roster.len())}else if !address.is_empty()&&address!="manager"&&!broadcast{format!("Ask @{address}")}else if !address.is_empty(){"Ask".into()}else if self.hosted{"Send".into()}else{"Save".into()};
                    let enter = edit.has_focus()
                        && ui.input_mut(|i| {
                            i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)
                                || (self.native && !i.modifiers.shift && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
                        });
                    if ui
                        .add_enabled(
                            ready,
                            Button::new(
                                design::title(&caption,15.)
                                    .color(p.base),
                            )
                            .min_size(egui::vec2(83., 35.))
                            .fill(p.accent()),
                        )
                        .clicked()
                        || ready && enter
                    {
                        if self.hosted
                            && self
                                .message
                                .split_whitespace()
                                .next()
                                .is_some_and(|v| v.eq_ignore_ascii_case("/clear"))
                        {
                            self.error = if self.native {
                                "Close a named chat to keep its history, or start a new one."
                            } else {
                                "Clear history from the managed room."
                            }
                            .into();
                        } else {
                            let packet=if self.native{
                                let mut packet=json!({"action":"message","update":self.message,"route":address,"panel":panel,"automatic":panel&&!self.desk.manual_rounds,"run":!address.is_empty(),"confirmed_team":roster,"quote":quote});
                                if self.resources.draft.is_object(){
                                    packet["attachment"]=self.resources.draft.clone();
                                    packet["attachment"]["include"]=json!(self.resources.share);
                                }
                                packet
                            }else{json!({"action":"message","update":self.message})};
                            self.change(packet);
                            edit.request_focus();
                            if ui.input(|i| i.pointer.any_released()) {
                                ui.data_mut(|data| data.insert_temp(return_focus, true));
                                ui.ctx().request_repaint();
                            }
                        }
                    }
                });
            });
        if self.native && (!self.history_page.is_null() || self.settings["earlier"] == true) {
            ui.horizontal(|ui| {
                let paging = !self.history_page.is_null();
                let earlier = if paging {
                    self.history_page["earlier"] == true
                } else {
                    self.settings["earlier"] == true
                };
                if earlier && ui.add_enabled(available, Button::new("Earlier")).clicked() {
                    let first = if paging {
                        items(&self.history_page, "messages").first()
                    } else {
                        self.live
                            .messages
                            .iter()
                            .find(|m| m["channel"] == self.channel)
                    };
                    let before = first.and_then(|m| m["id"].as_i64()).unwrap_or(i64::MAX);
                    self.resource(
                        "page_messages",
                        json!({"channel":self.channel,"before":before}),
                    );
                }
                if paging
                    && self.history_page["newer"] == true
                    && ui.add_enabled(available, Button::new("Newer")).clicked()
                    && let Some(last) = items(&self.history_page, "messages").last()
                {
                    self.resource(
                        "page_messages",
                        json!({"channel":self.channel,"after":last["id"]}),
                    );
                }
                if paging
                    && ui
                        .add_enabled(!self.pending, Button::new("Latest"))
                        .clicked()
                {
                    self.history_page = V::Null;
                    self.scroll_to_end = true;
                }
            });
        }
        let range = if self.scroll_to_end {
            self.scroll_to_end = false;
            Some(egui::Align::BOTTOM)
        } else {
            None
        };
        ScrollArea::vertical()
            .id_salt(("chat", &self.channel, items(&self.history_page,"messages").first().and_then(|m|m["id"].as_i64())))
            .stick_to_bottom(self.history_page.is_null())
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(1040.));
                let can_create=self.available()&&!self.busy();
                let can_quote=self.available();
                let mut shown=false;
                let mut open_file=None;
                let mut load_post=None;
                let mut fold=None;
                let mut message=|actor:&str,preview:&str,id:Option<i64>,more:bool|{
                    let expanded=id.and_then(|key|self.expanded_posts.get(&key));
                    let body=expanded.map_or(preview,String::as_str);
                    let partial=more&&expanded.is_none();
                    if !self.chat_filter.is_empty()&&!actor.to_lowercase().contains(&self.chat_filter)&&!body.to_lowercase().contains(&self.chat_filter){return;}
                    shown=true;
                    let color=if matches!(actor,"user"|"you"|""){p.focus}else{self.crew.look(actor).hue(p.light)};
                    ui.add_space(5.);
                    Frame::new().fill(p.surface()).stroke((1.,p.line)).corner_radius(13.).inner_margin(15).show(ui,|ui|{
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui|{
                            handoff::emblem(ui,p,&self.crew,actor,34.);
                            ui.label(design::title(if actor=="user"{"You"}else{actor},16.).color(color));
                            if let Some(key)=id{ui.colored_label(p.quiet,format!("#{key}"));}
                            ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                                if ui.add_enabled(can_create&&!body.trim().is_empty(),Button::new("Draft task")).on_hover_text("Copy into a draft. Review the text before creating a task.").clicked(){
                                    if partial {load_post=Some((id,"task"));}else{
                                    self.modal_project=self.board.project.clone();
                                    self.draft=Draft{title:body.lines().find(|s|!s.trim().is_empty()).unwrap_or_default().trim().chars().take(80).collect(),details:body.to_owned(),..Default::default()};
                                    self.creating=true;}
                                }
                                if self.native && let Some(n)=id && ui.add_enabled(can_quote,Button::selectable(self.desk.quote==Some(n),format!("Quote #{n}"))).on_hover_text("Include exactly this message in your next question").clicked(){
                                    self.desk.quote=Some(n);
                                    if self.desk.route==0{ self.desk.route=1; }
                                }
                                if ui.button("Copy").clicked(){if partial{load_post=Some((id,"copy"));}else{ui.ctx().copy_text(body.to_owned());}}
                            });
                        });
                        ui.add_space(4.);
                        ui.label(T::new(body).size(16.));
                        if more && ui.link(if partial{"Show full message"}else{"Collapse"}).clicked(){
                            if partial {load_post=Some((id,"expand"));} else {fold=id;}
                        }
                        if let Some(n)=id && let Ok(index)=items(&self.settings,"materials").binary_search_by(|m|n.cmp(&m["post"].as_i64().unwrap_or_default())){
                            let file=&items(&self.settings,"materials")[index];
                            let caption=format!("{}    ·    {} B    ·    {} notes",field(file,"name"),file["size"],file["notes"]);
                            if ui.add_enabled(can_quote&&self.resources.note.is_empty(),Button::new(caption)).clicked(){open_file=Some(n);}
                        }
                    });
                };
                if !self.history_page.is_null(){
                    for m in items(&self.history_page,"messages"){
                        message(field(m,"sender"),field(m,"text"),m["id"].as_i64(),m["more"]==1);
                    }
                }else if self.hosted {
                    for m in self.live.messages.iter().filter(|m|m["channel"]==self.channel){
                        message(field(m,"sender"),field(m,"text"),if self.native{m["id"].as_i64()}else{None},m["more"]==1);
                    }
                }else{
                    for entry in self.board.history.iter().rev().filter(|v|v["kind"]=="message"){
                        message(field(entry,"actor"),field(entry,"body"),entry["id"].as_i64(),false);
                    }
                }
                if let Some((Some(n),action))=load_post{self.resource("message",json!({"post":n,"channel":self.channel,"action":action}));}
                if let Some(id)=fold{self.expanded_posts.remove(&id);}
                if let Some(n)=open_file{self.resource("open",json!({"post":n}));}
                if !shown{
                    ui.vertical_centered(|ui|{
                        ui.add_space((ui.available_height()*0.28).max(8.));
                        let (r,_)=ui.allocate_exact_size(egui::vec2(180.,82.),egui::Sense::hover());
                        for i in [0,2,1]{
                            let center=r.center()+egui::vec2((i as f32-1.)*55.,if i==1{-6.}else{8.});
                            design::glow(ui.painter(),center,60.,p.crew(i),68);
                            design::portrait(ui.painter(),self.cast.frame(0),center,69.,i);
                        }
                        ui.label(design::title(if !self.chat_filter.is_empty(){"No matches on this page"}else if self.hosted{"Start a conversation"}else{"Save an idea for the team"},20.));

                    });
                }
                if let Some(anchor) = range {
                    ui.scroll_to_cursor(Some(anchor));
                }
            });
    }
}
