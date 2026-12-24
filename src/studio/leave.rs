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
    /// Whether the room has said what is still open.
    pub fn known(&self) -> bool {
        self.facts.is_object()
    }
    /// Whether one teammate was chosen for both places.
    fn clash(&self) -> bool {
        !self.lead.is_empty() && self.lead == self.backup
    }
}

/// What keeps a teammate from being removed now.
pub(super) enum Hold {
    Working,
    /// The chat of an open team decision, by its key and its name.
    Decision(String, String),
}
impl Hold {
    pub fn read(facts: &V, working: bool) -> Option<Self> {
        let open = &facts["decision"];
        if working {
            return Some(Self::Working);
        }
        open.is_object()
            .then(|| Self::Decision(field(open, "chat").into(), field(open, "title").into()))
    }
    pub fn words(&self, name: &str) -> String {
        let who = sentence(name);
        match self {
            Self::Working => format!("{who} is working. Stop it first."),
            Self::Decision(_, chat) => {
                format!("{who} takes part in the open team decision in {chat}. End it first.")
            }
        }
    }
    /// Name of the key that does something about it.
    pub fn key(&self, name: &str) -> String {
        match self {
            Self::Working => format!("Stop {}", sentence(name)),
            Self::Decision(..) => "Open chat".into(),
        }
    }
}

/// What the removal does to open work, a sentence each.
pub(super) fn consequences(facts: &V, heir: Option<&str>, releases: bool) -> Vec<String> {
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
    said
}
/// What is left in a work folder, and where it is.
pub(super) fn work_folder(ui: &mut egui::Ui, p: Paint, folder: &V) {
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
    Loosen(Hold),
    Remove,
}
impl Studio {
    pub(super) fn at_work(&self, name: &str) -> bool {
        items(&self.runtime, "jobs")
            .iter()
            .any(|j| j["agent"] == name && j["state"] == "running")
    }
    /// Does something about what keeps a teammate here. Answers whether that
    /// leads to another page.
    pub(super) fn loosen(&mut self, name: &str, hold: &Hold) -> bool {
        let Hold::Decision(chat, _) = hold else {
            self.control("stop", name, json!({}));
            return false;
        };
        if *chat != self.channel {
            self.control("use_channel", "", json!({"name":chat}));
        }
        self.go(Page::Chat, "Chat");
        true
    }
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
        let working = self.at_work(&name);
        if leaving.asked != Some(working) && self.available() {
            leaving.asked = Some(working);
            self.resource("member", json!({"agent":name}));
        }
        let mut press = None;
        let title = format!("Remove {} from the team?", sentence(&name));
        dialog(ctx, p, &title, WIDTH, |ui| {
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 210.).max(96.))
                .auto_shrink([false, true])
                .show(ui, |ui| self.leave_story(ui, p, &mut leaving));
            ui.add_space(6.);
            press = self.leave_keys(ui, p, &leaving, working);
        });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            press = Some(Press::Cancel);
        }
        match press {
            None => {}
            Some(Press::Cancel) => return,
            Some(Press::Loosen(hold)) => {
                if self.loosen(&name, &hold) {
                    return;
                }
            }
            Some(Press::Remove) => {
                let roles = leaving.successors(&self.runtime["responders"]["configured"]);
                self.control(members::LEFT, &name, roles);
            }
        }
        self.leaving = Some(leaving);
    }
    /// What will happen, and who takes over.
    fn leave_story(&self, ui: &mut egui::Ui, p: Paint, leaving: &mut Leaving) {
        let name = leaving.name.clone();
        let mut rest = self.runtime["agents"].clone();
        if let Some(team) = rest.as_object_mut() {
            team.remove(&name);
        }
        let team = json!({"agents":rest});
        let roles = &self.runtime["responders"]["configured"];
        let (leads, backs) = (field(roles, "lead") == name, field(roles, "backup") == name);
        let known = leaving.known();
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
                ui.label("What it finished and wrote stays readable under its name.");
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
        if leaving.clash() {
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
    }
    /// What stands in the way, and the keys.
    fn leave_keys(
        &self,
        ui: &mut egui::Ui,
        p: Paint,
        leaving: &Leaving,
        working: bool,
    ) -> Option<Press> {
        let who = sentence(&leaving.name);
        let mut press = None;
        let hold = Hold::read(&leaving.facts, working);
        if let Some(hold) = &hold {
            ui.colored_label(p.stages[2], hold.words(&leaving.name));
        }
        if !self.error.is_empty() {
            ui.colored_label(p.stages[2], &self.error);
        }
        ui.horizontal_wrapped(|ui| {
            let free = self.available();
            if let Some(hold) = hold {
                if primary(ui, p, &hold.key(&leaving.name), free) {
                    press = Some(Press::Loosen(hold));
                }
            } else {
                let ready = free && leaving.known() && !leaving.clash();
                if primary(ui, p, &format!("Remove {who}"), ready) {
                    press = Some(Press::Remove);
                }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_backup_is_suggested_as_the_new_lead() {
        let roles = json!({"lead":"codex","backup":"opus"});
        let of = |name| Leaving::new(name, &roles).successors(&roles);
        assert_eq!(of("codex"), json!({"lead":"opus","backup":""}));
        assert_eq!(of("opus"), json!({"backup":""}));
        assert_eq!(of("gemini"), json!({}));
        let mut leaving = Leaving::new("codex", &roles);
        leaving.backup = "opus".into();
        assert!(leaving.clash());
        leaving.receive(json!({"agent":"gemini"}));
        assert!(!leaving.known());
    }
    #[test]
    fn the_dialog_names_only_what_happens() {
        let quiet = consequences(&json!({"cards":0,"goal":false}), Some("opus"), false);
        assert_eq!(quiet[0], "It has no open work.");
        assert_eq!(quiet.len(), 1);
        let last = consequences(&json!({"cards":2,"goal":true}), None, true);
        assert!(last[0].starts_with("2 open cards lose their owner"));
        assert!(last[1].starts_with("The goal pauses"));
        assert!(last[2].starts_with("Its right to update"));
    }
}
