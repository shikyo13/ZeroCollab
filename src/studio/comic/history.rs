//! History in the comic: the climb to a finished project, a strip of what
//! happened, and the chosen moment as a panel.
use super::{
    super::{
        history::{Act, Past, people},
        home::Art,
        story::Event,
    },
    speech::Teller,
    *,
};
use design::{alpha, hit, rect};
use egui::ScrollArea;

const GAP: f32 = 12.;
/// Height of the chart, the strip and the chosen panel, at the least.
const CHART: f32 = 184.;
const STRIP: f32 = 158.;
const PANEL: f32 = 212.;
/// A card of the strip.
const CARD: Vec2 = vec2(204., 138.);
/// Room around the chart for its names.
const LEFT: f32 = 46.;
const RIGHT: f32 = 26.;
const TOP: f32 = 40.;
const FOOT: f32 = 32.;

pub fn draw(
    ui: &mut Ui,
    past: &Past,
    art: &Art,
    themes: &mut dyn FnMut(&mut Ui),
    p: Paint,
) -> Option<Act> {
    let c = Palette::new(p.look);
    let fixed = CHART + STRIP + PANEL + 38. + GAP * 3.;
    let spare = (ui.available_height() - fixed).max(0.);
    let r = design::block(ui, CHART + spare * 0.6);
    let mut act = chart(ui, r.with_max_x(r.right() - 4.), past, &c);
    ui.add_space(2.);
    themes(ui);
    if past.events.is_empty() {
        ui.colored_label(p.quiet, "Nothing recorded yet.");
        return act;
    }
    act = strip(ui, past, p, &c).or(act);
    if let Some(e) = past.event() {
        act = moment(ui, PANEL + spare * 0.4, e, past, art, &c).or(act);
    }
    act
}

/// Tasks finished over time, against the line for all of them.
fn chart(ui: &mut Ui, r: Rect, past: &Past, c: &Palette) -> Option<Act> {
    let name = format!("Tasks done: {} of {}", past.finished.len(), past.total);
    let res = hit(ui, r, &name, "climb");
    let ground = if c.day() {
        rgb(0xe6f0ff)
    } else {
        rgb(0x243352)
    };
    let inner = Rect::from_min_max(r.min + vec2(LEFT, TOP), r.max - vec2(RIGHT, FOOT));
    let plot = past.plot(inner);
    let green = if c.day() { rgb(0x1f8a47) } else { c.green };
    panel(ui.painter(), r, ground, c, |g| {
        halftone(g, r, alpha(c.ink, TONE / 2));
        let dash = Stroke::new(1.5_f32, alpha(c.words, 60));
        for &(y, n) in &plot.grid {
            let across = [pos2(inner.left(), y), pos2(inner.right(), y)];
            g.extend(Shape::dashed_line(&across, dash, 6., 5.));
            design::right(
                g,
                inner.left() - 9.,
                y,
                n.to_string(),
                lettering(17.),
                c.words,
            );
        }
        if plot.whole {
            g.hline(inner.x_range(), plot.top, (3., green));
        }
        let words = g.layout_job(lettered(&plot.heading, 20., green, 0.04));
        g.galley(
            pos2(inner.left() + 4., plot.top - words.size().y - 1.),
            words,
            green,
        );
        if let Some(x) = plot.mark {
            let up = [pos2(x, inner.top()), pos2(x, inner.bottom())];
            g.extend(Shape::dashed_line(&up, Stroke::new(3_f32, c.blue), 7., 5.));
        }
        // One stroke in ink under a thinner one in red, like an inked line.
        g.add(Shape::line(plot.line.clone(), Stroke::new(8_f32, c.ink)));
        g.add(Shape::line(plot.line.clone(), Stroke::new(4_f32, c.red)));
        for &(at, _) in &plot.dots {
            g.circle(at, 7., c.yellow, (3., c.ink));
        }
        // Where points crowd, the newest keeps its words.
        let mut free = f32::INFINITY;
        for &(at, n) in plot.dots.iter().rev() {
            let done = format!("{n} done");
            let words = g.layout_job(lettered(&done, 19., c.words, 0.03));
            let x = (at.x - words.size().x - 6.).max(inner.left() + 10.);
            if x + words.size().x <= free {
                free = x;
                g.galley(pos2(x, at.y - words.size().y - 5.), words, c.words);
            }
        }
        let y = inner.bottom() + 17.;
        let end = super::super::clock::Moment::at(past.now);
        let from = super::super::clock::Moment::at(past.from).beside(end);
        design::label(g, inner.left(), y, from, hand(15.), c.words);
        design::right(g, inner.right(), y, "Now", hand(15.), c.words);
    });
    past.press(res, inner)
}

/// What happened, oldest to newest, as cards side by side.
fn strip(ui: &mut Ui, past: &Past, p: Paint, c: &Palette) -> Option<Act> {
    let step = CARD.x + GAP;
    let width = past.events.len() as f32 * step;
    let mut act = None;
    ScrollArea::horizontal()
        .id_salt("events")
        .stick_to_right(true)
        .auto_shrink([false, true])
        .show_viewport(ui, |ui, view| {
            let (all, _) = ui.allocate_exact_size(vec2(width, STRIP), Sense::hover());
            let place =
                |i: usize| Rect::from_min_size(all.min + vec2(i as f32 * step + 5., 5.), CARD);
            if past.seek {
                ui.scroll_to_rect(place(past.chosen).expand(GAP), Some(egui::Align::Center));
            }
            let first = (view.left() / step).max(0.) as usize;
            let shown = (view.width() / step) as usize + 2;
            for (i, e) in past.events.iter().enumerate().skip(first).take(shown) {
                if card(ui, place(i), e, past, i == past.chosen, p, c) {
                    act = Some(Act::Choose(e.id));
                }
            }
        });
    act
}
/// Colour of the person behind an event.
fn hue(e: &Event, past: &Past, c: &Palette) -> C {
    if e.who == "user" {
        c.caption
    } else {
        c.wash(past.crew.look(&e.who).hue(false))
    }
}
fn card(ui: &Ui, r: Rect, e: &Event, past: &Past, on: bool, p: Paint, c: &Palette) -> bool {
    let says = e.says();
    let name = format!("{}, {}: {says}", e.beat.name(), past.when(e));
    let res = hit(ui, r, &name, ("moment", e.id));
    let g = ui.painter();
    let press = if res.is_pointer_button_down_on() {
        Press::Down
    } else if res.hovered() {
        Press::Hover
    } else {
        Press::Up
    };
    let body = card_key(g, r, press, c);
    let face = body.shrink(LINE_INK);
    g.rect_filled(face, 0., hue(e, past, c));
    halftone(g, face, alpha(c.ink, TONE));
    let ink = if e.who == "user" { c.ink } else { c.words };
    let tag = g.layout_job(lettered(e.beat.name(), 16., c.words, 0.04));
    let plate = Rect::from_min_size(face.min + vec2(9., 9.), tag.size() + vec2(12., 5.));
    g.rect(plate, 0., c.balloon, (2., c.ink), StrokeKind::Inside);
    g.galley(plate.center() - tag.size() / 2., tag, c.words);
    design::right(
        g,
        face.right() - 9.,
        plate.center().y,
        past.when(e),
        hand(15.),
        ink,
    );
    let words = rect(
        face.left() + 10.,
        plate.bottom() + 7.,
        face.width() - 20.,
        52.,
    );
    design::text_rect(g, words, &says, hand(15.5), ink, 2);
    let at = face.left_bottom() + vec2(20., -17.);
    who(g, at, 26., e, past, p, c);
    let title = rect(at.x + 20., at.y - 10., face.right() - at.x - 28., 20.);
    design::line_in(g, title, &e.title, hand(14.), ink);
    if on {
        g.rect_stroke(body.expand(3.), 0., (4., c.blue), StrokeKind::Middle);
    }
    res.clicked()
}
fn who(g: &Painter, at: Pos2, size: f32, e: &Event, past: &Past, p: Paint, c: &Palette) {
    if e.who == "user" {
        you(g, at, size, "user", c);
    } else {
        mug(g, at, size, past.crew.look(&e.who), p, c);
    }
}

/// The chosen event, told by whoever did it, in a panel as high as `usual` or
/// as its words need.
fn moment(ui: &mut Ui, usual: f32, e: &Event, past: &Past, art: &Art, c: &Palette) -> Option<Act> {
    const KEYS: f32 = 38.;
    let mut said = e.says();
    if !e.title.is_empty() && !said.contains(&e.title) {
        said = format!("{}: {said}", e.title);
    }
    let teller = Teller {
        who: &e.who,
        look: (e.who != "user").then(|| past.crew.look(&e.who)),
        pose: e.beat.pose(),
        caption: format!("{}, {}, {}", past.when(e), people(e), e.beat.name()),
        said,
        id: egui::Id::new(("moment", e.id)),
        usual,
        keys_beside: 0.,
        keys_below: KEYS + 24.,
    };
    let width = ui.available_width() - 4.;
    let high = teller.height(ui.painter(), width, c).max(usual);
    let r = design::block(ui, high);
    let r = r.with_max_x(r.left() + width);
    let mut x = teller.tell(ui, r, art, c);

    let mut act = None;
    let mut key = |name: &str, kind: Pow, wide: f32, act_now: Act, free: bool| {
        let b = rect(x, r.bottom() - KEYS - 16., wide, KEYS);
        x = b.right() + 10.;
        ui.add_enabled_ui(free, |ui| {
            if pow_at(ui, b, name, name, kind, 18., c).clicked() {
                act = Some(act_now);
            }
        });
    };
    if !e.task.is_empty() {
        key(
            "Open task",
            Pow::Yellow,
            118.,
            Act::Open(e.task.clone()),
            true,
        );
    }
    key("Earlier", Pow::Plain, 96., Act::Step(-1), past.chosen > 0);
    let more = past.chosen + 1 < past.events.len();
    key("Later", Pow::Plain, 84., Act::Step(1), more);
    act
}
