//! All projects as a rack of modules: the name beside its team's lamp, the
//! agents at work on a display, and how far the work is on a row of segments.
use super::{
    super::{
        home::Art,
        projects::{ADD, Choice, Entry, Faces, Tile, Worker},
    },
    *,
};
use design::{hit, rect};

/// Room between a module's edge and its parts, clear of the rivets.
const PAD: Vec2 = vec2(22., 15.);
const NAME: f32 = 17.;
const LIGHT: f32 = 5.;
/// Height of the row with the name, and of the display with the agents.
const HEAD: f32 = 24.;
const GLASS: f32 = 66.;
/// The round display of one agent, and the space to the next one.
const EYE: f32 = 54.;
const EYE_GAP: f32 = 6.;
/// The key for what waits, and the room beside its words.
const KEY: f32 = 44.;
const KEY_PAD: f32 = 15.;
/// Height of the row of segments, its least segment and most segments.
const BAR: f32 = 16.;
const SEGMENT: f32 = 9.;
const SEGMENTS_MOST: usize = 30;

pub fn tile(ui: &egui::Ui, r: Rect, t: &Tile, art: &Art, p: Paint) -> Option<Choice> {
    let open = |at| Choice::Open(t.id.clone(), at);
    let res = hit(ui, r, &format!("Open {}", t.name), ("project", &t.id));
    let g = ui.painter();
    module(g, r, p);
    if res.hovered() {
        g.rect_filled(r.shrink(1.), MODULE_ROUND, C::from_white_alpha(12));
    }
    screws(g, r, p);
    let inner = r.shrink2(PAD);
    let head = inner.with_max_y(inner.top() + HEAD);
    lamp(
        g,
        pos2(head.left() + LIGHT, head.center().y),
        LIGHT,
        GREEN,
        t.running,
    );
    let name = head.with_min_x(head.left() + LIGHT * 2. + 11.);
    design::line_in(g, name, &t.name, design::bold(NAME), p.ink);

    let bar = inner.with_min_y(inner.bottom() - BAR);
    segments_row(g, bar, t.done, t.total, p);

    let middle = (head.bottom() + bar.top()) / 2.;
    let mut glass = rect(inner.left(), middle - GLASS / 2., inner.width(), GLASS);
    let mut choice = res
        .on_hover_text(t.about())
        .clicked()
        .then(|| open(Entry::Home));
    if let Some(need) = &t.need {
        let words = g.layout_no_wrap(need.words.clone(), design::bold(KEY_WORDS), C::WHITE);
        let size = vec2(words.size().x + KEY_PAD * 2., KEY);
        let at = pos2(inner.right() - size.x / 2., middle);
        let key = Rect::from_center_size(at, size);
        let name = format!("{} in {}", need.words, t.name);
        let res = hit(ui, key, &name, ("project-need", &t.id));
        let press = match (res.is_pointer_button_down_on(), res.hovered()) {
            (true, _) => Press::MainDown,
            (_, true) => Press::MainHover,
            _ => Press::Main,
        };
        cap(g, key, press, p);
        let sink = if press == Press::MainDown { TRAVEL } else { 0. };
        let at = key.center() + vec2(0., sink + 0.5);
        g.galley(at - words.size() / 2., words, C::WHITE);
        if res.on_hover_text(&need.about).clicked() {
            choice = Some(open(Entry::Decision));
        }
        glass.max.x = key.left() - 12.;
    }
    display(g, glass, p);
    let row = glass.shrink2(vec2(7., 0.));
    if !t.fault.is_empty() {
        let at = row.left_center() + vec2(5., 0.);
        lit(g, at, egui::Align2::LEFT_CENTER, "Cannot be read", 13., RED);
    }
    let faces = Faces::fit(&t.crew, row.width(), EYE, EYE_GAP);
    for (i, w) in faces.shown.iter().enumerate() {
        if face(ui, faces.place(row.left_center(), i), t, w, art, p) {
            choice = Some(open(Entry::Member(w.name.clone())));
        }
    }
    if faces.more > 0 {
        let at = faces.place(row.left_center(), faces.shown.len());
        let words = format!("+{}", faces.more);
        lit(g, at, egui::Align2::CENTER_CENTER, &words, 17., AMBER);
    }
    choice
}
/// An agent at work. Returns whether it was pressed.
fn face(ui: &egui::Ui, at: Pos2, t: &Tile, w: &Worker, art: &Art, p: Paint) -> bool {
    let spot = Rect::from_center_size(at, Vec2::splat(EYE));
    let name = format!("@{} in {}", w.name, t.name);
    let res = hit(ui, spot, &name, ("project-face", &t.id, &w.name));
    let (g, hue) = (ui.painter(), w.look.hue(false));
    eye(g, at, EYE, hue, true, p);
    if res.hovered() {
        design::glow(g, at, EYE * 0.5, hue, 110);
    }
    w.look.draw(g, art.head(&w.name, true), at, EYE * 0.8);
    res.on_hover_text(w.about()).clicked()
}
/// Finished tasks as lit segments, one for each while there is room.
fn segments_row(g: &Painter, r: Rect, done: usize, of: usize, p: Paint) {
    display(g, r, p);
    let inner = r.shrink2(vec2(5., 4.));
    let most = ((inner.width() / SEGMENT) as usize).min(SEGMENTS_MOST);
    let n = of.clamp(1, most.max(1));
    let on = if of > n { done * n / of } else { done };
    let step = inner.width() / n as f32;
    let lit = inner.with_max_x(inner.left() + on as f32 * step);
    if on > 0 {
        let halo = RectShape::filled(lit.expand(1.), 2., design::alpha(GREEN, 90));
        g.add(halo.with_blur_width(6.));
    }
    for i in 0..n {
        let x = inner.left() + i as f32 * step + 1.;
        let part = rect(x, inner.top(), step - 2., inner.height());
        g.rect_filled(part, 1.5, if i < on { GREEN } else { UNLIT });
    }
}
/// The last module, with words on it while it is `alone`. Returns whether it
/// was pressed.
pub fn add(ui: &egui::Ui, r: Rect, alone: bool, p: Paint) -> bool {
    /// Size of the plus, width of its strokes, and size of the words.
    const PLUS: f32 = 58.;
    const STROKE: f32 = 9.;
    const WORDS: f32 = 14.;
    let res = hit(ui, r, "Add a project", "project-add").on_hover_text(ADD);
    let g = ui.painter();
    display(g, r, p);
    let c = if res.hovered() { AMBER } else { DISPLAY_INK };
    let mut at = r.center();
    if alone {
        at.y -= WORDS;
        let under = pos2(at.x, r.bottom() - 2.4 * WORDS);
        lit(g, under, egui::Align2::CENTER_CENTER, ADD, WORDS, c);
    }
    design::glow(g, at, PLUS, c, if res.hovered() { 60 } else { 26 });
    for size in [vec2(PLUS, STROKE), vec2(STROKE, PLUS)] {
        g.rect_filled(Rect::from_center_size(at, size), 2., c);
    }
    res.clicked()
}
