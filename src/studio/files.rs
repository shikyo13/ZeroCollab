//! The Files page: the folders a project works in, what the team changed in
//! them, and the request that asks for a change. Each look draws the pieces.
use super::{design::*, *};
use egui::{ScrollArea, Ui, pos2, vec2};

mod changes;
mod request;
mod review;
mod side;
pub use changes::{Mark, Marks};

#[derive(Default)]
pub(super) struct Files {
    tree: V,
    open: Arc<V>,
    draft: String,
    note: String,
    filter: String,
    diff: Vec<(i8, String)>,
    /// Lines added and removed in each file of the open review.
    counts: Vec<Counts>,
    selection: Vec<V>,
    active: usize,
    seen: std::collections::BTreeSet<usize>,
    confirm: bool,
    suite: usize,
    /// A narrow window shows the changes rather than the folders.
    beside: bool,
}
/// Lines a change adds and removes.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Counts {
    pub added: usize,
    pub removed: usize,
}
impl Counts {
    fn read(before: &str, after: &str) -> Self {
        let mut counts = Self::default();
        if before != after {
            for (mark, ..) in evidence::edits(before, after) {
                match mark {
                    '+' => counts.added += 1,
                    '-' => counts.removed += 1,
                    _ => {}
                }
            }
        }
        counts
    }
    /// How many of `n` blocks stand for added lines, at least one for each
    /// kind there is.
    pub fn blocks(self, n: usize) -> usize {
        let all = self.added + self.removed;
        if all == 0 {
            return 0;
        }
        let least = usize::from(self.added > 0);
        let most = n - usize::from(self.removed > 0);
        ((self.added * n + all / 2) / all).clamp(least, most)
    }
}
/// What the team may do in the linked folder.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Edit,
    Propose,
    Read,
}
impl Access {
    pub const ALL: [Self; 3] = [Self::Edit, Self::Propose, Self::Read];
    /// What the team may do, in a sentence.
    pub fn meaning(self) -> &'static str {
        match self {
            Self::Edit => "The team may prepare changes and local branches.",
            Self::Propose => "The team may propose changes, without branches.",
            Self::Read => "The team may only read files.",
        }
    }
    pub(super) fn new(settings: &V) -> Self {
        match field(settings, "access") {
            "browse" => Self::Read,
            "review" => Self::Propose,
            _ => Self::Edit,
        }
    }
    pub(super) fn mode(self) -> &'static str {
        match self {
            Self::Edit => "branch",
            Self::Propose => "review",
            Self::Read => "browse",
        }
    }
    pub fn words(self) -> &'static str {
        match self {
            Self::Edit => "Can edit",
            Self::Propose => "Proposals",
            Self::Read => "Read only",
        }
    }
    fn next(self) -> Self {
        match self {
            Self::Edit => Self::Propose,
            Self::Propose => Self::Read,
            Self::Read => Self::Edit,
        }
    }
}
/// A folder of the project.
pub struct Folder {
    pub name: String,
    pub path: String,
    pub note: String,
    /// The folder in use, and what the team may do there.
    pub access: Option<Access>,
}
/// A line of a list: a changed file, or one that a task holds.
pub struct Row {
    /// Tells this line from others about the same file.
    pub key: String,
    pub who: String,
    pub look: crew::Look,
    pub path: String,
    pub note: String,
    pub counts: Option<Counts>,
    /// What a press does, for people who cannot see the page.
    pub name: String,
    pub chosen: bool,
}
/// How the changed project did in its own tests.
pub struct Score {
    pub passed: u64,
    pub rest: u64,
    /// What happened to the rest: some suites count skipped tests too.
    pub rest_word: &'static str,
    pub note: String,
}
/// What the owner asked for.
enum Act {
    /// Send a command to the room.
    Send(V),
    /// Look at one file of the open review.
    Focus(usize),
    /// Go back to a file picked for the request.
    Picked(V),
    Close,
    /// Copy the files into a chat message.
    Chat,
    /// Open the work queue.
    Queue,
    Task(String),
    /// Choose the project's folder.
    Link,
    Use(String),
    Access,
}
/// The open file or review and what may be done with it.
struct Open {
    v: Arc<V>,
    review: bool,
    task: String,
    root: String,
    /// The room takes commands, and no draft would be lost.
    ready: bool,
    dirty: bool,
    /// The review still shows what was submitted.
    current: bool,
    accepted: bool,
    branch: String,
}
impl Open {
    fn file(&self, active: usize) -> &V {
        items(&self.v, "versions").get(active).unwrap_or(&self.v)
    }
    fn browse(&self, op: &str, path: &str, base: &str) -> Act {
        Act::Send(json!({"action":"files","op":op,"path":path,"base":base,"root":self.root}))
    }
}
fn short(v: &V) -> &str {
    let s = field(v, "base");
    s.get(..10).unwrap_or(s)
}
fn stats(s: &str) -> String {
    let cr = s.matches("\r\n").count();
    let lf = s.matches('\n').count();
    let sep = if cr == 0 {
        "LF"
    } else if cr == lf {
        "CRLF"
    } else {
        "mixed"
    };
    format!(
        "{} B  ·  {sep}{}",
        s.len(),
        if s.ends_with('\n') {
            ""
        } else {
            "  ·  no final newline"
        }
    )
}
impl Files {
    pub(super) fn dirty(&self) -> bool {
        !self.draft.is_empty() || !self.note.is_empty() || !self.selection.is_empty()
    }
    pub(super) fn decision(&mut self) {
        self.note.clear();
        self.confirm = false;
    }
    pub(super) fn queued(&mut self) {
        self.draft.clear();
        self.selection.clear();
        self.seen.clear();
        self.active = 0;
        self.open = Arc::default();
        self.diff.clear();
        self.counts.clear();
        self.confirm = false;
    }
    pub(super) fn receive(&mut self, v: V) {
        if v["kind"] == "list" {
            self.tree = v;
            self.filter.clear();
            return;
        }
        if self.open["fingerprint"] != v["fingerprint"] || v["kind"] != "review" {
            self.note.clear();
            self.suite = 0;
            self.active = items(&v, "versions")
                .iter()
                .position(|f| f["source"] != f["candidate"])
                .unwrap_or(0);
            self.seen.clear();
            self.confirm = false;
        }
        self.counts = items(&v, "versions")
            .iter()
            .map(|f| Counts::read(field(f, "source"), field(f, "candidate")))
            .collect();
        self.open = Arc::new(v);
        self.select(self.active);
    }
    fn select(&mut self, i: usize) {
        let files = items(&self.open, "versions");
        let file = files.get(i).unwrap_or(self.open.as_ref());
        self.active = i;
        self.seen.insert(i);
        self.confirm = false;
        let before = field(file, "source");
        let after = if self.open["kind"] == "review" {
            field(file, "candidate")
        } else {
            before
        };
        self.diff = super::evidence::edits(before, after)
            .into_iter()
            .map(|(mark, n, row)| {
                let raw = row.trim_end_matches(['\r', '\n']);
                let body = raw.trim_end_matches([' ', '\t']);
                let tail = raw[body.len()..].replace(' ', "·").replace('\t', "→");
                let suffix = if row.ends_with("\r\n") {
                    "  CRLF"
                } else if !row.ends_with('\n') {
                    "  EOF"
                } else {
                    ""
                };
                (
                    match mark {
                        '-' => -1,
                        '+' => 1,
                        _ => 0,
                    },
                    format!("{n:>4} {mark}  {body}{tail}{suffix}"),
                )
            })
            .collect();
    }
    fn can_approve(&self) -> bool {
        items(&self.open, "versions")
            .iter()
            .enumerate()
            .all(|(i, v)| v["source"] == v["candidate"] || self.seen.contains(&i))
    }
}
/// Narrowest page that shows folders and changes side by side.
const SPLIT: f32 = 750.;
/// Share of the page the folders take, and its bounds.
const SIDE: f32 = 0.4;
const SIDE_WIDTH: (f32, f32) = (300., 540.);
const GAP: f32 = 12.;

impl Studio {
    fn open_file(&self) -> Open {
        let v = self.files.open.clone();
        let task = field(&v, "task").to_owned();
        let t = self.board.all.get(&task).map_or(&V::Null, |c| &c.data);
        let review = v["kind"] == "review";
        let current = review && t["submitted"] == v["submitted"] && v["submitted"].is_string();
        Open {
            review,
            root: field(&self.settings, "repository").to_owned(),
            ready: self.available(),
            dirty: self.files.dirty(),
            current,
            accepted: current && t["approved"] == v["submitted"],
            branch: field(&t["edit"], "published").to_owned(),
            task,
            v,
        }
    }
    pub(super) fn files_view(&mut self, ui: &mut Ui, p: Paint) {
        let open = self.open_file();
        if p.comic() {
            ui.label(page_title(p, "Files", 25.));
            ui.add_space(4.);
        }
        let area = ui.available_rect_before_wrap();
        let mut act = None;
        if area.width() >= SPLIT {
            let width = (area.width() * SIDE).clamp(SIDE_WIDTH.0, SIDE_WIDTH.1);
            let left = rect(area.left(), area.top(), width, area.height());
            let right = egui::Rect::from_min_max(pos2(left.right() + GAP, area.top()), area.max);
            let mut place = |r| ui.new_child(egui::UiBuilder::new().max_rect(r));
            act = self.files_side(&mut place(left), &open, p);
            act = self.files_changes(&mut place(right), &open, p).or(act);
        } else {
            ui.horizontal_wrapped(|ui| {
                for (beside, name) in [(false, "Folders"), (true, "Changes")] {
                    let on = self.files.beside == beside;
                    if ui.add(toggle(on, name)).clicked() {
                        self.files.beside = beside;
                    }
                }
            });
            ui.add_space(6.);
            act = if self.files.beside {
                self.files_changes(ui, &open, p)
            } else {
                self.files_side(ui, &open, p)
            }
            .or(act);
        }
        if let Some(act) = act {
            self.files_act(act, &open);
        }
    }
    fn files_act(&mut self, act: Act, open: &Open) {
        match act {
            Act::Send(command) => {
                self.files.beside = !matches!(field(&command, "op"), "list");
                self.change(command);
            }
            Act::Focus(i) => self.files.select(i),
            Act::Picked(file) => self.files.receive(file),
            Act::Close => {
                self.files.note.clear();
                self.files.queued();
            }
            Act::Chat => {
                let quote = |f: &V| {
                    format!(
                        "Committed file {} @ {}\n\n{}",
                        field(f, "path"),
                        short(f),
                        field(f, "source")
                    )
                };
                self.message = if self.files.selection.is_empty() {
                    quote(&open.v)
                } else {
                    let all: Vec<_> = self.files.selection.iter().map(quote).collect();
                    all.join("\n\n")
                };
                self.desk.route = 0;
                self.page = Page::Chat;
            }
            Act::Queue => self.open_queue(),
            Act::Task(id) => self.open_task(&id, 0),
            Act::Link => {
                self.page = Page::Rooms;
                self.admin.tab = 5;
            }
            Act::Use(path) => self.control("repository", "", json!({"path":path})),
            Act::Access => {
                let next = Access::new(&self.settings).next();
                self.control("access", "", json!({"mode":next.mode()}));
            }
        }
    }
}

#[cfg(test)]
#[test]
fn review_tracks_all_changed_paths_and_resets_on_revision() {
    let mut page = Files::default();
    let mut v = json!({"kind":"review","fingerprint":"one","versions":[{"source":"x","candidate":"y"},{"source":"t","candidate":"t"},{"source":"z","candidate":"q"}]});
    page.receive(v.clone());
    assert!(!page.can_approve());
    page.select(2);
    assert!(page.can_approve());
    page.note = "reviewed".into();
    page.receive(v.clone());
    assert!(page.can_approve());
    v["fingerprint"] = json!("two");
    page.receive(v);
    assert!(!page.can_approve());
    assert!(page.note.is_empty());
}

#[cfg(test)]
#[test]
fn preview_and_patch_cover_both_files_without_hidden_lines() {
    for a in ["", "one", "one\n", "a\nb\nc\n", "\r\nhello\r\n", "a\nc\n"] {
        let mut page = Files::default();
        page.receive(json!({"kind":"preview","source":a}));
        assert_eq!(page.diff.len(), a.split_inclusive('\n').count());
        for b in ["", "one", "one\n", "a\nb\nc\n", "a\nc\n", "\n\n"] {
            page.receive(json!({"kind":"review","source":a,"candidate":b}));
            assert_eq!(
                page.diff.iter().filter(|(k, _)| *k <= 0).count(),
                a.split_inclusive('\n').count()
            );
            assert_eq!(
                page.diff.iter().filter(|(k, _)| *k >= 0).count(),
                b.split_inclusive('\n').count()
            );
        }
    }
}

#[cfg(test)]
#[test]
fn blocks_show_every_kind_of_change() {
    let counts = |added, removed| Counts { added, removed };
    assert_eq!(counts(0, 0).blocks(8), 0);
    assert_eq!(counts(90, 0).blocks(8), 8);
    assert_eq!(counts(0, 7).blocks(8), 0);
    assert_eq!(counts(900, 1).blocks(8), 7);
    assert_eq!(counts(1, 900).blocks(8), 1);
    assert_eq!(Counts::read("a\nb\n", "a\nc\nd\n"), counts(2, 1));
}
