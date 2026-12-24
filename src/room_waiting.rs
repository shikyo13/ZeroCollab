//! What waits for the owner, and what becomes of a card with the owner's word on
//! it. Everything that asks for the owner's attention reads the one list here.
use super::*;

/// Seconds in which a decision can be taken back. The work it starts begins
/// after them, so that taking it back never stops a turn.
pub(crate) const UNDO: i64 = 7;
/// Requests between teammates have a card each, which keeps their turn and their
/// answer. It is no work, so the board never has it, whatever becomes of it.
/// `work` marks the ones that a teammate or the owner made work of: they were
/// handed out, renamed or rewritten, or the owner steered them. From then on
/// they are cards like any other. `asked_on` is the card whose turn asked.
const LISTS: &str = "
CREATE TABLE IF NOT EXISTS {place}.messages(task TEXT PRIMARY KEY REFERENCES work(id),record INTEGER NOT NULL REFERENCES records(id),asked_on TEXT,work INTEGER NOT NULL DEFAULT 0);
DROP VIEW IF EXISTS {place}.between_teammates;
CREATE VIEW {place}.between_teammates AS SELECT task,record,asked_on FROM messages WHERE work=0;";
/// What makes work of a message, whoever does it: other words on its card, or a
/// turn that does not answer the request.
const TAKEN: &str = "
DROP TRIGGER IF EXISTS rewritten_message;
CREATE TRIGGER rewritten_message AFTER UPDATE OF title,details ON work
WHEN NEW.title!=OLD.title OR NEW.details!=OLD.details BEGIN
 UPDATE messages SET work=1 WHERE task=NEW.id;
END;
DROP TRIGGER IF EXISTS message_at_work;
CREATE TRIGGER message_at_work AFTER INSERT ON jobs
WHEN json_extract(NEW.info,'$.record') IS NULL BEGIN
 UPDATE messages SET work=1 WHERE task=NEW.task;
END;";

/// Keeps the messages of a project from here on, and finds the earlier ones.
pub(super) fn prepare(db: &Connection) -> Result<()> {
    db.execute_batch(&LISTS.replace("{place}", "main"))?;
    db.execute_batch(TAKEN)?;
    enlist(db)
}
/// Finds the messages of a project that is only read, and that no version since
/// 1.2.0 has opened. The list is gone with the connection.
pub(super) fn recall(db: &Connection) -> Result<()> {
    if overview::known(db, "between_teammates")? || !overview::known(db, "records")? {
        return Ok(());
    }
    // A list outside the file cannot refer to its tables.
    db.execute_batch("PRAGMA foreign_keys=OFF")?;
    db.execute_batch(&LISTS.replace("{place}", "temp"))?;
    enlist(db)
}
/// The text on the card of a request. [`enlist`] knows the requests of earlier
/// versions by it.
pub(super) fn brief(about: &str, kind: &str, record: i64, reference: &str, body: &str) -> String {
    format!("Original task {about}. {kind} #{record}. Revision {reference}\n{body}")
}
/// Finds the requests between teammates that were made up to version 1.2.0. A
/// card is one only if its whole text is that of its request, and its history
/// says whether it became work: a turn that was no answer, a new title, or the
/// owner's word. Words right after the room held a turn answered a question.
fn enlist(db: &Connection) -> Result<()> {
    let sql = format!(
        "INSERT OR IGNORE INTO messages(task,record,work) SELECT w.id,r.id,
            EXISTS(SELECT 1 FROM jobs j WHERE j.task=w.id AND json_extract(j.info,'$.record') IS NULL)
            OR EXISTS(SELECT 1 FROM history h WHERE h.task=w.id AND (
                h.kind='wake' AND (instr(h.body,' • answer • ')=0 OR instr(h.body,'{}')=1)
                OR h.kind='delegate' AND instr(h.body,' → @')!=0
                OR h.kind='create' AND h.body!=w.title
                OR h.actor='user' AND h.kind='revise'
                OR h.actor='user' AND h.kind='steer_task' AND coalesce((SELECT b.actor FROM history b
                    WHERE b.task=h.task AND b.id<h.id ORDER BY b.id DESC LIMIT 1),'')!='room'))
         FROM work w JOIN records r ON r.id=CAST(substr(w.details,instr(w.details,' #')+2) AS INTEGER)
         WHERE r.kind IN ('review','followup') AND r.actor!='user'
         AND w.details='Original task '||coalesce(r.task,'')||'. '||r.kind||' #'||r.id||'. Revision '||r.ref||char(10)||r.body",
        handout::ASSIGNED
    );
    db.execute(&sql, [])?;
    Ok(())
}
/// The owner gives a message a new direction, so it is work from now on.
pub(super) fn takes_over(db: &Connection, card: &str) -> Result<()> {
    db.execute("UPDATE messages SET work=1 WHERE task=?1", [card])?;
    Ok(())
}

/// All that waits for the owner, the next one first: questions, since their
/// agents stand still, then finished work. A `question` was asked by an agent,
/// `stopped` work was held by the room, a `stuck` message has nobody who
/// answers it, and a `review` is a result to decide.
pub(super) fn list(db: &Connection) -> Result<Vec<V>> {
    let mut all = questions(db)?;
    all.extend(results(db)?);
    Ok(all)
}

/// Whether an entry of the history is a line the room writes itself when a
/// card changes without a word: its status and its owner, or that it was let go.
fn status_line(entry: &str) -> String {
    let (body, gap) = (format!("{entry}.body"), format!("instr({entry}.body,'  ')"));
    format!(
        "({body}='released' OR {gap}>0 AND substr({body},1,{gap}-1) IN ('open','working','blocked','review','done')
            AND substr({body},{gap}+2) NOT GLOB '*[^A-Za-z0-9._-]*')"
    )
}

/// Results without a decision. An answer between teammates is none. A card
/// without a sound result comes with the text there is on it, and with who
/// `wrote` it when that was not the card's owner.
fn results(db: &Connection) -> Result<Vec<V>> {
    let sql = format!(
        "SELECT json_object('id',w.id,'by',w.owner,'at',w.updated,'submitted',w.submitted,
            'text',said.body,'wrote',nullif(said.actor,w.owner))
         FROM work w LEFT JOIN history said ON said.id=(
            SELECT h.id FROM history h WHERE w.submitted IS NULL AND h.task=w.id AND h.kind IN ('update','question','blocker')
            AND h.actor NOT IN ('user','room') AND NOT {wordless} ORDER BY h.id DESC LIMIT 1)
         WHERE {board} AND w.status='review' AND w.approved IS NULL
         ORDER BY w.priority,w.changed DESC",
        wordless = status_line("h"),
        board = overview::on_board(db)?
    );
    let mut all = read(db, &sql, [])?;
    for card in &mut all {
        let digest = card["submitted"].take();
        if digest.is_string() {
            let result = handed_in(db, text(card, "id"))?;
            if !submission_matches(digest.as_str(), result.as_deref()) {
                card["text"] = json!(result);
            }
        }
        card["kind"] = json!("review");
        card.as_object_mut().context("No card")?.remove("submitted");
    }
    Ok(all)
}

/// What stands still until the owner says something: an agent asked and
/// stopped, the room held a turn, an agent put the card on Blocked, or a
/// message got stuck. Work that the owner stopped, and what waits for another
/// card, is not among it. A move that was taken back stopped nothing. A question
/// that somebody else put on a card names who `goes_on` with the answer.
fn questions(db: &Connection) -> Result<Vec<V>> {
    let sql = format!(
        "SELECT json_object('id',w.id,
            'kind',iif(j.state='blocked' AND json_extract(last.data,'$.reply.report.decision')='block','question','stopped'),
            'by',j.actor,'text',json_extract(j.info,'$.reason'),
            'at',coalesce((SELECT max(h.created) FROM history h WHERE h.task=w.id AND h.actor='room' AND h.kind=j.state),w.updated))
         FROM work w JOIN jobs j ON j.task=w.id
         LEFT JOIN receipts last ON last.id=(SELECT max(id) FROM receipts WHERE task=w.id)
         WHERE {board} AND w.status NOT IN ('review','done') AND j.state IN ('blocked','failed','budget')
         UNION ALL
         SELECT json_object('id',w.id,'kind','question','by',said.actor,
            'text',iif({unsaid},'',said.body),'at',said.created,'goes_on',iif(w.owner IN ('','user','team',said.actor),NULL,w.owner))
         FROM work w JOIN history said ON said.id=(
            SELECT h.id FROM history h WHERE h.task=w.id AND h.kind IN ('update','question','blocker') AND h.actor NOT IN ('user','room')
            AND h.id>coalesce((SELECT max(m.id) FROM history m WHERE m.task=w.id AND m.actor='user' AND m.kind='move_card'
                AND instr(m.body,'Undo: ')!=1
                AND coalesce((SELECT instr(n.body,'Undo: ') FROM history n WHERE n.task=m.task AND n.actor='user'
                    AND n.kind IN ('move_card','delete_card') AND n.id>m.id ORDER BY n.id LIMIT 1),0)!=1),0)
            ORDER BY {wordless},h.id DESC LIMIT 1)
         WHERE {board} AND w.status='blocked' AND NOT EXISTS(SELECT 1 FROM jobs WHERE task=w.id)
         AND NOT EXISTS(SELECT 1 FROM edge e JOIN work d ON d.id=e.dependency WHERE e.task=w.id AND d.status!='done')",
        unsaid = status_line("said"),
        wordless = status_line("h"),
        board = overview::on_board(db)?
    );
    let mut all = read(db, &sql, [])?;
    all.extend(messages::calls(db)?);
    // The one that has stood still longest comes first.
    all.sort_by(|a, b| {
        let at = |v: &V| v["at"].as_f64().unwrap_or_default();
        at(a).total_cmp(&at(b))
    });
    Ok(all)
}
/// What a teammate said last on a card, and who. A change of its column or its
/// owner says nothing.
pub(super) fn last_word(db: &Connection, card: &str) -> Result<Option<(String, String)>> {
    let sql = format!(
        "SELECT h.actor,h.body FROM history h WHERE h.task=?1 AND h.kind IN ('update','question','blocker')
         AND h.actor NOT IN ('user','room') AND NOT {} ORDER BY h.id DESC LIMIT 1",
        status_line("h")
    );
    let row = |r: &rusqlite::Row| Ok((r.get(0)?, r.get(1)?));
    Ok(db.query_row(&sql, [card], row).optional()?)
}
fn read(db: &Connection, sql: &str, with: impl rusqlite::Params) -> Result<Vec<V>> {
    let mut q = db.prepare_cached(sql)?;
    let rows = q
        .query_map(with, |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.iter().map(|s| Ok(serde_json::from_str(s)?)).collect()
}

/// The owner's decision on a result. It counts for the result the owner saw,
/// and also when nothing was handed in with the card.
pub(super) fn decide(db: &Connection, c: &mut V, b: &V, folder: &str) -> Result<()> {
    let (id, words) = (text(b, "task_id"), text(b, "text"));
    let (status, submitted): (String, Option<String>) = db
        .query_row("SELECT status,submitted FROM work WHERE id=?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?
        .context("This card is no longer there")?;
    ensure!(status == "review", "This card no longer waits for a review");
    ensure!(
        submitted.as_deref() == b["digest"].as_str(),
        "The result changed since you opened it. Look at the new one first."
    );
    ensure!(
        files::load(db, id)?.is_none(),
        "This card changes files. Decide it in the file review."
    );
    match text(b, "verdict") {
        "approve" => {
            ensure!(
                submitted.is_none()
                    || submission_matches(submitted.as_deref(), handed_in(db, id)?.as_deref()),
                "The result on this card is not the one that was handed in, so it cannot be approved. Request changes to get a new one."
            );
            let done = json!({"task_id":id,"status":"done","text":words});
            ops::control(db, c, "move_card", "", &done)
        }
        "changes" => send_back(db, c, id, words, folder),
        _ => bail!("Approve the result or request changes"),
    }
}
/// The text of the result that was handed in last. It is sound while the card's
/// digest matches it.
fn handed_in(db: &Connection, id: &str) -> Result<Option<String>> {
    let last = "SELECT body FROM history WHERE task=?1 AND kind='submit' ORDER BY id DESC LIMIT 1";
    Ok(db.query_row(last, [id], |r| r.get(0)).optional()?)
}

/// Opens a card again with what should change. Its owner goes on with it.
fn send_back(db: &Connection, c: &mut V, id: &str, words: &str, folder: &str) -> Result<()> {
    ensure!(!words.is_empty(), "Write what should change first");
    let undo = ops::before(db, id)?;
    db.execute("DELETE FROM handoff WHERE task=?1", [id])?;
    reopen(db, id)?;
    let said = activity(db, id, "user", "revise", words)?;
    members::settle_card(db, c, id)?;
    if c["goal"]["id"] == id {
        members::settle_goal(db, c)?;
        c["goal"]["status"] = json!("active");
    }
    let note = "The user read your result and asks for changes. Their words are in findings. Check the current files first and keep what is already right.";
    let more = json!({"recovery":note});
    go_on(db, c, id, "Changes requested", words, more, folder)?;
    ops::keep_undo(db, c, undo, "open", Some(said))
}

/// The owner's answer to a question. The agent that stopped goes on with it.
pub(super) fn answer(db: &Connection, c: &mut V, b: &V, folder: &str) -> Result<()> {
    let (id, words) = (text(b, "task_id"), text(b, "text"));
    let open = questions(db)?;
    let open = open
        .iter()
        .find(|q| q["id"] == id)
        .context("This card no longer waits for an answer")?;
    let asked = open["kind"] == "question";
    ensure!(!asked || !words.is_empty(), "Write your answer first");
    let undo = ops::before(db, id)?;
    // A message may have lost its turn, and then gets another one.
    let message = messages::resend(db, c, id, UNDO)?;
    let said = if words.is_empty() {
        None
    } else {
        Some(activity(db, id, "user", "steer_task", words)?)
    };
    let why = if asked {
        "The user answered"
    } else {
        "Continued by the user"
    };
    /// What the agent does before it goes on.
    const CHECK: &str = "Their answer is the newest entry in user_directions. Check the current files and running jobs before you go on. Do not repeat completed work.";
    let note = format!("You asked the user something and stopped. {CHECK}");
    if undo["job"].is_object() {
        if said.is_some() {
            decisions::revisit(db, c, id)?;
        }
        ops::control(db, c, "retry", "", &json!({"task_id":id}))?;
        db.execute(
            "UPDATE jobs SET due=unixepoch()+?2,info=json_set(info,'$.reason',?3) WHERE task=?1",
            params![id, UNDO, why],
        )?;
        if asked {
            db.execute(
                "UPDATE jobs SET info=json_set(info,'$.recovery',?2) WHERE task=?1",
                [id, &note],
            )?;
        }
    } else if !message {
        let (owner, asker) = (text(&undo, "owner"), text(open, "by"));
        let who = if owner.is_empty() { asker } else { owner };
        let note = match text(open, "text") {
            _ if who == asker => note,
            "" => format!(
                "@{asker} put your card on Blocked and wrote nothing. The user answered. {CHECK}"
            ),
            question => format!(
                "@{asker} asked the user something about your card, and you go on with the answer. {CHECK}\n\n@{asker} asked:\n{question}"
            ),
        };
        start::available(c, who)?;
        db.execute("UPDATE work SET owner=?2 WHERE id=?1", [id, who])?;
        reopen(db, id)?;
        go_on(db, c, id, why, "", json!({"recovery":note}), folder)?;
    }
    ops::keep_undo(db, c, undo, "open", said)
}

fn reopen(db: &Connection, id: &str) -> Result<()> {
    db.execute(
        "UPDATE work SET status='open',submitted=NULL,reviewer=NULL,approved=NULL WHERE id=?1",
        [id],
    )?;
    Ok(())
}
/// Puts the owner of an open card to work on it in the way it was done before:
/// with a teammate who checks it, as one answer, or in the project folder.
/// Without an owner who can work now, the card stays open with what was said.
fn go_on(
    db: &Connection,
    c: &V,
    id: &str,
    why: &str,
    findings: &str,
    mut more: V,
    folder: &str,
) -> Result<()> {
    let who: String = db.query_row("SELECT owner FROM work WHERE id=?1", [id], |r| r.get(0))?;
    if !enabled(c, &who) {
        return Ok(());
    }
    let last: Option<(String, String, bool)> = db
        .query_row(
            "SELECT r.phase,r.actor,EXISTS(SELECT 1 FROM receipts v WHERE v.run=r.run AND v.reason='Independent verification')
             FROM receipts r WHERE r.task=?1 ORDER BY r.id DESC LIMIT 1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let (phase, checker, verified) = last.unwrap_or_default();
    let alone = start::alone(&c["agents"], &who);
    let phase = match phase.as_str() {
        "review" if !alone && !findings.is_empty() => {
            more["worker"] = json!(who);
            more["findings"] = json!(findings);
            if enabled(c, &checker)
                && c["agents"][&checker]["engine"] != c["agents"][&who]["engine"]
            {
                more["reviewer"] = json!(checker);
            }
            "correct"
        }
        phase if phase != "answer" && !folder.is_empty() => {
            more["folder"] = json!(folder);
            more["verify"] = json!(verified && !alone);
            "project"
        }
        _ => "answer",
    };
    scheduler::enqueue(db, c, id, &who, (phase, why), UNDO, &more)
}
