//! The lines around the board's columns stay whole, whether a column is full,
//! scrolled or short.
use super::*;
use eframe::egui::{Event, Modifiers, MouseWheelUnit, Pos2, Rect, Shape, Vec2, pos2, vec2};

/// Cards in each column. The two longest never fit.
const CARDS: [(&str, usize); 5] = [
    ("open", 40),
    ("working", 2),
    ("blocked", 1),
    ("review", 40),
    ("done", 0),
];
const SCROLLED: usize = 3;

fn title(lane: usize, n: usize) -> String {
    format!("{} card {}", CARDS[lane].0, n + 1)
}
fn columns(look: Appearance) -> Studio {
    let mut app = example();
    app.set_appearance(look);
    let now = since_epoch();
    let mut tasks = Vec::new();
    for (lane, (status, cards)) in CARDS.into_iter().enumerate() {
        for n in 0..cards {
            let owner = ["codex", "opus", "gemini"][n % 3];
            tasks.push(
                json!({"id":format!("{lane}-{n:04}"),"status":status,"priority":n % 5 + 1,
                "title":title(lane, n),"owner":owner,
                "next_action":"Compare both runs","updated":now - 60. * n as f64}),
            );
        }
    }
    app.apply_preview(json!({"type":"project_state","data":{"stream_id":"preview","project_id":"lab","rev":80,"tasks":tasks}}));
    app
}

/// Everything drawn over the column of `card`, which is the first one in it and
/// where it lies before anything scrolls, keeps off the column's lines.
fn keeps_off(h: &Harness<'_, Studio>, card: Rect, name: &str) {
    /// The line of a column, and the least room between it and a card.
    const LINE: f32 = 3.5;
    const GAP: f32 = 4.;
    let shapes = &h.output().shapes;
    // The frame is the smallest one around the card.
    let around = |shape: &Shape| match shape {
        Shape::Rect(r) if r.stroke.width == LINE && r.rect.contains_rect(card) => Some(r.rect),
        _ => None,
    };
    let frames = shapes.iter().enumerate();
    let frames = frames.filter_map(|(i, s)| Some((i, around(&s.shape)?)));
    let (i, frame) = frames
        .min_by(|a, b| a.1.area().total_cmp(&b.1.area()))
        .unwrap();
    let caption = frame.with_max_y(card.top() - GAP);
    let cards = Rect::from_x_y_ranges(frame.x_range(), card.top()..=frame.bottom() - LINE - GAP);
    let mut found = 0;
    for s in &shapes[i + 1..] {
        let seen = s
            .shape
            .visual_bounding_rect()
            .intersect(s.clip_rect)
            .intersect(frame);
        if seen.is_positive() {
            // Lines are drawn as wide as they are and half a pixel more.
            let inside = [caption, cards]
                .iter()
                .any(|r| r.expand(0.5).contains_rect(seen));
            assert!(inside, "{name}: {seen:?} in the column {frame:?}");
            found += 1;
        }
    }
    assert!(found > 0, "{name}: nothing was drawn in {frame:?}");
}

/// Scrolls what is under `at`, where the pointer stays and lifts a card.
fn wheel(h: &mut Harness<'_, Studio>, at: Pos2, down: f32) {
    h.hover_at(at);
    h.run_steps(1);
    h.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0., -down),
        modifiers: Modifiers::NONE,
    });
    h.run_steps(8);
}
/// Where a column's first card is, in points. The harness knows it in pixels.
fn first(h: &Harness<'_, Studio>, lane: usize) -> Option<Rect> {
    let title = title(lane, 0);
    let card = h.query_by_label(&title)?.rect();
    Some(card / h.ctx.pixels_per_point())
}

/// `window` in points, each of them `scale` pixels.
fn lines(name: &str, look: Appearance, window: Vec2, scale: f32) {
    /// Both end in the middle of a card, the second with one cut at the top.
    /// The last one is past the end.
    const STATES: [(&str, f32); 3] = [("full", 0.), ("scrolled", 163.), ("end", 1e5)];
    let pictures = std::env::var_os("ZC_NATIVE_PICTURES").map(std::path::PathBuf::from);
    let mut h = ready(columns(look), pictures.is_some(), window);
    let screen = h.input_mut().viewports.values_mut().next().unwrap();
    screen.native_pixels_per_point = Some(scale);
    h.state_mut().detach();
    h.run_steps(8);
    // A narrow window shows one column at a time.
    let tab = "Review  40";
    if h.query_by_label(tab).is_some() {
        h.get_by_label(tab).click();
        h.run_steps(8);
    }
    let shown: Vec<_> = (0..CARDS.len())
        .filter_map(|lane| first(&h, lane))
        .collect();
    let review = first(&h, SCROLLED).unwrap();
    for (state, down) in STATES {
        wheel(&mut h, pos2(review.center().x, window.y / 2.), down);
        let name = format!("{name}-{state}");
        if let Some(dir) = &pictures {
            h.render()
                .unwrap()
                .save(dir.join(format!("{name}.png")))
                .unwrap();
        }
        for card in &shown {
            keeps_off(&h, *card, &name);
        }
    }
}
/// The columns by day and by night in a window of `size` pixels, at each scale
/// of the display.
fn at_scales(window: &str, size: Vec2, scales: &[f32]) {
    for (version, night) in [("day", false), ("night", true)] {
        for &scale in scales {
            let name = format!("columns-{window}-{version}-{}", scale * 100.);
            lines(&name, look(Style::Comic, false, night), size / scale, scale);
        }
    }
}
const SCALES: [f32; 3] = [1., 1.25, 1.5];
#[test]
fn columns_on_a_large_screen() {
    at_scales("large", vec2(3440., 1440.), &SCALES);
}
#[test]
fn columns_in_the_usual_window() {
    at_scales("usual", vec2(1400., 900.), &SCALES);
}
#[test]
fn a_column_in_the_smallest_window() {
    at_scales("small", SMALL, &[1.]);
}

/// The wheel stops at the last card of a full column, and moves nothing in a
/// column whose cards all fit.
#[test]
fn a_column_ends_with_its_last_card() {
    const SHORT: usize = 1;
    let window = vec2(1400., 900.);
    let mut h = ready(columns(look(Style::Comic, false, false)), false, window);
    h.state_mut().detach();
    h.run_steps(8);
    for (lane, to_end) in [(SHORT, 0.), (SCROLLED, 1e5)] {
        let at = pos2(first(&h, lane).unwrap().center().x, window.y / 2.);
        let last = |h: &Harness<'_, Studio>| {
            let bottom = |n| {
                let named = title(lane, n);
                let cards = h.query_all_by_label(&named);
                cards.map(|card| card.rect().bottom()).reduce(f32::max)
            };
            (0..CARDS[lane].1).filter_map(bottom).reduce(f32::max)
        };
        wheel(&mut h, at, to_end);
        let end = last(&h);
        for _ in 0..3 {
            wheel(&mut h, at, 100.);
            assert_eq!(last(&h), end, "{} moves on", CARDS[lane].0);
        }
    }
}
