//! Home as a mixing desk: a channel strip per agent beside the master.
use super::{
    super::{
        dashboard::sentence,
        home::{Art, Choice, Home, Member, latest},
        story::Event,
    },
    *,
};
use design::{hit, passage, rect};

/// Narrowest channel strip, and the widest and narrowest master module.
const STRIP: f32 = 206.;
const MASTER: (f32, f32) = (300., 390.);
const GAP: f32 = 10.;
const STRIP_HEIGHT: (f32, f32) = (430., 560.);
/// Room between a module's edge and its parts.
const PAD: f32 = 18.;
const LOG_ROWS: usize = 12;

pub fn draw(
    ui: &mut egui::Ui,
    home: &Home,
    events: &[Event],
    art: &Art,
    p: Paint,
) -> Option<Choice> {
    let width = ui.available_width() - 4.;
    let start = ui.cursor().min;
    let n = home.crew.len().max(1);
    let master = (width * 0.29).clamp(MASTER.0, MASTER.1);
    let beside = width - master - GAP >= STRIP * n.min(2) as f32 + GAP;
    let room = if beside { width - master - GAP } else { width };
    let columns = (((room + GAP) / (STRIP + GAP)) as usize).clamp(1, n);
    let strip = (room - GAP * (columns - 1) as f32) / columns as f32;
    let rows = n.div_ceil(columns);
    let height = (ui.available_height() - 66.).clamp(STRIP_HEIGHT.0, STRIP_HEIGHT.1);
    let top = if beside {
        start.y
    } else {
        start.y + height * 0.86 + GAP
    };
    let mut choice = None;
    for (i, m) in home.crew.iter().enumerate() {
        let r = rect(
            start.x + (i % columns) as f32 * (strip + GAP),
            top + (i / columns) as f32 * (height + GAP),
            strip,
            height,
        );
        if ui.is_rect_visible(r) {
            choice = channel(ui, r, i, m, art, p).or(choice);
        }
    }
    let board = if beside {
        rect(start.x + room + GAP, start.y, master, height)
    } else {
        rect(start.x, start.y, width, height * 0.86)
    };
    choice = master_module(ui, board, home, events, art, p).or(choice);
    let bottom = (top + rows as f32 * (height + GAP) - GAP).max(board.bottom());
    ui.advance_cursor_after_rect(Rect::from_min_max(start, pos2(start.x + width, bottom)));
    choice
}

/// One agent's strip: its eye, level, task display, share of tasks done and keys.
fn channel(ui: &egui::Ui, r: Rect, i: usize, m: &Member, art: &Art, p: Paint) -> Option<Choice> {
    let g = ui
        .painter()
        .with_clip_rect(r.expand(6.).intersect(ui.clip_rect()));
    module(&g, r, p);
    screws(&g, r, p);
    let inner = r.shrink2(vec2(PAD, 14.));
    let lit = if m.stopped {
        RED
    } else if m.working {
        GREEN
    } else {
        AMBER
    };
    let number = format!("{:02}", i + 1);
    heading(
        &g,
        inner,
        &number,
        &m.title(),
        Some((lit, m.working || m.stopped)),
        p,
    );
    let hue = m.look.hue(false);
    let head = inner.top() + 28.;
    let keys = 36.;
    let bottom = inner.bottom() - 6. - keys;
    // The eye takes the upper part, the task display the rest.
    let size = (inner.width() - 52.).min((bottom - head) * 0.47).max(90.);
    let eye = pos2(inner.left() + (inner.width() - 46.) / 2., head + size / 2.);
    let res = hit(
        ui,
        Rect::from_center_size(eye, Vec2::splat(size)),
        &format!("Inspect @{}", m.name),
        ("eye", i),
    );
    g.circle_filled(eye, size * 0.46, DISPLAY);
    let shine = if res.hovered() { 90 } else { 46 };
    if m.working || res.hovered() {
        design::glow(&g, eye, size * 0.46, hue, shine);
    }
    let frame = if m.working && art.moving {
        32 + (art.clock * 24.) as usize % 32
    } else {
        0
    };
    m.look.draw(&g, art.cast.frame(frame), eye, size * 0.78);
    lens(&g, eye, size, p);
    let mut choice = res
        .on_hover_text(format!("@{}: {}", m.name, m.doing))
        .clicked()
        .then(|| Choice::Member(m.name.clone()));

    let level = rect(inner.right() - 34., head, 34., size);
    display(&g, level);
    let wobble = if m.working && art.moving {
        (art.clock * 7.3 + i as f32 * 2.1).sin() * 0.05 + (art.clock * 2.7).sin() * 0.05
    } else {
        0.
    };
    meter(&g, level.shrink(6.), m.energy + wobble, hue);

    let low = head + size + 12.;
    let track = Rect::from_min_max(
        pos2(inner.right() - 48., low + 10.),
        pos2(inner.right() - 22., bottom - 16.),
    );
    let glass = Rect::from_min_max(
        pos2(inner.left(), low),
        pos2(track.left() - 14., bottom - 10.),
    );
    let open = m.task.as_ref().is_some_and(|_| {
        hit(
            ui,
            glass,
            &format!("Open @{}'s task", m.name),
            ("strip-task", i),
        )
        .clicked()
    });
    if open {
        choice = m.task.clone().map(Choice::Task);
    }
    display(&g, glass);
    let text = glass.shrink2(vec2(10., 9.));
    let g2 = g.with_clip_rect(text.intersect(g.clip_rect()));
    let mut y = text.top();
    let line = |y: &mut f32, s: &str, c: C, rows: usize| {
        *y += passage(
            &g2,
            pos2(text.left(), *y),
            text.width(),
            s,
            mono(12.5),
            c,
            rows,
        ) + 3.;
    };
    line(&mut y, "TASK", DISPLAY_DIM, 1);
    line(&mut y, &m.doing.to_uppercase(), DISPLAY_INK, 3);
    y += 5.;
    line(&mut y, "STATUS", DISPLAY_DIM, 1);
    line(&mut y, &m.state.replace('_', " ").to_uppercase(), AMBER, 1);
    y += 5.;
    let count = format!("{} OF {} DONE", m.done, m.given);
    line(&mut y, &count, DISPLAY_DIM, 1);
    fader(&g, track, m.share(), p);
    for (v, name) in [(1., "100"), (0.5, "50"), (0., "0")] {
        let y = track.bottom() - v * track.height();
        design::right(&g, inner.right() + 6., y, name, mono(9.5), p.quiet);
    }

    let w = (inner.width() - 8.) / 2.;
    let y = inner.bottom() - keys;
    let follow = legend(
        ui,
        rect(inner.left(), y, w, keys),
        "Solo",
        &format!("Follow @{} on Live", m.name),
        m.followed,
        p,
    );
    if follow {
        choice = Some(Choice::Follow(m.name.clone()));
    }
    let about = if m.stopped {
        format!("Let @{} take work again", m.name)
    } else {
        format!("Stop @{} and its running turn", m.name)
    };
    if legend(
        ui,
        rect(inner.left() + w + 8., y, w, keys),
        "Mute",
        &about,
        m.stopped,
        p,
    ) {
        choice = Some(Choice::Stop(m.name.clone()));
    }
    choice
}

fn master_module(
    ui: &mut egui::Ui,
    r: Rect,
    home: &Home,
    events: &[Event],
    art: &Art,
    p: Paint,
) -> Option<Choice> {
    let mut choice = None;
    let g = ui
        .painter()
        .with_clip_rect(r.expand(6.).intersect(ui.clip_rect()));
    module(&g, r, p);
    screws(&g, r, p);
    let inner = r.shrink2(vec2(PAD, 14.));
    heading(&g, inner, "Master", &home.project, None, p);
    let glass = rect(
        inner.left(),
        inner.top() + 28.,
        inner.width(),
        (r.height() * 0.27).max(104.),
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
        let count = if home.reviews > 1 {
            format!("YOUR APPROVAL, 1 OF {}", home.reviews)
        } else {
            "YOUR APPROVAL".into()
        };
        line(&count, 12.5, DISPLAY_INK, 1);
        line(&w.title.to_uppercase(), 14., AMBER, 2);
        let said = if w.who.is_empty() {
            w.said.clone()
        } else {
            format!("{}: {}", sentence(&w.who), w.said)
        };
        line(&said.to_uppercase(), 12., DISPLAY_DIM, 4);
    } else {
        line("GOAL", 12.5, DISPLAY_DIM, 1);
        line(&home.goal.to_uppercase(), 14., DISPLAY_INK, 3);
        let count = format!(
            "{} WORKING, {} QUEUED, {} OF {} DONE",
            home.working, home.queued, home.done, home.total
        );
        line(&count, 12., AMBER, 2);
    }

    // Keys: the decision when one waits, otherwise the next step.
    let y = glass.bottom() + 12.;
    let h = 46.;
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

    let area = rect(inner.left(), y + h + 12., inner.width(), 20.);
    heading(&g, area, "Latest", "", None, p);
    let strip = rect(inner.left(), area.bottom() + 4., inner.width(), 34.);
    display(&g, strip);
    let news = events
        .first()
        .map(|e| format!("{}: {}", sentence(&e.who), e.says()));
    ticker(
        &g,
        strip.shrink2(vec2(12., 0.)),
        news.as_deref().unwrap_or("No activity yet"),
        art,
    );
    let log = Rect::from_min_max(
        pos2(inner.left(), strip.bottom() + 8.),
        pos2(inner.right(), inner.bottom()),
    );
    if log.height() > 34. {
        display(&g, log);
        choice = event_log(ui, log.shrink2(vec2(10., 8.)), events).or(choice);
    }
    choice
}
/// Speed of the running line of text, points a second.
const CRAWL: f32 = 44.;
/// One line of dot-matrix text that runs past when it is too long.
fn ticker(g: &Painter, r: Rect, text: &str, art: &Art) {
    let dot = 2.;
    let g = g.with_clip_rect(r.intersect(g.clip_rect()));
    let full = matrix_width(text, dot);
    let y = r.center().y - 3.5 * dot;
    if full <= r.width() || !art.moving {
        matrix(&g, pos2(r.left(), y), r.width(), dot, text, DISPLAY_INK);
        return;
    }
    let lap = full + 60.;
    let shift = (art.clock * CRAWL) % lap;
    for x in [r.left() - shift, r.left() - shift + lap] {
        matrix(&g, pos2(x, y), full, dot, text, DISPLAY_INK);
    }
}
/// Recent events, one line each, that open their task.
fn event_log(ui: &mut egui::Ui, r: Rect, events: &[Event]) -> Option<Choice> {
    let mut choice = None;
    let row = 19.;
    let g = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let rows = ((r.height() / row) as usize).min(LOG_ROWS);
    for (i, e) in latest(events, rows).enumerate() {
        let b = rect(r.left(), r.top() + i as f32 * row, r.width(), row);
        let res = hit(ui, b, &e.says(), ("log", e.id)).on_hover_text(e.says());
        if res.hovered() {
            g.rect_filled(b, 2., C::from_white_alpha(18));
        }
        let mut job = egui::text::LayoutJob::default();
        let mut add = |s: &str, c: C| {
            job.append(
                s,
                0.,
                egui::TextFormat {
                    font_id: mono(11.5),
                    color: c,
                    ..Default::default()
                },
            );
        };
        add(&format!("{:>3} ", board_view::age(e.time)), DISPLAY_DIM);
        add(&format!("{} ", e.who.to_uppercase()), AMBER);
        add(&e.says(), DISPLAY_INK);
        job.wrap = egui::text::TextWrapping::truncate_at_width(r.width());
        let line = g.layout_job(job);
        g.galley(
            pos2(b.left(), b.center().y - line.size().y / 2.),
            line,
            DISPLAY_INK,
        );
        if res.clicked() && !e.task.is_empty() {
            choice = Some(Choice::Task(e.task.clone()));
        }
    }
    choice
}
