use super::{stage::Work, 
    design::*,
    rooms::{card, primary},
    *,
};
use egui::{TextEdit, Ui};
#[derive(Default)]
pub(super) struct Desk {
    skill_list: usize,
    skill_user: String,
    skill_scope: usize,
    pub skill_source: String,
    network_invite: String,
    pub delay: i64,
    pub standby: bool,
    pub archive: String,
    pub review_tab: usize,
    handle: String,
    engine: usize,
    port: String,
    local_model: String,
    effort: String,
    env_account: bool,
    editing: String,
    /// The agent form is open on the Team page.
    pub form: bool,
    role: String,
    drafts: [String; 4],
    pub channel: String,
    pub chat_editor: u8,
    pub route: usize,
    pub verdict: String,
    pub end_round: bool,
    pub manual_rounds: bool,
    pub quote: Option<i64>,
    pub project_edit: String,
    pub folder_edit: String,
    resolution: Option<i64>,
    pub(super) filter: String,
    pub history: V,
    pub detail: V,
}
impl Desk {
    fn select_skill_user(&mut self, team: &serde_json::Map<String, V>) {
        if !team.contains_key(&self.skill_user) {
            self.skill_user = if team.contains_key("codex") {
                "codex".into()
            } else {
                team.keys().next().cloned().unwrap_or_default()
            };
        }
    }

    /// Fills the agent form with what the room holds.
    pub fn edit(&mut self, name: &str, info: &V) {
        self.editing = name.to_owned();
        self.handle = name.to_owned();
        self.engine = team::ENGINES
            .iter()
            .position(|(key, _)| *key == field(info, "engine"))
            .unwrap_or_default();
        self.local_model = field(info, "model").to_owned();
        self.effort = field(info, "effort").to_owned();
        self.env_account = info["env_account"] == true;
        self.role = field(info, "role").to_owned();
        self.port = info["port"]
            .as_u64()
            .map(|n| n.to_string())
            .unwrap_or_default();
    }
    /// The agent in the form, or nothing when one is being added.
    pub fn edited(&self) -> &str {
        &self.editing
    }
    pub fn skills_of(&mut self, name: &str) {
        self.skill_user = name.to_owned();
    }
    pub fn dirty(&self) -> bool {
        !self.archive.is_empty()
            || !self.handle.is_empty()
            || !self.role.is_empty()
            || !self.verdict.is_empty()
            || !self.port.is_empty()
            || !self.local_model.is_empty()
            || !self.project_edit.is_empty()
            || !self.folder_edit.is_empty()
            || !self.channel.is_empty()
            || self.drafts.iter().any(|d| !d.is_empty())
    }
    pub fn saved(&mut self, op: &str) {
        match op {
            "add_member" | "role" => {
                self.handle.clear();
                self.role.clear();
                self.port.clear();
                self.local_model.clear();
                self.effort.clear();
                self.env_account = false;
                self.editing.clear();
                self.engine = 0;
                self.form = false;
            }
            "channel" | "rename_chat" => {
                self.channel.clear();
                self.chat_editor = 0;
            }
            "project_rename" => self.project_edit.clear(),
            "repository" => self.folder_edit.clear(),
            "import_legacy" => self.archive.clear(),
            "decision" => self.drafts[0].clear(),
            "memory" => self.drafts[1].clear(),
            "spec" => self.drafts[2].clear(),
            "resolve" => {
                self.drafts[3].clear();
                self.resolution = None;
            }
            _ => {}
        }
    }
}
impl Studio {
    pub(super) fn review_work(&mut self, ui: &mut Ui, p: Paint, c: &crate::board::Card) {
        let task = &c.data;
        let Some(evidence) = task["evidence"].as_str() else {
            ui.colored_label(
                p.stages[2],
                "Evidence could not be verified. The review controls are disabled.",
            );
            return;
        };
        let turns = items(&self.admin.value, "receipts");
        let latest = turns.iter().find(|r| r["task"] == c.id());
        let mut rows: Vec<_> = turns
            .iter()
            .filter(|r| Some(&r["run"]) == latest.map(|v| &v["run"]))
            .collect();
        rows.reverse();
        let final_pair = rows
            .last()
            .copied()
            .zip(rows.iter().rev().nth(1).copied())
            .filter(|(review, delivery)| {
                review["phase"] == "review"
                    && review["reply"]["report"]["decision"] == "approve"
                    && delivery["reply"]["report"]["decision"] == "deliver"
                    && format!(
                        "Delivered by @{}\n\n{}\n\nReviewed by @{}\n\n{}",
                        field(delivery, "actor"),
                        field(&delivery["reply"]["report"], "text").trim(),
                        field(review, "actor"),
                        field(&review["reply"]["report"], "text").trim()
                    ) == evidence
            });
        if final_pair.is_none()
            && latest.is_none_or(|r| {
                !(task["review_receipt"].is_i64() && task["review_receipt"] == r["id"])
                    && field(&r["reply"]["report"], "text").trim() != evidence
            })
        {
            rows.clear();
        }
        if !rows.is_empty() {
            let area = block(ui, 106.);
            let g = ui.painter().with_clip_rect(area);
            let n = rows.len().min(5);
            let step = area.width() / n as f32;
            for (i, r) in rows.iter().skip(rows.len() - n).enumerate() {
                let actor = field(r, "actor");
                let look = self.crew.look(actor);
                let hue = look.hue(p.light);
                let at = area.min + egui::vec2(step * (i as f32 + 0.5), 32.);
                if i < n - 1 {
                    let a = at + egui::vec2(37., 0.);
                    let b = at + egui::vec2(step - 37., 0.);
                    g.line_segment([a, b], (1., p.line));
                    let arrow = a.lerp(b, 0.5);
                    for y in [-4., 4.] {
                        g.line_segment([arrow - egui::vec2(5., y), arrow], (1.5, hue));
                    }
                }
                glow(&g, at, 35., hue, 68);
                look.draw(&g, self.cast.frame(0), at, 64.);
                center(
                    &g,
                    at.x,
                    at.y + 38.,
                    field(&r["reply"]["report"], "decision").to_uppercase(),
                    bold(12.),
                    hue,
                );
                let k = format!(
                    "@{actor}   ·   {:.1}s",
                    r["reply"]["ms"].as_f64().unwrap_or_default() / 1000.
                );
                center(&g, at.x, at.y + 56., k, bold(12.), p.quiet);
            }
        }
        ui.horizontal_wrapped(|ui| {
            design::pick(ui, &mut self.desk.review_tab, 0, "Deliverable");
            if final_pair.is_some() {
                design::pick(ui, &mut self.desk.review_tab, 1, "Peer review");
            }
            design::pick(ui, &mut self.desk.review_tab, 2, "Original brief");
            design::pick(ui, &mut self.desk.review_tab, 3, "Full history");
        });
        ui.add_space(7.);
        match self.desk.review_tab {
            2 => card(ui, p, |ui| {
                ui.label(title("Original brief", 18.));
                ui.label(field(task, "details"));
                ui.separator();
                ui.label(field(task, "next_action"));
            }),
            3 => self.activity_cards(ui, p, c),
            _ => {
                let chosen = final_pair.map(|(review, delivery)| {
                    if self.desk.review_tab == 1 {
                        review
                    } else {
                        delivery
                    }
                });
                let body = chosen
                    .map(|r| field(&r["reply"]["report"], "text"))
                    .unwrap_or(evidence);
                card(ui, p, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if let Some(r) = chosen {
                            let actor = field(r, "actor");
                            ui.label(
                                title(format!("@{actor}"), 17.)
                                    .color(self.crew.look(actor).hue(p.light)),
                            );
                            let rep = &r["reply"];
                            let confirmed = field(rep, "reported_model");
                            if confirmed.is_empty() {
                                ui.small(format!("Requested {}", field(rep, "model")));
                            } else {
                                ui.small(format!("Reported {confirmed}"));
                            }
                        } else {
                            ui.label(title("Submission", 18.));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("Copy text").clicked() {
                                ui.ctx().copy_text(body.to_string());
                            }
                        });
                    });
                    ui.separator();
                    let mut block_start = true;
                    for line in body.lines() {
                        let s = line.trim();
                        if s.is_empty() {
                            ui.add_space(6.);
                            block_start = true;
                            continue;
                        }
                        if s.starts_with('#')
                            || s.starts_with("**") && s.ends_with("**")
                            || block_start
                                && s.len() < 64
                                && s.chars().any(char::is_alphabetic)
                                && !s.chars().any(char::is_lowercase)
                        {
                            ui.label(
                                title(s.trim_start_matches('#').trim().trim_matches('*'), 17.)
                                    .color(p.focus),
                            );
                        } else if line.contains('|')
                            || line.contains('└')
                            || line.contains('├')
                            || line.starts_with("    ")
                        {
                            ui.monospace(line);
                        } else {
                            ui.label(T::new(line).size(16.));
                        }
                        block_start = false;
                    }
                });
                if final_pair.is_some()
                    && self.desk.review_tab == 0
                    && ui.button("Read the peer review").clicked()
                {
                    self.desk.review_tab = 1;
                }
            }
        }
    }
    pub(super) fn queue_bar(&mut self, ui: &mut Ui, p: Paint) {
        let paused = self.runtime["paused"] != false;
        let jobs = items(&self.runtime, "jobs");
        let count = jobs.iter().filter(|j| j["state"] == "queued").count();
        let project = jobs
            .iter()
            .any(|j| j["phase"] == "project" && j["state"] == "queued");
        let folder = field(&self.runtime["goal"], "folder").to_owned();
        let linked = folder == field(&self.settings, "repository") && !folder.is_empty();
        let needs = jobs
            .iter()
            .filter(|j| !matches!(field(j, "state"), "queued" | "running"))
            .count();
        let link = &self.runtime["link"];
        let waiting = link.get("used").is_some();
        let can = !paused && !waiting && (count > 0 || self.desk.standby);
        let ticket = field(link, "ticket").to_owned();
        let state = field(link, "status").to_owned();
        let used = link["used"].as_u64().unwrap_or_default();
        card(ui, p, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(title("Team session", 19.));
                ui.colored_label(
                    if paused || needs != 0 {
                        p.stages[2]
                    } else {
                        p.high()
                    },
                    format!("{count} queued   ·   {needs} need attention"),
                );
                if self.admin.tab != 4 && ui.button("Inspect queue").clicked() {
                    self.admin.tab = 4;
                }
            });
            if ticket.is_empty() {
                ui.label(if waiting {
                    format!("{state}   ·   {used} turns sent")
                } else {
                    state
                });
            } else {
                ui.label("One-time pairing code  ·  trusted host only");
                ui.horizontal_wrapped(|ui| {
                    ui.monospace(&ticket);
                    if ui.button("Copy code").clicked() {
                        ui.ctx().copy_text(ticket.clone());
                    }
                });
            }
            if !waiting {
                design::tick(ui, p, &mut self.desk.standby, "Stay available for new work");
                if paused && primary(ui, p, "Resume project", true) {
                    self.change(json!({"action":"resume"}));
                }
                ui.horizontal_wrapped(|ui| {
                    if project {
                        ui.label(format!("Project tools • {folder}"));
                        if primary(ui, p, "Run in folder", can && linked) {
                            self.control(
                                "connect",
                                "",
                                json!({"standby":self.desk.standby,"folder":folder}),
                            );
                        }
                        if !linked {
                            ui.label("Link the original folder to resume.");
                        }
                    } else if primary(ui, p, "Run locally", can) {
                        self.control(
                            "connect",
                            "",
                            json!({"paired":false,"standby":self.desk.standby}),
                        );
                    }
                    if cfg!(windows)
                        && ui
                            .add_enabled(can, Button::new("Pair room"))
                            .on_hover_text(
                                "Run the queue using a trusted host’s signed-in providers",
                            )
                            .clicked()
                    {
                        self.control(
                            "connect",
                            "",
                            json!({"paired":true,"standby":self.desk.standby}),
                        );
                    }
                });
                ui.collapsing("Network worker", |ui| {
                    ui.small("On the signed-in PC, run this from the project folder.");
                    ui.monospace("zc-provider.exe --serve-room PRIVATE_IP:0");
                    let label = ui.label("One-use invitation from a trusted worker");
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            TextEdit::singleline(&mut self.desk.network_invite)
                                .password(true)
                                .desired_width((ui.available_width() - 156.).max(140.)),
                        )
                        .labelled_by(label.id);
                        let ready = can && !self.desk.network_invite.trim().is_empty();
                        if primary(ui, p, "Connect worker", ready) {
                            let invitation = std::mem::take(&mut self.desk.network_invite);
                            self.control(
                                "connect",
                                "",
                                json!({"invite":invitation.trim(),"standby":self.desk.standby}),
                            );
                        }
                    });
                });
            }
        });
    }
    pub(super) fn queue_panel(&mut self, ui: &mut Ui, p: Paint) {
        self.queue_bar(ui, p);
        let mut action = None;
        let mut show = None;
        let jobs = items(&self.runtime, "jobs");
        if jobs.is_empty() {
            card(ui, p, |ui| {
                ui.label("Queue empty");
            });
        }
        for j in jobs {
            let state = field(j, "state");
            let id = field(j, "task_id");
            let held = matches!(state, "failed" | "interrupted" | "budget" | "blocked");
            card(ui, p, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        if held {
                            p.stages[2]
                        } else if state == "running" {
                            p.high()
                        } else {
                            p.focus
                        },
                        state.to_uppercase(),
                    );
                    ui.label(title(field(j, "title"), 17.));
                    if j["chat"] == 1 {
                        ui.colored_label(p.quiet, "Chat question");
                    } else if ui.button("View task").clicked() {
                        show = Some(id.to_owned());
                    }
                });
                let actor = field(j, "agent");
                let role = match field(j, "phase") {
                    "project" => "Work in the linked project folder",
                    "delegate" => "Choose an editor and agree on a check",
                    "deliver" => "Prepare the solution",
                    "correct" => "Address review feedback",
                    "review" => "Review the proposed result",
                    _ => "Reply to the request",
                };
                ui.horizontal_wrapped(|ui| {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(34., 36.), egui::Sense::hover());
                    portrait(ui.painter(), p.face, r.center(), 34., design::id(actor));
                    ui.strong(super::dashboard::sentence(actor));
                    ui.label(role);
                });
                if let Some(c) = self.board.all.get(id)
                    && c.data["edit"].is_object()
                {
                    let paths = items(&c.data, "paths");
                    ui.label(field(&c.data, "details"));
                    ui.horizontal_wrapped(|ui| {
                        ui.small("May change");
                        for path in paths.iter().filter_map(V::as_str) {
                            ui.monospace(path);
                        }
                    });
                }
                if held {
                    ui.colored_label(p.stages[2], field(j, "reason"));
                }
                if let Some(wait) = j["remaining"].as_i64().filter(|x| *x > 0) {
                    ui.small(format!("Deferred by {wait}s at last refresh"));
                }
                ui.horizontal_wrapped(|ui| {
                    if held
                        && ui
                            .button(if state == "budget" {
                                "Continue from checkpoint"
                            } else {
                                "Retry this turn"
                            })
                            .on_hover_text(
                                "The provider may have charged for the previous attempt.",
                            )
                            .clicked()
                    {
                        action = Some(("retry", id.to_owned()));
                    }
                    if state != "running" && ui.button("Remove from queue").clicked() {
                        action = Some(("drop_job", id.to_owned()));
                    }
                });
            });
        }
        if let Some((op, id)) = action {
            self.control(op, "", json!({"task_id":id}));
        }
        if let Some(id) = show {
            self.select(&id);
            if self.selected == id {
                self.page = Page::Board;
            }
        }
    }
    fn skill_manager(&mut self, ui: &mut Ui, p: Paint) {
        use crate::skills::{BUILTINS, PHASES, snapshot};
        ui.collapsing("Skill plugins", |ui|{
            let Some(team)=self.runtime["agents"].as_object() else{return};
            self.desk.select_skill_user(team);
            ui.horizontal_wrapped(|ui|for name in team.keys(){
                design::pick(ui, &mut self.desk.skill_user,name.clone(),format!("@{name}"));
            });
            let who=self.desk.skill_user.clone();
            let mut action=None;
            let Some(profile) = team.get(&who) else {
                ui.label("Add a teammate to assign skills.");
                return;
            };
            let pinned=items(profile,"skills");
            for pin in pinned {
                let name=field(pin,"name");
                let scope=field(pin,"phase");
                ui.push_id(name,|ui|{
                    ui.horizontal_wrapped(|ui|{
                        ui.colored_label(p.high(),format!("{}  v{}  ·  {}",name,field(pin,"version"),PHASES.iter().find(|(phase,_)|*phase==scope).map_or(scope,|x|x.1)));
                        if ui.button("Inspect").clicked(){
                            self.desk.skill_source=field(pin,"source").to_owned();
                            self.desk.skill_scope=PHASES.iter().position(|(k,_)|*k==scope).unwrap_or(0);
                        }
                        if ui.button("Remove skill").clicked(){
                            action=Some(json!({"name":name,"phase":scope,"previous":pin["sha256"],"remove":true}));
                        }
                    });
                    ui.small(field(pin,"description"));
                });
            }
            ui.separator();
            let list=&mut self.desk.skill_list;
            ui.horizontal_wrapped(|ui|{
                egui::ComboBox::from_id_salt("practice").selected_text(BUILTINS[*list].0).show_ui(ui,|ui|{
                    for (idx,(name,_)) in BUILTINS.iter().enumerate(){ui.selectable_value(list,idx,*name);}
                });
                if ui.button("Preview skill").clicked(){self.desk.skill_source=BUILTINS[*list].1.replace("\r\n","\n");}
                if ui.button("Import SKILL.md").clicked()&& let Some(path)=super::resources::choose(){
                    match crate::skills::read(&path){
                        Ok(s)=>self.desk.skill_source=s,
                        Err(e)=>{self.desk.skill_source.clear();self.receipt=e.to_string();}
                    }
                }
            });
            if !self.desk.skill_source.is_empty(){
                ui.horizontal_wrapped(|ui|{
                    for (idx,(_,label)) in PHASES.iter().enumerate(){design::pick(ui, &mut self.desk.skill_scope,idx,*label);}
                });
                let phase=PHASES[self.desk.skill_scope].0;
                let draft=snapshot(&self.desk.skill_source,phase);
                let source=self.desk.skill_source.as_str(); let size=source.len();
                egui::ScrollArea::vertical().id_salt("skill-body").max_height(148.).show(ui,|ui|{ui.label(source);});
                ui.horizontal_wrapped(|ui|{
                    match draft{
                        Ok(mut item)=>{
                            let old=pinned.iter().find(|v|v["name"]==item["name"]);
                            let changed=old.is_none_or(|v|v!=&item);
                            let title=if old.is_some(){"Update approval"}else{"Approve skill"};
                            if primary(ui,p,title,changed){
                                if let Some(current)=old{item["previous"]=current["sha256"].clone();}
                                action=Some(item.clone());
                            }
                            ui.small(format!("@{}  ·  {} bytes  ·  {}",who,size,&field(&item,"sha256")[..12])).on_hover_text(field(&item,"sha256"));
                        },
                        Err(e)=>{ui.colored_label(p.stages[2],e.to_string());}
                    }
                    if ui.button("Close preview").clicked(){self.desk.skill_source.clear();}
                });
            }
            if let Some(body)=action { self.control("skill",&who,body); }
        });
    }
    pub(super) fn roster_form(&mut self, ui: &mut Ui, p: Paint) {
        ui.collapsing("Models & roles",|ui|{
    ui.horizontal_wrapped(|ui|{
        if ui.add(design::toggle(self.desk.editing.is_empty(),"+ New")).clicked(){self.desk.saved("role");}
        for (key,row) in self.runtime["agents"].as_object().into_iter().flatten(){
            if ui.add(design::toggle(self.desk.editing==*key,format!("@{key}"))).clicked(){
                self.desk.edit(key,row);
            }
        }
    });
    self.member_form(ui,p);
});
        self.skill_manager(ui, p);
    }
    /// The settings of one agent, new or known.
    pub(super) fn member_form(&mut self, ui: &mut Ui, p: Paint) {
    let exists=!self.desk.editing.is_empty();
    if exists {
        let assigned=items(&self.runtime,"jobs").iter().filter(|job|job["agent"]==self.desk.editing).count();
        if assigned>0{ui.small(format!("Existing assignments keep their model and account ({assigned})."));}
    }
    if !exists{
        let name=ui.label("Handle");
        ui.text_edit_singleline(&mut self.desk.handle).labelled_by(name.id);
    }
    ui.horizontal_wrapped(|ui|{
        for (i,(_,k)) in team::ENGINES.into_iter().enumerate(){
            if ui.add(design::toggle(self.desk.engine==i,k)).clicked()&&self.desk.engine!=i{self.desk.engine=i;self.desk.local_model.clear();self.desk.effort.clear();self.desk.env_account=false;}
        }
    });
    let engine=team::ENGINES[self.desk.engine].0;
    ui.horizontal_wrapped(|ui|{
        if engine=="local"{
            let port=ui.label("Port");
            ui.add(TextEdit::singleline(&mut self.desk.port).hint_text("1234").desired_width(75.)).labelled_by(port.id);
        }
        let name=ui.label("Model");
        ui.add(TextEdit::singleline(&mut self.desk.local_model).hint_text(crate::providers::model(engine).unwrap_or("Model ID")).desired_width(255.)).labelled_by(name.id);
        if engine!="local"{
            let effort=ui.label("Effort");
            let hint="CLI default";
            ui.add(TextEdit::singleline(&mut self.desk.effort).hint_text(hint).desired_width(92.)).labelled_by(effort.id);
        }
    });
    if engine!="local"{
        ui.horizontal_wrapped(|ui|{
            ui.label("Account on this PC");
            for (cli,name,note) in [(false,"Signed in","The account the CLI is signed in with"),(true,"Use CLI environment","Allows API keys from the environment. API charges may apply.")]{
                if ui.add(design::toggle(self.desk.env_account==cli,name)).on_hover_text(note).clicked(){self.desk.env_account=cli;}
            }
        });
    }
    let role=ui.label("Role");
    ui.add(TextEdit::multiline(&mut self.desk.role).desired_width(f32::INFINITY).desired_rows(2)).labelled_by(role.id);
    ui.horizontal_wrapped(|ui|{
        if primary(ui,p,if exists{"Save profile"}else{"Add teammate"},!self.desk.handle.trim().is_empty()){
            let key=self.desk.handle.trim().to_string();
            self.control(if exists{"edit_member"}else{"add_member"},&key,json!({"name":key,"text":self.desk.role,"engine":engine,"port":self.desk.port.trim().parse::<u16>().ok(),"model":self.desk.local_model.trim(),"effort":self.desk.effort.trim(),"env_account":self.desk.env_account}));
        }
        if exists && ui.button("Propose a team").clicked() {
            let drafter = self.desk.editing.clone();
            self.control("team_draft", &drafter, json!({"text":"Assess the goal, current team and project evidence. Propose any missing roles and explain their coverage.","run":true}));
        }
        if ui.button("Cancel").clicked(){self.desk.saved("role");}
    });
    }
    fn history_search(&mut self, ui: &mut Ui, p: Paint) -> bool {
        let mut action = None;
        let mut back = false;
        let mut recent = false;
        let mut jump = None;
        let views = [
            "Recent", "Attempts", "Tools", "Chat", "Changes", "Records", "Imported",
        ];
        ui.horizontal_wrapped(|ui| {
            for name in views {
                let on = if name == "Recent" {
                    self.desk.history.is_null()
                } else {
                    self.desk.history["source"] == name
                };
                if ui.add(design::toggle(on, name)).clicked() {
                    if name == "Recent" {
                        recent = true;
                    } else {
                        action = Some(json!({"source":name,"query":self.desk.filter}));
                    }
                }
            }
        });
        if recent {
            self.desk.history = V::Null;
            self.desk.detail = V::Null;
            self.desk.filter.clear();
        }
        let d = &self.desk.detail;
        if d.is_object() {
            if ui.button("Back to history").clicked() {
                back = true;
            }
            ui.heading(format!("@{}  ·  {}", field(d, "actor"), field(d, "model")));
            let r = &d["receipt"]["reply"];
            let reported = |name: &str| {
                r[name]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Unverified")
            };
            ui.horizontal_wrapped(|ui| {
                ui.strong("Requested");
                ui.label(format!("{}  {}", field(d, "model"), field(d, "effort")));
                ui.strong("Reported");
                ui.label(format!(
                    "{}  {}",
                    reported("reported_model"),
                    reported("reported_effort")
                ));
            });
            if let Some(reason) = d["error"].as_str() {
                ui.colored_label(p.stages[2], reason);
            }
            if let Some(ms) = r["ms"].as_u64() {
                ui.small(format!(
                    "{:.1} s   ·   {}",
                    ms as f64 / 1000.,
                    field(d, "task")
                ));
            }
            let mut section = |name: &str, v: &V| {
                if v.is_null() {
                    return;
                }
                ui.collapsing(name, |ui| {
                    let text = v
                        .as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| serde_json::to_string_pretty(v).unwrap_or_default());
                    if ui.button("Copy").clicked() {
                        ui.ctx().copy_text(text.clone());
                    }
                    ui.monospace(text);
                });
            };
            section("Request", &d["prompt"]);
            section("Response", &r["response"]);
            section("Connected servers", &r["mcp_servers"]);
            section("Offered tools", &r["available_tools"]);
            section("Denials", &r["denials"]);
            section("Run record", &d["receipt"]);
            ui.separator();
            for e in items(d, "events") {
                ui.push_id(e["id"].as_i64(), |ui| {
                    if let Some(hint) = e["event"]["scope_warning"].as_str() {
                        ui.colored_label(p.stages[2], format!("Check delegation · {hint}"));
                    }
                    ui.collapsing(format!("#{}   {}", e["id"], field(e, "label")), |ui| {
                        ui.monospace(serde_json::to_string_pretty(&e["event"]).unwrap_or_default());
                    });
                });
            }
        } else if self.desk.history.is_object() {
            let h = &self.desk.history;
            let source = field(h, "source");
            let mut load = None;
            ui.horizontal_wrapped(|ui| {
                let edit = ui.add(
                    TextEdit::singleline(&mut self.desk.filter)
                        .hint_text("Search project history")
                        .desired_width(330.),
                );
                if ui.button("Search").clicked()
                    || edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
                {
                    load = Some(V::Null);
                }
                if h["before"].is_number() && ui.button("Latest").clicked() {
                    load = Some(V::Null);
                }
                if h["next"].is_number() && ui.button("Older").clicked() {
                    load = Some(h["next"].clone());
                }
            });
            if let Some(before) = load {
                action = Some(json!({"source":source,"before":before,"query":self.desk.filter}));
            }
            if items(h, "entries").is_empty() {
                ui.weak("No matches");
            }
            for row in items(h, "entries") {
                let actor = field(row, "actor");
                let key = field(row, "task");
                ui.push_id(row["id"].as_i64(), |ui| {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(format!("@{actor}"));
                        ui.colored_label(p.quiet, field(row, "kind"));
                        if source == "Attempts" && ui.button("Inspect").clicked() {
                            action = Some(json!({"attempt":row["id"]}));
                        }
                        if self.board.all.contains_key(key) && ui.link("Task").clicked() {
                            jump = Some(key.to_string());
                        }
                    });
                    let body = field(row, "body");
                    ui.add(egui::Label::new(body).truncate());
                    ui.collapsing(format!("Record #{}", row["id"]), |ui| {
                        if ui.button("Copy").clicked() {
                            ui.ctx().copy_text(body.to_owned());
                        }
                        ui.label(body);
                        if !field(row, "extra").trim().is_empty() {
                            ui.monospace(field(row, "extra"));
                        }
                    });
                });
            }
        }
        if back {
            self.desk.detail = V::Null;
        }
        if let Some(key) = jump {
            self.open_task(&key, 4);
        }
        if let Some(body) = action {
            self.change(json!({"action":"resource","op":"journal","body":body}));
        }
        self.desk.history.is_object() || self.desk.detail.is_object()
    }
    fn turn_filter(&mut self, ui: &mut Ui) {
            ui.horizontal(|ui| {
                let label = ui.small("Find a turn");
                ui.add(
                    TextEdit::singleline(&mut self.desk.filter)
                        .desired_width((ui.available_width() - 106.).max(100.))
                        .hint_text("Agent, model, question or result"),
                )
                .labelled_by(label.id);
                if !self.desk.filter.is_empty() && ui.button("All turns").clicked() {
                    self.desk.filter.clear();
                }
            });
    }
    pub(super) fn notebook(&mut self, ui: &mut Ui, p: Paint) {
        let tab = self.admin.tab;
        if tab == 11 {
            card(ui, p, |ui| {
                ui.label(title("Room status", 19.));
                let link = field(&self.runtime["link"], "status");
                let comma = if link.is_empty() { "" } else { ", " };
                ui.label(format!(
                    "ZeroCollab {}, revision {}{comma}{link}",
                    env!("CARGO_PKG_VERSION"),
                    self.board.revision,
                ));
                ui.small(format!(
                    "Repository   {}",
                    field(&self.settings, "repository")
                ));
                ui.separator();
                ui.label(title("Conversations", 17.));
                let mut pick = None;
                ui.horizontal_wrapped(|ui| {
                    for row in items(&self.settings, "sessions") {
                        if ui
                            .add(design::toggle(self.channel == row["id"], field(row, "title")))
                            .clicked()
                        {
                            pick = Some(row["id"].clone());
                        }
                    }
                });
                if let Some(name) = pick {
                    self.control("use_channel", "", json!({"name":name}));
                }
                let lbl = ui.label("Channel name");
                ui.text_edit_singleline(&mut self.desk.channel)
                    .labelled_by(lbl.id);
                if primary(
                    ui,
                    p,
                    "New channel",
                    !self.desk.channel.trim().is_empty() && self.message.is_empty(),
                ) {
                    self.control("channel", "", json!({"name":self.desk.channel.trim()}));
                }
            });
            return;
        }
        if tab == 10 {
            let mut searching = false;
            card(ui, p, |ui| {
                searching = self.history_search(ui, p);
                if !searching {
                    self.turn_filter(ui);
                }
            });
            if searching {
                return;
            }
            let q = self.desk.filter.trim().to_lowercase();
            let turn = q.strip_prefix('#').and_then(|i| i.parse::<i64>().ok());
            let mut jump = None;
            let mut inspect = None;
            let mut any = false;
            for r in items(&self.admin.value, "receipts") {
                let report = &r["reply"]["report"];
                let actor = field(r, "actor");
                let model = field(&r["reply"], "model");
                let body = field(report, "text");
                let question = field(r, "question");
                if let Some(n) = turn {
                    if r["id"] != n {
                        continue;
                    }
                } else if !q.is_empty()
                    && ![actor, model, question, body]
                        .iter()
                        .any(|s| s.to_lowercase().contains(&q))
                {
                    continue;
                }
                let id = field(r, "task");
                any = true;
                card(ui, p, |ui| {
                    if !question.is_empty() {
                        ui.colored_label(p.quiet, format!("Chat   ·   {question}"));
                    } else if let Some(t) = self.board.all.get(id)
                        && ui.button(field(&t.data, "title")).clicked()
                    {
                        jump = Some(id.to_owned());
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label(title(
                            format!("@{actor}    /    {}", field(r, "phase")),
                            16.,
                        ));
                        ui.colored_label(p.high(), field(report, "decision"));
                        if matches!(field(report, "decision"), "delegate" | "deliver")
                            && !field(report, "to").is_empty()
                        {
                            ui.label(format!("→  @{}", field(report, "to")));
                        }
                    });
                    let reported = field(&r["reply"], "reported_model");
                    let model = if reported.is_empty() {
                        format!("{model} (requested only)")
                    } else if reported == model {
                        model.to_owned()
                    } else {
                        format!("{reported} (asked for {model})")
                    };
                    ui.small(format!(
                        "{}, {model}, {}, {} read",
                        super::dashboard::sentence(field(r, "reason")),
                        design::duration(r["reply"]["ms"].as_u64().unwrap_or_default()),
                        design::amount(r["bytes"].as_u64().unwrap_or_default()),
                    ));
                    let tools = items(&r["reply"], "tools")
                        .iter()
                        .filter_map(V::as_str)
                        .collect::<Vec<_>>();
                    if !tools.is_empty() {
                        ui.small(format!("Tools: {}", tools.join(", ")));
                    }
                    for skill in items(r, "skills") {
                        ui.small(format!(
                            "Skill  ·  {} v{}  ·  {}",
                            field(skill, "name"),
                            field(skill, "version"),
                            field(skill, "phase")
                        ))
                        .on_hover_text(field(skill, "sha256"));
                    }
                    ui.push_id(r["id"].as_i64(), |ui| {
                        ui.collapsing("Provider usage", |ui| {
                            ui.monospace(r["reply"]["usage"].to_string());
                            ui.small(format!("Pinned entries   {}", r["context_ids"]));
                        });
                        ui.collapsing(
                            if report["more"] == true {
                                "Reply preview"
                            } else {
                                "Reply"
                            },
                            |ui| ui.label(body),
                        );
                        if r["attempt"].is_number() && ui.link("Full turn and evidence").clicked() {
                            inspect = Some(r["attempt"].clone());
                        }
                    });
                });
            }
            if !any {
                card(ui, p, |ui| {
                    ui.label(if q.is_empty() {
                        "No turns recorded yet. Each finished turn is kept here with its reply and what it used."
                    } else {
                        "No turn matches."
                    });
                });
            }
            if let Some(id) = inspect {
                self.resource("journal", json!({"attempt":id}));
            }
            if let Some(id) = jump {
                self.select(&id);
                if self.selected == id {
                    self.page = Page::Board;
                }
            }
            return;
        }
        let index = usize::from(tab - 6);
        let kind = ["decision", "memory", "spec", "request"][index];
        if index < 3 {
            card(ui, p, |ui| {
                let caption = ui.strong(
                    [
                        "Record a decision",
                        "Remember a constraint",
                        "Add to the project specification",
                    ][index],
                );
                ui.add(
                    TextEdit::multiline(&mut self.desk.drafts[index])
                        .desired_width(f32::INFINITY)
                        .desired_rows(2),
                )
                .labelled_by(caption.id);
                if primary(
                    ui,
                    p,
                    "Save entry",
                    !self.desk.drafts[index].trim().is_empty(),
                ) {
                    self.control(kind, "", json!({"text":self.desk.drafts[index].trim()}));
                }
            });
        }
        let mut pin = None;
        let mut resolve = None;
        let mut proposal = None;
        let mut any = false;
        for r in items(&self.admin.value, "records") {
            let k = field(r, "kind");
            if k != kind
                && !(index == 3
                    && matches!(
                        k,
                        "followup"
                            | "review"
                            | "blocker"
                            | "room_browser"
                            | "room_release"
                            | "room_team_builder"
                            | "room_repository"
                    ))
            {
                continue;
            }
            any = true;
            card(ui, p, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        p.focus,
                        format!(
                            "{}  /  {}",
                            k.trim_start_matches("room_")
                                .replace('_', " ")
                                .to_uppercase(),
                            field(r, "state")
                        ),
                    );
                    if !field(r, "to").is_empty() {
                        ui.label(format!("@{}", field(r, "to")));
                    }
                    ui.small(field(r, "revision"));
                });
                ui.label(field(r, "text"));
                if r["state"] == "saved" {
                    let pinned = r["pinned"] == 1;
                    if ui
                        .button(if pinned {
                            "Unpin for future work"
                        } else {
                            "Pin for future work"
                        })
                        .clicked()
                    {
                        pin = Some((r["id"].clone(), !pinned));
                    }
                } else if r["state"] != "open" {
                    if !field(r, "result").is_empty() {
                        ui.label(field(r, "result"));
                    }
                } else if let Some(id) = r["id"].as_i64() {
                    let response = match (k, field(r, "proposal")) {
                        ("room_repository", "add") => Some(("Link folder", "link_repository")),
                        ("room_repository", "replace") => Some(("Make active", "repository")),
                        ("room_team_builder", "member") => {
                            Some(("Add teammate", "add_proposed_member"))
                        }
                        _ => None,
                    };
                    if let Some((label, op)) = response {
                        ui.horizontal_wrapped(|ui| {
                            if primary(ui, p, label, !self.pending && (op != "repository" || !self.files.dirty())) {
                                proposal = Some((op, String::new(), json!({"request":id})));
                            }
                            if op == "add_proposed_member" {
                                ui.menu_button("Ask for a second opinion", |ui| {
                                    for key in self.runtime["agents"].as_object().into_iter().flat_map(|o| o.keys()) {
                                        if ui.button(format!("@{key}")).clicked() {
                                            proposal = Some(("team_draft", key.clone(),
                                                json!({"challenge":id,"text":"Check the proposed role against the project needs","run":true})));
                                            ui.close();
                                        }
                                    }
                                });
                            }
                        });
                    }
                    if self.desk.resolution == Some(id) {
                        ui.text_edit_multiline(&mut self.desk.drafts[3]);
                        if primary(ui, p, "Resolve", !self.desk.drafts[3].trim().is_empty()) {
                            resolve = Some(id);
                        }
                        if ui.button("Cancel resolution").clicked() {
                            self.desk.saved("resolve");
                        }
                    } else if self.desk.resolution.is_none()
                        && ui.button("Close with a reason").clicked()
                    {
                        self.desk.resolution = Some(id);
                    }
                }
            });
        }
        if !any {
            card(ui, p, |ui| {
                ui.label(
                    [
                        "No decisions recorded yet.",
                        "Nothing to remember yet.",
                        "The specification is empty.",
                        "No requests from the team.",
                    ][index],
                );
            });
        }
        if let Some((op, agent, body)) = proposal {
            self.control(op, &agent, body);
        }
        if let Some((id, on)) = pin {
            self.control("pin", "", json!({"id":id,"enabled":on}));
        }
        if let Some(id) = resolve {
            self.control("resolve", "", json!({"id":id,"text":self.desk.drafts[3]}));
        }
    }
}

impl Studio {
    pub(super) fn session_tape(&self, ui: &mut Ui, p: Paint) -> Option<Work> {
        let mut target = None;
        let paused = self.still.is_some();
        let latest = items(&self.admin.value, "receipts");
        let jobs = items(&self.runtime, "jobs");
        if paused {
            ui.label("View paused. Catch up to see new turns.");
            return None;
        }
        let width = ui.available_width();
        let mut count = 0;
        for r in jobs
            .iter()
            .filter(|j| self.focus.is_empty() || j["agent"] == self.focus)
        {
            let actor = field(r, "agent");
            let name = field(r, "title");
            let state = field(r, "state");
            let look = self.crew.look(actor);
            let hue = look.hue(p.light);
            let area = block(ui, 91.);
            let response = hit(ui, area, name, ("run", field(r, "id")));
            let g = ui.painter().with_clip_rect(area);
            g.rect_filled(
                area,
                11.,
                alpha(hue, if response.hovered() { 46 } else { 22 }),
            );
            g.rect_filled(rect(area.left(), area.top() + 12., 3., 67.), 1., hue);
            look.draw(&g, self.cast.frame(0), area.min + egui::vec2(30., 26.), 39.);
            label(
                &g,
                area.left() + 56.,
                area.top() + 23.,
                format!("@{actor}  ·  {state}"),
                bold(14.),
                hue,
            );
            text_rect(
                &g,
                rect(area.left() + 14., area.top() + 46., width - 22., 20.),
                name,
                bold(15.),
                p.ink,
                1,
            );
            text_rect(
                &g,
                rect(area.left() + 14., area.top() + 67., width - 22., 19.),
                &format!("{}   ·   {}", field(r, "phase"), field(r, "reason")),
                egui::FontId::proportional(13.),
                p.quiet,
                1,
            );
            if response.clicked() {
                if r["chat"] == 1 {
                    target = Some(Work::Queue);
                } else {
                    target = Some(Work::Task(field(r, "task_id").to_owned(), 4));
                }
            }
            count += 1;
        }
        if count == 0 {
            ui.colored_label(
                p.quiet,
                if jobs.is_empty() {
                    "No work in progress"
                } else {
                    "No queued work for this teammate"
                },
            );
        }
        ui.add_space(8.);
        ui.horizontal_wrapped(|ui| {
            if ui.button("Open queue").clicked() {
                target = Some(Work::Queue);
            }
            if ui.button("Turn history").clicked() {
                target = Some(Work::Turns);
            }
        });
        ui.add_space(9.);
        ui.label(title("Recent turns", 16.));

        for r in latest
            .iter()
            .filter(|r| {
                self.focus.is_empty()
                    || r["actor"] == self.focus
                    || r["reply"]["report"]["to"] == self.focus
            })
            .take(24)
        {
            let area = block(ui, 78.);
            if !ui.is_rect_visible(area) {
                continue;
            }
            let task = field(r, "task");
            let name = self
                .board
                .all
                .get(task)
                .map(|c| field(&c.data, "title"))
                .unwrap_or_else(|| field(r, "question"));
            let response = hit(ui, area, name, ("receipt", r["id"].as_u64()));
            let g = ui.painter().with_clip_rect(area);
            let look = self.crew.look(field(r, "actor"));
            let hue = look.hue(p.light);
            if response.hovered() {
                g.rect_filled(area, 10., p.layer());
            }
            let at = area.min + egui::vec2(19., 21.);
            g.line_segment([at, at + egui::vec2(0., 65.)], (1., p.line));
            look.draw(&g, self.cast.frame(0), at, 36.);
            let rep = &r["reply"]["report"];
            let to = if matches!(field(rep, "decision"), "delegate" | "deliver") {
                field(rep, "to")
            } else {
                ""
            };
            let action = if to.is_empty() {
                field(rep, "decision").to_owned()
            } else {
                format!("{} → @{to}", field(rep, "decision"))
            };
            text_rect(
                &g,
                rect(area.left() + 43., area.top() + 5., width - 45., 19.),
                &format!("@{}   {}", field(r, "actor"), action),
                bold(13.),
                hue,
                1,
            );
            text_rect(
                &g,
                rect(area.left() + 43., area.top() + 26., width - 45., 20.),
                name,
                bold(14.),
                p.ink,
                1,
            );
            text_rect(
                &g,
                rect(area.left() + 43., area.top() + 47., width - 45., 20.),
                &format!("{}   ·   {} ms", field(r, "reason"), r["reply"]["ms"]),
                egui::FontId::proportional(12.5),
                p.quiet,
                1,
            );
            if response
                .on_hover_text(field(rep, "text").chars().take(250).collect::<String>())
                .clicked()
            {
                if r["question"].is_string() {
                    target = Some(Work::Turn(format!("#{}", r["id"])));
                } else {
                    target = Some(Work::Task(task.to_owned(), 4));
                }
            }
        }
        target
    }
    pub(super) fn routing_map(&self, ui: &mut Ui, p: Paint) -> Option<String> {
        let mut pick = None;
        let jobs = items(&self.runtime, "jobs");
        let recent = items(&self.admin.value, "receipts");
        let mut seen = std::collections::BTreeSet::new();
        let rows = jobs
            .iter()
            .map(|j| field(j, "task_id"))
            .chain(recent.iter().map(|r| field(r, "task")));
        ui.add_space(12.);
        ui.horizontal_wrapped(|ui| {
            ui.label(title("Task progress", 19.));
        });
        for id in rows
            .filter(|id| self.board.all.contains_key(*id) && seen.insert(*id))
            .take(12)
        {
            let Some(task) = self.board.all.get(id) else {
                continue;
            };
            let job = jobs.iter().find(|j| j["task_id"] == id);
            let name = field(&task.data, "title");
            let chain = job
                .map(|j| &j["id"])
                .or_else(|| recent.iter().find(|r| r["task"] == id).map(|r| &r["run"]));
            let turns = recent.iter().filter(|r| Some(&r["run"]) == chain);
            if !self.focus.is_empty()
                && !turns.clone().any(|r| r["actor"] == self.focus)
                && job.is_none_or(|j| j["agent"] != self.focus)
            {
                continue;
            }
            let area = block(ui, 70.);
            let response = hit(ui, area, name, ("route", id));
            let g = ui.painter().with_clip_rect(area);
            g.rect_filled(
                area,
                12.,
                if response.hovered() {
                    p.layer()
                } else {
                    p.surface()
                },
            );
            let end = area.right() - 14.;
            let y = area.center().y;
            let w = area.width();
            let lane = p.stages[task.lane];
            let at = area.left() + 16.;
            let status = job.map(|j| field(j, "state")).unwrap_or(match task.lane {
                3 => "Your review",
                4 => "Done",
                _ => "History",
            });
            text_rect(
                &g,
                rect(at, y - 22., (w * 0.42 - 24.).max(55.), 22.),
                name,
                bold(15.),
                p.ink,
                1,
            );
            label(&g, at, y + 11., status, bold(13.), lane);
            let width = (w * 0.55).max(1.);
            let cap = (width / 72.).floor().clamp(1., 6.) as usize;
            let active = job.is_some();
            let n = turns
                .clone()
                .count()
                .saturating_add(usize::from(active))
                .min(cap)
                .max(1);
            let stride = (width / n as f32).min(112.);
            let mut x = end - (n as f32 - 0.5) * stride;
            let mut node = |actor: &str, stage: &str, open: bool| {
                let look = self.crew.look(actor);
                let c = look.hue(p.light);
                let spot = egui::pos2(x, y - 8.);
                if x <= end - stride {
                    g.line_segment(
                        [
                            spot + egui::vec2(19., 0.),
                            spot + egui::vec2(stride - 19., 0.),
                        ],
                        (1.5, alpha(c, 140)),
                    );
                }
                if open {
                    g.circle_stroke(spot, 19., (2., c));
                }
                look.draw(&g, self.cast.frame(0), spot, 34.);
                center(
                    &g,
                    x,
                    y + 20.,
                    stage,
                    bold(12.),
                    if open { c } else { p.quiet },
                );
                x += stride;
            };
            let take = cap - usize::from(active);
            let skip = turns.clone().count().saturating_sub(take);
            for r in turns.rev().skip(skip) {
                node(
                    field(r, "actor"),
                    field(&r["reply"]["report"], "decision"),
                    false,
                );
            }
            if let Some(r) = job {
                node(field(r, "agent"), field(r, "phase"), true);
            }
            if response.clicked() {
                pick = Some(id.to_owned());
            }
        }

        pick
    }
}

#[test]
fn skills_follow_the_current_roster() {
    let mut desk = Desk::default();
    for (agents, expected) in [
        (json!({"a": {}, "codex": {}}), "codex"),
        (json!({"alice": {}}), "alice"),
        (json!({"alice": {}, "codex": {}}), "alice"),
        (json!({}), ""),
    ] {
        desk.select_skill_user(agents.as_object().unwrap());
        assert_eq!(desk.skill_user, expected);
    }
}
