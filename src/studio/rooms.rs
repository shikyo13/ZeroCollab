use super::{design::*, *};
use crate::workspace::room::start::{self, Missing};
use egui::{ScrollArea, TextEdit, Ui, vec2};
use std::sync::mpsc;
#[derive(Default)]
pub(super) struct RoomControls {
    pub folder: String,
    pub pending: Option<mpsc::Receiver<Option<i32>>>,
    pub value: V,
    pub lead: String,
    pub backup: String,
    pub checks: bool,
    pub every: u32,
    pub lead_dirty: bool,
    pub goal: String,
    pub owner: String,
    pub rounds: u32,
    pub discussion: bool,
    pub verify: bool,
    pub exceptions: std::collections::HashMap<String, V>,
    pub saving_exception: String,
    pub tab: u8,
    pub evidence: String,
    pub review: String,
    pub project_name: String,
    pub repo: String,
    /// The team a new project starts with. Empty is nobody.
    pub preset: String,

    pub limit: Option<V>,
    /// A switch outside the forms was pressed, so what they hold is not saved.
    pub direct: bool,
}
/// A page of History or Settings.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Tab {
    Manager,
    Goals,
    Agents,
    Limits,
    Queue,
    Projects,
    Decisions,
    Memory,
    Spec,
    Requests,
    Activity,
    Server,
    Backups,
    Connections,
    Tools,
    General,
    Timeline,
}
impl Tab {
    pub const PAST: [Self; 6] = [
        Self::Timeline,
        Self::Activity,
        Self::Decisions,
        Self::Memory,
        Self::Spec,
        Self::Requests,
    ];
    pub const SETTINGS: [Self; 11] = [
        Self::General,
        Self::Manager,
        Self::Goals,
        Self::Agents,
        Self::Limits,
        Self::Queue,
        Self::Projects,
        Self::Backups,
        Self::Connections,
        Self::Tools,
        Self::Server,
    ];
    /// Pages of a room this computer joined over the network.
    const JOINED: [Self; 6] = [
        Self::Manager,
        Self::Goals,
        Self::Agents,
        Self::Limits,
        Self::Tools,
        Self::Projects,
    ];
    /// Other words people look for it by.
    pub fn about(self) -> &'static str {
        match self {
            Self::Manager => "project manager lead check-ins ready tasks",
            Self::Goals => "shared goal",
            Self::Agents => "models roles skills team presets",
            Self::Limits => "usage budget turns cost",
            Self::Queue => "jobs running waiting",
            Self::Projects => "new import switch folder",
            Self::Decisions | Self::Memory | Self::Spec => "notes records",
            Self::Requests => "questions for you",
            Self::Activity => "turns log receipts search",
            Self::Server => "room status network",
            Self::Backups => "back up restore copy",
            Self::Connections => "workers invite computers",
            Self::Tools => "mcp linework local",
            Self::General => "look theme motion alerts agents at once processor cpu limit",
            Self::Timeline => "events chart done",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Manager => "Manager",
            Self::Goals => "Goals",
            Self::Agents => "Agents",
            Self::Limits => "Limits",
            Self::Queue => "Work queue",
            Self::Projects => "Projects",
            Self::Decisions => "Decisions",
            Self::Memory => "Memory",
            Self::Spec => "Spec",
            Self::Requests => "Requests",
            Self::Activity => "Activity",
            Self::Server => "Server",
            Self::Backups => "Backups",
            Self::Connections => "Connections",
            Self::Tools => "Tools",
            Self::General => "General",
            Self::Timeline => "Timeline",
        }
    }
}
pub(super) fn card(ui: &mut Ui, p: Paint, draw: impl FnOnce(&mut Ui)) {
    boxed(p, 17).show(ui, |ui| {
        ui.set_width(ui.available_width());
        draw(ui);
    });
    ui.add_space(8.);
}
/// Two parts of a page: side by side where both have room, otherwise one
/// under the other.
fn pair(ui: &mut Ui, mut draw: impl FnMut(&mut Ui, usize)) {
    /// Least width of a page with two columns.
    const WIDE: f32 = 900.;
    if ui.available_width() < WIDE {
        draw(ui, 0);
        draw(ui, 1);
        return;
    }
    ui.columns(2, |columns| {
        for (i, ui) in columns.iter_mut().enumerate() {
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| draw(ui, i));
        }
    });
}
/// Who leads a goal, as it reads after its state.
fn led_by(goal: &V) -> String {
    match field(goal, "owner") {
        "" => "no lead".into(),
        who => format!("@{who}"),
    }
}
pub(super) fn member(ui: &mut Ui, label: &str, k: &mut String, runtime: &V, empty: &str) {
    ui.vertical(|ui| {
        ui.small(label);
        design::dropdown(
            ui,
            egui::ComboBox::from_id_salt(label)
                .width(160.)
                .selected_text(if k.is_empty() { empty } else { k.as_str() }),
            |ui| {
                ui.selectable_value(k, String::new(), empty);
                for (name, row) in runtime["agents"].as_object().into_iter().flatten() {
                    if row["archived"] != true {
                        ui.selectable_value(k, name.clone(), format!("@{name}"));
                    }
                }
            },
        );
    });
}
pub(super) fn primary(ui: &mut Ui, p: Paint, s: &str, enabled: bool) -> bool {
    ui.add_enabled(enabled, main_key(p, s)).clicked()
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
                .and_then(|v| v.try_into().ok())
                .unwrap_or(30);
            self.admin.checks = a["enabled"] == true;
        }
    }
    pub(super) fn control(&mut self, kind: &str, agent: &str, body: V) {
        if !self.hosted || self.preview || self.locked {
            return;
        }
        if self.available() {
            self.admin.direct = false;
            self.change(json!({"action":"control","op":kind,"body":body,"project":self.board.project,"agent":agent}));
        } else if self.connected {
            self.error = "The last change is still saving. Try again in a moment.".into();
        } else {
            self.error = "The room is not connected, so nothing changed.".into();
        }
    }
    /// Saves one limit from a switch and keeps the unsaved form on Limits.
    pub(super) fn set_limit(&mut self, key: &str, value: u64) {
        let ready = self.available();
        self.control("limits", "", json!({key: value}));
        if !ready {
            return;
        }
        self.admin.direct = true;
        if let Some(draft) = &mut self.admin.limit {
            draft[key] = json!(value);
        }
    }
    pub(super) fn saved_room(&mut self, ui: &mut Ui, p: Paint) {
        card(ui, p, |ui| {
            ui.label(title("Open or create a room", 21.));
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
                        let _=tx.send(result.ok().and_then(|s|s.code()));cx.request_repaint();
                    });
                }
                if let Some(rx)=&self.admin.pending{
                    match rx.try_recv(){
                        Ok(Some(0))=>{self.admin.pending=None;self.confirm.show("Room closed cleanly","");}
                        Ok(Some(crate::one_window::SHOWN_ALREADY))=>{self.admin.pending=None;self.confirm.show("That room is open already","Its window is in front now.");}
                        Err(mpsc::TryRecvError::Empty)=>{ui.small("Room window active or opening");}
                        _=>{self.admin.pending=None;self.error="Room did not open or close cleanly. Check the folder, other open rooms and desktop diagnostics.".into();}
                    }
                }
            });
        });
    }
    fn room_entry(&mut self, ui: &mut Ui, p: Paint) {
        self.saved_room(ui, p);
        card(ui, p, |ui| {
            ui.label(title("Workspaces", 18.));
            ui.add_space(6.);
            for (key, role, body) in [
                ("Crew", "Managed room", "Team projects"),
                ("Experiments", "Local lab", "Rust experiments"),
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
        if !self.hosted {
            ScrollArea::vertical().show(ui, |ui| self.room_entry(ui, p));
            return;
        }
        if self.native && !p.comic() {
            boxed(p, 12).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                self.section_keys(ui);
            });
            ui.add_space(4.);
        } else {
            if p.comic() {
                let past = Tab::PAST.iter().any(|t| *t as u8 == self.admin.tab);
                let name = if past { "History" } else { "Settings" };
                ui.label(page_title(p, name, 25.));
            }
            self.section_keys(ui);
            ui.add_space(8.);
        }
        ScrollArea::vertical()
            .id_salt(("room", self.admin.tab))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // These two work without the room as far as they can.
                if self.native && self.admin.tab == Tab::Timeline as u8 {
                    self.past_events(ui, p);
                    return;
                }
                if self.native && self.admin.tab == Tab::General as u8 {
                    self.preferences(ui, p);
                    return;
                }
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
    /// The pages of History or Settings, whichever is open.
    fn section_keys(&mut self, ui: &mut Ui) {
        let pages: &[Tab] = if !self.native {
            &Tab::JOINED
        } else if Tab::PAST.iter().any(|t| *t as u8 == self.admin.tab) {
            &Tab::PAST
        } else {
            &Tab::SETTINGS
        };
        ui.horizontal_wrapped(|ui| {
            for tab in pages {
                let on = self.admin.tab == *tab as u8;
                if ui.add(toggle(on, tab.name())).clicked() {
                    self.admin.tab = *tab as u8;
                }
            }
            if ui.button("Refresh").clicked() {
                self.send(json!({"action":"management"}));
            }
        });
    }
    fn manager_panel(&mut self, ui: &mut Ui, p: Paint) {
        if self.admin.value.is_null() {
            card(ui, p, |ui| {
                ui.label("Waiting for the room’s manager settings");
            });
            return;
        }
        card(ui, p, |ui| {
            ui.label(title("Project manager", 19.));
            let who = field(&self.runtime["responders"], "lead");
            let saved = field(&self.runtime["responders"]["configured"], "lead");
            if !saved.is_empty() {
                ui.small(format!("Assigned manager   @{saved}"));
            }
            if let Some(missing) = self.team_missing() {
                self.missing_note(ui, p, missing, None);
            } else {
                ui.horizontal_wrapped(|ui| {
                    if who.is_empty() {
                        let stopped = self.runtime["paused"] == true;
                        ui.label(if stopped {
                            "Room stopped"
                        } else {
                            "No responder available"
                        });
                        return;
                    }
                    handoff::emblem(ui, p, &self.crew, who, 39.);
                    ui.label(format!("@{who} answers first"));
                });
            }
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
                design::tick(ui, p, &mut self.admin.checks, "Automatic check-ins");
                ui.add_enabled(
                    self.admin.checks,
                    egui::DragValue::new(&mut self.admin.every)
                        .range(1..=u32::MAX)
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
            if let Some(reason) = self.admin.value["audit"]["disabled_reason"].as_str() {
                ui.small(reason);
            }
            ui.separator();
            let mut wake = self.runtime["limits"]["ready_task_wakes"] == 1;
            if design::tick(ui, p, &mut wake, "Start ready tasks automatically").changed() {
                self.set_limit("ready_task_wakes", wake.into());
            }
        });
    }
    fn projects_panel(&mut self, ui: &mut Ui, p: Paint) {
        if self.native {
            pair(ui, |ui, i| match i {
                0 => self.current_project(ui, p),
                _ => {
                    self.new_project(ui, p);
                    self.import_project(ui, p);
                }
            });
        } else {
            self.new_project(ui, p);
        }
        let stopped = self.runtime["paused"] == true;
        let mut toggle = None;
        let mut target = None;
        let can = (self.native || stopped) && !self.dirty();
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
                        .on_disabled_hover_text("Save or clear drafts first.")
                        .clicked()
                    {
                        target = Some(id.to_owned());
                    }
                    // Archiving the open project closes it.
                    let free = id != self.board.project || !self.dirty();
                    if self.native
                        && row["archived"] != true
                        && ui
                            .add_enabled(free, Button::new("Archive project"))
                            .on_disabled_hover_text("Save or clear drafts first.")
                            .clicked()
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
    fn current_project(&mut self, ui: &mut Ui, p: Paint) {
        card(ui, p, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(p.high(), "Current project");
                ui.label(title(field(&self.settings, "project_name"), 19.));
            });
            let path = field(&self.settings, "repository").to_owned();
            let linked = !path.is_empty();
            ui.small(if path.is_empty() {
                "No linked folder"
            } else {
                path.as_str()
            });
            design::row(ui, |ui| {
                let cap = ui.label("New name");
                row_field(ui, 225., TextEdit::singleline(&mut self.desk.project_edit))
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
            design::row(ui, |ui| {
                let cap = ui.label("Local folder");
                row_field(ui, 315., TextEdit::singleline(&mut self.desk.folder_edit))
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
                let destination = self.desk.folder_edit.trim();
                if linked
                    && !destination.is_empty()
                    && destination != path
                    && !self.files.dirty()
                    && ui
                        .button("Reconnect moved folder")
                        .on_hover_text(format!("Move queued work from {path} to {destination}"))
                        .clicked()
                {
                    self.control(
                        "repository",
                        "",
                        json!({"path":destination,"relocate_from":path}),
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
            if linked {
                let root = field(&self.settings, "repository").to_owned();
                let mut separate = self.settings["worktree_root"] == root;
                if design::tick(ui, p, &mut separate, "Separate Git worktree per agent")
                    .on_hover_text(
                        "Starts at HEAD. Agents keep their own files and branches between turns.",
                    )
                    .changed()
                {
                    self.control("worktrees", "", json!({"path":if separate{&root}else{""}}));
                }
            }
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
                        let destination = self.desk.folder_edit.trim();
                        if !destination.is_empty()
                            && destination != folder
                            && !self.files.dirty()
                            && !self.pending
                            && ui
                                .button("Reconnect here")
                                .on_hover_text(format!(
                                    "Move queued work from {folder} to {destination}"
                                ))
                                .clicked()
                        {
                            switch = Some(json!({"path":destination,"relocate_from":folder}));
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
    pub(super) fn new_project(&mut self, ui: &mut Ui, p: Paint) {
        card(ui, p, |ui| {
            ui.label(title("New project", 18.));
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
            self.preset_choice(ui, p);
            if primary(
                ui,
                p,
                "Create project",
                !self.admin.project_name.trim().is_empty(),
            ) {
                let mut body = json!({"name":self.admin.project_name.trim(),"path":self.admin.repo.trim(),
                    "preset":self.admin.preset});
                if self.page == Page::Projects {
                    // From the start window a new project opens right away.
                    body["open"] = json!(true);
                    self.change_project("project_add", body, projects::Entry::Home);
                } else {
                    self.control("project_add", "", body);
                }
            }
        });
    }
    fn import_project(&mut self, ui: &mut Ui, p: Paint) {
        let stopped = self.runtime["paused"] == true;
        card(ui, p, |ui| {
            ui.collapsing("Import project or chat", |ui| {
                let label = ui.strong("Folder or file");
                ui.add(
                    TextEdit::singleline(&mut self.desk.archive)
                        .desired_width(f32::INFINITY)
                        .hint_text("Project folder, .db, .json or conversation .jsonl"),
                )
                .labelled_by(label.id);
                let chat = self.desk.archive.trim().to_lowercase().ends_with(".jsonl");
                if !chat && !(stopped && self.board.all.is_empty()) {
                    ui.label("Choose an empty, paused project.");
                }
                if primary(
                    ui,
                    p,
                    if chat {
                        "Import conversation"
                    } else {
                        "Import project"
                    },
                    (chat || stopped && self.board.all.is_empty()) && !self.desk.archive.is_empty(),
                ) {
                    self.control(
                        "import_legacy",
                        "",
                        json!({"path":self.desk.archive.trim()}),
                    );
                }
                if ui.button("Clear path").clicked() {
                    self.desk.archive.clear();
                }
            });
        });
    }
    fn goals_panel(&mut self, ui: &mut Ui, p: Paint) {
        let goal = self.runtime["goal"].clone();

        card(ui, p, |ui| {
            ui.label(title("Shared goal", 19.));
            if !field(&goal, "text").is_empty() {
                ui.label(field(&goal, "text"));
                let count = if goal["max_rounds"] == 0 {
                    format!("{} turns", goal["rounds"])
                } else {
                    format!("{} of {} turns", goal["rounds"], goal["max_rounds"])
                };
                ui.label(format!(
                    "{}    /    {}    /    {count}",
                    field(&goal, "status"),
                    led_by(&goal)
                ));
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
                self.goal_input(ui, p, false);
            }
        });
    }
    pub(super) fn goal_input(&mut self, ui: &mut Ui, p: Paint, inline: bool) {
        let goal = self.runtime["goal"].clone();
        let active = matches!(field(&goal, "status"), "active" | "paused" | "blocked");
        let folder = field(&self.settings, "repository").to_owned();
        let linked = !folder.is_empty();
        let in_folder = if active {
            goal["folder"].is_string()
        } else {
            linked && !self.admin.discussion
        };
        let available = self.available();
        if active && inline {
            ui.horizontal(|ui| {
                if ui.button("Goal").clicked() {
                    self.page = Page::Rooms;
                    self.admin.tab = 1;
                }
                ui.colored_label(p.focus, led_by(&goal));
                let title = field(&goal, "text");
                if ui
                    .add(
                        egui::Label::new(T::new(title).color(p.ink))
                            .truncate()
                            .sense(egui::Sense::click()),
                    )
                    .on_hover_text(title)
                    .clicked()
                {
                    self.open_task(field(&goal, "id"), 4);
                }
            });
            if !in_folder {
                return;
            }
        }
        let lead = field(&self.runtime["responders"], "lead");
        let agents = &self.runtime["agents"];
        // The one chosen may have left, or belong to another project's team.
        if !active && agents.get(&self.admin.owner).is_none() {
            self.admin.owner = [lead, &self.admin.lead]
                .into_iter()
                .find(|name| agents.get(*name).is_some())
                .unwrap_or_default()
                .to_owned();
            if self.admin.owner.is_empty()
                && let Some((k, _)) = agents
                    .as_object()
                    .into_iter()
                    .flatten()
                    .find(|(_, v)| v["paused"] != true && v["archived"] != true)
            {
                self.admin.owner = k.clone();
            }
        }
        let missing = Some(start::goal_phase(in_folder, self.admin.rounds.into()))
            .filter(|_| self.native && !active && self.runtime["agents"].is_object())
            .and_then(|phase| {
                let verify = in_folder && self.admin.verify;
                start::work(&self.runtime["agents"], &self.admin.owner, phase, verify)
            });
        if let Some(missing) = missing {
            self.goal_note(ui, p, missing, linked);
            ui.add_space(4.);
        }
        let compact = ui.available_width() < 458.;
        let mut send = false;
        super::design::boxed(p, 8).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                if !active {
                    let selected = if self.admin.owner.is_empty() {
                        "Lead".to_owned()
                    } else {
                        format!("@{}", self.admin.owner)
                    };
                    design::dropdown(
                        ui,
                        egui::ComboBox::from_id_salt("goal-owner")
                            .width(88.)
                            .selected_text(selected),
                        |ui| {
                            for (k, m) in self.runtime["agents"].as_object().into_iter().flatten() {
                                if m["archived"] != true {
                                    ui.selectable_value(&mut self.admin.owner, k.clone(), k);
                                }
                            }
                        },
                    );
                    if self.native {
                        if linked {
                            let basename = std::path::Path::new(&folder)
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or(&folder);
                            ui.menu_button(
                                if in_folder {
                                    if basename.chars().count() > 17 {
                                        "Project"
                                    } else {
                                        basename
                                    }
                                } else {
                                    "Discuss"
                                },
                                |ui| {
                                    ui.selectable_value(&mut self.admin.discussion, false, &folder);
                                    ui.selectable_value(
                                        &mut self.admin.discussion,
                                        true,
                                        "Discussion only",
                                    );
                                    if ui.button("Change folder").clicked() {
                                        self.open_projects();
                                        ui.close();
                                    }
                                },
                            );
                        } else if missing != Some(Missing::Checker)
                            && ui.button("Link folder").clicked()
                        {
                            self.open_projects();
                        }
                    }
                }
                let width = if !inline {
                    ui.max_rect().width()
                } else if compact {
                    (ui.max_rect().width() - 137.).max(120.)
                } else {
                    (ui.max_rect().right() - ui.cursor().left() - 143.).max(120.)
                };
                let value = if active {
                    &mut self.admin.evidence
                } else {
                    &mut self.admin.goal
                };
                let hint = if active {
                    "Steer the next turn"
                } else if in_folder {
                    if width < 340. {
                        "Project goal"
                    } else {
                        "What should the team build or investigate?"
                    }
                } else {
                    "Set a goal for the team"
                };
                let edit = ui.add_sized(
                    [width, if inline { 34. } else { 74. }],
                    TextEdit::multiline(value)
                        .desired_width(width)
                        .desired_rows(if inline { 1 } else { 3 })
                        .hint_text(hint),
                );
                let ready = available
                    && missing.is_none()
                    && !value.trim().is_empty()
                    && (active || !self.admin.owner.is_empty());
                send = primary(ui, p, if active { "Steer" } else { "Start goal" }, ready)
                    || (ready
                        && edit.has_focus()
                        && ui.input_mut(|i| {
                            i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)
                        }));
            });
        });
        if !inline && !active {
            design::row(ui, |ui| {
                ui.label("Turn limit");
                ui.add(egui::DragValue::new(&mut self.admin.rounds));
                if self.admin.rounds == 0 {
                    ui.weak("Unlimited");
                }
                if in_folder {
                    design::tick(ui, p, &mut self.admin.verify, "Peer review");
                }
            });
        }
        if send {
            if active {
                self.control(
                    "goal",
                    "",
                    json!({"goal_id":goal["id"],"action":"steer","evidence":self.admin.evidence}),
                );
            } else {
                self.control("goal","",json!({"action":"start","text":self.admin.goal,"owner":self.admin.owner,"channel":self.channel,"folder":in_folder.then_some(folder),"max_rounds":self.admin.rounds,"run":self.native,"verify":in_folder&&self.admin.verify}));
            }
        }
    }
    /// Why this goal cannot start yet, with the ways out.
    fn goal_note(&mut self, ui: &mut Ui, p: Paint, missing: Missing, linked: bool) {
        let also = match missing {
            Missing::Checker if linked => Some("Use project folder"),
            Missing::Reviewer => Some("Skip peer review"),
            _ => None,
        };
        if self.missing_note(ui, p, missing, also) {
            if missing == Missing::Reviewer {
                self.admin.verify = false;
            } else {
                self.admin.discussion = false;
            }
        }
    }
    pub(super) fn exception(&mut self, ui: &mut Ui, p: Paint, id: &str) {
        let scope_key = crate::workspace::room::exception_key(id);
        let scope = scope_key.as_str();
        let current = self.runtime["exceptions"]
            .get(scope)
            .cloned()
            .unwrap_or_default();
        let of = if id.is_empty() {
            "this project"
        } else {
            "this task"
        };
        let approved = current.is_object();
        let title = if approved {
            format!("Exception allowed for {of}")
        } else {
            format!("Allow an exception for {of}")
        };
        egui::CollapsingHeader::new(title)
            .id_salt(("exception", scope))
            .default_open(self.admin.exceptions.contains_key(scope))
            .show(ui, |ui| {
                if approved {
                    ui.strong(field(&current, "text"));
                    for (key, label) in [
                        ("agent_turns", "Turns"),
                        ("turn_seconds", "Seconds"),
                        ("input_chars", "Input characters"),
                    ] {
                        if let Some(n) = current[key].as_u64() {
                            ui.label(format!("{label}  {n}"));
                        }
                    }
                    if ui.button("Revoke").clicked() {
                        self.admin.saving_exception = scope.into();
                        self.control("exception", "", json!({"task_id":id,"revoke":true}));
                    }
                }
                if !self.admin.exceptions.contains_key(scope)
                    && ui
                        .button(if approved { "Replace" } else { "Add exception" })
                        .clicked()
                {
                    self.admin.exceptions.insert(
                        scope.to_string(),
                        if approved {
                            current
                        } else {
                            json!({"text":""})
                        },
                    );
                }
                let ready = self.available();
                let Some(draft) = self.admin.exceptions.get_mut(scope) else {
                    return;
                };
                let mut text = field(draft, "text").to_owned();
                if ui
                    .add(
                        TextEdit::multiline(&mut text)
                            .desired_width(f32::INFINITY)
                            .desired_rows(2)
                            .hint_text("Exact exception and reason"),
                    )
                    .changed()
                {
                    draft["text"] = json!(text);
                }
                ui.collapsing("Numeric limits", |ui| {
                    for (key, label) in [
                        ("agent_turns", "Turns"),
                        ("turn_seconds", "Seconds per turn"),
                        ("input_chars", "Input characters"),
                    ] {
                        ui.horizontal(|ui| {
                            let mut on = draft[key].is_number();
                            design::tick(ui, p, &mut on, label);
                            if on {
                                let mut n = draft[key].as_i64().unwrap_or(0);
                                ui.add(egui::DragValue::new(&mut n).range(0..=i64::MAX));
                                if n == 0 {
                                    ui.weak("Unlimited");
                                }
                                draft[key] = json!(n);
                            } else if let Some(m) = draft.as_object_mut() {
                                m.remove(key);
                            }
                        });
                    }
                });
                if primary(ui, p, "Approve exception", ready && !text.trim().is_empty()) {
                    let mut body = draft.clone();
                    body["task_id"] = json!(id);
                    body["approved"] = json!(true);
                    self.admin.saving_exception = scope.into();
                    self.control("exception", "", body);
                }
                if ui.button("Discard draft").clicked() {
                    self.admin.exceptions.remove(scope);
                }
            });
    }
    fn agents_panel(&mut self, ui: &mut Ui, p: Paint) {
        if self.native {
            if self.nobody() {
                self.missing_note(ui, p, Missing::Teammate, None);
            }
            card(ui, p, |ui| {
                self.roster_form(ui, p);
                ui.add_space(4.);
                if ui.button(presets::NAME).clicked() {
                    self.open_presets();
                }
            });
        }
        if !self.native && ui.button("Refresh connections").clicked() {
            self.control("refresh_providers", "", json!({}));
        }
        let mut command = None;
        let mut leaves = None;
        let agents: Vec<_> = self.runtime["agents"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, v)| v["archived"] != true)
            .map(|(k, v)| (k, v, self.member(k, v)))
            .collect();
        for beside in agents.chunks(2) {
            pair(ui, |ui, i| {
                if let Some((k, v, now)) = beside.get(i) {
                    let (k, v) = (*k, *v);
                    card(ui, p, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            handoff::emblem(ui, p, &self.crew, k, 56.);
                            ui.vertical(|ui| {
                                ui.label(
                                    title(format!("@{k}"), 17.)
                                        .color(self.crew.look(k).hue(p.light)),
                                );
                                ui.add(egui::Label::new(&now.doing).truncate());
                                let queued = match v["queued"].as_u64().unwrap_or_default() {
                                    0 => String::new(),
                                    n => format!(", {n} queued"),
                                };
                                ui.colored_label(p.quiet, format!("{}{queued}", now.status()));
                            });
                        });
                        ui.horizontal_wrapped(|ui| {
                            if ui.button(format!("Choose @{k} as lead")).clicked() {
                                if self.admin.backup == *k {
                                    self.admin.backup = self.admin.lead.clone();
                                }
                                self.admin.lead = k.clone();
                                self.admin.lead_dirty = true;
                                self.admin.tab = 0;
                            }
                            if self.native {
                                let assigned = self.runtime["release_manager"] == *k;
                                if ui
                                    .add(toggle(assigned, "Release manager"))
                                    .on_hover_text(if assigned {
                                        "Revoke permission to update ZeroCollab"
                                    } else {
                                        "Assign ZeroCollab updates and rollback to this agent"
                                    })
                                    .clicked()
                                {
                                    command = Some((
                                        "release_manager",
                                        if assigned { String::new() } else { k.clone() },
                                        json!({}),
                                    ));
                                }
                            }
                            let paused = v["paused"] == true;
                            if ui
                                .button(if paused { "Resume agent" } else { "Stop agent" })
                                .clicked()
                            {
                                command = Some((
                                    if paused { "resume" } else { "stop" },
                                    k.clone(),
                                    json!({}),
                                ));
                            }
                            if self.native && ui.button("Remove agent").clicked() {
                                leaves = Some(k.clone());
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
                            let requested = field(selected, "effort");
                            let or = |s: &str, other: &str| {
                                if s.trim().is_empty() { other } else { s }.to_owned()
                            };
                            let model = or(field(selected, "model"), "CLI default model");
                            let effort = or(requested, "default");
                            ui.label(format!("{model}, {effort} effort"));
                            let seen = &v["controls"]["reported"];
                            let (model, effort) = (field(seen, "model"), field(seen, "effort"));
                            if !model.is_empty() || !effort.is_empty() {
                                let (m, e) =
                                    (or(model, "Unverified model"), or(effort, "unverified"));
                                ui.colored_label(p.quiet, format!("Last run: {m}, {e} effort"));
                            }
                        }
                        ui.push_id(k, |ui| {
                            if self.native {
                                if !field(v, "role").is_empty() {
                                    ui.small(field(v, "role"));
                                }
                                return;
                            }
                            ui.collapsing("Model and effort", |ui| {
                                for choice in items(&v["controls"], "models") {
                                    let value = field(choice, "value");
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(field(choice, "label"));
                                        for effort in std::iter::once("").chain(
                                            items(choice, "efforts").iter().filter_map(V::as_str),
                                        ) {
                                            if ui
                                                .add(toggle(
                                                    selected["model"] == value
                                                        && field(selected, "effort") == effort,
                                                    if effort.is_empty() {
                                                        "Default"
                                                    } else {
                                                        effort
                                                    },
                                                ))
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
            });
        }
        if let Some((op, agent, body)) = command {
            self.control(op, &agent, body);
        }
        if let Some(name) = leaves {
            self.ask_to_remove(&name);
        }
    }
    fn limits_panel(&mut self, ui: &mut Ui, p: Paint) {
        if !self.native {
            return self.project_limits(ui, p);
        }
        pair(ui, |ui, i| match i {
            0 => self.project_limits(ui, p),
            _ => {
                self.recorded_usage(ui, p);
                card(ui, p, |ui| self.exception(ui, p, ""));
            }
        });
    }
    fn recorded_usage(&self, ui: &mut Ui, p: Paint) {
        card(ui, p, |ui| {
            ui.label(title("Recorded room usage", 19.));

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
                        "{} turns, {}, {} sent",
                        r["turns"],
                        duration(ms),
                        amount(r["bytes"].as_u64().unwrap_or_default()),
                    ))
                    .on_hover_text(format!("{} turns reported their model", r["reported"]));
                });
                let lane = block(ui, 5.);
                ui.painter().rect_filled(lane, 3., p.line);
                ui.painter().rect_filled(
                    rect(lane.left(), lane.top(), lane.width() * ms as f32 / max, 5.),
                    3.,
                    tint,
                );
            }
        });
    }
    fn project_limits(&mut self, ui: &mut Ui, p: Paint) {
        card(ui, p, |ui| {
            ui.label(title("Project limits", 19.));
            ui.small("0 = unlimited");
            let limits = self
                .admin
                .limit
                .get_or_insert_with(|| self.runtime["limits"].clone());
            for (id, name) in [
                ("parallel_agents", "Concurrent agents"),
                ("project_seconds", "Seconds per project turn"),
                ("agent_turns", "Turns per chain"),
                ("input_chars", "Input characters"),
                ("turn_seconds", "Seconds per turn"),
                ("turn_max_seconds", "Hard limit in seconds"),
                ("native_tool_calls", "Provider tool calls"),
                ("local_tool_rounds", "Local tool rounds"),
                ("reported_token_budget", "Reported token budget"),
            ] {
                if let Some(mut n) = limits[id].as_i64() {
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(egui::DragValue::new(&mut n).range(0..=i64::MAX))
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
                if primary(ui, p, "Approve project limits", !changed.is_empty()) {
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
            ui.label(title("Coordination tools", 17.));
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
        if self.native {
            if let Some(target) = t["transfer"]["to"].as_str() {
                ui.label(format!("Offered to @{target}"));
            }
            ui.collapsing("Review or follow-up",|ui|{
                member(ui,"Send to",&mut self.new_owner,&self.runtime,"Choose a teammate");
                ui.add(TextEdit::singleline(&mut self.admin.review).hint_text("Revision or artifact"));
                let can=self.available() && !self.note.trim().is_empty() && !self.new_owner.is_empty();
                ui.horizontal_wrapped(|ui|{
                    if primary(ui,p,"Request review",can&&!self.admin.review.trim().is_empty()){
                        self.control("review","",json!({"action":"request","reviewer":self.new_owner,"revision":self.admin.review,"text":self.note,"task_id":id,"notify":true,"channel":self.channel}));
                    }
                    if ui.add_enabled(can, Button::new("Send follow-up")).on_disabled_hover_text("Choose a teammate and add a note").clicked(){
                        self.control("followup","",json!({"action":"create","assigned_to":self.new_owner,"text":self.note,"task_id":id,"notify":true,"channel":self.channel}));
                    }
                });
            });
            if !owner.is_empty()
                && !field(t, "next_action").is_empty()
                && t["job"]["state"] != "running"
            {
                ui.collapsing("Schedule", |ui|{
                    let armed=t["next_action_state"]=="ready";
                    if !armed {
                        ui.horizontal_wrapped(|ui|{
                            ui.label("Delay");
                            ui.add(egui::DragValue::new(&mut self.desk.delay).range(0..=i64::MAX).suffix(" s"));
                        });
                    }
                    if ui.add_enabled(active,Button::new(if armed{"Clear schedule"}else{"Schedule next action"})).clicked(){
                        self.change(json!({"action":"update","task_id":id,"delay":self.desk.delay,"next_action_state":if armed{""}else{"ready"}}));
                    }
                });
            }
            return;
        }
        ui.label(title("Assignment", 16.));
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
                            .add(toggle(self.new_owner == *name, format!("To @{name}")))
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

            if !owner.is_empty()&&!field(t,"next_action").is_empty(){
                let armed=t["next_action_state"]=="ready";
                if self.native && !armed {ui.horizontal_wrapped(|ui|{for (s,k) in [(0,"Now"),(30,"In 30s"),(120,"In 2m")]{pick(ui,&mut self.desk.delay,s,k);}});}
                if ui.button(if armed{"Clear ready state"}else{"Mark next action ready"}).clicked(){
                    self.change(json!({"action":"update","task_id":id,"delay":self.desk.delay,"next_action_state":if armed{""}else{"ready"}}));
                }
            }
        });
        ui.collapsing("Ask for review or follow-up",|ui|{
            ui.label("Choose a recipient above, then describe the request in Task note.");
            ui.add(TextEdit::singleline(&mut self.admin.review).hint_text("Revision or artifact reference"));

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
