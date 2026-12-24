//! The moment after the owner approves work: a burst across the comic's page,
//! or a readout that drops from the top of the console.
use super::{comic::Palette, motion, *};
use egui::{Context, Pos2, Rect, emath::TSTransform, pos2, vec2};

/// Seconds it stays.
const LASTS: f32 = 1.6;
/// Share of that time it takes to arrive, and when it begins to leave.
const IN: f32 = 0.22;
const OUT: f32 = 0.8;

#[derive(Default)]
pub struct Cheer {
    word: &'static str,
    since: Option<f64>,
}
impl Cheer {
    pub fn say(&mut self, word: &'static str) {
        self.word = word;
        self.since = None;
    }
    /// Whether it lies over the page.
    pub fn shows(&self) -> bool {
        !self.word.is_empty()
    }
    /// Call last, so it lies over everything else.
    pub fn show(&mut self, ctx: &Context, p: Paint) {
        if self.word.is_empty() {
            return;
        }
        let now = ctx.input(|i| i.time);
        let since = (now - *self.since.get_or_insert(now)) as f32;
        if since >= LASTS {
            self.word = "";
            // The page may have waited for it.
            ctx.request_repaint();
            return;
        }
        // Without movement it stands there whole for as long.
        let (since, done) = if motion::on(ctx) {
            ctx.request_repaint();
            (since, since / LASTS)
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f32(LASTS - since));
            (LASTS, OUT)
        };
        let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("cheer"));
        let g = ctx.layer_painter(layer);
        let screen = ctx.content_rect();
        if p.comic() {
            splash(&g, screen.center(), self.word, done, p);
        } else {
            readout(&g, screen, self.word, since, done, p);
        }
    }
}
/// The burst jumps out of the page, holds, and spins away.
fn splash(g: &egui::Painter, at: Pos2, word: &str, done: f32, p: Paint) {
    /// Lettering of the word, and the burst around it.
    const LETTERS: f32 = 110.;
    const AROUND: egui::Vec2 = vec2(150., 130.);
    /// How far it turns as it arrives, radians.
    const SPIN: f32 = -0.3;
    let c = Palette::new(p.look);
    let arrived = motion::settle(done / IN * motion::SETTLE);
    let leaving = ((done - OUT) / (1. - OUT)).max(0.);
    // It swells a little before it goes.
    let gone = leaving * leaving * (2.7 * leaving - 1.7);
    let scale = arrived * (1. - gone).max(0.);
    let from = motion::mark(g);
    let word = word.to_uppercase();
    let words = g.layout_job(comic::lettered(&word, LETTERS, c.red, 0.03));
    let size = words.size() + AROUND * 2.;
    comic::burst(g, Rect::from_center_size(at, size), c.yellow, &c);
    let tilt = comic::SFX_TILT + SPIN * (1. - arrived) - SPIN * gone.max(0.);
    comic::effect(g, at, &word, LETTERS, c.red, tilt, &c);
    let about = TSTransform::from_translation(at.to_vec2())
        * TSTransform::from_scaling(scale)
        * TSTransform::from_translation(-at.to_vec2());
    motion::shift(g, from, about);
}
/// A module drops in, and its lamps light one after another.
fn readout(g: &egui::Painter, screen: Rect, word: &str, since: f32, done: f32, p: Paint) {
    const SIZE: egui::Vec2 = vec2(430., 108.);
    const LETTERS: f32 = 44.;
    const LAMPS: usize = 9;
    /// Seconds from one lamp to the next.
    const STEP: f32 = 0.045;
    /// Room above it once it is down.
    const TOP: f32 = 84.;
    let down = motion::settle(done / IN * motion::SETTLE);
    let up = ((done - OUT) / (1. - OUT)).max(0.).powi(2);
    let hidden = -SIZE.y - 10.;
    let y = screen.top() + egui::lerp(hidden..=TOP, down - up);
    let r = Rect::from_min_size(pos2(screen.center().x - SIZE.x / 2., y), SIZE);
    console::module(g, r, p);
    console::screws(g, r, p);
    let glass = Rect::from_min_max(r.min + vec2(24., 14.), r.max - vec2(24., 32.));
    console::display(g, glass, p);
    let word = word.trim_end_matches('!').to_uppercase();
    let words = g.layout_no_wrap(word, design::dots(LETTERS), console::GREEN);
    let at = glass.center() - words.size() / 2.;
    g.galley(at, words, console::GREEN);
    for i in 0..LAMPS {
        let x = egui::lerp(glass.x_range(), (i as f32 + 0.5) / LAMPS as f32);
        let on = since > IN * LASTS + i as f32 * STEP;
        let place = pos2(x, r.bottom() - 17.);
        console::lamp(g, place, 5., console::GREEN, on);
    }
}
