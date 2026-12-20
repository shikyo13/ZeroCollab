use super::{design::*, *};
use egui::{FontId, ScrollArea, TextEdit, Ui, vec2};
use std::sync::mpsc;
#[derive(Default)]
pub(super) struct RoomControls {
    pub folder: String,
    pub pending: Option<mpsc::Receiver<bool>>,
    pub value: V,
    pub lead: String,
    pub backup: String,
    pub checks: bool,
    pub every: u32,
    pub lead_dirty: bool,
    pub goal: String,
    pub owner: String,
    pub rounds: u32,
    pub project_turns: u32,
    pub tab: u8,
    pub evidence: String,
    pub review: String,
    pub project_name: String,
    pub repo: String,

    pub limit: Option<V>,
}
pub(super) fn card(ui: &mut Ui, p: Paint, draw: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(p.surface())
        .corner_radius(15.)
        .inner_margin(17)
        .stroke((1., p.line))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            draw(ui);
        });
    ui.add_space(8.);
}
fn member(ui: &mut Ui, label: &str, k: &mut String, runtime: &V, empty: &str) {
    ui.vertical(|ui| {
        ui.small(label);
        egui::ComboBox::from_id_salt(label)
            .width(160.)
            .selected_text(if k.is_empty() { empty } else { k.as_str() })
            .show_ui(ui, |ui| {
                ui.selectable_value(k, String::new(), empty);
                for (name, row) in runtime["agents"].as_object().into_iter().flatten() {
                    if row["archived"] != true {
                        ui.selectable_value(k, name.clone(), format!("@{name}"));
                    }
                }
            });
    });
}
pub(super) fn primary(ui: &mut Ui, p: Paint, s: &str, enabled: bool) -> bool {
    ui.add_enabled(
        enabled,
        Button::new(title(s, 14.).color(C::WHITE))
            .min_size(vec2(116., 34.))
            .fill(if p.light {
                rgb(0x5740ce)
            } else {
                rgb(0x6953db)
            }),
    )
    .clicked()
}
impl Studio {
    pub(super) fn room_sync(&mut self, value: V) {
        if value["audit"]["project_id"] != self.board.project && !self.board.project.is_empty() {
            return;
        }
        self.admin.value = value;
        if !self.admin.lead_dirty {
            let responders = &self.runtime["responders"]["configured"];
            self.admin.lead = field(responders, "lead").into();
            self.admin.backup = field(responders, "backup").into();
            let a = &self.admin.value["audit"];
            self.admin.every = a["config"]["interval_minutes"]
                .as_u64()
                .unwrap_or(30)
                .clamp(15, 240) as u32;
            self.admin.checks = a["enabled"] == true;
        }
        if self.admin.rounds == 0 {
            self.admin.rounds = 12;
        }
    }
    pub(super) fn control(&mut self, kind: &str, agent: &str, body: V) {
        if self.hosted && self.available() {
            self.change(json!({"action":"control","op":kind,"body":body,"project":self.board.project,"agent":agent}));
        }
    }
    pub(super) fn saved_room(&mut self, ui: &mut Ui, p: Paint) {
        card(ui, p, |ui| {
            ui.label(title("Open your team’s room", 21.));
            ui.label("Open a folder containing Room.zcwork, or enter a new folder for a private, self-contained team workspace.");
            let caption = ui.strong("Room folder");
            ui.add(
                TextEdit::singleline(&mut self.admin.folder)
                    .desired_width(f32::INFINITY)
                    .hint_text(r"D:\Projects\MyRoom"),
            )
            .labelled_by(caption.id);
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui|{
                let can=cfg!(windows)&&!self.preview&&self.admin.pending.is_none()&&self.team.is_null()&&!self.admin.folder.trim().is_empty();
                let open=primary(ui,p,"Open managed room",can);
                let create=ui.add_enabled(can,Button::new("Create new room")).clicked();
                if create||open{
                    let (tx,rx)=mpsc::channel();
                    let path=self.admin.folder.trim().to_owned();
                    self.admin.pending=Some(rx);
                    self.error.clear();
                    let cx=ui.ctx().clone();
                    std::thread::spawn(move||{
                        let result=std::env::current_exe().and_then(|exe|std::process::Command::new(exe)
                            .arg(if create{"--new-room"}else{"--managed-room"}).arg(path).status());
                        let _=tx.send(result.is_ok_and(|s|s.success()));cx.request_repaint();
                    });
                }
                if let Some(rx)=&self.admin.pending{
                    match rx.try_recv(){
                        Ok(true)=>{self.admin.pending=None;self.receipt="Room closed cleanly".into();}
                        Err(mpsc::TryRecvError::Empty)=>{ui.small("Room window active or opening");}
                        _=>{self.admin.pending=None;self.error="Room did not open or close cleanly. Check the folder, other open rooms and desktop diagnostics.".into();}
                    }
                }
            });
            ui.small("Opens a separate room window. Local tasks stay here. A room can have one active owner.");
        });
    }
    fn room_entry(&mut self, ui: &mut Ui, p: Paint) {
        self.saved_room(ui, p);
        card(ui, p, |ui| {
            ui.label(title("Choose where the work runs", 18.));
            ui.add_space(6.);
            for (key, role, body) in [
                (
                    "Crew",
                    "Managed room",
                    "Delegate work, set goals, schedule check-ins, compare replies and review results. Pair a Rust lab to run code.",
                ),
                (
                    "Experiments",
                    "Local lab",
                    "A fixed team tests one Rust problem in isolation. Share only the brief, selected note and public tests with a paired worker.",
                ),
            ] {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(51., 60.), egui::Sense::hover());
                    ui.painter()
                        .circle_filled(r.center(), 22., alpha(p.accent(), 30));
                    icon(ui.painter(), r.center(), key, p.accent(), 23.);
                    ui.vertical(|ui| {
                        ui.label(title(role, 16.));
                        ui.label(body);
                    });
                });
                ui.add_space(6.);
            }
        });
    }
    pub(super) fn rooms(&mut self, ui: &mut Ui, p: Paint) {
        if self.native && self.admin.tab == 4 {
            ui.horizontal_wrapped(|ui| {
                ui.label(title("Work queue", 25.));
                ui.label(T::new(field(&self.settings, "project_name")).color(p.quiet));
                if ui.button("Watch live").clicked() {
                    self.page = Page::Live;
                }
                if ui.button("Turn history").clicked() {
                    self.admin.tab = 10;
                }
                if ui.button("Session settings").clicked() {
                    self.admin.tab = 3;
                }
            });
            ui.add_space(8.);
            ScrollArea::vertical().id_salt("queue-work").show(ui, |ui| {
                ui.add_enabled_ui(self.available(), |ui| self.queue_panel(ui, p));
            });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(title(
                if self.native {
                    "Project settings"
                } else if self.hosted {
                    "Room controls"
                } else {
                    "Rooms"
                },
                25.,
            ));
            if self.hosted {
                if ui.button("Refresh controls").clicked() {
                    self.send(json!({"action":"management"}));
                }
                if self.native {
                    if primary(ui, p, "Work queue", true) {
                        self.admin.tab = 4;
                    }
                } else if primary(ui, p, "Full room tools", self.available()) {
                    self.send(json!({"action":"console","view":"chat"}));
                }
            }
        });
        ui.add_space(9.);
        ScrollArea::vertical()
            .id_salt(("room", self.admin.tab))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let r = block(ui, 135.);
                let g = ui.painter().with_clip_rect(r);
                g.rect_filled(r, 17., rgb(0x1b1b34));
                let edge = if r.width() > 675. { 283. } else { 0. };
                label(
                    &g,
                    r.left() + 23.,
                    r.top() + 25.,
                    if self.hosted {
                        "SHARED WORKSPACE"
                    } else {
                        "MANAGED WORKSPACE"
                    },
                    bold(12.),
                    rgb(0x92f1d7),
                );
                let name = field(&self.settings, "project_name");
                let h = if !self.hosted {
                    "Bring the team together"
                } else if name.is_empty() {
                    "Manage the room"
                } else {
                    name
                };
                text_rect(
                    &g,
                    rect(r.left() + 23., r.top() + 44., r.width() - 45. - edge, 42.),
                    h,
                    bold(26.),
                    C::WHITE,
                    1,
                );
                let detail = if self.native {
                    format!(
                        "{} working    /    {} queued    /    {} awaiting your review",
                        items(&self.runtime, "runs").len(),
                        items(&self.runtime, "jobs")
                            .iter()
                            .filter(|j| j["state"] == "queued")
                            .count(),
                        items(&self.runtime, "approvals").len()
                    )
                } else if self.hosted {
                    format!(
                        "{} working    /    {} pending approvals    /    {} coordination tools",
                        items(&self.runtime, "runs").len(),
                        items(&self.runtime, "approvals").len(),
                        items(&self.admin.value, "tools").len()
                    )
                } else {
                    "Shared plans, agents, tools and reviews".into()
                };
                text_rect(
                    &g,
                    rect(r.left() + 23., r.top() + 93., r.width() - 45. - edge, 28.),
                    &detail,
                    FontId::proportional(15.),
                    rgb(0xcccde5),
                    1,
                );
                if edge > 0. {
                    for i in [0, 2, 1] {
                        let c = r.right_center()
                            + vec2(
                                -154. + (i as f32 - 1.) * 77.,
                                if i == 1 { -10. } else { 10. },
                            );
                        glow(&g, c, 86., p.crew(i), 94);
                        portrait(&g, self.cast.frame(0), c, 95., i);
                    }
                }
                ui.add_space(11.);
                if !self.hosted {
                    self.room_entry(ui, p);
                    return;
                }
                if self.native {
                    for (name, tabs) in [
                        (
                            "Team",
                            &[
                                (0, "Manager"),
                                (2, "Agents"),
                                (1, "Goals"),
                                (3, "Limits"),
                                (4, "Queue"),
                                (10, "Activity"),
                            ][..],
                        ),
                        (
                            "Project",
                            &[
                                (5, "Projects"),
                                (8, "Spec"),
                                (6, "Decisions"),
                                (7, "Memory"),
                                (9, "Requests"),
                            ][..],
                        ),
                        (
                            "Setup",
                            &[
                                (13, "Connections"),
                                (14, "Tools"),
                                (12, "Backups"),
                                (11, "Server"),
                            ][..],
                        ),
                    ] {
                        ui.horizontal_wrapped(|ui| {
                            ui.add_sized(
                                vec2(76., 22.),
                                egui::Label::new(T::new(name).color(p.quiet).strong()),
                            );
                            for &(id, label) in tabs {
                                ui.selectable_value(&mut self.admin.tab, id, title(label, 15.));
                            }
                        });
                    }
                } else {
                    ui.horizontal_wrapped(|ui| {
                        for (i, k) in ["Manager", "Goals", "Agents", "Limits", "Tools", "Projects"]
                            .iter()
                            .enumerate()
                        {
                            ui.selectable_value(&mut self.admin.tab, i as u8, title(*k, 15.));
                        }
                    });
                }
                ui.add_space(8.);
                ui.add_enabled_ui(self.available(), |ui| match self.admin.tab {
                    0 => self.manager_panel(ui, p),
                    1 => self.goals_panel(ui, p),
                    2 => self.agents_panel(ui, p),
                    3 => self.limits_panel(ui, p),
                    5 => self.projects_panel(ui, p),
                    4 if self.native => self.queue_panel(ui, p),
                    12 if self.native => self.backup_panel(ui, p),
                    13 if self.native => self.connections(ui, p),
                    14 if self.native => self.local_tools(ui, p),
                    6.. if self.native => self.notebook(ui, p),
                    _ => self.tools_panel(ui, p),
                });
            });
    }
    fn manager_panel(&mut self, ui: &mut Ui, p: Paint) {
        if self.native {
            self.queue_bar(ui, p);
        }
        let wake = self.runtime["limits"]["ready_task_wakes"] == 1;
        card(ui, p, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(title("Ready tasks", 18.));
                ui.colored_label(
                    if wake { p.high() } else { p.quiet },
                    if wake {
                        "Automatic wakeups on"
                    } else {
                        "Automatic wakeups off"
                    },
                );
            });
            ui.label("A ready owner can be woken once after an external change. Dependencies, waits, pauses and turn limits still apply.");
            if ui
                .button(if wake {
                    "Turn off ready wakeups"
                } else {
                    "Turn on ready wakeups"
                })
                .clicked()
            {
                self.control("limits", "", json!({"ready_task_wakes":if wake{0}else{1}}));
            }
        });
        if self.admin.value.is_null() {
            ui.small("Waiting for the room’s manager settings");
            return;
        }
        card(ui, p, |ui| {
            ui.label(title("Project manager", 19.));
            let who = field(&self.runtime["responders"], "lead");
            let saved = field(&self.runtime["responders"]["configured"], "lead");
            if !saved.is_empty() {
                ui.small(format!("Assigned manager   @{saved}"));
            }
            ui.horizontal_wrapped(|ui| {
                if !who.is_empty() {
                    handoff::emblem(ui, p, &self.crew, who, 39.);
                }
                ui.label(if who.is_empty() {
                    if self.runtime["paused"] == true {
                        "Room stopped".into()
                    } else {
                        "No responder available".into()
                    }
                } else {
                    format!("@{who} answers first")
                });
            });
            let prev = (
                &self.admin.lead,
                &self.admin.backup,
                self.admin.checks,
                self.admin.every,
            );
            let before = (prev.0.clone(), prev.1.clone(), prev.2, prev.3);
            ui.horizontal_wrapped(|ui| {
                member(ui, "Lead", &mut self.admin.lead, &self.runtime, "Automatic");
                member(
                    ui,
                    "Backup",
                    &mut self.admin.backup,
                    &self.runtime,
                    "Automatic",
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.admin.checks, "Automatic check-ins");
                if self.native && self.admin.checks && ui.button("Every 15 minutes").clicked() {
                    self.admin.every = 15;
                }
                ui.add_enabled(
                    self.admin.checks,
                    egui::DragValue::new(&mut self.admin.every)
                        .range(15..=240)
                        .suffix(" min"),
                );
                if !self.admin.lead.is_empty() && self.admin.lead == self.admin.backup {
                    ui.colored_label(p.stages[2], "Choose a different backup.");
                }
            });
            if before.0 != self.admin.lead
                || before.1 != self.admin.backup
                || before.2 != self.admin.checks
                || before.3 != self.admin.every
            {
                self.admin.lead_dirty = true;
            }
            let ok = self.admin.lead.is_empty() || self.admin.lead != self.admin.backup;
            if primary(ui, p, "Save manager", self.admin.lead_dirty && ok) {
                self.control("lead","",json!({"lead":self.admin.lead,"backup":self.admin.backup,"checkins":{"enabled":self.admin.checks,"interval_minutes":self.admin.every}}));
            }
            let audit = &self.admin.value["audit"];
            if self.native {
                ui.small("When a ready owner is stopped, a scheduled check can reassign their task to the lead or backup. A connected worker is required to start it.");
            }
            if let Some(remaining) = audit["budget"]["remaining"].as_u64() {
                ui.label(format!(
                    "{remaining} manager turns left    /    {} per hour",
                    audit["budget"]["per_hour"]
                ));
                if !self.admin.lead_dirty && ui.button("Renew check-in budget").clicked() {
                    let change = json!({"action":"renew","generation":audit["generation"]});
                    self.control("checkins", "", change);
                }
            } else if let Some(reason) = audit["disabled_reason"].as_str() {
                ui.small(reason);
            }
        });
    }
    fn projects_panel(&mut self, ui: &mut Ui, p: Paint) {
        if self.native {
            card(ui, p, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(p.high(), "Current project");
                    ui.label(title(field(&self.settings, "project_name"), 19.));
                });
                let path = field(&self.settings, "repository");
                let linked = !path.is_empty();
                ui.small(if path.is_empty() {
                    "No linked folder"
                } else {
                    path
                });
                ui.horizontal_wrapped(|ui| {
                    let cap = ui.label("New name");
                    ui.add(
                        TextEdit::singleline(&mut self.desk.project_edit)
                            .desired_width(225.)
                            .char_limit(60),
                    )
                    .labelled_by(cap.id);
                    if primary(
                        ui,
                        p,
                        "Rename project",
                        !self.desk.project_edit.trim().is_empty(),
                    ) {
                        self.control(
                            "project_rename",
                            "",
                            json!({"id":self.board.project,"name":self.desk.project_edit.trim()}),
                        );
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    let cap = ui.label("Local folder");
                    ui.add(TextEdit::singleline(&mut self.desk.folder_edit).desired_width(315.))
                        .labelled_by(cap.id);
                    if ui
                        .add_enabled(
                            !self.desk.folder_edit.trim().is_empty() && !self.files.dirty(),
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
                    if linked
                        && !self.files.dirty()
                        && ui
                            .button("Unlink folder")
                            .on_hover_text("Only removes the saved path. Keeps all files.")
                            .clicked()
                    {
                        self.control("repository", "", json!({"path":""}));
                    }
                });
                ui.small("Link a trusted checkout to make it active. You can switch back here. Each review stays with its original folder.");
                let mut switch = None;
                for link in items(&self.settings, "folders") {
                    let folder = field(link, "path");
                    ui.push_id(folder, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(
                                    !self.files.dirty() && !self.pending,
                                    Button::new("Make active"),
                                )
                                .clicked()
                            {
                                switch = Some(json!({"path":folder}));
                            }
                            if ui
                                .add_enabled(
                                    !self.files.dirty() && !self.pending,
                                    Button::new("Forget"),
                                )
                                .on_hover_text("Remove the saved path only")
                                .clicked()
                            {
                                switch = Some(json!({"path":folder,"forget":true}));
                            }
                            ui.label(folder);
                        });
                    });
                }
                if let Some(body) = switch {
                    self.control("repository", "", body);
                }
                if linked && ui.button("Browse project files").clicked() {
                    self.page = Page::Files;
                }
            });
        }
        card(ui, p, |ui| {
            ui.label(title("New project", 18.));
            ui.small("Start with this team and a clean history. You can add a repository later.");
            let cap = ui.label("Project name");
            ui.add(
                TextEdit::singleline(&mut self.admin.project_name)
                    .desired_width(400.)
                    .hint_text("Project name"),
            )
            .labelled_by(cap.id);
            let cap = ui.label("Repository folder");
            ui.add(
                TextEdit::singleline(&mut self.admin.repo)
                    .desired_width(400.)
                    .hint_text("Optional local path"),
            )
            .labelled_by(cap.id);
            if primary(
                ui,
                p,
                "Create project",
                !self.admin.project_name.trim().is_empty(),
            ) {
                self.control("project_add","",json!({"name":self.admin.project_name.trim(),"team":"current","path":self.admin.repo.trim()}));
            }
        });
        let stopped = self.runtime["paused"] == true;
        if !stopped {
            ui.label("Stop the room before switching projects.");
        }
        if self.native {
            ui.collapsing("Import a classic project",|ui|{
                ui.label("Copy tasks, dependencies, paths, updates and saved notes into an empty, stopped project. Active or unreviewed work arrives blocked. No queued jobs, logins or approval rights are imported.");
                let label=ui.strong("Project database");
                ui.add(TextEdit::singleline(&mut self.desk.archive).desired_width(f32::INFINITY).hint_text("Absolute path to a classic project .db")).labelled_by(label.id);
                if primary(ui,p,"Import project",stopped&&self.board.all.is_empty()&&!self.desk.archive.is_empty()){self.control("import_legacy","",json!({"path":self.desk.archive}));}
                if ui.button("Clear path").clicked(){self.desk.archive.clear();}
            });
        }
        let mut toggle = None;
        let mut target = None;
        let can = stopped && !self.dirty();
        for row in items(&self.admin.value, "projects")
            .iter()
            .filter(|q| self.native || q["archived"] != true)
        {
            let name = field(row, "name");
            let id = field(row, "id");
            card(ui, p, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(title(name, 16.));
                    if id == self.board.project {
                        ui.colored_label(p.high(), "Active project");
                    } else if row["archived"] == true {
                        ui.small("Archived");
                        if ui.button("Restore project").clicked() {
                            toggle = Some(id.to_owned());
                        }
                    } else if ui
                        .add_enabled(can, Button::new(format!("Open {name}")))
                        .on_disabled_hover_text("Stop the room and save or clear drafts first.")
                        .clicked()
                    {
                        target = Some(id.to_owned());
                    }
                    if self.native
                        && id != self.board.project
                        && row["archived"] != true
                        && ui.button("Archive project").clicked()
                    {
                        toggle = Some(id.to_owned());
                    }
                });
                if !field(row, "path").is_empty() {
                    ui.small(field(row, "path"));
                }
            });
        }
        if let Some(id) = toggle {
            self.control("project_archive", "", json!({"id":id}));
        }
        if let Some(id) = target {
            self.control("project_switch", "", json!({"id":id}));
        }
    }
    fn goals_panel(&mut self, ui: &mut Ui, p: Paint) {
        let goal = self.runtime["goal"].clone();
        if self.native {
            self.queue_bar(ui, p);
        }
        card(ui, p, |ui| {
            ui.label(title("Shared goal", 19.));
            if !field(&goal, "text").is_empty() {
                ui.label(field(&goal, "text"));
                let count = if goal["max_rounds"] == 0 {
                    format!("{} turns", goal["rounds"])
                } else {
                    format!("{} of {} turns",goal["rounds"],goal["max_rounds"])
                };
                ui.label(format!("{}    /    @{}    /    {count}",field(&goal,"status"),field(&goal,"owner")));
                if let Some(path) = goal["folder"].as_str() {
                    ui.monospace(path);
                    if let Some(note) = goal["direction"].as_str() {
                        ui.label(format!("Current direction • {note}"));
                    }
                }
                if !field(&goal, "evidence").is_empty() {
                    ui.label(field(&goal, "evidence"));
                }
            }
            if matches!(field(&goal, "status"), "active" | "blocked" | "paused") {
                ui.add(
                    TextEdit::multiline(&mut self.admin.evidence)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .hint_text("Completion evidence or a concrete blocker"),
                );
                ui.horizontal_wrapped(|ui|{
                    if goal["folder"].is_string() && ui.add_enabled(!self.admin.evidence.trim().is_empty(),Button::new("Steer next turn")).clicked(){
                        self.control("goal","",json!({"goal_id":goal["id"],"action":"steer","evidence":self.admin.evidence}));
                    }
                    let pause=if goal["status"]=="active"{("Pause goal","pause")}else{("Resume goal","resume")};
                    for (name,op) in [pause,("Report blocker","block"),("Complete goal","complete")]{
                        let required=matches!(op,"block"|"complete");
                        if ui.add_enabled(!required||!self.admin.evidence.trim().is_empty(),Button::new(name)).clicked(){
                            self.control("goal","",json!({"goal_id":goal["id"],"action":op,"evidence":self.admin.evidence}));
                        }
                    }
                });
            } else {
                let goal_caption = ui.label("Goal and success criteria");
                ui.add(
                    TextEdit::multiline(&mut self.admin.goal)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY)
                        .hint_text("Goal, acceptance criteria and evidence you expect"),
                )
                .labelled_by(goal_caption.id);
                if self.native && self.admin.owner.is_empty() {
                    self.admin.owner = self.admin.lead.clone();
                }
                ui.horizontal_wrapped(|ui| {
                    member(
                        ui,
                        "Goal owner",
                        &mut self.admin.owner,
                        &self.runtime,
                        "Choose an agent",
                    );
                    ui.add(
                        egui::DragValue::new(&mut self.admin.rounds)
                            .range(
                                1..=if self.native {
                                    1_000_000
                                } else {
                                    100
                                },
                            )
                            .suffix(" rounds"),
                    );
                });
                if self.native {
                    let path = field(&self.settings,"repository").to_owned();
                    ui.separator();
                    ui.strong("Research and development in a project folder");
                    if path.is_empty() {
                        if ui.button("Link a project folder").clicked() {
                            self.admin.tab = 5;
                        }
                    } else {
                        ui.monospace(&path);
                        ui.label("Agents can edit this folder directly, run commands and tests, and use their configured tools and web access. They share checkpoints and choose the next specialist. Run only in a workspace you trust.");
                        ui.horizontal_wrapped(|ui| {
                            ui.add(egui::DragValue::new(&mut self.admin.project_turns).suffix(" turns"));
                            ui.small("0 continues until finished, blocked or stopped.");
                        });
                        let ready = !self.admin.goal.trim().is_empty() && !self.admin.owner.is_empty();
                        if primary(ui,p,"Queue project goal",ready) {
                            self.control("goal","",json!({"action":"start","text":self.admin.goal,"owner":self.admin.owner,"folder":path,"max_rounds":self.admin.project_turns}));
                        }
                        ui.small("Resume the room and choose Run in folder above. Stop all cancels active turns.");
                    }
                    ui.separator();
                    ui.strong("Discussion only");
                }
                ui.small("Starting a goal schedules real work in the selected chat.");
                if primary(
                    ui,
                    p,
                    "Start goal",
                    !self.admin.goal.trim().is_empty() && !self.admin.owner.is_empty(),
                ) {
                    self.control("goal","",json!({"action":"start","text":self.admin.goal,"owner":self.admin.owner,"channel":self.channel,"max_rounds":self.admin.rounds}));
                }
            }
        });
    }
    fn agents_panel(&mut self, ui: &mut Ui, p: Paint) {
        if self.native {
            self.roster_form(ui, p);
        }
        if !self.native && ui.button("Refresh connections").clicked() {
            self.control("refresh_providers", "", json!({}));
        }
        let mut command = None;
        for (k, v) in self.runtime["agents"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, v)| v["archived"] != true)
        {
            card(ui, p, |ui| {
                ui.horizontal_wrapped(|ui| {
                    handoff::emblem(ui, p, &self.crew, k, 56.);
                    ui.vertical(|ui| {
                        ui.label(title(format!("@{k}"), 17.).color(self.crew.look(k).hue(p.light)));
                        ui.label(format!(
                            "{}    /    {} queued",
                            field(v, "state"),
                            v["queued"]
                        ));
                    });
                    if ui.button(format!("Choose @{k} as lead")).clicked() {
                        if self.admin.backup == *k {
                            self.admin.backup = self.admin.lead.clone();
                        }
                        self.admin.lead = k.clone();
                        self.admin.lead_dirty = true;
                        self.admin.tab = 0;
                    }
                    let paused = v["paused"] == true;
                    if ui
                        .button(if paused { "Resume agent" } else { "Stop agent" })
                        .clicked()
                    {
                        command =
                            Some((if paused { "resume" } else { "stop" }, k.clone(), json!({})));
                    }
                });
                if !field(v, "detail").is_empty() {
                    ui.small(field(v, "detail"));
                }
                let selected = &v["controls"]["selected"];
                if v["engine"] == "local" {
                    ui.label(format!(
                        "{}   •   127.0.0.1:{}",
                        field(selected, "model"),
                        v["port"]
                    ));
                } else {
                    ui.label(format!(
                        "{}   {}",
                        field(selected, "model"),
                        field(selected, "effort")
                    ));
                }
                ui.push_id(k, |ui| {
                    if self.native {
                        ui.small(field(v, "role"));
                        return;
                    }
                    ui.collapsing("Model and effort", |ui| {
                        for choice in items(&v["controls"], "models") {
                            let value = field(choice, "value");
                            ui.horizontal_wrapped(|ui| {
                                ui.label(field(choice, "label"));
                                for effort in std::iter::once("")
                                    .chain(items(choice, "efforts").iter().filter_map(V::as_str))
                                {
                                    if ui
                                        .selectable_label(
                                            selected["model"] == value
                                                && field(selected, "effort") == effort,
                                            if effort.is_empty() { "Default" } else { effort },
                                        )
                                        .clicked()
                                    {
                                        command = Some((
                                            "settings",
                                            k.clone(),
                                            json!({"model":value,"effort":effort}),
                                        ));
                                    }
                                }
                            });
                        }
                    });
                });
            });
        }
        if let Some((op, agent, body)) = command {
            self.control(op, &agent, body);
        }
    }
    fn limits_panel(&mut self, ui: &mut Ui, p: Paint) {
        if self.native {
            card(ui, p, |ui| {
                ui.label(title("Recorded room usage", 19.));
                ui.small("Completed queue turns only. Interrupted calls may still be billed. Prompt bytes exclude provider overhead. Lab work is separate.");
                let rows = items(&self.admin.value, "usage");
                if rows.is_empty() {
                    ui.label("No completed turns yet.");
                }
                let max = rows
                    .iter()
                    .filter_map(|v| v["ms"].as_u64())
                    .max()
                    .unwrap_or(1)
                    .max(1) as f32;
                for r in rows {
                    let actor = field(r, "actor");
                    let ms = r["ms"].as_u64().unwrap_or_default();
                    let tint = self.crew.look(actor).hue(p.light);
                    ui.horizontal_wrapped(|ui| {
                        handoff::emblem(ui, p, &self.crew, actor, 34.);
                        ui.label(title(format!("@{actor}"), 15.).color(tint));
                        ui.label(format!(
                            "{} turns   ·   {:.1}s   ·   {} bytes   ·   {} model IDs reported",
                            r["turns"],
                            ms as f32 / 1000.,
                            r["bytes"],
                            r["reported"]
                        ));
                    });
                    let lane = block(ui, 5.);
                    ui.painter().rect_filled(lane, 3., p.line);
                    ui.painter().rect_filled(
                        rect(lane.left(), lane.top(), lane.width() * ms as f32 / max, 5.),
                        3.,
                        tint,
                    );
                }
                ui.small("Bar length shows elapsed provider time.");
            });
        }
        card(ui, p, |ui| {
            ui.label(title("Work limits", 19.));
            ui.small(
                "These room settings govern real turns. A saved setting is applied by the runtime.",
            );
            let limits = self
                .admin
                .limit
                .get_or_insert_with(|| self.runtime["limits"].clone());
            for (id, name, low, high) in [
                ("parallel_agents", "Concurrent agents", if self.native {1} else {0}, if self.native {32} else {64}),
                ("project_seconds", "Seconds per folder turn (0 for no timeout)", 0, i64::from(u32::MAX)),
                (
                    "agent_turns",
                    "Turns per chain",
                    if self.native { 1 } else { 0 },
                    if self.native { 1_000_000 } else { 32 },
                ),
                (
                    "input_chars",
                    "Context characters",
                    4000,
                    if self.native { 192000 } else { 48000 },
                ),
                (
                    "turn_seconds",
                    "Turn time in seconds",
                    if self.native { 10 } else { 0 },
                    if self.native { 600 } else { 3600 },
                ),
                ("turn_max_seconds", "Hard limit in seconds", 0, 14400),
                ("native_tool_calls", "Native tool calls", 0, 64),
                ("local_tool_rounds", "Local tool rounds", 0, 4),
                ("reported_token_budget", "Reported token budget", 0, 200000),
            ] {
                if let Some(mut n) = limits[id].as_i64() {
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(egui::DragValue::new(&mut n).range(low..=high))
                            .changed()
                        {
                            limits[id] = json!(n);
                        }
                        ui.label(name);
                    });
                }
            }
            let changed: serde_json::Map<_, _> = limits
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(k, v)| {
                    !matches!(
                        k.as_str(),
                        "ready_task_wakes" | "parallel_agents_effective" | "queue_per_agent"
                    ) && self.runtime["limits"][k] != **v
                })
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            ui.horizontal_wrapped(|ui| {
                if primary(ui, p, "Apply limits", !changed.is_empty()) {
                    self.control("limits", "", V::Object(changed));
                }
                if ui.button("Reset draft").clicked() {
                    self.admin.limit = None;
                }
            });
        });
    }
    fn tools_panel(&mut self, ui: &mut Ui, p: Paint) {
        card(ui, p, |ui| {
            ui.label(title("Room tools", 19.));
            ui.label("These views share the current room. Use the full controls for project switching, repository access, approvals, file previews and release operations.");
            for (view, label, help) in [
                (
                    "chat",
                    "Workspace",
                    "Chat, decisions, channels, files, markup and search",
                ),
                (
                    "team",
                    "Team",
                    "Provider accounts, profiles, skills and permissions",
                ),
                (
                    "projects",
                    "Projects",
                    "Projects, repositories and shared files",
                ),
                (
                    "board",
                    "Task details",
                    "Reviews, follow-ups, dependencies and recorded evidence",
                ),
                (
                    "activity",
                    "Activity",
                    "Tools, actions, requests and results",
                ),
                (
                    "server",
                    "Server",
                    "Deployment, rollback and runtime status",
                ),
                (
                    "motion",
                    "Motion",
                    "Creative projects with the optional motion service",
                ),
            ] {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(Button::new(label).min_size(vec2(140., 32.)))
                        .clicked()
                    {
                        self.send(json!({"action":"console","view":view}));
                    }
                    ui.label(help);
                });
            }
        });
        card(ui, p, |ui| {
            ui.label(title("Coordination tools", 17.));
            ui.small("The runtime also supports image, decision, team-builder and browser tools. Tools vary by role and permissions.");
            ui.horizontal_wrapped(|ui| {
                for t in items(&self.admin.value, "tools") {
                    if let Some(name) = t.as_str() {
                        ui.monospace(name);
                    }
                }
            });
        });
    }
    pub(super) fn assignment(&mut self, ui: &mut Ui, p: Paint, t: &V) {
        let id = field(t, "id");
        let owner = field(t, "owner");
        let active = self.available() && self.note.trim().is_empty();
        ui.separator();
        ui.label(title("Routing", 16.));
        let current = t["priority"].as_u64().unwrap_or(3);
        ui.horizontal_wrapped(|ui| {
            ui.small("Priority");
            for n in 1..=5 {
                if ui
                    .add_enabled(
                        active && n != current,
                        Button::selectable(n == current, format!("P{n}")),
                    )
                    .on_hover_text(format!("Set priority {n} (1 is highest)"))
                    .clicked()
                {
                    self.change(json!({"action":"update","priority":n,"task_id":id}));
                }
            }
        });
        if let Some(roster) = self.runtime["agents"].as_object().filter(|m| m.len() <= 6) {
            ui.small("Recipient");
            ui.horizontal_wrapped(|ui| {
                for (name, row) in roster {
                    if row["archived"] != true
                        && ui
                            .selectable_label(self.new_owner == *name, format!("To @{name}"))
                            .clicked()
                    {
                        if self.new_owner == *name {
                            self.new_owner.clear();
                        } else {
                            self.new_owner = name.clone();
                        }
                    }
                }
            });
        } else {
            member(
                ui,
                "Recipient",
                &mut self.new_owner,
                &self.runtime,
                "Choose a teammate",
            );
        }
        ui.add_enabled_ui(active,|ui|{
            if let Some(target)=t["transfer"]["to"].as_str(){
                ui.label(format!("Pending handoff to @{target}"));
                if !self.native&&ui.button("Accept handoff").clicked(){self.change(json!({"action":"accept","task_id":id}));}
            }

            ui.horizontal_wrapped(|ui|{
                if ui.add_enabled(!self.new_owner.is_empty()&&self.new_owner!=owner,Button::new(if owner.is_empty(){"Assign owner"}else{"Reassign now"})).clicked(){
                    self.change(json!({"action":"delegate","task_id":id,"owner":self.new_owner}));
                }
                if !owner.is_empty()&&ui.button("Release owner").clicked(){self.change(json!({"action":"release","task_id":id}));}
            });
            ui.small("A human reassignment is immediate. Agent transfers need acceptance.");
            if !owner.is_empty()&&!field(t,"next_action").is_empty(){
                let armed=t["next_action_state"]=="ready";
                if self.native && !armed {ui.horizontal_wrapped(|ui|{for (s,k) in [(0,"Now"),(30,"In 30s"),(120,"In 2m")]{ui.selectable_value(&mut self.desk.delay,s,k);}});}
                if ui.button(if armed{"Clear ready state"}else{"Mark next action ready"}).clicked(){
                    self.change(json!({"action":"update","task_id":id,"delay":self.desk.delay,"next_action_state":if armed{""}else{"ready"}}));
                }
            }
        });
        ui.collapsing("Ask for review or follow-up",|ui|{
            ui.label("Choose a recipient above, then describe the request in Task note.");
            ui.add(TextEdit::singleline(&mut self.admin.review).hint_text("Revision or artifact reference"));
            ui.small("Notify the recipient and record the request in the room.");
            let can=self.available()&&!self.note.trim().is_empty()&&!self.new_owner.is_empty();
            if primary(ui,p,"Request review",can&&!self.admin.review.trim().is_empty()){
                self.control("review","",json!({"action":"request","reviewer":self.new_owner,"revision":self.admin.review,"text":self.note,"task_id":id,"notify":true,"channel":self.channel}));
            }
            if ui.add_enabled(can,Button::new("Send follow-up")).clicked(){
                self.control("followup","",json!({"action":"create","assigned_to":self.new_owner,"text":self.note,"task_id":id,"notify":true,"channel":self.channel}));
            }
        });
    }
}
