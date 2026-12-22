use super::*;
use crate::board::{Card, TITLES};
use egui::Ui;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Default)]
pub(super) struct Views {
    pub group: usize,
    sort: usize,
    owner: String,
    area: String,
    show_done: bool,
    pub sections: Vec<(String, Vec<Arc<Card>>)>,
    owners: BTreeSet<String>,
    areas: BTreeSet<String>,
    stamp: Option<(String, i64, String)>,
    pub count: usize,
}
impl Views {
    // Owner and tag filters apply to the column board and the list alike.
    pub fn keeps(&self, c: &Card) -> bool {
        let owner = match self.owner.as_str() {
            "" => true,
            "*" => c.owner().is_empty(),
            s => s == c.owner(),
        };
        owner && (self.area.is_empty() || items(&c.data, "labels").iter().any(|v| v == &self.area))
    }
    pub fn filtering(&self) -> bool {
        !self.owner.is_empty() || !self.area.is_empty()
    }
    fn collect(&mut self, b: &Board, filter: &str) -> bool {
        let changed = self.stamp.as_ref().is_none_or(|(stream, rev, q)| {
            *stream != b.stream || *rev != b.revision || q != filter
        });
        if changed {
            self.stamp = Some((b.stream.clone(), b.revision, filter.into()));
            self.owners.clear();
            self.areas.clear();
            for c in b.all.values() {
                if !c.owner().is_empty() && !self.owners.contains(c.owner()) {
                    self.owners.insert(c.owner().into());
                }
                for s in items(&c.data, "labels").iter().filter_map(V::as_str) {
                    if !self.areas.contains(s) {
                        self.areas.insert(s.into());
                    }
                }
            }
        }
        changed
    }
    fn pickers(&mut self, ui: &mut Ui) -> bool {
        let mut repaint = false;
        design::dropdown(
            ui,
            egui::ComboBox::from_id_salt("owners").selected_text(match self.owner.as_str() {
                "" => "Everyone",
                "*" => "Unassigned",
                s => s,
            }),
            |ui| {
                repaint |= ui
                    .selectable_value(&mut self.owner, String::new(), "Everyone")
                    .changed();
                repaint |= ui
                    .selectable_value(&mut self.owner, "*".to_owned(), "Unassigned")
                    .changed();
                for k in &self.owners {
                    repaint |= ui.selectable_value(&mut self.owner, k.clone(), k).changed();
                }
            },
        );
        if !self.areas.is_empty() || !self.area.is_empty() {
            design::dropdown(
                ui,
                egui::ComboBox::from_id_salt("areas").selected_text(if self.area.is_empty() {
                    "All tags"
                } else {
                    &self.area
                }),
                |ui| {
                    repaint |= ui
                        .selectable_value(&mut self.area, String::new(), "All tags")
                        .changed();
                    for k in &self.areas {
                        repaint |= ui.selectable_value(&mut self.area, k.clone(), k).changed();
                    }
                },
            );
        }
        repaint
    }
    // Column board: the same owner and tag pickers, without list grouping.
    pub fn column_pickers(&mut self, ui: &mut Ui, b: &Board, filter: &str) {
        if self.collect(b, filter) | self.pickers(ui) {
            self.rebuild(b);
        }
    }
    fn rebuild(&mut self, b: &Board) {
        let mut groups = BTreeMap::new();
        self.count = 0;
        for (n, lane) in b.lanes.iter().enumerate() {
            if n == 4 && !self.show_done {
                continue;
            }
            for c in lane {
                if !self.keeps(c) {
                    continue;
                }
                let labels = items(&c.data, "labels");
                let group = match self.group {
                    0 => TITLES[n],
                    1 => match (n, field(&c.data, "execution_state")) {
                        (4, _) => "7  Done",
                        (3, _) => "2  In review",
                        (2, _) | (_, "interrupted" | "failed") => "3  Waiting",
                        (1, _) | (_, "running") => "1  Active",
                        (_, "queued") => "4  Ready",
                        _ if c.priority < 4 => "5  Planned",
                        _ => "6  Later",
                    },
                    2 => {
                        if c.owner().is_empty() {
                            "Unclaimed"
                        } else {
                            c.owner()
                        }
                    }
                    _ => {
                        if self.area.is_empty() {
                            labels.first().and_then(V::as_str).unwrap_or("No tag")
                        } else {
                            &self.area
                        }
                    }
                };
                groups
                    .entry(group.to_string())
                    .or_insert_with(Vec::new)
                    .push(c.clone());
                self.count += 1;
            }
        }
        self.sections = groups.into_iter().collect();
        if self.group == 0 {
            self.sections
                .sort_by_key(|(k, _)| TITLES.iter().position(|s| *s == k));
        }
        for (_, cards) in &mut self.sections {
            cards.sort_unstable_by(|a, b| {
                match self.sort {
                    1 => b.modified.total_cmp(&a.modified),
                    2 => a.modified.total_cmp(&b.modified),
                    3 => field(&a.data, "title").cmp(field(&b.data, "title")),
                    _ => a
                        .priority
                        .cmp(&b.priority)
                        .then_with(|| b.modified.total_cmp(&a.modified)),
                }
                .then_with(|| a.id().cmp(b.id()))
            });
        }
    }
    pub fn controls(&mut self, ui: &mut Ui, b: &Board, filter: &str, p: Paint) {
        let mut repaint = self.collect(b, filter);
        ui.horizontal_wrapped(|ui| {
            for (n, k) in ["Status", "Activity", "Owner", "Tag"].iter().enumerate() {
                repaint |= design::pick(ui, &mut self.group, n, *k).changed();
            }
            ui.separator();
            let sorts = ["Priority", "Recent", "Oldest", "Title"];
            design::dropdown(
                ui,
                egui::ComboBox::from_id_salt("sort").selected_text(sorts[self.sort]),
                |ui| {
                    for (n, k) in sorts.iter().enumerate() {
                        repaint |= ui.selectable_value(&mut self.sort, n, *k).changed();
                    }
                },
            );
            repaint |= self.pickers(ui);
            repaint |= design::tick(ui, p, &mut self.show_done, "Include done").changed();
        });
        if repaint {
            self.rebuild(b);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn groups_preserve_tasks_and_obey_combined_filters() {
        let mut board = Board::default();
        board
            .reset(json!({"stream_id":"a","project_id":"p","rev":4,"tasks":[
                {"id":"1","owner":"ada","status":"open","title":"Clock","labels":["Logic","Time"]},
                {"id":"2","owner":"ada","status":"working","title":"Bay","labels":["Logic"]},
                {"id":"3","owner":"","status":"review","title":"Stage"},
                {"id":"4","owner":"ada","status":"done","title":"Closed"}
            ]}))
            .unwrap();
        let mut view = Views::default();
        for n in 0..4 {
            view.group = n;
            view.rebuild(&board);
            assert_eq!(view.count, 3);
            let ids: BTreeSet<_> = view
                .sections
                .iter()
                .flat_map(|(_, v)| v.iter().map(|c| c.id()))
                .collect();
            assert_eq!(ids, BTreeSet::from(["1", "2", "3"]));
        }
        view.owner = "ada".into();
        view.area = "Time".into();
        view.rebuild(&board);
        assert_eq!(view.count, 1);
        assert_eq!(view.sections[0].0, "Time");
        board.set_filter("Bay");
        view.rebuild(&board);
        assert_eq!(view.count, 0);
        view.area.clear();
        view.rebuild(&board);
        assert_eq!(view.count, 1);
        assert_eq!(view.sections[0].1[0].id(), "2");
    }
}
