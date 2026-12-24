//! The team as trading cards: the agent on the front, its settings on the back.
use super::{
    super::{
        crew,
        home::Art,
        poses::{Pose, Robot},
        presets, start,
        team::{Act, Grid, Grow, Mate, Opening, Setup, effort_name},
        turning::turned,
    },
    *,
};
use design::{alpha, hit, rect};
use std::f32::consts::PI;

pub const GRID: Grid = Grid {
    narrowest: 236.,
    gap: 18.,
    shortest: 604.,
    tallest: 700.,
};
/// The empty place at the end of the team.
pub const OPENING: Opening = Opening {
    stacked: 216.,
    low: 88.,
    line: 470.,
};
/// The page of a team that has nobody yet.
pub const INVITING: Grid = Grid::whole(440., 620.);
/// Seconds a card takes to turn, and how far it swings past the end.
const TURNING: f32 = 0.7;
const SWING: f32 = 0.9;
/// Border in the agent's colour, and rounding of the card and its frame.
const BORDER: f32 = 14.;
const ROUND: f32 = 12.;
const FRAME_ROUND: f32 = 6.;
const SHADOW: f32 = 5.;
/// The picture, and the robot in it.
const PORTRAIT: f32 = 210.;
const ROBOT: f32 = 196.;
/// Degrees each ray behind the robot covers, and from one to the next.
const RAYS: (f32, f32) = (5., 12.);
const RAY_INK: u8 = 115;
/// Lettering of the name, a row's label and its value.
const NAME: f32 = 30.;
const LABEL: f32 = 16.;
const VALUE: f32 = 16.5;
/// Height of a line of either, and room under a row.
const LINE: f32 = 23.;
const AFTER: f32 = 5.;
/// Lettering over a group of settings, and of a setting.
const GROUP: f32 = 21.;
const OPTION: f32 = 16.;
const OPTION_HEIGHT: f32 = 31.;
/// Room beside the words, and between the name and the first of them.
const PAD: f32 = 13.;
const UNDER_NAME: f32 = 4.;

/// Position of a turn at `t` from 0 to 1, swinging past the end and back.
fn swing(t: f32) -> f32 {
    let u = t - 1.;
    1. + (SWING + 1.) * u.powi(3) + SWING * u * u
}

pub fn card(ui: &mut Ui, r: Rect, mate: &Mate, open: bool, art: &Art, p: Paint) -> Option<Act> {
    let c = Palette::new(p.look);
    let time = if art.moving { TURNING } else { 0. };
    let id = ui.id().with(("card", &mate.name));
    let t = ui
        .ctx()
        .animate_value_with_time(id, f32::from(u8::from(open)), time);
    // The same swing both ways.
    let t = if open { swing(t) } else { 1. - swing(1. - t) };
    let angle = t * PI;
    let body = Rect::from_min_max(r.min, r.max - Vec2::splat(SHADOW));
    if angle.cos() >= 0. {
        turned(ui, body, angle, |ui| front(ui, body, mate, art, p, &c))
    } else {
        turned(ui, body, angle - PI, |ui| back(ui, body, mate, p, &c))
    }
}
/// The board of the card. Returns the white frame inside its border.
fn board(g: &Painter, r: Rect, mate: &Mate, c: &Palette) -> Rect {
    g.rect_filled(r.translate(Vec2::splat(SHADOW)), ROUND, c.ink);
    let hue = mate.look.hue(false);
    g.rect(r, ROUND, hue, (4., c.ink), StrokeKind::Inside);
    let frame = r.shrink(BORDER);
    g.rect_filled(frame, FRAME_ROUND, c.balloon);
    frame
}
/// The key in the corner that turns the card.
fn turn_key(ui: &Ui, frame: Rect, word: &str, mate: &Mate, c: &Palette) -> bool {
    const SIZE: Vec2 = vec2(82., 34.);
    let r = Rect::from_min_size(frame.right_top() + vec2(-SIZE.x - 5., 5.), SIZE);
    // Turning a card over is how an agent is set up.
    let name = format!("Customize {}", mate.name);
    let res = hit(ui, r, &name, ("turn", &mate.name, word)).on_hover_text(word);
    let fill = if res.hovered() { c.yellow } else { c.balloon };
    let ink = if res.hovered() { c.ink } else { c.words };
    let g = ui.painter();
    g.rect(r, 0., fill, (2.5, c.ink), StrokeKind::Inside);
    design::center(
        g,
        r.center().x,
        r.center().y,
        word.to_uppercase(),
        lettering(16.),
        ink,
    );
    res.clicked()
}

fn front(ui: &Ui, r: Rect, mate: &Mate, art: &Art, p: Paint, c: &Palette) -> Option<Act> {
    let g = ui.painter();
    let frame = board(g, r, mate, c);
    let hue = mate.look.hue(false);
    let picture = Rect::from_min_size(frame.min, vec2(frame.width(), PORTRAIT));
    {
        let g = g.with_clip_rect(picture.intersect(g.clip_rect()));
        g.rect_filled(picture, FRAME_ROUND, c.wash(hue));
        let rays_ink = alpha(C::WHITE, if c.day() { RAY_INK } else { RAY_INK / 4 });
        rays(
            &g,
            picture,
            picture.center(),
            RAYS,
            art.clock * RAY_SPEED,
            rays_ink,
        );
        let pose = [Pose::Idea, Pose::Cheer, Pose::Check][usize::from(mate.look.shape()).min(2)];
        let feet = pos2(picture.center().x - 8., picture.bottom() + 4.);
        let robot = Robot {
            pose,
            look: mate.look,
            feet,
            height: ROBOT,
            flip: false,
            life: art.life(g.ctx(), &mate.name, pose, mate.working),
        };
        art.poses.draw(&g, &robot);
    }
    g.hline(picture.x_range(), picture.bottom(), (3., c.ink));
    g.rect_stroke(frame, FRAME_ROUND, (3., c.ink), StrokeKind::Inside);
    let plate = nameplate(
        g,
        pos2(frame.center().x, picture.bottom()),
        frame.width(),
        &mate.title(),
        c,
    );

    let area = Rect::from_min_max(
        pos2(frame.left() + PAD, plate.bottom() + UNDER_NAME),
        frame.max - Vec2::splat(10.),
    );
    // Every row has a line. Long values take a second one while the card has
    // room left over, so that the last row stays on it.
    let lines = 2 + usize::from(mate.turns.is_some()) + if mate.setup.is_some() { 5 } else { 0 };
    let mut spare = area.height() - lines as f32 * (LINE + AFTER);
    let mut y = area.top();
    let mut row = |label: &str, value: &str| {
        let at = pos2(area.left(), y);
        let rows = if spare < LINE { 1 } else { 2 };
        let tall = stat(g, at, area.width(), label, value, rows, p, c);
        spare -= tall - LINE;
        y += tall + AFTER;
        y
    };
    row("Now", if mate.stopped { "Stopped" } else { &mate.now });
    row("Tasks", &mate.tasks);
    if let Some(turns) = &mate.turns {
        row("Turns", turns);
    }
    if let Some(setup) = &mate.setup {
        row("Provider", setup.provider());
        row("Account", &setup.account);
        row("Skills", &setup.skills());
        y = row("Model", &setup.model);
        y += effort(g, pos2(area.left(), y), area.width(), setup, hue, p, c) + AFTER;
    }
    if mate.setup.is_some() {
        let words = if mate.role.is_empty() {
            "No role yet. Turn the card over to write one."
        } else {
            &mate.role
        };
        role(g, area, y + 4., words, c);
    }
    turn_key(ui, frame, "Turn over", mate, c).then_some(Act::Turn)
}
/// The tilted yellow plate with the agent's name. The wider it is, the lower
/// its left end hangs. Returns its upright bounds.
fn nameplate(g: &Painter, at: Pos2, width: f32, name: &str, c: &Palette) -> Rect {
    const TILT: f32 = -0.035;
    let half = vec2(width / 2. - 12., 19.);
    let plate = tilted_box(g, at, half, (0., TILT), c.yellow, c.ink);
    let mut size = NAME;
    let mut words = g.layout_job(lettered(name, size, c.ink, 0.06));
    if words.size().x > half.x * 2. - 16. {
        size *= (half.x * 2. - 16.) / words.size().x;
        words = g.layout_job(lettered(name, size, c.ink, 0.06));
    }
    let origin = at - words.size() / 2.;
    g.add(TextShape::new(origin, words, c.ink).with_angle_and_anchor(TILT, Align2::CENTER_CENTER));
    plate
}
/// A lettered label with its value written after it. Returns its height.
#[allow(clippy::too_many_arguments)]
fn stat(
    g: &Painter,
    at: Pos2,
    width: f32,
    label: &str,
    value: &str,
    rows: usize,
    p: Paint,
    c: &Palette,
) -> f32 {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    job.wrap.max_rows = rows;
    let word = |font: FontId, color: C, height: Option<f32>| egui::TextFormat {
        valign: egui::Align::BOTTOM,
        line_height: height,
        ..egui::TextFormat::simple(font, color)
    };
    job.append(
        &label.to_uppercase(),
        0.,
        word(lettering(LABEL), p.quiet, None),
    );
    job.append(value, 7., word(hand(VALUE), c.words, Some(LINE)));
    let words = g.layout_job(job);
    let height = words.size().y;
    g.galley(at, words, c.words);
    height
}
/// Effort as boxes filled up to the chosen level. Returns its height.
fn effort(g: &Painter, at: Pos2, width: f32, setup: &Setup, hue: C, p: Paint, c: &Palette) -> f32 {
    /// A box with the gap after it: its usual width, and the least.
    const STEP: (f32, f32) = (14., 7.);
    const GAP: f32 = 2.;
    const TALL: f32 = 12.;
    /// Room between the boxes and the word.
    const BESIDE: f32 = 5.;
    let word = g.layout_no_wrap(effort_name(&setup.effort), hand(VALUE), c.words);
    let levels = setup.efforts().len() - 1;
    let y = at.y + LINE / 2.;
    let mut x = design::label(g, at.x, y, "EFFORT", lettering(LABEL), p.quiet) + 7.;
    // The boxes give way to a long word on a narrow card.
    let room = at.x + width - x - BESIDE - word.size().x;
    let step = (room / levels.max(1) as f32).clamp(STEP.1, STEP.0);
    for i in 0..levels {
        let r = rect(x, y - TALL / 2., step - GAP, TALL);
        let fill = if i < setup.level() { hue } else { c.balloon };
        g.rect(r, 0., fill, (2., c.ink), StrokeKind::Inside);
        x += step;
    }
    if levels > 0 {
        x += BESIDE;
    }
    g.galley(pos2(x, y - word.size().y / 2.), word, c.words);
    LINE
}
/// What the agent is for, in a yellow box at the foot of the card.
fn role(g: &Painter, area: Rect, from: f32, words: &str, c: &Palette) {
    const LINE: f32 = 20.;
    const INSIDE: Vec2 = vec2(10., 6.);
    /// The lettering stands at the foot of its line. This centres it.
    const RAISED: Vec2 = vec2(0., 3.);
    let rows = ((area.bottom() - from - INSIDE.y * 2.) / LINE).floor();
    if rows < 1. {
        return;
    }
    let width = area.width() + 4. - INSIDE.x * 2.;
    let mut job = LayoutJob::simple(words.into(), hand(VALUE - 0.5), c.ink, width);
    job.sections[0].format.line_height = Some(LINE);
    job.wrap.max_rows = rows as usize;
    let words = g.layout_job(job);
    let height = words.size().y + INSIDE.y * 2.;
    let r = rect(
        area.left() - 2.,
        area.bottom() - height,
        area.width() + 4.,
        height,
    );
    g.rect(r, 0., c.caption, (2.5, c.ink), StrokeKind::Inside);
    g.galley(r.min + INSIDE - RAISED, words, c.ink);
}

/// Lays small keys side by side and starts a new line when one does not fit.
struct Flow {
    area: Rect,
    at: Pos2,
}
impl Flow {
    fn new(area: Rect) -> Self {
        Self { area, at: area.min }
    }
    fn next(&mut self, size: Vec2, gap: f32) -> Rect {
        if self.at.x > self.area.left() && self.at.x + size.x > self.area.right() {
            self.line(size.y + gap);
        }
        let r = Rect::from_min_size(self.at, size);
        self.at.x += size.x + gap;
        r
    }
    fn line(&mut self, height: f32) {
        self.at = pos2(self.area.left(), self.at.y + height);
    }
    fn heading(&mut self, g: &Painter, text: &str, c: &Palette) {
        let y = self.at.y + 11.;
        design::label(
            g,
            self.at.x,
            y,
            text.to_uppercase(),
            lettering(GROUP),
            c.words,
        );
        self.line(25.);
    }
}
/// A choice written in a box, black while it is the chosen one.
fn option(ui: &Ui, flow: &mut Flow, name: &str, word: &str, on: bool, c: &Palette) -> bool {
    let words = ui
        .painter()
        .layout_no_wrap(word.into(), hand(OPTION), C::PLACEHOLDER);
    let r = flow.next(vec2(words.size().x + 16., OPTION_HEIGHT), 5.);
    let res = hit(ui, r, name, ("option", name));
    let (fill, ink) = match (on, res.hovered()) {
        (true, _) => (c.ink, c.yellow),
        (_, true) => (c.yellow, c.ink),
        _ => (c.balloon, c.words),
    };
    let g = ui.painter();
    g.rect(r, 0., fill, (2.5, c.ink), StrokeKind::Inside);
    g.galley(r.center() - words.size() / 2., words, ink);
    res.clicked() && !on
}

fn back(ui: &Ui, r: Rect, mate: &Mate, p: Paint, c: &Palette) -> Option<Act> {
    let g = ui.painter();
    let frame = board(g, r, mate, c);
    g.rect_stroke(frame, FRAME_ROUND, (3., c.ink), StrokeKind::Inside);
    let who = &mate.name;
    let mut act = turn_key(ui, frame, "Turn back", mate, c).then_some(Act::Turn);
    let mut flow = Flow::new(frame.shrink2(vec2(PAD, 13.)));
    if let Some(setup) = &mate.setup {
        flow.heading(g, "Provider", c);
        flow.line(4.);
        for (i, (_, name)) in super::super::team::ENGINES.iter().enumerate() {
            let full = format!("{name} for {who}");
            if option(ui, &mut flow, &full, name, i == setup.engine, c) {
                act = Some(Act::Provider(i));
            }
        }
        flow.line(OPTION_HEIGHT + 9.);
        let levels = setup.efforts();
        if levels.len() > 1 {
            flow.heading(g, "Effort", c);
            for (i, level) in levels.iter().enumerate() {
                let word = effort_name(level);
                let full = format!("{word} effort for {who}");
                if option(ui, &mut flow, &full, &word, i == setup.level(), c) {
                    act = Some(Act::Effort((*level).to_owned()));
                }
            }
            flow.line(OPTION_HEIGHT + 9.);
        }
    } else {
        flow.line(36.);
    }
    act = robots(ui, &mut flow, mate, p, c).or(act);
    act = colours(ui, &mut flow, mate, c).or(act);
    if let Some(setup) = &mate.setup {
        flow.line(45.);
        if flow.area.bottom() - flow.at.y > 213. {
            let width = flow.area.width();
            stat(g, flow.at, width, "Skills", &setup.skills(), 3, p, c);
        }
        act = keys(ui, frame, mate, c).or(act);
    }
    act
}
/// The three robots, in the agent's colour.
fn robots(ui: &Ui, flow: &mut Flow, mate: &Mate, p: Paint, c: &Palette) -> Option<Act> {
    const SIZE: f32 = 46.;
    let mut act = None;
    flow.heading(ui.painter(), "Robot", c);
    for (i, shell) in crew::SHELLS.iter().enumerate() {
        let r = flow.next(Vec2::splat(SIZE), 9.);
        let look = mate.look.on(i);
        let name = mate.look_key(shell, look);
        let res = hit(ui, r, &name, ("robot", &name)).on_hover_text(*shell);
        let g = ui.painter();
        if look == mate.look || res.hovered() {
            let ring = if look == mate.look { c.words } else { c.yellow };
            g.circle_stroke(r.center(), SIZE / 2., (3., ring));
        }
        mug(g, r.center(), SIZE - 9., look, p, c);
        if res.clicked() {
            act = Some(Act::Look(look));
        }
    }
    flow.line(SIZE + 7.);
    act
}
fn colours(ui: &Ui, flow: &mut Flow, mate: &Mate, c: &Palette) -> Option<Act> {
    const SIZE: f32 = 32.;
    let mut act = None;
    flow.heading(ui.painter(), "Colour", c);
    for (finish, look) in mate.look.finishes() {
        let r = flow.next(Vec2::splat(SIZE), 6.);
        let name = mate.look_key(finish, look);
        let res = hit(ui, r, &name, ("colour", &name)).on_hover_text(finish);
        let g = ui.painter();
        if look == mate.look || res.hovered() {
            let ring = if look == mate.look { c.words } else { c.yellow };
            g.circle_stroke(r.center(), SIZE / 2., (3., ring));
        }
        g.circle(r.center(), SIZE / 2. - 4., look.hue(false), (2.5, c.ink));
        if res.clicked() {
            act = Some(Act::Look(look));
        }
    }
    act
}
/// The rest of what can be done with an agent, at the foot of the card.
fn keys(ui: &Ui, frame: Rect, mate: &Mate, c: &Palette) -> Option<Act> {
    const HEIGHT: f32 = 34.;
    let area = frame.shrink2(vec2(PAD, 14.));
    let half = (area.width() - 10.) / 2.;
    let row = |up: f32, w: f32| {
        let top = area.bottom() - HEIGHT - 4. - up * (HEIGHT + 9.);
        rect(area.left(), top, w, HEIGHT)
    };
    let whole = area.width() - 3.;
    let (above, left, below) = (row(2., whole), row(1., half), row(0., whole));
    let who = &mate.name;
    let key = |r: Rect, word: &str, kind: Pow| {
        pow_at(ui, r, &format!("{word} for {who}"), word, kind, 16., c).clicked()
    };
    if key(above, "Role, model, account", Pow::Yellow) {
        return Some(Act::Settings);
    }
    if key(left, "Skills", Pow::Plain) {
        return Some(Act::Skills);
    }
    let remove = "Remove from team";
    if mate.removable && pow_at(ui, below, &mate.remove_key(), remove, Pow::Plain, 16., c).clicked()
    {
        return Some(Act::Remove);
    }
    let (word, kind) = if mate.stopped {
        ("Resume", Pow::Blue)
    } else {
        ("Stop", Pow::Red)
    };
    key(left.translate(vec2(half + 7., 0.)), word, kind).then_some(Act::Halt)
}

/// The empty place at the end of the team: the shout over its key, or beside
/// it in a `low` one.
pub fn recruit(ui: &mut Ui, r: Rect, low: bool, p: Paint) -> Option<Grow> {
    const SHOUT: f32 = 44.;
    const KEY: Vec2 = vec2(188., 48.);
    /// Tilt of the shout in a low place, and the room between it and the key.
    const TILT: f32 = -0.06;
    const BESIDE: f32 = 30.;
    let c = Palette::new(p.look);
    let r = Rect::from_min_max(r.min, r.max - Vec2::splat(SHADOW)).shrink(2.);
    let edge = Stroke::new(4_f32, alpha(c.words, if c.day() { 90 } else { 64 }));
    let corners = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
        r.left_top(),
    ];
    ui.painter()
        .extend(Shape::dashed_line(&corners, edge, 13., 8.));
    let middle = r.center();
    let g = ui.painter();
    let key = if low {
        const WORDS: &str = "New recruit?";
        let words = g.layout_job(lettered(WORDS, SHOUT, c.yellow, 0.03)).size();
        let left = middle.x - (words.x + BESIDE + KEY.x) / 2.;
        let at = pos2(left + words.x / 2., middle.y);
        effect(g, at, WORDS, SHOUT, c.yellow, TILT, &c);
        pos2(left + words.x + BESIDE + KEY.x / 2., middle.y - 2.)
    } else {
        sound_effect(g, middle - vec2(0., 63.), "New", SHOUT, c.yellow, &c);
        sound_effect(g, middle - vec2(0., 17.), "recruit?", SHOUT, c.yellow, &c);
        middle + vec2(0., 58.)
    };
    let body = Rect::from_center_size(key, KEY.min(r.size() - vec2(24., 0.)));
    let name = "Add teammate";
    pow_at(ui, body, name, name, Pow::Yellow, 22., &c)
        .clicked()
        .then_some(Grow::Add)
}

/// The whole page of a team that has nobody yet. With `known` teams kept as
/// presets there is a key for them too.
pub fn invite(ui: &mut Ui, r: Rect, known: bool, art: &Art, p: Paint) -> Option<Grow> {
    /// Tilt of the shout, its size, and the widest caption.
    const TILT: f32 = -0.06;
    const SHOUT: f32 = 76.;
    const WORDS: f32 = 430.;
    const KEY: Vec2 = vec2(236., 54.);
    /// From one key to the next.
    const APART: f32 = 20.;
    let c = Palette::new(p.look);
    let r = Rect::from_min_max(r.min, r.max - Vec2::splat(SHADOW));
    let (ground, ray) = home::sky(p.look.night);
    panel(ui.painter(), r, ground, &c, |g| {
        let middle = r.lerp_inside(vec2(0.5, 0.62));
        rays(g, r, middle, SUNBURST, art.clock * RAY_SPEED, ray);
        halftone(
            g,
            r.with_min_y(r.lerp_inside(vec2(0., 0.7)).y),
            alpha(c.ink, 22),
        );
    });
    let g = ui.painter();
    // A narrow page gets smaller lettering.
    let size = SHOUT.min(r.width() * 0.13);
    let at = pos2(r.center().x, r.top() + 22. + size * 0.6);
    effect(g, at, "Who joins first?", size, c.yellow, TILT, &c);
    let width = WORDS.min(r.width() - 40.);
    let words = pos2(r.center().x - width / 2., at.y + size * 0.6 + 18.);
    let said = caption(g, words, start::INVITATION, width, false, &c);
    let key = Rect::from_center_size(pos2(r.center().x, said.bottom() + 18. + KEY.y / 2.), KEY);
    // The robots stand under the key, on the panel's floor.
    let floor = r.bottom() - 6.;
    let height = (r.height() * 0.46).min(floor - key.bottom() - 14.);
    let g = g.with_clip_rect(r.intersect(ui.clip_rect()));
    strangers(&g, r, floor, height, art, &c);
    let aside = if known { (KEY.x + APART) / 2. } else { 0. };
    let first = key.translate(vec2(-aside, 0.));
    let add = pow_at(ui, first, "Add teammate", "Add teammate", Pow::Red, 24., &c).clicked();
    if known {
        let second = key.translate(vec2(aside, 0.));
        let (name, kind) = (presets::OFFER, Pow::Yellow);
        if pow_at(ui, second, name, name, kind, 24., &c).clicked() {
            return Some(Grow::Presets);
        }
    }
    add.then_some(Grow::Add)
}
/// Three robots nobody knows yet, on the floor of `r`.
pub fn strangers(g: &Painter, r: Rect, floor: f32, height: f32, art: &Art, c: &Palette) {
    const CAST: [(&str, Pose); 3] = [
        ("codex", Pose::Idea),
        ("gemini", Pose::Cheer),
        ("opus", Pose::Check),
    ];
    /// Height of the question mark on a chest, of the robot's.
    const MARK: f32 = 0.42;
    let slot = r.width() / CAST.len() as f32;
    let height = height.min(slot * 1.3);
    for (i, (who, pose)) in CAST.into_iter().enumerate() {
        let feet = pos2(r.left() + (i as f32 + 0.5) * slot, floor);
        let robot = Robot {
            pose,
            look: crew::Look::initial(who),
            feet,
            height,
            flip: i == 2,
            life: art.life(g.ctx(), who, pose, false),
        };
        art.poses.silhouette(g, &robot, alpha(c.ink, 215));
        let chest = feet - vec2(0., height * MARK);
        sound_effect(g, chest, "?", height * MARK, c.yellow, c);
    }
}
