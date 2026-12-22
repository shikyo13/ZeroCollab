//! What the team did, newest first, read from the board's task records.
//! Both looks draw their panels, tapes and logs from this list.
use super::{board_view::activity_words, dashboard::sentence, poses::Pose, *};
use crate::board::TITLES;
use std::collections::HashMap;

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
    pub const ALL: [Beat; 9] = [
        Beat::Start,
        Beat::Work,
        Beat::Find,
        Beat::Handoff,
        Beat::Review,
        Beat::Change,
        Beat::Approve,
        Beat::Blocked,
        Beat::Ask,
    ];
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
            _ => plain(raw),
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
/// How long an agent's meter takes to fall after a new sign of work, seconds.
const FALL: f64 = 2.5;
#[derive(Default)]
pub struct Story {
    made_for: Option<(String, i64)>,
    /// Newest first.
    pub events: Vec<Event>,
    /// The last sign of work per agent, and when it changed.
    signs: HashMap<String, (usize, f64)>,
}
impl Story {
    pub fn refresh(&mut self, board: &Board, runtime: &V, clock: f64) {
        for run in items(runtime, "runs") {
            let sign = field(run, "draft").len() + field(run, "tool").len() * 7919;
            let entry = self
                .signs
                .entry(field(run, "agent").to_owned())
                .or_insert((usize::MAX, clock));
            if entry.0 != sign {
                *entry = (sign, clock);
            }
        }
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
        self.events
            .sort_unstable_by_key(|e| std::cmp::Reverse(e.id));
        self.events.truncate(KEPT);
        self.made_for = Some(key);
    }
    /// How busy an agent is, from 0 to 1, by how recently its work moved.
    pub fn energy(&self, agent: &str, clock: f64) -> f32 {
        self.signs.get(agent).map_or(0.3, |(_, at)| {
            0.3 + 0.6 * (-(clock - at).max(0.) / FALL).exp() as f32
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
}
