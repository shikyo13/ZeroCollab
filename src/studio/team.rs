//! The Team page: how each agent is set up, and what its controls change.
//! Each look draws an agent and answers with the control that was used.
use super::{crew::Look, dashboard::sentence, *};
use egui::{Rect, Ui, Vec2, vec2};

/// Providers by the name the room keeps, and the name people know.
pub const ENGINES: [(&str, &str); 4] = [
    ("codex", "Codex"),
    ("opus", "Claude"),
    ("gemini", "Gemini"),
    ("local", "Local"),
];
/// The one served on this PC, which needs a port and a model as well.
const LOCAL: usize = 3;

/// One agent on the Team page.
pub struct Mate {
    pub name: String,
    pub look: Look,
    pub working: bool,
    pub stopped: bool,
    /// What it is doing, and for how long.
    pub now: String,
    /// What the owner wrote about its job.
    pub role: String,
    /// Tasks finished of those it was given.
    pub tasks: String,
    /// Turns it took and how long one lasts, once it has taken any.
    pub turns: Option<String>,
    /// How it runs, when the room knows.
    pub setup: Option<Setup>,
    /// Whether it can be taken off the team from here.
    pub removable: bool,
}
pub struct Setup {
    /// Place in `ENGINES`.
    pub engine: usize,
    pub model: String,
    /// Empty when the provider's own default applies.
    pub effort: String,
    pub account: String,
    pub skills: Vec<String>,
}
impl Mate {
    pub fn title(&self) -> String {
        sentence(&self.name)
    }
    /// Name of the control that takes it off the team.
    pub fn remove_key(&self) -> String {
        format!("Remove {} from the team", self.name)
    }
    /// Name of the control that gives it `look`, which says when it has it.
    pub fn look_key(&self, word: &str, look: Look) -> String {
        let chosen = if look == self.look { ", chosen" } else { "" };
        format!("{word} for {}{chosen}", self.name)
    }
}
impl Setup {
    pub fn provider(&self) -> &'static str {
        ENGINES[self.engine].1
    }
    /// Effort levels to choose from, the provider's default first.
    pub fn efforts(&self) -> Vec<&str> {
        let known = crate::providers::efforts(ENGINES[self.engine].0);
        let mut all = vec![""];
        all.extend(known);
        if !all.contains(&self.effort.as_str()) {
            all.push(&self.effort);
        }
        all
    }
    /// Place of the chosen level in `efforts`.
    pub fn level(&self) -> usize {
        let all = self.efforts();
        all.iter().position(|e| *e == self.effort).unwrap_or(0)
    }
    pub fn skills(&self) -> String {
        if self.skills.is_empty() {
            "None".into()
        } else {
            self.skills.join(", ")
        }
    }
}
/// A level of effort as a word.
pub fn effort_name(level: &str) -> String {
    match level {
        "" => "Default".into(),
        "xhigh" => "Extra high".into(),
        _ => sentence(level),
    }
}

/// What the owner pressed.
pub enum Act {
    /// Turn the card over, or back.
    Turn,
    Provider(usize),
    Effort(String),
    Look(Look),
    /// Open every setting: role, model, account.
    Settings,
    Skills,
    /// Stop the agent, or let it go on.
    Halt,
    /// Ask before it is taken off the team.
    Remove,
}
/// What was pressed where a team grows.
pub enum Grow {
    Add,
    /// Open the team presets.
    Presets,
}
/// Size of an agent's place on the page in one look.
pub struct Grid {
    pub narrowest: f32,
    pub gap: f32,
    pub shortest: f32,
    pub tallest: f32,
}
impl Grid {
    /// One place as wide as the page.
    pub const fn whole(shortest: f32, tallest: f32) -> Self {
        Self {
            narrowest: f32::INFINITY,
            gap: 0.,
            shortest,
            tallest,
        }
    }
    /// Columns on a page of this width, at most `most`.
    fn columns(&self, width: f32, most: usize) -> usize {
        let fit = (width + self.gap) / (self.narrowest + self.gap);
        (fit as usize).clamp(1, most)
    }
    /// The first `n` cells of this height on `page`, left to right and down.
    fn cells(&self, page: Rect, columns: usize, height: f32, n: usize) -> Vec<Rect> {
        let gaps = self.gap * (columns - 1) as f32;
        let size = vec2((page.width() - gaps) / columns as f32, height);
        let step = size + Vec2::splat(self.gap);
        (0..n)
            .map(|i| {
                let at = step * vec2((i % columns) as f32, (i / columns) as f32);
                Rect::from_min_size(page.min + at, size)
            })
            .collect()
    }
    /// Places for `n` teammates on `page`, and after them the one where the
    /// team grows. One more column than usual is better than scrolling.
    fn team(&self, page: Rect, n: usize, opening: Option<&Opening>) -> Places {
        let places = |most| self.abreast(self.columns(page.width(), most), page, n, opening);
        let usual = places(COLUMNS);
        if usual.fits {
            return usual;
        }
        Some(places(COLUMNS + 1))
            .filter(|p| p.fits)
            .unwrap_or(usual)
    }
    /// The same with this many columns. Teammates give up height so that all
    /// of it is in sight. Where that is not enough the page scrolls, and they
    /// are as tall as it allows.
    fn abreast(&self, columns: usize, page: Rect, n: usize, opening: Option<&Opening>) -> Places {
        let rows = n.div_ceil(columns);
        // After a full row the opening has one of its own.
        let own = n.is_multiple_of(columns);
        let low = own && opening.is_some_and(|o| page.width() >= o.line);
        let tall = opening.map_or(0., |o| if low { o.low } else { o.stacked });
        let mut taken = self.gap * rows.saturating_sub(1) as f32;
        if own && opening.is_some() {
            taken += self.gap + tall;
        }
        let share = (page.height() - taken) / rows.max(1) as f32;
        let fits = share >= self.shortest;
        let height = if fits { share } else { page.height() };
        let height = height.clamp(self.shortest, self.tallest);
        let mut mates = self.cells(page, columns, height, n + 1);
        let next = mates.pop().filter(|_| opening.is_some());
        let opening = next.map(|cell| {
            let width = if low { page.width() } else { cell.width() };
            Rect::from_min_size(cell.min, vec2(width, tall))
        });
        Places {
            mates,
            opening,
            low,
            fits,
        }
    }
}
/// The place where a team grows. It is only as tall as what is in it.
pub struct Opening {
    /// Height with everything under each other, as it is beside a teammate.
    pub stacked: f32,
    /// Height with everything in one line, for a row of its own.
    pub low: f32,
    /// Width of that line. A narrower row gets the other one.
    pub line: f32,
}
/// Where everything on the page of a team goes.
struct Places {
    mates: Vec<Rect>,
    opening: Option<Rect>,
    /// Whether the opening has everything in one line.
    low: bool,
    /// Whether the page shows all of it without scrolling.
    fits: bool,
}
impl Places {
    fn bottom(&self) -> Option<f32> {
        let all = self.mates.last().into_iter().chain(&self.opening);
        all.map(|r| r.bottom()).reduce(f32::max)
    }
}
/// Width of the form that sets up an agent.
const FORM: f32 = 500.;
/// Most agents side by side, unless one more spares the scrolling.
const COLUMNS: usize = 4;
/// Teams larger than this get a field to search them.
const SEARCHED: usize = 6;
/// Height of the row over the team.
const TOP: f32 = 54.;

impl Studio {
    /// Opens Team at one agent.
    pub(super) fn open_team(&mut self, name: &str) {
        self.crew.selected = name.to_owned();
        self.go(Page::Crew, "Team");
    }
    fn mate(&self, name: &str) -> Mate {
        let info = &self.runtime["agents"][name];
        let member = self.member(name, info);
        let usage = items(&self.admin.value, "usage")
            .iter()
            .find(|r| r["actor"] == name);
        let turns = usage
            .and_then(|r| r["turns"].as_u64())
            .filter(|n| *n > 0)
            .map(|n| {
                let spent = usage.and_then(|r| r["ms"].as_u64()).unwrap_or_default();
                format!("{n}, {} each", design::duration(spent / n))
            });
        let status = member.status();
        Mate {
            look: member.look,
            working: member.working,
            stopped: member.stopped,
            now: if status.is_empty() {
                "Not connected".into()
            } else {
                status
            },
            role: field(info, "role").trim().to_owned(),
            tasks: format!("{} of {} done", member.done, member.given),
            turns,
            setup: self.setup(info),
            removable: self.native,
            name: name.to_owned(),
        }
    }
    fn setup(&self, info: &V) -> Option<Setup> {
        let key = field(info, "engine");
        let engine = ENGINES.iter().position(|(k, _)| *k == key)?;
        let model = field(info, "model");
        Some(Setup {
            engine,
            model: if model.is_empty() {
                crate::providers::model(key).unwrap_or("Not chosen").into()
            } else {
                model.into()
            },
            effort: field(info, "effort").trim().to_owned(),
            account: if engine == LOCAL {
                format!("This PC, port {}", info["port"])
            } else if info["env_account"] == true {
                "CLI environment".into()
            } else {
                "CLI sign-in".into()
            },
            skills: items(info, "skills")
                .iter()
                .map(|s| field(s, "name").to_owned())
                .collect(),
        })
    }
    /// Saves an agent with another effort.
    fn set_effort(&mut self, name: &str, effort: &str) {
        let info = &self.runtime["agents"][name];
        let body = json!({"name":name,"text":field(info,"role"),"engine":field(info,"engine"),
            "port":info["port"],"model":field(info,"model"),"effort":effort,
            "env_account":info["env_account"] == true});
        self.control("edit_member", name, body);
    }
    /// Gives an agent another provider, which starts with its own model,
    /// effort and sign-in. The form opens instead when the agent would lose a
    /// choice made for it, or when the provider needs more than its name.
    fn set_provider(&mut self, name: &str, engine: usize) {
        let info = &self.runtime["agents"][name];
        let key = ENGINES[engine].0;
        if key == field(info, "engine") {
            return;
        }
        if engine == LOCAL || tailored(info) {
            self.edit_member(name);
            self.desk.switch(engine);
            return;
        }
        let body =
            json!({"name":name,"text":field(info,"role"),"engine":key,"model":"","effort":""});
        self.control("edit_member", name, body);
    }
    pub(super) fn team_page(&mut self, ui: &mut Ui, p: Paint) {
        let roster = self.roster();
        let searched = roster.len() > SEARCHED;
        let grid = match p.look.style {
            Style::Comic => comic::team::GRID,
            Style::Console => console::team::GRID,
        };
        let titled = p.comic() || searched || !self.native;
        let opening = |over: bool| {
            self.native.then(|| match p.look.style {
                Style::Comic => comic::team::OPENING,
                Style::Console => console::team::opening(!over),
            })
        };
        // The key for presets stands over the team unless that would push
        // something out of a low window. Then it is in the last place.
        let page = sheet(ui);
        let lower = page.with_min_y(page.top() + TOP);
        let fits = |page, over| grid.team(page, roster.len(), opening(over).as_ref()).fits;
        let scrolls = !fits(page, false) && lower.height() >= grid.shortest;
        let over = self.native && !self.nobody() && (titled || fits(lower, true) || scrolls);
        let opening = opening(over);
        let mut grow = None;
        if titled || over {
            ui.horizontal(|ui| {
                if p.comic() || !self.native {
                    let name = if self.native { "Team" } else { "Crew" };
                    ui.label(design::page_title(p, name, 25.));
                }
                if searched {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.crew.query)
                            .hint_text("Find a teammate")
                            .desired_width(203.),
                    );
                }
                if over {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(8.);
                        if ui.button(presets::NAME).clicked() {
                            grow = Some(Grow::Presets);
                        }
                    });
                }
            });
            ui.add_space(6.);
        }
        let query = if searched {
            self.crew.query.trim().to_lowercase()
        } else {
            String::new()
        };
        let mates: Vec<Mate> = roster
            .iter()
            .filter(|k| k.to_lowercase().contains(&query))
            .map(|k| self.mate(k))
            .collect();
        let mut chosen = None;
        egui::ScrollArea::vertical()
            .id_salt("team")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.nobody() {
                    let known = !self.kept_teams().is_empty();
                    grow = match p.look.style {
                        Style::Comic => {
                            let r = place(ui, &comic::team::INVITING, 1)[0];
                            comic::team::invite(ui, r, known, &self.art(), p)
                        }
                        Style::Console => {
                            let r = place(ui, &console::team::INVITING, 1)[0];
                            console::team::invite(ui, r, known, p)
                        }
                    };
                    return;
                }
                let page = sheet(ui);
                let places = grid.team(page, mates.len(), opening.as_ref());
                if let Some(bottom) = places.bottom() {
                    fill(ui, page, bottom);
                }
                let art = self.art();
                for (i, (mate, r)) in mates.iter().zip(&places.mates).enumerate() {
                    if !ui.is_rect_visible(*r) {
                        continue;
                    }
                    let open = self.crew.selected == mate.name;
                    let act = match p.look.style {
                        Style::Comic => comic::team::card(ui, *r, mate, open, &art, p),
                        Style::Console => console::team::unit(ui, *r, i, mate, &art, p),
                    };
                    chosen = chosen.take().or(act.map(|a| (mate.name.clone(), a)));
                }
                if let Some(r) = places.opening {
                    let low = places.low;
                    let pressed = match p.look.style {
                        Style::Comic => comic::team::recruit(ui, r, low, p),
                        Style::Console => console::team::slot(ui, r, low, !over, p),
                    };
                    grow = pressed.or(grow.take());
                }
                self.contributions(ui, p);
            });
        match grow {
            Some(Grow::Add) => self.recruit(),
            Some(Grow::Presets) => self.open_presets(),
            None => {}
        }
        if let Some((name, act)) = chosen {
            self.team_act(&name, act);
        }
        self.member_window(ui.ctx(), p);
    }
    fn team_act(&mut self, name: &str, act: Act) {
        match act {
            Act::Turn if self.crew.selected == name => self.crew.selected.clear(),
            Act::Turn => self.crew.selected = name.to_owned(),
            Act::Settings => self.edit_member(name),
            Act::Provider(engine) => self.set_provider(name, engine),
            Act::Effort(level) => self.set_effort(name, &level),
            Act::Look(look) => self.dress(name, look),
            Act::Skills => {
                self.desk.skills_of(name);
                self.go(Page::Rooms, "Settings");
                self.admin.tab = 2;
            }
            Act::Halt => {
                let stopped = self.runtime["agents"][name]["paused"] == true;
                self.control(if stopped { "resume" } else { "stop" }, name, json!({}));
            }
            Act::Remove => self.ask_to_remove(name),
        }
    }
    fn edit_member(&mut self, name: &str) {
        let info = self.runtime["agents"][name].clone();
        self.desk.edit(name, &info);
        self.desk.form = true;
    }
    /// Every setting of one agent, or the form that adds one.
    fn member_window(&mut self, ctx: &egui::Context, p: Paint) {
        if !self.desk.form {
            return;
        }
        let name = self.desk.edited();
        let title = if name.is_empty() {
            "Add teammate".into()
        } else {
            format!("Set up {}", sentence(name))
        };
        design::dialog(ctx, p, &title, FORM, |ui| {
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 130.).max(96.))
                .show(ui, |ui| self.member_form(ui, p));
        });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.desk.saved("role");
        }
    }
}

/// Whether an agent uses more than its provider's own settings.
fn tailored(info: &V) -> bool {
    let model = field(info, "model");
    let standard = crate::providers::model(field(info, "engine")).unwrap_or_default();
    !(model.is_empty() || model == standard)
        || !field(info, "effort").trim().is_empty()
        || info["env_account"] == true
}
/// The part of a page that cards can fill.
fn sheet(ui: &Ui) -> Rect {
    // Shadows reach a little past the last column and row.
    let size = ui.available_size() - vec2(8., 12.);
    Rect::from_min_size(ui.cursor().min + vec2(1., 1.), size)
}
/// Goes on under cards that fill `page` down to `bottom`.
fn fill(ui: &mut Ui, page: Rect, bottom: f32) {
    ui.advance_cursor_after_rect(page.with_max_y(bottom + 8.));
}
/// A place for each of `n` cards, left to right and down.
pub fn place(ui: &mut Ui, grid: &Grid, n: usize) -> Vec<Rect> {
    let page = sheet(ui);
    let height = page.height().clamp(grid.shortest, grid.tallest);
    let cells = grid.cells(page, grid.columns(page.width(), COLUMNS), height, n);
    if let Some(last) = cells.last() {
        fill(ui, page, last.bottom());
    }
    cells
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Whatever the window and the team, nothing lies on something else, and a
    /// page that can show all of it does.
    #[test]
    fn the_place_to_grow_is_as_tall_as_its_words_and_in_sight() {
        let looks = [
            (comic::team::GRID, comic::team::OPENING),
            (console::team::GRID, console::team::opening(false)),
            (console::team::GRID, console::team::opening(true)),
        ];
        for (grid, opening) in looks {
            for (width, height) in [(240., 380.), (520., 380.), (1150., 760.), (2540., 1280.)] {
                let page = Rect::from_min_size(egui::pos2(7., 9.), vec2(width, height));
                for n in 0..=9 {
                    let at = format!("{n} on {page}");
                    let places = grid.team(page, n, Some(&opening));
                    let last = places.opening.unwrap();
                    assert_eq!(places.mates.len(), n, "{at}");
                    assert!(last.height() <= opening.stacked.max(opening.low), "{at}");
                    assert!(page.x_range().contains(last.right() - 0.1), "{at}");
                    for r in &places.mates {
                        assert!(r.width() >= grid.narrowest.min(width), "{at}");
                        assert!(!r.expand(1.).intersects(last), "{at}");
                        assert!((grid.shortest..=grid.tallest).contains(&r.height()), "{at}");
                    }
                    if places.fits {
                        assert!(places.bottom().unwrap() <= page.bottom() + 0.1, "{at}");
                    }
                }
                // On the largest page, two rows and the place after them.
                if width > 2000. {
                    assert!((0..=9).all(|n| grid.team(page, n, Some(&opening)).fits));
                }
            }
        }
    }
    #[test]
    fn another_provider_asks_before_it_drops_a_choice() {
        let mut app = Studio::new(Source::Room {
            path: Default::default(),
            create: false,
        });
        app.runtime = json!({"agents":{
            "codex":{"engine":"codex","model":"","effort":""},
            "neon":{"engine":"gemini","model":"","effort":"high"}
        }});
        app.set_provider("codex", 1);
        assert!(!app.desk.form);
        app.set_provider("codex", LOCAL);
        assert!(app.desk.form && app.desk.edited() == "codex");
        app.desk.saved("role");
        app.set_provider("neon", 0);
        assert!(app.desk.form && app.desk.edited() == "neon");
    }
}
