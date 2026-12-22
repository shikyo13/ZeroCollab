//! How a turn is going: how long it has run, what it did and when, and how
//! long since it last did anything. Every figure comes from recorded steps.
use super::{board_view::activity_words, *};
use egui::{FontId, Painter, Rect, StrokeKind, pos2, vec2};

/// The rows of the timeline.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Read,
    Search,
    Edit,
    Run,
    Test,
    Other,
}
impl Step {
    pub const ALL: [Step; 6] = [
        Step::Read,
        Step::Search,
        Step::Edit,
        Step::Run,
        Step::Test,
        Step::Other,
    ];
    fn of(label: &str) -> Self {
        match activity_words(label, "") {
            "Reading files" => Step::Read,
            "Searching" | "Researching online" => Step::Search,
            "Editing files" => Step::Edit,
            "Running a command" => Step::Run,
            "Running tests" => Step::Test,
            _ => Step::Other,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Step::Read => "Read",
            Step::Search => "Search",
            Step::Edit => "Edit",
            Step::Run => "Run",
            Step::Test => "Test",
            Step::Other => "Other",
        }
    }
}
/// The turn an agent is in, or the last one it finished. Times are seconds
/// since 1970.
pub struct Pace {
    running: bool,
    from: f64,
    to: f64,
    now: f64,
    last: Option<f64>,
    count: usize,
    steps: Vec<(f64, Step)>,
}
/// A running turn without a step for this long is worth a look, seconds.
const QUIET: f64 = 180.;
/// Shortest stretch of time a timeline covers, seconds.
const LEAST: f64 = 60.;

pub fn unix_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0., |d| d.as_secs_f64())
}
/// A length of time in at most two units.
pub fn span(seconds: f64) -> String {
    let s = seconds.max(0.) as u64;
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m {:02}s", s / 60, s % 60),
        _ => format!("{}h {:02}m", s / 3600, s / 60 % 60),
    }
}
/// How long ago, in one unit.
pub fn ago(seconds: f64) -> String {
    let s = seconds.max(0.) as u64;
    match s {
        0..60 => format!("{s}s ago"),
        60..3600 => format!("{}m ago", s / 60),
        3600..86400 => format!("{}h ago", s / 3600),
        _ => format!("{}d ago", s / 86400),
    }
}
impl Pace {
    /// How long the turn has run, or took.
    pub fn length(&self) -> String {
        span(self.to - self.from)
    }
    /// A running turn that has done nothing for a while.
    pub fn quiet(&self) -> bool {
        self.running && self.now - self.last.unwrap_or(self.from) > QUIET
    }
    /// Three figures with what each one counts.
    pub fn facts(&self) -> [(&'static str, String); 3] {
        let ago = |t: f64| ago(self.now - t);
        [
            (
                if self.running {
                    "This turn"
                } else {
                    "Last turn"
                },
                self.length(),
            ),
            ("Steps", self.count.to_string()),
            if self.running {
                ("Last step", self.last.map_or("None yet".into(), ago))
            } else {
                ("Finished", ago(self.to))
            },
        ]
    }
    /// The figures on one line.
    pub fn line(&self) -> String {
        let steps = if self.count == 1 { "step" } else { "steps" };
        let [(turn, length), (_, count), (end, when)] = self.facts();
        format!(
            "{turn} {length}, {count} {steps}. {end} {}.",
            when.to_lowercase()
        )
    }
}
impl Studio {
    pub(super) fn pace(&self, agent: &str) -> Option<Pace> {
        let now = unix_now();
        let run = items(&self.runtime, "runs")
            .iter()
            .find(|r| r["agent"] == agent);
        let last = || {
            items(&self.admin.value, "receipts")
                .iter()
                .find(|r| r["actor"] == agent)
        };
        let (key, from, to) = match run {
            Some(run) => (&run["id"], run["started"].as_f64()?, now),
            None => {
                let turn = last()?;
                let end = turn["time"].as_f64()?;
                let took = turn["reply"]["ms"].as_f64().unwrap_or_default() / 1000.;
                (&turn["run"], end - took, end)
            }
        };
        let steps: Vec<(f64, Step)> = self
            .live
            .tools
            .iter()
            .filter(|e| e["agent"] == agent && (e["run"].is_null() || e["run"] == *key))
            .filter_map(|e| Some((e["time"].as_f64()?, Step::of(field(e, "label")))))
            .filter(|(t, _)| (from..=to).contains(t))
            .collect();
        Some(Pace {
            running: run.is_some(),
            from,
            to: to.max(from),
            now,
            last: run
                .and_then(|r| r["step_at"].as_f64())
                .or_else(|| steps.iter().map(|s| s.0).reduce(f64::max)),
            count: run
                .and_then(|r| r["steps"].as_u64())
                .map_or(steps.len(), |n| n as usize),
            steps,
        })
    }
}

/// Colours and type of a timeline.
pub struct Chart {
    pub ink: C,
    pub dim: C,
    pub grid: C,
    pub mark: C,
    pub font: FontId,
}
/// Room for the row names, and for the times under the rows.
const NAMES: f32 = 48.;
const TIMES: f32 = 16.;
/// Least height of a row.
const ROW: f32 = 11.;
/// Distances between time marks, seconds.
const TICKS: [f64; 9] = [15., 30., 60., 120., 300., 600., 1800., 3600., 14400.];
/// A time on the axis: "45s", "1:30", "2m" or "1h 30".
fn axis_time(s: u64) -> String {
    match (s / 3600, s / 60 % 60, s % 60) {
        (0, 0, s) => format!("{s}s"),
        (0, m, 0) => format!("{m}m"),
        (0, m, s) => format!("{m}:{s:02}"),
        (h, 0, _) => format!("{h}h"),
        (h, m, _) => format!("{h}h {m:02}"),
    }
}
/// Each step of a turn as a mark in the row of its kind, along a time axis.
/// Rows for kinds the turn has not used are left out when space is short.
pub fn timeline(g: &Painter, r: Rect, pace: &Pace, look: &Chart) {
    let room = ((r.height() - TIMES) / ROW).max(1.) as usize;
    let used = |s: &Step| pace.steps.iter().any(|x| x.1 == *s);
    let mut rows: Vec<Step> = Step::ALL.to_vec();
    if rows.len() > room {
        rows.retain(used);
        rows.truncate(room);
    }
    if rows.is_empty() {
        rows.push(Step::Read);
    }
    let plot = Rect::from_min_max(r.min + vec2(NAMES, 0.), r.max - vec2(4., TIMES));
    let length = (pace.to - pace.from).max(LEAST);
    let from = pace.to - length;
    let x = |t: f64| plot.left() + ((t - from) / length) as f32 * plot.width();
    let most = (plot.width() / 46.).max(1.) as f64;
    let every = TICKS
        .into_iter()
        .find(|t| length / t <= most)
        .unwrap_or(length);
    let y = plot.bottom() + TIMES / 2. + 1.;
    let end = if pace.running { "now" } else { "end" };
    design::right(g, plot.right(), y, end, look.font.clone(), look.dim);
    let mut back = every;
    while back <= length {
        let at = x(pace.to - back);
        g.vline(at, plot.y_range(), (1., look.grid));
        design::center(
            g,
            at.max(plot.left() + 10.),
            y,
            axis_time(back as u64),
            look.font.clone(),
            look.dim,
        );
        back += every;
    }
    let tall = plot.height() / rows.len() as f32;
    for (i, kind) in rows.iter().enumerate() {
        let mid = plot.top() + (i as f32 + 0.5) * tall;
        let c = if used(kind) { look.ink } else { look.dim };
        design::label(g, r.left(), mid, kind.name(), look.font.clone(), c);
        g.hline(plot.x_range(), mid, (1., look.grid));
        for (t, _) in pace.steps.iter().filter(|s| s.1 == *kind) {
            let at = Rect::from_center_size(pos2(x(*t), mid), vec2(3.5, (tall * 0.68).min(15.)));
            g.rect_filled(at, 1., look.mark);
        }
    }
    g.rect_stroke(plot, 0., (1., look.grid), StrokeKind::Inside);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_is_measured_from_its_recorded_steps() {
        let mut app = Studio::new(Source::Room {
            path: Default::default(),
            create: false,
        });
        let now = unix_now();
        app.runtime = json!({"runs":[
            {"id":"r","agent":"codex","started":now-400.,"steps":9,"step_at":now-200.}
        ]});
        for (ago, label, run) in [
            (390., "Read", "r"),
            (200., "Bash", "r"),
            (300., "Read", "old"),
        ] {
            app.live
                .notice(json!({"agent":"codex","label":label,"run":run,"time":now-ago}));
        }
        let pace = app.pace("codex").unwrap();
        assert_eq!(pace.steps.len(), 2, "Steps of another turn stay out");
        assert_eq!(pace.facts()[1].1, "9");
        assert!(pace.quiet());
        assert!(app.pace("opus").is_none());
        assert_eq!(span(372.), "6m 12s");
    }
}
