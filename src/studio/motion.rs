//! Small movements shared by both looks: something that just changed, just
//! arrived or just appeared, and the springs that show it. Nothing moves
//! while the style's animation time is zero, which is how motion is off.
use eframe::egui::{Context, Id, Painter, Pos2, emath::TSTransform, layers::ShapeIdx, vec2};
use std::f32::consts::TAU;

/// Seconds a spring takes to settle.
pub const SETTLE: f32 = 0.5;

pub fn on(ctx: &Context) -> bool {
    ctx.style().animation_time > 0.
}
/// Asks for the next frame while a movement of `length` seconds runs.
pub fn runs(ctx: &Context, since: f32, length: f32) -> bool {
    let runs = since < length;
    if runs {
        ctx.request_repaint();
    }
    runs
}

#[derive(Clone)]
struct Watched<T> {
    value: T,
    /// The value before, and when it changed.
    before: Option<(T, f64)>,
    frame: u64,
}
/// What `value` was before it last changed at `id`, and how many seconds ago
/// that was. A value first seen, or seen again after a while, did not change.
pub fn changed<T>(ctx: &Context, id: Id, value: T) -> Option<(T, f32)>
where
    T: Clone + PartialEq + Send + Sync + 'static,
{
    let (now, frame) = (ctx.input(|i| i.time), ctx.cumulative_frame_nr());
    let old = ctx.data(|d| d.get_temp::<Watched<T>>(id));
    let before = match old {
        Some(old) if old.frame + 1 < frame => None,
        Some(old) if old.value == value => old.before,
        Some(old) => Some((old.value, now)),
        None => None,
    };
    let seen = Watched {
        value,
        before: before.clone(),
        frame,
    };
    ctx.data_mut(|d| d.insert_temp(id, seen));
    before
        .filter(|_| on(ctx))
        .map(|(value, at)| (value, (now - at) as f32))
}
/// Seconds since something began to be drawn at `id` without a pause.
pub fn appeared(ctx: &Context, id: Id) -> f32 {
    let (now, frame) = (ctx.input(|i| i.time), ctx.cumulative_frame_nr());
    let start = match ctx.data(|d| d.get_temp::<(f64, u64)>(id)) {
        Some((start, last)) if last + 1 >= frame => start,
        _ => now,
    };
    ctx.data_mut(|d| d.insert_temp(id, (start, frame)));
    if on(ctx) {
        (now - start) as f32
    } else {
        f32::INFINITY
    }
}
/// Seconds since a part of a page joined it, or none for one that was there
/// from the start. It is `shown` as soon as nothing holds it back.
pub fn late(ctx: &Context, id: Id, shown: bool) -> Option<f32> {
    /// Drawn this much later than the page, it came by itself.
    const LATER: f32 = 0.1;
    let page = appeared(ctx, id.with("page"));
    let since = shown.then(|| appeared(ctx, id))?;
    (since + LATER < page).then_some(since)
}

/// Grows from 0 to 1, a little past it, and back.
pub fn settle(since: f32) -> f32 {
    if since >= SETTLE {
        return 1.;
    }
    1. - (-since * 10.).exp() * (since * 15.).cos()
}
/// From 0 to 1, fast at first.
pub fn ease_out(x: f32) -> f32 {
    1. - (1. - x.clamp(0., 1.)).powi(3)
}

/// The next place in the drawing, to move what is drawn after it.
pub fn mark(g: &Painter) -> ShapeIdx {
    g.ctx().graphics_mut(|l| l.entry(g.layer_id()).next_idx())
}
/// Moves everything drawn since `from`, and what clips it.
pub fn shift(g: &Painter, from: ShapeIdx, by: TSTransform) {
    g.ctx().graphics_mut(|l| {
        let list = l.entry(g.layer_id());
        let end = list.next_idx();
        list.transform_range(from, end, by);
    });
}
/// Lowers everything drawn since `from`, which stays clipped where it was.
pub fn lower(g: &Painter, from: ShapeIdx, by: f32) {
    g.ctx().graphics_mut(|l| {
        let list = l.entry(g.layer_id());
        for i in from.0..list.next_idx().0 {
            list.mutate_shape(ShapeIdx(i), |s| {
                s.shape.translate(vec2(0., by));
            });
        }
    });
}
/// Scales around `pivot`.
pub fn scaled(pivot: Pos2, scale: f32) -> TSTransform {
    TSTransform::from_translation(pivot.to_vec2())
        * TSTransform::from_scaling(scale)
        * TSTransform::from_translation(-pivot.to_vec2())
}
/// Lets everything drawn since `from` pop out of `pivot`. What clips `g` stays
/// where it is, so nothing gets over the edge while it is a little too large.
pub fn pop(g: &Painter, from: ShapeIdx, pivot: Pos2, since: f32) {
    /// Size it starts at.
    const SMALL: f32 = 0.35;
    if !on(g.ctx()) || !runs(g.ctx(), since, SETTLE) {
        return;
    }
    let scale = SMALL + (1. - SMALL) * settle(since);
    let (by, edge) = (scaled(pivot, scale), g.clip_rect());
    g.ctx().graphics_mut(|l| {
        let list = l.entry(g.layer_id());
        for i in from.0..list.next_idx().0 {
            list.mutate_shape(ShapeIdx(i), |s| {
                s.shape.transform(by);
                // A part with an edge of its own, such as a line of text,
                // takes that along.
                s.clip_rect = if s.clip_rect.contains_rect(edge) {
                    edge
                } else {
                    by.mul_rect(s.clip_rect).intersect(edge)
                };
            });
        }
    });
}
/// Shakes everything drawn since `from` from side to side, as a no.
pub fn shake(g: &Painter, from: ShapeIdx, since: f32) {
    /// Seconds it lasts, its swings, and how far the first one goes.
    const LASTS: f32 = 0.4;
    const SWINGS: f32 = 3.;
    const FAR: f32 = 8.;
    if !on(g.ctx()) || !runs(g.ctx(), since, LASTS) {
        return;
    }
    let x = since / LASTS;
    let by = (x * TAU * SWINGS).sin() * (1. - x) * FAR;
    shift(g, from, TSTransform::from_translation(vec2(by, 0.)));
}
/// How large a stamp is while it comes down after `word` changed at `id`.
pub fn slam<T>(ctx: &Context, id: Id, word: T) -> f32
where
    T: Clone + PartialEq + Send + Sync + 'static,
{
    /// Seconds it falls, and the size it starts at.
    const FALL: f32 = 0.35;
    const FROM: f32 = 1.8;
    match changed(ctx, id, word) {
        Some((_, since)) if runs(ctx, since, FALL) => {
            let left = 1. - since / FALL;
            1. + (FROM - 1.) * left * left
        }
        _ => 1.,
    }
}
/// New words on a display, typed out with a block where the next letter goes.
pub fn typed(ctx: &Context, id: Id, words: &str) -> String {
    /// Letters a second, and the longest the typing may take.
    const SPEED: f32 = 110.;
    const MOST: f32 = 1.4;
    let Some((_, since)) = changed(ctx, id, words.to_owned()) else {
        return words.to_owned();
    };
    let count = words.chars().count();
    let length = (count as f32 / SPEED).min(MOST);
    if !runs(ctx, since, length) {
        return words.to_owned();
    }
    let shown = (since / length * count as f32) as usize;
    words.chars().take(shown).chain(['\u{2588}']).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Color32, LayerId, Rect, pos2};

    /// What jumps out is too large for a moment, and its frame cuts it off.
    #[test]
    fn what_pops_stays_inside_its_frame() {
        /// About when the spring is at its largest.
        const PEAK: f32 = 0.2;
        let frame = Rect::from_min_max(pos2(20., 20.), pos2(220., 120.));
        let line = frame.shrink(2.);
        let ctx = Context::default();
        let out = ctx.run(Default::default(), |ctx| {
            let g = ctx.layer_painter(LayerId::background());
            let g = g.with_clip_rect(frame);
            let from = mark(&g);
            g.rect_filled(frame, 0., Color32::WHITE);
            g.with_clip_rect(line).rect_filled(line, 0., Color32::BLACK);
            pop(&g, from, frame.center(), PEAK);
        });
        assert_eq!(out.shapes.len(), 2);
        for s in out.shapes {
            let drawn = s.shape.visual_bounding_rect();
            assert!(!frame.contains_rect(drawn), "{drawn:?} is not too large");
            assert!(frame.contains_rect(s.clip_rect), "{:?}", s.clip_rect);
        }
    }
}
