//! Board drawing for the comic look: white inked columns under caption
//! headers, and halftone cards in the owner's colour.
use super::{super::board_view::CardFace, *};
use design::{alpha, rect};
use std::sync::Arc;

/// Margins of a column: at its sides and its foot, and over a heading.
const SIDE: i8 = 8;
const CAPTIONED: i8 = 3;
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
/// The band in a card's left edge that shows its priority, and the ink line
/// that keeps it apart from the owner's colour.
const BAND: f32 = 6.;
const BAND_INK: f32 = 2.;
/// Room the band takes from a card's contents.
pub const EDGE: f32 = 7.;
/// The box that names a priority, and the space beside it.
const LEVEL: Vec2 = vec2(25., 18.);
pub const LEVEL_ROOM: f32 = LEVEL.x + 6.;
/// Width below which a card's first row has no room for that box beside the
/// owner's name and the age.
const NARROW: f32 = 170.;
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
    /// How pressing it is, unless it is finished.
    pub priority: Option<u64>,
    pub age: String,
    /// It waits for the owner.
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
        let lay = |text: &str, (size, rows): (f32, usize), ink: C, less: f32, start: f32| {
            let mut job = LayoutJob::default();
            job.append(text, start, egui::TextFormat::simple(hand(size), ink));
            job.wrap.max_width = width - PAD * 2. - self.edge() - less;
            job.wrap.max_rows = rows;
            g.layout_job(job)
        };
        let marks = if self.tags {
            0.
        } else {
            self.marks as f32 * MARK
        };
        let quiet = if self.trouble { c.red } else { p.quiet };
        // The box takes part of the first row, so the hint gets one more.
        let (level, most) = match self.level_below(width) {
            Some(_) => (LEVEL_ROOM, (HINT.0, HINT.1 + 1)),
            None => (0., HINT),
        };
        [
            lay(self.title, TITLE, c.words, 0., 0.),
            lay(self.hint, most, quiet, marks, level),
        ]
    }
    /// Room for the band of its priority.
    fn edge(&self) -> f32 {
        self.priority.map_or(0., |_| EDGE)
    }
    /// A narrow card, or one with the sticker for waiting, has no room beside
    /// the owner, so there the priority starts the line under the title.
    fn level_below(&self, width: f32) -> Option<u64> {
        self.priority.filter(|_| self.waits || width < NARROW)
    }
    fn has_hint(&self, width: f32) -> bool {
        !self.hint.is_empty() || self.level_below(width).is_some()
    }
    /// Marks without tags stand at the end of the hint's last line.
    fn chip_row(&self, width: f32) -> bool {
        self.tags || self.marks > 0 && !self.has_hint(width)
    }
    /// Height of the card at this width, with its shadow.
    pub fn height(&self, g: &Painter, width: f32, p: Paint) -> f32 {
        let width = width - DROP;
        let [title, hint] = self.words(g, width, p);
        let mut h = PAD * 2. + WHO + title.size().y + DROP;
        if self.has_hint(width) {
            h += hint.size().y + 2.;
        }
        if self.chip_row(width) {
            h += board_view::CHIP_ROW;
        }
        if self.doing.is_some() {
            h += DOING + 6.;
        }
        h.ceil()
    }
}

/// Room between a column's edge and its cards. A caption stands on the top line
/// itself, and without one the cards keep off that line as well.
pub fn inside(captioned: bool) -> Margin {
    Margin {
        top: if captioned { CAPTIONED } else { SIDE },
        ..Margin::same(SIDE)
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
    // It fills the column's margin up to the line around it.
    let (side, top) = (f32::from(SIDE), f32::from(CAPTIONED));
    let band = Rect::from_min_max(r.min - vec2(side, top), r.max + vec2(side, -1.));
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
    if let Some(level) = face.priority {
        let mut inner = body.shrink(CARD_INK);
        let line = inner.left() + BAND;
        if face.focus {
            // An ink line keeps the band apart from the frame of an open card.
            inner = inner.shrink(1.);
            g.rect_filled(inner.with_max_x(line), 0., c.ink);
            inner = inner.shrink(1.);
        }
        g.rect_filled(inner.with_max_x(line), 0., p.priority(level));
        g.rect_filled(rect(line, inner.top(), BAND_INK, inner.height()), 0., c.ink);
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
    let (left, right) = (body.left() + PAD + text.edge(), body.right() - PAD);
    let width = body.width();
    let below = text.level_below(width);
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
        let face = at.x + FACE / 2.;
        edge -= needs_you(g, (face, right + PAD + 1.), y - 3., p);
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
        if let Some(n) = text.priority.filter(|_| below.is_none()) {
            edge -= LEVEL.x;
            level(g, pos2(edge, y), n, p);
            edge -= 5.;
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
    let [title, hint] = text.words(g, width, p);
    let mut y = body.top() + PAD + WHO;
    let ink = c.words;
    let tall = title.size().y;
    g.galley(pos2(left, y), title, ink);
    y += tall;
    if text.has_hint(width) {
        let tall = hint.size().y;
        if let Some(n) = below {
            let row = hint.rows.first().map_or(tall, |row| row.height());
            level(g, pos2(left, y + 2. + row / 2.), n, p);
        }
        g.galley(pos2(left, y + 2.), hint, ink);
        y += tall + 2.;
    }
    if text.chip_row(width) {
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
/// How pressing a card is, in a small box of that colour. `at` is the middle
/// of its left side.
pub fn level(g: &Painter, at: Pos2, n: u64, p: Paint) {
    let c = Palette::new(p.look);
    let fill = p.priority(n);
    let r = Rect::from_min_size(at - vec2(0., LEVEL.y / 2.), LEVEL);
    g.rect(r, 2., fill, (2., c.ink), StrokeKind::Inside);
    design::center(
        g,
        r.center().x,
        at.y - 0.5,
        format!("P{n}"),
        lettering(12.),
        lettering_on(fill, &c),
    );
}
/// White or ink, whichever reads better on `fill`.
fn lettering_on(fill: C, c: &Palette) -> C {
    if design::contrast(C::WHITE, fill) > design::contrast(c.ink, fill) {
        C::WHITE
    } else {
        c.ink
    }
}
/// The sticker on a card that waits for the owner, smaller in a narrow column
/// so that it stays between `left` and `right`. Returns the room it takes from
/// the right.
fn needs_you(g: &Painter, (left, right): (f32, f32), y: f32, p: Paint) -> f32 {
    /// Its lettering, and the smallest that can still be read.
    const SIZE: f32 = 13.;
    const LEAST: f32 = 9.5;
    const EDGE: Vec2 = vec2(8., 5.);
    let c = Palette::new(p.look);
    let tilt = TAG_TILT + TAG_SWING * nudge(g.ctx());
    let set = |size| g.layout_job(lettered("Needs you!", size, C::WHITE, 0.05));
    let mut words = set(SIZE);
    let fits = (right - left - EDGE.x * 2.) / words.size().x;
    if fits < 1. {
        // In half steps, or a window that is resized fills the store of letters.
        words = set(((SIZE * fits * 2.).floor() / 2.).max(LEAST));
    }
    let half = words.size() / 2. + EDGE;
    let at = pos2(right - half.x, y);
    tilted_box(g, at, half, (0., tilt), c.red, c.ink);
    g.add(
        TextShape::new(at - words.size() / 2., words, C::WHITE)
            .with_angle_and_anchor(tilt, Align2::CENTER_CENTER),
    );
    half.x * 2. - PAD + 4.
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_priority_can_be_read_in_its_box() {
        for night in [false, true] {
            let look = Appearance {
                night,
                ..Default::default()
            };
            let c = Palette::new(look);
            for n in 1..=5 {
                let fill = look.paint().priority(n);
                let contrast = design::contrast(lettering_on(fill, &c), fill);
                assert!(contrast >= 4.5, "P{n} {fill:?} {contrast}");
            }
        }
    }
}
