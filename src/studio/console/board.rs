//! Board drawing for the console look: a rack of bins with display headers,
//! holding cartridges with label tape.
use super::{super::board_view::CardFace, *};
use design::rect;

/// Depth of a bin in the rack.
const BIN_ROUND: f32 = 6.;

pub fn column(g: &Painter, zone: Rect, hue: C, over: bool, p: Paint) {
    let m = Metal::new(p.light);
    let dark = mix(m.bottom, C::BLACK, if p.light { 0.1 } else { 0.32 });
    g.rect_filled(zone.translate(vec2(0., 1.)), BIN_ROUND, m.shine);
    g.rect_filled(zone, BIN_ROUND, dark);
    g.add(blend(
        Rect::from_min_size(zone.min + vec2(3., 1.), vec2(zone.width() - 6., 9.)),
        C::from_black_alpha(if p.light { 60 } else { 110 }),
        C::TRANSPARENT,
    ));
    let (width, edge) = if over { (2., hue) } else { (1., m.seam) };
    g.rect_stroke(zone, BIN_ROUND, (width, edge), StrokeKind::Inside);
}
pub fn heading(g: &Painter, r: Rect, name: &str, n: usize, hue: C, roll: (f32, f32), p: Paint) {
    let glass = r.expand2(vec2(1., 0.));
    display(g, glass);
    lamp(
        g,
        pos2(glass.left() + 14., glass.center().y),
        3.6,
        if p.light {
            hue.lerp_to_gamma(C::WHITE, 0.35)
        } else {
            hue
        },
        n > 0,
    );
    let text = n.min(999).to_string();
    let w = segment_width(&text, 21.);
    matrix(
        g,
        pos2(glass.left() + 27., glass.center().y - 6.5),
        glass.width() - 40. - w,
        1.9,
        name,
        DISPLAY_INK,
    );
    digits(
        g,
        pos2(
            glass.right() - 10. - w,
            glass.center().y - 10.5 + roll.0 * 0.4,
        ),
        21.,
        &text,
        design::alpha(AMBER, (roll.1 * 255.) as u8),
    );
}
pub fn card(g: &Painter, r: Rect, face: &CardFace, p: Paint) {
    let m = Metal::new(p.light);
    let body = Rect::from_min_max(r.min, r.max - vec2(0., 2.));
    g.add(
        RectShape::filled(body.translate(vec2(0., 2.)), 5., C::from_black_alpha(110))
            .with_blur_width(4.),
    );
    let top = if face.hovered {
        mix(m.top, C::WHITE, if p.light { 0.7 } else { 0.1 })
    } else {
        m.top
    };
    g.rect_filled(body, 5., m.bottom);
    g.rect_filled(
        Rect::from_min_max(body.min, pos2(body.right(), body.top() + 12.)),
        5.,
        top,
    );
    g.add(blend(body.shrink2(vec2(0., 5.)), top, m.bottom));
    g.hline(
        body.left() + 5.0..=body.right() - 5.,
        body.top() + 1.5,
        (1., m.shine),
    );
    // Finger grip along the bottom edge.
    if !face.done && !face.list {
        for i in 0..5 {
            let x = body.center().x - 14. + i as f32 * 7.;
            g.vline(
                x,
                body.bottom() - 7.0..=body.bottom() - 2.,
                (1.5, m.seam.gamma_multiply(0.7)),
            );
        }
    }
    let (width, edge) = if face.focus {
        (2., ORANGE)
    } else {
        (1., m.seam)
    };
    g.rect_stroke(body, 5., (width, edge), StrokeKind::Inside);
}
/// The label strip a card's title is printed on.
pub fn label_strip(g: &Painter, r: Rect) {
    g.rect_filled(r.translate(vec2(0., 1.)), 2., C::from_black_alpha(60));
    g.rect_filled(r, 2., TAPE);
}
/// Priority as lamps: three lit for the most urgent.
pub fn pips(g: &Painter, right: f32, y: f32, priority: u64) {
    for i in 0..3 {
        lamp(
            g,
            pos2(right - 5. - i as f32 * 10., y),
            3.,
            ORANGE,
            i < 4_u64.saturating_sub(priority.max(1)),
        );
    }
}
/// The lamp on a card that waits for the owner's decision.
pub fn needs_you(g: &Painter, right: f32, y: f32) {
    let r = rect(right - 82., y - 10., 82., 20.);
    display(g, r);
    lamp(g, pos2(r.left() + 11., y), 3.4, ORANGE, true);
    matrix(
        g,
        pos2(r.left() + 21., y - 4.),
        60.,
        1.15,
        "Your call",
        ORANGE,
    );
}
