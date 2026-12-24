//! What waits for the owner, and what becomes of a card with the owner's word on
//! it. Everything that asks for the owner's attention reads the one list here.
use super::*;

/// Seconds in which a decision can be taken back. The work it starts begins
/// after them, so that taking it back never stops a turn.
pub(crate) const UNDO: i64 = 7;
/// Why a turn runs that answers a review or a follow-up.
pub(super) const REQUEST: &str = "Assigned request";

/// Requests between teammates have a card each, which keeps their turn and their
/// answer. It is no work of its own, so the board leaves it out unless it needs
/// the owner: its turn stopped or asks something, or it is in review because it
/// turned out to be more than an answer.
pub(super) fn schema() -> String {
    format!(
        "CREATE TABLE IF NOT EXISTS messages(task TEXT PRIMARY KEY REFERENCES work(id),record INTEGER NOT NULL REFERENCES records(id));
         DROP VIEW IF EXISTS off_board;
         DROP VIEW IF EXISTS between_teammates;
         CREATE VIEW between_teammates AS SELECT m.task FROM messages m
         WHERE NOT EXISTS(SELECT 1 FROM history h WHERE h.task=m.task AND (
             h.actor='user' AND h.kind IN ('revise','steer_task')
             OR h.kind='wake' AND (instr(h.body,' • answer • ')=0 OR instr(h.body,'{}')=1)));
         CREATE VIEW off_board AS SELECT b.task FROM between_teammates b JOIN work w ON w.id=b.task LEFT JOIN jobs j ON j.task=b.task
         WHERE w.status!='review' AND coalesce(j.state,w.status) NOT IN ('blocked','failed','budget','interrupted');",
        handout::ASSIGNED
    )
}
/// Makes the card of a teammate's request, with a turn to answer it.
pub(super) fn ask(
    db: &Connection,
    c: &V,
    record: i64,
    about: &str,
    who: &str,
    channel: &str,
) -> Result<()> {
    let (kind, reference, body): (String, String, String) = db.query_row(
        "SELECT kind,ref,body FROM records WHERE id=?1",
        [record],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    // [`enlist`] knows the requests of earlier versions by these words.
    let brief = format!("Original task {about}. {kind} #{record}. Revision {reference}\n{body}");
    let card = ops::create(db, &format!("{kind} · {body}"), &brief, who)?;
    db.execute(
        "INSERT INTO subtasks(parent,child) VALUES(?1,?2)",
        params![about, card],
    )?;
    db.execute(
        "INSERT INTO messages(task,record) VALUES(?1,?2)",
        params![card, record],
    )?;
    let more =
        json!({"record":record,"channel":channel,"scope_warning":providers::scope_warning(&body)});
    scheduler::enqueue(db, c, &card, who, ("answer", REQUEST), 0, &more)
}
/// Keeps an answer with its request, and with the card that was asked about.
/// Whoever answered from another turn already has done so.
pub(super) fn answer_request(db: &Connection, record: i64, who: &str, answer: &str) -> Result<()> {
    let asked: Option<(String, String)> = db
        .query_row(
            "UPDATE records SET state='answered',result=?1 WHERE id=?2 AND state='open' AND recipient=?3
             RETURNING coalesce(task,''),kind",
            params![answer, record, who],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((about, kind)) = asked.filter(|(about, _)| !about.is_empty()) {
        activity(db, &about, who, &kind, answer)?;
    }
    Ok(())
}
/// Finds the requests between teammates that were made up to version 1.2.0. A
/// card is one only if its whole text is that of its request.
pub(super) fn enlist(db: &Connection) -> Result<()> {
    db.execute(
        "INSERT OR IGNORE INTO messages(task,record) SELECT w.id,r.id FROM work w
         JOIN records r ON r.id=CAST(substr(w.details,instr(w.details,' #')+2) AS INTEGER)
         WHERE r.kind IN ('review','followup') AND r.actor!='user'
         AND w.details='Original task '||coalesce(r.task,'')||'. '||r.kind||' #'||r.id||'. Revision '||r.ref||char(10)||r.body",
        [],
    )?;
    Ok(())
}

/// Cards that wait for the owner, the next one first: questions, since their
/// agents stand still, then finished work. A `question` was asked by an agent,
/// `stopped` work was held by the room, and a `review` is a result to decide.
pub(super) fn list(db: &Connection) -> Result<Vec<V>> {
    let mut all = questions(db)?;
    all.extend(results(db, false)?);
    Ok(all)
}

/// Requests between teammates that were answered, the newest first. The board
/// does not have them, so each comes with what there is to read on its card.
pub(super) fn answered(db: &Connection) -> Result<Vec<V>> {
    let sql = "SELECT json_object('id',w.id,'kind','answered','by',w.owner,'asker',r.actor,'at',said.created,'text',said.body,
            'card',json_object('id',w.id,'title',w.title,'owner',w.owner,'status',w.status,'priority',w.priority,'updated',w.updated,'details',r.body))
         FROM off_board o JOIN work w ON w.id=o.task JOIN messages m ON m.task=w.id JOIN records r ON r.id=m.record
         JOIN history said ON said.id=(SELECT max(h.id) FROM history h WHERE h.task=w.id AND h.actor NOT IN ('user','room') AND h.kind IN ('submit',r.kind))
         WHERE w.status='done' AND NOT EXISTS(SELECT 1 FROM deleted_cards d WHERE d.task=w.id)
         ORDER BY said.id DESC";
    read(db, sql, [])
}

/// Results without a decision. An answer from one teammate to another is told
/// apart by its card, as long as it did no other work and the owner had no part
/// in it. Anything else is for the owner, and so is an answer that is not the
/// one that was handed in. A card without a sound result comes with the text
/// there is on it.
fn results(db: &Connection, between_teammates: bool) -> Result<Vec<V>> {
    // A project that no version since 1.2.0 opened has no such list.
    let message = if overview::known(db, "between_teammates")? {
        "EXISTS(SELECT 1 FROM between_teammates b WHERE b.task=w.id)"
    } else {
        "0"
    };
    let sql = format!(
        "SELECT json_object('id',w.id,'by',w.owner,'at',w.updated,'submitted',w.submitted,
            'text',iif(w.submitted IS NULL,(SELECT h.body FROM history h WHERE h.task=w.id AND h.kind IN ('update','question','blocker')
                AND h.actor NOT IN ('user','room') AND instr(h.body,'review  ')!=1 ORDER BY h.id DESC LIMIT 1),NULL),
            'between',{message})
         FROM work w
         WHERE {} AND w.status='review' AND w.approved IS NULL
         ORDER BY w.priority,w.changed DESC",
        overview::on_board(db)?
    );
    let mut all = Vec::new();
    for mut card in read(db, &sql, [])? {
        let digest = card["submitted"].take();
        let mut between = card["between"] == 1 && digest.is_string();
        if digest.is_string() {
            let result = handed_in(db, text(&card, "id"))?;
            if !submission_matches(digest.as_str(), result.as_deref()) {
                card["text"] = json!(result);
                between = false;
            }
        }
        if between != between_teammates {
            continue;
        }
        card["kind"] = json!("review");
        let fields = card.as_object_mut().context("No card")?;
        fields.remove("submitted");
        fields.remove("between");
        all.push(card);
    }
    Ok(all)
}

/// Closes answers between teammates: the one on this card, or all that stand in
/// review. Whoever asked has the answer with the request and with the card, and
/// waits for its turn to end and not for the card.
pub(super) fn close_answers(db: &Connection, only: Option<&str>) -> Result<()> {
    for card in results(db, true)? {
        let id = text(&card, "id");
        if only.is_some_and(|one| one != id) || files::load(db, id)?.is_some() {
            continue;
        }
        db.execute("UPDATE work SET status='done' WHERE id=?1", [id])?;
        let note = "A teammate asked for this answer and has it. Nobody waits for the user.";
        activity(db, id, "room", "answered", note)?;
    }
    Ok(())
}
/// Closes the card of a request that was answered before its own turn began. Its
/// turn is gone, so nothing would ever happen on it. The answer is kept there.
pub(super) fn close_unread(
    db: &Connection,
    id: &str,
    (who, kind, answer): (&str, &str, &str),
) -> Result<()> {
    let closed = db.execute(
        "UPDATE work SET status='done' WHERE id=?1 AND id IN (SELECT task FROM between_teammates)
         AND NOT EXISTS(SELECT 1 FROM edge e JOIN work d ON d.id=e.dependency WHERE e.task=?1 AND d.status!='done')",
        [id],
    )?;
    if closed == 1 {
        activity(db, id, who, kind, answer)?;
    }
    Ok(())
}

/// Work that stands still until the owner says something: an agent asked and
/// stopped, the room held a turn, or an agent put the card on Blocked. What the
/// owner stopped, and what waits for another card, is not among it.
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
            'text',iif(instr(said.body,'blocked  ')=1,'',said.body),'at',said.created)
         FROM work w JOIN history said ON said.id=(
            SELECT h.id FROM history h WHERE h.task=w.id AND h.kind IN ('update','question','blocker') AND h.actor NOT IN ('user','room')
            AND h.id>coalesce((SELECT max(m.id) FROM history m WHERE m.task=w.id AND m.actor='user' AND m.kind='move_card'),0)
            ORDER BY instr(h.body,'blocked  ')=1,h.id DESC LIMIT 1)
         WHERE {board} AND w.status='blocked' AND NOT EXISTS(SELECT 1 FROM jobs WHERE task=w.id)
         AND NOT EXISTS(SELECT 1 FROM edge e JOIN work d ON d.id=e.dependency WHERE e.task=w.id AND d.status!='done')",
        board = overview::on_board(db)?
    );
    let mut all = read(db, &sql, [])?;
    // The one that has stood still longest comes first.
    all.sort_by(|a, b| {
        let at = |v: &V| v["at"].as_f64().unwrap_or_default();
        at(a).total_cmp(&at(b))
    });
    Ok(all)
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
    let note = "You asked the user something and stopped. Their answer is the newest entry in user_directions. Check the current files and running jobs before you go on. Do not repeat completed work.";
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
                [id, note],
            )?;
        }
    } else {
        let owner = text(&undo, "owner");
        let who = if owner.is_empty() {
            text(open, "by")
        } else {
            owner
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
