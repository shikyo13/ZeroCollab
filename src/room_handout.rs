//! Handing work to teammates. They start when the lead asks for it, not when the
//! lead's turn ends. A card that is on the board is taken as it is, and the same
//! work never starts twice.
use super::*;

/// What each turn handed out. A repeated call finds its cards here again.
pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS hand_outs(id INTEGER PRIMARY KEY,run TEXT NOT NULL,step INTEGER NOT NULL,work TEXT NOT NULL,task TEXT NOT NULL REFERENCES work(id));
CREATE INDEX IF NOT EXISTS repeated_work ON hand_outs(work);";

/// The running turn that hands out work.
pub(super) struct Lead<'a> {
    pub db: &'a Connection,
    pub c: &'a V,
    pub token: &'a str,
    pub task: &'a str,
    pub actor: &'a str,
    pub info: &'a V,
}

/// A card's turn, when it has one.
struct Turn {
    actor: String,
    state: String,
    info: V,
}
impl Turn {
    fn of(db: &Connection, card: &str) -> Result<Option<Self>> {
        let found = db
            .prepare_cached("SELECT actor,state,info FROM jobs WHERE task=?1")?
            .query_row([card], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?))
            })
            .optional()?;
        found
            .map(|(actor, state, info)| {
                let info = serde_json::from_str(&info)?;
                Ok(Self { actor, state, info })
            })
            .transpose()
    }
    fn live(&self) -> bool {
        matches!(self.state.as_str(), "queued" | "running")
    }
}

/// Why a turn runs that a teammate handed out.
pub(super) const ASSIGNED: &str = "Agent assignment";
const AGAIN: &str = "Already under way.";
const UNSAID: &str =
    "Already under way, so your new text was not added. Send it with room_followup.";

impl Lead<'_> {
    /// Starts all of these assignments and says where each one stands. An error
    /// means that none may start, so the caller has to roll back.
    pub fn hand_out(&self, work: &[V]) -> Result<Vec<V>> {
        let mut cards = Vec::new();
        let mut problems = Vec::new();
        for (i, item) in work.iter().enumerate() {
            match self.start(item) {
                Ok(card) => cards.push(card),
                Err(e) if work.len() == 1 => problems.push(e.to_string()),
                Err(e) => problems.push(format!("Assignment {}: {e}", i + 1)),
            }
        }
        ensure!(
            problems.is_empty(),
            "Nothing was started. {}",
            problems.join(" ")
        );
        cards
            .into_iter()
            .map(|(card, before)| self.standing(&card, before))
            .collect()
    }

    /// The card, and a word about it if it was handed out before.
    fn start(&self, item: &V) -> Result<(String, &'static str)> {
        let who = text(item, "to").trim_start_matches('@');
        let (named, title, brief) = (
            text(item, "task_id"),
            text(item, "title"),
            text(item, "details"),
        );
        let work = providers::digest(&json!([who, named, title, brief]).to_string());
        let known = self.repeated(&work)?;
        if let Some(card) = &known
            && under_way(self.db, card)?
        {
            return Ok((card.clone(), AGAIN));
        }
        self.available(who)?;
        let mut words = String::new();
        let mut recovery = V::Null;
        // A repeat of a new card whose work stopped goes on with that card.
        let on_board = Some(named.to_owned()).filter(|id| !id.is_empty()).or(known);
        let card = if let Some(card) = &on_board {
            if !named.is_empty() {
                words = [title, brief]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n");
            }
            self.check(card)?;
            if let Some(turn) = Turn::of(self.db, card)? {
                if turn.live() && turn.actor == who {
                    return Ok((card.clone(), if words.is_empty() { AGAIN } else { UNSAID }));
                }
                recovery = self.take_over(card, &turn)?;
            }
            let mut change = json!({"action":"update","task_id":card,"owner":who,"status":"open"});
            for key in ["paths", "depends_on", "next_action"] {
                if !item[key].is_null() {
                    change[key] = item[key].clone();
                }
            }
            ops::task(self.db, self.c, &change)?;
            card.clone()
        } else {
            ensure!(
                !title.is_empty() || !brief.is_empty(),
                "Describe the work for @{who}, or name a card with task_id."
            );
            let subject = if title.is_empty() { brief } else { title };
            let card = ops::create(self.db, subject, brief, who)?;
            ops::assignment_fields(self.db, self.c, &card, item)?;
            card
        };
        let parent = self.place(&card, on_board.is_some())?;
        self.can_end(&card)?;
        let folder = if on_board.is_some() {
            workspace(self.info)
        } else {
            &self.info["folder"]
        };
        let warning = providers::scope_warning(&format!("{title} {brief}"));
        scheduler::enqueue(
            self.db,
            self.c,
            &card,
            who,
            (
                if folder.is_string() {
                    "project"
                } else {
                    "answer"
                },
                ASSIGNED,
            ),
            0,
            &json!({"parent":parent,"folder":folder,"channel":self.info["channel"],"recovery":recovery,
                "assignment":Some(&words).filter(|s| !s.is_empty()),"scope_warning":warning}),
        )?;
        let note = |kind, body: &str| activity(self.db, &card, self.actor, kind, body);
        note("delegate", &format!("@{} → @{who}", self.actor))?;
        if !words.is_empty() {
            note("assignment", &words)?;
        }
        if let Some(hint) = warning {
            note(
                "scope_notice",
                &format!("Check proposed condition: {hint}. Only owner-approved exceptions apply."),
            )?;
        }
        self.db.execute(
            "INSERT INTO hand_outs(run,step,work,task) SELECT run,?2,?3,?4 FROM attempts WHERE token=?1",
            params![self.token, self.step(), work, card],
        )?;
        Ok((card, ""))
    }

    fn step(&self) -> i64 {
        self.info["step"].as_i64().unwrap_or_default()
    }

    /// The card this same work went to: earlier in this turn, before the turn
    /// broke off, or in a former turn if it is still being worked on.
    fn repeated(&self, work: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row(
                "SELECT h.task FROM hand_outs h LEFT JOIN jobs j ON j.task=h.task LEFT JOIN subtasks s ON s.child=h.task
                 WHERE h.work=?1 AND (h.step=?2 AND h.run=(SELECT run FROM attempts WHERE token=?3)
                     OR s.parent=?4 AND j.state IN ('queued','running'))
                 ORDER BY h.id DESC LIMIT 1",
                params![work, self.step(), self.token, self.task],
                |r| r.get(0),
            )
            .optional()?)
    }

    fn available(&self, who: &str) -> Result<()> {
        if members::member(self.c, who) {
            ensure!(
                enabled(self.c, who),
                "@{who} is stopped. The user can start it again on the Team page."
            );
            return Ok(());
        }
        let team = self.c["agents"]
            .as_object()
            .into_iter()
            .flat_map(|o| o.keys());
        let team = team
            .filter(|k| enabled(self.c, k))
            .map(|k| format!("@{k}"))
            .collect::<Vec<_>>()
            .join(", ");
        bail!("@{who} is not on the team. Choose from {team}.")
    }

    /// Whether a card on the board can be handed out at all.
    fn check(&self, card: &str) -> Result<()> {
        let (title, status) = self
            .db
            .query_row(
                "SELECT title,status FROM work WHERE id=?1 AND NOT EXISTS(SELECT 1 FROM chat_dispatch WHERE task=?1)",
                [card],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?
            .with_context(|| format!("There is no card {card} on this board."))?;
        ops::existing_card(self.db, card).with_context(|| format!("“{title}” was deleted."))?;
        ensure!(
            status != "done",
            "“{title}” is done. Create a new card for further work."
        );
        ensure!(
            status != "review",
            "“{title}” has a result that waits for review. Set it to open first if it needs more work."
        );
        ensure!(
            !self.above(self.task, card)?,
            "“{title}” is the card this work belongs to."
        );
        ensure!(
            files::load(self.db, card)?.is_none(),
            "“{title}” changes a file and goes through the file review."
        );
        Ok(())
    }

    /// Lets a card go to its new owner, with what its last turn left behind.
    /// What the user paused or limited stays that way.
    fn take_over(&self, card: &str, turn: &Turn) -> Result<V> {
        let title = title(self.db, card)?;
        let last = &turn.actor;
        ensure!(
            turn.state != "running",
            "“{title}” is already with @{last}, who works on it now."
        );
        ensure!(
            turn.state != "queued",
            "“{title}” is already with @{last}. Release it first to give it to someone else."
        );
        ensure!(
            turn.state != "budget",
            "“{title}” has used all turns the user allows for it."
        );
        ensure!(
            turn.state != "goal_pause",
            "“{title}” is paused with its goal."
        );
        ensure!(turn.info["manual_pause"] != 1, "The user paused “{title}”.");
        ensure!(
            turn.info["record"].is_null() && turn.info["panel"].is_null(),
            "“{title}” answers a request and is not an assignment."
        );
        let why = text(&turn.info, "reason");
        let left = text(&turn.info, "recovery");
        Ok(json!(
            format!("@{last} worked on this card before and stopped: {why}. {left}").trim_end()
        ))
    }

    /// Whether a card is this one or stands above it.
    fn above(&self, below: &str, card: &str) -> Result<bool> {
        Ok(self.db.query_row(
            "WITH RECURSIVE above(id) AS (VALUES(?1) UNION SELECT s.parent FROM subtasks s JOIN above a ON s.child=a.id)
             SELECT EXISTS(SELECT 1 FROM above WHERE id=?2)",
            [below, card],
            |r| r.get(0),
        )?)
    }

    /// Puts a card under the lead's own, so that its result comes back there. A
    /// question from chat or a request from a teammate only gets an answer, so a
    /// card on the board stays where it is.
    fn place(&self, card: &str, on_board: bool) -> Result<Option<String>> {
        let from_chat = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM chat_dispatch WHERE task=?1)",
            [self.task],
            |r| r.get::<_, bool>(0),
        )?;
        if on_board && (from_chat || !self.info["record"].is_null()) {
            return self.stay(card);
        }
        self.db.execute(
            "INSERT INTO subtasks(parent,child) VALUES(?1,?2) ON CONFLICT(child) DO UPDATE SET parent=excluded.parent",
            params![self.task, card],
        )?;
        Ok(Some(self.task.to_owned()))
    }
    /// A card of a goal that is over no longer belongs to it. One whose goal is
    /// paused would never start.
    fn stay(&self, card: &str) -> Result<Option<String>> {
        let parent = self
            .db
            .query_row("SELECT parent FROM subtasks WHERE child=?1", [card], |r| {
                r.get(0)
            })
            .optional()?;
        let goal = &self.c["goal"];
        let of_goal: bool = self.db.query_row(
            "WITH RECURSIVE above(id) AS (SELECT parent FROM subtasks WHERE child=?1 UNION SELECT s.parent FROM subtasks s JOIN above a ON s.child=a.id)
             SELECT EXISTS(SELECT 1 FROM above WHERE id=?2)",
            [card, text(goal, "id")],
            |r| r.get(0),
        )?;
        match text(goal, "status") {
            "complete" | "withdrawn" if of_goal => {
                self.db
                    .execute("DELETE FROM subtasks WHERE child=?1", [card])?;
                Ok(None)
            }
            "paused" | "blocked" if of_goal => bail!(
                "“{}” belongs to the goal, which does not go on at the moment.",
                title(self.db, card)?
            ),
            _ => Ok(parent),
        }
    }

    /// The cards above wait for this one, so it may not wait for any of them.
    fn can_end(&self, card: &str) -> Result<()> {
        let mut q = self.db.prepare_cached(
            "SELECT d.id,d.title FROM edge e JOIN work d ON d.id=e.dependency WHERE e.task=?1 AND d.status!='done'",
        )?;
        let open = q
            .query_map([card], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<(String, String)>>>()?;
        for (id, first) in open {
            ensure!(
                !self.above(card, &id)?,
                "“{}” waits for “{first}”, which waits for this work.",
                title(self.db, card)?
            );
        }
        Ok(())
    }

    /// Where a handed-out card stands, in words the lead can act on.
    fn standing(&self, card: &str, before: &str) -> Result<V> {
        let turn = Turn::of(self.db, card)?;
        let to = match &turn {
            Some(turn) => turn.actor.clone(),
            None => self
                .db
                .query_row("SELECT owner FROM work WHERE id=?1", [card], |r| r.get(0))?,
        };
        let (state, note) = match &turn {
            None => ("finished", "Its result is on the card.".to_owned()),
            Some(turn) if turn.state == "running" => ("running", format!("@{to} works on it.")),
            Some(_) => self.waiting(card, &to)?,
        };
        Ok(
            json!({"task_id":card,"title":title(self.db, card)?,"to":to,"state":state,
            "note":format!("{before} {note}").trim_start()}),
        )
    }

    /// What a queued card waits for.
    fn waiting(&self, card: &str, who: &str) -> Result<(&'static str, String)> {
        let first: Option<String> = self.db.query_row(
            "SELECT group_concat('“'||d.title||'” ('||iif(d.owner='','no owner','@'||d.owner)||', '||d.status||')',', ')
             FROM edge e JOIN work d ON d.id=e.dependency WHERE e.task=?1 AND d.status!='done'",
            [card],
            |r| r.get(0),
        )?;
        if let Some(first) = first {
            return Ok(("waiting", format!("Starts when these are done: {first}.")));
        }
        let mut q = self.db.prepare_cached(
            "SELECT w.title,j.actor=?1 FROM jobs j JOIN work w ON w.id=j.task WHERE j.state='running'",
        )?;
        let running = q
            .query_map([who], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<(String, bool)>>>()?;
        if let Some((now, _)) = running.iter().find(|(_, own)| *own) {
            return Ok((
                "queued",
                format!("@{who} finishes the turn on “{now}” first."),
            ));
        }
        let places = self.c["limits"]["parallel_agents"]
            .as_u64()
            .unwrap_or_default() as usize;
        if places != 0 && running.len() >= places {
            let note = format!("The project runs {places} at once. Starts when a place is free.");
            return Ok(("queued", note));
        }
        let mut ready = self.db.prepare_cached(scheduler::READY)?;
        let mut rows = ready.query([])?;
        while let Some(r) = rows.next()? {
            if r.get_ref("actor")?.as_str()? == who {
                return Ok(if r.get_ref("task")?.as_str()? == card {
                    ("starting", format!("@{who} starts now."))
                } else {
                    (
                        "queued",
                        format!("@{who} starts with “{}”.", r.get::<_, String>("title")?),
                    )
                });
            }
        }
        Ok(("queued", format!("Waits for @{who}.")))
    }
}

/// The project folder a turn works in. A question from chat names it too, so
/// that a card started from there gets a working turn and not only an answer.
pub(super) fn workspace(info: &V) -> &V {
    ["folder", "workspace"]
        .into_iter()
        .map(|key| &info[key])
        .find(|folder| folder.is_string())
        .unwrap_or(&V::Null)
}

fn title(db: &Connection, card: &str) -> Result<String> {
    Ok(db.query_row("SELECT title FROM work WHERE id=?1", [card], |r| r.get(0))?)
}

/// Whether a card is worked on, waits for its turn or has a result.
fn under_way(db: &Connection, card: &str) -> Result<bool> {
    Ok(match Turn::of(db, card)? {
        Some(turn) => turn.live(),
        None => db.query_row(
            "SELECT status IN ('review','done') FROM work WHERE id=?1",
            [card],
            |r| r.get(0),
        )?,
    })
}

/// Whether an assignment ended or a message was answered since the turn began,
/// so that whoever gave it has not read the result.
pub(super) fn unseen_result(db: &Connection, task: &str, began: &V) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM history h JOIN subtasks s ON s.child=h.task
            WHERE s.parent=?1 AND h.id>?2 AND (h.actor='room' OR h.kind IN ('submit',?3))
            AND NOT EXISTS(SELECT 1 FROM between_teammates m WHERE m.task=h.task))
         OR EXISTS(SELECT 1 FROM between_teammates m JOIN work w ON w.id=m.task
            WHERE (m.asked_on=?1 OR m.task IN (SELECT child FROM subtasks WHERE parent=?1)) AND w.status='done' AND w.changed>?2)",
        params![task, began.as_i64().unwrap_or(i64::MAX), members::LEFT],
        |r| r.get(0),
    )?)
}

/// The assignments of a card that are not finished yet, by title and teammate.
pub(super) fn open_work(db: &Connection, task: &str) -> Result<Vec<String>> {
    let mut q = db.prepare_cached(
        "SELECT '“'||w.title||'” with @'||j.actor FROM subtasks s JOIN jobs j ON j.task=s.child JOIN work w ON w.id=j.task
         WHERE s.parent=?1 AND j.state IN ('queued','running') AND json_extract(j.info,'$.parent')=?1 ORDER BY w.rowid",
    )?;
    Ok(q.query_map([task], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?)
}
