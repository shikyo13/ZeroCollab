//! What tells the owner that something worked, over the page it belongs to:
//! a saved copy, and the burst after an approval while motion is off.
use super::*;
use eframe::egui::{Vec2, vec2};
use zerocollab::studio::Page;

/// The path of a saved copy, as long as they get.
const PATH: &str = "C:/Users/You/AppData/Local/ZeroCollab/Exports/3f9a1c07be-cold-start-trace-of-the-second-round.txt";
const LARGE: Vec2 = vec2(3440., 1440.);

fn shot(h: &mut Harness<'_, Studio>, file: &str) {
    if let Some(dir) = std::env::var_os("ZC_NATIVE_PICTURES") {
        let path = std::path::Path::new(&dir).join(format!("{file}.png"));
        h.render().unwrap().save(path).unwrap();
    }
}
/// A window with its motion on or off.
fn window(look: Appearance, size: Vec2, moving: bool) -> Harness<'static, Studio> {
    let mut app = example();
    app.set_appearance(look);
    folders(&mut app);
    chat(&mut app);
    let pictures = std::env::var_os("ZC_NATIVE_PICTURES").is_some();
    let mut h = paced(app, pictures, size, 1. / 30.);
    h.run_steps(4);
    if !moving {
        // The sample keeps the choice to itself.
        h.get_by_label("Reduce motion").click();
        h.run_steps(2);
    }
    h.state_mut().detach();
    h.run_steps(30);
    h
}
/// A copy is saved in a window of every size, and over a dialog.
fn everywhere(name: &str, look: Appearance) {
    for (kind, size) in [("small", SMALL), ("usual", WIDE), ("large", LARGE)] {
        let mut h = window(look, size, true);
        for page in ["Chat", "Board"] {
            h.get_by_label(page).click();
            h.run_steps(30);
            h.state_mut().saved_copy(PATH);
            h.run_steps(30);
            shot(&mut h, &format!("{name}-{kind}-{}", page.to_lowercase()));
        }
    }
    let mut h = window(look, WIDE, true);
    h.get_by_label("Chat").click();
    h.run_steps(30);
    h.get_by_label("More").click();
    h.run_steps(20);
    h.get_by_label("Attachments").click();
    h.run_steps(30);
    h.state_mut().saved_copy(PATH);
    h.run_steps(30);
    shot(&mut h, &format!("{name}-dialog"));
}
/// It comes, stays and goes, and the burst is seen without movement too.
fn moves(name: &str, look: Appearance) {
    let mut h = window(look, WIDE, true);
    h.state_mut().saved_copy(PATH);
    film(&mut h, &format!("{name}-comes"), 16, 2);
    // Until its time is nearly up.
    h.run_steps(30 * 9);
    film(&mut h, &format!("{name}-goes"), 40, 1);

    let mut h = window(look, WIDE, false);
    h.state_mut().congratulate();
    h.state_mut().saved_copy(PATH);
    h.run_steps(2);
    shot(&mut h, &format!("{name}-still-approved"));
    h.run_steps(60);
    shot(&mut h, &format!("{name}-still-after"));
}
/// The last card is approved: the burst has the page to itself, and only then
/// is it said that nothing waits any more.
fn last_approval(name: &str, look: Appearance) {
    for (moving, kind) in [(true, "last"), (false, "last-still")] {
        let mut h = window(look, WIDE, moving);
        h.state_mut().page = Page::Review;
        h.state_mut().congratulate();
        h.state_mut().runtime["waiting"] = json!([]);
        film(&mut h, &format!("{name}-{kind}"), 90, 5);
        h.get_by_label("Open the board");
    }
}
#[test]
fn comic_confirmations() {
    everywhere("comic", look(Style::Comic, true, false));
}
#[test]
fn comic_night_confirmations() {
    everywhere("comic-night", look(Style::Comic, false, true));
}
#[test]
fn console_confirmations() {
    everywhere("console", look(Style::Console, true, false));
}
#[test]
fn console_black_confirmations() {
    everywhere("console-black", look(Style::Console, false, false));
}
#[test]
fn comic_confirmation_moves() {
    moves("comic", look(Style::Comic, true, false));
}
#[test]
fn comic_last_approval() {
    last_approval("comic", look(Style::Comic, true, false));
}
#[test]
fn console_last_approval() {
    last_approval("console", look(Style::Console, false, false));
}
#[test]
fn console_confirmation_moves() {
    moves("console", look(Style::Console, false, false));
}
