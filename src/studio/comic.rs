//! Comic-book drawing pieces: inked panels, halftone tone, speed lines,
//! speech balloons, caption boxes, starbursts, sound-effect lettering,
//! rubber stamps and hard-shadow buttons. Measurements follow the comic
//! demo the look was chosen from, in points.
use super::{design::rgb, looks::Press, *};
use egui::{
    Align2, FontId, Mesh, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind,
    TextureHandle, Ui, emath::Rot2, epaint::TextShape, pos2, text::LayoutJob, vec2,
};
use std::f32::consts::TAU;
pub mod board;
pub mod chat;
pub mod files;
mod frame;
pub mod history;
pub mod home;
pub mod live;
pub mod projects;
pub mod review;
pub mod settings;
pub mod task;
pub mod team;

/// Border of a comic panel.
const PANEL_INK: f32 = 3.5;
/// Border of balloons, captions and buttons.
const LINE_INK: f32 = 3.;
/// Thin same-colour edge that anti-aliases filled star shapes.
const SOFT_EDGE: f32 = 1.;
/// Border of a rubber stamp.
const STAMP_INK: f32 = 2.5;
/// Distance between halftone dot centres.
const DOT_PITCH: f32 = 7.;
/// Solid radius of a halftone dot, and the soft edge outside it.
const DOT_RADIUS: f32 = 1.15;
const DOT_EDGE: f32 = 0.45;
/// Opacity of halftone ink over a panel (16%).
pub const TONE: u8 = 41;
/// Width of a sunburst's ray and the angle from one to the next, in degrees.
pub const SUNBURST: (f32, f32) = (7.5, 15.);
/// Clear space around the point the rays leave from.
const RAY_START: f32 = 16.;
/// Corner radius of speech balloons.
const BALLOON_ROUND: f32 = 26.;
/// Room between a balloon's border and its words.
const BALLOON_PAD: Vec2 = vec2(16., 10.);
/// Height of one line of a balloon's words.
const BALLOON_LINE: f32 = 24.;
/// Room between a caption's border and its words.
const CAPTION_PAD: Vec2 = vec2(10., 4.);
/// How fast the rays behind a scene turn, degrees a second.
pub const RAY_SPEED: f32 = 2.;
/// Offset of the hard drop shadow under buttons and bursts.
const HARD_SHADOW: f32 = 4.;
/// Corner radius of buttons.
const BUTTON_ROUND: f32 = 8.;
/// Room between a button's border and its lettering.
const BUTTON_PAD: Vec2 = vec2(18., 10.);
/// Opacity of a button that cannot be pressed.
const DISABLED: f32 = 0.45;
/// Tilt of sound-effect lettering and stamps, radians (-8 and -10 degrees).
pub const SFX_TILT: f32 = -0.14;
pub const STAMP_TILT: f32 = -0.175;
/// Starburst outline as fractions of its box, clockwise from the top point.
const BURST: [(f32, f32); 22] = [
    (0.50, 0.00),
    (0.59, 0.18),
    (0.79, 0.06),
    (0.76, 0.28),
    (0.99, 0.25),
    (0.84, 0.44),
    (1.00, 0.58),
    (0.80, 0.64),
    (0.90, 0.86),
    (0.67, 0.78),
    (0.58, 1.00),
    (0.47, 0.81),
    (0.29, 0.96),
    (0.30, 0.74),
    (0.06, 0.82),
    (0.17, 0.62),
    (0.00, 0.48),
    (0.19, 0.38),
    (0.04, 0.17),
    (0.28, 0.22),
    (0.32, 0.02),
    (0.43, 0.19),
];

pub fn lettering(size: f32) -> FontId {
    design::bold(size)
}
pub fn hand(size: f32) -> FontId {
    FontId::proportional(size)
}
/// Lettering with the tracking comic titles use, `spacing` in ems.
pub fn lettered(text: &str, size: f32, color: C, spacing: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.append(
        text,
        0.,
        egui::TextFormat {
            font_id: lettering(size),
            color,
            extra_letter_spacing: size * spacing,
            ..Default::default()
        },
    );
    job
}

/// The printed page and the app chrome around it.
#[derive(Clone, Copy)]
pub struct Palette {
    /// The shaded edge of the paper, and its page curl.
    pub paper_edge: C,
    /// Line art, and lettering on bright colours.
    pub ink: C,
    /// Lettering on paper and in balloons.
    pub words: C,
    /// Inside of speech balloons.
    pub balloon: C,
    /// Primary colours of the page: buttons, bursts, stamps.
    pub yellow: C,
    pub orange: C,
    pub caption: C,
    pub red: C,
    pub blue: C,
    pub green: C,
    /// Hard shadows under buttons.
    pub shadow: C,
    /// Chrome around the page: ground, sidebar, raised controls, dividing line.
    pub ground: C,
    pub side: C,
    pub raised: C,
    pub edge: C,
    /// Text on the chrome.
    pub chrome_ink: C,
    pub chrome_quiet: C,
}
impl Palette {
    /// Dark lettering on light paper.
    pub fn day(&self) -> bool {
        self.balloon.r() > self.words.r()
    }
    pub fn new(look: Appearance) -> Self {
        let [ground, side, raised, edge, chrome_ink, chrome_quiet] = if look.light {
            [0xd0ccc2, 0xe6e2d8, 0xf4f1e9, 0xa49e90, 0x16130f, 0x504a3e]
        } else {
            [0x151a24, 0x1d2431, 0x283143, 0x0c1017, 0xeef1f7, 0x9aa4b8]
        }
        .map(rgb);
        let [paper_edge, ink, words, balloon] = if look.night {
            [0x3a465e, 0x0c1017, 0xeef1f7, 0x2e384c]
        } else {
            [0xe6dcc3, 0x16130f, 0x16130f, 0xfffdf7]
        }
        .map(rgb);
        Self {
            paper_edge,
            ink,
            words,
            balloon,
            yellow: rgb(0xffd23f),
            orange: rgb(0xff8a2b),
            caption: rgb(0xffe680),
            red: rgb(0xd83823),
            blue: rgb(0x2a70c4),
            green: rgb(0x2fae5b),
            shadow: C::BLACK,
            ground,
            side,
            raised,
            edge,
            chrome_ink,
            chrome_quiet,
        }
    }
    /// A panel ground tinted with an agent's colour: bright on day paper,
    /// deep on the night edition.
    pub fn wash(&self, hue: C) -> C {
        self.balloon.lerp_to_gamma(hue, WASH)
    }
}
/// Strength of an agent's colour in a panel ground.
const WASH: f32 = 0.34;

/// A panel: fill, contents clipped to the frame, then the inked border on top.
pub fn panel(g: &Painter, r: Rect, fill: C, p: &Palette, inside: impl FnOnce(&Painter)) {
    g.rect_filled(r, 0., fill);
    inside(&g.with_clip_rect(r.intersect(g.clip_rect())));
    g.rect_stroke(r, 0., Stroke::new(PANEL_INK, p.ink), StrokeKind::Inside);
}

/// One halftone cell drawn at the display's pixel density, cached per density.
fn dot_tile(ctx: &egui::Context) -> egui::TextureId {
    let density = ctx.pixels_per_point();
    let key = egui::Id::new("comic-halftone");
    if let Some((made_for, tex)) = ctx.data(|d| d.get_temp::<(f32, TextureHandle)>(key))
        && made_for == density
    {
        return tex.id();
    }
    let n = (DOT_PITCH * density).round().max(4.) as usize;
    let per_point = n as f32 / DOT_PITCH;
    let middle = n as f32 / 2.;
    let mut cell = egui::ColorImage::filled([n, n], C::TRANSPARENT);
    for y in 0..n {
        for x in 0..n {
            let d = (x as f32 + 0.5 - middle).hypot(y as f32 + 0.5 - middle) / per_point;
            let cover = ((DOT_RADIUS + DOT_EDGE - d) / DOT_EDGE).clamp(0., 1.);
            cell.pixels[y * n + x] = C::from_white_alpha((cover * 255.).round() as u8);
        }
    }
    let tex = ctx.load_texture("comic-halftone", cell, egui::TextureOptions::LINEAR_REPEAT);
    let id = tex.id();
    ctx.data_mut(|d| d.insert_temp(key, (density, tex)));
    id
}
/// Halftone dots as a shape, for a place kept earlier in the drawing order.
fn tone(ctx: &egui::Context, r: Rect, c: C) -> Shape {
    let uv = Rect::from_min_max(
        (r.min.to_vec2() / DOT_PITCH).to_pos2(),
        (r.max.to_vec2() / DOT_PITCH).to_pos2(),
    );
    Shape::image(dot_tile(ctx), r, uv, c)
}
/// Halftone dots over `r`, aligned to the screen so neighbouring panels match.
/// `c` carries the opacity, usually `alpha(ink, TONE)`.
pub fn halftone(g: &Painter, r: Rect, c: C) {
    g.add(tone(g.ctx(), r, c));
}

/// Rays over `r` that leave from `at`.
pub fn rays(g: &Painter, r: Rect, at: Pos2, (width, step): (f32, f32), turn: f32, c: C) {
    let g = g.with_clip_rect(r.intersect(g.clip_rect()));
    let reach = r.size().length();
    let mut a = 0f32;
    while a < 360. {
        let [from, to] = [a + turn, a + turn + width].map(|d| Vec2::angled(d.to_radians()));
        g.add(Shape::convex_polygon(
            vec![
                at + from * RAY_START,
                at + from * reach,
                at + to * reach,
                at + to * RAY_START,
            ],
            c,
            Stroke::NONE,
        ));
        a += step;
    }
}

/// Which way a balloon's tail points.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tail {
    None,
    /// Down, from near the left end of the bottom edge.
    Down,
    /// Sideways, from near the top of the left or right edge.
    Left,
    Right,
}
/// A speech balloon around `r`, which already includes its padding.
pub fn balloon_shape(g: &Painter, r: Rect, tail: Tail, p: &Palette) {
    g.add(balloon_parts(r, tail, p));
}
/// A balloon's shapes, for a place kept earlier in the drawing order.
pub fn balloon_parts(r: Rect, tail: Tail, p: &Palette) -> Shape {
    let round = BALLOON_ROUND.min(r.height() / 2.);
    let mut parts = vec![
        Shape::rect_filled(r, round, p.balloon),
        Shape::rect_stroke(r, round, Stroke::new(LINE_INK, p.ink), StrokeKind::Inside),
    ];
    // An ink wedge from inside the border outwards, then a balloon-coloured
    // wedge over the border so the tail opens into the balloon.
    let inner = r.shrink(LINE_INK);
    let wedges: Option<([Pos2; 3], [Pos2; 3])> = match tail {
        Tail::None => None,
        Tail::Down => {
            let (x, y) = (inner.left() + 26., inner.bottom());
            Some((
                [pos2(x, y), pos2(x + 16., y), pos2(x, y + 21.)],
                [
                    pos2(x + 3.5, y - 0.5),
                    pos2(x + 13.5, y - 0.5),
                    pos2(x + 3.5, y + 14.),
                ],
            ))
        }
        Tail::Left | Tail::Right => {
            let flip = if tail == Tail::Left { 1. } else { -1. };
            let x = if tail == Tail::Left {
                inner.left()
            } else {
                inner.right()
            };
            let y = inner.top() + 16.;
            Some((
                [pos2(x, y), pos2(x, y + 14.), pos2(x - 21. * flip, y)],
                [
                    pos2(x + 0.5 * flip, y + 3.5),
                    pos2(x + 0.5 * flip, y + 12.5),
                    pos2(x - 14. * flip, y + 3.5),
                ],
            ))
        }
    };
    if let Some((ink, paper)) = wedges {
        parts.push(Shape::convex_polygon(ink.to_vec(), p.ink, Stroke::NONE));
        parts.push(Shape::convex_polygon(
            paper.to_vec(),
            p.balloon,
            Stroke::NONE,
        ));
    }
    Shape::Vec(parts)
}
/// A balloon holding `text`, wrapped to `width`, with its top-left at `at`.
/// Returns the balloon's outline without the tail.
pub fn balloon(g: &Painter, at: Pos2, text: &str, width: f32, tail: Tail, p: &Palette) -> Rect {
    balloon_rows(g, at, text, width, usize::MAX, tail, p)
}
/// Height of a balloon around `rows` lines of words.
pub fn balloon_height(rows: usize) -> f32 {
    rows as f32 * BALLOON_LINE + (BALLOON_PAD.y + LINE_INK) * 2.
}
/// A speech balloon that keeps its first `rows` lines.
pub fn balloon_rows(
    g: &Painter,
    at: Pos2,
    text: &str,
    width: f32,
    rows: usize,
    tail: Tail,
    p: &Palette,
) -> Rect {
    let pad = BALLOON_PAD + Vec2::splat(LINE_INK);
    let mut job = LayoutJob::simple(
        text.into(),
        hand(16.5),
        p.words,
        (width - pad.x * 2.).max(1.),
    );
    job.wrap.max_rows = rows;
    let words = g.layout_job(job);
    let r = Rect::from_min_size(at, words.size() + pad * 2.);
    balloon_shape(g, r, tail, p);
    g.galley(r.min + pad, words, p.words);
    r
}

/// A narrator's caption box with its top-left at `at`. A tag caption is a
/// short label in lettering on the brighter yellow.
pub fn caption(g: &Painter, at: Pos2, text: &str, width: f32, tag: bool, p: &Palette) -> Rect {
    let pad = CAPTION_PAD + Vec2::splat(LINE_INK);
    let (job, fill) = if tag {
        (lettered(text, 18., p.ink, 0.06), p.yellow)
    } else {
        (
            LayoutJob::simple(text.into(), hand(15.5), p.ink, (width - pad.x * 2.).max(1.)),
            p.caption,
        )
    };
    let words = g.layout_job(job);
    let r = Rect::from_min_size(at, words.size() + pad * 2.);
    g.rect(
        r,
        0.,
        fill,
        Stroke::new(LINE_INK, p.ink),
        StrokeKind::Inside,
    );
    g.galley(r.min + pad, words, p.ink);
    r
}

/// Outline of a box around `at` with round corners, turned by `tilt`.
fn turned(at: Pos2, half: Vec2, (round, tilt): (f32, f32)) -> Vec<Pos2> {
    /// Points on a quarter turn of a round corner.
    const ARC: usize = 6;
    let turn = Rot2::from_angle(tilt);
    let steps = if round > 0. { ARC } else { 0 };
    let mut points = Vec::with_capacity((steps + 1) * 4);
    for (i, (x, y)) in [(1., 1.), (-1., 1.), (-1., -1.), (1., -1.)]
        .into_iter()
        .enumerate()
    {
        let centre = vec2(x * (half.x - round), y * (half.y - round));
        for k in 0..=steps {
            let angle = (i as f32 + k as f32 / steps.max(1) as f32) * TAU / 4.;
            points.push(at + turn * (centre + Vec2::angled(angle) * round));
        }
    }
    points
}
/// A hand-inked box, with a red tick that runs over its edge when on.
pub fn tick_box(g: &Painter, r: Rect, on: bool, hot: bool, p: Paint) {
    let c = Palette::new(p.look);
    let ground = if hot {
        design::alpha(c.yellow, 110)
    } else {
        C::TRANSPARENT
    };
    g.rect(r, 0., ground, (LINE_INK, c.ink), StrokeKind::Inside);
    if on {
        let at = |x: f32, y: f32| r.min + vec2(x, y) * r.size();
        let stroke = vec![at(0.12, 0.42), at(0.44, 0.9), at(1.12, -0.04)];
        g.add(Shape::line(stroke, Stroke::new(4.5_f32, c.red)));
    }
}
/// The rest of `ui` inside a framed panel.
pub fn inset(ui: &mut Ui, p: &Palette) -> Ui {
    /// Room between the frame and its contents.
    const PAD: Vec2 = vec2(18., 15.);
    let r = ui.available_rect_before_wrap();
    panel(ui.painter(), r, p.balloon, p, |_| {});
    ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(PAD)))
}
/// A caption box as an item of an egui layout.
pub fn caption_label(ui: &mut Ui, text: &str, p: &Palette) {
    let words = ui.painter().layout_no_wrap(text.into(), hand(16.5), p.ink);
    let (r, res) = ui.allocate_exact_size(words.size() + vec2(24., 11.), Sense::hover());
    res.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text));
    let g = ui.painter();
    g.rect(r, 0., p.caption, (LINE_INK, p.ink), StrokeKind::Inside);
    g.galley(r.center() - words.size() / 2., words, p.ink);
}
/// A card that is pressed: a chat, a file, an entry of a list. The chosen one
/// is yellow.
pub fn card_key(g: &Painter, r: Rect, press: Press, p: &Palette) -> Rect {
    let (lift, drop) = match press {
        Press::Hover | Press::MainHover => (-1., 4.),
        Press::Down | Press::MainDown => (2., 1.),
        _ => (0., 3.),
    };
    let fill = if matches!(press, Press::Chosen | Press::Main) {
        p.yellow
    } else {
        p.balloon
    };
    let body = Rect::from_min_max(r.min, r.max - Vec2::splat(3.)).translate(Vec2::splat(lift));
    g.rect_filled(body.translate(Vec2::splat(drop)), 0., p.ink);
    g.rect(body, 0., fill, (LINE_INK, p.ink), StrokeKind::Inside);
    body
}
/// A box around `at`, inked, with a hard shadow. `shape` is its corner radius
/// and tilt. Returns the upright bounds of all of it.
fn tilted_box(g: &Painter, at: Pos2, half: Vec2, shape: (f32, f32), fill: C, ink: C) -> Rect {
    /// Border of a tilted box, and its shadow's offset.
    const INK: f32 = 2.5;
    const DROP: f32 = 3.;
    let (round, tilt) = shape;
    let inner = ((round - INK).max(0.), tilt);
    let mut bounds = Rect::NOTHING;
    for (points, c) in [
        (turned(at + Vec2::splat(DROP), half, shape), ink),
        (turned(at, half, shape), ink),
        (turned(at, half - Vec2::splat(INK), inner), fill),
    ] {
        bounds |= Rect::from_points(&points);
        g.add(Shape::convex_polygon(points, c, Stroke::NONE));
    }
    bounds
}
/// How far something that asks for attention is into its nudge: mostly at
/// rest, with a short swing now and then. Schedules the frames it needs.
fn nudge(ctx: &egui::Context) -> f32 {
    /// Seconds from one nudge to the next, how long it lasts, and its swings.
    const EVERY: f64 = 5.;
    const LASTS: f64 = 0.9;
    const SWINGS: f32 = 2.;
    if ctx.style().animation_time == 0. {
        return 0.;
    }
    let t = ctx.input(|i| i.time) % EVERY;
    if t >= LASTS {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(EVERY - t));
        return 0.;
    }
    ctx.request_repaint();
    let x = (t / LASTS) as f32;
    (x * TAU * SWINGS).sin() * (1. - x)
}
/// Tilt of a caption stuck on a cover.
const CAPTION_TILT: f32 = -0.02;
/// A caption at a slight tilt, up to three lines. Returns its upright bounds.
pub fn tilted_caption(g: &Painter, at: Pos2, text: &str, width: f32, p: &Palette) -> Rect {
    let pad = vec2(15., 9.);
    let mut job = LayoutJob::simple(text.into(), hand(18.), p.ink, width - pad.x * 2.);
    job.wrap.max_rows = 3;
    let words = g.layout_job(job);
    let r = Rect::from_min_size(at, words.size() + pad * 2.);
    tilted_box(
        g,
        r.center(),
        r.size() / 2.,
        (0., CAPTION_TILT),
        p.caption,
        p.ink,
    );
    g.add(
        TextShape::new(r.min + pad, words, p.ink)
            .with_angle_and_anchor(CAPTION_TILT, Align2::CENTER_CENTER),
    );
    r
}
/// An agent's face in an inked circle of its own colour.
pub fn mug(g: &Painter, at: Pos2, size: f32, look: crew::Look, p: Paint, c: &Palette) {
    let hue = look.hue(false);
    g.circle(
        at,
        size / 2.,
        c.balloon.lerp_to_gamma(hue, 0.55),
        (2.5, c.ink),
    );
    look.draw(g, p.face, at, size * 0.86);
}
/// The badge of someone who has no robot: the owner, the room itself, or
/// nobody yet, as on the cards.
pub fn you(g: &Painter, at: Pos2, size: f32, who: &str, c: &Palette) {
    let (word, ground, ink) = match who {
        "user" => ("You".to_owned(), c.yellow, c.ink),
        "" => ("+".to_owned(), c.balloon, c.words),
        _ => {
            let initial = dashboard::sentence(who).chars().take(1).collect();
            (initial, c.yellow, c.ink)
        }
    };
    g.circle(at, size / 2., ground, (2.5, c.ink));
    let font = lettering(size * if word.len() > 1 { 0.36 } else { 0.5 });
    design::center(g, at.x, at.y, word, font, ink);
}

/// Someone who tells something in a panel of their own colour.
pub struct Teller<'a> {
    pub who: &'a str,
    /// Their robot, or none for the owner, the team and nobody.
    pub look: Option<crew::Look>,
    pub pose: poses::Pose,
    pub caption: &'a str,
    pub said: &'a str,
    /// Room kept free for keys next to the caption and under the balloon.
    pub keys_beside: f32,
    pub keys_below: f32,
}
/// Draws the panel: the figure on the left, a caption and a balloon beside
/// it. Returns where the balloon starts.
pub fn told(ui: &Ui, r: Rect, t: &Teller, art: &super::home::Art, c: &Palette) -> f32 {
    /// Widest balloon that is comfortable to read.
    const READABLE: f32 = 620.;
    // Keys beside the caption need the whole top row.
    let corner = t.keys_beside > 0.;
    let top = if corner { 46. } else { 26. };
    let tall = (r.height() - top).min(r.width() * 0.42);
    let stage = r.left() + (tall * 0.95).min(r.width() * 0.3);
    let ground = match t.look {
        Some(look) => c.wash(look.hue(false)),
        None => c.caption,
    };
    let middle = (r.left() + stage) / 2.;
    panel(ui.painter(), r, ground, c, |g| {
        halftone(g, r, design::alpha(c.ink, TONE));
        match t.look {
            Some(look) => {
                let feet = pos2(middle + 4., r.bottom() - 10.);
                let robot = poses::Robot {
                    pose: t.pose,
                    look,
                    feet,
                    height: tall,
                    flip: false,
                    life: art.life(g.ctx(), t.who, t.pose, false),
                };
                live::robot(g, &robot, art);
            }
            None => you(g, pos2(middle, r.center().y), tall.min(104.), t.who, c),
        }
    });
    let g = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let top = if corner {
        r.min
    } else {
        pos2(stage + 6., r.top() + 16.)
    };
    let width = r.right() - top.x - 16. - t.keys_beside;
    let head = caption(&g, top, t.caption, width, corner, c);
    let left = stage + 18.;
    let width = (r.right() - stage - 40.).min(READABLE);
    let room = r.bottom() - t.keys_below - head.bottom() - 14.;
    let rows = ((room - balloon_height(0)) / BALLOON_LINE).max(1.) as usize;
    let at = pos2(left, head.bottom() + 12.);
    balloon_rows(&g, at, t.said, width, rows, Tail::Left, c);
    left
}

/// A filled star-shaped outline: a fan from its centre, edged with a thin
/// stroke of the same colour so the outline is anti-aliased like other shapes.
fn star(g: &Painter, centre: Pos2, outline: Vec<Pos2>, c: C) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(centre, c);
    for &point in &outline {
        mesh.colored_vertex(point, c);
    }
    let n = outline.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    g.add(mesh);
    g.add(Shape::closed_line(outline, Stroke::new(SOFT_EDGE, c)));
}
/// A starburst filling `r`, with a hard ink shadow.
pub fn burst(g: &Painter, r: Rect, fill: C, p: &Palette) {
    for (offset, c) in [(Vec2::splat(HARD_SHADOW), p.ink), (Vec2::ZERO, fill)] {
        let outline = BURST
            .iter()
            .map(|&(x, y)| r.lerp_inside(vec2(x, y)) + offset)
            .collect();
        star(g, r.center() + offset, outline, c);
    }
}

/// Outlined sound-effect lettering ("MERGED!", "HANDOFF!") centred on `at`,
/// tilted, with a hard shadow. Returns the upright bounds.
pub fn sound_effect(g: &Painter, at: Pos2, text: &str, size: f32, fill: C, p: &Palette) -> Rect {
    effect(g, at, text, size, fill, SFX_TILT, p)
}
/// Sound-effect lettering at a tilt of its own.
pub fn effect(
    g: &Painter,
    at: Pos2,
    text: &str,
    size: f32,
    fill: C,
    tilt: f32,
    p: &Palette,
) -> Rect {
    let words = g.layout_job(lettered(text, size, fill, 0.03));
    let origin = at - words.size() / 2.;
    // Outline and shadow scale with the lettering: 2.5 and 4 points at 64.
    let outline = size * 2.5 / 64.;
    let drop = Vec2::splat(size * 4. / 64.);
    let place = |offset: Vec2, color: Option<C>| {
        let mut s = TextShape::new(origin + offset, words.clone(), fill)
            .with_angle_and_anchor(tilt, Align2::CENTER_CENTER);
        if let Some(c) = color {
            s = s.with_override_text_color(c);
        }
        g.add(s);
    };
    for base in [drop, Vec2::ZERO] {
        for k in 0..12 {
            place(
                base + Vec2::angled(k as f32 * TAU / 12.) * outline,
                Some(p.ink),
            );
        }
    }
    place(Vec2::ZERO, None);
    Rect::from_min_size(origin, words.size())
}

/// A tilted rubber stamp ("DONE!", "READ ONLY") centred on `at`.
pub fn stamp(g: &Painter, at: Pos2, text: &str, size: f32, c: C, tilt: f32) -> Rect {
    let words = g.layout_job(lettered(text, size, c, 0.06));
    let half = words.size() / 2. + vec2(5., 0.) + Vec2::splat(STAMP_INK);
    let turn = Rot2::from_angle(tilt);
    let corners = [
        vec2(-half.x, -half.y),
        vec2(half.x, -half.y),
        vec2(half.x, half.y),
        vec2(-half.x, half.y),
    ]
    .map(|v| at + turn * v)
    .to_vec();
    g.add(Shape::closed_line(corners, Stroke::new(STAMP_INK, c)));
    let origin = at - words.size() / 2.;
    g.add(TextShape::new(origin, words, c).with_angle_and_anchor(tilt, Align2::CENTER_CENTER));
    Rect::from_center_size(at, half * 2.)
}

/// Colour of a hard-shadow button.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pow {
    Yellow,
    Orange,
    Red,
    Blue,
    Green,
    Plain,
}
/// A lettered button that sits on a hard shadow: it lifts on hover and is
/// pressed down onto the shadow while held.
pub fn pow(ui: &mut Ui, text: &str, kind: Pow, size: f32, p: &Palette) -> Response {
    let words = ui
        .painter()
        .layout_job(lettered(text, size, C::PLACEHOLDER, 0.05));
    let face = words.size() + (BUTTON_PAD + Vec2::splat(LINE_INK)) * 2.;
    // One point of room above and left for the hover lift, and the shadow below.
    let (r, _) = ui.allocate_exact_size(face + Vec2::splat(HARD_SHADOW + 2.), Sense::hover());
    let body = Rect::from_min_size(r.min + Vec2::splat(1.), face);
    pow_at(ui, body, text, text, kind, size, p)
}
/// The same button filling `body`, with its shadow outside it. `name` says
/// more than the words on it where that helps.
pub fn pow_at(
    ui: &Ui,
    body: Rect,
    name: &str,
    text: &str,
    kind: Pow,
    size: f32,
    p: &Palette,
) -> Response {
    let free = ui.is_enabled();
    pow_face(ui, body, name, (kind, free), p, |g, body, ink| {
        let words = g.layout_job(lettered(text, size, ink, 0.05));
        g.galley(body.center() - words.size() / 2., words, ink);
    })
}
/// The button with `face` drawn on it, and whether it can be pressed.
fn pow_face(
    ui: &Ui,
    body: Rect,
    name: &str,
    (kind, enabled): (Pow, bool),
    p: &Palette,
    face: impl FnOnce(&Painter, Rect, C),
) -> Response {
    /// How much darker green is under white lettering.
    const DEEPER: f32 = 0.2;
    let (fill, ink) = match kind {
        Pow::Yellow => (p.yellow, p.ink),
        Pow::Orange => (p.orange, p.ink),
        Pow::Red => (p.red, C::WHITE),
        Pow::Blue => (p.blue, C::WHITE),
        Pow::Green => (p.green.lerp_to_gamma(p.ink, DEEPER), C::WHITE),
        Pow::Plain => (p.balloon, p.words),
    };
    let place = (body.left().round() as i32, body.top().round() as i32);
    let res = design::hit(ui, body, name, (name, place));
    let (lift, drop) = if !enabled {
        (0., HARD_SHADOW)
    } else if res.is_pointer_button_down_on() {
        (3., 1.)
    } else if res.hovered() {
        (-1., HARD_SHADOW + 1.)
    } else {
        (0., HARD_SHADOW)
    };
    let mut g = ui.painter().clone();
    if !enabled {
        g.multiply_opacity(DISABLED);
    }
    let body = body.translate(Vec2::splat(lift));
    g.rect_filled(body.translate(Vec2::splat(drop)), BUTTON_ROUND, p.shadow);
    g.rect(
        body,
        BUTTON_ROUND,
        fill,
        Stroke::new(LINE_INK, p.ink),
        StrokeKind::Inside,
    );
    face(&g, body, ink);
    res
}

/// Rounding, border and shadow of ordinary buttons and boxes.
const KEY_ROUND: f32 = 7.;
const KEY_INK: f32 = 2.5;
const KEY_SHADOW: f32 = 3.;
/// The face of an ordinary button, sitting on a hard shadow.
pub fn button(parts: &mut Vec<Shape>, r: Rect, fill: C, press: Press, edge: Stroke) {
    let (lift, drop) = match press {
        Press::Up | Press::Main => (0., KEY_SHADOW),
        Press::Hover | Press::MainHover => (-1., KEY_SHADOW + 1.),
        Press::Down | Press::MainDown | Press::Chosen => (1., 1.),
    };
    let r = r.translate(Vec2::splat(lift));
    parts.push(Shape::rect_filled(
        r.translate(Vec2::splat(drop)),
        KEY_ROUND,
        edge.color,
    ));
    parts.push(egui::epaint::RectShape::new(r, KEY_ROUND, fill, edge, StrokeKind::Inside).into());
}
/// Draws a button face for a page that lays out its own buttons.
pub fn key(g: &Painter, r: Rect, press: Press, p: Paint) {
    let night = p.look.night;
    let fill = match press {
        Press::Main | Press::MainHover | Press::MainDown => looks::MAIN_YELLOW,
        Press::Hover | Press::Down | Press::Chosen => p.layer(),
        Press::Up => p.surface(),
    };
    let ink = if night { rgb(0x0c1017) } else { rgb(0x16130f) };
    let mut parts = Vec::with_capacity(2);
    button(&mut parts, r, fill, press, Stroke::new(KEY_INK, ink));
    g.extend(parts);
}
/// An inked box for grouped controls and lists.
pub fn frame(g: &Painter, r: Rect, fill: C, p: Paint) {
    let ink = if p.look.night {
        rgb(0x0c1017)
    } else {
        rgb(0x16130f)
    };
    g.rect(r, 2., fill, (LINE_INK, ink), StrokeKind::Inside);
}

/// The curled bottom-right corner of the printed page `r`.
pub fn curl(g: &Painter, r: Rect, p: &Palette) {
    const SIZE: f32 = 40.;
    let corner = r.right_bottom();
    let (across, down) = (corner - vec2(SIZE, 0.), corner - vec2(0., SIZE));
    // The ground shows where the corner lifted, and the paper's back folds in.
    g.add(Shape::convex_polygon(
        vec![across, corner, down],
        p.ground,
        Stroke::NONE,
    ));
    let tip = corner - Vec2::splat(SIZE * 0.86);
    for (shift, c) in [(-3., C::from_black_alpha(34)), (0., p.paper_edge)] {
        g.add(Shape::convex_polygon(
            vec![across, tip + Vec2::splat(shift), down],
            c,
            Stroke::NONE,
        ));
    }
}
