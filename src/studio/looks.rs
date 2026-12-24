//! The two looks of the app, their colours, and the skin that gives every
//! ordinary egui widget the material of the current look.
//!
//! Pages keep one copy of their behaviour. They ask `Paint::style` how to
//! draw, and plain widgets are reworked by `Skin` just before painting.
use super::{comic, console, design::rgb, *};
use egui::{
    CornerRadius, FullOutput, Rect, Shape, Stroke, StrokeKind, epaint::RectShape, style::Selection,
    vec2,
};

/// How the app is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Style {
    /// An inked comic book.
    #[default]
    Comic,
    /// A studio console with keys, meters and displays.
    Console,
}
impl Style {
    pub const ALL: [Style; 2] = [Style::Comic, Style::Console];
    pub fn name(self) -> &'static str {
        match self {
            Style::Comic => "Comic",
            Style::Console => "Console",
        }
    }
    pub fn other(self) -> Self {
        match self {
            Style::Comic => Style::Console,
            Style::Console => Style::Comic,
        }
    }
}

/// Display choices kept between launches.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Appearance {
    pub style: Style,
    /// Light chrome around the comic page, or the console's aluminium finish.
    pub light: bool,
    /// Print the comic on dark paper.
    pub night: bool,
}
impl Appearance {
    /// Compact form for the preferences table.
    pub fn code(self) -> i64 {
        i64::from(self.style == Style::Console)
            | i64::from(self.light) << 1
            | i64::from(self.night) << 2
    }
    pub fn from_code(code: i64) -> Self {
        Self {
            style: if code & 1 == 1 {
                Style::Console
            } else {
                Style::Comic
            },
            light: code & 2 != 0,
            night: code & 4 != 0,
        }
    }
    /// Colours for text and widgets on a page.
    pub(crate) fn paint(self) -> Paint {
        let (light, colours) = match (self.style, self.light, self.night) {
            (Style::Comic, _, false) => (
                true,
                [
                    0xfbf5e6, 0xfffdf7, 0x16130f, 0x5b5344, 0xb3a78a, 0x1d5fae, 0x1d5fae, 0xa34a00,
                    0x6a3fa0, 0x1f7a3f, 0xd0142c, 0xffd21f, 0x2e9df2,
                ],
            ),
            (Style::Comic, _, true) => (
                false,
                [
                    0x222937, 0x2b3446, 0xeef1f7, 0xa9b3c7, 0x4a5670, 0xffd23f, 0x7cc0ff, 0xffb279,
                    0xc9acff, 0x6be59a, 0xf23a52, 0xffd83a, 0x46a6f5,
                ],
            ),
            // Cards and displays are dark in this finish too, so they take
            // the priorities of the next one. The three here are for metal.
            (Style::Console, true, _) => (
                true,
                [
                    0xdcdde0, 0xe6e7e9, 0x1d1e21, 0x505258, 0xa9abb0, 0xa83800, 0x1c5fa8, 0x934c00,
                    0x6b3fa0, 0x176b3e, 0xb3122c, 0x8a6a00, 0x1f5fc4,
                ],
            ),
            (Style::Console, false, _) => (
                false,
                [
                    0x212226, 0x2a2b2f, 0xd8d9dc, 0x9a9ca3, 0x46484e, 0xffb547, 0x72bbff, 0xffb279,
                    0xba9aff, 0x39e58c, 0xff3d5e, 0xffe52e, 0x3d8bff,
                ],
            ),
        };
        let [
            base,
            rail,
            ink,
            quiet,
            line,
            focus,
            blue,
            amber,
            purple,
            green,
            high,
            medium,
            low,
        ] = colours.map(rgb);
        Paint {
            look: self,
            light,
            face: None,
            kit: None,
            base,
            rail,
            ink,
            quiet,
            line,
            focus,
            stages: [quiet, blue, amber, purple, green],
            grades: [high, medium, low],
        }
    }
}
impl Paint {
    /// Colours for writing on the console's dark parts, whatever its finish.
    pub(super) fn on_dark(self) -> Paint {
        Paint {
            face: self.face,
            kit: self.kit,
            ..Appearance {
                light: false,
                ..self.look
            }
            .paint()
        }
    }
    pub fn comic(self) -> bool {
        self.look.style == Style::Comic
    }
    pub fn surface(self) -> C {
        self.rail
    }
    pub fn layer(self) -> C {
        rgb(match (self.look.style, self.look.light, self.look.night) {
            (Style::Comic, _, false) => 0xffefb0,
            (Style::Comic, _, true) => 0x3a465e,
            (Style::Console, true, _) => 0xf7f7f7,
            (Style::Console, false, _) => 0x3a3b40,
        })
    }
    /// The colour of the main action on a page.
    pub fn accent(self) -> C {
        rgb(match self.look.style {
            Style::Comic => 0xd83822,
            Style::Console => 0xff6a1a,
        })
    }
    pub fn high(self) -> C {
        self.stages[4]
    }
    /// A reminder in a text field, which is a dark display on the console in
    /// either finish.
    pub fn reminder(self) -> C {
        match (self.look.style, self.look.night) {
            (Style::Comic, false) => rgb(0xd0142c),
            (Style::Comic, true) => rgb(0xff7482),
            (Style::Console, _) => console::RED,
        }
    }
    /// Text on top of `accent`.
    pub fn on_accent(self) -> C {
        // The comic's main keys are yellow, and its lettering is ink.
        if self.comic() { ON_BRIGHT } else { C::WHITE }
    }
}

/// Applies colours, spacing and type sizes for a look.
pub fn theme(ctx: &egui::Context, p: Paint) {
    let mut v = if p.light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    let skin = Skin::new(p);
    v.override_text_color = Some(p.ink);
    v.panel_fill = p.base;
    v.window_fill = p.rail;
    v.window_stroke = skin.edge;
    v.menu_corner_radius = CornerRadius::same(skin.round);
    v.window_corner_radius = CornerRadius::same(skin.round);
    v.window_shadow = skin.shadow;
    v.popup_shadow = skin.shadow;
    v.extreme_bg_color = skin.well;
    v.text_edit_bg_color = Some(skin.well);
    v.text_cursor.stroke.color = skin.cursor;
    v.widgets.noninteractive.bg_stroke.color = p.line;
    for (state, fill) in [
        (&mut v.widgets.inactive, skin.key),
        (&mut v.widgets.hovered, skin.hover),
        (&mut v.widgets.active, skin.down),
        (&mut v.widgets.open, skin.hover),
    ] {
        state.corner_radius = CornerRadius::same(skin.round);
        state.weak_bg_fill = fill;
        state.bg_fill = skin.well;
        state.bg_stroke = skin.edge;
        state.fg_stroke = Stroke::new(1.8_f32, skin.mark);
        state.expansion = 0.;
    }
    // egui prints bold text in this colour.
    v.widgets.active.fg_stroke.color = p.ink;
    v.disabled_alpha = FADED;
    v.selection = Selection {
        bg_fill: skin.chosen,
        stroke: Stroke::new(2_f32, p.focus),
    };
    v.hyperlink_color = p.focus;
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = vec2(10., 9.);
        s.spacing.button_padding = vec2(12., 7.);
        s.spacing.window_margin = egui::Margin::same(18);
        s.spacing.interact_size.y = FIELD_ROW;
        s.spacing.text_edit_width = 210.;
        for (kind, font) in [
            (egui::TextStyle::Small, egui::FontId::proportional(13.)),
            (egui::TextStyle::Body, egui::FontId::proportional(15.)),
            (egui::TextStyle::Button, design::bold(14.)),
            (egui::TextStyle::Heading, design::bold(20.)),
            (egui::TextStyle::Monospace, egui::FontId::monospace(13.5)),
        ] {
            s.text_styles.insert(kind, font);
        }
    });
    let hint = ctx.style().visuals.weak_text_color();
    *ctx.plugin_or_default::<Skin>().lock() = Skin { hint, ..skin };
}

/// Redraws the widgets among `shapes` now, for a copy that is drawn as triangles
/// and so passes the redrawing at the end of the frame by.
pub fn dress(ctx: &egui::Context, shapes: &mut [egui::epaint::ClippedShape]) {
    ctx.with_plugin(|skin: &mut Skin| skin.dress_all(shapes));
}

/// Rings a text field that has to be filled first, over the edge that the look
/// draws around it.
pub fn ring(g: &egui::Painter, field: Rect, p: Paint) {
    let r = field.expand2(FIELD_PAD);
    let round = match p.look.style {
        Style::Comic if r.height() >= TALL_FIELD => f32::from(TALL_ROUND),
        Style::Comic => f32::from(Skin::new(p).round),
        Style::Console => console::WELL_ROUND,
    };
    g.rect_stroke(r, round, (3., p.reminder()), StrokeKind::Inside);
}
/// Outlines what the keyboard has reached, except a text field: its cursor is
/// sign enough.
pub fn show_focus(ctx: &egui::Context, p: Paint) {
    let focus = ctx.memory(|m| m.focused());
    light_cursor(ctx, focus);
    // egui asks for typed text in every frame that draws a field with the
    // cursor. The id alone cannot tell: a key often has the one that a field
    // had on the page before.
    let Some(id) = focus.filter(|_| ctx.output(|o| o.ime.is_none())) else {
        return;
    };
    // A field can also be given the cursor after it was drawn, so whatever was
    // just reached shows what it is in the next frame.
    if !ctx.memory(|m| m.had_focus_last_frame(id)) {
        ctx.request_repaint();
        return;
    }
    if let Some(response) = ctx.read_response(id)
        && response.has_focus()
        && response.interact_rect.is_positive()
    {
        ctx.layer_painter(response.layer_id).rect_stroke(
            response.interact_rect.expand(2.),
            5.,
            (2., p.focus),
            StrokeKind::Outside,
        );
    }
}
/// Keeps the cursor lit for a moment in a field that was just reached. egui
/// lets it blink on from the last key pressed there, which can be in the dark.
fn light_cursor(ctx: &egui::Context, focus: Option<egui::Id>) {
    let kept = egui::Id::new("last reached");
    let now = ctx.input(|i| i.time);
    let (last, mut since) = ctx.data(|d| d.get_temp(kept)).unwrap_or((None, now));
    if focus != last {
        since = now;
        ctx.data_mut(|d| d.insert_temp(kept, (focus, since)));
    }
    let cursor = ctx.style().visuals.text_cursor.clone();
    let left = f64::from(cursor.on_duration) - (now - since);
    let blink = focus.is_none() || left <= 0.;
    if blink != cursor.blink {
        ctx.style_mut(|s| s.visuals.text_cursor.blink = blink);
        ctx.request_repaint();
    } else if !blink {
        ctx.request_repaint_after_secs(left as f32);
    }
}

/// Smallest square treated as a check box rather than a field.
const CHECK_BOX: f32 = 22.;
/// Opacity of widgets that cannot be used.
const FADED: f32 = 0.5;
/// Room drawn around a text field's own rectangle.
const FIELD_PAD: Vec2 = vec2(4., 6.);
/// A field of several lines, which the comic draws as round as a balloon.
const TALL_FIELD: f32 = 50.;
const TALL_ROUND: u8 = 18;
/// Height of one-line fields before that room is added.
const FIELD_ROW: f32 = 22.;
/// Shortest filled rectangle that is a button and not a bar or a chip.
const SHORTEST_KEY: f32 = 18.;

/// A chosen key of the night edition, as yellow as by day, and its lettering.
const CHOSEN_AT_NIGHT: C = MAIN_YELLOW;
/// The face of the comic's main keys.
pub const MAIN_YELLOW: C = C::from_rgb(0xff, 0xd2, 0x3f);
const ON_BRIGHT: C = C::from_rgb(0x16, 0x13, 0x0f);

/// Widgets already redrawn whose text comes next and needs other colours.
struct Seen {
    /// A field, which is a display on the console.
    field: Rect,
    /// A chosen key of the night edition.
    bright: Rect,
}

/// Colours that mark a widget, and how each is redrawn.
#[derive(Clone)]
pub struct Skin {
    paint: Paint,
    key: C,
    hover: C,
    down: C,
    chosen: C,
    well: C,
    /// Marks a boxed group, drawn as a metal module on the console.
    plate: C,
    mark: C,
    /// Colour egui gives a field's hint.
    hint: C,
    cursor: C,
    edge: Stroke,
    round: u8,
    shadow: egui::Shadow,
}
impl Default for Skin {
    fn default() -> Self {
        Self::new(Appearance::default().paint())
    }
}
impl Skin {
    fn new(p: Paint) -> Self {
        match p.look.style {
            Style::Comic => {
                let ink = rgb(0x16130f);
                let night = p.look.night;
                Self {
                    paint: p,
                    key: if night { rgb(0x33405a) } else { rgb(0xfffcf4) },
                    hover: if night { rgb(0x43527a) } else { rgb(0xffe681) },
                    down: if night { rgb(0x2a3550) } else { rgb(0xffd240) },
                    chosen: if night { rgb(0x8a6a08) } else { rgb(0xffd23e) },
                    well: if night { rgb(0x181e2a) } else { rgb(0xfffffb) },
                    plate: C::PLACEHOLDER,
                    mark: if night { rgb(0xffd23f) } else { rgb(0xd83822) },
                    hint: C::PLACEHOLDER,
                    cursor: p.focus,
                    edge: Stroke::new(2.5_f32, if night { rgb(0x0c1017) } else { ink }),
                    round: 7,
                    shadow: egui::Shadow {
                        offset: [5, 5],
                        blur: 0,
                        spread: 0,
                        color: C::from_rgb(12, 10, 8),
                    },
                }
            }
            Style::Console => {
                let light = p.look.light;
                Self {
                    paint: p,
                    key: if light { rgb(0xe9eaec) } else { rgb(0x35363b) },
                    hover: if light { rgb(0xf3f4f5) } else { rgb(0x414349) },
                    down: if light { rgb(0xd2d3d7) } else { rgb(0x292a2e) },
                    chosen: if light { rgb(0xc9cbcf) } else { rgb(0x303136) },
                    // One step from `console::DISPLAY`, so displays a page draws
                    // itself are not taken for text fields.
                    well: rgb(0x0f1012),
                    plate: console::Metal::new(light).top,
                    mark: rgb(0xff6a1a),
                    hint: C::PLACEHOLDER,
                    cursor: rgb(0xffb547),
                    edge: Stroke::new(1_f32, if light { rgb(0x9a9ca1) } else { rgb(0x111214) }),
                    round: 6,
                    shadow: egui::Shadow {
                        offset: [0, 8],
                        blur: 18,
                        spread: 0,
                        color: C::from_black_alpha(110),
                    },
                }
            }
        }
    }
    /// What kind of button was drawn, and how opaque: egui fades the ones
    /// that cannot be pressed.
    fn button(&self, r: &RectShape) -> Option<(Press, f32)> {
        if r.rect.height() < SHORTEST_KEY || r.blur_width > 0. || r.brush.is_some() {
            return None;
        }
        [
            (self.key, Press::Up),
            (self.hover, Press::Hover),
            (self.down, Press::Down),
            (self.chosen, Press::Chosen),
            (self.paint.accent(), Press::Main),
        ]
        .into_iter()
        .find_map(|(fill, press)| Some((press, faded(r.fill, fill)?)))
    }
    /// The colour of a field's hint, or none for any other text. The theme sets
    /// every text in ink, so a usual hint only keeps its colour as the one to
    /// fall back on. A reminder brings its own.
    fn hint_ink(&self, t: &egui::epaint::TextShape, usual: C) -> Option<C> {
        faded(t.fallback_color, self.hint)?;
        let own = self.paint.reminder();
        let reminds = t.galley.job.sections.iter().any(|s| s.format.color == own);
        Some(if reminds { own } else { usual })
    }
    fn dress_all(&self, shapes: &mut [egui::epaint::ClippedShape]) {
        let mut seen = Seen {
            field: Rect::NOTHING,
            bright: Rect::NOTHING,
        };
        for clipped in shapes {
            self.dress(&mut clipped.shape, &mut seen);
        }
    }
    /// Redraws `shape` if a widget drew it.
    fn dress(&self, shape: &mut Shape, seen: &mut Seen) {
        match shape {
            Shape::Vec(list) => {
                for s in list {
                    self.dress(s, seen);
                }
            }
            Shape::Rect(r) if faded(r.fill, self.well).is_some() && r.brush.is_none() => {
                let small = r.rect.width() <= CHECK_BOX && r.rect.height() <= CHECK_BOX;
                if !small && r.rect.height() >= SHORTEST_KEY {
                    r.rect = r.rect.expand2(FIELD_PAD);
                }
                if self.paint.comic() {
                    if r.stroke.width < self.edge.width {
                        r.stroke = self.edge;
                        r.stroke_kind = StrokeKind::Inside;
                    }
                    if small {
                        r.corner_radius = CornerRadius::same(2);
                    } else if r.rect.height() >= TALL_FIELD {
                        r.corner_radius = CornerRadius::same(TALL_ROUND);
                    }
                } else {
                    if !small {
                        seen.field = r.rect;
                    }
                    let mut parts = Vec::new();
                    console::well(&mut parts, r.rect, self.paint);
                    *shape = Shape::Vec(parts);
                }
            }
            Shape::Rect(r) if !self.paint.comic() && r.fill == self.plate => {
                let mut parts = Vec::new();
                console::plate(&mut parts, r.rect, self.paint);
                *shape = Shape::Vec(parts);
            }
            Shape::Rect(r) => {
                let Some((press, opacity)) = self.button(r) else {
                    // A window or list drawn over the field has its own text.
                    if r.fill.is_opaque() && r.rect.intersects(seen.field) {
                        seen.field = Rect::NOTHING;
                    }
                    return;
                };
                let mut parts = Vec::new();
                let mut fill = r.fill;
                if self.paint.comic() && press == Press::Main {
                    fill = MAIN_YELLOW;
                }
                if self.paint.look.night && press == Press::Chosen {
                    fill = CHOSEN_AT_NIGHT;
                    seen.bright = r.rect;
                }
                match self.paint.look.style {
                    Style::Comic => comic::button(&mut parts, r.rect, fill, press, self.edge),
                    Style::Console => console::key(&mut parts, r.rect, press, self.paint),
                }
                if opacity < 1. {
                    for part in &mut parts {
                        egui::epaint::shape_transform::adjust_colors(part, move |c| {
                            *c = c.gamma_multiply(opacity)
                        });
                    }
                }
                *shape = Shape::Vec(parts);
            }
            Shape::Text(t) if self.paint.comic() => {
                let words = t.galley.rect.translate(t.pos.to_vec2());
                if seen.bright.is_positive() && seen.bright.contains_rect(words) {
                    t.override_text_color = Some(ON_BRIGHT);
                } else if let Some(ink) = self.hint_ink(t, self.paint.quiet) {
                    t.override_text_color = Some(ink);
                }
            }
            Shape::Text(t) if seen.field.is_positive() => {
                let words = t.galley.rect.translate(t.pos.to_vec2());
                let field = seen.field;
                if field.expand(1.).contains(words.left_top()) && words.top() < field.bottom() {
                    let hint = self.hint_ink(t, console::DISPLAY_DIM);
                    t.override_text_color = Some(hint.unwrap_or(console::DISPLAY_INK));
                }
            }
            _ => {}
        }
    }
}
/// Opacity of `c` if it is `whole`, either solid or faded by `Ui::disable`.
fn faded(c: C, whole: C) -> Option<f32> {
    if c == whole {
        Some(1.)
    } else if c == whole.gamma_multiply(FADED) {
        Some(FADED)
    } else {
        None
    }
}
/// State of a button in either look.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Up,
    Hover,
    Down,
    /// Switched on, such as the current tab.
    Chosen,
    /// The main action on the page.
    Main,
    MainHover,
    MainDown,
}
impl egui::Plugin for Skin {
    fn debug_name(&self) -> &'static str {
        "look"
    }
    fn output_hook(&mut self, output: &mut FullOutput) {
        self.dress_all(&mut output.shapes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_choice_survives_a_restart() {
        for code in 0..8 {
            assert_eq!(Appearance::from_code(code).code(), code);
        }
        assert_eq!(Appearance::from_code(0), Appearance::default());
    }
    /// The colour in which an empty field ends up printing its hint.
    fn printed(look: Appearance, hint: T) -> C {
        let ctx = egui::Context::default();
        design::fonts(&ctx, look.style);
        theme(&ctx, look.paint());
        let out = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut text = String::new();
                ui.add(egui::TextEdit::multiline(&mut text).hint_text(hint.clone()));
            });
        });
        let ink = |s: &egui::epaint::ClippedShape| match &s.shape {
            Shape::Text(t) if t.galley.text() == hint.text() => t.override_text_color,
            _ => None,
        };
        out.shapes.iter().find_map(ink).expect("No hint")
    }
    #[test]
    fn a_reminder_in_a_field_stands_out_from_its_hint() {
        for code in 0..8 {
            let look = Appearance::from_code(code);
            let p = look.paint();
            let usual = printed(look, T::new("Your answer"));
            let reminder = printed(look, T::new("Write first").color(p.reminder()));
            assert_eq!(reminder, p.reminder(), "{code}");
            assert_ne!(reminder, usual, "{code}");
            let contrast = design::contrast(reminder, Skin::new(p).well);
            assert!(contrast >= 4.5, "{code}: {contrast}");
        }
    }
    #[test]
    fn text_is_readable_in_every_look() {
        for code in 0..8 {
            let p = Appearance::from_code(code).paint();
            for ground in [p.base, p.rail] {
                for ink in [p.ink, p.quiet, p.focus].into_iter().chain(p.stages) {
                    let contrast = design::contrast(ink, ground);
                    assert!(contrast >= 4.5, "{code}: {ink:?} on {ground:?} {contrast}");
                }
            }
        }
    }
}
