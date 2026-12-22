//! The comic's pages turn like paper. The page that leaves is kept as it was
//! drawn, cut into upright strips and bent about the book's spine, over the
//! page that comes. Going back turns the page the other way.
use super::{
    comic::Palette,
    motion,
    turning::{flat, trim},
    *,
};
use egui::{Context, Mesh, Rect, epaint::ClippedShape, layers::ShapeIdx, pos2, vec2};
use std::f32::consts::FRAC_PI_2;

/// Seconds a page takes to turn.
const TURN: f32 = 0.55;
/// Width of the strips a page is cut into, points.
const STRIP: f32 = 44.;
/// Distance of the eye from the page, points.
const EYE: f32 = 5200.;
/// How far the free edge bends ahead of the rest, radians.
const BEND: f32 = 1.1;
/// Share of the light a page loses when it stands on its spine.
const DARK: f32 = 0.45;
/// Width of the shadow in front of the free edge, and its strength.
const SHADOW: f32 = 90.;
const SHADE: u8 = 95;

#[derive(Default)]
pub struct PageTurn {
    /// The page last drawn, as its place in the book.
    page: Option<usize>,
    /// What was drawn when the mouse went down: a press can leave the page.
    kept: Vec<ClippedShape>,
    turn: Option<Turn>,
}
struct Turn {
    leaves: Vec<Mesh>,
    /// Going back, the page that comes is what turns.
    comes: Option<Vec<Mesh>>,
    back: bool,
    sheet: Rect,
    since: f64,
    letters: [usize; 2],
}
/// Size of the picture all letters are drawn from. It grows as letters are
/// added, which moves every letter in it.
fn letters(ctx: &Context) -> [usize; 2] {
    ctx.fonts(|f| f.font_image_size())
}

impl PageTurn {
    /// Call once the page is drawn. `from` is where its drawing starts on the
    /// background, `sheet` is its paper and `place` its place in the book.
    pub fn show(
        &mut self,
        ctx: &Context,
        from: ShapeIdx,
        sheet: Rect,
        place: usize,
        c: Option<&Palette>,
    ) {
        let left = self.page.replace(place).filter(|old| *old != place);
        let Some(c) = c.filter(|_| motion::on(ctx)) else {
            self.kept.clear();
            self.turn = None;
            return;
        };
        let now = ctx.input(|i| i.time);
        if let Some(old) = left {
            // A page left without a press has no drawing to turn.
            self.turn = (!self.kept.is_empty()).then(|| Turn {
                leaves: strips(flat(ctx, std::mem::take(&mut self.kept), sheet), sheet),
                comes: None,
                back: place < old,
                sheet,
                since: now,
                letters: letters(ctx),
            });
        } else if ctx.input(|i| i.pointer.any_down()) {
            self.kept = drawn(ctx, from);
        } else {
            self.kept.clear();
        }
        let Some(turn) = &mut self.turn else { return };
        let done = (now - turn.since) as f32 / TURN;
        if done >= 1. || turn.sheet != sheet || turn.letters != letters(ctx) {
            self.turn = None;
            return;
        }
        ctx.request_repaint();
        turn.paint(ctx, from, done, now, c);
    }
}
impl Turn {
    fn paint(&mut self, ctx: &Context, from: ShapeIdx, done: f32, now: f64, c: &Palette) {
        let g = ctx.layer_painter(egui::LayerId::background());
        if !self.back {
            for mesh in bent(&self.leaves, self.sheet, done, &g, c) {
                g.add(mesh);
            }
            return;
        }
        // The page that comes has settled its layout by its second frame.
        let comes = match &self.comes {
            None if self.since == now => None,
            None => {
                let page = flat(ctx, drawn(ctx, from), self.sheet);
                self.since = now;
                self.comes = Some(strips(page, self.sheet));
                self.comes.as_ref()
            }
            comes => comes.as_ref(),
        };
        g.extend(self.leaves.iter().map(|m| egui::Shape::mesh(m.clone())));
        if let Some(page) = comes {
            let done = ((now - self.since) as f32 / TURN).min(1.);
            for mesh in bent(page, self.sheet, 1. - done, &g, c) {
                g.add(mesh);
            }
        }
    }
}

/// Everything on the background since `from`, as the look shows it.
fn drawn(ctx: &Context, from: ShapeIdx) -> Vec<ClippedShape> {
    let mut shapes: Vec<_> = ctx.graphics(|l| {
        l.get(egui::LayerId::background())
            .map(|list| list.all_entries().skip(from.0).cloned().collect())
            .unwrap_or_default()
    });
    looks::dress(ctx, &mut shapes);
    shapes
}
/// Cuts triangles that are wider than a strip, so they can bend.
fn strips(page: Vec<Mesh>, sheet: Rect) -> Vec<Mesh> {
    let cut = |mesh: Mesh| {
        let mut out = Mesh::with_texture(mesh.texture_id);
        for t in mesh.indices.as_chunks::<3>().0 {
            let corners = [0, 1, 2].map(|i| mesh.vertices[t[i] as usize]);
            let strip = |x: f32| ((x - sheet.left()) / STRIP).floor();
            let xs = corners.map(|v| v.pos.x);
            let first = strip(xs.iter().copied().fold(f32::INFINITY, f32::min));
            let last = strip(xs.iter().copied().fold(f32::NEG_INFINITY, f32::max));
            let mut at = first;
            while at <= last {
                let left = sheet.left() + at * STRIP;
                let mut part = corners.to_vec();
                if first < last {
                    part = trim(&part, |v| v.pos.x - left);
                    part = trim(&part, |v| left + STRIP - v.pos.x);
                }
                let base = out.vertices.len() as u32;
                out.vertices.extend(&part);
                for i in 2..part.len() as u32 {
                    out.add_triangle(base, base + i - 1, base + i);
                }
                at += 1.;
            }
        }
        out
    };
    page.into_iter().map(cut).collect()
}
/// The page `done` of the way over, from flat to standing on its spine.
/// Also lays its shadow on the page beneath.
fn bent(
    page: &[Mesh],
    sheet: Rect,
    done: f32,
    g: &egui::Painter,
    c: &Palette,
) -> impl Iterator<Item = Mesh> {
    let spine = FRAC_PI_2 * done * done * (3. - 2. * done);
    let bend = (FRAC_PI_2 - spine)
        .min(BEND * (done * 4.).min(1.))
        .max(0.001);
    let width = sheet.width();
    let middle = sheet.center();
    let place = move |x: f32, y: f32| {
        let angle = spine + bend * (x - sheet.left()) / width;
        let along = width / bend * (angle.sin() - spine.sin());
        let up = width / bend * (spine.cos() - angle.cos());
        let near = EYE / (EYE - up);
        let to = vec2(sheet.left() + along - middle.x, y - middle.y) * near;
        (middle + to, 1. - DARK * angle.sin().powi(2))
    };
    let edge = place(sheet.right(), middle.y).0.x;
    let shade = design::rect(edge, sheet.top(), SHADOW, sheet.height()).intersect(sheet);
    if shade.is_positive() {
        let dark = design::alpha(c.ink, (f32::from(SHADE) * (1. - done)) as u8);
        g.add(console::across(shade, dark, C::TRANSPARENT));
    }
    page.iter().map(move |mesh| {
        let mut mesh = mesh.clone();
        for v in &mut mesh.vertices {
            let (pos, light) = place(v.pos.x, v.pos.y);
            v.pos = pos2(pos.x, pos.y);
            let [r, g, b, a] = v.color.to_array();
            let dim = |v: u8| (f32::from(v) * light) as u8;
            v.color = C::from_rgba_premultiplied(dim(r), dim(g), dim(b), a);
        }
        mesh
    })
}
