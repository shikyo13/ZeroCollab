//! Says that something worked where the page itself does not show it: a caption
//! at the foot of the comic's page, or a readout that rises there on the
//! console. It lies over the page and goes by itself. Screen readers hear every
//! result, also those that the page shows.
use super::{motion, *};
use egui::{
    Context, Galley, Id, LayerId, Order, Painter, Rect, Sense,
    accesskit::{Live as Voice, Role},
    emath::TSTransform,
    pos2,
    text::{LayoutJob, TextFormat},
    vec2,
};

/// Seconds one stays: the least, more for each letter, and the most.
const LEAST: f32 = 2.5;
const LETTER: f32 = 0.06;
const MOST: f32 = 12.;
/// Seconds it takes to leave.
const LEAVES: f32 = 0.18;
/// Seconds for which screen readers can find a result.
const HEARD: f64 = 5.;
/// The widest it gets, and its distance from the foot of the page.
const WIDTH: f32 = 560.;
const EDGE: f32 = 18.;
/// Its distance from the line that takes a move back, and the seconds it needs
/// to come down once that is gone.
const GAP: f32 = 10.;
const GLIDE: f32 = 0.2;
/// Most lines it has.
const ROWS: usize = 5;

struct Shown {
    number: u64,
    /// What happened, and a detail worth reading, such as a path.
    head: String,
    detail: String,
    /// Seconds until it leaves by itself, and since when it does.
    left: f32,
    leaving: Option<f64>,
    /// The pointer was elsewhere since it came. One that comes up under a
    /// resting pointer goes like any other.
    reached: bool,
}
struct Heard {
    number: u64,
    words: String,
    until: Option<f64>,
}
#[derive(Default)]
pub struct Confirm {
    shown: Option<Shown>,
    heard: Option<Heard>,
    /// Tells one from the next with the same words.
    number: u64,
    /// When the time of the shown one was counted last.
    counted: Option<f64>,
    /// What the change on its way to the room is called once it is saved, and
    /// the word that bursts across the page then.
    pub next: Option<(String, &'static str)>,
}
impl Confirm {
    /// For screen readers alone, because the page shows the result.
    pub fn say(&mut self, words: impl Into<String>) {
        self.number += 1;
        self.heard = Some(Heard {
            number: self.number,
            words: words.into(),
            until: None,
        });
    }
    /// Shows it for a few seconds, because nothing else does.
    pub fn show(&mut self, head: impl Into<String>, detail: impl Into<String>) {
        let (head, detail) = (head.into(), detail.into());
        let words = [head.as_str(), detail.as_str()];
        self.say(words.join(" ").trim());
        let letters = words.iter().map(|s| s.chars().count()).sum::<usize>();
        self.shown = Some(Shown {
            number: self.number,
            head,
            detail,
            left: (LEAST + letters as f32 * LETTER).min(MOST),
            leaving: None,
            reached: false,
        });
        self.counted = None;
    }
    /// Draws it at the foot of `page`, over everything else.
    pub fn draw(&mut self, ctx: &Context, p: Paint, page: Rect) {
        let now = ctx.input(|i| i.time);
        self.announce(ctx, now);
        let gone = |s: &mut Shown| {
            s.leaving
                .is_some_and(|at| !motion::on(ctx) || (now - at) as f32 >= LEAVES)
        };
        self.shown.take_if(gone);
        let Some(s) = &mut self.shown else {
            return;
        };
        let id = Id::new("confirmation");
        let layer = LayerId::new(Order::Foreground, id);
        let face = Face::new(&ctx.layer_painter(layer), s, page.width() - EDGE * 2., p);
        let foot = page.bottom() - EDGE;
        let place = |foot: f32| {
            let half = vec2(face.size.x / 2., face.size.y);
            Rect::from_min_size(pos2(page.center().x, foot) - half, face.size)
        };
        // The key that takes a move back stays free.
        let undo = Id::new(board_motion::UNDO);
        let undo = ctx.memory(|m| {
            let shown = m.areas().is_visible(&LayerId::new(Order::Foreground, undo));
            m.area_rect(undo).filter(|_| shown)
        });
        let foot = match undo {
            Some(undo) if undo.intersects(place(foot)) => undo.top() - GAP,
            _ => foot,
        };
        let glide = if motion::on(ctx) { GLIDE } else { 0. };
        let r = place(ctx.animate_value_with_time(id.with(("foot", s.number)), foot, glide));
        let area = egui::Area::new(id)
            .order(Order::Foreground)
            .fixed_pos(r.min)
            .constrain(false)
            .fade_in(false)
            // It can be put away, but the Tab key passes it by.
            .sense(Sense::CLICK)
            .show(ctx, |ui| {
                ui.allocate_exact_size(r.size(), Sense::hover());
                let from = motion::mark(ui.painter());
                face.draw(ui.painter(), r, p);
                let since = motion::appeared(ctx, id.with(s.number));
                let left = s.leaving.map(|at| (now - at) as f32 / LEAVES);
                moved(ui.painter(), from, r, (since, left), p);
            });
        if area.response.clicked() {
            s.leaving.get_or_insert(now);
        }
        // Its time stands still while it is read, and while the owner looks at
        // another window.
        let over = ctx.pointer_latest_pos().is_some_and(|at| r.contains(at));
        s.reached |= !over;
        let runs = ctx.input(|i| i.focused) && !(over && s.reached);
        let before = std::mem::replace(&mut self.counted, runs.then_some(now));
        if let Some(before) = before.filter(|_| runs) {
            s.left -= (now - before) as f32;
        }
        if s.left <= 0. {
            s.leaving.get_or_insert(now);
        }
        if s.leaving.is_some() {
            ctx.request_repaint();
        } else if runs {
            ctx.request_repaint_after(std::time::Duration::from_secs_f32(s.left));
        }
    }
    /// Hands the latest result to screen readers, which speak it as soon as it
    /// comes up.
    fn announce(&mut self, ctx: &Context, now: f64) {
        let Some(heard) = &mut self.heard else {
            return;
        };
        let until = *heard.until.get_or_insert(now + HEARD);
        let listening = now < until
            && ctx
                .accesskit_node_builder(Id::new(("result", heard.number)), |node| {
                    node.set_role(Role::Status);
                    node.set_label(heard.words.as_str());
                    node.set_live(Voice::Polite);
                })
                .is_some();
        if listening {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(until - now));
        } else {
            self.heard = None;
        }
    }
}

/// Its words as they are set in one look, and the size of what they lie on.
struct Face {
    words: Arc<Galley>,
    size: Vec2,
}
/// Room left of the words, for the comic's tick or the console's lamp, right of
/// them, and above and below.
fn inset(p: Paint) -> (f32, f32, f32) {
    if p.comic() {
        (45., 18., 10.)
    } else {
        (42., 20., 15.)
    }
}
impl Face {
    fn new(g: &Painter, s: &Shown, most: f32, p: Paint) -> Self {
        let (left, right, above) = inset(p);
        let [head, detail] = if p.comic() {
            let ink = comic::Palette::new(p.look).ink;
            let head = TextFormat {
                extra_letter_spacing: 0.5,
                ..TextFormat::simple(comic::lettering(19.), ink)
            };
            [head, TextFormat::simple(comic::hand(16.), ink)]
        } else {
            [
                TextFormat::simple(design::lit(15.), console::DISPLAY_INK),
                TextFormat::simple(console::mono(13.), console::AMBER),
            ]
        };
        let mut job = LayoutJob::default();
        job.append(&s.head, 0., head);
        if !s.detail.is_empty() {
            job.append("\n", 0., detail.clone());
            job.append(&s.detail, 0., detail);
        }
        job.wrap.max_width = (WIDTH.min(most) - left - right).max(1.);
        job.wrap.max_rows = ROWS;
        let words = g.layout_job(job);
        let size = words.size() + vec2(left + right, above * 2.);
        Self { words, size }
    }
    fn draw(&self, g: &Painter, r: Rect, p: Paint) {
        let (left, _, above) = inset(p);
        let at = r.min + vec2(left, above);
        if p.comic() {
            comic::noted(g, r, at, self.words.clone(), &comic::Palette::new(p.look));
        } else {
            console::noted(g, r, at, self.words.clone(), p);
        }
    }
}
/// Lets it jump up from the foot of the comic's page, or rise from below on the
/// console, and go the same way. `left` is how far it has gone.
fn moved(
    g: &Painter,
    from: egui::layers::ShapeIdx,
    r: Rect,
    (since, left): (f32, Option<f32>),
    p: Paint,
) {
    /// Seconds the readout takes to rise.
    const RISE: f32 = 0.28;
    if !motion::on(g.ctx()) {
        return;
    }
    let foot = pos2(r.center().x, r.bottom());
    let below =
        |share: f32| TSTransform::from_translation(vec2(0., (r.height() + EDGE * 2.) * share));
    if let Some(left) = left {
        let by = left.clamp(0., 1.).powi(2);
        let by = if p.comic() {
            motion::scaled(foot, 1. - by)
        } else {
            below(by)
        };
        motion::shift(g, from, by);
    } else if p.comic() {
        motion::pop(g, from, foot, since);
    } else if motion::runs(g.ctx(), since, RISE) {
        motion::shift(g, from, below(1. - motion::ease_out(since / RISE)));
    }
}
