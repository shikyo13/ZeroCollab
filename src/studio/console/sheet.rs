//! The console's materials: pictures of every key, panel and dial in both
//! finishes, made by `art/materials.py`, and how they are stretched and placed.
use super::*;

/// One part of the sheet, in points.
pub struct Part {
    /// Top left of its cell.
    at: Pos2,
    face: Vec2,
    /// Space around the face for its shadow or glow.
    room: f32,
    /// Border that keeps its shape when the part is stretched.
    edge: f32,
}
const fn part(at: (f32, f32), face: (f32, f32), room: f32, edge: f32) -> Part {
    Part {
        at: pos2(at.0, at.1),
        face: vec2(face.0, face.1),
        room,
        edge,
    }
}
pub const MODULE: Part = part((0., 0.), (72., 120.), 20., 8.);
pub const KEY: Part = part((112., 0.), (48., 44.), 20., 8.);
pub const KEY_HOVER: Part = part((200., 0.), (48., 44.), 20., 8.);
pub const KEY_DOWN: Part = part((288., 0.), (48., 44.), 20., 8.);
pub const MAIN: Part = part((376., 0.), (48., 44.), 20., 8.);
pub const MAIN_HOVER: Part = part((0., 160.), (48., 44.), 20., 8.);
pub const DISPLAY: Part = part((88., 160.), (72., 72.), 4., 12.);
pub const BAY: Part = part((168., 160.), (72., 72.), 4., 10.);
pub const CARTRIDGE: Part = part((248., 160.), (64., 64.), 12., 8.);
pub const CARTRIDGE_HOVER: Part = part((336., 160.), (64., 64.), 16., 8.);
pub const TAPE: Part = part((432., 160.), (48., 28.), 4., 4.);
pub const SLOT: Part = part((0., 256.), (40., 16.), 4., 8.);
pub const EYE: Part = part((48., 256.), (152., 152.), 4., 0.);
pub const KNOB: Part = part((208., 256.), (64., 64.), 12., 0.);
pub const LEVER: Part = part((296., 256.), (24., 48.), 4., 0.);
pub const THUMB: Part = part((328., 256.), (20., 24.), 4., 0.);
pub const RIVET: Part = part((356., 256.), (12., 12.), 4., 0.);
pub const DISH: Part = part((376., 256.), (28., 28.), 4., 0.);
/// Size of the whole sheet in points.
const SHEET: Vec2 = vec2(512., 416.);
/// Width of one stroke and its gap in the brushed grain, in points.
const GRAIN: f32 = 3.;
/// Opacity of the light stroke and of the darker rest, out of 255.
const GRAIN_LIGHT: u8 = 11;
const GRAIN_DARK: u8 = 8;

/// The materials of one finish, at the display's pixel density.
#[derive(Clone, Copy)]
pub struct Kit {
    sheet: TextureId,
    grain: TextureId,
    jog: TextureId,
    density: f32,
}
impl Kit {
    fn snap(&self, v: f32) -> f32 {
        (v * self.density).round() / self.density
    }
    /// The part around the face `r`: corners keep their size, edges and
    /// middle stretch.
    pub fn stretch(&self, part: &Part, r: Rect) -> Shape {
        let edge = part.edge.min(r.width() / 2.).min(r.height() / 2.);
        let across = |min: f32, max: f32| {
            let (min, max) = (self.snap(min), self.snap(max));
            [min - part.room, min + edge, max - edge, max + part.room]
        };
        let source = |at: f32, size: f32, sheet: f32| {
            let face = at + part.room;
            [at, face + edge, face + size - edge, face + size + part.room].map(|v| v / sheet)
        };
        let xs = across(r.left(), r.right());
        let ys = across(r.top(), r.bottom());
        let us = source(part.at.x, part.face.x, SHEET.x);
        let vs = source(part.at.y, part.face.y, SHEET.y);
        let mut mesh = Mesh::with_texture(self.sheet);
        for (y, v) in ys.into_iter().zip(vs) {
            for (x, u) in xs.into_iter().zip(us) {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: pos2(x, y),
                    uv: pos2(u, v),
                    color: C::WHITE,
                });
            }
        }
        for y in 0..3u32 {
            for x in 0..3u32 {
                let a = y * 4 + x;
                mesh.add_triangle(a, a + 1, a + 5);
                mesh.add_triangle(a, a + 5, a + 4);
            }
        }
        mesh.into()
    }
    /// The whole part scaled so that its face fills `r`.
    pub fn place(&self, part: &Part, r: Rect) -> Shape {
        let to = r.expand2(part.room * r.size() / part.face);
        let cell = Rect::from_min_size(part.at, part.face + Vec2::splat(part.room * 2.));
        let uv = Rect::from_min_max(
            (cell.min.to_vec2() / SHEET).to_pos2(),
            (cell.max.to_vec2() / SHEET).to_pos2(),
        );
        Shape::image(self.sheet, to, uv, C::WHITE)
    }
    /// Brushed metal over `r`, lined up across neighbouring panels.
    pub fn grain(&self, r: Rect) -> Shape {
        // The tile is a whole number of pixels, so its strokes stay sharp.
        let tile = stroke(self.density) as f32 / self.density;
        let r = r
            .with_min_x(self.snap(r.left()))
            .with_max_x(self.snap(r.right()));
        let uv = Rect::from_min_max(pos2(r.left() / tile, 0.), pos2(r.right() / tile, 1.));
        Shape::image(self.grain, r, uv, C::WHITE)
    }
    pub fn jog(&self) -> TextureId {
        self.jog
    }
}

/// Keeps the textures of the finish in use, remade when the finish or the
/// display's density changes.
#[derive(Default)]
pub struct Hardware {
    made_for: Option<(bool, f32)>,
    held: Vec<egui::TextureHandle>,
    kit: Option<Kit>,
}
impl Hardware {
    pub fn kit(&mut self, ctx: &egui::Context, light: bool) -> Option<Kit> {
        let density = ctx.pixels_per_point();
        if self.made_for != Some((light, density)) {
            self.made_for = Some((light, density));
            self.kit = self.make(ctx, light, density);
        }
        self.kit
    }
    fn make(&mut self, ctx: &egui::Context, light: bool, density: f32) -> Option<Kit> {
        let source: &[u8] = if light {
            include_bytes!("aluminium.webp")
        } else {
            include_bytes!("black.webp")
        };
        let smooth = egui::TextureOptions::LINEAR;
        let sheet = ctx.load_texture("Console sheet", at_density(source, density)?, smooth);
        let grain = ctx.load_texture(
            "Console grain",
            brushed(density),
            egui::TextureOptions::NEAREST_REPEAT,
        );
        let jog = decode(include_bytes!("jog.webp"))?;
        let jog = ctx.load_texture("Console jog wheel", premultiplied(&jog), smooth);
        let kit = Kit {
            sheet: sheet.id(),
            grain: grain.id(),
            jog: jog.id(),
            density,
        };
        self.held = vec![sheet, grain, jog];
        Some(kit)
    }
}
fn decode(source: &[u8]) -> Option<image::RgbaImage> {
    let picture = image::load_from_memory_with_format(source, image::ImageFormat::WebP).ok()?;
    Some(picture.into_rgba8())
}
/// Colour scaled by opacity, as the screen blends it.
fn premultiplied(im: &image::RgbaImage) -> egui::ColorImage {
    let size = [im.width() as usize, im.height() as usize];
    egui::ColorImage::from_rgba_unmultiplied(size, im.as_raw())
}
/// The sheet scaled to one texture pixel per screen pixel, so hairlines and
/// highlights stay as crisp as they were drawn.
fn at_density(source: &[u8], density: f32) -> Option<egui::ColorImage> {
    let mut im = decode(source)?;
    // Scaling has to weigh colours by opacity, or edges pick up dark fringes.
    for pixel in im.pixels_mut() {
        let alpha = u16::from(pixel[3]);
        for v in &mut pixel.0[..3] {
            *v = ((u16::from(*v) * alpha + 127) / 255) as u8;
        }
    }
    let size = (SHEET * density).round();
    let small = image::imageops::resize(
        &im,
        size.x as u32,
        size.y as u32,
        image::imageops::FilterType::CatmullRom,
    );
    let pixels = small
        .pixels()
        .map(|p| {
            let [r, g, b, a] = p.0;
            C::from_rgba_premultiplied(r.min(a), g.min(a), b.min(a), a)
        })
        .collect();
    let size = [small.width() as usize, small.height() as usize];
    Some(egui::ColorImage::new(size, pixels))
}
/// Pixels from one light stroke of the grain to the next.
fn stroke(density: f32) -> usize {
    (GRAIN * density).round().max(2.) as usize
}
/// One period of the brushed grain: a light stroke, then a darker one.
fn brushed(density: f32) -> egui::ColorImage {
    let n = stroke(density);
    let light = (density.round() as usize).clamp(1, n - 1);
    let pixels = (0..n)
        .map(|x| {
            if x < light {
                C::from_white_alpha(GRAIN_LIGHT)
            } else {
                C::from_black_alpha(GRAIN_DARK)
            }
        })
        .collect();
    egui::ColorImage::new([n, 1], pixels)
}
