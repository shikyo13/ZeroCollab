//! The opened task on the console: its facts on a display.
use super::{super::task::Summary, written::Written, *};
use design::rect;

const PAD: Vec2 = vec2(20., 14.);
/// Height of the module's heading over the display.
const HEAD: f32 = 38.;
/// Room at the top right for the module's keys.
const KEYS: f32 = 224.;
const SIZE: f32 = 13.5;
const ROW: f32 = 21.;
const FACE: f32 = 58.;

/// What the display of a module of `width` says.
fn written(g: &Painter, width: f32, t: &Summary, p: Paint) -> Written {
    let mut all = Written::new(width - PAD.x * 2.);
    // The face is beside the title and the facts.
    let face = if t.look.is_some() { FACE + 12. } else { 0. };
    let beside = all.width - face;
    let title = (design::lit(SIZE + 2.5), DISPLAY_INK);
    let mut y = all.put(g, Vec2::ZERO, beside, t.title, title).y + 8.;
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
        let print = |c: C| (design::lit(SIZE), c);
        let name = format!("{name}:");
        let name = all.put(g, vec2(0., y), beside, &name, print(DISPLAY_DIM));
        let x = name.x + 8.;
        let value = all.put(g, vec2(x, y), beside - x, &value, print(c));
        y += ROW + value.y - name.y;
    }
    if face > 0. {
        y = y.max(FACE);
    }
    if !t.says.is_empty() {
        let print = (mono(SIZE), AMBER);
        all.put(g, vec2(0., y + 6.), all.width, t.says, print);
    }
    all
}
/// Height of a module of `width` that shows every word.
pub fn height(g: &Painter, width: f32, t: &Summary, p: Paint) -> f32 {
    (written(g, width, t, p).glass() + HEAD + PAD.y * 2.).ceil()
}
/// Draws the summary. Returns the room for the module's keys.
pub fn draw(ui: &mut egui::Ui, r: Rect, t: &Summary, p: Paint) -> Rect {
    let g = ui.painter();
    module(g, r, p);
    screws(g, r, p);
    let inner = r.shrink2(PAD);
    let keys = rect(inner.right() - KEYS, inner.top() - 4., KEYS, 32.);
    let words = inner.with_max_x(keys.left() - 8.);
    heading(g, words, ["", "Inspect", &format!("#{}", t.id)], None, p);
    let glass = inner.with_min_y(inner.top() + HEAD);
    display(g, glass, p);
    let all = written(g, r.width(), t, p);
    let corner = vec2(all.width - FACE / 2., FACE / 2.);
    all.show(ui, egui::Id::new(("inspect", t.id)), glass, |g, from| {
        if let Some(look) = t.look {
            look.draw(g, p.face, from + corner, FACE);
        }
    });
    keys
}
