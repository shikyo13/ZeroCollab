//! Who leads a project's team, and taking a teammate out of it. Nothing keeps
//! waiting for someone who is gone, their finished work and words stay under
//! their name, and their work folder is never touched.
use super::*;

/// History entries about someone who left. A card's next worker reads the last one.
pub(crate) const LEFT: &str = "remove_member";

pub(super) fn member(c: &V, who: &str) -> bool {
    on_team(&c["agents"], who)
}
fn on_team(agents: &V, who: &str) -> bool {
    agents.get(who).is_some_and(V::is_object)
}

/// Who leads a team: the chosen lead, then the backup, then the first member.
/// Someone who is stopped only leads when nobody else is left.
pub(crate) fn heir<'a>(agents: &'a V, lead: &'a str, backup: &'a str) -> Option<&'a str> {
    let order = move || {
        let everyone = agents.as_object().into_iter().flat_map(|o| o.keys());
        [lead, backup]
            .into_iter()
            .chain(everyone.map(String::as_str))
            .filter(move |who| on_team(agents, who))
    };
    order()
        .find(|who| agents[*who]["paused"] == false)
        .or_else(|| order().next())
}
pub(super) fn leader(c: &V) -> Option<String> {
    heir(&c["agents"], text(c, "lead"), text(c, "backup")).map(str::to_owned)
}
/// Names the lead of a team that had none, so that the next one to join does
/// not take over. `wished` holds the lead and backup to prefer.
pub(super) fn first_lead(c: &mut V, wished: &V) {
    for role in ["lead", "backup"] {
        let who = Some(text(wished, role)).filter(|who| member(c, who));
        c[role] = json!(who.unwrap_or_default());
    }
    if text(c, "lead").is_empty() {
        c["lead"] = json!(leader(c).unwrap_or_default());
    }
    if c["backup"] == c["lead"] {
        c["backup"] = json!("");
    }
}

/// What a work folder holds that the project does not have yet, in words.
pub(crate) fn unfinished(folder: &V) -> String {
    let count = |key: &str, one: &str, many: &str| match folder[key].as_u64().unwrap_or_default() {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {many}")),
    };
    [
        count("uncommitted", "uncommitted change", "uncommitted changes"),
        count(
            "unmerged",
            "commit that is not in the project's branch",
            "commits that are not in the project's branch",
        ),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" and ")
}

/// The teammate's own checkouts of this project's repositories.
pub(super) fn folders(db: &Connection, who: &str) -> Result<Vec<V>> {
    let c = config(db)?;
    let linked = c["folders_by_id"].as_object().into_iter().flatten();
    let roots: BTreeSet<&str> = std::iter::once(text(&c, "worktree_root"))
        .chain(linked.map(|(_, folder)| text(folder, "path")))
        .filter(|root| !root.is_empty())
        .collect();
    let mut found = Vec::new();
    for root in roots {
        let mut folder = files::checkout_plan(db, root, who)?;
        if !Path::new(text(&folder, "path")).is_dir() {
            continue;
        }
        if let Err(e) = files::survey(&mut folder) {
            folder["problem"] = json!(format!("{e:#}"));
        }
        found.push(folder);
    }
    Ok(found)
}
/// Where the work stays, for history and for whoever takes over.
fn whereabouts(folders: &[V]) -> String {
    folders
        .iter()
        .map(|folder| {
            let holds = match unfinished(folder) {
                holds if holds.is_empty() => String::new(),
                holds => format!(", with {holds}"),
            };
            format!(
                " Its work folder stays at {} on branch {}{holds}.",
                text(folder, "path"),
                text(folder, "branch")
            )
        })
        .collect()
}

fn working(db: &Connection, who: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM jobs WHERE state='running' AND actor=?1)",
        [who],
        |r| r.get(0),
    )?)
}
/// The open team decision a teammate takes part in.
fn decision(db: &Connection, who: &str) -> Result<V> {
    Ok(db
        .query_row(
            "SELECT c.id,c.title FROM panels p JOIN channels c ON c.id=p.channel, json_each(p.roster) m
             WHERE p.closed=0 AND m.value=?1 LIMIT 1",
            [who],
            |r| Ok(json!({"chat":r.get::<_, String>(0)?,"title":r.get::<_, String>(1)?})),
        )
        .optional()?
        .unwrap_or_default())
}
/// The review, follow-up or team proposal that a turn only exists to answer.
macro_rules! request {
    () => {
        "coalesce(json_extract(info,'$.record'),json_extract(info,'$.team_proposal'))"
    };
}
/// Cards on the board that a teammate still has to finish. Questions from chat
/// and positions in a decision keep their name, and the card of a request or a
/// message ends with it.
const OPEN_CARDS: &str = concat!(
    "FROM work w WHERE w.owner=?1 AND w.status!='done'
    AND NOT EXISTS(SELECT 1 FROM jobs WHERE task=w.id AND ",
    request!(),
    " IS NOT NULL)
    AND NOT EXISTS(SELECT 1 FROM deleted_cards d WHERE d.task=w.id)
    AND NOT EXISTS(SELECT 1 FROM between_teammates m WHERE m.task=w.id)
    AND NOT EXISTS(SELECT 1 FROM chat_dispatch q WHERE q.task=w.id)
    AND NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=w.id)"
);

/// What the window has to know and say before a teammate is removed.
pub(super) fn facts(db: &Connection, who: &str) -> Result<V> {
    let c = config(db)?;
    ops::agents(&c, who)?;
    let count = |sql: &str| db.query_row(sql, [who], |r| r.get::<_, i64>(0));
    let goal = c["goal"]["owner"] == who && unfinished_goal(&c);
    let cards = count(&format!(
        "SELECT count(*) {OPEN_CARDS} AND w.id!=coalesce((SELECT json_extract(value,'$.goal.id') FROM options WHERE id=1),'')"
    ))?;
    let questions = count(
        "SELECT count(*) FROM jobs j JOIN chat_dispatch q ON q.task=j.task WHERE j.actor=?1",
    )?;
    let requests =
        count("SELECT count(*) FROM records WHERE recipient=?1 AND state='open'")?;
    Ok(json!({"agent":who,"working":working(db, who)?,"decision":decision(db, who)?,"goal":goal,
        "cards":cards,"questions":questions,"requests":requests,"folders":folders(db, who)?}))
}

/// Someone who is about to leave, and their work folders. Git may take a moment
/// to look at those, so it is asked before the project is locked.
pub(super) struct Leaver {
    pub who: String,
    folders: Vec<V>,
}
impl Leaver {
    pub fn find(db: &Connection, who: &str) -> Result<Self> {
        let folders = folders(db, who)?;
        let who = who.to_owned();
        Ok(Self { who, folders })
    }
}

/// Removes one teammate. `b` names who takes over as lead or backup.
pub(super) fn remove(db: &Connection, c: &mut V, leaver: &Leaver, b: &V) -> Result<()> {
    let leaving = std::slice::from_ref(leaver);
    may_leave(db, c, leaving)?;
    succeed(c, &leaver.who, b)?;
    dismiss(db, c, leaving)?;
    rest_checkins(db, c, &format!("@{} left the team.", leaver.who))
}
/// Refuses when one of them cannot be removed now, and says why.
pub(super) fn may_leave(db: &Connection, c: &V, leaving: &[Leaver]) -> Result<()> {
    for Leaver { who, .. } in leaving {
        ops::agents(c, who)?;
        ensure!(!working(db, who)?, "@{who} is working. Stop it first.");
        let open = decision(db, who)?;
        ensure!(
            open.is_null(),
            "@{who} takes part in the open team decision in {}. End it first.",
            text(&open, "title")
        );
    }
    Ok(())
}
/// Takes them off the team together, so nothing passes from one who leaves to
/// another. They [`may_leave`], and the lead and backup are chosen already.
pub(super) fn dismiss(db: &Connection, c: &mut V, leaving: &[Leaver]) -> Result<()> {
    let team = c["agents"].as_object_mut().context("Missing team")?;
    for leaver in leaving {
        team.remove(&leaver.who);
    }
    for leaver in leaving {
        part(db, c, leaver)?;
    }
    Ok(())
}
/// Settles everything that waits for someone who has just left.
fn part(db: &Connection, c: &mut V, leaver: &Leaver) -> Result<()> {
    let who = leaver.who.as_str();
    let work = whereabouts(&leaver.folders);
    let note = format!("@{who} was removed from the team.{work}");
    // The note on a card comes last, because its next worker reads the last one.
    close_requests(db, who)?;
    if c["goal"]["owner"] == who && unfinished_goal(c) {
        give_goal(db, c, who, &note)?;
    }
    pass_turns(db, c, who, &note)?;
    unassign(db, c, who, &note)?;
    db.execute(
        "UPDATE jobs SET info=json_remove(info,'$.routes.\"'||?1||'\"',iif(json_extract(info,'$.reviewer')=?1,'$.reviewer','$.none'))",
        [who],
    )?;
    mend_undo(c, who, &note)?;
    activity(db, "", "user", LEFT, &note)?;
    Ok(())
}

/// Fills the places of a teammate who leaves in the same step, so the project
/// never names a lead who is gone.
fn succeed(c: &mut V, who: &str, b: &V) -> Result<()> {
    for role in ["lead", "backup"] {
        let next = match b[role].as_str() {
            Some(next) => next,
            None => {
                ensure!(text(c, role) != who, "Choose a new {role} for @{who} first");
                continue;
            }
        };
        ensure!(
            next.is_empty() || next != who && member(c, next),
            "Choose a {role} from the team"
        );
        c[role] = json!(next);
    }
    if !text(c, "lead").is_empty() && c["lead"] == c["backup"] {
        ensure!(b["backup"].is_null(), "Choose different responders");
        c["backup"] = json!("");
    }
    Ok(())
}
/// Check-ins need a chosen lead or backup who is at work. Without one they
/// stop, and `why` says what changed.
pub(super) fn rest_checkins(db: &Connection, c: &mut V, why: &str) -> Result<()> {
    let called = [text(c, "lead"), text(c, "backup")];
    if c["audit"]["enabled"] == true && !called.iter().any(|k| enabled(c, k)) {
        let generation = c["audit"]["generation"].as_i64().unwrap_or_default() + 1;
        c["audit"]["enabled"] = json!(false);
        c["audit"]["generation"] = json!(generation);
        c["audit"]["disabled_reason"] =
            json!(format!("{why} Choose a lead to turn check-ins on again."));
        activity(db, "", "room", "checkins", "Check-ins stopped, no lead is chosen")?;
    }
    Ok(())
}

/// A turn that waits or is held. The room keeps at most one for each card.
struct Turn {
    task: String,
    run: String,
    phase: String,
    actor: String,
    state: String,
    due: i64,
    info: V,
}
impl Turn {
    /// Gives the turn to someone else, who hears what happened before them.
    fn hand_to(&mut self, c: &V, to: &str, phase: &str, note: &str) {
        let stopped =
            self.info["reason"] == scheduler::STOPPED && self.info["manual_pause"] != 1;
        if self.state == "interrupted" && stopped {
            self.state = "queued".into();
        }
        if self.state == "queued" {
            self.info["reason"] = json!(format!("Taken over from @{}", self.actor));
        }
        let before = text(&self.info, "recovery");
        self.info["recovery"] = json!(if before.is_empty() {
            format!("{note} You continue this assignment.")
        } else {
            format!("{note} You continue this assignment. From its last turn: {before}")
        });
        for key in ["model", "check"] {
            self.info[key] = V::Null;
        }
        // Failed attempts and the wait after them belong to whoever had them.
        if self.info["failures"].as_u64().is_some_and(|n| n != 0) {
            self.info["failures"] = json!(0);
            self.due = 0;
        }
        if member(c, to) {
            scheduler::pin_route(&mut self.info, c, to);
        }
        self.phase = phase.into();
        self.actor = to.into();
    }
    /// Gives it back to a lead, who decides anew who does the work.
    fn offer_to(&mut self, c: &V, lead: &str, note: &str) {
        let phase = match self.phase.as_str() {
            same @ ("project" | "answer") => same.to_owned(),
            _ => "delegate".into(),
        };
        self.hand_to(c, lead, &phase, note);
        self.info["lead"] = json!(lead);
        for key in ["worker", "assignment", "reviewer"] {
            self.info[key] = V::Null;
        }
    }
    fn save(&self, db: &Connection) -> Result<()> {
        db.execute(
            "UPDATE jobs SET phase=?2,actor=?3,state=?4,token='',due=iif(?4='queued',max(?5,unixepoch()),?5),info=?6 WHERE task=?1",
            params![self.task, self.phase, self.actor, self.state, self.due, self.info.to_string()],
        )?;
        if self.state == "queued" {
            db.execute(
                "UPDATE work SET status='open' WHERE id=?1 AND status='blocked'",
                [&self.task],
            )?;
        }
        Ok(())
    }
}
/// The turns of one teammate, or the turn of one card.
fn turns(db: &Connection, column: &str, key: &str) -> Result<Vec<Turn>> {
    let mut q = db.prepare_cached(&format!(
        "SELECT task,id,phase,actor,state,due,info FROM jobs WHERE {column}=?1 AND state!='running'"
    ))?;
    let mut rows = q.query([key])?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        found.push(Turn {
            task: r.get(0)?,
            run: r.get(1)?,
            phase: r.get(2)?,
            actor: r.get(3)?,
            state: r.get(4)?,
            due: r.get(5)?,
            info: serde_json::from_str(r.get_ref(6)?.as_str()?)?,
        });
    }
    Ok(found)
}

fn unfinished_goal(c: &V) -> bool {
    c["goal"]["id"].is_string() && !matches!(text(&c["goal"], "status"), "complete" | "withdrawn")
}
/// Hands the current goal to whoever leads the team now. With nobody left it
/// waits, paused, and says why.
fn give_goal(db: &Connection, c: &mut V, from: &str, note: &str) -> Result<()> {
    let id = text(&c["goal"], "id").to_owned();
    let next = leader(c).unwrap_or_default();
    c["goal"]["owner"] = json!(next);
    db.execute(
        "UPDATE work SET owner=?2 WHERE id=?1 AND owner=?3",
        params![id, next, from],
    )?;
    for mut turn in turns(db, "task", &id)? {
        if turn.actor != from {
            continue;
        }
        if next.is_empty() {
            turn.state = "goal_pause".into();
            turn.actor.clear();
            turn.info["reason"] = json!("Nobody is left on the team");
        } else {
            turn.offer_to(c, &next, note);
        }
        turn.save(db)?;
    }
    let outcome = if next.is_empty() {
        if c["goal"]["status"] != "review" {
            c["goal"]["status"] = json!("paused");
            c["goal"]["evidence"] = json!("Paused because nobody is left on the team.");
        }
        "Nobody is left to lead this goal.".to_owned()
    } else {
        format!("@{next} leads this goal now.")
    };
    activity(db, &id, "user", LEFT, &format!("{note} {outcome}"))?;
    Ok(())
}
/// A goal without a leader gets the current lead before it goes on.
pub(super) fn settle_goal(db: &Connection, c: &mut V) -> Result<()> {
    let owner = text(&c["goal"], "owner").to_owned();
    if member(c, &owner) {
        return Ok(());
    }
    ensure!(leader(c).is_some(), start::Missing::Teammate.words());
    give_goal(db, c, &owner, "This goal had no lead.")
}

/// Turns on other people's cards go on with someone else. What belongs to the
/// teammate's own cards ends with [`unassign`].
fn pass_turns(db: &Connection, c: &mut V, who: &str, note: &str) -> Result<()> {
    for mut turn in turns(db, "actor", who)? {
        let goal = c["goal"]["id"] == turn.task;
        if let Some(channel) = question(db, &turn.task)? {
            end_turn(db, &turn.task)?;
            if !channel.is_empty() {
                let gone =
                    format!("@{who} was removed from the team before answering this question.");
                post(db, &channel, "room", &gone, &turn.task, "note")?;
            }
            continue;
        }
        if turn.phase == "review"
            && let Some(next) = scheduler::next_reviewer(db, c, &turn.run, &turn.info)?
        {
            turn.hand_to(c, &next, "review", note);
            turn.info["reviewer"] = json!(next);
            turn.save(db)?;
            let body = format!("{note} @{next} reviews this now.");
            activity(db, &turn.task, "user", LEFT, &body)?;
            continue;
        }
        if !goal && !matches!(turn.phase.as_str(), "review" | "deliver") {
            continue;
        }
        db.execute("DELETE FROM handoff WHERE task=?1", [&turn.task])?;
        let goal_lead = if goal { text(&c["goal"], "owner") } else { "" };
        let lead = [text(&turn.info, "lead"), goal_lead]
            .into_iter()
            .find(|k| member(c, k))
            .map(str::to_owned);
        let outcome = if let Some(lead) = lead {
            turn.offer_to(c, &lead, note);
            turn.save(db)?;
            db.execute(
                "UPDATE work SET owner=?2 WHERE id=?1",
                params![turn.task, lead],
            )?;
            format!("@{lead} decides who takes it over.")
        } else {
            end_turn(db, &turn.task)?;
            "Its turn here ended.".into()
        };
        activity(db, &turn.task, "user", LEFT, &format!("{note} {outcome}"))?;
    }
    // An offer nobody can accept would hold up the owner's own turn.
    let mut q = db.prepare("SELECT task FROM handoff WHERE recipient=?1")?;
    let offers = q
        .query_map([who], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for task in offers {
        db.execute("DELETE FROM handoff WHERE task=?1", [&task])?;
        let body = format!("{note} The card stays with its owner.");
        activity(db, &task, "user", LEFT, &body)?;
    }
    Ok(())
}
/// Takes a card's turn away and leaves the card open.
pub(super) fn end_turn(db: &Connection, task: &str) -> Result<()> {
    db.execute("DELETE FROM jobs WHERE task=?1", [task])?;
    db.execute(
        "UPDATE work SET status='open' WHERE id=?1 AND status IN ('working','blocked')",
        [task],
    )?;
    Ok(())
}
/// The chat a question came from, when the card stands for one. Empty when that
/// chat is closed.
fn question(db: &Connection, task: &str) -> Result<Option<String>> {
    Ok(db
        .query_row(
            "SELECT iif(c.closed,'',c.id) FROM chat_dispatch q JOIN chat_turns t ON t.task=q.task
             JOIN channels c ON c.id=t.channel WHERE q.task=?1",
            [task],
            |r| r.get(0),
        )
        .optional()?)
}

/// Open cards lose their owner and wait for a new one. A review someone else
/// has started on them goes on.
fn unassign(db: &Connection, c: &V, who: &str, note: &str) -> Result<()> {
    let mut q = db.prepare(&format!("SELECT w.id {OPEN_CARDS}"))?;
    let cards = q
        .query_map([who], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for id in cards {
        let ended = db.execute("DELETE FROM jobs WHERE task=?1 AND actor=?2", params![id, who])?;
        if ended != 0 {
            db.execute("DELETE FROM handoff WHERE task=?1", [&id])?;
        }
        let owner = if c["goal"]["id"] == id { text(&c["goal"], "owner") } else { "" };
        db.execute(
            "UPDATE work SET owner=?2,status=iif((?3 AND status='blocked') OR (status='working' AND NOT EXISTS(SELECT 1 FROM jobs WHERE task=?1)),'open',status) WHERE id=?1",
            params![id, owner, ended != 0],
        )?;
        let outcome = if owner.is_empty() { "This card has no owner now." } else { "" };
        activity(db, &id, "user", LEFT, format!("{note} {outcome}").trim_end())?;
    }
    let mut q = db.prepare("SELECT id FROM work WHERE reviewer=?1 AND status='review'")?;
    let reviews = q
        .query_map([who], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for id in reviews {
        db.execute("UPDATE work SET reviewer='user' WHERE id=?1", [&id])?;
        activity(db, &id, "user", LEFT, &format!("{note} The review waits for you now."))?;
    }
    Ok(())
}

/// A finished or deleted card keeps the names on it. When it comes back onto
/// the board, it waits for nobody who left in the meantime.
pub(super) fn settle_card(db: &Connection, c: &V, id: &str) -> Result<()> {
    let (status, owner, reviewer, offered): (String, String, String, String) = db.query_row(
        "SELECT status,owner,coalesce(reviewer,''),coalesce((SELECT recipient FROM handoff WHERE task=w.id),'') FROM work w WHERE id=?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    if farewell(db, c, &offered)?.is_some() {
        db.execute("DELETE FROM handoff WHERE task=?1", [id])?;
    }
    // The goal finds its lead when it goes on.
    if status != "done"
        && c["goal"]["id"] != id
        && let Some(note) = farewell(db, c, &owner)?
    {
        db.execute("UPDATE work SET owner='' WHERE id=?1", [id])?;
        activity(db, id, "user", LEFT, &format!("{note} This card has no owner now."))?;
    }
    if status == "review"
        && let Some(note) = farewell(db, c, &reviewer)?
    {
        db.execute("UPDATE work SET reviewer='user' WHERE id=?1", [id])?;
        activity(db, id, "user", LEFT, &format!("{note} The review waits for you now."))?;
    }
    Ok(())
}
/// What history says about someone who was removed and is not back, with their
/// work folder. Nothing for other names, such as those on imported cards.
fn farewell(db: &Connection, c: &V, who: &str) -> Result<Option<String>> {
    if who.is_empty() || member(c, who) {
        return Ok(None);
    }
    Ok(db
        .query_row(
            "SELECT body FROM history WHERE task='' AND kind=?1 AND instr(body,?2)=1 ORDER BY id DESC LIMIT 1",
            [LEFT, &format!("@{who} was removed from the team.")],
            |r| r.get(0),
        )
        .optional()?)
}

/// Reviews and follow-ups asked of the teammate end with an answer that says
/// why, and so do the cards that were made only to answer them.
fn close_requests(db: &Connection, who: &str) -> Result<()> {
    let mut q = db.prepare(
        "SELECT id,coalesce(task,''),kind FROM records WHERE recipient=?1 AND state='open'",
    )?;
    let open = q
        .query_map([who], |r| Ok((r.get::<_, i64>(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<Vec<(i64, String, String)>>>()?;
    for (id, task, kind) in open {
        let asked = match kind.as_str() {
            "review" => "review",
            "followup" => "follow-up",
            _ => "request",
        };
        let answer = format!("@{who} was removed from the team before answering this {asked}.");
        if messages::withdraw_request(db, id, LEFT, &answer)? {
            continue;
        }
        db.execute(
            "UPDATE records SET state='cancelled',result=?2 WHERE id=?1",
            params![id, answer],
        )?;
        if !task.is_empty() {
            activity(db, &task, "user", LEFT, &answer)?;
        }
        let card: Option<String> = db
            .query_row(
                concat!("SELECT task FROM jobs WHERE actor=?2 AND ", request!(), "=?1"),
                params![id, who],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(card) = card {
            db.execute("DELETE FROM jobs WHERE task=?1", [&card])?;
            db.execute("UPDATE work SET owner='',status='done' WHERE id=?1", [&card])?;
            db.execute("INSERT OR IGNORE INTO archived_cards(task) VALUES(?1)", [&card])?;
            activity(db, &card, "user", LEFT, &answer)?;
        }
    }
    Ok(())
}

/// The last card move can still be undone, without bringing the teammate back.
/// Names on the card itself are settled by [`settle_card`].
fn mend_undo(c: &mut V, who: &str, note: &str) -> Result<()> {
    let mut undo = c["undo_move"].take();
    let next = leader(c).unwrap_or_default();
    let goal = undo["goal"].is_object();
    if goal && undo["goal"]["owner"] == who {
        undo["goal"]["owner"] = json!(next);
        undo["owner"] = json!(next);
    }
    if undo["job"]["actor"] == who {
        if goal {
            let job = &undo["job"];
            let mut turn = Turn {
                task: text(&undo, "task").into(),
                run: text(job, "id").into(),
                phase: text(job, "phase").into(),
                actor: who.into(),
                state: "goal_pause".into(),
                due: job["due"].as_i64().unwrap_or_default(),
                info: serde_json::from_str(text(job, "info"))?,
            };
            turn.offer_to(c, &next, note);
            undo["goal"]["status"] = json!("paused");
            undo["job"]["phase"] = json!(turn.phase);
            undo["job"]["actor"] = json!(turn.actor);
            undo["job"]["state"] = json!(turn.state);
            undo["job"]["due"] = json!(turn.due);
            undo["job"]["info"] = json!(turn.info.to_string());
        } else {
            undo["job"] = V::Null;
        }
    }
    c["undo_move"] = undo;
    Ok(())
}
