//! Indexed board projection. A delta belongs to exactly one stream and revision.
//! Stage order and search text are derived once, outside the paint pass.
use anyhow::{Context, Result, ensure};
use serde_json::Value as V;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub const LANES: [&str; 5] = ["open", "working", "blocked", "review", "done"];
pub const TITLES: [&str; 5] = ["Open", "Working", "Blocked", "Review", "Done"];
pub fn field<'a>(v: &'a V, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}
pub fn items<'a>(v: &'a V, key: &str) -> &'a [V] {
    v[key].as_array().map(Vec::as_slice).unwrap_or_default()
}

pub struct Card {
    pub data: V,
    search: String,
    pub lane: usize,
    pub priority: u64,
    pub(crate) modified: f64,
}
impl Card {
    pub(crate) fn new(v: V) -> Result<Self> {
        ensure!(!field(&v, "id").is_empty(), "Missing task id");
        let lane = LANES
            .iter()
            .position(|k| *k == field(&v, "status"))
            .context("Unknown workflow state")?;
        let mut search = String::new();
        for key in [
            "id",
            "title",
            "owner",
            "details",
            "next_action",
            "execution_state",
        ] {
            search.push_str(field(&v, key));
            search.push('\n');
        }
        for key in ["labels", "paths", "depends_on"] {
            for s in items(&v, key) {
                search.push_str(s.as_str().unwrap_or_default());
                search.push('\n');
            }
        }
        let priority = v["priority"].as_u64().unwrap_or(3).clamp(1, 5);
        let modified = v["updated"].as_f64().unwrap_or_default();
        Ok(Self {
            lane,
            priority,
            modified,
            data: v,
            search: search.to_lowercase(),
        })
    }
    pub(crate) fn matches(&self, q: &str) -> bool {
        self.search.contains(q)
    }
    pub fn id(&self) -> &str {
        field(&self.data, "id")
    }
    pub fn owner(&self) -> &str {
        field(&self.data, "owner")
    }
    fn order(&self, b: &Self) -> std::cmp::Ordering {
        self.priority
            .cmp(&b.priority)
            .then_with(|| b.modified.total_cmp(&self.modified))
            .then_with(|| self.id().cmp(b.id()))
    }
}

#[derive(Default)]
pub struct Board {
    pub project: String,
    pub stream: String,
    pub revision: i64,
    pub all: HashMap<String, Arc<Card>>,
    /// The cards the Board shows: those that match its filter.
    pub lanes: [Vec<Arc<Card>>; 5],
    pub history: Vec<V>,
    pub paused: bool,
    pub name: String,
    pub reviews: HashMap<String, V>,
    filter: String,
}
impl Board {
    /// Every card of a lane in the Board's order, whatever its filter hides.
    pub fn lane(&self, lane: usize) -> Cow<'_, [Arc<Card>]> {
        if self.filter.is_empty() {
            return Cow::Borrowed(&self.lanes[lane]);
        }
        let mut cards: Vec<_> = self
            .all
            .values()
            .filter(|c| c.lane == lane)
            .cloned()
            .collect();
        cards.sort_unstable_by(|a, b| a.order(b));
        Cow::Owned(cards)
    }
    pub fn set_filter(&mut self, value: &str) {
        let query = value.trim().to_lowercase();
        if query != self.filter {
            self.filter = query;
            self.rebuild();
        }
    }
    fn rebuild(&mut self) {
        for lane in &mut self.lanes {
            lane.clear()
        }
        for t in self.all.values() {
            if self.filter.is_empty() || t.search.contains(&self.filter) {
                self.lanes[t.lane].push(t.clone());
            }
        }
        for lane in &mut self.lanes {
            lane.sort_unstable_by(|a, b| a.order(b));
        }
    }
    pub fn reset(&mut self, mut state: V) -> Result<()> {
        let mut next = Self {
            project: field(&state, "project_id").to_owned(),
            stream: field(&state, "stream_id").to_owned(),
            revision: state["rev"].as_i64().context("Missing revision")?,
            filter: self.filter.clone(),
            paused: state["paused"] == true,
            name: field(&state, "project_name").to_owned(),
            ..Default::default()
        };
        ensure!(!next.stream.is_empty(), "Missing board identity");
        if self.stream == next.stream && self.revision > next.revision {
            return Ok(());
        }
        if let Some(V::Array(history)) = state.get_mut("events") {
            next.history = std::mem::take(history);
        }
        if let Some(V::Array(records)) = state.get_mut("reviews") {
            for record in std::mem::take(records) {
                next.reviews.insert(field(&record, "id").to_owned(), record);
            }
        }
        let rows = state["tasks"].as_array_mut().context("Expected a board")?;
        next.all.reserve(rows.len());
        for row in std::mem::take(rows) {
            let card = Arc::new(Card::new(row)?);
            ensure!(
                next.all.insert(card.id().to_owned(), card).is_none(),
                "Duplicate task id"
            );
        }
        next.rebuild();
        *self = next;
        Ok(())
    }

    fn remove(&mut self, id: &str) {
        if let Some(card) = self.all.remove(id) {
            let lane = &mut self.lanes[card.lane];
            if let Ok(i) = lane.binary_search_by(|c| c.order(&card)) {
                lane.remove(i);
            }
        }
    }

    pub fn delta(&mut self, mut packet: V) -> Result<()> {
        ensure!(
            packet["project_id"] == self.project
                && packet["stream_id"] == self.stream
                && !self.stream.is_empty(),
            "Project or stream changed"
        );
        let rev = packet["rev"].as_i64().context("Missing revision")?;
        if rev <= self.revision {
            return Ok(());
        }
        ensure!(
            packet["base"] == self.revision && rev == self.revision + 1,
            "Missing revision. Requesting a fresh board."
        );
        for section in ["remove", "upsert"] {
            if packet.get(section).is_none() {
                continue;
            }
            ensure!(packet[section].is_object(), "Invalid board delta");
            for collection in ["tasks", "reviews"] {
                ensure!(
                    packet[section].get(collection).is_none_or(V::is_array),
                    "Invalid collection"
                );
            }
        }
        let mut touched = HashSet::new();
        let mut upserts = Vec::new();
        if let Some(V::Array(rows)) = packet["upsert"].get_mut("tasks") {
            for row in std::mem::take(rows) {
                let card = Arc::new(Card::new(row)?);
                ensure!(touched.insert(card.id().to_owned()), "Repeated task");
                upserts.push(card);
            }
        }
        for id in items(&packet["remove"], "tasks") {
            let key = id.as_str().context("Malformed deletion")?;
            ensure!(
                self.all.contains_key(key) && touched.insert(key.into()),
                "Conflicting task change"
            );
        }
        for record in items(&packet["upsert"], "reviews") {
            ensure!(!field(record, "id").is_empty(), "Malformed review");
        }
        for id in items(&packet["remove"], "reviews") {
            ensure!(id.is_string(), "Malformed review deletion");
        }
        let event = packet.get_mut("local_event").map(V::take);
        if let Some(row) = &event {
            ensure!(
                self.stream == "native"
                    && self.project == "local"
                    && row["id"] == rev
                    && packet["paused"] == self.paused,
                "Inconsistent local event"
            );
            let task = row["task"].as_str().context("Missing local task id")?;
            ensure!(
                items(&packet["remove"], "tasks").is_empty()
                    && if task.is_empty() {
                        row["kind"] == "message" && upserts.is_empty()
                    } else {
                        upserts.len() == 1 && upserts[0].id() == task
                    },
                "Local event and task disagree"
            );
        }
        // No mutation before the entire delta has been checked.
        for id in items(&packet["remove"], "tasks") {
            self.remove(id.as_str().unwrap());
        }
        for card in upserts {
            self.remove(card.id());
            if self.filter.is_empty() || card.search.contains(&self.filter) {
                let lane = &mut self.lanes[card.lane];
                let i = lane.partition_point(|c| c.order(&card).is_lt());
                lane.insert(i, card.clone());
            }
            self.all.insert(card.id().to_owned(), card);
        }
        for id in items(&packet["remove"], "reviews") {
            self.reviews.remove(id.as_str().unwrap());
        }
        for r in items(&packet["upsert"], "reviews") {
            self.reviews.insert(field(r, "id").to_owned(), r.clone());
        }
        if let Some(row) = event {
            self.history.truncate(99);
            self.history.insert(0, row);
        }
        self.revision = rev;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn revision_gap_bad_record_and_filter_are_atomic() {
        let mut board = Board::default();
        board.reset(json!({"stream_id":"s","project_id":"p","rev":4,"tasks":[{"id":"a","status":"open","title":"Théorie"},{"id":"b","status":"working"}]})).unwrap();
        let mut delta = json!({"stream_id":"s","project_id":"p","rev":5,"base":4,"remove":{"tasks":["b"]},"upsert":{"tasks":[{"id":"a","status":"review","title":"Théorie"}]}});
        board.set_filter("THÉ");
        assert_eq!((board.lanes[1].len(), board.lane(1).len()), (0, 1));
        let mut corrupt = delta.clone();
        corrupt["upsert"]["tasks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"bad","status":"invalid"}));
        assert!(board.delta(corrupt).is_err());
        assert_eq!(board.revision, 4);
        assert_eq!(board.all.len(), 2);
        let mut gap = delta.clone();
        gap["base"] = json!(1);
        assert!(board.delta(gap).is_err());
        board.delta(delta.clone()).unwrap();
        board.delta(delta.clone()).unwrap();
        assert_eq!(board.lanes[3].len(), 1);
        assert_eq!(board.all.len(), 1);
        board.delta(json!({"stream_id":"s","project_id":"p","rev":6,"base":5,"values":{"spec":"revised"}})).unwrap();
        assert_eq!(board.revision, 6);
        delta["stream_id"] = json!("another");
        assert!(board.delta(delta).is_err());
    }
}
