//! The Work queue: what agents work on, what waits for its turn, what
//! stopped, and how the queue is run.
use super::{dashboard::sentence, design::*, rooms::card, *};
use egui::{TextEdit, Ui, vec2};

/// Height of a job, its two lines of text beside its keys.
const JOB: f32 = 50.;
const FACE: f32 = 38.;
/// Least width of a job with its keys on the same line.
const WIDE: f32 = 560.;

/// What was asked of a job.
enum Order {
    Show,
    Retry,
    Drop,
}
/// The groups of the queue, in the order they are listed.
#[derive(Clone, Copy, PartialEq)]
enum Group {
    Stopped,
    Working,
    Waiting,
}
impl Group {
    const ALL: [Self; 3] = [Self::Stopped, Self::Working, Self::Waiting];
    fn of(job: &V) -> Self {
        match field(job, "state") {
            "running" => Self::Working,
            "queued" => Self::Waiting,
            _ => Self::Stopped,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Stopped => "Needs attention",
            Self::Working => "Working now",
            Self::Waiting => "Waiting",
        }
    }
}
/// What an agent does in one phase of a task.
fn duty(phase: &str) -> &'static str {
    match phase {
        "project" => "Work in the linked project folder",
        "delegate" => "Choose an editor and agree on a check",
        "deliver" => "Prepare the solution",
        "correct" => "Address review feedback",
        "review" => "Review the proposed result",
        _ => "Reply to the request",
    }
}

impl Studio {
    pub(super) fn queue_panel(&mut self, ui: &mut Ui, p: Paint) {
        let mut order = None;
        card(ui, p, |ui| {
            let jobs = items(&self.runtime, "jobs");
            if jobs.is_empty() {
                section(ui, p, "Queue", "empty");
                ui.label("Start a task from the board, or ask the team in Chat.");
            }
            for group in Group::ALL {
                let mine: Vec<_> = jobs.iter().filter(|j| Group::of(j) == group).collect();
                if mine.is_empty() {
                    continue;
                }
                section(ui, p, group.name(), &mine.len().to_string());
                for (i, job) in mine.into_iter().enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    order = self
                        .job(ui, job, group, p)
                        .map(|o| (o, field(job, "task_id").to_owned()))
                        .or(order.take());
                }
                ui.add_space(8.);
            }
        });
        match order {
            Some((Order::Show, id)) => self.open_task(&id, 6),
            Some((Order::Retry, id)) => self.control("retry", "", json!({"task_id":id})),
            Some((Order::Drop, id)) => self.control("drop_job", "", json!({"task_id":id})),
            None => {}
        }
        self.team_session(ui, p);
    }
    fn job(&self, ui: &mut Ui, job: &V, group: Group, p: Paint) -> Option<Order> {
        let mut order = None;
        let who = field(job, "agent");
        let face = |ui: &mut Ui| {
            let (r, _) = ui.allocate_exact_size(vec2(FACE + 6., JOB), egui::Sense::hover());
            let look = self.crew.look(who);
            look.draw(ui.painter(), p.face, r.center(), FACE);
        };
        let words = |ui: &mut Ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.;
                ui.add_space(4.);
                ui.add(egui::Label::new(title(field(job, "title"), 16.)).truncate());
                let line = T::new(self.job_state(job, group)).color(p.quiet);
                ui.add(egui::Label::new(line).truncate())
                    .on_hover_text(duty(field(job, "phase")));
            });
        };
        let keys = |ui: &mut Ui| job_keys(ui, job, group);
        if ui.available_width() < WIDE {
            ui.horizontal(|ui| {
                face(ui);
                words(ui);
            });
            order = ui.horizontal_wrapped(keys).inner.or(order);
        } else {
            let row = vec2(ui.available_width(), JOB);
            ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
                order = keys(ui);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    face(ui);
                    words(ui);
                });
            });
        }
        if group == Group::Stopped {
            ui.colored_label(p.stages[2], field(job, "reason"));
        }
        if let Some(c) = self.board.all.get(field(job, "task_id"))
            && c.data["edit"].is_object()
        {
            ui.label(field(&c.data, "details"));
            let paths = items(&c.data, "paths").iter().filter_map(V::as_str);
            ui.label(format!(
                "May change {}",
                paths.collect::<Vec<_>>().join(", ")
            ));
        }
        order
    }
    /// Who has the job and how far it is.
    fn job_state(&self, job: &V, group: Group) -> String {
        let who = field(job, "agent");
        let doing = match group {
            Group::Working => self.member(who, &self.runtime["agents"][who]).status(),
            Group::Stopped => match field(job, "state") {
                "budget" => "Reached its limit".into(),
                state => sentence(state),
            },
            Group::Waiting => match job["remaining"].as_i64().filter(|s| *s > 0) {
                Some(wait) => format!("Starts in {}", duration(wait as u64 * 1000)),
                None => duty(field(job, "phase")).into(),
            },
        };
        let from = if job["chat"] == 1 {
            ", from Chat".into()
        } else {
            match job["asker"].as_str() {
                Some(asker) => format!(", for {}", sentence(asker)),
                None => String::new(),
            }
        };
        // A goal nobody is left to lead waits without a name.
        if who.is_empty() {
            return doing;
        }
        format!("{}: {doing}{from}", sentence(who))
    }
    /// How the queue is run: by this computer, a paired one or over the network.
    fn team_session(&mut self, ui: &mut Ui, p: Paint) {
        let paused = self.runtime["paused"] != false;
        let jobs = items(&self.runtime, "jobs");
        let queued = |j: &&V| j["state"] == "queued";
        let count = jobs.iter().filter(queued).count();
        let project = jobs.iter().filter(queued).any(|j| j["phase"] == "project");
        let folder = field(&self.runtime["goal"], "folder").to_owned();
        let linked = folder == field(&self.settings, "repository") && !folder.is_empty();
        let link = &self.runtime["link"];
        let waiting = link.get("used").is_some();
        let can = !paused && !waiting && (count > 0 || self.desk.standby);
        let ticket = field(link, "ticket").to_owned();
        let state = field(link, "status").to_owned();
        let used = link["used"].as_u64().unwrap_or_default();
        card(ui, p, |ui| {
            section(ui, p, "Team session", if paused { "paused" } else { "" });
            if !ticket.is_empty() {
                ui.label("One-time pairing code, for a trusted host only");
                ui.horizontal_wrapped(|ui| {
                    ui.monospace(&ticket);
                    if ui.button("Copy code").clicked() {
                        ui.ctx().copy_text(ticket.clone());
                    }
                });
            } else if waiting {
                ui.label(format!("{state}, {used} turns sent"));
            } else if !state.is_empty() {
                ui.label(state);
            }
            if waiting {
                return;
            }
            tick(ui, p, &mut self.desk.standby, "Stay available for new work");
            if project && !linked {
                ui.label("Link the original folder to resume.");
            }
            let why = if paused {
                "Resume the project first."
            } else {
                "Nothing waits. Choose “Stay available for new work” to start anyway."
            };
            let standby = self.desk.standby;
            ui.horizontal_wrapped(|ui| {
                if paused && ui.add(main_key(p, "Resume project")).clicked() {
                    self.change(json!({"action":"resume"}));
                }
                let (name, ready, body) = if project {
                    let body = json!({"standby":standby,"folder":folder});
                    ("Run in folder", can && linked, body)
                } else {
                    let body = json!({"paired":false,"standby":standby});
                    ("Run locally", can, body)
                };
                let run = ui.add_enabled(ready && self.available(), main_key(p, name));
                if run.on_disabled_hover_text(why).clicked() {
                    self.control("connect", "", body);
                }
                let pair = ui.add_enabled(can && cfg!(windows), Button::new("Pair room"));
                if pair
                    .on_hover_text("Run the queue using a trusted host’s signed-in providers")
                    .on_disabled_hover_text(why)
                    .clicked()
                {
                    self.control("connect", "", json!({"paired":true,"standby":standby}));
                }
            });
            ui.collapsing("Network worker", |ui| self.network_worker(ui, can, p));
        });
    }
    fn network_worker(&mut self, ui: &mut Ui, can: bool, p: Paint) {
        ui.label("On the signed-in PC, run this from the project folder.");
        ui.monospace("zc-provider.exe --serve-room PRIVATE_IP:0");
        let label = subhead(ui, "One-use invitation from a trusted worker");
        row(ui, |ui| {
            let width = (ui.available_width() - 156.).max(140.);
            let field = TextEdit::singleline(&mut self.desk.network_invite);
            row_field(ui, width, field.password(true)).labelled_by(label.id);
            let ready = can && self.available() && !self.desk.network_invite.trim().is_empty();
            if ui
                .add_enabled(ready, main_key(p, "Connect worker"))
                .clicked()
            {
                let invitation = std::mem::take(&mut self.desk.network_invite);
                let body = json!({"invite":invitation.trim(),"standby":self.desk.standby});
                self.control("connect", "", body);
            }
        });
    }
}
fn job_keys(ui: &mut Ui, job: &V, group: Group) -> Option<Order> {
    let mut order = None;
    // One teammate asked another, so it is no task.
    let message = job["asker"].is_string();
    let show = if message { "View message" } else { "View task" };
    if job["chat"] != 1 && ui.button(show).clicked() {
        order = Some(Order::Show);
    }
    if group != Group::Working {
        let mut remove = ui.button("Remove from queue");
        if message {
            remove = remove.on_hover_text("Whoever asked hears that nobody answers.");
        }
        if remove.clicked() {
            order = Some(Order::Drop);
        }
    }
    if group == Group::Stopped {
        let again = if job["state"] == "budget" {
            "Continue from checkpoint"
        } else {
            "Retry this turn"
        };
        let charge = "The provider may have charged for the previous attempt.";
        if ui.button(again).on_hover_text(charge).clicked() {
            order = Some(Order::Retry);
        }
    }
    order
}
