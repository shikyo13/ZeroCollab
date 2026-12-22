//! Live as a comic: a panel for each agent at work, then the newest handoff
//! across the page. Earlier pages retell what happened before.
use super::{
    super::{
        home::Art,
        pace::{Chart, Pace, timeline},
        poses::{Pose, Robot},
        stage::{Act, Exchange, Seat, Show},
        story::{Beat, Event},
    },
    *,
};
use design::{alpha, hit, rect};

const GUTTER: f32 = 12.;
/// Narrowest panel with room for a robot and its balloon.
const PANEL_LEAST: f32 = 264.;
const PANEL_HEIGHT: (f32, f32) = (280., 370.);
const WIDE_HEIGHT: (f32, f32) = (190., 240.);
/// Events on an earlier page: a row of small panels and a wide one.
const PER_PAGE: usize = 4;
/// Panels wider than this many times their height put the words beside the robot.
const WIDE: f32 = 1.45;

/// The page being read, counted back from the present, and the turn to it.
#[derive(Clone, Copy, Default)]
pub struct Leaf {
    back: usize,
    from: usize,
    at: f64,
}
/// How long a page takes to turn, seconds.
const TURN: f64 = 0.55;
impl Leaf {
    pub fn turning(&self, clock: f64) -> bool {
        self.back != self.from && clock - self.at < TURN
    }
    fn turn(&mut self, back: usize, clock: f64) {
        *self = Self {
            back,
            from: self.back,
            at: clock,
        };
    }
}

/// Draws the page being read, then its controls with `tools` among them.
pub fn draw(
    ui: &mut Ui,
    show: &Show,
    leaf: &mut Leaf,
    p: Paint,
    tools: impl FnOnce(&mut Ui),
) -> Option<Act> {
    let c = Palette::new(p.look);
    let clock = ui.input(|i| i.time);
    let earlier = show.events.len().div_ceil(PER_PAGE);
    leaf.back = leaf.back.min(earlier);
    leaf.from = leaf.from.min(earlier);
    let width = ui.available_width() - 6.;
    // Agents without work wait below the page once it is crowded.
    let (resting, active): (Vec<&Seat>, Vec<&Seat>) = show
        .seats
        .iter()
        .partition(|s| show.seats.len() > 3 && s.resting());
    let sheet = Sheet::new(width, ui.available_height() - 58., active.len(), show);
    let r = design::block(ui, sheet.height()).with_max_x(ui.cursor().left() + width);
    let g = ui
        .painter()
        .with_clip_rect(r.expand(4.).intersect(ui.clip_rect()));
    let mut act = None;
    let t = ((clock - leaf.at) / TURN) as f32;
    if leaf.turning(clock) && show.art.moving {
        turn_page(&g, r, t, leaf.back < leaf.from, &c, |g, old| {
            let back = if old { leaf.from } else { leaf.back };
            if back == 0 {
                sheet.now(g, r, &active, show, &c);
            } else {
                past(g, r, back, show, &c);
            }
        });
    } else if leaf.back == 0 {
        let spots = sheet.now(&g, r, &active, show, &c);
        act = presses(ui, &active, &spots, show);
    } else {
        for (e, spot) in past(&g, r, leaf.back, show, &c) {
            let res = hit(ui, spot, &e.says(), ("panel", e.id));
            if res.clicked() && show.board.all.contains_key(&e.task) {
                act = Some(Act::Open(e.task.clone()));
            }
        }
    }
    ui.add_space(10.);
    ui.horizontal_wrapped(|ui| {
        let pages = earlier + 1;
        tools(ui);
        ui.add_space(8.);
        let older = ui.add_enabled(leaf.back < earlier, egui::Button::new("Earlier page"));
        if older.clicked() {
            leaf.turn(leaf.back + 1, clock);
        }
        if ui
            .add_enabled(leaf.back > 0, egui::Button::new("Later page"))
            .clicked()
        {
            leaf.turn(leaf.back - 1, clock);
        }
        if leaf.back > 1 && ui.button("Now").clicked() {
            leaf.turn(0, clock);
        }
        let folio = format!("Page {} of {pages}", pages - leaf.back);
        ui.label(egui::RichText::new(folio).font(lettering(17.)));
        for s in resting {
            if waiting(ui, s, p, &c) {
                act = Some(Act::Follow(s.id.clone()));
            }
        }
    });
    act
}
/// A robot without work: its face and name.
fn waiting(ui: &mut Ui, s: &Seat, p: Paint, c: &Palette) -> bool {
    let name = ui.painter().layout_no_wrap(s.name(), hand(15.), c.words);
    let (r, _) = ui.allocate_exact_size(vec2(44. + name.size().x, 36.), Sense::hover());
    mug(
        ui.painter(),
        r.left_center() + vec2(18., 0.),
        32.,
        s.look,
        p,
        c,
    );
    ui.painter().galley(
        pos2(r.left() + 39., r.center().y - name.size().y / 2.),
        name,
        c.words,
    );
    let about = format!("{}. {}", s.state, s.says);
    hit(ui, r, &s.target, ("waiting", &s.id))
        .on_hover_text(about)
        .clicked()
}

/// How the present page is laid out.
struct Sheet {
    columns: usize,
    rows: usize,
    row: f32,
    /// Height of the wide panel, when something passed between agents.
    wide: Option<f32>,
}
impl Sheet {
    fn new(width: f32, tall: f32, n: usize, show: &Show) -> Self {
        let fit = ((width + GUTTER) / (PANEL_LEAST + GUTTER)).max(1.) as usize;
        let columns = match n {
            0..=3 => n.max(1),
            4 => 2,
            5..=6 => 3,
            _ => 4,
        }
        .min(fit);
        let rows = n.max(1).div_ceil(columns);
        let wide = (!show.exchanges.is_empty() || !show.events.is_empty())
            .then(|| (tall * 0.36).clamp(WIDE_HEIGHT.0, WIDE_HEIGHT.1));
        let left = tall - wide.map_or(0., |h| h + GUTTER);
        Self {
            columns,
            rows,
            row: (left / rows as f32).clamp(PANEL_HEIGHT.0, PANEL_HEIGHT.1),
            wide,
        }
    }
    fn height(&self) -> f32 {
        self.rows as f32 * (self.row + GUTTER) - GUTTER + self.wide.map_or(0., |h| h + GUTTER)
    }
    /// Panel `i` of `n`. The last row shares the full width.
    fn cell(&self, r: Rect, i: usize, n: usize) -> Rect {
        let line = i / self.columns;
        let across = (n - line * self.columns).min(self.columns) as f32;
        let w = (r.width() - GUTTER * (across - 1.)) / across;
        rect(
            r.left() + (i % self.columns) as f32 * (w + GUTTER),
            r.top() + line as f32 * (self.row + GUTTER),
            w,
            self.row,
        )
    }
    fn now(&self, g: &Painter, r: Rect, seats: &[&Seat], show: &Show, c: &Palette) -> Vec<Spots> {
        let mut spots: Vec<Spots> = seats
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let phase = show.art.clock + i as f32 * 1.7;
                scene(
                    g,
                    self.cell(r, i, seats.len()),
                    &Moment::of(s, phase),
                    show,
                    c,
                )
            })
            .collect();
        if let Some(height) = self.wide {
            let at = rect(r.left(), r.bottom() - height, r.width(), height);
            match newest(show) {
                Some(Newest::Passed(x)) => {
                    spots.push(scene(g, at, &Moment::passing(x, show), show, c));
                }
                Some(Newest::Told(e)) => {
                    let told = Moment::told(e, LATEST.into(), show);
                    spots.push(scene(g, at, &told, show, c));
                }
                None => {}
            }
        }
        spots
    }
}
/// The last thing that happened, for the wide panel.
enum Newest<'a> {
    Passed(&'a Exchange),
    Told(&'a Event),
}
fn newest<'a>(show: &'a Show) -> Option<Newest<'a>> {
    match (show.exchanges.first(), show.events.first()) {
        (Some(x), Some(e)) if x.time > 0. && e.time > x.time => Some(Newest::Told(e)),
        (Some(x), _) => Some(Newest::Passed(x)),
        (None, Some(e)) => Some(Newest::Told(e)),
        (None, None) => None,
    }
}
/// The controls over the present page.
fn presses(ui: &Ui, seats: &[&Seat], spots: &[Spots], show: &Show) -> Option<Act> {
    let mut act = None;
    let open = |s: &Seat| match &s.task {
        Some(id) => Act::Open(id.clone()),
        None => Act::Follow(s.id.clone()),
    };
    for (s, spot) in seats.iter().zip(spots) {
        let robot = hit(ui, spot.robot, &s.target, ("seat", &s.id)).on_hover_text(&s.target);
        let title = hit(ui, spot.caption, &s.title, ("assignment", &s.id));
        if robot.clicked() || title.clicked() {
            act = Some(open(s));
        }
        let about = format!("Read @{}'s full response", s.id);
        if hit(ui, spot.balloon, &about, ("say", &s.id))
            .on_hover_text(&s.says)
            .clicked()
        {
            act = Some(Act::Read(s.id.clone()));
        }
        if let (Some(at), Some(picture)) = (spot.picture, &s.picture)
            && hit(ui, at, "Enlarge preview", ("proof", &s.id)).clicked()
        {
            act = Some(Act::Enlarge(picture.clone()));
        }
    }
    if let Some(spot) = spots.get(seats.len()) {
        let (words, task) = match newest(show) {
            Some(Newest::Passed(x)) => (format!("Open {}", x.title), x.task.clone()),
            Some(Newest::Told(e)) => (e.says(), Some(e.task.clone())),
            None => return act,
        };
        if hit(ui, spot.panel, &words, "passing").clicked()
            && let Some(id) = task.filter(|id| show.board.all.contains_key(id))
        {
            act = Some(Act::Open(id));
        }
    }
    act
}
/// An earlier page: four events in the order they happened.
fn past<'a>(
    g: &Painter,
    r: Rect,
    back: usize,
    show: &Show<'a>,
    c: &Palette,
) -> Vec<(&'a Event, Rect)> {
    let start = (back - 1) * PER_PAGE;
    let mut events: Vec<&Event> = show
        .events
        .iter()
        .skip(start)
        .take(PER_PAGE)
        .copied()
        .collect();
    events.reverse();
    let small = events.len() - 1;
    let top = if small == 0 {
        0.
    } else {
        (r.height() - GUTTER) * 0.5
    };
    let columns = (((r.width() + GUTTER) / (PANEL_LEAST + GUTTER)) as usize).clamp(1, small.max(1));
    let rows = small.div_ceil(columns).max(1) as f32;
    let (w, h) = (
        (r.width() - GUTTER * (columns - 1) as f32) / columns as f32,
        (top - GUTTER * (rows - 1.)) / rows,
    );
    events
        .into_iter()
        .enumerate()
        .map(|(i, e)| {
            let at = if i == small {
                let y = r.top() + if small == 0 { 0. } else { top + GUTTER };
                Rect::from_min_max(pos2(r.left(), y), r.max)
            } else {
                rect(
                    r.left() + (i % columns) as f32 * (w + GUTTER),
                    r.top() + (i / columns) as f32 * (h + GUTTER),
                    w,
                    h,
                )
            };
            let told = Moment::told(e, format!("event {}", e.id), show);
            scene(g, at, &told, show, c);
            (e, at)
        })
        .collect()
}
/// Width of the curl that runs across a turning page.
const CURL: f32 = 64.;
/// Draws both pages with a curl between them. `later` turns towards the present.
fn turn_page(
    g: &Painter,
    r: Rect,
    t: f32,
    later: bool,
    c: &Palette,
    mut page: impl FnMut(&Painter, bool),
) {
    let t = t.clamp(0., 1.);
    let ease = t * t * (3. - 2. * t);
    let run = if later { 1. - ease } else { ease };
    let x = r.left() - CURL + (r.width() + CURL * 2.) * run;
    let (left, right) = (
        Rect::from_min_max(r.min, pos2(x.max(r.left()), r.bottom())),
        Rect::from_min_max(pos2(x.max(r.left()), r.top()), r.max),
    );
    page(&g.with_clip_rect(left.intersect(g.clip_rect())), later);
    page(&g.with_clip_rect(right.intersect(g.clip_rect())), !later);
    let g = g.with_clip_rect(r.intersect(g.clip_rect()));
    let shade = [
        (0., alpha(C::BLACK, 0)),
        (0.18, alpha(C::BLACK, 90)),
        (0.2, c.paper_edge),
        (0.55, c.balloon),
        (0.98, c.paper_edge),
        (1., alpha(C::BLACK, 70)),
        (1.3, alpha(C::BLACK, 0)),
    ];
    let mut mesh = Mesh::default();
    for (at, colour) in shade {
        let x = x - CURL / 2. + at * CURL;
        mesh.colored_vertex(pos2(x, r.top()), colour);
        mesh.colored_vertex(pos2(x, r.bottom()), colour);
    }
    for i in 0..(shade.len() as u32 - 1) * 2 {
        mesh.add_triangle(i, i + 1, i + 2);
    }
    g.add(mesh);
}

/// Motion key of the panel with the newest event, whoever it is about.
const LATEST: &str = "latest event";
/// What one panel shows.
struct Moment<'a> {
    /// The agent shown, and whether it is at work now.
    who: String,
    /// Sets this panel's motion apart from another panel of the same agent.
    key: String,
    busy: bool,
    look: Option<crew::Look>,
    other: Option<crew::Look>,
    pose: Pose,
    caption: String,
    words: String,
    tag: String,
    sealed: bool,
    /// Dots hop in the balloon while an agent works without words.
    silent: bool,
    effect: Option<String>,
    flight: f32,
    rays: bool,
    phase: f32,
    picture: Option<&'a TextureHandle>,
    pace: Option<&'a Pace>,
}
/// Where the parts of a panel ended up.
struct Spots {
    panel: Rect,
    robot: Rect,
    balloon: Rect,
    caption: Rect,
    picture: Option<Rect>,
}
impl<'a> Moment<'a> {
    /// Whether the words go beside the robot in a panel `r`, not over it.
    fn beside(&self, r: Rect) -> bool {
        let shared = self.pace.is_some() || self.picture.is_some();
        r.width() > r.height() * WIDE && (!shared || r.width() > THREE_ACROSS)
    }
    fn of(s: &'a Seat, phase: f32) -> Self {
        Self {
            who: s.id.clone(),
            key: s.id.clone(),
            busy: s.running,
            look: Some(s.look),
            other: None,
            pose: s.pose,
            caption: s.title.clone(),
            words: s.says.clone(),
            tag: format!(
                "{}: {}",
                s.name(),
                if s.running { "working" } else { &s.state }
            ),
            sealed: s.sealed,
            silent: s.silent,
            effect: None,
            flight: 1.,
            rays: false,
            phase: if s.running { phase } else { 0. },
            picture: s.picture.as_ref(),
            pace: s.pace.as_ref(),
        }
    }
    fn passing(x: &Exchange, show: &Show) -> Self {
        let name = |id: &str| dashboard::sentence(id);
        Self {
            who: x.from.clone(),
            key: LATEST.into(),
            busy: true,
            look: Some(show.crew.look(&x.from)),
            other: Some(show.crew.look(&x.to)),
            pose: Pose::Toss,
            caption: x.title.clone(),
            words: x.text.clone(),
            tag: format!("{} to {}{}", name(&x.from), name(&x.to), since(x.time)),
            sealed: false,
            silent: false,
            effect: Some(match x.kind.as_str() {
                "review request" => "Review!".into(),
                "decision turn" => "Your turn!".into(),
                kind => format!("{}!", dashboard::sentence(kind)),
            }),
            flight: show.flight,
            rays: true,
            phase: 0.,
            picture: None,
            pace: None,
        }
    }
    fn told(e: &Event, key: String, show: &Show) -> Self {
        // The owner has no robot, so the agent whose work it is reacts.
        let owner = show.board.all.get(&e.task).map_or("", |card| card.owner());
        let person = matches!(e.who.as_str(), "user" | "you" | "room" | "system");
        let who = if person { owner } else { &e.who };
        let speaker = if person {
            "You".into()
        } else {
            dashboard::sentence(&e.who)
        };
        let age = since(e.time);
        let handed = e.to.as_ref().filter(|_| !person);
        Self {
            who: who.to_owned(),
            key,
            busy: false,
            look: (!who.is_empty()).then(|| show.crew.look(who)),
            other: handed.map(|to| show.crew.look(to)),
            pose: e.beat.pose(),
            caption: if e.title.is_empty() {
                e.beat.name().into()
            } else {
                e.title.clone()
            },
            words: e.says(),
            tag: match handed {
                Some(to) => format!("{speaker} to {}{age}", dashboard::sentence(to)),
                None => format!("{speaker}{age}"),
            },
            sealed: false,
            silent: false,
            effect: match e.beat {
                Beat::Handoff if handed.is_some() => Some("Handoff!".into()),
                Beat::Approve => Some("Approved!".into()),
                _ => None,
            },
            flight: 0.5,
            rays: matches!(e.beat, Beat::Approve | Beat::Handoff | Beat::Find),
            phase: 0.,
            picture: None,
            pace: None,
        }
    }
}
/// How long ago something happened, to follow a name.
fn since(time: f64) -> String {
    match board_view::age(time).as_str() {
        "" => String::new(),
        "now" => ", just now".into(),
        age => format!(", {age} ago"),
    }
}
/// Share of a panel's height a robot takes, beside its words and under them.
const TALL: f32 = 0.84;
const SHORT: f32 = 0.55;
/// Width of a panel with room for a robot, its words and a chart in a row.
const THREE_ACROSS: f32 = 560.;
/// Width of a robot for its height.
const BUILD: f32 = 0.72;

fn scene(g: &Painter, r: Rect, m: &Moment, show: &Show, c: &Palette) -> Spots {
    let mut spots = Spots {
        panel: r,
        robot: Rect::NOTHING,
        balloon: Rect::NOTHING,
        caption: Rect::NOTHING,
        picture: None,
    };
    let hue = m.look.map_or(c.yellow, |l| l.hue(false));
    let ground = c.balloon.lerp_to_gamma(hue, 0.55);
    panel(g, r, ground, c, |g| {
        if m.rays {
            rays(
                g,
                r,
                r.lerp_inside(vec2(0.5, 0.6)),
                SUNBURST,
                show.art.clock * RAY_SPEED,
                alpha(c.balloon, 90),
            );
        } else {
            halftone(g, r, alpha(c.ink, 30));
        }
        let beside = m.beside(r);
        spots.caption = caption(
            g,
            r.min,
            &design::short(&m.caption, 88),
            r.width() * 0.72,
            false,
            c,
        );
        // The caption stays readable above the robot.
        let height = (r.height() * if beside { TALL } else { SHORT })
            .min(r.width() * if beside { 0.4 } else { 0.62 } / BUILD)
            .min(r.bottom() - spots.caption.bottom());
        if let (Some(from), Some(to)) = (m.look, m.other) {
            spots.robot = passing(g, r, (from, to), height, m, show, c);
        } else if let Some(look) = m.look {
            let x = r.left() + r.width() * if beside { 0.2 } else { 0.27 };
            let feet = pos2(x, r.bottom() - 4.);
            let one = Robot {
                pose: m.pose,
                look,
                feet,
                height,
                flip: false,
                life: show.art.life(g.ctx(), &m.key, m.pose, m.busy),
            };
            robot(g, &one, &show.art);
            spots.robot = body(feet, height);
        }
        if m.other.is_none() {
            speak(g, r, beside, height, m, c, &mut spots);
        }
        if let Some(word) = &m.effect
            && m.other.is_none()
        {
            let at = r.lerp_inside(if beside {
                vec2(0.72, 0.68)
            } else {
                vec2(0.68, 0.76)
            });
            sound_effect(
                g,
                at,
                &word.to_uppercase(),
                (r.width() * 0.1).clamp(26., 58.),
                c.yellow,
                c,
            );
        }
        name_tag(g, r, &m.tag, c);
    });
    spots
}
fn body(feet: Pos2, height: f32) -> Rect {
    Rect::from_min_max(
        feet - vec2(height * BUILD / 2., height),
        feet + vec2(height * BUILD / 2., 0.),
    )
}
/// A robot over its shadow.
pub fn robot(g: &Painter, robot: &Robot, art: &Art) {
    let (feet, height) = (robot.feet, robot.height);
    g.add(Shape::ellipse_filled(
        feet,
        vec2(height * 0.27, height * 0.03),
        alpha(C::BLACK, 70),
    ));
    art.poses.draw(g, robot);
}
/// Two robots with a parcel on its way between them.
fn passing(
    g: &Painter,
    r: Rect,
    (from, to): (crew::Look, crew::Look),
    height: f32,
    m: &Moment,
    show: &Show,
    c: &Palette,
) -> Rect {
    let beside = r.width() > r.height() * WIDE;
    let height = if beside { height * 0.94 } else { height * 0.9 };
    let (a, b) = if beside { (0.17, 0.83) } else { (0.24, 0.76) };
    let floor = r.bottom() - 4.;
    let left = pos2(r.left() + r.width() * a, floor);
    let right = pos2(r.left() + r.width() * b, floor);
    let caught = m.flight >= 1.;
    let one = |look, pose, feet, flip, who: &str| Robot {
        pose,
        look,
        feet,
        height,
        flip,
        life: show.art.life(g.ctx(), who, pose, true),
    };
    let giver = format!("{} gives", m.who);
    robot(g, &one(from, m.pose, left, false, &giver), &show.art);
    let pose = if caught { Pose::Cheer } else { Pose::Look };
    let taker = format!("{} takes", m.who);
    robot(g, &one(to, pose, right, true, &taker), &show.art);

    if !caught {
        let hand = height * 0.42;
        let start = left + vec2(height * 0.34, -hand);
        let end = right - vec2(height * 0.34, hand);
        let t = m.flight;
        let arc = height * 0.16 * 4. * t * (1. - t);
        let at = start.lerp(end, t) - vec2(0., arc);
        for i in 1..4 {
            let back = at - vec2(18. + i as f32 * 9., (i as f32 - 2.) * 9.);
            g.line_segment([back, back - vec2(20., 0.)], (2.5, alpha(c.ink, 150)));
        }
        parcel(g, at, height * 0.17, t * 0.5 - 0.25, c);
    }

    if beside {
        let size = (r.height() * 0.26).clamp(34., 74.);
        let word = m.effect.as_deref().unwrap_or("Handoff!").to_uppercase();
        let at = pos2(r.center().x, r.top() + size * 0.95);
        sound_effect(g, at, &word, size, c.yellow, c);
        if !m.words.is_empty() {
            let width = (r.width() * 0.36).min(430.);
            let at = pos2(r.center().x - width / 2., r.top() + size * 1.7);
            balloon_rows(g, at, &m.words, width, 2, Tail::Left, c);
        }
    } else {
        let size = (r.width() * 0.12).clamp(26., 44.);
        let word = m.effect.as_deref().unwrap_or("Handoff!").to_uppercase();
        let at = pos2(r.center().x, r.top() + r.height() * 0.36);
        sound_effect(g, at, &word, size, c.yellow, c);
    }
    body(left, height)
}
/// A taped cardboard box.
fn parcel(g: &Painter, at: Pos2, size: f32, turn: f32, c: &Palette) {
    let turn = Rot2::from_angle(turn);
    let place = |x: f32, y: f32| at + turn * (vec2(x, y) * size);
    let faces = [
        (
            rgb(0xe0a765),
            [(-0.9, -0.35), (0.1, 0.05), (0.1, 1.), (-0.9, 0.6)],
        ),
        (
            rgb(0xb97d40),
            [(0.1, 0.05), (0.95, -0.35), (0.95, 0.6), (0.1, 1.)],
        ),
        (
            rgb(0xf2c78d),
            [(-0.9, -0.35), (0., -0.72), (0.95, -0.35), (0.1, 0.05)],
        ),
    ];
    for (fill, corners) in faces {
        let points = corners.map(|(x, y)| place(x, y)).to_vec();
        g.add(Shape::convex_polygon(points, fill, (LINE_INK, c.ink)));
    }
    let tape = [(-0.45, -0.54), (0.5, -0.17), (0.65, -0.23), (-0.3, -0.6)];
    let points = tape.map(|(x, y)| place(x, y)).to_vec();
    g.add(Shape::convex_polygon(points, c.balloon, (1.5, c.ink)));
}
/// The words of a panel with one robot: a balloon, or a thought when sealed.
fn speak(
    g: &Painter,
    r: Rect,
    beside: bool,
    height: f32,
    m: &Moment,
    c: &Palette,
    spots: &mut Spots,
) {
    let robot = height * BUILD;
    let top = spots.caption.bottom() + 9.;
    let (x, room, tail) = if beside {
        let x = r.left() + r.width() * 0.2 + robot * 0.56 + 16.;
        (x, r.bottom() - 40. - top, Tail::Left)
    } else {
        let x = r.left() + r.width() * 0.24;
        (x, r.bottom() - height - 12. - top, Tail::Down)
    };
    let mut width = r.right() - 14. - x;
    if let Some(picture) = m.picture {
        let area = if beside {
            Rect::from_min_max(
                pos2(x + width * 0.55, r.top() + 16.),
                r.max - vec2(16., 40.),
            )
        } else {
            let left = r.left() + r.width() * 0.27 + robot * 0.5;
            Rect::from_min_max(pos2(left, r.bottom() - height - 6.), r.max - vec2(12., 40.))
        };
        spots.picture = Some(photo(g, area, picture, c));
        if beside {
            width *= 0.52;
        }
    }
    if let (Some(pace), None) = (m.pace, m.picture) {
        // How the turn is going, in the corner the robot leaves free.
        let left = if beside {
            r.left() + r.width() * 0.62
        } else {
            r.left() + r.width() * 0.27 + robot * 0.5 + 6.
        };
        let tall = if beside { 0.6 } else { 0.44 };
        let area = Rect::from_min_max(
            pos2(
                left,
                (r.bottom() - 42. - (r.height() * tall).min(150.)).max(if beside {
                    r.top()
                } else {
                    // Below a balloon of one line.
                    top + BALLOON_LINE + 30.
                }),
            ),
            r.max - vec2(12., 42.),
        );
        figures(g, area, pace, m.look.map_or(c.blue, |l| l.hue(c.day())), c);
        if beside {
            width = left - 14. - x;
        }
    }
    if m.sealed {
        let size = vec2(width.min(230.), room.clamp(58., 92.));
        spots.balloon = thought(g, Rect::from_min_size(pos2(x, top), size), &m.words, c);
        return;
    }
    if m.words.is_empty() {
        return;
    }
    let rows = ((room - 26.) / BALLOON_LINE).max(1.) as usize;
    let rows = if m.silent { rows.min(2) } else { rows };
    let from = motion::mark(g);
    spots.balloon = balloon_rows(g, pos2(x, top), &m.words, width.min(520.), rows, tail, c);
    if m.silent {
        let at = pos2(spots.balloon.right() - 34., spots.balloon.bottom());
        hopping_dots(g, at, m.phase, c);
    }
    // New words pop out of the speaker's mouth. A running clock is not news.
    let said: String = m.words.chars().filter(|c| !c.is_ascii_digit()).collect();
    if let Some((_, since)) = motion::changed(g.ctx(), egui::Id::new(("says", &m.key)), said) {
        let mouth = match tail {
            Tail::Down => spots.balloon.left_bottom(),
            _ => spots.balloon.left_center(),
        };
        motion::pop(g, from, mouth, since);
    }
}
/// A turn's figures over its timeline, in an inked box.
fn figures(g: &Painter, r: Rect, pace: &Pace, hue: C, c: &Palette) {
    g.rect(r, 0., c.balloon, (2.5, c.ink), StrokeKind::Inside);
    let inner = r.shrink2(vec2(9., 6.));
    let ink = if pace.quiet() { c.red } else { c.words };
    let rows = if inner.width() < 250. { 2 } else { 1 };
    let text = pace.line();
    let used = design::passage(g, inner.min, inner.width(), &text, hand(14.), ink, rows);
    let chart = Chart {
        ink: c.words,
        dim: alpha(c.words, 150),
        grid: alpha(c.words, 45),
        mark: hue,
        font: hand(12.5),
    };
    let plot = Rect::from_min_max(inner.min + vec2(0., used + 5.), inner.max);
    timeline(g, plot, pace, &chart);
}
/// Three dots that hop in turn on the edge of a balloon.
pub fn hopping_dots(g: &Painter, at: Pos2, phase: f32, c: &Palette) {
    let r = Rect::from_center_size(at, vec2(52., 22.));
    g.rect(r, 11., c.yellow, (2.5, c.ink), StrokeKind::Inside);
    for i in 0..3 {
        let hop = (phase * 6. - i as f32 * 0.9).sin().max(0.) * 4.;
        g.circle_filled(at + vec2((i as f32 - 1.) * 11., 1.5 - hop), 3., c.ink);
    }
}
/// A cloud with bubbles that lead to the robot thinking it.
fn thought(g: &Painter, r: Rect, words: &str, c: &Palette) -> Rect {
    let puffs = [
        (0.16, 0.5, 0.34),
        (0.3, 0.3, 0.3),
        (0.5, 0.26, 0.34),
        (0.7, 0.3, 0.3),
        (0.84, 0.5, 0.34),
        (0.68, 0.7, 0.3),
        (0.48, 0.74, 0.32),
        (0.3, 0.7, 0.3),
    ];
    for (grow, fill) in [(LINE_INK, c.ink), (0., c.balloon)] {
        for (x, y, size) in puffs {
            g.circle_filled(r.lerp_inside(vec2(x, y)), size * r.height() + grow, fill);
        }
        g.rect_filled(r.shrink2(r.size() * vec2(0.14, 0.2)), 12., fill);
        g.circle_filled(r.left_bottom() + vec2(24., 8.), 7. + grow, fill);
        g.circle_filled(r.left_bottom() + vec2(14., 24.), 4. + grow, fill);
    }
    design::center(g, r.center().x, r.center().y, words, hand(17.), c.words);
    r
}
/// A picture an agent made, taped to the panel.
fn photo(g: &Painter, area: Rect, picture: &TextureHandle, c: &Palette) -> Rect {
    let size = picture.size_vec2();
    let fit = (area.width() / size.x).min(area.height() / size.y);
    let r = Rect::from_center_size(area.center(), size * fit);
    g.rect_filled(r.expand(6.).translate(Vec2::splat(HARD_SHADOW)), 0., c.ink);
    g.rect(r.expand(6.), 0., C::WHITE, (2.5, c.ink), StrokeKind::Inside);
    let whole = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
    g.image(picture.id(), r, whole, C::WHITE);
    r
}
/// The name in a panel's lower right corner.
fn name_tag(g: &Painter, r: Rect, text: &str, c: &Palette) {
    let words = g.layout_job(lettered(text, 15., c.words, 0.02));
    let size = words.size() + vec2(16., 5.);
    let at = Rect::from_min_size(r.max - size - Vec2::splat(9.), size);
    g.rect(at, 0., c.balloon, (2.5, c.ink), StrokeKind::Inside);
    g.galley(at.min + vec2(8., 2.5), words, c.words);
}
