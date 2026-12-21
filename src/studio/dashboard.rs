use super::{design::*, *};
use egui::{FontId, Painter, Rect, Shape, StrokeKind, Ui, pos2, vec2};
use std::f32::consts::TAU;
pub(super) fn stats(s: &V) -> Option<(u64, u64)> {
    Some((
        s["tested"].as_u64()? + s["private"].as_u64()?,
        s["failed"].as_u64()? + s["private_failed"].as_u64()?,
    ))
}
pub(super) fn sentence(t: &str) -> String {
    let mut chars = t.chars();
    chars.next().map_or_else(String::new, |c| {
        c.to_uppercase().collect::<String>() + chars.as_str()
    })
}
pub(super) fn action_name(r: &V) -> &'static str {
    match field(&r["report"], "verdict") {
        "reject" => "Requested changes",
        _ => match field(r, "verdict") {
            "edit" => "Updated code",
            "accept" if r["next"] == "review" => "Final review",
            "accept" => "Checked revision",
            "reject" => "Requested changes",
            _ if r["next"] == "review" => "Submitted for review",
            _ => "Sent a handoff",
        },
    }
}
fn beam(g: &Painter, a: egui::Pos2, b: egui::Pos2, c: C, phase: f32, travel: bool) {
    let pos = |t: f32| a + (b - a) * t + vec2(0., (t * TAU).sin() * 11.);
    let curve: Vec<_> = (0..=42).map(|i| pos(i as f32 / 42.)).collect();
    for (w, v) in [(9., 15), (4., 33), (1.45, 193)] {
        g.add(Shape::line(curve.clone(), (w, alpha(c, v))));
    }
    let at = pos(if travel { (phase * 0.67).fract() } else { 0.5 });
    glow(g, at, 10., c, 107);
    g.circle_filled(at, 2.35, C::WHITE);
}
fn sky(g: &Painter, r: Rect, phase: f32) {
    let mut base = egui::Mesh::default();
    for (pt, col) in [
        (r.left_top(), 0x222039),
        (r.right_top(), 0x272447),
        (r.right_bottom(), 0x15192e),
        (r.left_bottom(), 0x19182c),
    ] {
        base.colored_vertex(pt, rgb(col));
    }
    base.add_triangle(0, 1, 2);
    base.add_triangle(0, 2, 3);
    g.add(base);
    let h = r.height();
    for k in 0..128 {
        let frac = |salt: u32| ((k as u32 * salt + 17) % 997) as f32 / 997.;
        let x = r.left() + r.width() * (0.18 + 0.82 * frac(389));
        let y = r.top() + h * frac(659);
        let size = if k % 11 == 0 { 1.2 } else { 0.68 };
        g.circle_filled(
            pos2(x, y),
            size,
            alpha(rgb(0xd7d4ff), if k % 6 == 0 { 125 } else { 54 }),
        );
    }
    for l in 0..22 {
        let z = l as f32 / 21.;
        let color = if l < 11 { rgb(0x987fff) } else { rgb(0x687cef) };
        let mut wave = Vec::with_capacity(97);
        for k in 0..=96 {
            let u = k as f32 / 96.;
            let x = r.left() + u * r.width();
            let y = r.top()
                + h * (0.85 - (u * 4.0 + z * 0.7 + phase * 0.035).sin() * 0.10
                    + (u * 8.2 + z * 1.3 + phase * 0.052).sin() * u * 0.27
                    + z * 0.21
                    - 0.21 * u);
            wave.push(pos2(x, y));
        }
        g.add(Shape::line(wave, (0.85, alpha(color, 39))));
    }
}
impl Studio {
    pub(super) fn play_run(&mut self) {
        self.page = Page::Live;
        self.turn = Some(0);
        self.replay = Some(self.clock);
    }
    pub(super) fn constellation(
        &self,
        ui: &Ui,
        r: Rect,
        p: Paint,
        focus: &str,
        destination: &str,
        stage: bool,
    ) -> Option<usize> {
        let g = ui.painter().with_clip_rect(Rect::from_min_max(
            r.min
                - vec2(
                    if r.left() - ui.clip_rect().left() > 60. {
                        42.
                    } else {
                        0.
                    },
                    0.,
                ),
            r.max,
        ));
        let mut pick = None;
        let phase = if self.reduced { 0. } else { self.clock as f32 };
        let unit = (r.width() / 3.6).min(r.height() * if stage { 0.59 } else { 0.63 });
        let gap = (r.width() * 0.331).min(unit * 1.75);
        let at = |i: usize| {
            pos2(
                r.center().x + (i as f32 - 1.) * gap,
                r.center().y + if i == 1 { -unit * 0.153 } else { unit * 0.046 }
                    - if stage { 15. } else { 8. },
            )
        };
        let selected = id(focus);
        let to = id(destination);
        for k in [0, 2] {
            beam(&g, at(k), at(1), p.crew(k), phase, k == selected);
        }
        if selected < 3 && to < 3 && selected != to {
            beam(&g, at(selected), at(to), p.crew(selected), phase, true);
        }
        for i in 0..3 {
            let center_at = at(i);
            let c = if p.light {
                self.cast.looks[i].hue(false)
            } else {
                p.crew(i)
            };
            let active = selected == i;
            let target = Rect::from_center_size(center_at, vec2(unit * 1.09, unit * 1.2));
            let res = hit(
                ui,
                target,
                &format!("Inspect {}", NAMES[i]),
                ("portrait", i, stage),
            );
            let emphasis = res.hovered() || active;
            let amp = if emphasis { 1.06 } else { 1. };
            let size = unit * amp;
            let mut point = center_at;
            if !self.reduced {
                point.y += 2.5 * (phase * 1.5 + i as f32 * 2.).sin();
                if !self.preview
                    && g.clip_rect().is_positive()
                    && (res.hovered()
                        || self.replay.is_some()
                        || self.team["actor"].is_string()
                        || items(&self.runtime, "jobs")
                            .iter()
                            .any(|j| j["state"] == "running"))
                {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(40));
                }
            }
            glow(&g, point, unit * 0.88, c, if emphasis { 111 } else { 68 });
            for (gain, a) in [(0.535, 81), (0.586, 32)] {
                g.circle_stroke(
                    point,
                    unit * gain,
                    (1., alpha(c, if emphasis { a + 48 } else { a })),
                );
            }
            for orbit in [0., 2.6] {
                let theta = orbit + i as f32 * 1.77 + phase * 0.35;
                let cursor = point + Vec2::angled(theta) * unit * 0.586;
                g.circle_filled(cursor, if orbit == 0. { 2.2 } else { 1.5 }, alpha(c, 191));
            }
            let moment = phase * 24. + i as f32 * 37.;
            let clip = if self.reduced {
                0
            } else if res.hovered() || active && self.replay.is_some() {
                64 + (phase * 24.) as usize % 32
            } else if active && self.team["actor"] == focus {
                32 + (phase * 24.) as usize % 32
            } else {
                let v = moment as usize % 137;
                if v < 32 { v } else { 0 }
            };
            portrait(&g, self.cast.frame(clip), point, size, i);
            let y = center_at.y + unit * 0.56 + 14.;
            center(
                &g,
                point.x,
                y,
                NAMES[i],
                bold(if stage { 16. } else { 14. }),
                if emphasis { c } else { rgb(0xf5f3ff) },
            );
            let model = if self.native {
                field(
                    &self.runtime["agents"][IDS[i]]["controls"]["selected"],
                    "model",
                )
            } else {
                MODELS[i]
            };
            if stage && r.height() > 197. && !model.is_empty() {
                center(
                    &g,
                    point.x,
                    y + 19.,
                    model,
                    FontId::proportional(12.5),
                    rgb(0xbebbd9),
                );
            }
            if res
                .on_hover_text(if model.is_empty() {
                    NAMES[i].to_owned()
                } else {
                    format!("{}   ·   {}", NAMES[i], model)
                })
                .clicked()
            {
                pick = Some(i)
            }
        }
        pick
    }

    pub(super) fn hero(&mut self, ui: &mut Ui, p: Paint, stage: bool, run: &V) {
        let turns = items(run, "turns");
        let mut which = self.turn.unwrap_or_else(|| turns.len().saturating_sub(1));
        if let Some(epoch) = self.replay {
            let i = ((self.clock - epoch) / 2.9) as usize;
            if i >= turns.len() {
                self.replay = None;
            } else {
                which = i;
                self.turn = Some(i);
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(45));
            }
        }
        let row = turns.get(which).unwrap_or(&V::Null);
        let key = field(run, "id");
        let title_text = self
            .board
            .all
            .get(key)
            .map(|c| sentence(field(&c.data, "title")))
            .unwrap_or_else(|| "Your team is ready".into());
        let active = self.team["id"] == key && !key.is_empty();
        let task = self.board.all.get(key);
        let lab = run["initial"].is_object() || (active && self.team["lab"] == true);
        let done = task.is_some_and(|c| c.lane == 4);
        let review = task.is_some_and(|c| c.lane == 3);
        let narrow = ui.available_width() < 800.;
        let h = if narrow {
            349.
        } else if stage {
            249.
        } else {
            233.
        };
        let r = block(ui, h);
        let g = ui.painter().with_clip_rect(r);
        let origin = r.min;
        let x = origin.x + if narrow { 20. } else { 29. };
        let y = origin.y;
        g.rect_filled(r, 18., rgb(0x1e1c32));
        sky(
            &g,
            r.shrink(1.),
            if self.reduced { 0. } else { self.clock as f32 },
        );
        let area = if narrow {
            rect(r.left() + 4., y + 139., r.width() - 8., 203.)
        } else {
            rect(
                r.left() + r.width() * 0.457,
                y + 3.,
                r.width() * 0.535,
                h - 6.,
            )
        };
        let max = if narrow {
            r.width() - 40.
        } else {
            area.left() - x - 3.
        };
        let cue = if active && self.turn.is_none() {
            field(&self.team, "actor")
        } else if stage {
            field(row, "actor")
        } else {
            ""
        };
        let destination = if stage { field(row, "next") } else { "" };
        let select = self.constellation(ui, area, p, cue, destination, stage);
        let status = if self.replay.is_some() {
            "REPLAY"
        } else if stage && self.turn.is_some() {
            "HISTORY"
        } else if active {
            "LIVE"
        } else if done {
            "COMPLETE"
        } else if review {
            "IN REVIEW"
        } else if task.is_some_and(|c| c.lane == 2) {
            "BLOCKED"
        } else if turns.is_empty() {
            "TEAM"
        } else {
            "LAST RUN"
        };
        let accent = if active || done {
            rgb(0x65ecc8)
        } else {
            rgb(0xc4b0ff)
        };
        let by = y + if narrow { 22. } else { 34. };
        g.circle_filled(pos2(x + 4., by), 3.9, accent);
        label(&g, x + 17., by, status, bold(12.), accent);
        let off = if status.len() > 7 { 101. } else { 79. };
        line(
            &g,
            pos2(x + off, by - 6.),
            pos2(x + off, by + 6.),
            rgb(0x514969),
            1.,
        );
        label(
            &g,
            x + off + 13.,
            by,
            if lab {
                "Rust lab"
            } else if key.is_empty() {
                "Local workspace"
            } else {
                "Discussion"
            },
            bold(13.5),
            rgb(0xc1bdd8),
        );
        let heading = if key.is_empty() && !self.board.all.is_empty() {
            "Your workspace".to_string()
        } else {
            title_text
        };
        let size = if narrow {
            23.
        } else if heading.chars().count() > 25 {
            25.
        } else {
            32.
        };
        text_rect(
            &g,
            rect(
                x,
                by + if narrow { 7. } else { 12. },
                max,
                if narrow { 32. } else { 69. },
            ),
            &heading,
            bold(size),
            C::WHITE,
            if narrow { 1 } else { 2 },
        );
        let desc = if run["invalid"] == true {
            "Run receipts unavailable. Check the task history.".to_owned()
        } else if active && self.turn.is_none() {
            field(&self.team, "phase").to_string()
        } else if turns.is_empty() {
            "Start a task with Codex, Gemini and Opus.".to_owned()
        } else if stage {
            format!(
                "Turn {} of {}    /    {}    /    {}",
                which + 1,
                turns.len(),
                action_name(row),
                duration(row["ms"].as_u64().unwrap_or_default())
            )
        } else {
            let elapsed: u64 = turns.iter().filter_map(|r| r["ms"].as_u64()).sum();
            format!(
                "{} turns    /    {} model time    /    {} edits",
                turns.len(),
                duration(elapsed),
                turns.iter().filter(|r| r["verdict"] == "edit").count()
            )
        };
        let desc_y = if narrow { y + 65. } else { y + h - 108. };
        text_rect(
            &g,
            rect(x, desc_y, max, 23.),
            &desc,
            FontId::proportional(15.),
            rgb(0xc7c5df),
            1,
        );
        let buttons = if narrow { y + 98. } else { y + h - 67. };
        let dark = Paint {
            rail: rgb(0x2d2d49),
            line: rgb(0x45435f),
            ..Paint::new(false)
        };
        if stage && !turns.is_empty() {
            let playing = self.replay.is_some();
            if action(
                ui,
                rect(x, buttons, 131., 38.),
                if playing {
                    "Pause replay"
                } else {
                    "Replay run"
                },
                if playing { "Pause" } else { "Play" },
                dark,
                true,
            ) {
                if playing {
                    self.replay = None
                } else {
                    self.play_run()
                }
            }
            if action(
                ui,
                rect(x + 142., buttons, 126., 38.),
                "Open task",
                "Files",
                dark,
                false,
            ) {
                self.open_task(key, 0);
                if self.selected == key {
                    self.turn = Some(which);
                }
            }
        } else if !key.is_empty() {
            let name = if review && lab {
                "Review changes"
            } else if review {
                "Review result"
            } else {
                "Open task"
            };
            if action(ui, rect(x, buttons, 159., 38.), name, "Review", dark, true) {
                self.open_task(key, 0);
            }
            if !turns.is_empty()
                && action(
                    ui,
                    rect(x + 169., buttons, 126., 38.),
                    if active { "Follow live" } else { "Replay run" },
                    if active { "Live" } else { "Play" },
                    dark,
                    false,
                )
            {
                if active {
                    self.page = Page::Live;
                    self.turn = None;
                } else {
                    self.play_run();
                }
            }
        } else if action(
            ui,
            rect(x, buttons, 133., 38.),
            "New task",
            "New",
            dark,
            true,
        ) {
            self.new_task();
        }
        if let Some(i) = select {
            self.turn = turns.iter().rposition(|r| r["actor"] == IDS[i]);
            self.page = Page::Live;
            self.replay = None;
        }
        let mut mask = egui::Mesh::default();
        for (k, corner) in [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
        ]
        .into_iter()
        .enumerate()
        {
            let first = mask.vertices.len() as u32;
            let dx = if k == 0 || k == 3 { 18. } else { -18. };
            let dy = if k < 2 { 18. } else { -18. };
            mask.colored_vertex(corner, p.base);
            for s in 0..=14 {
                let angle = (k as f32 + 2. + s as f32 / 14.) * TAU * 0.25;
                let pt = corner + vec2(dx, dy) + Vec2::angled(angle) * 17.8;
                mask.colored_vertex(pt, p.base);
                if s > 0 {
                    mask.add_triangle(first, first + s, first + s + 1);
                }
            }
        }
        g.add(mask);
        g.rect_stroke(r, 18., (1., rgb(0x454068)), StrokeKind::Inside);
    }
}

impl Studio {
    pub(super) fn graph(&mut self, ui: &mut Ui, r: Rect, run: &V, p: Paint, home: bool) {
        let g = ui.painter().with_clip_rect(r);
        panel(&g, r, p);
        let x = r.left() + 22.;
        let y = r.top();
        let right_edge = r.right() - 22.;
        let font = FontId::proportional;
        label(&g, x, y + 29., "Test failures", bold(18.), p.ink);
        if r.width() > 390. {
            let b = rect(right_edge - 116., y + 15., 116., 30.);
            if action(
                ui,
                b,
                if self.private_only {
                    "Private only"
                } else {
                    "All checks"
                },
                "",
                p,
                false,
            ) {
                self.private_only = !self.private_only;
            }
        }
        let turns = items(run, "turns");
        let results: Vec<_> = std::iter::once(&run["initial"]["summary"])
            .chain(turns.iter().map(|t| &t["summary"]))
            .map(|s| {
                if self.private_only {
                    s["private"].as_u64().zip(s["private_failed"].as_u64())
                } else {
                    stats(s)
                }
            })
            .collect();
        let point = if home {
            None
        } else {
            self.turn.filter(|v| *v < turns.len()).map(|v| v + 1)
        };
        let end = results[point.unwrap_or(results.len() - 1)];
        let accent = if end.is_some_and(|(_, f)| f == 0) {
            p.high()
        } else {
            p.stages[2]
        };
        if let Some((n, failed)) = end {
            label(
                &g,
                x,
                y + 60.,
                format!("{} of {} passed", n - failed, n),
                bold(14.),
                accent,
            );
            if let Some((_, original)) = results[0]
                && r.width() > 360.
            {
                right(
                    &g,
                    right_edge,
                    y + 60.,
                    if let Some(i) = point {
                        format!("Turn {i}    /    {failed} failed")
                    } else {
                        format!("{original} initially   /   {failed} now")
                    },
                    font(13.5),
                    p.quiet,
                );
            }
        } else {
            label(
                &g,
                x,
                y + 60.,
                "Build or test unavailable",
                bold(14.),
                p.stages[2],
            );
        }
        let left = x + 44.;
        let right = right_edge - 13.;
        let bottom = r.bottom() - 52.;
        let h = bottom - y - 94.;
        let high = results
            .iter()
            .filter_map(|r| r.map(|v| v.1))
            .max()
            .unwrap_or(1)
            .max(1);
        let high = if high > 24 {
            high.div_ceil(20) * 20
        } else {
            high.div_ceil(4) * 4
        };
        let px = |i: usize| left + (i as f32) * (right - left) / turns.len().max(1) as f32;
        let py = |v: u64| bottom - v as f32 / high as f32 * h;
        for i in 0..=4 {
            let v = high * i / 4;
            let y = py(v);
            egui::Shape::dashed_line(
                &[pos2(left, y), pos2(right, y)],
                egui::Stroke::new(1.0_f32, p.line),
                3.,
                4.,
            )
            .into_iter()
            .for_each(|s| {
                g.add(s);
            });
            right_label(&g, left - 23., y, v, font(12.), p.quiet);
        }
        for (i, chunk) in results.windows(2).enumerate() {
            if let [Some((_, a)), Some((_, b))] = chunk {
                let u = pos2(px(i), py(*a));
                let v = pos2(px(i + 1), py(*b));
                let tint = if *a == 0 && *b == 0 {
                    p.high()
                } else {
                    p.accent()
                };
                let mut area = egui::Mesh::default();
                for pt in [u, v] {
                    area.colored_vertex(pt, alpha(tint, 75));
                    area.colored_vertex(pos2(pt.x, bottom), alpha(tint, 3));
                }
                area.add_triangle(0, 1, 2);
                area.add_triangle(2, 1, 3);
                g.add(area);
                line(&g, u, v, tint, 2.6);
            }
        }
        for (i, point) in results.iter().enumerate() {
            let speaker = i
                .checked_sub(1)
                .and_then(|j| turns.get(j))
                .map(|v| id(field(v, "actor")))
                .unwrap_or(3);
            let cx = px(i);
            let diameter = ((right - left) / turns.len().max(1) as f32).min(51.);
            let hitbox = rect(
                cx - diameter * 0.47,
                y + 78.,
                diameter * 0.94,
                r.height() - 83.,
            );
            let name = if i == 0 {
                "Start".into()
            } else {
                format!("T{i}")
            };
            let res = hit(ui, hitbox, &format!("Inspect {name}"), ("graph", i));
            let selected = res.hovered() || !home && self.turn.is_some_and(|j| j + 1 == i);
            if selected {
                line(
                    &g,
                    pos2(cx, y + 81.),
                    pos2(cx, bottom),
                    alpha(p.accent(), 150),
                    1.,
                );
            }
            if let Some((total, fail)) = point {
                let q = pos2(cx, py(*fail));
                let c = if *fail == 0 { p.high() } else { p.accent() };
                if selected || i == results.len() - 1 {
                    glow(&g, q, 16., c, 96);
                }
                g.circle_filled(q, 5.6, p.surface());
                g.circle_filled(q, 3.8, c);
                center(&g, q.x, q.y - 15., fail, bold(12.5), c);
                if res
                    .clone()
                    .on_hover_text(format!("{name}   /   {fail} failed out of {total}"))
                    .clicked()
                    && i > 0
                {
                    if home {
                        self.page = Page::Live;
                    }
                    self.replay = None;
                    self.turn = Some(i - 1);
                }
            } else {
                center(&g, cx, bottom - 20., "Error", bold(12.), p.stages[2]);
            }
            if speaker < 3 && diameter > 42. {
                portrait(&g, p.face, pos2(cx - 9., bottom + 27.), 23., speaker);
                label(&g, cx + 4., bottom + 27., i, bold(12.5), p.quiet);
            } else {
                center(&g, cx, bottom + 27., name, bold(12.5), p.quiet);
            }
        }
    }
    fn timeline(&mut self, ui: &mut Ui, r: Rect, run: &V, p: Paint) {
        let g = ui.painter().with_clip_rect(r);
        panel(&g, r, p);
        let x = r.left() + 20.;
        let turns = items(run, "turns");
        label(&g, x, r.top() + 29., "Run activity", bold(18.), p.ink);
        right(
            &g,
            r.right() - 20.,
            r.top() + 30.,
            format!("{} turns", turns.len()),
            FontId::proportional(13.),
            p.quiet,
        );
        let h = ((r.height() - 65.) / turns.len().max(1) as f32).min(51.);
        if turns.len() > 1 {
            line(
                &g,
                pos2(x + 14., r.top() + 53. + h * 0.5),
                pos2(x + 14., r.top() + 53. + h * (turns.len() as f32 - 0.5)),
                p.line,
                2.,
            );
        }
        for (i, t) in turns.iter().enumerate() {
            let actor = id(field(t, "actor"));
            let b = rect(
                r.left() + 10.,
                r.top() + 53. + h * (i as f32),
                r.width() - 20.,
                h,
            );
            let res = hit(ui, b, &format!("Turn {}", i + 1), ("timeline", i));
            let y = b.center().y;
            if res.hovered() {
                g.rect_filled(b, 8., p.layer());
            }
            g.circle_filled(pos2(x + 14., y), 16., p.surface());
            portrait(&g, p.face, pos2(x + 14., y), 32., actor);
            label(
                &g,
                x + 40.,
                y,
                NAMES.get(actor).unwrap_or(&"Team"),
                bold(14.),
                p.crew(actor),
            );
            if r.width() >= 328. {
                label(
                    &g,
                    x + 102.,
                    y,
                    action_name(t),
                    FontId::proportional(13.5),
                    p.ink,
                );
            }
            right(
                &g,
                r.right() - 21.,
                y,
                duration(t["ms"].as_u64().unwrap_or(0)),
                FontId::proportional(12.5),
                p.quiet,
            );
            if res.clicked() {
                self.page = Page::Live;
                self.turn = Some(i);
                self.replay = None;
            }
        }
    }
    fn team_home(&mut self, ui: &mut Ui, p: Paint) {
        let jobs = items(&self.runtime, "jobs");
        let queued = jobs.iter().filter(|v| v["state"] == "queued").count();
        let running = jobs.iter().find(|v| v["state"] == "running");
        let blocked = jobs
            .iter()
            .find(|v| !matches!(field(v, "state"), "queued" | "running"));
        let review = items(&self.runtime, "approvals")
            .iter()
            .find_map(V::as_str)
            .map(str::to_owned);
        let review_task = review
            .as_deref()
            .and_then(|id| self.board.all.get(id))
            .cloned();
        let active = running.map(|j| field(j, "agent")).unwrap_or("").to_owned();
        let (state, heading, action) = if let Some(card) = review_task.as_ref() {
            (
                "Review",
                field(&card.data, "title").to_owned(),
                "Review result",
            )
        } else if let Some(job) = blocked {
            (
                "Needs attention",
                field(job, "title").to_owned(),
                "Open queue",
            )
        } else if let Some(job) = running {
            (
                "In progress",
                field(job, "title").to_owned(),
                "Watch progress",
            )
        } else if let Some(job) = jobs.iter().find(|v| v["state"] == "queued") {
            let status = if self.runtime["paused"] == true {
                "Paused"
            } else {
                "Queued"
            };
            (status, field(job, "title").to_owned(), "Open queue")
        } else if self.board.all.is_empty() {
            ("Board", "No tasks".to_owned(), "Create a task")
        } else {
            let done = self.board.all.values().filter(|t| t.lane == 4).count();
            (
                "Board",
                format!("{done} of {} done", self.board.all.len()),
                "View tasks",
            )
        };
        let running_count = jobs.iter().filter(|v| v["state"] == "running").count();
        let activity = format!(
            "{running_count} running   ·   {queued} queued   ·   {} in review",
            items(&self.runtime, "approvals").len()
        );
        let mut do_next = false;
        let mut select = None;
        let mut quick = None;
        let mut personal = false;
        let mut projects = false;
        let mut plan = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(title("Home", 25.));
            ui.label(T::new(" / ").color(p.quiet));
            ui.label(title(field(&self.settings, "project_name"), 19.).color(p.quiet));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .button("Personal workspace")
                    .on_hover_text(
                        "Open your earlier local board, journal and lab in a separate window",
                    )
                    .clicked()
                {
                    personal = true;
                }
                if ui.button("Switch project").clicked() {
                    projects = true;
                }
            });
        });
        ui.add_space(10.);
        egui::ScrollArea::vertical()
            .id_salt("team-home")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let narrow = ui.available_width() < 804.;
                let row = block(ui, if narrow { 411. } else { 257. });
                let g = ui.painter().with_clip_rect(row);
                g.rect_filled(row, 18., rgb(0x1b1831));
                sky(&g, row.shrink(1.), 0.);
                let art = if narrow {
                    rect(row.left() + 8., row.top() + 199., row.width() - 16., 210.)
                } else {
                    rect(
                        row.center().x - 6.,
                        row.top() + 5.,
                        row.width() * 0.50,
                        row.height() - 10.,
                    )
                };
                let cast = self.runtime["agents"].as_object();
                if let Some(roster) = cast.filter(|r| r.len() > 3) {
                    let mut people = roster.iter().collect::<Vec<_>>();
                    people.sort_by_key(|(name, info)| {
                        (*name != &active, info["paused"] == true, *name)
                    });
                    let n = people.len().min(6);
                    let cols = n.div_ceil(2);
                    let cell = art.width() / cols as f32;
                    let h = (art.height() - 24.) / 2.;
                    for (i, (name, info)) in people.iter().take(n).enumerate() {
                        let tile = rect(
                            art.left() + (i % cols) as f32 * cell,
                            art.top() + (i / cols) as f32 * h,
                            cell,
                            h,
                        );
                        let response = hit(ui, tile, &format!("Inspect @{name}"), ("team-home", i));
                        if response.clicked() {
                            select = Some(i);
                        }
                        let look = self.crew.look(name);
                        let c = look.hue(false);
                        let point = tile.center() - vec2(0., 11.);
                        let size = (h - 20.).min(cell * 0.88);
                        glow(
                            &g,
                            point,
                            size * 0.72,
                            c,
                            if response.hovered() { 128 } else { 72 },
                        );
                        look.draw(
                            &g,
                            self.cast.frame(if **name == active {
                                32 + (self.clock * 24.) as usize % 32
                            } else {
                                0
                            }),
                            point,
                            size,
                        );
                        let short = name.chars().take(15).collect::<String>();
                        center(
                            &g,
                            point.x,
                            tile.bottom() - 12.,
                            format!("@{short}"),
                            bold(13.),
                            if info["paused"] == true {
                                p.quiet
                            } else {
                                C::WHITE
                            },
                        );
                    }
                    center(
                        &g,
                        art.center().x,
                        art.bottom() - 11.,
                        format!("{} teammates   ·   View team", roster.len()),
                        bold(13.),
                        rgb(0xbebbd9),
                    );
                } else {
                    select = self.constellation(ui, art, p, &active, "", true);
                }
                let x = row.left() + if narrow { 20. } else { 29. };
                let y = row.top() + if narrow { 21. } else { 32. };
                let w = if narrow {
                    row.width() - 40.
                } else {
                    art.left() - x - 6.
                };
                let mint = rgb(0x70efd1);
                g.circle_filled(pos2(x + 4., y), 4., mint);
                label(&g, x + 17., y, state, bold(12.), mint);
                let headline = if narrow {
                    24.
                } else if w < 460. {
                    27.
                } else {
                    31.
                };
                text_rect(
                    &g,
                    rect(x, y + 11., w, if narrow { 34. } else { 75. }),
                    &heading,
                    bold(headline),
                    C::WHITE,
                    if narrow { 1 } else { 2 },
                );
                text_rect(
                    &g,
                    rect(x, y + if narrow { 56. } else { 89. }, w, 51.),
                    &activity,
                    FontId::proportional(16.),
                    rgb(0xd9d6ed),
                    2,
                );
                let cta = rect(x, y + if narrow { 119. } else { 148. }, 178., 41.);
                let response = hit(ui, cta, action, "home-next");
                g.rect_filled(
                    cta,
                    10.,
                    if response.hovered() {
                        rgb(0xaffde8)
                    } else {
                        mint
                    },
                );
                center(
                    &g,
                    cta.center().x,
                    cta.center().y,
                    action,
                    bold(15.),
                    rgb(0x12172b),
                );
                do_next = response.clicked();
                ui.add_space(15.);
                let cards = [
                    ("Chat", rgb(0x48d4ba)),
                    ("Files", rgb(0xb396ff)),
                    ("Work queue", rgb(0xffb969)),
                ];
                let wrap = ui.available_width() < 570.;
                let row = block(ui, if wrap { 190. } else { 64. });
                let w = if wrap {
                    row.width()
                } else {
                    (row.width() - 24.) / 3.
                };
                for (i, (name, tint)) in cards.into_iter().enumerate() {
                    let b = if wrap {
                        rect(row.left(), row.top() + i as f32 * 66., w, 58.)
                    } else {
                        rect(row.left() + i as f32 * (w + 12.), row.top(), w, 64.)
                    };
                    let response = hit(ui, b, name, ("quick", i));
                    let g = ui.painter();
                    panel(g, b, p);
                    let col = if p.light { p.crew(i) } else { tint };
                    if response.hovered() {
                        g.rect_stroke(b, 15., (1.5, col), StrokeKind::Inside);
                    }
                    let pt = pos2(b.left() + 32., b.center().y);
                    g.rect_filled(
                        Rect::from_center_size(pt, vec2(36., 36.)),
                        11.,
                        alpha(col, 24),
                    );
                    icon(g, pt, name, col, 21.);
                    label(g, b.left() + 61., b.center().y, name, bold(16.), p.ink);
                    if response.clicked() {
                        quick = Some(i);
                    }
                }
                ui.add_space(16.);
                if self.board.all.is_empty() {
                    super::rooms::card(ui, p, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Team").clicked() {
                                select = Some(0);
                            }
                            if ui.button("Projects").clicked() {
                                projects = true;
                            }
                        });
                    });
                } else {
                    ui.label(title("Project tasks", 18.));
                    for card in self.board.lanes.iter().flatten().take(5) {
                        if super::board_view::task_row(ui, card, false, p, true, &self.crew, None) {
                            plan = Some(card.id().to_owned());
                        }
                    }
                }
                ui.add_space(10.);
                ui.collapsing("Open another team folder", |ui| self.saved_room(ui, p));
            });
        if do_next {
            match action {
                "Create a task" => self.new_task(),
                "Review result" => {
                    if let Some(card) = review_task {
                        let id = card.id().to_owned();
                        if card.data["edit"].is_object() && !self.files.dirty() {
                            self.change(json!({"action":"files","op":"review","task_id":id}));
                        } else {
                            self.open_task(&id, 6);
                        }
                    }
                }
                "Watch progress" => self.page = Page::Live,
                "View tasks" => self.page = Page::Board,
                _ => quick = Some(2),
            }
        }
        if let Some(k) = quick {
            self.page = match k {
                0 => Page::Chat,
                1 => Page::Files,
                _ => {
                    self.admin.tab = 4;
                    Page::Rooms
                }
            };
        }
        if let Some(key) = plan {
            self.open_task(&key, 0);
        }
        if select.is_some() {
            self.page = Page::Crew;
        }
        if projects {
            self.page = Page::Rooms;
            self.admin.tab = 5;
        }
        if personal && !self.preview {
            match std::env::current_exe()
                .and_then(|exe| std::process::Command::new(exe).arg("--personal").spawn())
            {
                Ok(mut child) => {
                    std::thread::spawn(move || {
                        let _ = child.wait();
                    });
                }
                Err(e) => self.error = format!("Could not open your personal workspace. {e}"),
            }
        }
    }
    pub(super) fn overview(&mut self, ui: &mut Ui, p: Paint) {
        if self.native {
            self.team_home(ui, p);
            return;
        }

        let run = self.latest.clone();
        let has_run = !items(&run, "turns").is_empty();
        let lab = run["initial"].is_object();
        let header = block(ui, 43.);
        let g = ui.painter();
        text_rect(
            g,
            rect(header.left(), header.top(), header.width() - 140., 40.),
            if self.board.name.is_empty() {
                "Workspace"
            } else {
                &self.board.name
            },
            bold(25.),
            p.ink,
            1,
        );
        if !self.board.all.is_empty()
            && action(
                ui,
                rect(header.right() - 126., header.top() + 2., 126., 37.),
                "New task",
                "New",
                p,
                true,
            )
        {
            self.new_task();
        }
        ui.add_space(7.);
        egui::ScrollArea::vertical()
            .id_salt("overview")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.hero(ui, p, false, &run);
                ui.add_space(10.);
                if has_run {
                    if lab && ui.available_width() >= 885. {
                        let r = block(ui, (ui.available_height() - 111.).clamp(302., 407.));
                        let split = r.width() * 0.603;
                        self.graph(
                            ui,
                            rect(r.left(), r.top(), split - 8., r.height()),
                            &run,
                            p,
                            true,
                        );
                        self.timeline(
                            ui,
                            rect(
                                r.left() + split + 8.,
                                r.top(),
                                r.width() - split - 8.,
                                r.height(),
                            ),
                            &run,
                            p,
                        );
                    } else {
                        if lab {
                            let r = block(ui, 284.);
                            self.graph(ui, r, &run, p, true);
                            ui.add_space(8.);
                        }
                        let r = block(ui, 318.);
                        self.timeline(ui, r, &run, p);
                    }
                    ui.add_space(9.);
                }
                if lab && has_run {
                    let width = ui.available_width();
                    let n = if width >= 740. { 3 } else { 1 };
                    let all = items(&run, "turns");
                    let changes = all.iter().filter(|t| t["verdict"] == "edit").count();
                    let tests: usize = all.iter().map(|t| items(t, "tests").len()).sum();
                    let measures: usize = all
                        .iter()
                        .map(|t| items(&t["summary"], "measurements").len())
                        .sum();
                    for (i, (name, sub, sym, tab)) in [
                        ("solution.rs", format!("{changes} revisions"), "Source", 0),
                        ("cases.json", format!("{tests} peer tests"), "Review", 2),
                        (
                            "experiments.json",
                            format!("{measures} measurements"),
                            "Experiments",
                            3,
                        ),
                    ]
                    .iter()
                    .enumerate()
                    {
                        let row = if n == 3 {
                            ui.cursor().min
                        } else {
                            block(ui, 80.).min
                        };
                        let w = (width - 14. * (n as f32 - 1.)) / n as f32;
                        let b = rect(row.x + (i % n) as f32 * (w + 14.), row.y, w, 79.);
                        let res = hit(ui, b, name, ("file", i));
                        let g = ui.painter();
                        let c = p.crew(i);
                        panel(g, b, p);
                        if res.hovered() {
                            g.rect_stroke(b, 15., (1., c), StrokeKind::Inside);
                        }
                        let pt = b.left_center() + vec2(37., 0.);
                        g.rect_filled(
                            Rect::from_center_size(pt, Vec2::splat(41.)),
                            11.,
                            alpha(c, 22),
                        );
                        icon(g, pt, sym, c, 21.);
                        label(g, pt.x + 34., pt.y - 10., name, bold(15.), p.ink);
                        label(
                            g,
                            pt.x + 34.,
                            pt.y + 10.,
                            sub,
                            FontId::proportional(13.),
                            p.quiet,
                        );
                        icon(g, b.right_center() - vec2(24., 0.), ">", p.quiet, 16.);
                        if res.clicked() {
                            self.turn = None;
                            self.open_task(field(&run, "id"), *tab);
                        }
                    }
                    if n == 3 {
                        ui.allocate_space(vec2(width, 81.));
                    }
                } else {
                    self.recent(ui, p);
                }
            });
    }
}
use super::design::right as right_label;

impl Studio {
    pub(super) fn recent(&mut self, ui: &mut Ui, p: Paint) {
        let counts = self.board.all.values().fold([0; 5], |mut a, c| {
            a[c.lane] += 1;
            a
        });
        let row = block(ui, 83.);
        let gap = 8.;
        for (i, v) in counts.iter().enumerate() {
            let w = (row.width() - 4. * gap) / 5.;
            let b = rect(
                row.left() + i as f32 * (w + gap),
                row.top(),
                w,
                row.height(),
            );
            let res = hit(ui, b, crate::board::TITLES[i], ("lane", i));
            let g = ui.painter();
            panel(g, b, p);
            let c = p.stages[i];
            if res.hovered() {
                g.rect_stroke(b, 15., (1., c), StrokeKind::Inside);
            }
            center(g, b.center().x, b.center().y - 12., v, bold(23.), c);
            center(
                g,
                b.center().x,
                b.center().y + 14.,
                crate::board::TITLES[i],
                bold(if w < 74. { 11. } else { 14. }),
                p.ink,
            );
            if res.clicked() {
                self.page = Page::Board;
            }
        }
        ui.add_space(14.);
        if counts.iter().sum::<usize>() == 0 {
            ui.label(title("No tasks", 20.));
        } else {
            ui.label(title("Across the board", 18.));
            let mut pick = None;
            for card in self.board.lanes.iter().flatten().take(6) {
                if super::board_view::task_row(ui, card, false, p, true, &self.crew, None) {
                    pick = Some(card.id().to_owned());
                }
            }
            if let Some(key) = pick {
                self.open_task(&key, 0);
            }
        }
    }
}
