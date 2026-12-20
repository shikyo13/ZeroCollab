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
#[derive(Clone, Copy)]
struct Placement {
    lane: usize,
    last: egui::Pos2,
    from: egui::Pos2,
    start: f64,
}

// Remember only visible cards. Reflow and scrolling within a lane stay immediate.
fn placement(ui: &egui::Ui, card: &Card, target: egui::Rect, list: bool) -> (egui::Rect, bool) {
    if list || ui.style().animation_time == 0. {
        return (target, false);
    }
    let now = ui.input(|i| i.time);
    let key = egui::Id::new(("column-transition", card.id()));
    let mut point = ui
        .ctx()
        .data_mut(|d| d.get_temp::<Placement>(key))
        .unwrap_or(Placement {
            lane: card.lane,
            last: target.min,
            from: target.min,
            start: f64::NEG_INFINITY,
        });
    if point.lane != card.lane {
        point.from = point.last;
        point.lane = card.lane;
        point.start = now;
    }
    let t = ((now - point.start) / 0.26).clamp(0., 1.) as f32;
    let moving = t < 1.;
    point.last = if moving {
        ui.ctx().request_repaint();
        point.from + (target.min - point.from) * (1. - (1. - t).powi(3))
    } else {
        target.min
    };
    ui.ctx().data_mut(|d| d.insert_temp(key, point));
    (egui::Rect::from_min_size(point.last, target.size()), moving)
}

fn card_height(card: &Card, list: bool) -> f32 {
    if list {
        70.
    } else if card.lane == 4 {
        44.
    } else if card.data["job"]["state"] == "running"
        && card.data["job"]["sealed"] != 1
        && card.data["job"]["sealed"] != true
    {
        158.
    } else {
        108.
    }
}
pub(super) fn task_row(
    ui: &mut egui::Ui,
    item: &Card,
    selected: bool,
    p: Paint,
    list: bool,
    crew: &crew::Crew,
) -> bool {
    let b = design::block(ui, card_height(item, list));
    if !ui.is_rect_visible(b) {
        return false;
    }
    let res = ui.interact(
        b,
        ui.make_persistent_id(("task", item.id())),
        Sense::click_and_drag(),
    );
    let t = &item.data;
    let name = field(t, "title");
    res.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, res.enabled(), name));
    if res.drag_started() {
        res.dnd_set_drag_payload(item.id().to_owned());
    }
    let (b, moving) = placement(ui, item, b, list);
    let g = if moving {
        ui.ctx()
            .layer_painter(egui::LayerId::new(egui::Order::Middle, res.id))
            .with_clip_rect(b)
    } else {
        ui.painter().with_clip_rect(b.intersect(ui.clip_rect()))
    };
    let owner = item.owner();
    let look = crew.look(owner);
    let color = if owner.is_empty() {
        p.quiet
    } else {
        look.hue(p.light)
    };
    let job = &t["job"];
    let active = job["state"] == "running";
    let sealed = job["sealed"] == 1 || job["sealed"] == true;
    let x = b.left() + 12.;
    let y = b.top();
    let ink = p.ink;
    let live = active && !sealed;
    let focus = res.has_focus() || selected;
    let border = if focus {
        ink
    } else if active {
        color
    } else if res.hovered() {
        p.quiet
    } else {
        p.line
    };
    let fill = if selected || res.hovered() {
        p.layer()
    } else {
        p.surface()
    };
    let q = b.shrink(1.);
    g.rect(
        q,
        9.,
        fill,
        (if active || focus { 1.6 } else { 1. }, border),
        egui::StrokeKind::Inside,
    );
    let font = egui::FontId::proportional;
    let done = item.lane == 4 && !list;
    let wide = list && q.width() > 355.;
    let muted = if done { p.quiet } else { ink };
    let right = q.right() - 12.;
    let a = if wide {
        right - 112.
    } else if done {
        right - 13.
    } else {
        x + 10.
    };
    let ay = if wide || done {
        q.center().y
    } else {
        q.bottom() - 18.
    };
    let center = egui::pos2(a, ay);
    if owner.is_empty() {
        g.circle_stroke(center, 9., (1., p.line));
        design::center(&g, a, ay, "+", font(13.), p.quiet);
    } else {
        look.draw(&g, p.face, center, 24.);
        if active {
            let t = ui.input(|i| i.time) as f32;
            let beat = if ui.style().animation_time == 0. {
                0.
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(66));
                (t * 3.).sin()
            };
            g.circle_stroke(center, 12.2 + beat, (1.4, color));
        }
    }
    if !done {
        let label = if owner.is_empty() {
            "Unassigned".to_owned()
        } else {
            dashboard::sentence(owner)
        };
        design::text_rect(
            &g,
            design::rect(a + 17., ay - 9., right - a - 15., 20.),
            &label,
            design::bold(13.),
            color,
            1,
        );
    }
    let end = if wide || done { a - 23. } else { right };
    let priority = if !done && item.priority <= 2 {
        format!("P{}   ", item.priority)
    } else {
        String::new()
    };
    let width = end - x;
    design::text_rect(
        &g,
        design::rect(
            x,
            y + if done { 13. } else { 10. },
            width,
            if list || done { 21. } else { 39. },
        ),
        &format!("{priority}{name}"),
        design::bold(if done { 13.5 } else { 14.5 }),
        muted,
        if list || done { 1 } else { 2 },
    );
    if !done && (!list || wide) {
        let draft = if live { field(job, "draft") } else { "" };
        let reason = field(job, "reason");
        let hint = if sealed {
            "Sealed review"
        } else if job["scope_warning"].is_string() {
            "Check delegation"
        } else if active {
            if !draft.is_empty() {
                draft
            } else if !reason.is_empty() {
                reason
            } else {
                "Working"
            }
        } else if matches!(
            field(job, "state"),
            "failed" | "blocked" | "interrupted" | "budget"
        ) {
            reason
        } else if item.lane == 3 {
            if t["approved"].is_string() {
                "Accepted"
            } else {
                "Ready for review"
            }
        } else if job["state"] == "queued" {
            if reason.starts_with("Retry") || reason == "Waiting for assignments" {
                reason
            } else {
                "Queued"
            }
        } else if item.lane == 2 && field(t, "next_action").is_empty() {
            field(t, "details")
        } else if !items(t, "depends_on").is_empty() {
            "Has prerequisites"
        } else if !field(t, "next_action").is_empty() {
            field(t, "next_action")
        } else {
            field(t, "details")
        };
        let tint = if job["state"] == "failed" {
            p.stages[2]
        } else {
            p.quiet
        };
        let rows = if live && !list { 2 } else { 1 };
        design::text_rect(
            &g,
            design::rect(
                x,
                y + if list { 38. } else { 51. },
                width,
                rows as f32 * 18.,
            ),
            hint,
            font(13.),
            tint,
            rows,
        );
        if live && !list {
            let tool = field(job, "tool");
            let detail = if tool.is_empty() {
                field(job, "phase").to_owned()
            } else {
                tool.replace('_', " ")
            };
            g.hline(x..=right, y + 94., (1., p.line));
            design::text_rect(
                &g,
                design::rect(x, y + 102., width, 19.),
                &detail,
                egui::FontId::monospace(12.),
                color,
                1,
            );
        }
    }
    if res.dragged()
        && let Some(at) = ui.input(|i| i.pointer.interact_pos())
    {
        let preview = egui::Rect::from_center_size(at, egui::vec2(b.width().min(240.), 54.));
        let g = ui
            .ctx()
            .layer_painter(egui::LayerId::new(egui::Order::Tooltip, res.id));
        g.rect(
            preview,
            8.,
            p.layer(),
            (1.4, color),
            egui::StrokeKind::Inside,
        );
        design::text_rect(&g, preview.shrink(9.), name, design::bold(14.), ink, 2);
    }
    let clicked = res.clicked();
    res.on_hover_ui(|ui| {
        ui.strong(name);
        if !sealed && let Some(text) = job["draft"].as_str() {
            ui.label(text);
        }
        if !field(t, "details").is_empty() && !active {
            ui.label(field(t, "details"));
        }
    });
    clicked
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
    pub(super) fn board_view(&mut self, ui: &mut egui::Ui, p: Paint) {
        let compact = ui.available_width() < 866.;
        let narrow = ui.available_width() < 535.;
        if self.native {
            egui::TopBottomPanel::bottom("board-goal")
                .frame(
                    Frame::new()
                        .fill(p.base)
                        .inner_margin(Margin::symmetric(0, 6)),
                )
                .resizable(false)
                .show_inside(ui, |ui| {
                    self.goal_input(ui, p, true);
                });
        }
        ui.horizontal_wrapped(|ui| {
            if !narrow {
                ui.label(design::title("Board", 23.));
                ui.add_space(10.);
            }
            let width = (ui.available_width() - 335.).clamp(110., 300.);
            let edit = ui
                .add(
                    TextEdit::singleline(&mut self.filter)
                        .hint_text("Filter tasks")
                        .desired_width(width),
                )
                .on_hover_text("Task, owner or path    Ctrl F");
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
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if text_button(
                    ui,
                    "+  New task",
                    true,
                    p,
                    self.available() && self.note.is_empty(),
                ) {
                    self.new_task();
                }
                if ui
                    .button(if self.list { "Columns" } else { "List" })
                    .clicked()
                {
                    self.list = !self.list;
                }
                if !narrow
                    && !self.list
                    && ui
                        .selectable_label(self.following, "Follow")
                        .on_hover_text("Follow active cards")
                        .clicked()
                {
                    self.following = !self.following;
                    self.followed.clear();
                }
            });
        });
        ui.add_space(4.);
        if !self.native {
            self.band(ui, p);
        }
        self.run_banner(ui, p);
        if self.list {
            self.views.controls(ui, &self.board, &self.filter);
        }
        let mut clicked = None;
        let mut dropped = None;
        let mut restore_card = None;
        let heading = |ui: &mut egui::Ui, i: usize, n: usize, name: &str| {
            use super::design::*;
            let r = block(ui, 37.);
            let g = ui.painter();
            let y = r.center().y;
            let c = p.stages[i];
            g.circle_filled(egui::pos2(r.left() + 10., y), 4., c);
            label(g, r.left() + 23., y, name, bold(15.), p.ink);
            center(g, r.right() - 17., y, n, bold(13.), p.quiet);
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
        } else {
            let follow = if self.following {
                items(&self.runtime, "runs").first().and_then(|j| {
                    let id = field(j, "task_id");
                    let stamp = format!("{}:{}:{}", id, field(j, "id"), j["step"]);
                    if !id.is_empty() && stamp != self.followed {
                        Some((id.to_owned(), stamp))
                    } else {
                        None
                    }
                })
            } else {
                None
            };
            if let Some((id, stamp)) = &follow
                && let Some(c) = self.board.all.get(id)
            {
                self.lane = c.lane;
                self.followed = stamp.clone();
            }
            if compact {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().button_padding.x = 6.;
                    for (i, name) in TITLES.iter().enumerate() {
                        let s = format!("{name}  {}", self.board.lanes[i].len());
                        let tab =
                            ui.selectable_value(&mut self.lane, i, T::new(s).color(p.stages[i]));
                        if let Some(id) = tab.dnd_release_payload::<String>() {
                            dropped = Some((id.to_string(), i));
                        }
                    }
                });
            }
            let height = ui.available_height();
            let mut create = false;
            let can_create = self.available();
            ui.columns(if compact { 1 } else { 5 }, |cols| {
                for (j, cell) in cols.iter_mut().enumerate() {
                    let i = if compact { self.lane } else { j };
                    let lane = &self.board.lanes[i];
                    let zone = egui::Rect::from_min_size(
                        cell.cursor().min,
                        Vec2::new(cell.available_width(), height.max(1.)),
                    );
                    cell.set_clip_rect(cell.clip_rect().intersect(zone));
                    cell.set_max_height(height.max(1.));
                    let hit = cell.interact(zone, cell.id().with(("drop", i)), Sense::hover());
                    let over = hit.dnd_hover_payload::<String>().is_some();
                    if let Some(id) = hit.dnd_release_payload::<String>() {
                        dropped = Some((id.to_string(), i));
                    }
                    let g = cell.painter();
                    g.rect_filled(
                        zone,
                        10.,
                        if over {
                            design::alpha(p.stages[i], 36)
                        } else {
                            design::alpha(p.ink, if p.light { 10 } else { 6 })
                        },
                    );
                    if over {
                        g.rect_stroke(zone, 10., (1., p.stages[i]), egui::StrokeKind::Inside);
                    }
                    Frame::new()
                        .inner_margin(Margin::symmetric(6, 3))
                        .show(cell, |ui| {
                            ui.set_width(ui.available_width());
                            if !compact {
                                heading(ui, i, lane.len(), TITLES[i]);
                            }
                            if i == 4 && !items(&self.settings, "archived_tasks").is_empty() {
                                ui.menu_button("Archived", |ui| {
                                    ScrollArea::vertical().show(ui, |ui| {
                                        for task in items(&self.settings, "archived_tasks") {
                                            if ui
                                                .button(format!(
                                                    "Restore   {}",
                                                    field(task, "title")
                                                ))
                                                .clicked()
                                            {
                                                restore_card = Some(task["id"].clone());
                                                ui.close();
                                            }
                                        }
                                    });
                                });
                            }
                            if i == 4 && !lane.is_empty() {
                                let name = if self.show_done {
                                    "Collapse"
                                } else {
                                    "Show completed"
                                };
                                ui.horizontal(|ui| {
                                    if ui.small_button(name).clicked() {
                                        self.show_done = !self.show_done;
                                    }
                                });
                                if !self.show_done {
                                    return;
                                }
                            }
                            if lane.is_empty() {
                                if i == 0 && self.filter.is_empty() {
                                    if ui
                                        .add_enabled(
                                            can_create,
                                            Button::new("+  Add task")
                                                .min_size(Vec2::new(ui.available_width(), 42.)),
                                        )
                                        .clicked()
                                    {
                                        create = true;
                                    }
                                } else if !self.filter.is_empty() {
                                    ui.weak("No matches");
                                }
                                return;
                            }
                            ScrollArea::vertical()
                                .id_salt(("lane", i))
                                .max_height((zone.bottom() - ui.cursor().top() - 4.).max(1.))
                                .auto_shrink([false, false])
                                .show_viewport(ui, |ui, view| {
                                    let gap = ui.spacing().item_spacing.y;
                                    let top = ui.cursor().min;
                                    let width = ui.available_width();
                                    let mut y = 0.;
                                    for c in lane {
                                        let h = card_height(c, false);
                                        let target =
                                            follow.as_ref().is_some_and(|(id, _)| id == c.id());
                                        if target || y + h >= view.top() && y <= view.bottom() {
                                            let rect = egui::Rect::from_min_size(
                                                top + Vec2::new(0., y),
                                                Vec2::new(width, h),
                                            );
                                            if target {
                                                ui.scroll_to_rect(rect, Some(Align::Center));
                                            }
                                            ui.scope_builder(
                                                egui::UiBuilder::new().max_rect(rect),
                                                |ui| {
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
                                                },
                                            );
                                        }
                                        y += h + gap;
                                    }
                                    ui.set_min_height(y);
                                });
                        });
                }
            });
            if create {
                self.new_task();
            }
        }
        if let Some(id) = restore_card {
            self.control("restore_card", "", json!({"task_id":id}));
        }
        if let Some(id) = clicked {
            self.open_task(&id, 4);
        }
        if !self.creating
            && self.note.is_empty()
            && let Some(c) = self.board.all.get(&self.selected)
        {
            let shift = ui.input_mut(|i| {
                if i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft) {
                    -1
                } else if i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowRight) {
                    1
                } else {
                    0
                }
            });
            if shift != 0 {
                dropped = Some((
                    self.selected.clone(),
                    c.lane.saturating_add_signed(shift).min(4),
                ));
            }
        }
        if let Some((id, i)) = dropped
            && let Some(c) = self.board.all.get(&id).cloned()
            && c.lane != i
        {
            self.lane = i;
            if self.native
                && c.data["edit"].is_null()
                && self.note.is_empty()
                && c.data["job"]["state"] != "running"
            {
                self.control("move_card", "", json!({"task_id":id,"status":LANES[i]}));
            } else if c.lane == 4
                || c.lane == 3 && !(i == 4 && c.data["approved"].is_string())
                || i == 3
                || i == 4 && !c.data["approved"].is_string()
                || i == 1 && c.owner().is_empty()
                || !self.note.is_empty()
            {
                self.open_task(&id, 4);
            } else {
                self.change(json!({"action":"update","task_id":id,"status":LANES[i],"update":format!("Moved to {}",TITLES[i])}));
            }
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
                if self.native && t["job"].is_null() && t["edit"].is_null() && matches!(c.lane,0|1|2) && c.owner()!="team" && self.note.is_empty() && ui.small_button("Edit").clicked(){
                    let joined=|k:&str|items(t,k).iter().filter_map(V::as_str).collect::<Vec<_>>().join(", ");
                    self.draft=Draft{
                        editing:Some(t.clone()),title:field(t,"title").to_owned(),details:field(t,"details").to_owned(),
                        owner:c.owner().to_owned(),paths:joined("paths"),area:joined("labels"),depends:joined("depends_on"),
                        step:field(t,"next_action").to_owned(),priority:Some(c.priority as u8)
                    };
                    self.new_task();
                }
            });
            }
            if !field(t,"execution_state").is_empty(){ui.label(field(t,"execution_state").replace('_'," "));}
            let recorded=!items(&self.inspected,"turns").is_empty();
if self.tab==4 && ui.button(if recorded{"View run"}else{"Activity"}).clicked(){self.tab=6;}
if self.native{
    if let Some(draft)=t["job"]["draft"].as_str(){ui.colored_label(p.focus,draft);}
    if let Some(warning)=t["job"]["scope_warning"].as_str(){ui.colored_label(p.stages[2],warning);}
    if let Some(state)=t["job"]["state"].as_str(){
        ui.horizontal_wrapped(|ui|{
            if matches!(state,"running"|"queued"){
                if text_button(ui,"Pause task",false,p,self.available()){self.control("pause_task","",json!({"task_id":c.id()}));}
            }else{
                if text_button(ui,if state=="interrupted"{"Resume"}else{"Retry"},true,p,self.available()){self.control("retry","",json!({"task_id":c.id(),"run":true}));}
                if text_button(ui,"Cancel run",false,p,self.available()){self.control("drop_job","",json!({"task_id":c.id()}));}
            }
        });
    }
}
            let expanded_review=self.native&&c.lane==3&&c.owner()!="team"&&ui.ctx().content_rect().width()>=1030.;
            let brief=field(t,"details");
            if !brief.is_empty(){
                ui.add_space(4.);
                if let Some((index,_))=brief.char_indices().nth(170){
                    let head=&brief[..index];
                    ui.label(format!("{}…",&brief[..head.rfind(char::is_whitespace).unwrap_or(index)]));
                    ui.collapsing("More",|ui|ui.label(brief));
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
egui::CollapsingHeader::new(if active_team{"Team run"}else{"Team options"}).default_open(active_team).show(ui,|ui|{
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
ui.label("Paired Rust lab");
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

                            if text_button(ui,"Rust lab",false,p,ready&&self.runtime["link"]["used"].is_null()){self.lab_project=Some(String::new());}
                        }else{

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

                if text_button(ui,"Inspect file change",true,p,self.available() && !self.files.dirty()){
                    self.change(json!({"action":"files","op":"review","task_id":c.id()}));
                }
                return;
            }
            if self.native && !active_team && t["edit"].is_null() && self.note.is_empty() && t["job"]["state"]!="running"{
                ui.horizontal_wrapped(|ui|{
                    if c.lane==4{
                        if ui.button("Reopen").clicked(){self.control("move_card","",json!({"task_id":c.id(),"status":"open"}));}
                        if ui.button("Archive").clicked(){self.control("archive_card","",json!({"task_id":c.id()}));}
                    }else{
                        ui.menu_button("Move to",|ui|{
                            for (i,stage) in TITLES.iter().enumerate(){
                                if i!=c.lane && ui.button(*stage).clicked(){
                                    self.control("move_card","",json!({"task_id":c.id(),"status":LANES[i]}));
                                    ui.close();
                                }
                            }
                        });
                    }
                });
            }
            if c.lane!=4 && !active_team{
                let reviewing=(!self.hosted||self.native) && c.lane==3;
                let recipient=field(t,"recipient");
                if reviewing {
                    ui.strong("Submitted evidence");
                    if let Some(body)=t["evidence"].as_str(){
                        if expanded_review{

                            ui.small(format!("Submission   {}",field(t,"submitted").chars().take(12).collect::<String>()));
                        }else if recorded{

                            ui.collapsing("Full submission",|ui|ui.label(body));
                        }else{ui.label(body);}
                    }
                    else if t["submitted"].is_null(){ui.label("Manual review");}else{ui.colored_label(p.stages[2],"The original evidence is missing or changed. Review is unavailable.");}
                    ui.separator();
                }
                let current_digest=if reviewing {field(t,"submitted")} else {""};
                if self.note.is_empty() && self.review_digest!=current_digest {current_digest.clone_into(&mut self.review_digest);}
                let stale=self.review_digest!=current_digest;
                if stale {ui.colored_label(p.stages[2],"This task changed. Copy or discard the old note before continuing.");}
                let active=self.available() && (!reviewing || t["evidence"].is_string()) && !stale;
                let caption=if reviewing{"Review decision"}else if t["job"].is_object(){"New direction"}else{"Add a note"};
                let entry=ui.add_enabled(active||stale,TextEdit::multiline(&mut self.note).hint_text(caption).desired_rows(2).desired_width(f32::INFINITY));
                entry.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::TextEdit,entry.enabled(),caption));
                let note=!self.note.trim().is_empty();

                ui.horizontal_wrapped(|ui|{
                    if note&&ui.small_button("Discard note").clicked(){self.note.clear();return;}
                    if self.native && t["job"].is_object() && text_button(ui,"Steer",true,p,active&&note){
                        self.control("steer_task","",json!({"task_id":c.id(),"text":self.note}));return;
                    }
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
                        if !self.native || note {for (i,label) in [(0,"Reopen"),(1,"Work"),(2,"Block")]{
                            if c.lane!=i&&text_button(ui,label,false,p,active&&(i!=1||!c.owner().is_empty())){command=Some(json!({"action":"update","status":LANES[i]}));}
                        }}
                    }
                    if let Some(mut data)=command{
                        data["task_id"]=json!(c.id());
                        if data.get("update").is_none(){data["update"]=json!(self.note);}
                        self.change(data);
                    }
                });
                if self.hosted && !reviewing && c.owner()!="team" {
                    if self.native && c.lane != 2 && !c.owner().is_empty() && t["job"].is_null() {
                        ui.horizontal_wrapped(|ui|{
                            if let Some(path)=self.settings["repository"].as_str().filter(|s|!s.is_empty()) && text_button(ui,"Run in project",true,p,active&&!note){
                                self.change(json!({"action":"update","start":true,"task_id":c.id(),"folder":path,"run":true}));
                            }
                            for (k,direct) in [("Delegate and review",false),("Ask once",true)] {
                            if text_button(ui,k,!direct,p,active&&!note){ self.change(json!({"action":"update","start":true,"run":true,"direct":direct,"task_id":c.id()})); }
                        }});
                    }
                    self.assignment(ui,p,t);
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
            if self.native{self.exception(ui,p,c.id());}
            let events=if self.hosted{items(t,"updates")}else{&self.trail};
            if events.is_empty()||expanded_review{return;}
            ui.separator();egui::CollapsingHeader::new("Task history").default_open(false).show(ui,|ui|{for entry in events{
                let (actor,body)=if self.hosted{(field(entry,"by"),field(entry,"text"))}else{(field(entry,"actor"),field(entry,"body"))};
                ui.colored_label(p.quiet,format!("{actor}   {}",field(entry,"kind")));
                ui.label(body);
            }});
        });
    }

    pub(super) fn compose(&mut self, ctx: &egui::Context, p: Paint) {
        let active = self.available() && self.modal_project == self.board.project;
        let mut open = true;
        let editing = self.draft.editing.is_some();
        let caption = if editing { "Edit task" } else { "New task" };
        egui::Window::new(caption).title_bar(false).collapsible(false).resizable(false).default_width(512.).anchor(egui::Align2::CENTER_CENTER,Vec2::ZERO).show(ctx,|ui|{
ui.label(design::title(caption,22.));
            egui::ScrollArea::vertical().id_salt(("task_fields",editing)).max_height((ctx.content_rect().height()-160.).max(96.)).auto_shrink([false,true]).show(ui,|ui|{
            ui.add_enabled_ui(active,|ui|{
                if !editing{let starts=[("Blank",""),("Research","State a testable claim, find contrary evidence and cite primary sources."),("Development","Reproduce the issue, implement the change and report the tests."),("Creative","Sketch two directions, compare tradeoffs and develop the stronger one.")];
                let standard=starts.iter().any(|(_,s)|*s==self.draft.step);
                ui.horizontal_wrapped(|ui|{
                    for (key,s) in starts{
                        if ui.add_enabled(standard,egui::Button::selectable(s==self.draft.step,key)).on_disabled_hover_text("Clear the custom next action to use a starter.").clicked(){self.draft.step=s.to_owned();}
                    }
                });
                }
                line(ui,"Title",&mut self.draft.title,"A concrete deliverable");
                let details=ui.label("Details");
                ui.add(TextEdit::multiline(&mut self.draft.details).desired_rows(4).desired_width(f32::INFINITY).hint_text("Describe the goal and the evidence you want back.")).labelled_by(details.id);
                if self.native{
ui.horizontal_wrapped(|ui|{
    ui.label("Owner");
    ui.selectable_value(&mut self.draft.owner,String::new(),"Unassigned");
    for (key,m) in self.runtime["agents"].as_object().into_iter().flatten(){
        if m["archived"]!=true{ui.selectable_value(&mut self.draft.owner,key.clone(),key);}
    }
});
}else{line(ui,"Owner",&mut self.draft.owner,"Optional handle");}
                line(ui,"Next action",&mut self.draft.step,"First step");
                ui.horizontal_wrapped(|ui|{
                    ui.label("Priority");
                    let value=self.draft.priority.get_or_insert(3);
                    for level in 1..=5{
                        ui.selectable_value(value,level,format!("P{level}"));
                    }

                });
                ui.collapsing("Files and prerequisites",|ui|{
                    if self.native{line(ui,"Areas",&mut self.draft.area,"Research, UX, Runtime");}
                    line(ui,"Reserved paths",&mut self.draft.paths,"Comma-separated, relative to the project");
                    line(ui,"Prerequisites",&mut self.draft.depends,"Comma-separated task IDs");
                });
            });
            if !self.error.is_empty(){ui.colored_label(p.stages[2],&self.error);}
            });
            ui.separator();
            ui.horizontal_wrapped(|ui|{
                let ready=active&&!self.draft.title.trim().is_empty();
                let run=!editing&&self.native&&!self.draft.owner.is_empty()&&text_button(ui,"Create and run",true,p,ready);
                if text_button(ui,if editing{"Save changes"}else{"Create task"},editing||self.draft.owner.is_empty()||!self.native,p,ready)||run{
                    let d=&self.draft;
                    let mut data=json!({"action":"create","start":run,"run":run,"folder":self.settings["repository"].as_str().filter(|s|run && !s.is_empty()),"title":d.title,"owner":d.owner,"details":d.details,
                        "priority":d.priority.unwrap_or(3),"labels":split(&d.area),"paths":split(&d.paths),"depends_on":split(&d.depends),"next_action":d.step});
                    if let Some(t)=&d.editing{
                        data["action"]=json!("update");
                        data["task_id"]=t["id"].clone();
                        data["edited_at"]=t["updated"].clone();
                        for key in ["owner","title","details","next_action","priority","labels","paths","depends_on"]{
                            if data[key]==t[key]{data.as_object_mut().unwrap().remove(key);}
                        }
                    }
                    self.change(data);
                }
                if ui.add_enabled(!self.pending,Button::new("Discard")).clicked(){open=false;}
            });
        });
        if !self.pending && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if editing {
                open = false;
            } else {
                self.creating = false;
            }
        }
        if !open {
            self.creating = false;
            self.draft = Draft::default();
        }
    }
}
