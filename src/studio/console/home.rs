//! Home as a rack: a strip for each agent beside the owner's module.
use super::{
    super::{
        home::{Art, Choice, Home, Member},
        story::Event,
    },
    *,
};
use design::{hit, rect};

/// Narrowest channel strip, and the widest and narrowest master module.
const STRIP: f32 = 250.;
const MASTER: (f32, f32) = (300., 390.);
const GAP: f32 = 12.;
/// Free places an empty team shows.
const BAYS: usize = 3;
const STRIP_HEIGHT: f32 = 428.;
/// Height of the owner's module when it sits above the strips.
const MASTER_ALONE: f32 = 380.;
/// Least and greatest height of the list under the strips: four rows, or as
/// many as the window has room for.
const LISTS: (f32, f32) = (150., 330.);
/// Room under the list for the project keys.
const PROJECT_KEYS: f32 = 56.;
/// Room between a module's edge and its parts.
const PAD: f32 = 20.;
const LOG_ROW: f32 = 20.;
/// Height of one line of small print on a display.
const LOG_LINE: f32 = 15.5;

pub fn draw(
    ui: &mut egui::Ui,
    home: &Home,
    events: &[Event],
    art: &Art,
    p: Paint,
) -> Option<Choice> {
    let width = ui.available_width();
    let tall = ui.available_height() - PROJECT_KEYS;
    let start = ui.cursor().min;
    // An empty team leaves the bays of its first members free.
    let n = if home.crew.is_empty() {
        BAYS
    } else {
        home.crew.len()
    };
    let master = (width * 0.29).clamp(MASTER.0, MASTER.1);
    let beside = width - master - GAP >= STRIP * n.min(2) as f32 + GAP;
    let room = if beside { width - master - GAP } else { width };
    let columns = (((room + GAP) / (STRIP + GAP)) as usize).clamp(1, n);
    let strip = (room - GAP * (columns - 1) as f32) / columns as f32;
    let rows = n.div_ceil(columns);
    let top = if beside {
        start.y
    } else {
        start.y + MASTER_ALONE + GAP
    };
    let mut choice = None;
    for i in 0..n {
        let r = rect(
            start.x + (i % columns) as f32 * (strip + GAP),
            top + (i / columns) as f32 * (STRIP_HEIGHT + GAP),
            strip,
            STRIP_HEIGHT,
        );
        if !ui.is_rect_visible(r) {
            continue;
        }
        match home.crew.get(i) {
            Some(m) => choice = channel(ui, r, i, m, art, p).or(choice),
            None => bay(ui.painter(), r, i, p),
        }
    }
    let board = if beside {
        rect(start.x + room + GAP, start.y, master, STRIP_HEIGHT)
    } else {
        rect(start.x, start.y, width, MASTER_ALONE)
    };
    choice = master_module(ui, board, home, events, p).or(choice);
    let below = top + rows as f32 * (STRIP_HEIGHT + GAP);
    let height = (start.y + tall - below).clamp(LISTS.0, LISTS.1);
    let next = rect(start.x, below, width, height);
    choice = next_up(ui, next, home, p).or(choice);
    ui.advance_cursor_after_rect(Rect::from_min_max(start, next.max));
    choice
}
/// Work nobody is doing yet.
fn next_up(ui: &egui::Ui, r: Rect, home: &Home, p: Paint) -> Option<Choice> {
    let list = list_module(ui, r, "Up next", p);
    let g = ui.painter().with_clip_rect(list.intersect(ui.clip_rect()));
    if home.next_up.is_empty() {
        design::text_rect(
            &g,
            list,
            "No blocked, queued or open work",
            mono(12.),
            DISPLAY_DIM,
            1,
        );
    }
    let mut choice = None;
    for (i, t) in home.next_up.iter().enumerate() {
        let b = rect(
            list.left(),
            list.top() + i as f32 * LOG_ROW,
            list.width(),
            LOG_ROW,
        );
        if b.bottom() > list.bottom() + 1. {
            break;
        }
        let c = if t.state == "Blocked" {
            ORANGE
        } else {
            DISPLAY_DIM
        };
        let owner = if t.owner.is_empty() {
            "NOBODY".to_owned()
        } else {
            t.owner.to_uppercase()
        };
        let parts = [
            (format!("{:<8}", t.state.to_uppercase()), c),
            (format!("{owner:<8} "), AMBER),
            (t.title.clone(), DISPLAY_INK),
            (format!("  {}", t.why), DISPLAY_DIM),
        ];
        let about = format!("{}. {}", t.title, t.why);
        if display_row(ui, &g, b, &parts, &about, ("next", &t.id)) {
            choice = Some(Choice::Task(t.id.clone()));
        }
    }
    choice
}
/// A module that holds a list on a display. Returns the room for its rows.
pub fn list_module(ui: &egui::Ui, r: Rect, name: &str, p: Paint) -> Rect {
    let g = ui
        .painter()
        .with_clip_rect(r.expand(6.).intersect(ui.clip_rect()));
    module(&g, r, p);
    screws(&g, r, p);
    let inner = r.shrink2(vec2(PAD, 14.));
    heading(&g, inner, ["", name, ""], None, p);
    let glass = Rect::from_min_max(inner.min + vec2(0., 28.), inner.max);
    display(&g, glass, p);
    glass.shrink2(vec2(10., 7.))
}
/// One line of coloured text on a display. Returns whether it was pressed.
fn display_row(
    ui: &egui::Ui,
    g: &Painter,
    r: Rect,
    parts: &[(String, C)],
    about: &str,
    key: impl std::hash::Hash,
) -> bool {
    let res = hit(ui, r, about, key).on_hover_text(about);
    if res.hovered() {
        g.rect_filled(r, 2., C::from_white_alpha(18));
    }
    let mut job = egui::text::LayoutJob::default();
    for (text, color) in parts {
        let format = egui::TextFormat {
            font_id: mono(12.),
            color: *color,
            ..Default::default()
        };
        job.append(text, 0., format);
    }
    job.wrap = egui::text::TextWrapping::truncate_at_width(r.width());
    job.wrap.max_rows = ((r.height() / LOG_LINE) as usize).max(1);
    job.wrap.break_anywhere = job.wrap.max_rows == 1;
    let line = g.layout_job(job);
    g.galley(
        pos2(r.left(), r.center().y - line.size().y / 2.),
        line,
        DISPLAY_INK,
    );
    res.clicked()
}

/// The place of a teammate who has not joined: a plate with a dark lens.
fn bay(g: &Painter, r: Rect, i: usize, p: Paint) {
    module(g, r, p);
    screws(g, r, p);
    let number = format!("{:02}", i + 1);
    heading(
        g,
        r.shrink2(vec2(PAD, 14.)),
        [&number, "Free", ""],
        Some((GREEN, false)),
        p,
    );
    eye(g, r.center(), EYE, GREEN, false, p);
}
/// One agent's strip: its number and name, the display it looks out of, its
/// share of finished tasks, what it works on, and keys to follow or stop it.
fn channel(ui: &egui::Ui, r: Rect, i: usize, m: &Member, art: &Art, p: Paint) -> Option<Choice> {
    let g = ui
        .painter()
        .with_clip_rect(r.expand(20.).intersect(ui.clip_rect()));
    module(&g, r, p);
    screws(&g, r, p);
    let inner = r.shrink2(vec2(PAD, 14.));
    let hue = m.look.hue(false);
    let (lamp, on) = if m.stopped {
        (RED, true)
    } else {
        (GREEN, m.working)
    };
    let number = format!("{:02}", i + 1);
    heading(&g, inner, [&number, &m.title(), ""], Some((lamp, on)), p);

    let row = rect(inner.left(), inner.top() + 30., inner.width(), EYE);
    let leds = Rect::from_min_max(pos2(row.right() - LEDS, row.top()), row.max - vec2(0., 18.));
    let at = pos2((row.left() + leds.left() - 10.) / 2., row.center().y);
    let mut choice = portrait(ui, &g, at, i, m, art, p);
    tally(&g, leds, m.done, m.given, hue, p);
    design::center(
        &g,
        leds.center().x,
        row.bottom() - 5.,
        format!("{} of {}", m.done, m.given),
        design::caption(12.),
        p.quiet,
    );
    ui.interact(leds, ui.id().with(("done", i)), egui::Sense::hover())
        .on_hover_text(format!("{} of {} tasks finished", m.done, m.given));

    let keys = rect(
        inner.left(),
        inner.bottom() - 6. - KEYS,
        inner.width(),
        KEYS,
    );
    let glass = Rect::from_min_max(
        pos2(inner.left(), row.bottom() + 12.),
        pos2(inner.right(), keys.top() - 12.),
    );
    choice = work(ui, &g, glass, i, m, p).or(choice);

    let w = (keys.width() - 8.) / 2.;
    let about = format!("Watch only @{} on Live", m.name);
    if legend(
        ui,
        keys.with_max_x(keys.left() + w),
        "Follow",
        &about,
        m.followed,
        p,
    ) {
        choice = Some(Choice::Follow(m.name.clone()));
    }
    let (word, about) = if m.stopped {
        ("Resume", format!("Let @{} take work again", m.name))
    } else {
        ("Stop", format!("Stop @{} and its running turn", m.name))
    };
    if legend(
        ui,
        keys.with_min_x(keys.right() - w),
        word,
        &about,
        m.stopped,
        p,
    ) {
        choice = Some(Choice::Stop(m.name.clone()));
    }
    choice
}
/// Size of the round display an agent looks out of, width of the segment
/// column beside it, and height of a strip's keys.
const EYE: f32 = 124.;
const LEDS: f32 = 38.;
const KEYS: f32 = 38.;

fn portrait(
    ui: &egui::Ui,
    g: &Painter,
    at: Pos2,
    i: usize,
    m: &Member,
    art: &Art,
    p: Paint,
) -> Option<Choice> {
    let spot = Rect::from_center_size(at, Vec2::splat(EYE));
    let res = hit(ui, spot, &format!("Inspect @{}", m.name), ("eye", i));
    eye(g, at, EYE, m.look.hue(false), !m.stopped, p);
    if res.hovered() {
        design::glow(g, at, EYE * 0.45, m.look.hue(false), 60);
    }
    let awake = m.working && art.moving;
    // A working head nods gently.
    let nod = if awake {
        (art.clock * 2. + i as f32).sin() * EYE * 0.015
    } else {
        0.
    };
    let head = at + vec2(0., nod);
    m.look
        .draw(g, art.head(&m.name, m.working), head, EYE * 0.8);
    if m.stopped {
        g.circle_filled(at, EYE * 0.44, C::from_black_alpha(120));
    }
    res.clicked().then(|| Choice::Member(m.name.clone()))
}
/// The display on a strip: the task, how it goes, the agent's latest words
/// and the figures of its turn.
fn work(ui: &egui::Ui, g: &Painter, r: Rect, i: usize, m: &Member, p: Paint) -> Option<Choice> {
    let mut choice = None;
    if let Some(id) = &m.task {
        let name = format!("Open @{}'s task", m.name);
        let res = hit(ui, r, &name, ("strip-task", i)).on_hover_text(&m.doing);
        if res.clicked() {
            choice = Some(Choice::Task(id.clone()));
        }
    }
    display(g, r, p);
    let text = r.shrink2(vec2(13., 10.));
    let mut y = text.top();
    let line = |y: f32, h: f32| rect(text.left(), y, text.width(), h);
    let title = if m.task.is_some() { "Task:" } else { "Now:" };
    y += lit_text(g, line(y, 18.), title, 13., DISPLAY_INK, 1);
    y += lit_text(g, line(y, 40.), &m.doing, 13., AMBER, 2) + 5.;
    let c = if m.stopped { RED } else { DISPLAY_INK };
    y += lit_text(g, line(y, 18.), &m.now, 13., c, 1) + 4.;
    let mut end = text.bottom();
    if let Some(pace) = &m.pace {
        let c = if pace.quiet() { ORANGE } else { AMBER };
        let row = Rect::from_min_max(pos2(r.left() + 3., r.bottom() - READOUT), r.right_bottom());
        figures(g, row, &pace.facts(), c);
        end = row.top();
    }
    let rows = ((end - y) / 16.) as usize;
    if rows > 0 && !m.says.is_empty() {
        let said = motion::typed(ui.ctx(), egui::Id::new(("home says", &m.name)), &m.says);
        design::text_rect(g, line(y, end - y), &said, mono(12.), DISPLAY_DIM, rows);
    }
    choice
}

/// What waits for the owner or the goal, the keys that go with it, and what
/// the team did last.
fn master_module(
    ui: &egui::Ui,
    r: Rect,
    home: &Home,
    events: &[Event],
    p: Paint,
) -> Option<Choice> {
    let mut choice = None;
    let g = ui
        .painter()
        .with_clip_rect(r.expand(6.).intersect(ui.clip_rect()));
    module(&g, r, p);
    screws(&g, r, p);
    let inner = r.shrink2(vec2(PAD, 14.));
    let (name, count) = match (&home.waiting, home.reviews) {
        (Some(_), 0..=1) => ("Needs you", String::new()),
        (Some(_), n) => ("Needs you", format!("1 of {n}")),
        (None, _) => ("Goal", String::new()),
    };
    heading(&g, inner, ["", name, &count], None, p);
    let glass = Rect::from_min_max(
        inner.min + vec2(0., 28.),
        pos2(inner.right(), inner.top() + 28. + ASK),
    );
    display(&g, glass, p);
    let text = glass.shrink2(vec2(12., 10.));
    let mut y = text.top();
    let mut line = |s: &str, size: f32, c: C, rows: usize| {
        y += lit_text(&g, text.with_min_y(y), s, size, c, rows) + 5.;
    };
    if let Some(w) = &home.waiting {
        line("Waiting for you:", 15., DISPLAY_INK, 1);
        line(&w.title, 15., AMBER, 3);
        if !w.who.is_empty() {
            line(&format!("From {}", w.who), 13., DISPLAY_INK, 1);
        }
        let rows = ((text.bottom() - y) / 17.) as usize;
        let rest = text.with_min_y(y);
        design::text_rect(&g, rest, &w.said, mono(13.), DISPLAY_DIM, rows);
    } else {
        line(&home.goal, 15., DISPLAY_INK, 9);
        let count = format!(
            "{} working, {} queued, {} of {} done",
            home.working, home.queued, home.done, home.total
        );
        line(&count, 13., AMBER, 2);
    }

    // Keys: the decision when one waits, otherwise the next step.
    let y = glass.bottom() + 12.;
    let h = MAIN_KEYS;
    let pause = if home.run == "Pause" {
        "Pause all"
    } else {
        home.run
    };
    let quick = home.waiting.as_ref().is_some_and(|w| w.quick);
    let (first, act) = if quick {
        ("Approve", Choice::Approve)
    } else if home.waiting.is_some() {
        ("Look closer", Choice::LookCloser)
    } else {
        (home.next, Choice::Next)
    };
    let mut keys = vec![(first, true, act)];
    if quick {
        keys.push(("Look closer", false, Choice::LookCloser));
    }
    if home.can_run {
        keys.push((pause, false, Choice::Run));
    }
    let share = [1.25, 1., 0.9];
    let whole: f32 = share[..keys.len()].iter().sum();
    let mut x = inner.left();
    let room = inner.width() - 8. * (keys.len() - 1) as f32;
    for ((name, main, act), part) in keys.into_iter().zip(share) {
        let b = rect(x, y, room * part / whole, h);
        x = b.right() + 8.;
        if design::action(ui, b, name, "", p, main) {
            choice = Some(act);
        }
    }

    let below = Rect::from_min_max(pos2(inner.left(), y + h + 16.), inner.max);
    heading(&g, below, ["", "Latest", ""], None, p);
    let log = Rect::from_min_max(below.min + vec2(0., 28.), below.max - vec2(0., 6.));
    display(&g, log, p);
    let lines = log.shrink2(vec2(10., 7.));
    event_log(ui, lines, events.iter(), LOG_PAIR)
        .map(Choice::Task)
        .or(choice)
}
/// Height of the display with what waits, and of an event over two lines.
const ASK: f32 = 146.;
const LOG_PAIR: f32 = 33.;
/// Height of the owner's keys.
const MAIN_KEYS: f32 = 50.;
/// Recent events, one line each. Returns the task of the one pressed.
pub fn event_log<'a>(
    ui: &egui::Ui,
    r: Rect,
    events: impl Iterator<Item = &'a Event>,
    row: f32,
) -> Option<String> {
    let mut choice = None;
    let g = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let rows = (r.height() / row) as usize;
    let mut any = false;
    for (i, e) in events.take(rows).enumerate() {
        any = true;
        let b = rect(r.left(), r.top() + i as f32 * row, r.width(), row);
        let who = if e.who == "user" { "you" } else { &e.who }.to_uppercase();
        let who = match &e.to {
            Some(to) => format!("{who} to {}", to.to_uppercase()),
            None => who,
        };
        let says = e.says();
        let parts = [
            (format!("{:>3} ", board_view::age(e.time)), DISPLAY_DIM),
            (format!("{who} "), AMBER),
            (says.clone(), DISPLAY_INK),
            (format!("  {}", e.title), DISPLAY_DIM),
        ];
        let about = format!("{says}\n{}", e.title);
        if display_row(ui, &g, b, &parts, &about, ("log", e.id)) && !e.task.is_empty() {
            choice = Some(e.task.clone());
        }
    }
    if !any {
        design::text_rect(&g, r, "Nothing yet", mono(12.), DISPLAY_DIM, 1);
    }
    choice
}
