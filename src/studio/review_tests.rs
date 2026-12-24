//! The way through the cards that wait, in a window over a real room.
use super::{
    super::interaction_tests::{
        drawn, find_bounds_by_label, open_room, press, step, temporary, until,
    },
    *,
};
use egui::{Event, Key, Modifiers};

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
    fn draws(&mut self, words: &str) -> bool {
        self.time += 0.02;
        let out = step(&self.ctx, &mut self.app, vec![], self.time);
        drawn(&out, words).is_some()
    }
    /// Empties the field that has the cursor.
    fn empty(&mut self) {
        for (key, modifiers) in [
            (Key::A, Modifiers::COMMAND),
            (Key::Backspace, Modifiers::NONE),
        ] {
            let pressed = Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            };
            self.time += 0.02;
            step(&self.ctx, &mut self.app, vec![pressed], self.time);
        }
    }
    /// The card of the question that the room started with.
    fn asked(&self) -> String {
        field(&self.app.runtime["waiting"][0], "id").to_owned()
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
    assert!(w.app.reviews.lacks == 1 && w.app.available());
    w.press("Request changes");
    assert_eq!(w.app.reviews.lacks, 2);
    w.write("Keep the checksums");
    assert_eq!(w.app.reviews.lacks, 0);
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
    let id = w.asked();
    assert!(w.shows("Send answer") && w.shows(question));

    w.press("Send answer");
    assert!(w.app.reviews.lacks > 0 && w.app.waits(&id));
    w.write("The second one");
    w.press("Send answer");
    w.until("answer", |app| !app.waits(&id));
    let card = &w.app.board.all[&id].data;
    assert_eq!(card["job"]["state"], "queued");
    assert_eq!(card["owner"], "helper");
    assert_eq!(w.words(&id), None);
}

/// The words of an answer that was taken back can be cleared, and then nothing
/// holds the project any more.
#[test]
fn an_answer_taken_back_leaves_its_words_in_sight() {
    let dir = temporary();
    let path = dir.path().join("Studio");
    let question = "Which of the two should I keep?";
    crate::workspace::room::tests::with_question(path.clone(), "Choose a layout", question)
        .unwrap();
    let mut w = Window::open(path, false, Style::Comic, true);
    let here = w.app.board.project.clone();
    w.app.change_project(
        "project_add",
        json!({"name":"Garden","open":true}),
        projects::Entry::Home,
    );
    w.until("second project", |app| app.board.project != here);
    let garden = w.app.board.project.clone();
    w.app.open_project(&here, projects::Entry::Home);
    w.until("first project", |app| {
        app.board.project == here && !projects::waiting(&app.runtime).is_empty()
    });

    let id = w.asked();
    w.app.open_review(&id);
    w.press("Send answer");
    w.write("The second one");
    w.press("Send answer");
    w.until("answer", |app| !app.waits(&id));
    w.press("Undo");
    w.until("question", |app| app.waits(&id));
    assert!(w.shows(question) && w.shows("Send answer"));
    assert_eq!(w.app.reviews.open, id);
    assert_eq!(w.words(&id), Some("The second one"));
    w.app.open_project(&garden, projects::Entry::Home);
    assert!(w.app.error.contains("holds something") && w.app.available());
    w.app.error.clear();

    w.press("Your answer");
    w.empty();
    assert!(w.words(&id).is_none() && !w.app.drafts());
    w.app.open_project(&garden, projects::Entry::Home);
    w.until("the other project", |app| app.board.project == garden);
    assert!(w.app.error.is_empty(), "{}", w.app.error);
}

/// The board marks what waits for the owner, in whichever column it stands.
#[test]
fn the_board_marks_the_cards_that_wait() {
    for (style, sticker) in [(Style::Comic, "Needs you!"), (Style::Console, "Needs you")] {
        let dir = temporary();
        let path = dir.path().join("Studio");
        crate::workspace::room::tests::with_question(path.clone(), "Choose a layout", "Which one?")
            .unwrap();
        let mut w = Window::open(path, false, style, false);
        let id = w.asked();
        assert_eq!(w.app.board.all[&id].data["status"], "blocked");
        w.app.page = Page::Board;
        assert!(w.draws(sticker), "{style:?}: a question");
        w.app
            .control("answer", "", json!({"task_id":id,"text":"The second one"}));
        w.until("answer", |app| !app.waits(&id));
        assert!(!w.draws(sticker), "{style:?}: nothing waits");

        // Nobody was named to check it, and it still waits for the owner.
        let done = w.finished("Preserve the raw logs");
        assert!(w.app.board.all[&done].data["reviewer"].is_null());
        w.app.page = Page::Board;
        assert!(w.draws(sticker), "{style:?}: a finished card");
        // An answer for a teammate stands in the same column.
        w.app.runtime["waiting"] = json!([]);
        assert!(!w.draws(sticker), "{style:?}: only what is listed");
    }
}

/// A message can be read from the queue, and is put away there or here.
#[test]
fn a_message_opens_from_the_queue_with_its_words() {
    let dir = temporary();
    let path = dir.path().join("Studio");
    let asked = "Which paper does the printer take?";
    let id = crate::workspace::room::tests::with_message(path.clone(), asked).unwrap();
    let mut w = Window::open(path, false, Style::Comic, false);
    assert!(!w.app.board.all.contains_key(&id) && !w.app.waits(&id));
    w.app.open_queue();
    w.press("View message");
    w.until("message", |app| app.reviews.read["id"] == id);
    assert!(w.app.page == Page::Review && w.app.reviews.open == id);
    assert!(w.shows(asked) && !w.shows("Approve") && !w.shows("On the board"));

    // Its teammate is stopped, so it needs the owner. What is written for it
    // stays while the room goes on.
    w.app.control("stop", "helper", json!({}));
    w.until("stuck message", |app| app.waits(&id));
    w.app
        .notes
        .insert(id.clone(), ("Ask the printer".into(), String::new()));
    let card = json!({"action":"create","owner":"opus","title":"Another card"});
    w.app.change(card);
    w.until("card", |app| app.board.all.len() == 3);
    w.app.open_review(&id);
    assert_eq!(w.words(&id), Some("Ask the printer"));
    assert!(w.shows("Send again"));
    w.press("Drop it");
    w.until("closed message", |app| !app.waits(&id));
    assert_eq!(w.words(&id), None);
    assert!(w.app.error.is_empty(), "{}", w.app.error);
    // It can still be read, and says what became of it.
    w.app.open_task(&id, 0);
    w.until("its end", |app| app.reviews.read["kind"] == "closed");
    assert!(w.shows(asked));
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
