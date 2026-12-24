//! Search: jumps to a task, a message, a note, a teammate or a page.
use super::{design::*, rooms::Tab, *};
use crate::board::Card;
use egui::{FontId, Key, ScrollArea, TextEdit, Ui};

/// Most results of each kind.
const TASKS: usize = 8;
const MESSAGES: usize = 5;
const NOTES: usize = 4;
const AGENTS: usize = 4;
/// Tasks listed before anything is typed.
const AT_HAND: usize = 5;
const ROW: f32 = 36.;
/// Share of a row for what kind of thing it is.
const KIND: f32 = 0.36;

#[derive(Default)]
pub(super) struct Finder {
    pub visible: bool,
    fresh: bool,
    query: String,
    index: usize,
    rows: Vec<Row>,
    rev: i64,
}
struct Row {
    name: String,
    kind: String,
    icon: &'static str,
    target: Target,
}
#[derive(Clone)]
enum Target {
    Task(String),
    Chat(String, String),
    Note(Tab),
    Page(Page, &'static str),
    Tab(Tab),
    Agent(String),
}
impl Finder {
    pub fn start(&mut self) {
        self.fresh = true;
        self.visible = true;
        self.index = 0;
        self.query.clear();
    }
    fn update(
        &mut self,
        b: &Board,
        live: &Live,
        (admin, waiting): (&V, &[V]),
        pages: &[(Page, &'static str)],
    ) {
        let q = self.query.trim().to_lowercase();
        self.rev = b.revision;
        self.index = 0;
        self.rows = if q.is_empty() {
            at_hand(b, waiting)
        } else {
            let mut rows = tasks(b, &q);
            rows.extend(messages(live, &q, self.query.trim()));
            rows.extend(notes(admin, &q));
            rows.extend(agents(live, &q));
            rows
        };
        for (page, name) in pages {
            if name.to_lowercase().contains(&q) {
                self.rows.push(Row {
                    name: (*name).into(),
                    kind: "Page".into(),
                    icon: name,
                    target: Target::Page(*page, name),
                });
            }
        }
        if q.is_empty() {
            return;
        }
        for (section, tabs) in [
            ("History", &Tab::PAST[..]),
            ("Settings", &Tab::SETTINGS[..]),
        ] {
            for tab in tabs {
                let words = format!("{} {}", tab.name(), tab.about()).to_lowercase();
                if words.contains(&q) {
                    self.rows.push(Row {
                        name: tab.name().into(),
                        kind: format!("In {section}"),
                        icon: section,
                        target: Target::Tab(*tab),
                    });
                }
            }
        }
    }
}
fn task_row(c: &Card, kind: String) -> Row {
    Row {
        name: field(&c.data, "title").into(),
        kind,
        icon: "Board",
        target: Target::Task(c.id().to_owned()),
    }
}
fn newest(mut cards: Vec<&Card>, most: usize) -> Vec<&Card> {
    cards.sort_unstable_by(|a, b| {
        let recent = b.modified.total_cmp(&a.modified);
        recent.then_with(|| a.id().cmp(b.id()))
    });
    cards.truncate(most);
    cards
}
fn owner(c: &Card) -> String {
    match c.owner() {
        "" => "Unassigned".into(),
        name => dashboard::sentence(name),
    }
}
/// What needs the owner, then what is being worked on.
fn at_hand(b: &Board, waiting: &[V]) -> Vec<Row> {
    let working = b.all.values().map(|c| &**c).filter(|c| c.lane == 1);
    let working = newest(working.collect(), AT_HAND);
    let waiting = waiting
        .iter()
        .filter_map(|w| b.all.get(field(w, "id")))
        .map(|c| task_row(c, "Needs you".into()));
    let working = working
        .into_iter()
        .map(|c| task_row(c, format!("Working, {}", owner(c))));
    waiting.chain(working).take(AT_HAND).collect()
}
fn tasks(b: &Board, q: &str) -> Vec<Row> {
    let hit = |c: &&Card| c.matches(q) || field(&c.data, "evidence").to_lowercase().contains(q);
    let found = b.all.values().map(|c| &**c).filter(hit).collect();
    let about = |c: &Card| format!("{}, {}", crate::board::TITLES[c.lane], owner(c));
    let found = newest(found, TASKS);
    found.into_iter().map(|c| task_row(c, about(c))).collect()
}
fn messages(live: &Live, q: &str, typed: &str) -> Vec<Row> {
    let all = live.messages.iter().rev();
    all.filter(|m| field(m, "text").to_lowercase().contains(q))
        .take(MESSAGES)
        .map(|m| Row {
            name: field(m, "text").lines().next().unwrap_or_default().into(),
            kind: format!("Chat, {}", dashboard::sentence(field(m, "sender"))),
            icon: "Chat",
            target: Target::Chat(field(m, "channel").to_owned(), typed.into()),
        })
        .collect()
}
fn notes(admin: &V, q: &str) -> Vec<Row> {
    let all = items(admin, "records").iter();
    all.filter(|r| field(r, "text").to_lowercase().contains(q))
        .take(NOTES)
        .map(|r| {
            let tab = match field(r, "kind") {
                "memory" => Tab::Memory,
                "spec" => Tab::Spec,
                "decision" => Tab::Decisions,
                _ => Tab::Requests,
            };
            Row {
                name: field(r, "text").lines().next().unwrap_or_default().into(),
                kind: format!("In {}", tab.name()),
                icon: "Memory",
                target: Target::Note(tab),
            }
        })
        .collect()
}
fn agents(live: &Live, q: &str) -> Vec<Row> {
    let q = q.trim_start_matches('@');
    let all = live.people.keys();
    all.filter(|s| s.to_lowercase().contains(q))
        .take(AGENTS)
        .map(|name| Row {
            name: dashboard::sentence(name),
            kind: "Follow on Live".into(),
            icon: "Live",
            target: Target::Agent(name.clone()),
        })
        .collect()
}
/// One result. Returns whether it was pressed.
fn result(ui: &mut Ui, i: usize, row: &Row, chosen: bool, seek: bool, p: Paint) -> bool {
    let r = block(ui, ROW);
    if chosen && seek {
        ui.scroll_to_rect(r, None);
    }
    if !ui.is_rect_visible(r) {
        return false;
    }
    let res = hit(ui, r, &format!("Open {}", row.name), ("jump", i));
    let g = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    if chosen || res.hovered() {
        g.rect_filled(r, 3., alpha(p.accent(), if chosen { 60 } else { 30 }));
    }
    icon(
        &g,
        r.left_center() + egui::vec2(20., 0.),
        row.icon,
        p.quiet,
        17.,
    );
    let split = r.right() - r.width() * KIND;
    let font = |size| FontId::proportional(size);
    line_in(
        &g,
        rect(r.left() + 40., r.top() + 8., split - r.left() - 48., 20.),
        &row.name,
        font(15.5),
        p.ink,
    );
    let kind = rect(split, r.top(), r.right() - split - 10., r.height());
    let g = g.with_clip_rect(kind.intersect(ui.clip_rect()));
    right(
        &g,
        kind.right(),
        r.center().y,
        &row.kind,
        font(13.5),
        p.quiet,
    );
    res.clicked()
}
impl Studio {
    pub(super) fn find_work(&mut self, ctx: &egui::Context, p: Paint) {
        if !self.native || self.closed() || self.creating || self.zoom.is_some() {
            return;
        }
        let pages = self.destinations();
        let f = &mut self.finder;
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::K)) {
            if f.visible {
                f.visible = false;
            } else {
                f.start();
            }
        }
        if !f.visible {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            f.visible = false;
            return;
        }
        let mut picked = None;
        let window = ctx.content_rect();
        egui::Window::new("Search this project")
            .title_bar(false)
            .resizable(false)
            .default_size(egui::vec2(
                (window.width() - 80.).clamp(270., 650.),
                window.height() - 100.,
            ))
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0., 48.))
            .show(ctx, |ui| {
                let field = TextEdit::singleline(&mut f.query)
                    .hint_text("Find a task, message, note, teammate or page");
                let query = wide_field(ui, field);
                if f.fresh {
                    query.request_focus();
                }
                if f.fresh || query.changed() || f.rev != self.board.revision {
                    let waiting = projects::waiting(&self.runtime);
                    let kept = (&self.admin.value, waiting);
                    f.update(&self.board, &self.live, kept, &pages);
                    f.fresh = false;
                }
                let press = |k| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
                let next = press(Key::ArrowDown);
                let prev = press(Key::ArrowUp);
                if next {
                    f.index = (f.index + 1).min(f.rows.len().saturating_sub(1));
                }
                if prev {
                    f.index = f.index.saturating_sub(1);
                }
                if press(Key::Enter) {
                    picked = Some(f.index);
                }
                if f.rows.is_empty() {
                    ui.label("Nothing in this project matches.");
                }
                let seek = next || prev || query.changed();
                ScrollArea::vertical()
                    .id_salt("jump")
                    .max_height((window.height() - 220.).clamp(90., 470.))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        for (i, row) in f.rows.iter().enumerate() {
                            if result(ui, i, row, i == f.index, seek, p) {
                                picked = Some(i);
                            }
                        }
                    });
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(p.quiet, "Up and Down choose, Enter opens, Esc closes");
                });
            });
        let Some(target) = picked.and_then(|i| f.rows.get(i)).map(|r| r.target.clone()) else {
            return;
        };
        f.visible = false;
        match target {
            Target::Task(id) => self.open_task(&id, 0),
            Target::Page(page, name) => {
                if page == Page::Board {
                    self.select("");
                }
                self.go(page, name);
            }
            Target::Note(tab) | Target::Tab(tab) => {
                self.go(Page::Rooms, "Settings");
                self.admin.tab = tab as u8;
            }
            Target::Agent(name) => {
                self.focus = name;
                self.page = Page::Live;
            }
            Target::Chat(channel, query) => {
                if self.channel != channel {
                    if !self.available() || self.dictating() {
                        self.error = chat::SWITCH_LATER.into();
                        return;
                    }
                    self.control("use_channel", "", json!({"name":channel}));
                }
                self.page = Page::Chat;
                self.chat_filter = query.to_lowercase();
                self.chat_query = query;
            }
        }
    }
}
