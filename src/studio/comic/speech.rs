//! What somebody says, to be read: a balloon as high as its words, which can be
//! selected and scroll where the room ends, and the panel it is told in.
use super::{
    super::{home::Art, prose},
    *,
};
use design::Scroller;

/// Widest balloon that is comfortable to read, and the least one.
pub const READABLE: f32 = 940.;
const LEAST: f32 = 110.;
/// Room between a balloon's edge and its words, and between the edge and the
/// bar that scrolls them.
pub const INSIDE: Vec2 = vec2(20., 13.);
const BAR_GAP: f32 = 9.;

/// A balloon with its words set, before its place is known.
pub struct Speech {
    words: Arc<egui::Galley>,
    /// Kept free over the words.
    head: f32,
    pub size: Vec2,
}
impl Speech {
    /// `text` in a balloon up to `width` wide.
    pub fn new(g: &Painter, text: &str, width: f32, head: f32, c: &Palette) -> Self {
        let width = width.min(READABLE) - INSIDE.x * 2.;
        let words = g.layout_job(prose::layout(text, &chat::face(c), width.max(1.)));
        let size = words.size() + INSIDE * 2. + vec2(0., head);
        Self {
            words,
            head,
            size: vec2(size.x.max(LEAST), size.y),
        }
    }
    /// Draws the balloon at `at`, with a tail to the left. Words that need more
    /// than `most` scroll, and stay where they were scrolled to at `id`.
    pub fn show(self, ui: &mut Ui, id: egui::Id, at: Pos2, most: f32, c: &Palette) -> Rect {
        let r = Rect::from_min_size(at, vec2(self.size.x, self.size.y.min(most)));
        balloon_shape(ui.painter(), r, Tail::Left, c);
        let text = Scroller {
            room: Rect::from_min_max(
                r.min + INSIDE + vec2(0., self.head),
                r.max - vec2(BAR_GAP, INSIDE.y),
            ),
            frame: r,
            ground: c.balloon,
            ink: c.words,
        };
        text.show(ui, id, self.words.size().y, |ui| {
            ui.label(self.words);
        });
        r
    }
}

/// Someone who tells something in a panel of their own colour.
pub struct Teller<'a> {
    pub who: &'a str,
    /// Their robot, or none for the owner, the team and nobody.
    pub look: Option<crew::Look>,
    pub pose: poses::Pose,
    pub caption: String,
    pub said: String,
    /// Tells this text from others that are shown at the same place.
    pub id: egui::Id,
    /// Height of the panel when little is said. The figure is as large as that
    /// allows, however high the words make the panel.
    pub usual: f32,
    /// Room kept free for keys next to the caption and under the balloon.
    pub keys_beside: f32,
    pub keys_below: f32,
}
/// Where the parts of such a panel go.
struct Places {
    /// Height of the figure, and the width of its place.
    figure: f32,
    stage: f32,
    /// From the panel's corner to the caption, and the caption's most width.
    head: Vec2,
    wide: f32,
    /// Most width of the balloon.
    balloon: f32,
}
impl Teller<'_> {
    /// Room under the balloon.
    const FLOOR: f32 = 14.;

    /// Whether the caption sits in the corner: keys beside it need the row.
    fn corner(&self) -> bool {
        self.keys_beside > 0.
    }
    /// Room between the caption, or the keys beside it, and the balloon.
    fn gap(&self) -> f32 {
        if self.corner() { 17. } else { 12. }
    }
    fn places(&self, size: Vec2) -> Places {
        let over = if self.corner() { 46. } else { 26. };
        let figure = (self.usual.min(size.y) - over).min(size.x * 0.42);
        let stage = (figure * 0.95).min(size.x * 0.3);
        let head = if self.corner() {
            Vec2::ZERO
        } else {
            vec2(stage + 6., 16.)
        };
        Places {
            figure,
            stage,
            head,
            wide: size.x - head.x - 16. - self.keys_beside,
            balloon: size.x - stage - 40.,
        }
    }
    /// Height of a panel of `width` that shows every word.
    pub fn height(&self, g: &Painter, width: f32, c: &Palette) -> f32 {
        let at = self.places(vec2(width, self.usual));
        let head = caption_height(g, &self.caption, at.wide, self.corner(), c);
        let said = Speech::new(g, &self.said, at.balloon, 0., c).size.y;
        (at.head.y + head + self.gap() + said + Self::FLOOR + self.keys_below).ceil()
    }
    /// Draws the panel: the figure on the left, a caption and a balloon beside
    /// it. Returns where the balloon starts.
    pub fn tell(&self, ui: &mut Ui, r: Rect, art: &Art, c: &Palette) -> f32 {
        let at = self.places(r.size());
        let ground = match self.look {
            Some(look) => c.wash(look.hue(false)),
            None => c.caption,
        };
        let middle = r.left() + at.stage / 2.;
        panel(ui.painter(), r, ground, c, |g| {
            halftone(g, r, design::alpha(c.ink, TONE));
            match self.look {
                Some(look) => {
                    let robot = poses::Robot {
                        pose: self.pose,
                        look,
                        feet: pos2(middle + 4., r.bottom() - 10.),
                        height: at.figure,
                        flip: false,
                        life: art.life(g.ctx(), self.who, self.pose, false),
                    };
                    live::robot(g, &robot, art);
                }
                None => {
                    let spot = pos2(middle, r.center().y);
                    you(g, spot, at.figure.min(104.), self.who, c);
                }
            }
        });
        let g = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        let head = r.min + at.head;
        let head = caption(&g, head, &self.caption, at.wide, self.corner(), c);
        let said = Speech::new(&g, &self.said, at.balloon, 0., c);
        let spot = pos2(r.left() + at.stage + 18., head.bottom() + self.gap());
        let most = r.bottom() - self.keys_below - Self::FLOOR - spot.y;
        said.show(ui, self.id, spot, most, c);
        spot.x
    }
}
