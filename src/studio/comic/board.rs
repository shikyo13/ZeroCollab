//! Board drawing for the comic look: inked columns under caption headers,
//! and halftone cards in the owner's colour.
use super::{super::board_view::CardFace, *};
use design::{alpha, rect};

/// Tilt of the tag on a card that waits for the owner's decision.
const TAG_TILT: f32 = -0.07;
/// Halftone over a card, lighter than over a story panel.
const CARD_TONE: u8 = 20;

pub fn column(g: &Painter, zone: Rect, hue: C, over: bool, p: Paint) {
    let c = Palette::new(p.look);
    let fill = if over {
        c.wash(hue)
    } else {
        c.paper.lerp_to_gamma(c.ink, 0.06)
    };
    g.rect(zone, 2., fill, (LINE_INK, c.ink), StrokeKind::Inside);
}
/// Column title as a caption box, with its count in a burst.
pub fn heading(g: &Painter, r: Rect, name: &str, n: usize, hue: C, roll: (f32, f32), p: Paint) {
    let c = Palette::new(p.look);
    let band = Rect::from_min_max(r.min + vec2(-6., -3.), r.max + vec2(6., -4.));
    g.rect(band, 0., c.yellow, (LINE_INK, c.ink), StrokeKind::Inside);
    halftone(g, band.shrink(LINE_INK), alpha(c.ink, 26));
    design::label(
        g,
        r.left() + 6.,
        band.center().y,
        name,
        lettering(17.5),
        c.ink,
    );
    let at = pos2(r.right() - 14., band.center().y);
    g.circle(at, 13., c.balloon, (2., c.ink));
    g.circle_filled(at + vec2(-24., 0.), 4., hue);
    let ink = alpha(c.words, (roll.1 * 255.) as u8);
    design::center(g, at.x, at.y + roll.0, n, lettering(15.), ink);
}
pub fn card(g: &Painter, r: Rect, face: &CardFace, p: Paint) {
    let c = Palette::new(p.look);
    let body = Rect::from_min_max(r.min, r.max - vec2(3., 3.));
    let lift = if face.hovered { 1. } else { 0. };
    g.rect_filled(body.translate(vec2(3., 3.)), 2., c.ink);
    let body = body.translate(vec2(-lift, -lift));
    let fill = if face.done || !face.owned {
        c.balloon
    } else if face.active {
        c.balloon.lerp_to_gamma(face.hue, 0.3)
    } else {
        c.balloon.lerp_to_gamma(face.hue, 0.15)
    };
    g.rect_filled(body, 2., fill);
    if face.owned && !face.done {
        // Tone gathers in the lower corner, as on a printed panel.
        let tone = Rect::from_min_max(body.lerp_inside(vec2(0.45, 0.)), body.max);
        halftone(g, tone, alpha(face.hue, CARD_TONE * 2));
    }
    if face.active {
        speed_lines(g, body, alpha(c.ink, 9));
    }
    let (width, ink) = if face.focus {
        (4., c.red)
    } else {
        (2.5, c.ink)
    };
    g.rect_stroke(body, 2., (width, ink), StrokeKind::Inside);
}
/// The tag on a card that waits for the owner's decision.
pub fn needs_you(g: &Painter, right: f32, y: f32, p: Paint) {
    let c = Palette::new(p.look);
    let words = g.layout_job(lettered("Needs you!", 13.5, C::WHITE, 0.04));
    let half = words.size() / 2. + vec2(7., 2.);
    let at = pos2(right - half.x + 2., y);
    let turn = Rot2::from_angle(TAG_TILT);
    let quad = |grow: f32, shift: Vec2| {
        [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)]
            .map(|(x, y)| at + shift + turn * vec2(x * (half.x + grow), y * (half.y + grow)))
            .to_vec()
    };
    g.add(Shape::convex_polygon(
        quad(2., vec2(2., 2.)),
        c.ink,
        Stroke::NONE,
    ));
    g.add(Shape::convex_polygon(
        quad(2., Vec2::ZERO),
        c.ink,
        Stroke::NONE,
    ));
    g.add(Shape::convex_polygon(
        quad(0., Vec2::ZERO),
        c.red,
        Stroke::NONE,
    ));
    g.add(
        TextShape::new(at - words.size() / 2., words, C::WHITE)
            .with_angle_and_anchor(TAG_TILT, Align2::CENTER_CENTER),
    );
}
/// The stamp on a finished card.
pub fn done(g: &Painter, right: f32, y: f32, p: Paint) {
    stamp(
        g,
        pos2(right - 22., y),
        "Done!",
        13.,
        p.stages[4],
        STAMP_TILT,
    );
}
/// An empty column's outline.
pub fn empty(g: &Painter, zone: Rect, p: Paint) {
    let c = Palette::new(p.look);
    halftone(
        g,
        rect(
            zone.left() + LINE_INK,
            zone.bottom() - zone.height() * 0.3,
            zone.width() - LINE_INK * 2.,
            zone.height() * 0.3 - LINE_INK,
        ),
        alpha(c.ink, 14),
    );
}
