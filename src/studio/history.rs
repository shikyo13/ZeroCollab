//! The project's past: tasks finished over time, and everything recorded on
//! the way. Each look draws the chart, the row of events and the chosen one.
use super::{clock::Moment, dashboard::sentence, story::Beat, story::Event, *};
use egui::{Pos2, Rect, Ui, pos2};

/// Kinds of event the row can be narrowed to.
const THEMES: [(&str, &[Beat]); 6] = [
    ("Findings", &[Beat::Find]),
    ("Changes", &[Beat::Change]),
    ("Reviews", &[Beat::Review, Beat::Approve]),
    ("Handoffs", &[Beat::Handoff]),
    ("Blockers", &[Beat::Blocked, Beat::Ask]),
    ("Progress", &[Beat::Start, Beat::Work]),
];
/// Lines across the chart between nothing and every task, at most.
const GRID: usize = 4;
/// The chart reaches up to every task once one in this many is finished.
const FLAT: usize = 8;

/// What the owner looks at on the page.
#[derive(Default)]
pub(super) struct Recall {
    chosen: Option<i64>,
    theme: Option<usize>,
    /// The row has yet to bring the chosen event into view.
    seek: bool,
}
/// A task that was finished.
pub struct Finish {
    pub at: f64,
    pub title: String,
}
pub struct Past<'a> {
    /// Oldest first.
    pub finished: Vec<Finish>,
    pub total: usize,
    pub from: f64,
    pub now: f64,
    /// Events of the chosen kind, oldest first.
    pub events: Vec<&'a Event>,
    /// Place of the chosen event in `events`.
    pub chosen: usize,
    pub seek: bool,
    pub crew: &'a crew::Crew,
}
pub enum Act {
    Choose(i64),
    /// This many events later, or earlier when negative.
    Step(isize),
    Open(String),
}
/// The chart's marks inside a rectangle.
pub struct Plot {
    pub line: Vec<Pos2>,
    /// Finished tasks, and how many were done by then.
    pub dots: Vec<(Pos2, usize)>,
    /// Heights of the lines across, and what each stands for.
    pub grid: Vec<(f32, usize)>,
    /// The chart's top, and what it says there.
    pub top: f32,
    pub heading: String,
    /// Whether the top stands for every task.
    pub whole: bool,
    /// When the chosen event happened.
    pub mark: Option<f32>,
}
impl Past<'_> {
    pub fn event(&self) -> Option<&Event> {
        self.events.get(self.chosen).copied()
    }
    pub fn when(&self, e: &Event) -> String {
        Moment::at(e.time).beside(Moment::at(self.now))
    }
    fn across(&self, time: f64) -> f32 {
        ((time - self.from) / (self.now - self.from).max(1.)).clamp(0., 1.) as f32
    }
    pub fn plot(&self, r: Rect) -> Plot {
        let x = |t: f64| egui::lerp(r.x_range(), self.across(t));
        let total = self.total.max(1);
        let done = self.finished.len();
        // A few finished tasks of very many would lie flat along the bottom.
        let whole = done * FLAT >= total;
        let most = if whole { total } else { (done * 2).max(GRID) };
        let y = |n: usize| egui::lerp(r.bottom()..=r.top(), n as f32 / most as f32);
        let mut line = vec![pos2(r.left(), y(0))];
        let mut dots = Vec::with_capacity(self.finished.len());
        for (n, f) in self.finished.iter().enumerate() {
            let x = x(f.at);
            line.extend([pos2(x, y(n)), pos2(x, y(n + 1))]);
            dots.push((pos2(x, y(n + 1)), n + 1));
        }
        line.push(pos2(r.right(), y(done)));
        let step = most.div_ceil(GRID);
        Plot {
            line,
            dots,
            // The chart's top has words of its own.
            grid: (0..most).step_by(step).map(|n| (y(n), n)).collect(),
            top: r.top(),
            heading: if whole {
                format!("All {} tasks", self.total)
            } else {
                format!("{done} of {} tasks done", self.total)
            },
            whole,
            mark: self.event().map(|e| x(e.time)),
        }
    }
    /// Names the finished task under the pointer, and chooses the event
    /// nearest to a press on the chart `r`.
    pub fn press(&self, res: egui::Response, r: Rect) -> Option<Act> {
        /// How near a point the pointer has to be, in points.
        const NEAR: f32 = 12.;
        let dots = self.plot(r).dots;
        let under = res.hover_pos().and_then(|at| {
            let near = |(p, _): &(Pos2, usize)| p.distance(at) < NEAR;
            self.finished.get(dots.iter().rposition(near)?)
        });
        let res = match under {
            Some(f) => {
                let when = Moment::at(f.at).beside(Moment::at(self.now));
                res.on_hover_text_at_pointer(format!("{}\n{when}", f.title))
            }
            None => res,
        };
        let at = res.interact_pointer_pos().filter(|_| res.clicked())?;
        self.nearest(r, at.x).map(Act::Choose)
    }
    /// The event nearest in time to a place across the chart.
    fn nearest(&self, r: Rect, x: f32) -> Option<i64> {
        let part = f64::from((x - r.left()) / r.width().max(1.));
        let time = self.from + part * (self.now - self.from);
        let gap = |e: &&&Event| (e.time - time).abs();
        let near = self.events.iter().min_by(|a, b| gap(a).total_cmp(&gap(b)));
        near.map(|e| e.id)
    }
}
/// "Codex to Gemini"
pub fn people(e: &Event) -> String {
    let who = if e.who == "user" {
        "You".into()
    } else {
        sentence(&e.who)
    };
    match &e.to {
        Some(to) => format!("{who} to {}", sentence(to)),
        None => who,
    }
}

impl Studio {
    /// Finished tasks with the time each was approved, oldest first.
    fn finished(&self) -> Vec<Finish> {
        let mut approved = std::collections::HashMap::new();
        for e in self.story.events.iter().filter(|e| e.beat == Beat::Approve) {
            // The newest approval comes first.
            approved.entry(e.task.as_str()).or_insert(e.time);
        }
        let mut done: Vec<_> = self
            .board
            .lane(4)
            .iter()
            .map(|c| Finish {
                at: approved
                    .get(c.id())
                    .copied()
                    .or_else(|| c.data["updated"].as_f64())
                    .unwrap_or_default(),
                title: field(&c.data, "title").into(),
            })
            .collect();
        done.sort_by(|a, b| a.at.total_cmp(&b.at));
        done
    }
    pub(super) fn past_events(&mut self, ui: &mut Ui, p: Paint) {
        self.story.refresh(&self.board);
        let theme = self.recall.theme;
        let within = |e: &&Event| theme.is_none_or(|t| THEMES[t].1.contains(&e.beat));
        let events: Vec<_> = self.story.events.iter().filter(within).rev().collect();
        let last = events.len().saturating_sub(1);
        let chosen = self
            .recall
            .chosen
            .and_then(|id| events.iter().position(|e| e.id == id))
            .unwrap_or(last);
        let finished = self.finished();
        let now = clock::now();
        let from = self
            .story
            .events
            .iter()
            .map(|e| e.time)
            .chain(finished.iter().map(|f| f.at))
            .filter(|t| *t > 0.)
            .fold(now, f64::min);
        let past = Past {
            finished,
            total: self.board.all.len(),
            from,
            now,
            events,
            chosen,
            seek: std::mem::take(&mut self.recall.seek),
            crew: &self.crew,
        };
        let counts = THEMES.map(|(_, beats)| {
            let all = &self.story.events;
            all.iter().filter(|e| beats.contains(&e.beat)).count()
        });
        let mut narrowed = theme;
        let mut themes = |ui: &mut Ui| {
            ui.horizontal_wrapped(|ui| {
                let mut key = |on: Option<usize>, name: String| {
                    if ui.add(design::toggle(theme == on, name)).clicked() {
                        narrowed = on;
                    }
                };
                key(None, "Everything".into());
                for (i, (name, _)) in THEMES.iter().enumerate() {
                    if counts[i] > 0 {
                        key(Some(i), format!("{name} {}", counts[i]));
                    }
                }
            });
        };
        let art = self.art();
        let act = match p.look.style {
            Style::Comic => comic::history::draw(ui, &past, &art, &mut themes, p),
            Style::Console => console::history::draw(ui, &past, &mut themes, p),
        };
        let ids: Vec<_> = past.events.iter().map(|e| e.id).collect();
        if narrowed != theme {
            self.recall.theme = narrowed;
            self.recall.seek = true;
        }
        match act {
            Some(Act::Choose(id)) => {
                self.recall.chosen = Some(id);
                self.recall.seek = true;
            }
            Some(Act::Step(n)) => {
                let to = chosen.saturating_add_signed(n).min(last);
                self.recall.chosen = ids.get(to).copied();
                self.recall.seek = true;
            }
            Some(Act::Open(task)) => self.open_task(&task, 0),
            None => {}
        }
    }
}
