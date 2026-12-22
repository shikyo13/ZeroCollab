//! Comic poses for each robot shell, drawn at any size and recoloured with
//! the agent's finish. Art decodes off the UI thread and uploads as it lands.
#![allow(dead_code, reason = "The pages adopt these pieces after 1.0 ships")]
use super::{
    crew::Look,
    design::{Tiles, split_pixel},
    *,
};
use egui::{Painter, Pos2, Rect, TextureHandle, pos2, vec2};
use std::sync::mpsc;

/// What a robot is doing in a comic panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pose {
    /// Writing code or a document.
    Type,
    /// Reading a brief, a log or a source.
    Read,
    /// Searching or watching for something.
    Look,
    /// A finding or a plan.
    Idea,
    /// Reviewing or checking work.
    Check,
    /// Handing work to another agent.
    Toss,
    /// Finished.
    Cheer,
    /// Blocked or asking a question.
    Puzzled,
}
impl Pose {
    pub const ALL: [Pose; 8] = [
        Pose::Type,
        Pose::Read,
        Pose::Look,
        Pose::Idea,
        Pose::Check,
        Pose::Toss,
        Pose::Cheer,
        Pose::Puzzled,
    ];
}
/// Height of the robot itself, feet to antenna, in the art. Props drawn
/// above it (a lightbulb, a question mark) extend past this.
const ROBOT_PX: f32 = 480.;
/// The shell's own colour is the most common strong hue in a pose; pixels
/// within this many degrees of it take the finish, everything else (props,
/// eyes in another colour) keeps its printed colour.
const SHELL_HUE_RANGE: f32 = 30.;
/// Saturation a pixel needs to count towards finding the shell's hue.
const STRONG: f32 = 0.35;
/// Art per shell (Scout, Lynx, Sol), in the order of `Pose::ALL`.
const ART: [[&[u8]; 8]; 3] = [
    [
        include_bytes!("poses/scout-type.webp"),
        include_bytes!("poses/scout-read.webp"),
        include_bytes!("poses/scout-look.webp"),
        include_bytes!("poses/scout-idea.webp"),
        include_bytes!("poses/scout-check.webp"),
        include_bytes!("poses/scout-toss.webp"),
        include_bytes!("poses/scout-cheer.webp"),
        include_bytes!("poses/scout-puzzled.webp"),
    ],
    [
        include_bytes!("poses/lynx-type.webp"),
        include_bytes!("poses/lynx-read.webp"),
        include_bytes!("poses/lynx-look.webp"),
        include_bytes!("poses/lynx-idea.webp"),
        include_bytes!("poses/lynx-check.webp"),
        include_bytes!("poses/lynx-toss.webp"),
        include_bytes!("poses/lynx-cheer.webp"),
        include_bytes!("poses/lynx-puzzled.webp"),
    ],
    [
        include_bytes!("poses/sol-type.webp"),
        include_bytes!("poses/sol-read.webp"),
        include_bytes!("poses/sol-look.webp"),
        include_bytes!("poses/sol-idea.webp"),
        include_bytes!("poses/sol-check.webp"),
        include_bytes!("poses/sol-toss.webp"),
        include_bytes!("poses/sol-cheer.webp"),
        include_bytes!("poses/sol-puzzled.webp"),
    ],
];
pub const COUNT: usize = 24;
/// Each shell's head on a square, for faces beside names and on cards.
const HEADS: [&[u8]; 3] = [
    include_bytes!("poses/scout-head.webp"),
    include_bytes!("poses/lynx-head.webp"),
    include_bytes!("poses/sol-head.webp"),
];
/// The heads side by side, in the layers `Tiles` draws a finish with.
fn heads() -> Option<egui::ColorImage> {
    let all: Vec<_> = HEADS.iter().map(|art| layers(art)).collect::<Option<_>>()?;
    let [side, rows] = all[0].size;
    let row = |y: usize| {
        let of = move |im: &egui::ColorImage| im.pixels[y * side..(y + 1) * side].to_vec();
        all.iter().flat_map(of)
    };
    let pixels = (0..rows).flat_map(row).collect();
    Some(egui::ColorImage::new([side * HEADS.len(), rows], pixels))
}

fn hue(c: C) -> Option<(f32, f32)> {
    let [r, g, b, _] = c.to_array().map(f32::from);
    let hi = r.max(g).max(b);
    let lo = r.min(g).min(b);
    if hi <= 0. || hi == lo {
        return None;
    }
    let d = hi - lo;
    let h = if hi == r {
        (g - b) / d
    } else if hi == g {
        2. + (b - r) / d
    } else {
        4. + (r - g) / d
    };
    Some(((h * 60.).rem_euclid(360.), d / hi))
}
/// The pose stacked three times: as printed, then the unpainted light, then
/// the shell's paint as additive coverage for a finish to tint.
fn layers(art: &[u8]) -> Option<egui::ColorImage> {
    let im = image::load_from_memory_with_format(art, image::ImageFormat::WebP).ok()?;
    let size = [im.width() as usize, im.height() as usize];
    let printed = egui::ColorImage::from_rgba_unmultiplied(size, im.into_rgba8().as_raw());
    let mut votes = [0f32; 36];
    for &c in &printed.pixels {
        if let Some((h, s)) = hue(c)
            && s >= STRONG
        {
            votes[(h / 10.) as usize % 36] += s * f32::from(c.a());
        }
    }
    let peak = (0..36).max_by(|a, b| votes[*a].total_cmp(&votes[*b]))? as f32 * 10. + 5.;
    let n = printed.pixels.len();
    let mut out = printed.clone();
    out.pixels.reserve_exact(2 * n);
    let split: Vec<(C, C)> = printed
        .pixels
        .iter()
        .map(|&c| match hue(c) {
            Some((h, _))
                if ((h - peak + 540.).rem_euclid(360.) - 180.).abs() <= SHELL_HUE_RANGE =>
            {
                split_pixel(c)
            }
            _ => (c, C::TRANSPARENT),
        })
        .collect();
    out.pixels.extend(split.iter().map(|s| s.0));
    out.pixels.extend(split.iter().map(|s| s.1));
    out.size[1] *= 3;
    out.source_size.y = out.size[1] as f32;
    Some(out)
}
/// The picture at half the size, each pixel the mean of the four it covers.
fn halved(im: &egui::ColorImage) -> egui::ColorImage {
    let [w, h] = im.size.map(|side| side / 2);
    let mean = |i: usize| {
        let (x, y) = (i % w * 2, i / w * 2);
        let four = [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)];
        let four = four.map(|(x, y)| im.pixels[y * im.size[0] + x].to_array());
        let of = |k: usize| (four.iter().map(|c| u32::from(c[k])).sum::<u32>() / 4) as u8;
        C::from_rgba_premultiplied(of(0), of(1), of(2), of(3))
    };
    egui::ColorImage::new([w, h], (0..w * h).map(mean).collect())
}

pub struct Poses {
    art: Vec<Option<TextureHandle>>,
    heads: Option<[TextureHandle; 2]>,
    pending: Option<mpsc::Receiver<(usize, egui::ColorImage)>>,
}
impl Poses {
    pub fn new() -> Self {
        Self {
            art: vec![None; COUNT],
            heads: None,
            pending: None,
        }
    }
    /// Starts decoding on first use and uploads whatever has arrived since.
    pub fn prepare(&mut self, ctx: &egui::Context) {
        if self.pending.is_none() && self.art.iter().all(Option::is_none) {
            let (out, rx) = mpsc::channel();
            self.pending = Some(rx);
            let cx = ctx.clone();
            let _ = std::thread::Builder::new()
                .name("comic-poses".into())
                .spawn(move || {
                    let poses = ART.iter().flatten().map(|art| layers(art));
                    // The heads come first: every page shows them.
                    let all = std::iter::once(heads()).chain(poses);
                    for (i, image) in all.enumerate() {
                        let Some(image) = image else { continue };
                        if out.send((i, image)).is_err() {
                            return;
                        }
                        cx.request_repaint();
                    }
                });
        }
        if let Some(rx) = &self.pending {
            loop {
                match rx.try_recv() {
                    Ok((i, image)) => {
                        let load = |image| {
                            let options = egui::TextureOptions::LINEAR;
                            ctx.load_texture("Comic pose", image, options)
                        };
                        match i.checked_sub(1) {
                            Some(pose) => self.art[pose] = Some(load(image)),
                            None => {
                                let half = halved(&image);
                                self.heads = Some([load(image), load(half)]);
                            }
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.pending = None;
                        break;
                    }
                }
            }
        }
    }
    /// The drawn heads, once they are decoded.
    pub fn faces(&self, looks: [Look; 3]) -> Option<Tiles> {
        let [large, half] = self.heads.as_ref()?;
        Some(Tiles {
            texture: large.id(),
            half: Some(half.id()),
            full: true,
            looks,
        })
    }
    pub fn ready(&self) -> usize {
        self.art.iter().flatten().count()
    }
    /// Draws a robot standing on `feet`, `height` points tall from feet to
    /// antenna, facing the other way when `flip`. Returns where it was drawn.
    pub fn draw(
        &self,
        g: &Painter,
        pose: Pose,
        look: Look,
        feet: Pos2,
        height: f32,
        flip: bool,
    ) -> Option<Rect> {
        let shell = usize::from(look.shape()).min(2);
        let index = shell * Pose::ALL.len() + Pose::ALL.iter().position(|p| *p == pose)?;
        let tex = self.art.get(index)?.as_ref()?;
        let [w, h] = tex.size().map(|v| v as f32);
        let size = vec2(w, h / 3.) * (height / ROBOT_PX);
        let at = Rect::from_min_size(feet - vec2(size.x / 2., size.y), size);
        let (left, right) = if flip { (1., 0.) } else { (0., 1.) };
        let band =
            |row: f32| Rect::from_min_max(pos2(left, row / 3.), pos2(right, (row + 1.) / 3.));
        if let Some(finish) = look.pigment() {
            g.image(tex.id(), at, band(1.), C::WHITE);
            g.image(tex.id(), at, band(2.), finish);
        } else {
            g.image(tex.id(), at, band(0.), C::WHITE);
        }
        Some(at)
    }
}
