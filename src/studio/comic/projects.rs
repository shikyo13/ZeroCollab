//! All projects as comic panels: the name with its team's lamp, the agents at
//! work in front of a sunburst while the team runs, and how far the work is.
use super::{
    super::{
        home::Art,
        projects::{ADD, Choice, Entry, Faces, Tile, Worker},
    },
    frame::LAMP,
    home::sky,
    *,
};
use design::{alpha, hit, rect};

/// Height of the strip with the name, and room inside a panel.
const HEAD: f32 = 44.;
const PAD: f32 = 16.;
const NAME: f32 = 21.;
const LIGHT: f32 = 6.5;
/// A face, and the space to the next one.
const FACE: f32 = 50.;
const FACE_GAP: f32 = 9.;
/// The key for what waits, its words and the room beside them.
const KEY: f32 = 42.;
const KEY_WORDS: f32 = 17.;
const KEY_PAD: f32 = 14.;
/// Height of the progress bar.
const BAR: f32 = 16.;
/// Size of the plus on the last panel, and of the words under it.
const PLUS: f32 = 104.;
const WORDS: f32 = 19.;

fn press(res: &Response) -> Press {
    match (res.is_pointer_button_down_on(), res.hovered()) {
        (true, _) => Press::Down,
        (_, true) => Press::Hover,
        _ => Press::Up,
    }
}
pub fn tile(ui: &Ui, r: Rect, t: &Tile, art: &Art, p: Paint) -> Option<Choice> {
    let c = Palette::new(p.look);
    let open = |at| Choice::Open(t.id.clone(), at);
    let res = hit(ui, r, &format!("Open {}", t.name), ("project", &t.id));
    let g = ui.painter();
    let body = card_key(g, r, press(&res), &c);
    let picture = Rect::from_min_max(body.min + vec2(0., HEAD), body.max).shrink(LINE_INK);
    {
        let g = g.with_clip_rect(picture.intersect(g.clip_rect()));
        if t.running {
            let (ground, ray) = sky(p.look.night);
            g.rect_filled(picture, 0., ground);
            let turn = art.clock * RAY_SPEED;
            rays(&g, picture, picture.center(), SUNBURST, turn, ray);
        }
        halftone(&g, picture, alpha(c.words, 20));
    }
    let edge = body.top() + HEAD;
    g.hline(body.x_range(), edge, (LINE_INK, c.ink));
    let light = pos2(body.left() + PAD + LIGHT, body.top() + HEAD / 2. + 1.);
    let lamp = if t.running { LAMP } else { c.paper_edge };
    g.circle(light, LIGHT, lamp, (2.5, c.ink));
    let from = light.x + LIGHT + 10.;
    let name = rect(from, body.top() + 2., body.right() - PAD - from, HEAD - 2.);
    design::line_in(g, name, &t.name, lettering(NAME), c.words);

    let track = rect(
        body.left() + PAD,
        body.bottom() - PAD - BAR,
        body.width() - PAD * 2.,
        BAR,
    );
    g.rect_filled(track, 2., c.balloon);
    let full = track.with_max_x(track.left() + track.width() * t.share());
    g.rect_filled(full, 2., c.green);
    halftone(g, full, alpha(c.ink, 40));
    g.rect_stroke(track, 2., (2.5, c.ink), StrokeKind::Inside);

    let mut row = Rect::from_min_max(pos2(track.left(), edge), pos2(track.right(), track.top()));
    if !t.fault.is_empty() {
        design::line_in(g, row, "Cannot be read", hand(17.), c.words);
    }
    let mut choice = res
        .on_hover_text(t.about())
        .clicked()
        .then(|| open(Entry::Home));
    if let Some(need) = &t.need {
        let words = g.layout_job(lettered(&need.words, KEY_WORDS, c.ink, 0.05));
        let size = vec2(words.size().x + KEY_PAD * 2., KEY);
        let at = row.right_center() - vec2(size.x / 2. + 3., 0.);
        let key = Rect::from_center_size(at, size);
        let name = format!("{} in {}", need.words, t.name);
        let res = pow_at(ui, key, &name, &need.words, Pow::Orange, KEY_WORDS, &c);
        if res.on_hover_text(&need.about).clicked() {
            choice = Some(open(Entry::Decision));
        }
        row.max.x = key.left() - 10.;
    }
    let faces = Faces::fit(&t.crew, row.width(), FACE, FACE_GAP);
    for (i, w) in faces.shown.iter().enumerate() {
        if face(ui, faces.place(row.left_center(), i), t, w, p, &c) {
            choice = Some(open(Entry::Member(w.name.clone())));
        }
    }
    if faces.more > 0 {
        let at = faces.place(row.left_center(), faces.shown.len());
        let words = format!("+{}", faces.more);
        g.circle(at, FACE / 2., c.balloon, (2.5, c.ink));
        design::center(g, at.x, at.y, words, lettering(19.), c.words);
    }
    choice
}
/// An agent at work. Returns whether it was pressed.
fn face(ui: &Ui, at: Pos2, t: &Tile, w: &Worker, p: Paint, c: &Palette) -> bool {
    let spot = Rect::from_center_size(at, Vec2::splat(FACE));
    let name = format!("@{} in {}", w.name, t.name);
    let res = hit(ui, spot, &name, ("project-face", &t.id, &w.name));
    let swell = if res.hovered() { 4. } else { 0. };
    mug(ui.painter(), at, FACE + swell, w.look, p, c);
    res.on_hover_text(w.about()).clicked()
}
/// The last panel, with words on it while it is `alone`. Returns whether it
/// was pressed.
pub fn add(ui: &Ui, r: Rect, alone: bool, p: Paint) -> bool {
    let c = Palette::new(p.look);
    let res = hit(ui, r, "Add a project", "project-add").on_hover_text(ADD);
    let g = ui.painter();
    let body = card_key(g, r, press(&res), &c);
    let inside = body.shrink(LINE_INK);
    let ground = if p.look.night { c.ground } else { c.paper_edge };
    g.rect_filled(inside, 0., ground);
    halftone(g, inside, alpha(c.words, 26));
    let size = if res.hovered() { PLUS * 1.08 } else { PLUS };
    let mut at = body.center();
    if alone {
        at.y -= WORDS;
        let words = g.layout_job(lettered(ADD, WORDS, c.words, 0.03));
        let under = pos2(at.x - words.size().x / 2., body.bottom() - 2.6 * WORDS);
        g.galley(under, words, c.words);
    }
    effect(g, at, "+", size, c.yellow, 0., &c);
    res.clicked()
}
