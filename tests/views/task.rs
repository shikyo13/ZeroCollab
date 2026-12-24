//! Every word of an opened card can be read, whether its text is one word or
//! longer than the window.
use super::*;
use eframe::egui::{
    Event, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, Shape, Vec2,
    epaint::{ClippedShape, RectShape},
    pos2, vec2,
};

const LAST: &str = "Those were the last words.";
const LARGE: Vec2 = vec2(3440., 1440.);
const USUAL: Vec2 = vec2(1400., 900.);

/// Titles and texts of the cards: one word, a few paragraphs, and as much as
/// the longest card of a real project.
fn texts() -> [(&'static str, String); 3] {
    let part = "## What it has to do\nThe reader opens an index of a study and finds a record \
                in it without reading the rest. It keeps the order they were written in.\n\n\
                - Records of older versions stay readable, and say which version they are from.\n\
                - A record that is cut off is reported with its place, and nothing after it is lost.\n\n";
    [
        ("Short card", LAST.split(' ').next_back().unwrap().into()),
        ("Middle card", part.repeat(2) + LAST),
        ("Long card", part.repeat(22) + LAST),
    ]
}
fn cards(look: Appearance) -> Studio {
    let mut app = example();
    app.set_appearance(look);
    let tasks: Vec<_> = texts()
        .into_iter()
        .enumerate()
        .map(|(n, (title, text))| {
            let (owner, status) = [("opus", "open"), ("", "working"), ("codex", "blocked")][n];
            json!({"id":format!("t{n}"),"status":status,"priority":3,"title":title,
                "owner":owner,"details":text,"updated":since_epoch() - 7200.})
        })
        .collect();
    app.apply_preview(json!({"type":"project_state","data":{"stream_id":"preview","project_id":"lab","rev":80,"tasks":tasks}}));
    app
}

/// What is drawn, without the groups it is drawn in.
fn drawn(h: &Harness<'_, Studio>) -> Vec<ClippedShape> {
    fn open(clip_rect: Rect, shape: &Shape, all: &mut Vec<ClippedShape>) {
        match shape {
            Shape::Vec(parts) => parts.iter().for_each(|s| open(clip_rect, s, all)),
            shape => all.push(ClippedShape {
                clip_rect,
                shape: shape.clone(),
            }),
        }
    }
    let mut all = Vec::new();
    for s in &h.output().shapes {
        open(s.clip_rect, &s.shape, &mut all);
    }
    all
}
/// Opens a card from its column, which a narrow window shows by itself.
fn open(h: &mut Harness<'_, Studio>, title: &str) {
    let n = texts().iter().position(|(name, _)| *name == title).unwrap();
    let column = format!("{}  1", ["Open", "Working", "Blocked"][n]);
    if h.query_by_label(&column).is_some() {
        h.get_by_label(&column).click();
        h.run_steps(8);
    }
    h.get_all_by_label(title).next().unwrap().click();
    h.run_steps(8);
}
/// Where the card's text is drawn, and what of the window it can be seen in.
fn text(h: &Harness<'_, Studio>, title: &str, name: &str) -> (Rect, Rect) {
    let last = if title == "Short card" {
        "words."
    } else {
        LAST
    };
    let window = h.ctx.content_rect();
    let shown = drawn(h);
    let texts = shown.iter().filter_map(|s| match &s.shape {
        // Its glow is drawn in the same words.
        Shape::Text(t) if t.override_text_color.is_none() && t.galley.text().ends_with(last) => {
            Some((t.visual_bounding_rect(), s.clip_rect))
        }
        _ => None,
    });
    // It is under the board, left of the brief.
    texts
        .filter(|(_, seen)| window.width() <= SMALL.x || seen.center().y > window.center().y)
        .min_by(|a, b| a.0.left().total_cmp(&b.0.left()))
        .unwrap_or_else(|| panic!("{name}: the text is missing"))
}
/// The smallest frame with lines of `width` around `inside`.
fn frame(h: &Harness<'_, Studio>, inside: Rect, width: f32) -> Option<ClippedShape> {
    let line = |s: &ClippedShape| match &s.shape {
        Shape::Rect(RectShape { rect, stroke, .. })
            if stroke.width == width && rect.contains_rect(inside) =>
        {
            Some(rect.area())
        }
        _ => None,
    };
    let frames = drawn(h).into_iter().filter(|s| line(s).is_some());
    frames.min_by(|a, b| line(a).unwrap().total_cmp(&line(b).unwrap()))
}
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

/// Opens every card and reads it to its end.
fn read(window: &str, size: Vec2) {
    /// Lines of a balloon and of the panel it is in.
    const BALLOON: f32 = 3.;
    const PANEL: f32 = 3.5;
    let pictures = std::env::var_os("ZC_NATIVE_PICTURES").map(std::path::PathBuf::from);
    for (version, look) in [
        ("comic", look(Style::Comic, false, false)),
        ("comic-night", look(Style::Comic, false, true)),
        ("console-light", look(Style::Console, true, false)),
        ("console", look(Style::Console, false, false)),
    ] {
        let comic = look.style == Style::Comic;
        let mut h = ready(cards(look), pictures.is_some(), size);
        h.state_mut().detach();
        h.run_steps(8);
        for (n, (title, _)) in texts().iter().enumerate() {
            let name = format!("task-{window}-{version}-{n}");
            open(&mut h, title);
            let shot = |h: &mut Harness<'_, Studio>, state: &str| {
                if let Some(dir) = &pictures {
                    let file = dir.join(format!("{name}{state}.png"));
                    h.render().unwrap().save(file).unwrap();
                }
            };
            shot(&mut h, "");
            if size == SMALL {
                // The whole page scrolls, with the text at its end.
                wheel(&mut h, (size * 0.6).to_pos2(), 1e5);
                shot(&mut h, "-end");
            }
            let (words, seen) = text(&h, title, &name);
            let whole = words.bottom() <= seen.bottom() + 1.;
            if size == SMALL {
                assert!(whole && words.bottom() > seen.top(), "{name}: no end");
            } else {
                assert!(
                    whole || n == 2 || n == 1 && size == USUAL,
                    "{name}: there is room"
                );
                assert!(words.top() >= seen.top(), "{name}: it begins at its top");
            }
            if comic && size != SMALL {
                let balloon = frame(&h, seen.intersect(words), BALLOON).unwrap();
                let line = balloon.shape.visual_bounding_rect();
                let panel = frame(&h, line, PANEL).map(|s| s.shape.visual_bounding_rect());
                let panel = panel.unwrap_or_else(|| panic!("{name}: the balloon leaves its panel"));
                let screen = Rect::from_min_size(Pos2::ZERO, size);
                let inside = balloon.clip_rect.intersect(screen).intersect(panel);
                assert!(
                    inside.contains_rect(line),
                    "{name}: {line:?} is cut at {inside:?}"
                );
            }
            if !whole {
                let board = |h: &Harness<'_, Studio>| {
                    h.get_all_by_label("Short card")
                        .next()
                        .map(|card| card.rect())
                };
                let before = board(&h);
                // Also with the pointer beside the words.
                wheel(&mut h, pos2(words.left() - 5., seen.center().y), 60.);
                let (moved, _) = text(&h, title, &name);
                assert!(
                    moved.top() < words.top() - 30.,
                    "{name}: the wheel moves it"
                );
                wheel(&mut h, pos2(words.center().x, seen.center().y), 1e5);
                shot(&mut h, "-end");
                let (words, seen) = text(&h, title, &name);
                let near = seen.bottom() - 30. ..=seen.bottom() + 1.;
                assert!(
                    near.contains(&words.bottom()),
                    "{name}: {words:?} in {near:?}"
                );
                assert_eq!(before, board(&h), "{name}: the board stays");
            }
            let back = ["Close", "Back"]
                .into_iter()
                .find(|key| h.query_by_label(key).is_some());
            h.get_by_label(back.unwrap()).click();
            h.run_steps(8);
        }
    }
}
#[test]
fn a_card_is_read_on_a_large_screen() {
    read("large", LARGE);
}
#[test]
fn a_card_is_read_in_the_usual_window() {
    read("usual", USUAL);
}
#[test]
fn a_card_is_read_in_the_smallest_window() {
    read("small", SMALL);
}

/// The panel keeps the height it was dragged to for the card that is open, and
/// grows from there for a card that needs more.
#[test]
fn the_panel_keeps_the_height_it_was_given() {
    let mut h = ready(cards(look(Style::Comic, false, false)), false, USUAL);
    h.state_mut().detach();
    h.run_steps(8);
    let panel = |h: &mut Harness<'_, Studio>, title: &str| {
        open(h, title);
        let (words, seen) = text(h, title, title);
        let balloon = frame(h, words.intersect(seen), 3.).unwrap();
        let line = balloon.shape.visual_bounding_rect();
        frame(h, line, 3.5).unwrap().shape.visual_bounding_rect()
    };
    let long = panel(&mut h, "Long card");
    let short = panel(&mut h, "Short card");
    assert!(long.height() > short.height() + 60., "{long:?} {short:?}");
    let button = |pos: Pos2, pressed: bool| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let drag = |h: &mut Harness<'_, Studio>, panel: Rect, up: f32| {
        let edge = pos2(panel.center().x, panel.top() - 12.);
        h.hover_at(edge);
        h.run_steps(2);
        h.event(button(edge, true));
        h.run_steps(1);
        for part in [0.3, 0.6, 1.] {
            h.hover_at(edge - vec2(0., up * part));
            h.run_steps(1);
        }
        h.event(button(edge - vec2(0., up), false));
        h.run_steps(8);
    };
    let near = |r: Rect, height: f32| assert!((r.height() - height).abs() < 2., "{r:?} {height}");
    drag(&mut h, short, 40.);
    near(panel(&mut h, "Short card"), short.height() + 40.);
    assert_eq!(panel(&mut h, "Long card"), long);
    near(panel(&mut h, "Short card"), short.height() + 40.);
    panel(&mut h, "Long card");
    drag(&mut h, long, -90.);
    near(panel(&mut h, "Long card"), long.height() - 90.);
    near(panel(&mut h, "Short card"), long.height() - 90.);
}

/// The words can be marked with the pointer and copied.
#[test]
fn the_words_can_be_copied() {
    for look in [
        look(Style::Comic, false, false),
        look(Style::Console, false, false),
    ] {
        let mut h = ready(cards(look), false, USUAL);
        h.state_mut().detach();
        h.run_steps(8);
        open(&mut h, "Middle card");
        let (words, _) = text(&h, "Middle card", "copy");
        let from = words.left_top() + vec2(1., 2.);
        let button = |pos: Pos2, pressed: bool| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        h.hover_at(from);
        h.event(button(from, true));
        h.run_steps(1);
        let to = from + vec2(140., 130.);
        h.hover_at(to);
        h.run_steps(2);
        h.event(button(to, false));
        h.run_steps(1);
        h.event(Event::Copy);
        h.step();
        let copied = h
            .output()
            .platform_output
            .commands
            .iter()
            .find_map(|c| match c {
                eframe::egui::OutputCommand::CopyText(text) => Some(text.clone()),
                _ => None,
            });
        let copied = copied.expect("nothing was copied");
        assert!(
            copied.contains("What it has to do\nThe reader"),
            "{copied:?}"
        );
    }
}
