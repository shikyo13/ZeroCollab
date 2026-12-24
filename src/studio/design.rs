//! Shared drawing primitives. One resident texture per actual Blender frame.
//! Loading and decoding stay off the UI thread. Idle pages need no timer.
use super::{looks::Press, *};
use egui::{
    FontFamily, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui,
    emath::TSTransform, pos2, vec2,
};
use std::sync::mpsc;
pub const IDS: [&str; 3] = ["codex", "gemini", "opus"];
pub const NAMES: [&str; 3] = ["Codex", "Gemini", "Opus"];
pub const MODELS: [&str; 3] = ["Astra 6.3", "Neon 4", "Opus 5.5"];
pub fn id(s: &str) -> usize {
    match s {
        "codex" | "astra" => 0,
        "gemini" | "neon" => 1,
        "opus" | "claude" => 2,
        _ => 3,
    }
}
pub fn rgb(n: u32) -> C {
    C::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
}
pub fn alpha(c: C, a: u8) -> C {
    C::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}
/// How well two colours can be told apart by their brightness, from 1 to 21.
/// Text needs 4.5.
pub fn contrast(a: C, b: C) -> f32 {
    let part = |v: u8| {
        let v = f32::from(v) / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let bright = |c: C| 0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b()) + 0.05;
    let (a, b) = (bright(a), bright(b));
    a.max(b) / a.min(b)
}
impl Paint {
    pub fn crew(self, i: usize) -> C {
        if let Some(a) = self.face
            && let Some(look) = a.looks.get(i)
        {
            return look.hue(self.light);
        }
        rgb(if self.light {
            [0x007f77, 0x7643d6, 0xb4480d, 0x385adc]
        } else {
            [0x61efd1, 0xba99ff, 0xffb066, 0x91abff]
        }[i.min(3)])
    }
}

// The original Blender colors stay verbatim. Below the original are two
// registered passes: untinted light with coverage, then additive pigment.
// The shader already multiplies image samples by the per-vertex color.
// One shared texture per pose, independent of roster size.
#[derive(Clone, Copy)]
pub struct Tiles {
    pub texture: egui::TextureId,
    /// The same picture at half the size, which small faces are drawn from:
    /// the renderer skips pixels when it shrinks a picture further than that.
    pub half: Option<egui::TextureId>,
    pub full: bool,
    pub looks: [super::crew::Look; 3],
    /// Seconds the drawn heads blink by, unless nothing moves.
    pub clock: Option<f32>,
}
/// Size from which a face blinks, points.
const BLINKS: f32 = 30.;
/// Pixels a face may cover while it is drawn from the smaller picture.
const HALF_FACE: f32 = 50.;
impl Tiles {
    pub fn draw(self, g: &Painter, at: Pos2, size: f32, look: super::crew::Look) {
        let d = Rect::from_center_size(at, Vec2::splat(size));
        if !d.intersects(g.clip_rect()) {
            return;
        }
        let texture = match self.half {
            Some(half) if size * g.pixels_per_point() <= HALF_FACE => half,
            _ => self.texture,
        };
        let bent = self
            .clock
            .filter(|_| size >= BLINKS)
            .and_then(|t| blinking(g, t, look))
            .map(|grid| grid.over(d));
        let paint = |uv: Rect, tint: C| match &bent {
            Some(grid) => {
                g.add(grid.mesh(texture, uv, tint));
            }
            None => {
                g.image(texture, d, uv, tint);
            }
        };
        let shape = look.shape() as f32;
        let h = if self.full { 1. / 3. } else { 2. / 3. };
        if let Some(hue) = look.pigment() {
            let w = if self.full { 1. / 3. } else { 1. / 6. };
            let v = 2. / 3.;
            paint(rect(shape * w, h, w, 1. / 3.), C::WHITE);
            let paints = shape * w + if self.full { 0. } else { 0.5 };
            paint(rect(paints, v, w, 1. / 3.), hue);
        } else {
            paint(rect(shape / 3., 0., 1. / 3., h), C::WHITE);
        }
    }
}
/// The head of `look` while its eyes close and open. Asks for the frames that
/// needs, and for one when the next blink begins.
fn blinking(g: &Painter, clock: f32, look: super::crew::Look) -> Option<poses::Grid> {
    /// Seconds between the blinks of one finish and the next.
    const APART: f32 = 1.3;
    let finish = look
        .pigment()
        .map_or(0, |c| u32::from(c.r()) + u32::from(c.b()));
    let t = clock + (finish + u32::from(look.shape())) as f32 * APART;
    let wait = std::time::Duration::from_secs_f32(poses::rig::until_blink(t));
    g.ctx().request_repaint_after(wait);
    wait.is_zero()
        .then(|| poses::rig::head(look.shape().into(), poses::rig::blink(t)))
}
pub(super) fn split_pixel(c: C) -> (C, C) {
    let [r, g, b, a] = c.to_array();
    let lo = r.min(g).min(b);
    let diff = r.max(g).max(b) - lo;
    // Leave a little light on the metal even with deeply saturated finishes.
    let lift = diff / 8;
    let base = lo + lift;
    let d = diff - lift;
    (
        C::from_rgba_premultiplied(base, base, base, a),
        C::from_rgb_additive(d, d, d),
    )
}
fn shade(mut im: egui::ColorImage, full: bool) -> egui::ColorImage {
    let [w, h] = im.size;
    let n = w * h;
    let v = &mut im.pixels;
    if full {
        v.reserve_exact(2 * n);
        for i in 0..n {
            v.push(split_pixel(v[i]).0);
        }
        for i in 0..n {
            v.push(split_pixel(v[i]).1);
        }
        im.size[1] = h * 3;
    } else {
        v.reserve_exact(n / 2);
        for y in (0..h).step_by(2) {
            let j = v.len();
            for x in (0..w).step_by(2) {
                let i = y * w + x;
                let mut sums = [2u16; 4];
                for pixel in [v[i], v[i + 1], v[i + w], v[i + w + 1]] {
                    for (acc, v) in sums.iter_mut().zip(pixel.to_array()) {
                        *acc += v as u16;
                    }
                }
                let [r, g, b, a] = sums.map(|v| (v >> 2) as u8);
                v.push(C::from_rgba_premultiplied(r, g, b, a));
            }
            for i in j..j + w / 2 {
                let (light, paint) = split_pixel(v[i]);
                v[i] = light;
                v.push(paint);
            }
        }
        im.size[1] = h + h / 2;
    }
    im.source_size.y = im.size[1] as f32;
    im
}
fn small(im: &egui::ColorImage) -> egui::ColorImage {
    let mut icons = egui::ColorImage::filled([144, 48], C::TRANSPARENT);
    for y in 0..48 {
        let top = y * 224 / 48;
        let bottom = (y + 1) * 224 / 48;
        for x in 0..144 {
            let left = x * 224 / 48;
            let right = (x + 1) * 224 / 48;
            let count = ((right - left) * (bottom - top)) as u32;
            let mut sums = [count / 2; 4];
            for row in top..bottom {
                for sample in &im.pixels[672 * row + left..672 * row + right] {
                    for (k, v) in sums.iter_mut().zip(sample.to_array()) {
                        *k += u32::from(v);
                    }
                }
            }
            let [r, g, b, a] = sums.map(|v| (v / count) as u8);
            icons.pixels[y * 144 + x] = C::from_rgba_premultiplied(r, g, b, a);
        }
    }
    shade(icons, true)
}
type Upload = (egui::ColorImage, Option<egui::ColorImage>);
pub struct Cast {
    frames: Vec<egui::TextureHandle>,
    small: Option<egui::TextureHandle>,
    pending: Option<mpsc::Receiver<Upload>>,
    initialized: bool,
    pub looks: [super::crew::Look; 3],
}
impl Cast {
    pub fn new() -> Self {
        Self {
            frames: Vec::with_capacity(96),
            small: None,
            pending: None,
            initialized: false,
            looks: super::crew::DEFAULTS,
        }
    }
    pub fn prepare(&mut self, ctx: &egui::Context) {
        if !self.initialized {
            self.initialized = true;
            let (out, rx) = mpsc::sync_channel(3);
            self.pending = Some(rx);
            let cx = ctx.clone();
            let _ = std::thread::Builder::new()
                .name("crew-atlas".into())
                .spawn(move || {
                    let mut data = &include_bytes!("crew.motion")[4..];
                    let mut first = true;
                    while let Some((s, rest)) = data.split_first_chunk::<4>() {
                        let Some((frame, tail)) =
                            rest.split_at_checked(u32::from_le_bytes(*s) as usize)
                        else {
                            return;
                        };
                        let Ok(im) =
                            image::load_from_memory_with_format(frame, image::ImageFormat::Png)
                        else {
                            return;
                        };
                        if im.width() != 672 || im.height() != 224 {
                            return;
                        }
                        let image = egui::ColorImage::from_rgba_unmultiplied(
                            [672, 224],
                            im.into_rgba8().as_raw(),
                        );
                        let thumb = first.then(|| small(&image));
                        if out.send((shade(image, first), thumb)).is_err() {
                            return;
                        }
                        first = false;
                        cx.request_repaint();
                        data = tail;
                    }
                });
        }
        if let Some(rx) = &self.pending {
            for _ in 0..4 {
                match rx.try_recv() {
                    Ok((image, icons)) => {
                        if let Some(im) = icons {
                            self.small = Some(ctx.load_texture(
                                "Crew icons",
                                im,
                                egui::TextureOptions::LINEAR,
                            ));
                        }
                        self.frames.push(ctx.load_texture(
                            "Crew",
                            image,
                            egui::TextureOptions::LINEAR,
                        ));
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
    pub fn icon(&self) -> Option<Tiles> {
        Some(Tiles {
            texture: self.small.as_ref()?.id(),
            half: None,
            full: true,
            looks: self.looks,
            clock: None,
        })
    }
    pub fn frame(&self, n: usize) -> Option<Tiles> {
        let i = if n < self.frames.len() { n } else { 0 };
        Some(Tiles {
            texture: self.frames.get(i)?.id(),
            half: None,
            full: i == 0,
            looks: self.looks,
            clock: None,
        })
    }
    #[cfg(feature = "preview")]
    pub fn ready(&self) -> bool {
        self.frames.len() == 96
    }
}
/// Bundled faces, all under the SIL Open Font License 1.1. The licences sit
/// beside the font files.
const BANGERS: &[u8] = include_bytes!("fonts/Bangers-Regular.ttf");
const PATRICK_HAND: &[u8] = include_bytes!("fonts/PatrickHand-Regular.ttf");
const PLEX_MONO: &[u8] = include_bytes!("fonts/IBMPlexMono-Medium.ttf");
const ARCHIVO: &[u8] = include_bytes!("fonts/Archivo-Regular.ttf");
const ARCHIVO_LEGEND: &[u8] = include_bytes!("fonts/Archivo-Legend.ttf");
/// Families only the console prints with: quiet capitals, label tape, the
/// maker's name, lit capitals and dot-matrix lettering.
const CONSOLE_FACES: [(&str, &[u8]); 5] = [
    (CAPTION, include_bytes!("fonts/Archivo-Caption.ttf")),
    (TAPE, include_bytes!("fonts/Archivo-Tape.ttf")),
    (NAMEPLATE, include_bytes!("fonts/Archivo-ExtraBold.ttf")),
    (LIT, include_bytes!("fonts/IBMPlexMono-Lit.ttf")),
    (DOTS, include_bytes!("fonts/Doto-Black.ttf")),
];
const CAPTION: &str = "Caption";
const TAPE: &str = "Tape";
const NAMEPLATE: &str = "Nameplate";
const LIT: &str = "Lit";
const DOTS: &str = "Dots";
/// Windows' own interface faces, for the comic's chrome.
const PLAIN: &str = "Plain";
const PLAIN_BOLD: &str = "Plain bold";
/// How much larger each small-bodied face is drawn, so one size reads the
/// same in every look.
const BANGERS_SCALE: f32 = 1.14;
const PATRICK_HAND_SCALE: f32 = 1.2;
/// Spaced capitals look larger than the mixed lettering sizes are chosen for.
const LEGEND_SCALE: f32 = 0.88;
/// Largest system font accepted.
const SYSTEM_FONT_LIMIT: usize = 4 << 20;

/// Draws a TrueType face larger at the same nominal size by lowering the
/// number of font units per em in its `head` table.
fn enlarged(face: &[u8], by: f32) -> Vec<u8> {
    let mut data = face.to_vec();
    let short = |at: usize| u16::from_be_bytes([data[at], data[at + 1]]);
    let head = (0..usize::from(short(4)))
        .map(|i| 12 + 16 * i)
        .find(|&at| &data[at..at + 4] == b"head")
        .map(|at| u32::from_be_bytes([data[at + 8], data[at + 9], data[at + 10], data[at + 11]]));
    if let Some(head) = head {
        let at = head as usize + 18;
        let units = (f32::from(short(at)) / by).round() as u16;
        data[at..at + 2].copy_from_slice(&units.to_be_bytes());
    }
    data
}
fn system_face(name: &str) -> Option<Vec<u8>> {
    let dir = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
    let data = std::fs::read(dir.join(format!("{name}.ttf"))).ok()?;
    (data.len() <= SYSTEM_FONT_LIMIT && data.starts_with(&[0, 1, 0, 0])).then_some(data)
}
/// Loads the faces of a look: body text, headings and buttons, and code.
/// Windows' own faces stand behind them for characters they lack.
pub fn fonts(ctx: &egui::Context, style: super::Style) {
    let mut defs = egui::FontDefinitions::default();
    let body = FontFamily::Proportional;
    let bold = FontFamily::Name("Display".into());
    defs.families
        .insert(bold.clone(), defs.families[&body].clone());
    // Every family exists in both looks, since a page may still draw with the
    // other look's lettering in the frame that switches.
    for (name, _) in CONSOLE_FACES {
        let like = if name == LIT {
            &FontFamily::Monospace
        } else {
            &body
        };
        let list = defs.families[like].clone();
        defs.families.insert(FontFamily::Name(name.into()), list);
    }
    let [plain, plain_bold] = [PLAIN, PLAIN_BOLD].map(|name| FontFamily::Name(name.into()));
    for family in [&plain, &plain_bold] {
        defs.families
            .insert(family.clone(), defs.families[&body].clone());
    }
    let mut add = |family: &FontFamily, name: &str, data: Vec<u8>| {
        defs.font_data
            .insert(name.into(), egui::FontData::from_owned(data).into());
        if let Some(list) = defs.families.get_mut(family) {
            list.insert(0, name.into());
        }
    };
    for (name, family) in [
        ("segoeui", &body),
        ("seguisb", &bold),
        ("segoeui", &plain),
        ("seguisb", &plain_bold),
        ("consola", &FontFamily::Monospace),
    ] {
        if let Some(data) = system_face(name) {
            add(family, name, data);
        }
    }
    match style {
        super::Style::Comic => {
            add(&bold, "bangers", enlarged(BANGERS, BANGERS_SCALE));
            add(&body, "patrick", enlarged(PATRICK_HAND, PATRICK_HAND_SCALE));
        }
        super::Style::Console => {
            add(&bold, "legend", enlarged(ARCHIVO_LEGEND, LEGEND_SCALE));
            add(&body, "archivo", ARCHIVO.to_vec());
            for (name, data) in CONSOLE_FACES {
                add(&FontFamily::Name(name.into()), name, data.to_vec());
            }
            add(&FontFamily::Monospace, "plex", PLEX_MONO.to_vec());
        }
    }
    ctx.set_fonts(defs);
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Display".into()))
}
fn family(name: &'static str, size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(name.into()))
}
/// Quiet printed capitals.
pub fn caption(size: f32) -> FontId {
    family(CAPTION, size * LEGEND_SCALE)
}
/// Embossed label tape.
pub fn tape(size: f32) -> FontId {
    family(TAPE, size)
}
/// The maker's name on the front panel.
pub fn nameplate(size: f32) -> FontId {
    family(NAMEPLATE, size)
}
/// Lit capitals on a display.
pub fn lit(size: f32) -> FontId {
    family(LIT, size)
}
/// Dot-matrix lettering.
pub fn dots(size: f32) -> FontId {
    family(DOTS, size)
}
/// Plain interface lettering, in either look.
pub fn plain(size: f32) -> FontId {
    family(PLAIN, size)
}
pub fn plain_bold(size: f32) -> FontId {
    family(PLAIN_BOLD, size)
}
/// The name at the top of a page, `size` points on the console.
pub fn page_title(p: Paint, name: &str, size: f32) -> T {
    /// Lettering of a page's name in the comic.
    const COMIC: f32 = 32.;
    title(name, if p.comic() { COMIC } else { size })
}
pub fn title(s: impl Into<String>, size: f32) -> T {
    T::new(s).font(bold(size))
}
/// The first `most` characters of a text.
pub fn short(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.into();
    }
    text.chars().take(most).chain(['…']).collect()
}
/// The heading of a part of a page, with a quiet note after it.
pub fn section(ui: &mut Ui, p: Paint, name: &str, note: &str) {
    match p.look.style {
        super::Style::Comic => {
            ui.horizontal_wrapped(|ui| {
                ui.label(title(name, 21.));
                if !note.is_empty() {
                    ui.colored_label(p.quiet, note);
                }
            });
        }
        super::Style::Console => {
            let r = block(ui, 26.);
            super::console::heading(ui.painter(), r, ["", name, note], None, p);
        }
    }
}
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w.max(0.), h.max(0.)))
}
pub fn block(ui: &mut Ui, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover())
        .0
}
pub fn panel(g: &Painter, r: Rect, p: Paint) {
    match p.look.style {
        super::Style::Comic => super::comic::frame(g, r, p.surface(), p),
        super::Style::Console => super::console::module(g, r, p),
    }
}
/// A box around grouped controls, for content egui lays out.
pub fn boxed(p: Paint, margin: i8) -> egui::Frame {
    let frame = egui::Frame::new().inner_margin(margin);
    match p.look.style {
        super::Style::Comic => frame
            .fill(p.surface())
            .stroke((3., super::comic::Palette::new(p.look).ink))
            .corner_radius(2),
        super::Style::Console => {
            // The look's skin turns this fill into a metal module.
            frame.fill(super::console::Metal::new(p.light).top)
        }
    }
}
pub fn line(g: &Painter, a: Pos2, b: Pos2, c: C, w: f32) {
    g.line_segment([a, b], (w, c));
}
pub fn letter(
    g: &Painter,
    point: Pos2,
    s: impl ToString,
    font: FontId,
    c: C,
    anchor: egui::Align2,
) -> Rect {
    g.text(point, anchor, s.to_string(), font, c)
}
/// Text from `x` to the right. Returns where it ends.
pub fn label(g: &Painter, x: f32, y: f32, s: impl ToString, font: FontId, c: C) -> f32 {
    letter(g, pos2(x, y), s, font, c, egui::Align2::LEFT_CENTER).right()
}
pub fn center(g: &Painter, x: f32, y: f32, s: impl ToString, font: FontId, c: C) {
    letter(g, pos2(x, y), s, font, c, egui::Align2::CENTER_CENTER);
}
/// Text that ends at `x`. Returns where it starts.
pub fn right(g: &Painter, x: f32, y: f32, s: impl ToString, font: FontId, c: C) -> f32 {
    letter(g, pos2(x, y), s, font, c, egui::Align2::RIGHT_CENTER).left()
}
/// One line in the middle of `r`'s height, cut where the room ends.
pub fn line_in(g: &Painter, r: Rect, s: &str, font: FontId, c: C) {
    let mut job = egui::text::LayoutJob::simple_singleline(s.into(), font, c);
    job.wrap = egui::text::TextWrapping::truncate_at_width(r.width().max(1.));
    let words = g.layout_job(job);
    g.galley(pos2(r.left(), r.center().y - words.size().y / 2.), words, c);
}
pub fn text_rect(g: &Painter, r: Rect, s: &str, font: FontId, c: C, rows: usize) {
    let mut job = egui::text::LayoutJob::simple(
        s[..s.floor_char_boundary(s.len().min(1050))].into(),
        font,
        c,
        r.width().max(1.),
    );
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = rows == 1;
    let galley = g.layout_job(job);
    g.with_clip_rect(r).galley(r.min, galley, c);
}
/// Text wrapped to `width`, at most `rows` lines. Returns its height.
pub fn passage(g: &Painter, at: Pos2, width: f32, s: &str, font: FontId, c: C, rows: usize) -> f32 {
    let mut job = egui::text::LayoutJob::simple(s.into(), font, c, width.max(1.));
    job.wrap.max_rows = rows;
    let galley = g.layout_job(job);
    let height = galley.size().y;
    g.galley(at, galley, c);
    height
}
pub fn hit(ui: &Ui, r: Rect, name: &str, key: impl std::hash::Hash) -> Response {
    let response = ui
        .interact(r, ui.make_persistent_id(key), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), name)
    });
    response
}
/// Page symbols are drawn on a 24 point grid, the others on one of 20.
const GRID: f32 = 20. / 24.;
pub fn icon(g: &Painter, at: Pos2, kind: &str, c: C, s: f32) {
    let a = |x: f32, y: f32| at + vec2(x - 10., y - 10.) * (s / 20.);
    let pen = Stroke::new(1.65 * s / 20., c);
    let path = |v: &[(f32, f32)]| {
        g.add(Shape::line(v.iter().map(|&(x, y)| a(x, y)).collect(), pen));
    };
    let boxy = |x, y, u, v| {
        g.rect_stroke(
            Rect::from_two_pos(a(x, y), a(u, v)),
            1.8,
            pen,
            StrokeKind::Middle,
        );
    };
    let circ = |x, y, r: f32| {
        g.circle_stroke(a(x, y), r * s / 20., pen);
    };
    match kind {
        "Crew" | "Team" => {
            circ(8., 6., 3.4);
            path(&[
                (1., 17.),
                (2., 13.),
                (5., 11.),
                (11., 11.),
                (14., 13.),
                (15., 17.),
            ]);
            path(&[(14., 3.), (16., 4.), (16., 8.), (14., 9.)]);
            path(&[(16., 11.), (19., 13.), (19., 17.)]);
        }
        "Remove" => {
            circ(8., 6., 3.4);
            path(&[
                (1., 17.),
                (2., 13.),
                (5., 11.),
                (11., 11.),
                (14., 13.),
                (15., 17.),
            ]);
            path(&[(14., 7.), (19., 7.)]);
        }
        "Overview" | "Home" => {
            for (x, y, w, h) in [
                (3., 3., 8., 8.),
                (13., 3., 8., 5.),
                (13., 10., 8., 11.),
                (3., 13., 8., 8.),
            ] {
                boxy(x * GRID, y * GRID, (x + w) * GRID, (y + h) * GRID);
            }
        }
        "Settings" => {
            circ(10., 10., 2.7);
            for i in 0..8 {
                let v = Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4);
                line(g, at + v * s * 0.27, at + v * s * 0.39, c, pen.width);
            }
        }
        "Project settings" => {
            for x in [2., 11.5] {
                for y in [2., 11.5] {
                    boxy(x, y, x + 6.5, y + 6.5)
                }
            }
        }
        "Board" | "Tasks" | "Columns" => {
            for (x, w, h) in [(3., 5., 16.), (10., 5., 11.), (17., 4., 7.)] {
                boxy(x * GRID, 4. * GRID, (x + w) * GRID, (4. + h) * GRID);
            }
        }
        "Live" | "Live activity" => {
            circ(10., 10., 1.9);
            for (reach, half) in [(5., 0.785), (8.2, 0.785)] {
                for side in [0., std::f32::consts::PI] {
                    let arc = (0..=8)
                        .map(|i| {
                            let turn = side - half + half * 2. * i as f32 / 8.;
                            at + Vec2::angled(turn) * reach * s / 20.
                        })
                        .collect();
                    g.add(Shape::line(arc, pen));
                }
            }
        }
        "Rooms" | "Room" => {
            path(&[
                (1., 9.),
                (10., 2.),
                (19., 9.),
                (19., 18.),
                (13., 18.),
                (13., 11.),
                (7., 11.),
                (7., 18.),
                (1., 18.),
                (1., 9.),
            ]);
        }
        "Journal" | "Memory" => {
            boxy(3.5, 2., 17., 18.);
            path(&[(7., 2.5), (7., 17.5)]);
            path(&[(10., 6.), (14., 6.)])
        }
        "Chat" => path(&[
            (3., 3.),
            (17., 3.),
            (17., 15.),
            (8., 15.),
            (3., 18.),
            (3., 3.),
        ]),
        "Limits" => {
            for (x, y) in [(3., 12.), (10., 4.), (17., 8.)] {
                path(&[(x, y), (x, 17.)]);
            }
            path(&[(1., 18.), (19., 18.)]);
        }
        "Work queue" | "List" => {
            for y in [4., 10., 16.] {
                path(&[(6., y), (18., y)]);
                g.circle_filled(a(2., y), 1.1, c);
            }
        }
        "Changes" | "Source" => {
            path(&[(6., 5.), (1., 10.), (6., 15.)]);
            path(&[(14., 5.), (19., 10.), (14., 15.)]);
            path(&[(11., 3.), (9., 17.)])
        }
        "Experiments" => {
            path(&[(6., 2.), (14., 2.)]);
            path(&[
                (8., 2.),
                (8., 8.),
                (2., 16.),
                (3., 18.),
                (17., 18.),
                (18., 16.),
                (12., 8.),
                (12., 2.),
            ]);
            path(&[(6., 11.5), (14., 11.5)])
        }
        "Review" | "Requests" => {
            circ(10., 10., 8.2);
            path(&[(5.5, 10.), (8.7, 13.), (14., 7.)])
        }
        "History" | "Turn log" => {
            circ(10., 10., 8.);
            path(&[(10., 4.5), (10., 10.), (14., 12.)])
        }
        "Play" | "Resume" => {
            g.add(Shape::convex_polygon(
                vec![a(5., 2.), a(17., 10.), a(5., 18.)],
                c,
                Stroke::NONE,
            ));
        }
        "Pause" | "Stop all" => {
            for x in [6., 13.] {
                g.rect_filled(Rect::from_two_pos(a(x - 1.4, 3.), a(x + 1.4, 17.)), 1., c);
            }
        }
        "New" => {
            path(&[(10., 2.), (10., 18.)]);
            path(&[(2., 10.), (18., 10.)])
        }
        "Next" => {
            path(&[(2., 10.), (18., 10.)]);
            path(&[(11., 3.), (18., 10.), (11., 17.)])
        }
        "Back" => {
            path(&[(2., 10.), (18., 10.)]);
            path(&[(9., 3.), (2., 10.), (9., 17.)])
        }
        "Light" => {
            circ(10., 10., 4.);
            for i in 0..8 {
                let v = Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4);
                line(g, at + v * s * 0.34, at + v * s * 0.48, c, pen.width);
            }
        }
        "Dark" => path(&[
            (8., 2.),
            (7., 7.),
            (9., 11.),
            (13., 13.),
            (18., 12.),
            (16., 16.),
            (11., 18.),
            (6., 17.),
            (2., 13.),
            (2., 8.),
            (4., 4.),
            (8., 2.),
        ]),
        "Files" => path(&[
            (2.5, 5.),
            (8.3, 5.),
            (10., 6.7),
            (17.5, 6.7),
            (17.5, 15.8),
            (2.5, 15.8),
            (2.5, 5.),
        ]),
        "Document" | "Projects" => {
            path(&[
                (3., 2.),
                (12., 2.),
                (17., 7.),
                (17., 18.),
                (3., 18.),
                (3., 2.),
            ]);
            path(&[(12., 2.), (12., 7.), (17., 7.)]);
            path(&[(6., 11.), (14., 11.)]);
            path(&[(6., 14.), (11., 14.)])
        }
        "Copy" => {
            boxy(7., 6., 18., 18.);
            path(&[(4., 14.), (2., 14.), (2., 2.), (13., 2.), (13., 4.)])
        }
        "Motion" => {
            circ(10., 10., 3.);
            for sign in [-1., 1.] {
                let x = 10. + 6. * sign;
                path(&[(x, 4.), (x + 2. * sign, 7.), (x + 2. * sign, 13.), (x, 16.)]);
            }
        }
        "Search" => {
            circ(8., 8., 6.6);
            path(&[(13., 13.), (18., 18.)])
        }
        "Look" => {
            boxy(2., 4., 13., 17.);
            path(&[(7., 4.), (7., 2.), (18., 2.), (18., 13.), (13., 13.)]);
            path(&[(5., 13.), (10., 8.)])
        }
        "Close" => {
            path(&[(4., 4.), (16., 16.)]);
            path(&[(4., 16.), (16., 4.)])
        }
        _ => {
            path(&[(7., 4.), (13., 10.), (7., 16.)]);
        }
    }
}
/// A button face in the current look.
pub fn key(g: &Painter, r: Rect, press: Press, p: Paint) {
    match p.look.style {
        super::Style::Comic => super::comic::key(g, r, press, p),
        super::Style::Console => super::console::cap(g, r, press, p),
    }
}
/// The rest of `ui` as a part of the page with an edge of its own.
pub fn module(ui: &mut Ui, p: Paint) -> Ui {
    match p.look.style {
        super::Style::Comic => super::comic::inset(ui, &super::comic::Palette::new(p.look)),
        super::Style::Console => super::console::inset(ui, p),
    }
}
/// The name of a field or a fact, above it.
pub fn subhead(ui: &mut Ui, name: &str) -> egui::Response {
    // Nearer to what it names than to what is above.
    ui.add_space(4.);
    ui.label(title(name, 14.5))
}
/// A dialog in the middle of the window, with its name at the top.
pub fn dialog(
    ctx: &egui::Context,
    p: Paint,
    name: &str,
    width: f32,
    contents: impl FnOnce(&mut Ui),
) {
    let window = ctx.content_rect();
    let width = width.min(window.width() - 40.);
    // The page steps back while the dialog is open.
    ctx.layer_painter(egui::LayerId::background()).rect_filled(
        window,
        0.,
        C::from_black_alpha(110),
    );
    let shown = egui::Window::new(name)
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .default_size(vec2(width, window.height() - 60.))
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_width(width);
            section(ui, p, name, "");
            ui.add_space(4.);
            contents(ui);
        });
    if let Some(shown) = shown {
        arrive(ctx, shown.response.layer_id, shown.response.rect, p);
    }
}
/// Lets a dialog that just opened spring up in the comic, or slide down into
/// place on the console.
fn arrive(ctx: &egui::Context, layer: egui::LayerId, r: Rect, p: Paint) {
    /// Size the comic's dialog starts at.
    const SMALL: f32 = 0.86;
    /// Points the console's dialog slides, and the seconds it takes.
    const DROP: f32 = 28.;
    const SLIDE: f32 = 0.22;
    let since = motion::appeared(ctx, egui::Id::new(("dialog", layer)));
    let by = if p.comic() && motion::runs(ctx, since, motion::SETTLE) {
        let scale = SMALL + (1. - SMALL) * motion::settle(since);
        motion::scaled(r.center(), scale)
    } else if !p.comic() && motion::runs(ctx, since, SLIDE) {
        let left = 1. - motion::ease_out(since / SLIDE);
        TSTransform::from_translation(vec2(0., -DROP * left))
    } else {
        TSTransform::IDENTITY
    };
    ctx.set_transform_layer(layer, by);
}
/// A captioned panel or module at `r`. Returns the room inside it.
pub fn captioned(ui: &Ui, r: Rect, name: &str, p: Paint) -> Rect {
    let g = ui.painter();
    match p.look.style {
        super::Style::Comic => {
            let c = super::comic::Palette::new(p.look);
            super::comic::panel(g, r, c.balloon, &c, |_| {});
            super::comic::caption(g, r.min, name, r.width(), true, &c);
            Rect::from_min_max(r.min + vec2(18., 46.), r.max - Vec2::splat(12.))
        }
        super::Style::Console => {
            super::console::module(g, r, p);
            super::console::screws(g, r, p);
            let inner = r.shrink2(vec2(20., 14.));
            super::console::heading(g, inner, ["", name, ""], None, p);
            inner.with_min_y(inner.top() + 28.)
        }
    }
}
/// A button that stays down while it is on, for a row of an egui layout.
pub fn toggle(on: bool, label: impl Into<egui::WidgetText>) -> egui::Button<'static> {
    egui::Button::new(label.into()).selected(on)
}
/// One of a row of keys that chooses `value`.
pub fn pick<T: PartialEq>(
    ui: &mut Ui,
    chosen: &mut T,
    value: T,
    label: impl Into<egui::WidgetText>,
) -> egui::Response {
    let mut res = ui.add(toggle(*chosen == value, label));
    if res.clicked() && *chosen != value {
        *chosen = value;
        res.mark_changed();
    }
    res
}
/// A choice that is on or off, with its name beside it: an inked box in the
/// comic, a lever on the console.
pub fn tick(ui: &mut Ui, p: Paint, on: &mut bool, name: impl Into<String>) -> egui::Response {
    /// Room between the box or lever and its name.
    const GAP: f32 = 10.;
    let name = name.into();
    let (size, font) = match p.look.style {
        super::Style::Comic => (vec2(28., 28.), super::comic::hand(17.5)),
        super::Style::Console => (vec2(18., 30.), egui::TextStyle::Body.resolve(ui.style())),
    };
    let room = ui.max_rect().width() - size.x - GAP - 4.;
    let c = ui.visuals().text_color();
    let words = ui.painter().layout(name.clone(), font, c, room.max(40.));
    let whole = vec2(
        size.x + GAP + words.size().x + 4.,
        words.size().y.max(size.y) + 4.,
    );
    let (r, mut res) = ui.allocate_exact_size(whole, Sense::click());
    if res.clicked() {
        *on = !*on;
        res.mark_changed();
    }
    let (kind, free) = (egui::WidgetType::Checkbox, ui.is_enabled());
    res.widget_info(|| egui::WidgetInfo::selected(kind, free, *on, &name));
    let spot = Rect::from_center_size(pos2(r.left() + size.x / 2. + 1., r.center().y), size);
    let g = ui.painter();
    match p.look.style {
        super::Style::Comic => super::comic::tick_box(g, spot, *on, res.hovered(), p),
        super::Style::Console => {
            let up = ui.ctx().animate_bool_with_time(res.id, *on, 0.15);
            super::console::lever(g, spot.center(), size.y, up, p);
        }
    }
    let at = pos2(spot.right() + GAP, r.center().y - words.size().y / 2.);
    g.galley(at, words, c);
    if res.has_focus() {
        g.rect_stroke(r.expand(2.), 3., (2., p.focus), StrokeKind::Outside);
    }
    res
}
/// Lets nothing that scrolls in `ui` leave its scroll area. egui draws a little
/// past it, which covers the line of a frame that is close around it.
pub fn end_at_edge(ui: &mut Ui) {
    ui.visuals_mut().clip_rect_margin = 0.;
}
/// A text in a frame of its own. Where it is higher than its room it scrolls: a
/// bar stays in view beside it, and it fades out where more of it follows.
pub struct Scroller {
    /// Room of the text and, at its right edge, of the bar.
    pub room: Rect,
    /// The frame. The wheel moves the text, and nothing behind it, all over it.
    pub frame: Rect,
    pub ground: C,
    pub ink: C,
}
impl Scroller {
    /// Shows a text of `height`, which stays where it was scrolled to at `id`.
    pub fn show(&self, ui: &mut Ui, id: egui::Id, height: f32, text: impl FnOnce(&mut Ui)) {
        /// Width of the bar, and while the pointer is not on it.
        const BAR: f32 = 10.;
        const THIN: f32 = 4.;
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(self.room));
        // Panels are placed on whole pixels, which may take a part of one.
        if height <= self.room.height() + 1. {
            return text(&mut ui);
        }
        end_at_edge(&mut ui);
        let bar = &mut ui.spacing_mut().scroll;
        (bar.bar_width, bar.floating_width) = (BAR, THIN);
        (bar.dormant_handle_opacity, bar.active_handle_opacity) = (0.5, 0.75);
        let looks = &mut ui.visuals_mut().widgets;
        for look in [&mut looks.inactive, &mut looks.hovered, &mut looks.active] {
            look.fg_stroke.color = self.ink;
        }
        let mut shown = egui::ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink(false)
            .min_scrolled_height(0.)
            .show(&mut ui, text);
        let most = (shown.content_size.y - self.room.height()).max(0.);
        if ui.rect_contains_pointer(self.frame) {
            // What the text did not take: it is at its end, or the pointer is
            // beside it.
            let left = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
            let at = &mut shown.state.offset.y;
            let to = (*at - left).clamp(0., most);
            if to != *at {
                *at = to;
                shown.state.store(ui.ctx(), shown.id);
                ui.ctx().request_repaint();
            }
        }
        let at = shown.state.offset.y;
        self.fade(ui.painter(), BAR, at, most - at);
    }
    /// Fades the text out at the top and the bottom, where `above` and `below`
    /// of it are out of sight.
    fn fade(&self, g: &Painter, bar: f32, above: f32, below: f32) {
        const HIGH: f32 = 22.;
        let text = self.room.with_max_x(self.room.right() - bar);
        let ground = |hidden: f32| self.ground.gamma_multiply((hidden / HIGH).clamp(0., 1.));
        let top = text.with_max_y(text.top() + HIGH);
        let bottom = text.with_min_y(text.bottom() - HIGH);
        g.add(blend(top, ground(above), C::TRANSPARENT));
        g.add(blend(bottom, C::TRANSPARENT, ground(below)));
    }
}
/// A vertical blend between two colours.
pub fn blend(r: Rect, top: C, bottom: C) -> Shape {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(r.left_top(), top);
    mesh.colored_vertex(r.right_top(), top);
    mesh.colored_vertex(r.right_bottom(), bottom);
    mesh.colored_vertex(r.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    mesh.into()
}
/// A text field as wide as its place, with room for the edge the look draws
/// around it.
pub fn wide_field(ui: &mut Ui, field: egui::TextEdit) -> egui::Response {
    let room = egui::Margin::symmetric(4, 6);
    egui::Frame::new()
        .inner_margin(room)
        .show(ui, |ui| ui.add(field.desired_width(ui.available_width())))
        .inner
}
/// A menu that opens from a key, level with the keys beside it.
pub fn dropdown<R>(
    ui: &mut Ui,
    menu: egui::ComboBox,
    choices: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    // egui centres the menu's key by this height before it knows its own.
    let least = ui.spacing().interact_size.y;
    let words = ui.text_style_height(&egui::TextStyle::Button);
    ui.spacing_mut().interact_size.y = words + 2. * ui.spacing().button_padding.y;
    let shown = menu.show_ui(ui, |ui| {
        ui.spacing_mut().interact_size.y = least;
        choices(ui)
    });
    ui.spacing_mut().interact_size.y = least;
    shown
}
/// Height of a row that holds a field, a tick box or a menu beside keys.
const ROW: f32 = 34.;
/// A row whose names, fields and keys all sit on one middle line.
pub fn row<R>(ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    // egui centres an item in the height the row has when it is placed, so a
    // row that grows later leaves its first items too high.
    let least = ui.spacing().interact_size.y;
    ui.spacing_mut().interact_size.y = ROW;
    let shown = ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = least;
        contents(ui)
    });
    ui.spacing_mut().interact_size.y = least;
    shown
}
/// A one-line field between keys in a row, level with them.
pub fn row_field(ui: &mut Ui, width: f32, field: egui::TextEdit) -> egui::Response {
    /// Height of the words in the row.
    const WORDS: f32 = 20.;
    /// Room at the ends for the edge the look draws around the field.
    const EDGE: f32 = 4.;
    let (r, _) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
    let inner = Rect::from_center_size(r.center(), vec2(width - 2. * EDGE, WORDS));
    ui.put(inner, field.vertical_align(egui::Align::Center))
}
/// The main action of a page or dialog, for a row of an egui layout.
pub fn main_key(p: Paint, label: &str) -> egui::Button<'static> {
    egui::Button::new(title(label, 14.).color(p.on_accent()))
        .min_size(vec2(116., 34.))
        .fill(p.accent())
}
/// What a button drawn by `action` and its kin is for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Use {
    Plain,
    /// The main action on the page.
    Main,
    /// Switched on, and stays down.
    On,
}
pub fn action(ui: &Ui, r: Rect, name: &str, sym: &str, p: Paint, primary: bool) -> bool {
    let purpose = if primary { Use::Main } else { Use::Plain };
    button(ui, r, name, sym, p, purpose)
}
pub fn button(ui: &Ui, r: Rect, name: &str, sym: &str, p: Paint, purpose: Use) -> bool {
    let res = hit(
        ui,
        r,
        name,
        (name, r.left().round() as i32, r.top().round() as i32),
    );
    let press = match (purpose, res.is_pointer_button_down_on(), res.hovered()) {
        (Use::Main, true, _) => Press::MainDown,
        (Use::Main, _, true) => Press::MainHover,
        (Use::Main, ..) => Press::Main,
        (Use::On, ..) => Press::Chosen,
        (_, true, _) => Press::Down,
        (_, _, true) => Press::Hover,
        _ => Press::Up,
    };
    // The comic's lettering sits low on its line, the console's capitals high.
    let lift = if p.comic() { -1. } else { 0.5 };
    let c = if purpose == Use::Main {
        p.on_accent()
    } else {
        p.ink
    };
    let g = ui.painter();
    key(g, r, press, p);
    let icon_only = r.width() < 51.;
    if !sym.is_empty() {
        icon(
            g,
            if icon_only {
                r.center()
            } else {
                r.left_center() + vec2(19., 0.)
            },
            sym,
            c,
            15.,
        );
    }
    if !icon_only {
        center(
            g,
            r.center().x + if sym.is_empty() { 0. } else { 10. },
            r.center().y + lift,
            name,
            bold(14.),
            c,
        )
    }
    if icon_only {
        res.on_hover_text(name).clicked()
    } else {
        res.clicked()
    }
}
pub fn glow(g: &Painter, at: Pos2, r: f32, c: C, opacity: u8) {
    g.add(halo(at, r, c, opacity));
}
/// Light that fades out over `r` from its middle.
pub fn halo(at: Pos2, r: f32, c: C, opacity: u8) -> Shape {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(at, alpha(c, opacity));
    for i in 0..=48 {
        let dir = Vec2::angled(i as f32 * std::f32::consts::TAU / 48.);
        mesh.colored_vertex(at + dir * r, C::TRANSPARENT);
        if i > 0 {
            mesh.add_triangle(0, i, i + 1)
        }
    }
    mesh.into()
}
pub fn portrait(g: &Painter, tex: Option<Tiles>, at: Pos2, size: f32, who: usize) {
    if let Some(t) = tex
        && let Some(look) = t.looks.get(who)
    {
        t.draw(g, at, size, *look);
    }
}
pub fn duration(ms: u64) -> String {
    if ms >= 3_600_000 {
        format!("{}h {:02}m", ms / 3_600_000, ms / 60000 % 60)
    } else if ms >= 60000 {
        format!("{}m {:02}s", ms / 60000, ms / 1000 % 60)
    } else if ms >= 1000 {
        format!("{:.1}s", ms as f32 / 1000.)
    } else {
        format!("{ms} ms")
    }
}
/// An amount of data in the unit people read it in.
pub fn amount(bytes: u64) -> String {
    match bytes {
        0..1000 => format!("{bytes} bytes"),
        1000..1_000_000 => format!("{:.0} KB", bytes as f64 / 1e3),
        _ => format!("{:.1} MB", bytes as f64 / 1e6),
    }
}
#[cfg(test)]
mod palette_tests {
    use super::*;
    #[test]
    #[ignore = "measure a release build, isolated from provider work"]
    fn palette_cost() {
        let ctx = egui::Context::default();
        let crew = super::super::crew::Crew::default();
        let tile = Tiles {
            texture: egui::TextureId::Managed(19),
            half: None,
            looks: super::super::crew::DEFAULTS,
            clock: None,
            full: false,
        };
        let regular = crew.look("codex");
        let tinted = crew.look("extra");
        assert!(regular.pigment().is_none() && tinted.pigment().is_some());
        let mut distributions = [vec![], vec![]];
        for k in 0..212 {
            for j in [k & 1, 1 - (k & 1)] {
                let look = if j == 0 { regular } else { tinted };
                let mut duration = 0;
                let result = ctx.run(egui::RawInput::default(), |ctx| {
                    let g = ctx.layer_painter(egui::LayerId::background());
                    let now = std::time::Instant::now();
                    for i in 0..30 {
                        tile.draw(
                            &g,
                            pos2(25. + 50. * (i % 6) as f32, 25. + 50. * (i / 6) as f32),
                            45.,
                            std::hint::black_box(look),
                        );
                    }
                    duration = now.elapsed().as_nanos();
                });
                assert_eq!(result.shapes.len(), 30 * (1 + j));
                if k >= 12 {
                    distributions[j].push(duration);
                }
            }
        }
        for mut d in distributions {
            d.sort_unstable();
            println!(
                "30 portraits, CPU enqueue only, p50 {} ns p95 {} ns",
                d[99], d[189]
            );
        }
    }
    #[test]
    fn light_survives_and_masks_match() {
        let sample = [
            C::from_rgb(0, 205, 180),
            C::WHITE,
            C::from_rgba_premultiplied(67, 24, 77, 80),
            C::TRANSPARENT,
            C::from_gray(132),
            C::from_rgb(220, 111, 0),
        ];
        let image = egui::ColorImage::new([3, 2], sample.to_vec());
        let atlas = shade(image, true);
        assert_eq!(atlas.size, [3, 6]);
        for (i, px) in sample.iter().enumerate() {
            let lo = atlas.pixels[6 + i];
            let hi = atlas.pixels[12 + i];
            assert_eq!(atlas.pixels[i], *px);
            assert_eq!(lo.a(), px.a());
            assert_eq!(hi.a(), 0);
            assert_eq!(lo.r() + hi.g(), px.r().max(px.g()).max(px.b()));
        }
        assert_ne!(atlas.pixels[12], atlas.pixels[13]);
        let folded = shade(egui::ColorImage::filled([6, 2], sample[0]), false);
        assert_eq!(folded.size, [6, 3]);
        assert_eq!(folded.pixels[12], atlas.pixels[6]);
        assert_eq!(folded.pixels[17], atlas.pixels[12]);
    }
}
