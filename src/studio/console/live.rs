//! Live as an instrument rack: a module for each agent with the figures and
//! timeline of its turn, and the exchange log.
use super::{
    super::{
        pace::{Chart, timeline},
        stage::{Act, Seat, Show},
    },
    *,
};
use design::{hit, rect};

const GAP: f32 = 12.;
const PAD: f32 = 20.;
/// Narrowest agent module.
const SCOPE: f32 = 290.;
/// Height of an agent's module, and of its timeline.
const TALL: f32 = 380.;
const SCREEN: f32 = 116.;
const LOG_ROWS: usize = 9;
const LOG_ROW: f32 = 21.;
/// Height of one row of keys above the log.
const LOG_KEYS: f32 = 44.;
/// Size of an agent's face, and of the printed name beside it.
const FACE: f32 = 42.;
const NAME: f32 = 16.;

/// Draws the rack. `tools` lays out the keys that choose what it shows.
pub fn draw(
    ui: &mut egui::Ui,
    show: &Show,
    p: Paint,
    tools: impl FnOnce(&mut egui::Ui),
) -> Option<Act> {
    let start = ui.cursor().min;
    let width = ui.available_width();
    let n = show.seats.len().max(1);
    let columns = (((width + GAP) / (SCOPE + GAP)) as usize).clamp(1, n.min(4));
    let w = (width - GAP * (columns - 1) as f32) / columns as f32;
    let mut act = None;
    for (i, s) in show.seats.iter().enumerate() {
        let r = rect(
            start.x + (i % columns) as f32 * (w + GAP),
            start.y + (i / columns) as f32 * (TALL + GAP),
            w,
            TALL,
        );
        if ui.is_rect_visible(r) {
            act = scope(ui, r, s, p).or(act);
        }
    }
    let y = start.y + n.div_ceil(columns) as f32 * (TALL + GAP);
    if show.flight < 1.
        && show.art.moving
        && let Some(x) = show.exchanges.first()
    {
        // A cable plugs in while work passes from one agent to another.
        let socket = |id: &str| {
            let i = show.seats.iter().position(|s| s.id == id)?;
            let x = start.x + (i % columns) as f32 * (w + GAP) + w / 2.;
            Some(pos2(x, start.y + (i / columns) as f32 * (TALL + GAP) + 26.))
        };
        if let (Some(a), Some(b)) = (socket(&x.from), socket(&x.to)) {
            let hue = show.crew.look(&x.from).hue(false);
            cable(ui.painter(), a, b, hue, Some(show.flight));
        }
    }
    let rows = show.events.len().clamp(1, LOG_ROWS) as f32;
    // The keys take more rows in a narrow window. Their height is known once
    // they are laid out, so a new one counts from the next pass on.
    let id = ui.id().with("log-keys");
    let tall = ui.data(|d| d.get_temp(id)).unwrap_or(LOG_KEYS);
    let r = rect(start.x, y, width, 70. + tall + rows * LOG_ROW);
    module(ui.painter(), r, p);
    screws(ui.painter(), r, p);
    let inner = r.shrink2(vec2(PAD, 14.));
    heading(ui.painter(), inner, ["", "Exchange log", ""], None, p);
    let keys = rect(inner.left(), inner.top() + 26., inner.width(), tall);
    let laid = ui.scope_builder(egui::UiBuilder::new().max_rect(keys), tools);
    let needs = laid.response.rect.height().max(LOG_KEYS);
    if needs != tall {
        ui.data_mut(|d| d.insert_temp(id, needs));
        ui.ctx()
            .request_discard("the keys above the log need other room");
    }
    let glass = Rect::from_min_max(pos2(inner.left(), keys.bottom() + 4.), inner.max);
    display(ui.painter(), glass, p);
    let lines = glass.shrink2(vec2(10., 7.));
    act = home::event_log(ui, lines, show.events.iter().copied(), LOG_ROW)
        .filter(|id| show.board.all.contains_key(id))
        .map(Act::Open)
        .or(act);
    ui.advance_cursor_after_rect(Rect::from_min_max(start, r.max));
    act
}
fn scope(ui: &egui::Ui, r: Rect, s: &Seat, p: Paint) -> Option<Act> {
    let g = ui
        .painter()
        .with_clip_rect(r.expand(6.).intersect(ui.clip_rect()));
    module(&g, r, p);
    screws(&g, r, p);
    let inner = r.shrink2(vec2(PAD, 14.));
    let hue = s.look.hue(false);
    s.look.draw(&g, p.face, inner.min + vec2(20., 16.), FACE);
    let y = inner.top() + 17.;
    let end = design::label(
        &g,
        inner.left() + 50.,
        y,
        s.name(),
        design::tape(NAME),
        p.ink,
    );
    let lit = if s.running { GREEN } else { AMBER };
    lamp(&g, pos2(end + 16., y), 5., lit, s.running);

    let mut act = None;
    let task = rect(inner.left(), inner.top() + 40., inner.width(), 24.);
    let res = hit(ui, task, &s.target, ("seat", &s.id)).on_hover_text(&s.target);
    if res.clicked() {
        act = Some(match &s.task {
            Some(id) => Act::Open(id.clone()),
            None => Act::Follow(s.id.clone()),
        });
    }
    let c = if res.hovered() { p.focus } else { p.ink };
    design::line_in(&g, task, &s.title, design::bold(14.), c);

    let mut y = task.bottom() + 4.;
    if let Some(pace) = &s.pace {
        let row = rect(inner.left(), y, inner.width(), READOUT);
        let c = if pace.quiet() { ORANGE } else { AMBER };
        readouts(&g, row, &pace.facts(), c, p);
        y = row.bottom() + 8.;
    }
    let screen = rect(inner.left(), y, inner.width(), SCREEN);
    if let Some(picture) = &s.picture {
        display(&g, screen, p);
        let size = picture.size_vec2();
        let area = screen.shrink(6.);
        let fit = (area.width() / size.x).min(area.height() / size.y);
        let at = Rect::from_center_size(area.center(), size * fit);
        g.image(picture.id(), at, WHOLE, C::WHITE);
        if hit(ui, at, "Enlarge preview", ("proof", &s.id)).clicked() {
            act = Some(Act::Enlarge(picture.clone()));
        }
        y = screen.bottom() + 8.;
    } else if let Some(pace) = &s.pace {
        display(&g, screen, p);
        let chart = Chart {
            ink: DISPLAY_INK,
            dim: DISPLAY_DIM,
            grid: rgb(0x2b2c2f),
            mark: hue,
            font: mono(11.),
        };
        timeline(&g, screen.shrink2(vec2(10., 7.)), pace, &chart);
        y = screen.bottom() + 8.;
    }

    // What it says, on its own display.
    let words = Rect::from_min_max(pos2(inner.left(), y), inner.max - vec2(0., 4.));
    display(&g, words, p);
    let text = words.shrink2(vec2(10., 8.));
    let heads = if s.sealed {
        "Sealed"
    } else if s.silent {
        "Doing"
    } else {
        "Latest"
    };
    design::label(
        &g,
        text.left(),
        text.top() + 6.,
        heads,
        mono(11.5),
        DISPLAY_DIM,
    );
    let body = Rect::from_min_max(text.min + vec2(0., 17.), text.max);
    let rows = (body.height() / 17.) as usize;
    let colour = if s.sealed { AMBER } else { DISPLAY_INK };
    let said = motion::typed(ui.ctx(), egui::Id::new(("live says", &s.id)), &s.says);
    design::text_rect(&g, body, &said, mono(12.5), colour, rows);
    let about = format!("Read @{}'s full response", s.id);
    if hit(ui, words, &about, ("say", &s.id))
        .on_hover_text(&s.says)
        .clicked()
    {
        act = Some(Act::Read(s.id.clone()));
    }
    act
}
