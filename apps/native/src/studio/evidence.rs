use super::{dashboard::*, design::*, *};
use egui::{FontId, ScrollArea, Ui, pos2, vec2};
type Change = (char, usize, String);
// Retain the line numbers from each side. Long inputs fall back to a
// complete replacement of the unmatched region instead of a quadratic table.
pub(super) fn edits(before: &str, after: &str) -> Vec<Change> {
    let a: Vec<_> = before.split_inclusive('\n').collect();
    let b: Vec<_> = after.split_inclusive('\n').collect();
    let mut out = Vec::with_capacity(a.len() + b.len());
    let mut i = 0;
    while i < a.len().min(b.len()) && a[i] == b[i] {
        out.push((' ', i + 1, b[i].into()));
        i += 1;
    }
    let mut j = i;
    let mut x = a.len();
    let mut y = b.len();
    while x > i && y > i && a[x - 1] == b[y - 1] {
        x -= 1;
        y -= 1;
    }
    let offset = i;
    let width = y - offset + 1;
    let index = |r, c| (r - offset) * width + c - offset;
    let cap = width * (x - offset + 1);
    let mut dp = vec![0u16; if cap <= 500_000 { cap } else { 0 }];
    if !dp.is_empty() {
        for r in (offset..x).rev() {
            for c in (offset..y).rev() {
                dp[index(r, c)] = if a[r] == b[c] {
                    1 + dp[index(r + 1, c + 1)]
                } else {
                    dp[index(r + 1, c)].max(dp[index(r, c + 1)])
                };
            }
        }
    }
    while i < x || j < y {
        if i < x && j < y && a[i] == b[j] {
            out.push((' ', j + 1, b[j].into()));
            i += 1;
            j += 1;
        } else if i < x && (j == y || dp.is_empty() || dp[index(i + 1, j)] >= dp[index(i, j + 1)]) {
            out.push(('-', i + 1, a[i].into()));
            i += 1;
        } else {
            out.push(('+', j + 1, b[j].into()));
            j += 1;
        }
    }
    for (n, s) in b.iter().enumerate().skip(y) {
        out.push((' ', n + 1, s.to_string()));
    }
    out
}
fn code(ui: &mut Ui, rows: &[Change], p: Paint) {
    let width = ui.available_width();
    let font = FontId::monospace(14.);
    let red = rgb(if p.light { 0xb5345e } else { 0xff889e });
    let mut scroll = ScrollArea::both()
        .id_salt("source_lines")
        .auto_shrink([false, false]);
    let gap = ui.spacing().item_spacing.y;
    if let Some(longest) = rows.iter().max_by_key(|s| s.2.len()) {
        let w = ui
            .painter()
            .layout_no_wrap(longest.2.trim_end().into(), font.clone(), p.ink)
            .size()
            .x
            + 116.;
        scroll = scroll.max_width(width);
        scroll.show_rows(ui, 24. - gap, rows.len(), |ui, range| {
            ui.set_min_width(w.max(width - 12.));
            for (mark, n, line) in &rows[range] {
                let r = block(ui, 24. - gap);
                let g = ui.painter();
                let c = match mark {
                    '+' => p.high(),
                    '-' => red,
                    _ => p.quiet,
                };
                let y = r.center().y;
                if *mark != ' ' {
                    g.rect_filled(r.expand2(vec2(0., gap / 2.)), 0., alpha(c, 22));
                }
                right(g, r.left() + 43., y, n, FontId::monospace(12.), p.quiet);
                center(g, r.left() + 62., y, mark, bold(15.), c);
                let mut x = r.left() + 79.;
                let s = line.trim_end();
                if s.trim_start().starts_with("//") {
                    label(g, x, y, s, font.clone(), p.quiet);
                    continue;
                }
                for token in s.split_inclusive(|c: char| !c.is_alphanumeric() && c != '_') {
                    let word = token.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '_');
                    let hue = match word {
                        "if" | "for" | "let" | "match" | "mut" | "as" | "in" | "return" | "pub"
                        | "use" | "fn" | "continue" | "else" | "while" | "break" | "unsafe" => {
                            p.accent()
                        }
                        "i32" | "i64" | "u32" | "usize" | "Vec" | "Self" | "str" | "bool" => {
                            p.crew(0)
                        }
                        _ if word.as_bytes().first().is_some_and(u8::is_ascii_digit) => p.crew(2),
                        _ => p.ink,
                    };
                    x = g
                        .text(
                            pos2(x, y),
                            egui::Align2::LEFT_CENTER,
                            token,
                            font.clone(),
                            hue,
                        )
                        .right();
                }
            }
        });
    } else {
        ui.label("No source provided.");
    }
}
fn results(ui: &mut Ui, run: &V, turns: &[V], p: Paint) {
    let Some(last) = turns.last() else { return };
    let s = &last["summary"];
    let Some((n, bad)) = stats(s) else {
        ui.label(field(s, "error"));
        return;
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(
            title(format!("{} / {} passed", n - bad, n), 20.).color(if bad == 0 {
                p.high()
            } else {
                p.stages[2]
            }),
        );
        ui.label(
            T::new(format!(
                "{} shared   ·   {} private",
                s["tested"], s["private"]
            ))
            .color(p.quiet),
        );
    });
    let r = block(ui, 11.);
    ui.painter().rect_filled(r, 5., p.stages[2]);
    ui.painter().rect_filled(
        rect(
            r.left(),
            r.top(),
            r.width() * (n - bad) as f32 / n.max(1) as f32,
            r.height(),
        ),
        5.,
        p.high(),
    );
    ui.add_space(10.);
    ui.label(title("Shared cases", 17.));
    ui.small(format!(
        "{} private failures. Private inputs and answers stay in the lab.",
        s["private_failed"]
    ));
    ui.separator();
    let rows = items(&run["initial"], "cases")
        .iter()
        .map(|v| ("Lab", v))
        .chain(turns.iter().flat_map(|t| {
            items(t, "tests")
                .iter()
                .map(move |v| (field(t, "actor"), v))
        }));
    ScrollArea::both().id_salt("shared_table").show(ui, |ui| {
        egui::Grid::new("test_cases")
            .striped(true)
            .min_row_height(31.)
            .spacing([18., 5.])
            .show(ui, |ui| {
                for h in ["#", "Added by", "Expected", "Input"] {
                    ui.strong(h);
                }
                ui.end_row();
                for (i, (agent, v)) in rows.enumerate() {
                    ui.colored_label(p.quiet, format!("{}", i + 1));
                    ui.label(title(sentence(agent), 14.).color(p.crew(id(agent))));
                    ui.monospace(v[1].to_string());
                    ui.monospace(v[0].to_string());
                    ui.end_row();
                }
            });
    });
}
fn experiments(ui: &mut Ui, turns: &[V], p: Paint) {
    ui.label(title("Probe timings", 20.));
    ui.colored_label(p.quiet,"Elapsed time for 64 calls, in microseconds. Input length counts integers. Each turn can use a different input and revision.");
    ui.add_space(10.);
    let peak = turns
        .iter()
        .flat_map(|t| items(&t["summary"], "measurements"))
        .filter_map(|m| m["ns_for_64"].as_u64())
        .max()
        .unwrap_or_default()
        .max(1);
    ScrollArea::vertical()
        .id_salt("measurements")
        .show(ui, |ui| {
            let mut count = 0;
            for t in turns {
                let who = id(field(t, "actor"));
                let rows = items(&t["summary"], "measurements");
                if rows.is_empty() {
                    continue;
                }
                count += rows.len();
                let r = block(ui, 34.);
                let g = ui.painter();
                portrait(g, p.face, r.left_center() + vec2(16., 0.), 30., who);
                label(
                    g,
                    r.left() + 40.,
                    r.center().y,
                    format!("{}    /    Turn {}", sentence(field(t, "actor")), t["step"]),
                    bold(15.),
                    p.crew(who),
                );
                if r.width() > 455. {
                    right(
                        g,
                        r.right() - 10.,
                        r.center().y,
                        format!("{} ms build", t["build_ms"]),
                        FontId::proportional(13.),
                        p.quiet,
                    );
                }
                for m in rows {
                    let r = block(ui, 30.);
                    let g = ui.painter();
                    let y = r.center().y;
                    let ns = m["ns_for_64"].as_u64().unwrap_or(0);
                    label(
                        g,
                        r.left() + 7.,
                        y,
                        format!("n = {}", m["len"]),
                        FontId::monospace(13.),
                        p.ink,
                    );
                    let w = (r.width() - 347.).max(30.);
                    let bar = rect(r.left() + 101., y - 5., w, 10.);
                    g.rect_filled(bar, 5., p.layer());
                    g.rect_filled(
                        rect(
                            bar.left(),
                            bar.top(),
                            (w * ns as f32 / peak as f32).max(1.),
                            10.,
                        ),
                        5.,
                        p.crew(who),
                    );
                    right(
                        g,
                        r.right() - 162.,
                        y,
                        format!("{:.2} µs", ns as f64 / 1000.),
                        bold(13.),
                        p.ink,
                    );
                    right(
                        g,
                        r.right() - 10.,
                        y,
                        format!("Out {}", m["result"]),
                        FontId::proportional(13.),
                        p.quiet,
                    );
                }
                ui.separator();
            }
            if count == 0 {
                ui.label("No measurements at this turn.");
            }
        });
}
impl Studio {
    pub(super) fn insights(&mut self, ui: &mut Ui, p: Paint, narrow: bool) {
        let run = self.inspected.clone();
        let turns = items(&run, "turns");
        if turns.is_empty() {
            return;
        }
        let lab = run["initial"].is_object();
        ui.horizontal_wrapped(|ui| {
            if ui.button("All tasks").clicked() {
                self.select("");
                return;
            }
            let heading = self
                .board
                .all
                .get(&self.selected)
                .map(|task| field(&task.data, "title"))
                .unwrap_or("Team report");
            ui.label(title(heading, 24.));
            if narrow && ui.button("Decision").clicked() {
                self.tab = 4;
            }
        });
        if self.tab != 6 || !lab {
            ui.add_space(9.);
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.turn, None, "All turns");
                for (i, t) in turns.iter().enumerate() {
                    let who = id(field(t, "actor"));
                    let (r, _) = ui.allocate_exact_size(vec2(98., 36.), egui::Sense::hover());
                    let res = hit(ui, r, &format!("Select turn {}", i + 1), ("inspect", i));
                    let g = ui.painter();
                    g.rect_filled(
                        r,
                        8.,
                        if self.turn == Some(i) {
                            alpha(p.crew(who), 46)
                        } else if res.hovered() {
                            p.line
                        } else {
                            p.layer()
                        },
                    );
                    portrait(g, p.face, r.left_center() + vec2(16., 0.), 26., who);
                    center(
                        g,
                        r.left() + 39.,
                        r.center().y,
                        i + 1,
                        bold(14.),
                        p.crew(who),
                    );
                    label(
                        g,
                        r.left() + 49.,
                        r.center().y,
                        sentence(field(t, "actor")),
                        FontId::proportional(12.),
                        p.ink,
                    );
                    if res
                        .on_hover_text(format!(
                            "{} · {}",
                            sentence(field(t, "actor")),
                            action_name(t)
                        ))
                        .clicked()
                    {
                        self.turn = Some(i);
                    }
                }
            });
        }
        let step = self.turn.unwrap_or(turns.len() - 1).min(turns.len() - 1);
        let through = &turns[..=step];
        let curr = &turns[step];
        if !lab {
            ScrollArea::vertical().show(ui, |ui| {
                for t in
                    through
                        .iter()
                        .rev()
                        .take(if self.turn.is_none() { turns.len() } else { 1 })
                {
                    turn_report(ui, t, p);
                }
            });
            return;
        }
        ui.add_space(9.);
        ui.horizontal_wrapped(|ui| {
            for (i, name) in [
                (6, "Summary"),
                (0, "Changes"),
                (1, "Source"),
                (2, "Tests"),
                (3, "Experiments"),
                (5, "Handoffs"),
            ] {
                let color = if self.tab == i { p.accent() } else { p.ink };
                ui.selectable_value(&mut self.tab, i, title(name, 15.).color(color));
            }
        });
        ui.add_space(6.);
        if self.tab == 6 {
            ScrollArea::vertical()
                .id_salt(("review-overview", &self.selected, self.turn))
                .show(ui, |ui| {
                    let who = id(field(curr, "actor"));
                    let role = if self.turn.is_none() {
                        "Latest assessment"
                    } else {
                        action_name(curr)
                    };
                    super::rooms::card(ui, p, |ui| {
                        let r = block(ui, 54.);
                        let g = ui.painter();
                        let hue = p.crew(who);
                        let at = r.left_center() + vec2(27., 0.);
                        glow(g, at, 31., hue, 42);
                        portrait(g, p.face, at, 54., who);
                        label(g, r.left() + 65., r.top() + 13., role, bold(18.), p.ink);
                        label(
                            g,
                            r.left() + 65.,
                            r.top() + 37.,
                            format!(
                                "{}    /    Turn {} of {}",
                                sentence(field(curr, "actor")),
                                step + 1,
                                turns.len()
                            ),
                            FontId::proportional(14.),
                            hue,
                        );
                        if r.width() > 410. {
                            right(
                                g,
                                r.right() - 5.,
                                r.center().y,
                                "Rust lab",
                                bold(14.),
                                p.quiet,
                            );
                        }
                        ui.add_space(7.);
                        let answer = field(curr, "answer");
                        if let Some((index, _)) = answer.char_indices().nth(195) {
                            let sample = &answer[..index];
                            let cut = sample.rfind(char::is_whitespace).unwrap_or(index);
                            ui.label(
                                T::new(format!("{}…", &answer[..cut]))
                                    .size(15.5)
                                    .color(p.ink),
                            );
                            ui.collapsing("Read the full assessment", |ui| {
                                ui.label(answer);
                            });
                        } else {
                            ui.label(T::new(answer).size(15.5).color(p.ink));
                        }
                        ui.add_space(7.);
                        if let Some((n, bad)) = stats(&curr["summary"]) {
                            let shared = curr["summary"]["tested"].as_u64().unwrap_or(0);
                            let private = n.saturating_sub(shared);
                            let c = if bad == 0 && n > 0 {
                                p.high()
                            } else {
                                p.stages[2]
                            };
                            let passed = n.saturating_sub(bad);
                            let r = block(ui, 5.);
                            ui.painter().rect_filled(r, 3., p.line);
                            if n > 0 {
                                ui.painter().rect_filled(
                                    rect(
                                        r.left(),
                                        r.top(),
                                        r.width() * passed as f32 / n as f32,
                                        5.,
                                    ),
                                    3.,
                                    c,
                                );
                            }
                            ui.add_space(5.);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    title(format!("{passed} of {n} checks passed"), 16.).color(c),
                                );
                                ui.colored_label(
                                    p.quiet,
                                    format!("{shared} shared    ·    {private} private"),
                                );
                                if ui.link("See test cases").clicked() {
                                    self.tab = 2;
                                }
                            });
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(title("Who did what", 19.));
                        ui.colored_label(p.quiet, "Pick a step to read the details");
                        if self.turn.is_some() && ui.button("Back to latest").clicked() {
                            self.turn = None;
                        }
                    });
                    ui.add_space(5.);
                    for (i, t) in turns.iter().enumerate() {
                        let who = id(field(t, "actor"));
                        let r = block(ui, 51.);
                        if !ui.is_rect_visible(r) {
                            continue;
                        }
                        let resp = hit(ui, r, &format!("Read turn {}", i + 1), ("read", i));
                        let g = ui.painter();
                        let c = p.crew(who);
                        g.rect_filled(
                            r,
                            10.,
                            if self.turn == Some(i) {
                                alpha(c, 28)
                            } else if resp.hovered() {
                                p.layer()
                            } else {
                                p.surface()
                            },
                        );
                        label(g, r.left() + 12., r.center().y, i + 1, bold(13.), p.quiet);
                        portrait(g, p.face, r.left_center() + vec2(48., 0.), 36., who);
                        label(
                            g,
                            r.left() + 76.,
                            r.top() + 15.,
                            sentence(field(t, "actor")),
                            bold(15.),
                            c,
                        );
                        label(
                            g,
                            r.left() + 147.,
                            r.top() + 15.,
                            action_name(t),
                            bold(14.),
                            p.ink,
                        );
                        text_rect(
                            g,
                            rect(
                                r.left() + 76.,
                                r.top() + 27.,
                                (r.width() - 96.).max(10.),
                                22.,
                            ),
                            field(t, "answer"),
                            FontId::proportional(13.5),
                            p.quiet,
                            1,
                        );
                        if let Some((n, bad)) = stats(&t["summary"])
                            && r.width() > 412.
                        {
                            right(
                                g,
                                r.right() - 13.,
                                r.top() + 15.,
                                format!("{} / {} passed", n.saturating_sub(bad), n),
                                bold(13.),
                                if bad == 0 { p.high() } else { p.quiet },
                            );
                        }
                        if resp.on_hover_text(field(t, "answer")).clicked() {
                            self.turn = Some(i);
                            ui.scroll_to_rect(ui.min_rect(), Some(Align::Min));
                        }
                    }
                });
            return;
        }
        if self.tab == 5 {
            self.handoffs(ui, p, &run);
            return;
        }
        Frame::new()
            .fill(p.surface())
            .stroke((1., p.line))
            .corner_radius(13.)
            .inner_margin(16)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(ui.available_height().max(50.));
                ui.push_id(
                    ("evidence", field(&run, "run"), self.tab, self.turn),
                    |ui| {
                        if self.tab == 2 {
                            results(ui, &run, through, p);
                            return;
                        }
                        if self.tab == 3 {
                            experiments(ui, through, p);
                            return;
                        }
                        let baseline = field(&run["initial"], "source");
                        let source = |upto: usize| {
                            turns[..upto]
                                .iter()
                                .rev()
                                .map(|t| field(t, "source"))
                                .find(|s| !s.is_empty())
                                .unwrap_or(baseline)
                        };
                        let before = if self.turn.is_some() {
                            source(step)
                        } else {
                            baseline
                        };
                        let after = source(step + 1);
                        let key = ui.id().with(("changes", step, field(&run, "chain")));
                        let rows = ui
                            .data_mut(|d| d.get_temp::<Arc<Vec<Change>>>(key))
                            .unwrap_or_else(|| {
                                let diff = Arc::new(edits(
                                    if self.tab == 1 { after } else { before },
                                    after,
                                ));
                                ui.data_mut(|d| d.insert_temp(key, diff.clone()));
                                diff
                            });
                        ui.horizontal_wrapped(|ui| {
                            ui.label(title("solution.rs", 17.));
                            if self.tab == 0 {
                                ui.colored_label(
                                    p.high(),
                                    format!("+{}", rows.iter().filter(|r| r.0 == '+').count()),
                                );
                                ui.colored_label(
                                    p.stages[2],
                                    format!("-{}", rows.iter().filter(|r| r.0 == '-').count()),
                                );
                            }
                            if let Some(h) =
                                curr["summary"]["hash"].as_str().and_then(|s| s.get(..8))
                            {
                                ui.label(T::new(h).monospace().color(p.quiet));
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Copy source").clicked() {
                                    ui.ctx().copy_text(after.into());
                                }
                            });
                        });
                        if self.tab == 0 {
                            ui.small(if before == after {
                                "No source changes in this selection."
                            } else if self.turn.is_none() {
                                "Original source to latest revision"
                            } else {
                                "Compared with the start of this turn"
                            });
                        }
                        ui.separator();
                        code(ui, &rows, p);
                    },
                );
            });
    }
}
pub(super) fn turn_report(ui: &mut Ui, t: &V, p: Paint) {
    let who = id(field(t, "actor"));
    Frame::new()
        .fill(p.surface())
        .stroke((1., p.line))
        .corner_radius(14.)
        .inner_margin(17)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let r = block(ui, 46.);
            let g = ui.painter();
            portrait(g, p.face, r.left_center() + vec2(21., 0.), 43., who);
            label(
                g,
                r.left() + 55.,
                r.center().y - 10.,
                format!("{}    /    {}", sentence(field(t, "actor")), action_name(t)),
                bold(16.),
                p.crew(who),
            );
            label(
                g,
                r.left() + 55.,
                r.center().y + 11.,
                format!(
                    "Turn {}    ·    {}    ·    {}",
                    t["step"],
                    field(t, "model"),
                    duration(t["ms"].as_u64().unwrap_or(0))
                ),
                FontId::proportional(13.),
                p.quiet,
            );
            if let Some((n, bad)) = stats(&t["summary"])
                && r.width() > 470.
            {
                right(
                    g,
                    r.right() - 8.,
                    r.center().y,
                    format!("{} / {} passed", n - bad, n),
                    bold(15.),
                    if bad == 0 { p.high() } else { p.stages[2] },
                );
            }
            ui.add_space(8.);
            ui.label(T::new(field(t, "answer")).size(15.5));
            let next = field(t, "next");
            if !next.is_empty() {
                ui.add_space(5.);
                ui.separator();
                ui.label(
                    title(
                        if next == "review" {
                            "Sent for your review".to_owned()
                        } else {
                            format!("Handoff to {}", sentence(next))
                        },
                        14.5,
                    )
                    .color(p.crew(id(next))),
                );
                if !field(t, "ask").is_empty() {
                    ui.label(field(t, "ask"));
                }
            }
        });
}
#[cfg(test)]
mod tests {
    #[test]
    fn diff_preserves_both_inputs() {
        let a = "alpha\nbeta\nbeta\nchanged\nend";
        let b = "alpha\nbeta\nnew\nend\n";
        let rows = super::edits(a, b);
        let side = |skip| {
            rows.iter()
                .filter(|(mark, _, _)| *mark != skip)
                .map(|r| r.2.as_str())
                .collect::<String>()
        };
        assert_eq!(side('+'), a);
        assert_eq!(side('-'), b);
        assert_ne!(side('-'), a);
    }
}
