//! Removing a teammate: what will happen, who takes over, and the last word
//! before it does. Team and Settings open the same dialog.
use super::{
    dashboard::sentence,
    design::*,
    rooms::{member, primary},
    *,
};
use crate::workspace::room::members;

const WIDTH: f32 = 500.;
const FACE: f32 = 64.;

/// A teammate the owner is about to remove.
pub(super) struct Leaving {
    name: String,
    /// Who leads and who backs up from then on. Empty is automatic.
    lead: String,
    backup: String,
    /// What the room says is still open, once it has answered.
    facts: V,
    /// Whether the teammate was at work when the room was asked.
    asked: Option<bool>,
}
impl Leaving {
    fn new(name: &str, roles: &V) -> Self {
        let stays = |role: &str| match field(roles, role) {
            who if who == name => String::new(),
            who => who.to_owned(),
        };
        let (mut lead, mut backup) = (stays("lead"), stays("backup"));
        if field(roles, "lead") == name {
            // The backup moves up.
            lead = std::mem::take(&mut backup);
        }
        Self {
            name: name.to_owned(),
            lead,
            backup,
            facts: V::Null,
            asked: None,
        }
    }
    /// The places that have to be filled again, as the room wants to hear it.
    fn successors(&self, roles: &V) -> V {
        if field(roles, "lead") == self.name {
            json!({"lead":self.lead,"backup":self.backup})
        } else if field(roles, "backup") == self.name {
            json!({"backup":self.backup})
        } else {
            json!({})
        }
    }
    fn receive(&mut self, facts: V) {
        if facts["agent"] == self.name.as_str() {
            self.facts = facts;
        }
    }
}

/// What the removal does to open work, a sentence each.
fn consequences(facts: &V, heir: Option<&str>, releases: bool) -> Vec<String> {
    let mut said = Vec::new();
    let mut count = |key: &str, one: &str, many: &str| match facts[key].as_u64() {
        None | Some(0) => {}
        Some(1) => said.push(one.to_owned()),
        Some(n) => said.push(format!("{n} {many}")),
    };
    count(
        "cards",
        "1 open card loses its owner and waits for a new one.",
        "open cards lose their owner and wait for a new one.",
    );
    count(
        "questions",
        "1 question in chat ends without an answer.",
        "questions in chat end without an answer.",
    );
    count(
        "requests",
        "1 review or follow-up asked of it is closed.",
        "reviews and follow-ups asked of it are closed.",
    );
    if facts["goal"] == true {
        said.push(match heir {
            Some(who) => format!("{} takes over the goal.", sentence(who)),
            None => "The goal pauses, because nobody is left to lead it.".into(),
        });
    }
    if said.is_empty() {
        said.push("It has no open work.".into());
    }
    if releases {
        said.push("Its right to update ZeroCollab ends.".into());
    }
    said.push("What it finished and wrote stays readable under its name.".into());
    said
}
/// What is left in a work folder, and where it is.
fn work_folder(ui: &mut egui::Ui, p: Paint, folder: &V) {
    subhead(ui, "Work folder");
    let holds = members::unfinished(folder);
    if let Some(problem) = folder["problem"].as_str() {
        let unknown = format!("It stays on this computer. What it holds is unknown: {problem}");
        ui.colored_label(p.stages[2], unknown);
    } else if holds.is_empty() {
        ui.label("It stays on this computer. The project already has all of its work.");
    } else {
        ui.label(format!("It stays on this computer, with {holds}."));
    }
    let path = T::new(field(folder, "path")).monospace().size(12.5);
    ui.add(egui::Label::new(path).wrap().selectable(true));
}

/// What was pressed in the dialog.
enum Press {
    Cancel,
    Stop,
    Chat(String),
    Remove,
}
impl Studio {
    /// Opens the dialog that removes a teammate from the project.
    pub(super) fn ask_to_remove(&mut self, name: &str) {
        let roles = &self.runtime["responders"]["configured"];
        self.leaving = Some(Leaving::new(name, roles));
    }
    pub(super) fn leave_facts(&mut self, facts: V) {
        if let Some(leaving) = &mut self.leaving {
            leaving.receive(facts);
        }
    }
    pub(super) fn leave_window(&mut self, ctx: &egui::Context, p: Paint) {
        let Some(mut leaving) = self.leaving.take() else {
            return;
        };
        let name = leaving.name.clone();
        let working = items(&self.runtime, "jobs")
            .iter()
            .any(|j| j["agent"] == name.as_str() && j["state"] == "running");
        if leaving.asked != Some(working) && self.available() {
            leaving.asked = Some(working);
            self.resource("member", json!({"agent":name}));
        }
        let mut press = None;
        let title = format!("Remove {} from the team?", sentence(&name));
        dialog(ctx, p, &title, WIDTH, |ui| {
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 130.).max(96.))
                .show(ui, |ui| press = self.leave_form(ui, p, &mut leaving, working));
        });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            press = Some(Press::Cancel);
        }
        match press {
            None => {}
            Some(Press::Cancel) => return,
            Some(Press::Stop) => self.control("stop", &name, json!({})),
            Some(Press::Chat(id)) => {
                if id != self.channel {
                    self.control("use_channel", "", json!({"name":id}));
                }
                self.go(Page::Chat, "Chat");
                return;
            }
            Some(Press::Remove) => {
                let roles = leaving.successors(&self.runtime["responders"]["configured"]);
                self.control(members::LEFT, &name, roles);
            }
        }
        self.leaving = Some(leaving);
    }
    fn leave_form(
        &self,
        ui: &mut egui::Ui,
        p: Paint,
        leaving: &mut Leaving,
        working: bool,
    ) -> Option<Press> {
        let name = leaving.name.clone();
        let who = sentence(&name);
        let mut rest = self.runtime["agents"].clone();
        if let Some(team) = rest.as_object_mut() {
            team.remove(&name);
        }
        let team = json!({"agents":rest});
        let roles = &self.runtime["responders"]["configured"];
        let (leads, backs) = (
            field(roles, "lead") == name,
            field(roles, "backup") == name,
        );
        let mut press = None;
        let known = leaving.facts.is_object();
        ui.horizontal_top(|ui| {
            handoff::emblem(ui, p, &self.crew, &name, FACE);
            ui.add_space(6.);
            ui.vertical(|ui| {
                if !known {
                    ui.label("Looking at its open work…");
                    return;
                }
                let heir = members::heir(&team["agents"], &leaving.lead, &leaving.backup);
                let releases = self.runtime["release_manager"] == name.as_str();
                for line in consequences(&leaving.facts, heir, releases) {
                    ui.label(line);
                }
            });
        });
        if leads || backs {
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                if leads {
                    member(ui, "New lead", &mut leaving.lead, &team, "Automatic");
                }
                member(ui, "New backup", &mut leaving.backup, &team, "Automatic");
            });
        }
        let clash = !leaving.lead.is_empty() && leaving.lead == leaving.backup;
        if clash {
            ui.colored_label(p.stages[2], "Choose a different backup.");
        } else if leads {
            let heir = members::heir(&team["agents"], &leaving.lead, &leaving.backup);
            ui.label(match heir {
                Some(next) => format!("{} leads the team from then on.", sentence(next)),
                None => "Nobody is left to lead the team.".into(),
            });
        }
        let folders = items(&leaving.facts, "folders");
        for folder in folders {
            work_folder(ui, p, folder);
        }
        if !folders.is_empty() {
            ui.label(format!("Add {name} again to go on from there."));
        }
        ui.add_space(6.);
        let decision = &leaving.facts["decision"];
        if working {
            ui.colored_label(p.stages[2], format!("{who} is working. Stop it first."));
        } else if decision.is_object() {
            let chat = field(decision, "title");
            let taken = format!("{who} takes part in the open team decision in {chat}. End it first.");
            ui.colored_label(p.stages[2], taken);
        }
        if !self.error.is_empty() {
            ui.colored_label(p.stages[2], &self.error);
        }
        ui.horizontal_wrapped(|ui| {
            let free = self.available();
            if working {
                if primary(ui, p, &format!("Stop {who}"), free) {
                    press = Some(Press::Stop);
                }
            } else if decision.is_object() {
                if primary(ui, p, "Open chat", free) {
                    press = Some(Press::Chat(field(decision, "chat").to_owned()));
                }
            } else if primary(ui, p, &format!("Remove {who}"), free && known && !clash) {
                press = Some(Press::Remove);
            }
            if ui.button("Cancel").clicked() {
                press = Some(Press::Cancel);
            }
        });
        press
    }
    /// Drafts, filters and forms that name someone who left the team since
    /// `before` start over.
    pub(super) fn forget_absent(&mut self, before: &V) {
        if before["project_id"] != self.runtime["project_id"] {
            return;
        }
        let team = &self.runtime["agents"];
        let gone: Vec<String> = before["agents"]
            .as_object()
            .into_iter()
            .flat_map(|all| all.keys())
            .filter(|who| team.get(who.as_str()).is_none())
            .cloned()
            .collect();
        let left = |who: &str| gone.iter().any(|name| name == who);
        for name in [
            &mut self.admin.owner,
            &mut self.admin.lead,
            &mut self.admin.backup,
            &mut self.new_owner,
            &mut self.draft.owner,
            &mut self.crew.selected,
            &mut self.focus,
        ] {
            if left(name) {
                name.clear();
            }
        }
        if left(self.desk.edited()) {
            self.desk.saved("role");
        }
        if self.leaving.as_ref().is_some_and(|l| left(&l.name)) {
            self.leaving = None;
        }
    }
}
