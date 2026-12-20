use super::{design::*, *};
use egui::{Key, ScrollArea, TextEdit};
#[derive(Default)]
pub(super) struct Finder {
    pub visible: bool,
    fresh: bool,
    query: String,
    index: usize,
    rows: Vec<(String, String, Target)>,
    rev: i64,
}
#[derive(Clone)]
enum Target {
    Task(String),
    Chat(String, String),
    View(Page, u8),
    Agent(String),
}
impl Finder {
    pub fn start(&mut self) {
        self.fresh = true;
        self.visible = true;
        self.index = 0;
        self.query.clear();
    }
    fn update(&mut self, b: &Board, live: &Live, admin: &V) {
        let q = self.query.trim().to_lowercase();
        self.rows.clear();
        self.rev = b.revision;
        if !q.is_empty() {
            let mut matched: Vec<_> = b
                .all
                .values()
                .filter(|t| t.matches(&q) || field(&t.data, "evidence").to_lowercase().contains(&q))
                .collect();
            matched.sort_unstable_by(|a, b| {
                b.modified
                    .total_cmp(&a.modified)
                    .then_with(|| a.id().cmp(b.id()))
            });
            for t in matched.into_iter().take(8) {
                self.rows.push((
                    field(&t.data, "title").into(),
                    format!(
                        "{}   ·   {}   ·   #{}",
                        crate::board::TITLES[t.lane],
                        if t.owner().is_empty() {
                            "Unassigned"
                        } else {
                            t.owner()
                        },
                        t.id()
                    ),
                    Target::Task(t.id().to_owned()),
                ));
            }
            for r in live
                .messages
                .iter()
                .rev()
                .filter(|m| field(m, "text").to_lowercase().contains(&q))
                .take(5)
            {
                let channel = field(r, "channel").to_owned();
                let from = field(r, "sender");
                let text = field(r, "text");
                self.rows.push((
                    text.lines()
                        .next()
                        .unwrap_or_default()
                        .chars()
                        .take(90)
                        .collect(),
                    format!("Chat   ·   @{from}"),
                    Target::Chat(channel, self.query.trim().into()),
                ));
            }
            for r in items(admin, "records")
                .iter()
                .filter(|r| field(r, "text").to_lowercase().contains(&q))
                .take(4)
            {
                let kind = field(r, "kind");
                self.rows.push((
                    field(r, "text").chars().take(90).collect(),
                    format!("Project   ·   {kind}"),
                    Target::View(
                        Page::Rooms,
                        match kind {
                            "memory" => 7,
                            "spec" => 8,
                            "decision" => 6,
                            _ => 9,
                        },
                    ),
                ));
            }
            for name in live
                .people
                .keys()
                .filter(|s| s.to_lowercase().contains(q.trim_start_matches('@')))
                .take(4)
            {
                self.rows.push((
                    format!("@{name}"),
                    "Follow on Live".into(),
                    Target::Agent(name.clone()),
                ));
            }
        }
        for (name, page, tab) in [
            ("Work queue", Page::Rooms, 4),
            ("Task board", Page::Board, 0),
            ("Conversations", Page::Chat, 0),
            ("Files and changes", Page::Files, 0),
            ("Live stage", Page::Live, 0),
            ("Agent appearance", Page::Crew, 0),
            ("Project manager", Page::Rooms, 0),
            ("Projects", Page::Rooms, 5),
            ("Goals", Page::Rooms, 1),
            ("Agents and roles", Page::Rooms, 2),
            ("Work limits and usage", Page::Rooms, 3),
            ("Decisions", Page::Rooms, 6),
            ("Memory", Page::Rooms, 7),
            ("Spec", Page::Rooms, 8),
            ("Requests", Page::Rooms, 9),
            ("Turn log", Page::Rooms, 10),
            ("Room status", Page::Rooms, 11),
        ] {
            if name.to_lowercase().contains(&q) {
                self.rows
                    .push((name.into(), "Go to".into(), Target::View(page, tab)));
            }
        }
        self.index = 0;
    }
}
impl Studio {
    pub(super) fn find_work(&mut self, ctx: &egui::Context, p: Paint) {
        if !self.native || self.creating || self.zoom.is_some() {
            return;
        }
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
        let mut open = true;
        egui::Window::new("Search this project")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .default_width((ctx.content_rect().width() - 80.).clamp(270., 650.))
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0., 48.))
            .show(ctx, |ui| {
                let lbl = ui.small("Tasks, recent messages, project notes and shortcuts");
                let query = ui
                    .add(
                        TextEdit::singleline(&mut f.query)
                            .hint_text("Search or jump to…")
                            .desired_width(f32::INFINITY),
                    )
                    .labelled_by(lbl.id);
                if f.fresh {
                    query.request_focus();
                }
                if f.fresh || query.changed() || f.rev != self.board.revision {
                    f.update(&self.board, &self.live, &self.admin.value);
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
                    ui.label("No matches in this project.");
                }
                ui.separator();
                ScrollArea::vertical()
                    .id_salt("jump")
                    .max_height((ctx.content_rect().height() - 260.).clamp(90., 440.))
                    .show(ui, |ui| {
                        for (i, (name, detail, _)) in f.rows.iter().enumerate() {
                            let r = block(ui, 51.);
                            if i == f.index && (next || prev || query.changed()) {
                                ui.scroll_to_rect(r, None);
                            }
                            if !ui.is_rect_visible(r) {
                                continue;
                            }
                            let a = hit(ui, r, &format!("Open {name}"), ("jump", i));
                            let g = ui.painter().with_clip_rect(r);
                            if i == f.index || a.hovered() {
                                g.rect_filled(r, 9., alpha(p.accent(), 32));
                            }
                            text_rect(
                                &g,
                                rect(r.left() + 13., r.top() + 5., r.width() - 22., 22.),
                                name,
                                bold(15.),
                                p.ink,
                                1,
                            );
                            text_rect(
                                &g,
                                rect(r.left() + 13., r.top() + 28., r.width() - 22., 19.),
                                detail,
                                egui::FontId::proportional(13.),
                                p.quiet,
                                1,
                            );
                            if a.clicked() {
                                picked = Some(i);
                            }
                        }
                    });
                ui.small("↑ ↓   Select       Enter   Open       Esc   Close");
            });
        f.visible = open;
        let Some((_, _, target)) = picked.and_then(|i| f.rows.get(i)).cloned() else {
            return;
        };
        f.visible = false;
        match target {
            Target::Task(id) => self.open_task(&id, 0),
            Target::View(page, tab) => {
                if page == Page::Board {
                    self.select("");
                }
                if page == Page::Rooms {
                    self.admin.tab = tab;
                }
                self.page = page;
            }
            Target::Agent(name) => {
                self.focus = name;
                self.page = Page::Live;
            }
            Target::Chat(channel, query) => {
                if self.channel != channel {
                    if !self.message.is_empty() || !self.available() {
                        self.error = "Finish the current message before switching channels.".into();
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
