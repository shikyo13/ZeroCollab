use super::{design::*, rooms::card, *};
use egui::{ScrollArea, TextEdit, Ui, pos2, vec2};

#[derive(Default)]
pub(super) struct Files {
    tree: V,
    open: Arc<V>,
    draft: String,
    note: String,
    filter: String,
    diff: Vec<(i8, String)>,
    selection: Vec<V>,
    active: usize,
    seen: u64,
    confirm: bool,
    suite: usize,
}
fn short(v: &V) -> &str {
    let s = field(v, "base");
    s.get(..10).unwrap_or(s)
}
fn stats(s: &str) -> String {
    let cr = s.matches("\r\n").count();
    let lf = s.matches('\n').count();
    let sep = if cr == 0 {
        "LF"
    } else if cr == lf {
        "CRLF"
    } else {
        "mixed"
    };
    format!(
        "{} B  ·  {sep}{}",
        s.len(),
        if s.ends_with('\n') {
            ""
        } else {
            "  ·  no final newline"
        }
    )
}
impl Files {
    pub(super) fn dirty(&self) -> bool {
        !self.draft.is_empty() || !self.note.is_empty() || !self.selection.is_empty()
    }
    pub(super) fn decision(&mut self) {
        self.note.clear();
        self.confirm = false;
    }
    pub(super) fn queued(&mut self) {
        self.draft.clear();
        self.selection.clear();
        self.seen = 0;
        self.active = 0;
        self.open = Arc::default();
        self.diff.clear();
        self.confirm = false;
    }
    pub(super) fn receive(&mut self, v: V) {
        if v["kind"] == "list" {
            self.tree = v;
            self.filter.clear();
            return;
        }
        if self.open["fingerprint"] != v["fingerprint"] || v["kind"] != "review" {
            self.note.clear();
            self.suite = 0;
            self.active = items(&v, "versions")
                .iter()
                .position(|f| f["source"] != f["candidate"])
                .unwrap_or(0);
            self.seen = 0;
            self.confirm = false;
        }
        self.open = Arc::new(v);
        self.select(self.active);
    }
    fn select(&mut self, i: usize) {
        let files = items(&self.open, "versions");
        let file = files.get(i).unwrap_or(self.open.as_ref());
        self.active = i;
        self.seen |= 1 << i;
        self.confirm = false;
        let before = field(file, "source");
        let after = if self.open["kind"] == "review" {
            field(file, "candidate")
        } else {
            before
        };
        self.diff = super::evidence::edits(before, after)
            .into_iter()
            .map(|(mark, n, row)| {
                let raw = row.trim_end_matches(['\r', '\n']);
                let body = raw.trim_end_matches([' ', '\t']);
                let tail = raw[body.len()..].replace(' ', "·").replace('\t', "→");
                let suffix = if row.ends_with("\r\n") {
                    "  CRLF"
                } else if !row.ends_with('\n') {
                    "  EOF"
                } else {
                    ""
                };
                (
                    match mark {
                        '-' => -1,
                        '+' => 1,
                        _ => 0,
                    },
                    format!("{n:>4} {mark}  {body}{tail}{suffix}"),
                )
            })
            .collect();
    }
    fn can_approve(&self) -> bool {
        items(&self.open, "versions")
            .iter()
            .enumerate()
            .all(|(i, v)| v["source"] == v["candidate"] || self.seen & (1 << i) != 0)
    }
    fn lines(open: &V, diff: &[(i8, String)], ui: &mut Ui, p: Paint, max: f32) {
        Frame::new()
            .fill(p.base)
            .inner_margin(10)
            .corner_radius(10.)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 1.;
                let height = ui.text_style_height(&egui::TextStyle::Monospace) + 5.;
                ScrollArea::both()
                    .id_salt(("source", field(open, "path"), field(open, "fingerprint")))
                    .max_height(max)
                    .show_rows(ui, height, diff.len(), |ui, range| {
                        for (kind, s) in &diff[range] {
                            let c = match kind {
                                -1 => {
                                    if p.light {
                                        C::from_rgb(170, 41, 57)
                                    } else {
                                        C::from_rgb(255, 153, 155)
                                    }
                                }
                                1 => p.stages[4],
                                _ => p.ink,
                            };
                            let r = ui.cursor().min;
                            if *kind != 0 {
                                ui.painter().rect_filled(
                                    egui::Rect::from_min_size(
                                        r,
                                        vec2(ui.available_width(), height),
                                    ),
                                    2.,
                                    alpha(c, 18),
                                );
                            }
                            ui.allocate_ui_with_layout(
                                vec2(ui.available_width(), height),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(T::new(s).monospace().color(c)).extend(),
                                    );
                                },
                            );
                        }
                    });
            });
    }
}
fn track(ui: &mut Ui, p: Paint, step: usize) {
    let r = block(ui, 43.);
    let g = ui.painter();
    let inc = r.width() / 4.;
    for (i, name) in ["Choose files", "Delegate", "Review", "Save branch"]
        .iter()
        .enumerate()
    {
        let hue = if i <= step { p.focus } else { p.quiet };
        let pt = pos2(r.left() + 12. + inc * i as f32, r.center().y);
        if i != 3 && inc > 142. {
            line(
                g,
                pt + vec2(111., 0.),
                pt + vec2(inc - 18., 0.),
                if i < step {
                    alpha(p.focus, 130)
                } else {
                    p.line
                },
                1.5,
            );
        }
        g.circle_filled(pt, 10., alpha(hue, 23));
        g.circle_stroke(pt, 10., (1., hue));
        g.text(pt, egui::Align2::CENTER_CENTER, i + 1, bold(12.), hue);
        g.text(
            pt + vec2(17., 0.),
            egui::Align2::LEFT_CENTER,
            name,
            bold(14.),
            hue,
        );
    }
}
impl Studio {
    pub(super) fn files_view(&mut self, ui: &mut Ui, p: Paint) {
        let root = field(&self.settings, "repository").to_owned();
        let ready = self.available();
        let v = self.files.open.clone();
        let review = v["kind"] == "review";
        let task = field(&v, "task");
        let versions = items(&v, "versions");
        let file = versions.get(self.files.active).unwrap_or(v.as_ref());
        let selected = self
            .files
            .selection
            .iter()
            .position(|f| f["path"] == file["path"]);
        let mut focus = None;
        let mut saved = None;
        let live = self.board.all.get(task).cloned();
        let t = live.as_ref().map(|c| &c.data).unwrap_or(&V::Null);
        let current = review && t["submitted"] == v["submitted"] && v["submitted"].is_string();
        let accepted = current && t["approved"] == v["submitted"];
        let branch = field(&t["edit"], "published");
        let mut cmd = None;
        let mut draft = false;
        let mut close = false;
        let mut link = false;
        let mut queue = false;
        let width = ui.available_width();
        let height = ui.available_height();
        ui.horizontal_wrapped(|ui| {
            ui.label(title("Project files", 25.));
            ui.add_space(10.);
            ui.label(T::new("LOCAL GIT").size(11.).strong().color(p.focus));
            if self.settings["access"] == "browse" {
                ui.colored_label(p.stages[2], "Browse only");
            }
            if self.settings["access"] == "review" {
                ui.colored_label(p.stages[2], "Proposals only");
            }
            if !root.is_empty() {
                ui.label(T::new(&root).color(p.quiet));
            }
            if ui
                .link(if root.is_empty() {
                    "Link project"
                } else {
                    "Change folder"
                })
                .clicked()
            {
                link = true;
            }
        });
        if root.is_empty() {
            card(ui, p, |ui| {
                ui.label(title("Connect your project", 18.));
                ui.small("Choose the top folder of a trusted Git checkout. Nothing is shared until you send a request.");
                ui.horizontal_wrapped(|ui| {
                    let label = ui.strong("Local folder");
                    ui.add(
                        TextEdit::singleline(&mut self.desk.folder_edit)
                            .desired_width((ui.available_width() - 170.).clamp(190., 650.)),
                    )
                    .labelled_by(label.id);
                    if ui
                        .add_enabled(
                            ready
                                && !self.desk.folder_edit.trim().is_empty()
                                && !self.files.dirty(),
                            Button::new("Link folder"),
                        )
                        .clicked()
                    {
                        self.control(
                            "repository",
                            "",
                            json!({"path":self.desk.folder_edit.trim()}),
                        );
                    }
                });
            });
        }
        let browse = |op: &str, path: &str, base: &str| json!({"action":"files","op":op,"path":path,"base":base,"root":root});
        let dirty = self.files.dirty();
        let unlocked = ready && !dirty;
        let seen_all = self.files.can_approve();
        let browsing = unlocked || ready && !self.files.selection.is_empty() && !review;
        let mut confirm = self.files.confirm;
        let mut selection = self.files.suite;
        let mut check = None;
        let mut sidebar = |ui: &mut Ui| {
            card(ui, p, |ui| {
                ui.label(title("Changes", 17.));
                let mut edits: Vec<_> = self
                    .board
                    .all
                    .values()
                    .filter(|c| c.data["edit"].is_object())
                    .collect();
                edits.sort_by_key(|c| (c.lane != 3, c.lane == 4, c.id()));
                if edits.is_empty() {
                    ui.small("Reviews and branches appear here.");
                }
                ScrollArea::vertical()
                    .id_salt("recent")
                    .max_height(145.)
                    .show(ui, |ui| {
                        for c in edits {
                            let file = field(&c.data["edit"], "path");
                            let name = if c.lane == 4 {
                                "Saved"
                            } else if c.lane == 3 {
                                "Review"
                            } else {
                                "Queued"
                            };
                            if ui
                                .add_enabled(
                                    unlocked,
                                    Button::new(format!("{name} {file}")).selected(task == c.id()),
                                )
                                .on_hover_text(c.id())
                                .clicked()
                            {
                                if matches!(c.lane, 3 | 4) {
                                    cmd = Some(
                                        json!({"action":"files","op":"review","task_id":c.id()}),
                                    );
                                } else {
                                    queue = true;
                                }
                            }
                        }
                    });
            });
            if review {
                card(ui, p, |ui| {
                    let dest = format!("zerocollab/{task}");
                    ui.horizontal_wrapped(|ui| {
                        ui.label(T::new(&dest).monospace().color(p.focus));
                        if ui.small_button("Copy name").clicked() {
                            ui.ctx().copy_text(dest);
                        }
                        ui.small("New branch in the linked checkout");
                    });
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(title("Peer review", 16.));
                        for (name, role) in [("editor", "edited"), ("reviewer", "approved")] {
                            let handle = field(&v, name);
                            let (r, _) =
                                ui.allocate_exact_size(vec2(26., 26.), egui::Sense::hover());
                            portrait(ui.painter(), p.face, r.center(), 27., id(handle));
                            ui.label(format!("{}  {role}", super::dashboard::sentence(handle)));
                        }
                    });
                    ui.push_id(("proof", task), |ui| {
                        ui.collapsing("Read the edit and review notes", |ui| {
                            ui.add(egui::Label::new(field(&v, "proof")).wrap())
                        });
                    });
                    let testable = versions
                        .iter()
                        .any(|f| f["editable"] == false && field(f, "path").ends_with(".test.mjs"));
                    let results = &v["tests"];
                    {
                        let suites = ["modules", "python", "node", "cargo"];
                        if selection == 0 && !testable {
                            selection =
                                if versions.iter().any(|v| field(v, "path").ends_with(".rs")) {
                                    3
                                } else if versions.iter().any(|v| field(v, "path").ends_with(".py"))
                                {
                                    1
                                } else {
                                    2
                                };
                        }
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            ui.label(title("Local tests", 16.));
                            if results.is_object() {
                                ui.small(format!(
                                    "Last run   ·   {}",
                                    results["suite"].as_str().unwrap_or("selected modules")
                                ));
                            }
                            ui.allocate_space(vec2(ui.available_width(), 0.));
                            if results.is_object() {
                                for (key, label) in [("before", "Original"), ("after", "Proposed")]
                                {
                                    let r = &results[key];
                                    let hue = if r["passed"] == true {
                                        p.stages[4]
                                    } else {
                                        p.stages[2]
                                    };
                                    let outcome = if r["tests"].is_number() {
                                        format!("{} of {} passed", r["pass"], r["tests"])
                                    } else {
                                        "No complete run".to_owned()
                                    };
                                    ui.colored_label(hue, format!("{label}   {outcome}"));
                                    let total = r["tests"].as_u64().unwrap_or(0);
                                    if total > 0 {
                                        let ratio = r["pass"].as_u64().unwrap_or(0).min(total)
                                            as f32
                                            / total as f32;
                                        let width = ui.max_rect().width();
                                        let (band, _) = ui.allocate_exact_size(
                                            vec2(width, 7.),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().rect_filled(band, 3., p.base);
                                        let mut fill = band;
                                        fill.set_width(fill.width() * ratio);
                                        ui.painter().rect_filled(fill, 3., hue);
                                    }
                                    if r["passed"] != true
                                        && r["pass"] == r["tests"]
                                        && r["tests"].is_number()
                                    {
                                        ui.colored_label(p.stages[2], "Incomplete run");
                                    }
                                }
                            } else {
                                ui.small("No run yet");
                            }
                            ui.allocate_space(vec2(ui.available_width(), 0.));
                            if !confirm {
                                for (i, name) in
                                    ["Selection", "Python", "Node", "Cargo"].iter().enumerate()
                                {
                                    if i != 0 || testable {
                                        ui.selectable_value(&mut selection, i, *name);
                                    }
                                }
                            }
                            if !confirm
                                && self.settings["access"] != "browse"
                                && !self.pending
                                && ui
                                    .add_enabled(ready && current, Button::new("Compare tests"))
                                    .clicked()
                            {
                                confirm = true;
                            }
                        });
                        if confirm {
                            ui.colored_label(p.stages[2],"Run trusted code only. Both versions run with your user permissions and network access.");
                            ui.small(if selection==0{"Only selected .mjs modules and locked .test.mjs tests."}else{"Two temporary copies of the entire committed project. No local changes or untracked files. Only reviewed edits differ."});
                            ui.monospace(
                                [
                                    "Node · selected tests",
                                    "python -I -B -m unittest discover -v",
                                    "node --test --test-reporter=tap",
                                    "cargo test --locked --offline --workspace",
                                ][selection],
                            );
                            ui.horizontal(|ui|{
                            if ui.add_enabled(ready&&current,Button::new("Trust and run once")).clicked(){
                                confirm=false;
                                check=Some(json!({"action":"project_check","op":"review","trusted":true,"suite":suites[selection],"task_id":task,"file_hash":v["fingerprint"]}));
                            }
                            if ui.button("Cancel").clicked(){confirm=false;}
                        });
                        }
                        if results.is_object() {
                            if results["comparable"] != true {
                                ui.colored_label(
                                    p.stages[2],
                                    "Test counts differ or a run is incomplete. Check the output.",
                                );
                            }
                            ui.collapsing("Test output", |ui| {
                                for (key, label) in [("before", "Original"), ("after", "Proposed")]
                                {
                                    ui.strong(format!("{label}  ·  {} ms", results[key]["ms"]));
                                    for k in ["error", "log"] {
                                        let s = field(&results[key], k);
                                        if !s.is_empty() {
                                            ui.add(egui::Label::new(T::new(s).monospace()).wrap());
                                        }
                                    }
                                }
                            });
                        }
                    }
                });
                return;
            }
            if root.is_empty() {
                return;
            }
            card(ui, p, |ui| {
                let tree = &self.files.tree;
                let base = field(tree, "base");
                let folder = field(tree, "folder");
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            unlocked,
                            Button::new(if base.is_empty() {
                                "Browse files"
                            } else {
                                "Reload files"
                            }),
                        )
                        .clicked()
                    {
                        cmd = Some(browse("list", "", ""));
                    }
                    ui.label(T::new(short(tree)).monospace().color(p.focus));
                });
                if base.is_empty() {
                    ui.small("Open the latest commit. Your uncommitted changes stay private.");
                    return;
                }
                ui.horizontal_wrapped(|ui| {
                    if !folder.is_empty() && ui.add_enabled(browsing, Button::new("Up")).clicked() {
                        cmd = Some(browse(
                            "list",
                            folder.rsplit_once('/').map_or("", |p| p.0),
                            base,
                        ));
                    }
                    ui.strong(format!("/{folder}"));
                });
                ui.add(
                    TextEdit::singleline(&mut self.files.filter)
                        .hint_text("Filter this folder")
                        .desired_width(f32::INFINITY),
                );
                let needle = self.files.filter.to_lowercase();
                let entries = items(tree, "entries");
                ScrollArea::vertical()
                    .id_salt(("entries", folder))
                    .max_height((height - 353.).max(121.))
                    .show(ui, |ui| {
                        for e in entries.iter().filter(|e| {
                            needle.is_empty() || field(e, "name").to_lowercase().contains(&needle)
                        }) {
                            let dir = e["folder"] == true;
                            let path = field(e, "path");
                            ui.horizontal(|ui| {
                                let (r, _) =
                                    ui.allocate_exact_size(vec2(19., 24.), egui::Sense::hover());
                                let hue = if dir { p.stages[1] } else { p.quiet };
                                if dir {
                                    let pt = r.center();
                                    ui.painter().rect_filled(
                                        egui::Rect::from_min_size(pt - vec2(8., 7.), vec2(8., 5.)),
                                        2.,
                                        hue,
                                    );
                                    ui.painter().rect_filled(
                                        egui::Rect::from_min_size(
                                            pt - vec2(8., 5.),
                                            vec2(17., 12.),
                                        ),
                                        2.,
                                        hue,
                                    );
                                } else {
                                    icon(ui.painter(), r.center(), "Files", hue, 15.);
                                }
                                if ui
                                    .add_enabled(
                                        browsing,
                                        Button::new(field(e, "name"))
                                            .frame(false)
                                            .selected(field(file, "path") == path),
                                    )
                                    .on_hover_text(path)
                                    .clicked()
                                {
                                    cmd = Some(browse(
                                        if dir { "list" } else { "preview" },
                                        path,
                                        base,
                                    ));
                                }
                            });
                        }
                    });
                if tree["skipped"] != 0 {
                    ui.small(format!("{} hidden or unsupported", tree["skipped"]));
                }
            });
        };
        let mut change = None;
        let mut pane = |ui: &mut Ui| {
            card(ui, p, |ui| {
                if ui.available_width() > 410. {
                    track(
                        ui,
                        p,
                        if accepted {
                            3
                        } else if review {
                            2
                        } else if v.is_null() {
                            0
                        } else {
                            1
                        },
                    );
                }
                if v.is_null() {
                    ui.add_space(12.);
                    ui.label(title("Choose the code your team can see", 21.));
                    ui.label("Choose up to 64 committed text files, 128 KiB total. Mark which ones the team can change. Local edits stay private.");
                    ui.add_space(12.);
                    for (i,(a,b)) in [("Start a conversation","Prepare a message with the file and its revision. You choose when to send."),("Queue a change","The lead delegates. A different provider reviews the edits together. Add a read-only .test.mjs file to compare both versions locally."),("Keep your checkout","Inspect the result and choose whether to create a new local branch. Your active branch stays in place.")].iter().enumerate(){
                        ui.label(title(*a,16.).color(p.stages[i+1]));
                        ui.label(*b);
                        ui.add_space(9.);
                    }
                    return;
                }
                if review && versions.len() > 1 {
                    ui.horizontal_wrapped(|ui| {
                        for (i, f) in versions.iter().enumerate() {
                            let label = if f["editable"] == false {
                                "Reference"
                            } else if f["source"] == f["candidate"] {
                                "Unchanged"
                            } else if self.files.seen & (1 << i) != 0 {
                                "Viewed"
                            } else {
                                "Inspect"
                            };
                            if ui
                                .selectable_label(
                                    self.files.active == i,
                                    format!("{label}  {}", field(f, "path")),
                                )
                                .clicked()
                            {
                                focus = Some(i);
                            }
                        }
                    });
                }
                if !review && !self.files.selection.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong("Sharing");
                        for (i, f) in self.files.selection.iter().enumerate() {
                            let mode = if f["editable"] == true {
                                "Edit"
                            } else {
                                "Read"
                            };
                            if ui
                                .selectable_label(
                                    Some(i) == selected,
                                    format!("{mode}  {}", field(f, "path")),
                                )
                                .clicked()
                            {
                                saved = Some(f.clone());
                            }
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(title(field(file, "path"), 20.));
                    ui.monospace(short(&v));
                    if ui
                        .add_enabled(
                            ready,
                            Button::new(if dirty { "Discard draft" } else { "Close file" }),
                        )
                        .clicked()
                    {
                        close = true;
                    }
                });
                if review {
                    ui.label(field(&v, "request"));
                }
                ui.horizontal_wrapped(|ui| {
                    ui.small(format!("Original   {}", stats(field(file, "source"))));
                    if review {
                        if file["candidate"] == file["source"] {
                            ui.label("Unchanged");
                        } else {
                            ui.colored_label(
                                p.stages[4],
                                format!("Proposed   {}", stats(field(file, "candidate"))),
                            );
                        }
                    }
                    if ui.button("Copy text").clicked() {
                        ui.ctx().copy_text(
                            field(file, if review { "candidate" } else { "source" }).to_owned(),
                        );
                    }
                });
                Files::lines(
                    file,
                    &self.files.diff,
                    ui,
                    p,
                    (height
                        - if versions.len() > 1 { 410. } else { 360. }
                        - if review { 102. } else { 0. })
                    .clamp(96., 620.),
                );
                ui.add_space(6.);
                if !review {
                    let count = self.files.selection.len();
                    let single = count == 0;
                    let included = self
                        .files
                        .selection
                        .iter()
                        .map(|f| field(f, "source").len())
                        .sum::<usize>();
                    let size = if single {
                        field(file, "source").len()
                    } else {
                        included
                    };
                    let can_add =
                        count < 64 && included + field(file, "source").len() <= 128 * 1024;
                    ui.horizontal_wrapped(|ui| {
                        if let Some(i) = selected {
                            let edit = self.files.selection[i]["editable"] == true;
                            ui.colored_label(
                                p.focus,
                                if edit { "Team can edit" } else { "Read only" },
                            );
                            if ui
                                .button(if edit {
                                    "Make read only"
                                } else {
                                    "Allow edits"
                                })
                                .clicked()
                            {
                                self.files.selection[i]["editable"] = json!(!edit);
                            }
                            if ui.button("Remove from request").clicked() {
                                self.files.selection.remove(i);
                                if count == 1 {
                                    self.files.open = Arc::default();
                                    self.files.diff.clear();
                                }
                            }
                        } else {
                            for (edit, label) in
                                [(true, "Add for editing"), (false, "Add as reference")]
                            {
                                if ui
                                    .add_enabled(ready && can_add, Button::new(label))
                                    .on_disabled_hover_text("Up to 64 files and 128 KiB in total")
                                    .clicked()
                                {
                                    let mut f = file.clone();
                                    f["editable"] = json!(edit);
                                    self.files.selection.push(f);
                                }
                            }
                            if single {
                                ui.small("Add to work across files, or queue this file directly.");
                            } else {
                                ui.colored_label(
                                    p.stages[2],
                                    "Preview only. Add this file to include it.",
                                );
                            }
                        }
                    });
                    let cap = ui.strong("Change request");
                    ui.add(
                        TextEdit::multiline(&mut self.files.draft)
                            .desired_rows(2)
                            .hint_text(
                                "What should change? Include an example of the expected result.",
                            )
                            .desired_width(f32::INFINITY),
                    )
                    .labelled_by(cap.id);
                    let editable =
                        single || self.files.selection.iter().any(|f| f["editable"] == true);
                    let checked = single || selected.is_some();
                    let send = self.settings["access"] != "browse"
                        && ready
                        && checked
                        && editable
                        && self.files.selection.len() == count;
                    let request = self.files.draft.trim();
                    ui.horizontal_wrapped(|ui|{
                        if ui.add_enabled(send&&!request.is_empty()&&request.len()<=2048,Button::new(T::new("Queue change").strong().color(p.base)).fill(p.focus)).clicked(){
                            let mut q=json!({"action":"file_task","request":request,"root":root,"base":v["base"]});
                            if single {
                                for key in ["path","blob","source"]{q[key]=v[key].clone();}
                            }else{
                                q["selection"]=json!(self.files.selection);
                            }
                            change=Some(q);
                        }
                        if ui.add_enabled(checked&&self.message.is_empty()&&self.desk.quote.is_none()&&size<=14000,Button::new("Draft in chat")).on_disabled_hover_text("Finish your draft first. Chat accepts up to 14,000 source bytes.").clicked(){draft=true;}
                        ui.small(format!("{} / 2048 B",request.len()));
                        if !editable{ui.colored_label(p.stages[2],"Choose a file to edit.");}
                    });
                    ui.small(format!(
                        "Queue shares {}  ·  {size} B with the team. Check for secrets first.",
                        if single {
                            "this file".into()
                        } else {
                            format!("{count} files")
                        }
                    ));
                    return;
                }
                ui.separator();
                if !branch.is_empty() {
                    ui.colored_label(p.stages[4], "Local branch created");
                    ui.monospace(branch);
                } else if !current {
                    ui.colored_label(
                        p.stages[2],
                        "The review changed. Reopen this task to see the current revision.",
                    );
                } else if accepted {
                    ui.label("Approved. Creates one local commit on a new branch. No checkout, merge or push.");
                    if ui
                        .add_enabled(
                            ready
                                && v["root"] == root
                                && !matches!(field(&self.settings, "access"), "browse" | "review"),
                            Button::new("Create local branch"),
                        )
                        .on_disabled_hover_text(
                            "Link the original checkout and allow local branches in Connections",
                        )
                        .clicked()
                    {
                        change = Some(
                            json!({"action":"publish_file","root":root,"task_id":task,"file_hash":v["fingerprint"]}),
                        );
                    }
                } else {
                    if !seen_all {
                        ui.colored_label(
                            p.stages[2],
                            "Open each changed file before approving the whole request.",
                        );
                    }
                    let cap = ui.strong("Review note");
                    ui.add(
                        TextEdit::singleline(&mut self.files.note)
                            .desired_width(f32::INFINITY)
                            .hint_text("What did you verify or what needs to change?"),
                    )
                    .labelled_by(cap.id);
                    ui.horizontal_wrapped(|ui|{
                        for (action,label) in [("approve","Approve change"),("revise","Send back for changes")]{
                            if ui.add_enabled(ready&&!self.files.note.trim().is_empty()&&(action!="approve"||seen_all),Button::new(label)).clicked(){
                                change=Some(json!({"action":action,"task_id":task,"update":self.files.note.trim(),"digest":v["submitted"],"reviewer":"user","file_hash":v["fingerprint"]}));
                            }
                        }
                        ui.small("Add a note to decide. Approval leaves Git untouched.");
                    });
                }
            });
        };
        ScrollArea::vertical()
            .id_salt(("project-files", task, field(&v, "path")))
            .show(ui, |ui| {
                if width > 750. {
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(
                            vec2((width * 0.26).clamp(240., 355.), 0.),
                            Layout::top_down(Align::Min),
                            &mut sidebar,
                        );
                        ui.add_space(6.);
                        ui.vertical(&mut pane);
                    });
                } else {
                    sidebar(ui);
                    pane(ui);
                }
            });
        if link {
            self.page = Page::Rooms;
            self.admin.tab = 5;
        }
        if queue {
            self.page = Page::Rooms;
            self.admin.tab = 4;
        }
        if draft {
            self.message = format!(
                "Committed file {} @ {}\n\n{}",
                field(&v, "path"),
                short(&v),
                field(&v, "source")
            );
            if !self.files.selection.is_empty() {
                self.message = self
                    .files
                    .selection
                    .iter()
                    .map(|f| {
                        format!(
                            "Committed file {} @ {}\n\n{}",
                            field(f, "path"),
                            short(f),
                            field(f, "source")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n");
            }
            self.desk.route = 0;
            self.page = Page::Chat;
        }
        self.files.confirm = confirm;
        self.files.suite = selection;
        if let Some(i) = focus {
            self.files.select(i);
        }
        if let Some(snapshot) = saved {
            self.files.receive(snapshot);
        }
        if close {
            self.files.note.clear();
            self.files.queued();
        }
        if let Some(q) = change.or(cmd).or(check) {
            self.change(q);
        }
    }
}

#[cfg(test)]
#[test]
fn review_tracks_all_changed_paths_and_resets_on_revision() {
    let mut page = Files::default();
    let mut v = json!({"kind":"review","fingerprint":"one","versions":[{"source":"x","candidate":"y"},{"source":"t","candidate":"t"},{"source":"z","candidate":"q"}]});
    page.receive(v.clone());
    assert!(!page.can_approve());
    page.select(2);
    assert!(page.can_approve());
    page.note = "reviewed".into();
    page.receive(v.clone());
    assert!(page.can_approve());
    v["fingerprint"] = json!("two");
    page.receive(v);
    assert!(!page.can_approve());
    assert!(page.note.is_empty());
}

#[cfg(test)]
#[test]
fn preview_and_patch_cover_both_files_without_hidden_lines() {
    for a in ["", "one", "one\n", "a\nb\nc\n", "\r\nhello\r\n", "a\nc\n"] {
        let mut page = Files::default();
        page.receive(json!({"kind":"preview","source":a}));
        assert_eq!(page.diff.len(), a.split_inclusive('\n').count());
        for b in ["", "one", "one\n", "a\nb\nc\n", "a\nc\n", "\n\n"] {
            page.receive(json!({"kind":"review","source":a,"candidate":b}));
            assert_eq!(
                page.diff.iter().filter(|(k, _)| *k <= 0).count(),
                a.split_inclusive('\n').count()
            );
            assert_eq!(
                page.diff.iter().filter(|(k, _)| *k >= 0).count(),
                b.split_inclusive('\n').count()
            );
        }
    }
}
