use super::*;
use crate::board::{Card, LANES, TITLES};
use egui::{Label, ScrollArea, Sense, TextEdit};

fn split(line: &str) -> Vec<&str> {
    line.split([',', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}
pub(super) fn secondary(ui: &mut egui::Ui, label: &str, ink: C) {
    ui.add(Label::new(T::new(label).color(ink)).truncate())
        .on_hover_text(label);
}
fn text_button(ui: &mut egui::Ui, label: &str, primary: bool, p: Paint, active: bool) -> bool {
    let b = if primary {
        Button::new(T::new(label).strong().color(C::from_rgb(14, 26, 28))).fill(
            if p.focus.g() > 140 {
                p.focus
            } else {
                C::from_rgb(109, 219, 193)
            },
        )
    } else {
        Button::new(label)
    };
    ui.add_enabled(active, b).clicked()
}
fn line(ui: &mut egui::Ui, name: &str, entry: &mut String, hint: &str) {
    let label = ui.label(T::new(name).strong());
    ui.add(
        TextEdit::singleline(entry)
            .desired_width(f32::INFINITY)
            .hint_text(hint),
    )
    .labelled_by(label.id);
}
pub(super) fn task_row(
    ui: &mut egui::Ui,
    item: &Card,
    selected: bool,
    p: Paint,
    list: bool,
    crew: &crew::Crew,
) -> bool {
    use super::design::*;
    use egui::{FontId, StrokeKind, pos2, vec2};
    let b = block(ui, if list { 70. } else { 163. });
    if !ui.is_rect_visible(b) {
        return false;
    }
    let task = &item.data;
    let heading = field(task, "title");
    let res = hit(ui, b, heading, ("task", item.id()));
    let g = ui.painter().with_clip_rect(b);
    let c = p.stages[item.lane];
    let fill = if selected || res.hovered() {
        p.layer()
    } else {
        p.surface()
    };
    let q = b.shrink(1.);
    g.rect(
        q,
        12.,
        fill,
        (1., if selected || res.hovered() { c } else { p.line }),
        StrokeKind::Inside,
    );
    let x = b.left() + 16.;
    let y = b.top();
    let font = FontId::proportional;
    let owner = item.owner();
    let look = crew.look(owner);
    let exec = if task["leased"] == true {
        "Leased".to_owned()
    } else {
        field(task, "execution_state").replace('_', " ")
    };
    let detail = [
        field(task, "review_summary"),
        field(&task["job"], "reason"),
        field(task, "next_action"),
        field(task, "details"),
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .unwrap_or("");
    let priority = if item.priority == 1 {
        p.stages[2]
    } else {
        p.quiet
    };
    let mid = y + if list { 35. } else { 22. };
    for i in 0..3 {
        let h = 5. + 4. * i as f32;
        g.rect_filled(
            rect(x + 5. * i as f32, mid + 6. - h, 3.3, h),
            1.,
            if (i + item.priority) < 5 {
                priority
            } else {
                p.line
            },
        );
    }
    label(
        &g,
        x + 21.,
        mid,
        format!("P{}", item.priority),
        bold(12.),
        priority,
    );
    let short = &item.id()[item
        .id()
        .ceil_char_boundary(item.id().len().saturating_sub(7))..];
    if !list {
        right(
            &g,
            b.right() - 16.,
            mid,
            format!("#{short}"),
            FontId::monospace(11.5),
            p.quiet,
        );
    }
    let note = if exec.is_empty() { detail } else { &exec };
    let left = if list { x + 63. } else { x };
    let width = b.width() - if list { 251. } else { 32. };
    text_rect(
        &g,
        rect(
            left,
            y + if list { 11. } else { 40. },
            width,
            if list { 22. } else { 44. },
        ),
        heading,
        bold(16.),
        p.ink,
        if list { 1 } else { 2 },
    );
    text_rect(
        &g,
        rect(left, y + if list { 38. } else { 88. }, width, 21.),
        note,
        font(13.5),
        if exec.is_empty() { p.quiet } else { c },
        1,
    );
    if !list {
        g.hline(x..=b.right() - 16., y + 117., (1., p.line));
    }
    let ax = if list { b.right() - 144. } else { x };
    let ay = if list { mid } else { y + 139. };
    let pt = pos2(ax + 13., ay);
    let mut tx = ax + 35.;
    if owner == "team" {
        for j in 0..3 {
            let point = pt + vec2(j as f32 * 21., 0.);
            g.circle_filled(point, 15., fill);
            portrait(&g, p.face, point, 29., j);
        }
        tx += 41.;
    } else if !owner.is_empty() {
        look.draw(&g, p.face, pt, 30.);
    } else {
        g.circle_filled(pt, 12., p.layer());
        center(
            &g,
            pt.x,
            pt.y,
            owner.chars().next().unwrap_or('+').to_ascii_uppercase(),
            bold(13.),
            p.quiet,
        );
    }
    let name = if owner.is_empty() {
        "Unassigned".into()
    } else {
        dashboard::sentence(owner)
    };
    text_rect(
        &g,
        rect(tx, ay - 10., b.right() - tx - 35., 22.),
        &name,
        bold(13.5),
        if !matches!(owner, "team" | "") {
            look.hue(p.light)
        } else {
            p.quiet
        },
        1,
    );
    if list || b.width() > 181. {
        icon(
            &g,
            pos2(b.right() - 23., ay),
            ">",
            if res.hovered() { c } else { p.quiet },
            15.,
        );
    }
    res.on_hover_text(heading).clicked()
}
impl Studio {
    fn run_banner(&mut self, ui: &mut egui::Ui, p: Paint) {
        use super::design::*;
        use egui::{FontId, pos2, vec2};
        if self.hosted || ui.available_height() < 450. || !self.filter.is_empty() {
            return;
        }
        let run = self.latest.clone();
        let Some(t) = items(&run, "turns").last() else {
            return;
        };
        let Some(card) = self.board.all.get(field(&run, "id")) else {
            return;
        };
        let r = block(ui, 93.);
        let g = ui.painter().with_clip_rect(r);
        panel(&g, r, p);
        for i in 0..3 {
            let pt = r.left_center() + vec2(47. + i as f32 * 42., if i == 1 { -5. } else { 4. });
            glow(&g, pt, 44., p.crew(i), 46);
            portrait(&g, p.face, pt, 53., i);
        }
        let x = r.left() + 181.;
        let y = r.center().y;
        let info = if let Some((total, failed)) = dashboard::stats(&t["summary"]) {
            format!(
                "{} turns    ·    {} of {} passed",
                t["step"],
                total - failed,
                total
            )
        } else {
            format!("{} turns", t["step"])
        };
        let room = r.width() - if r.width() > 590. { 354. } else { 202. };
        text_rect(
            &g,
            rect(x, y - 24., room, 25.),
            field(&card.data, "title"),
            bold(18.),
            p.ink,
            1,
        );
        text_rect(
            &g,
            rect(x, y + 5., room, 22.),
            &info,
            FontId::proportional(14.),
            p.high(),
            1,
        );
        if r.width() > 590.
            && action(
                ui,
                rect(r.right() - 154., y - 18., 131., 36.),
                "View run",
                "Live",
                p,
                false,
            )
        {
            self.page = Page::Live;
            self.turn = None;
        }
        if hit(
            ui,
            egui::Rect::from_min_max(r.min, pos2(x + room, r.bottom())),
            "Open last run",
            "banner",
        )
        .clicked()
        {
            self.open_task(field(&run, "id"), 0);
        }
        ui.add_space(11.);
    }
    fn board_welcome(&mut self, ui: &mut egui::Ui, p: Paint) {
        use super::design::*;
        let people = self.runtime["agents"].as_object();
        let n = people.map_or(0, |m| m.len().min(5));
        let waiting = items(&self.runtime, "jobs")
            .iter()
            .filter(|j| j["chat"] == 1)
            .count();
        let recent = items(&self.admin.value, "receipts")
            .iter()
            .any(|r| r["question"].is_string());
        Frame::new()
            .fill(p.surface())
            .corner_radius(18.)
            .stroke((1., p.line))
            .inner_margin(22)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    if let Some(m) = people.filter(|_| n > 0) {
                        let r = block(ui, 94.);
                        let g = ui.painter().with_clip_rect(r);
                        let gap = (r.width() / n as f32).min(65.);
                        let mid = (n - 1) as f32 * 0.5;
                        for (i, key) in m.keys().take(n).enumerate() {
                            let look = self.crew.look(key);
                            let at = r.center()
                                + egui::vec2(
                                    (i as f32 - mid) * gap,
                                    if i % 2 == 0 { 3. } else { -4. },
                                );
                            glow(&g, at, gap * 0.8, look.hue(p.light), 40);
                            look.draw(&g, self.cast.frame(0), at, gap * 1.08);
                        }
                    }
                    ui.label(title("No tasks yet", 23.));
                    ui.colored_label(
                        p.quiet,
                        "Create a task here or choose Draft task on a message in Chat.",
                    );
                    ui.add_space(10.);
                    if text_button(ui, "Open chat", true, p, true) {
                        self.page = Page::Chat;
                    }
                    if waiting > 0 {
                        if ui
                            .button(format!("Pending replies   ·   {waiting}"))
                            .clicked()
                        {
                            self.page = Page::Rooms;
                            self.admin.tab = 4;
                        }
                    } else if recent && ui.link("View past replies").clicked() {
                        self.page = Page::Rooms;
                        self.admin.tab = 10;
                        self.desk.filter.clear();
                    }
                });
            });
        ui.add_space(18.);
    }
    pub(super) fn board_view(&mut self, ui: &mut egui::Ui, p: Paint) {
        let total = self.board.all.len();
        let compact = ui.available_width() < 960.;
        let occupied = self.board.lanes.iter().filter(|q| !q.is_empty()).count();
        let fit_possible = self.native && !compact && (1..=3).contains(&occupied);
        ui.horizontal(|ui| {
            ui.label(design::title("Tasks", 25.));
            ui.label(T::new(format!("{total}")).size(19.).color(p.quiet));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if text_button(
                    ui,
                    "+  New task",
                    true,
                    p,
                    self.available() && self.note.is_empty(),
                ) {
                    self.modal_project = self.board.project.clone();
                    self.creating = true;
                }
                if ui
                    .selectable_label(self.list, if self.list { "Columns" } else { "List" })
                    .clicked()
                {
                    self.list = !self.list;
                }
                if fit_possible
                    && !self.list
                    && ui
                        .button(if self.all_lanes {
                            "Fit lanes"
                        } else {
                            "All lanes"
                        })
                        .on_hover_text("Switch between populated lanes and the whole workflow")
                        .clicked()
                {
                    self.all_lanes = !self.all_lanes;
                }
                let w = (ui.available_width() - 125.).clamp(100., 315.);
                let edit = ui.add(
                    TextEdit::singleline(&mut self.filter)
                        .hint_text("Task, owner or path")
                        .desired_width(w),
                );
                let edit = edit.labelled_by(ui.small("Filter tasks").id);
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
                    edit.request_focus();
                }
                if edit.changed() {
                    self.board.set_filter(&self.filter);
                }
                if !self.filter.is_empty() && ui.small_button("Clear").clicked() {
                    self.filter.clear();
                    self.board.set_filter("");
                }
            });
        });
        ui.add_space(8.);
        self.band(ui, p);
        self.run_banner(ui, p);
        if self.native
            && total == 0
            && self.connected
            && self.filter.is_empty()
            && self.selected.is_empty()
        {
            if ui.available_height() > 340. {
                self.board_welcome(ui, p);
            } else {
                ui.label("No tasks yet");
                if ui.button("Open chat").clicked() {
                    self.page = Page::Chat;
                }
            }
            return;
        }
        if self.list {
            self.views.controls(ui, &self.board, &self.filter);
        }
        let fitted = fit_possible && !self.all_lanes;
        let mut clicked = None;
        let heading = |ui: &mut egui::Ui, i: usize, n: usize, name: &str| {
            use super::design::*;
            let r = block(ui, 44.);
            let g = ui.painter();
            let y = r.center().y;
            let c = p.stages[i];
            g.circle_filled(egui::pos2(r.left() + 10., y), 5., c);
            label(g, r.left() + 25., y, name, bold(16.), p.ink);
            g.rect_filled(rect(r.right() - 36., y - 11., 31., 22.), 7., alpha(c, 29));
            center(g, r.right() - 20., y, n, bold(13.), c);
        };
        if self.list {
            ScrollArea::vertical().id_salt("task-list").show(ui, |ui| {
                for (name, lane) in &self.views.sections {
                    if lane.is_empty() {
                        continue;
                    }
                    let i = lane[0].lane;
                    let title = if self.views.group == 1 {
                        name.split_once("  ").map_or(name.as_str(), |(_, s)| s)
                    } else {
                        name.as_str()
                    };
                    heading(ui, i, lane.len(), title);
                    let height = 70. + ui.spacing().item_spacing.y;
                    let (r, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), height * lane.len() as f32),
                        Sense::hover(),
                    );
                    let first =
                        ((ui.clip_rect().top() - r.top()) / height).floor().max(0.) as usize;
                    let last = (((ui.clip_rect().bottom() - r.top()) / height)
                        .ceil()
                        .max(0.) as usize)
                        .min(lane.len());
                    if first < last {
                        let mut rect = r;
                        rect.min.y += first as f32 * height;
                        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                            for c in &lane[first..last] {
                                if task_row(ui, c, self.selected == c.id(), p, true, &self.crew) {
                                    clicked = Some(c.id().to_owned());
                                }
                            }
                        });
                    }
                }
                if self.views.count == 0 {
                    ui.colored_label(p.quiet, "No matching tasks");
                }
            });
        } else if fitted && occupied == 1 {
            if let Some((i, lane)) = self
                .board
                .lanes
                .iter()
                .enumerate()
                .find(|(_, lane)| !lane.is_empty())
            {
                heading(ui, i, lane.len(), TITLES[i]);
                let columns = (ui.available_width() / 305.).floor().clamp(1., 5.) as usize;
                ScrollArea::vertical()
                    .id_salt(("cards", i, columns))
                    .auto_shrink([false, false])
                    .show_rows(ui, 163., lane.len().div_ceil(columns), |ui, range| {
                        for row in range {
                            ui.columns(columns, |cells| {
                                for (col, cell) in cells.iter_mut().enumerate() {
                                    if let Some(card) = lane.get(row * columns + col)
                                        && task_row(
                                            cell,
                                            card,
                                            self.selected == card.id(),
                                            p,
                                            false,
                                            &self.crew,
                                        )
                                    {
                                        clicked = Some(card.id().to_owned());
                                    }
                                }
                            });
                        }
                    });
            }
        } else {
            if compact {
                ui.horizontal_wrapped(|ui| {
                    for (i, title) in TITLES.iter().enumerate() {
                        let text = format!("{}  {}", title, self.board.lanes[i].len());
                        ui.selectable_value(&mut self.lane, i, T::new(text).color(p.stages[i]));
                    }
                });
            }
            let mut used = (0..5).filter(|&idx| !self.board.lanes[idx].is_empty());
            ui.columns(
                if compact {
                    1
                } else if fitted {
                    occupied
                } else {
                    5
                },
                |cols| {
                    for (j, ui) in cols.iter_mut().enumerate() {
                        let i = if compact {
                            self.lane
                        } else if fitted {
                            let Some(index) = used.next() else { break };
                            index
                        } else {
                            j
                        };
                        let lane = &self.board.lanes[i];
                        if !compact {
                            heading(ui, i, lane.len(), TITLES[i]);
                        }
                        if lane.is_empty() {
                            ui.add_space(1.);
                            if i == 0 && total == 0 && self.connected && !self.native {
                                ui.label("Create a task to open the board.");
                            } else if i == 0 && !self.filter.is_empty() {
                                ui.colored_label(p.quiet, "No matches");
                            } else {
                                let r = design::block(ui, 65.);
                                let g = ui.painter();
                                g.rect_stroke(
                                    r.shrink(2.),
                                    11.,
                                    (1., p.line),
                                    egui::StrokeKind::Inside,
                                );
                                design::center(
                                    g,
                                    r.center().x,
                                    r.center().y,
                                    "No tasks",
                                    egui::FontId::proportional(13.),
                                    p.quiet,
                                );
                            }
                            continue;
                        }
                        ScrollArea::vertical()
                            .id_salt(("lane", i))
                            .auto_shrink([false, false])
                            .show_rows(ui, 163., lane.len(), |ui, range| {
                                for n in range {
                                    let c = &lane[n];
                                    if task_row(
                                        ui,
                                        c,
                                        self.selected == c.id(),
                                        p,
                                        false,
                                        &self.crew,
                                    ) {
                                        clicked = Some(c.id().to_owned());
                                    }
                                }
                            });
                    }
                },
            );
        }
        if let Some(id) = clicked {
            self.select(&id);
        }
    }

    pub(super) fn details(&mut self, ui: &mut egui::Ui, p: Paint) {
        ui.horizontal(|ui| {
            if ui.button("Back").clicked() {
                self.select("");
            }
            ui.label(
                T::new(format!("#{}", self.selected))
                    .monospace()
                    .color(p.quiet),
            );
        });
        let Some(c) = self.board.all.get(&self.selected).cloned() else {
            if !self.note.is_empty() {
                ui.text_edit_multiline(&mut self.note);
            }
            return;
        };
        let t = &c.data;
        ScrollArea::vertical().id_salt(("task",c.id())).show(ui,|ui|{
            if self.native && c.lane==3{
                ui.label(design::title(if t["approved"].is_string(){"Approved"}else{"Your decision"},22.));
                if items(&self.inspected,"turns").is_empty()||ui.ctx().content_rect().width()<1030.{
                    ui.label(design::title(field(t,"title"),17.));
                }
                if !t["approved"].is_string(){ui.colored_label(p.stages[3],"Waiting for your review");}
            }else{
            ui.label(design::title(field(t,"title"),21.));
            ui.horizontal_wrapped(|ui|{
                ui.colored_label(p.stages[c.lane],TITLES[c.lane]);
                ui.label(if c.owner().is_empty(){"Unassigned"}else{c.owner()});
                ui.label(T::new(format!("P{}",c.priority)).monospace().color(p.quiet));
            });
            }
            if !field(t,"execution_state").is_empty(){ui.label(field(t,"execution_state").replace('_'," "));}
            let recorded=!items(&self.inspected,"turns").is_empty();
            if recorded && self.tab==4 && ui.button("View run details").clicked(){self.tab=6;}
            let expanded_review=self.native&&c.lane==3&&c.owner()!="team"&&ui.ctx().content_rect().width()>=1030.;
            let brief=field(t,"details");
            if !brief.is_empty(){
                ui.strong("What the team was asked to do");
                if let Some((index,_))=brief.char_indices().nth(170){
                    let head=&brief[..index];
                    ui.label(format!("{}…",&brief[..head.rfind(char::is_whitespace).unwrap_or(index)]));
                    ui.collapsing("Full task brief",|ui|ui.label(brief));
                }else{ui.label(brief);}
            }
            if !expanded_review&&!field(t,"next_action").is_empty(){ui.add_space(5.);ui.strong("Next action");ui.label(field(t,"next_action"));}
            if !items(t,"depends_on").is_empty(){
                ui.strong("Prerequisites");
                for id in items(t,"depends_on").iter().filter_map(V::as_str){
                    let label=self.board.all.get(id).map(|it|field(&it.data,"title")).unwrap_or(id);
                    if ui.link(label).clicked(){self.select(id);}
                }
            }
            if !items(t,"paths").is_empty(){ui.strong("Reserved paths");for path in items(t,"paths"){ui.monospace(path.as_str().unwrap_or(""));}}
            for review in self.board.reviews.values().filter(|v|v["task_id"]==c.id()){
                ui.separator();ui.strong(format!("Review by {}  ·  {}",field(review,"reviewer"),field(review,"status")));
                ui.label(field(review,"findings"));
            }
            ui.separator();
            let active_team=(!self.hosted||self.native) && c.lane==1 && c.owner()=="team";
            if (!self.hosted||self.native) && (active_team || (matches!(c.lane,0|2) && (c.owner().is_empty()||c.owner()=="team") && field(t,"recipient").is_empty())) {
                ui.add_space(4.);
                Frame::new().fill(p.base).corner_radius(8).inner_margin(12).show(ui,|ui|{
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui|{
                        for k in design::IDS{handoff::emblem(ui,p,&self.crew,k,32.);}
                        ui.label(design::title("Team run",16.));
                    });
                    ui.small("Astra 6.3   /   Neon 4   /   Opus 5.5");
                    if active_team {
                        if self.team["id"]==c.id(){
                            ui.label(field(&self.team,"phase"));
                            if let Some(key)=self.team["pair"].as_str(){
                                ui.label("Enter this code on the signed-in Hyper-V host within 5 minutes.");
                                ui.small("In the host’s ZeroCollab installation folder, run the pairing script with a PowerShell Direct session to this VM.");
                                ui.monospace(".\\Connect-ZeroCollabTeam.ps1 -Session $guest");
                                ui.monospace(key);
                                if ui.small_button("Copy code").clicked(){ui.ctx().copy_text(key.into());}
                            }else if self.team["paired"]==true {ui.small("Paired worker");}
                        }else{ui.label("Claimed in another window or interrupted. Stop to release.");}
                        if text_button(ui,"Stop team",false,p,self.available()){
                            self.change(json!({"action":"team_stop","task_id":c.id()}));
                        }
                    }else{
                        let ready=self.available() && self.team.is_null() && self.note.is_empty() && !self.board.paused;
                        let entry=if self.native{V::Null}else{self.attach_note(ui,p)};
                        if let Some(project)=&mut self.lab_project {
                            ui.label("Rust lab  ·  Six turns at High in a paired Windows VM");
                            ui.small("Shares this brief, solution.rs, cases.json and test feedback. Compiles Rust to Wasm here. Keeps holdout.json private. Writes a separate candidate for review.");
                            if let Some(base) = std::env::var_os("LOCALAPPDATA") {
                                ui.monospace(crate::data_root(base).join("Labs").display().to_string());
                            }
                            let caption=ui.strong("Lab project");
                            ui.add(TextEdit::singleline(project).hint_text("Folder name").desired_width(f32::INFINITY)).labelled_by(caption.id);
                            let name=project.trim().to_owned();
                            ui.horizontal_wrapped(|ui|{
                                if text_button(ui,"Pair Rust lab",true,p,ready&&!name.is_empty()){
                                    self.change(json!({"action":"team_start","task_id":c.id(),"paired":true,"project":name,"entry":entry}));
                                }
                                if ui.button("Discussion only").clicked(){self.lab_project=None;}
                            });
                        }else if self.native{
                            ui.small("Six turns in a paired Rust lab use this brief and lab files. Project pins stay out of lab runs.");
                            if text_button(ui,"Rust lab",false,p,ready&&self.runtime["link"]["used"].is_null()){self.lab_project=Some(String::new());}
                        }else{
                            ui.label("Share the title, details and next action with the team. You review the result.");
                            ui.small("Discussion  ·  4–6 turns on this computer or a paired host.");
                            ui.add_space(4.);
                            ui.horizontal_wrapped(|ui|{
                                for (label,paired) in [("Run team",false),("Pair worker",true)]{
                                    if (!paired||cfg!(windows))&&text_button(ui,label,!paired,p,ready){
                                        self.change(json!({"action":"team_start","task_id":c.id(),"paired":paired,"entry":entry}));
                                    }
                                }
                                if cfg!(windows)&&text_button(ui,"Rust lab",false,p,ready){self.lab_project=Some(String::new());}
                            });
                        }
                    }
                });
                if c.lane==2 && let Some(ev)=self.trail.first(){ui.colored_label(p.stages[2],field(ev,"body"));}
                ui.separator();
            }
            if self.native && t["edit"].is_object() && matches!(c.lane,3|4){
                ui.strong(field(&t["edit"],"path"));
                ui.small("Compare the exact files and inspect the peer review before creating a branch.");
                if text_button(ui,"Inspect file change",true,p,self.available() && !self.files.dirty()){
                    self.change(json!({"action":"files","op":"review","task_id":c.id()}));
                }
                return;
            }
            if c.lane!=4 && !active_team{
                let reviewing=(!self.hosted||self.native) && c.lane==3;
                let recipient=field(t,"recipient");
                if reviewing {
                    ui.strong("Submitted evidence");
                    if let Some(body)=t["evidence"].as_str(){
                        if expanded_review{
                            ui.label("Check the deliverable and the review in the main pane. Record your decision here.");
                            ui.small(format!("Submission   {}",field(t,"submitted").chars().take(12).collect::<String>()));
                        }else if recorded{
                            ui.small("Review the checks in the lab report. You can open the complete submission below.");
                            ui.collapsing("Full submission",|ui|ui.label(body));
                        }else{ui.label(body);}
                    }
                    else{ui.colored_label(p.stages[2],"The original evidence is missing or changed. Review is unavailable.");}
                    ui.separator();
                }
                let current_digest=if reviewing {field(t,"submitted")} else {""};
                if self.note.is_empty() && self.review_digest!=current_digest {current_digest.clone_into(&mut self.review_digest);}
                let stale=self.review_digest!=current_digest;
                if stale {ui.colored_label(p.stages[2],"This task changed. Copy or discard the old note before continuing.");}
                let active=self.available() && (!reviewing || t["evidence"].is_string()) && !stale;
                let caption = ui.strong(if reviewing && !t["approved"].is_string() {"Review decision"} else {"Task note"});
                ui.add_enabled(active||stale,TextEdit::multiline(&mut self.note).hint_text(if reviewing{"Explain your decision or describe the change you need"}else{"Add a note or record evidence"}).desired_rows(3).desired_width(f32::INFINITY)).labelled_by(caption.id);
                let note=!self.note.trim().is_empty();
                if reviewing && !t["approved"].is_string(){ui.small("Add a note to enable the review buttons.");}
                ui.horizontal_wrapped(|ui|{
                    if note&&ui.small_button("Discard note").clicked(){self.note.clear();return;}
                    let mut command=None;
                    if self.hosted&&!self.native {
                        if text_button(ui,"Save note",false,p,active&&note){command=Some(json!({"action":"update"}));}
                        if !c.owner().is_empty()&&text_button(ui,"Start owner",true,p,active&&self.runtime["paused"]==false){
                            command=Some(json!({"action":"update","start":true}));
                        }
                    }else if self.native&&!recipient.is_empty(){ui.label(format!("Waiting for @{recipient} to accept"));}else if !recipient.is_empty(){
                        ui.label(format!("Offered to {recipient}"));
                        if text_button(ui,"Accept handoff",true,p,active&&!note){
                            command=Some(json!({"action":"accept","owner":recipient}));
                        }
                        if text_button(ui,"Withdraw",false,p,active&&!note){
                            command=Some(json!({"action":"update","owner":c.owner(),"update":"Handoff withdrawn"}));
                        }
                    }else if c.lane==3{
                        if t["approved"].is_string(){
                            if text_button(ui,"Mark done",true,p,active){command=Some(json!({"action":"update","status":"done"}));}
                        }else{
                            for (action,name) in [("approve",if self.native{"Approve result"}else{"Accept evidence"}),("revise","Request changes")]{
                                if text_button(ui,name,action=="approve",p,active&&note){
                                    command=Some(json!({"action":action,"digest":t["submitted"],"reviewer":"user"}));
                                }
                            }
                        }
                    }else{
                        if note&&text_button(ui,"Save note",false,p,active){command=Some(json!({"action":"update"}));}
                        if c.lane==1&&text_button(ui,"Submit for review",true,p,active&&note){
                            command=Some(json!({"action":"submit","reviewer":"user"}));
                        }
                        for (i,label) in [(0,"Reopen"),(1,"Work"),(2,"Block")]{
                            if c.lane!=i&&text_button(ui,label,false,p,active&&(i!=1||!c.owner().is_empty())){command=Some(json!({"action":"update","status":LANES[i]}));}
                        }
                    }
                    if let Some(mut data)=command{
                        data["task_id"]=json!(c.id());
                        if data.get("update").is_none(){data["update"]=json!(self.note);}
                        self.change(data);
                    }
                });
                if self.hosted && !reviewing && c.owner()!="team" {
                    self.assignment(ui,p,t);
                    if self.native && c.lane != 2 && !c.owner().is_empty() && t["job"].is_null() {
                        ui.horizontal_wrapped(|ui|{ for (k,direct) in [("Delegate and review",false),("Ask once",true)] {
                            if text_button(ui,k,!direct,p,active&&!note){ self.change(json!({"action":"update","start":true,"direct":direct,"task_id":c.id()})); }
                        }});
                    }
                }
                if !self.hosted && c.lane!=3 && recipient.is_empty(){
                    let assign=c.owner().is_empty();
                    let owner=ui.label("New owner");
                    ui.horizontal_wrapped(|ui|{
                        ui.add_enabled(active,TextEdit::singleline(&mut self.new_owner).desired_width(135.).hint_text("Handle")).labelled_by(owner.id);
                        let ready=active&&!self.new_owner.trim().is_empty()&&!note&&!self.new_owner.trim().eq_ignore_ascii_case(c.owner());
                        if text_button(ui,if assign {"Assign"}else{"Offer handoff"},false,p,ready){
                            self.change(json!({"action":if assign {"update"}else{"delegate"},"owner":self.new_owner,"task_id":c.id()}));
                        }
                    });
                }
            }
            let events=if self.hosted{items(t,"updates")}else{&self.trail};
            if events.is_empty()||expanded_review{return;}
            ui.separator();egui::CollapsingHeader::new("Task history").default_open(!recorded).show(ui,|ui|{for entry in events{
                let (actor,body)=if self.hosted{(field(entry,"by"),field(entry,"text"))}else{(field(entry,"actor"),field(entry,"body"))};
                ui.colored_label(p.quiet,format!("{actor}   {}",field(entry,"kind")));
                ui.label(body);
            }});
        });
    }

    pub(super) fn compose(&mut self, ctx: &egui::Context, p: Paint) {
        let active = self.available() && self.modal_project == self.board.project;
        let mut open = true;
        egui::Window::new("New task").title_bar(false).collapsible(false).resizable(true).default_width(512.).max_height((ctx.content_rect().height()-70.).max(180.)).vscroll(true).anchor(egui::Align2::CENTER_CENTER,Vec2::ZERO).show(ctx,|ui|{
            use design::{block,label,bold,glow,portrait};
            let r=block(ui,82.);
            let g=ui.painter().with_clip_rect(r);
            g.rect_filled(r,12.,p.base);
            label(&g,r.left()+18.,r.top()+27.,"New task",bold(23.),p.ink);
            label(&g,r.left()+18.,r.top()+56.,"Define a result and its first step",egui::FontId::proportional(14.),p.quiet);
            if r.width()>388. {
                for i in [0,2,1]{
                    let point=r.right_center()+egui::vec2(-93.+(i as f32-1.)*49.,if i==1{-5.}else{6.});
                    glow(&g,point,54.,p.crew(i),55);
                    portrait(&g,self.cast.frame(0),point,62.,i);
                }
            }
            ui.add_space(8.);
            ui.add_enabled_ui(active,|ui|{
                let starts=[("Blank",""),("Research","State a testable claim, find contrary evidence and cite primary sources."),("Development","Reproduce the issue, implement the change and report the tests."),("Creative","Sketch two directions, compare tradeoffs and develop the stronger one.")];
                let standard=starts.iter().any(|(_,s)|*s==self.draft.step);
                ui.horizontal_wrapped(|ui|{
                    for (key,s) in starts{
                        if ui.add_enabled(standard,egui::Button::selectable(s==self.draft.step,key)).on_disabled_hover_text("Clear the custom next action to use a starter.").clicked(){self.draft.step=s.to_owned();}
                    }
                });
                line(ui,"Title",&mut self.draft.title,"A concrete deliverable");
                let details=ui.label("Details");
                ui.add(TextEdit::multiline(&mut self.draft.details).desired_rows(4).desired_width(f32::INFINITY).hint_text("Describe the goal and the evidence you want back.")).labelled_by(details.id);
                line(ui,"Owner",&mut self.draft.owner,if self.hosted{"Optional handle"}else{"Leave empty to run a team or claim later"});
                line(ui,"Next action",&mut self.draft.step,"First step");
                ui.horizontal_wrapped(|ui|{
                    ui.label("Priority");
                    let value=self.draft.priority.get_or_insert(3);
                    for level in 1..=5{
                        ui.selectable_value(value,level,format!("P{level}"));
                    }
                    ui.small("P1 is highest");
                });
                ui.collapsing("Files and prerequisites",|ui|{
                    if self.native{line(ui,"Areas",&mut self.draft.area,"Research, UX, Runtime");}
                    line(ui,"Reserved paths",&mut self.draft.paths,"Comma-separated, relative to the project");
                    line(ui,"Prerequisites",&mut self.draft.depends,"Comma-separated task IDs");
                });
            });
            if !self.error.is_empty(){ui.colored_label(p.stages[2],&self.error);}
            ui.horizontal(|ui|{
                if text_button(ui,"Create task",true,p,active&&!self.draft.title.trim().is_empty()){
                    let d=&self.draft;
                    self.change(json!({"action":"create","title":d.title,"owner":d.owner,"details":d.details,
                        "priority":d.priority.unwrap_or(3),"labels":split(&d.area),"paths":split(&d.paths),"depends_on":split(&d.depends),"next_action":d.step}));
                }
                if ui.add_enabled(!self.pending,Button::new("Discard")).clicked(){open=false;}
            });
        });
        if !open {
            self.creating = false;
            self.draft = Draft::default();
        }
    }
}
