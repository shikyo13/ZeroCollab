//! Board drawing for the comic look: white inked columns under caption
//! headers, and halftone cards in the owner's colour.
use super::{super::board_view::CardFace, *};
use design::{alpha, rect};
use std::sync::Arc;

/// Lettering of a column's heading.
const HEADING: f32 = 20.;
/// Strength of the owner's colour in a card, by day and by night.
const TINT: (f32, f32) = (0.42, 0.3);
/// Room between a card's outline and its contents, and its hard shadow.
const PAD: f32 = 10.;
const DROP: f32 = 3.;
const CARD_INK: f32 = 3.;
/// The owner's face, and the row it stands in.
const FACE: f32 = 28.;
const WHO: f32 = FACE + 5.;
/// Sizes of a card's title and of the line under it, with their most rows.
const TITLE: (f32, usize) = (15.2, 3);
const HINT: (f32, usize) = (13., 2);
/// Room a mark takes.
const MARK: f32 = 20.;
/// The box that says what a working agent is doing.
const DOING: f32 = 22.;
/// Tilt of the sticker on a card that waits, and how far it swings.
const TAG_TILT: f32 = 0.09;
const TAG_SWING: f32 = -0.17;

/// What a card on a column says.
pub struct CardText<'a> {
    pub title: &'a str,
    pub who: String,
    pub look: Option<crew::Look>,
    pub hint: &'a str,
    /// The last turn went wrong, so the hint says why.
    pub trouble: bool,
    pub priority: Option<u64>,
    pub age: String,
    /// Finished work that waits for the owner's decision.
    pub waits: bool,
    /// What its agent is doing now.
    pub doing: Option<&'static str>,
    /// Marks for files, reviews and the like, and whether it has tags too.
    pub marks: usize,
    pub tags: bool,
}
impl CardText<'_> {
    /// The title and the hint, laid out for a card this wide.
    fn words(&self, g: &Painter, width: f32, p: Paint) -> [Arc<egui::Galley>; 2] {
        let c = Palette::new(p.look);
        let lay = |text: &str, (size, rows): (f32, usize), ink: C, less: f32| {
            let room = width - PAD * 2. - less;
            let mut job = LayoutJob::simple(text.into(), hand(size), ink, room);
            job.wrap.max_rows = rows;
            g.layout_job(job)
        };
        let marks = if self.tags {
            0.
        } else {
            self.marks as f32 * MARK
        };
        let quiet = if self.trouble { c.red } else { p.quiet };
        [
            lay(self.title, TITLE, c.words, 0.),
            lay(self.hint, HINT, quiet, marks),
        ]
    }
    /// Marks without tags stand at the end of the hint's last line.
    fn chip_row(&self) -> bool {
        self.tags || self.marks > 0 && self.hint.is_empty()
    }
    /// Height of the card at this width, with its shadow.
    pub fn height(&self, g: &Painter, width: f32, p: Paint) -> f32 {
        let [title, hint] = self.words(g, width - DROP, p);
        let mut h = PAD * 2. + WHO + title.size().y + DROP;
        if !self.hint.is_empty() {
            h += hint.size().y + 2.;
        }
        if self.chip_row() {
            h += board_view::CHIP_ROW;
        }
        if self.doing.is_some() {
            h += DOING + 6.;
        }
        h.ceil()
    }
}

pub fn column(g: &Painter, zone: Rect, over: bool, p: Paint) {
    let c = Palette::new(p.look);
    let fill = if over {
        c.balloon.lerp_to_gamma(c.yellow, 0.25)
    } else {
        c.balloon
    };
    g.rect(zone, 0., fill, (PANEL_INK, c.ink), StrokeKind::Inside);
}
/// Column title as a caption box with its count.
pub fn heading(g: &Painter, r: Rect, name: &str, n: usize, roll: (f32, f32), p: Paint) {
    let c = Palette::new(p.look);
    let band = Rect::from_min_max(r.min + vec2(-8., -3.), r.max + vec2(8., -1.));
    g.rect(band, 0., c.caption, (LINE_INK, c.ink), StrokeKind::Inside);
    let y = band.center().y;
    design::label(g, band.left() + 13., y, name, lettering(HEADING), c.ink);
    let ink = alpha(c.ink, (roll.1 * 255.) as u8);
    let x = band.right() - 13.;
    design::right(g, x, y + roll.0, n, lettering(HEADING), ink);
}
/// The ground of a card or of a row in the list.
pub fn ground(g: &Painter, r: Rect, face: &CardFace, p: Paint) -> Rect {
    let c = Palette::new(p.look);
    let body = Rect::from_min_max(r.min, r.max - Vec2::splat(DROP));
    g.rect_filled(body.translate(Vec2::splat(DROP)), 2., c.ink);
    let lift = if face.hovered { 1. } else { 0. };
    let body = body.translate(Vec2::splat(-lift));
    let fill = if face.owned {
        let tint = if c.day() { TINT.0 } else { TINT.1 };
        c.balloon.lerp_to_gamma(face.hue, tint)
    } else {
        c.balloon
    };
    g.rect_filled(body, 2., fill);
    if face.owned {
        halftone(g, body, alpha(c.ink, TONE));
    }
    g.rect_stroke(body, 2., (CARD_INK, c.ink), StrokeKind::Inside);
    if face.focus {
        g.rect_stroke(body, 2., (CARD_INK + 1., c.blue), StrokeKind::Inside);
    }
    body
}
/// A card on a column. `chips` draws the marks and tags between two edges
/// from a height down.
pub fn card(
    g: &Painter,
    r: Rect,
    face: &CardFace,
    text: &CardText,
    p: Paint,
    chips: impl FnOnce(f32, f32, f32),
) {
    let c = Palette::new(p.look);
    let body = ground(g, r, face, p);
    let (left, right) = (body.left() + PAD, body.right() - PAD);
    let y = body.top() + PAD + FACE / 2. - 1.;
    let at = pos2(left + FACE / 2., y);
    match text.look {
        Some(look) => {
            mug(g, at, FACE, look, p, &c);
        }
        None => {
            g.circle(at, FACE / 2., c.balloon, (2., c.ink));
            design::center(g, at.x, at.y, "+", lettering(15.), c.words);
        }
    }
    let mut edge = right;
    let id = egui::Id::new(("done", text.title, &text.who));
    let scale = motion::slam(g.ctx(), id, face.done);
    if text.waits {
        edge -= needs_you(g, right + PAD + 1., y - 3., p);
    } else if face.done {
        let stamp = stamp(
            g,
            pos2(right - 22., y),
            "Done!",
            16. * scale,
            alpha(c.green, 217),
            STAMP_TILT,
        );
        edge = stamp.left();
    } else {
        if !text.age.is_empty() {
            edge = design::right(g, edge, y, &text.age, hand(12.5), c.words) - 7.;
        }
        if let Some(n) = text.priority {
            edge = priority(g, edge, y, n, &c) - 5.;
        }
    }
    let name = left + FACE + 7.;
    design::text_rect(
        g,
        rect(name, y - 10., edge - name - 4., 21.),
        &text.who,
        lettering(14.5),
        c.words,
        1,
    );
    let [title, hint] = text.words(g, body.width(), p);
    let mut y = body.top() + PAD + WHO;
    let ink = c.words;
    let tall = title.size().y;
    g.galley(pos2(left, y), title, ink);
    y += tall;
    if !text.hint.is_empty() {
        let tall = hint.size().y;
        g.galley(pos2(left, y + 2.), hint, ink);
        y += tall + 2.;
    }
    if text.chip_row() {
        chips(left, right, y);
        y += board_view::CHIP_ROW;
    } else if text.marks > 0 {
        chips(left, right, y - board_view::CHIP_ROW);
    }
    if let Some(doing) = text.doing {
        let strip = rect(left, y + 5., right - left, DOING);
        g.rect(strip, 3., c.balloon, (2.5, c.ink), StrokeKind::Inside);
        let inside = strip.shrink2(vec2(8., 1.));
        design::text_rect(g, inside, doing, hand(12.5), c.words, 1);
    }
}
/// How pressing a card is, in a small box that ends at `right`. Returns its
/// left edge.
fn priority(g: &Painter, right: f32, y: f32, n: u64, c: &Palette) -> f32 {
    let (fill, ink) = if n <= 1 {
        (c.red, C::WHITE)
    } else {
        (c.yellow, c.ink)
    };
    let r = rect(right - 25., y - 9., 25., 18.);
    g.rect(r, 2., fill, (2., c.ink), StrokeKind::Inside);
    design::center(
        g,
        r.center().x,
        y - 0.5,
        format!("P{n}"),
        lettering(12.),
        ink,
    );
    r.left()
}
/// The sticker on a card that waits for the owner's decision. Returns the
/// room it takes from the right.
fn needs_you(g: &Painter, right: f32, y: f32, p: Paint) -> f32 {
    let c = Palette::new(p.look);
    let tilt = TAG_TILT + TAG_SWING * nudge(g.ctx());
    let words = g.layout_job(lettered("Needs you!", 13., C::WHITE, 0.05));
    let half = words.size() / 2. + vec2(8., 5.);
    let at = pos2(right - half.x, y);
    tilted_box(g, at, half, (0., tilt), c.red, c.ink);
    g.add(
        TextShape::new(at - words.size() / 2., words, C::WHITE)
            .with_angle_and_anchor(tilt, Align2::CENTER_CENTER),
    );
    half.x * 2. - PAD + 4.
}
