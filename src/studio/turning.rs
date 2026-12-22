//! Turns whatever a card draws about its upright axis, as if it were printed
//! on board: the drawing is cut into triangles and those are rotated.
use super::*;
use egui::{
    Mesh, Rect, Shape, Ui,
    epaint::{ClippedShape, Primitive, Vertex},
    layers::ShapeIdx,
    pos2,
};

/// Distance of the eye from the card, points. Smaller is more dramatic.
const EYE: f32 = 1400.;
/// Below this much turn the drawing is left as it is.
const FLAT: f32 = 0.002;

/// Draws on `ui` with everything turned by `angle` radians about the middle
/// of `r`. The drawing may not hold widgets that a look restyles afterwards.
pub fn turned<T>(ui: &mut Ui, r: Rect, angle: f32, draw: impl FnOnce(&mut Ui) -> T) -> T {
    if angle.sin().abs() < FLAT {
        return draw(ui);
    }
    let ctx = ui.ctx().clone();
    let layer = ui.layer_id();
    let first = ctx.graphics_mut(|g| g.entry(layer).next_idx());
    let out = draw(ui);
    let shapes = ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        let mut taken = Vec::with_capacity(list.next_idx().0 - first.0);
        for i in first.0..list.next_idx().0 {
            list.mutate_shape(ShapeIdx(i), |s| {
                let nothing = ClippedShape {
                    clip_rect: s.clip_rect,
                    shape: Shape::Noop,
                };
                taken.push(std::mem::replace(s, nothing));
            });
        }
        taken
    });
    for mut mesh in flat(&ctx, shapes, Rect::EVERYTHING) {
        for v in &mut mesh.vertices {
            let across = v.pos.x - r.center().x;
            let near = EYE / (EYE + across * angle.sin());
            v.pos = pos2(
                r.center().x + across * angle.cos() * near,
                r.center().y + (v.pos.y - r.center().y) * near,
            );
        }
        ui.painter().add(Shape::mesh(mesh));
    }
    out
}

/// The drawing as triangles, without what its clipping or `area` hides.
pub fn flat(ctx: &egui::Context, shapes: Vec<ClippedShape>, area: Rect) -> Vec<Mesh> {
    let density = ctx.pixels_per_point();
    let parts = ctx.tessellate(shapes, density).into_iter();
    parts
        .filter_map(|part| match part.primitive {
            Primitive::Mesh(mesh) => Some(cut(mesh, part.clip_rect.intersect(area))),
            Primitive::Callback(_) => None,
        })
        .filter(|mesh| !mesh.is_empty())
        .collect()
}

/// The part of `mesh` inside `clip`. A turned card cannot be clipped by an
/// upright rectangle, so it is cut before it turns.
fn cut(mesh: Mesh, clip: Rect) -> Mesh {
    if clip.contains_rect(mesh.calc_bounds()) {
        return mesh;
    }
    let mut out = Mesh::with_texture(mesh.texture_id);
    for t in mesh.indices.as_chunks::<3>().0 {
        let mut shape: Vec<Vertex> = t.iter().map(|i| mesh.vertices[*i as usize]).collect();
        // How far a point is inside each of the four edges.
        let edges: [fn(&Vertex, Rect) -> f32; 4] = [
            |v, r| v.pos.x - r.left(),
            |v, r| r.right() - v.pos.x,
            |v, r| v.pos.y - r.top(),
            |v, r| r.bottom() - v.pos.y,
        ];
        for inside in edges {
            shape = trim(&shape, |v| inside(v, clip));
        }
        let base = out.vertices.len() as u32;
        out.vertices.extend(&shape);
        for i in 2..shape.len() as u32 {
            out.add_triangle(base, base + i - 1, base + i);
        }
    }
    out
}
/// The part of a convex shape where `inside` is not negative.
pub fn trim(shape: &[Vertex], inside: impl Fn(&Vertex) -> f32) -> Vec<Vertex> {
    let mut kept = Vec::with_capacity(shape.len() + 1);
    for (i, b) in shape.iter().enumerate() {
        let a = &shape[(i + shape.len() - 1) % shape.len()];
        let (from, to) = (inside(a), inside(b));
        if (from < 0.) != (to < 0.) {
            let t = from / (from - to);
            kept.push(Vertex {
                pos: a.pos.lerp(b.pos, t),
                uv: a.uv.lerp(b.uv, t),
                color: a.color.lerp_to_gamma(b.color, t),
            });
        }
        if to >= 0. {
            kept.push(*b);
        }
    }
    kept
}
