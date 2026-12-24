//! The first page of Settings: the choices people change most, each a panel.
//! Everything else keeps a page of its own beside it.
use super::{files::Access, rooms::Tab, *};
use crate::limit;
use egui::{Response, Ui};

/// Teammates the control shows room for before it grows.
pub const USUAL_TEAM: u64 = 8;

/// What the page shows.
pub struct Prefs {
    /// Agents that may work at the same time. None is no limit.
    pub at_once: Option<u64>,
    pub working: usize,
    /// None until the room has sent its manager settings.
    pub check_ins: Option<bool>,
    pub every: u64,
    pub ready_tasks: bool,
    pub alerts: bool,
    /// What the team may do in the project's folder.
    pub access: Access,
    pub paused: bool,
    pub look: Appearance,
    pub motion: bool,
    /// None where the system cannot limit it.
    pub processor: Option<Processor>,
}
/// What the agents of all projects may use of this PC's processor.
#[derive(Clone, Copy)]
pub struct Processor {
    /// In percent. 100 is no limit.
    pub share: u8,
    pub threads: u32,
}
impl Processor {
    pub const NAME: &str = "Processor for agents";
    /// Steps from nothing to the whole processor.
    pub const STEPS: u8 = 100 / limit::STEP;
    pub fn meaning(&self) -> String {
        let all = self.threads;
        if self.share == 100 {
            return format!("No limit: agents may use all {all} threads of this PC.");
        }
        let part = f64::from(u32::from(self.share) * all) / 100.;
        // Whole numbers stay whole, and others show one decimal.
        let part = (part * 10.).round() / 10.;
        format!(
            "{}% of this PC's {all} threads are {part}. All agents share them, in every project, with each build and test they start.",
            self.share
        )
    }
    /// The bar that shows the share, pressed or dragged to another one.
    /// `level` is how many steps are filled while it moves there.
    pub fn slide(&self, ui: &Ui, bar: egui::Rect) -> (f32, Response, Option<Set>) {
        let id = ui.id().with(Self::NAME);
        let res = ui.interact(bar, id, egui::Sense::click_and_drag());
        let name = format!("{}: {} percent", Self::NAME, self.share);
        let kind = egui::WidgetType::Slider;
        res.widget_info(|| egui::WidgetInfo::labeled(kind, true, &name));
        let time = ui.style().animation_time;
        let filled = f32::from(self.share / limit::STEP);
        let level = ui.ctx().animate_value_with_time(id, filled, time);
        let picked = res
            .interact_pointer_pos()
            .filter(|_| res.clicked() || res.dragged())
            .map(|at| {
                let part = (at.x - bar.left()) / bar.width();
                let step = (part * f32::from(Self::STEPS)).floor() + 1.;
                step.clamp(1., Self::STEPS.into()) as u8 * limit::STEP
            })
            .filter(|share| *share != self.share);
        (level, res, picked.map(Set::Share))
    }
    /// The share one press further, unless it ends there.
    pub fn stepped(&self, up: bool) -> Option<Set> {
        let next = limit::stepped(self.share, up);
        (next != self.share).then_some(Set::Share(next))
    }
}
pub enum Set {
    /// None takes the limit away.
    AtOnce(Option<u64>),
    CheckIns(bool),
    ReadyTasks(bool),
    Alerts(bool),
    Access(Access),
    Look(Appearance),
    Motion(bool),
    /// Percent of the processor.
    Share(u8),
    /// Open another page of Settings.
    More(Tab),
}
impl Prefs {
    /// The limit after a step up or down.
    pub fn stepped(&self, up: bool) -> Option<u64> {
        let now = self.at_once.unwrap_or(self.working.max(1) as u64);
        Some(if up { now + 1 } else { (now - 1).max(1) })
    }
    pub fn rhythm(&self) -> String {
        match self.check_ins {
            None => "Waiting for the room".into(),
            Some(true) => format!("Every {} minutes", self.every),
            Some(false) => "Off".into(),
        }
    }
}
impl Studio {
    fn prefs(&self) -> Prefs {
        let limits = &self.runtime["limits"];
        let audit = &self.admin.value["audit"];
        Prefs {
            at_once: limits["parallel_agents"].as_u64().filter(|n| *n > 0),
            working: self.workload().0,
            check_ins: audit.is_object().then(|| audit["enabled"] == true),
            every: audit["config"]["interval_minutes"].as_u64().unwrap_or(30),
            ready_tasks: limits["ready_task_wakes"] == 1,
            alerts: self.settings["alerts"] != false,
            access: Access::new(&self.settings),
            paused: self.runtime["paused"] == true,
            look: self.appearance,
            motion: !self.reduced,
            processor: self.processor(),
        }
    }
    fn processor(&self) -> Option<Processor> {
        /// Threads of the PC in the example.
        const EXAMPLE: u32 = 16;
        if self.preview {
            return Some(Processor {
                share: self.example_share,
                threads: EXAMPLE,
            });
        }
        cfg!(windows).then(|| Processor {
            share: limit::share(),
            threads: limit::threads(),
        })
    }
    /// Keeps the share for the next start and lets it count at once.
    fn set_share(&mut self, share: u8) {
        if self.preview {
            self.example_share = share;
        } else if let Err(e) = self
            .crew
            .save_share(share)
            .and_then(|()| limit::choose(share))
        {
            self.error = format!("Unable to change the processor limit: {e:#}");
        }
    }
    pub(super) fn preferences(&mut self, ui: &mut Ui, p: Paint) {
        let prefs = self.prefs();
        let free = self.available();
        let set = match p.look.style {
            Style::Comic => comic::settings::draw(ui, &prefs, free, p),
            Style::Console => console::settings::draw(ui, &prefs, free, p),
        };
        let Some(set) = set else { return };
        match set {
            Set::AtOnce(n) => self.set_limit("parallel_agents", n.unwrap_or(0)),
            Set::ReadyTasks(on) => self.set_limit("ready_task_wakes", on.into()),
            Set::CheckIns(on) => {
                // The room saves who leads and how often it checks in one go.
                let now = &self.runtime["responders"]["configured"];
                let body = json!({"lead":field(now, "lead"),"backup":field(now, "backup"),
                    "checkins":{"enabled":on,"interval_minutes":prefs.every}});
                let ready = self.available();
                self.control("lead", "", body);
                if ready {
                    // The form on Manager keeps what it holds.
                    self.admin.direct = true;
                    self.admin.checks = on;
                }
            }
            Set::Alerts(on) => self.control("notifications", "", json!({"enabled":on})),
            Set::Access(a) => self.control("access", "", json!({"mode":a.mode()})),
            Set::Look(look) => self.set_appearance(look),
            Set::Motion(on) => self.set_motion(on),
            Set::Share(share) => self.set_share(share),
            Set::More(tab) => self.admin.tab = tab as u8,
        }
    }
}
