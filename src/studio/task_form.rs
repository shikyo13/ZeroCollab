//! The form that writes a new task or changes one.
use super::*;
use crate::board::{Card, TITLES};
use egui::{ScrollArea, TextEdit};

/// Priority of a task nobody gave one, from 1 (first) to 5.
const PRIORITY: u8 = 3;
/// What each priority means, the first being the most urgent.
const PRIORITIES: [&str; 5] = ["Urgent", "High", "Normal", "Low", "Someday"];
/// A priority as it is read: its number and what it means.
pub(super) fn priority_name(level: u64) -> String {
    let place = usize::try_from(level).ok().and_then(|n| n.checked_sub(1));
    match place.and_then(|n| PRIORITIES.get(n)) {
        Some(words) => format!("P{level} {words}"),
        None => format!("P{level}"),
    }
}
/// Kinds of work and the first step each begins with.
const STARTERS: [(&str, &str); 4] = [
    ("Blank", ""),
    (
        "Research",
        "State a testable claim, find contrary evidence and cite primary sources.",
    ),
    (
        "Development",
        "Reproduce the issue, implement the change and report the tests.",
    ),
    (
        "Creative",
        "Sketch two directions, compare tradeoffs and develop the stronger one.",
    ),
];
fn split(line: &str) -> Vec<&str> {
    line.split([',', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}
/// Picks prerequisite tasks by title from a searchable checklist and keeps
/// the draft's comma-separated id list in step with the ticks.
fn prerequisites(
    ui: &mut egui::Ui,
    p: Paint,
    depends: &mut String,
    all: &std::collections::HashMap<String, std::sync::Arc<Card>>,
    own: Option<&str>,
) {
    let chosen: Vec<String> = split(depends).into_iter().map(str::to_owned).collect();
    let key = ui.make_persistent_id("prerequisite_filter");
    let mut query = ui.data_mut(|d| d.get_temp::<String>(key).unwrap_or_default());
    let caption = ui.label("Prerequisites");
    ui.add(
        TextEdit::singleline(&mut query)
            .hint_text("Search tasks by title or id")
            .desired_width(f32::INFINITY),
    )
    .labelled_by(caption.id);
    let q = query.trim().to_lowercase();
    ui.data_mut(|d| d.insert_temp(key, query));
    let mut rows: Vec<(String, String, usize)> = all
        .values()
        .filter(|c| Some(c.id()) != own)
        .filter(|c| {
            chosen.iter().any(|id| id == c.id())
                || q.is_empty()
                || c.id().to_lowercase().starts_with(&q)
                || field(&c.data, "title").to_lowercase().contains(&q)
        })
        .map(|c| {
            (
                c.id().to_owned(),
                field(&c.data, "title").to_owned(),
                c.lane,
            )
        })
        .collect();
    // Tasks the draft names that are not on this board stay listed so they
    // can be removed rather than silently kept.
    for id in &chosen {
        if !all.contains_key(id) {
            rows.push((id.clone(), String::new(), usize::MAX));
        }
    }
    rows.sort_by(|a, b| {
        let ticked = |r: &(String, String, usize)| !chosen.contains(&r.0);
        (ticked(a), a.2 == 4, a.1.to_lowercase()).cmp(&(ticked(b), b.2 == 4, b.1.to_lowercase()))
    });
    let mut next = chosen.clone();
    ScrollArea::vertical()
        .id_salt("prerequisite_list")
        .max_height(168.)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if rows.is_empty() {
                ui.weak(if q.is_empty() {
                    "No other tasks yet"
                } else {
                    "No matching tasks"
                });
            }
            for (id, title, lane) in &rows {
                let mut on = chosen.contains(id);
                let state = TITLES.get(*lane).copied().unwrap_or("Not on this board");
                let name = if title.is_empty() {
                    id.as_str()
                } else {
                    title.as_str()
                };
                if design::tick(ui, p, &mut on, format!("{name}  ·  {state}"))
                    .on_hover_text(id.as_str())
                    .changed()
                {
                    if on {
                        next.push(id.clone());
                    } else {
                        next.retain(|x| x != id);
                    }
                }
            }
        });
    if next != chosen {
        *depends = next.join(", ");
    }
}

fn line(ui: &mut egui::Ui, name: &str, entry: &mut String, hint: &str) {
    let label = design::subhead(ui, name);
    ui.add(
        TextEdit::singleline(entry)
            .desired_width(f32::INFINITY)
            .hint_text(hint),
    )
    .labelled_by(label.id);
}
impl Studio {
    /// Opens the form with what the task says now.
    pub(super) fn edit_task(&mut self, t: &V) {
        let joined = |key: &str| {
            let all = items(t, key).iter().filter_map(V::as_str);
            all.collect::<Vec<_>>().join(", ")
        };
        let priority = t["priority"].as_u64().and_then(|n| u8::try_from(n).ok());
        self.draft = Draft {
            editing: Some(t.clone()),
            title: field(t, "title").to_owned(),
            details: field(t, "details").to_owned(),
            owner: field(t, "owner").to_owned(),
            paths: joined("paths"),
            area: joined("labels"),
            depends: joined("depends_on"),
            step: field(t, "next_action").to_owned(),
            priority: priority.or(Some(PRIORITY)),
        };
        self.new_task();
    }
    pub(super) fn compose(&mut self, ctx: &egui::Context, p: Paint) {
        let editing = self.draft.editing.is_some();
        let name = if editing { "Edit task" } else { "New task" };
        let mut open = true;
        design::dialog(ctx, p, name, 560., |ui| {
            let room = (ctx.content_rect().height() - 210.).max(96.);
            ScrollArea::vertical()
                .id_salt(("task_fields", editing))
                .max_height(room)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let active = self.available() && self.modal_project == self.board.project;
                    ui.add_enabled_ui(active, |ui| self.form_fields(ui, p, editing));
                    if !self.error.is_empty() {
                        ui.colored_label(p.stages[2], &self.error);
                    }
                });
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| open = !self.form_keys(ui, p, editing));
        });
        if !self.pending && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.put_form_away();
        }
        if !open {
            self.creating = false;
            self.draft = Draft::default();
        }
    }
    /// Closes the form. What was typed for a new task waits for the next time.
    pub(super) fn put_form_away(&mut self) {
        self.creating = false;
        if self.draft.editing.is_some() {
            self.draft = Draft::default();
        }
    }
    fn form_fields(&mut self, ui: &mut egui::Ui, p: Paint, editing: bool) {
        if !editing {
            self.starters(ui);
        }
        line(ui, "Title", &mut self.draft.title, "A concrete deliverable");
        let name = design::subhead(ui, "Details");
        let details = TextEdit::multiline(&mut self.draft.details)
            .desired_rows(4)
            .hint_text("Describe the goal and the evidence you want back.");
        design::wide_field(ui, details).labelled_by(name.id);
        if self.native {
            design::subhead(ui, "Owner");
            ui.horizontal_wrapped(|ui| {
                let owner = &mut self.draft.owner;
                design::pick(ui, owner, String::new(), "Unassigned");
                let all = self.runtime["agents"].as_object().into_iter().flatten();
                for (key, _) in all.filter(|(_, m)| m["archived"] != true) {
                    design::pick(ui, owner, key.clone(), dashboard::sentence(key));
                }
            });
        } else {
            line(ui, "Owner", &mut self.draft.owner, "Optional handle");
        }
        line(ui, "Next action", &mut self.draft.step, "First step");
        design::subhead(ui, "Priority");
        ui.horizontal_wrapped(|ui| {
            let value = self.draft.priority.get_or_insert(PRIORITY);
            for (level, _) in (1..).zip(PRIORITIES) {
                design::pick(ui, value, level, priority_name(level.into()));
            }
        });
        ui.collapsing("Files and prerequisites", |ui| {
            if self.native {
                line(ui, "Areas", &mut self.draft.area, "Research, UX, Runtime");
            }
            line(
                ui,
                "Files it may change",
                &mut self.draft.paths,
                "Comma-separated, relative to the project",
            );
            let own = self.draft.editing.as_ref();
            let own = own.map(|t| field(t, "id").to_owned());
            prerequisites(
                ui,
                p,
                &mut self.draft.depends,
                &self.board.all,
                own.as_deref(),
            );
        });
    }
    /// First steps for common kinds of work.
    fn starters(&mut self, ui: &mut egui::Ui) {
        let step = &mut self.draft.step;
        let own = !STARTERS.iter().any(|(_, s)| s == step);
        ui.horizontal_wrapped(|ui| {
            for (name, first) in STARTERS {
                let key = design::toggle(first == step, name);
                if ui
                    .add_enabled(!own, key)
                    .on_disabled_hover_text("Clear the custom next action to use a starter.")
                    .clicked()
                {
                    *step = first.to_owned();
                }
            }
        });
    }
    /// The keys under the form. Returns whether it was discarded.
    fn form_keys(&mut self, ui: &mut egui::Ui, p: Paint, editing: bool) -> bool {
        let active = self.available() && self.modal_project == self.board.project;
        let ready = active && !self.draft.title.trim().is_empty();
        let owned = self.native && !self.draft.owner.is_empty();
        let main = |ui: &mut egui::Ui, name| {
            let key = design::main_key(p, name);
            ui.add_enabled(ready, key).clicked()
        };
        let run = !editing && owned && main(ui, "Create and run");
        let save = if editing {
            main(ui, "Save changes")
        } else if owned {
            ui.add_enabled(ready, Button::new("Create task")).clicked()
        } else {
            main(ui, "Create task")
        };
        if run || save {
            self.change(self.form_change(run));
        }
        ui.add_enabled(!self.pending, Button::new("Discard"))
            .clicked()
    }
    /// The request that creates the task, or changes the parts that differ.
    fn form_change(&self, run: bool) -> V {
        let d = &self.draft;
        let folder = self.settings["repository"].as_str();
        let mut data = json!({"action":"create","start":run,"run":run,
            "folder":folder.filter(|s| run && !s.is_empty()),
            "title":d.title,"owner":d.owner,"details":d.details,
            "priority":d.priority.unwrap_or(PRIORITY),"labels":split(&d.area),
            "paths":split(&d.paths),"depends_on":split(&d.depends),"next_action":d.step});
        if let Some(t) = &d.editing {
            data["action"] = json!("update");
            data["task_id"] = t["id"].clone();
            data["edited_at"] = t["updated"].clone();
            for key in [
                "owner",
                "title",
                "details",
                "next_action",
                "priority",
                "labels",
                "paths",
                "depends_on",
            ] {
                if data[key] == t[key] {
                    data.as_object_mut().unwrap().remove(key);
                }
            }
        }
        data
    }
}
