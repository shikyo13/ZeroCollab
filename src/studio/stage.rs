//! The Live stage: who is working on what, and what passes between them.
//! Each look draws these facts and answers with the control that was used.
use super::{
    crew::Look,
    dashboard::sentence,
    home::{Art, FRAME, TICK},
    pace::Pace,
    poses::Pose,
    story::{Event, plain, pose},
    *,
};
use egui::{
    FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, TextureHandle, pos2, vec2,
};

/// How long the newest handoff takes to cross the stage, seconds.
const FLIGHT: f64 = 1.15;
/// Where a still picture shows a handoff on its way.
const HALFWAY: f32 = 0.44;
/// Most handoffs drawn.
const EXCHANGES: usize = 12;
/// Characters of a finished answer, and of one being written.
const ANSWER: usize = 350;
const DRAFT: usize = 250;

/// One agent on the stage.
pub struct Seat {
    pub id: String,
    pub look: Look,
    pub state: String,
    /// What it is doing, in a word or two.
    pub activity: String,
    /// The task, or the model when there is none.
    pub title: String,
    pub says: String,
    pub running: bool,
    pub sealed: bool,
    /// Working without words to show yet.
    pub silent: bool,
    pub task: Option<String>,
    /// What a press on the agent does.
    pub target: String,
    pub pose: Pose,
    pub pace: Option<Pace>,
    pub picture: Option<TextureHandle>,
}
impl Seat {
    pub fn name(&self) -> String {
        sentence(&self.id)
    }
    /// Nothing under way and nothing to say.
    pub fn resting(&self) -> bool {
        !self.running && matches!(self.state.as_str(), "idle" | "ready" | "available")
    }
}
/// Work passed from one agent to another.
pub struct Exchange {
    pub from: String,
    pub to: String,
    pub kind: String,
    pub title: String,
    pub text: String,
    pub task: Option<String>,
    /// Seconds since 1970, when the room recorded it.
    pub time: f64,
}
pub struct Show<'a> {
    pub seats: Vec<Seat>,
    /// Newest first.
    pub exchanges: Vec<Exchange>,
    /// How far the newest exchange has travelled, from 0 to 1.
    pub flight: f32,
    pub events: Vec<&'a Event>,
    pub board: &'a Board,
    pub crew: &'a crew::Crew,
    pub art: Art<'a>,
}
pub enum Act {
    Open(String),
    Follow(String),
    /// Read everything an agent said.
    Read(String),
    Enlarge(TextureHandle),
}

fn color(k: &str, p: Paint, crew: &crew::Crew) -> C {
    crew.look(k).hue(p.light)
}
fn labels(g: &Painter, at: Pos2, width: f32, s: &str, font: f32, c: C, rows: usize) {
    let mut job = egui::text::LayoutJob::simple(
        s[..s.floor_char_boundary(s.len().min(1200))].into(),
        FontId::proportional(font),
        c,
        width,
    );
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = false;
    let text = g.layout_job(job);
    g.galley(at, text, c);
}
pub fn tail(s: &str, n: usize) -> &str {
    if s.len() <= n {
        return s;
    }
    let rest = &s[s.ceil_char_boundary(s.len() - n)..];
    if let Some((_, recent)) = rest.rsplit_once(['.', '!', '?', '\n'])
        && recent.trim().len() > n / 3
    {
        return recent.trim_start();
    }
    rest.split_once(char::is_whitespace)
        .map_or(rest, |(_, recent)| recent.trim_start())
}
fn bubble(g: &Painter, rect: Rect, content: &str, title: &str, c: C, p: Paint, small: bool) {
    let x = if small {
        rect.left() + 22.
    } else {
        rect.center().x
    };
    let bottom = rect.bottom();
    let tip = pos2(x, bottom + 9.);
    let a = pos2(x - 9., bottom - 0.7);
    let b = pos2(x + 9., bottom - 0.7);
    let edge = Stroke::new(1.0_f32, c.gamma_multiply(0.65));
    g.rect(rect, 11., p.rail, edge, StrokeKind::Inside);
    g.add(Shape::convex_polygon(vec![a, tip, b], p.rail, Stroke::NONE));
    g.add(Shape::line(vec![a, tip, b], edge));
    let at = rect.min + vec2(13., 9.);
    labels(g, at, rect.width() - 24., title, 14., c, 1);
    labels(
        g,
        at + vec2(0., 22.),
        rect.width() - 24.,
        content,
        15.,
        p.ink,
        if small { 1 } else { 4 },
    );
}

/// What was pressed in the list of work.
pub enum Work {
    /// A task and the tab it opens on.
    Task(String, usize),
    Queue,
    Turns,
    /// One turn that belongs to a question instead of a task.
    Turn(String),
}
impl Studio {
    pub(super) fn follow_work(&mut self, work: Option<Work>) {
        match work {
            Some(Work::Task(id, tab)) => self.open_task(&id, tab),
            Some(Work::Queue) => self.open_queue(),
            Some(Work::Turns) => self.open_turns(),
            Some(Work::Turn(id)) => {
                self.open_turns();
                self.desk.history = V::Null;
                self.desk.detail = V::Null;
                self.desk.filter = id;
            }
            None => {}
        }
    }
    fn open_turns(&mut self) {
        self.page = Page::Rooms;
        self.admin.tab = 10;
    }
    pub(super) fn band(&mut self, ui: &mut egui::Ui, p: Paint) {
        if !self.hosted || self.runtime["paused"] == true || !self.connected {
            return;
        }
        let slots = (ui.available_width() / 308.).floor().clamp(1., 4.) as usize;
        let mut active = Vec::with_capacity(slots);
        for run in items(&self.runtime, "runs") {
            let id = field(run, "agent");
            if id.is_empty() {
                continue;
            }
            let Some(s) = self
                .live
                .speech
                .iter()
                .find(|s| s.run == field(run, "id") && s.draft)
            else {
                continue;
            };
            active.push((id, s));
            if active.len() == slots {
                break;
            }
        }
        if active.is_empty() {
            return;
        }
        let mut follow = None;
        ui.columns(active.len(), |cols| {
            for ((id, s), ui) in active.iter().zip(cols.iter_mut()) {
                let (rect, r) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 75.), Sense::click());
                let g = ui.painter();
                let c = color(id, p, &self.crew);
                self.crew
                    .look(id)
                    .draw(g, p.face, rect.left_center() + vec2(22., -5.), 45.);
                let body = if s.sealed {
                    "Sealed position"
                } else {
                    tail(&s.text, 115)
                };
                bubble(
                    g,
                    Rect::from_min_max(rect.min + vec2(50., 1.), rect.max - vec2(0., 12.)),
                    body,
                    &format!("{id}   ·   writing"),
                    c,
                    p,
                    true,
                );
                if r.on_hover_text("Follow this speaker in Live").clicked() {
                    follow = Some(id.to_string())
                }
            }
        });
        if let Some(name) = follow {
            self.focus = name;
            self.page = Page::Live;
            self.transcript = true;
        }
    }
    /// The facts the stage shows now, or showed when the view was paused.
    fn seats(
        &self,
        scene: &Live,
        media: &mut Option<crate::media::Media>,
        ctx: &egui::Context,
    ) -> Vec<Seat> {
        let mut people: Vec<&V> = scene.people.values().collect();
        people.sort_by_key(|v| v["order"].as_u64().unwrap_or(u64::MAX));
        let known = scene.people.contains_key(&self.focus);
        people
            .into_iter()
            .filter(|v| !known || field(v, "id") == self.focus)
            .map(|who| self.seat(who, scene, media, ctx))
            .collect()
    }
    fn seat(
        &self,
        who: &V,
        scene: &Live,
        media: &mut Option<crate::media::Media>,
        ctx: &egui::Context,
    ) -> Seat {
        let id = field(who, "id");
        let state = field(who, "state");
        let running = self.connected && state == "working";
        let voice = scene.speech.iter().find(|s| s.agent == id);
        let drafting = voice.is_some_and(|s| s.draft);
        let activity = field(who, "activity");
        let sealed = activity == "working on a team decision" || voice.is_some_and(|s| s.sealed);
        let first = |choices: [&str; 3]| -> String {
            choices
                .into_iter()
                .find(|s| !s.is_empty())
                .unwrap_or_default()
                .to_owned()
        };
        // An old answer says nothing about the work in hand.
        let current = self.native
            && !sealed
            && (running && !drafting || !matches!(state, "working" | "idle"));
        let says = if sealed {
            "Sealed until reveal".into()
        } else if current && running {
            activity.to_owned()
        } else if current {
            field(who, "reason").to_owned()
        } else if let Some(s) = voice {
            if s.draft {
                plain(tail(&s.text, DRAFT))
            } else {
                plain(&s.text[..s.text.floor_char_boundary(s.text.len().min(ANSWER))])
            }
        } else {
            let resting = match state {
                "idle" => "Last turn completed",
                "stopped" => "Stopped",
                "failed" => "Needs attention",
                _ => "Waiting for activity",
            };
            first([field(who, "reason"), activity, resting])
        };
        let card = self.board.all.get(field(who, "task_id"));
        let job = items(&self.runtime, "jobs")
            .iter()
            .find(|j| j["agent"] == id);
        let detail = |key: &str| {
            if sealed {
                ""
            } else {
                job.map_or("", |j| field(j, key))
            }
        };
        let artifact = &who["artifact"];
        Seat {
            look: self.crew.look(id),
            state: if self.connected {
                state.replace('_', " ")
            } else {
                "offline".into()
            },
            activity: if sealed {
                "Content hidden".into()
            } else {
                first([activity, field(who, "reason"), ""])
            },
            title: if sealed {
                "Private decision".into()
            } else {
                first([
                    field(who, "task_title"),
                    field(who, "model"),
                    field(who, "name"),
                ])
            },
            silent: running && !drafting && !sealed,
            says,
            running,
            sealed,
            target: match card {
                Some(card) => format!("Open task for @{id}: {}", field(&card.data, "title")),
                None => format!("Focus @{id}"),
            },
            task: card.map(|c| c.id().to_owned()),
            pose: pose(state, detail("tool"), detail("phase")),
            pace: self.pace(id),
            picture: (!sealed && !artifact.is_null())
                .then(|| media.as_mut()?.get(ctx, artifact, &self.board.project))
                .flatten(),
            id: id.to_owned(),
        }
    }
    fn exchanges(&self, scene: &Live) -> Vec<Exchange> {
        scene
            .links
            .iter()
            .filter(|v| {
                v["from"] != v["to"]
                    && (self.focus.is_empty() || v["from"] == self.focus || v["to"] == self.focus)
            })
            .take(EXCHANGES)
            .map(|v| {
                let card = self.board.all.get(field(v, "task_id"));
                let secret = v["kind"] == "decision_turn";
                let title = card.map_or(field(v, "task_title"), |c| field(&c.data, "title"));
                Exchange {
                    from: field(v, "from").into(),
                    to: field(v, "to").into(),
                    kind: field(v, "kind").replace('_', " "),
                    title: if secret { "Team decision" } else { title }.into(),
                    text: if secret {
                        String::new()
                    } else {
                        plain(field(v, "text"))
                    },
                    task: card.map(|c| c.id().to_owned()),
                    time: v["time"].as_f64().unwrap_or_default(),
                }
            })
            .collect()
    }
    pub(super) fn stage(&mut self, ui: &mut egui::Ui, p: Paint) {
        let mut media = self.media.take();
        let scene = self.still.as_ref().unwrap_or(&self.live);
        let quiet = self.reduced || self.still.is_some() || !self.connected;
        let mut art = self.art();
        art.moving &= !quiet;
        let show = Show {
            seats: self.seats(scene, &mut media, ui.ctx()),
            exchanges: self.exchanges(scene),
            flight: if self.preview {
                HALFWAY
            } else if quiet {
                1.
            } else {
                ((self.clock - self.link_time).max(0.) / FLIGHT).min(1.) as f32
            },
            events: self
                .story
                .events
                .iter()
                .filter(|e| e.involves(&self.focus))
                .collect(),
            board: &self.board,
            crew: &self.crew,
            art,
        };
        let moves = show.art.moving && (show.flight < 1. || show.seats.iter().any(|s| s.running));
        let mut leaf = self.leaf;
        let running = show.seats.iter().any(|s| s.running);
        let mut work = None;
        let mut watch = None;
        let act = egui::ScrollArea::vertical()
            .id_salt("stage")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let act = match p.look.style {
                    Style::Comic => comic::live::draw(ui, &show, &mut leaf, p, |ui| {
                        watch = self.live_tools(ui);
                    }),
                    Style::Console => console::live::draw(ui, &show, p, |ui| {
                        watch = self.live_tools(ui);
                    }),
                };
                ui.add_space(14.);
                let frame = if p.comic() {
                    Frame::new()
                } else {
                    design::boxed(p, 16)
                };
                frame.show(ui, |ui| work = self.work_list(ui, p));
                act
            })
            .inner;
        drop(show);
        self.leaf = leaf;
        self.media = media;
        if moves || leaf.turning(self.clock) {
            ui.ctx().request_repaint_after(FRAME);
        } else if running && self.still.is_none() {
            ui.ctx().request_repaint_after(TICK);
        }
        self.follow_work(work);
        self.watch(watch);
        match act {
            Some(Act::Open(id)) => self.open_task(&id, 0),
            Some(Act::Follow(name)) if self.focus == name => self.focus.clear(),
            Some(Act::Follow(name)) => self.focus = name,
            Some(Act::Read(name)) => {
                self.focus = name;
                self.transcript = true;
            }
            Some(Act::Enlarge(picture)) => self.zoom = Some(picture),
            None => {}
        }
    }
    /// Everything under way and the latest turns, under the stage.
    fn work_list(&self, ui: &mut egui::Ui, p: Paint) -> Option<Work> {
        ui.set_width(ui.available_width());
        let mut work = None;
        if self.native {
            ui.label(design::title("Work in progress", 21.));
            ui.add_space(4.);
            work = self.session_tape(ui, p);
            ui.add_space(8.);
            if self.still.is_none() {
                work = self.routing_map(ui, p).map(|id| Work::Task(id, 0)).or(work);
            }
        }
        if !self.native || !self.live.tools.is_empty() {
            ui.add_space(8.);
            ui.label(design::title("Tool activity", 21.));
            ui.add_space(4.);
            self.activity(ui, p);
        }
        work
    }
}
