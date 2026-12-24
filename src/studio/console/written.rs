//! Words on a display that are read, not only seen: they can be selected, and
//! they scroll where the glass is too small for them.
use super::*;

/// Room between the glass and its words.
const INSET: Vec2 = vec2(14., 12.);
/// How far the glow of a word reaches.
const GLOW_REACH: f32 = 4.;

struct Line {
    at: Vec2,
    words: Arc<egui::Galley>,
    c: C,
    glows: bool,
}
/// What a display says, set before its place is known.
pub struct Written {
    lines: Vec<Line>,
    /// Width of the words, and the height they take so far.
    pub width: f32,
    pub height: f32,
}
impl Written {
    /// For a glass of `width`.
    pub fn new(width: f32) -> Self {
        Self {
            lines: Vec::new(),
            width: width - INSET.x * 2.,
            height: 0.,
        }
    }
    /// Sets `text` at `at`, wrapped before it is `width` wide. Returns its size.
    pub fn put(
        &mut self,
        g: &Painter,
        at: Vec2,
        width: f32,
        text: &str,
        (font, c): (egui::FontId, C),
    ) -> Vec2 {
        let words = g.layout(text.into(), font, c, width.max(1.));
        let size = words.size();
        self.height = self.height.max(at.y + size.y);
        self.lines.push(Line {
            at,
            words,
            c,
            glows: true,
        });
        size
    }
    /// Takes the glow off the words set last, which are many and small.
    pub fn plain(&mut self) {
        if let Some(line) = self.lines.last_mut() {
            line.glows = false;
        }
    }
    /// Height of a glass that shows every word.
    pub fn glass(&self) -> f32 {
        self.height + INSET.y * 2.
    }
    /// Shows the words on `glass`, scrolled as they were left at `id`. `more`
    /// is drawn with them, from their top left corner.
    pub fn show(
        self,
        ui: &mut egui::Ui,
        id: egui::Id,
        glass: Rect,
        more: impl FnOnce(&Painter, Pos2),
    ) {
        let inset = INSET - Vec2::splat(GLOW_REACH);
        let text = design::Scroller {
            room: Rect::from_min_max(glass.min + inset, glass.max - vec2(GLOW_REACH, inset.y)),
            frame: glass,
            ground: DISPLAY,
            ink: DISPLAY_INK,
        };
        if !text.room.is_positive() {
            return;
        }
        let size = vec2(self.width, self.height) + Vec2::splat(GLOW_REACH * 2.);
        text.show(ui, id, size.y, |ui| {
            let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            let from = r.min + Vec2::splat(GLOW_REACH);
            more(ui.painter(), from);
            for line in self.lines {
                let spot = Rect::from_min_size(from + line.at, line.words.size());
                if line.glows {
                    glow(ui.painter(), spot.min, &line.words, line.c);
                }
                ui.new_child(egui::UiBuilder::new().max_rect(spot))
                    .label(line.words);
            }
        });
    }
}
