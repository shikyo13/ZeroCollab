//! Chat as a comic: agents speak from the left, the owner from the right.
use super::{
    super::{
        chat::{Post, Tap, Typing},
        prose::{self, Face},
    },
    *,
};
use design::{alpha, bold};

/// Size of a speaker's face, and the room it takes beside a balloon.
const MUG: f32 = 46.;
const SPEAKER: f32 = MUG + 26.;
/// Widest balloon, and the narrowest that holds its controls.
const MOST: f32 = 760.;
const LEAST: f32 = 300.;
const PAD: Vec2 = vec2(19., 11.);

pub fn post(ui: &mut Ui, m: &Post, p: Paint) -> Option<Tap> {
    let c = Palette::new(p.look);
    let room = ui.available_width() - 14.;
    let most = (room - SPEAKER - 30.).min(MOST) - PAD.x * 2.;
    let face = Face {
        body: hand(16.5),
        bold: bold(16.5),
        code: FontId::monospace(13.5),
        ink: c.words,
        shade: alpha(c.words, 22),
    };
    let words = ui.painter().layout_job(prose::layout(m.text, &face, most));
    let width = words.size().x.max(LEAST.min(most)) + PAD.x * 2.;
    let top = ui.cursor().min + vec2(0., 5.);
    let left = if m.mine {
        top.x + room - SPEAKER - width
    } else {
        top.x + SPEAKER
    };
    let back = ui.painter().add(Shape::Noop);
    let inside = Rect::from_min_size(
        pos2(left + PAD.x, top.y + PAD.y),
        vec2(width - PAD.x * 2., f32::INFINITY),
    );
    let shown = ui.scope_builder(egui::UiBuilder::new().max_rect(inside), |ui| {
        ui.spacing_mut().item_spacing.y = 3.;
        ui.horizontal(|ui| {
            let hue = m.look.map_or(c.red, |l| l.hue(c.day()));
            ui.label(
                egui::RichText::new(m.name())
                    .font(lettering(16.5))
                    .color(hue),
            );
            ui.label(egui::RichText::new(&m.age).size(13.).color(p.quiet));
            if m.quoted {
                ui.label(
                    egui::RichText::new("Quoted")
                        .font(lettering(13.))
                        .color(c.red),
                );
            }
        });
        ui.label(words);
        m.controls(ui, p.quiet)
    });
    let r = Rect::from_min_max(
        pos2(left, top.y),
        pos2(left + width, shown.response.rect.bottom() + PAD.y - 2.),
    );
    let tail = if m.mine { Tail::Right } else { Tail::Left };
    ui.painter().set(back, balloon_parts(r, tail, &c));
    let x = if m.mine {
        top.x + room - MUG / 2.
    } else {
        top.x + MUG / 2. + 2.
    };
    let at = pos2(x, top.y + MUG / 2. + 1.);
    match m.look {
        Some(look) => mug(ui.painter(), at, MUG, look, p, &c),
        None => you(
            ui.painter(),
            at,
            MUG,
            if m.mine { "user" } else { m.who },
            &c,
        ),
    }
    let bottom = r.bottom().max(at.y + MUG / 2.) + 7.;
    ui.advance_cursor_after_rect(Rect::from_min_max(top, pos2(top.x + room, bottom)));
    shown.inner
}
/// An agent that is answering: what it is doing, with hopping dots.
pub fn typing(ui: &mut Ui, t: &Typing, clock: f32, p: Paint) {
    let c = Palette::new(p.look);
    let r = design::block(ui, MUG + 12.);
    let g = ui.painter();
    mug(
        g,
        r.left_center() + vec2(MUG / 2. + 2., 0.),
        MUG,
        t.look,
        p,
        &c,
    );
    let words = format!("{}: {}", t.who, t.status);
    let at = pos2(r.left() + SPEAKER, r.top() + 5.);
    let said = balloon(g, at, &words, r.width() - SPEAKER - 90., Tail::Left, &c);
    live::hopping_dots(g, said.right_center() + vec2(40., 0.), clock, &c);
}
