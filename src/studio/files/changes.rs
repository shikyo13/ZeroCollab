//! The right of the Files page: what the team changed, the files its tasks
//! hold, and the text of the one that is open.
use super::*;
use crate::board::Card;
use std::collections::BTreeMap;

/// Share of the panel the list of changed files may take.
const LIST: f32 = 0.42;
/// Height of the panel's heading beside its key, and room for the shadow of
/// the keys at its foot.
const HEAD: f32 = 36.;
const KEY_ROOM: f32 = 6.;
/// Room around the text of a file, and extra height of its lines.
const CODE_PAD: i8 = 12;
const LEADING: f32 = 5.;

impl Studio {
    pub(super) fn files_changes(&mut self, ui: &mut Ui, open: &Open, p: Paint) -> Option<Act> {
        let ui = &mut module(ui, p);
        if open.v.is_null() {
            return ScrollArea::vertical()
                .id_salt("all-changes")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let act = self.edits(ui, open, p);
                    ui.add_space(12.);
                    self.claims(ui, p).or(act)
                })
                .inner;
        }
        let mut act = egui::TopBottomPanel::bottom("file-decision")
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().inner_margin(egui::Margin {
                top: 10,
                ..Default::default()
            }))
            .show_inside(ui, |ui| {
                // Keys cast a shadow past the edge of the panel.
                ui.set_clip_rect(ui.clip_rect().expand(KEY_ROOM));
                if open.review {
                    self.verdict(ui, open, p)
                } else {
                    self.request(ui, open, p)
                }
            })
            .inner;
        act = if open.review {
            self.versions(ui, open, p)
        } else {
            self.picked(ui, p)
        }
        .or(act);
        self.file_text(ui, open, p).or(act)
    }
    /// Every change the team made or is making, reviews first.
    fn edits(&self, ui: &mut Ui, open: &Open, p: Paint) -> Option<Act> {
        let mut edits: Vec<_> = self
            .board
            .all
            .values()
            .filter(|c| c.data["edit"].is_object())
            .collect();
        edits.sort_by_key(|c| (c.lane != 3, c.lane == 4, c.id()));
        section(ui, p, "What changed", &counted(edits.len()));
        if edits.is_empty() {
            ui.colored_label(p.quiet, "Changes to review appear here.");
            return None;
        }
        let mut act = None;
        list(ui, p, |ui| {
            for c in edits {
                let path = field(&c.data["edit"], "path");
                let state = match c.lane {
                    4 => "Saved",
                    3 => "Review",
                    _ => "Queued",
                };
                let row = Row {
                    key: format!("change {}", c.id()),
                    who: c.owner().into(),
                    look: self.crew.look(c.owner()),
                    path: path.into(),
                    note: format!("{state}: {}", field(&c.data, "title")),
                    counts: None,
                    name: format!("{state} {path}"),
                    chosen: false,
                };
                if list_row(ui, &row, open.ready && !open.dirty, p) {
                    act = Some(if matches!(c.lane, 3 | 4) {
                        Act::Send(json!({"action":"files","op":"review","task_id":c.id()}))
                    } else {
                        Act::Queue
                    });
                }
            }
        });
        act
    }
    /// Files that unfinished tasks hold, so nobody else changes them.
    fn claims(&self, ui: &mut Ui, p: Paint) -> Option<Act> {
        /// Lanes by how much their tasks matter to whoever wants the file:
        /// working, in review, blocked, open.
        const ORDER: [usize; 4] = [1, 3, 2, 0];
        let mut files: BTreeMap<&str, Vec<&Card>> = BTreeMap::new();
        let lanes = ORDER.map(|lane| self.board.lane(lane));
        for c in lanes.iter().flat_map(|cards| cards.iter()) {
            for path in items(&c.data, "paths").iter().filter_map(V::as_str) {
                files.entry(path).or_default().push(c);
            }
        }
        let held = files.into_iter().map(|(path, tasks)| {
            let first = tasks[0];
            let title = field(&first.data, "title");
            let state = crate::board::TITLES[first.lane];
            let more = match tasks.len() {
                1 => String::new(),
                n => format!(", and {} more", n - 1),
            };
            let row = Row {
                key: format!("held {path}"),
                who: first.owner().into(),
                look: self.crew.look(first.owner()),
                path: path.into(),
                note: format!("{state}: {title}{more}"),
                counts: None,
                name: format!("Open task holding {path}: {title}"),
                chosen: false,
            };
            (row, first.id().to_owned())
        });
        let held: Vec<_> = held.collect();
        section(ui, p, "Files in use", "held by a task");
        if held.is_empty() {
            ui.colored_label(p.quiet, "No task holds a file.");
            return None;
        }
        let mut act = None;
        list(ui, p, |ui| {
            for (row, id) in &held {
                if list_row(ui, row, true, p) {
                    act = Some(Act::Task(id.clone()));
                }
            }
        });
        act
    }
    /// The files of the open review.
    fn versions(&self, ui: &mut Ui, open: &Open, p: Paint) -> Option<Act> {
        let versions = items(&open.v, "versions");
        let mut act = None;
        let top = Layout::right_to_left(Align::Center);
        let row = vec2(ui.available_width(), HEAD);
        ui.allocate_ui_with_layout(row, top, |ui| {
            let close = ui.add_enabled(open.ready, Button::new(closing(open)));
            if close.clicked() {
                act = Some(Act::Close);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                section(ui, p, "What changed", &counted(versions.len()));
            });
        });
        let request = field(&open.v, "request");
        if !request.is_empty() {
            ui.add(egui::Label::new(T::new(request).color(p.quiet)).truncate())
                .on_hover_text(request);
        }
        let editor = field(&open.v, "editor");
        let most = ui.available_height() * LIST;
        list(ui, p, |ui| {
            ScrollArea::vertical()
                .id_salt("versions")
                .max_height(most)
                .show(ui, |ui| {
                    for (i, f) in versions.iter().enumerate() {
                        let changed = f["source"] != f["candidate"];
                        let state = if f["editable"] == false {
                            "Reference"
                        } else if !changed {
                            "Unchanged"
                        } else if self.files.seen.contains(&i) {
                            "Viewed"
                        } else {
                            "Inspect"
                        };
                        let counts = self.files.counts.get(i).copied().unwrap_or_default();
                        let path = field(f, "path");
                        let row = Row {
                            key: format!("version {i}"),
                            who: editor.into(),
                            look: self.crew.look(editor),
                            path: path.into(),
                            note: if changed {
                                format!("by {}", dashboard::sentence(editor))
                            } else {
                                state.into()
                            },
                            counts: changed.then_some(counts),
                            name: format!("{state}  {path}"),
                            chosen: self.files.active == i,
                        };
                        if list_row(ui, &row, true, p) {
                            act = Some(Act::Focus(i));
                        }
                    }
                });
        });
        ui.add_space(8.);
        act
    }
    /// The open file's name and text, down to the decision below.
    fn file_text(&mut self, ui: &mut Ui, open: &Open, p: Paint) -> Option<Act> {
        let mut act = None;
        let file = open.file(self.files.active);
        ui.horizontal_wrapped(|ui| {
            ui.label(T::new(field(file, "path")).font(plain_bold(16.)));
            ui.colored_label(p.quiet, stats(field(file, "source")));
            if ui.button("Copy text").clicked() {
                let side = if open.review { "candidate" } else { "source" };
                ui.ctx().copy_text(field(file, side).to_owned());
            }
            if !open.review
                && ui
                    .add_enabled(open.ready, Button::new(closing(open)))
                    .clicked()
            {
                act = Some(Act::Close);
            }
        });
        let r = ui.available_rect_before_wrap();
        if r.height() > 40. {
            self.code(ui, r, file, p);
        }
        act
    }
    /// Lines of the file in a box, with added and removed ones marked.
    fn code(&self, ui: &mut Ui, r: egui::Rect, file: &V, p: Paint) {
        let marks = match p.look.style {
            Style::Comic => comic::files::code(ui.painter(), r, p),
            Style::Console => console::files::code(ui.painter(), r, p),
        };
        let inner = r - egui::Margin::same(CODE_PAD);
        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(inner));
        ui.spacing_mut().item_spacing.y = 0.;
        let font = egui::TextStyle::Monospace.resolve(ui.style());
        let height = ui.fonts_mut(|f| f.row_height(&font)) + LEADING;
        ScrollArea::both()
            .id_salt((
                "source",
                field(file, "path"),
                field(&self.files.open, "fingerprint"),
            ))
            .auto_shrink([false, false])
            .show_rows(ui, height, self.files.diff.len(), |ui, range| {
                for (kind, line) in &self.files.diff[range] {
                    let mark = match kind {
                        1 => marks.added,
                        -1 => marks.removed,
                        _ => marks.kept,
                    };
                    let words = ui
                        .painter()
                        .layout_no_wrap(line.clone(), font.clone(), mark.ink);
                    let size = vec2(words.size().x + 8., height);
                    let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                    let g = ui.painter();
                    let at = pos2(r.left() + 4., r.center().y - words.size().y / 2.);
                    g.rect_filled(r.shrink2(vec2(0., 2.)), 0., mark.ground);
                    let width = words.size().x;
                    g.galley(at, words, mark.ink);
                    if mark.struck {
                        g.hline(at.x..=at.x + width, r.center().y + 0.5, (1., mark.ink));
                    }
                }
            });
    }
}
/// The key that leaves the open file.
fn closing(open: &Open) -> &'static str {
    if open.dirty {
        "Discard draft"
    } else {
        "Close file"
    }
}
/// How a line of a file is printed.
#[derive(Clone, Copy)]
pub struct Mark {
    pub ink: C,
    pub ground: C,
    pub struck: bool,
}
pub struct Marks {
    pub added: Mark,
    pub removed: Mark,
    pub kept: Mark,
}
fn counted(files: usize) -> String {
    match files {
        0 => String::new(),
        1 => "1 file".into(),
        n => format!("{n} files"),
    }
}
/// The place that holds lines of a list.
fn list(ui: &mut Ui, p: Paint, rows: impl FnOnce(&mut Ui)) {
    match p.look.style {
        Style::Comic => rows(ui),
        Style::Console => console::files::list(ui, p, rows),
    }
}
fn list_row(ui: &mut Ui, row: &Row, free: bool, p: Paint) -> bool {
    match p.look.style {
        Style::Comic => comic::files::row(ui, row, free, p),
        Style::Console => console::files::row(ui, row, free, p),
    }
}
