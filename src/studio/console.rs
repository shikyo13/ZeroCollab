//! Studio-console drawing pieces: metal modules, key caps, displays,
//! segment digits, dot-matrix text, meters, knobs, faders, scopes and
//! patch cables. The turned and moulded parts are rendered by
//! `art/console.py`; everything that shows a value is drawn here.
use super::{design::rgb, looks::Press, *};
use egui::{
    Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, TextureId, epaint::RectShape, pos2, vec2,
};
use std::f32::consts::PI;
pub mod board;
pub mod home;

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
/// Darkness of the shadow a key throws on the panel.
const KEY_SHADOW: u8 = 90;
/// Edge of a key cap texture kept unstretched, as a fraction of the cap.
const KEY_CORNER_UV: f32 = 0.21;
/// The same edge on screen, in points.
const KEY_CORNER: f32 = 13.;
/// Transparent rim around the cap in its texture.
const KEY_RIM_UV: f32 = 0.016;
/// Screw head size and its distance from a module's corner.
const SCREW: f32 = 12.;
const SCREW_INSET: f32 = 11.;
/// Corner radius of metal modules.
const MODULE_ROUND: f32 = 8.;

/// Rendered hardware, one texture each.
#[derive(Clone, Copy)]
pub struct Kit {
    knob: TextureId,
    fader: TextureId,
    screw: TextureId,
    lens: TextureId,
    lever: [TextureId; 2],
    jog: TextureId,
    pub key: TextureId,
}
const PARTS: [&[u8]; 8] = [
    include_bytes!("console/knob.webp"),
    include_bytes!("console/fader.webp"),
    include_bytes!("console/screw.webp"),
    include_bytes!("console/lens.webp"),
    include_bytes!("console/lever-off.webp"),
    include_bytes!("console/lever-on.webp"),
    include_bytes!("console/jog.webp"),
    include_bytes!("console/key.webp"),
];
/// Keeps the hardware textures alive.
#[derive(Default)]
pub struct Hardware {
    parts: Vec<egui::TextureHandle>,
}
impl Hardware {
    pub fn kit(&mut self, ctx: &egui::Context) -> Option<Kit> {
        if self.parts.is_empty() {
            for part in PARTS {
                let im =
                    image::load_from_memory_with_format(part, image::ImageFormat::WebP).ok()?;
                let size = [im.width() as usize, im.height() as usize];
                let im = egui::ColorImage::from_rgba_unmultiplied(size, im.into_rgba8().as_raw());
                let filter = egui::TextureOptions::LINEAR
                    .with_mipmap_mode(Some(egui::TextureFilter::Linear));
                self.parts
                    .push(ctx.load_texture("Console part", im, filter));
            }
        }
        let [knob, fader, screw, lens, off, on, jog, key] =
            <[TextureId; 8]>::try_from(self.parts.iter().map(|t| t.id()).collect::<Vec<_>>())
                .ok()?;
        Some(Kit {
            knob,
            fader,
            screw,
            lens,
            lever: [off, on],
            jog,
            key,
        })
    }
}
const WHOLE: Rect = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));

fn image(g: &Painter, tex: TextureId, r: Rect, turn: f32) {
    let mut mesh = Mesh::with_texture(tex);
    mesh.add_rect_with_uv(r, WHOLE, C::WHITE);
    if turn != 0. {
        mesh.rotate(egui::emath::Rot2::from_angle(turn), r.center());
    }
    g.add(mesh);
}
/// A vertical blend between two colours.
pub fn blend(r: Rect, top: C, bottom: C) -> Shape {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(r.left_top(), top);
    mesh.colored_vertex(r.right_top(), top);
    mesh.colored_vertex(r.right_bottom(), bottom);
    mesh.colored_vertex(r.left_bottom(), bottom);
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
    pub seam: C,
    pub shine: C,
}
impl Metal {
    pub fn new(light: bool) -> Self {
        if light {
            Self {
                top: rgb(0xeaebed),
                bottom: rgb(0xd6d8db),
                seam: rgb(0x8f9196),
                shine: C::from_white_alpha(230),
            }
        } else {
            Self {
                top: rgb(0x2f3035),
                bottom: rgb(0x232428),
                seam: rgb(0x0c0c0e),
                shine: C::from_white_alpha(28),
            }
        }
    }
}
/// The desk the modules are bolted to.
pub fn desk(g: &Painter, r: Rect, p: Paint) {
    let (top, bottom) = if p.light {
        (rgb(0xaaacb1), rgb(0x7f8186))
    } else {
        (rgb(0x17181a), rgb(0x0b0b0d))
    };
    g.add(blend(r, top, bottom));
}
/// A bolted panel. Small ones go without screws.
pub fn module(g: &Painter, r: Rect, p: Paint) {
    let m = Metal::new(p.light);
    g.add(
        RectShape::filled(
            r.translate(vec2(0., 2.)),
            MODULE_ROUND,
            C::from_black_alpha(60),
        )
        .with_blur_width(5.),
    );
    g.rect_filled(r, MODULE_ROUND, m.bottom);
    // The rounded rows keep the plain colour, the blend fills between them.
    let band = r.shrink2(vec2(0., MODULE_ROUND));
    if band.is_positive() {
        let cap = Rect::from_min_max(r.min, pos2(r.right(), r.top() + MODULE_ROUND * 2.));
        g.rect_filled(cap, MODULE_ROUND, m.top);
        g.add(blend(band, m.top, m.bottom));
    }
    g.rect_stroke(r, MODULE_ROUND, (1., m.seam), StrokeKind::Inside);
    g.line_segment(
        [
            pos2(r.left() + MODULE_ROUND, r.top() + 1.5),
            pos2(r.right() - MODULE_ROUND, r.top() + 1.5),
        ],
        (1., m.shine),
    );
}
/// Screws in the corners of a module that has bare metal there.
pub fn screws(g: &Painter, r: Rect, p: Paint) {
    let Some(kit) = p.kit else { return };
    let inner = r.shrink(SCREW_INSET);
    for (i, at) in [
        inner.left_top(),
        inner.right_top(),
        inner.left_bottom(),
        inner.right_bottom(),
    ]
    .into_iter()
    .enumerate()
    {
        let spot = Rect::from_center_size(at, Vec2::splat(SCREW));
        image(g, kit.screw, spot, i as f32 * 1.3);
    }
}

/// Text on a display.
pub fn mono(size: f32) -> egui::FontId {
    egui::FontId::monospace(size)
}
/// A module's printed heading with a rule to its right edge. The lamp shows
/// its colour and whether it is lit.
pub fn heading(g: &Painter, r: Rect, first: &str, second: &str, lit: Option<(C, bool)>, p: Paint) {
    let y = r.top() + 10.;
    let mut x = r.left();
    for (text, c) in [(first, p.quiet), (second, p.ink)] {
        if text.is_empty() {
            continue;
        }
        let c = if second.is_empty() { p.ink } else { c };
        let mut job = egui::text::LayoutJob::simple_singleline(text.into(), design::bold(15.), c);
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
/// A key whose cap carries a short word and whose name says what it does.
pub fn legend(ui: &egui::Ui, r: Rect, word: &str, name: &str, on: bool, p: Paint) -> bool {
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
    design::center(
        g,
        r.center().x,
        r.center().y - 1.,
        word,
        design::bold(14.),
        p.ink,
    );
    res.clicked()
}

/// A recessed display or text field.
pub fn well(parts: &mut Vec<Shape>, r: Rect, round: f32) {
    parts.push(Shape::rect_filled(
        r.translate(vec2(0., 1.)),
        round,
        C::from_white_alpha(70),
    ));
    parts.push(Shape::rect_filled(r, round, DISPLAY));
    let lip = r.shrink2(vec2(round * 0.6, 0.));
    parts.push(blend(
        Rect::from_min_max(
            lip.min + vec2(0., 1.),
            pos2(lip.right(), (lip.top() + 6.).min(lip.bottom())),
        ),
        C::BLACK,
        C::TRANSPARENT,
    ));
    parts.push(Shape::rect_stroke(
        r,
        round,
        Stroke::new(1_f32, C::BLACK),
        StrokeKind::Inside,
    ));
}
pub fn display(g: &Painter, r: Rect) {
    let mut parts = Vec::with_capacity(4);
    well(&mut parts, r, 5.);
    g.extend(parts);
}

/// A moulded key cap. `tex` is the rendered cap, tinted here.
pub fn key(parts: &mut Vec<Shape>, r: Rect, press: Press, light: bool, tex: Option<TextureId>) {
    let base = if light { rgb(0xf4f5f6) } else { rgb(0x43454b) };
    let (tint, drop) = match press {
        Press::Up => (base, 0.),
        Press::Hover => (mix(base, C::WHITE, if light { 0.6 } else { 0.12 }), 0.),
        Press::Down => (mix(base, C::BLACK, 0.1), 1.5),
        Press::Chosen => (mix(base, C::BLACK, if light { 0.14 } else { 0.25 }), 1.),
        Press::Main => (ORANGE, 0.),
    };
    if drop < 1.5 {
        parts.push(
            RectShape::filled(
                r.translate(vec2(0., 2.)),
                6.,
                C::from_black_alpha(KEY_SHADOW),
            )
            .with_blur_width(3.)
            .into(),
        );
    }
    let r = r.translate(vec2(0., drop));
    match tex {
        Some(tex) => parts.push(nine_slice(tex, r, tint)),
        None => parts.push(Shape::rect_filled(r, 6., tint)),
    }
    if press == Press::Chosen {
        let bar = Rect::from_min_max(
            pos2(r.left() + 7., r.bottom() - 6.),
            pos2(r.right() - 7., r.bottom() - 3.5),
        );
        parts.push(
            RectShape::filled(bar.expand(2.), 3., design::alpha(ORANGE, 90))
                .with_blur_width(4.)
                .into(),
        );
        parts.push(Shape::rect_filled(bar, 1.5, ORANGE));
    }
}
fn nine_slice(tex: TextureId, r: Rect, tint: C) -> Shape {
    let edge = KEY_CORNER.min(r.height() / 2.).min(r.width() / 2.);
    let xs = [r.left(), r.left() + edge, r.right() - edge, r.right()];
    let ys = [r.top(), r.top() + edge, r.bottom() - edge, r.bottom()];
    let uv = [
        KEY_RIM_UV,
        KEY_CORNER_UV,
        1. - KEY_CORNER_UV,
        1. - KEY_RIM_UV,
    ];
    let mut mesh = Mesh::with_texture(tex);
    for y in 0..4 {
        for x in 0..4 {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: pos2(xs[x], ys[y]),
                uv: pos2(uv[x], uv[y]),
                color: tint,
            });
        }
    }
    for y in 0..3u32 {
        for x in 0..3u32 {
            let a = y * 4 + x;
            mesh.add_triangle(a, a + 1, a + 5);
            mesh.add_triangle(a, a + 5, a + 4);
        }
    }
    mesh.into()
}
/// Draws a key cap for a page that lays out its own buttons.
pub fn cap(g: &Painter, r: Rect, press: Press, p: Paint) {
    let mut parts = Vec::with_capacity(4);
    key(&mut parts, r, press, p.light, p.kit.map(|k| k.key));
    g.extend(parts);
}

/// A status lamp with its glow.
pub fn lamp(g: &Painter, at: Pos2, size: f32, c: C, on: bool) {
    if on {
        design::glow(g, at, size * 2.4, c, 110);
    }
    g.circle(
        at,
        size,
        if on { c } else { mix(c, C::BLACK, 0.78) },
        (1., C::from_black_alpha(170)),
    );
    g.circle_filled(
        at - Vec2::splat(size * 0.3),
        size * 0.28,
        C::from_white_alpha(if on { 190 } else { 45 }),
    );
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
            g.add(Shape::convex_polygon(
                points.into_iter().map(|(x, y)| place(x, y)).collect(),
                if on { c } else { UNLIT },
                Stroke::NONE,
            ));
        }
        x += CELL.x;
    }
    x * k
}

/// Columns of a 5 by 7 dot character, lowest bit at the top.
fn dots(ch: char) -> [u8; 5] {
    match ch.to_ascii_uppercase() {
        'A' => [0x7e, 0x11, 0x11, 0x11, 0x7e],
        'B' => [0x7f, 0x49, 0x49, 0x49, 0x36],
        'C' => [0x3e, 0x41, 0x41, 0x41, 0x22],
        'D' => [0x7f, 0x41, 0x41, 0x22, 0x1c],
        'E' => [0x7f, 0x49, 0x49, 0x49, 0x41],
        'F' => [0x7f, 0x09, 0x09, 0x09, 0x01],
        'G' => [0x3e, 0x41, 0x49, 0x49, 0x7a],
        'H' => [0x7f, 0x08, 0x08, 0x08, 0x7f],
        'I' => [0x00, 0x41, 0x7f, 0x41, 0x00],
        'J' => [0x20, 0x40, 0x41, 0x3f, 0x01],
        'K' => [0x7f, 0x08, 0x14, 0x22, 0x41],
        'L' => [0x7f, 0x40, 0x40, 0x40, 0x40],
        'M' => [0x7f, 0x02, 0x0c, 0x02, 0x7f],
        'N' => [0x7f, 0x04, 0x08, 0x10, 0x7f],
        'O' => [0x3e, 0x41, 0x41, 0x41, 0x3e],
        'P' => [0x7f, 0x09, 0x09, 0x09, 0x06],
        'Q' => [0x3e, 0x41, 0x51, 0x21, 0x5e],
        'R' => [0x7f, 0x09, 0x19, 0x29, 0x46],
        'S' => [0x46, 0x49, 0x49, 0x49, 0x31],
        'T' => [0x01, 0x01, 0x7f, 0x01, 0x01],
        'U' => [0x3f, 0x40, 0x40, 0x40, 0x3f],
        'V' => [0x1f, 0x20, 0x40, 0x20, 0x1f],
        'W' => [0x3f, 0x40, 0x38, 0x40, 0x3f],
        'X' => [0x63, 0x14, 0x08, 0x14, 0x63],
        'Y' => [0x07, 0x08, 0x70, 0x08, 0x07],
        'Z' => [0x61, 0x51, 0x49, 0x45, 0x43],
        '0' => [0x3e, 0x51, 0x49, 0x45, 0x3e],
        '1' => [0x00, 0x42, 0x7f, 0x40, 0x00],
        '2' => [0x42, 0x61, 0x51, 0x49, 0x46],
        '3' => [0x21, 0x41, 0x45, 0x4b, 0x31],
        '4' => [0x18, 0x14, 0x12, 0x7f, 0x10],
        '5' => [0x27, 0x45, 0x45, 0x45, 0x39],
        '6' => [0x3c, 0x4a, 0x49, 0x49, 0x30],
        '7' => [0x01, 0x71, 0x09, 0x05, 0x03],
        '8' => [0x36, 0x49, 0x49, 0x49, 0x36],
        '9' => [0x06, 0x49, 0x49, 0x29, 0x1e],
        '.' | '…' => [0x00, 0x60, 0x60, 0x00, 0x00],
        ',' => [0x00, 0x50, 0x30, 0x00, 0x00],
        ':' => [0x00, 0x36, 0x36, 0x00, 0x00],
        '-' | '–' => [0x08, 0x08, 0x08, 0x08, 0x08],
        '_' => [0x40, 0x40, 0x40, 0x40, 0x40],
        '/' => [0x20, 0x10, 0x08, 0x04, 0x02],
        '+' => [0x08, 0x08, 0x3e, 0x08, 0x08],
        '%' => [0x23, 0x13, 0x08, 0x64, 0x62],
        '!' => [0x00, 0x00, 0x5f, 0x00, 0x00],
        '?' => [0x02, 0x01, 0x51, 0x09, 0x06],
        '\'' | '’' => [0x00, 0x05, 0x03, 0x00, 0x00],
        '"' => [0x00, 0x07, 0x00, 0x07, 0x00],
        '(' => [0x00, 0x1c, 0x22, 0x41, 0x00],
        ')' => [0x00, 0x41, 0x22, 0x1c, 0x00],
        '@' => [0x32, 0x49, 0x79, 0x41, 0x3e],
        '#' => [0x14, 0x7f, 0x14, 0x7f, 0x14],
        '&' => [0x36, 0x49, 0x55, 0x22, 0x50],
        '>' | '→' => [0x08, 0x1c, 0x2a, 0x08, 0x08],
        '=' => [0x14, 0x14, 0x14, 0x14, 0x14],
        '·' => [0x00, 0x18, 0x18, 0x00, 0x00],
        ' ' => [0; 5],
        _ => [0x7f, 0x41, 0x41, 0x41, 0x7f],
    }
}
/// Width of dot-matrix text whose dots are `dot` points apart.
pub fn matrix_width(text: &str, dot: f32) -> f32 {
    text.chars().count() as f32 * 6. * dot
}
/// Dot spacing that lands on whole pixels, so every dot is the same size.
fn on_pixels(g: &Painter, dot: f32) -> f32 {
    let density = g.ctx().pixels_per_point();
    (dot * density).round().max(1.) / density
}
/// Dots closer than this, in pixels, are drawn touching.
const SOLID_DOTS: f32 = 3.;
/// One line of dot-matrix text, cut to `width`. Seven dots tall.
pub fn matrix(g: &Painter, at: Pos2, width: f32, dot: f32, text: &str, c: C) {
    let dot = on_pixels(g, dot);
    let density = g.ctx().pixels_per_point();
    let at = (at.to_vec2() * density).round().to_pos2() / density;
    let fits = (width / (6. * dot)) as usize;
    let mut mesh = Mesh::default();
    let gap = if dot * density < SOLID_DOTS {
        0.
    } else {
        1. / density
    };
    let size = Vec2::splat(dot - gap);
    for (i, ch) in text.chars().take(fits).enumerate() {
        for (col, bits) in dots(ch).into_iter().enumerate() {
            for row in 0..7 {
                if bits >> row & 1 == 1 {
                    let min = at + vec2((i * 6 + col) as f32, row as f32) * dot;
                    mesh.add_colored_rect(Rect::from_min_size(min, size), c);
                }
            }
        }
    }
    g.add(mesh);
}

/// Steps in a level meter, and where it turns red.
const METER_STEPS: usize = 16;
const METER_RED: usize = 15;
/// A level meter from 0 to 1, upright when `r` is taller than wide. Its top
/// steps turn red.
pub fn meter(g: &Painter, r: Rect, level: f32, c: C) {
    let upright = r.height() > r.width();
    let step = if upright { r.height() } else { r.width() } / METER_STEPS as f32;
    let lit = (level.clamp(0., 1.) * METER_STEPS as f32).round() as usize;
    for i in 0..METER_STEPS {
        let c = if i >= lit {
            UNLIT
        } else if i >= METER_RED {
            RED
        } else {
            c
        };
        let along = i as f32 * step;
        let bar = if upright {
            Rect::from_min_size(
                pos2(r.left(), r.bottom() - along - step),
                vec2(r.width(), step - 2.),
            )
        } else {
            Rect::from_min_size(pos2(r.left() + along, r.top()), vec2(step - 2., r.height()))
        };
        g.rect_filled(bar, 1., c);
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
    g.add(
        RectShape::filled(
            Rect::from_center_size(at + vec2(0., size * 0.07), Vec2::splat(size)),
            size / 2.,
            C::from_black_alpha(100),
        )
        .with_blur_width(size * 0.12),
    );
    if let Some(kit) = p.kit {
        image(
            g,
            kit.knob,
            Rect::from_center_size(at, Vec2::splat(size)),
            0.,
        );
    } else {
        g.circle_filled(at, size / 2., rgb(0x26272a));
    }
    g.line_segment(
        [at + dir(value) * size * 0.18, at + dir(value) * size * 0.37],
        (size * 0.055, C::WHITE),
    );
}
/// A fader at `value` from 0 to 1 in an upright slot.
pub fn fader(g: &Painter, r: Rect, value: f32, p: Paint) {
    let slot = Rect::from_center_size(r.center(), vec2(5., r.height()));
    let mut parts = Vec::new();
    well(&mut parts, slot, 2.5);
    g.extend(parts);
    for i in 0..=8 {
        let y = r.top() + r.height() * i as f32 / 8.;
        let long = if i % 4 == 0 { 9. } else { 5. };
        for side in [-1., 1.] {
            let x = r.center().x + side * 9.;
            g.line_segment([pos2(x, y), pos2(x + side * long, y)], (1., p.line));
        }
    }
    let y = r.bottom() - value.clamp(0., 1.) * r.height();
    let cap = Rect::from_center_size(pos2(r.center().x, y), vec2(34., 23.));
    g.add(
        RectShape::filled(cap.translate(vec2(0., 3.)), 3., C::from_black_alpha(120))
            .with_blur_width(6.),
    );
    if let Some(kit) = p.kit {
        image(g, kit.fader, cap, 0.);
    }
}
/// A bat switch, up when on.
pub fn lever(g: &Painter, at: Pos2, height: f32, on: bool, p: Paint) {
    if let Some(kit) = p.kit {
        let size = vec2(height * 88. / 152., height);
        image(
            g,
            kit.lever[usize::from(on)],
            Rect::from_center_size(at, size),
            0.,
        );
    }
}
/// The steel ring around an agent's display.
pub fn lens(g: &Painter, at: Pos2, size: f32, p: Paint) {
    if let Some(kit) = p.kit {
        image(
            g,
            kit.lens,
            Rect::from_center_size(at, Vec2::splat(size)),
            0.,
        );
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
            kit.jog,
            Rect::from_center_size(at, Vec2::splat(size)),
            angle,
        );
    }
}

/// The grid behind a scope trace.
pub fn graticule(g: &Painter, r: Rect) {
    let line = Stroke::new(1_f32, C::from_rgb(0x1d, 0x25, 0x21));
    for i in 1..10 {
        let x = r.left() + r.width() * i as f32 / 10.;
        g.vline(x, r.y_range(), line);
    }
    for i in 1..4 {
        let y = r.top() + r.height() * i as f32 / 4.;
        g.hline(r.x_range(), y, line);
    }
}
/// A scope trace: `energy` from 0 (flat) to 1, moving with `phase`.
pub fn trace(g: &Painter, r: Rect, energy: f32, phase: f32, c: C) {
    const POINTS: usize = 90;
    let points: Vec<Pos2> = (0..=POINTS)
        .map(|i| {
            let t = i as f32 / POINTS as f32;
            let a = t * 26. + phase * 5.;
            let wave = a.sin() * (t * 7. - phase * 2.1).sin() * 0.7
                + (a * 2.7 + 1.3).sin() * (t * 4. + phase).cos() * 0.3;
            let window = (t * PI).sin().sqrt();
            pos2(
                r.left() + r.width() * t,
                r.center().y - wave * window * energy * r.height() * 0.45,
            )
        })
        .collect();
    g.add(Shape::line(
        points.clone(),
        Stroke::new(4_f32, design::alpha(c, 45)),
    ));
    g.add(Shape::line(points, Stroke::new(1.6_f32, c)));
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
/// A strip of label tape holding one line of text.
pub fn tape(g: &Painter, r: Rect, text: &str, size: f32) {
    g.rect_filled(r, 1.5, TAPE);
    g.rect_stroke(r, 1.5, (1., rgb(0xc9c3b0)), StrokeKind::Inside);
    design::text_rect(
        g,
        Rect::from_center_size(r.center(), vec2(r.width() - 14., size * 1.35)),
        text,
        design::bold(size),
        TAPE_INK,
        1,
    );
}
