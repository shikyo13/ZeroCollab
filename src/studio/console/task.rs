//! The opened task on the console: its facts on a display.
use super::{super::task::Summary, *};
use design::rect;

const PAD: Vec2 = vec2(20., 14.);
/// Room at the top right for the module's keys.
const KEYS: f32 = 224.;
const SIZE: f32 = 13.5;
const ROW: f32 = 21.;
const FACE: f32 = 58.;

/// Draws the summary. Returns the room for the module's keys.
pub fn draw(ui: &mut egui::Ui, r: Rect, t: &Summary, p: Paint) -> Rect {
    let g = ui.painter();
    module(g, r, p);
    screws(g, r, p);
    let inner = r.shrink2(PAD);
    let keys = rect(inner.right() - KEYS, inner.top() - 4., KEYS, 32.);
    let words = inner.with_max_x(keys.left() - 8.);
    heading(g, words, ["", "Inspect", &format!("#{}", t.id)], None, p);
    let glass = inner.with_min_y(inner.top() + 38.);
    display(g, glass, p);
    let g = g.with_clip_rect(glass.intersect(ui.clip_rect()));
    let mut text = glass.shrink2(vec2(14., 12.));
    if let Some(look) = t.look {
        let at = text.right_top() + vec2(-FACE / 2., FACE / 2.);
        look.draw(&g, p.face, at, FACE);
        text.max.x -= FACE + 12.;
    }
    let mut y = text.top();
    y += lit_text(&g, text, t.title, SIZE + 2.5, DISPLAY_INK, 2) + 8.;
    let hue = p.on_dark().stages[t.lane];
    let mut facts = vec![
        ("OWNER", t.who(), AMBER),
        ("COLUMN", t.stage.to_owned(), hue),
        (
            "PRIORITY",
            priority::name(t.priority),
            p.on_dark().priority(t.priority),
        ),
        ("CHANGED", format!("{} ago", t.age), AMBER),
    ];
    if !t.after.is_empty() {
        facts.push(("STARTS AFTER", t.after.join(", "), AMBER));
    }
    for (name, value, c) in facts {
        let line = rect(text.left(), y, text.width(), ROW);
        let name = lit(
            &g,
            line.left_center(),
            egui::Align2::LEFT_CENTER,
            &format!("{name}:"),
            SIZE,
            DISPLAY_DIM,
        );
        let room = line.with_min_x(name.right() + 8.).with_min_y(name.top());
        lit_text(&g, room, &value, SIZE, c, 1);
        y += ROW;
    }
    let rest = glass.shrink2(vec2(14., 12.)).with_min_y(y + 6.);
    let rows = (rest.height() / ROW).max(1.) as usize;
    lit_written(&g, rest, t.says, SIZE, AMBER, rows);
    keys
}
