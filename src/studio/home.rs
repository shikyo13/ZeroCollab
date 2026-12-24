//! The Home page: the facts it shows and what its controls do. Each look
//! draws the facts and answers with the control that was used.
use super::{
    crew::Look,
    dashboard::sentence,
    design::Cast,
    pace::Pace,
    poses::{Life, Pose, Poses, rig::LANDING},
    review::Kind,
    story::{Event, plain, pose},
    *,
};
use crate::board::Card;

/// One agent on Home.
pub struct Member {
    pub name: String,
    pub look: Look,
    pub state: String,
    /// The task in hand, or why there is none.
    pub doing: String,
    pub task: Option<String>,
    /// Tasks this agent finished, and all it was given.
    pub done: usize,
    pub given: usize,
    pub pose: Pose,
    /// What it is doing now, in a word or two.
    pub now: String,
    /// Its latest words, unless they are sealed.
    pub says: String,
    pub pace: Option<Pace>,
    pub working: bool,
    pub stopped: bool,
    pub followed: bool,
}
impl Member {
    pub fn title(&self) -> String {
        sentence(&self.name)
    }
    pub fn share(&self) -> f32 {
        self.done as f32 / self.given.max(1) as f32
    }
    /// What it is doing and for how long.
    pub fn status(&self) -> String {
        match &self.pace {
            Some(pace) if self.working => format!("{}, {}", self.now, pace.length()),
            _ => self.now.clone(),
        }
    }
}
/// A card that waits for the owner.
pub struct Waiting {
    card: Arc<Card>,
    pub kind: Kind,
    pub title: String,
    /// Who finished it, or asks.
    pub who: String,
    pub said: String,
    /// The owner may approve it without opening it first.
    pub quick: bool,
}
/// Work nobody is doing yet, and what holds it.
pub struct Upcoming {
    pub id: String,
    pub title: String,
    pub owner: String,
    /// Blocked, Queued or Open.
    pub state: &'static str,
    /// What it waits for, or the step it starts with.
    pub why: String,
}
/// Most tasks listed as coming up.
const UPCOMING: usize = 12;
pub struct Home {
    pub project: String,
    /// The team's goal, or the most pressing thing when there is none.
    pub goal: String,
    pub state: &'static str,
    pub next: &'static str,
    pub done: usize,
    pub total: usize,
    pub working: usize,
    pub queued: usize,
    /// How many cards wait for the owner.
    pub waits: usize,
    pub waiting: Option<Waiting>,
    pub crew: Vec<Member>,
    pub next_up: Vec<Upcoming>,
    pub run: &'static str,
    pub can_run: bool,
}
/// What the owner pressed.
pub enum Choice {
    Next,
    Approve,
    LookCloser,
    Task(String),
    Member(String),
    Follow(String),
    Stop(String),
    Run,
    Projects,
    Personal,
}
/// The robots and the clock a page animates with.
pub struct Art<'a> {
    pub poses: &'a Poses,
    pub cast: &'a Cast,
    pub clock: f32,
    pub moving: bool,
}
impl Art<'_> {
    /// The clock of one agent, so that they do not all move as one.
    fn own_clock(&self, who: &str) -> f32 {
        /// Seconds a letter of the name sets it apart.
        const APART: f32 = 0.37;
        self.clock + who.bytes().map(f32::from).sum::<f32>() * APART % 100.
    }
    /// The console's head of `who`: turned to its work, or looking about.
    pub fn head(&self, who: &str, busy: bool) -> Option<super::design::Tiles> {
        /// Pictures a second, pictures of a clip, and those from one look
        /// around to the next.
        const RATE: f32 = 24.;
        const CLIP: usize = 32;
        const APART: usize = 137;
        let at = (self.own_clock(who) * RATE) as usize;
        self.cast.frame(match at % APART {
            _ if !self.moving => 0,
            _ if busy => CLIP + at % CLIP,
            at if at < CLIP => at,
            _ => 0,
        })
    }
    /// How the robot of `who` moves now. It lands anew in every new pose.
    pub fn life(&self, ctx: &egui::Context, who: &str, pose: Pose, busy: bool) -> Life {
        let id = egui::Id::new(("pose", who));
        let landed = motion::changed(ctx, id, pose)
            .map(|(_, since)| since)
            .filter(|since| motion::runs(ctx, *since, LANDING));
        Life {
            clock: self.moving.then(|| self.own_clock(who)),
            busy,
            landed,
        }
    }
}

impl Studio {
    /// Agents at work, and turns waiting for one. The room lists at most one
    /// run for an agent, however many jobs it holds.
    pub(super) fn workload(&self) -> (usize, usize) {
        let queued = items(&self.runtime, "jobs")
            .iter()
            .filter(|j| j["state"] == "queued");
        (items(&self.runtime, "runs").len(), queued.count())
    }
    /// The next decision that waits for the owner.
    pub(super) fn waiting(&self) -> Option<Waiting> {
        projects::waiting(&self.runtime)
            .iter()
            .find_map(|w| Some(Waiting::read(w, &self.card_of(w)?)))
    }
    fn home(&self) -> Home {
        let jobs = items(&self.runtime, "jobs");
        let (working, queued) = self.workload();
        let first = |state: &str| jobs.iter().find(|j| j["state"] == state);
        let stuck = projects::stuck(&self.runtime).find(|j| !self.waits(field(j, "task_id")));
        let waiting = self.waiting();
        let done = self.board.all.values().filter(|c| c.lane == 4).count();
        let total = self.board.all.len();
        // Work that waits for the owner has a panel of its own in both looks.
        let (state, subject, next) = if let Some(job) = stuck {
            ("Needs attention", field(job, "title").into(), "Open queue")
        } else if let Some(job) = first("running") {
            ("In progress", field(job, "title").into(), "Watch progress")
        } else if let Some(job) = first("queued") {
            let state = if self.runtime["paused"] == true {
                "Paused"
            } else {
                "Queued"
            };
            (state, field(job, "title").into(), "Open queue")
        } else if self.nobody() {
            ("Team", String::new(), "Add a teammate")
        } else if total == 0 {
            ("Board", "No tasks yet".to_owned(), "Create a task")
        } else {
            ("Board", format!("{done} of {total} done"), "View tasks")
        };
        let goal = &self.runtime["goal"];
        let active = matches!(field(goal, "status"), "active" | "paused" | "blocked");
        let (run, _, can_run) = self.run_state(self.runtime["paused"] == true);
        Home {
            project: self.project_name(),
            goal: if active && !field(goal, "text").is_empty() {
                plain(field(goal, "text"))
            } else if subject.is_empty() {
                start::INVITATION.into()
            } else {
                format!("{state}: {subject}")
            },
            state,
            next,
            done,
            total,
            working,
            queued,
            waits: self.waiting_count(),
            waiting,
            crew: self.members(),
            next_up: self.upcoming(),
            run,
            can_run,
        }
    }
    /// Blocked work first, then what is queued, then what is open.
    fn upcoming(&self) -> Vec<Upcoming> {
        let job = |id: &str| {
            items(&self.runtime, "jobs")
                .iter()
                .find(|j| j["task_id"] == id)
        };
        let lanes = [0, 1, 2].map(|lane| self.board.lane(lane));
        let mut rows: Vec<(u8, Upcoming)> = lanes
            .iter()
            .flat_map(|cards| cards.iter())
            .filter_map(|card| {
                let t = &card.data;
                let job = job(card.id());
                let (rank, state) = match (card.lane, job.map(|j| field(j, "state"))) {
                    (_, Some("running")) => return None,
                    (2, _) => (0, "Blocked"),
                    (_, Some("queued")) => (1, "Queued"),
                    (_, Some(_)) => (0, "Blocked"),
                    _ => (2, "Open"),
                };
                let why = job
                    .map(|j| field(j, "reason"))
                    .filter(|s| !s.is_empty())
                    .unwrap_or(field(t, "next_action"));
                let row = Upcoming {
                    id: card.id().into(),
                    title: field(t, "title").into(),
                    owner: card.owner().into(),
                    state,
                    why: plain(why),
                };
                Some((rank, row))
            })
            .collect();
        rows.sort_by_key(|r| r.0);
        rows.truncate(UPCOMING);
        rows.into_iter().map(|r| r.1).collect()
    }
    /// The team, busiest first, then by name.
    pub(super) fn members(&self) -> Vec<Member> {
        let mut crew: Vec<Member> = self.runtime["agents"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, info)| info["archived"] != true)
            .map(|(name, info)| self.member(name, info))
            .collect();
        crew.sort_by(|a, b| b.working.cmp(&a.working).then(a.name.cmp(&b.name)));
        crew
    }
    pub(super) fn member(&self, name: &str, info: &V) -> Member {
        let find = |list: &str| {
            items(&self.runtime, list)
                .iter()
                .find(|r| r["agent"] == *name)
        };
        let run = find("runs");
        let job = find("jobs");
        let mine = || self.board.all.values().filter(|c| c.owner() == name);
        let task = run.or(job).map(|r| field(r, "task_id").to_owned());
        let sealed = job.is_some_and(|j| j["sealed"] == true || j["sealed"] == 1);
        let title = task
            .as_ref()
            .and_then(|id| self.board.all.get(id))
            .map(|c| field(&c.data, "title").to_owned())
            .or_else(|| job.map(|j| field(j, "title").to_owned()))
            .filter(|t| !t.is_empty());
        let working = run.is_some();
        let state = if working {
            "working"
        } else {
            field(info, "state")
        };
        Member {
            look: self.crew.look(name),
            doing: title.unwrap_or_else(|| {
                let detail = field(info, "detail");
                if detail.is_empty() {
                    "Ready for work".into()
                } else {
                    detail.into()
                }
            }),
            pose: pose(
                state,
                if sealed {
                    ""
                } else {
                    job.map_or("", |j| field(j, "tool"))
                },
                job.map_or("", |j| field(j, "phase")),
            ),
            state: state.into(),
            task: task.filter(|id| self.board.all.contains_key(id)),
            done: mine().filter(|c| c.lane == 4).count(),
            given: mine().count(),
            now: if sealed {
                "Working on a team decision".into()
            } else if working {
                board_view::activity_words(
                    job.map_or("", |j| field(j, "tool")),
                    job.map_or("", |j| field(j, "phase")),
                )
                .into()
            } else {
                sentence(&state.replace('_', " "))
            },
            says: self
                .live
                .speech
                .iter()
                .find(|s| s.agent == name && !s.sealed && !sealed)
                .map(|s| plain(stage::tail(&s.text, LATEST_WORDS)))
                .unwrap_or_default(),
            pace: self.pace(name),
            working,
            stopped: info["paused"] == true,
            followed: self.focus == name,
            name: name.to_owned(),
        }
    }
    pub(super) fn moving(&self) -> bool {
        !self.reduced && !self.preview
    }
    pub(super) fn art(&self) -> Art<'_> {
        Art {
            poses: &self.poses,
            cast: &self.cast,
            clock: if self.moving() { self.clock as f32 } else { 0. },
            moving: self.moving(),
        }
    }
    pub(super) fn team_home(&mut self, ui: &mut egui::Ui, p: Paint) {
        let home = self.home();
        let mut choice = None;
        egui::ScrollArea::vertical()
            .id_salt("team-home")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let art = self.art();
                let events = &self.story.events;
                choice = match p.look.style {
                    Style::Comic => comic::home::draw(ui, &home, events, &art, p),
                    Style::Console => console::home::draw(ui, &home, events, &art, p),
                };
                ui.add_space(14.);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Switch project").clicked() {
                        choice = Some(Choice::Projects);
                    }
                    if ui
                        .button("Personal workspace")
                        .on_hover_text(
                            "Open your earlier local board, journal and lab in a separate window",
                        )
                        .clicked()
                    {
                        choice = Some(Choice::Personal);
                    }
                });
                ui.collapsing("Open another team folder", |ui| self.saved_room(ui, p));
            });
        if self.moving() && !home.crew.is_empty() {
            ui.ctx().request_repaint_after(FRAME);
        } else if home.crew.iter().any(|m| m.working) {
            // The clock on each turn moves even when nothing else does.
            ui.ctx().request_repaint_after(TICK);
        }
        if let Some(choice) = choice {
            self.choose(choice, &home);
        }
    }
    fn choose(&mut self, choice: Choice, home: &Home) {
        match choice {
            Choice::Next => match home.next {
                "Add a teammate" => self.recruit(),
                "Create a task" => self.new_task(),
                "Watch progress" => self.page = Page::Live,
                "View tasks" => self.page = Page::Board,
                _ => self.open_queue(),
            },
            Choice::Approve => {
                if let Some(w) = &home.waiting {
                    self.approve(w);
                }
            }
            Choice::LookCloser => {
                if let Some(w) = &home.waiting {
                    self.look_closer(w);
                }
            }
            Choice::Task(id) => self.open_task(&id, 4),
            Choice::Member(name) => {
                self.open_team(&name);
            }
            Choice::Follow(name) => {
                if self.focus == name {
                    self.focus.clear();
                } else {
                    self.focus = name;
                    self.page = Page::Live;
                }
            }
            Choice::Stop(name) => {
                let stopped = self.runtime["agents"][&name]["paused"] == true;
                self.control(if stopped { "resume" } else { "stop" }, &name, json!({}));
            }
            Choice::Run => self.toggle_run(),
            Choice::Projects => self.open_projects(),
            Choice::Personal => self.open_personal(),
        }
    }
    pub(super) fn approve(&mut self, w: &Waiting) {
        if self.available() {
            self.move_card(&w.card, 4);
        }
    }
    pub(super) fn look_closer(&mut self, w: &Waiting) {
        self.open_review(w.card.id());
    }
    fn open_personal(&mut self) {
        if self.preview {
            return;
        }
        match std::env::current_exe()
            .and_then(|exe| std::process::Command::new(exe).arg("--personal").spawn())
        {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
            }
            Err(e) => self.error = format!("Could not open your personal workspace. {e}"),
        }
    }
}
/// Time between frames while something on a page moves.
pub const FRAME: std::time::Duration = std::time::Duration::from_millis(16);
/// Time between updates of a running clock.
pub const TICK: std::time::Duration = std::time::Duration::from_secs(1);
impl Waiting {
    fn read(entry: &V, card: &Arc<Card>) -> Self {
        let t = &card.data;
        let kind = Kind::of(entry);
        // What else stands on a card is no question.
        let (further, silent): (&[&str], _) = match kind {
            Kind::Question => (&[], "Nothing was written with it."),
            _ => (
                &["evidence", "review_summary", "next_action"],
                "Ready for your review",
            ),
        };
        let said = std::iter::once(field(entry, "text"))
            .chain(further.iter().map(|key| field(t, key)))
            .map(plain)
            .find(|s| !s.is_empty())
            .unwrap_or_else(|| silent.into());
        Self {
            title: field(t, "title").into(),
            kind,
            who: field(entry, "by").into(),
            said,
            quick: board_view::approves_on_move(card, 4),
            card: card.clone(),
        }
    }
}
/// Characters of an agent's latest words kept for Home.
const LATEST_WORDS: usize = 250;
/// Recent events worth a line on Home.
pub fn latest(events: &[Event], n: usize) -> impl Iterator<Item = &Event> {
    events.iter().take(n)
}
