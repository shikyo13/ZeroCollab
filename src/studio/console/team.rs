//! The team as a rack: a module for each agent with its lens, display and
//! knobs.
use super::{
    super::{
        crew,
        home::Art,
        presets, start,
        team::{Act, ENGINES, Grid, Grow, Mate, Opening, Setup, effort_name},
    },
    *,
};
use design::{bold, hit, rect};
use egui::Ui;

pub const GRID: Grid = Grid {
    narrowest: 250.,
    gap: 12.,
    shortest: 628.,
    tallest: 660.,
};
/// The page of a team that has nobody yet, low enough for a small window.
pub const INVITING: Grid = Grid::whole(300., 620.);
/// Room between a module's edge and its parts.
const PAD: f32 = 20.;
/// The lens, and the face behind it.
const LENS: f32 = 112.;
const FACE: f32 = 82.;
const KNOB: f32 = 62.;
/// Seconds a knob takes to reach another setting.
const TURN: f32 = 0.25;
/// Print on the display: size, height of a line, and its left edge.
const PRINT: f32 = 14.;
const LINE: f32 = 19.;
const KEY: f32 = 36.;
/// The key beside the lens that takes the agent off the team.
const REMOVE: f32 = 34.;

pub fn unit(ui: &Ui, r: Rect, n: usize, mate: &Mate, art: &Art, p: Paint) -> Option<Act> {
    let g = ui.painter();
    module(g, r, p);
    screws(g, r, p);
    let inner = r.shrink2(vec2(PAD, 14.));
    let number = format!("{:02}", n + 1);
    let lamp = if mate.stopped {
        (RED, true)
    } else {
        (GREEN, mate.working)
    };
    heading(g, inner, [&number, &mate.title(), ""], Some(lamp), p);

    let lens = pos2(inner.center().x, inner.top() + 27. + LENS / 2.);
    eye(g, lens, LENS, mate.look.hue(false), mate.working, p);
    mate.look
        .draw(g, art.head(&mate.name, mate.working).or(p.face), lens, FACE);

    let mut y = lens.y + LENS / 2. + 9.;
    let glass = rect(inner.left(), y, inner.width(), LINE * 7. + 16.);
    print(g, glass, mate, p);
    y = glass.bottom() + 11.;

    let mut act = None;
    if let Some(setup) = &mate.setup {
        act = knobs(ui, inner, y, mate, setup, p);
        y += KNOB + 53.;
        heading(
            g,
            rect(inner.left(), y, inner.width(), 20.),
            ["", "Skills", ""],
            None,
            p,
        );
        y += 26.;
        act = skills(
            ui,
            rect(inner.left(), y, inner.width(), 30.),
            mate,
            setup,
            p,
        )
        .or(act);
        y += 37.;
    }
    heading(
        g,
        rect(inner.left(), y, inner.width(), 20.),
        ["", "Finish", ""],
        None,
        p,
    );
    y += 27.;
    act = finish(ui, inner, y, mate, p).or(act);
    if mate.setup.is_some() {
        act = keys(ui, inner, mate, p).or(act);
    }
    if mate.removable {
        let corner = rect(inner.right() - REMOVE, inner.top() + 29., REMOVE, REMOVE);
        if symbol_key(ui, corner, "Remove", &mate.remove_key(), p) {
            act = Some(Act::Remove);
        }
    }
    act
}
/// What the agent is doing, is for and runs on.
fn print(g: &Painter, r: Rect, mate: &Mate, p: Paint) {
    display(g, r, p);
    let inner = r.shrink2(vec2(13., 9.));
    let g = g.with_clip_rect(inner.expand(3.).intersect(g.clip_rect()));
    let row = |i: usize, rows: usize| {
        let top = inner.top() + i as f32 * LINE;
        rect(inner.left(), top, inner.width(), LINE * rows as f32)
    };
    let now = if mate.stopped { "Stopped" } else { &mate.now };
    let hue = if mate.stopped { RED } else { AMBER };
    lit_text(&g, row(0, 1), &now.to_uppercase(), PRINT, hue, 1);
    let role = if mate.role.is_empty() {
        "No role written"
    } else {
        &mate.role
    };
    lit_written(&g, row(1, 2), role, PRINT, DISPLAY_INK, 2);
    let fact = |i: usize, name: &str, value: &str| {
        let r = row(i, 1);
        let left = egui::Align2::LEFT_TOP;
        let used = lit(&g, r.min, left, name, PRINT, DISPLAY_DIM).width() + 8.;
        let room = rect(r.left() + used, r.top(), r.width() - used, LINE);
        lit_written(&g, room, value, PRINT, DISPLAY_INK, 1);
    };
    let mut next = 3;
    if let Some(setup) = &mate.setup {
        fact(3, "MODEL", &setup.model);
        fact(4, "ACCOUNT", &setup.account);
        next = 5;
    }
    fact(next, "TASKS", &mate.tasks);
    if let Some(turns) = &mate.turns {
        fact(next + 1, "TURNS", turns);
    }
}
/// A knob with its name and value under it. A press goes to the next setting
/// and the other button to the one before; returns which way.
fn dial(
    ui: &Ui,
    at: Pos2,
    who: &str,
    name: &str,
    value: &str,
    stop: (usize, usize),
    p: Paint,
) -> i32 {
    let area = Rect::from_center_size(at + vec2(0., 20.), vec2(110., KNOB + 48.));
    let label = format!("{name} for {who}: {value}");
    let res = hit(ui, area, &label, ("knob", who, name))
        .on_hover_text("Press for the next setting, right-click for the one before");
    let (place, stops) = stop;
    let to = place as f32 / (stops - 1).max(1) as f32;
    let turn = ui
        .ctx()
        .animate_value_with_time(res.id.with("turn"), to, TURN);
    let g = ui.painter();
    knob(g, at, KNOB, turn, stops, p);
    if res.hovered() {
        g.circle_stroke(at, KNOB / 2. + 1., (1.5, ORANGE));
    }
    design::center(
        g,
        at.x,
        at.y + KNOB / 2. + 19.,
        name.to_uppercase(),
        design::caption(12.),
        p.quiet,
    );
    design::center(
        g,
        at.x,
        at.y + KNOB / 2. + 37.,
        value.to_uppercase(),
        bold(14.),
        p.ink,
    );
    i32::from(res.clicked()) - i32::from(res.secondary_clicked())
}
/// The setting `way` steps from `at` among `n`, round and round.
fn step(at: usize, way: i32, n: usize) -> usize {
    (at as i32 + way).rem_euclid(n as i32) as usize
}
fn knobs(ui: &Ui, inner: Rect, top: f32, mate: &Mate, setup: &Setup, p: Paint) -> Option<Act> {
    let y = top + KNOB / 2. + 6.;
    let quarter = inner.width() / 4.;
    let who = &mate.name;
    let mut act = None;
    let stop = (setup.engine, ENGINES.len());
    let at = pos2(inner.left() + quarter, y);
    let way = dial(ui, at, who, "Provider", setup.provider(), stop, p);
    if way != 0 {
        act = Some(Act::Provider(step(setup.engine, way, ENGINES.len())));
    }
    let levels = setup.efforts();
    let at = pos2(inner.right() - quarter, y);
    let value = if levels.len() > 1 {
        effort_name(&setup.effort)
    } else {
        "Set by server".into()
    };
    let way = dial(
        ui,
        at,
        who,
        "Effort",
        &value,
        (setup.level(), levels.len()),
        p,
    );
    if way != 0 && levels.len() > 1 {
        let level = levels[step(setup.level(), way, levels.len())];
        act = Some(Act::Effort(level.to_owned()));
    }
    act
}
/// The skills in use, each with its lamp, and the key that opens them.
fn skills(ui: &Ui, r: Rect, mate: &Mate, setup: &Setup, p: Paint) -> Option<Act> {
    const MANAGE: f32 = 84.;
    let g = ui.painter();
    let key = Rect::from_min_max(pos2(r.right() - MANAGE, r.top()), r.max);
    lamp(
        g,
        pos2(r.left() + 6., r.center().y),
        4.,
        GREEN,
        !setup.skills.is_empty(),
    );
    let words = rect(
        r.left() + 20.,
        r.top(),
        r.width() - MANAGE - 30.,
        r.height(),
    );
    design::line_in(g, words, &setup.skills(), design::caption(13.), p.ink);
    let name = format!("Skills for {}", mate.name);
    legend(ui, key, "Manage", &name, false, p).then_some(Act::Skills)
}
/// The three robots and the finishes they come in.
fn finish(ui: &Ui, inner: Rect, top: f32, mate: &Mate, p: Paint) -> Option<Act> {
    const SWATCH: f32 = 22.;
    const ROBOT: f32 = 34.;
    let mut act = None;
    let mut choice = |r: Rect, name: &str, look: crew::Look| {
        let full = mate.look_key(name, look);
        let res = hit(ui, r, &full, ("finish", &full)).on_hover_text(name);
        if res.clicked() {
            act = Some(Act::Look(look));
        }
        if look == mate.look {
            Some(p.ink)
        } else {
            res.hovered().then_some(p.quiet)
        }
    };
    let g = ui.painter();
    for (i, shell) in crew::SHELLS.iter().enumerate() {
        let r = rect(inner.left() + i as f32 * (ROBOT + 6.), top, ROBOT, ROBOT);
        let look = mate.look.on(i);
        let ring = choice(r, shell, look);
        look.draw(g, p.face, r.center(), ROBOT - 6.);
        if let Some(c) = ring {
            g.circle_stroke(r.center(), ROBOT / 2., (2., c));
        }
    }
    let left = inner.left() + 3. * (ROBOT + 6.) + 8.;
    let across = ((inner.right() - left) / 5.).min(SWATCH + 8.);
    for (i, (name, look)) in mate.look.finishes().enumerate() {
        let at = pos2(
            left + (i % 5) as f32 * across + SWATCH / 2.,
            top + (i / 5) as f32 * (SWATCH + 6.) + 4.,
        );
        let ring = choice(
            Rect::from_center_size(at, Vec2::splat(SWATCH + 2.)),
            name,
            look,
        );
        g.circle(
            at,
            SWATCH / 2. - 2.,
            look.hue(false),
            (1., C::from_black_alpha(90)),
        );
        if let Some(c) = ring {
            g.circle_stroke(at, SWATCH / 2. + 1., (2., c));
        }
    }
    act
}
fn keys(ui: &Ui, inner: Rect, mate: &Mate, p: Paint) -> Option<Act> {
    const STOP: f32 = 84.;
    let who = &mate.name;
    let top = inner.bottom() - KEY;
    let wide = rect(inner.left(), top, inner.width() - STOP - 10., KEY);
    let name = format!("Customize {who}");
    if legend(ui, wide, "Role and model", &name, false, p) {
        return Some(Act::Settings);
    }
    let word = if mate.stopped { "Resume" } else { "Stop" };
    let r = rect(inner.right() - STOP, top, STOP, KEY);
    let name = format!("{word} for {who}");
    legend(ui, r, word, &name, mate.stopped, p).then_some(Act::Halt)
}

/// Keys in the empty bay: their size, the room between two and around them.
const BAY_KEY: Vec2 = vec2(156., 44.);
const BAY_GAP: f32 = 12.;
const BAY_PAD: f32 = 22.;

/// Size of the empty bay, which can have a key for the presets too.
pub fn opening(with_presets: bool) -> Opening {
    let more = |side: f32| {
        if with_presets { side + BAY_GAP } else { 0. }
    };
    Opening {
        stacked: BAY_KEY.y + more(BAY_KEY.y) + BAY_PAD * 2.,
        low: BAY_KEY.y + BAY_PAD * 2.,
        line: BAY_KEY.x + more(BAY_KEY.x) + BAY_PAD * 2.,
    }
}
/// The empty bay at the end of the rack, with a key for the presets when they
/// have no other place: under the first one, or beside it in a `low` bay.
pub fn slot(ui: &mut Ui, r: Rect, low: bool, with_presets: bool, p: Paint) -> Option<Grow> {
    let r = r.shrink(1.);
    let edge = Stroke::new(2_f32, design::alpha(p.ink, 90));
    let corners = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
        r.left_top(),
    ];
    ui.painter()
        .extend(Shape::dashed_line(&corners, edge, 7., 5.));
    let mut key = Rect::from_center_size(r.center(), BAY_KEY);
    if with_presets {
        let next = if low { Vec2::X } else { Vec2::Y } * (BAY_KEY + Vec2::splat(BAY_GAP));
        let second = key.translate(next / 2.);
        key = key.translate(-next / 2.);
        if legend(ui, second, presets::NAME, presets::NAME, false, p) {
            return Some(Grow::Presets);
        }
    }
    legend(ui, key, "+ Add teammate", "Add teammate", false, p).then_some(Grow::Add)
}

/// The whole page of a team that has nobody yet: a module whose lenses are
/// dark. With `known` teams kept as presets there is a key for them too.
pub fn invite(ui: &mut Ui, r: Rect, known: bool, p: Paint) -> Option<Grow> {
    const LENSES: usize = 3;
    const GLASS: Vec2 = vec2(470., 70.);
    const KEY: Vec2 = vec2(220., 46.);
    const GAP: f32 = 18.;
    let g = ui.painter();
    module(g, r, p);
    screws(g, r, p);
    let inner = r.shrink2(vec2(PAD, 14.));
    heading(
        g,
        inner,
        ["00", "Team", "Nobody yet"],
        Some((GREEN, false)),
        p,
    );
    // Lenses, display and key stand together in the middle. A low window
    // gets smaller lenses, so the key stays in sight.
    let below = inner.with_min_y(inner.top() + 26.);
    let lens = LENS.min(below.height() - GLASS.y - KEY.y - GAP * 2.);
    let tall = lens + GLASS.y + KEY.y + GAP * 2.;
    let top = below.center().y - tall / 2.;
    let apart = lens * 1.3;
    for i in 0..LENSES {
        let x = inner.center().x + (i as f32 - (LENSES - 1) as f32 / 2.) * apart;
        eye(g, pos2(x, top + lens / 2.), lens, GREEN, false, p);
    }
    let size = vec2(GLASS.x.min(inner.width()), GLASS.y);
    let glass =
        Rect::from_center_size(pos2(inner.center().x, top + lens + GAP + size.y / 2.), size);
    display(g, glass, p);
    lit_text(
        g,
        glass.shrink2(vec2(16., 14.)),
        start::INVITATION,
        15.,
        AMBER,
        4,
    );
    let key = Rect::from_center_size(
        pos2(inner.center().x, glass.bottom() + GAP + KEY.y / 2.),
        KEY,
    );
    let aside = if known { (KEY.x + GAP) / 2. } else { 0. };
    let first = key.translate(vec2(-aside, 0.));
    let add = design::action(ui, first, "Add teammate", "", p, true);
    let second = key.translate(vec2(aside, 0.));
    if known && design::action(ui, second, presets::OFFER, "", p, false) {
        return Some(Grow::Presets);
    }
    add.then_some(Grow::Add)
}
