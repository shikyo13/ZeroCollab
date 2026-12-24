//! History on the console: the count of finished tasks on a display, every
//! event on a tape, and a jog wheel that runs along it.
use super::{
    super::{
        clock::Moment,
        history::{Act, Past, people},
        story::Event,
    },
    written::Written,
    *,
};
use design::{hit, rect};
use egui::Ui;

const GAP: f32 = 12.;
const PAD: Vec2 = vec2(20., 14.);
/// Width at which the jog wheel sits beside the chart, and its module.
const BESIDE: f32 = 760.;
const DECK: (f32, f32) = (300., 460.);
/// Height of the chart and the tape, and least height of the whole page.
const CHART: f32 = 0.42;
const TAPE_HEIGHT: f32 = 54.;
const LEAST: f32 = 560.;
const ROW: f32 = 21.;
const WHEEL: f32 = 170.;
/// Turn of the wheel from one event to the next, radians.
const NOTCH: f32 = PI / 8.;
/// Points of scrolling from one event to the next.
const SCROLL: f32 = 40.;

pub fn draw(ui: &mut Ui, past: &Past, themes: &mut dyn FnMut(&mut Ui), p: Paint) -> Option<Act> {
    let area = ui.available_rect_before_wrap();
    let tall = area.height().max(LEAST);
    let (left, right) = if area.width() >= BESIDE {
        let deck = (area.width() * 0.36).clamp(DECK.0, DECK.1);
        let x = area.right() - deck;
        (
            rect(area.left(), area.top(), area.width() - deck - GAP, tall),
            rect(x, area.top(), deck, tall),
        )
    } else {
        let one = rect(area.left(), area.top(), area.width(), LEAST);
        (one, one.translate(vec2(0., LEAST + GAP)))
    };
    let act = record(ui, left, past, themes, p);
    let act = deck(ui, right, past, p).or(act);
    ui.advance_cursor_after_rect(left.union(right));
    act
}
/// A module at `r`. Returns the room inside it.
fn part(ui: &Ui, r: Rect, words: [&str; 3], p: Paint) -> Rect {
    module(ui.painter(), r, p);
    screws(ui.painter(), r, p);
    let inner = r.shrink2(PAD);
    heading(ui.painter(), inner, words, None, p);
    inner.with_min_y(inner.top() + 28.)
}
fn record(
    ui: &mut Ui,
    r: Rect,
    past: &Past,
    themes: &mut dyn FnMut(&mut Ui),
    p: Paint,
) -> Option<Act> {
    let of = format!("{} of {}", past.finished.len(), past.total);
    let inner = part(ui, r, ["", "Tasks done", &of], p);
    let glass = rect(inner.left(), inner.top(), inner.width(), r.height() * CHART);
    let mut act = chart(ui, glass, past, p);

    let below = inner.with_min_y(glass.bottom() + 14.);
    let count = match past.events.len() {
        1 => "1 event".into(),
        n => format!("{n} events"),
    };
    heading(ui.painter(), below, ["", "Tape", &count], None, p);
    let strip = rect(below.left(), below.top() + 26., below.width(), TAPE_HEIGHT);
    act = tape(ui, strip, past).or(act);
    let keys = rect(strip.left(), strip.bottom() + 12., strip.width(), 32.);
    let shown = ui.scope_builder(egui::UiBuilder::new().max_rect(keys), |ui| themes(ui));
    let log = inner.with_min_y(shown.response.rect.bottom() + 12.);
    log_lines(ui, log, past, p).or(act)
}
fn chart(ui: &Ui, r: Rect, past: &Past, p: Paint) -> Option<Act> {
    let name = format!("Tasks done: {} of {}", past.finished.len(), past.total);
    let res = hit(ui, r, &name, "climb");
    let g = ui.painter().clone();
    let g = &g;
    display(g, r, p);
    let inner = Rect::from_min_max(r.min + vec2(46., 34.), r.max - vec2(24., 32.));
    let plot = past.plot(inner);
    let left = egui::Align2::LEFT_CENTER;
    let right = egui::Align2::RIGHT_CENTER;
    let faint = design::alpha(DISPLAY_DIM, 70);
    for &(y, n) in &plot.grid {
        let across = [pos2(inner.left(), y), pos2(inner.right(), y)];
        g.extend(Shape::dashed_line(
            &across,
            Stroke::new(1_f32, faint),
            2.,
            5.,
        ));
        lit(
            g,
            pos2(inner.left() - 10., y),
            right,
            &n.to_string(),
            12.5,
            DISPLAY_DIM,
        );
    }
    if plot.whole {
        g.hline(inner.x_range(), plot.top, (6., design::alpha(GREEN, 40)));
        g.hline(inner.x_range(), plot.top, (2., GREEN));
    }
    lit(
        g,
        pos2(inner.left() + 2., plot.top - 12.),
        left,
        &plot.heading.to_uppercase(),
        13.,
        GREEN,
    );
    if let Some(x) = plot.mark {
        g.vline(x, inner.y_range(), (5_f32, design::alpha(ORANGE, 60)));
        g.vline(x, inner.y_range(), (1.5_f32, ORANGE));
    }
    for (width, strength) in [(9f32, 22), (5., 60), (2.5, 255)] {
        let beam = Stroke::new(width, design::alpha(DISPLAY_INK, strength));
        g.add(Shape::line(plot.line.clone(), beam));
    }
    for &(at, _) in &plot.dots {
        g.circle_filled(at, 4.5, AMBER);
    }
    // Where points crowd, the newest keeps its words.
    let mut free = f32::INFINITY;
    for &(at, n) in plot.dots.iter().rev() {
        let x = (at.x - 6.).max(inner.left() + 44.);
        if x <= free {
            let words = format!("{n} DONE");
            lit(g, pos2(x, at.y - 13.), right, &words, 13., DISPLAY_INK);
            free = x - 58.;
        }
    }
    let y = r.bottom() - 17.;
    let from = Moment::at(past.from)
        .beside(Moment::at(past.now))
        .to_uppercase();
    lit(g, pos2(inner.left(), y), left, &from, 12.5, DISPLAY_DIM);
    lit(g, pos2(inner.right(), y), right, "NOW", 12.5, DISPLAY_DIM);
    past.press(res, inner)
}
/// Colour of the person behind an event.
fn hue(e: &Event, past: &Past) -> C {
    if e.who == "user" {
        DISPLAY_INK
    } else {
        past.crew.look(&e.who).hue(false)
    }
}
/// Every event as a mark on a strip of tape, evenly spaced.
fn tape(ui: &Ui, r: Rect, past: &Past) -> Option<Act> {
    const DARK: C = C::from_rgb(0x2c, 0x1f, 0x16);
    const PALE: C = C::from_rgb(0x3a, 0x2a, 0x1e);
    /// Width of a mark, and most of its step it may fill.
    const MARK: f32 = 14.;
    const FILL: f32 = 0.7;
    let res = hit(ui, r, "Tape of events", "tape");
    let g = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    g.rect_filled(r, 4., DARK);
    let mut x = r.left();
    while x < r.right() {
        g.rect_filled(rect(x, r.top(), 2., r.height()), 0., PALE);
        x += 4.;
    }
    g.hline(r.x_range(), r.top() + 1., (3., C::from_black_alpha(120)));
    let n = past.events.len();
    let step = r.width() / n.max(1) as f32;
    let width = (step * FILL).clamp(1.5, MARK);
    for (i, e) in past.events.iter().enumerate() {
        let at = pos2(r.left() + (i as f32 + 0.5) * step, r.center().y);
        let mark = Rect::from_center_size(at, vec2(width, r.height() - 18.));
        let c = hue(e, past);
        if width > 6. {
            g.rect_filled(mark.expand(2.), 4., design::alpha(c, 50));
        }
        g.rect_filled(mark, 3., c);
        if i == past.chosen {
            g.rect_stroke(mark.expand(3.), 5., (3., C::WHITE), StrokeKind::Outside);
        }
    }
    let x = res.interact_pointer_pos()?.x;
    let i = ((x - r.left()) / step).max(0.) as usize;
    let e = past.events.get(i.min(n.checked_sub(1)?))?;
    // The tape can be scrubbed as well as pressed.
    let held = res.clicked() || res.is_pointer_button_down_on();
    (held && i != past.chosen).then_some(Act::Choose(e.id))
}
/// The events around the chosen one, a line each.
fn log_lines(ui: &Ui, r: Rect, past: &Past, p: Paint) -> Option<Act> {
    if r.height() < ROW * 2. + 14. {
        return None;
    }
    let g = ui.painter();
    display(g, r, p);
    let inner = r.shrink2(vec2(12., 8.));
    let rows = (inner.height() / ROW) as usize;
    if past.events.is_empty() {
        lit_text(g, inner, "NOTHING RECORDED YET", 13., DISPLAY_DIM, 1);
        return None;
    }
    // Newest at the top, with the chosen line kept in view.
    let back = past.events.len() - 1 - past.chosen;
    let first = back.saturating_sub(rows / 2);
    let first = first.min(past.events.len().saturating_sub(rows));
    let mut act = None;
    for (i, e) in past.events.iter().rev().skip(first).take(rows).enumerate() {
        let b = rect(
            inner.left(),
            inner.top() + i as f32 * ROW,
            inner.width(),
            ROW,
        );
        let says = e.says();
        let name = format!("{}, {}: {says}", e.beat.name(), past.when(e));
        let res = hit(ui, b, &name, ("moment", e.id)).on_hover_text(&name);
        let on = first + i == back;
        if on || res.hovered() {
            let strength = if on { 34 } else { 16 };
            g.rect_filled(b.expand2(vec2(5., 0.)), 2., C::from_white_alpha(strength));
        }
        let mut x = inner.left();
        for (width, text, c) in [
            (112., past.when(e), DISPLAY_DIM),
            (148., people(e), hue(e, past)),
            (92., e.beat.name().to_owned(), AMBER),
            (f32::INFINITY, says, DISPLAY_INK),
        ] {
            let end = (x + width - 8.).min(inner.right());
            if end <= x {
                break;
            }
            let cell = rect(x, b.top() + 2., end - x, ROW);
            lit_text(g, cell, &text.to_uppercase(), 13., c, 1);
            x += width;
        }
        if res.clicked() {
            act = Some(Act::Choose(e.id));
        }
    }
    act
}

/// The wheel, the time it stands at, and what happened then.
fn deck(ui: &mut Ui, r: Rect, past: &Past, p: Paint) -> Option<Act> {
    const CLOCK: f32 = 84.;
    const KEYS: f32 = 42.;
    let inner = part(ui, r, ["", "Jog", ""], p);
    let top = rect(inner.left(), inner.top(), inner.width(), CLOCK);
    let g = ui.painter().clone();
    display(&g, top, p);
    let event = past.event();
    if let Some(e) = event {
        let when = Moment::at(e.time);
        const DIGITS: f32 = 50.;
        let time = when.time();
        let w = segment_width(&time, DIGITS);
        let at = pos2(top.center().x - w / 2., top.center().y - DIGITS / 2.);
        digits(&g, at, DIGITS, &time, DISPLAY_INK);
        let date = when.date().to_uppercase();
        let corner = top.right_top() + vec2(-12., 14.);
        lit(
            &g,
            corner,
            egui::Align2::RIGHT_CENTER,
            &date,
            12.5,
            DISPLAY_DIM,
        );
        let place = format!("{} / {}", past.chosen + 1, past.events.len());
        let corner = top.left_top() + vec2(12., 14.);
        lit(
            &g,
            corner,
            egui::Align2::LEFT_CENTER,
            &place,
            12.5,
            DISPLAY_DIM,
        );
    }
    let size = WHEEL.min(inner.width() - 20.);
    let at = pos2(inner.center().x, top.bottom() + 18. + size / 2.);
    let mut act = wheel(ui, at, size, past, p);

    let keys = rect(
        inner.left(),
        inner.bottom() - KEYS - 2.,
        inner.width(),
        KEYS,
    );
    let glass = Rect::from_min_max(
        pos2(inner.left(), at.y + size / 2. + 20.),
        pos2(inner.right(), keys.top() - 14.),
    );
    display(&g, glass, p);
    if let Some(e) = event {
        let mut all = Written::new(glass.width());
        let mut line = |s: &str, font: egui::FontId, c: C| {
            let y = if all.height > 0. { all.height + 5. } else { 0. };
            all.put(&g, vec2(0., y), all.width, s, (font, c));
        };
        let head = format!("{} · {}", e.beat.name(), people(e)).to_uppercase();
        line(&head, design::lit(14.), hue(e, past));
        line(&e.title.to_uppercase(), design::lit(14.), AMBER);
        if !e.text.is_empty() {
            line(&e.text, mono(13.), DISPLAY_INK);
            all.plain();
        }
        all.show(ui, egui::Id::new(("jog", e.id)), glass, |_, _| {});
    }

    let w = (keys.width() - 16.) / 3.;
    let place = |i: usize| rect(keys.left() + i as f32 * (w + 8.), keys.top(), w, KEYS);
    let more = past.chosen + 1 < past.events.len();
    for (i, name, now, free) in [
        (0, "Earlier", Act::Step(-1), past.chosen > 0),
        (1, "Later", Act::Step(1), more),
    ] {
        ui.add_enabled_ui(free, |ui| {
            if design::button(ui, place(i), name, "", p, design::Use::Plain) {
                act = Some(now);
            }
        });
    }
    if let Some(e) = event.filter(|e| !e.task.is_empty())
        && design::button(ui, place(2), "Open task", "", p, design::Use::Main)
    {
        act = Some(Act::Open(e.task.clone()));
    }
    act
}
/// The jog wheel: drag around it or scroll over it to run along the tape.
fn wheel(ui: &Ui, at: Pos2, size: f32, past: &Past, p: Paint) -> Option<Act> {
    let r = Rect::from_center_size(at, Vec2::splat(size));
    let name = "Jog wheel: drag or scroll to move through the events";
    let id = ui.id().with("jog-wheel");
    let res = ui
        .interact(r, id, egui::Sense::click_and_drag())
        .on_hover_text(name)
        .on_hover_cursor(egui::CursorIcon::Grab);
    res.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Slider, true, name));
    let turned =
        ui.ctx()
            .animate_value_with_time(id.with("angle"), past.chosen as f32 * NOTCH, 0.18);
    // Travel that has not reached the next event yet.
    let left = id.with("travel");
    let mut travel = ui.data(|d| d.get_temp::<f32>(left)).unwrap_or(0.);
    if let Some(now) = res.interact_pointer_pos().filter(|_| res.dragged()) {
        let before = now - res.drag_delta();
        let (a, b) = ((before - at).angle(), (now - at).angle());
        let swept = (b - a + PI).rem_euclid(PI * 2.) - PI;
        travel += swept / NOTCH;
    } else if res.hovered() {
        // The page must not scroll as well.
        let rolled = ui
            .ctx()
            .input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
        travel -= rolled / SCROLL;
    } else {
        travel = 0.;
    }
    let steps = travel.trunc();
    ui.data_mut(|d| d.insert_temp(left, travel - steps));
    jog(ui.painter(), at, size, turned + (travel - steps) * NOTCH, p);
    (steps != 0.).then_some(Act::Step(steps as isize))
}
