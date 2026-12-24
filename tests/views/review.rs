//! The page of all that waits for the owner: every kind of card, none, one and
//! thirty of them, short and very long texts, in both looks and all sizes.
use super::*;
use eframe::egui::{Vec2, vec2};

/// A card as the room publishes it, with its entry on the list of what waits.
struct Waits {
    title: &'static str,
    who: &'static str,
    kind: &'static str,
    /// What the agent wrote, unless a result was handed in.
    text: String,
    result: Option<String>,
    handed_in: bool,
    path: &'static str,
    /// One teammate asked it of another, so the board does not have it.
    message: bool,
}
fn asks(kind: &'static str, title: &'static str, who: &'static str, text: &str) -> Waits {
    Waits {
        title,
        who,
        kind,
        text: text.into(),
        result: None,
        handed_in: false,
        path: "",
        message: false,
    }
}
/// A message from opus to codex.
fn message(kind: &'static str, title: &'static str, who: &'static str, text: &str) -> Waits {
    Waits {
        message: true,
        ..asks(kind, title, who, text)
    }
}
fn result(title: &'static str, who: &'static str, text: &str) -> Waits {
    Waits {
        result: Some(text.into()),
        handed_in: true,
        ..asks("review", title, who, "")
    }
}
const SECOND_OPINION: &str = "Delivered by @opus\n\n## What changed\n- The index is read **once** on a cold start instead of twice.\n- `src/index/read.rs` keeps the records and their keys together.\n\n### Measured\nForty paired runs on the same machine: 412 ms before, 268 ms after. The slowest run took 291 ms.\n\n```\ncargo test --release index::cold\ntest result: ok. 212 passed\n```\n\n| Run | Before | After |\n| --- | --- | --- |\n| Cold | 412 ms | 268 ms |\n| Warm | 96 ms | 95 ms |\n\nThe cache limit did not change.\n\nReviewed by @gemini\n\nI repeated twenty of the runs and read the change. The numbers hold and no reader sees half an index. One name could be clearer: `keys` holds record keys, not file keys. That is a matter of taste.";
const ASKED: &str = "Please check the sum of table two before it is printed.";
const LAST_WORDS: &str = "These are the last words of the long report.";
fn long_text() -> String {
    let part = "The team compared both layouts on the same forty studies. The compact one reads fewer records, but it moves the notes to a second file. That file is read only when somebody opens a note, which happened in three of forty studies.\n\n- Reading a study: 268 ms instead of 412 ms\n- Opening a note: 90 ms more than before\n";
    let parts: Vec<_> = (1..=24).map(|n| format!("## Part {n}\n{part}")).collect();
    format!("{}\n{LAST_WORDS}", parts.join("\n"))
}
fn every_kind() -> Vec<Waits> {
    let mut changed = asks(
        "review",
        "Preserve the raw logs",
        "codex",
        "The checksums are recorded.",
    );
    changed.handed_in = true;
    let mut files = result("Read the index once", "codex", "The index is read once.");
    files.path = "src/index/read.rs";
    vec![
        asks(
            "question",
            "Confirm the test corpus for the second round before the trial starts",
            "gemini",
            "Two of the forty studies have no licence for reuse. I can go on in two ways:\n\n1. Leave both out. The result then rests on 38 studies.\n2. Wait for the answer of their authors, which may take a week.\n\nWhich one do you want? I have stopped here and changed nothing yet.",
        ),
        asks(
            "stopped",
            "Capture a cold trace",
            "codex",
            "The provider closed the connection three times.",
        ),
        result("Compare memory layouts", "opus", SECOND_OPINION),
        asks(
            "review",
            "Revise the poster typography and adapt its layout for a mobile viewport",
            "opus",
            "The poster is set in the new type. On a phone the two columns stand below each other.",
        ),
        changed,
        files,
        message(
            "question",
            "followup · Choose the paper size for the poster",
            "codex",
            "Do you want A1 or A0? The printer takes both.",
        ),
        message(
            "stuck",
            "review · Read the second draft of the poster",
            "opus",
            "@codex is stopped.",
        ),
        message(
            "answered",
            "followup · Check the sum of table two",
            "gemini",
            "The sum is right.",
        ),
    ]
}
impl Waits {
    /// The message as the room publishes it.
    fn sent(&self, id: &str, at: f64) -> serde_json::Value {
        json!({"id":id,"message":true,"kind":self.kind,"by":self.who,"asker":"opus","holder":"codex","at":at,"text":self.text,"changed":1,
            "card":{"id":id,"title":self.title,"owner":"codex","status":"open","priority":3,"updated":at,"details":ASKED,
                "updates":[{"id":1,"by":"opus","kind":"create","text":self.title,"time":at}]}})
    }
}
fn project(cards: &[Waits]) -> Studio {
    let mut app = example();
    let now = since_epoch();
    let mut tasks = Vec::new();
    let (mut waiting, mut closed) = (Vec::new(), Vec::new());
    for (i, w) in cards.iter().enumerate() {
        let id = format!("card-{i}");
        let at = now - 300. * (i as f64 + 1.);
        if w.message && w.kind != "answered" {
            waiting.push(w.sent(&id, at));
            continue;
        }
        if w.message {
            // No room answers here, so its words come with the list.
            closed.push(w.sent(&id, at));
            continue;
        }
        let asked = matches!(w.kind, "question" | "stopped");
        tasks.push(json!({"id":id,"title":w.title,"owner":w.who,"priority":i%5+1,"updated":at,
            "status":if asked{"blocked"}else{"review"},
            "details":"Use the same inputs for both runs and compare each one with its paired control.",
            "next_action":"Report what differs, with the numbers.",
            "job":if asked{json!({"id":format!("job-{i}"),"state":"blocked"})}else{serde_json::Value::Null},
            "edit":if w.path.is_empty(){serde_json::Value::Null}else{json!({"path":w.path,"base":"4f1c22d09a77"})},
            "submitted":w.handed_in.then_some("5f1c"),"evidence":w.result,"reviewer":w.handed_in.then_some("user"),
            "updates":[{"id":2,"by":w.who,"kind":"update","text":"The first runs are through.","time":at-600.},
                {"id":1,"by":"user","kind":"create","text":w.title,"time":at-1800.}]}));
        let text = (!w.text.is_empty()).then_some(&w.text);
        let entry = json!({"id":id,"kind":w.kind,"by":w.who,"at":at,"text":text});
        waiting.push(entry);
    }
    app.apply_preview(json!({"type":"project_state","data":{"stream_id":"preview","project_id":"lab","rev":90,"tasks":tasks}}));
    app.runtime["waiting"] = json!(waiting);
    app.runtime["messages"] = json!({"entries":closed,"total":closed.len()});
    app
}
fn pictures() -> Option<std::path::PathBuf> {
    std::env::var_os("ZC_NATIVE_PICTURES").map(Into::into)
}
/// The page in a window of `size`, opened from the board.
fn opened(app: Studio, look: Appearance, size: Vec2) -> Harness<'static, Studio> {
    let mut app = app;
    app.set_appearance(look);
    let mut h = ready(app, pictures().is_some(), size);
    h.state_mut().detach();
    h.state_mut().page = zerocollab::studio::Page::Review;
    h.run_steps(8);
    h
}
fn shot(h: &mut Harness<'_, Studio>, name: &str) {
    h.run_steps(8);
    if let Some(dir) = pictures() {
        let file = dir.join(format!("{name}.png"));
        h.render().unwrap().save(file).unwrap();
    }
}
/// The control that is labelled so lies whole in the window.
fn in_view(h: &Harness<'_, Studio>, label: &str) {
    let window = h.ctx.content_rect();
    let r = h.get_by_label(label).rect();
    assert!(window.contains_rect(r), "{label} at {r:?} of {window:?}");
}
fn pick(h: &mut Harness<'_, Studio>, title: &str, narrow: bool) {
    if narrow && h.query_by_label("All waiting").is_some() {
        h.get_by_label("All waiting").click();
        h.run_steps(4);
    }
    let card = |h: &Harness<'_, Studio>| h.get_all_by_label(title).next().unwrap().rect();
    if !h.ctx.content_rect().contains(card(h).center()) {
        h.get_all_by_label(title).next().unwrap().scroll_to_me();
        h.run_steps(20);
    }
    h.get_all_by_label(title).next().unwrap().click();
    h.run_steps(8);
}

/// Opens each kind of card and looks for what decides it.
fn every_card(name: &str, look: Appearance, size: Vec2) {
    let cards = every_kind();
    let mut h = opened(project(&cards), look, size);
    let narrow = h.query_by_label("All waiting").is_some();
    for (i, (keys, state)) in [
        (&["Send answer"][..], "question"),
        (&["Go on"], "stopped"),
        (&["Approve", "Request changes"], "checked"),
        (&["Approve", "Request changes"], "no-file"),
        (&["Approve", "Request changes"], "failed-check"),
        (&["Look at the change"], "files"),
        (&["Send answer", "Drop it"], "message-question"),
        (&["Send again", "Drop it"], "message-stuck"),
    ]
    .into_iter()
    .enumerate()
    {
        if i > 0 {
            pick(&mut h, cards[i].title, narrow);
        }
        shot(&mut h, &format!("{name}-{}-{state}", i + 1));
        for key in keys {
            in_view(&h, key);
        }
        let note = h.query_by_label_contains("No file was attached").is_some();
        assert_eq!(note, state == "no-file", "{state}");
        let locked = h.query_by_label_contains("cannot be approved").is_some();
        assert_eq!(locked, state == "failed-check", "{state}");
        let board = h.query_by_label("On the board").is_some();
        assert_eq!(board, !cards[i].message, "{state}");
    }

    // What teammates asked each other can be read, and nothing is to decide.
    let between = cards.last().unwrap();
    if narrow {
        h.get_by_label("All waiting").click();
        h.run_steps(4);
    }
    let fold = "Between teammates: 1";
    h.get_by_label(fold).scroll_to_me();
    h.run_steps(20);
    h.get_by_label(fold).click();
    h.run_steps(8);
    h.get_by_label(between.title).scroll_to_me();
    h.run_steps(20);
    pick(&mut h, between.title, narrow);
    shot(&mut h, &format!("{name}-9-between"));
    in_view(&h, "Copy text");
    assert!(h.query_by_label("Approve").is_none() && h.query_by_label("On the board").is_none());
    assert!(h.query_by_label_contains(ASKED).is_some());
}
/// None, one and thirty cards, and a text far longer than the window.
fn every_amount(name: &str, look: Appearance, size: Vec2) {
    let mut h = opened(project(&[]), look, size);
    shot(&mut h, &format!("{name}-none"));
    in_view(&h, "Open the board");

    let one = [result("Compare memory layouts", "opus", &long_text())];
    let mut h = opened(project(&one), look, size);
    shot(&mut h, &format!("{name}-one-long"));
    in_view(&h, "Approve");
    in_view(&h, "Request changes");
    let whole = h.get_by_label_contains(LAST_WORDS);
    assert!(whole.rect().height() > size.y, "The text is cut");

    let many: Vec<_> = (0..30)
        .map(|n| {
            result(
                MANY[n % MANY.len()],
                ["opus", "codex", "gemini"][n % 3],
                "It is done.",
            )
        })
        .collect();
    let mut h = opened(project(&many), look, size);
    if h.query_by_label("All waiting").is_some() {
        h.get_by_label("All waiting").click();
        h.run_steps(4);
    }
    shot(&mut h, &format!("{name}-thirty"));
}
/// Messages between teammates are read on this page, so there is a way to it
/// from every other one, also while nothing waits.
#[test]
fn the_page_is_a_press_away_when_nothing_waits() {
    for (name, style) in [("comic", Style::Comic), ("console", Style::Console)] {
        for (size, room) in [(WIDE, "wide"), (MEDIUM, "medium"), (SMALL, "small")] {
            let mut h = opened(project(&[]), look(style, true, false), size);
            h.state_mut().page = zerocollab::studio::Page::Board;
            h.run_steps(8);
            shot(&mut h, &format!("way-{name}-{room}"));
            let way = if style == Style::Comic {
                "Nothing waits for you"
            } else {
                "Review"
            };
            in_view(&h, way);
            h.get_by_label(way).click();
            h.run_steps(8);
            assert!(
                h.state().page == zerocollab::studio::Page::Review,
                "{name} {room}"
            );
        }
    }
}
const MANY: [&str; 4] = [
    "Compare memory layouts",
    "Write the study brief and define what is left out of the second round",
    "Isolate the window resize cost",
    "Verify the control sample",
];
/// A very wide screen.
const HUGE: Vec2 = vec2(3440., 1376.);

#[test]
fn comic_review() {
    let look = look(Style::Comic, false, false);
    every_card("review-comic", look, WIDE);
    every_amount("review-comic", look, WIDE);
}
#[test]
fn comic_night_review() {
    let look = look(Style::Comic, true, true);
    every_card("review-comic-night", look, MEDIUM);
    every_amount("review-comic-night", look, HUGE);
}
#[test]
fn console_review() {
    let look = look(Style::Console, true, false);
    every_card("review-console", look, WIDE);
    every_amount("review-console", look, WIDE);
}
#[test]
fn console_black_review() {
    let look = look(Style::Console, false, false);
    every_card("review-console-black", look, MEDIUM);
    every_amount("review-console-black", look, HUGE);
}
#[test]
fn small_review() {
    for (name, style) in [("comic", Style::Comic), ("console", Style::Console)] {
        let look = look(style, true, false);
        every_card(&format!("review-{name}-small"), look, SMALL);
        every_amount(&format!("review-{name}-small"), look, SMALL);
    }
}
