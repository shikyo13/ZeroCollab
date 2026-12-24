//! What waits for the owner, in the comic: a pile of cards, and the open one
//! told by its robot in a balloon as long as its words, over a green and a red
//! key.
use super::{
    super::{
        home::Art,
        review::{Entry, Kind, Said, Sheet, Sign},
    },
    speech::{READABLE, Speech},
    *,
};
use design::{alpha, rect};

/// Height of a card in the pile, with room for two lines of its title.
pub const ENTRY: f32 = 92.;
const TOKEN: f32 = 40.;
/// Room around the text of the open card, and above it for the caption.
const PAD: f32 = 20.;
const HEAD: f32 = 48.;
/// Least width of a panel with a place for the robot, that place's share of
/// the panel, and its least and greatest width.
const STAGE: (f32, f32, f32, f32) = (600., 0.21, 128., 300.);
/// Widest panel that its robot and balloon fill.
pub const WIDEST: f32 = STAGE.3 + READABLE + PAD * 2.;
/// The face beside a balloon whose speaker does not stand on the stage.
const MUG: f32 = 44.;
const SPEAKER: f32 = MUG + 24.;
/// Room for a balloon's tail.
const TAIL: f32 = 20.;

pub fn entry(g: &Painter, r: Rect, press: Press, e: &Entry, p: Paint) {
    let c = Palette::new(p.look);
    let body = card_key(g, r, press, &c);
    let chosen = press == Press::Chosen;
    let (ink, quiet) = if chosen {
        (c.ink, c.ink)
    } else {
        (c.words, p.quiet)
    };
    let at = pos2(body.left() + 13. + TOKEN / 2., body.center().y);
    match e.look {
        Some(look) => mug(g, at, TOKEN, look, p, &c),
        None => you(g, at, TOKEN, &e.who, &c),
    }
    let mut right = body.right() - 10.;
    let sign = match e.kind {
        Kind::Question => "?",
        Kind::Stopped | Kind::Stuck => "!",
        Kind::Review | Kind::Answered | Kind::Closed | Kind::Sent => "",
    };
    if !sign.is_empty() {
        /// Size of the red dot on a card that asks something.
        const DOT: f32 = 25.;
        let spot = pos2(right - DOT / 2. + 2., body.top() + 9. + DOT / 2.);
        g.circle(spot, DOT / 2., c.red, (2.5, c.ink));
        design::center(g, spot.x, spot.y - 0.5, sign, lettering(17.), C::WHITE);
        right -= DOT + 4.;
    }
    let left = body.left() + TOKEN + 24.;
    let title = rect(left, body.top() + 6., right - left, 54.);
    design::text_rect(g, title, &e.title, hand(16.), ink, 2);
    let line = rect(left, body.bottom() - 25., body.right() - 10. - left, 18.);
    design::line_in(g, line, &e.news(), hand(13.5), quiet);
}

fn stage(width: f32) -> f32 {
    let (room, share, least, most) = STAGE;
    if width < room {
        return 0.;
    }
    (width * share).clamp(least, most)
}
/// Where the text of a card in `r` goes.
pub fn column(r: Rect) -> Rect {
    let stage = stage(r.width());
    let left = if stage > 0. { stage } else { PAD };
    Rect::from_min_max(
        r.min + vec2(left, HEAD),
        pos2(r.right() - PAD + 4., r.bottom()),
    )
}
/// What lies under the text: the robot's ground, and paper under the keys.
pub fn ground(
    parts: &mut Vec<Shape>,
    ctx: &egui::Context,
    r: Rect,
    edge: f32,
    s: &Sheet,
    p: Paint,
) {
    let c = Palette::new(p.look);
    let wash = s.look.map_or(c.caption, |look| look.hue(false));
    let above = r.with_max_y(edge);
    parts.push(Shape::rect_filled(above, 0., c.wash(wash)));
    parts.push(tone(ctx, above, alpha(c.ink, TONE)));
    parts.push(Shape::rect_filled(r.with_min_y(edge), 0., c.balloon));
}
/// The panel's border, its caption and the robot, which stands on the line
/// above the keys. Returns the room for the small keys.
pub fn frame(ui: &Ui, r: Rect, edge: f32, s: &Sheet, art: &Art, p: Paint) -> Rect {
    let c = Palette::new(p.look);
    let g = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let width = stage(r.width());
    if width > 0. {
        let room = edge - r.top() - HEAD;
        let height = (width * 1.12).min(room * 0.92);
        let feet = pos2(r.left() + width / 2. + 2., edge - 7.);
        match s.look {
            Some(look) => {
                let robot = poses::Robot {
                    pose: s.pose(),
                    look,
                    feet,
                    height,
                    flip: false,
                    life: art.life(g.ctx(), &s.who, s.pose(), false),
                };
                live::robot(&g, &robot, art);
            }
            None => {
                let size = height.min(96.);
                let at = pos2(feet.x, edge - size / 2. - 24.);
                you(&g, at, size, &s.who, &c);
            }
        }
    }
    g.hline(r.x_range(), edge, (PANEL_INK, c.ink));
    g.rect_stroke(r, 0., (PANEL_INK, c.ink), StrokeKind::Inside);
    let most = r.width() - 150.;
    let words = format!("{}, {}", s.kind.name(), s.facts);
    let tag = caption(&g, r.min, &words, most, true, &c);
    Rect::from_min_max(
        pos2(tag.right() + 10., r.top() + 8.),
        pos2(r.right() - 14., r.top() + 40.),
    )
}

/// The card's title, what the owner is asked, and everything that was said, in
/// a panel of `width`.
pub fn text(ui: &mut Ui, s: &Sheet, width: f32, p: Paint) {
    let c = Palette::new(p.look);
    let since = motion::appeared(ui.ctx(), egui::Id::new(("open card", s.id())));
    ui.spacing_mut().item_spacing.y = 9.;
    let staged = stage(width) > 0.;
    ui.add_space(2.);
    ui.label(
        egui::RichText::new(&s.title)
            .font(lettering(24.))
            .color(c.words),
    );
    narrated(ui, &s.ask, &c);
    for (i, said) in s.said.iter().enumerate() {
        speech(ui, said, staged && i == 0 && said.who == s.who, since, p);
    }
    if let Some((words, bad)) = s.note {
        note(ui, words, bad, &c);
    }
}
/// The narrator's box, as wide as its words.
fn narrated(ui: &mut Ui, words: &str, c: &Palette) {
    let pad = vec2(13., 7.);
    let width = (ui.available_width() - 4.).min(READABLE) - pad.x * 2.;
    let words = ui.painter().layout(words.into(), hand(17.), c.ink, width);
    let (r, _) = ui.allocate_exact_size(words.size() + pad * 2., Sense::hover());
    let g = ui.painter();
    g.rect(r, 0., c.caption, (LINE_INK, c.ink), StrokeKind::Inside);
    printed(ui, r, r.shrink2(pad), words);
}
/// Words that can be selected, in a frame that was drawn around them.
fn printed(ui: &mut Ui, frame: Rect, inside: Rect, words: std::sync::Arc<egui::Galley>) {
    ui.put(inside, egui::Label::new(words));
    ui.advance_cursor_after_rect(frame);
}
/// A balloon as high as its words. A speaker who does not stand on the stage
/// shows a face beside it.
fn speech(ui: &mut Ui, said: &Said, staged: bool, since: f32, p: Paint) {
    let c = Palette::new(p.look);
    let room = ui.available_width();
    let left = ui.cursor().left() + if staged { TAIL } else { SPEAKER };
    let width = ui.cursor().left() + room - left - 6.;
    let name = if said.did.is_empty() { 0. } else { 25. };
    let from = motion::mark(ui.painter());
    let spoken = Speech::new(ui.painter(), &said.text, width, name, &c);
    // The page scrolls, so that nothing in the balloon has to.
    let at = pos2(left, ui.cursor().top() + 2.);
    let r = spoken.show(ui, egui::Id::new("said"), at, f32::INFINITY, &c);
    let g = ui.painter();
    if name > 0. {
        let hue = said.look.map_or(c.red, |look| look.hue(c.day()));
        let who = format!("{} {}", dashboard::sentence(&said.who), said.did);
        let at = r.min + speech::INSIDE + vec2(0., 10.);
        design::label(g, at.x, at.y, who, lettering(16.5), hue);
    }
    if !staged {
        let at = pos2(left - SPEAKER + MUG / 2. + 2., r.top() + MUG / 2. + 1.);
        match said.look {
            Some(look) => mug(g, at, MUG, look, p, &c),
            None => you(g, at, MUG, &said.who, &c),
        }
    }
    let least = if staged { 0. } else { MUG + 4. };
    let bottom = r.bottom().max(r.top() + least) + 4.;
    ui.advance_cursor_after_rect(r.with_max_y(bottom));
    motion::pop(ui.painter(), from, r.left_top() + vec2(0., 20.), since);
}
/// A remark on the result, in a dashed box: red when it keeps the card locked.
fn note(ui: &mut Ui, words: &str, bad: bool, c: &Palette) {
    let pad = vec2(14., 9.);
    let (fill, ink) = if bad {
        (c.red, C::WHITE)
    } else {
        (c.balloon, c.words)
    };
    let width = (ui.available_width() - 4.).min(READABLE) - pad.x * 2.;
    let words = ui.painter().layout(words.into(), hand(16.), ink, width);
    let (r, _) = ui.allocate_exact_size(words.size() + pad * 2., Sense::hover());
    let g = ui.painter();
    g.rect_filled(r, 0., fill);
    let edge = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
        r.left_top(),
    ];
    let pen = Stroke::new(2.5_f32, c.ink);
    if bad {
        g.add(Shape::closed_line(edge[..4].to_vec(), pen));
    } else {
        g.extend(Shape::dashed_line(&edge, pen, 7., 5.));
    }
    printed(ui, r, r.shrink2(pad), words);
}

/// A big key that decides, with its sign before its word.
pub fn decide(ui: &Ui, r: Rect, word: &str, sign: Sign, free: bool, p: Paint) -> Response {
    let c = Palette::new(p.look);
    let kind = match sign {
        Sign::Yes => Pow::Green,
        Sign::No => Pow::Red,
        Sign::Go => Pow::Yellow,
    };
    let body = r.with_max_x(r.right() - HARD_SHADOW);
    let size = if r.height() < 50. { 20. } else { 25. };
    pow_face(ui, body, word, (kind, free), &c, |g, body, ink| {
        let most = body.width() - 24.;
        let mut size = size;
        let mut words = g.layout_job(lettered(word, size, ink, 0.05));
        let mark = if sign == Sign::Go { 0. } else { size + 14. };
        if words.size().x + mark > most {
            size *= most / (words.size().x + mark);
            words = g.layout_job(lettered(word, size, ink, 0.05));
        }
        let mark = if sign == Sign::Go { 0. } else { size + 14. };
        let left = body.center().x - (words.size().x + mark) / 2.;
        let middle = pos2(left + size / 2., body.center().y);
        signed(g, middle, size, sign, ink);
        let at = pos2(left + mark, body.center().y - words.size().y / 2.);
        g.galley(at, words, ink);
    })
}
/// A tick or a cross drawn with a round pen.
fn signed(g: &Painter, at: Pos2, size: f32, sign: Sign, ink: C) {
    let spot = |x: f32, y: f32| at + vec2(x, y) * size / 2.;
    let lines: &[&[Pos2]] = match sign {
        Sign::Yes => &[&[spot(-0.95, 0.1), spot(-0.25, 0.8), spot(0.95, -0.85)]],
        Sign::No => &[
            &[spot(-0.78, -0.78), spot(0.78, 0.78)],
            &[spot(0.78, -0.78), spot(-0.78, 0.78)],
        ],
        Sign::Go => &[],
    };
    let pen = size * 0.24;
    for line in lines {
        g.add(Shape::line(line.to_vec(), Stroke::new(pen, ink)));
        for end in *line {
            g.circle_filled(*end, pen / 2., ink);
        }
    }
}

/// Nothing waits, and once that is `clear` a burst says so. Returns whether the
/// way to the board was pressed.
pub fn clear(ui: &mut Ui, r: Rect, clear: bool, art: &Art, p: Paint) -> bool {
    let c = Palette::new(p.look);
    let (ground, ray) = home::sky(p.look.night);
    panel(ui.painter(), r, ground, &c, |g| {
        let turn = art.clock * RAY_SPEED;
        rays(g, r, r.center(), SUNBURST, turn, ray);
        halftone(g, r, alpha(c.ink, 20));
    });
    let g = ui.painter().with_clip_rect(r.shrink(PANEL_INK));
    // The line and the key under the burst always have their room.
    const UNDER: f32 = 134.;
    let room = (r.height() - UNDER).max(0.);
    let size = (r.width() * 0.075).min(room / 5.).clamp(20., 58.);
    let big = vec2(size * 11., size * 5.2).min(vec2(r.width() * 0.96, room));
    let middle = (r.height() * 0.38).min(r.height() - UNDER - big.y / 2.);
    let at = pos2(r.center().x, r.top() + middle);
    let late = motion::late(ui.ctx(), egui::Id::new("all clear"), clear);
    if clear {
        let from = motion::mark(&g);
        burst(&g, Rect::from_center_size(at, big), c.yellow, &c);
        effect(&g, at, "All clear!", size, c.red, SFX_TILT, &c);
        if let Some(since) = late {
            motion::pop(&g, from, at, since);
        }
    }
    let words = "Nothing waits for you.";
    let under = at.y + big.y / 2. + 26.;
    let pad = vec2(16., 8.);
    let line = g.layout_no_wrap(words.into(), hand(17.5), c.ink);
    let spot = Rect::from_center_size(pos2(at.x, under), line.size() + pad * 2.);
    g.rect(spot, 0., c.caption, (LINE_INK, c.ink), StrokeKind::Inside);
    g.galley(spot.min + pad, line, c.ink);
    let key = Rect::from_center_size(pos2(at.x, spot.bottom() + 40.), vec2(190., 44.));
    pow_at(
        ui,
        key,
        "Open the board",
        "Open the board",
        Pow::Yellow,
        19.,
        &c,
    )
    .clicked()
}
