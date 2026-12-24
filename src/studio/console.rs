//! Studio-console drawing pieces: metal modules, key caps, displays, segment
//! digits, lit lettering, knobs, switches and patch cables. The materials are
//! pictures from `sheet`; everything that shows a value is drawn here.
use super::{design::rgb, looks::Press, *};
use egui::{
    Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, TextureId, epaint::RectShape, pos2, vec2,
};
use std::f32::consts::PI;
pub mod board;
pub mod chat;
pub mod files;
pub mod frame;
pub mod history;
pub mod home;
pub mod live;
pub mod projects;
pub mod review;
pub mod settings;
pub mod sheet;
pub mod task;
pub mod team;
pub mod warm;
mod written;
pub use sheet::{Hardware, Kit};

/// Glass, lit text and unlit text of a display.
pub const DISPLAY: C = C::from_rgb(0x0f, 0x10, 0x11);
pub const DISPLAY_INK: C = C::from_rgb(0xf5, 0xe8, 0xc8);
pub const DISPLAY_DIM: C = C::from_rgb(0x9a, 0x91, 0x7d);
pub const AMBER: C = C::from_rgb(0xff, 0xb5, 0x47);
pub const GREEN: C = C::from_rgb(0x39, 0xe5, 0x8c);
pub const RED: C = C::from_rgb(0xff, 0x4b, 0x3e);
pub const ORANGE: C = C::from_rgb(0xff, 0x6a, 0x1a);
/// Label tape and the print on it.
pub const TAPE: C = C::from_rgb(0xf3, 0xef, 0xe2);
pub const TAPE_INK: C = C::from_rgb(0x1c, 0x1b, 0x18);
/// Colour of an unlit segment, meter step or dot.
const UNLIT: C = C::from_rgb(0x20, 0x20, 0x20);
/// Rivet size and its distance from a module's corner.
const RIVET: f32 = 11.;
const RIVET_INSET: f32 = 12.5;
/// Corner radius of metal modules.
const MODULE_ROUND: f32 = 6.;

const WHOLE: Rect = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));

fn image(g: &Painter, tex: TextureId, r: Rect, turn: f32) {
    let mut mesh = Mesh::with_texture(tex);
    mesh.add_rect_with_uv(r, WHOLE, C::WHITE);
    if turn != 0. {
        mesh.rotate(egui::emath::Rot2::from_angle(turn), r.center());
    }
    g.add(mesh);
}
/// A sideways blend between two colours.
pub fn across(r: Rect, left: C, right: C) -> Shape {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(r.left_top(), left);
    mesh.colored_vertex(r.right_top(), right);
    mesh.colored_vertex(r.right_bottom(), right);
    mesh.colored_vertex(r.left_bottom(), left);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    mesh.into()
}
fn mix(a: C, b: C, t: f32) -> C {
    a.lerp_to_gamma(b, t)
}

/// Metal of the current finish.
#[derive(Clone, Copy)]
pub struct Metal {
    pub top: C,
    pub bottom: C,
}
impl Metal {
    pub fn new(light: bool) -> Self {
        if light {
            Self {
                top: rgb(0xeaebed),
                bottom: rgb(0xd6d8db),
            }
        } else {
            Self {
                top: rgb(0x2f3035),
                bottom: rgb(0x232428),
            }
        }
    }
}
/// The desk the modules are bolted to, lit from above its middle.
pub fn desk(g: &Painter, r: Rect, p: Paint) {
    const COLUMNS: u32 = 12;
    const ROWS: u32 = 8;
    let (near, far) = if p.light {
        (rgb(0xb3b5ba), rgb(0x7c7e83))
    } else {
        (rgb(0x2c2d31), rgb(0x0c0c0e))
    };
    let mut mesh = Mesh::default();
    for y in 0..=ROWS {
        for x in 0..=COLUMNS {
            let part = vec2(x as f32 / COLUMNS as f32, y as f32 / ROWS as f32);
            // Reaches the far colour in the bottom corners.
            let away = vec2((part.x - 0.5) * 2., part.y).length() / 2f32.sqrt();
            mesh.colored_vertex(r.min + part * r.size(), mix(near, far, away));
            if x < COLUMNS && y < ROWS {
                let a = y * (COLUMNS + 1) + x;
                mesh.add_triangle(a, a + 1, a + COLUMNS + 2);
                mesh.add_triangle(a, a + COLUMNS + 2, a + COLUMNS + 1);
            }
        }
    }
    g.add(mesh);
}
/// A brushed panel. Small ones go without rivets.
pub fn module(g: &Painter, r: Rect, p: Paint) {
    let mut parts = Vec::with_capacity(2);
    plate(&mut parts, r, p);
    g.extend(parts);
}
pub fn plate(parts: &mut Vec<Shape>, r: Rect, p: Paint) {
    if let Some(kit) = p.kit {
        parts.push(kit.stretch(&sheet::MODULE, r));
        parts.push(kit.grain(r.shrink(1.)));
    } else {
        parts.push(Shape::rect_filled(r, MODULE_ROUND, Metal::new(p.light).top));
    }
}
/// Room inside a module for a page's own layout.
const INSET: Vec2 = vec2(20., 16.);
/// The rest of `ui` as a module of its own on the console, and as it is on
/// the comic's page.
pub fn inset(ui: &mut egui::Ui, p: Paint) -> egui::Ui {
    let r = ui.available_rect_before_wrap();
    if p.comic() {
        return ui.new_child(egui::UiBuilder::new().max_rect(r));
    }
    module(ui.painter(), r, p);
    screws(ui.painter(), r, p);
    ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(INSET)))
}
/// Rivets in the corners of a module that has bare metal there.
pub fn screws(g: &Painter, r: Rect, p: Paint) {
    let Some(kit) = p.kit else { return };
    let inner = r.shrink(RIVET_INSET);
    for at in [
        inner.left_top(),
        inner.right_top(),
        inner.left_bottom(),
        inner.right_bottom(),
    ] {
        let spot = Rect::from_center_size(at, Vec2::splat(RIVET));
        g.add(kit.place(&sheet::RIVET, spot));
    }
}

/// Text on a display.
pub fn mono(size: f32) -> egui::FontId {
    egui::FontId::monospace(size)
}
/// Lit capitals on a display, with the glow around them.
pub fn lit(g: &Painter, at: Pos2, anchor: egui::Align2, text: &str, size: f32, c: C) -> Rect {
    let words = g.layout_no_wrap(text.into(), design::lit(size), c);
    let r = anchor.anchor_size(at, words.size());
    glowing(g, r.min, words, c);
    r
}
/// Lit capitals over up to `rows` lines, cut where the room ends. Returns the
/// height they take.
pub fn lit_text(g: &Painter, r: Rect, text: &str, size: f32, c: C, rows: usize) -> f32 {
    lit_in(g, r, text, design::lit(size), c, rows)
}
/// The same with small letters, for what must read as it is written: paths,
/// models and whole sentences.
pub fn lit_written(g: &Painter, r: Rect, text: &str, size: f32, c: C, rows: usize) -> f32 {
    lit_in(g, r, text, mono(size), c, rows)
}
fn lit_in(g: &Painter, r: Rect, text: &str, font: egui::FontId, c: C, rows: usize) -> f32 {
    let mut job = egui::text::LayoutJob::simple(text.into(), font, c, r.width().max(1.));
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = rows == 1;
    let words = g.layout_job(job);
    let height = words.size().y;
    glowing(g, r.min, words, c);
    height
}
/// Copies of the text that make up its glow, at each distance in points.
const GLOW: [(f32, u8); 2] = [(1.2, 14), (2.8, 9)];
const GLOW_COPIES: usize = 8;
fn glowing(g: &Painter, at: Pos2, words: Arc<egui::Galley>, c: C) {
    glow(g, at, &words, c);
    g.galley(at, words, c);
}
/// The glow alone, under words that are drawn after it.
fn glow(g: &Painter, at: Pos2, words: &Arc<egui::Galley>, c: C) {
    // Unlit print has no glow.
    if c != DISPLAY_DIM {
        for (away, strength) in GLOW {
            for i in 0..GLOW_COPIES {
                let turn = i as f32 * 2. * PI / GLOW_COPIES as f32;
                g.galley_with_override_text_color(
                    at + Vec2::angled(turn) * away,
                    words.clone(),
                    design::alpha(c, strength),
                );
            }
        }
    }
}
/// A display of figures, each under its name, side by side.
pub fn readouts(g: &Painter, r: Rect, facts: &[(&str, String)], c: C, p: Paint) {
    display(g, r, p);
    figures(g, r, facts, c);
}
/// The figures alone, for a display that shows more than them.
pub fn figures(g: &Painter, r: Rect, facts: &[(&str, String)], c: C) {
    let w = r.width() / facts.len().max(1) as f32;
    for (i, (name, value)) in facts.iter().enumerate() {
        let x = r.left() + i as f32 * w + 10.;
        let g = g
            .with_clip_rect(design::rect(x, r.top(), w - 12., r.height()).intersect(g.clip_rect()));
        let left = egui::Align2::LEFT_CENTER;
        lit(&g, pos2(x, r.top() + 15.), left, name, 11., DISPLAY_DIM);
        lit(&g, pos2(x, r.top() + 33.), left, value, 15., c);
    }
}
/// Height of a row of figures.
pub const READOUT: f32 = 48.;
/// Most segments of a tally. More tasks than this share them.
const SEGMENTS_MOST: usize = 16;
/// A column with one segment for each task, lit from below as they finish.
/// Seconds the segments of a tally take to reach a new count.
const TALLY_TIME: f32 = 0.5;
pub fn tally(g: &Painter, r: Rect, done: usize, of: usize, c: C, p: Paint) {
    display(g, r, p);
    let inner = r.shrink(6.);
    let n = of.clamp(1, SEGMENTS_MOST);
    let on = if of > n { done * n / of } else { done };
    let id = egui::Id::new(("tally", r.left() as i32, r.top() as i32));
    let on = g
        .ctx()
        .animate_value_with_time(id, on as f32, TALLY_TIME)
        .round() as usize;
    let step = inner.height() / n as f32;
    for i in 0..n {
        let top = inner.bottom() - (i + 1) as f32 * step + 1.;
        let part = design::rect(inner.left(), top, inner.width(), step - 2.);
        let mut parts = Vec::with_capacity(2);
        if i < on {
            let halo = RectShape::filled(part.expand(1.), 2., design::alpha(c, 110));
            parts.push(halo.with_blur_width(6.).into());
        }
        let fill = if i < on { c } else { UNLIT };
        parts.push(Shape::rect_filled(part, 1.5, fill));
        g.extend(parts);
    }
}
/// A module's printed heading with a rule to its right edge: a quiet number, a
/// name and a quiet note. The lamp shows its colour and whether it is lit.
pub fn heading(g: &Painter, r: Rect, words: [&str; 3], lit: Option<(C, bool)>, p: Paint) {
    let y = r.top() + 10.;
    let mut x = r.left();
    let [number, name, note] = words;
    let quiet = design::caption(LEGEND);
    for (text, font, c) in [
        (number, quiet.clone(), p.quiet),
        (name, design::bold(LEGEND), p.ink),
        (note, quiet, p.quiet),
    ] {
        if text.is_empty() {
            continue;
        }
        let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, c);
        job.wrap = egui::text::TextWrapping::truncate_at_width((r.right() - x - 20.).max(1.));
        let words = g.layout_job(job);
        let w = words.size().x;
        g.galley(pos2(x, y - words.size().y / 2.), words, c);
        x += w + 8.;
    }
    if let Some((c, on)) = lit {
        lamp(g, pos2(x + 5., y), 4., c, on);
        x += 18.;
    }
    if x < r.right() - 12. {
        g.hline(x + 2.0..=r.right(), y + 0.5, (1., p.line));
    }
}
/// Size of the words on a key.
pub const KEY_WORDS: f32 = 13.5;
/// Size of printed headings.
const LEGEND: f32 = 13.;
/// A key whose cap carries a short word and whose name says what it does.
pub fn legend(ui: &egui::Ui, r: Rect, word: &str, name: &str, on: bool, p: Paint) -> bool {
    pressed(ui, r, name, on, p, |g, at| {
        design::center(g, at.x, at.y, word, design::bold(KEY_WORDS), p.ink);
    })
}
/// A small key with a symbol, which says what it does when pointed at.
pub fn symbol_key(ui: &egui::Ui, r: Rect, symbol: &str, name: &str, p: Paint) -> bool {
    pressed(ui, r, name, false, p, |g, at| {
        design::icon(g, at, symbol, p.ink, 17.);
    })
}
/// A key at `r` with what `face` draws around its middle.
fn pressed(
    ui: &egui::Ui,
    r: Rect,
    name: &str,
    on: bool,
    p: Paint,
    face: impl FnOnce(&Painter, Pos2),
) -> bool {
    let res = design::hit(ui, r, name, ("legend", name)).on_hover_text(name);
    let press = if on {
        Press::Chosen
    } else if res.is_pointer_button_down_on() {
        Press::Down
    } else if res.hovered() {
        Press::Hover
    } else {
        Press::Up
    };
    let g = ui.painter();
    cap(g, r, press, p);
    let down = if on { TRAVEL } else { 0. };
    face(g, r.center() + egui::vec2(0., down + 0.5));
    res.clicked()
}

/// Corners of a text field.
pub const WELL_ROUND: f32 = 6.;
/// A recessed display or text field.
pub fn well(parts: &mut Vec<Shape>, r: Rect, p: Paint) {
    parts.push(match p.kit {
        Some(kit) => kit.stretch(&sheet::DISPLAY, r),
        None => Shape::rect_filled(r, WELL_ROUND, DISPLAY),
    });
}
pub fn display(g: &Painter, r: Rect, p: Paint) {
    let mut parts = Vec::with_capacity(1);
    well(&mut parts, r, p);
    g.extend(parts);
    warm::note(g, r);
}

/// A small module that reports something that worked, with a lit lamp and
/// `words` on its display at `at`.
pub fn noted(g: &Painter, r: Rect, at: Pos2, words: Arc<egui::Galley>, p: Paint) {
    /// Bare metal around the display, and left of it for the lamp.
    const RIM: f32 = 7.;
    const SIDE: f32 = 30.;
    module(g, r, p);
    lamp(g, pos2(r.left() + SIDE / 2. + 1., r.center().y), 5., GREEN, true);
    let glass = r.shrink(RIM).with_min_x(r.left() + SIDE);
    display(g, glass, p);
    glowing(g, at, words, DISPLAY_INK);
}

/// How far a key sinks when it is held down or switched on.
const TRAVEL: f32 = 2.;
/// A moulded key cap.
pub fn key(parts: &mut Vec<Shape>, r: Rect, press: Press, p: Paint) {
    let (part, sunk) = match press {
        Press::Up => (&sheet::KEY, false),
        Press::Hover => (&sheet::KEY_HOVER, false),
        Press::Down | Press::Chosen => (&sheet::KEY_DOWN, true),
        Press::Main => (&sheet::MAIN, false),
        Press::MainHover => (&sheet::MAIN_HOVER, false),
        Press::MainDown => (&sheet::MAIN, true),
    };
    let r = r.translate(vec2(0., if sunk { TRAVEL } else { 0. }));
    parts.push(match p.kit {
        Some(kit) => kit.stretch(part, r),
        None => Shape::rect_filled(r, 6., Metal::new(p.light).bottom),
    });
    if press == Press::Chosen {
        lamp_parts(parts, r.right_top() + vec2(-8., 8.), 3., GREEN, true);
    }
}
/// Draws a key cap for a page that lays out its own buttons.
pub fn cap(g: &Painter, r: Rect, press: Press, p: Paint) {
    let mut parts = Vec::with_capacity(4);
    key(&mut parts, r, press, p);
    g.extend(parts);
}

/// A status lamp with its glow.
pub fn lamp(g: &Painter, at: Pos2, size: f32, c: C, on: bool) {
    let mut parts = Vec::with_capacity(2);
    lamp_parts(&mut parts, at, size, c, on);
    g.extend(parts);
}
/// Colour of a lamp that is off.
const LAMP_OFF: C = C::from_rgb(0x4c, 0x4f, 0x55);
fn lamp_parts(parts: &mut Vec<Shape>, at: Pos2, size: f32, c: C, on: bool) {
    if on {
        parts.push(design::halo(at, size * 2.8, c, 150));
    }
    let c = if on { c } else { LAMP_OFF };
    parts.push(Shape::circle_filled(at, size, c));
}

/// Segment bars A to G in a 46 by 72 cell: x, y, width, height.
const SEGMENTS: [[f32; 4]; 7] = [
    [8., 2., 24., 6.],
    [31., 7., 6., 25.],
    [31., 38., 6., 25.],
    [8., 63., 24., 6.],
    [3., 38., 6., 25.],
    [3., 7., 6., 25.],
    [8., 32.5, 24., 6.],
];
const CELL: Vec2 = vec2(46., 72.);
/// Width of the point or colon.
const POINT: f32 = 14.;
/// Lean of the digits (tangent of 6 degrees).
const LEAN: f32 = 0.105;
/// Lit segments per character, A in the lowest bit.
fn segments(ch: char) -> u8 {
    match ch {
        '0' => 0x3f,
        '1' => 0x06,
        '2' => 0x5b,
        '3' => 0x4f,
        '4' => 0x66,
        '5' => 0x6d,
        '6' => 0x7d,
        '7' => 0x07,
        '8' => 0x7f,
        '9' => 0x6f,
        '-' => 0x40,
        'E' => 0x79,
        'r' => 0x50,
        _ => 0,
    }
}
pub fn segment_width(text: &str, height: f32) -> f32 {
    text.chars()
        .map(|c| {
            if matches!(c, '.' | ':') {
                POINT
            } else {
                CELL.x
            }
        })
        .sum::<f32>()
        * height
        / CELL.y
}
/// Segment digits with their top left at `at`. Unlit segments stay visible.
pub fn digits(g: &Painter, at: Pos2, height: f32, text: &str, c: C) -> f32 {
    let k = height / CELL.y;
    let place = |x: f32, y: f32| at + vec2(x + (CELL.y - y) * LEAN, y) * k;
    let mut x = 0.;
    for ch in text.chars() {
        if matches!(ch, '.' | ':') {
            let rows: &[f32] = if ch == '.' { &[65.] } else { &[24., 50.] };
            for y in rows {
                g.circle_filled(place(x + 3., *y), 3.6 * k, c);
            }
            x += POINT;
            continue;
        }
        let lit = segments(ch);
        for (i, [sx, sy, w, h]) in SEGMENTS.into_iter().enumerate() {
            let on = lit >> i & 1 == 1;
            let (a, b) = (vec2(x + sx, sy), vec2(x + sx + w, sy + h));
            // Pointed ends, so neighbouring bars meet as on the real part.
            let points = if w > h {
                let m = (a.y + b.y) / 2.;
                let t = h / 2.;
                vec![
                    (a.x, m),
                    (a.x + t, a.y),
                    (b.x - t, a.y),
                    (b.x, m),
                    (b.x - t, b.y),
                    (a.x + t, b.y),
                ]
            } else {
                let m = (a.x + b.x) / 2.;
                let t = w / 2.;
                vec![
                    (m, a.y),
                    (b.x, a.y + t),
                    (b.x, b.y - t),
                    (m, b.y),
                    (a.x, b.y - t),
                    (a.x, a.y + t),
                ]
            };
            let points: Vec<Pos2> = points.into_iter().map(|(x, y)| place(x, y)).collect();
            if on {
                for (wide, strength) in [(9., 16), (5., 30)] {
                    let halo = Stroke::new(wide * k, design::alpha(c, strength));
                    g.add(Shape::closed_line(points.clone(), halo));
                }
            }
            let fill = if on { c } else { UNLIT };
            g.add(Shape::convex_polygon(points, fill, Stroke::NONE));
        }
        x += CELL.x;
    }
    x * k
}

/// A row of `of` lights that fills `r`, the first `on` of them lit.
pub fn lights(g: &Painter, r: Rect, on: usize, of: usize, c: C) {
    let step = r.width() / of as f32;
    if on > 0 {
        let lit = r.with_max_x(r.left() + on as f32 * step);
        let halo = RectShape::filled(lit.expand(1.), 2., design::alpha(c, 90));
        g.add(halo.with_blur_width(6.));
    }
    for i in 0..of {
        let x = r.left() + i as f32 * step + 1.;
        let part = design::rect(x, r.top(), step - 2., r.height());
        g.rect_filled(part, 1.5, if i < on { c } else { UNLIT });
    }
}

/// Turn of a knob from its lowest to its highest setting, radians.
const KNOB_SWEEP: f32 = 1.5 * PI;
/// A knob showing `value` from 0 to 1, with `stops` marks around it.
pub fn knob(g: &Painter, at: Pos2, size: f32, value: f32, stops: usize, p: Paint) {
    let turn = |v: f32| (v - 0.5) * KNOB_SWEEP;
    let dir = |v: f32| Vec2::angled(turn(v) - PI / 2.);
    for i in 0..stops {
        let v = i as f32 / (stops - 1).max(1) as f32;
        let on = v <= value + 0.001;
        g.line_segment(
            [at + dir(v) * size * 0.56, at + dir(v) * size * 0.64],
            (2., if on { ORANGE } else { p.line }),
        );
    }
    if let Some(kit) = p.kit {
        g.add(kit.place(&sheet::KNOB, Rect::from_center_size(at, Vec2::splat(size))));
    }
    g.line_segment(
        [at + dir(value) * size * 0.16, at + dir(value) * size * 0.4],
        (size * 0.048, rgb(0xf4f4f4)),
    );
}
/// A slide switch, up when on. `up` moves from 0 to 1 as it is flicked.
pub fn lever(g: &Painter, at: Pos2, height: f32, up: f32, p: Paint) {
    let Some(kit) = p.kit else { return };
    let slot = Rect::from_center_size(at, vec2(height / 2., height));
    let k = height / 48.;
    let travel = (slot.height() - 28. * k) * (1. - up);
    let thumb = Rect::from_min_size(
        slot.min + Vec2::splat(2.) * k + vec2(0., travel),
        vec2(20., 24.) * k,
    );
    g.add(kit.place(&sheet::LEVER, slot));
    g.add(kit.place(&sheet::THUMB, thumb));
}
/// The round display an agent looks out of, lit in its colour.
pub fn eye(g: &Painter, at: Pos2, size: f32, hue: C, on: bool, p: Paint) {
    let Some(kit) = p.kit else { return };
    g.add(kit.place(&sheet::EYE, Rect::from_center_size(at, Vec2::splat(size))));
    if on {
        design::glow(g, at, size * 0.42, hue, 72);
    }
}
/// The jog wheel, turned by `angle`.
pub fn jog(g: &Painter, at: Pos2, size: f32, angle: f32, p: Paint) {
    g.add(
        RectShape::filled(
            Rect::from_center_size(at + vec2(0., size * 0.04), Vec2::splat(size)),
            size / 2.,
            C::from_black_alpha(110),
        )
        .with_blur_width(size * 0.08),
    );
    if let Some(kit) = p.kit {
        image(
            g,
            kit.jog(),
            Rect::from_center_size(at, Vec2::splat(size)),
            angle,
        );
    }
}

/// A hanging patch cable. `pulse` from 0 to 1 is a signal running along it.
pub fn cable(g: &Painter, a: Pos2, b: Pos2, c: C, pulse: Option<f32>) {
    let sag = 34. + a.distance(b) * 0.16;
    let at = |t: f32| a.lerp(b, t) + vec2(0., sag * 4. * t * (1. - t));
    let run: Vec<Pos2> = (0..=36).map(|i| at(i as f32 / 36.)).collect();
    let lower: Vec<Pos2> = run.iter().map(|q| *q + vec2(0., 5.)).collect();
    g.add(Shape::line(
        lower,
        Stroke::new(8_f32, C::from_black_alpha(70)),
    ));
    g.add(Shape::line(
        run.clone(),
        Stroke::new(7.5_f32, mix(c, C::BLACK, 0.55)),
    ));
    g.add(Shape::line(
        run.iter().map(|q| *q - vec2(0., 0.8)).collect(),
        Stroke::new(4.6_f32, mix(c, C::BLACK, 0.12)),
    ));
    g.add(Shape::line(
        run.iter().map(|q| *q - vec2(0., 2.)).collect(),
        Stroke::new(1.2_f32, mix(c, C::WHITE, 0.55)),
    ));
    for end in [a, b] {
        g.circle(end, 8.5, rgb(0x8d9095), (1.5, rgb(0x2a2b2e)));
        g.circle_filled(end, 5., mix(c, C::BLACK, 0.3));
    }
    if let Some(t) = pulse {
        design::glow(g, at(t), 17., C::WHITE, 170);
        g.circle_filled(at(t), 4.5, C::WHITE);
    }
}
