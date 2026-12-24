//! Messages between teammates: a review or a follow-up one of them asks of
//! another. Each has a card that keeps its turn and its answer. What counts as
//! a message is decided in [`waiting`]. Here is what becomes of one: it is
//! asked, answered, sent again when it lost its turn, or closed. Whoever asked
//! hears of every end, and what the room cannot move on calls the owner.
use super::*;

/// Why a turn runs that answers a message.
pub(super) const REQUEST: &str = "Assigned request";
const AGAIN: &str = "Sent again";
/// The room's entries about sending a message again.
const SENT: &str = "resent";
/// How often the room sends a message again by itself, so that one that loses
/// every turn ends up with the owner.
const TRIES: i64 = 3;
/// Closed messages the window gets at a time.
const PAGE: usize = 40;
/// Entries of a message's history the window gets.
const HISTORY: i64 = 30;

struct Turn {
    actor: String,
    state: String,
    info: V,
}
struct Message {
    card: String,
    record: i64,
    kind: String,
    asker: String,
    recipient: String,
    body: String,
    /// The card it is about, and the one whose turn asked it.
    about: String,
    asked_on: String,
    state: String,
    result: Option<String>,
    title: String,
    /// Who has it now.
    owner: String,
    status: String,
    priority: i64,
    changed: i64,
    updated: f64,
    /// A result was handed in with its card.
    handed_in: bool,
    /// The same teammate asked the same one again, for a newer revision.
    replaced: bool,
    turn: Option<Turn>,
}

/// How a message goes on.
enum Fate {
    /// It has its answer, or was closed.
    Over,
    /// It waits for its turn, has it, or goes on together with the team.
    Moves,
    /// It is back with whoever asked it.
    Returned,
    /// It lost its turn, and this teammate can have another one.
    Again(String),
    /// Its teammate asks the owner something.
    Asks { by: String, text: String },
    /// Nothing moves it before the owner says something, and why.
    Stuck(String),
}

/// The messages that meet a condition.
fn find(db: &Connection, that: &str, with: impl rusqlite::Params) -> Result<Vec<Message>> {
    // An older project may not know deleted cards.
    let there = if overview::known(db, "deleted_cards")? {
        "NOT EXISTS(SELECT 1 FROM deleted_cards d WHERE d.task=m.task)"
    } else {
        "1"
    };
    let mut q = db.prepare_cached(&format!(
        "SELECT m.task,m.record,r.kind,r.actor,r.recipient,r.body,coalesce(r.task,''),coalesce(m.asked_on,r.task,''),r.state,r.result,
            w.title,w.owner,w.status,w.priority,w.changed,w.updated,w.submitted IS NOT NULL,
            EXISTS(SELECT 1 FROM records n WHERE n.kind='review' AND r.kind='review' AND n.task=r.task AND n.actor=r.actor AND n.recipient=r.recipient AND n.id>r.id),
            j.actor,j.state,j.info
         FROM between_teammates m JOIN work w ON w.id=m.task JOIN records r ON r.id=m.record LEFT JOIN jobs j ON j.task=m.task
         WHERE {there} AND {that}"
    ))?;
    let mut rows = q.query(with)?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        let turn = match r.get::<_, Option<String>>(18)? {
            Some(actor) => Some(Turn {
                actor,
                state: r.get(19)?,
                info: serde_json::from_str(r.get_ref(20)?.as_str()?)?,
            }),
            None => None,
        };
        found.push(Message {
            card: r.get(0)?,
            record: r.get(1)?,
            kind: r.get(2)?,
            asker: r.get(3)?,
            recipient: r.get(4)?,
            body: r.get(5)?,
            about: r.get(6)?,
            asked_on: r.get(7)?,
            state: r.get(8)?,
            result: r.get(9)?,
            title: r.get(10)?,
            owner: r.get(11)?,
            status: r.get(12)?,
            priority: r.get(13)?,
            changed: r.get(14)?,
            updated: r.get(15)?,
            handed_in: r.get(16)?,
            replaced: r.get(17)?,
            turn,
        });
    }
    Ok(found)
}
fn on_card(db: &Connection, card: &str) -> Result<Option<Message>> {
    Ok(find(db, "m.task=?1", [card])?.pop())
}
/// The message of a request, while it is not closed.
fn of_record(db: &Connection, record: i64) -> Result<Option<Message>> {
    Ok(find(db, "m.record=?1 AND w.status!='done'", [record])?.pop())
}
const OPEN: &str = "w.status!='done'";

/// Sends a teammate's request, with a turn to answer it. `asked_on` is the card
/// whose turn asks. A teammate who is stopped gets the turn later.
pub(super) fn ask(
    db: &Connection,
    c: &V,
    record: i64,
    (about, asked_on): (&str, &str),
    who: &str,
    channel: &str,
) -> Result<()> {
    let (kind, reference, body): (String, String, String) = db.query_row(
        "SELECT kind,ref,body FROM records WHERE id=?1",
        [record],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let brief = waiting::brief(about, &kind, record, &reference, &body);
    let card = ops::create(db, &format!("{kind} · {body}"), &brief, who)?;
    db.execute(
        "INSERT INTO subtasks(parent,child) VALUES(?1,?2)",
        params![about, card],
    )?;
    db.execute(
        "INSERT INTO messages(task,record,asked_on) VALUES(?1,?2,?3)",
        params![card, record, asked_on],
    )?;
    if enabled(c, who) {
        turn(
            db,
            c,
            (&card, record, &body),
            (who, REQUEST),
            0,
            json!({"channel":channel}),
        )?;
    }
    Ok(())
}
fn turn(
    db: &Connection,
    c: &V,
    (card, record, body): (&str, i64, &str),
    (who, why): (&str, &str),
    delay: i64,
    mut more: V,
) -> Result<()> {
    more["record"] = json!(record);
    more["scope_warning"] = json!(providers::scope_warning(body));
    scheduler::enqueue(db, c, card, who, ("answer", why), delay, &more)
}

/// Keeps the answer a teammate gave in the turn for it. Another turn may have
/// answered already, and a request whose subject changed meanwhile still gets
/// its answer.
pub(super) fn answer(db: &Connection, record: i64, who: &str, words: &str) -> Result<()> {
    let kept = db.execute(
        "UPDATE records SET state=iif(state='open','answered',state),result=?1
         WHERE id=?2 AND recipient=?3 AND (state='open' OR state='superseded' AND result IS NULL)",
        params![words, record, who],
    )?;
    if kept == 0 {
        return Ok(());
    }
    let (about, kind): (String, String) = db.query_row(
        "SELECT coalesce(task,''),kind FROM records WHERE id=?1",
        [record],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if !about.is_empty() {
        activity(db, &about, who, &kind, words)?;
    }
    match of_record(db, record)? {
        Some(m) => m.tell_asker(db, who, &kind, words),
        None => Ok(()),
    }
}
/// Notes what a request got from outside the turn for it: an answer, or the
/// word that nobody needs to answer. The card it is about knows already.
pub(super) fn heard(
    db: &Connection,
    record: i64,
    (who, kind, words): (&str, &str, &str),
) -> Result<()> {
    let Some(m) = of_record(db, record)? else {
        return Ok(());
    };
    if !words.is_empty() {
        activity(db, &m.card, who, kind, words)?;
        m.tell_asker(db, who, kind, words)?;
    }
    Ok(())
}
/// Closes a message on purpose, without an answer. Says whether this card was
/// one.
pub(super) fn withdraw(db: &Connection, card: &str, kind: &str, words: &str) -> Result<bool> {
    let Some(m) = on_card(db, card)? else {
        return Ok(false);
    };
    if m.status != "done" {
        m.end(db, "user", kind, words)?;
    }
    Ok(true)
}
/// The same for the message of a request.
pub(super) fn withdraw_request(
    db: &Connection,
    record: i64,
    kind: &str,
    words: &str,
) -> Result<bool> {
    let Some(m) = of_record(db, record)? else {
        return Ok(false);
    };
    m.end(db, "user", kind, words)?;
    Ok(true)
}
pub(super) fn is_message(db: &Connection, card: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM between_teammates WHERE task=?1)",
        [card],
        |r| r.get(0),
    )?)
}

/// Brings every message to where it belongs after something changed: closes the
/// ones that are over, and gives a new turn to the ones that lost theirs.
/// Called at the end of whatever can take a turn away.
pub(super) fn settle(db: &Connection, c: &V) -> Result<()> {
    // What was closed by hand up to version 1.2.0 asks nobody any more.
    db.execute(
        "UPDATE records SET state='cancelled',result=?1 WHERE state='open' AND id IN (
            SELECT m.record FROM between_teammates m JOIN work w ON w.id=m.task
            WHERE w.submitted IS NULL AND (w.status='done' OR EXISTS(SELECT 1 FROM deleted_cards d WHERE d.task=m.task)))",
        ["The user closed this before it was answered."],
    )?;
    leave_goal(db, c)?;
    let paused = paused(db)?;
    for m in find(db, OPEN, [])? {
        match m.fate(db, c, paused)? {
            Fate::Over => m.close(db)?,
            Fate::Returned => {
                m.end(db, "room", "returned", "It came back without an answer.")?;
            }
            Fate::Again(who) => m.send(db, c, &who, 0)?,
            Fate::Moves | Fate::Asks { .. } | Fate::Stuck(_) => {}
        }
    }
    became_work(db)
}
/// Nothing below a goal that is over starts any more, and a message about one
/// of its cards has to.
fn leave_goal(db: &Connection, c: &V) -> Result<()> {
    if matches!(text(&c["goal"], "status"), "complete" | "withdrawn") {
        db.execute(
            "WITH RECURSIVE tree(id) AS (VALUES(?1) UNION SELECT s.child FROM subtasks s JOIN tree t ON s.parent=t.id)
             DELETE FROM subtasks WHERE child IN (SELECT id FROM tree)
             AND child IN (SELECT m.task FROM between_teammates m JOIN work w ON w.id=m.task WHERE w.status!='done')",
            [text(&c["goal"], "id")],
        )?;
    }
    Ok(())
}
/// Whoever asked something that a teammate or the owner made work of hears
/// where it is, once no turn answers it as a message.
fn became_work(db: &Connection) -> Result<()> {
    let mut q = db.prepare_cached(
        "SELECT m.task,m.record,coalesce(m.asked_on,''),coalesce(r.task,''),w.title,w.owner
         FROM messages m JOIN records r ON r.id=m.record JOIN work w ON w.id=m.task
         WHERE m.work=1 AND r.state='open'
         AND NOT EXISTS(SELECT 1 FROM jobs j WHERE j.task=m.task AND json_extract(j.info,'$.record')=m.record)",
    )?;
    let taken = q
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                [r.get::<_, String>(2)?, r.get::<_, String>(3)?],
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (card, record, asked, title, owner) in taken {
        let with = if owner.is_empty() {
            String::new()
        } else {
            format!(" with @{owner}")
        };
        let words =
            format!("This became work{with}: “{title}”, card {card}. Its result will be there.");
        db.execute(
            "UPDATE records SET state='resolved',result=?1 WHERE id=?2",
            params![words, record],
        )?;
        let [asked_on, about] = asked;
        for place in BTreeSet::from([asked_on.as_str(), about.as_str()]) {
            tell(db, place, "room", "became_work", &words)?;
        }
    }
    Ok(())
}
/// Notes something on a card of whoever asked, and ends its wait.
fn tell(db: &Connection, card: &str, who: &str, kind: &str, words: &str) -> Result<()> {
    if card.is_empty() {
        return Ok(());
    }
    activity(db, card, who, kind, words)?;
    scheduler::wake(db, card)
}

impl Message {
    /// Whether there is an answer: with the request, or only on the card.
    fn answered(&self) -> bool {
        self.handed_in || self.result.is_some() && self.state != "cancelled"
    }
    /// Whether nobody has to answer any more. A review of something that was
    /// changed since still needs its answer, unless a newer one was asked for.
    fn settled(&self) -> bool {
        match self.state.as_str() {
            "open" => self.handed_in,
            "superseded" => self.replaced || self.answered(),
            _ => true,
        }
    }
    fn fate(&self, db: &Connection, c: &V, paused: bool) -> Result<Fate> {
        let running = self.turn.as_ref().is_some_and(|t| t.state == "running");
        if self.settled() {
            return Ok(if running { Fate::Moves } else { Fate::Over });
        }
        let stopped = |who: &str| Fate::Stuck(format!("@{who} is stopped."));
        let Some(turn) = &self.turn else {
            return self.without_turn(db, c);
        };
        let who = &turn.actor;
        let why = || text(&turn.info, "reason").to_owned();
        Ok(match turn.state.as_str() {
            "running" | "goal_pause" => Fate::Moves,
            "queued" if enabled(c, who) => Fate::Moves,
            "queued" => stopped(who),
            "interrupted" if turn.info["manual_pause"] == 1 => Fate::Stuck(why()),
            "interrupted" if !enabled(c, who) => stopped(who),
            // It goes on when the team does.
            "interrupted" if paused => Fate::Moves,
            "interrupted" => self.again(db, who)?,
            "blocked" if self.asked_owner(db)? => Fate::Asks {
                by: who.clone(),
                text: why(),
            },
            _ => Fate::Stuck(why()),
        })
    }
    fn without_turn(&self, db: &Connection, c: &V) -> Result<Fate> {
        let who = &self.owner;
        if self.status == "blocked" {
            let said = waiting::last_word(db, &self.card)?;
            return Ok(match said {
                Some((by, text)) => Fate::Asks { by, text },
                None => Fate::Stuck("It was put on Blocked.".into()),
            });
        }
        if *who == self.asker && self.recipient != self.asker {
            return Ok(Fate::Returned);
        }
        if who.is_empty() {
            return Ok(Fate::Stuck("Nobody has it now.".into()));
        }
        if !members::member(c, who) {
            return Ok(Fate::Stuck(format!("@{who} is not on the team.")));
        }
        if !enabled(c, who) {
            return Ok(Fate::Stuck(format!("@{who} is stopped.")));
        }
        self.again(db, who)
    }
    fn again(&self, db: &Connection, who: &str) -> Result<Fate> {
        let tries: i64 = db.query_row(
            "SELECT count(*) FROM history WHERE task=?1 AND actor='room' AND kind=?2
             AND id>coalesce((SELECT max(id) FROM history WHERE task=?1 AND actor='user'),0)",
            [&self.card, SENT],
            |r| r.get(0),
        )?;
        Ok(if tries < TRIES {
            Fate::Again(who.to_owned())
        } else {
            Fate::Stuck(format!(
                "It was sent again {tries} times and lost its turn each time."
            ))
        })
    }
    /// Whether the teammate stopped the turn with a question. The room holds
    /// turns too, for reasons of its own.
    fn asked_owner(&self, db: &Connection) -> Result<bool> {
        let last: Option<String> = db
            .query_row(
                "SELECT json_extract(data,'$.reply.report.decision') FROM receipts WHERE task=?1 ORDER BY id DESC LIMIT 1",
                [&self.card],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        Ok(last.as_deref() == Some("block"))
    }

    /// Gives it to `who`, with a turn to answer it.
    fn send(&self, db: &Connection, c: &V, who: &str, delay: i64) -> Result<()> {
        db.execute(
            "UPDATE records SET state='open',recipient=?2 WHERE id=?1",
            params![self.record, who],
        )?;
        db.execute(
            "UPDATE work SET owner=?2,status='open',submitted=NULL,reviewer=NULL,approved=NULL WHERE id=?1",
            params![self.card, who],
        )?;
        if self.turn.is_some() {
            db.execute(
                "UPDATE jobs SET state='queued',token='',due=unixepoch()+?2,info=json_set(info,'$.reason',?3) WHERE task=?1",
                params![self.card, delay, AGAIN],
            )?;
        } else {
            let note = format!(
                "@{} asked this and has no answer yet. It lost its turn or was with someone else before, so read the history of this card first. If the work is done already, answer with its result and where it is. Do not repeat it.",
                self.asker
            );
            let request = (self.card.as_str(), self.record, self.body.as_str());
            turn(
                db,
                c,
                request,
                (who, AGAIN),
                delay,
                json!({"recovery":note}),
            )?;
        }
        activity(
            db,
            &self.card,
            "room",
            SENT,
            &format!("@{who} has this now."),
        )?;
        Ok(())
    }
    /// Ends it without an answer, and says so to whoever asked.
    fn end(&self, db: &Connection, by: &str, kind: &str, words: &str) -> Result<()> {
        db.execute(
            "UPDATE records SET state='cancelled',result=?2 WHERE id=?1 AND state IN ('open','superseded')",
            params![self.record, words],
        )?;
        let told = format!("No answer to “{}”. {words}", self.title);
        tell(db, &self.about, by, kind, &told)?;
        self.tell_asker(db, by, kind, &told)?;
        activity(db, &self.card, by, kind, words)?;
        self.close(db)
    }
    /// Closes its card. An answer needs no further word. Cards that wait for a
    /// message without one go on, and say what they go on without.
    fn close(&self, db: &Connection) -> Result<()> {
        db.execute(
            "DELETE FROM jobs WHERE task=?1 AND state!='running'",
            [&self.card],
        )?;
        db.execute("DELETE FROM handoff WHERE task=?1", [&self.card])?;
        db.execute("DELETE FROM edge WHERE task=?1", [&self.card])?;
        db.execute("UPDATE work SET status='done' WHERE id=?1", [&self.card])?;
        if !self.answered() {
            if self.replaced {
                let note = format!("@{} asked again for a newer revision.", self.asker);
                activity(db, &self.card, "room", "closed", &note)?;
            }
            let mut q = db.prepare_cached(
                "SELECT e.task FROM edge e JOIN work w ON w.id=e.task WHERE e.dependency=?1 AND w.status!='done'",
            )?;
            let behind = q
                .query_map([&self.card], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let words = format!(
                "This waited for “{}”, which was closed without an answer.",
                self.title
            );
            for card in behind {
                activity(db, &card, "room", "note", &words)?;
            }
        }
        Ok(())
    }
    /// Notes something on the card whose turn asked, unless the message is
    /// about that card and it was noted there already.
    fn tell_asker(&self, db: &Connection, who: &str, kind: &str, words: &str) -> Result<()> {
        if self.asked_on == self.about {
            return scheduler::wake(db, &self.about);
        }
        tell(db, &self.asked_on, who, kind, words)
    }

    /// The answer as whoever asked got it, or why there is none. Tools keep all
    /// they were given.
    fn answer(&self) -> Option<String> {
        let raw = self.result.as_deref()?;
        let given: Option<V> = serde_json::from_str(raw).ok().filter(V::is_object);
        let words = match &given {
            Some(given) => ["result", "text"]
                .into_iter()
                .map(|key| text(given, key))
                .find(|w| !w.is_empty())?,
            None => raw,
        };
        Some(words.to_owned())
    }
    /// What the window's list shows of it. `by` is who did what `kind` says.
    fn entry(&self, kind: &str, by: &str) -> V {
        json!({"id":self.card,"message":true,"kind":kind,"by":by,"asker":self.asker,"holder":self.owner,"at":self.updated,"changed":self.changed,
            "card":{"id":self.card,"title":self.title,"owner":self.owner,"status":self.status,"priority":self.priority,"updated":self.updated}})
    }
    /// The same with what was asked, and what there is to say about it.
    fn whole(&self, kind: &str, by: &str, text: Option<&str>) -> V {
        let mut entry = self.entry(kind, by);
        entry["text"] = json!(text);
        entry["card"]["details"] = json!(self.body);
        entry
    }
    fn end_kind(&self) -> &'static str {
        if self.answered() {
            "answered"
        } else {
            "closed"
        }
    }
    /// Who did what [`end_kind`](Self::end_kind) says.
    fn ended_by(&self) -> &str {
        if self.answered() {
            &self.owner
        } else {
            &self.asker
        }
    }
    /// One that needs the owner, if it does.
    fn call(&self, fate: Fate) -> Option<V> {
        match fate {
            Fate::Asks { by, text } => Some(self.whole("question", &by, Some(&text))),
            Fate::Stuck(why) => Some(self.whole("stuck", &self.asker, Some(&why))),
            _ => None,
        }
    }
}

/// Messages that need the owner. It only reads, also from a project that no
/// version with messages has opened: what the room will move on when it opens
/// is left out.
pub(super) fn calls(db: &Connection) -> Result<Vec<V>> {
    let (c, paused) = (config(db)?, paused(db)?);
    let mut calls = Vec::new();
    for m in find(db, OPEN, [])? {
        calls.extend(m.call(m.fate(db, &c, paused)?));
    }
    Ok(calls)
}
/// Sends a message again that stands still without a turn, because the owner
/// says so. Says whether this card is one.
pub(super) fn resend(db: &Connection, c: &V, card: &str, delay: i64) -> Result<bool> {
    let Some(m) = on_card(db, card)? else {
        return Ok(false);
    };
    let holder = m
        .turn
        .iter()
        .map(|t| &t.actor)
        .chain([&m.owner, &m.recipient]);
    let holder = holder
        .into_iter()
        .find(|who| !who.is_empty() && (**who != m.asker || m.recipient == m.asker));
    let who = holder.context("Choose a teammate for this message first")?;
    start::available(c, who)?;
    if m.turn.is_none() {
        activity(db, card, "user", "resend", AGAIN)?;
        m.send(db, c, who, delay)?;
    }
    Ok(true)
}

/// Closed messages, the latest first, without what was said in them. `before`
/// is the `next` of the page before.
pub(super) fn closed(db: &Connection, before: Option<i64>) -> Result<V> {
    let mut all = find(
        db,
        "w.status='done' AND w.changed<?1 ORDER BY w.changed DESC LIMIT ?2",
        params![before.unwrap_or(i64::MAX), PAGE as i64 + 1],
    )?;
    let more = all.len() > PAGE;
    all.truncate(PAGE);
    let next = all.last().filter(|_| more).map(|m| m.changed);
    let total: i64 = db.query_row(
        "SELECT count(*) FROM between_teammates m JOIN work w ON w.id=m.task
         WHERE w.status='done' AND NOT EXISTS(SELECT 1 FROM deleted_cards d WHERE d.task=m.task)",
        [],
        |r| r.get(0),
    )?;
    let entries: Vec<_> = all
        .iter()
        .map(|m| m.entry(m.end_kind(), m.ended_by()))
        .collect();
    Ok(json!({"entries":entries,"next":next,"total":total}))
}
/// One message with everything there is to read about it, whatever its state,
/// or the word that this card is `none`.
pub(super) fn open(db: &Connection, card: &str) -> Result<V> {
    let Some(m) = on_card(db, card)? else {
        return Ok(json!({"id":card,"none":true}));
    };
    let last = |kind: &str| {
        db.query_row(
            "SELECT body FROM history WHERE task=?1 AND kind=?2 ORDER BY id DESC LIMIT 1",
            [&m.card, kind],
            |r| r.get::<_, String>(0),
        )
        .optional()
    };
    let mut entry = if m.status == "done" {
        // The last reply can say more than the answer that was sent before it.
        let reply = last("submit")?;
        // Withdrawn at last, it can have been answered all the same.
        let withdrawn = m.state == "cancelled" && m.answered();
        let answer = m.answer().filter(|_| !withdrawn).or_else(|| reply.clone());
        let mut entry = m.whole(m.end_kind(), m.ended_by(), answer.as_deref());
        entry["also"] =
            json!(reply.filter(|r| answer.as_ref().is_some_and(|a| a.trim() != r.trim())));
        entry
    } else {
        let fate = m.fate(db, &config(db)?, paused(db)?)?;
        m.call(fate)
            .unwrap_or_else(|| m.whole("sent", &m.asker, None))
    };
    let mut q = db.prepare_cached(
        "SELECT json_object('id',id,'by',actor,'kind',kind,'text',body,'time',created) FROM history WHERE task=?1 ORDER BY id DESC LIMIT ?2",
    )?;
    let updates = q
        .query_map(params![card, HISTORY], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let updates = updates.iter().map(|u| serde_json::from_str(u));
    entry["card"]["updates"] = V::Array(updates.collect::<Result<_, _>>()?);
    Ok(entry)
}

/// What was asked in the turns of a card or about it, for the prompt of its
/// next turn.
pub(super) fn of_work(db: &Connection, card: &str) -> Result<Vec<V>> {
    let asked = find(
        db,
        "(m.asked_on=?1 OR m.task IN (SELECT child FROM subtasks WHERE parent=?1)) ORDER BY m.record",
        [card],
    )?;
    let read = |m: &Message| json!({"id":m.record,"kind":m.kind,"by":m.asker,"to":m.owner,"title":m.title,"state":m.state,"answer":m.answer()});
    Ok(asked.iter().map(read).collect())
}
/// How a teammate who has a message now answers it, for one who takes it for a
/// task.
pub(super) fn hint(db: &Connection, card: &str, who: &str) -> Result<Option<String>> {
    let Some(m) = on_card(db, card)?.filter(|m| m.status != "done") else {
        return Ok(None);
    };
    let from = format!("This is a message from @{} and not a task.", m.asker);
    Ok(Some(if m.owner == who {
        let (tool, action, id) = if m.kind == "review" {
            ("room_review", "respond", "review_id")
        } else {
            ("room_followup", "resolve", "followup_id")
        };
        format!(
            "{from} @{} waits for your answer. Give it now with {tool}, action {action} and {id} {}, or in the turn you get for it.",
            m.asker, m.record
        )
    } else if m.owner.is_empty() {
        format!("{from} Nobody has it now, so the user is asked. Name an owner to pass it on.")
    } else {
        format!("{from} @{} gets a turn to answer it.", m.owner)
    }))
}
