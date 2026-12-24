//! What waits for the owner, on the console: a bank of keys, and the open card
//! printed on paper as long as its words, over a green and a red key.
use super::{
    super::{
        prose,
        review::{Entry, Kind, Said, Sheet, Sign},
    },
    chat::{INSET, LINE, face, paper, print_area},
    *,
};
use design::{bold, rect};
use egui::{Align2, Response, Ui};

/// Height of a key in the bank.
pub const ENTRY: f32 = 74.;
const FACE: f32 = 36.;
/// Room around the text of the open card, and above it for the heading.
const PAD: f32 = 22.;
const HEAD: f32 = 46.;
/// Size of a card's title and of what is asked, on the display.
const TITLE: f32 = 17.;
const ASK: f32 = 13.5;
/// Room between the edge of the paper and its print.
const MARGIN: Vec2 = vec2(24., 20.);
/// Widest module that its paper fills.
pub const WIDEST: f32 = LINE + (INSET + MARGIN.x + PAD) * 2.;
/// Width of the window with the sign on a key that decides.
const WINDOW: f32 = 46.;

/// The lamp for each kind of card.
fn hue(kind: Kind) -> C {
    match kind {
        Kind::Question => ORANGE,
        Kind::Stopped | Kind::Stuck => RED,
        Kind::Review => GREEN,
        Kind::Answered | Kind::Closed | Kind::Sent => AMBER,
    }
}
pub fn entry(g: &Painter, r: Rect, press: Press, e: &Entry, p: Paint) {
    // Its lamp says which one is open, so the key goes without one of its own.
    let chosen = press == Press::Chosen;
    cap(g, r, if chosen { Press::Down } else { press }, p);
    if chosen {
        let body = r.translate(vec2(0., TRAVEL));
        g.rect_stroke(body.shrink(1.), 5., (2., ORANGE), StrokeKind::Inside);
    }
    let r = r.translate(vec2(0., if chosen { TRAVEL } else { 0. }));
    let at = r.left_center() + vec2(14. + FACE / 2., 0.);
    match e.look {
        Some(look) => look.draw(g, p.face, at, FACE),
        None => {
            g.circle_stroke(at, FACE / 2. - 5., (1.5, p.quiet));
            let word: String = dashboard::sentence(&e.who).chars().take(1).collect();
            design::center(g, at.x, at.y, word, bold(14.), p.quiet);
        }
    }
    let left = r.left() + FACE + 26.;
    let right = r.right() - 12.;
    let title = rect(left, r.top() + 9., right - left, 37.);
    design::text_rect(g, title, &e.title, bold(14.), p.ink, 2);
    let y = r.bottom() - 15.;
    lamp(g, pos2(left + 4., y), 4., hue(e.kind), true);
    let news = rect(left + 15., y - 9., right - left - 15., 18.);
    design::line_in(g, news, &e.news(), design::caption(12.5), p.quiet);
}

/// Where the text of a card in `r` goes.
pub fn column(r: Rect) -> Rect {
    Rect::from_min_max(r.min + vec2(PAD, HEAD), pos2(r.right() - PAD, r.bottom()))
}
/// The module's heading and rivets. Returns the room for the small keys.
pub fn frame(ui: &Ui, r: Rect, edge: f32, s: &Sheet, p: Paint) -> Rect {
    /// Room for the keys, where the module is wide enough for its heading too.
    const KEYS: f32 = 262.;
    let g = ui.painter();
    screws(g, r, p);
    g.hline(r.x_range().shrink(PAD), edge, (1., p.line));
    let inner = r.shrink2(vec2(PAD + 4., 12.));
    let keys = KEYS.min(inner.width() * 0.45);
    let words = inner.with_max_x(inner.right() - keys - 8.);
    let lit = Some((hue(s.kind), true));
    heading(g, words, ["", s.kind.name(), &s.facts], lit, p);
    rect(inner.right() - keys, r.top() + 7., keys, 32.)
}

/// The card's title and what is asked on a display, and everything that was
/// said on paper.
pub fn text(ui: &mut Ui, s: &Sheet, p: Paint) {
    ui.spacing_mut().item_spacing.y = 10.;
    asked(ui, s, p);
    let since = motion::appeared(ui.ctx(), egui::Id::new(("open card", s.id())));
    for said in &s.said {
        printed(ui, said, since, p);
    }
    if let Some((words, bad)) = s.note {
        note(ui, words, bad, p);
    }
}
fn asked(ui: &mut Ui, s: &Sheet, p: Paint) {
    /// Where there is less room than this, the display leaves more to the text.
    const TIGHT: f32 = 150.;
    let tight = ui.clip_rect().height() < TIGHT;
    // The agent's face at the right, and the room above and below the words.
    let (size, above) = if tight { (40., 7.) } else { (52., 13.) };
    let pad = vec2(16., above);
    let g = ui.painter().clone();
    let room = ui.available_width() - pad.x * 2. - size - 12.;
    let title = g.layout(s.title.clone(), design::lit(TITLE), DISPLAY_INK, room);
    // The place is as high as all of the words, also while they are typed.
    let whole = g.layout(s.ask.clone(), mono(ASK), AMBER, room);
    let height = (title.size().y + 8. + whole.size().y).max(size);
    let r = design::block(ui, height + pad.y * 2.);
    display(&g, r, p);
    let inner = r.shrink2(pad);
    if let Some(look) = s.look {
        let at = inner.right_top() + vec2(-size / 2., size / 2.);
        look.draw(&g, p.face, at, size);
    }
    let below = title.size().y + 8.;
    glowing(&g, inner.min, title, DISPLAY_INK);
    let line = Rect::from_min_size(inner.min + vec2(0., below), vec2(room, height));
    let words = motion::typed(ui.ctx(), egui::Id::new("what is asked"), &s.ask);
    lit_written(&g, line, &words, ASK, AMBER, usize::MAX);
}
/// One sheet of paper, as long as its words, which the slot above it feeds.
fn printed(ui: &mut Ui, said: &Said, since: f32, p: Paint) {
    /// Seconds a new sheet takes to come out, and how far it still has to go.
    const FEED: f32 = 0.35;
    const HIDDEN: f32 = 70.;
    let whole = ui.available_rect_before_wrap();
    let page = print_area(whole);
    let width = (page.width() - MARGIN.x * 2.).min(LINE);
    let words = prose::layout(&said.text, &face(), width);
    let words = ui.painter().layout_job(words);
    let name = if said.did.is_empty() { 0. } else { 30. };
    let slot = page.top() - whole.top();
    let height = slot + MARGIN.y * 2. + name + words.size().y;
    let r = design::block(ui, height);
    paper(ui.painter(), r, p);
    let from = motion::mark(ui.painter());
    let start = print_area(r).min + MARGIN;
    if name > 0. {
        let who = format!("{} {}", dashboard::sentence(&said.who), said.did);
        let g = ui.painter();
        design::label(g, start.x, start.y + 7., who, bold(15.), TAPE_INK);
    }
    let inside = Rect::from_min_size(start + vec2(0., name), words.size());
    let within = print_area(r).intersect(ui.clip_rect());
    let mut print = ui.new_child(egui::UiBuilder::new().max_rect(inside));
    print.set_clip_rect(within);
    print.label(words);
    if motion::on(ui.ctx()) && motion::runs(ui.ctx(), since, FEED) {
        let left = 1. - motion::ease_out(since / FEED);
        motion::lower(ui.painter(), from, -HIDDEN * left);
    }
}
/// A remark on the result: red when it keeps the card locked.
fn note(ui: &mut Ui, words: &str, bad: bool, p: Paint) {
    let width = ui.available_width() - 30.;
    let font = egui::FontId::proportional(14.5);
    let words = ui.painter().layout(words.into(), font, p.ink, width);
    let r = design::block(ui, words.size().y + 8.);
    let hue = if bad { RED } else { AMBER };
    lamp(
        ui.painter(),
        pos2(r.left() + 9., r.top() + 13.),
        4.5,
        hue,
        true,
    );
    let at = Rect::from_min_size(r.min + vec2(24., 4.), words.size());
    ui.put(at, egui::Label::new(words));
}

/// A big key that decides, with its sign lit in a window.
pub fn decide(ui: &Ui, r: Rect, word: &str, sign: Sign, free: bool, p: Paint) -> Response {
    /// Opacity of a key that cannot be pressed.
    const LOCKED: f32 = 0.45;
    let place = (r.left().round() as i32, r.top().round() as i32);
    let res = design::hit(ui, r, word, (word, place));
    let main = sign == Sign::Go;
    let press = match (
        main,
        free && res.is_pointer_button_down_on(),
        free && res.hovered(),
    ) {
        (true, true, _) => Press::MainDown,
        (true, _, true) => Press::MainHover,
        (true, ..) => Press::Main,
        (_, true, _) => Press::Down,
        (_, _, true) => Press::Hover,
        _ => Press::Up,
    };
    let mut g = ui.painter().clone();
    if !free {
        g.multiply_opacity(LOCKED);
    }
    cap(&g, r, press, p);
    let sunk = matches!(press, Press::Down | Press::MainDown);
    let r = r.translate(vec2(0., if sunk { TRAVEL } else { 0. }));
    let size = if r.height() < 50. { 14. } else { 17. };
    if main {
        let at = r.center() + vec2(0., 0.5);
        design::center(&g, at.x, at.y, word, bold(size), p.on_accent());
        return res;
    }
    let window = Rect::from_min_max(
        r.min + vec2(9., 8.),
        pos2(r.left() + 9. + WINDOW, r.bottom() - 9.),
    );
    display(&g, window, p);
    signed(&g, window.center(), window.height() * 0.44, sign);
    let line = r.with_min_x(window.right() + 4.);
    let words = g.layout_no_wrap(word.into(), bold(size), p.ink);
    let fits = (line.width() - 12.) / words.size().x;
    let size = size * fits.min(1.);
    let at = line.center() + vec2(-3., 0.5);
    design::center(&g, at.x, at.y, word, bold(size), p.ink);
    res
}
/// A lit tick or cross.
fn signed(g: &Painter, at: Pos2, size: f32, sign: Sign) {
    let spot = |x: f32, y: f32| at + vec2(x, y) * size / 2.;
    let (hue, lines) = if sign == Sign::Yes {
        let tick = vec![spot(-0.95, 0.1), spot(-0.25, 0.8), spot(0.95, -0.85)];
        (GREEN, vec![tick])
    } else {
        let one = vec![spot(-0.8, -0.8), spot(0.8, 0.8)];
        let other = vec![spot(0.8, -0.8), spot(-0.8, 0.8)];
        (RED, vec![one, other])
    };
    design::glow(g, at, size * 1.3, hue, 70);
    for line in lines {
        for end in &line {
            g.circle_filled(*end, 1.6, hue);
        }
        g.add(Shape::line(line, Stroke::new(3.2_f32, hue)));
    }
}

/// Nothing waits, and once that is `clear` the display says so in large letters.
/// Returns whether the way to the board was pressed.
pub fn clear(ui: &mut Ui, r: Rect, clear: bool, p: Paint) -> bool {
    const BIG: f32 = 46.;
    /// Seconds the letters take to light up.
    const LIGHTS: f32 = 0.35;
    let r = r.with_max_y(r.bottom().min(r.top() + 360.));
    let g = ui.painter();
    module(g, r, p);
    screws(g, r, p);
    let inner = r.shrink2(vec2(PAD + 4., 14.));
    heading(
        g,
        inner,
        ["", "Reviews and questions", ""],
        Some((GREEN, true)),
        p,
    );
    let glass = Rect::from_min_max(inner.min + vec2(0., 32.), inner.max - vec2(0., 54.));
    display(g, glass, p);
    let middle = glass.center();
    let size = BIG.min(glass.width() / 9.).min(glass.height() / 3.);
    let words = g.layout_no_wrap("ALL CLEAR".into(), design::dots(size), GREEN);
    let at = middle - vec2(words.size().x / 2., words.size().y / 2. + 14.);
    let late = motion::late(ui.ctx(), egui::Id::new("all clear"), clear);
    if clear {
        let mut g = g.clone();
        if let Some(since) = late.filter(|since| motion::runs(ui.ctx(), *since, LIGHTS)) {
            g.multiply_opacity(motion::ease_out(since / LIGHTS));
        }
        glowing(&g, at, words, GREEN);
    }
    let under = pos2(middle.x, middle.y + size / 2. + 18.);
    lit(
        g,
        under,
        Align2::CENTER_CENTER,
        "Nothing waits for you",
        14.,
        DISPLAY_INK,
    );
    let key = rect(r.center().x - 95., glass.bottom() + 14., 190., 40.);
    design::action(ui, key, "Open the board", "", p, true)
}
