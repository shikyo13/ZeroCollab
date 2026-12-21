use super::*;
use egui::{Align2, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, pos2, vec2};
use std::time::Duration;
fn color(k: &str, p: Paint, crew: &crew::Crew) -> C {
    crew.look(k).hue(p.light)
}
fn labels(g: &Painter, at: Pos2, width: f32, s: &str, font: f32, c: C, rows: usize) {
    let mut job = egui::text::LayoutJob::simple(
        s[..s.floor_char_boundary(s.len().min(1200))].into(),
        FontId::proportional(font),
        c,
        width,
    );
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = false;
    let text = g.layout_job(job);
    g.galley(at, text, c);
}
fn tail(s: &str, n: usize) -> &str {
    if s.len() <= n {
        return s;
    }
    let rest = &s[s.ceil_char_boundary(s.len() - n)..];
    if let Some((_, recent)) = rest.rsplit_once(['.', '!', '?', '\n'])
        && recent.trim().len() > n / 3
    {
        return recent.trim_start();
    }
    rest.split_once(char::is_whitespace)
        .map_or(rest, |(_, recent)| recent.trim_start())
}
fn arc(g: &Painter, a: Pos2, b: Pos2, depth: f32, c: C, phase: f32) {
    let curve = |t: f32| a.lerp(b, t) + vec2(0., 4. * depth * t * (1. - t));
    let first = curve(0.);
    let last = curve(1.);
    if first.distance(last) < 10. {
        return;
    }
    g.add(Shape::line(
        (0..=42).map(|k| curve(k as f32 / 42.)).collect(),
        Stroke::new(1.5_f32, c.gamma_multiply(0.68)),
    ));
    let dir = (last - curve(0.95)).normalized();
    let side = vec2(dir.y, -dir.x);
    g.add(Shape::convex_polygon(
        vec![
            last,
            last - dir * 11. + side * 4.,
            last - dir * 11. - side * 4.,
        ],
        c,
        Stroke::NONE,
    ));
    if phase < 1. {
        for i in 0..9 {
            let t = phase - (i as f32) * 0.012;
            if t > 0. {
                g.circle_filled(
                    curve(t),
                    4.4 - i as f32 * 0.37,
                    c.gamma_multiply(1. - i as f32 * 0.1),
                );
            }
        }
    }
}
fn bubble(g: &Painter, rect: Rect, content: &str, title: &str, c: C, p: Paint, small: bool) {
    let x = if small {
        rect.left() + 22.
    } else {
        rect.center().x
    };
    let bottom = rect.bottom();
    let tip = pos2(x, bottom + 9.);
    let a = pos2(x - 9., bottom - 0.7);
    let b = pos2(x + 9., bottom - 0.7);
    let edge = Stroke::new(1.0_f32, c.gamma_multiply(0.65));
    g.rect(rect, 11., p.rail, edge, StrokeKind::Inside);
    g.add(Shape::convex_polygon(vec![a, tip, b], p.rail, Stroke::NONE));
    g.add(Shape::line(vec![a, tip, b], edge));
    let at = rect.min + vec2(13., 9.);
    labels(g, at, rect.width() - 24., title, 14., c, 1);
    labels(
        g,
        at + vec2(0., 22.),
        rect.width() - 24.,
        content,
        15.,
        p.ink,
        if small { 1 } else { 4 },
    );
}

impl Studio {
    pub(super) fn band(&mut self, ui: &mut egui::Ui, p: Paint) {
        if !self.hosted || self.runtime["paused"] == true || !self.connected {
            return;
        }
        let slots = (ui.available_width() / 308.).floor().clamp(1., 4.) as usize;
        let mut active = Vec::with_capacity(slots);
        for run in items(&self.runtime, "runs") {
            let id = field(run, "agent");
            if id.is_empty() {
                continue;
            }
            let Some(s) = self
                .live
                .speech
                .iter()
                .find(|s| s.run == field(run, "id") && s.draft)
            else {
                continue;
            };
            active.push((id, s));
            if active.len() == slots {
                break;
            }
        }
        if active.is_empty() {
            return;
        }
        let mut follow = None;
        ui.columns(active.len(), |cols| {
            for ((id, s), ui) in active.iter().zip(cols.iter_mut()) {
                let (rect, r) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 75.), Sense::click());
                let g = ui.painter();
                let c = color(id, p, &self.crew);
                self.crew
                    .look(id)
                    .draw(g, p.face, rect.left_center() + vec2(22., -5.), 45.);
                let body = if s.sealed {
                    "Sealed position"
                } else {
                    tail(&s.text, 115)
                };
                bubble(
                    g,
                    Rect::from_min_max(rect.min + vec2(50., 1.), rect.max - vec2(0., 12.)),
                    body,
                    &format!("{id}   ·   writing"),
                    c,
                    p,
                    true,
                );
                if r.on_hover_text("Follow this speaker in Live").clicked() {
                    follow = Some(id.to_string())
                }
            }
        });
        if let Some(name) = follow {
            self.focus = name;
            self.page = Page::Live;
            self.transcript = true;
        }
    }
    pub(super) fn stage(&mut self, ui: &mut egui::Ui, p: Paint) {
        let scene = self.still.as_ref().unwrap_or(&self.live);
        let mut people: Vec<_> = scene.people.values().collect();
        people.sort_by_key(|v| v["order"].as_u64().unwrap_or(u64::MAX));
        if people.is_empty() {
            ui.weak("No active team");
            return;
        }
        let now = ui.input(|i| i.time);
        let low = self.reduced || self.still.is_some() || !self.connected;
        let since = if self.preview {
            0.44
        } else {
            (now - self.link_time).max(0.) as f32
        };
        let moving = if low { 1.0 } else { (since / 1.15).min(1.) };
        let grid = if self.light {
            C::from_gray(244)
        } else {
            C::from_rgb(10, 16, 21)
        };
        let width = ui.available_width() - 7.;
        let max_cols = (width / 198.).floor().clamp(1., 5.) as usize;
        let cols = people.len().div_ceil(people.len().div_ceil(max_cols));
        let mut picked = None;
        let mut open_task = None;
        if self.native {
            ui.horizontal_wrapped(|ui| {
                if self.still.is_none() && !self.board.all.is_empty() {
                    let total = self.board.all.len();
                    let done = self.board.all.values().filter(|t| t.lane == 4).count();
                    ui.add(
                        egui::ProgressBar::new(done as f32 / total as f32)
                            .desired_width(142.)
                            .text(format!("{done} of {total} done"))
                            .fill(p.stages[4]),
                    );
                }
                if let Some(link) = scene.links.front() {
                    ui.weak("Last handoff");
                    let from = field(link, "from");
                    let to = field(link, "to");
                    ui.colored_label(color(from, p, &self.crew), format!("@{from}"));
                    let (track, _) = ui.allocate_exact_size(vec2(56., 17.), Sense::hover());
                    arc(
                        ui.painter(),
                        track.left_center(),
                        track.right_center(),
                        0.,
                        p.focus,
                        moving,
                    );
                    ui.colored_label(color(to, p, &self.crew), format!("@{to}"));
                    if let Some(task) = self.board.all.get(field(link, "task_id"))
                        && ui.link(field(&task.data, "title")).clicked()
                    {
                        open_task = Some(task.id().to_owned());
                    }
                }
            });
            ui.add_space(6.);
        }
        let mut transcript = false;
        let mut media = self.media.take();
        let mut enlarged = None;
        let nrows = people.len().div_ceil(cols);
        let available = ui.available_height();
        let rhythm = if low || self.preview { 0. } else { now as f32 };
        let mut animate = self.native && !scene.links.is_empty() && moving < 1.;
        egui::ScrollArea::vertical()
            .id_salt("stage")
            .show(ui, |ui| {
                for (line, group) in people.chunks(cols).enumerate() {
                    let span = width / group.len() as f32;
                    let has_image = group.iter().any(|v| {
                        v["artifact"]["url"].is_string()
                            && field(v, "activity") != "working on a team decision"
                    });
                    let height = if has_image {
                        (available - 12.).clamp(395., 470.)
                    } else if nrows == 1 {
                        351.
                    } else {
                        348.
                    };
                    let (frame, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                    if !ui.is_rect_visible(frame) {
                        continue;
                    }
                    let g = ui.painter().with_clip_rect(frame.intersect(ui.clip_rect()));
                    g.rect(
                        frame,
                        12.,
                        grid,
                        Stroke::new(1.0_f32, p.line),
                        StrokeKind::Inside,
                    );
                    for x in (16..(width - 6.) as usize).step_by(26) {
                        for y in (18..height as usize - 6).step_by(26) {
                            g.circle_filled(
                                frame.min + vec2(x as f32, y as f32),
                                0.9,
                                p.line.gamma_multiply(0.68),
                            );
                        }
                    }
                    let position = |k: usize| frame.min + vec2((k as f32 + 0.5) * span, 197.);
                    let index = |name: &str| group.iter().position(|a| field(a, "id") == name);
                    let mut arcs = 0_u64;
                    for (seq, link) in scene.links.iter().enumerate() {
                        let (Some(from), Some(to)) =
                            (index(field(link, "from")), index(field(link, "to")))
                        else {
                            continue;
                        };
                        if from == to {
                            continue;
                        }
                        let bit = 1_u64 << (from * 5 + to);
                        if arcs & bit != 0 {
                            continue;
                        }
                        arcs |= bit;
                        let a = position(from);
                        let b = position(to);
                        let sign = (b.x - a.x).signum();
                        let is_latest = seq == 0;
                        let hue = color(field(link, "from"), p, &self.crew);
                        let depth: f32 = if from.abs_diff(to) == 1 {
                            if sign > 0. { -30. } else { 30. }
                        } else {
                            100.
                        };
                        let z = if is_latest { moving } else { 1. };
                        let start = a + vec2(42. * sign, 0.);
                        let finish = b - vec2(42. * sign, 0.);
                        if depth.abs() < 80. {
                            arc(&g, start, finish, depth, hue, z);
                            let point = a.lerp(b, 0.5) + vec2(0., depth);
                            let kind = field(link, "kind").replace('_', " ");
                            let galley = g.layout_no_wrap(kind, FontId::proportional(13.5), hue);
                            let r = Rect::from_center_size(point, galley.size() + vec2(12., 6.));
                            g.rect_filled(r, 4., grid);
                            g.galley(r.min + vec2(6., 3.), galley, hue);
                            animate |= z < 1.;
                        }
                    }
                    for (i, who) in group.iter().enumerate() {
                        let id = field(who, "id");
                        let agent = field(who, "name");
                        let accent = color(id, p, &self.crew);
                        let mut pos = position(i);
                        let state = field(who, "state");
                        let running = self.connected && state == "working";
                        let active = running && !low;
                        let bob = if active {
                            (rhythm * 2.5 + i as f32 * 1.7).sin()
                        } else {
                            0.
                        };
                        pos.y += bob * 1.6;
                        animate |= active;
                        let task = self.board.all.get(field(who, "task_id"));
                        let target = if let Some(card) = task {
                            format!("Open task for @{id}: {}", field(&card.data, "title"))
                        } else {
                            format!("Focus @{id}")
                        };
                        let response = design::hit(
                            ui,
                            Rect::from_center_size(pos, vec2(82., 82.)),
                            &target,
                            ("seat", line, id),
                        )
                        .on_hover_text(&target);
                        if response.clicked() {
                            if let Some(card) = task {
                                open_task = Some(card.id().to_owned());
                            } else {
                                picked = Some(id.to_owned());
                            }
                        }
                        let focused = response.hovered() || self.focus == id;
                        let voice = scene.speech.iter().find(|s| s.agent == id);
                        let sealed = field(who, "activity") == "working on a team decision"
                            || voice.is_some_and(|s| s.sealed);
                        let current = self.native
                            && !sealed
                            && (running && !voice.is_some_and(|s| s.draft)
                                || !matches!(state, "working" | "idle"));
                        let speech = if current {
                            if running {
                                field(who, "activity")
                            } else {
                                field(who, "reason")
                            }
                        } else if sealed {
                            "Sealed until reveal"
                        } else if let Some(s) = voice {
                            if self.native {
                                &s.text[..s.text.floor_char_boundary(s.text.len().min(350))]
                            } else {
                                tail(&s.text, 250)
                            }
                        } else if !field(who, "reason").is_empty() {
                            field(who, "reason")
                        } else if !field(who, "activity").is_empty() {
                            field(who, "activity")
                        } else {
                            match state {
                                "idle" => "Last turn completed",
                                "stopped" => "Stopped",
                                "failed" => "Needs attention",
                                _ => "Waiting for activity",
                            }
                        };
                        let tw = (span - 23.).min(483.);
                        let bubble_rect =
                            Rect::from_center_size(pos2(pos.x, frame.top() + 74.), vec2(tw, 120.));
                        let headline = if current && !running {
                            state
                        } else if current {
                            "Current task"
                        } else if sealed {
                            "Sealed position"
                        } else if running && voice.is_some_and(|s| s.draft) {
                            "Writing"
                        } else if voice.is_some() {
                            "Last response"
                        } else {
                            "Status"
                        };
                        bubble(
                            &g,
                            bubble_rect,
                            speech,
                            &format!("{agent}    ·    {headline}"),
                            accent,
                            p,
                            false,
                        );
                        if ui
                            .interact(bubble_rect, ui.id().with(("say", line, id)), Sense::click())
                            .on_hover_text("Read the full response")
                            .clicked()
                        {
                            picked = Some(id.to_owned());
                            transcript = true;
                        }
                        g.circle_filled(pos, 37., grid);
                        g.circle_stroke(
                            pos,
                            35.,
                            Stroke::new(
                                if focused { 2.8_f32 } else { 1.5 },
                                if running || focused { accent } else { p.line },
                            ),
                        );
                        if active {
                            let phase = (rhythm * 0.55 + 0.3 * i as f32).fract();
                            g.circle_stroke(
                                pos,
                                36. + phase * 10.,
                                Stroke::new(1.6_f32, accent.gamma_multiply(0.6 * (1. - phase))),
                            );
                        }
                        let clip = if low {
                            0
                        } else if focused {
                            64 + (now * 24.) as usize % 32
                        } else if active {
                            32 + (now * 24.) as usize % 32
                        } else {
                            0
                        };
                        self.crew.look(id).draw(&g, self.cast.frame(clip), pos, 66.);
                        let mut status = state.replace('_', " ");
                        if !self.connected {
                            status = "offline".into();
                        }
                        let slot = frame.min + vec2(i as f32 * span + 12., 247.);
                        let info = if sealed {
                            "Private decision"
                        } else {
                            field(who, "task_title")
                        };
                        let title = if info.is_empty() && self.native {
                            field(who, "model")
                        } else if info.is_empty() {
                            agent
                        } else {
                            info
                        };
                        let a = if self.light { p.ink } else { accent };
                        let label = format!("@{id}    ·    {status}");
                        g.text(
                            pos2(pos.x, slot.y + 8.),
                            Align2::CENTER_CENTER,
                            label,
                            FontId::proportional(14.5),
                            a,
                        );
                        let excerpt = g.layout_job(egui::text::LayoutJob {
                            wrap: egui::text::TextWrapping::truncate_at_width(span - 34.),
                            ..egui::text::LayoutJob::simple_singleline(
                                title.into(),
                                FontId::proportional(16.),
                                p.ink,
                            )
                        });
                        g.galley(
                            pos2(pos.x - excerpt.size().x * 0.5, slot.y + 25.),
                            excerpt,
                            p.ink,
                        );
                        if let Some(card) = task
                            && design::hit(
                                ui,
                                Rect::from_min_size(slot, vec2(span - 24., 50.)),
                                title,
                                ("assignment", id),
                            )
                            .on_hover_text(&target)
                            .clicked()
                        {
                            open_task = Some(card.id().to_owned());
                        }
                        let artifact = &who["artifact"];
                        if !sealed
                            && !artifact.is_null()
                            && let Some(texture) = media.as_mut().and_then(|media| {
                                media.get(ui.ctx(), artifact, &self.board.project)
                            })
                        {
                            let size = texture.size_vec2();
                            let fit = ((height - 310.) / size.y)
                                .min((span - 32.) / size.x)
                                .min(1.);
                            let box_rect = Rect::from_center_size(
                                pos2(pos.x, frame.top() + 299. + size.y * fit * 0.5),
                                size * fit,
                            );
                            g.image(
                                texture.id(),
                                box_rect,
                                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                C::WHITE,
                            );
                            if ui
                                .interact(box_rect, ui.id().with(("proof", id)), Sense::click())
                                .on_hover_text("Enlarge preview")
                                .clicked()
                            {
                                enlarged = Some(texture);
                            }
                        } else {
                            let activity = if sealed {
                                "Content hidden"
                            } else {
                                field(who, "activity")
                            };
                            let act = if self.native && !running && info.is_empty() {
                                ""
                            } else if activity.is_empty() {
                                field(who, "reason")
                            } else {
                                activity
                            };
                            let mut job = egui::text::LayoutJob::simple(
                                act.into(),
                                FontId::proportional(14.5),
                                p.quiet,
                                span - 38.,
                            );
                            job.wrap.max_rows = 2;
                            job.halign = Align::Center;
                            let text = g.layout_job(job);
                            g.galley(pos2(pos.x, slot.y + 57.), text, p.quiet);
                        }
                    }
                }
                if self.native {
                    if self.still.is_none()
                        && let Some(task) = self.routing_map(ui, p)
                    {
                        open_task = Some(task);
                    }
                    return;
                }
                if !scene.links.is_empty() {
                    ui.add_space(5.);
                    ui.strong("Team exchanges");
                }
                for v in scene
                    .links
                    .iter()
                    .filter(|v| {
                        self.focus.is_empty() || v["from"] == self.focus || v["to"] == self.focus
                    })
                    .take(12)
                {
                    ui.horizontal_wrapped(|ui| {
                        let a = field(v, "from");
                        let b = field(v, "to");
                        ui.label(T::new(a).color(color(a, p, &self.crew)).strong());
                        let (r, _) = ui.allocate_exact_size(vec2(20., 16.), Sense::hover());
                        let start = r.left_center();
                        let end = r.right_center();
                        ui.painter().line_segment([start, end], (1.5, p.quiet));
                        ui.painter().add(Shape::line(
                            vec![end - vec2(5., -4.), end, end - vec2(5., 4.)],
                            Stroke::new(1.5_f32, p.quiet),
                        ));
                        ui.label(T::new(b).color(color(b, p, &self.crew)).strong());
                        ui.colored_label(p.quiet, field(v, "kind").replace('_', " "));
                        if v["kind"] != "decision_turn" {
                            ui.label(field(v, "task_title"));
                        }
                    });
                    if !field(v, "text").is_empty() {
                        ui.label(field(v, "text"));
                    }
                    ui.separator();
                }
            });
        if animate && !low && !self.preview {
            ui.ctx().request_repaint_after(Duration::from_millis(24));
        }
        self.media = media;
        if transcript {
            self.transcript = true;
        }
        if let Some(key) = open_task {
            self.open_task(&key, 0);
        }
        if let Some(name) = picked {
            if self.focus == name && !self.transcript {
                self.focus.clear()
            } else {
                self.focus = name
            }
        }
        if let Some(texture) = enlarged {
            self.zoom = Some(texture);
        }
    }
}
