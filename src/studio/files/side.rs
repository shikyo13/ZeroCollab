//! The left of the Files page: folders, the tests of a change, and the files
//! that can be opened.
use super::*;
use egui::TextEdit;

/// Suites that can check a change, by the name the room takes and the command
/// they run.
const SUITES: [(&str, &str, &str); 4] = [
    ("modules", "Selection", "Node · selected tests"),
    ("python", "Python", "python -I -B -m unittest discover -v"),
    ("node", "Node", "node --test --test-reporter=tap"),
    (
        "cargo",
        "Cargo",
        "cargo test --locked --offline --workspace",
    ),
];
/// Room for the scroll bar beside the folders.
const SCROLL_ROOM: f32 = 10.;
/// Size of the picture beside a file's name.
const MARK: Vec2 = vec2(19., 24.);

/// The last part of a path.
fn name(path: &str) -> &str {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
}

impl Studio {
    pub(super) fn files_side(&mut self, ui: &mut Ui, open: &Open, p: Paint) -> Option<Act> {
        let ui = &mut if p.comic() {
            let r = ui.available_rect_before_wrap();
            ui.new_child(egui::UiBuilder::new().max_rect(r))
        } else {
            module(ui, p)
        };
        ScrollArea::vertical()
            .id_salt("project-folders")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width() - SCROLL_ROOM);
                let mut act = self.folders(ui, open, p);
                if open.root.is_empty() {
                    act = self.link_folder(ui, open, p).or(act);
                }
                if open.review {
                    ui.add_space(8.);
                    act = self.tests(ui, open, p).or(act);
                } else if !open.root.is_empty() {
                    ui.add_space(8.);
                    act = self.browser(ui, open, p).or(act);
                }
                act
            })
            .inner
    }
    /// The folder in use, then the others the project remembers.
    fn folders(&mut self, ui: &mut Ui, open: &Open, p: Paint) -> Option<Act> {
        let mut act = None;
        let others = items(&self.settings, "folders");
        section(ui, p, "Folders", "linked to this project");
        let edits = self
            .board
            .all
            .values()
            .filter(|c| c.data["edit"].is_object() && c.lane != 4)
            .count();
        let mut all = Vec::new();
        if !open.root.is_empty() {
            all.push(Folder {
                name: name(&open.root).into(),
                path: open.root.clone(),
                note: match edits {
                    0 => "No changes under way".into(),
                    1 => "1 change under way".into(),
                    n => format!("{n} changes under way"),
                },
                access: Some(Access::new(&self.settings)),
            });
        }
        all.extend(
            others
                .iter()
                .map(|f| field(f, "path"))
                .filter(|path| *path != open.root)
                .map(|path| Folder {
                    name: name(path).into(),
                    path: path.into(),
                    note: "Linked, not in use".into(),
                    access: None,
                }),
        );
        let paused = self.runtime["paused"] == true;
        for f in &all {
            let (free, why) = if f.access.is_some() {
                let why = if paused {
                    "Change what the team may do here"
                } else {
                    "Pause the team to change what it may do here"
                };
                (open.ready && paused, why)
            } else {
                (open.ready && !open.dirty, "Work in this folder")
            };
            let art = self.art();
            let pressed = match p.look.style {
                Style::Comic => comic::files::folder(ui, f, free, why, &art, p),
                Style::Console => console::files::folder(ui, f, free, why, p),
            };
            if pressed {
                act = Some(if f.access.is_some() {
                    Act::Access
                } else {
                    Act::Use(f.path.clone())
                });
            }
        }
        let caption = if open.root.is_empty() {
            "Link project"
        } else {
            "Change folder"
        };
        if ui.button(caption).clicked() {
            act = Some(Act::Link);
        }
        act
    }
    fn link_folder(&mut self, ui: &mut Ui, open: &Open, _p: Paint) -> Option<Act> {
        let label = ui.strong("Git folder");
        wide_field(ui, TextEdit::singleline(&mut self.desk.folder_edit)).labelled_by(label.id);
        let path = self.desk.folder_edit.trim();
        let free = open.ready && !path.is_empty() && !open.dirty;
        ui.add_enabled(free, Button::new("Link folder"))
            .clicked()
            .then(|| Act::Use(path.to_owned()))
    }

    /// How the change did in the project's own tests, and the keys to run them.
    fn tests(&mut self, ui: &mut Ui, open: &Open, p: Paint) -> Option<Act> {
        let results = &open.v["tests"];
        let suite = results["suite"].as_str().unwrap_or("selected modules");
        section(
            ui,
            p,
            "Local tests",
            if results.is_object() { suite } else { "" },
        );
        if results.is_object() {
            let after = &results["after"];
            if let (Some(passed), Some(all)) = (after["pass"].as_u64(), after["tests"].as_u64()) {
                let failed = after["fail"].as_u64();
                let score = Score {
                    passed,
                    rest: failed.unwrap_or(all.saturating_sub(passed)),
                    rest_word: if failed.is_some() || all == passed {
                        "failed"
                    } else {
                        "not passed"
                    },
                    note: outcome("Before the change", &results["before"]),
                };
                match p.look.style {
                    Style::Comic => comic::files::score(ui, &score, p),
                    Style::Console => console::files::score(ui, &score, p),
                }
            } else {
                ui.colored_label(p.stages[2], outcome("With the change", after));
            }
            if after["passed"] != true && after["pass"] == after["tests"] {
                ui.colored_label(p.stages[2], "The run did not finish.");
            }
            if results["comparable"] != true {
                let note = "Test counts differ or a run is incomplete. Check the output.";
                ui.colored_label(p.stages[2], note);
            }
        } else {
            ui.colored_label(p.quiet, "Not run on this change yet.");
        }
        let act = self.run_tests(ui, open, p);
        if results.is_object() {
            ui.collapsing("Test output", |ui| {
                for (key, label) in [("before", "Original"), ("after", "Proposed")] {
                    ui.strong(format!("{label}  ·  {} ms", results[key]["ms"]));
                    for part in ["error", "log"] {
                        let text = field(&results[key], part);
                        if !text.is_empty() {
                            ui.add(egui::Label::new(T::new(text).monospace()).wrap());
                        }
                    }
                }
            });
        }
        ui.add_space(8.);
        section(ui, p, "Who checked it", "");
        for (key, did) in [("editor", "edited"), ("reviewer", "approved")] {
            let handle = field(&open.v, key);
            if handle.is_empty() {
                continue;
            }
            ui.horizontal(|ui| {
                handoff::emblem(ui, p, &self.crew, handle, 30.);
                ui.label(format!("{} {did} it", dashboard::sentence(handle)));
            });
        }
        ui.push_id(("proof", &open.task), |ui| {
            ui.collapsing("Read the edit and review notes", |ui| {
                ui.add(egui::Label::new(field(&open.v, "proof")).wrap())
            });
        });
        act
    }
    /// The keys that choose a suite and run it, with a last question first.
    fn run_tests(&mut self, ui: &mut Ui, open: &Open, p: Paint) -> Option<Act> {
        let versions = items(&open.v, "versions");
        let has = |end: &str| versions.iter().any(|f| field(f, "path").ends_with(end));
        let modules = versions
            .iter()
            .any(|f| f["editable"] == false && field(f, "path").ends_with(".test.mjs"));
        if self.files.suite == 0 && !modules {
            self.files.suite = if has(".rs") {
                3
            } else if has(".py") {
                1
            } else {
                2
            };
        }
        let free = open.ready && open.current;
        if !self.files.confirm {
            ui.horizontal_wrapped(|ui| {
                for (i, (_, name, _)) in SUITES.iter().enumerate() {
                    if (i != 0 || modules) && ui.add(toggle(self.files.suite == i, *name)).clicked()
                    {
                        self.files.suite = i;
                    }
                }
                let allowed = Access::new(&self.settings) != Access::Read && !self.pending;
                if allowed && ui.add_enabled(free, Button::new("Compare tests")).clicked() {
                    self.files.confirm = true;
                }
            });
            return None;
        }
        let (suite, _, command) = SUITES[self.files.suite];
        ui.colored_label(
            p.stages[2],
            "Run trusted code only. Both versions run with your user permissions and network access.",
        );
        ui.small(if self.files.suite == 0 {
            "Only selected .mjs modules and locked .test.mjs tests."
        } else {
            "Two temporary copies of the entire committed project. No local changes or untracked files. Only reviewed edits differ."
        });
        ui.monospace(command);
        ui.horizontal(|ui| {
            let run = ui.add_enabled(free, Button::new("Trust and run once"));
            if run.clicked() {
                self.files.confirm = false;
                return Some(Act::Send(
                    json!({"action":"project_check","op":"review","trusted":true,
                    "suite":suite,"task_id":open.task,"file_hash":open.v["fingerprint"]}),
                ));
            }
            if ui.button("Cancel").clicked() {
                self.files.confirm = false;
            }
            None
        })
        .inner
    }

    /// Committed files of the folder, to read or to ask a change of.
    fn browser(&mut self, ui: &mut Ui, open: &Open, p: Paint) -> Option<Act> {
        let mut act = None;
        let tree = self.files.tree.clone();
        let (base, folder) = (field(&tree, "base"), field(&tree, "folder"));
        section(ui, p, "Browse", short(&tree));
        let free = open.ready && (!open.dirty || !self.files.selection.is_empty());
        ui.horizontal_wrapped(|ui| {
            let caption = if base.is_empty() {
                "Browse files"
            } else {
                "Reload files"
            };
            let reload = ui.add_enabled(open.ready && !open.dirty, Button::new(caption));
            if reload.clicked() {
                act = Some(open.browse("list", "", ""));
            }
            if !folder.is_empty() {
                if ui.add_enabled(free, Button::new("Up")).clicked() {
                    let above = folder.rsplit_once('/').map_or("", |p| p.0);
                    act = Some(open.browse("list", above, base));
                }
                ui.strong(format!("/{folder}"));
            }
        });
        if base.is_empty() {
            return act;
        }
        let filter = TextEdit::singleline(&mut self.files.filter);
        wide_field(ui, filter.hint_text("Filter this folder"));
        let needle = self.files.filter.to_lowercase();
        let shown = field(open.file(self.files.active), "path");
        for e in items(&tree, "entries") {
            if !field(e, "name").to_lowercase().contains(&needle) {
                continue;
            }
            let (dir, path) = (e["folder"] == true, field(e, "path"));
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(MARK, egui::Sense::hover());
                let (symbol, hue) = if dir {
                    ("Files", p.stages[1])
                } else {
                    ("Document", p.quiet)
                };
                icon(ui.painter(), r.center(), symbol, hue, 16.);
                let words = T::new(field(e, "name")).font(plain(15.));
                let words = if path == shown {
                    words.color(p.focus)
                } else {
                    words
                };
                let res = ui
                    .add_enabled(free, Button::new(words).frame(false))
                    .on_hover_text(path);
                if res.clicked() {
                    let op = if dir { "list" } else { "preview" };
                    act = Some(open.browse(op, path, base));
                }
            });
        }
        if tree["skipped"].as_u64().unwrap_or(0) > 0 {
            ui.small(format!("{} hidden or unsupported", tree["skipped"]));
        }
        act
    }
}
/// The result of one run of the tests in words.
fn outcome(when: &str, run: &V) -> String {
    if run["tests"].is_number() {
        format!("{when}: {} of {} passed", run["pass"], run["tests"])
    } else {
        format!("{when}: no complete run")
    }
}
