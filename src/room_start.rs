//! What a team needs before work can start. The room refuses with these words,
//! and the window says them beforehand, next to the way to fix it.
use super::*;

/// Why finished work waits.
pub(super) const UNCHECKED: &str = "No teammate from another provider is available to check this work. Add or resume one, then retry.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Missing {
    /// Nobody is on the team.
    Teammate,
    /// Everyone on the team is stopped.
    Awake,
    /// Outside the project folder one provider's work is checked by another.
    Checker,
    /// Peer review asks for a teammate from another provider.
    Reviewer,
}
impl Missing {
    const ALL: [Self; 4] = [Self::Teammate, Self::Awake, Self::Checker, Self::Reviewer];

    /// What a refusal says is missing, if it is one of these.
    pub(crate) fn said(refusal: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| refusal.contains(m.words()))
    }
    pub(crate) fn words(self) -> &'static str {
        match self {
            Self::Teammate => "Nobody is on the team yet. Add a teammate first.",
            Self::Awake => "Everyone on the team is stopped. Resume a teammate first.",
            Self::Checker => {
                "Without a project folder, a teammate from another provider has to check the work, and none is available. Use a linked folder, or add or resume a teammate from another provider."
            }
            Self::Reviewer => {
                "Peer review needs a teammate from another provider, and none is available. Add or resume one, or start without peer review."
            }
        }
    }
}

/// How a goal is worked on: in the project folder, as one answer, or handed on
/// by its lead and checked by another provider.
pub(crate) fn goal_phase(in_folder: bool, turns: i64) -> &'static str {
    match turns {
        _ if in_folder => "project",
        1 | 2 => "answer",
        _ => "delegate",
    }
}

/// What keeps the whole team from working.
pub(crate) fn team(agents: &V) -> Option<Missing> {
    let agents = agents.as_object().filter(|team| !team.is_empty());
    match agents {
        None => Some(Missing::Teammate),
        Some(team) if team.values().all(|m| m["paused"] == true) => Some(Missing::Awake),
        Some(_) => None,
    }
}
/// What keeps `who` from this kind of work.
pub(crate) fn work(agents: &V, who: &str, phase: &str, verify: bool) -> Option<Missing> {
    team(agents).or_else(|| {
        let needs = match phase {
            "delegate" => Missing::Checker,
            "project" if verify => Missing::Reviewer,
            _ => return None,
        };
        alone(agents, who).then_some(needs)
    })
}
/// Whether nobody from another provider can check this teammate's work.
pub(crate) fn alone(agents: &V, who: &str) -> bool {
    let provider = &agents[who]["engine"];
    let mut team = agents.as_object().into_iter().flat_map(|a| a.values());
    !team.any(|m| m["paused"] != true && m["engine"] != *provider)
}
/// Whether resuming someone brings back a provider that nobody else works with.
pub(crate) fn asleep(agents: &V) -> bool {
    let team = || agents.as_object().into_iter().flat_map(|a| a.values());
    let awake = |provider: &V| team().any(|m| m["paused"] != true && m["engine"] == *provider);
    team().any(|m| m["paused"] == true && !awake(&m["engine"]))
}

pub(super) fn check(missing: Option<Missing>) -> Result<()> {
    match missing {
        Some(missing) => bail!(missing.words()),
        None => Ok(()),
    }
}
/// Refuses someone who cannot take work now, and says why.
pub(super) fn available(c: &V, who: &str) -> Result<()> {
    check(team(&c["agents"]))?;
    ensure!(!who.is_empty(), "Choose a teammate for this work first");
    ensure!(members::member(c, who), "@{who} is not on the team");
    ensure!(enabled(c, who), "@{who} is stopped. Resume them first.");
    Ok(())
}

/// A card marked ready is handed on and checked by two providers. Without a
/// second one its owner works on it in the project folder instead.
pub(super) fn work_alone(db: &Connection, c: &V, cmd: &mut V, folder: &str) -> Result<()> {
    let id = text(cmd, "task_id");
    if folder.is_empty()
        || cmd["next_action_state"] != "ready"
        || cmd["direct"] == true
        || cmd["folder"].is_string()
        || files::load(db, id)?.is_some()
    {
        return Ok(());
    }
    let owner = match cmd["owner"].as_str() {
        Some(owner) => owner.to_owned(),
        None => db
            .query_row("SELECT owner FROM work WHERE id=?1", [id], |r| r.get(0))
            .optional()?
            .unwrap_or_default(),
    };
    if members::member(c, &owner) && alone(&c["agents"], &owner) {
        cmd["folder"] = json!(folder);
    }
    Ok(())
}
