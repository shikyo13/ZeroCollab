//! Board drawing for the console look: a rack of bins with display headers,
//! holding dark cartridges with a display each.
use super::{super::board_view::CardFace, *};

/// Room between a bin's edge and its cartridges, and between two bins.
pub const INSIDE: Margin = Margin {
    left: 18,
    right: 18,
    top: 14,
    bottom: 22,
};
pub const GAP: f32 = 12.;

pub fn column(g: &Painter, zone: Rect, hue: C, over: bool, p: Paint) {
    module(g, zone, p);
    screws(g, zone, p);
    if over {
        g.rect_stroke(zone, MODULE_ROUND, (3., hue), StrokeKind::Inside);
    }
}
pub fn heading(g: &Painter, r: Rect, name: &str, n: usize, hue: C, roll: (f32, f32), p: Paint) {
    display(g, r, p);
    let y = r.center().y;
    lamp(g, pos2(r.left() + 15., y), 4., hue, n > 0);
    let text = format!("{:2}", n.min(999));
    let w = segment_width(&text, DIGITS);
    let name_room = Rect::from_min_max(
        pos2(r.left() + 28., y - 10.),
        pos2(r.right() - w - 16., y + 10.),
    );
    lit_text(g, name_room, name, 14., DISPLAY_INK, 1);
    digits(
        g,
        pos2(r.right() - 10. - w, y - DIGITS / 2. + roll.0 * 0.4),
        DIGITS,
        &text,
        design::alpha(DISPLAY_INK, (roll.1 * 255.) as u8),
    );
}
/// Height of a column's count.
const DIGITS: f32 = 24.;
/// The light in a cartridge's left edge that shows its priority: its distance
/// from the edge, its width, and what it leaves free above and below.
const LIGHT: (f32, f32, f32) = (3., 4., 6.);
/// Room the light takes from a cartridge's contents.
pub const EDGE: f32 = 5.;
pub fn card(g: &Painter, r: Rect, face: &CardFace, p: Paint) {
    let body = Rect::from_min_max(r.min, r.max - vec2(0., 2.));
    if let Some(kit) = p.kit {
        let part = if face.hovered {
            &sheet::CARTRIDGE_HOVER
        } else {
            &sheet::CARTRIDGE
        };
        g.add(kit.stretch(part, body));
    }
    if let Some(level) = face.priority {
        let (inset, width, free) = LIGHT;
        let place = Rect::from_min_max(
            body.min + vec2(inset, free),
            pos2(body.left() + inset + width, body.bottom() - free),
        );
        let c = p.priority(level);
        let halo = RectShape::filled(place.expand(1.), width, design::alpha(c, 110));
        g.add(halo.with_blur_width(7.));
        g.rect_filled(place, width / 2., c);
    }
    if face.focus {
        g.rect_stroke(body, 5., (3., p.focus), StrokeKind::Outside);
    }
}
/// The label tape a card's title is embossed on.
pub fn label_strip(g: &Painter, r: Rect, p: Paint) {
    if let Some(kit) = p.kit {
        g.add(kit.stretch(&sheet::TAPE, r));
    }
}
/// Print on label tape, which is dark on aluminium and light on black.
pub fn tape_ink(light: bool) -> C {
    if light { rgb(0xf3f3f3) } else { rgb(0x141416) }
}
/// Size of a priority lamp and the distance from one to the next.
const PIP: f32 = 3.;
const PIP_STEP: f32 = 9.;
/// Width below which a cartridge stacks its priority lamps, so that its title
/// keeps more room.
pub const NARROW: f32 = 170.;
/// Room the priority lamps take beside a title.
pub fn pips_room(stacked: bool) -> f32 {
    if stacked { 13. } else { 31. }
}
/// Priority as lamps in its colour: three lit for the most urgent. `first` is
/// the middle of the lamp that lights first, on the right or at the bottom.
pub fn pips(g: &Painter, first: Pos2, stacked: bool, level: u64, p: Paint) {
    let c = p.priority(level);
    let step = if stacked { Vec2::UP } else { Vec2::LEFT } * PIP_STEP;
    for i in 0..priority::DOTS {
        let at = first + step * i as f32;
        if i < priority::dots(level) {
            lamp(g, at, PIP, c, true);
        } else {
            g.circle(at, PIP, DISPLAY, (1., mix(DISPLAY, c, 0.7)));
        }
    }
}
/// The lamp on a card that waits for the owner's decision.
pub fn needs_you(g: &Painter, right: f32, y: f32) {
    let words = "Needs you";
    let r = design::right(g, right, y, words, design::bold(12.), ORANGE);
    lamp(g, pos2(r - 10., y), 4., ORANGE, true);
}
