//! What a result shows: nothing where the page has it, a confirmation that
//! goes by itself where it does not, and an error until it is closed.
use super::{
    interaction_tests::{click_at, drawn, find_bounds_by_label, press, step},
    *,
};
use egui::{Event, FullOutput, Pos2, accesskit::Live as Voice, pos2};

/// A window over a sample project, and what it drew last.
struct Window {
    ctx: egui::Context,
    app: Studio,
    time: f64,
    out: FullOutput,
}
impl Window {
    fn open(code: i64, moving: bool) -> Self {
        let mut app = Studio::new(Source::Room {
            path: Default::default(),
            create: false,
        });
        app.source = None;
        app.connected = true;
        app.loading = false;
        app.reduced = !moving;
        app.fonts_ready = Some(Style::Comic);
        app.appearance = Appearance::from_code(code);
        app.board
            .reset(json!({"project_id":"home","stream_id":"main","rev":1,"tasks":[
                {"id":"t","title":"Compare the layouts","status":"review","owner":"opus","submitted":"5f1c"}]}))
            .unwrap();
        app.settings = json!({"project_id":"home","sessions":[]});
        app.runtime = json!({"agents":{"opus":{"state":"idle"}},"waiting":[],"answered":[]});
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::fonts(&ctx, app.appearance.style);
        let mut w = Self {
            ctx,
            app,
            time: 0.,
            out: FullOutput::default(),
        };
        w.pass(0.1);
        w
    }
    /// Lets `seconds` go by, a tenth of a second at a time.
    fn pass(&mut self, seconds: f64) {
        for _ in 0..(seconds * 10.).round() as usize {
            self.time += 0.1;
            self.out = step(&self.ctx, &mut self.app, vec![], self.time);
        }
    }
    fn point(&mut self, at: Pos2) {
        self.time += 0.1;
        let moved = vec![Event::PointerMoved(at)];
        self.out = step(&self.ctx, &mut self.app, moved, self.time);
    }
    fn hear(&mut self, news: V) {
        self.app.accept(news);
        self.pass(0.1);
    }
    fn drawn(&self, words: &str) -> Option<egui::Rect> {
        drawn(&self.out, words)
    }
    /// What a screen reader is told without being asked.
    fn spoken(&self, how: Voice) -> Vec<&str> {
        let update = self.out.platform_output.accesskit_update.as_ref();
        let nodes = &update.unwrap().nodes;
        let live = nodes.iter().filter(|(_, n)| n.live() == Some(how));
        live.filter_map(|(_, n)| n.label().or(n.value())).collect()
    }
    fn place(&self, label: &str) -> egui::Rect {
        find_bounds_by_label(&self.out, label).unwrap()
    }
}

#[test]
fn an_approval_shows_its_burst_and_nothing_else() {
    for (code, moving) in (0..8).flat_map(|code| [(code, true), (code, false)]) {
        let mut w = Window::open(code, moving);
        w.pass(1.);
        let page = w.place("Compare the layouts");
        w.app
            .accept(json!({"type":"saved","action":"approve","id":"t"}));
        w.pass(0.8);
        assert!(w.drawn("APPROVED").is_some(), "{code} {moving}: no burst");
        assert_eq!(w.spoken(Voice::Polite), ["Approved"], "{code} {moving}");
        assert!(w.drawn("Dismiss").is_none(), "{code} {moving}");
        assert_eq!(w.place("Compare the layouts"), page, "{code} {moving}");
        w.pass(1.);
        assert!(w.drawn("APPROVED").is_none(), "{code} {moving}: it stays");
        w.pass(5.);
        assert!(w.spoken(Voice::Polite).is_empty(), "{code} {moving}");
    }
}

/// With the last card gone, the page says so only after the word for it left.
#[test]
fn the_last_approval_has_the_page_to_itself() {
    for (code, moving) in (0..8).flat_map(|code| [(code, true), (code, false)]) {
        let mut w = Window::open(code, moving);
        w.app.runtime["waiting"] = json!([{"id":"t","kind":"review","by":"opus","at":1.}]);
        w.app.open_review("t");
        w.pass(1.);
        let clear = |w: &Window| w.drawn("All clear!").or(w.drawn("ALL CLEAR")).is_some();
        assert!(!clear(&w), "{code} {moving}: a card waits");

        // The room may take the card off the list before it says that it did.
        w.app.confirm.next = Some(("Approved".into(), "Approved!"));
        w.app.runtime["waiting"] = json!([]);
        w.pass(0.1);
        assert!(!clear(&w), "{code} {moving}: too early");
        w.hear(json!({"type":"control_saved","op":"decide"}));
        let mut cheered = false;
        for _ in 0..25 {
            w.pass(0.1);
            let cheers = w.drawn("APPROVED").is_some();
            assert!(!(cheers && clear(&w)), "{code} {moving}: both at once");
            cheered |= cheers;
        }
        assert!(cheered && clear(&w), "{code} {moving}: one is missing");
    }
}

#[test]
fn a_whole_goal_bursts_when_it_is_approved() {
    let mut w = Window::open(0, true);
    w.app.runtime["goal"] = json!({"id":"t"});
    let card = w.app.board.all["t"].clone();
    w.app.move_card(&card, 4);
    assert!(
        w.app.motion.undo.is_none(),
        "The room cannot take a goal back"
    );
    w.app
        .accept(json!({"type":"control_saved","op":"move_card"}));
    w.pass(0.8);
    assert!(w.drawn("DONE").is_some() || w.drawn("APPROVED").is_some());

    // One that the room refuses is no reason to cheer about the next change.
    w.pass(2.);
    w.app.move_card(&card, 4);
    w.app
        .accept(json!({"type":"refused","text":"The project changed."}));
    w.app
        .accept(json!({"type":"control_saved","op":"move_card"}));
    w.pass(0.8);
    assert!(w.drawn("DONE").is_none() && w.drawn("APPROVED").is_none());

    // Nor is one that came while another change was still being saved.
    w.app.pending = true;
    w.app.move_card(&card, 4);
    assert!(w.app.error.contains("still saving"));
    w.app.accept(json!({"type":"control_saved","op":"move_card"}));
    w.pass(0.8);
    assert!(w.drawn("DONE").is_none() && w.drawn("APPROVED").is_none());
}

const PATH: &str = "C:/Exports/0a1b2c3d4e-trace.txt";
#[test]
fn a_confirmation_lies_over_the_page_and_goes_by_itself() {
    for (code, moving) in (0..8).flat_map(|code| [(code, true), (code, false)]) {
        let mut w = Window::open(code, moving);
        w.pass(1.);
        let page = w.place("Compare the layouts");
        w.app.confirm.show("Copy saved, path copied", PATH);
        w.pass(0.8);
        let r = w.drawn(PATH).unwrap();
        assert!(w.drawn("Copy saved").is_some());
        assert_eq!(w.place("Compare the layouts"), page, "{code} {moving}");
        let spoken = format!("Copy saved, path copied {PATH}");
        assert_eq!(w.spoken(Voice::Polite), [spoken], "{code} {moving}");

        // It waits for whoever is reading it.
        w.point(r.center());
        w.pass(20.);
        assert!(w.drawn(PATH).is_some(), "{code} {moving}: gone while read");
        w.point(pos2(4., 4.));
        w.pass(1.);
        assert!(w.drawn(PATH).is_some(), "{code} {moving}: gone at once");

        // The next one takes its place, and a result the page shows does not.
        w.app.confirm.show("Room closed cleanly", "");
        w.pass(0.8);
        assert!(w.drawn(PATH).is_none() && w.drawn("Room closed").is_some());
        w.hear(json!({"type":"control_saved","op":"limits"}));
        assert_eq!(w.spoken(Voice::Polite), ["Saved"], "{code} {moving}");
        assert!(w.drawn("Room closed").is_some(), "{code} {moving}");
        w.pass(6.);
        assert!(
            w.drawn("Room closed").is_none(),
            "{code} {moving}: it stays"
        );
    }
}

#[test]
fn a_resting_pointer_does_not_hold_a_confirmation() {
    let mut w = Window::open(0, true);
    w.app.confirm.show("Room closed cleanly", "");
    w.pass(0.8);
    let r = w.drawn("Room closed").unwrap();
    w.pass(6.);
    w.point(r.center());
    w.app.confirm.show("Room closed cleanly", "");
    w.pass(6.);
    assert!(w.drawn("Room closed").is_none());
    // A press puts it away.
    w.point(pos2(4., 4.));
    w.app.confirm.show("Room closed cleanly", "");
    w.pass(0.8);
    w.out = click_at(&w.ctx, &mut w.app, r.center(), &mut w.time);
    w.pass(0.4);
    assert!(w.drawn("Room closed").is_none());
}

#[test]
fn an_error_stays_until_it_is_closed() {
    let refused = "The project changed. Check your draft and try again.";
    for code in [0, 1] {
        let mut w = Window::open(code, true);
        w.hear(json!({"type":"refused","text":refused}));
        assert_eq!(w.spoken(Voice::Assertive), [refused]);
        w.pass(60.);
        assert!(w.drawn(refused).is_some(), "{code}: it went by itself");
        press(&w.ctx, &mut w.app, "Dismiss", &mut w.time);
        w.pass(0.2);
        assert!(w.drawn(refused).is_none());

        // A press that did nothing is no confirmation either.
        w.app.pending = true;
        w.app.control("limits", "", json!({}));
        w.app.accept(json!({"type":"control_saved","op":"limits"}));
        w.pass(60.);
        assert!(w.drawn("The last change is still saving").is_some());
    }
}

#[test]
fn the_key_that_takes_a_move_back_stays_free() {
    for (code, moving) in (0..8).flat_map(|code| [(code, true), (code, false)]) {
        let mut w = Window::open(code, moving);
        let card = w.app.board.all["t"].clone();
        w.app.move_card(&card, 0);
        w.hear(json!({"type":"control_saved","op":"move_card"}));
        w.pass(0.5);
        assert_eq!(
            w.spoken(Voice::Polite),
            ["Moved “Compare the layouts” to Open"]
        );
        w.app.confirm.show(resources::COPIED, PATH);
        w.pass(0.8);
        let (undo, path) = (w.place("Undo"), w.drawn(PATH).unwrap());
        assert!(
            path.bottom() < undo.top(),
            "{code} {moving}: {path:?} {undo:?}"
        );
        w.point(undo.center());
        let top = w.ctx.layer_id_at(undo.center()).unwrap();
        assert_eq!(top.id, egui::Id::new(board_motion::UNDO), "{code} {moving}");
    }
}

#[test]
fn a_change_sent_back_is_confirmed_on_the_page_it_was_opened_from() {
    let sent = json!({"type":"saved","action":"revise","id":"t"});
    let mut w = Window::open(0, true);
    w.app.page = Page::Files;
    w.app.reviews.away = true;
    w.hear(sent.clone());
    w.pass(0.8);
    assert!(w.app.page == Page::Review);
    assert!(w.drawn("Sent back “Compare the layouts”").is_some());

    // The queue shows the change itself.
    let mut w = Window::open(0, true);
    w.app.page = Page::Files;
    w.hear(sent);
    w.pass(0.8);
    assert!(w.app.page == Page::Rooms && w.drawn("Sent back").is_none());
}

#[test]
fn words_that_were_not_sent_are_reported_until_it_is_read() {
    let mut w = Window::open(0, true);
    w.app.page = Page::Review;
    w.app.runtime["waiting"] = json!([{"id":"t","kind":"review","by":"opus","at":1.}]);
    w.pass(0.3);
    let words = ("Keep the checksums".to_owned(), "5f1c".to_owned());
    w.app.notes.insert("t".into(), words);
    w.app.runtime["waiting"] = json!([]);
    w.pass(60.);
    assert!(w.drawn("no longer waits for you").is_some());
    assert!(w.app.notes.contains_key("t"));
}
