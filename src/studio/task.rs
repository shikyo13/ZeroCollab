//! One opened task: what it is about, how it is going and what can be done
//! with it. Each look draws the summary; the controls are the same in both.
use super::{
    board_view::{DELETE_CARD, approves_on_move},
    design::*,
    *,
};
use crate::board::{Card, LANES, TITLES};
use egui::{CollapsingHeader, Rect, ScrollArea, TextEdit, Ui};

/// Least window width with room for a page and a panel next to it.
pub(super) const WIDE: f32 = 1030.;
/// Least window height with room for the task under the board.
const TALL: f32 = 700.;
/// Space between the parts of the panel under the board.
const GAP: f32 = 12.;
/// Shares of the panel's width for the summary and the controls.
const SHARES: (f32, f32) = (0.42, 0.31);
/// Space over that panel, and the shadow under its last part.
const PANEL_TOP: f32 = 12.;
const PANEL_FOOT: f32 = 6.;
/// Least height of that panel, and its greatest share of the window.
const PANEL_LEAST: f32 = 220.;
const PANEL_SHARE: f32 = 0.5;
/// Height it leaves to the board when it grows: its tools and one whole card.
const BOARD_LEAST: f32 = 290.;
/// Seconds it takes to reach the height of another task.
const GLIDE: f32 = 0.25;
/// Height of the summary at the top of a task's own page, and the share of the
/// page that a long one may take.
const HEADER: f32 = 218.;
const HEADER_SHARE: f32 = 0.4;
/// Least height of that page with room for the summary above what is read.
const ROOMY: f32 = 560.;
/// Updates listed in a task's history.
const UPDATES: usize = 30;

/// Where the opened task is shown.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// Under the board, across its width.
    Below,
    /// Next to the submission or the run it belongs to.
    Beside,
    /// On a page of its own, in a small window.
    Alone,
}
/// What a look needs to introduce a task.
pub struct Summary<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub stage: &'a str,
    pub lane: usize,
    pub owner: &'a str,
    pub look: Option<crew::Look>,
    pub priority: u64,
    pub age: String,
    /// The latest word on it: what its owner reports, or what comes next.
    pub says: &'a str,
    /// Titles of the tasks it waits for.
    pub after: Vec<&'a str>,
}
impl Summary<'_> {
    pub fn who(&self) -> String {
        if self.owner.is_empty() {
            "Nobody".into()
        } else {
            dashboard::sentence(self.owner)
        }
    }
}

fn key(ui: &mut Ui, label: &str, free: bool) -> bool {
    ui.add_enabled(free, Button::new(label)).clicked()
}
fn main(ui: &mut Ui, p: Paint, label: &str, free: bool) -> bool {
    let words = T::new(label).color(p.on_accent());
    ui.add_enabled(free, Button::new(words).fill(p.accent()))
        .clicked()
}
/// A row of keys that ends at the right of `r`, over what is drawn there.
fn keys_at(ui: &mut Ui, r: Rect) -> Ui {
    let row = Layout::right_to_left(Align::Center);
    ui.new_child(egui::UiBuilder::new().max_rect(r).layout(row))
}
/// The width that the parts of the panel under the board share.
fn shared(panel: f32) -> f32 {
    // Shadows reach a little past the last part.
    panel - GAP * 2. - 4.
}
/// A file change that is waiting to be looked at has its own review page.
fn file_change(c: &Card) -> bool {
    c.data["edit"].is_object() && matches!(c.lane, 3 | 4)
}

impl Studio {
    /// Where the chosen task goes in a window of this size.
    pub(super) fn task_place(&self, window: Vec2) -> Option<Place> {
        if self.page != Page::Board || self.selected.is_empty() {
            return None;
        }
        Some(if window.x < WIDE {
            Place::Alone
        } else if window.y >= TALL && self.board_shown() {
            Place::Below
        } else {
            Place::Beside
        })
    }
    /// The board stays in view while a task is open, unless its activity was
    /// asked for. Only the team in one window decides on a page of its own.
    pub(super) fn board_shown(&self) -> bool {
        let open = self.board.all.get(&self.selected);
        self.selected.is_empty()
            || self.tab == 4 && open.is_some_and(|c| self.native || c.lane != 3)
    }
    fn summary<'a>(&'a self, c: &'a Card) -> Summary<'a> {
        let t = &c.data;
        // A review shows what came back next to what was asked for.
        let next = if c.lane == 3 {
            ""
        } else {
            field(t, "next_action")
        };
        let says = [field(&t["job"], "draft"), next, field(t, "details")];
        Summary {
            id: c.id(),
            title: field(t, "title"),
            stage: TITLES[c.lane],
            lane: c.lane,
            owner: c.owner(),
            look: (!matches!(c.owner(), "" | "team")).then(|| self.crew.look(c.owner())),
            priority: c.priority,
            age: board_view::age(t["updated"].as_f64().unwrap_or_default()),
            says: says.into_iter().find(|s| !s.is_empty()).unwrap_or_default(),
            after: items(t, "depends_on")
                .iter()
                .filter_map(V::as_str)
                .filter_map(|id| self.board.all.get(id))
                .filter(|c| c.lane != 4)
                .map(|c| field(&c.data, "title"))
                .chain(items(t, "after_messages").iter().map(|m| field(m, "title")))
                .collect(),
        }
    }
    /// Draws the task's summary at `r`, which is `usual` high when little is
    /// said. Returns the room for keys in it.
    fn introduce(&self, ui: &mut Ui, r: Rect, usual: f32, c: &Card, p: Paint) -> Rect {
        let about = self.summary(c);
        match p.look.style {
            Style::Comic => comic::task::draw(ui, r, usual, &about, &self.art(), p),
            Style::Console => console::task::draw(ui, r, &about, p),
        }
    }
    /// Height of a summary of `width` that shows every word, `usual` at least.
    fn introduced(&self, ui: &Ui, width: f32, usual: f32, c: &Card, p: Paint) -> f32 {
        let (g, about) = (ui.painter(), self.summary(c));
        let needs = match p.look.style {
            Style::Comic => comic::task::height(g, width, usual, &about, p),
            Style::Console => console::task::height(g, width, &about, p),
        };
        needs.max(usual)
    }
    /// The top of a task's own page, which leads back to the board. A low
    /// window gets one line, so that the page's text has room.
    pub(super) fn task_header(&mut self, ui: &mut Ui, c: &Card, p: Paint) {
        if ui.available_height() < ROOMY {
            self.task_line(ui, c, p);
            return;
        }
        let width = ui.available_width() - 4.;
        let most = (ui.available_height() * HEADER_SHARE).max(HEADER);
        let r = block(ui, self.introduced(ui, width, HEADER, c, p).min(most));
        let head = self.introduce(ui, r.with_max_x(r.left() + width), HEADER, c, p);
        if key(&mut keys_at(ui, head), "All tasks", true) {
            self.select("");
        }
        ui.add_space(4.);
    }
    fn task_line(&mut self, ui: &mut Ui, c: &Card, p: Paint) {
        let about = self.summary(c);
        let name = title(about.title, 19.);
        let level = priority::name(about.priority);
        let facts = format!("{}, {level}, {}", about.who(), about.age);
        let mut back = false;
        ui.horizontal(|ui| {
            back = key(ui, "All tasks", true);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.colored_label(p.quiet, facts);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(name).truncate());
                });
            });
        });
        ui.add_space(4.);
        if back {
            self.select("");
        }
    }
    /// The panel with the task under the board. It grows with what there is to
    /// read, up to its share of the window. Where its edge was dragged, it stays
    /// for that task, and is the usual height for the others.
    pub(super) fn task_panel(&mut self, ui: &mut Ui, p: Paint) {
        let Some(c) = self.board.all.get(&self.selected).cloned() else {
            return;
        };
        let ctx = ui.ctx().clone();
        let window = ctx.content_rect().height();
        let (least, most) = (PANEL_LEAST, window * PANEL_SHARE);
        let id = egui::Id::new("board-task");
        let set_at = id.with("set by hand");
        let set: Option<(String, f32)> = ctx.data(|d| d.get_temp(set_at));
        let usual = set
            .as_ref()
            .map_or((window * 0.34).clamp(248., 380.), |(_, height)| *height)
            .clamp(least, most);
        let around = PANEL_TOP + PANEL_FOOT;
        let full = if set.is_some_and(|(task, _)| task == c.id()) {
            usual
        } else {
            let width = shared(ui.available_width()) * SHARES.0;
            let needs = self.introduced(ui, width, usual - around, &c, p);
            let room = most.min(ui.available_height() - BOARD_LEAST);
            (needs + around).min(room.max(usual))
        };
        let edge = ctx.read_response(id.with("__resize"));
        let dragged = edge.is_some_and(|edge| edge.dragged());
        if !dragged {
            let time = if motion::on(&ctx) { GLIDE } else { 0. };
            let height = ctx.animate_value_with_time(id, full, time);
            let rect = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(0., height));
            let state = egui::containers::panel::PanelState { rect };
            ctx.data_mut(|d| d.insert_persisted(id, state));
        }
        let panel = egui::TopBottomPanel::bottom(id)
            .frame(Frame::new().outer_margin(Margin {
                top: PANEL_TOP as i8,
                ..Default::default()
            }))
            .show_separator_line(false)
            .resizable(true)
            .height_range(least..=most)
            .show_inside(ui, |ui| {
                // While it grows, its parts have their height and rise with it.
                let now = ui.available_height();
                let height = if dragged {
                    now
                } else {
                    now.max(full - PANEL_TOP)
                };
                let parts = [height, usual - PANEL_TOP].map(|h| h - PANEL_FOOT);
                self.task_below(ui, parts, &c, p);
            });
        if dragged {
            let height = panel.response.rect.height();
            ctx.data_mut(|d| d.insert_temp(set_at, (c.id().to_owned(), height)));
            ctx.animate_value_with_time(id, height, 0.);
        }
    }
    /// The task's summary, its controls, and the rest, side by side in parts of
    /// a `height`, which is `usual` when little is said.
    fn task_below(&mut self, ui: &mut Ui, [height, usual]: [f32; 2], c: &Card, p: Paint) {
        let area = ui.available_rect_before_wrap();
        let width = shared(area.width());
        let mut x = area.left();
        let mut part = |share: f32| {
            let r = rect(x, area.top(), width * share, height);
            x = r.right() + GAP;
            r
        };
        let head = self.introduce(ui, part(SHARES.0), usual, c, p);
        self.task_keys(&mut keys_at(ui, head), c, Place::Below);
        let controls = captioned(ui, part(SHARES.1), "Controls", p);
        let more = captioned(ui, part(1. - SHARES.0 - SHARES.1), "More", p);
        for (name, r) in [("task-controls", controls), ("task-more", more)] {
            let place = egui::UiBuilder::new().max_rect(r).id_salt(name);
            ScrollArea::vertical()
                .id_salt((name, c.id()))
                .auto_shrink([false, false])
                .show(&mut ui.new_child(place), |ui| {
                    if r == controls {
                        self.task_controls(ui, p, c, Place::Below);
                    } else {
                        self.task_facts(ui, p, c, Place::Below);
                    }
                });
        }
        ui.advance_cursor_after_rect(area);
    }
    /// The task as one column, beside its work or on a page of its own.
    pub(super) fn task_column(&mut self, ui: &mut Ui, p: Paint, place: Place) {
        let Some(c) = self.board.all.get(&self.selected).cloned() else {
            if key(ui, "Back", true) {
                self.select("");
            }
            if !self.note.is_empty() {
                ui.text_edit_multiline(&mut self.note);
            }
            return;
        };
        ui.horizontal_wrapped(|ui| {
            self.task_keys(ui, &c, place);
            ui.label(T::new(format!("#{}", c.id())).monospace().color(p.quiet));
        });
        ScrollArea::vertical()
            .id_salt(("task", c.id()))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                self.task_heading(ui, p, &c, place);
                self.task_controls(ui, p, &c, place);
                ui.separator();
                self.task_facts(ui, p, &c, place);
            });
    }
    fn task_heading(&self, ui: &mut Ui, p: Paint, c: &Card, place: Place) {
        let t = &c.data;
        let name = field(t, "title");
        if self.native && c.lane == 3 {
            let approved = t["approved"].is_string();
            let head = if approved {
                "Approved"
            } else {
                "Your decision"
            };
            ui.label(title(head, 22.));
            // The page next to it names the task.
            if place == Place::Alone {
                ui.label(title(name, 17.));
            }
            if !approved {
                ui.colored_label(p.stages[3], "Waiting for your review");
            }
            return;
        }
        ui.label(title(name, 21.));
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(p.stages[c.lane], TITLES[c.lane]);
            ui.label(match c.owner() {
                "" => "Unassigned".into(),
                owner => dashboard::sentence(owner),
            });
            ui.colored_label(p.quiet, priority::name(c.priority));
        });
    }
    /// Closing, editing, and a look at what was done.
    fn task_keys(&mut self, ui: &mut Ui, c: &Card, place: Place) {
        // The page next to it leads back to the board.
        let board = self.board_shown();
        let back = if place == Place::Below {
            "Close"
        } else {
            "Back"
        };
        if (board || place == Place::Alone) && key(ui, back, true) {
            self.select("");
            return;
        }
        let run = !items(&self.inspected, "turns").is_empty();
        if board && self.tab == 4 && key(ui, if run { "View run" } else { "Activity" }, true) {
            self.tab = 6;
        }
        if self.editable(c) && key(ui, "Edit", true) {
            self.edit_task(&c.data);
        }
    }
    /// Its text and owner can change: nothing is running on it, and no note
    /// is half written.
    fn editable(&self, c: &Card) -> bool {
        let t = &c.data;
        self.native
            && t["job"].is_null()
            && t["edit"].is_null()
            && matches!(c.lane, 0..=2)
            && c.owner() != "team"
            && self.note.is_empty()
    }

    fn task_controls(&mut self, ui: &mut Ui, p: Paint, c: &Card, place: Place) {
        let t = &c.data;
        if !field(t, "execution_state").is_empty() {
            ui.label(field(t, "execution_state").replace('_', " "));
        }
        if self.native {
            self.run_keys(ui, p, c, place);
        }
        self.team_run(ui, p, c);
        if self.native && file_change(c) {
            ui.strong(field(&t["edit"], "path"));
            let free = self.available() && !self.files.dirty();
            if main(ui, p, "Inspect file change", free) {
                self.change(json!({"action":"files","op":"review","task_id":c.id()}));
            }
            return;
        }
        let team = c.lane == 1 && c.owner() == "team" && (!self.hosted || self.native);
        let waits = self.asks(c.id());
        if waits {
            let label = if c.lane == 3 { "Look closer" } else { "Answer" };
            if main(ui, p, label, true) {
                self.open_review(c.id());
            }
        }
        if c.lane != 4 && !team && !(waits && c.lane == 3) {
            self.task_note(ui, p, c);
            if self.hosted && c.owner() != "team" && c.lane != 3 {
                self.start_keys(ui, p, c);
            }
            if !self.hosted && c.lane != 3 && field(t, "recipient").is_empty() {
                self.new_owner_row(ui, c);
            }
        }
        if self.native && !team {
            self.placement(ui, c);
        }
    }
    /// What the agent reports while it works, and stopping or retrying it.
    fn run_keys(&mut self, ui: &mut Ui, p: Paint, c: &Card, place: Place) {
        let job = &c.data["job"];
        if let Some(draft) = job["draft"].as_str().filter(|_| place != Place::Below) {
            ui.colored_label(p.focus, draft);
        }
        if let Some(warning) = job["scope_warning"].as_str() {
            ui.colored_label(p.stages[2], warning);
        }
        let Some(state) = job["state"].as_str() else {
            return;
        };
        let free = self.available();
        ui.horizontal_wrapped(|ui| {
            if matches!(state, "running" | "queued") {
                if key(ui, "Pause task", free) {
                    self.control("pause_task", "", json!({"task_id":c.id()}));
                }
                return;
            }
            let again = if state == "interrupted" {
                "Resume"
            } else {
                "Retry"
            };
            if main(ui, p, again, free) {
                self.control("retry", "", json!({"task_id":c.id(),"run":true}));
            }
            if key(ui, "Cancel run", free) {
                self.control("drop_job", "", json!({"task_id":c.id()}));
            }
        });
    }
    /// Moving the card, giving it to someone, and taking it off the board.
    fn placement(&mut self, ui: &mut Ui, c: &Card) {
        let t = &c.data;
        ui.horizontal_wrapped(|ui| {
            if self.editable(c) {
                self.assign_menu(ui, c);
            }
            let settled = t["edit"].is_null() && t["job"]["state"] != "running";
            if !settled || !self.note.is_empty() {
                return;
            }
            if c.lane == 4 {
                if key(ui, "Reopen", true) {
                    self.move_card(c, 0);
                }
                if key(ui, "Archive", true) {
                    self.control("archive_card", "", json!({"task_id":c.id()}));
                }
            } else {
                ui.menu_button("Move to", |ui| {
                    for (i, stage) in TITLES.iter().enumerate().filter(|(i, _)| *i != c.lane) {
                        let approves = approves_on_move(c, i);
                        let name = if approves {
                            "Approve and close"
                        } else {
                            *stage
                        };
                        if ui.button(name).clicked() {
                            self.move_card(c, i);
                            ui.close();
                        }
                    }
                });
            }
            if key(ui, "Delete", true) {
                self.move_card(c, DELETE_CARD);
            }
        });
    }
    fn assign_menu(&mut self, ui: &mut Ui, c: &Card) {
        let mut chosen = None;
        let name = match c.owner() {
            "" => "Assign".to_owned(),
            owner => format!("Assign: {}", dashboard::sentence(owner)),
        };
        ui.menu_button(name, |ui| {
            let all = self.runtime["agents"].as_object().into_iter().flatten();
            let crew = all.filter(|(_, m)| m["archived"] != true);
            for (who, _) in crew.filter(|(who, _)| *who != c.owner()) {
                if ui.button(dashboard::sentence(who)).clicked() {
                    chosen = Some(who.clone());
                    ui.close();
                }
            }
            if !c.owner().is_empty() && ui.button("Nobody").clicked() {
                chosen = Some(String::new());
                ui.close();
            }
        });
        if let Some(owner) = chosen {
            self.change(json!({"action":"update","task_id":c.id(),"owner":owner,
                "edited_at":c.data["updated"]}));
        }
    }

    /// The note field, and everything that is sent with a note.
    fn task_note(&mut self, ui: &mut Ui, p: Paint, c: &Card) {
        let t = &c.data;
        let reviewing = (!self.hosted || self.native) && c.lane == 3;
        if reviewing {
            self.evidence_line(ui, p, c);
        }
        let digest = if reviewing { field(t, "submitted") } else { "" };
        if self.note.is_empty() && self.review_digest != digest {
            digest.clone_into(&mut self.review_digest);
        }
        let stale = self.review_digest != digest;
        if stale {
            ui.colored_label(
                p.stages[2],
                "This task changed. Copy or discard the old note before continuing.",
            );
        }
        let active = self.available() && (!reviewing || t["evidence"].is_string()) && !stale;
        let name = if reviewing {
            "Review decision"
        } else if t["job"].is_object() {
            "New direction"
        } else {
            "Add a note"
        };
        let field = TextEdit::multiline(&mut self.note)
            .hint_text(name)
            .desired_rows(2);
        let entry = ui
            .add_enabled_ui(active || stale, |ui| wide_field(ui, field))
            .inner;
        entry.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, entry.enabled(), name)
        });
        // The row has no height of its own while it holds no keys.
        let height = std::mem::take(&mut ui.spacing_mut().interact_size.y);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = height;
            self.note_keys(ui, p, c, active);
        });
        ui.spacing_mut().interact_size.y = height;
    }
    fn evidence_line(&self, ui: &mut Ui, p: Paint, c: &Card) {
        let t = &c.data;
        subhead(ui, "Submitted evidence");
        if let Some(body) = t["evidence"].as_str() {
            if !items(&self.inspected, "turns").is_empty() {
                ui.collapsing("Full submission", |ui| ui.label(body));
            } else {
                ui.label(body);
            }
        } else if t["submitted"].is_null() {
            ui.label("Manual review");
        } else {
            ui.colored_label(
                p.stages[2],
                "The original evidence is missing or changed. Review is unavailable.",
            );
        }
    }
    fn note_keys(&mut self, ui: &mut Ui, p: Paint, c: &Card, active: bool) {
        let t = &c.data;
        let recipient = field(t, "recipient");
        let note = !self.note.trim().is_empty();
        if note && key(ui, "Discard note", true) {
            self.note.clear();
            return;
        }
        if self.native && t["job"].is_object() && main(ui, p, "Steer", active && note) {
            self.control("steer_task", "", json!({"task_id":c.id(),"text":self.note}));
            return;
        }
        let mut command = None;
        if self.hosted && !self.native {
            if key(ui, "Save note", active && note) {
                command = Some(json!({"action":"update"}));
            }
            let free = active && self.runtime["paused"] == false;
            if !c.owner().is_empty() && main(ui, p, "Start owner", free) {
                command = Some(json!({"action":"update","start":true}));
            }
        } else if self.native && !recipient.is_empty() {
            ui.label(format!("Waiting for @{recipient} to accept"));
        } else if !recipient.is_empty() {
            ui.label(format!("Offered to {recipient}"));
            if main(ui, p, "Accept handoff", active && !note) {
                command = Some(json!({"action":"accept","owner":recipient}));
            }
            if key(ui, "Withdraw", active && !note) {
                command =
                    Some(json!({"action":"update","owner":c.owner(),"update":"Handoff withdrawn"}));
            }
        } else if c.lane == 3 {
            command = self.decision_keys(ui, p, c, active);
        } else {
            if note && key(ui, "Save note", active) {
                command = Some(json!({"action":"update"}));
            }
            if c.lane == 1 && main(ui, p, "Submit for review", active && note) {
                command = Some(json!({"action":"submit","reviewer":"user"}));
            }
            if !self.native || note {
                for (i, label) in [(0, "Reopen"), (1, "Work"), (2, "Block")] {
                    let free = active && (i != 1 || !c.owner().is_empty());
                    if c.lane != i && key(ui, label, free) {
                        command = Some(json!({"action":"update","status":LANES[i]}));
                    }
                }
            }
        }
        if let Some(mut data) = command {
            data["task_id"] = json!(c.id());
            if data.get("update").is_none() {
                data["update"] = json!(self.note);
            }
            self.change(data);
        }
    }
    fn decision_keys(&self, ui: &mut Ui, p: Paint, c: &Card, active: bool) -> Option<V> {
        let t = &c.data;
        if t["approved"].is_string() {
            return main(ui, p, "Mark done", active)
                .then(|| json!({"action":"update","status":"done"}));
        }
        let note = !self.note.trim().is_empty();
        let approve = if self.native {
            "Approve result"
        } else {
            "Accept evidence"
        };
        let decided = if main(ui, p, approve, active) {
            "approve"
        } else if ui
            .add_enabled(active && note, Button::new("Request changes"))
            .on_disabled_hover_text("Write what should change first.")
            .clicked()
        {
            "revise"
        } else {
            return None;
        };
        let mut data = json!({"action":decided,"digest":t["submitted"],"reviewer":"user"});
        if !note {
            data["update"] = json!("Approved");
        }
        Some(data)
    }
    /// Starting the owner on it.
    fn start_keys(&mut self, ui: &mut Ui, p: Paint, c: &Card) {
        if !self.native || !c.data["job"].is_null() {
            return;
        }
        if c.lane == 1 {
            ui.label(if c.owner().is_empty() {
                "No turn is running. Assign an owner to start one."
            } else {
                "No turn is running for this task."
            });
        }
        if c.lane == 2 || c.owner().is_empty() {
            return;
        }
        let free = self.available() && self.note.trim().is_empty();
        ui.horizontal_wrapped(|ui| {
            let folder = field(&self.settings, "repository").to_owned();
            if !folder.is_empty() && main(ui, p, "Run in project", free) {
                self.change(json!({"action":"update","start":true,"task_id":c.id(),
                    "folder":folder,"run":true}));
            }
            for (name, direct) in [("Delegate and review", false), ("Ask once", true)] {
                if key(ui, name, free) {
                    self.change(json!({"action":"update","start":true,"run":true,
                        "direct":direct,"task_id":c.id()}));
                }
            }
        });
    }
    fn new_owner_row(&mut self, ui: &mut Ui, c: &Card) {
        let assign = c.owner().is_empty();
        let note = !self.note.trim().is_empty();
        let active = self.available();
        let name = ui.label("New owner");
        ui.horizontal_wrapped(|ui| {
            let field = TextEdit::singleline(&mut self.new_owner)
                .desired_width(135.)
                .hint_text("Handle");
            ui.add_enabled(active, field).labelled_by(name.id);
            let other = self.new_owner.trim();
            let free =
                active && !note && !other.is_empty() && !other.eq_ignore_ascii_case(c.owner());
            if key(ui, if assign { "Assign" } else { "Offer handoff" }, free) {
                let action = if assign { "update" } else { "delegate" };
                self.change(json!({"action":action,"owner":self.new_owner,"task_id":c.id()}));
            }
        });
    }

    /// The whole team on one task, a paired worker, or a Rust lab.
    fn team_run(&mut self, ui: &mut Ui, p: Paint, c: &Card) {
        if self.hosted && !self.native {
            return;
        }
        let active = c.lane == 1 && c.owner() == "team";
        let free = matches!(c.lane, 0 | 2)
            && matches!(c.owner(), "" | "team")
            && field(&c.data, "recipient").is_empty();
        if !active && !free {
            return;
        }
        CollapsingHeader::new(if active { "Team run" } else { "Team options" })
            .default_open(active)
            .show(ui, |ui| {
                if active {
                    self.team_at_work(ui, c);
                } else {
                    self.team_start(ui, p, c);
                }
            });
        if c.lane == 2
            && let Some(event) = self.trail.first()
        {
            ui.colored_label(p.stages[2], field(event, "body"));
        }
    }
    fn team_at_work(&mut self, ui: &mut Ui, c: &Card) {
        if self.team["id"] == c.id() {
            ui.label(field(&self.team, "phase"));
            if let Some(code) = self.team["pair"].as_str() {
                ui.label("Pairing code, valid for 5 minutes");
                ui.horizontal(|ui| {
                    ui.monospace(code);
                    if ui.button("Copy code").clicked() {
                        ui.ctx().copy_text(code.into());
                    }
                });
                ui.collapsing("How to pair", |ui| {
                    ui.small("On the signed-in Hyper-V host, open the ZeroCollab installation folder and run the pairing script with a PowerShell Direct session to this VM, then enter the code.");
                    ui.monospace(".\\Connect-ZeroCollabTeam.ps1 -Session $guest");
                });
            } else if self.team["paired"] == true {
                ui.small("Paired worker");
            }
        } else {
            ui.label("Claimed in another window or interrupted. Stop to release.");
        }
        if key(ui, "Stop team", self.available()) {
            self.change(json!({"action":"team_stop","task_id":c.id()}));
        }
    }
    fn team_start(&mut self, ui: &mut Ui, p: Paint, c: &Card) {
        let ready =
            self.available() && self.team.is_null() && self.note.is_empty() && !self.board.paused;
        let entry = if self.native {
            V::Null
        } else {
            self.attach_note(ui, p)
        };
        if let Some(project) = &mut self.lab_project {
            ui.label("Paired Rust lab");
            if let Some(base) = std::env::var_os("LOCALAPPDATA") {
                ui.monospace(crate::data_root(base).join("Labs").display().to_string());
            }
            let name = subhead(ui, "Lab project");
            let field = TextEdit::singleline(project).hint_text("Folder name");
            wide_field(ui, field).labelled_by(name.id);
            let project = project.trim().to_owned();
            ui.horizontal_wrapped(|ui| {
                if main(ui, p, "Pair Rust lab", ready && !project.is_empty()) {
                    self.change(json!({"action":"team_start","task_id":c.id(),"paired":true,
                        "project":project,"entry":entry}));
                }
                if ui.button("Discussion only").clicked() {
                    self.lab_project = None;
                }
            });
            return;
        }
        let lab = if self.native {
            let free = ready && self.runtime["link"]["used"].is_null();
            key(ui, "Rust lab", free)
        } else {
            ui.horizontal_wrapped(|ui| {
                let mut start = None;
                if main(ui, p, "Run team", ready) {
                    start = Some(false);
                }
                if cfg!(windows) && key(ui, "Pair worker", ready) {
                    start = Some(true);
                }
                if let Some(paired) = start {
                    self.change(
                        json!({"action":"team_start","task_id":c.id(),"paired":paired,
                        "entry":entry}),
                    );
                }
                cfg!(windows) && key(ui, "Rust lab", ready)
            })
            .inner
        };
        if lab {
            self.lab_project = Some(String::new());
        }
    }

    /// The brief, what it touches and waits for, and what happened so far.
    fn task_facts(&mut self, ui: &mut Ui, p: Paint, c: &Card, place: Place) {
        let t = &c.data;
        let brief = field(t, "details");
        if !brief.is_empty() {
            subhead(ui, "Brief");
            ui.label(brief);
        }
        // The summary says it already, unless something newer took its place.
        let said = place == Place::Below && field(&t["job"], "draft").is_empty();
        if !said && !field(t, "next_action").is_empty() {
            subhead(ui, "Next action");
            ui.label(field(t, "next_action"));
        }
        if !items(t, "depends_on").is_empty() {
            subhead(ui, "Prerequisites");
            for id in items(t, "depends_on").iter().filter_map(V::as_str) {
                let known = self.board.all.get(id).map(|it| &it.data);
                // An answer the card waits for is not on the board.
                let message = items(t, "after_messages").iter().find(|m| m["id"] == id);
                let name = known.or(message).map_or(id, |it| field(it, "title"));
                if ui.link(name).clicked() {
                    if message.is_some() {
                        self.open_task(id, 0);
                    } else {
                        self.select(id);
                    }
                }
            }
        }
        if !items(t, "paths").is_empty() {
            subhead(ui, "Files it may change");
            for path in items(t, "paths").iter().filter_map(V::as_str) {
                ui.monospace(path);
            }
        }
        for review in self.board.reviews.values() {
            if review["task_id"] == c.id() {
                let (by, state) = (field(review, "reviewer"), field(review, "status"));
                ui.strong(format!("Review by {by}, {state}"));
                ui.label(field(review, "findings"));
            }
        }
        if self.native && file_change(c) {
            return;
        }
        let team = c.lane == 1 && c.owner() == "team";
        let decided = c.lane == 4 || self.native && c.lane == 3;
        if self.hosted && !decided && c.owner() != "team" {
            self.assignment(ui, p, t);
        }
        if self.native && !team {
            self.exception(ui, p, c.id());
        }
        self.task_history(ui, p, c, place);
    }
    fn task_history(&self, ui: &mut Ui, p: Paint, c: &Card, place: Place) {
        let events = if self.hosted {
            items(&c.data, "updates")
        } else {
            &self.trail
        };
        if events.is_empty() {
            return;
        }
        CollapsingHeader::new("Task history")
            .default_open(place == Place::Below)
            .show(ui, |ui| {
                for entry in events.iter().take(UPDATES) {
                    let (actor, body) = if self.hosted {
                        (field(entry, "by"), field(entry, "text"))
                    } else {
                        (field(entry, "actor"), field(entry, "body"))
                    };
                    let kind = field(entry, "kind").replace('_', " ");
                    ui.colored_label(p.quiet, format!("{}, {kind}", dashboard::sentence(actor)));
                    ui.label(body);
                }
            });
    }
}
