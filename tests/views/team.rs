//! The Team page: the words on every card, and the place where a team grows,
//! for one to eight teammates in both looks and all sizes.
use super::*;
use eframe::egui::{Rect, Shape, Vec2, epaint::TextShape, vec2};

/// The owner's own screen, and a usual window.
const LARGE: Vec2 = vec2(3440., 1440.);
const USUAL: Vec2 = vec2(1400., 900.);
/// Handle, provider and effort of the teammates.
const TEAM: [(&str, &str, &str); 8] = [
    ("claude-review", "opus", "xhigh"),
    ("claude-screen", "opus", "max"),
    ("claude-voice", "opus", ""),
    ("opus", "opus", "high"),
    ("codex", "codex", "high"),
    ("gemini", "gemini", "medium"),
    ("the-longest-named", "gemini", "low"),
    ("neon", "codex", ""),
];
const ROLE: &str = "You build what is seen: board, team and settings pages in both looks, light and dark. Read AGENTS.md first. Work on your own branch and commit every working step.";

/// Gives the project a team of this many.
fn staff(app: &mut Studio, count: usize) {
    let mut agents = json!({});
    let mut usage = vec![];
    for (name, engine, effort) in &TEAM[..count] {
        agents[*name] =
            json!({"state":"working","engine":engine,"effort":effort,"role":ROLE,"skills":[]});
        usage.push(json!({"actor":name,"turns":13,"ms":17_992_000,"bytes":0,"reported":13}));
    }
    app.runtime["agents"] = agents;
    app.apply_preview(
        json!({"type":"management","data":{"audit":{"project_id":"lab"},"usage":usage}}),
    );
}
/// The page of a team with this many teammates.
fn page(look: Appearance, size: Vec2, count: usize) -> Harness<'static, Studio> {
    let mut app = example();
    app.set_appearance(look);
    staff(&mut app, count);
    let pictures = std::env::var_os("ZC_NATIVE_PICTURES").is_some();
    let mut h = ready(app, pictures, size);
    h.get_by_label("Team").click();
    h.run_steps(6);
    h
}
fn saved(h: &mut Harness<'_, Studio>, name: &str) {
    if let Some(dir) = std::env::var_os("ZC_NATIVE_PICTURES").map(std::path::PathBuf::from) {
        let file = dir.join(format!("{name}.png"));
        h.render().unwrap().save(file).unwrap();
    }
}
/// One to eight teammates. The place where the team grows is there for all of
/// them, and in sight for the first `seen`.
fn every_team(name: &str, look: Appearance, size: Vec2, seen: usize) {
    let mut h = page(look, size, 1);
    for count in 1..=TEAM.len() {
        staff(h.state_mut(), count);
        h.run_steps(6);
        saved(&mut h, &format!("{name}-team-{count}"));
        // The dashed line around the key, and the edge of the page.
        let key = h.get_by_label("Add teammate").rect();
        let shown = key.bottom() + 40. < size.y;
        assert!(shown || count > seen, "{name}, {count}: {key:?}");
    }
}
#[test]
fn comic_teams() {
    let light = look(Style::Comic, false, false);
    every_team("comic-large", light, LARGE, 8);
    every_team("comic-usual", light, USUAL, 4);
}
#[test]
fn comic_night_teams() {
    let night = look(Style::Comic, false, true);
    every_team("comic-night-usual", night, USUAL, 4);
    every_team("comic-night-small", night, SMALL, 1);
}
#[test]
fn console_teams() {
    let light = look(Style::Console, true, false);
    every_team("console-large", light, LARGE, 7);
    every_team("console-small", light, SMALL, 1);
}
#[test]
fn console_black_teams() {
    let black = look(Style::Console, false, false);
    every_team("console-black-usual", black, USUAL, 4);
}

/// All that was drawn in the last frame, without the groups it came in.
fn drawn(h: &Harness<'_, Studio>) -> Vec<Shape> {
    fn open(shape: &Shape, all: &mut Vec<Shape>) {
        match shape {
            Shape::Vec(more) => more.iter().for_each(|s| open(s, all)),
            one => all.push(one.clone()),
        }
    }
    let mut all = vec![];
    for clipped in &h.output().shapes {
        open(&clipped.shape, &mut all);
    }
    all
}
fn beginning<'a>(all: &'a [Shape], words: &str) -> Vec<(&'a TextShape, Rect)> {
    let texts = all.iter().filter_map(|s| match s {
        Shape::Text(t) if t.galley.text().starts_with(words) => Some((t, s.visual_bounding_rect())),
        _ => None,
    });
    texts.collect()
}
/// The tilted plate with the name hangs lower at its left end the wider the
/// card is. The first line starts under all of it, and the last one still has
/// room over the role.
#[test]
fn the_name_covers_no_words() {
    for size in [LARGE, USUAL, MEDIUM, SMALL] {
        let h = page(look(Style::Comic, false, false), size, 4);
        let all = drawn(&h);
        let plates: Vec<Rect> = all
            .iter()
            .filter(|s| matches!(s, Shape::Path(p) if p.closed && p.points.len() == 4))
            .map(Shape::visual_bounding_rect)
            // The rays behind the robot are much taller.
            .filter(|r| r.height() < 80.)
            .collect();
        let first = beginning(&all, "NOW");
        assert!(!first.is_empty(), "{size:?}");
        for (_, line) in &first {
            // The two shadows and the plate itself.
            let over: Vec<_> = plates
                .iter()
                .filter(|p| p.x_range().contains(line.center().x) && p.top() < line.top())
                .filter(|p| p.bottom() > line.top() - 60.)
                .collect();
            assert!(over.len() >= 3, "{size:?}: no plate over {line:?}");
            for plate in over {
                assert!(plate.bottom() <= line.top(), "{size:?}: {plate:?} {line:?}");
            }
        }
        let (last, roles) = (beginning(&all, "EFFORT"), beginning(&all, "You build"));
        assert_eq!(last.len(), first.len(), "{size:?}");
        assert_eq!(roles.len(), first.len(), "{size:?}");
        for ((_, line), (words, role)) in last.iter().zip(&roles) {
            assert!(line.bottom() <= role.top(), "{size:?}: {line:?} {role:?}");
            assert!(words.galley.rows.len() > 1, "{size:?}");
        }
    }
}
/// The key opens the form for a teammate, also in a row of its own.
#[test]
fn a_full_row_still_takes_a_teammate() {
    for (style, light) in [(Style::Comic, false), (Style::Console, true)] {
        let mut h = page(look(style, light, false), LARGE, 4);
        let last = h.get_by_label("Customize opus").rect();
        let key = h.get_by_label("Add teammate");
        assert!(key.rect().top() > last.top());
        key.click();
        h.run_steps(4);
        h.get_by_label("Handle");
    }
}
