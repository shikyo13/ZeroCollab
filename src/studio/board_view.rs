use super::*;
use crate::board::{Card, LANES, TITLES};

// A deletion has no destination column but shares the same Undo notice.
const DELETE_CARD: usize = LANES.len();

pub(super) fn approves_on_move(c: &Card, lane: usize) -> bool {
    lane == 4 && c.lane == 3 && c.data["reviewer"] == "user"
        && c.data["submitted"].is_string() && c.data["approved"] != c.data["submitted"]
}
use egui::{Label, ScrollArea, Sense, TextEdit};

fn split(line: &str) -> Vec<&str> {
    line.split([',', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}
/// Picks prerequisite tasks by title from a searchable checklist and keeps
/// the draft's comma-separated id list in step with the ticks.
fn prerequisites(
    ui: &mut egui::Ui,
    depends: &mut String,
    all: &std::collections::HashMap<String, std::sync::Arc<Card>>,
    own: Option<&str>,
) {
    let chosen: Vec<String> = split(depends).into_iter().map(str::to_owned).collect();
    let key = ui.make_persistent_id("prerequisite_filter");
    let mut query = ui.data_mut(|d| d.get_temp::<String>(key).unwrap_or_default());
    let caption = ui.label("Prerequisites");
    ui.add(
        TextEdit::singleline(&mut query)
            .hint_text("Search tasks by title or id")
            .desired_width(f32::INFINITY),
    )
    .labelled_by(caption.id);
    let q = query.trim().to_lowercase();
    ui.data_mut(|d| d.insert_temp(key, query));
    let mut rows: Vec<(String, String, usize)> = all
        .values()
        .filter(|c| Some(c.id()) != own)
        .filter(|c| {
            chosen.iter().any(|id| id == c.id())
                || q.is_empty()
                || c.id().to_lowercase().starts_with(&q)
                || field(&c.data, "title").to_lowercase().contains(&q)
        })
        .map(|c| (c.id().to_owned(), field(&c.data, "title").to_owned(), c.lane))
        .collect();
    // Tasks the draft names that are not on this board stay listed so they
    // can be removed rather than silently kept.
    for id in &chosen {
        if !all.contains_key(id) {
            rows.push((id.clone(), String::new(), usize::MAX));
        }
    }
    rows.sort_by(|a, b| {
        let ticked = |r: &(String, String, usize)| !chosen.contains(&r.0);
        (ticked(a), a.2 == 4, a.1.to_lowercase()).cmp(&(ticked(b), b.2 == 4, b.1.to_lowercase()))
    });
    let mut next = chosen.clone();
    ScrollArea::vertical()
        .id_salt("prerequisite_list")
        .max_height(168.)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if rows.is_empty() {
                ui.weak(if q.is_empty() { "No other tasks yet" } else { "No matching tasks" });
            }
            for (id, title, lane) in &rows {
                let mut on = chosen.contains(id);
                let state = TITLES.get(*lane).copied().unwrap_or("Not on this board");
                let name = if title.is_empty() { id.as_str() } else { title.as_str() };
                if ui
                    .checkbox(&mut on, format!("{name}  ·  {state}"))
                    .on_hover_text(id.as_str())
                    .changed()
                {
                    if on {
                        next.push(id.clone());
                    } else {
                        next.retain(|x| x != id);
                    }
                }
            }
        });
    if next != chosen {
        *depends = next.join(", ");
    }
}

pub(super) fn secondary(ui: &mut egui::Ui, label: &str, ink: C) {
    ui.add(Label::new(T::new(label).color(ink)).truncate())
        .on_hover_text(label);
}
fn text_button(ui: &mut egui::Ui, label: &str, primary: bool, p: Paint, active: bool) -> bool {
    let b = if primary {
        Button::new(T::new(label).color(p.on_accent())).fill(p.accent())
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
/// Line under a card's title: where it starts and how tall each row is.
const HINT_TOP: f32 = 54.;
const HINT_ROW: f32 = 19.;
/// What the look needs to know to draw a card's body.
pub(super) struct CardFace {
    pub hue: C,
    pub owned: bool,
    pub active: bool,
    pub focus: bool,
    pub hovered: bool,
    pub done: bool,
    pub list: bool,
}
/// Finished work that waits for the owner's decision.
fn awaits_owner(c: &Card) -> bool {
    c.lane == 3 && c.data["reviewer"] == "user" && c.data["approved"].is_null()
}
fn card_height(card: &Card, list: bool) -> f32 {
    if list {
        70.
    } else if card.lane == 4 {
        44.
    } else {
        let live = at_work(&card.data);
        let chips = !signals(&card.data).is_empty() || !items(&card.data, "labels").is_empty();
        let blank = !live && card_hint(card, false).is_empty();
        (if live { 166. } else { 114. }) + if chips { CHIP_ROW } else { 0. }
            - if blank { HINT_ROW } else { 0. }
    }
}

/// Whether a turn is running whose work may be shown.
fn at_work(t: &V) -> bool {
    let job = &t["job"];
    job["state"] == "running" && job["sealed"] != 1 && job["sealed"] != true
}
/// What a comic card says.
fn card_text<'a>(item: &'a Card, crew: &crew::Crew) -> comic::board::CardText<'a> {
    let t = &item.data;
    let owner = item.owner();
    let done = item.lane == 4;
    comic::board::CardText {
        title: field(t, "title"),
        who: if owner.is_empty() {
            "Unassigned".into()
        } else {
            dashboard::sentence(owner)
        },
        look: (!owner.is_empty()).then(|| crew.look(owner)),
        hint: if done { "" } else { card_hint(item, false) },
        trouble: t["job"]["state"] == "failed",
        priority: (!done && item.priority <= 2).then_some(item.priority as u64),
        age: age(t["updated"].as_f64().unwrap_or(0.)),
        waits: awaits_owner(item),
        doing: at_work(t).then(|| activity_words(field(&t["job"], "tool"), field(&t["job"], "phase"))),
        marks: if done { 0 } else { signals(t).len() },
        tags: !done && !items(t, "labels").is_empty(),
    }
}

// The one line under the title. Dependencies, reviews and handoffs show as
// signals on the column board, so the line keeps to state and next action.
fn card_hint(item: &Card, list: bool) -> &str {
    let t = &item.data;
    let job = &t["job"];
    let active = job["state"] == "running";
    let sealed = job["sealed"] == 1 || job["sealed"] == true;
    let reason = field(job, "reason");
    if sealed {
        "Sealed review"
    } else if list && job["scope_warning"].is_string() {
        "Check delegation"
    } else if active {
        let draft = field(job, "draft");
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
    } else if item.lane == 1 && job["state"].is_null() {
        // A card can sit in Working with nothing running (moved there by
        // hand, or its turn ended); say so instead of implying progress.
        "No turn running"
    } else if item.lane == 2 && field(t, "next_action").is_empty() {
        field(t, "details")
    } else if list && !items(t, "depends_on").is_empty() {
        "Has prerequisites"
    } else if !field(t, "next_action").is_empty() {
        field(t, "next_action")
    } else {
        field(t, "details")
    }
}

pub(super) const CHIP_ROW: f32 = 22.;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Glyph {
    Changes,
    Waiting,
    Review,
    Followup,
    Transfer,
    Attachment,
    Paths,
    Scope,
}

// Card signals in order of importance. Each carries its own hover wording.
fn signals(t: &V) -> Vec<(Glyph, u64, String)> {
    let n = |key: &str| t[key].as_u64().unwrap_or(0);
    let plural = |n: u64, one: &str, many: &str| {
        if n == 1 {
            one.to_owned()
        } else {
            format!("{n} {many}")
        }
    };
    let mut out = Vec::new();
    if n("changes_requested") > 0 || t["job"]["phase"] == "correct" {
        out.push((Glyph::Changes, 1, "Changes requested".to_owned()));
    }
    let waiting = n("waiting_on");
    if waiting > 0 {
        let tip = if waiting == 1 {
            "Waiting on 1 task".to_owned()
        } else {
            format!("Waiting on {waiting} tasks")
        };
        out.push((Glyph::Waiting, waiting, tip));
    }
    let reviews = n("open_reviews");
    if reviews > 0 {
        out.push((
            Glyph::Review,
            reviews,
            plural(reviews, "1 review pending", "reviews pending"),
        ));
    }
    let followups = n("open_followups");
    if followups > 0 {
        out.push((
            Glyph::Followup,
            followups,
            plural(followups, "1 follow-up open", "follow-ups open"),
        ));
    }
    if let Some(to) = t["transfer"]["to"].as_str() {
        out.push((Glyph::Transfer, 1, format!("Handoff to @{to} pending")));
    }
    let files = n("attachments");
    if files > 0 {
        out.push((
            Glyph::Attachment,
            files,
            plural(files, "1 attachment", "attachments"),
        ));
    }
    let paths = items(t, "paths").len() as u64;
    if paths > 0 {
        let list = items(t, "paths")
            .iter()
            .filter_map(V::as_str)
            .take(6)
            .collect::<Vec<_>>()
            .join("\n");
        out.push((Glyph::Paths, paths, list));
    }
    if t["job"]["scope_warning"].is_string() {
        out.push((
            Glyph::Scope,
            1,
            "Delegation brief may narrow the work".to_owned(),
        ));
    }
    out
}

fn glyph(g: &egui::Painter, kind: Glyph, c: egui::Pos2, color: C) {
    use egui::{Shape, vec2};
    let s = egui::Stroke::new(1.3_f32, color);
    let at = |x: f32, y: f32| c + vec2(x, y);
    match kind {
        Glyph::Waiting => {
            g.circle_stroke(c, 5., s);
            g.line_segment([c, at(0., -3.3)], s);
            g.line_segment([c, at(2.4, 0.)], s);
        }
        Glyph::Review => {
            g.circle_stroke(c, 5., s);
            g.add(Shape::line(
                vec![at(-2.4, 0.), at(-0.6, 1.9), at(2.6, -2.2)],
                s,
            ));
        }
        Glyph::Changes => {
            g.add(Shape::closed_line(
                vec![at(0., -5.4), at(5.6, 4.6), at(-5.6, 4.6)],
                s,
            ));
            g.line_segment([at(0., -1.9), at(0., 1.2)], s);
            g.circle_filled(at(0., 3.), 0.8, color);
        }
        Glyph::Followup => {
            g.rect_stroke(
                egui::Rect::from_min_max(at(-5., -4.5), at(5., 2.6)),
                2.,
                s,
                egui::StrokeKind::Middle,
            );
            g.line_segment([at(-2., 2.6), at(-3.6, 5.2)], s);
        }
        Glyph::Transfer => {
            g.line_segment([at(-5., 0.), at(5., 0.)], s);
            g.add(Shape::line(
                vec![at(1.8, -3.2), at(5., 0.), at(1.8, 3.2)],
                s,
            ));
        }
        Glyph::Attachment => {
            g.rect_stroke(
                egui::Rect::from_min_max(at(-4., -5.4), at(4., 5.4)),
                1.,
                s,
                egui::StrokeKind::Middle,
            );
            g.line_segment([at(-1.8, -1.5), at(1.8, -1.5)], s);
            g.line_segment([at(-1.8, 1.5), at(1.8, 1.5)], s);
        }
        Glyph::Paths => {
            g.add(Shape::closed_line(
                vec![
                    at(-5.6, -3.6),
                    at(-1.6, -3.6),
                    at(0., -2.),
                    at(5.6, -2.),
                    at(5.6, 4.6),
                    at(-5.6, 4.6),
                ],
                s,
            ));
        }
        Glyph::Scope => {
            g.line_segment([at(-4., -5.4), at(-4., 5.4)], s);
            g.add(Shape::convex_polygon(
                vec![at(-4., -5.4), at(4.2, -3.), at(-4., -0.6)],
                color,
                egui::Stroke::NONE,
            ));
        }
    }
}

// Plain words for the running card. Display only: nothing reads this to decide anything.
pub(super) fn activity_words(tool: &str, phase: &str) -> &'static str {
    let t = tool.to_ascii_lowercase();
    let has = |keys: &[&str]| keys.iter().any(|k| t.contains(k));
    if t.is_empty() {
        return match phase {
            "deliver" => "Preparing the deliverable",
            "correct" => "Making corrections",
            "review" => "Reviewing",
            "delegate" => "Planning the assignment",
            "answer" => "Answering",
            _ => "Working",
        };
    }
    if has(&["room_"]) {
        "Updating the project"
    } else if has(&["test"]) {
        "Running tests"
    } else if has(&["web", "browser", "fetch"]) {
        "Researching online"
    } else if has(&[
        "edit",
        "write",
        "patch",
        "replace",
        "file_change",
        "notebook",
    ]) {
        "Editing files"
    } else if has(&["grep", "search", "find", "glob", "count", "defs", "uses"]) {
        "Searching"
    } else if has(&["read", "lines", "show", "outline", "view", "look"]) {
        "Reading files"
    } else if has(&["bash", "shell", "command", "powershell", "exec"]) {
        "Running a command"
    } else if has(&["agent", "task"]) {
        "Working with a helper"
    } else {
        "Using tools"
    }
}

// Tags on the left, signals on the right. Returns the y below the row.
fn chip_row(g: &egui::Painter, t: &V, x: f32, right: f32, top: f32, p: Paint) -> f32 {
    let marks = signals(t);
    let tags = items(t, "labels");
    if marks.is_empty() && tags.is_empty() {
        return top;
    }
    let cy = top + 12.;
    let small = egui::FontId::proportional(11.5);
    let mut edge = right;
    for (kind, n, _) in marks.iter().rev() {
        let tint = match kind {
            Glyph::Changes => p.stages[2],
            Glyph::Review => p.stages[3],
            _ => p.quiet,
        };
        if *n > 1 {
            let r = g.text(
                egui::pos2(edge, cy),
                egui::Align2::RIGHT_CENTER,
                n.to_string(),
                small.clone(),
                tint,
            );
            edge = r.left() - 2.;
        }
        glyph(g, *kind, egui::pos2(edge - 6., cy), tint);
        edge -= 20.;
    }
    let mut left = x;
    let mut drawn = 0;
    for tag in tags.iter().filter_map(V::as_str).take(2) {
        let text = if tag.chars().count() > 16 {
            tag.chars().take(15).collect::<String>() + "…"
        } else {
            tag.to_owned()
        };
        let galley = g.layout_no_wrap(text, small.clone(), p.ink);
        let w = galley.size().x + 12.;
        if left + w > edge - 6. {
            break;
        }
        let r = egui::Rect::from_min_size(egui::pos2(left, cy - 8.5), egui::vec2(w, 17.));
        g.rect_filled(r, 8.5, design::alpha(p.ink, if p.light { 16 } else { 22 }));
        g.galley(
            egui::pos2(left + 6., cy - galley.size().y / 2.),
            galley,
            p.ink,
        );
        left += w + 5.;
        drawn += 1;
    }
    if drawn < tags.len() && left + 24. < edge {
        g.text(
            egui::pos2(left, cy),
            egui::Align2::LEFT_CENTER,
            format!("+{}", tags.len() - drawn),
            small,
            p.quiet,
        );
    }
    top + CHIP_ROW
}

pub(super) fn age(updated: f64) -> String {
    if updated <= 0. {
        return String::new();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0., |d| d.as_secs_f64());
    let s = (now - updated).max(0.);
    if s < 60. {
        "now".into()
    } else if s < 3600. {
        format!("{}m", (s / 60.) as u64)
    } else if s < 86400. {
        format!("{}h", (s / 3600.) as u64)
    } else if s < 86400. * 60. {
        format!("{}d", (s / 86400.) as u64)
    } else {
        format!("{}mo", (s / (86400. * 30.)) as u64)
    }
}
/// A card as a row of the list, in either look, or as a cartridge in the
/// console's rack.
#[expect(clippy::too_many_arguments, reason = "One drawing with its place")]
fn rack_card(
    ui: &egui::Ui,
    g: &egui::Painter,
    q: egui::Rect,
    item: &Card,
    face: &CardFace,
    look: crew::Look,
    light: bool,
    p: Paint,
) {
    let t = &item.data;
    let name = field(t, "title");
    let job = &t["job"];
    let owner = item.owner();
    let (color, ink, list, active) = (face.hue, p.ink, face.list, face.active);
    let live = at_work(t);
    let (x, y) = (q.left() + 11., q.top() - 1.);
    if p.comic() {
        comic::board::ground(g, q, face, p);
    } else {
        console::board::card(g, q, face, p);
    }
    let font = egui::FontId::proportional;
    let done = item.lane == 4 && !list;
    let wide = list && q.width() > 355.;
    let muted = if p.comic() {
        ink
    } else {
        console::board::tape_ink(light)
    };
    let mine = awaits_owner(item);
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
        design::center(g, a, ay, "+", font(13.), p.quiet);
    } else {
        look.draw(g, p.face, center, 24.);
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
        let stamp = if list || mine {
            String::new()
        } else {
            age(t["updated"].as_f64().unwrap_or(0.))
        };
        let room = if mine && !list {
            console::board::needs_you(g, right, ay);
            90.
        } else if stamp.is_empty() {
            0.
        } else {
            g.text(
                egui::pos2(right, ay),
                egui::Align2::RIGHT_CENTER,
                &stamp,
                font(12.),
                p.quiet,
            )
            .width()
                + 8.
        };
        design::text_rect(
            g,
            design::rect(a + 17., ay - 9., right - a - 15. - room, 20.),
            &label,
            design::bold(13.),
            color,
            1,
        );
    }
    let end = if wide || done { a - 23. } else { right };
    let pips = !p.comic() && !done && item.priority <= 2;
    if pips && wide {
        console::board::pips(g, end - 4., q.center().y, item.priority);
    }
    let end = if pips { end - 38. } else { end };
    let priority = if !done && p.comic() && item.priority <= 2 {
        format!("P{}   ", item.priority)
    } else {
        String::new()
    };
    let width = end - x;
    let heading = if p.comic() {
        design::bold(14.5)
    } else {
        design::tape(12.5)
    };
    if !p.comic() {
        let single = list
            || done
            || g.layout_no_wrap(name.to_owned(), heading.clone(), ink)
                .size()
                .x
                <= width;
        let top = y + 8.;
        let tail = if pips && !wide { 38. } else { 0. };
        let height = if single { 26. } else { 38. };
        let strip = design::rect(x - 5., top, width + tail + 10., height);
        console::board::label_strip(g, strip, p);
        if pips && !wide {
            console::board::pips(g, right + 3., top + 13., item.priority);
        }
    }
    design::text_rect(
        g,
        design::rect(
            x,
            y + if p.comic() { 10. } else { 14. },
            width,
            if list || done { 21. } else { 41. },
        ),
        &format!("{priority}{name}"),
        heading,
        muted,
        if list || done { 1 } else { 2 },
    );
    if !done && (!list || wide) {
        let hint = card_hint(item, list);
        let tint = if job["state"] == "failed" {
            p.stages[2]
        } else {
            p.quiet
        };
        let rows = if hint.is_empty() && !list {
            0
        } else if live && !list {
            2
        } else {
            1
        };
        design::text_rect(
            g,
            design::rect(
                x,
                y + if list { 38. } else { HINT_TOP },
                width,
                rows as f32 * HINT_ROW,
            ),
            hint,
            font(13.),
            tint,
            rows,
        );
        let mut below = y + if list { 38. } else { HINT_TOP } + rows as f32 * HINT_ROW;
        if !list {
            below = chip_row(g, t, x, right, below, p);
        }
        if live && !list {
            let detail = activity_words(field(job, "tool"), field(job, "phase"));
            g.hline(x..=right, below + 7., (1., p.line));
            design::text_rect(
                g,
                design::rect(x, below + 15., width, 19.),
                detail,
                font(12.5),
                color,
                1,
            );
        }
    }
}
pub(super) fn task_row(
    ui: &mut egui::Ui,
    item: &Card,
    selected: bool,
    p: Paint,
    list: bool,
    crew: &crew::Crew,
    placed: Option<&super::board_motion::Placed>,
) -> bool {
    let height = if list || !p.comic() {
        card_height(item, list)
    } else {
        ui.available_height()
    };
    let b = design::block(ui, height);
    if !ui.is_rect_visible(b) {
        return false;
    }
    let light = p.light;
    // Cartridges are dark in either finish.
    let p = if p.comic() { p } else { p.on_dark() };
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
    // The hit area stays at the card's real place; only the drawing moves.
    let (b, alpha, cue, changed) =
        placed.map_or((b, 1., false, 0.), |m| (m.rect, m.alpha, m.cue, m.changed));
    let mut g = ui.painter().with_clip_rect(b.intersect(ui.clip_rect()));
    g.set_opacity(alpha);
    let owner = item.owner();
    let look = crew.look(owner);
    // Tints on comic paper start from the bright colours.
    let color = if owner.is_empty() {
        p.quiet
    } else {
        look.hue(p.light && !p.comic())
    };
    let job = &t["job"];
    let active = job["state"] == "running";
    let sealed = job["sealed"] == 1 || job["sealed"] == true;
    let ink = p.ink;
    let q = b.shrink(1.);
    let face = CardFace {
        hue: color,
        owned: !owner.is_empty(),
        active,
        focus: res.has_focus() || selected,
        hovered: res.hovered(),
        done: item.lane == 4,
        list,
    };
    if p.comic() && !list {
        let text = card_text(item, crew);
        comic::board::card(&g, q, &face, &text, p, |left, right, top| {
            chip_row(&g, t, left, right, top, p);
        });
    } else {
        rack_card(ui, &g, q, item, &face, look, light, p);
    }
    // Arrival cue (pre-Rust .bd-motion-cue) and the changed ring (.bd-card-changed).
    if cue {
        g.rect_stroke(b, 10., (2., p.accent()), egui::StrokeKind::Inside);
    } else if changed > 0. {
        let reduced = ui.style().animation_time == 0.;
        g.rect_stroke(
            b,
            10.,
            (
                if reduced { 1. } else { 2. },
                design::alpha(p.accent(), (changed * 255.) as u8),
            ),
            egui::StrokeKind::Inside,
        );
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
        for (_, _, tip) in signals(t) {
            ui.label(tip);
        }
        if !items(t, "labels").is_empty() {
            let tags: Vec<_> = items(t, "labels").iter().filter_map(V::as_str).collect();
            ui.weak(tags.join(" · "));
        }
        ui.weak(format!(
            "#{}",
            item.id().chars().take(8).collect::<String>()
        ));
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
    /// The row above the columns: the filter, what is shown, and a new task.
    fn board_tools(&mut self, ui: &mut egui::Ui, p: Paint, compact: bool, narrow: bool) {
        ui.horizontal_wrapped(|ui| {
            if !narrow {
                ui.label(design::page_title(p, "Board", 23.));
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
            if !self.list {
                self.views.column_pickers(ui, &self.board, &self.filter);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if text_button(
                    ui,
                    "+  New task",
                    true,
                    p,
                    self.available(),
                ) {
                    self.new_task();
                }
                if ui
                    .button(if self.list { "Columns" } else { "List" })
                    .clicked()
                {
                    self.list = !self.list;
                }
                if !compact
                    && !self.list
                    && ui
                        .add(design::toggle(self.fit_lanes, "Fit lanes"))
                        .on_hover_text("Show only lanes that have cards. Every lane returns while you drag.")
                        .clicked()
                {
                    self.fit_lanes = !self.fit_lanes;
                }
                if !narrow
                    && !self.list
                    && ui
                        .add(design::toggle(self.following, "Follow"))
                        .on_hover_text("Follow active cards")
                        .clicked()
                {
                    self.following = !self.following;
                    self.followed.clear();
                }
            });
        });
    }
    pub(super) fn board_view(&mut self, ui: &mut egui::Ui, p: Paint) {
        // Five columns stay down to about 760 px of window; lane tabs only below that.
        let compact = ui.available_width() < 700.;
        let narrow = ui.available_width() < 535.;
        if self.native {
            let frame = if p.comic() {
                Frame::new()
                    .fill(p.base)
                    .inner_margin(Margin::symmetric(0, 6))
            } else {
                design::boxed(p, 12).outer_margin(Margin {
                    top: 12,
                    ..Default::default()
                })
            };
            egui::TopBottomPanel::bottom("board-goal")
                .frame(frame)
                .show_separator_line(p.comic())
                .resizable(false)
                .show_inside(ui, |ui| {
                    self.goal_input(ui, p, true);
                });
        }
        if p.comic() {
            self.board_tools(ui, p, compact, narrow);
        } else {
            design::boxed(p, 12).show(ui, |ui| self.board_tools(ui, p, compact, narrow));
        }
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
        let heading = |ui: &mut egui::Ui, i: usize, n: usize, name: &str, roll: (f32, f32)| {
            let (r, res) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 37.), Sense::hover());
            let words = format!("{name}, {n} {}", if n == 1 { "card" } else { "cards" });
            res.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &words));
            let g = ui.painter();
            if p.comic() {
                comic::board::heading(g, r, name, n, roll, p);
            } else {
                console::board::heading(g, r, name, n, p.on_dark().stages[i], roll, p);
            }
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
                    heading(ui, i, lane.len(), title, (0., 1.));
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
                                if task_row(
                                    ui,
                                    c,
                                    self.selected == c.id(),
                                    p,
                                    true,
                                    &self.crew,
                                    None,
                                ) {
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
            self.motion.begin(&self.board.stream);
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
            let approval = self.native && egui::DragAndDrop::payload::<String>(ui.ctx())
                .and_then(|id| self.board.all.get(id.as_str()))
                .is_some_and(|c| approves_on_move(c, 4));
            if compact {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().button_padding.x = 6.;
                    for (i, name) in TITLES.iter().enumerate() {
                        let n = self.board.lanes[i]
                            .iter()
                            .filter(|c| self.views.keeps(c))
                            .count();
                        let name = if i == 4 && approval { "Approve" } else { *name };
                        let s = format!("{name}  {n}");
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
            let dragging = egui::DragAndDrop::has_payload_of_type::<String>(ui.ctx());
            let mut shown: Vec<usize> = if compact {
                vec![self.lane]
            } else if self.fit_lanes && !dragging {
                (0..LANES.len())
                    .filter(|&i| self.board.lanes[i].iter().any(|c| self.views.keeps(c)))
                    .collect()
            } else {
                (0..LANES.len()).collect()
            };
            if shown.is_empty() {
                shown.push(0);
            }
            if !p.comic() {
                ui.spacing_mut().item_spacing.x = console::board::GAP;
            }
            ui.columns(shown.len(), |cols| {
                for (j, cell) in cols.iter_mut().enumerate() {
                    let i = shown[j];
                    let kept: Vec<_>;
                    let lane = if self.views.filtering() {
                        kept = self.board.lanes[i]
                            .iter()
                            .filter(|c| self.views.keeps(c))
                            .cloned()
                            .collect();
                        &kept
                    } else {
                        &self.board.lanes[i]
                    };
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
                    if p.comic() {
                        comic::board::column(g, zone, over, p);
                    } else {
                        console::board::column(g, zone, p.stages[i], over, p);
                    }
                    let inside = if p.comic() {
                        Margin::symmetric(8, 3)
                    } else {
                        console::board::INSIDE
                    };
                    Frame::new()
                        .inner_margin(inside)
                        .show(cell, |ui| {
                            ui.set_width(ui.available_width());
                            if !compact {
                                let roll = self.motion.count(ui, i, lane.len());
                                let name = if i == 4 && approval { "Approve" } else { TITLES[i] };
                                heading(ui, i, lane.len(), name, roll);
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
                                    if ui.button(name).clicked() {
                                        self.show_done = !self.show_done;
                                    }
                                });
                                if !self.show_done {
                                    return;
                                }
                            }
                            if lane.is_empty() {
                                if i == 0 && self.filter.is_empty() && !self.views.filtering() {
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
                                } else if !self.filter.is_empty() || self.views.filtering() {
                                    ui.weak("No matches");
                                }
                                return;
                            }
                            ScrollArea::vertical()
                                .id_salt(("lane", i))
                                .max_height((zone.bottom() - ui.cursor().top() - f32::from(inside.bottom).max(4.)).max(1.))
                                .auto_shrink([false, false])
                                .show_viewport(ui, |ui, view| {
                                    let gap = ui.spacing().item_spacing.y;
                                    let top = ui.cursor().min;
                                    let width = ui.available_width();
                                    let mut y = 0.;
                                    for c in lane {
                                        let h = if p.comic() {
                                            card_text(c, &self.crew).height(ui.painter(), width - 2., p) + 2.
                                        } else {
                                            card_height(c, false)
                                        };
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
                                            let tint = if c.owner().is_empty() {
                                                p.quiet
                                            } else {
                                                self.crew.look(c.owner()).hue(p.light)
                                            };
                                            let placed = self.motion.place(ui, c, rect, y, tint);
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
                                                        Some(&placed),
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
            if let Some(text) = self.motion.fly(ui, p) {
                // Pre-Rust off-screen notice: the moved card landed out of view.
                let area = ui.max_rect();
                let g = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::new("board-notice"),
                ));
                let galley = g.layout_no_wrap(text, egui::FontId::proportional(13.), p.ink);
                let size = galley.size() + egui::vec2(24., 12.);
                let r = egui::Rect::from_center_size(
                    egui::pos2(area.center().x, area.bottom() - 10. - size.y / 2.),
                    size,
                );
                g.rect(r, 8., p.layer(), (1., p.line), egui::StrokeKind::Inside);
                g.galley(r.min + egui::vec2(12., 6.), galley, p.ink);
            }
            self.undo_notice(ui, p);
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
                && (self.note.is_empty() || id != self.selected)
                && c.data["job"]["state"] != "running"
            {
                self.move_card(&c, i);
            } else if c.lane == 4
                || c.lane == 3 && !(i == 4 && c.data["approved"].is_string())
                || i == 3
                || i == 4 && !c.data["approved"].is_string()
                || i == 1 && c.owner().is_empty()
                || !self.note.is_empty() && id == self.selected
            {
                self.open_task(&id, 4);
            } else {
                self.change(json!({"action":"update","task_id":id,"status":LANES[i],"update":format!("Moved to {}",TITLES[i])}));
            }
        }
    }

    /// Moves a card through the room's one move operation and offers Undo
    /// once the room confirms it. Goal moves reach the whole goal tree, so
    /// they are changed back from the goal bar instead.
    pub(super) fn move_card(&mut self, c: &Card, lane: usize) {
        if lane == DELETE_CARD {
            self.control("delete_card", "", json!({"task_id":c.id()}));
        } else {
            self.control("move_card", "", json!({"task_id":c.id(),"status":LANES[lane]}));
        }
        self.motion.undo = (lane == DELETE_CARD || self.runtime["goal"]["id"] != c.id()).then(|| {
            super::board_motion::MoveUndo {
                task: c.id().to_owned(),
                title: field(&c.data, "title").to_owned(),
                to: lane,
                confirmed: false,
                shown: None,
            }
        });
    }

    fn undo_notice(&mut self, ui: &mut egui::Ui, p: Paint) {
        const SHOWN: f64 = 6.;
        let now = ui.input(|i| i.time);
        let Some(u) = self.motion.undo.as_mut().filter(|u| u.confirmed) else {
            return;
        };
        let since = *u.shown.get_or_insert(now);
        if now - since > SHOWN {
            self.motion.undo = None;
            return;
        }
        let area = ui.max_rect();
        let text = if u.to == DELETE_CARD {
            format!("Deleted “{}”", u.title)
        } else {
            format!("Moved “{}” to {}", u.title, TITLES[u.to])
        };
        let task = u.task.clone();
        let mut undo = false;
        let shown = egui::Area::new(egui::Id::new("board-undo"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(egui::pos2(area.center().x, area.bottom() - 46.))
            .show(ui.ctx(), |ui| {
                design::boxed(p, 10)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(Label::new(T::new(text).color(p.ink)).truncate());
                            undo = ui.button("Undo").clicked();
                        });
                    });
            });
        if shown.response.contains_pointer() {
            // Keep it while the pointer is on it.
            if let Some(u) = self.motion.undo.as_mut() {
                u.shown = Some(now);
            }
        }
        if undo {
            self.motion.undo = None;
            self.control("undo_move", "", json!({"task_id":task}));
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64((SHOWN - (now - since)).max(0.05)));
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
                                ui.label("Pairing code, valid for 5 minutes");
                                ui.horizontal(|ui|{
                                    ui.monospace(key);
                                    if ui.small_button("Copy code").clicked(){ui.ctx().copy_text(key.into());}
                                });
                                ui.collapsing("How to pair",|ui|{
                                    ui.small("On the signed-in Hyper-V host, open the ZeroCollab installation folder and run the pairing script with a PowerShell Direct session to this VM, then enter the code.");
                                    ui.monospace(".\\Connect-ZeroCollabTeam.ps1 -Session $guest");
                                });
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
                    if ui.button("Delete").clicked(){
                        self.move_card(&c, DELETE_CARD);
                    }
                    if c.lane==4{
                        if ui.button("Reopen").clicked(){self.move_card(&c,0);}
                        if ui.button("Archive").clicked(){self.control("archive_card","",json!({"task_id":c.id()}));}
                    }else{
                        ui.menu_button("Move to",|ui|{
                            for (i,stage) in TITLES.iter().enumerate(){
                                let label = if approves_on_move(&c, i) { "Approve and close" } else { *stage };
                                if i!=c.lane && ui.button(label).clicked(){
                                    self.move_card(&c,i);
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
                    if self.native && c.lane==1 && t["job"].is_null() {
                        ui.label(if c.owner().is_empty(){"No turn is running. Assign an owner to start one."}else{"No turn is running for this task."});
                    }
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
                    let own=self.draft.editing.as_ref().map(|t|field(t,"id").to_owned());
                    prerequisites(ui,&mut self.draft.depends,&self.board.all,own.as_deref());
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
