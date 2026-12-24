//! The way through the cards that wait, in a window over a real room.
use super::{
    super::interaction_tests::{find_bounds_by_label, open_room, press, step, temporary, until},
    *,
};
use egui::Event;

/// A window on its page of waiting cards.
struct Window {
    ctx: egui::Context,
    app: Studio,
    time: f64,
}
impl Window {
    fn open(path: std::path::PathBuf, create: bool, style: Style, moving: bool) -> Self {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut time = 0.;
        let mut app = open_room(&ctx, path, create, &mut time);
        app.appearance.style = style;
        app.reduced = !moving;
        Self { ctx, app, time }
    }
    fn until(&mut self, what: &str, reached: impl Fn(&Studio) -> bool) {
        let reached = |app: &Studio| app.available() && reached(app);
        until(&self.ctx, &mut self.app, &mut self.time, what, reached);
    }
    fn press(&mut self, label: &str) {
        press(&self.ctx, &mut self.app, label, &mut self.time);
    }
    fn shows(&mut self, label: &str) -> bool {
        self.time += 0.02;
        let out = step(&self.ctx, &mut self.app, vec![], self.time);
        find_bounds_by_label(&out, label).is_some()
    }
    fn write(&mut self, words: &str) {
        self.time += 0.02;
        let typed = vec![Event::Text(words.into())];
        step(&self.ctx, &mut self.app, typed, self.time);
    }
    /// A finished card of the owner's making, on which nothing was handed in.
    fn finished(&mut self, title: &str) -> String {
        let known: Vec<_> = self.app.board.all.keys().cloned().collect();
        self.app
            .change(json!({"action":"create","owner":"opus","title":title}));
        self.until("card", |app| app.board.all.len() > known.len());
        let id = self.app.board.all.keys().find(|id| !known.contains(id));
        let id = id.unwrap().clone();
        let body = json!({"task_id":id,"status":"review"});
        self.app.control("move_card", "", body);
        self.until("waiting card", |app| app.waits(&id));
        id
    }
    fn words(&self, id: &str) -> Option<&str> {
        self.app.notes.get(id).map(|n| n.0.as_str())
    }
}

/// Both cards are decided, once in each look, with and without movement.
fn decides(style: Style, moving: bool) {
    let dir = temporary();
    let mut w = Window::open(dir.path().join("Studio"), true, style, moving);
    let last = w.finished("Compare the layouts");
    let first = w.finished("Preserve the raw logs");
    w.app.open_review(&first);

    // Nothing is sent until there are words, and the field is ready for them.
    w.press("Request changes");
    assert!(w.app.reviews.lacks && w.app.available());
    w.write("Keep the checksums");
    assert!(!w.app.reviews.lacks);
    w.press("Request changes");
    w.until("card sent back", |app| !app.waits(&first));
    assert_eq!(w.app.reviews.open, last);
    assert_eq!(w.words(&first), None);

    w.press("Undo");
    w.until("card taken back", |app| app.waits(&first));
    assert!(w.shows("Preserve the raw logs"));
    assert_eq!(w.app.reviews.open, first);
    assert_eq!(w.words(&first), Some("Keep the checksums"));

    w.press("Approve");
    w.until("approved card", |app| !app.waits(&first));
    assert_eq!(w.app.board.all[&first].data["status"], "done");
    assert_eq!(w.app.reviews.open, last);
    w.press("Approve");
    w.until("empty list", |app| !app.waits(&last));
    assert!(w.shows("Open the board"));
}
#[test]
fn a_decision_opens_the_next_card_and_can_be_taken_back() {
    decides(Style::Comic, true);
}
#[test]
fn a_decision_opens_the_next_card_without_movement() {
    decides(Style::Console, false);
}

#[test]
fn a_question_is_answered_where_it_is_read() {
    let dir = temporary();
    let path = dir.path().join("Studio");
    let (title, question) = ("Choose a layout", "Which of the two should I keep?");
    crate::workspace::room::tests::with_question(path.clone(), title, question).unwrap();
    let mut w = Window::open(path, false, Style::Comic, true);
    w.app.open_reviews();
    let id = w.app.runtime["waiting"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(w.shows("Send answer") && w.shows(question));

    w.press("Send answer");
    assert!(w.app.reviews.lacks && w.app.waits(&id));
    w.write("The second one");
    w.press("Send answer");
    w.until("answer", |app| !app.waits(&id));
    let card = &w.app.board.all[&id].data;
    assert_eq!(card["job"]["state"], "queued");
    assert_eq!(card["owner"], "helper");
    assert_eq!(w.words(&id), None);
}

#[test]
fn a_checked_result_has_two_voices() {
    let result = "Delivered by @opus\n\nDone.\n\nReviewed by @gemini\n\nIt holds.";
    let both = [("opus", "Done."), ("gemini", "It holds.")];
    assert_eq!(voices(result), Some(both));
    for plain in [
        "Done.",
        "Delivered by @opus\n\nDone.",
        "Delivered by @ \n\nReviewed by @\n\n",
    ] {
        assert_eq!(voices(plain), None, "{plain}");
    }
}
