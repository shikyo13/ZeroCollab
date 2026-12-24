//! Board motion, ported from the pre-Rust board (4b18151d,
//! apps/desktop/renderer/src/board/boardMotion.ts and useBoardMotion.ts).
//! Decorative copies travel; real cards sit where the project state puts them
//! and stay usable while anything moves. Display only.
use super::*;
use crate::board::Card;
use egui::{Rect, vec2};
use std::collections::{HashMap, VecDeque};

const FLIGHT: f64 = 0.56;
const REFLOW: f64 = 0.32;
const CUE: f64 = 1.4;
const REDUCED: f64 = 0.16;
const CHANGED: f64 = 2.5;
const SPACING: f64 = 0.12;
const SHAKE: f64 = 0.48;
const ROLL: f64 = 0.26;
const NOTICE: f64 = 3.;
const MAX_FLIGHTS: usize = 3;
const FLIGHT_OPACITY: (f32, f32) = (0.9, 0.08);
const DONE_MIN_SCALE: f32 = 0.15;
const REDUCED_OPACITY: f32 = 0.6;

/// cubic-bezier(0.2, 0, 0, 1), the pre-Rust board curve.
pub fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    let (x1, x2) = (0.2_f32, 0.);
    let curve = |a: f32, b: f32, s: f32| {
        3. * a * (1. - s) * (1. - s) * s + 3. * b * (1. - s) * s * s + s * s * s
    };
    let slope = |a: f32, b: f32, s: f32| {
        3. * a * (1. - s) * (1. - s) + 6. * (b - a) * (1. - s) * s + 3. * (1. - b) * s * s
    };
    let mut s = t;
    for _ in 0..8 {
        let d = slope(x1, x2, s);
        if d.abs() < 1e-5 {
            break;
        }
        s = (s - (curve(x1, x2, s) - t) / d).clamp(0., 1.);
    }
    curve(0., 1., s)
}

struct Seen {
    lane: usize,
    offset: f32,
    updated: f64,
    rect: Rect,
    frame: u64,
    cue: f64,
    changed: f64,
    reflow: (f64, f32),
    arrived: f64,
}

struct Flight {
    id: String,
    from: Rect,
    title: String,
    color: C,
    start: f64,
}

/// What the card draws this frame. The card's hit area stays at its real place.
pub struct Placed {
    pub rect: Rect,
    pub cue: bool,
    pub changed: f32,
    pub alpha: f32,
}

/// Name of the area with the key that takes a move or a decision back.
pub const UNDO: &str = "board-undo";
/// A move or a decision the owner can take back for a few seconds once the room
/// has confirmed it.
pub struct MoveUndo {
    pub task: String,
    /// What was done, in a sentence.
    pub done: String,
    /// The owner's words that went with it.
    pub words: String,
    pub confirmed: bool,
    pub shown: Option<f64>,
}

#[derive(Default)]
pub struct Motion {
    seen: HashMap<String, Seen>,
    queue: VecDeque<Flight>,
    active: Vec<Flight>,
    next: f64,
    notice: Option<(String, f64)>,
    counts: [Option<(usize, f64)>; 5],
    frame: u64,
    stream: String,
    pub undo: Option<MoveUndo>,
}

impl Motion {
    /// Call once per board frame. A different project starts from rest.
    pub fn begin(&mut self, stream: &str) {
        if self.stream != stream {
            *self = Self {
                stream: stream.to_owned(),
                ..Self::default()
            };
        }
        self.frame += 1;
    }

    /// Place one visible column card. `offset` is its position inside the
    /// lane's scrolled content, so scrolling never reads as movement.
    pub fn place(
        &mut self,
        ui: &egui::Ui,
        card: &Card,
        target: Rect,
        offset: f32,
        color: C,
    ) -> Placed {
        let now = ui.input(|i| i.time);
        let reduced = ui.style().animation_time == 0.;
        let frame = self.frame;
        let updated = card.data["updated"].as_f64().unwrap_or(0.);
        let id = card.id();
        let entry = self.seen.entry(id.to_owned()).or_insert(Seen {
            lane: card.lane,
            offset,
            updated,
            rect: target,
            frame,
            cue: f64::NEG_INFINITY,
            changed: f64::NEG_INFINITY,
            reflow: (f64::NEG_INFINITY, 0.),
            arrived: f64::NEG_INFINITY,
        });
        let shown_before = entry.frame + 1 >= frame;
        if entry.lane != card.lane {
            self.queue.retain(|f| f.id != id);
            self.active.retain(|f| f.id != id);
            if reduced {
                entry.arrived = now;
            } else {
                self.queue.push_back(Flight {
                    id: id.to_owned(),
                    from: if shown_before {
                        entry.rect
                    } else {
                        Rect::NOTHING
                    },
                    title: field(&card.data, "title").to_owned(),
                    color,
                    start: 0.,
                });
                // The cue holds until the copy lands, then lasts CUE seconds.
                entry.cue = f64::INFINITY;
            }
            entry.lane = card.lane;
            entry.reflow = (f64::NEG_INFINITY, 0.);
        } else if (entry.offset - offset).abs() > 1. && shown_before && !reduced {
            let (start, delta) = entry.reflow;
            let carried = if now - start < REFLOW {
                delta * (1. - ease(((now - start) / REFLOW) as f32))
            } else {
                0.
            };
            entry.reflow = (now, entry.offset - offset + carried);
        }
        entry.offset = offset;
        if entry.updated != updated {
            if entry.updated > 0. {
                entry.changed = now;
            }
            entry.updated = updated;
        }
        let mut rect = target;
        let mut busy = false;
        let (start, delta) = entry.reflow;
        if now - start < REFLOW {
            rect = rect.translate(vec2(
                0.,
                delta * (1. - ease(((now - start) / REFLOW) as f32)),
            ));
            busy = true;
        }
        let since_cue = now - entry.cue;
        if card.lane == 2 && !reduced && (0. ..SHAKE).contains(&since_cue) {
            let t = ease((since_cue / SHAKE) as f32) * 4.;
            let keys = [0., -7., 6., -3., 0.];
            let i = (t.floor() as usize).min(3);
            let dx = keys[i] + (keys[i + 1] - keys[i]) * (t - i as f32);
            rect = rect.translate(vec2(dx, 0.));
            busy = true;
        }
        let cue = entry.cue == f64::INFINITY || (0. ..CUE).contains(&since_cue);
        let changed = if now - entry.changed < CHANGED {
            busy = true;
            if reduced {
                1.
            } else {
                1. - ((now - entry.changed) / CHANGED) as f32
            }
        } else {
            0.
        };
        let alpha = if now - entry.arrived < REDUCED {
            busy = true;
            REDUCED_OPACITY + (1. - REDUCED_OPACITY) * ((now - entry.arrived) / REDUCED) as f32
        } else {
            1.
        };
        if cue && entry.cue != f64::INFINITY {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(
                    (CUE - since_cue).max(0.),
                ));
        }
        if busy {
            ui.ctx().request_repaint();
        }
        entry.rect = rect;
        entry.frame = frame;
        Placed {
            rect,
            cue,
            changed,
            alpha,
        }
    }

    /// Launch and draw the travelling copies after the lanes are drawn.
    /// Returns the off-screen notice to show in the board header, if any.
    pub fn fly(&mut self, ui: &egui::Ui, p: Paint) -> Option<String> {
        let now = ui.input(|i| i.time);
        let frame = self.frame;
        while self.active.len() < MAX_FLIGHTS && now >= self.next {
            let Some(mut flight) = self.queue.pop_front() else {
                break;
            };
            let Some(seen) = self.seen.get_mut(&flight.id) else {
                continue;
            };
            let landed = seen.frame == frame;
            if !landed || flight.from == Rect::NOTHING {
                seen.cue = now;
                if !landed {
                    let lane = crate::board::TITLES[seen.lane.min(4)];
                    self.notice = Some((format!("{} moved to {lane}", flight.title), now));
                }
                continue;
            }
            flight.start = now;
            self.active.push(flight);
        }
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("board-flights"),
        ));
        let mut done = Vec::new();
        for (n, f) in self.active.iter().enumerate() {
            let t = ((now - f.start) / FLIGHT) as f32;
            let Some(seen) = self.seen.get(&f.id) else {
                done.push(n);
                continue;
            };
            if t >= 1. {
                done.push(n);
                continue;
            }
            let e = ease(t);
            let to = seen.rect;
            let height = if seen.lane == 4 {
                f.from.height() * (to.height() / f.from.height()).max(DONE_MIN_SCALE)
            } else {
                f.from.height()
            };
            let min = f.from.min + (to.min - f.from.min) * e;
            let size = vec2(
                f.from.width() + (to.width() - f.from.width()) * e,
                f.from.height() + (height - f.from.height()) * e,
            );
            let r = Rect::from_min_size(min, size);
            let a = FLIGHT_OPACITY.0 + (FLIGHT_OPACITY.1 - FLIGHT_OPACITY.0) * e;
            let fill = design::alpha(p.surface(), (a * 255.) as u8);
            painter.rect(
                r,
                9.,
                fill,
                (1.6, design::alpha(f.color, (a * 255.) as u8)),
                egui::StrokeKind::Inside,
            );
            design::text_rect(
                &painter,
                r.shrink2(vec2(12., 10.)),
                &f.title,
                design::bold(14.5),
                design::alpha(p.ink, (a * 255.) as u8),
                2,
            );
        }
        for n in done.into_iter().rev() {
            let f = self.active.remove(n);
            if let Some(seen) = self.seen.get_mut(&f.id) {
                seen.cue = now;
            }
            self.next = now + SPACING;
        }
        if !self.active.is_empty() || !self.queue.is_empty() {
            ui.ctx().request_repaint();
        }
        match &self.notice {
            Some((text, at)) if now - at < NOTICE => {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(NOTICE - (now - at)));
                Some(text.clone())
            }
            _ => None,
        }
    }

    /// Lane count roll: a small drop and fade when the number changes.
    pub fn count(&mut self, ui: &egui::Ui, lane: usize, n: usize) -> (f32, f32) {
        let now = ui.input(|i| i.time);
        let slot = &mut self.counts[lane.min(4)];
        match slot {
            Some((last, at)) if *last != n => {
                *last = n;
                *at = now;
            }
            None => *slot = Some((n, f64::NEG_INFINITY)),
            _ => {}
        }
        let at = slot.map_or(f64::NEG_INFINITY, |(_, at)| at);
        if ui.style().animation_time == 0. || now - at >= ROLL {
            return (0., 1.);
        }
        ui.ctx().request_repaint();
        let t = ((now - at) / ROLL) as f32;
        let e = 1. - (1. - t).powi(2);
        (-5. * (1. - e), 0.3 + 0.7 * e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn curve_matches_the_pre_rust_easing() {
        assert_eq!(ease(0.), 0.);
        assert!((ease(1.) - 1.).abs() < 1e-4);
        // cubic-bezier(0.2,0,0,1) is steep early: half the travel well before half the time.
        // Solved by hand for x = 0.25: s is about 0.571, y about 0.606.
        assert!((ease(0.25) - 0.606).abs() < 0.01, "{}", ease(0.25));
        let mut last = 0.;
        for i in 1..=100 {
            let v = ease(i as f32 / 100.);
            assert!(v >= last - 1e-4);
            last = v;
        }
    }
}
