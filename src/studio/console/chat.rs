//! Chat as a printed log: paper out of a slot, one entry after another.
use super::{
    super::{
        chat::{Post, Tap, Typing},
        prose::{self, Face},
    },
    *,
};
use design::{alpha, bold, rect};

/// Room for the speaker's face, and around the print.
const FACE: f32 = 32.;
const MARGIN: f32 = 20.;
/// Longest line of print.
pub const LINE: f32 = 900.;

/// A key that opens a chat, with a short note at its right.
pub fn room(g: &Painter, r: Rect, press: Press, name: &str, note: &str, p: Paint) {
    cap(g, r, press, p);
    let room = r.shrink2(vec2(13., 0.));
    let mut right = room.right();
    if !note.is_empty() {
        right = design::right(g, right, r.center().y, note, bold(12.5), p.quiet) - 6.;
    }
    let line = rect(room.left(), r.top(), right - room.left(), r.height());
    design::line_in(g, line, name, bold(15.), p.ink);
}
/// A key that addresses an agent, with what it is doing.
pub fn mate(g: &Painter, r: Rect, press: Press, m: &super::super::home::Member, p: Paint) {
    const FACE: f32 = 34.;
    cap(g, r, press, p);
    m.look
        .draw(g, p.face, r.left_center() + vec2(25., 0.), FACE);
    let x = r.left() + 50.;
    design::label(g, x, r.top() + 14., m.title(), bold(15.), p.ink);
    let status = rect(x, r.top() + 23., r.right() - x - 8., 18.);
    let small = egui::FontId::proportional(13.);
    design::text_rect(g, status, &m.status(), small, p.quiet, 1);
}

/// The sheet the messages are printed on.
pub fn paper(g: &Painter, r: Rect, p: Paint) {
    let slot = Rect::from_min_size(r.min, vec2(r.width(), SLOT));
    if let Some(kit) = p.kit {
        g.add(kit.stretch(&sheet::SLOT, slot));
    }
    let page = Rect::from_min_max(r.min + vec2(INSET, SLOT / 2.), r.max - vec2(INSET, 0.));
    g.add(
        RectShape::filled(page.translate(vec2(0., 5.)), 0., C::from_black_alpha(64))
            .with_blur_width(10.),
    );
    g.rect_filled(page, 0., PAPER);
    // The sheet curls away at its sides and comes out of the slot's shadow.
    let curl = page.width() * 0.04;
    let (dark, clear) = (C::from_black_alpha(16), C::TRANSPARENT);
    g.add(across(page.with_max_x(page.left() + curl), dark, clear));
    g.add(across(page.with_min_x(page.right() - curl), clear, dark));
    let shade = page.with_max_y(page.top() + 10.);
    g.add(design::blend(shade, C::from_black_alpha(90), C::TRANSPARENT));
}
/// Colour of the printer's paper, height of its slot, and how far the paper
/// sits in from the slot's ends.
const PAPER: C = C::from_rgb(0xf7, 0xf4, 0xec);
const SLOT: f32 = 14.;
pub const INSET: f32 = 26.;
/// Where the messages go: on the paper, below the slot.
pub fn print_area(r: Rect) -> Rect {
    Rect::from_min_max(r.min + vec2(INSET, SLOT), r.max - vec2(INSET, 0.))
}
/// Quiet print that still reads on the paper.
const FAINT: C = C::from_rgb(0x65, 0x5f, 0x52);

/// How the words on the paper are set.
pub fn face() -> Face {
    Face {
        body: mono(13.5),
        bold: egui::FontId::new(16., design::bold(16.).family),
        code: mono(12.5),
        ink: TAPE_INK,
        shade: alpha(TAPE_INK, 20),
    }
}
pub fn post(ui: &mut egui::Ui, m: &Post, p: Paint) -> Option<Tap> {
    let start = ui.cursor().min + vec2(MARGIN, 12.);
    let width = ui.available_width() - MARGIN * 2. - 8.;
    let left = start.x + FACE + 12.;
    let column = (width - FACE - 12.).min(LINE);
    let inside = Rect::from_min_size(pos2(left, start.y), vec2(column, f32::INFINITY));
    let shown = ui.scope_builder(egui::UiBuilder::new().max_rect(inside), |ui| {
        ui.spacing_mut().item_spacing.y = 4.;
        ui.horizontal(|ui| {
            let name = egui::RichText::new(m.name()).font(design::bold(16.));
            ui.label(name.color(TAPE_INK));
            ui.label(egui::RichText::new(&m.age).font(mono(12.)).color(FAINT));
            if m.quoted {
                let mark = egui::RichText::new("Quoted").font(design::bold(13.));
                ui.label(mark.color(rgb(0xa33c00)));
            }
        });
        let words = ui
            .painter()
            .layout_job(prose::layout(m.text, &face(), column));
        ui.label(words);
        m.controls(ui, FAINT)
    });
    let at = start + Vec2::splat(FACE / 2.);
    speaker(ui.painter(), at, m.look, &m.name(), p);
    let bottom = shown.response.rect.bottom().max(at.y + FACE / 2.) + 9.;
    let right = start.x + width;
    ui.painter().extend(Shape::dashed_line(
        &[pos2(start.x, bottom), pos2(right, bottom)],
        Stroke::new(1_f32, alpha(TAPE_INK, 70)),
        4.,
        4.,
    ));
    ui.advance_cursor_after_rect(Rect::from_min_max(start, pos2(right, bottom)));
    shown.inner
}
fn speaker(g: &Painter, at: Pos2, look: Option<crew::Look>, name: &str, p: Paint) {
    if let Some(look) = look {
        look.draw(g, p.face, at, FACE + 4.);
        return;
    }
    g.circle_filled(at, FACE / 2., TAPE_INK);
    let word: String = if name == "You" {
        name.into()
    } else {
        name.chars().take(1).collect()
    };
    design::center(g, at.x, at.y, word, design::bold(13.), TAPE);
}
/// An agent that is answering, and what it is doing.
pub fn typing(ui: &mut egui::Ui, t: &Typing, p: Paint) {
    let r = design::block(ui, FACE + 20.);
    let g = ui.painter();
    let at = r.left_center() + vec2(MARGIN + FACE / 2., 0.);
    speaker(g, at, Some(t.look), &t.who, p);
    let x = at.x + FACE / 2. + 12.;
    lamp(g, pos2(x + 5., at.y), 4., GREEN, true);
    let words = format!("{}: {}", t.who, t.status);
    design::label(g, x + 20., at.y, words, mono(13.), TAPE_INK);
}
