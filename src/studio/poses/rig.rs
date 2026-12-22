//! Brings the printed poses to life: a pose is drawn on a fine grid, and the
//! grid bends so the robot breathes, looks around, blinks and works.
//! Places are fractions of the picture, from its top left corner.
use super::{Grid, Pose};
use eframe::egui::{self, Pos2, Vec2, pos2, vec2};
use std::f32::consts::TAU;

/// How a robot moves at one moment.
#[derive(Clone, Copy, Default)]
pub struct Life {
    /// Seconds on the robot's own clock, or nothing while motion is off.
    pub clock: Option<f32>,
    /// It is at work: hands and props move too.
    pub busy: bool,
    /// Seconds since it took this pose, while that still shows.
    pub landed: Option<f32>,
}

/// One part that moves on its own.
struct Part {
    at: [f32; 2],
    reach: [f32; 2],
    /// What it turns about, and how far, radians.
    pivot: [f32; 2],
    turn: f32,
    /// How far it lifts, as a share of the picture's height.
    lift: f32,
    /// Where it is in its movement, from -1 to 1, at a time in seconds.
    beat: fn(f32) -> f32,
    /// Moves only while the robot is at work.
    work: bool,
}

/// A slow drift: tails, antennas and things that hang in the air.
fn drift(t: f32) -> f32 {
    (t * 2.1).sin() * 0.8 + (t * 3.7).sin() * 0.2
}
/// Quick taps in bursts, with a pause to think.
fn tap(t: f32) -> f32 {
    let burst = ((t * 1.3).sin() * 3. + 1.8).clamp(0., 1.);
    (t * 17.).sin() * burst
}
/// Short strokes of a pen, resting between lines.
fn write(t: f32) -> f32 {
    let burst = ((t * 1.1).sin() * 3. + 1.2).clamp(0., 1.);
    ((t * 9.).sin() * 0.7 + (t * 14.).sin() * 0.3) * burst
}
/// Up and down with a bounce at the bottom.
fn pump(t: f32) -> f32 {
    (t * 4.6).sin().abs() * 2. - 1.
}

const fn prop(at: [f32; 2], reach: [f32; 2]) -> Part {
    Part {
        at,
        reach,
        pivot: at,
        turn: 0.09,
        lift: 0.012,
        beat: drift,
        work: false,
    }
}
const fn hinge(at: [f32; 2], reach: [f32; 2], pivot: [f32; 2], turn: f32) -> Part {
    Part {
        at,
        reach,
        pivot,
        turn,
        lift: 0.,
        beat: drift,
        work: false,
    }
}
const fn hand(at: [f32; 2], reach: [f32; 2], beat: fn(f32) -> f32) -> Part {
    Part {
        at,
        reach,
        pivot: at,
        turn: 0.05,
        lift: 0.007,
        beat,
        work: true,
    }
}
const fn arm(at: [f32; 2], reach: [f32; 2], pivot: [f32; 2], turn: f32) -> Part {
    Part {
        at,
        reach,
        pivot,
        turn,
        lift: 0.,
        beat: pump,
        work: false,
    }
}

/// How a scout's antenna and a lynx's tail swing, radians.
const ANTENNA: f32 = 0.16;
const TAIL: f32 = 0.15;
/// How far raised arms and a pointing finger swing, radians.
const CHEER: f32 = 0.11;
const POINT: f32 = 0.09;

/// Left, top, right and bottom of each eye, printed by `art/eyes.py`.
type Eyes = [[f32; 4]; 2];
struct Rig {
    eyes: Eyes,
    /// The eyes are open, so they can blink and look around.
    open: bool,
    /// Where the head turns.
    neck: [f32; 2],
    parts: &'static [Part],
}

/// Per shell (Scout, Lynx, Sol), in the order of `Pose::ALL`.
const RIGS: [[Rig; 8]; 3] = [
    [
        Rig {
            eyes: [[0.357, 0.259, 0.461, 0.351], [0.549, 0.265, 0.646, 0.351]],
            open: true,
            neck: [0.48, 0.46],
            parts: &[
                hand([0.5, 0.6], [0.11, 0.06], tap),
                hinge([0.15, 0.05], [0.1, 0.08], [0.18, 0.15], ANTENNA),
            ],
        },
        Rig {
            eyes: [[0.412, 0.265, 0.537, 0.355], [0.635, 0.271, 0.749, 0.357]],
            open: true,
            neck: [0.48, 0.46],
            parts: &[
                hinge([0.74, 0.83], [0.3, 0.12], [0.74, 0.5], 0.03),
                hinge([0.18, 0.05], [0.12, 0.08], [0.22, 0.15], ANTENNA),
            ],
        },
        Rig {
            eyes: [[0.268, 0.233, 0.373, 0.322], [0.464, 0.235, 0.580, 0.324]],
            open: true,
            neck: [0.52, 0.46],
            parts: &[
                hinge([0.28, 0.05], [0.1, 0.08], [0.29, 0.14], ANTENNA),
                hinge([0.88, 0.72], [0.15, 0.13], [0.8, 0.5], 0.05),
            ],
        },
        Rig {
            eyes: [[0.369, 0.288, 0.479, 0.371], [0.555, 0.264, 0.656, 0.345]],
            open: true,
            neck: [0.45, 0.49],
            parts: &[
                prop([0.8, 0.11], [0.2, 0.13]),
                arm([0.89, 0.33], [0.15, 0.13], [0.7, 0.49], POINT),
                hinge([0.08, 0.16], [0.1, 0.07], [0.15, 0.25], ANTENNA),
            ],
        },
        Rig {
            eyes: [[0.421, 0.267, 0.547, 0.357], [0.642, 0.271, 0.760, 0.359]],
            open: true,
            neck: [0.45, 0.455],
            parts: &[
                hand([0.46, 0.54], [0.13, 0.08], write),
                hinge([0.19, 0.05], [0.12, 0.08], [0.23, 0.15], ANTENNA),
            ],
        },
        Rig {
            eyes: [[0.372, 0.231, 0.469, 0.320], [0.534, 0.213, 0.619, 0.300]],
            open: true,
            neck: [0.4, 0.435],
            parts: &[
                prop([0.86, 0.1], [0.18, 0.13]),
                arm([0.84, 0.3], [0.15, 0.08], [0.6, 0.45], POINT),
                hinge([0.11, 0.07], [0.09, 0.08], [0.16, 0.18], ANTENNA),
            ],
        },
        Rig {
            eyes: [[0.418, 0.210, 0.535, 0.269], [0.599, 0.191, 0.705, 0.244]],
            open: false,
            neck: [0.48, 0.42],
            parts: &[
                arm([0.09, 0.26], [0.14, 0.14], [0.28, 0.45], CHEER),
                arm([0.9, 0.23], [0.13, 0.14], [0.72, 0.45], -CHEER),
                hinge([0.19, 0.05], [0.09, 0.08], [0.23, 0.15], ANTENNA),
            ],
        },
        Rig {
            eyes: [[0.302, 0.245, 0.409, 0.328], [0.495, 0.276, 0.612, 0.351]],
            open: true,
            neck: [0.57, 0.467],
            parts: &[
                prop([0.19, 0.08], [0.15, 0.1]),
                hand([0.17, 0.25], [0.11, 0.07], tap),
                hinge([0.91, 0.11], [0.1, 0.08], [0.84, 0.21], ANTENNA),
            ],
        },
    ],
    [
        Rig {
            eyes: [[0.367, 0.252, 0.503, 0.369], [0.549, 0.260, 0.668, 0.369]],
            open: true,
            neck: [0.46, 0.49],
            parts: &[
                hand([0.5, 0.615], [0.1, 0.06], tap),
                hinge([0.09, 0.6], [0.14, 0.16], [0.22, 0.75], TAIL),
            ],
        },
        Rig {
            eyes: [[0.248, 0.258, 0.380, 0.367], [0.436, 0.252, 0.586, 0.367]],
            open: true,
            neck: [0.52, 0.487],
            parts: &[
                hinge([0.25, 0.92], [0.27, 0.12], [0.27, 0.6], 0.03),
                hinge([0.92, 0.6], [0.13, 0.17], [0.76, 0.75], TAIL),
            ],
        },
        Rig {
            // The hand hides the top of the second eye, so it was set by eye.
            eyes: [[0.449, 0.262, 0.600, 0.382], [0.670, 0.285, 0.774, 0.378]],
            open: true,
            neck: [0.46, 0.496],
            parts: &[hinge([0.07, 0.6], [0.13, 0.17], [0.25, 0.77], TAIL)],
        },
        Rig {
            eyes: [[0.227, 0.369, 0.390, 0.470], [0.466, 0.369, 0.629, 0.470]],
            open: true,
            neck: [0.43, 0.579],
            parts: &[
                prop([0.43, 0.1], [0.24, 0.1]),
                arm([0.89, 0.5], [0.14, 0.11], [0.65, 0.62], POINT),
                hinge([0.89, 0.74], [0.16, 0.1], [0.68, 0.82], TAIL),
            ],
        },
        Rig {
            eyes: [[0.196, 0.289, 0.333, 0.398], [0.393, 0.278, 0.555, 0.396]],
            open: true,
            neck: [0.47, 0.492],
            parts: &[
                hand([0.46, 0.6], [0.13, 0.09], write),
                hinge([0.91, 0.58], [0.12, 0.15], [0.72, 0.76], TAIL),
            ],
        },
        Rig {
            eyes: [[0.345, 0.254, 0.465, 0.367], [0.511, 0.229, 0.618, 0.335]],
            open: true,
            neck: [0.4, 0.493],
            parts: &[
                prop([0.86, 0.34], [0.19, 0.12]),
                arm([0.83, 0.55], [0.15, 0.07], [0.58, 0.57], POINT),
                hinge([0.08, 0.55], [0.12, 0.09], [0.26, 0.72], TAIL),
            ],
        },
        Rig {
            eyes: [[0.280, 0.213, 0.398, 0.320], [0.449, 0.229, 0.578, 0.345]],
            open: true,
            neck: [0.46, 0.483],
            parts: &[
                arm([0.1, 0.22], [0.14, 0.15], [0.28, 0.48], CHEER),
                arm([0.89, 0.29], [0.13, 0.14], [0.65, 0.52], -CHEER),
                hinge([0.87, 0.6], [0.14, 0.12], [0.62, 0.74], TAIL),
            ],
        },
        Rig {
            eyes: [[0.189, 0.287, 0.330, 0.388], [0.397, 0.313, 0.551, 0.418]],
            open: true,
            neck: [0.46, 0.519],
            parts: &[
                prop([0.58, 0.08], [0.16, 0.08]),
                hand([0.8, 0.3], [0.1, 0.06], tap),
                hinge([0.89, 0.65], [0.13, 0.12], [0.68, 0.78], TAIL),
            ],
        },
    ],
    [
        Rig {
            eyes: [[0.3181, 0.283, 0.483, 0.352], [0.556, 0.287, 0.692, 0.352]],
            open: false,
            neck: [0.5, 0.488],
            parts: &[hand([0.51, 0.605], [0.11, 0.06], tap)],
        },
        Rig {
            eyes: [[0.307, 0.285, 0.417, 0.369], [0.510, 0.281, 0.634, 0.367]],
            open: true,
            neck: [0.58, 0.486],
            parts: &[hinge([0.27, 0.8], [0.24, 0.12], [0.27, 0.5], 0.03)],
        },
        Rig {
            eyes: [[0.370, 0.246, 0.521, 0.344], [0.609, 0.261, 0.725, 0.340]],
            open: true,
            neck: [0.48, 0.479],
            parts: &[],
        },
        Rig {
            eyes: [[0.371, 0.376, 0.493, 0.453], [0.606, 0.381, 0.725, 0.455]],
            open: true,
            neck: [0.57, 0.569],
            parts: &[
                prop([0.58, 0.09], [0.22, 0.1]),
                arm([0.11, 0.48], [0.13, 0.11], [0.33, 0.61], -POINT),
            ],
        },
        Rig {
            eyes: [[0.337, 0.277, 0.510, 0.344], [0.582, 0.277, 0.724, 0.344]],
            open: false,
            neck: [0.45, 0.479],
            parts: &[hand([0.45, 0.56], [0.14, 0.09], write)],
        },
        Rig {
            eyes: [[0.354, 0.259, 0.455, 0.350], [0.537, 0.255, 0.626, 0.342]],
            open: true,
            neck: [0.4, 0.472],
            parts: &[
                prop([0.85, 0.17], [0.18, 0.12]),
                arm([0.82, 0.39], [0.15, 0.07], [0.6, 0.53], POINT),
            ],
        },
        Rig {
            eyes: [[0.310, 0.248, 0.453, 0.3181], [0.518, 0.257, 0.661, 0.324]],
            open: false,
            neck: [0.48, 0.468],
            parts: &[
                arm([0.09, 0.33], [0.14, 0.12], [0.31, 0.53], CHEER),
                arm([0.9, 0.33], [0.13, 0.12], [0.67, 0.53], -CHEER),
            ],
        },
        Rig {
            eyes: [[0.285, 0.261, 0.410, 0.365], [0.514, 0.259, 0.642, 0.344]],
            open: true,
            neck: [0.52, 0.479],
            parts: &[
                prop([0.15, 0.11], [0.12, 0.08]),
                hand([0.14, 0.28], [0.1, 0.07], tap),
            ],
        },
    ],
];

/// The eyes of each shell's cut out head. The script misses Sol's first one,
/// so that was set by eye.
const HEADS: [Eyes; 3] = [
    [[0.458, 0.562, 0.594, 0.760], [0.708, 0.573, 0.844, 0.760]],
    [[0.417, 0.521, 0.625, 0.750], [0.698, 0.542, 0.875, 0.750]],
    [[0.165, 0.585, 0.295, 0.760], [0.417, 0.573, 0.562, 0.760]],
];

/// Evenly spaced lines of the grid, besides those that frame the eyes.
const COLUMNS: usize = 18;
const ROWS: usize = 24;
/// Room around an eye that takes up its movement, as a share of its size.
const EYE_ROOM: Vec2 = vec2(0.2, 0.3);
/// Lines closer together than this become one.
const SAME: f32 = 0.004;

/// Seconds of a breath, and how far the body rises with one, as a share of
/// the robot's height.
const BREATH: f32 = 3.2;
const RISE: f32 = 0.01;
/// How far the head tilts, radians, and nods, as a share of the height.
const TILT: f32 = 0.036;
const NOD: f32 = 0.006;
/// Share of the picture's height over which the neck bends.
const NECK: f32 = 0.05;
/// Where the legs begin: below this nothing breathes.
const HIPS: f32 = 0.8;
/// How far a robot is squashed when it lands in a pose.
const SQUASH: f32 = 0.09;
/// Seconds a landing takes to settle.
pub const LANDING: f32 = 0.55;

/// From 0 to 1 with a soft start and end.
fn smooth(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}
/// A steady number from 0 to 1 for a step of a sequence.
fn chance(step: f32) -> f32 {
    ((step * 12.9898).sin() * 43_758.547).rem_euclid(1.)
}

/// Seconds between blinks on average, how long one takes, and how much later
/// the second of a double blink follows.
const BLINK_EVERY: f32 = 3.9;
const BLINK: f32 = 0.17;
const AGAIN: f32 = 0.27;
/// Seconds into a turn of the clock at which its blink begins.
fn blink_at(turn: f32) -> f32 {
    chance(turn) * (BLINK_EVERY - AGAIN - BLINK)
}
/// Seconds until the eyes next begin to close, or 0 while they move.
pub fn until_blink(t: f32) -> f32 {
    let turn = (t / BLINK_EVERY).floor();
    let since = t - turn * BLINK_EVERY - blink_at(turn);
    if since < 0. {
        -since
    } else if since < AGAIN + BLINK {
        0.
    } else {
        BLINK_EVERY + blink_at(turn + 1.) - blink_at(turn) - since
    }
}
/// How far closed the eyes are, from 0 to 1.
pub fn blink(t: f32) -> f32 {
    let turn = (t / BLINK_EVERY).floor();
    let since = t - turn * BLINK_EVERY - blink_at(turn);
    let shut = |x: f32| (1. - (x / BLINK * 2. - 1.).abs()).clamp(0., 1.);
    let second = if turn.rem_euclid(3.) == 0. {
        shut(since - AGAIN)
    } else {
        0.
    };
    smooth(shut(since).max(second) * 1.4)
}
/// Where the eyes look, from -1 to 1: along lines while reading, otherwise
/// at one thing after another.
fn gaze(t: f32, reads: bool) -> f32 {
    /// Seconds a line takes, and a look at something.
    const LINE: f32 = 1.5;
    const LOOK: f32 = 1.9;
    if reads {
        let x = (t / LINE).fract();
        let along = if x < 0.85 { x / 0.85 } else { (1. - x) / 0.15 };
        return along * 2. - 1.;
    }
    let step = (t / LOOK).floor();
    let to = |step: f32| {
        let v = chance(step + 7.) * 2. - 1.;
        if v.abs() < 0.35 { 0. } else { v }
    };
    let moved = smooth((t / LOOK).fract() * LOOK / 0.14);
    egui::lerp(to(step - 1.)..=to(step), moved)
}

/// A pose bent for one moment.
pub struct Bent {
    rig: &'static Rig,
    size: Vec2,
    life: Life,
    clock: f32,
    shut: f32,
    look: f32,
}
impl Bent {
    /// `size` is the size the picture is drawn at.
    pub fn new(shell: usize, pose: Pose, size: Vec2, life: Life) -> Option<Self> {
        let rig = &RIGS[shell][Pose::ALL.iter().position(|p| *p == pose)?];
        let clock = life.clock?;
        let reads = life.busy && matches!(pose, Pose::Type | Pose::Read | Pose::Check);
        Some(Self {
            rig,
            size,
            life,
            clock,
            shut: if rig.open { blink(clock) } else { 0. },
            look: if rig.open { gaze(clock, reads) } else { 0. },
        })
    }
    /// The lines of the grid: evenly spaced ones and those around the eyes.
    pub fn lines(&self) -> (Vec<f32>, Vec<f32>) {
        lines(&self.rig.eyes, COLUMNS, ROWS)
    }
    /// Where a place of the picture goes, in points from its corner.
    pub fn place(&self, u: f32, v: f32) -> Pos2 {
        let at = squeezed(&self.rig.eyes, pos2(u, v), self.shut, self.look).to_vec2() * self.size;
        let mut to = at;
        let t = self.clock;
        for part in self.rig.parts {
            if part.work && !self.life.busy {
                continue;
            }
            let away = (pos2(u, v) - pos2(part.at[0], part.at[1])) / Vec2::from(part.reach);
            let share = smooth((1. - away.length()) / 0.5);
            if share > 0. {
                let beat = (part.beat)(t) * share;
                let pivot = Vec2::from(part.pivot) * self.size;
                to += turned(at - pivot, part.turn * beat) - (at - pivot);
                to.y -= part.lift * beat * self.size.y;
            }
        }
        // The head turns on its neck, and the body rises with each breath.
        let neck = Vec2::from(self.rig.neck) * self.size;
        let head = smooth((self.rig.neck[1] - v) / NECK + 0.5);
        let pace = if self.life.busy { 1.5 } else { 1. };
        let tilt = (t * 0.9 * pace).sin() * 0.7 + (t * 1.7 * pace).sin() * 0.3;
        to += (turned(at - neck, TILT * tilt) - (at - neck)) * head;
        let nod = (t * 2.3 * pace).sin() * NOD * head;
        let breath = (t * TAU / BREATH * pace).sin() * RISE;
        to.y -= (breath * smooth((HIPS - v) / 0.4) + nod) * self.size.y;
        if let Some(landed) = self.life.landed {
            let squash = SQUASH * (-landed * 9.).exp() * (landed * 20.).cos();
            let feet = vec2(self.size.x / 2., self.size.y);
            to = feet + (to - feet) * vec2(1. + squash, 1. - squash);
        }
        to.to_pos2()
    }
}
/// Evenly spaced lines, with those that frame the eyes among them.
fn lines(eyes: &Eyes, columns: usize, rows: usize) -> (Vec<f32>, Vec<f32>) {
    let even = |n: usize| (0..=n).map(|i| i as f32 / n as f32).collect::<Vec<_>>();
    let (mut xs, mut ys) = (even(columns), even(rows));
    for [left, top, right, bottom] in *eyes {
        let room = vec2(right - left, bottom - top) * EYE_ROOM;
        xs.extend([left - room.x, left, right, right + room.x]);
        let middle = (top + bottom) / 2.;
        ys.extend([top - room.y, top, middle, bottom, bottom + room.y]);
    }
    for lines in [&mut xs, &mut ys] {
        lines.sort_by(f32::total_cmp);
        // The picture's own edges stay.
        lines.dedup_by(|b, a| *b - *a < SAME && *b < 1.);
    }
    (xs, ys)
}
/// A blink squeezes the rows of an eye together, and a look moves them.
fn squeezed(eyes: &Eyes, at: Pos2, shut: f32, look: f32) -> Pos2 {
    /// How far the eyes close, and move to a side as a share of an eye.
    const CLOSED: f32 = 0.9;
    const ASIDE: f32 = 0.11;
    let mut to = at;
    for [left, top, right, bottom] in *eyes {
        let size = vec2(right - left, bottom - top);
        let room = size * EYE_ROOM;
        // Full inside the eye, and none where its room ends.
        let share = |x: f32, from: f32, until: f32, room: f32| {
            (1. - (from - x).max(x - until).max(0.) / room).clamp(0., 1.)
        };
        let across = share(at.x, left, right, room.x);
        let down = share(at.y, top, bottom, room.y);
        let middle = (top + bottom) / 2.;
        let near = at.y.clamp(top, bottom);
        to.y += (middle - near) * CLOSED * shut * across * down;
        to.x += look * ASIDE * size.x * across * down;
    }
    to
}
/// The grid of a cut out head whose eyes are `shut` so far.
pub fn head(shell: usize, shut: f32) -> Grid {
    let eyes = &HEADS[shell.min(HEADS.len() - 1)];
    let (xs, ys) = lines(eyes, 1, 1);
    Grid::new(&xs, &ys, |u, v| squeezed(eyes, pos2(u, v), shut, 0.))
}
fn turned(v: Vec2, angle: f32) -> Vec2 {
    egui::emath::Rot2::from_angle(angle) * v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bends that fold the paper over itself would show as torn ink.
    #[test]
    fn no_pose_folds_over_itself() {
        let size = vec2(300., 490.);
        let mut torn = std::collections::BTreeSet::new();
        for shell in 0..RIGS.len() {
            for pose in Pose::ALL {
                for step in 0..240 {
                    let life = Life {
                        clock: Some(step as f32 * 0.043),
                        busy: true,
                        landed: None,
                    };
                    let bent = Bent::new(shell, pose, size, life).unwrap();
                    let (xs, ys) = bent.lines();
                    for y in ys.windows(2) {
                        for x in xs.windows(2) {
                            let a = bent.place(x[0], y[0]);
                            let (b, c) = (bent.place(x[1], y[0]), bent.place(x[0], y[1]));
                            let area = (b - a).x * (c - a).y - (b - a).y * (c - a).x;
                            if area <= 0. {
                                torn.insert(format!("{shell} {pose:?} {:.2} {:.2}", x[0], y[0]));
                            }
                        }
                    }
                }
            }
        }
        assert!(torn.is_empty(), "{torn:?}");
    }
    #[test]
    fn eyes_blink_now_and_then() {
        let shut = (0..6000).filter(|i| blink(*i as f32 * 0.01) > 0.5).count();
        assert!((60..600).contains(&shut), "{shut} of 6000");
    }
}
