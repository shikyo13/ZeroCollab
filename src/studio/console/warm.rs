//! Displays light up when a page opens: a bright line runs down the glass and
//! leaves what it shows behind it.
use super::*;
use crate::studio::motion;

/// Seconds a display takes, and how much later the one furthest right starts.
const LIGHT: f32 = 0.34;
const LATER: f32 = 0.16;

#[derive(Clone, Default)]
struct Warm {
    page: usize,
    since: f64,
    /// The displays drawn in this frame.
    glass: Vec<Rect>,
}
fn id() -> egui::Id {
    egui::Id::new("console-warm")
}
/// Call before a page is drawn, with its place among the pages.
pub fn begin(ctx: &egui::Context, page: usize) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| {
        let warm = d.get_temp_mut_or_insert_with(id(), || Warm {
            page: usize::MAX,
            ..Warm::default()
        });
        warm.glass.clear();
        if warm.page != page {
            warm.page = page;
            warm.since = now;
        }
    });
}
/// Remembers a display, so the light can run over what it shows.
pub(super) fn note(g: &Painter, r: Rect) {
    let seen = r.intersect(g.clip_rect());
    if g.layer_id() != egui::LayerId::background() || !seen.is_positive() {
        return;
    }
    let ctx = g.ctx();
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| {
        if let Some(mut warm) = d.get_temp::<Warm>(id())
            && now - warm.since < f64::from(LIGHT + LATER)
        {
            warm.glass.push(seen);
            d.insert_temp(id(), warm);
        }
    });
}
/// Call once the page is drawn.
pub fn finish(ctx: &egui::Context, page: Rect) {
    let Some(warm) = ctx.data(|d| d.get_temp::<Warm>(id())) else {
        return;
    };
    let since = (ctx.input(|i| i.time) - warm.since) as f32;
    if !motion::on(ctx) || !motion::runs(ctx, since, LIGHT + LATER) {
        return;
    }
    let g = ctx.layer_painter(egui::LayerId::background());
    for r in warm.glass {
        let late = (r.center().x - page.left()) / page.width().max(1.) * LATER;
        let lit = motion::ease_out((since - late).max(0.) / LIGHT);
        if lit >= 1. {
            continue;
        }
        let y = egui::lerp(r.y_range(), lit);
        g.rect_filled(r.with_min_y(y), 6., DISPLAY);
        let line = |up: f32, a: u8| {
            let band = r.with_min_y((y - up).max(r.top())).with_max_y(y);
            design::blend(band, C::TRANSPARENT, design::alpha(AMBER, a))
        };
        g.add(line(26., 70));
        g.add(line(3., 235));
    }
}
