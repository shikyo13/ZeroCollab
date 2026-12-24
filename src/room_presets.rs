//! Team presets: teams kept under a name for the whole app. A project takes a
//! copy, so a preset and the projects made from it never change each other.
use super::*;
use members::Leaver;

/// They are kept beside the projects, so they can be read while none is open.
pub(super) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS team_presets(
    id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE, team TEXT NOT NULL) WITHOUT ROWID;";
/// Gives the open project the team of a preset.
pub(crate) const USE: &str = "preset_use";

/// What a preset keeps of a teammate. Approved skills and the choice of the
/// CLI environment account are not among it.
pub(crate) const KEPT: [&str; 5] = ["engine", "model", "effort", "role", "port"];

/// How a teammate is set up, as a preset keeps it. What was not chosen is left
/// out, so two setups are equal when they work the same. Whether someone is
/// stopped is kept beside it, because it only counts for those who join.
pub(crate) fn setup(member: &V) -> V {
    KEPT.iter()
        .map(|key| (*key, &member[*key]))
        .filter(|(_, value)| !value.is_null() && **value != "")
        .map(|(key, value)| (key.to_owned(), value.clone()))
        .collect::<serde_json::Map<_, _>>()
        .into()
}
/// Who is not on the preset's team, and leaves when a project takes it over.
pub(crate) fn leavers(agents: &V, preset: &V) -> Vec<String> {
    let team = agents.as_object().into_iter().flat_map(|all| all.keys());
    team.filter(|who| preset["agents"].get(who.as_str()).is_none())
        .cloned()
        .collect()
}

/// A robot and its finish, as the window numbers them.
pub(super) fn look(value: &V) -> Result<V> {
    let numbers = value.as_array().filter(|v| v.len() == 2);
    ensure!(
        numbers.is_some_and(|v| v.iter().all(|n| n.as_u64().is_some_and(|n| n < 256))),
        "Choose a robot and a finish"
    );
    Ok(value.clone())
}

/// The team as it is now. `looks` are the ones the window shows, because it
/// alone knows those that were chosen for every project at once.
fn capture(c: &V, looks: &V) -> Result<V> {
    let team = c["agents"].as_object().context("Missing team")?;
    ensure!(!team.is_empty(), start::Missing::Teammate.words());
    let mut kept = json!({"agents":{},"lead":c["lead"],"backup":c["backup"],"looks":{}});
    for (who, member) in team {
        kept["agents"][who] = setup(member);
        if member["paused"] == true {
            kept["agents"][who]["paused"] = json!(true);
        }
        let shown = [looks, &c["looks"]]
            .into_iter()
            .find_map(|all| all.get(who));
        if let Some(shown) = shown {
            kept["looks"][who] = look(shown)?;
        }
    }
    Ok(kept)
}

/// Sets everyone up as the preset has them. Someone who was on the team before
/// keeps what a preset leaves out, and stays stopped or active as they were.
pub(super) fn seat(c: &mut V, preset: &V) -> Result<()> {
    for (who, setup) in preset["agents"].as_object().context("Missing team")? {
        providers::profile_model(setup).with_context(|| format!("@{who} cannot be set up"))?;
        let engine = text(setup, "engine");
        let known = c["agents"].get(who).filter(|m| m.is_object()).cloned();
        let mut member = known.unwrap_or_else(|| {
            let mut new = profile(engine);
            new["paused"] = json!(setup["paused"] == true);
            new
        });
        if member["engine"] != engine {
            // The account belongs to the provider it was chosen for.
            member["env_account"] = json!(false);
        }
        for key in KEPT {
            member[key] = setup[key].clone();
        }
        member["role"] = json!(text(setup, "role"));
        c["agents"][who] = member;
    }
    for role in ["lead", "backup"] {
        c[role] = json!(text(preset, role));
    }
    for (who, look) in preset["looks"].as_object().into_iter().flatten() {
        c["looks"][who] = look.clone();
    }
    Ok(())
}

/// Makes the team of a project equal to the preset. Everyone in `leaving` is
/// removed as if one by one, and when one of them cannot go, nothing changes.
pub(super) fn apply(db: &Connection, c: &mut V, preset: &V, leaving: &[Leaver]) -> Result<()> {
    let known = leavers(&c["agents"], preset);
    ensure!(
        known.iter().eq(leaving.iter().map(|l| &l.who)),
        "The team or the preset has changed. Look at who leaves and confirm again."
    );
    members::may_leave(db, c, leaving)?;
    let mut said = vec![format!("The team is now {}.", text(preset, "name"))];
    let (mut joined, mut changed) = (Vec::new(), Vec::new());
    for (who, new) in preset["agents"].as_object().context("Missing team")? {
        match c["agents"].get(who) {
            None => joined.push(format!("@{who}")),
            Some(old) if setup(old) != setup(new) => {
                scheduler::pin_existing(db, c, who)?;
                changed.push(format!("@{who}"));
            }
            Some(_) => {}
        }
    }
    for (word, names) in [("Added", joined), ("Changed", changed)] {
        if !names.is_empty() {
            said.push(format!("{word} {}.", names.join(", ")));
        }
    }
    seat(c, preset)?;
    activity(db, "", "user", USE, &said.join(" "))?;
    members::dismiss(db, c, leaving)?;
    members::rest_checkins(db, c, "The new team has no lead at work.")
}

/// Most characters in the name of a preset.
pub(crate) const LONGEST: usize = 60;
/// Refuses a name that another preset has, however it is written.
fn free_name(catalog: &Connection, name: &str, id: &str) -> Result<()> {
    ensure!(!name.is_empty(), "Give the preset a name");
    ensure!(
        name.chars().count() <= LONGEST,
        "Use at most {LONGEST} characters for the name"
    );
    let mut q = catalog.prepare("SELECT name FROM team_presets WHERE id<>?1")?;
    for other in q.query_map([id], |r| r.get::<_, String>(0))? {
        let other = other?;
        ensure!(
            other.to_lowercase() != name.to_lowercase(),
            "Another preset is called {other}"
        );
    }
    Ok(())
}
/// One preset with its whole team.
pub(super) fn find(catalog: &Connection, id: &str) -> Result<V> {
    let found: Option<(String, String)> = catalog
        .query_row(
            "SELECT name,team FROM team_presets WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (name, team) = found.context("This preset no longer exists")?;
    let mut preset: V = serde_json::from_str(&team)?;
    preset["id"] = json!(id);
    preset["name"] = json!(name);
    Ok(preset)
}

impl Room {
    /// Every preset with its whole team, by name.
    pub(super) fn presets(&self) -> Result<Vec<V>> {
        view::rows(
            &self.catalog.db,
            "SELECT json_set(team,'$.id',id,'$.name',name) FROM team_presets ORDER BY name COLLATE NOCASE",
        )
    }
    /// Keeps, renames, changes or deletes a preset. No project notices.
    pub(super) fn keep_preset(&mut self, op: &str, b: &V) -> Result<()> {
        let (id, name) = (text(b, "id"), text(b, "name").trim());
        let team = match op {
            "preset_save" | "preset_change" => {
                capture(&config(&self.data.db)?, &b["looks"])?.to_string()
            }
            _ => String::new(),
        };
        let tx = self
            .catalog
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let done = match op {
            "preset_save" => {
                free_name(&tx, name, "")?;
                tx.execute(
                    "INSERT INTO team_presets VALUES(?1,?2,?3)",
                    params![nonce()?, name, team],
                )?
            }
            "preset_rename" => {
                free_name(&tx, name, id)?;
                tx.execute(
                    "UPDATE team_presets SET name=?2 WHERE id=?1",
                    params![id, name],
                )?
            }
            "preset_change" => tx.execute(
                "UPDATE team_presets SET team=?2 WHERE id=?1",
                params![id, team],
            )?,
            "preset_delete" => tx.execute("DELETE FROM team_presets WHERE id=?1", [id])?,
            _ => bail!("Unknown preset action"),
        };
        ensure!(done == 1, "This preset no longer exists");
        tx.commit()?;
        Ok(())
    }
}
