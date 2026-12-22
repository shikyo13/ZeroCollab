//! Files in the comic: manila folders, a starburst score, and changes as a
//! list with green and red blocks.
use super::{
    super::{
        files::{Access, Folder, Mark, Marks, Row, Score},
        home::Art,
    },
    *,
};
use design::{alpha, hit, rect};

const MANILA: C = C::from_rgb(0xec, 0xc9, 0x8a);
/// A folder's tab, its body, and the shadow under it.
const TAB: Vec2 = vec2(140., 22.);
const BODY: f32 = 96.;
const SHADOW: f32 = 4.;
/// Seconds the stamp takes to come down, and how large it starts.
const SLAM: f64 = 0.22;
const SLAM_FROM: f32 = 1.8;
const STAMP: f32 = 21.;

/// A manila folder with a stamp for what the team may do in it. Returns
/// whether the stamp was pressed.
pub fn folder(ui: &mut Ui, f: &Folder, free: bool, why: &str, art: &Art, p: Paint) -> bool {
    let c = Palette::new(p.look);
    let r = design::block(ui, TAB.y + BODY + SHADOW + 6.);
    let r = Rect::from_min_max(r.min, r.max - vec2(SHADOW + 1., SHADOW + 6.));
    let g = ui.painter();
    let body = Rect::from_min_max(r.min + vec2(0., TAB.y), r.max);
    let tab = Rect::from_min_size(r.min, TAB + vec2(0., 8.));
    g.rect_filled(body.translate(Vec2::splat(SHADOW)), 0., c.ink);
    let top = egui::CornerRadius {
        nw: 8,
        ne: 8,
        sw: 0,
        se: 0,
    };
    g.rect(tab, top, MANILA, (LINE_INK, c.ink), StrokeKind::Inside);
    g.rect(body, 0., MANILA, (LINE_INK, c.ink), StrokeKind::Inside);
    // The tab and the body are one sheet of card.
    let seam = rect(
        tab.left() + LINE_INK,
        body.top(),
        tab.width() - LINE_INK * 2.,
        LINE_INK,
    );
    g.rect_filled(seam, 0., MANILA);

    let (word, hue) = match f.access {
        Some(a @ Access::Edit) => (a.words(), c.red),
        Some(a) => (a.words(), c.blue),
        None => ("Use this", c.ink),
    };
    let size = g.layout_job(lettered(word, STAMP, hue, 0.06)).size() + vec2(24., 16.);
    let place = Rect::from_center_size(
        pos2(body.right() - 18. - size.x / 2., body.top() + 34.),
        size,
    );
    let left = body.left() + 18.;
    let line = |y: f32, h: f32, right: f32| rect(left, body.top() + y, right - left, h);
    let beside = place.left() - 10.;
    design::line_in(
        g,
        line(9., 32., beside),
        &f.name.to_uppercase(),
        lettering(27.),
        c.ink,
    );
    design::line_in(g, line(42., 22., beside), &f.path, hand(16.5), c.ink);
    design::line_in(
        g,
        line(64., 22., body.right() - 14.),
        &f.note,
        hand(16.5),
        c.ink,
    );

    let name = match f.access {
        Some(_) => format!("{word}, {}", f.name),
        None => format!("Use folder {}", f.name),
    };
    let res = hit(ui, place, &name, ("stamp", &f.path)).on_hover_text(why);
    let mut g = ui.painter().clone();
    if !free && f.access.is_none() {
        g.multiply_opacity(DISABLED);
    }
    if res.hovered() && free {
        g.add(Shape::convex_polygon(
            tilted(place, STAMP_TILT),
            alpha(C::WHITE, 90),
            Stroke::NONE,
        ));
    }
    let scale = slam(ui, &f.path, word, art.moving);
    stamp(&g, place.center(), word, STAMP * scale, hue, STAMP_TILT);
    res.clicked() && free
}
/// Corners of `r` turned about its centre.
fn tilted(r: Rect, tilt: f32) -> Vec<Pos2> {
    let turn = Rot2::from_angle(tilt);
    [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ]
    .map(|p| r.center() + turn * (p - r.center()))
    .to_vec()
}
/// How large the stamp is while it comes down after its word changed.
fn slam(ui: &Ui, place: &str, word: &'static str, moving: bool) -> f32 {
    let id = egui::Id::new(("slam", place));
    let now = ui.input(|i| i.time);
    let (last, since) = ui
        .data(|d| d.get_temp::<(&'static str, f64)>(id))
        .unwrap_or((word, f64::NEG_INFINITY));
    let since = if last == word { since } else { now };
    ui.data_mut(|d| d.insert_temp(id, (word, since)));
    let left = 1. - ((now - since) / SLAM).min(1.) as f32;
    if !moving || left <= 0. {
        return 1.;
    }
    ui.ctx().request_repaint();
    1. + (SLAM_FROM - 1.) * left * left
}

/// Tests that passed and failed, each in a starburst.
pub fn score(ui: &mut Ui, s: &Score, p: Paint) {
    const HEIGHT: f32 = 158.;
    const BURSTS: [f32; 2] = [156., 136.];
    let c = Palette::new(p.look);
    let r = design::block(ui, HEIGHT + 24.);
    let g = ui.painter();
    let start = r.center().x - (BURSTS[0] + BURSTS[1] + 10.) / 2.;
    let calm = c.balloon.lerp_to_gamma(rgb(0x2fae5b), 0.18);
    let failed = if s.rest == 0 { calm } else { c.red };
    let (pale, bold) = (c.words, C::WHITE);
    let ink = if s.rest == 0 { pale } else { bold };
    let mut x = start;
    for (width, fill, ink, n, word) in [
        (BURSTS[0], c.yellow, c.ink, s.passed, "passed!"),
        (BURSTS[1], failed, ink, s.rest, s.rest_word),
    ] {
        let at = rect(x, r.top() + (HEIGHT - width) / 2., width, width - 6.);
        burst(g, at, fill, &c);
        let middle = at.center();
        design::center(g, middle.x, middle.y - 10., n, lettering(44.), ink);
        design::center(g, middle.x, middle.y + 22., word, hand(17.), ink);
        x += width + 10.;
    }
    design::center(
        g,
        r.center().x,
        r.bottom() - 11.,
        &s.note,
        hand(16.5),
        p.ink,
    );
}

/// Height of a line of the list, and the blocks at its right.
const ROW: f32 = 56.;
const BLOCKS: usize = 8;
const BLOCK: Vec2 = vec2(9., 16.);

pub fn row(ui: &mut Ui, row: &Row, free: bool, p: Paint) -> bool {
    let c = Palette::new(p.look);
    let r = design::block(ui, ROW);
    let res = hit(ui, r, &row.name, ("file-row", &row.name));
    let g = ui.painter();
    if row.chosen || res.hovered() && free {
        g.rect_filled(r, 0., if row.chosen { c.caption } else { p.layer() });
    }
    let ink = if row.chosen { c.ink } else { p.ink };
    let quiet = if row.chosen { c.ink } else { p.quiet };
    let face = r.left_center() + vec2(24., 0.);
    if row.who.is_empty() {
        you(g, face, 36., "?", &c);
    } else {
        mug(g, face, 36., row.look, p, &c);
    }
    let blocks = BLOCKS as f32 * (BLOCK.x + 2.);
    let right = r.right()
        - 8.
        - if row.counts.is_some() {
            blocks + 8.
        } else {
            0.
        };
    let left = r.left() + 54.;
    let line = |y: f32| rect(left, r.top() + y, right - left, 22.);
    design::line_in(g, line(6.), &row.path, hand(17.), ink);
    let note = match row.counts {
        Some(n) => format!("+{} −{} {}", n.added, n.removed, row.note),
        None => row.note.clone(),
    };
    design::line_in(g, line(28.), &note, hand(15.), quiet);
    if let Some(counts) = row.counts {
        let green = counts.blocks(BLOCKS);
        for i in 0..BLOCKS {
            let at = pos2(
                r.right() - 8. - blocks + i as f32 * (BLOCK.x + 2.),
                r.center().y - 8.,
            );
            let fill = if i < green { c.green } else { c.red };
            let part = Rect::from_min_size(at, BLOCK);
            g.rect(part, 0., fill, (1.5, c.ink), StrokeKind::Inside);
        }
    }
    let foot = [r.left_bottom(), r.right_bottom()];
    let dash = Stroke::new(1.5_f32, alpha(p.ink, 70));
    g.extend(Shape::dashed_line(&foot, dash, 6., 4.));
    res.clicked() && free
}

/// The white box a file is printed in, and how its lines are marked.
pub fn code(g: &Painter, r: Rect, p: Paint) -> Marks {
    let c = Palette::new(p.look);
    g.rect(r, 0., c.balloon, (LINE_INK, c.ink), StrokeKind::Inside);
    let (green, red) = if c.day() {
        (rgb(0xb8f0c6), rgb(0xffc2bb))
    } else {
        (rgb(0x23593a), rgb(0x6e2b2b))
    };
    let mark = |ground: C, struck: bool| Mark {
        ink: c.words,
        ground,
        struck,
    };
    Marks {
        added: mark(green, false),
        removed: mark(red, true),
        kept: mark(C::TRANSPARENT, false),
    }
}
