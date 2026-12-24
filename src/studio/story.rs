//! What the team did, newest first, read from the board's task records.
//! Both looks draw their panels, tapes and logs from this list.
use super::{board_view::activity_words, dashboard::sentence, poses::Pose, *};
use crate::board::TITLES;

/// The kinds of moment a look draws differently.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Beat {
    Start,
    Work,
    Find,
    Handoff,
    Review,
    Change,
    Approve,
    Blocked,
    Ask,
}
impl Beat {
    fn of(kind: &str) -> Self {
        match kind {
            "create" | "claim" | "accept" | "resume" | "goal" => Beat::Start,
            "delegate" | "handoff" | "deliver" | "followup" => Beat::Handoff,
            "submit" | "review" | "evidence" | "goal_report" => Beat::Review,
            "revise" | "steer" | "steer_task" => Beat::Change,
            "approve" | "complete" | "done" => Beat::Approve,
            "blocker" | "blocked" | "failed" | "interrupted" | "withdraw" => Beat::Blocked,
            "question" | "panel" => Beat::Ask,
            "finding" | "memory" | "decision" | "reference" | "result" => Beat::Find,
            _ => Beat::Work,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Beat::Start => "Started",
            Beat::Work => "Progress",
            Beat::Find => "Finding",
            Beat::Handoff => "Handoff",
            Beat::Review => "Review",
            Beat::Change => "Changes",
            Beat::Approve => "Approved",
            Beat::Blocked => "Blocked",
            Beat::Ask => "Question",
        }
    }
    pub fn pose(self) -> Pose {
        match self {
            Beat::Start => Pose::Read,
            Beat::Work => Pose::Type,
            Beat::Find => Pose::Idea,
            Beat::Handoff => Pose::Toss,
            Beat::Review => Pose::Check,
            Beat::Change => Pose::Look,
            Beat::Approve => Pose::Cheer,
            Beat::Blocked | Beat::Ask => Pose::Puzzled,
        }
    }
}

pub struct Event {
    pub id: i64,
    pub task: String,
    pub title: String,
    pub who: String,
    /// The agent work was passed to.
    pub to: Option<String>,
    pub beat: Beat,
    pub text: String,
    /// Seconds since 1970.
    pub time: f64,
}
impl Event {
    fn read(row: &V, task: &str, title: &str) -> Option<Self> {
        let first = |keys: [&str; 2]| {
            keys.into_iter()
                .map(|k| field(row, k))
                .find(|s| !s.is_empty())
                .unwrap_or_default()
        };
        let who = first(["by", "actor"]);
        let kind = field(row, "kind");
        if who.is_empty() || kind.is_empty() {
            return None;
        }
        let raw = first(["text", "body"]);
        let beat = Beat::of(kind);
        let to = (beat == Beat::Handoff)
            .then(|| mentioned(raw).filter(|name| *name != who).last())
            .flatten()
            .map(str::to_owned);
        let text = match kind {
            // These record who and which task, which the look already shows.
            "delegate" => String::new(),
            "move_card" => moved(raw),
            _ if raw == kind => String::new(),
            // The look shows who it went to.
            _ => plain(match &to {
                Some(to) => raw.trim_start_matches(&format!("@{to}")).trim_start(),
                None => raw,
            }),
        };
        Some(Self {
            id: row["id"].as_i64()?,
            task: task.to_owned(),
            title: title.to_owned(),
            who: who.to_owned(),
            to,
            beat,
            text,
            time: row["time"]
                .as_f64()
                .or_else(|| row["created"].as_f64())
                .unwrap_or_default(),
        })
    }
    /// The event in a sentence.
    pub fn says(&self) -> String {
        if !self.text.is_empty() {
            return self.text.clone();
        }
        let title = if self.title.is_empty() {
            "the project"
        } else {
            &self.title
        };
        match (self.beat, &self.to) {
            (Beat::Handoff, Some(to)) => format!("Over to {}: {title}", sentence(to)),
            (Beat::Handoff, None) => format!("Handed on {title}"),
            (Beat::Start, _) => format!("Started {title}"),
            (Beat::Review, _) => format!("{title} is ready for review"),
            (Beat::Change, _) => format!("Asked for changes to {title}"),
            (Beat::Approve, _) => format!("Approved {title}"),
            (Beat::Blocked, _) => format!("Stuck on {title}"),
            (Beat::Ask, _) => format!("A question about {title}"),
            _ => format!("Worked on {title}"),
        }
    }
    pub fn involves(&self, agent: &str) -> bool {
        agent.is_empty() || self.who == agent || self.to.as_deref() == Some(agent)
    }
}
/// Agent names written as `@name`.
fn mentioned(text: &str) -> impl Iterator<Item = &str> {
    text.split('@').skip(1).map(|rest| {
        let end = rest
            .find(|c: char| !c.is_alphanumeric() && c != '-' && c != '_')
            .unwrap_or(rest.len());
        &rest[..end]
    })
}
/// `open → done` with the names the board uses.
fn moved(raw: &str) -> String {
    let name = |s: &str| {
        crate::board::LANES
            .iter()
            .position(|lane| *lane == s.trim())
            .map(|i| TITLES[i])
    };
    raw.split_once('→')
        .and_then(|(a, b)| Some(format!("Moved from {} to {}", name(a)?, name(b)?)))
        .unwrap_or_else(|| plain(raw))
}
/// Longest passage kept from one event, in characters.
const PASSAGE: usize = 260;
/// The opening of a report without its markup.
pub fn plain(raw: &str) -> String {
    let mut out = String::new();
    for line in raw.lines() {
        let line = line.trim().trim_start_matches(['#', '>', '-', '*', ' ']);
        if line.is_empty() || line.starts_with("```") {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.extend(line.chars().filter(|c| !matches!(c, '`' | '*')));
        if out.chars().count() > PASSAGE {
            break;
        }
    }
    if out.chars().count() > PASSAGE {
        let cut: String = out.chars().take(PASSAGE).collect();
        let end = cut.rfind(char::is_whitespace).unwrap_or(cut.len());
        out = format!("{}…", &cut[..end]);
    }
    out
}

/// Most events kept for drawing.
const KEPT: usize = 256;
#[derive(Default)]
pub struct Story {
    made_for: Option<(String, i64)>,
    /// Newest first.
    pub events: Vec<Event>,
}
impl Story {
    pub fn refresh(&mut self, board: &Board) {
        let key = (board.stream.clone(), board.revision);
        if self.made_for.as_ref() == Some(&key) {
            return;
        }
        self.events.clear();
        for card in board.all.values() {
            let title = field(&card.data, "title");
            self.events.extend(
                items(&card.data, "updates")
                    .iter()
                    .filter_map(|row| Event::read(row, card.id(), title)),
            );
        }
        self.events.extend(board.history.iter().filter_map(|row| {
            let task = field(row, "task");
            let title = board
                .all
                .get(task)
                .map_or("", |card| field(&card.data, "title"));
            Event::read(row, task, title)
        }));
        // What a card brings along is in the project's history too. The row that
        // says more stays.
        self.events.sort_unstable_by(|a, b| {
            (b.id, &b.task, b.text.len()).cmp(&(a.id, &a.task, a.text.len()))
        });
        self.events
            .dedup_by(|next, kept| next.id == kept.id && next.task == kept.task);
        let mut again = (0..self.events.len())
            .map(|i| self.told_elsewhere(i))
            .collect::<Vec<_>>()
            .into_iter();
        self.events.retain(|_| !again.next().unwrap());
        self.events.truncate(KEPT);
        self.made_for = Some(key);
    }

    /// Whether another row tells the same step. The room writes a message down
    /// for its card, for every request it makes or answers, and as the result of
    /// the turn. A request is not on the board, so the row of the card stays, or
    /// the oldest one. One step on several cards is told for each of them.
    fn told_elsewhere(&self, row: usize) -> bool {
        let event = &self.events[row];
        if !event.title.is_empty() || event.text.is_empty() {
            return false;
        }
        // A request is called by its kind and the beginning of its message.
        let called = (event.beat == Beat::Start)
            .then_some([" · ", " • "])
            .and_then(|marks| marks.iter().find_map(|m| event.text.split_once(m)))
            .map(|(_, message)| message.trim_end_matches('…'));
        self.events.iter().enumerate().any(|(i, other)| {
            let same = match called {
                Some(message) => other.beat != Beat::Start && other.text.contains(message),
                None => other.text == event.text && (i > row || !other.title.is_empty()),
            };
            same && other.who == event.who && (other.time - event.time).abs() < 1.
        })
    }
}

/// What a robot is seen doing for an agent's state and current tool.
pub fn pose(state: &str, tool: &str, phase: &str) -> Pose {
    match state {
        "working" | "running" => match activity_words(tool, phase) {
            "Reading files" | "Answering" => Pose::Read,
            "Searching" | "Researching online" => Pose::Look,
            "Running tests" | "Reviewing" => Pose::Check,
            "Planning the assignment" => Pose::Idea,
            "Working with a helper" => Pose::Toss,
            _ => Pose::Type,
        },
        "blocked" | "failed" | "retrying" | "interrupted" | "paused" => Pose::Puzzled,
        "queued" | "waiting" => Pose::Look,
        "stopped" | "offline" => Pose::Read,
        _ => Pose::Cheer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_read_as_sentences() {
        let read = |kind: &str, text: &str| {
            let row = json!({"id":1,"by":"codex","kind":kind,"text":text,"time":5.});
            Event::read(&row, "t", "Cache restore").unwrap()
        };
        let pass = read("delegate", "@codex → @opus");
        assert_eq!(pass.to.as_deref(), Some("opus"));
        assert_eq!(pass.says(), "Over to Opus: Cache restore");
        assert_eq!(
            read("move_card", "open → review").says(),
            "Moved from Open to Review"
        );
        assert_eq!(read("approve", "approve").says(), "Approved Cache restore");
        assert_eq!(
            read("submit", "## Result\n\n- **Two** passes\n```rust\n").says(),
            "Result Two passes"
        );
    }

    fn told(updates: V, history: V) -> Story {
        let mut board = Board::default();
        board
            .reset(json!({
                "stream_id":"s","project_id":"p","rev":1,"events":history,
                "tasks":[{"id":"t","title":"Mend the fence","status":"open","updates":updates}]
            }))
            .unwrap();
        let mut story = Story::default();
        story.refresh(&board);
        story
    }

    #[test]
    fn an_event_of_a_card_and_of_the_project_is_told_once() {
        let short = "The posts are in…";
        let whole = "The posts are in and the boards are cut";
        let card = |id: i64, text: &str| json!({"id":id,"task":"t","by":"opus","kind":"update","text":text,"time":5.});
        let room = |id: i64, text: &str| json!({"id":id,"task":"t","actor":"opus","kind":"update","body":text,"created":5.});
        let mut story = told(
            json!([card(7, short), card(8, whole)]),
            json!([room(8, short), room(7, whole)]),
        );
        let said = |story: &Story| -> Vec<_> {
            story
                .events
                .iter()
                .map(|e| (e.id, e.text.clone()))
                .collect()
        };
        assert_eq!(said(&story), [(8, whole.into()), (7, whole.into())]);
        assert!(story.events.iter().all(|e| e.title == "Mend the fence"));

        // Two events of the same second and words, and one without a card.
        story = told(
            json!([card(3, whole), card(2, whole)]),
            json!([{"id":4,"task":"","actor":"user","kind":"message","body":"Hello team","created":5.}]),
        );
        let ids: Vec<_> = story.events.iter().map(|e| e.id).collect();
        assert_eq!(ids, [4, 3, 2]);
    }

    #[test]
    fn a_message_written_for_its_card_and_for_requests_is_told_once() {
        let room = |id: i64, task: &str, kind: &str, text: &str, time: f64| json!({"id":id,"task":task,"actor":"opus","kind":kind,"body":text,"created":time});
        let left = |rows: V| -> Vec<_> {
            let story = told(json!([]), rows);
            story.events.iter().map(|e| e.id).collect()
        };
        let thanks = "Thank you, it goes in";
        assert_eq!(
            left(json!([
                // Said again later.
                room(9, "r1", "followup", thanks, 65.),
                // Without a card the oldest one stays.
                room(8, "r2", "followup", "Please go on", 6.),
                room(7, "r1", "followup", "Please go on", 6.),
                // The result of the turn, two requests it answers, and its card.
                room(5, "r1", "submit", thanks, 5.003),
                room(4, "r2", "followup", thanks, 5.002),
                room(3, "t", "followup", thanks, 5.001),
                room(2, "r1", "followup", thanks, 5.),
                // Other words of the same moment.
                room(1, "r1", "submit", "Two points are open", 5.),
            ])),
            [9, 7, 3, 1]
        );
        // What a new request is called repeats its message.
        assert_eq!(
            left(json!([
                room(6, "r2", "create", "@helper • Good morn", 9.),
                room(5, "", "message", "@helper Good morning", 9.),
                room(4, "t", "review", "Please look\nat the fence", 5.),
                room(3, "r1", "create", "review · Please look\nat the f…", 5.),
                // Nobody else says this, and a card of the board always stays.
                room(2, "r3", "create", "Paint the gate", 5.),
                room(1, "t", "create", "Please look", 5.),
            ])),
            [5, 4, 2, 1]
        );
        // One click that starts several cards again.
        assert_eq!(
            left(json!([
                room(2, "t", "retry", "retry", 5.),
                room(1, "t", "retry", "retry", 5.)
            ])),
            [2, 1]
        );
    }

    #[test]
    fn doubles_take_no_places() {
        let rows = |who: &str, said: &str| -> V {
            let row = |id: i64| json!({"id":id,"task":"t",who:"opus","kind":"update",said:format!("Step {id}")});
            (1..=300).rev().map(row).collect()
        };
        let story = told(rows("by", "text"), rows("actor", "body"));
        assert_eq!(story.events.len(), KEPT);
        assert_eq!(story.events.last().unwrap().id, 301 - KEPT as i64);
    }
}
