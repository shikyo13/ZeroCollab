//! Team presets in the window: every kept team, what taking one over does to
//! the open project, and the choice of a team for a new project.
use super::{
    dashboard::sentence,
    design::*,
    leave::{Hold, consequences, work_folder},
    rooms::primary,
    team::{ENGINES, effort_name},
    *,
};
use crate::workspace::room::{members, presets};
use egui::{ScrollArea, TextEdit, Ui};

/// Name of the dialog and of the keys that open it.
pub(super) const NAME: &str = "Team presets";
/// The key an empty team has for them.
pub(super) const OFFER: &str = "Use a preset";
const WIDTH: f32 = 560.;
const FACE: f32 = 38.;
const LEFT_OUT: &str = "Models, effort, roles, looks, lead, backup and who is stopped are saved. Approved skills and the CLI environment account are not.";
/// What the confirmation says about those who are on both teams.
const KEEPS: &str = "Whoever stays keeps their approved skills and account, and is stopped or active as before. Work they already have goes on with the model it started with.";

/// What the dialog shows. Everything after the list is about one preset.
#[derive(Clone, Copy, Default, PartialEq)]
enum Step {
    #[default]
    List,
    Rename,
    /// Put the team of this project into it.
    Change,
    Delete,
    /// Give this project its team.
    Use,
}
#[derive(Default)]
pub(super) struct Presets {
    open: bool,
    step: Step,
    /// The preset the step is about.
    id: String,
    /// Name for the team that is saved next, and for the one being renamed.
    draft: String,
    rename: String,
    /// Who would leave, and whether they are at work.
    leave: Vec<(String, bool)>,
    /// The same when the room was last asked about them.
    asked: Option<Vec<(String, bool)>>,
    /// What the room said is still open for each of them.
    facts: Vec<V>,
}
impl Presets {
    fn list(&mut self) {
        (self.step, self.asked) = (Step::List, None);
        self.leave.clear();
        self.facts.clear();
    }
    /// Takes what the room said, unless it is about others by now.
    pub fn receive(&mut self, facts: V) {
        self.facts = facts.as_array().cloned().unwrap_or_default();
        if !self.known() {
            self.facts.clear();
        }
    }
    /// Whether the room has said what is open for everyone who would leave.
    fn known(&self) -> bool {
        let said = self.facts.iter().map(|one| field(one, "agent"));
        said.eq(self.leave.iter().map(|(who, _)| who.as_str()))
    }
    #[cfg(test)]
    pub fn shown(&self) -> bool {
        self.open
    }
    #[cfg(test)]
    pub fn answered(&self) -> bool {
        self.asked.is_some() && self.known()
    }
    /// The room has done `op`.
    pub fn saved(&mut self, op: &str) {
        match op {
            presets::USE => *self = Self::default(),
            "preset_save" => self.draft.clear(),
            _ => self.list(),
        }
    }
}

/// What was pressed in the dialog.
enum Press {
    Close,
    Back,
    Ask(Step, String),
    Send(&'static str, V),
    Loosen(String, Hold),
}

/// How a preset sets someone up, in a few words.
fn setup_words(setup: &V) -> String {
    let engine = field(setup, "engine");
    let provider = ENGINES.iter().find(|(key, _)| *key == engine);
    let model = match field(setup, "model") {
        "" => "default model",
        model => model,
    };
    let effort = effort_name(field(setup, "effort")).to_lowercase();
    format!(
        "{}, {model}, {effort} effort",
        provider.map_or(engine, |(_, name)| name)
    )
}
/// What changes for someone who stays, or nothing.
fn changes(old: &V, new: &V, another_look: bool) -> Option<String> {
    let differs = |keys: &[&str]| keys.iter().any(|key| old[*key] != new[*key]);
    let mut said = Vec::new();
    if differs(&["engine", "model", "effort"]) {
        said.push(setup_words(new));
    }
    if differs(&["port"]) && !new["port"].is_null() {
        said.push(format!("port {}", new["port"]));
    }
    if differs(&["role"]) {
        said.push(
            if field(new, "role").is_empty() {
                "no role"
            } else {
                "another role"
            }
            .into(),
        );
    }
    if another_look {
        said.push("another look".into());
    }
    (!said.is_empty()).then(|| said.join(", "))
}
/// How many a preset has, who leads them and who is stopped.
fn summary(preset: &V) -> String {
    let count = match preset["agents"].as_object().map_or(0, |all| all.len()) {
        1 => "1 teammate".into(),
        n => format!("{n} teammates"),
    };
    let stopped: Vec<_> = team(&preset["agents"])
        .filter(|(_, member)| member["paused"] == true)
        .map(|(who, _)| who)
        .collect();
    let stopped = match stopped.len() {
        0 => String::new(),
        1 => format!(" {} is stopped.", names(&stopped)),
        _ => format!(" {} are stopped.", names(&stopped)),
    };
    format!("{count}. {}{stopped}", led(preset))
}
fn led(preset: &V) -> String {
    let lead = match field(preset, "lead") {
        "" => "The lead is automatic".into(),
        who => format!("{} leads", sentence(who)),
    };
    match field(preset, "backup") {
        "" => format!("{lead}."),
        who => format!("{lead}, {} is backup.", sentence(who)),
    }
}
/// The names in `who`, as a sentence starts with them.
fn names(who: &[&str]) -> String {
    let all: Vec<_> = who.iter().map(|name| sentence(name)).collect();
    match all.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => all.concat(),
    }
}
/// Who is on a team, by name.
fn team(of: &V) -> impl Iterator<Item = (&str, &V)> {
    let all = of.as_object().into_iter().flatten();
    all.map(|(who, member)| (who.as_str(), member))
}
/// A key of one preset among several. Its full name says whose it is.
fn key_of(ui: &mut Ui, word: &str, preset: &str) -> bool {
    let res = ui.button(word);
    let full = format!("{word}: {preset}");
    let kind = egui::WidgetType::Button;
    res.widget_info(|| egui::WidgetInfo::labeled(kind, res.enabled(), &full));
    res.clicked()
}
/// A field for the name of a preset. Answers whether Enter was pressed in it.
fn name_field(ui: &mut Ui, caption: &str, name: &mut String) -> bool {
    let caption = ui.label(caption);
    let edit = TextEdit::singleline(name).char_limit(presets::LONGEST);
    let res = wide_field(ui, edit).labelled_by(caption.id);
    res.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

impl Studio {
    /// Every team that was kept, by name.
    pub(super) fn kept_teams(&self) -> &[V] {
        items(&self.admin.value, "presets")
    }
    pub(super) fn open_presets(&mut self) {
        self.presets = Presets {
            open: true,
            ..Default::default()
        };
    }
    /// The looks on screen, which a preset keeps. The room does not know those
    /// that were chosen for every project at once.
    fn shown_looks(&self) -> V {
        let looks = team(&self.runtime["agents"])
            .map(|(who, _)| (who.to_owned(), self.crew.look(who).kept()));
        looks.collect::<serde_json::Map<_, _>>().into()
    }
    fn faces(&self, ui: &mut Ui, p: Paint, preset: &V) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            for (who, _) in team(&preset["agents"]) {
                self.face(ui, p, preset, who);
            }
        });
    }
    fn face(&self, ui: &mut Ui, p: Paint, preset: &V, who: &str) {
        let (r, res) = ui.allocate_exact_size(Vec2::splat(FACE), egui::Sense::hover());
        let look = self.crew.look_in(&preset["looks"], who);
        look.draw(ui.painter(), p.face, r.center(), FACE);
        res.on_hover_text(sentence(who));
    }
    /// The team a new project starts with.
    pub(super) fn preset_choice(&mut self, ui: &mut Ui, p: Paint) {
        const NOBODY: &str = "Empty team";
        let mut chosen = std::mem::take(&mut self.admin.preset);
        let kept = self.kept_teams();
        if kept.is_empty() {
            return;
        }
        let find = |id: &str| kept.iter().find(|preset| field(preset, "id") == id);
        let word = |id: &str| {
            find(id)
                .map_or(NOBODY, |preset| field(preset, "name"))
                .to_owned()
        };
        let caption = ui.label("Team to start with");
        let menu = egui::ComboBox::from_id_salt("new project team")
            .width(260.)
            .selected_text(word(&chosen));
        let menu = dropdown(ui, menu, |ui| {
            ui.selectable_value(&mut chosen, String::new(), NOBODY);
            for preset in kept {
                let (id, name) = (field(preset, "id"), field(preset, "name"));
                ui.selectable_value(&mut chosen, id.to_owned(), name);
            }
        });
        menu.response.labelled_by(caption.id);
        if let Some(preset) = find(&chosen) {
            self.faces(ui, p, preset);
            ui.colored_label(p.quiet, summary(preset));
            ui.add_space(4.);
            self.admin.preset = chosen;
        }
    }

    pub(super) fn preset_window(&mut self, ctx: &egui::Context, p: Paint) {
        if !self.presets.open {
            return;
        }
        let mut state = std::mem::take(&mut self.presets);
        let known = self
            .kept_teams()
            .iter()
            .find(|preset| field(preset, "id") == state.id);
        let preset = known.cloned().unwrap_or_default();
        if preset.is_null() {
            // It was deleted meanwhile, perhaps in another window.
            state.list();
        }
        let name = short(field(&preset, "name"), 32);
        let title = match state.step {
            Step::List => NAME.to_owned(),
            Step::Rename => format!("Rename {name}"),
            Step::Change => format!("Save this team over {name}?"),
            Step::Delete => format!("Delete {name}?"),
            Step::Use => format!("Use {name} in this project?"),
        };
        if state.step == Step::Use {
            self.ask_leavers(&mut state, &preset);
        }
        let mut press = None;
        dialog(ctx, p, &title, WIDTH, |ui| {
            press = match state.step {
                Step::List => self.preset_list(ui, p, &mut state),
                Step::Use => self.preset_use(ui, p, &state, &preset),
                _ => self.preset_edit(ui, p, &mut state, &preset),
            };
        });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            press = Some(if state.step == Step::List {
                Press::Close
            } else {
                Press::Back
            });
        }
        match press {
            None => {}
            Some(Press::Close) => {
                self.error.clear();
                return;
            }
            Some(Press::Back) => {
                self.error.clear();
                state.list();
            }
            Some(Press::Ask(step, id)) => {
                self.error.clear();
                state.rename = self
                    .kept_teams()
                    .iter()
                    .find(|preset| field(preset, "id") == id)
                    .map_or_else(String::new, |preset| field(preset, "name").to_owned());
                (state.step, state.id) = (step, id);
            }
            Some(Press::Send(op, body)) => self.control(op, "", body),
            Some(Press::Loosen(who, hold)) => {
                if self.loosen(&who, &hold) {
                    return;
                }
            }
        }
        self.presets = state;
    }
    /// Asks the room what is still open for those who would leave, and again
    /// whenever one of them starts or stops working.
    fn ask_leavers(&mut self, state: &mut Presets, preset: &V) {
        let leave = presets::leavers(&self.runtime["agents"], preset);
        let leave = leave.into_iter().map(|who| (self.at_work(&who), who));
        state.leave = leave.map(|(works, who)| (who, works)).collect();
        if state.asked.as_ref() == Some(&state.leave) || !self.available() {
            return;
        }
        state.asked = Some(state.leave.clone());
        if state.leave.is_empty() {
            state.facts.clear();
        } else {
            let who: Vec<_> = state.leave.iter().map(|(who, _)| who).collect();
            self.resource("members", json!({"agents":who}));
        }
    }

    /// The form that keeps one more, and every preset with its keys.
    fn preset_list(&self, ui: &mut Ui, p: Paint, state: &mut Presets) -> Option<Press> {
        let mut press = None;
        let someone = team(&self.runtime["agents"]).next().is_some();
        self.preset_scroll(ui, |ui| {
            if someone {
                let caption = "Save the team of this project as";
                let enter = name_field(ui, caption, &mut state.draft);
                ui.colored_label(p.quiet, LEFT_OUT);
                let ready = self.available() && !state.draft.trim().is_empty();
                let key = ui.horizontal(|ui| primary(ui, p, "Save team", ready));
                if key.inner || (enter && ready) {
                    let body = json!({"name":state.draft.trim(),"looks":self.shown_looks()});
                    press = Some(Press::Send("preset_save", body));
                }
                ui.add_space(6.);
                ui.separator();
            }
            let kept = self.kept_teams();
            if kept.is_empty() {
                ui.label("No team is saved yet.");
            }
            for preset in kept {
                press = self.preset_row(ui, p, preset, someone).or(press.take());
            }
        });
        self.trouble(ui, p);
        if ui.button("Close").clicked() {
            press = Some(Press::Close);
        }
        press
    }
    /// One kept team. Unless there is `someone` on the team of this project,
    /// nobody leaves or changes, and taking the preset needs no confirmation.
    fn preset_row(&self, ui: &mut Ui, p: Paint, preset: &V, someone: bool) -> Option<Press> {
        let (id, name) = (field(preset, "id"), field(preset, "name"));
        let ask = |step| Some(Press::Ask(step, id.to_owned()));
        let mut press = None;
        ui.add_space(6.);
        ui.add(egui::Label::new(title(name, 16.)).truncate());
        self.faces(ui, p, preset);
        ui.colored_label(p.quiet, summary(preset));
        ui.horizontal_wrapped(|ui| {
            if !self.available() {
                ui.disable();
            }
            if self.runtime["agents"].is_object() && key_of(ui, "Use here", name) {
                press = if someone {
                    ask(Step::Use)
                } else {
                    Some(Press::Send(presets::USE, json!({"id":id,"leaves":[]})))
                };
            }
            if someone && key_of(ui, "Save this team over it", name) {
                press = ask(Step::Change);
            }
            if key_of(ui, "Rename", name) {
                press = ask(Step::Rename);
            }
            if key_of(ui, "Delete", name) {
                press = ask(Step::Delete);
            }
        });
        ui.add_space(8.);
        press
    }
    /// The part of the dialog that may be longer than the window.
    fn preset_scroll(&self, ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
        /// Height of the title and of the keys.
        const REST: f32 = 210.;
        ScrollArea::vertical()
            .max_height((ui.ctx().content_rect().height() - REST).max(96.))
            .auto_shrink([false, true])
            .show(ui, contents);
    }
    /// A new name, a new team or the end for one preset.
    fn preset_edit(&self, ui: &mut Ui, p: Paint, state: &mut Presets, preset: &V) -> Option<Press> {
        let id = field(preset, "id");
        let mut enter = false;
        let (word, op, body) = match state.step {
            Step::Rename => {
                enter = name_field(ui, "New name", &mut state.rename);
                (
                    "Rename",
                    "preset_rename",
                    json!({"id":id,"name":state.rename.trim()}),
                )
            }
            Step::Change => {
                ui.label("It then has the team of this project as it is now:");
                let looks = self.shown_looks();
                let roles = &self.runtime["responders"]["configured"];
                let now = json!({"agents":self.runtime["agents"],"looks":looks,
                    "lead":roles["lead"],"backup":roles["backup"]});
                self.faces(ui, p, &now);
                ui.colored_label(p.quiet, summary(&now));
                ui.label("Projects that were made from it stay as they are.");
                (
                    "Save over it",
                    "preset_change",
                    json!({"id":id,"looks":looks}),
                )
            }
            _ => {
                self.faces(ui, p, preset);
                ui.label("Projects that were made from it keep their team.");
                ("Delete preset", "preset_delete", json!({"id":id}))
            }
        };
        self.trouble(ui, p);
        let ready =
            self.available() && (state.step != Step::Rename || !state.rename.trim().is_empty());
        let (sure, back) = ui
            .horizontal_wrapped(|ui| (primary(ui, p, word, ready), ui.button("Cancel").clicked()))
            .inner;
        if back {
            return Some(Press::Back);
        }
        (sure || (enter && ready)).then_some(Press::Send(op, body))
    }
    /// What the preset does to the team of this project, and the last word.
    fn preset_use(&self, ui: &mut Ui, p: Paint, state: &Presets, preset: &V) -> Option<Press> {
        let known = state.known();
        self.preset_scroll(ui, |ui| {
            // What cannot be taken back comes first.
            if !state.leave.is_empty() {
                subhead(ui, "Leaves the team");
                if known {
                    self.preset_leavers(ui, p, state, preset);
                } else {
                    ui.label("Looking at their open work…");
                }
            }
            self.preset_effect(ui, p, preset);
        });
        ui.add_space(6.);
        let mut leave = state.leave.iter().enumerate();
        let hold = leave.find_map(|(i, (who, works))| {
            let facts = state.facts.get(i).unwrap_or(&V::Null);
            Some((who, Hold::read(facts, *works)?))
        });
        if let Some((who, hold)) = &hold {
            ui.colored_label(p.stages[2], hold.words(who));
        }
        self.trouble(ui, p);
        let mut press = None;
        ui.horizontal_wrapped(|ui| {
            let free = self.available();
            if let Some((who, hold)) = hold {
                if primary(ui, p, &hold.key(who), free) {
                    press = Some(Press::Loosen(who.clone(), hold));
                }
            } else if primary(ui, p, "Use this team", free && known) {
                let who: Vec<_> = state.leave.iter().map(|(who, _)| who).collect();
                let body = json!({"id":preset["id"],"leaves":who});
                press = Some(Press::Send(presets::USE, body));
            }
            if ui.button("Cancel").clicked() {
                press = Some(Press::Back);
            }
        });
        press
    }
    /// Who joins, who changes and who stays the same.
    fn preset_effect(&self, ui: &mut Ui, p: Paint, preset: &V) {
        let now = &self.runtime["agents"];
        let (mut joins, mut differ, mut same) = (Vec::new(), Vec::new(), Vec::new());
        for (who, new) in team(&preset["agents"]) {
            let Some(old) = now.get(who) else {
                let stopped = if new["paused"] == true {
                    ", stopped"
                } else {
                    ""
                };
                joins.push((who, setup_words(new) + stopped));
                continue;
            };
            let another_look = self.crew.look_in(&preset["looks"], who) != self.crew.look(who);
            match changes(&presets::setup(old), new, another_look) {
                Some(change) => differ.push((who, change)),
                None => same.push(who),
            }
        }
        let stays = !differ.is_empty() || !same.is_empty();
        for (head, all) in [("Joins the team", joins), ("Changes", differ)] {
            if all.is_empty() {
                continue;
            }
            subhead(ui, head);
            for (who, words) in all {
                ui.horizontal(|ui| {
                    self.face(ui, p, preset, who);
                    ui.vertical(|ui| {
                        ui.strong(sentence(who));
                        ui.label(words);
                    });
                });
            }
        }
        if !same.is_empty() {
            subhead(ui, "Stays as it is");
            ui.label(names(&same));
        }
        subhead(ui, "Lead");
        ui.label(led(preset));
        if stays {
            ui.colored_label(p.quiet, KEEPS);
        }
    }
    fn preset_leavers(&self, ui: &mut Ui, p: Paint, state: &Presets, preset: &V) {
        // The team as it will be. Whoever stays is stopped or active as before.
        let next: serde_json::Map<_, _> = team(&preset["agents"])
            .map(|(who, new)| {
                let one = self.runtime["agents"].get(who).unwrap_or(new);
                (who.to_owned(), json!({"paused":one["paused"] == true}))
            })
            .collect();
        let next = V::Object(next);
        let heir = members::heir(&next, field(preset, "lead"), field(preset, "backup"));
        for facts in &state.facts {
            let who = field(facts, "agent");
            ui.horizontal_top(|ui| {
                handoff::emblem(ui, p, &self.crew, who, FACE);
                ui.vertical(|ui| {
                    ui.strong(sentence(who));
                    let releases = self.runtime["release_manager"] == who;
                    for line in consequences(facts, heir, releases) {
                        ui.label(line);
                    }
                    for folder in items(facts, "folders") {
                        work_folder(ui, p, folder);
                    }
                });
            });
        }
        ui.label("What they finished and wrote stays readable under their names.");
    }
    fn trouble(&self, ui: &mut Ui, p: Paint) {
        if !self.error.is_empty() {
            ui.colored_label(p.stages[2], &self.error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn someone_who_stays_is_told_what_changes() {
        let old = json!({"engine":"opus","model":"claude-opus-5-5","effort":"max","role":"Build"});
        assert_eq!(changes(&old, &old, false), None);
        assert_eq!(changes(&old, &old, true).unwrap(), "another look");
        let new = json!({"engine":"codex"});
        assert_eq!(
            changes(&old, &new, false).unwrap(),
            "Codex, default model, default effort, no role"
        );
        // Only a local model has a port.
        let local = json!({"engine":"local","model":"qwen","port":8080});
        assert_eq!(
            changes(&new, &local, false).unwrap(),
            "Local, qwen, default effort, port 8080"
        );
        assert!(!changes(&local, &new, false).unwrap().contains("port"));
    }
    #[test]
    fn a_preset_says_who_leads() {
        let kept =
            json!({"agents":{"opus":{},"claude-voice":{}},"lead":"opus","backup":"claude-voice"});
        assert_eq!(
            summary(&kept),
            "2 teammates. Opus leads, Claude-voice is backup."
        );
        let alone = json!({"agents":{"opus":{}},"lead":"","backup":""});
        assert_eq!(summary(&alone), "1 teammate. The lead is automatic.");
        let mut resting = kept;
        resting["agents"]["claude-voice"]["paused"] = json!(true);
        assert!(summary(&resting).ends_with("is backup. Claude-voice is stopped."));
        resting["agents"]["opus"]["paused"] = json!(true);
        assert!(summary(&resting).ends_with("Claude-voice and Opus are stopped."));
        assert_eq!(names(&["opus", "codex", "neu"]), "Opus, Codex and Neu");
        assert_eq!(names(&["opus"]), "Opus");
    }
    #[test]
    fn an_answer_about_others_is_not_taken() {
        let mut state = Presets {
            leave: vec![("codex".into(), false)],
            ..Default::default()
        };
        state.receive(json!([{"agent":"gemini"}]));
        assert!(state.facts.is_empty());
        state.receive(json!([{"agent":"codex"}]));
        assert_eq!(state.facts.len(), 1);
    }
}
