//! What a team still needs before it can start, said in the window beside the
//! keys that fix it.
use super::*;
use crate::workspace::room::start::{self, Missing};

/// What an empty team hears on Home and Team.
pub(super) const INVITATION: &str =
    "Nobody is on the team yet. Whoever you add first answers your messages and leads the work.";

impl Studio {
    /// What keeps the whole team of this project from working.
    pub(super) fn team_missing(&self) -> Option<Missing> {
        let agents = &self.runtime["agents"];
        // Before the room has answered nobody knows who is on the team.
        (self.native && agents.is_object())
            .then(|| start::team(agents))
            .flatten()
    }
    pub(super) fn nobody(&self) -> bool {
        self.team_missing() == Some(Missing::Teammate)
    }
    /// Opens the form that adds a teammate.
    pub(super) fn recruit(&mut self) {
        self.settle();
        self.go(Page::Crew, "Team");
        self.desk.saved("role");
        self.desk.form = true;
    }
    /// Takes a refusal away once something is being done about it, and the
    /// form it came from, which would cover the page that fixes it.
    fn settle(&mut self) {
        if Missing::said(&self.error).is_some() {
            self.error.clear();
        }
        self.put_form_away();
    }
    pub(super) fn open_projects(&mut self) {
        self.settle();
        self.page = Page::Rooms;
        self.admin.tab = rooms::Tab::Projects as u8;
    }
    /// Says what is missing, with the keys that fix it. `also` is a way out
    /// that only this place knows. Answers whether that one was pressed.
    pub(super) fn missing_note(
        &mut self,
        ui: &mut egui::Ui,
        p: Paint,
        missing: Missing,
        also: Option<&str>,
    ) -> bool {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(p.stages[2], missing.words());
            let out = also.is_some_and(|word| ui.button(word).clicked());
            self.fixes(ui, missing);
            out
        })
        .inner
    }
    /// The last refusal, with the keys that fix it when something is missing.
    pub(super) fn refusal(&mut self, ui: &mut egui::Ui, p: Paint) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Dismiss").clicked() {
                self.error.clear();
            }
            let said = ui.colored_label(p.stages[2], &self.error);
            ui.ctx().accesskit_node_builder(said.id, |node| {
                node.set_live(egui::accesskit::Live::Assertive);
            });
            if let Some(missing) = Missing::said(&self.error) {
                self.fixes(ui, missing);
            }
        });
    }
    /// Keys that fix what is missing.
    fn fixes(&mut self, ui: &mut egui::Ui, missing: Missing) {
        if missing == Missing::Checker
            && field(&self.settings, "repository").is_empty()
            && ui.button("Link folder").clicked()
        {
            self.open_projects();
        }
        let stopped = missing == Missing::Awake || start::asleep(&self.runtime["agents"]);
        if stopped && ui.button("Open Team").clicked() {
            self.settle();
            self.go(Page::Crew, "Team");
        }
        if missing != Missing::Awake && ui.button("Add teammate").clicked() {
            self.recruit();
        }
    }
}
