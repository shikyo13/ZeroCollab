//! Home as a comic: the issue's cover, with the team's news beside it.
use super::{
    super::{
        dashboard::sentence,
        home::{Art, Choice, Home, Member, Waiting, latest},
        poses::Robot,
        story::Event,
    },
    *,
};
use design::{alpha, hit, rect};

/// Page width at which the news moves beside the cover.
const SPREAD: f32 = 760.;
/// Share of a spread the cover takes.
const COVER: f32 = 0.6;
const GUTTER: f32 = 14.;
const COVER_LEAST: f32 = 430.;
const COVER_MOST: f32 = 680.;
/// Height of a line of work to come, and of the panel around the lines.
const NEXT_ROW: f32 = 39.;
const NEXT_PANEL: f32 = 52.;
/// Most robots on the cover, and rows in the news panels.
const CAST: usize = 5;
const CREW_ROWS: usize = 6;
const NEWS: usize = 6;
/// Room inside a news panel.
const PAD: f32 = 16.;
const HEADING: f32 = 24.;

pub fn draw(ui: &mut Ui, home: &Home, events: &[Event], art: &Art, p: Paint) -> Option<Choice> {
    let c = Palette::new(p.look);
    let width = ui.available_width() - 6.;
    let tall = ui.available_height() - 66.;
    // Without a team and news there is nothing to put beside the cover.
    let alone = home.crew.is_empty() && home.waiting.is_none() && events.is_empty();
    if width < SPREAD {
        let r = design::block(ui, tall.clamp(COVER_LEAST, 520.));
        let cover = cover(ui, r, home, art, &c, p);
        ui.add_space(GUTTER);
        ui.spacing_mut().item_spacing.y = 0.;
        let next = next_up(ui, home, &c, p);
        return news(ui, home, events, &c, p).or(next).or(cover);
    }
    let start = ui.cursor().min;
    let left = if alone { width } else { width * COVER };
    // The cover fills the page down to the work to come.
    let next = match home.next_up.len() {
        0 => 0.,
        n => NEXT_PANEL + n as f32 * NEXT_ROW + GUTTER,
    };
    let height = (ui.available_height() - next).clamp(COVER_LEAST, COVER_MOST);
    let page = rect(start.x, start.y, left, height);
    let mut choice = cover(ui, page, home, art, &c, p);
    let mut bottom = page.bottom();
    let mut column = |r: Rect, add: &mut dyn FnMut(&mut Ui) -> Option<Choice>| {
        let shown = ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            add(ui)
        });
        bottom = bottom.max(shown.response.rect.bottom());
        shown.inner
    };
    let under = rect(start.x, page.bottom() + GUTTER, left, tall);
    let next = column(under, &mut |ui| next_up(ui, home, &c, p));
    let side = rect(page.right() + GUTTER, start.y, width - left - GUTTER, tall);
    let told = if alone {
        None
    } else {
        column(side, &mut |ui| news(ui, home, events, &c, p))
    };
    ui.advance_cursor_after_rect(Rect::from_min_max(start, pos2(side.right(), bottom)));
    choice = next.or(told).or(choice);
    choice
}
/// Work nobody is doing yet.
fn next_up(ui: &mut Ui, home: &Home, c: &Palette, p: Paint) -> Option<Choice> {
    if home.next_up.is_empty() {
        return None;
    }
    news_panel(ui, "Up next", c, false, |ui| {
        let mut choice = None;
        for (i, t) in home.next_up.iter().enumerate() {
            if i > 0 {
                divider(ui, c);
            }
            let r = design::block(ui, 26.);
            let res = hit(ui, r, &format!("Open {}", t.title), ("next", &t.id));
            let g = ui.painter();
            if res.hovered() {
                g.rect_filled(r.expand2(vec2(8., 4.)), 0., alpha(c.yellow, 70));
            }
            let blocked = t.state == "Blocked";
            let tag = g.layout_job(lettered(
                t.state,
                13.5,
                if blocked { C::WHITE } else { c.words },
                0.03,
            ));
            let plate = Rect::from_center_size(
                pos2(r.left() + 36., r.center().y),
                vec2(72., tag.size().y + 5.),
            );
            let fill = if blocked { c.red } else { c.balloon };
            g.rect(plate, 0., fill, (2., c.ink), StrokeKind::Inside);
            g.galley(plate.center() - tag.size() / 2., tag, c.words);
            let mut job = LayoutJob::default();
            let mut add = |text: &str, gap: f32, color: C| {
                job.append(
                    text,
                    gap,
                    egui::TextFormat {
                        font_id: hand(16.),
                        color,
                        ..Default::default()
                    },
                );
            };
            add(&t.title, 0., c.words);
            add(&t.why, 12., p.quiet);
            let room = if t.owner.is_empty() { 0. } else { 34. };
            job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 86. - room);
            let words = g.layout_job(job);
            g.galley(
                pos2(r.left() + 84., r.center().y - words.size().y / 2.),
                words,
                c.words,
            );
            if let Some(m) = home.crew.iter().find(|m| m.name == t.owner) {
                mug(g, pos2(r.right() - 15., r.center().y), 28., m.look, p, c);
            }
            if res
                .on_hover_text(format!("{}\n{}", t.title, t.why).trim())
                .clicked()
            {
                choice = Some(Choice::Task(t.id.clone()));
            }
        }
        choice
    })
}

/// Cover colours: ground and rays, on day paper and in the night edition.
pub fn sky(night: bool) -> (C, C) {
    if night {
        (rgb(0x3a2f63), rgb(0x4c3f80))
    } else {
        (rgb(0xffcb62), rgb(0xffdf98))
    }
}
/// How far the burst of the cover swells and shrinks, points.
const SWELL: f32 = 2.5;
fn cover(ui: &mut Ui, r: Rect, home: &Home, art: &Art, c: &Palette, p: Paint) -> Option<Choice> {
    // Its button is placed freely, which must not move what comes below.
    let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(r));
    let mut choice = None;
    let g = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let (ground, ray) = sky(p.look.night);
    g.rect_filled(r, 0., ground);
    rays(
        &g,
        r,
        r.lerp_inside(vec2(0.5, 0.62)),
        SUNBURST,
        art.clock * RAY_SPEED,
        ray,
    );
    let tone = rect(
        r.left(),
        r.lerp_inside(vec2(0., 0.7)).y,
        r.width(),
        r.height() * 0.3,
    );
    halftone(&g, tone, alpha(c.ink, 22));

    // Masthead beside the corner box.
    let corner = vec2(104., 62.);
    let head = Rect::from_min_max(
        r.min + vec2(20., 14.),
        pos2(
            r.right() - corner.x - 48.,
            r.top() + 14. + r.height() * 0.24,
        ),
    );
    let bottom = masthead(&g, head, &home.project, c);
    let count = Rect::from_min_size(pos2(r.right() - corner.x - 20., r.top() + 18.), corner);
    g.rect(count, 0., c.balloon, (LINE_INK, c.ink), StrokeKind::Inside);
    design::center(
        &g,
        count.center().x,
        count.top() + 23.,
        format!("{} of {}", home.done, home.total),
        lettering(21.),
        c.words,
    );
    design::center(
        &g,
        count.center().x,
        count.bottom() - 17.,
        "tasks done",
        hand(14.),
        c.words,
    );

    // The robots stand along the bottom, the busiest in the middle.
    let floor = r.bottom() - 6.;
    let shown = home.crew.len().min(CAST);
    let slot = r.width() / shown.max(1) as f32;
    let tallest = (r.height() * 0.58).min(slot * 1.5);
    let seat = |i: usize| {
        let middle = (shown - 1) / 2;
        let step = i.div_ceil(2);
        if i % 2 == 1 {
            middle + step
        } else {
            middle - step
        }
    };

    // Work under way in a burst behind them.
    let burst_size = vec2((r.width() * 0.44).min(330.), (r.height() * 0.33).min(210.));
    let spot = Rect::from_min_size(
        pos2(
            r.right() - burst_size.x - 16.,
            (floor - tallest - burst_size.y * 0.78).max(count.bottom() + 6.),
        ),
        burst_size,
    );
    let swell = (art.clock * 2.2).sin() * SWELL;
    burst(&g, spot.expand(swell), c.yellow, c);
    let (figure, about, more) = figures(home);
    design::center(
        &g,
        spot.center().x,
        spot.center().y,
        figure,
        lettering(burst_size.y * 0.29),
        c.ink,
    );
    design::center(
        &g,
        spot.center().x,
        spot.center().y - burst_size.y * 0.25,
        about,
        hand(17.),
        c.ink,
    );
    design::center(
        &g,
        spot.center().x,
        spot.center().y + burst_size.y * 0.2,
        more,
        hand(15.),
        c.ink,
    );

    if home.crew.is_empty() {
        team::strangers(&g, r, floor, r.height() * 0.42, art, c);
    }
    for (i, m) in home.crew.iter().take(shown).enumerate() {
        let x = r.left() + (seat(i) as f32 + 0.5) * slot;
        if let Some(name) = robot(
            ui,
            &g,
            m,
            pos2(x, floor),
            tallest * if i == 0 { 1. } else { 0.86 },
            slot,
            art,
            i,
            c,
        ) {
            choice = Some(Choice::Member(name));
        }
    }
    if home.crew.len() > shown {
        let more = format!("and {} more", home.crew.len() - shown);
        caption(&g, pos2(r.left() + 14., floor - 36.), &more, 160., false, c);
    }

    // The goal, and the next thing to do.
    let width = (r.width() * 0.62).min(400.);
    let goal = tilted_caption(&g, pos2(r.left() + 22., bottom + 12.), &home.goal, width, c);
    let at = pos2(r.left() + 24., goal.bottom() + 12.);
    let button = ui.scope_builder(
        egui::UiBuilder::new().max_rect(Rect::from_min_size(at, vec2(width, 54.))),
        |ui| pow(ui, home.next, Pow::Red, 19., c),
    );
    if button.inner.clicked() {
        choice = Some(Choice::Next);
    }
    g.rect_stroke(r, 0., (PANEL_INK, c.ink), StrokeKind::Inside);
    choice
}
/// The number worth a starburst, what it counts, and the line under it.
fn figures(home: &Home) -> (String, &'static str, String) {
    if home.crew.is_empty() {
        ("0".into(), "Teammates", "so far".into())
    } else if home.working > 0 {
        let more = if home.queued > 0 {
            format!("{} queued", home.queued)
        } else {
            "on it now".into()
        };
        (home.working.to_string(), "Working", more)
    } else if home.waits > 0 {
        (home.waits.to_string(), "Waiting", "for you".into())
    } else if home.queued > 0 {
        (home.queued.to_string(), "Queued", home.state.to_lowercase())
    } else {
        let left = home.total - home.done;
        (left.to_string(), "Tasks left", home.state.to_lowercase())
    }
}
/// The project's name across the top of the cover, on two lines when it is
/// long. Returns the bottom of the lettering.
fn masthead(g: &Painter, area: Rect, name: &str, c: &Palette) -> f32 {
    const FULL: f32 = 112.;
    const TILT: f32 = -0.06;
    /// Lettering smaller than this goes on two lines.
    const SMALL: f32 = 62.;
    let name = name.to_uppercase();
    let measure = |s: &str| g.layout_job(lettered(s, FULL, c.red, 0.03)).size();
    let fit = |lines: &[&str]| {
        lines.iter().fold(FULL, |size, line| {
            let full = measure(line);
            size.min(FULL * area.width() / full.x)
                .min(FULL * area.height() / (full.y * lines.len() as f32 * 0.92))
        })
    };
    let mut lines = vec![name.as_str()];
    let mut size = fit(&lines);
    if size < SMALL
        && let Some(cut) = name
            .match_indices(' ')
            .map(|(i, _)| i)
            .min_by_key(|i| i.abs_diff(name.len() / 2))
    {
        let two = vec![&name[..cut], &name[cut + 1..]];
        let stacked = fit(&two);
        if stacked > size {
            (lines, size) = (two, stacked);
        }
    }
    let mut y = area.top();
    for line in lines {
        let full = measure(line) * (size / FULL);
        let at = pos2(area.left() + full.x / 2., y + full.y / 2.);
        effect(g, at, line, size, c.red, TILT, c);
        y += full.y * 0.92;
    }
    y
}
/// One robot on the cover. Returns its name when pressed.
#[expect(clippy::too_many_arguments, reason = "One drawing with its place")]
fn robot(
    ui: &Ui,
    g: &Painter,
    m: &Member,
    feet: Pos2,
    height: f32,
    slot: f32,
    art: &Art,
    i: usize,
    c: &Palette,
) -> Option<String> {
    let area = Rect::from_min_max(
        pos2(feet.x - slot * 0.42, feet.y - height),
        pos2(feet.x + slot * 0.42, feet.y),
    );
    let about = format!("{}: {}", m.title(), m.doing);
    let res = hit(ui, area, &format!("Inspect @{}", m.name), ("cover", i)).on_hover_text(about);
    let beat = if m.working && art.moving {
        (art.clock * 3.4 + i as f32 * 1.9).sin()
    } else {
        0.
    };
    let hop = if res.hovered() { 8. } else { beat.abs() * 5. };
    g.add(Shape::ellipse_filled(
        feet - vec2(0., 4.),
        vec2(height * 0.26, 7.),
        design::alpha(C::BLACK, 60),
    ));
    let robot = Robot {
        pose: m.pose,
        look: m.look,
        feet: feet - vec2(0., hop),
        height,
        flip: i % 2 == 1,
        life: art.life(g.ctx(), &m.name, m.pose, m.working),
    };
    art.poses.draw(g, &robot);
    // A plate at its feet says what it is doing.
    let mut job = lettered(&m.title(), 15., c.words, 0.02);
    job.append(
        &m.status(),
        7.,
        egui::TextFormat {
            font_id: hand(14.),
            color: c.words,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(slot - 26.);
    let words = g.layout_job(job);
    let size = words.size() + vec2(16., 7.);
    let plate = Rect::from_center_size(feet - vec2(0., size.y / 2. + 4.), size);
    g.rect(plate, 0., c.balloon, (2.5, c.ink), StrokeKind::Inside);
    g.galley(plate.min + vec2(8., 3.5), words, c.words);
    res.clicked().then(|| m.name.clone())
}

/// A news panel whose contents egui lays out.
fn news_panel<R>(
    ui: &mut Ui,
    heading: &str,
    c: &Palette,
    toned: bool,
    inside: impl FnOnce(&mut Ui) -> R,
) -> R {
    let back = ui.painter().add(Shape::Noop);
    let dots = ui.painter().add(Shape::Noop);
    let reply = Frame::new().inner_margin(PAD).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let h = design::block(ui, HEADING + 8.);
        design::label(
            ui.painter(),
            h.left(),
            h.center().y - 2.,
            heading,
            lettering(HEADING),
            c.words,
        );
        inside(ui)
    });
    let r = reply.response.rect;
    ui.painter().set(
        back,
        Shape::Vec(vec![
            Shape::rect_filled(r, 0., c.balloon),
            Shape::rect_stroke(r, 0., (PANEL_INK, c.ink), StrokeKind::Inside),
        ]),
    );
    if toned {
        ui.painter().set(
            dots,
            tone(ui.ctx(), r.shrink(PANEL_INK), alpha(c.words, 24)),
        );
    }
    ui.add_space(GUTTER);
    reply.inner
}
fn news(ui: &mut Ui, home: &Home, events: &[Event], c: &Palette, p: Paint) -> Option<Choice> {
    ui.spacing_mut().item_spacing.y = 0.;
    let mut choice = None;
    if let Some(w) = &home.waiting {
        choice = needs_you(ui, w, home.waits, c);
    }
    if !home.crew.is_empty() {
        let picked = news_panel(ui, "The crew right now", c, false, |ui| {
            let mut picked = None;
            for (i, m) in home.crew.iter().take(CREW_ROWS).enumerate() {
                if i > 0 {
                    divider(ui, c);
                }
                picked = crew_row(ui, m, i, c, p).or(picked);
            }
            picked
        });
        choice = choice.or(picked);
    }
    if !events.is_empty() {
        let picked = news_panel(ui, "Latest", c, false, |ui| {
            let mut picked = None;
            for (i, e) in latest(events, NEWS).enumerate() {
                if i > 0 {
                    divider(ui, c);
                }
                picked = news_row(ui, e, home, c, p).or(picked);
            }
            picked
        });
        choice = choice.or(picked);
    }
    choice
}
fn needs_you(ui: &mut Ui, w: &Waiting, waits: usize, c: &Palette) -> Option<Choice> {
    let heading = if waits > 1 {
        format!("Needs you!  1 of {waits}")
    } else {
        "Needs you!".into()
    };
    news_panel(ui, &heading, c, true, |ui| {
        let at = ui.cursor().min;
        let words = if w.who.is_empty() {
            format!("{}\n{}", w.title, w.said)
        } else {
            format!("{}: {}\n{}", sentence(&w.who), w.title, w.said)
        };
        let r = balloon(
            ui.painter(),
            at,
            &design::short(&words, 210),
            ui.available_width(),
            Tail::None,
            c,
        );
        ui.allocate_rect(r, Sense::hover());
        ui.add_space(10.);
        let mut choice = None;
        ui.horizontal(|ui| {
            if w.quick && pow(ui, "Approve", Pow::Yellow, 19., c).clicked() {
                choice = Some(Choice::Approve);
            }
            let main = if w.quick { Pow::Plain } else { Pow::Yellow };
            if pow(ui, w.kind.key(), main, 16., c).clicked() {
                choice = Some(Choice::LookCloser);
            }
        });
        choice
    })
}
fn divider(ui: &mut Ui, c: &Palette) {
    let r = design::block(ui, 13.);
    ui.painter().extend(Shape::dashed_line(
        &[r.left_center(), r.right_center()],
        Stroke::new(1.5_f32, alpha(c.words, 70)),
        5.,
        4.,
    ));
}
fn crew_row(ui: &mut Ui, m: &Member, i: usize, c: &Palette, p: Paint) -> Option<Choice> {
    let r = design::block(ui, 50.);
    let about = format!("Open @{}'s work", m.name);
    let res = hit(ui, r, &about, ("crew-row", i));
    let g = ui.painter();
    if res.hovered() {
        g.rect_filled(r.expand2(vec2(8., 4.)), 0., alpha(c.yellow, 70));
    }
    mug(g, pos2(r.left() + 24., r.center().y), 46., m.look, p, c);
    let x = r.left() + 58.;
    let name = g.layout_no_wrap(m.title(), lettering(17.), c.words);
    let wide = name.size().x;
    g.galley(pos2(x, r.top() + 1.), name, c.words);
    design::text_rect(
        g,
        rect(x + wide + 8., r.top() + 1., r.right() - x - wide - 8., 21.),
        &m.doing,
        hand(15.5),
        c.words,
        1,
    );
    let (word, room) = if m.given > 0 {
        (format!("{} of {}", m.done, m.given), 46.)
    } else {
        (m.state.replace('_', " "), 0.)
    };
    if m.given > 0 {
        let hue = m.look.hue(false);
        let track = rect(x, r.bottom() - 19., r.right() - x - room, 13.);
        g.rect_filled(track, 2., c.balloon);
        let mut full = track;
        full.set_width(track.width() * m.share());
        g.rect_filled(full, 2., hue);
        halftone(g, full, alpha(c.ink, 40));
        g.rect_stroke(track, 2., (2., c.ink), StrokeKind::Inside);
        design::right(g, r.right(), track.center().y, word, hand(14.), c.words);
    } else {
        design::label(g, x, r.bottom() - 14., word, hand(14.), p.quiet);
    }
    res.clicked().then(|| match &m.task {
        Some(id) => Choice::Task(id.clone()),
        None => Choice::Member(m.name.clone()),
    })
}
fn news_row(ui: &mut Ui, e: &Event, home: &Home, c: &Palette, p: Paint) -> Option<Choice> {
    let left = ui.cursor().left();
    let x = left + 52.;
    let width = ui.available_width() - 52.;
    let mut job = lettered(&sentence(&e.who), 16., c.words, 0.02);
    let body = |color| egui::TextFormat {
        font_id: hand(15.5),
        color,
        ..Default::default()
    };
    job.append(&e.says(), 7., body(c.words));
    job.append(&board_view::age(e.time), 9., body(p.quiet));
    job.wrap.max_width = width;
    job.wrap.max_rows = 3;
    let words = ui.painter().layout_job(job);
    let r = design::block(ui, words.size().y.max(40.));
    let res = hit(ui, r, &e.says(), ("news", e.id));
    let g = ui.painter();
    if res.hovered() && !e.task.is_empty() {
        g.rect_filled(r.expand2(vec2(8., 4.)), 0., alpha(c.yellow, 70));
    }
    if let Some(m) = home.crew.iter().find(|m| m.name == e.who) {
        mug(g, pos2(left + 20., r.top() + 20.), 38., m.look, p, c);
    } else {
        you(g, pos2(left + 20., r.top() + 20.), 38., &e.who, c);
    }
    g.galley(pos2(x, r.top()), words, c.words);
    (res.clicked() && !e.task.is_empty()).then(|| Choice::Task(e.task.clone()))
}
