//! Files on the console: drive bays, a counter for the tests, and changes on
//! a display.
use super::{
    super::files::{Access, Folder, Mark, Marks, Row, Score},
    board::{label_strip, tape_ink},
    *,
};
use design::{hit, rect};
use egui::Ui;

const BAY: f32 = 112.;
const LEVER: f32 = 32.;
/// Seconds the lever takes to flick over.
const FLICK: f32 = 0.15;

/// A drive bay: name plate, display and the lever for what the team may do.
/// Returns whether the lever was flicked.
pub fn folder(ui: &mut Ui, f: &Folder, free: bool, why: &str, p: Paint) -> bool {
    let r = design::block(ui, BAY);
    let g = ui.painter();
    if let Some(kit) = p.kit {
        g.add(kit.stretch(&sheet::BAY, r));
    }
    let lamp_at = r.left_center() + vec2(17., 0.);
    lamp(g, lamp_at, 4.5, GREEN, f.access.is_some());
    const SWITCH: f32 = 96.;
    let left = r.left() + 40.;
    let width = r.right() - SWITCH - left;
    let plate = rect(left, r.top() + 12., width, 28.);
    label_strip(g, plate, p);
    design::line_in(
        g,
        plate.shrink2(vec2(10., 0.)),
        &f.name.to_uppercase(),
        design::tape(14.),
        tape_ink(p.light),
    );
    let glass = rect(
        left,
        plate.bottom() + 8.,
        width,
        r.bottom() - 12. - plate.bottom() - 8.,
    );
    display(g, glass, p);
    let inner = glass.shrink2(vec2(11., 7.));
    let line = |i: f32| rect(inner.left(), inner.top() + i * 18., inner.width(), 18.);
    lit_text(g, line(0.), &f.path.to_uppercase(), 13.5, DISPLAY_INK, 1);
    lit_text(g, line(1.), &f.note.to_uppercase(), 13.5, AMBER, 1);

    let switch = Rect::from_min_max(
        pos2(r.right() - SWITCH + 4., r.top() + 8.),
        r.max - vec2(4., 8.),
    );
    let (word, up) = match f.access {
        Some(a) => (
            a.words(),
            match a {
                Access::Edit => 1.,
                Access::Propose => 0.5,
                Access::Read => 0.,
            },
        ),
        None => ("Use this", 0.),
    };
    let name = match f.access {
        Some(_) => format!("{word}, {}", f.name),
        None => format!("Use folder {}", f.name),
    };
    let res = hit(ui, switch, &name, ("bay", &f.path)).on_hover_text(why);
    let at = ui
        .ctx()
        .animate_value_with_time(res.id.with("lever"), up, FLICK);
    let g = ui.painter();
    let middle = switch.center() - vec2(0., 10.);
    lever(g, middle, LEVER, at, p);
    // Print on the dark bay is light in both finishes.
    let ink = if res.hovered() && free {
        ORANGE
    } else {
        rgb(0xe9e9ea)
    };
    let y = middle.y + LEVER / 2. + 14.;
    design::center(g, middle.x, y, word.to_uppercase(), design::bold(11.5), ink);
    res.clicked() && free
}

/// Tests that passed and failed, as counters on a display.
pub fn score(ui: &mut Ui, s: &Score, p: Paint) {
    const DIGITS: f32 = 38.;
    let r = design::block(ui, 88.);
    let g = ui.painter();
    display(g, r, p);
    let mut x = r.left() + 16.;
    let y = r.top() + 12.;
    for (n, word, hue) in [
        (s.passed, "PASSED", GREEN),
        (s.rest, &s.rest_word.to_uppercase(), RED),
    ] {
        let text = n.to_string();
        x += digits(g, pos2(x, y), DIGITS, &text, DISPLAY_INK) + 14.;
        lamp(g, pos2(x, y + DIGITS / 2.), 4.5, hue, n > 0);
        let at = pos2(x + 11., y + DIGITS / 2.);
        x = lit(g, at, egui::Align2::LEFT_CENTER, word, 14., DISPLAY_INK).right() + 24.;
    }
    let foot = rect(r.left() + 16., r.bottom() - 27., r.width() - 28., 18.);
    lit_text(g, foot, &s.note.to_uppercase(), 13., DISPLAY_DIM, 1);
}

const ROW: f32 = 44.;
const BLOCKS: usize = 10;
const BLOCK: f32 = 9.;

/// The display that lists changed or held files.
pub fn list(ui: &mut Ui, p: Paint, rows: impl FnOnce(&mut Ui)) {
    let under = ui.painter().add(Shape::Noop);
    let shown = egui::Frame::new().inner_margin(8).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        rows(ui);
    });
    let mut parts = Vec::with_capacity(1);
    well(&mut parts, shown.response.rect, p);
    ui.painter().set(under, Shape::Vec(parts));
}
/// One line of the display that lists changed or held files.
pub fn row(ui: &mut Ui, row: &Row, free: bool, p: Paint) -> bool {
    let r = design::block(ui, ROW);
    let res = hit(ui, r, &row.name, ("file-row", &row.name));
    let g = ui.painter();
    if row.chosen || res.hovered() && free {
        g.rect_filled(
            r.shrink(2.),
            2.,
            rgb(if row.chosen { 0x2b2c2f } else { 0x1d1e20 }),
        );
    }
    let face = r.left_center() + vec2(24., 0.);
    if row.who.is_empty() {
        lamp(g, face, 4.5, AMBER, false);
    } else {
        row.look.draw(g, p.face, face, 28.);
    }
    let mut right = r.right() - 14.;
    if let Some(counts) = row.counts {
        right -= BLOCKS as f32 * (BLOCK + 2.);
        let green = counts.blocks(BLOCKS);
        for i in 0..BLOCKS {
            let at = pos2(right + i as f32 * (BLOCK + 2.), r.center().y - BLOCK / 2.);
            let fill = if i < green { GREEN } else { RED };
            g.rect_filled(Rect::from_min_size(at, Vec2::splat(BLOCK)), 0., fill);
        }
        for (sign, n, hue) in [("−", counts.removed, RED), ("+", counts.added, GREEN)] {
            right -= 14.;
            let at = pos2(right, r.center().y);
            let words = format!("{sign}{n}");
            lit(g, at, egui::Align2::RIGHT_CENTER, &words, 14., hue);
            right -= 40.;
        }
    }
    let left = r.left() + 46.;
    let line = |y: f32| rect(left, r.top() + y, right - 8. - left, 18.);
    lit_text(g, line(5.), &row.path, 14., DISPLAY_INK, 1);
    lit_text(g, line(23.), &row.note, 12.5, DISPLAY_DIM, 1);
    res.clicked() && free
}

/// The display a file is shown on, and how its lines are lit.
pub fn code(g: &Painter, r: Rect, p: Paint) -> Marks {
    display(g, r, p);
    let mark = |ink: C| Mark {
        ink,
        ground: C::TRANSPARENT,
        struck: false,
    };
    Marks {
        added: mark(GREEN),
        removed: mark(rgb(0xff7a6e)),
        kept: mark(DISPLAY_INK),
    }
}
