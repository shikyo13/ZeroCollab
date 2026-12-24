//! The first page of Settings: the share of the processor for the agents, by
//! its keys and its bar, in both looks and all sizes.
use super::*;
use eframe::egui::{Vec2, vec2};

/// The screen Zero works on.
const DESK: Vec2 = vec2(3440., 1440.);

fn processor(name: &str, look: Appearance, size: Vec2) {
    let save = std::env::var_os("ZC_NATIVE_PICTURES").map(std::path::PathBuf::from);
    let (less, more) = match look.style {
        Style::Comic => ("Less processor for agents", "More processor for agents"),
        Style::Console => ("Lower", "Raise"),
    };
    let mut app = example();
    app.set_appearance(look);
    let mut h = ready(app, save.is_some(), size);
    h.get_by_label("Settings").click();
    h.run_steps(4);
    let share = |n: u8| format!("Processor for agents: {n} percent");
    h.get_by_label(&share(25)).scroll_to_me();
    let shot = |h: &mut Harness<'static, Studio>, state: &str| {
        h.run_steps(6);
        if let Some(dir) = &save {
            let file = dir.join(format!("{name}-processor-{state}.png"));
            h.render().unwrap().save(file).unwrap();
        }
    };
    shot(&mut h, "quarter");
    h.get_by_label(more).click_accesskit();
    h.run_steps(4);
    h.get_by_label(&share(30));
    h.get_by_label(less).click_accesskit();
    h.run_steps(4);
    // The middle of the bar lies in the step after the half.
    h.get_by_label(&share(25)).click();
    h.run_steps(4);
    h.get_by_label(&share(55));
    shot(&mut h, "bar");
    for _ in 0..12 {
        h.get_by_label(more).click_accesskit();
        h.run_steps(2);
    }
    h.get_by_label(&share(100));
    shot(&mut h, "whole");
}
#[test]
fn comic_processor() {
    processor("comic", look(Style::Comic, false, false), WIDE);
    processor("comic-small", look(Style::Comic, false, false), SMALL);
}
#[test]
fn comic_night_processor() {
    processor("comic-night", look(Style::Comic, false, true), MEDIUM);
    processor("comic-night-desk", look(Style::Comic, false, true), DESK);
}
#[test]
fn console_processor() {
    processor("console", look(Style::Console, true, false), WIDE);
    processor("console-small", look(Style::Console, true, false), SMALL);
}
#[test]
fn console_black_processor() {
    processor("console-black", look(Style::Console, false, false), MEDIUM);
    processor(
        "console-black-desk",
        look(Style::Console, false, false),
        DESK,
    );
}
