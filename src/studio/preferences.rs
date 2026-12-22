//! The first page of Settings: the choices people change most, each a panel.
//! Everything else keeps a page of its own beside it.
use super::{files::Access, rooms::Tab, *};
use egui::Ui;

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
            Set::More(tab) => self.admin.tab = tab as u8,
        }
    }
}
