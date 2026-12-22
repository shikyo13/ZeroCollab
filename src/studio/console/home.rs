//! Home as a rack: a strip for each agent beside the owner's module.
use super::{
    super::{
        dashboard::sentence,
        home::{Art, Choice, Home, Member},
        story::Event,
    },
    *,
};
use design::{hit, passage, rect};

/// Narrowest channel strip, and the widest and narrowest master module.
const STRIP: f32 = 250.;
const MASTER: (f32, f32) = (300., 390.);
const GAP: f32 = 10.;
const STRIP_HEIGHT: f32 = 412.;
/// Height of the owner's module when it sits above the strips.
const MASTER_ALONE: f32 = 270.;
/// Height of the lists under the strips.
const LISTS: (f32, f32) = (176., 330.);
/// Room between a module's edge and its parts.
const PAD: f32 = 18.;
const LOG_ROW: f32 = 20.;

pub fn draw(
    ui: &mut egui::Ui,
    home: &Home,
    events: &[Event],
    art: &Art,
    p: Paint,
) -> Option<Choice> {
    let width = ui.available_width() - 4.;
    let tall = ui.available_height() - 66.;
    let start = ui.cursor().min;
    let n = home.crew.len().max(1);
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
    for (i, m) in home.crew.iter().enumerate() {
        let r = rect(
            start.x + (i % columns) as f32 * (strip + GAP),
            top + (i / columns) as f32 * (STRIP_HEIGHT + GAP),
            strip,
            STRIP_HEIGHT,
        );
        if ui.is_rect_visible(r) {
            choice = channel(ui, r, i, m, art, p).or(choice);
        }
    }
    let board = if beside {
        rect(start.x + room + GAP, start.y, master, STRIP_HEIGHT)
    } else {
        rect(start.x, start.y, width, MASTER_ALONE)
    };
    choice = master_module(ui, board, home, p).or(choice);
    let below = top + rows as f32 * (STRIP_HEIGHT + GAP);
    let height = (start.y + tall - below).clamp(LISTS.0, LISTS.1);
    let halves = if width >= STRIP * 2. + GAP { 2. } else { 1. };
    let half = (width - GAP * (halves - 1.)) / halves;
    let next = rect(start.x, below, half, height);
    let latest = next.translate(if halves > 1. {
        vec2(half + GAP, 0.)
    } else {
        vec2(0., height + GAP)
    });
    choice = next_up(ui, next, home, p).or(choice);
    choice = news(ui, latest, events, p).or(choice);
    ui.advance_cursor_after_rect(Rect::from_min_max(start, latest.max.max(next.max)));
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
            (format!("{:<8}", t.state), c),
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
/// What the team did last.
fn news(ui: &egui::Ui, r: Rect, events: &[Event], p: Paint) -> Option<Choice> {
    let list = list_module(ui, r, "Latest", p);
    event_log(ui, list, events.iter(), LOG_ROW).map(Choice::Task)
}
/// A module that holds a list on a display. Returns the room for its rows.
pub fn list_module(ui: &egui::Ui, r: Rect, name: &str, p: Paint) -> Rect {
    let g = ui
        .painter()
        .with_clip_rect(r.expand(6.).intersect(ui.clip_rect()));
    module(&g, r, p);
    screws(&g, r, p);
    let inner = r.shrink2(vec2(PAD, 14.));
    heading(&g, inner, name, "", None, p);
    let glass = Rect::from_min_max(inner.min + vec2(0., 28.), inner.max);
    display(&g, glass);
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
    let line = g.layout_job(job);
    g.galley(
        pos2(r.left(), r.center().y - line.size().y / 2.),
        line,
        DISPLAY_INK,
    );
    res.clicked()
}

/// One agent's strip: what it works on, how the turn is going, its latest
/// words, its share of finished tasks, and keys to follow or stop it.
fn channel(ui: &egui::Ui, r: Rect, i: usize, m: &Member, art: &Art, p: Paint) -> Option<Choice> {
    let g = ui
        .painter()
        .with_clip_rect(r.expand(6.).intersect(ui.clip_rect()));
    module(&g, r, p);
    screws(&g, r, p);
    let inner = r.shrink2(vec2(PAD, 14.));
    let hue = m.look.hue(false);
    let face = Rect::from_min_size(inner.min + vec2(0., 2.), Vec2::splat(FACE));
    let res = hit(ui, face, &format!("Inspect @{}", m.name), ("eye", i));
    g.circle_filled(face.center(), FACE * 0.46, DISPLAY);
    if res.hovered() {
        design::glow(&g, face.center(), FACE * 0.46, hue, 90);
    }
    let frame = if m.working && art.moving {
        32 + (art.clock * 24.) as usize % 32
    } else {
        0
    };
    m.look
        .draw(&g, art.cast.frame(frame), face.center(), FACE * 0.8);
    lens(&g, face.center(), FACE, p);
    let mut choice = res.clicked().then(|| Choice::Member(m.name.clone()));

    let lit = if m.stopped {
        RED
    } else if m.working {
        GREEN
    } else {
        AMBER
    };
    let head = Rect::from_min_max(pos2(face.right() + 12., inner.top() + 8.), inner.max);
    heading(
        &g,
        head,
        &m.title(),
        "",
        Some((lit, m.working || m.stopped)),
        p,
    );
    let status = rect(head.left(), head.top() + 24., head.width(), 20.);
    design::text_rect(
        &g,
        status,
        &m.now,
        egui::FontId::proportional(14.5),
        p.quiet,
        1,
    );

    let mut y = face.bottom() + 10.;
    let task = rect(inner.left(), y, inner.width(), 62.);
    if m.task.is_some() {
        let name = format!("Open @{}'s task", m.name);
        if hit(ui, task, &name, ("strip-task", i))
            .on_hover_text(&m.doing)
            .clicked()
        {
            choice = m.task.clone().map(Choice::Task);
        }
    }
    display(&g, task);
    design::label(
        &g,
        task.left() + 10.,
        task.top() + 14.,
        "Task",
        mono(11.5),
        DISPLAY_DIM,
    );
    let title = Rect::from_min_max(task.min + vec2(10., 23.), task.max - vec2(10., 3.));
    design::text_rect(&g, title, &m.doing, mono(13.), DISPLAY_INK, 2);
    y = task.bottom() + 8.;
    if let Some(pace) = &m.pace {
        let row = rect(inner.left(), y, inner.width(), READOUT);
        let c = if pace.quiet() { ORANGE } else { AMBER };
        readouts(&g, row, &pace.facts(), c);
        y = row.bottom() + 8.;
    }

    let keys = rect(
        inner.left(),
        inner.bottom() - 6. - KEYS,
        inner.width(),
        KEYS,
    );
    let done = rect(inner.left(), keys.top() - 34., inner.width(), 22.);
    if m.given > 0 {
        design::label(
            &g,
            done.left(),
            done.center().y,
            "Done",
            design::bold(14.),
            p.ink,
        );
        let count = format!("{} of {}", m.done, m.given);
        design::right(
            &g,
            done.right(),
            done.center().y,
            count,
            design::bold(14.),
            p.ink,
        );
        let bar = Rect::from_min_max(done.min + vec2(40., 0.), done.max - vec2(54., 0.));
        tally(&g, bar, m.done, m.given, hue);
    }
    let words = Rect::from_min_max(pos2(inner.left(), y), pos2(inner.right(), done.top() - 9.));
    if words.height() > 40. {
        display(&g, words);
        let text = words.shrink2(vec2(10., 8.));
        design::label(
            &g,
            text.left(),
            text.top() + 6.,
            "Latest",
            mono(11.5),
            DISPLAY_DIM,
        );
        let body = Rect::from_min_max(text.min + vec2(0., 17.), text.max);
        let said = if m.says.is_empty() {
            "No words yet"
        } else {
            &m.says
        };
        let rows = (body.height() / 17.) as usize;
        design::text_rect(&g, body, said, mono(12.5), DISPLAY_INK, rows);
    }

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
/// Size of an agent's face, and height of a strip's keys.
const FACE: f32 = 62.;
const KEYS: f32 = 36.;

fn master_module(ui: &egui::Ui, r: Rect, home: &Home, p: Paint) -> Option<Choice> {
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
    heading(&g, inner, name, &count, None, p);
    let glass = Rect::from_min_max(
        inner.min + vec2(0., 28.),
        inner.max - vec2(0., 6. + MAIN_KEYS + 12.),
    );
    display(&g, glass);
    let text = glass.shrink2(vec2(12., 10.));
    let g2 = g.with_clip_rect(text.intersect(g.clip_rect()));
    let mut y = text.top();
    let mut line = |s: &str, size: f32, c: C, rows: usize| {
        y += passage(
            &g2,
            pos2(text.left(), y),
            text.width(),
            s,
            mono(size),
            c,
            rows,
        ) + 4.;
    };
    if let Some(w) = &home.waiting {
        line(&w.title, 15., AMBER, 3);
        if !w.who.is_empty() {
            line(&format!("From {}", sentence(&w.who)), 12.5, DISPLAY_DIM, 1);
        }
        line(&w.said, 12.5, DISPLAY_INK, 12);
    } else {
        line(&home.goal, 14., DISPLAY_INK, 9);
        let count = format!(
            "{} working, {} queued, {} of {} done",
            home.working, home.queued, home.done, home.total
        );
        line(&count, 12.5, AMBER, 2);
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

    choice
}
/// Height of the owner's keys.
const MAIN_KEYS: f32 = 46.;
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
