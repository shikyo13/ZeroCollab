//! Chat: the list of chats and teammates, the conversation, and the message
//! being written. Each look draws the messages its own way.
use super::{
    dashboard::sentence,
    design::{block, hit},
    looks::Press,
    pace::unix_now,
    *,
};
use crate::workspace::room::start::Missing;
use egui::{ScrollArea, TextEdit, vec2};

/// Page width at which chats and teammates get a column of their own.
const LISTED: f32 = 900.;
const LIST: f32 = 246.;
/// Why another chat cannot open while one is being written to or renamed.
pub const SWITCH_LATER: &str = "Finish the current action before switching chats.";
/// Height of a chat's key, and of a teammate's.
const ROOM: f32 = 42.;
const MATE: f32 = 46.;
/// Height of either as a card of the comic.
const CARD: f32 = 57.;

fn complete_address(ui: &mut egui::Ui, edit: &egui::Response, message: &mut String, agents: &V) {
    if !edit.has_focus() && !ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
        return;
    }
    let Some(mut state) = TextEdit::load_state(ui.ctx(), edit.id) else {
        return;
    };
    let Some(cursor) = state.cursor.char_range().filter(|r| r.is_empty()) else {
        return;
    };
    let Some((span, typed)) = crate::mentions::fragment(message, cursor.primary.index) else {
        return;
    };
    let prefix = typed.to_ascii_lowercase();
    let names: Vec<_> = crate::mentions::choices(agents)
        .into_iter()
        .filter(|n| n.starts_with(&prefix) && *n != prefix)
        .collect();
    let Some(first) = names.first() else { return };
    let mut selected = (edit.has_focus()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)))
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
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(
                egui::text::CCursor::new(index),
            )));
        state.store(ui.ctx(), edit.id);
        edit.request_focus();
    }
}

/// Lines of an empty message field, and the least room for them with the
/// border around it.
const LINES: usize = 2;
const FIELD: f32 = 74.;
/// Least room kept for the keys beside the field, and its least width.
const KEYS: f32 = 110.;
const NARROWEST: f32 = 100.;
/// Letters of a name shown on the send key.
const NAME: usize = 14;
/// Height of one line, and the window height below which the field starts
/// with a single one.
const LINE: f32 = 20.;
const SHORT: f32 = 560.;
/// The route that starts a team decision.
const DECISION: usize = 3;
/// Where a field remembers to take focus back after sending.
fn after_send(editor: egui::Id) -> egui::Id {
    editor.with("after-send")
}
/// Lets the messages drawn since `from` move up by the `height` that new ones
/// take: in one glide in the comic, line by line out of the console's printer.
fn make_room(g: &egui::Painter, from: egui::layers::ShapeIdx, height: f32, since: f32, p: Paint) {
    /// Seconds of a glide.
    const GLIDE: f32 = 0.25;
    /// Seconds the printer takes for a line, a line's height, and the longest
    /// it may take for everything.
    const LINE: f32 = 0.05;
    const FEED: f32 = 18.;
    const MOST: f32 = 0.7;
    let lines = (height / FEED).ceil().max(1.);
    let each = LINE.min(MOST / lines);
    let length = if p.comic() { GLIDE } else { lines * each };
    // The page scrolls to its new end one frame after the message is added.
    if !motion::runs(g.ctx(), since, length) || since == 0. {
        return;
    }
    let left = if p.comic() {
        height * (1. - motion::ease_out(since / GLIDE))
    } else {
        (height - (since / each).floor() * FEED).max(0.)
    };
    motion::lower(g, from, left);
}
/// One message, ready to draw.
pub struct Post<'a> {
    pub who: &'a str,
    pub mine: bool,
    pub look: Option<crew::Look>,
    pub text: &'a str,
    pub id: Option<i64>,
    pub age: String,
    /// The rest of a long message: not loaded, or shown in full.
    pub more: Option<Rest>,
    /// An attached file, with its size and notes.
    pub file: Option<String>,
    pub quoted: bool,
    pub can_quote: bool,
    pub can_task: bool,
    pub can_open: bool,
    /// Seconds since it came in, while it still arrives.
    pub fresh: Option<f32>,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Rest {
    Hidden,
    Shown,
}
/// What was pressed on a message.
#[derive(Clone, Copy, PartialEq)]
pub enum Tap {
    Copy,
    Quote,
    Task,
    Expand,
    Fold,
    File,
}
/// An agent answering in chat right now.
pub struct Typing {
    pub who: String,
    pub look: crew::Look,
    pub status: String,
}
impl Post<'_> {
    pub fn name(&self) -> String {
        if self.mine {
            "You".into()
        } else {
            sentence(self.who)
        }
    }
    /// The controls under a message, as plain words.
    pub fn controls(&self, ui: &mut egui::Ui, quiet: C) -> Option<Tap> {
        let mut tap = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 14.;
            ui.spacing_mut().button_padding = vec2(0., 2.);
            let mut word = |ui: &mut egui::Ui, on: bool, name: &str, about: &str, act: Tap| {
                let text = T::new(name).size(13.).color(quiet);
                let button = Button::new(text).frame(false);
                if ui.add_enabled(on, button).on_hover_text(about).clicked() {
                    tap = Some(act);
                }
            };
            match self.more {
                Some(Rest::Hidden) => word(ui, true, "Show full message", "", Tap::Expand),
                Some(Rest::Shown) => word(ui, true, "Collapse", "", Tap::Fold),
                None => {}
            }
            word(ui, true, "Copy", "Copy the original text", Tap::Copy);
            if let Some(n) = self.id.filter(|_| self.can_quote || self.quoted) {
                let name = format!("Quote #{n}");
                let about = "Include exactly this message in your next question";
                word(ui, self.can_quote, &name, about, Tap::Quote);
            }
            let about = "Copy into a draft. Review the text before creating a task.";
            word(ui, self.can_task, "Draft task", about, Tap::Task);
            if let Some(file) = &self.file {
                word(ui, self.can_open, file, "Open this attachment", Tap::File);
            }
        });
        tap
    }
}

impl Studio {
    pub(super) fn chat_view(&mut self, ui: &mut egui::Ui, p: Paint) {
        if !self.native || ui.available_width() < LISTED {
            let ui = &mut design::module(ui, p);
            self.conversation(ui, p, false);
            return;
        }
        egui::SidePanel::left("chat-list")
            .resizable(false)
            .exact_width(LIST)
            .frame(Frame::new().inner_margin(Margin {
                right: 14,
                ..Default::default()
            }))
            .show_separator_line(false)
            .show_inside(ui, |ui| {
                let ui = &mut console::inset(ui, p);
                ScrollArea::vertical()
                    .id_salt("chat-list")
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.chat_list(ui, p));
            });
        let ui = &mut design::module(ui, p);
        self.conversation(ui, p, true);
    }
    /// Every open chat, then the teammates to ask and what each is doing.
    fn chat_list(&mut self, ui: &mut egui::Ui, p: Paint) {
        let ready = self.available() && !self.dictating() && self.desk.chat_editor == 0;
        ui.add_space(4.);
        if p.comic() {
            ui.label(design::page_title(p, "Chat", 20.));
        } else {
            ui.label(design::title("Chats", 20.));
        }
        ui.spacing_mut().item_spacing.y = 7.;
        let mut chosen = None;
        for row in items(&self.settings, "sessions") {
            let id = field(row, "id");
            let r = if p.comic() {
                block(ui, CARD)
            } else {
                block(ui, ROOM).shrink2(vec2(2., 1.))
            };
            let res = hit(
                ui,
                r,
                &format!("Open chat {}", field(row, "title")),
                ("chat", id),
            );
            let here = id == self.channel;
            let draft = self
                .conversations
                .get(id)
                .is_some_and(|d| !d.message.is_empty() || !d.attachment.is_null());
            let g = ui.painter();
            let press = press(&res, here);
            let (title, note) = (field(row, "title"), if draft { "Draft" } else { "" });
            if p.comic() {
                comic::chat::room(g, r, press, title, note, p);
            } else {
                console::chat::room(g, r, press, title, note, p);
            }
            if res.clicked() && !here {
                chosen = Some(id.to_owned());
            }
        }
        if ui.add_enabled(ready, Button::new("+ New chat")).clicked() {
            self.desk.chat_editor = 1;
        }
        ui.add_space(12.);
        let team = self.members();
        if !team.is_empty() {
            ui.label(design::title("Ask", 20.));
        }
        let mut asked = None;
        for (i, m) in team.iter().enumerate() {
            let r = if p.comic() {
                block(ui, CARD)
            } else {
                block(ui, MATE).shrink2(vec2(2., 1.))
            };
            let about = format!("Address @{} in your message", m.name);
            let res = hit(ui, r, &about, ("mate", i)).on_hover_text(&about);
            let g = ui.painter();
            let press = press(&res, false);
            if p.comic() {
                comic::chat::mate(g, r, press, m, p);
            } else {
                console::chat::mate(g, r, press, m, p);
            }
            if res.clicked() {
                asked = Some(m.name.clone());
            }
        }
        if let Some(name) = asked {
            let call = format!("@{name}");
            if !self.message.split_whitespace().any(|w| w == call) {
                self.message = format!("{call} {}", self.message.trim_start());
            }
            let editor = self.chat_editor_id();
            ui.memory_mut(|m| m.request_focus(editor));
        }
        if let Some(id) = chosen {
            if self.dictating() || self.desk.chat_editor != 0 {
                self.error = SWITCH_LATER.into();
            } else {
                self.control("use_channel", "", json!({"name":id}));
            }
        }
    }
    fn chat_editor_id(&self) -> egui::Id {
        egui::Id::new(("message", &self.channel))
    }
    fn conversation(&mut self, ui: &mut egui::Ui, p: Paint, listed: bool) {
        let mut show_search = false;
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
            self.find_chat = true;
            show_search = true;
        }
        self.chat_header(ui, p, listed, &mut show_search);
        self.name_chat(ui);
        self.find_in_chat(ui, show_search);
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
        self.write_message(ui, p, available);
        self.page_messages(ui, available);
        self.messages(ui, p);
    }
    /// The chat's name and what can be done with it.
    fn chat_header(&mut self, ui: &mut egui::Ui, p: Paint, listed: bool, show_search: &mut bool) {
        let native = self.native;
        let mut chosen: Option<String> = None;
        let mut restore = None;
        let editing = self.desk.chat_editor;
        let ready = self.available() && !self.dictating() && editing == 0;
        let mut archive = false;
        ui.horizontal_wrapped(|ui| {
            let here = items(&self.settings, "sessions")
                .iter()
                .find(|s| listed && s["id"] == self.channel);
            let name = here.map_or(if self.hosted { "Chat" } else { "Journal" }, |s| {
                field(s, "title")
            });
            // A narrow window names the chat in the list beside it instead.
            if !self.hosted || listed {
                if p.comic() {
                    comic::caption_label(ui, name, &comic::Palette::new(p.look));
                } else {
                    ui.label(design::title(name, 25.));
                }
            }
            if self.hosted && !listed {
                let sessions = items(&self.settings, "sessions");
                let title = sessions
                    .iter()
                    .find(|s| s["id"] == self.channel)
                    .map(|s| field(s, "title"))
                    .unwrap_or("Choose a chat");
                ui.add_enabled_ui(ready && (native || self.message.is_empty()), |ui| {
                    design::dropdown(
                        ui,
                        egui::ComboBox::from_id_salt("channel")
                            .selected_text(title)
                            .width(130.),
                        |ui| {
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
                                if ui.selectable_label(id == self.channel, label).clicked() {
                                    chosen = Some(id.to_owned());
                                }
                            }
                        },
                    );
                });
            }
            if native && editing == 0 {
                if !listed
                    && ui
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
                .add(design::toggle(
                    self.find_chat || !self.chat_query.is_empty(),
                    "Find",
                ))
                .on_hover_text("Ctrl+F")
                .clicked()
            {
                self.find_chat = !self.find_chat;
                *show_search = self.find_chat;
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
        if let Some(chosen) = chosen.filter(|id| *id != self.channel) {
            if native {
                self.control("use_channel", "", json!({"name":chosen}));
            } else {
                self.channel = chosen;
                self.scroll_to_end = true;
            }
        }
    }
    /// The field that names a new chat or renames this one.
    fn name_chat(&mut self, ui: &mut egui::Ui) {
        let editing = self.desk.chat_editor;
        if editing != 0 && self.native {
            let can = self.available();
            design::row(ui, |ui| {
                let cap = ui.label("Chat name");
                let field = TextEdit::singleline(&mut self.desk.channel);
                let edit = design::row_field(ui, 240., field).labelled_by(cap.id);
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
    }
    fn find_in_chat(&mut self, ui: &mut egui::Ui, show_search: bool) {
        if self.find_chat || !self.chat_query.is_empty() {
            design::row(ui, |ui| {
                let field = TextEdit::singleline(&mut self.chat_query);
                let search = design::row_field(ui, 240., field.hint_text("Sender or message"));
                if show_search {
                    search.request_focus();
                }
                if search.changed() {
                    self.chat_filter = self.chat_query.trim().to_lowercase();
                }
                if ui.button("Clear").clicked()
                    || search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    self.chat_query.clear();
                    self.chat_filter.clear();
                    self.find_chat = false;
                }
            });
        }
    }
    /// The message being written and who it goes to.
    fn write_message(&mut self, ui: &mut egui::Ui, p: Paint, available: bool) {
        egui::TopBottomPanel::bottom("compose-message")
            .resizable(false)
            .frame(Frame::new().inner_margin(Margin {
                top: 12,
                ..Default::default()
            }))
            .show_separator_line(false)
            .show_inside(ui, |ui| {
                if p.comic() {
                    let r = ui.max_rect();
                    let ink = comic::Palette::new(p.look).ink;
                    ui.painter().hline(r.x_range(), r.top() - 11., (3., ink));
                }
                if self.native {
                    self.routes(ui, p);
                }
                ui.horizontal(|ui| {
                    // The send key is as wide as the name on it, which is
                    // known once it is laid out. The field gives way to it
                    // in another pass, before the frame is shown.
                    let known = self.chat_editor_id().with("keys");
                    let keys = ui.data(|d| d.get_temp(known)).unwrap_or(KEYS);
                    let edit = self.message_field(ui, keys);
                    let from = ui.min_rect().right();
                    #[cfg(windows)]
                    self.voice_key(ui, &edit);
                    self.send_key(ui, &edit, p, available);
                    let needs = (ui.min_rect().right() - from).ceil().max(KEYS);
                    if needs != keys {
                        ui.data_mut(|d| d.insert_temp(known, needs));
                        ui.ctx()
                            .request_discard("the keys beside the message need other room");
                    }
                });
            });
    }
    /// Whom a message without a name goes to. On an empty team it is a note.
    fn route(&self) -> usize {
        if self.nobody() { 0 } else { self.desk.route }
    }
    /// Who answers the message, and the message it quotes.
    fn routes(&mut self, ui: &mut egui::Ui, p: Paint) {
        let nobody = self.nobody();
        if nobody {
            self.missing_note(ui, p, Missing::Teammate, None);
        }
        let chosen = self.route();
        ui.horizontal_wrapped(|ui| {
            let manager = self.runtime["responders"]["lead"]
                .as_str()
                .map_or("Ask manager".to_owned(), |n| format!("Ask @{n}"));
            let routes = [
                (1, manager.as_str()),
                (2, "Ask team"),
                (DECISION, "Team decision"),
                (0, "Just post"),
            ];
            for (id, label) in routes.into_iter().filter(|(id, _)| *id == 0 || !nobody) {
                let free = id != DECISION || self.settings["panel"].is_null();
                let key = design::toggle(chosen == id, label);
                if ui.add_enabled(!self.pending && free, key).clicked() {
                    if id == 0 {
                        self.desk.quote = None;
                    }
                    self.desk.route = id;
                }
            }
            if chosen == DECISION {
                design::tick(ui, p, &mut self.desk.manual_rounds, "Pause between rounds");
            }
            if let Some(n) = self.desk.quote {
                ui.colored_label(p.high(), format!("Context  #{n}"));
                if ui.button("Remove quote").clicked() {
                    self.desk.quote = None;
                }
            }
            self.attachment_controls(ui, p);
        });
    }
    /// The field for the message, which leaves `keys` free at its right.
    fn message_field(&mut self, ui: &mut egui::Ui, keys: f32) -> egui::Response {
        let width = (ui.available_width() - keys).max(NARROWEST);
        let hint = if self.nobody() {
            "Write a note"
        } else if self.native {
            "Message or @mention"
        } else if self.hosted {
            "Message this room. Mentions can wake teammates."
        } else {
            "Save a local note about this workspace"
        };
        let caption = if self.hosted { "Message" } else { "Note" };
        let editor = self.chat_editor_id();
        // The pointer release on Send can surrender editor focus later
        // in that same pass. Restore it before processing the next input.
        if ui.data_mut(|data| data.remove_temp::<bool>(after_send(editor))) == Some(true)
            && !ui.input(|i| i.pointer.any_pressed())
        {
            ui.memory_mut(|m| m.request_focus(editor));
        }
        let line = if self.native {
            egui::Modifiers::SHIFT
        } else {
            egui::Modifiers::NONE
        };
        let free = !self.locked && (self.native || !self.pending);
        // The panel grows with the message: the field is as tall as its text
        // was in the last frame, up to a share of the window.
        let window = ui.ctx().content_rect().height();
        let (lines, least) = if window < SHORT {
            (1, FIELD - LINE)
        } else {
            (LINES, FIELD)
        };
        let most = (window * 0.2).max(least);
        let grown = editor.with("height");
        let text = ui.data(|d| d.get_temp(grown)).unwrap_or(least);
        let tall = text.clamp(least, most);
        let shown = ScrollArea::vertical()
            .id_salt(("compose", &self.channel))
            .max_width(width)
            .max_height(tall)
            .min_scrolled_height(tall)
            .show(ui, |ui| {
                let field = TextEdit::multiline(&mut self.message)
                    .id(editor)
                    .return_key(egui::KeyboardShortcut::new(line, egui::Key::Enter))
                    .desired_width(width)
                    .desired_rows(lines)
                    .margin(Margin::symmetric(10, 5))
                    .hint_text(hint);
                // The look draws the border around the field, where the scroll
                // area would cut it off.
                Frame::new()
                    .inner_margin(Margin::symmetric(5, 7))
                    .show(ui, |ui| ui.add_enabled(free, field))
                    .inner
            });
        if shown.content_size.y != text {
            ui.data_mut(|d| d.insert_temp(grown, shown.content_size.y));
            ui.ctx().request_repaint();
        }
        let field = shown.inner;
        ui.ctx()
            .accesskit_node_builder(field.id, |node| node.set_label(caption));
        field
    }
    #[cfg(windows)]
    fn voice_key(&mut self, ui: &mut egui::Ui, edit: &egui::Response) {
        if !self.native {
            return;
        }
        let word = if self.dictating() {
            "Stop mic"
        } else {
            "Voice"
        };
        if ui
            .add_enabled(!self.pending && !self.locked, Button::new(word))
            .on_hover_text("Type by voice on this PC")
            .clicked()
        {
            edit.request_focus();
            if self.dictating() {
                self.voice.cancel();
            } else {
                self.voice.show = true;
            }
        }
    }
    /// The send key, which names who will answer.
    fn send_key(&mut self, ui: &mut egui::Ui, edit: &egui::Response, p: Paint, available: bool) {
        let route = self.route();
        let addresses = if self.native {
            complete_address(ui, edit, &mut self.message, &self.runtime["agents"]);
            let standing = ["", "manager", "all", "all"][route];
            crate::mentions::addresses(&self.runtime["agents"], &self.message, standing)
        } else {
            Vec::new()
        };
        let address = addresses.first().copied().unwrap_or_default().to_owned();
        let broadcast = address == "all";
        let roster: Vec<String> = self.runtime["agents"]
            .as_object()
            .into_iter()
            .filter(|_| broadcast)
            .flatten()
            .filter(|(_, a)| a["paused"] == false)
            .map(|(n, _)| n.clone())
            .collect();
        let panel = self.native && route == DECISION;
        let unanswered = address.is_empty();
        let ready = available
            && !self.dictating()
            && !self.message.trim().is_empty()
            && (!panel || broadcast && roster.len() >= 2)
            && (!broadcast || !roster.is_empty())
            && !(unanswered && (self.resources.share || self.desk.quote.is_some()));
        let caption = if panel {
            format!("Start · {} agents", roster.len())
        } else if addresses.len() > 1 {
            format!("Ask {} agents", addresses.len())
        } else if broadcast && roster.len() != 1 {
            format!("Ask {} agents", roster.len())
        } else if !unanswered && address != "manager" && !broadcast {
            format!("Ask @{}", design::short(&address, NAME))
        } else if !unanswered {
            "Ask".into()
        } else if self.hosted {
            "Send".into()
        } else {
            "Save".into()
        };
        let enter = edit.has_focus()
            && ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)
                    || (self.native
                        && !i.modifiers.shift
                        && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
            });
        let key = |ui: &mut egui::Ui| {
            if p.comic() {
                let c = comic::Palette::new(p.look);
                return comic::pow(ui, &caption, comic::Pow::Yellow, 18., &c);
            }
            let words = design::title(&caption, 15.).color(p.on_accent());
            ui.add(Button::new(words).min_size(vec2(83., 35.)).fill(p.accent()))
        };
        let mut sent = ui.add_enabled_ui(ready, key).inner;
        if caption.ends_with('…') {
            sent = sent.on_hover_text(format!("Ask @{address}"));
        }
        if sent.clicked() || ready && enter {
            self.post_message(ui, edit, &address, &roster, panel);
        }
    }
    fn post_message(
        &mut self,
        ui: &egui::Ui,
        edit: &egui::Response,
        address: &str,
        roster: &[String],
        panel: bool,
    ) {
        let first = self.message.split_whitespace().next();
        if self.hosted && first.is_some_and(|v| v.eq_ignore_ascii_case("/clear")) {
            self.error = if self.native {
                "Close a named chat to keep its history, or start a new one."
            } else {
                "Clear history from the managed room."
            }
            .into();
            return;
        }
        let mut packet = json!({"action":"message","update":self.message});
        if self.native {
            packet["route"] = json!(address);
            packet["panel"] = json!(panel);
            packet["automatic"] = json!(panel && !self.desk.manual_rounds);
            packet["run"] = json!(!address.is_empty());
            packet["confirmed_team"] = json!(roster);
            packet["quote"] = json!(self.desk.quote);
            if self.resources.draft.is_object() {
                packet["attachment"] = self.resources.draft.clone();
                packet["attachment"]["include"] = json!(self.resources.share);
            }
        }
        self.change(packet);
        edit.request_focus();
        if ui.input(|i| i.pointer.any_released()) {
            ui.data_mut(|data| data.insert_temp(after_send(edit.id), true));
            ui.ctx().request_repaint();
        }
    }
    /// Steps through messages older than the ones loaded.
    fn page_messages(&mut self, ui: &mut egui::Ui, available: bool) {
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
    }
    /// Agents answering in chat, with what each is doing.
    fn typing(&self) -> Vec<Typing> {
        items(&self.runtime, "jobs")
            .iter()
            .filter(|j| j["chat"] == 1 && j["state"] == "running")
            .map(|j| {
                let who = field(j, "agent");
                let doing = board_view::activity_words(field(j, "tool"), field(j, "phase"));
                let time = j["started"]
                    .as_f64()
                    .map(|t| format!(", {}", pace::span(unix_now() - t)));
                Typing {
                    who: sentence(who),
                    look: self.crew.look(who),
                    status: format!("{doing}{}", time.unwrap_or_default()),
                }
            })
            .collect()
    }
    fn messages(&mut self, ui: &mut egui::Ui, p: Paint) {
        let to_end = std::mem::take(&mut self.scroll_to_end);
        let mut tapped = None;
        let area = ui.available_rect_before_wrap();
        let ui = &mut if p.comic() {
            ui.new_child(egui::UiBuilder::new().max_rect(area))
        } else {
            console::chat::paper(ui.painter(), area, p);
            ui.new_child(egui::UiBuilder::new().max_rect(console::chat::print_area(area)))
        };
        let first = items(&self.history_page, "messages").first();
        ScrollArea::vertical()
            .id_salt(("chat", &self.channel, first.and_then(|m| m["id"].as_i64())))
            .stick_to_bottom(self.history_page.is_null())
            .auto_shrink([false, false])
            .min_scrolled_height(0.)
            .show(ui, |ui| {
                let rows = self.chat_rows();
                let mut shown = false;
                let newest = rows.iter().filter_map(|r| r["id"].as_i64()).max();
                let watch = egui::Id::new(("newest post", &self.channel));
                let news = motion::changed(ui.ctx(), watch, newest);
                let first = motion::mark(ui.painter());
                let mut arrival = None;
                for row in &rows {
                    let mut post = self.post(row);
                    if let Some((before, since)) = news {
                        post.fresh = (row["id"].as_i64() > before).then_some(since);
                    }
                    if !self.chat_filter.is_empty()
                        && !post.who.to_lowercase().contains(&self.chat_filter)
                        && !post.text.to_lowercase().contains(&self.chat_filter)
                    {
                        continue;
                    }
                    shown = true;
                    if let Some(since) = post.fresh
                        && arrival.is_none()
                    {
                        let from = motion::mark(ui.painter());
                        arrival = Some((from, ui.cursor().top(), since));
                    }
                    let tap = if p.comic() {
                        comic::chat::post(ui, &post, p)
                    } else {
                        console::chat::post(ui, &post, p)
                    };
                    if let Some(tap) = tap {
                        tapped = Some((tap, post.id, post.text.to_owned(), post.more));
                    }
                }
                let added = arrival.map(|(_, top, _)| ui.cursor().top() - top);
                let typing = self.typing();
                if self.history_page.is_null() {
                    for t in &typing {
                        if p.comic() {
                            comic::chat::typing(ui, t, self.art().clock, p);
                        } else {
                            console::chat::typing(ui, t, p);
                        }
                    }
                }
                if !typing.is_empty() {
                    let wait = if self.moving() {
                        home::FRAME
                    } else {
                        home::TICK
                    };
                    ui.ctx().request_repaint_after(wait);
                }
                if !shown && typing.is_empty() {
                    self.no_messages(ui, p);
                }
                if let (Some((from, _, since)), Some(height)) = (arrival, added) {
                    // Older messages make room when they fill the page.
                    let full = ui.min_rect().height() > ui.clip_rect().height();
                    let from = if full { first } else { from };
                    make_room(ui.painter(), from, height, since, p);
                }
                if to_end {
                    ui.scroll_to_cursor(Some(Align::BOTTOM));
                }
            });
        if let Some((tap, id, text, more)) = tapped {
            self.act_on_post(ui.ctx(), tap, id, text, more == Some(Rest::Hidden));
        }
    }
    /// The messages on this page of the chat, oldest first.
    fn chat_rows(&self) -> Vec<V> {
        if !self.history_page.is_null() {
            items(&self.history_page, "messages").to_vec()
        } else if self.hosted {
            let here = |m: &&V| m["channel"] == self.channel;
            self.live.messages.iter().filter(here).cloned().collect()
        } else {
            let said = |v: &&V| v["kind"] == "message";
            self.board
                .history
                .iter()
                .rev()
                .filter(said)
                .cloned()
                .collect()
        }
    }
    fn post<'a>(&'a self, row: &'a V) -> Post<'a> {
        let hosted = self.hosted;
        let who = field(row, if hosted { "sender" } else { "actor" });
        let id = row["id"]
            .as_i64()
            .filter(|_| self.native || !hosted || !self.history_page.is_null());
        let full = id.and_then(|key| self.expanded_posts.get(&key));
        let text = full.map_or(
            field(row, if hosted { "text" } else { "body" }),
            String::as_str,
        );
        let mine = matches!(who, "user" | "you" | "");
        let file = id.and_then(|n| {
            let files = items(&self.settings, "materials");
            let key = |m: &V| n.cmp(&m["post"].as_i64().unwrap_or_default());
            let file = &files[files.binary_search_by(key).ok()?];
            Some(format!(
                "{}, {} B, {} notes",
                field(file, "name"),
                file["size"],
                file["notes"]
            ))
        });
        Post {
            who,
            mine,
            look: (!mine && !matches!(who, "room" | "team" | "system"))
                .then(|| self.crew.look(who)),
            text,
            id,
            age: row["time"]
                .as_f64()
                .map(board_view::age)
                .unwrap_or_default(),
            more: (row["more"] == 1).then_some(if full.is_some() {
                Rest::Shown
            } else {
                Rest::Hidden
            }),
            file,
            quoted: id.is_some() && self.desk.quote == id,
            can_quote: self.native && self.available(),
            can_task: self.available() && !self.busy() && !text.trim().is_empty(),
            can_open: self.available() && self.resources.note.is_empty(),
            fresh: None,
        }
    }
    fn act_on_post(
        &mut self,
        ctx: &egui::Context,
        tap: Tap,
        id: Option<i64>,
        text: String,
        partial: bool,
    ) {
        // A shortened message has to be loaded before it is used.
        let load = match tap {
            Tap::Expand => Some("expand"),
            Tap::Copy if partial => Some("copy"),
            Tap::Task if partial => Some("task"),
            _ => None,
        };
        if let Some(action) = load {
            if let Some(n) = id {
                self.resource(
                    "message",
                    json!({"post":n,"channel":self.channel,"action":action}),
                );
            }
            return;
        }
        match tap {
            Tap::Copy => ctx.copy_text(text),
            Tap::Quote => {
                self.desk.quote = id;
                if self.desk.route == 0 {
                    self.desk.route = 1;
                }
            }
            Tap::Task => {
                let title = text.lines().find(|s| !s.trim().is_empty());
                self.modal_project = self.board.project.clone();
                self.draft = Draft {
                    title: title.unwrap_or_default().trim().chars().take(80).collect(),
                    details: text,
                    ..Default::default()
                };
                self.creating = true;
            }
            Tap::Fold => {
                if let Some(n) = id {
                    self.expanded_posts.remove(&n);
                }
            }
            Tap::File => {
                if let Some(n) = id {
                    self.resource("open", json!({"post":n}));
                }
            }
            Tap::Expand => {}
        }
    }
    fn no_messages(&self, ui: &mut egui::Ui, p: Paint) {
        let words = if !self.chat_filter.is_empty() {
            "No matches on this page"
        } else if self.hosted {
            "Start a conversation"
        } else {
            "Save an idea for the team"
        };
        let ink = if p.comic() { p.ink } else { console::TAPE_INK };
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.4).max(8.));
            ui.label(design::title(words, 20.).color(ink));
        });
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
            design::row(ui, |ui| {
                let cap = ui.label("Your decision");
                let field = TextEdit::singleline(&mut self.desk.verdict)
                    .hint_text("Explain what you chose and why");
                design::row_field(ui, 360., field).labelled_by(cap.id);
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
}
/// How a key of the list lies: pressed in while its chat is on screen.
fn press(res: &egui::Response, on: bool) -> Press {
    if on {
        Press::Chosen
    } else if res.is_pointer_button_down_on() {
        Press::Down
    } else if res.hovered() {
        Press::Hover
    } else {
        Press::Up
    }
}
