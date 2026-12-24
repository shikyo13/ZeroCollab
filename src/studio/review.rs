//! Everything that waits for the owner on one page: a list of the cards, and
//! the open one with its whole text, a field for the owner's words and the keys
//! that decide it. Messages between teammates are read here too, since the
//! board does not have them. Each look draws the parts; what they do is the
//! same.
use super::{
    board_motion::MoveUndo, board_view::age, crew::Look, dashboard::sentence, design::*, *,
};
use crate::board::Card;
use egui::{Align2, CollapsingHeader, Id, Rect, ScrollArea, Shape, TextEdit, Ui, pos2, vec2};

/// Least width of the page with room for the list beside a card.
const SPLIT: f32 = 660.;
/// The list's share of the page, and its least and greatest width.
const LIST: (f32, f32, f32) = (0.3, 230., 560.);
/// Least room for a card and what was asked beside it, and the least share and
/// width of the latter. It gets all that the card has no use for.
const BESIDE: (f32, f32, f32) = (1180., 0.36, 380.);
/// Widest lines of what was asked.
const BRIEF: f32 = 860.;
const GAP: f32 = 12.;
/// Least height of the open card, so that its keys stay in one place while
/// short texts are worked through.
const LEAST: f32 = 470.;
/// Below this height the keys and the field take less room.
const LOW: f32 = 430.;
const TALL: Foot = Foot {
    above: 14.,
    field: 62.,
    between: 12.,
    key: 58.,
    below: 17.,
};
const SHORT: Foot = Foot {
    above: 8.,
    field: 38.,
    between: 8.,
    key: 42.,
    below: 10.,
};
/// Seconds the other cards take to move up when one leaves the list.
const GLIDE: f32 = 0.25;
/// Entries of a card's history on this page.
const HISTORY: usize = 30;

/// Why a card is on this page.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// An agent asked something and stopped.
    Question,
    /// The room held the work.
    Stopped,
    /// A result to decide.
    Review,
    /// A message between teammates that nobody answers.
    Stuck,
    /// One that has its answer. It is only there to be read, like the next two.
    Answered,
    /// One that was closed without an answer.
    Closed,
    /// One on its way.
    Sent,
}
impl Kind {
    pub fn of(entry: &V) -> Self {
        match field(entry, "kind") {
            "question" => Self::Question,
            "stopped" => Self::Stopped,
            "stuck" => Self::Stuck,
            "answered" => Self::Answered,
            "closed" => Self::Closed,
            "sent" => Self::Sent,
            _ => Self::Review,
        }
    }
    /// What its agent did, after the agent's name.
    pub fn did(self) -> &'static str {
        match self {
            Self::Question => "asks",
            Self::Stopped => "stopped",
            Self::Review => "finished",
            Self::Stuck => "waits for an answer",
            Self::Answered => "answered",
            Self::Closed => "got no answer",
            Self::Sent => "asked",
        }
    }
    /// Whether nothing is to decide.
    fn quiet(self) -> bool {
        matches!(self, Self::Answered | Self::Closed | Self::Sent)
    }
    /// The key that leads to it from elsewhere.
    pub fn key(self) -> &'static str {
        if self == Self::Question {
            "Answer"
        } else {
            "Look closer"
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Question => "Question",
            Self::Stopped => "Stopped",
            Self::Review => "Finished",
            Self::Stuck => "Stuck message",
            Self::Answered => "Answered",
            Self::Closed => "Closed",
            Self::Sent => "On its way",
        }
    }
}

/// What the page remembers.
#[derive(Default)]
pub struct Reviews {
    /// The card on the page.
    open: String,
    /// A card to open once it is on the list again.
    wanted: String,
    /// The cards that waited when the page was last drawn.
    order: Vec<String>,
    /// The card whose decision the room is saving.
    sent: String,
    /// The card and words of a decision that is being taken back.
    back: Option<(String, String)>,
    /// How often a key was pressed that needs words first, since there were
    /// any.
    lacks: u32,
    /// The field takes the keyboard when it is drawn next. The release of the
    /// mouse on a key would take it away again in the same frame.
    write: bool,
    /// The messages between teammates are unfolded.
    unfolded: bool,
    /// Closed messages from before those the room publishes, the latest first.
    older: Vec<V>,
    /// The message that was opened last, with all there is to read about it.
    read: V,
    /// The message the room was asked for.
    asked: String,
    /// A card that was asked for and is not on the board, and where on its page
    /// to go if it is no message.
    found: Option<(String, usize)>,
    /// A narrow window shows the list instead of the card.
    listed: bool,
    /// The open card has to come into view in the list.
    reveal: bool,
    /// The changed files of a card were opened from here.
    pub away: bool,
}
impl Reviews {
    /// Keeps the closed messages that newer ones push out of what the room
    /// publishes, so that none is missing between those and the older ones.
    pub fn passed(&mut self, before: &V, now: &V) {
        let now = items(now, "entries");
        let gone = items(before, "entries")
            .iter()
            .filter(|e| !now.iter().any(|n| n["id"] == e["id"]));
        self.older.splice(0..0, gone.cloned().collect::<Vec<_>>());
        // One that is not closed yet may have moved on.
        if !matches!(field(&self.read, "kind"), "answered" | "closed") {
            self.asked.clear();
        }
    }
    /// More of the closed messages.
    pub fn more(&mut self, page: &V) {
        self.older.extend(items(page, "entries").iter().cloned());
    }
    fn show(&mut self, id: &str) {
        self.open = id.to_owned();
        self.wanted.clear();
        self.lacks = 0;
        self.listed = false;
        self.reveal = true;
    }
    /// The room refused the last decision, so its words stay in the field.
    pub fn refused(&mut self) {
        self.sent.clear();
        self.back = None;
    }
    /// Keeps a card on the page. When the open one was decided, the one that
    /// followed it opens.
    fn follow(&mut self, waiting: Vec<String>, messages: &[Entry]) {
        let read = field(&self.read, "id").to_owned();
        let here = |id: &String| {
            waiting.contains(id) || messages.iter().any(|e| e.id == *id) || !read.is_empty() && *id == read
        };
        if here(&self.wanted) {
            let id = std::mem::take(&mut self.wanted);
            self.show(&id);
        }
        if !here(&self.open) {
            let left = self.order.iter().position(|id| *id == self.open);
            let after = &self.order[left.map_or(self.order.len(), |i| i + 1)..];
            let next = after.iter().find(|id| waiting.contains(id));
            let next = next.or(waiting.first()).cloned().unwrap_or_default();
            let (listed, wanted) = (self.listed, std::mem::take(&mut self.wanted));
            self.show(&next);
            (self.listed, self.wanted) = (listed, wanted);
        }
        self.order = waiting;
    }
}

/// A card in the list.
pub struct Entry {
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub who: String,
    /// The robot, or none for the team and nobody.
    pub look: Option<Look>,
    pub age: String,
}
impl Entry {
    /// Who did what, and how long ago.
    pub fn news(&self) -> String {
        if self.who.is_empty() {
            return format!("{}, {}", self.kind.name(), self.age);
        }
        format!("{} {}, {}", sentence(&self.who), self.kind.did(), self.age)
    }
}
/// What somebody says on the open card.
pub struct Said {
    pub who: String,
    pub look: Option<Look>,
    /// After the name, when there is more than one.
    pub did: &'static str,
    pub text: String,
}
/// What there is to decide on.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Proof {
    /// The result is the one that was handed in.
    Sound,
    /// Nothing was handed in with the card.
    Missing,
    /// There is a result, and it fails its check.
    Changed,
    /// Files that changed, which are decided where they can be read.
    Files(String),
}
/// The open card.
pub struct Sheet {
    card: Arc<Card>,
    pub kind: Kind,
    pub title: String,
    pub who: String,
    pub look: Option<Look>,
    /// Its priority and how long it waits.
    pub facts: String,
    /// What the owner is asked to do.
    pub ask: String,
    pub said: Vec<Said>,
    /// It is a message between teammates and not on the board.
    message: bool,
    /// Why there is less to see or to press than usual, and whether that
    /// keeps the card from being approved.
    pub note: Option<(&'static str, bool)>,
    proof: Proof,
}
/// Heights of the field and the keys that decide, and the room around them.
struct Foot {
    above: f32,
    field: f32,
    between: f32,
    key: f32,
    below: f32,
}
/// The sign on a key that decides.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    Yes,
    No,
    /// Work goes on.
    Go,
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum Choice {
    Open(String),
    Fold,
    List,
    Approve,
    Changes,
    Answer,
    Drop,
    More,
    Files,
    Board,
    Run,
    Copy,
}

/// The two voices in a result that a teammate has checked.
fn voices(result: &str) -> Option<[(&str, &str); 2]> {
    let (maker, rest) = result.strip_prefix("Delivered by @")?.split_once("\n\n")?;
    let (made, rest) = rest.rsplit_once("\n\nReviewed by @")?;
    let (checker, check) = rest.split_once("\n\n")?;
    let handle = |s: &str| !s.is_empty() && !s.contains(char::is_whitespace);
    (handle(maker) && handle(checker)).then_some([(maker, made), (checker, check)])
}

impl Studio {
    fn listed(&self, list: &str, id: &str) -> Option<&V> {
        items(&self.runtime, list).iter().find(|w| w["id"] == id)
    }
    /// Whether a card waits for the owner.
    pub(super) fn waits(&self, id: &str) -> bool {
        self.listed("waiting", id).is_some()
    }
    /// Whether a card is on this page. A message on its way is only here once
    /// it was read, see [`look_up`](Self::look_up).
    pub(super) fn asks(&self, id: &str) -> bool {
        self.waits(id)
            || self.between().any(|m| m["id"] == id)
            || !id.is_empty() && self.reviews.read["id"] == id
    }
    /// Closed messages between teammates, the latest first.
    fn between(&self) -> impl Iterator<Item = &V> {
        let new = items(&self.runtime["messages"], "entries");
        let older = self.reviews.older.iter();
        new.iter()
            .chain(older.filter(move |o| !new.iter().any(|n| n["id"] == o["id"])))
    }
    /// Asks the room for a message with its words. This changes nothing, so
    /// what else is going on does not wait for it.
    fn ask_for(&mut self, id: &str) -> bool {
        self.send(json!({"action":"resource","op":"teammate","body":{"task_id":id},
            "room":self.board.project,"stream":self.board.stream}))
    }
    /// Opens a card that the board does not have, if the room says that it is a
    /// message. Whether the room was asked.
    pub(super) fn look_up(&mut self, id: &str, tab: usize) -> bool {
        let asked = self.native && self.ask_for(id);
        if asked {
            self.reviews.found = Some((id.to_owned(), tab));
        }
        asked
    }
    /// The room answered with a message, or with the word that it is none.
    pub(super) fn message_read(&mut self, message: V) {
        let id = field(&message, "id").to_owned();
        let looked_up = self.reviews.found.take_if(|(card, _)| *card == id);
        if message["none"] == true {
            if let Some((id, tab)) = looked_up {
                self.show_task(&id, tab);
            }
            return;
        }
        if looked_up.is_some() || self.reviews.open == id {
            self.reviews.asked = id.clone();
            self.reviews.read = message;
        }
        if looked_up.is_some() {
            self.open_review(&id);
        }
    }
    /// Drafts for cards that are gone would never be sent or shown again. One
    /// for a message lives as long as the message waits for the owner.
    pub(super) fn drop_lost_notes(&mut self) {
        let lost = |id: &String| !self.board.all.contains_key(id) && !self.waits(id);
        let gone: Vec<String> = self.notes.keys().filter(|id| lost(id)).cloned().collect();
        for id in gone {
            if let Some((note, _)) = self.notes.remove(&id) {
                self.error = format!(
                    "What you wrote a draft for no longer waits or is gone. The draft was: {note}"
                );
            }
        }
    }
    /// The card of an entry on this page. A message brings its own.
    pub(super) fn card_of(&self, entry: &V) -> Option<Arc<Card>> {
        match self.board.all.get(field(entry, "id")) {
            Some(card) => Some(card.clone()),
            None => Card::new(entry["card"].clone()).ok().map(Arc::new),
        }
    }
    pub(super) fn open_review(&mut self, id: &str) {
        self.reviews.show(id);
        self.open_reviews();
    }
    /// Opens the page where it was left.
    pub(super) fn open_reviews(&mut self) {
        // Keeps what was written on the board as this page's draft.
        self.select("");
        self.replay = None;
        self.page = Page::Review;
    }

    fn face_of(&self, who: &str) -> Option<Look> {
        (!matches!(who, "" | "team" | "user" | "room")).then(|| self.crew.look(who))
    }
    fn entries<'a>(&'a self, list: impl Iterator<Item = &'a V>) -> Vec<Entry> {
        let read = |w: &V| {
            let id = field(w, "id");
            // What teammates ask each other is not on the board.
            let title = match self.board.all.get(id) {
                Some(card) => field(&card.data, "title"),
                None => w["card"]["title"].as_str()?,
            };
            Some(Entry {
                id: id.into(),
                kind: Kind::of(w),
                title: title.into(),
                who: field(w, "by").into(),
                look: self.face_of(field(w, "by")),
                age: age(w["at"].as_f64().unwrap_or_default()),
            })
        };
        list.filter_map(read).collect()
    }
    fn open_sheet(&self) -> Option<Sheet> {
        let id = &self.reviews.open;
        if id.is_empty() {
            return None;
        }
        let read = Some(&self.reviews.read).filter(|r| r["id"] == *id);
        let entry = self.listed("waiting", id).or(read);
        let entry = entry.or_else(|| self.between().find(|m| m["id"] == *id))?;
        let mut card = self.card_of(entry)?;
        let kind = Kind::of(entry);
        let who = field(entry, "by").to_owned();
        let message = entry["message"] == true;
        let mut asked = String::new();
        if message {
            let mut data = card.data.clone();
            // Its history comes with the whole of it.
            if let Some(read) = read {
                data["updates"] = read["card"]["updates"].clone();
            }
            // Without an answer the question itself is what there is to read.
            if matches!(kind, Kind::Stuck | Kind::Closed | Kind::Sent)
                && let V::String(words) = data["details"].take()
            {
                asked = words;
            }
            card = Arc::new(Card::new(data).ok()?);
        }
        let t = &card.data;
        let deciding = kind == Kind::Review;
        let result = t["evidence"].as_str().filter(|_| deciding);
        let proof = if !deciding || result.is_some() && !t["edit"].is_object() {
            Proof::Sound
        } else if t["edit"].is_object() {
            Proof::Files(field(&t["edit"], "path").into())
        } else if t["submitted"].is_null() {
            Proof::Missing
        } else {
            Proof::Changed
        };
        let say = |who: &str, did, text: &str| Said {
            who: who.into(),
            look: self.face_of(who),
            did,
            text: text.trim().into(),
        };
        let words = result.unwrap_or(field(entry, "text"));
        // Without a result it is the last that anybody wrote on the card.
        let (writer, did) = match field(entry, "wrote") {
            "" => (who.as_str(), ""),
            other => (other, "wrote"),
        };
        let also = field(entry, "also");
        let said = match voices(words) {
            _ if !asked.is_empty() => vec![say(field(entry, "asker"), "", &asked)],
            _ if kind == Kind::Closed || kind == Kind::Stuck => Vec::new(),
            _ if !also.is_empty() => vec![say(&who, "answered", words), say(&who, "added", also)],
            Some([(maker, made), (checker, check)]) => vec![
                say(maker, "delivered", made),
                say(checker, "checked it", check),
            ],
            None if words.trim().is_empty() => Vec::new(),
            None => vec![say(writer, did, words)],
        };
        let name = if who.is_empty() {
            "This card".to_owned()
        } else {
            sentence(&who)
        };
        let ask = match (kind, &proof) {
            (Kind::Question, _) if message => format!(
                "{name} needs your answer to go on with what {} asked.",
                sentence(field(entry, "asker"))
            ),
            (Kind::Question, _) => {
                let asks = if said.is_empty() {
                    "put this card on Blocked"
                } else {
                    "asks you something"
                };
                match field(entry, "goes_on") {
                    "" => format!("{name} {asks} and waits for your answer."),
                    owner => {
                        let owner = sentence(owner);
                        format!("{name} {asks}. {owner} goes on with your answer.")
                    }
                }
            }
            (Kind::Stopped, _) => {
                format!("{name} stopped. Let it go on, or write what to do differently.")
            }
            (Kind::Answered, _) => format!(
                "{name} answered {}. Nobody waits for you.",
                sentence(field(entry, "asker"))
            ),
            (Kind::Closed, _) => format!("{name} got no answer to this. {words}"),
            (Kind::Stuck | Kind::Sent, _) => {
                let holder = field(entry, "holder");
                let holder = if holder.is_empty() {
                    String::new()
                } else {
                    format!(" {}", sentence(holder))
                };
                if kind == Kind::Sent {
                    format!("{name} asked{holder} this and gets the answer without you.")
                } else {
                    format!("{name} asked{holder} this and has no answer. {words}")
                }
            }
            (_, Proof::Files(path)) => format!(
                "{name} changed {path}. Look at the change, then approve it or send it back."
            ),
            (_, Proof::Changed) => {
                format!("{name} says it is done. Request changes to get a new result.")
            }
            _ if who.is_empty() => {
                "This card is finished. Approve it, or write what should change.".into()
            }
            _ => format!("{name} is done. Approve it, or write what should change."),
        };
        let note = match (&proof, said.is_empty()) {
            (Proof::Missing, false) => Some((
                "No file was attached to this card. You can still decide.",
                false,
            )),
            (Proof::Missing, true) => Some((
                "Nothing was written and no file was attached to this card. You can still decide.",
                false,
            )),
            (Proof::Changed, _) => Some((
                "This result is not the one that was handed in, so it cannot be approved.",
                true,
            )),
            _ if kind == Kind::Question && said.is_empty() => {
                Some(("Nothing was written with it.", false))
            }
            _ => None,
        };
        let waits = age(entry["at"].as_f64().unwrap_or_default());
        Some(Sheet {
            kind,
            title: field(t, "title").into(),
            look: self.face_of(&who),
            facts: if message {
                waits
            } else {
                format!("{}, {waits}", priority::name(card.priority))
            },
            message,
            who,
            ask,
            said,
            note,
            proof,
            card,
        })
    }

    pub(super) fn review_page(&mut self, ui: &mut Ui, p: Paint) {
        let waiting = self.entries(items(&self.runtime, "waiting").iter());
        let answered = self.entries(self.between());
        let before = self.reviews.open.clone();
        let now = waiting.iter().map(|e| e.id.clone()).collect();
        self.reviews.follow(now, &answered);
        self.left_unsent(&before);
        let sheet = self.open_sheet();
        // A message on the list is only its title until it is opened.
        if sheet.as_ref().is_some_and(|s| s.message) && self.reviews.asked != self.reviews.open {
            let id = self.reviews.open.clone();
            self.ask_for(&id);
            self.reviews.asked = id;
        }
        let area = ui.available_rect_before_wrap();
        let wide = area.width() >= SPLIT;
        let list = !(waiting.is_empty() && answered.is_empty());
        let place = waiting.iter().position(|e| e.id == self.reviews.open);
        let count = match (place, waiting.len()) {
            (_, 0) => String::new(),
            (Some(i), n) if !wide && !self.reviews.listed => format!("{} of {n}", i + 1),
            (_, 1) => "1 card".into(),
            (_, n) => format!("{n} cards"),
        };
        let back = !wide && list && !self.reviews.listed;
        let head = heading(ui, &count, back, p);
        let mut choice = head.inner.then_some(Choice::List);
        let body = area.with_min_y(head.response.rect.bottom() + GAP * 0.75);
        let mut at = |r: Rect| ui.new_child(egui::UiBuilder::new().max_rect(r));
        if wide && list {
            let (share, least, most) = LIST;
            let width = (area.width() * share).clamp(least, most);
            let left = body.with_max_x(body.left() + width);
            let right = body.with_min_x(left.right() + GAP);
            choice = self
                .waiting_list(&mut at(left), &waiting, &answered, p)
                .or(choice);
            choice = self.open_card(&mut at(right), sheet.as_ref(), p).or(choice);
        } else if list && self.reviews.listed {
            choice = self
                .waiting_list(&mut at(body), &waiting, &answered, p)
                .or(choice);
        } else {
            choice = self.open_card(&mut at(body), sheet.as_ref(), p).or(choice);
        }
        ui.advance_cursor_after_rect(area);
        let edge = head.response.rect;
        let spot = pos2(edge.right() - 10., edge.center().y);
        self.undo_notice(ui, p, Align2::RIGHT_CENTER, spot);
        if let Some(choice) = choice {
            self.act_on(choice, sheet.as_ref(), ui.ctx());
        }
    }
    /// Says where the owner's words are when their card left on its own.
    fn left_unsent(&mut self, before: &str) {
        let gone = !before.is_empty() && before != self.reviews.open && !self.asks(before);
        if gone
            && before != self.reviews.sent
            && self.notes.contains_key(before)
            && let Some(card) = self.board.all.get(before)
        {
            let title = field(&card.data, "title");
            // It must not go unread, because their words were not sent.
            self.error =
                format!("“{title}” no longer waits for you. What you wrote is kept on its card.");
        }
    }

    fn waiting_list(
        &mut self,
        ui: &mut Ui,
        waiting: &[Entry],
        answered: &[Entry],
        p: Paint,
    ) -> Option<Choice> {
        let mut choice = None;
        let reveal = std::mem::take(&mut self.reviews.reveal);
        let page = motion::appeared(ui.ctx(), Id::new("waiting list"));
        let glide = if motion::on(ui.ctx()) { GLIDE } else { 0. };
        ScrollArea::vertical()
            .id_salt("waiting-list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // A card that jumps in stays off the one beside the list.
                let clip = ui.clip_rect();
                let side = ui.max_rect().expand2(vec2(GAP / 2., 0.));
                ui.set_clip_rect(clip.intersect(across(side, clip)));
                ui.spacing_mut().item_spacing.y = 8.;
                let top = ui.cursor().top();
                let mut card = |ui: &mut Ui, e: &Entry| {
                    let height = match p.look.style {
                        Style::Comic => comic::review::ENTRY,
                        Style::Console => console::review::ENTRY,
                    };
                    let place = block(ui, height);
                    let id = Id::new(("waiting card", &e.id));
                    // The others close the gap a decided card leaves.
                    let y = place.top() - top;
                    let seen = ui.ctx().animate_value_with_time(id, y, glide);
                    let shown = place.translate(vec2(0., seen - y));
                    let since = motion::appeared(ui.ctx(), id.with("since"));
                    let res = hit(ui, place, &e.title, ("waiting", &e.id));
                    let open = e.id == self.reviews.open;
                    if open && reveal {
                        ui.scroll_to_rect(place, None);
                    }
                    let press = if open {
                        looks::Press::Chosen
                    } else if res.is_pointer_button_down_on() {
                        looks::Press::Down
                    } else if res.hovered() {
                        looks::Press::Hover
                    } else {
                        looks::Press::Up
                    };
                    let g = ui.painter();
                    let from = motion::mark(g);
                    match p.look.style {
                        Style::Comic => comic::review::entry(g, shown, press, e, p),
                        Style::Console => console::review::entry(g, shown, press, e, p),
                    }
                    if since + 0.1 < page {
                        motion::pop(g, from, shown.center(), since);
                    }
                    if res.on_hover_text(&e.title).clicked() {
                        choice = Some(Choice::Open(e.id.clone()));
                    }
                };
                for e in waiting {
                    card(ui, e);
                }
                if answered.is_empty() {
                    return;
                }
                let unfolded = self.reviews.unfolded;
                let r = block(ui, 36.);
                let known = answered.len() as u64;
                let total = self.runtime["messages"]["total"].as_u64().unwrap_or(known);
                let words = format!("Between teammates: {}", total.max(known));
                let purpose = if unfolded { Use::On } else { Use::Plain };
                let fold = button(ui, r.shrink2(vec2(2., 1.)), &words, "", p, purpose);
                if unfolded {
                    ui.colored_label(p.quiet, "They asked each other. Nobody waits for you.");
                    for e in answered {
                        card(ui, e);
                    }
                    if total > known {
                        let r = block(ui, 36.).shrink2(vec2(2., 1.));
                        if button(ui, r, "Show older ones", "", p, Use::Plain) {
                            choice = Some(Choice::More);
                        }
                    }
                }
                if fold {
                    choice = Some(Choice::Fold);
                }
                ui.add_space(4.);
            });
        choice
    }

    /// The open card, and what was asked beside it where there is room.
    fn open_card(&mut self, ui: &mut Ui, sheet: Option<&Sheet>, p: Paint) -> Option<Choice> {
        let area = ui.available_rect_before_wrap();
        let Some(s) = sheet else {
            let art = self.art();
            // The word for the last approval has the page to itself first.
            let clear = !self.cheers();
            let pressed = match p.look.style {
                Style::Comic => comic::review::clear(ui, area, clear, &art, p),
                Style::Console => console::review::clear(ui, area, clear, p),
            };
            return pressed.then_some(Choice::Board);
        };
        let (room, share, least) = BESIDE;
        let brief = !field(&s.card.data, "details").is_empty()
            || !field(&s.card.data, "next_action").is_empty()
            || !items(&s.card.data, "updates").is_empty();
        if area.width() < room || !brief {
            return self.card_at(ui, area, s, brief, p);
        }
        let widest = match p.look.style {
            Style::Comic => comic::review::WIDEST,
            Style::Console => console::review::WIDEST,
        };
        let side = (area.width() * share).max(least);
        let left = area.with_max_x(area.left() + (area.width() - side - GAP).min(widest));
        self.brief_beside(ui, area.with_min_x(left.right() + GAP), s, p);
        self.card_at(ui, left, s, false, p)
    }
    /// What was asked, in a box as high as its text.
    fn brief_beside(&self, ui: &mut Ui, area: Rect, s: &Sheet, p: Paint) {
        // The text's height is known from the frame before.
        let id = Id::new(("height of the brief", s.card.id()));
        let known: f32 = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        let r = area.with_max_y(area.top() + known.max(LEAST).min(area.height()));
        let inside = captioned(ui, r, "What was asked", p);
        let mut text = ui.new_child(egui::UiBuilder::new().max_rect(inside));
        let shown = ScrollArea::vertical()
            .id_salt(("brief", s.card.id()))
            .auto_shrink([false, false])
            .show(&mut text, |ui| {
                ui.set_max_width(ui.available_width().min(BRIEF));
                brief_of(ui, p, &s.card, true);
            });
        let height = shown.content_size.y + r.height() - inside.height();
        if (height - known).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(id, height));
            ui.ctx().request_repaint();
        }
    }
    /// The card with its keys right under its text. A text that needs more
    /// room than there is scrolls, and the keys stay in view.
    fn card_at(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        s: &Sheet,
        brief: bool,
        p: Paint,
    ) -> Option<Choice> {
        let foot = if area.height() < LOW { SHORT } else { TALL };
        let files = matches!(s.proof, Proof::Files(_));
        let field = if files { 0. } else { foot.field + foot.between };
        let deciding = !s.kind.quiet();
        let below = if deciding {
            foot.above + field + foot.key + foot.below
        } else {
            foot.below
        };
        let art = self.art();
        let under = ui.painter().add(Shape::Noop);
        let column = match p.look.style {
            Style::Comic => comic::review::column(area),
            Style::Console => console::review::column(area),
        };
        let most = (area.bottom() - below - column.top()).max(40.);
        let shown = ui.scope_builder(
            egui::UiBuilder::new().max_rect(column.with_max_y(column.top() + most)),
            |ui| {
                ScrollArea::vertical()
                    .id_salt(("review", s.card.id()))
                    .max_height(most)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        // Ends at the line above the keys, not a little below.
                        // A balloon that jumps out stays inside the frame.
                        let margin = ui.visuals().clip_rect_margin;
                        let clip = ui.clip_rect();
                        let clip = clip.with_max_y(clip.bottom() - margin);
                        ui.set_clip_rect(clip.intersect(across(area, clip)));
                        match p.look.style {
                            Style::Comic => comic::review::text(ui, s, area.width(), p),
                            Style::Console => console::review::text(ui, s, p),
                        }
                        if brief {
                            ui.add_space(6.);
                            boxed(p, 14).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                brief_of(ui, p, &s.card, false);
                            });
                        }
                        ui.add_space(12.);
                    });
            },
        );
        let edge = shown.response.rect.bottom().max(area.top() + LEAST - below);
        let edge = edge.min(area.bottom() - below);
        let r = area.with_max_y(edge + below);
        let mut parts = Vec::new();
        let keys = match p.look.style {
            Style::Comic => {
                comic::review::ground(&mut parts, ui.ctx(), r, edge, s, p);
                comic::review::frame(ui, r, edge, s, &art, p)
            }
            Style::Console => {
                console::plate(&mut parts, r, p);
                console::review::frame(ui, r, edge, s, p)
            }
        };
        ui.painter().set(under, Shape::Vec(parts));
        let choice = self.card_keys(ui, keys, s, p);
        if !deciding {
            return choice;
        }
        let place = r.shrink2(vec2(20., 0.)).with_min_y(edge + foot.above);
        self.deciding_keys(ui, place, &foot, s, p).or(choice)
    }
    /// What else can be done with the card, beside its heading.
    fn card_keys(&self, ui: &mut Ui, r: Rect, s: &Sheet, p: Paint) -> Option<Choice> {
        /// Least width of the row with room for every key.
        const ALL: f32 = 210.;
        let mut choice = None;
        let row = Layout::right_to_left(Align::Center);
        let mut keys = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(row));
        if !p.comic() {
            keys.spacing_mut().button_padding.y = 5.;
        }
        if !s.message {
            if keys.button("On the board").clicked() {
                choice = Some(Choice::Board);
            }
            if r.width() < ALL {
                return choice;
            }
        }
        if s.card.owner() == "team" {
            if keys.button("View run").clicked() {
                choice = Some(Choice::Run);
            }
        } else if !s.said.is_empty() && keys.button("Copy text").clicked() {
            choice = Some(Choice::Copy);
        }
        choice
    }
    /// The field for the owner's words and the keys that decide.
    fn deciding_keys(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        foot: &Foot,
        s: &Sheet,
        p: Paint,
    ) -> Option<Choice> {
        let paused = self.runtime["paused"] == true;
        let keys = |y: f32, n: usize| {
            let width = (r.width() - GAP * (n - 1) as f32) / n as f32;
            (0..n).map(move |i| rect(r.left() + i as f32 * (width + GAP), y, width, foot.key))
        };
        let press = |r: Rect, words: &str, sign, free: bool| match p.look.style {
            Style::Comic => comic::review::decide(ui, r, words, sign, free, p),
            Style::Console => console::review::decide(ui, r, words, sign, free, p),
        };
        if matches!(s.proof, Proof::Files(_)) {
            let at = keys(r.top(), 1).next()?;
            let look = press(at, "Look at the change", Sign::Go, true);
            return look.clicked().then_some(Choice::Files);
        }
        let deciding = s.kind == Kind::Review;
        let y = r.top() + foot.field + foot.between;
        let mut choice = None;
        if deciding {
            let locked = s.proof == Proof::Changed;
            let mut at = keys(y, 2);
            let yes = press(at.next()?, "Approve", Sign::Yes, !locked);
            if locked {
                yes.on_hover_text("This result is not the one that was handed in.");
            } else if yes.clicked() {
                choice = Some(Choice::Approve);
            }
            let mut no = press(at.next()?, "Request changes", Sign::No, true);
            if paused {
                no = no.on_hover_text("The work starts once you run the team again.");
            }
            if no.clicked() {
                choice = Some(Choice::Changes);
            }
        } else {
            let words = match s.kind {
                Kind::Question => "Send answer",
                Kind::Stuck => "Send again",
                _ => "Go on",
            };
            // The board has no message, so it is put away here.
            let mut at = keys(y, if s.message { 2 } else { 1 });
            let mut go = press(at.next()?, words, Sign::Go, true);
            if paused {
                go = go.on_hover_text("This also starts the team again.");
            }
            if go.clicked() {
                choice = Some(Choice::Answer);
            }
            if let Some(r) = at.next() {
                let hint = "Whoever asked hears that nobody answers.";
                if press(r, "Drop it", Sign::No, true).on_hover_text(hint).clicked() {
                    choice = Some(Choice::Drop);
                }
            }
        }
        self.words(ui, r.with_max_y(r.top() + foot.field), s, p);
        choice
    }
    /// The field. Its words are the card's draft, here and on the board.
    fn words(&mut self, ui: &mut Ui, r: Rect, s: &Sheet, p: Paint) {
        let id = s.card.id();
        let (caption, missing) = match s.kind {
            Kind::Question => ("Your answer", "Write your answer first"),
            Kind::Stopped => ("What to do differently, if anything", ""),
            Kind::Stuck => ("What to add, if anything", ""),
            _ => ("What should change", "Write what should change first"),
        };
        if std::mem::take(&mut self.reviews.write) {
            ui.memory_mut(|m| m.request_focus(field_id(id)));
        }
        let mut words = self.notes.get(id).map(|n| n.0.clone()).unwrap_or_default();
        let lacks = self.reviews.lacks > 0 && words.trim().is_empty();
        let hint = if lacks {
            T::new(missing).color(p.reminder())
        } else {
            T::new(caption)
        };
        let edit = TextEdit::multiline(&mut words)
            .id(field_id(id))
            .hint_text(hint)
            .desired_rows(1)
            .min_size(vec2(0., r.height() - 12.))
            .interactive(self.reviews.sent != id);
        let from = motion::mark(ui.painter());
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(r));
        let entry = ScrollArea::vertical()
            .id_salt(("words", id))
            .max_height(r.height())
            .auto_shrink([false, false])
            .show(&mut inside, |ui| wide_field(ui, edit))
            .inner;
        // Each press without words shakes the field, not only the first one.
        let pressed = motion::changed(ui.ctx(), field_id(id).with("lacks"), self.reviews.lacks);
        if lacks {
            looks::ring(ui.painter(), entry.rect, p);
            if let Some((_, since)) = pressed {
                motion::shake(ui.painter(), from, since);
            }
        }
        let (kind, free) = (egui::WidgetType::TextEdit, entry.enabled());
        entry.widget_info(|| egui::WidgetInfo::labeled(kind, free, caption));
        if entry.changed() {
            self.reviews.lacks = 0;
            if words.trim().is_empty() {
                self.notes.remove(id);
            } else {
                let result = field(&s.card.data, "submitted").to_owned();
                self.notes.insert(id.to_owned(), (words, result));
            }
        }
    }

    fn act_on(&mut self, choice: Choice, sheet: Option<&Sheet>, ctx: &egui::Context) {
        let id = self.reviews.open.clone();
        match (choice, sheet) {
            (Choice::Open(id), _) => self.reviews.show(&id),
            (Choice::Fold, _) => self.reviews.unfolded ^= true,
            (Choice::More, _) => {
                let last = self.between().last().map(|m| m["changed"].clone());
                self.resource("teammates", json!({"before":last}));
            }
            (Choice::List, _) => {
                self.reviews.listed = true;
                self.reviews.reveal = true;
            }
            (Choice::Board, None) => self.go(Page::Board, "Board"),
            (_, None) => {}
            (Choice::Board, _) => self.show_task(&id, 4),
            (Choice::Run, _) => self.show_task(&id, 0),
            (Choice::Copy, Some(s)) => {
                let all: Vec<_> = s.said.iter().map(|said| said.text.as_str()).collect();
                ctx.copy_text(all.join("\n\n"));
            }
            (Choice::Files, _) if self.files.dirty() => {
                self.error =
                    "Files still holds something you have not sent. Send or clear it first.".into();
            }
            (Choice::Files, _) => {
                self.reviews.away = true;
                self.change(json!({"action":"files","op":"review","task_id":id}));
            }
            (Choice::Approve, Some(s)) => self.send_verdict(s, "approve", ctx),
            (Choice::Changes, Some(s)) => self.send_verdict(s, "changes", ctx),
            (Choice::Answer, Some(s)) => self.send_verdict(s, "", ctx),
            (Choice::Drop, Some(s)) => {
                self.control("drop_job", "", json!({"task_id":s.card.id()}));
                if self.pending {
                    self.reviews.sent = id;
                }
            }
        }
    }
    /// Sends the owner's decision, or the answer when there is no `verdict`.
    fn send_verdict(&mut self, s: &Sheet, verdict: &str, ctx: &egui::Context) {
        let id = s.card.id();
        let words = self.notes.get(id).map_or("", |n| n.0.trim()).to_owned();
        let needed = verdict == "changes" || s.kind == Kind::Question;
        if needed && words.is_empty() {
            self.reviews.lacks += 1;
            self.reviews.write = true;
            ctx.request_repaint();
            return;
        }
        let later = if self.runtime["paused"] == true {
            ". The work starts once you run the team again"
        } else {
            ""
        };
        let title = &s.title;
        let (op, done, cheer) = match (verdict, s.kind) {
            ("approve", _) => ("decide", format!("Approved “{title}”"), "Approved!"),
            ("changes", _) => ("decide", format!("Sent back “{title}”{later}"), ""),
            (_, Kind::Question) => ("answer", format!("Answered “{title}”"), ""),
            (_, Kind::Stuck) => ("answer", format!("Sent “{title}” again"), ""),
            _ => ("answer", format!("“{title}” goes on"), ""),
        };
        let body = if op == "decide" {
            json!({"task_id":id,"digest":s.card.data["submitted"],"verdict":verdict,"text":words})
        } else {
            json!({"task_id":id,"text":words,"run":true})
        };
        let ready = self.available();
        self.control(op, "", body);
        if !(ready && self.pending) {
            return;
        }
        self.reviews.sent = id.to_owned();
        self.confirm.next = Some((done.clone(), cheer));
        let goal = self.runtime["goal"]["id"] == id;
        self.motion.undo = (!goal).then(|| MoveUndo {
            task: id.to_owned(),
            done,
            words,
            confirmed: false,
            shown: None,
        });
    }
    /// The room took the decision, so its words are no draft any more.
    pub(super) fn decided(&mut self) {
        self.notes.remove(&std::mem::take(&mut self.reviews.sent));
    }
    /// Takes back what was just done to a card.
    pub(super) fn take_back(&mut self) {
        let Some(u) = &self.motion.undo else {
            return;
        };
        let (task, words) = (u.task.clone(), u.words.clone());
        self.control("undo_move", "", json!({"task_id":task}));
        if self.pending {
            self.motion.undo = None;
            self.reviews.back = Some((task, words));
        }
    }
    /// The card is back as it was, and so are the words in its field.
    pub(super) fn taken_back(&mut self) {
        let Some((task, words)) = self.reviews.back.take() else {
            return;
        };
        if !words.is_empty() {
            let card = self.board.all.get(&task);
            let result = card.map_or("", |c| field(&c.data, "submitted")).to_owned();
            self.notes.entry(task.clone()).or_insert((words, result));
        }
        self.reviews.wanted = task;
    }
}
/// As wide as `r`, and as high as `clip`.
fn across(r: Rect, clip: Rect) -> Rect {
    Rect::from_x_y_ranges(r.x_range(), clip.y_range())
}
fn field_id(card: &str) -> Id {
    Id::new(("verdict", card))
}
/// The page's title, how many cards wait, and the way back to the list.
fn heading(ui: &mut Ui, count: &str, back: bool, p: Paint) -> egui::InnerResponse<bool> {
    let row = |ui: &mut Ui| {
        ui.horizontal(|ui| {
            ui.set_width(ui.available_width());
            let pressed = back && ui.button("All waiting").clicked();
            if !back {
                ui.label(page_title(p, "Waiting for you", 23.));
            }
            ui.add_space(4.);
            ui.colored_label(p.quiet, count);
            pressed
        })
        .inner
    };
    if p.comic() {
        ui.scope(row)
    } else {
        boxed(p, 12).show(ui, row)
    }
}
/// What the card was about and what has happened to it.
fn brief_of(ui: &mut Ui, p: Paint, c: &Card, open: bool) {
    let t = &c.data;
    let (details, next) = (field(t, "details"), field(t, "next_action"));
    if !open && !(details.is_empty() && next.is_empty()) {
        subhead(ui, "What was asked");
    }
    for text in [details, next] {
        if !text.is_empty() {
            ui.label(T::new(text).size(16.));
        }
    }
    let events = items(t, "updates");
    if events.is_empty() {
        return;
    }
    CollapsingHeader::new("What happened")
        .id_salt(("what happened", c.id()))
        .default_open(open)
        .show(ui, |ui| {
            for entry in events.iter().take(HISTORY) {
                let kind = field(entry, "kind").replace('_', " ");
                let who = sentence(field(entry, "by"));
                ui.colored_label(p.quiet, format!("{who}, {kind}"));
                ui.label(field(entry, "text"));
            }
        });
}
impl Sheet {
    /// How the comic's robot stands beside its card.
    pub fn pose(&self) -> poses::Pose {
        match self.kind {
            Kind::Question | Kind::Stopped | Kind::Stuck => poses::Pose::Puzzled,
            Kind::Review => poses::Pose::Check,
            Kind::Answered | Kind::Closed | Kind::Sent => poses::Pose::Read,
        }
    }
    /// Changes with the card, for what is drawn anew with each one.
    pub fn id(&self) -> &str {
        self.card.id()
    }
}

#[cfg(test)]
#[path = "review_tests.rs"]
mod tests;
