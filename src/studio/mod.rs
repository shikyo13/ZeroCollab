mod activity;
mod board_motion;
mod board_view;
mod chat;
mod cheer;
mod clock;
mod comic;
mod confirm;
#[cfg(test)]
mod confirm_tests;
mod console;
mod crew;
mod dashboard;
mod design;
mod evidence;
mod feed;
mod files;
mod finder;
mod handoff;
mod history;
mod home;
mod leave;
#[cfg(test)]
mod interaction_tests;
mod looks;
mod monitor;
mod motion;
mod pace;
mod page_turn;
pub use looks::{Appearance, Style};
mod poses;
mod preferences;
mod presets;
mod priority;
mod projects;
#[cfg(test)]
mod projects_tests;
mod prose;
mod queue;
mod resources;
mod review;
mod rooms;
mod shell;
mod stage;
mod start;
mod story;
mod task;
mod task_form;
mod team;
mod tools;
mod turn_log;
mod turning;
pub(crate) use tools::saved_plugin;
mod views;
#[cfg(windows)]
mod voice;
mod workbench;
use std::sync::Arc;

use crate::{
    board::{Board, field, items},
    live::Live,
    one_window::{OneWindow, Start},
    session::{Session, Source},
};
use eframe::egui::{self, Align, Button, Color32 as C, Frame, Layout, Margin, RichText as T, Vec2};
use serde_json::{Value as V, json};

#[derive(Clone, Copy)]
pub(crate) struct Paint {
    look: Appearance,
    /// Dark text on a light page.
    light: bool,
    face: Option<design::Tiles>,
    /// Console hardware, loaded only while that look is in use.
    kit: Option<console::Kit>,
    base: C,
    rail: C,
    ink: C,
    quiet: C,
    line: C,
    focus: C,
    stages: [C; 5],
    /// High, medium and low priority. `Paint::priority` picks one.
    grades: [C; 3],
}
#[derive(PartialEq, Clone, Copy)]
pub enum Page {
    /// Every project, and the start window while none is open.
    Projects,
    /// Home of the open project.
    Overview,
    Board,
    /// Everything that waits for the owner.
    Review,
    Live,
    Chat,
    Files,
    Crew,
    Rooms,
}
#[derive(Default)]
struct Draft {
    editing: Option<V>,
    title: String,
    details: String,
    owner: String,
    paths: String,
    area: String,
    depends: String,
    step: String,
    priority: Option<u8>,
}

#[derive(Default)]
struct ChatDraft {
    message: String,
    attachment: V,
    share: bool,
    quote: Option<i64>,
    route: usize,
    verdict: String,
    manual: bool,
    request: Option<(String, V)>,
}

fn acknowledge_message(
    request: &V,
    message: &mut String,
    quote: Option<i64>,
    attachment: &V,
    share: bool,
) -> bool {
    let Some(sent) = request["update"].as_str() else {
        return false;
    };
    if !message.starts_with(sent) || request["quote"] != json!(quote) {
        return false;
    }
    let mut file = request["attachment"].clone();
    let include = file
        .as_object_mut()
        .and_then(|o| o.remove("include"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if file != *attachment || share != include {
        return false;
    }
    // A slow save may overlap the next keystrokes. Only the submitted
    // prefix belongs to the receipt. Preserve any subsequent input.
    message.drain(..sent.len());
    true
}

pub struct Studio {
    source: Option<Source>,
    room_source: Option<(std::path::PathBuf, bool)>,
    /// Keeps the room to one window. Pages in tests have none.
    place: Option<Arc<OneWindow>>,
    history_page: V,
    media: Option<crate::media::Media>,
    zoom: Option<egui::TextureHandle>,
    reduced: bool,
    transcript: bool,
    still: Option<Live>,
    link_time: f64,
    clock: f64,
    pub board: Board,
    pub live: Live,
    pub runtime: V,
    team: V,
    pub settings: V,
    pub page: Page,
    files: files::Files,
    projects: projects::Projects,
    admin: rooms::RoomControls,
    leaving: Option<leave::Leaving>,
    presets: presets::Presets,
    crew: crew::Crew,
    cast: design::Cast,
    latest: Arc<V>,
    inspected: Arc<V>,
    turn: Option<usize>,
    replay: Option<f64>,
    tab: usize,
    private_only: bool,
    show_history: bool,
    fonts_ready: Option<Style>,
    session: Option<Session>,
    hosted: bool,
    native: bool,
    desk: workbench::Desk,
    reviews: review::Reviews,
    views: views::Views,
    page_turn: page_turn::PageTurn,
    cheer: cheer::Cheer,
    motion: board_motion::Motion,
    finder: finder::Finder,
    appearance: Appearance,
    configured: Option<Appearance>,
    hardware: console::Hardware,
    poses: poses::Poses,
    story: story::Story,
    recall: history::Recall,
    leaf: comic::live::Leaf,
    connected: bool,
    locked: bool,
    loading: bool,
    busy_report: bool,
    pending: bool,
    refreshing: bool,
    chat_query: String,
    chat_filter: String,
    message: String,
    resources: resources::Resources,
    tools: tools::Tools,
    #[cfg(windows)]
    voice: voice::Voice,
    /// What went wrong. It stays until the owner closes it.
    error: String,
    confirm: confirm::Confirm,
    filter: String,
    focus: String,
    attached: Option<i64>,
    picked_note: Option<i64>,
    selected: String,
    channel: String,
    conversations: std::collections::HashMap<String, ChatDraft>,
    outgoing: Option<(String, V)>,
    find_chat: bool,
    expanded_posts: std::collections::HashMap<i64, String>,
    clipboard_post: Option<String>,
    lane: usize,
    list: bool,
    show_done: bool,
    following: bool,
    fit_lanes: bool,
    followed: String,
    creating: bool,
    trail: Vec<V>,
    note: String,
    /// Unsent inspector notes kept per task, with the review digest each
    /// was written against, so changing tasks never discards one.
    notes: std::collections::HashMap<String, (String, String)>,
    new_owner: String,
    review_digest: String,
    lab_project: Option<String>,
    draft: Draft,
    modal_project: String,
    scroll_to_end: bool,
    pub preview: bool,
    /// Share of the processor the agents have in a preview.
    example_share: u8,
    quitting: bool,
}
impl Studio {
    /// The window of a start, or nothing when the room's window was open
    /// already and came to the front.
    pub fn open(source: Source) -> Option<Self> {
        let place = match &source {
            Source::Room { path, .. } => Some(OneWindow::of(path)),
            _ => None,
        };
        let start = place.as_ref().map_or(Start::First, |p| p.take());
        let mut app = Self::new(source);
        app.place = place;
        match start {
            Start::First => {}
            Start::Shown => return None,
            Start::Held => {
                app.source = None;
                app.loading = false;
                app.error = crate::workspace::room::TAKEN.into();
            }
        }
        Some(app)
    }
    /// Says which window a second start brings to the front.
    pub fn shown_in(&self, window: &impl eframe::wgpu::rwh::HasWindowHandle) {
        if let Some(place) = &self.place {
            place.shown_in(window);
        }
    }
    #[cfg(not(windows))]
    fn dictating(&self) -> bool {
        false
    }
    pub fn new(source: Source) -> Self {
        let native = matches!(source, Source::Room { .. });
        let hosted = native || matches!(source, Source::Hosted { .. });
        Self {
            media: None,
            zoom: None,
            reduced: system_reduced_motion(),
            transcript: false,
            still: None,
            link_time: -100.,
            clock: 0.,
            room_source: match &source {
                Source::Room { path, create } => Some((path.clone(), *create)),
                _ => None,
            },
            place: None,
            history_page: V::Null,
            source: Some(source),
            board: Board::default(),
            live: Live::default(),
            runtime: V::Null,
            team: V::Null,
            settings: V::Null,
            page: if hosted { Page::Board } else { Page::Overview },
            files: files::Files::default(),
            projects: Default::default(),
            admin: rooms::RoomControls::default(),
            leaving: None,
            presets: Default::default(),
            crew: crew::Crew::default(),
            cast: design::Cast::new(),
            latest: Arc::new(V::Null),
            inspected: Arc::new(V::Null),
            turn: None,
            replay: None,
            tab: 0,
            private_only: false,
            show_history: false,
            fonts_ready: None,
            session: None,
            hosted,
            native,
            desk: workbench::Desk::default(),
            reviews: Default::default(),
            views: views::Views::default(),
            motion: board_motion::Motion::default(),
            page_turn: Default::default(),
            cheer: Default::default(),
            finder: finder::Finder::default(),
            appearance: Appearance::default(),
            configured: None,
            hardware: Default::default(),
            poses: poses::Poses::new(),
            story: story::Story::default(),
            recall: history::Recall::default(),
            leaf: Default::default(),
            connected: false,
            locked: false,
            loading: true,
            busy_report: false,
            pending: false,
            refreshing: false,
            chat_query: String::new(),
            chat_filter: String::new(),
            message: String::new(),
            resources: Default::default(),
            tools: Default::default(),
            #[cfg(windows)]
            voice: Default::default(),
            error: String::new(),
            confirm: Default::default(),
            filter: String::new(),
            focus: String::new(),
            attached: None,
            picked_note: None,
            selected: String::new(),
            channel: String::new(),
            conversations: Default::default(),
            outgoing: None,
            find_chat: false,
            expanded_posts: Default::default(),
            clipboard_post: None,
            lane: 0,
            list: false,
            show_done: true,
            following: false,
            fit_lanes: false,
            followed: String::new(),
            creating: false,
            trail: Vec::new(),
            note: String::new(),
            notes: Default::default(),
            new_owner: String::new(),
            review_digest: String::new(),
            lab_project: None,
            draft: Draft::default(),
            modal_project: String::new(),
            scroll_to_end: true,
            preview: false,
            example_share: crate::limit::USUAL,
            quitting: false,
        }
    }

    #[cfg(feature = "preview")]
    pub fn preview_image(&mut self, ctx: &egui::Context, bytes: &[u8], size: [usize; 2]) {
        assert!(self.preview);
        let image = egui::ColorImage::from_rgba_unmultiplied(size, bytes);
        self.media = Some(crate::media::Media::example(ctx.load_texture(
            "board example",
            image,
            egui::TextureOptions::LINEAR,
        )));
        self.live.people.get_mut("opus").unwrap()["artifact"] =
            json!({"url":"/uploads/example.png","at":1});
        self.live.people.get_mut("codex").unwrap()["artifact"] =
            json!({"url":"/uploads/example.png","at":1});
    }
    /// Whether a word bursts across the page, or will once the room has saved
    /// the change.
    fn cheers(&self) -> bool {
        let next = self.confirm.next.as_ref();
        self.cheer.shows() || next.is_some_and(|(_, word)| !word.is_empty())
    }
    /// Lets the sample's controls work while nothing they send goes anywhere.
    #[cfg(feature = "preview")]
    pub fn detach(&mut self) {
        self.source = None;
        self.preview = false;
    }
    #[cfg(feature = "preview")]
    pub fn congratulate(&mut self) {
        self.cheer.say("Approved!");
    }
    /// Reports a copy that was saved at `path`.
    #[cfg(feature = "preview")]
    pub fn saved_copy(&mut self, path: &str) {
        self.confirm.show(resources::COPIED, path);
    }
    #[cfg(feature = "preview")]
    pub fn art_ready(&self) -> bool {
        self.cast.ready()
            && (self.appearance.style == Style::Console || self.poses.ready() == poses::COUNT)
    }
    fn switch_chat(&mut self, channel: &str) {
        if self.channel == channel {
            return;
        }
        let old = ChatDraft {
            message: std::mem::take(&mut self.message),
            attachment: self.resources.draft.take(),
            share: self.resources.share,
            quote: self.desk.quote.take(),
            route: self.desk.route,
            verdict: std::mem::take(&mut self.desk.verdict),
            manual: self.desk.manual_rounds,
            request: self.outgoing.take(),
        };
        if !self.channel.is_empty()
            && (!old.message.is_empty()
                || !old.attachment.is_null()
                || !old.verdict.is_empty()
                || old.quote.is_some()
                || old.request.is_some()
                || old.route != 1
                || old.manual)
        {
            self.conversations.insert(self.channel.clone(), old);
        }
        self.expanded_posts.clear();
        self.history_page = V::Null;
        self.channel = channel.to_owned();
        let current = self
            .conversations
            .remove(channel)
            .unwrap_or_else(|| ChatDraft {
                route: 1,
                ..Default::default()
            });
        self.message = current.message;
        self.resources.draft = current.attachment;
        self.resources.share = current.share;
        self.desk.quote = current.quote;
        self.desk.route = current.route;
        self.desk.verdict = current.verdict;
        self.desk.manual_rounds = current.manual;
        self.desk.end_round = false;
        self.outgoing = current.request;
        self.scroll_to_end = true;
    }
    fn busy(&self) -> bool {
        self.pending || self.dirty()
    }
    /// Whether leaving the open project would lose something typed.
    fn dirty(&self) -> bool {
        self.drafts()
            || self.hosted && !(self.admin.project_name.is_empty() && self.admin.repo.is_empty())
    }
    /// The same, apart from the form for a new project.
    fn drafts(&self) -> bool {
        self.creating
            || self.files.dirty()
            || self.resources.dirty()
            || self
                .conversations
                .values()
                .any(|d| !d.message.is_empty() || !d.attachment.is_null() || !d.verdict.is_empty())
            || self.tools.busy()
            || self.dictating()
            || !self.note.is_empty()
            || !self.notes.is_empty()
            || !self.message.is_empty()
            || self.hosted
                && (self.admin.lead_dirty
                    || self.desk.dirty()
                    || !self.admin.exceptions.is_empty()
                    || !self.admin.goal.is_empty()
                    || !self.admin.evidence.is_empty()
                    || !self.admin.review.is_empty()
                    || self
                        .admin
                        .limit
                        .as_ref()
                        .is_some_and(|v| v != &self.runtime["limits"]))
    }
    fn available(&self) -> bool {
        self.connected && !self.pending && !self.locked && !self.refreshing && !self.preview
    }
    fn send(&mut self, data: V) -> bool {
        if data["action"] == "pause" {
            self.tools.stop();
        }
        if let Some(s) = &self.session {
            if let Err(e) = s.submit(data) {
                self.error = e.to_string();
                false
            } else {
                true
            }
        } else {
            false
        }
    }
    fn change(&mut self, mut data: V) {
        if !self.available() {
            return;
        }
        if self.hosted {
            if matches!(
                field(&data, "action"),
                "create" | "update" | "accept" | "delegate" | "claim" | "release"
            ) {
                let updated = self
                    .board
                    .all
                    .get(field(&data, "task_id"))
                    .map(|c| &c.data["updated"]);
                data["native_view"] = json!({"project_id":self.board.project,"stream_id":self.board.stream,"rev":self.board.revision,"updated":updated});
            } else if data["action"] == "message" {
                data["project_id"] = json!(self.board.project);
                data["channel"] = json!(self.channel);
                if self.native {
                    if self
                        .outgoing
                        .as_ref()
                        .is_none_or(|(_, packet)| *packet != data)
                    {
                        match crate::workspace::nonce() {
                            Ok(id) => self.outgoing = Some((id, data.clone())),
                            Err(error) => {
                                self.error = error.to_string();
                                return;
                            }
                        }
                    }
                    if let Some((id, _)) = &self.outgoing {
                        data["request_id"] = json!(id);
                    }
                }
            }
        } else {
            data["rev"] = json!(self.board.revision);
        }
        if self.native {
            data["room"] = json!(self.board.project);
            data["stream"] = json!(self.board.stream);
            data["rev"] = json!(self.board.revision);
        }
        self.error.clear();
        self.pending = self.send(data);
    }
    fn refresh(&mut self) {
        if !self.refreshing && self.session.is_some() {
            self.refreshing = self.send(json!({"action":"refresh"}));
        }
    }
    fn trail(&mut self) {
        if self.native
            && self
                .board
                .all
                .get(&self.selected)
                .is_some_and(|c| c.owner() == "team")
        {
            self.send(json!({"action":"trail","stream":self.board.stream,"task_id":self.selected}));
        } else if !self.hosted && !self.selected.is_empty() {
            self.send(json!({"action":"trail","task_id":self.selected}));
        }
    }
    /// Keeps the open inspector note as a draft on the task it was written for.
    fn keep_note(&mut self) {
        let note = std::mem::take(&mut self.note);
        let digest = std::mem::take(&mut self.review_digest);
        if note.trim().is_empty() || self.selected.is_empty() {
            self.notes.remove(&self.selected);
        } else {
            self.notes.insert(self.selected.clone(), (note, digest));
        }
    }
    fn select(&mut self, id: &str) {
        self.new_owner.clear();
        self.admin.review.clear();
        self.lab_project = None;
        if self.selected != id {
            self.keep_note();
            if let Some((note, digest)) = self.notes.remove(id) {
                self.note = note;
                self.review_digest = digest;
            }
            self.attached = None;
            self.picked_note = None;
            self.inspected = if self.latest["id"] == id {
                self.latest.clone()
            } else {
                Arc::new(V::Null)
            };
            self.turn = None;
            self.replay = None;
            self.tab = 6;
        }
        self.desk.delay = 0;
        self.selected = id.into();
        self.trail.clear();
        self.trail();
    }
    #[cfg(feature = "preview")]
    pub fn apply_preview(&mut self, v: V) {
        assert!(self.preview);
        self.accept(v)
    }
    fn follow_project(&mut self, data: &V) -> bool {
        if !self.hosted || self.board.stream.is_empty() || data["project_id"] == self.board.project
        {
            return true;
        }
        if self.dirty() {
            self.connected = false;
            self.error =
                "Another view switched project. Copy your drafts before reopening this room."
                    .into();
            self.session = None;
            return false;
        }
        self.board = Board::default();
        self.live = Live::default();
        self.team = V::Null;
        self.motion.undo = None;
        self.reviews = Default::default();
        self.files = files::Files::default();
        self.resources = Default::default();
        self.tools = Default::default();
        #[cfg(windows)]
        {
            self.voice = Default::default();
        }
        self.admin = rooms::RoomControls::default();
        self.followed.clear();
        self.desk = workbench::Desk::default();
        self.views = views::Views::default();
        self.finder = finder::Finder::default();
        self.runtime = V::Null;
        self.crew.follow(&V::Null);
        self.leaving = None;
        self.presets = Default::default();
        self.settings = V::Null;
        self.selected.clear();
        self.channel.clear();
        self.conversations.clear();
        self.notes.clear();
        self.expanded_posts.clear();
        self.history_page = V::Null;
        self.clipboard_post = None;
        self.outgoing = None;
        self.filter.clear();
        self.focus.clear();
        self.new_owner.clear();
        self.still = None;
        self.connected = false;
        self.zoom = None;
        self.trail.clear();
        self.latest = Arc::new(V::Null);
        self.inspected = Arc::new(V::Null);
        self.review_digest.clear();
        self.chat_filter.clear();
        self.chat_query.clear();
        self.refresh();
        self.send(json!({"action":"management"}));
        true
    }
    fn accept(&mut self, mut v: V) {
        let data = v.get_mut("data").map(V::take).unwrap_or_default();
        match field(&v, "type") {
            "project_state" => {
                self.refreshing = false;
                if !self.hosted
                    && let Some(run) = v.get_mut("run")
                {
                    if self.latest["start"] != run["start"] {
                        self.turn = None;
                        self.replay = None;
                    }
                    self.latest = Arc::new(run.take());
                    if self.latest["id"] == self.selected {
                        self.inspected = self.latest.clone();
                    }
                }
                if !self.follow_project(&data) {
                    return;
                }
                match self.board.reset(data) {
                    Ok(()) => {
                        self.connected = true;
                        self.loading = false;
                        if !self.selected.is_empty() && !self.board.all.contains_key(&self.selected)
                        {
                            if self.note.is_empty() {
                                self.selected.clear()
                            } else {
                                self.error =
                                    "Task no longer available. Copy the pending note.".into();
                            }
                        }
                        self.drop_lost_notes();
                        self.trail();
                    }
                    Err(e) => {
                        self.connected = false;
                        self.error = e.to_string();
                    }
                }
            }
            "project_delta" => {
                let refresh_trail = !self.hosted
                    && !self.selected.is_empty()
                    && data["local_event"]["task"] == self.selected;
                match self.board.delta(data) {
                    Err(e) => {
                        self.error = e.to_string();
                        self.refresh();
                    }
                    Ok(()) if refresh_trail => self.trail(),
                    Ok(()) => {}
                }
            }
            "team" => self.team = data,
            "overview" => self.projects.receive(&data, self.clock),
            "runtime_state" => {
                if !self.follow_project(&data) {
                    return;
                }
                if self.admin.limit.as_ref() == Some(&self.runtime["limits"]) {
                    self.admin.limit = None;
                }
                let before = std::mem::replace(&mut self.runtime, data);
                self.crew.follow(&self.runtime["looks"]);
                self.reviews.passed(&before["messages"], &self.runtime["messages"]);
                self.drop_lost_notes();
                self.forget_absent(&before);
            }
            "settings" => {
                if self.native {
                    self.switch_chat(field(&data, "last_session"));
                } else if self.channel.is_empty() {
                    self.channel = field(&data, "last_session").to_owned();
                }
                self.settings = data;
            }
            "scene" if data["project_id"] == self.board.project => {
                self.live.people.clear();
                if self.native
                    && items(&data, "interactions").first().map(|l| &l["id"])
                        != self.live.links.front().map(|l| &l["id"])
                {
                    self.link_time = self.clock;
                }
                self.live.links.clear();
                for person in items(&data, "agents") {
                    self.live.person(person.clone());
                }
                for link in items(&data, "interactions").iter().rev() {
                    self.live.link(link.clone());
                }
            }
            "live" => match field(&data, "kind") {
                "agent" => self.live.person(data["agent"].clone()),
                "interaction" if self.live.link(data["interaction"].clone()) => {
                    self.link_time = self.clock;
                }
                _ => {}
            },
            "history" => {
                if let Some(V::Array(rows)) = v.get_mut("messages") {
                    // The native event is an ordered snapshot, not an append.
                    // Replaying an older chat must also evict closed messages.
                    let mut batch = std::mem::take(rows);
                    if self.native {
                        batch.retain(|row| self.owns(row));
                        if !self.live.replace_history(batch) {
                            self.error =
                                "The chat snapshot was out of order. Reopen this project.".into();
                        }
                    } else {
                        for row in batch {
                            if self.owns(&row) {
                                self.live.chat(row);
                            }
                        }
                    }
                }
            }
            "message" => {
                if self.owns(&data) {
                    self.live.chat(data);
                }
            }
            "clear" => {
                self.live
                    .messages
                    .retain(|m| !v["channel"].is_null() && m["channel"] != v["channel"]);
            }
            "runtime_draft" => {
                if self.owns(&data) && !self.live.say(&data, false) {
                    self.refresh();
                }
            }
            "speech" => {
                for r in items(&data, "runs") {
                    if self.owns(r) {
                        self.live.say(r, true);
                    }
                }
            }
            "runtime_end" | "runtime_message_end" => self.live.end(&data),
            "runtime_tool" | "runtime_focus" | "runtime_start" => {
                if self.owns(&data) {
                    self.live.notice(data);
                }
            }
            "management" => {
                if self.native {
                    let receipts = items(&data, "receipts");
                    let drafts = items(&self.runtime, "runs").iter().filter_map(|j| {
                        let sealed = j["sealed"] == 1;
                        let draft = if sealed { "" } else { j["draft"].as_str()? };
                        Some(crate::live::Speech {
                            run: field(j, "id").into(),
                            agent: field(j, "agent").into(),
                            text: draft.into(),
                            draft: true,
                            sealed,
                            ..Default::default()
                        })
                    });
                    self.live.speech = drafts
                        .chain(receipts.iter().map(|r| crate::live::Speech {
                            run: field(r, "run").into(),
                            message: r["id"].to_string(),
                            agent: field(r, "actor").into(),
                            text: field(&r["reply"]["report"], "text").into(),
                            ..Default::default()
                        }))
                        .collect();
                    self.live.tools = items(&data, "activity")
                        .iter()
                        .filter(|r| r["label"] != "Message")
                        .cloned()
                        .collect();
                }
                self.room_sync(data)
            }
            "browser" => {
                if v["stream"] == self.board.stream {
                    self.browser_reply(data);
                }
            }
            // Reading a message is no change that anything waits for.
            "resource" if v["op"] == "teammate" => {
                if v["stream"] == self.board.stream {
                    self.message_read(data);
                }
            }
            "resource" => {
                self.pending = false;
                if v["stream"] == self.board.stream && v["op"] == "message" {
                    if data["channel"] == self.channel
                        && let Some(post) = data["post"].as_i64()
                    {
                        let body = field(&data, "text").to_owned();
                        match field(&data, "action") {
                            "copy" => self.clipboard_post = Some(body),
                            "task" => {
                                self.modal_project = self.board.project.clone();
                                self.draft = Draft {
                                    title: body
                                        .lines()
                                        .find(|s| !s.trim().is_empty())
                                        .unwrap_or_default()
                                        .trim()
                                        .chars()
                                        .take(80)
                                        .collect(),
                                    details: body,
                                    ..Default::default()
                                };
                                self.creating = true;
                            }
                            _ => {
                                self.expanded_posts.insert(post, body);
                            }
                        }
                    }
                } else if v["stream"] == self.board.stream && v["op"] == "page_messages" {
                    if data["channel"] == self.channel && self.owns(&data) {
                        self.scroll_to_end = data["forward"] != true;
                        self.history_page = if items(&data, "messages").is_empty() {
                            V::Null
                        } else {
                            data
                        };
                    }
                } else if v["stream"] == self.board.stream && v["op"] == "member" {
                    self.leave_facts(data);
                } else if v["stream"] == self.board.stream && v["op"] == "teammates" {
                    self.reviews.more(&data);
                } else if v["stream"] == self.board.stream && v["op"] == "members" {
                    self.presets.receive(data);
                } else if v["stream"] == self.board.stream && v["op"] == "journal" {
                    if data["detail"].is_object() {
                        self.desk.detail = data["detail"].clone();
                    } else {
                        self.desk.detail = V::Null;
                        self.desk.history = data;
                    }
                } else if v["stream"] == self.board.stream
                    && let Err(e) = self.resources.receive(field(&v, "op"), data)
                {
                    self.error = e.to_string();
                }
            }
            "files" => {
                self.pending = false;
                if self.native && v["stream"] == self.board.stream {
                    self.files.receive(data);
                    self.page = Page::Files;
                }
            }
            "control_saved" => {
                self.confirm.say("Saved");
                if v["op"] == "repository" {
                    self.files = files::Files::default();
                }
                self.pending = false;
                self.projects.outdated();
                match field(&v, "op") {
                    "annotate" => self.resources.saved_note(),
                    "panel_reveal" | "panel_end" | "panel_next" | "panel_save" => {
                        self.desk.end_round = false;
                        if matches!(field(&v, "op"), "panel_end" | "panel_save") {
                            self.desk.verdict.clear();
                        }
                        self.scroll_to_end = true;
                    }
                    "steer_task" => self.note.clear(),
                    "move_card" | "delete_card" | "decide" | "answer" => {
                        if let Some(u) = self.motion.undo.as_mut() {
                            u.confirmed = true;
                        }
                        // A goal has no way back, but its approval bursts too.
                        if let Some((done, cheer)) = self.confirm.next.take() {
                            self.cheer.say(cheer);
                            self.confirm.say(done);
                        }
                        self.decided();
                    }
                    "drop_job" => self.decided(),
                    "undo_move" => {
                        self.confirm.say("Undone");
                        self.taken_back();
                    }
                    "skill" => self.desk.skill_source.clear(),
                    "lead" | "limits" if self.admin.direct => {}
                    "lead" => self.admin.lead_dirty = false,
                    "project_add" => {
                        self.admin.project_name.clear();
                        self.admin.repo.clear();
                        self.admin.preset.clear();
                    }
                    "review" | "followup" => {
                        self.note.clear();
                        self.admin.review.clear();
                    }
                    "limits" => self.admin.limit = None,
                    "exception" => {
                        self.admin.exceptions.remove(&self.admin.saving_exception);
                    }
                    "edit_member" => self.desk.saved("role"),
                    crate::workspace::room::members::LEFT => self.leaving = None,
                    op if op.starts_with("preset_") => self.presets.saved(op),
                    "spec" | "memory" | "decision" | "reference" | "blocker" | "add_member"
                    | "role" | "channel" | "resolve" | "project_rename" | "repository"
                    | "rename_chat" | "import_legacy" => self.desk.saved(field(&v, "op")),
                    "goal" => {
                        self.admin.goal.clear();
                        self.admin.rounds = 0;
                        self.admin.verify = false;
                        self.admin.evidence.clear();
                    }
                    _ => {}
                }
            }
            "room_error" => {
                self.pending = false;
                // It may be about another project, so the way to one goes on.
                self.projects.ask_later(self.clock);
                if self.motion.undo.as_ref().is_some_and(|u| !u.confirmed) {
                    self.motion.undo = None;
                }
                self.confirm.next = None;
                self.reviews.refused();
                self.error = field(&v, "text").into();
            }
            "saved" => {
                if self.native
                    && v["action"] == "message"
                    && v["request_id"].is_string()
                    && self
                        .outgoing
                        .as_ref()
                        .is_none_or(|(id, _)| v["request_id"] != *id)
                {
                    // Settings can switch the visible chat while its send is in flight.
                    // Acknowledge only the matching packet, including across a reconnect.
                    if let Some(draft) = self.conversations.values_mut().find(|d| {
                        d.request
                            .as_ref()
                            .is_some_and(|(id, _)| v["request_id"] == *id)
                    }) {
                        let (_, packet) = draft.request.take().unwrap();
                        if acknowledge_message(
                            &packet,
                            &mut draft.message,
                            draft.quote,
                            &draft.attachment,
                            draft.share,
                        ) {
                            draft.attachment = V::Null;
                            draft.share = false;
                            draft.quote = None;
                            if draft.route > 1 {
                                draft.route = 1;
                            }
                        }
                        if self.outgoing.is_none() {
                            self.pending = false;
                        }
                    }
                    return;
                }
                if v["action"] != "pause" {
                    self.pending = false;
                }
                // The page shows each of these, so they are only heard.
                self.confirm.say(match field(&v, "action") {
                    "file_task" => "Change queued",
                    "publish_file" => "Local branch saved",
                    "approve" => "Approved",
                    "revise" => "Feedback sent",
                    "message" => "Message sent",
                    "resume" => "Ready to connect",
                    "pause" => "Paused",
                    _ => "Saved",
                });
                match field(&v, "action") {
                    "file_task" => {
                        self.files.queued();
                        self.admin.tab = 4;
                        self.page = Page::Rooms;
                    }
                    "publish_file" | "approve" | "revise" if self.page == Page::Files => {
                        self.files.decision();
                        // A change opened from the page of all that waits
                        // leads back there, unless a branch comes next.
                        let away = std::mem::take(&mut self.reviews.away);
                        if v["action"] == "revise" && away {
                            // That page opens the next card and no longer has
                            // this one.
                            self.page = Page::Review;
                            let card = self.board.all.get(field(&v, "id"));
                            let title = card.map_or("", |c| field(&c.data, "title"));
                            self.confirm.show(format!("Sent back “{title}”"), "");
                        } else if v["action"] == "revise" {
                            self.admin.tab = 4;
                            self.page = Page::Rooms;
                        }
                    }
                    "update" if self.creating && self.draft.editing.is_some() => {
                        self.creating = false;
                        self.draft = Draft::default();
                        self.new_owner.clear();
                        self.trail();
                    }
                    "create" => {
                        self.creating = false;
                        self.draft = Draft::default();
                        self.filter.clear();
                        self.board.set_filter("");
                        self.new_owner.clear();
                        self.keep_note();
                        self.trail.clear();
                        self.inspected = Arc::new(V::Null);
                        self.tab = if self.native { 4 } else { 0 };
                        self.turn = None;
                        self.page = Page::Board;
                        self.attached = None;
                        self.picked_note = None;
                        self.lab_project = None;
                        self.selected = field(&v, "id").into();
                        self.trail();
                    }
                    "message" => {
                        let sent = if let Some((_, request)) = self.outgoing.take() {
                            acknowledge_message(
                                &request,
                                &mut self.message,
                                self.desk.quote,
                                &self.resources.draft,
                                self.resources.share,
                            )
                        } else {
                            self.message.clear();
                            true
                        };
                        if sent {
                            self.resources.clear_draft();
                            self.desk.quote = None;
                            if self.desk.route > 1 {
                                self.desk.route = 1;
                            }
                        }
                        self.history_page = V::Null;
                        self.scroll_to_end = true;
                    }
                    "pause" | "resume" => {}
                    _ => {
                        self.note.clear();
                        self.new_owner.clear();
                        self.review_digest.clear();
                    }
                }
                if v["action"] == "approve" {
                    self.cheer.say("Approved!");
                }
            }
            "refused" => {
                self.pending = false;
                self.confirm.next = None;
                self.reviews.refused();
                self.projects.stay(self.clock);
                self.error = field(&v, "text").to_owned();
                self.refresh();
            }
            "offline" => {
                self.connected = false;
                self.pending = false;
                self.confirm.next = None;
                self.reviews.refused();
                self.projects.stay(self.clock);
                self.error = field(&v, "text").to_owned();
                self.loading = false;
            }
            "trail"
                if v["task_id"] == self.selected
                    && (!self.native || v["stream"] == self.board.stream) =>
            {
                if let Some(view) = v.get_mut("run") {
                    self.inspected = Arc::new(view.take());
                    if self.native {
                        self.latest = self.inspected.clone();
                    }
                }
                if let V::Array(rows) = data {
                    self.trail = rows;
                }
            }
            "deployment_prepare" => {
                self.locked = true;
                self.send(json!({"action":"ack","id":v["id"],"busy":self.busy()}));
            }
            "deployment_release" => self.locked = false,
            "deployment_state" => self.locked = !v["id"].is_null(),
            _ => {}
        }
    }
    fn owns(&self, v: &V) -> bool {
        !self.hosted
            || (self.settings["project_id"] == self.board.project
                && items(&self.settings, "sessions")
                    .iter()
                    .any(|s| s["id"] == v["channel"]))
    }
    /// Faces for places that show them large.
    fn large_faces(&self) -> Option<design::Tiles> {
        match self.appearance.style {
            Style::Comic => self.poses.faces(self.cast.looks, self.beat()),
            Style::Console => self.cast.frame(0),
        }
    }
    /// Reloads faces and widget colours when the look changes.
    fn theme(&mut self, ctx: &egui::Context, p: Paint) {
        if self.configured != Some(self.appearance) {
            looks::theme(ctx, p);
            self.configured = Some(self.appearance);
        }
    }
    /// Changes how the app is drawn and remembers it for the next launch.
    pub fn set_appearance(&mut self, look: Appearance) {
        self.appearance = look;
        if !self.preview
            && let Err(e) = self.crew.save_appearance(look)
        {
            self.error = format!("Unable to save the look: {e}");
        }
    }

    /// Seconds that small movements go by, unless motion is off.
    fn beat(&self) -> Option<f32> {
        self.moving().then_some(self.clock as f32)
    }
    /// Where the open page is among the pages: all projects, then those of the
    /// open one in the order of their keys.
    fn place(&self) -> usize {
        match self.page {
            Page::Projects => 0,
            Page::Overview => 1,
            Page::Board => 2,
            Page::Review => 3,
            Page::Chat => 4,
            Page::Live => 5,
            Page::Files => 6,
            Page::Crew => 7,
            Page::Rooms if self.showing(Page::Rooms, "History") => 8,
            Page::Rooms => 9,
        }
    }
    /// Turns motion on or off and remembers it for the next launch.
    pub fn set_motion(&mut self, on: bool) {
        self.reduced = !on;
        if !self.preview
            && let Err(e) = self.crew.save_motion(on)
        {
            self.error = format!("Unable to save the motion setting: {e}");
        }
    }

    /// Pages that lay out modules of their own on the console's desk.
    fn bare(&self) -> bool {
        match self.page {
            Page::Overview => self.native,
            Page::Board => self.board_shown(),
            Page::Projects | Page::Review | Page::Crew | Page::Files => true,
            Page::Rooms => self.hosted && self.native,
            Page::Chat => !self.show_history || self.hosted,
            Page::Live => {
                self.hosted
                    && !(self.native && !self.team.is_null())
                    && !self.transcript
                    && !self.live.people.is_empty()
            }
        }
    }
    /// What a page lies on: a printed sheet, or the console's desk.
    fn sheet(&self, p: Paint, wide: bool) -> Frame {
        let inside = Margin::symmetric(if wide { 18 } else { 9 }, if wide { 14 } else { 10 });
        if !p.comic() {
            let desk = if wide { 12 } else { 8 };
            let frame = Frame::new().outer_margin(desk);
            return if self.bare() {
                frame
            } else {
                frame.inner_margin(inside)
            };
        }
        let frame = Frame::new().fill(p.base).inner_margin(inside);
        if !wide {
            return frame;
        }
        frame
            .outer_margin(Margin {
                left: 16,
                right: 16,
                top: 8,
                bottom: 16,
            })
            .corner_radius(3)
            .shadow(egui::Shadow {
                offset: [0, 6],
                blur: 18,
                spread: 0,
                color: C::from_black_alpha(115),
            })
    }
    /// Space around the panel at the right, in line with the page's own edge.
    fn beside(&self, p: Paint) -> Margin {
        let edge = self.sheet(p, true).outer_margin;
        Margin { left: 0, ..edge }
    }
    fn keep_running(&self) -> bool {
        self.native
            && !self.quitting
            && (self.runtime["link"]["background_work"] == true
                || self.runtime["paused"] != true
                    && items(&self.runtime, "jobs").iter().any(|j| {
                        j["state"] == "running"
                            || (j["state"] == "queued" && self.runtime["link"]["connected"] == true)
                    }))
    }
    fn handle_close(&self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        if self.keep_running() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        } else if self.place.as_ref().is_some_and(|p| !p.may_leave()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }
    /// Closes the window, also while there is work.
    fn quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        if let Some(place) = &self.place {
            place.leave();
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
    pub fn draw(&mut self, ctx: &egui::Context) {
        self.handle_close(ctx);
        if let Some(body) = self.clipboard_post.take() {
            ctx.copy_text(body);
        }
        self.clock = ctx.input(|i| i.time);
        if !self.preview
            && self.session.is_none()
            && let Some(source) = self.source.take()
        {
            if let Source::Hosted { port, ref token } = source {
                self.media = Some(crate::media::Media::start(port, token.clone(), ctx.clone()));
            }
            self.session = Some(Session::start(source, self.place.clone(), ctx.clone()));
        }
        for i in 0..64 {
            let Some(s) = &self.session else { break };
            match s.incoming.try_recv() {
                Ok(v)
                    if self.native
                        && matches!(field(&v, "type"), "install_release" | "shown_elsewhere") =>
                {
                    self.quit(ctx);
                    return;
                }
                Ok(v) => self.accept(v),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.session = None;
                    self.loading = false;
                    self.connected = false;
                    if self.error.is_empty() {
                        self.error = "Room connection closed.".into();
                    }
                    break;
                }
                Err(_) => break,
            }
            if i == 63 {
                ctx.request_repaint();
            }
        }
        if let Some(why) = crate::limit::trouble() {
            self.error = why.into();
        }
        if self.closed() {
            self.page = Page::Projects;
        }
        self.finish_arrival();
        if self.fonts_ready.is_none() {
            // On small displays let Windows fit the decorated window to
            // the actual work area, including taskbars and display scale.
            if !self.preview
                && ctx.input(|i| {
                    i.viewport()
                        .monitor_size
                        .is_some_and(|m| m.x < 1430. || m.y < 980.)
                })
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            }
            if !self.preview {
                match self.crew.load() {
                    Ok(look) => self.appearance = look,
                    Err(e) => self.error = format!("Unable to load display settings: {e}"),
                }
                // Until it is chosen here, motion follows Windows.
                if let Ok(Some(on)) = self.crew.motion() {
                    self.reduced = !on;
                }
            }
            design::fonts(ctx, self.appearance.style);
            self.fonts_ready = Some(self.appearance.style);
            ctx.request_repaint();
            return;
        }
        self.cast.looks = design::IDS.map(|key| self.crew.look(key));
        self.cast.prepare(ctx);
        if self.fonts_ready != Some(self.appearance.style) {
            design::fonts(ctx, self.appearance.style);
            self.fonts_ready = Some(self.appearance.style);
        }
        let mut p = self.appearance.paint();
        match self.appearance.style {
            Style::Comic => {
                self.poses.prepare(ctx);
                p.face = self.poses.faces(self.cast.looks, self.beat());
            }
            Style::Console => {
                p.face = self.cast.icon();
                p.kit = self.hardware.kit(ctx, p.light);
            }
        }
        self.theme(ctx, p);
        ctx.style_mut(|s| s.animation_time = if self.reduced { 0. } else { 0.16 });
        let wide = ctx.content_rect().width() >= task::WIDE;
        let paused = if self.hosted {
            self.runtime["paused"] == true
        } else {
            self.board.paused
        };
        let status = if self.preview {
            "Example"
        } else if self.loading {
            "Opening"
        } else if !self.connected {
            "Offline"
        } else if self.locked {
            "Deploying"
        } else if self.refreshing {
            "Refreshing"
        } else if paused {
            "Paused"
        } else if self.native && self.runtime["link"]["used"].is_null() && self.team.is_null() {
            "Room open"
        } else if self.hosted {
            "Connected"
        } else {
            "Local"
        };
        if self.native && !self.preview && !self.connected && self.board.project.is_empty() {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space((ui.available_height() * 0.38).max(4.));
                    if self.loading && self.error.is_empty() {
                        ui.spinner();
                        ui.heading("Opening project…");
                    } else {
                        /// Widest line of the reason, so that it stays easy to read.
                        const READABLE: f32 = 520.;
                        ui.heading("Couldn’t open project");
                        ui.allocate_ui(Vec2::new(ui.available_width().min(READABLE), 0.), |ui| {
                            ui.vertical_centered(|ui| ui.label(&self.error));
                        });
                        if self.session.is_none()
                            && let Some((path, create)) = &self.room_source
                            && ui.button("Try again").clicked()
                        {
                            self.source = Some(Source::Room {
                                path: path.clone(),
                                create: *create,
                            });
                            self.loading = true;
                            self.error.clear();
                            ctx.request_repaint();
                        }
                    }
                });
            });
            return;
        }
        // The ground around the printed sheet, or the desk under the modules.
        let under = ctx.layer_painter(egui::LayerId::background());
        if p.comic() {
            let ground = comic::Palette::new(self.appearance).ground;
            under.rect_filled(ctx.content_rect(), 0., ground);
        } else {
            console::desk(&under, ctx.content_rect(), p);
        }
        self.story.refresh(&self.board);
        self.navigation(ctx, p, status, paused);
        if !self.error.is_empty() {
            egui::TopBottomPanel::bottom("error")
                .frame(Frame::new().fill(p.rail).inner_margin(10))
                .show(ctx, |ui| self.refusal(ui, p));
        }
        let place = self.task_place(ctx.content_rect().size());
        if place == Some(task::Place::Beside) {
            egui::SidePanel::right("inspector")
                .resizable(true)
                .default_width(363.)
                .width_range(285.0..=480.0)
                .show_separator_line(false)
                .frame(design::boxed(p, 16).outer_margin(self.beside(p)))
                .show(ctx, |ui| {
                    ui.set_min_height(ui.available_height());
                    self.task_column(ui, p, task::Place::Beside)
                });
        }
        let first = motion::mark(&under);
        console::warm::begin(ctx, self.place());
        let page = egui::CentralPanel::default()
            .frame(self.sheet(p, wide))
            .show(ctx, |ui| {
                if !p.comic() && !self.bare() {
                    let edge = self.sheet(p, wide).inner_margin;
                    let r = ui.max_rect() + edge;
                    console::module(ui.painter(), r, p);
                    console::screws(ui.painter(), r, p);
                }
                match self.page {
                    Page::Projects => self.projects_page(ui, p),
                    Page::Rooms => self.rooms(ui, p),
                    Page::Crew => self.team_page(ui, p),
                    Page::Overview => self.overview(ui, p),
                    Page::Board if wide && self.board_shown() => self.board_view(ui, p),
                    Page::Board
                        if !wide
                            && !self.selected.is_empty()
                            && (items(&self.inspected, "turns").is_empty() || self.tab == 4) =>
                    {
                        let frame = if self.bare() && !p.comic() {
                            design::boxed(p, 14)
                        } else {
                            Frame::new()
                        };
                        frame.show(ui, |ui| {
                            ui.set_min_size(ui.available_size());
                            self.task_column(ui, p, task::Place::Alone)
                        });
                    }
                    Page::Board
                        if !self.selected.is_empty()
                            && !items(&self.inspected, "turns").is_empty() =>
                    {
                        self.insights(ui, p, !wide)
                    }
                    Page::Board if !self.selected.is_empty() => self.story(ui, p),
                    Page::Board => self.board_view(ui, p),
                    Page::Review => self.review_page(ui, p),
                    Page::Live => self.live_view(ui, p),
                    Page::Chat if self.show_history && !self.hosted => self.journal_feed(ui, p),
                    Page::Chat => self.chat_view(ui, p),
                    Page::Files => self.files_view(ui, p),
                }
                if p.comic() && wide {
                    let sheet = ui.max_rect() + self.sheet(p, wide).inner_margin;
                    let g = ui.painter().with_clip_rect(sheet);
                    comic::curl(&g, sheet, &comic::Palette::new(p.look));
                }
                ui.max_rect() + self.sheet(p, wide).inner_margin
            });
        let turns = p.comic() && self.moving();
        let paper = turns.then(|| comic::Palette::new(p.look));
        self.page_turn
            .show(ctx, first, page.inner, self.place(), paper.as_ref());
        if !p.comic() {
            console::warm::finish(ctx, page.inner);
        }
        self.cheer.show(ctx, p);
        if self.native {
            self.tools.poll();
            #[cfg(windows)]
            self.speech_panel(ctx, p);
            self.materials(ctx, p);
            self.monitor(ctx, p);
        }
        self.find_work(ctx, p);
        if self.creating {
            self.compose(ctx, p);
        }
        self.leave_window(ctx, p);
        self.preset_window(ctx, p);
        if let Some(tex) = &self.zoom {
            /// Share of the window an enlarged picture may fill.
            const FILL: f32 = 0.82;
            let most = ctx.content_rect().size() * FILL;
            let full = tex.size_vec2();
            let size = full * (most / full).min_elem().min(1.);
            let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
            design::dialog(ctx, p, "Preview", size.x, |ui| {
                ui.add(egui::Image::new(tex).fit_to_exact_size(size));
                close |= ui.button("Close").clicked();
            });
            if close {
                self.zoom = None;
            }
        }
        self.confirm.draw(ctx, p, page.inner);
        looks::show_focus(ctx, p);
        if self.hosted && self.connected && self.busy() != self.busy_report {
            let busy = self.busy();
            if self.send(json!({"action":"composing","busy":busy})) {
                self.busy_report = busy
            }
        }
    }
}
fn system_reduced_motion() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
        };
        let mut on: i32 = 1;
        // SAFETY: this action stores a BOOL in the supplied live i32.
        let ok = unsafe {
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0)
        };
        ok != 0 && on == 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

impl eframe::App for Studio {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        flush_hidden_uploads(ctx, frame);
        self.draw(ctx)
    }
}

// A minimized window has no surface to draw to, so egui-wgpu writes each
// frame's textures and vertices to the GPU queue and then skips the submit.
// Closing a busy room minimizes it while agents keep working and Live keeps
// animating, so those writes would pile up by gigabytes. Submitting nothing
// flushes them each frame without stopping the room's work.
fn flush_hidden_uploads(ctx: &egui::Context, frame: &eframe::Frame) {
    if ctx.input(|i| i.viewport().minimized) == Some(true)
        && let Some(render) = frame.wgpu_render_state()
    {
        render
            .queue
            .submit(std::iter::empty::<eframe::wgpu::CommandBuffer>());
    }
}

#[cfg(test)]
#[test]
fn closing_a_busy_room_minimizes_but_explicit_quit_still_exits() {
    let mut studio = Studio::new(Source::Room {
        path: Default::default(),
        create: false,
    });
    assert!(studio.page == Page::Board);
    studio.runtime = json!({"jobs":[{"state":"running"}],"paused":false});
    let place = OneWindow::of(std::path::Path::new("Room"));
    studio.place = Some(place.clone());
    let ctx = egui::Context::default();
    let mut input = egui::RawInput::default();
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .events
        .push(egui::ViewportEvent::Close);
    let result = ctx.run(input.clone(), |ctx| studio.handle_close(ctx));
    let controls = &result.viewport_output[&egui::ViewportId::ROOT].commands;
    assert!(controls.contains(&egui::ViewportCommand::CancelClose));
    assert!(controls.contains(&egui::ViewportCommand::Minimized(true)));
    assert!(!place.leaving(), "A second start brings it back");
    studio.quitting = true;
    assert!(!studio.keep_running());
    assert!(place.promise(), "A second start is sent to this window");
    let result = ctx.run(input.clone(), |ctx| studio.handle_close(ctx));
    let controls = &result.viewport_output[&egui::ViewportId::ROOT].commands;
    assert!(controls.contains(&egui::ViewportCommand::CancelClose));
    assert!(!place.leaving());
    studio.quit(&ctx);
    let result = ctx.run(input, |ctx| studio.handle_close(ctx));
    let controls = &result.viewport_output[&egui::ViewportId::ROOT].commands;
    assert!(!controls.contains(&egui::ViewportCommand::CancelClose));
    assert!(place.leaving() && !place.promise());
    studio.quitting = false;
    studio.runtime["jobs"][0]["state"] = json!("queued");
    assert!(!studio.keep_running());
    studio.runtime["link"] = json!({"connected":true});
    assert!(studio.keep_running());
    studio.runtime["paused"] = json!(true);
    assert!(!studio.keep_running());
    studio.runtime["link"]["background_work"] = json!(true);
    assert!(studio.keep_running());
}

#[cfg(test)]
#[test]
fn typing_during_send_keeps_the_next_message() {
    for switch in [false, true] {
        let mut s = Studio::new(Source::Room {
            path: Default::default(),
            create: false,
        });
        s.switch_chat("a");
        s.outgoing = Some((
            "r1".into(),
            json!({"action":"message","update":"one","channel":"a","quote":3}),
        ));
        s.pending = true;
        s.desk.quote = Some(3);
        s.message = "oneone more".into();
        if switch {
            s.switch_chat("b");
            s.message = "another channel".into();
        }
        s.accept(json!({"type":"saved","action":"message","request_id":"r1"}));
        if switch {
            assert_eq!(s.message, "another channel");
            s.switch_chat("a");
        }
        assert_eq!(s.message, "one more");
        assert!(s.desk.quote.is_none());
        assert!(s.outgoing.is_none());
    }
}

#[cfg(test)]
#[test]
fn changing_chat_keeps_its_attachment_and_late_ack_separate() {
    let mut studio = Studio::new(Source::Room {
        path: Default::default(),
        create: false,
    });
    let settings = |name: &str| json!({"type":"settings","data":{"last_session":name}});
    studio.accept(settings("general"));
    assert_eq!(studio.desk.route, 1);
    studio.resources.draft = json!({"name":"unpublished.txt"});
    studio.resources.share = true;
    studio.desk.quote = Some(4);
    studio.desk.route = 3;
    studio.accept(settings("correspondence"));
    assert!(
        studio.resources.draft.is_null() && !studio.resources.share && studio.desk.quote.is_none()
    );
    assert_eq!(studio.desk.route, 1);
    studio.message = "Newer text".into();
    studio.outgoing = Some(("right".into(), json!({"update":"Newer text"})));
    studio.accept(json!({"type":"saved","action":"message","request_id":"late"}));
    assert_eq!(studio.message, "Newer text");
    studio.accept(settings("general"));
    assert_eq!(studio.resources.draft["name"], "unpublished.txt");
    assert!(studio.resources.share);
    assert_eq!(studio.desk.quote, Some(4));
    assert_eq!(studio.desk.route, 3);
    studio.accept(settings("correspondence"));
    assert_eq!(studio.message, "Newer text");
    studio.accept(json!({"type":"saved","action":"message","request_id":"right"}));
    assert!(studio.message.is_empty());
}

#[test]
fn late_message_ack_follows_the_draft() {
    let chat = |id: &str| json!({"type":"settings","data":{"last_session":id}});
    let ack = json!({"type":"saved","action":"message","request_id":"request-a"});
    for edited in [false, true] {
        let mut s = Studio::new(Source::Room {
            path: Default::default(),
            create: false,
        });
        s.accept(chat("a"));
        s.message = "first draft".into();
        s.desk.quote = Some(12);
        s.resources.draft = json!({"name":"a.png","hash":"first"});
        s.outgoing = Some((
            "request-a".into(),
            json!({"channel":"a","action":"message","update":s.message,"quote":12,"attachment":s.resources.draft}),
        ));
        s.pending = true;
        if edited {
            s.resources.draft["hash"] = json!("new");
        }
        s.accept(chat("b"));
        s.message = "separate draft".into();
        s.accept(ack.clone());
        assert_eq!(s.message, "separate draft");
        assert!(!s.pending);
        s.accept(chat("a"));
        assert!(s.outgoing.is_none());
        if edited {
            assert_eq!(s.resources.draft["hash"], "new");
            assert_eq!(s.message, "first draft");
            assert_eq!(s.desk.quote, Some(12));
        } else {
            assert!(s.message.is_empty() && s.desk.quote.is_none() && s.resources.draft.is_null());
        }
        s.message = "after".into();
        s.pending = true;
        s.accept(ack.clone());
        assert!(s.pending);
        assert_eq!(s.message, "after");
    }
}
