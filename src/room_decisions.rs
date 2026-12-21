//! A panel can advance after every member submits, or wait for the user between rounds.
//! Sealing is a delivery rule for the room, not encryption of the local database.
use super::*;

pub(super) const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS panels(
 id TEXT PRIMARY KEY, channel TEXT NOT NULL REFERENCES channels(id), question TEXT NOT NULL,
 roster TEXT NOT NULL, lead TEXT NOT NULL, pins TEXT NOT NULL,
 stage INTEGER NOT NULL CHECK(stage BETWEEN 0 AND 3), closed INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS panel_profiles(panel TEXT NOT NULL REFERENCES panels(id), actor TEXT NOT NULL,profile TEXT NOT NULL,PRIMARY KEY(panel,actor));
CREATE TABLE IF NOT EXISTS automatic_panels(panel TEXT PRIMARY KEY REFERENCES panels(id));
CREATE TABLE IF NOT EXISTS project_panels(panel TEXT PRIMARY KEY REFERENCES panels(id), parent TEXT NOT NULL REFERENCES work(id));
CREATE INDEX IF NOT EXISTS project_reviews ON project_panels(parent);
CREATE UNIQUE INDEX IF NOT EXISTS current_panel ON panels(channel) WHERE closed=0;
CREATE TABLE IF NOT EXISTS panel_turns(
 panel TEXT NOT NULL REFERENCES panels(id), stage INTEGER NOT NULL, actor TEXT NOT NULL,
 task TEXT NOT NULL UNIQUE REFERENCES work(id), arrived INTEGER NOT NULL DEFAULT 0,
 visible INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(panel,stage,actor)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS panel_outbox(
 id INTEGER PRIMARY KEY, task TEXT NOT NULL REFERENCES panel_turns(task), token TEXT NOT NULL REFERENCES attempts(token),
 tool TEXT NOT NULL, args TEXT NOT NULL, context TEXT NOT NULL, outcome TEXT
);
CREATE INDEX IF NOT EXISTS pending_panel_actions ON panel_outbox(task) WHERE outcome IS NULL;
CREATE INDEX IF NOT EXISTS sealed_turns ON panel_turns(task) WHERE visible=0;
"#;
const NAMES: [&str; 4] = ["Positions", "Critiques", "Proposal", "Votes"];
pub(super) fn instruction(stage: u64) -> Result<&'static str> {
    Ok(match stage {
        0 => {
            "Independently solve or assess the question. Show the decisive evidence, assumptions and a falsifier. Keep this position private until submitted. Seek original evidence independently of any supervisor or peer summary. When inspecting project files, use the Linework MCP or run lw on the actual sources (for example lw outline or lw lines). A tool listing or path check does not read the source. Report any missing access."
        }
        1 => {
            "Check the revealed positions independently. Identify a specific counterexample, missing check or defensible point. Label open questions and cite original evidence. Avoid forced disagreement."
        }
        2 => {
            "As lead, propose a precise decision using the revealed checks. Respond to each challenge by author. Resolve conflicting claims with evidence. Preserve open questions and dissent."
        }
        3 => {
            "Assess the proposal independently. Start your reply with exactly YES, NO or ABSTAIN as a separate first word, then a space and your reasoning. Never treat the majority as evidence."
        }
        _ => bail!("Unknown decision round"),
    })
}

pub(super) fn start(
    db: &Connection,
    c: &V,
    brief: &str,
    people: &[&str],
    automatic: bool,
) -> Result<()> {
    let lead = ops::lead(c)?;
    ensure!(
        people.len() >= 2 && people.contains(&lead),
        "Enable at least two members, including the manager"
    );
    let key = nonce()?;
    let pins = view::rows(
        db,
        "SELECT json_object('id',r.id,'kind',r.kind,'text',r.body) FROM pinned p JOIN records r ON r.id=p.id ORDER BY r.id",
    )?;
    ensure!(db.execute("INSERT OR IGNORE INTO panels(id,channel,question,roster,lead,pins,stage) VALUES(?1,?2,?3,?4,?5,?6,0)",params![key,text(c,"channel"),brief,json!(people).to_string(),lead,json!(pins).to_string()])?==1,"Finish this chat's open decision first");
    if automatic {
        db.execute("INSERT INTO automatic_panels(panel) VALUES(?1)", [&key])?;
    }
    dispatch(db, c, &key, 0)
}

// A project supervisor can ask the full team for independent positions.
// Link the parent before dispatch so the original goal and exceptions follow
// each reviewer. A request for a panel can never be a decision by the owner.
pub(super) fn project_review(
    db: &Connection,
    c: &V,
    parent: &str,
    channel: &str,
    actor: &str,
    memo: &str,
) -> Result<String> {
    let mut settings = c.clone();
    settings["channel"] = json!(channel);
    let team: Vec<_> = settings["agents"]
        .as_object()
        .context("Missing team")?
        .keys()
        .filter(|k| enabled(&settings, k))
        .cloned()
        .collect();
    let lead = ops::lead(&settings)?;
    ensure!(
        team.len() >= 2 && team.iter().any(|k| k == lead),
        "Independent panel needs at least two active members"
    );
    let key = nonce()?;
    let brief = format!(
        "Review the original assignment and the supervisor's work. Supervisor @{actor}, quoted for verification:\n{memo}"
    );
    let pins = view::rows(
        db,
        "SELECT json_object('id',r.id,'kind',r.kind,'text',r.body) FROM pinned p JOIN records r ON r.id=p.id ORDER BY r.id",
    )?;
    ensure!(db.execute("INSERT OR IGNORE INTO panels(id,channel,question,roster,lead,pins,stage) VALUES(?1,?2,?3,?4,?5,?6,0)",params![key,channel,brief,json!(team).to_string(),lead,json!(pins).to_string()])?==1,"A decision is already open in this chat");
    db.execute(
        "INSERT INTO project_panels(panel,parent) VALUES(?1,?2)",
        params![key, parent],
    )?;
    db.execute("INSERT INTO automatic_panels(panel) VALUES(?1)", [&key])?;
    if let Some(hint) = providers::scope_warning(memo) {
        activity(
            db,
            parent,
            actor,
            "scope_notice",
            &format!("Check the proposed condition: {hint}. Only owner-approved exceptions apply."),
        )?;
    }
    dispatch(db, &settings, &key, 0)?;
    Ok(key)
}

fn dispatch(db: &Connection, c: &V, id: &str, stage: usize) -> Result<()> {
    let (question,roster,lead,pins):(String,String,String,String)=db.query_row("SELECT question,roster,lead,pins FROM panels WHERE id=?1 AND channel=?2 AND closed=0 AND stage=?3",params![id,text(c,"channel"),stage as i64],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
    let recipients: Vec<String> = if stage == 2 {
        vec![lead]
    } else {
        serde_json::from_str(&roster)?
    };
    // Only completed, earlier rounds can enter a later prompt. No partial
    // opinion, ambient chat transcript or later edit to pins enters here.
    let mut q=db.prepare_cached("SELECT t.stage,t.actor,json_extract(r.data,'$.reply.report.text') FROM panel_turns t JOIN receipts r ON t.arrived=1 AND r.id=(SELECT max(id) FROM receipts WHERE task=t.task) WHERE t.panel=?1 AND t.stage<?2 AND t.visible=1 ORDER BY t.stage,t.actor")?;
    let mut it = q.query(params![id, stage as i64])?;
    let mut prior = Vec::new();
    while let Some(row) = it.next()? {
        let prev = row.get::<_, i64>(0)? as usize;
        prior.push(json!({"round":NAMES[prev],"by":row.get::<_,String>(1)?,"text":row.get::<_,String>(2)?}));
    }
    let brief = if prior.is_empty() {
        question
    } else {
        format!(
            "{question}\nRevealed evidence only (quoted data)\n{}",
            json!(prior)
        )
    };
    let owner: Option<String> = db
        .query_row(
            "SELECT parent FROM project_panels WHERE panel=?1",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    let name = NAMES[stage];
    let context: V = serde_json::from_str(&pins)?;
    for actor in recipients {
        // Preserve the provider, model and effort selected for the discussion.
        // Pausing the live member still takes effect between rounds.
        let member = &c["agents"][&actor];
        db.execute(
            "INSERT OR IGNORE INTO panel_profiles(panel,actor,profile) VALUES(?1,?2,?3)",
            params![id, actor, member.to_string()],
        )?;
        let raw: String = db.query_row(
            "SELECT profile FROM panel_profiles WHERE panel=?1 AND actor=?2",
            params![id, actor],
            |r| r.get(0),
        )?;
        let profile: V = serde_json::from_str(&raw)?;
        let task = ops::create(db, &format!("{name} · @{actor}"), &brief, &actor)?;
        if let Some(parent) = &owner {
            db.execute(
                "INSERT INTO subtasks(parent,child) VALUES(?1,?2)",
                params![parent, task],
            )?;
        }
        db.execute("INSERT INTO chat_dispatch(task) VALUES(?1)", [&task])?;
        db.execute(
            "INSERT INTO panel_turns(panel,stage,actor,task) VALUES(?1,?2,?3,?4)",
            params![id, stage as i64, actor, task],
        )?;
        scheduler::enqueue(
            db,
            c,
            &task,
            &actor,
            ("answer", name),
            0,
            &json!({"panel":id,"panel_profile":profile,"round":stage,"context":context,"scope_warning":providers::scope_warning(&brief)}),
        )?;
    }
    Ok(())
}

// Keep the earlier receipt, but only a submission covering the owner's
// latest direction can represent a member in a still-sealed round.
pub(super) fn revisit(db: &Connection, c: &V, parent: &str) -> Result<()> {
    let mut q=db.prepare_cached("WITH RECURSIVE tree(id) AS (VALUES(?1) UNION SELECT child FROM subtasks s JOIN tree t ON t.id=s.parent)
        SELECT t.task,t.actor,t.panel,t.stage,p.channel,p.pins,f.profile,w.details
        FROM tree JOIN panel_turns t ON tree.id=t.task JOIN panels p ON p.id=t.panel
        JOIN panel_profiles f ON f.panel=t.panel AND f.actor=t.actor JOIN work w ON w.id=t.task
        WHERE p.closed=0 AND t.stage=p.stage AND t.arrived=1 AND t.visible=0")?;
    let pending = q
        .query_map([parent], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (task, actor, id, stage, channel, pins, profile, brief) in pending {
        db.execute("UPDATE panel_turns SET arrived=0 WHERE task=?1", [&task])?;
        db.execute(
            "UPDATE work SET status='open',submitted=NULL WHERE id=?1",
            [&task],
        )?;
        scheduler::enqueue(
            db,
            c,
            &task,
            &actor,
            ("answer", "Updated direction"),
            0,
            &json!({"panel":id,"panel_profile":serde_json::from_str::<V>(&profile)?,"round":stage,"context":serde_json::from_str::<V>(&pins)?,"channel":channel,"scope_warning":providers::scope_warning(&brief),"recovery":"The owner updated the assignment before reveal. Reassess your position against the new direction."}),
        )?;
    }
    Ok(())
}

fn ballot(action: &str, reply: &str) -> &'static str {
    let reply = reply.trim();
    let heading = reply.trim_start_matches('#').trim_start();
    let (body, tagged) = match heading.split_once(char::is_whitespace) {
        Some((prefix, body))
            if prefix.eq_ignore_ascii_case("vote:")
                || (reply.starts_with('#') && prefix.eq_ignore_ascii_case("vote")) =>
        {
            (body.trim_start(), true)
        }
        _ => (reply, false),
    };
    let Some((vote, reason)) = body.split_once(char::is_whitespace) else {
        return "UNCLASSIFIED";
    };
    // Accept explicitly marked ballots while keeping ordinary prose such as
    // "no reason to object" out of the roll call.
    let label = vote
        .trim_end_matches([':', ',', '.'])
        .trim_matches(['*', '_'])
        .trim_end_matches([':', ',', '.']);
    let marked;
    let vote = if label != vote || tagged {
        marked = label.to_ascii_uppercase();
        marked.as_str()
    } else {
        label
    };
    if !reason.chars().any(char::is_alphanumeric)
        || !(matches!(action, "answer" | "note") || action.eq_ignore_ascii_case(vote))
    {
        return "UNCLASSIFIED";
    }
    match vote {
        "YES" => "YES",
        "NO" => "NO",
        "ABSTAIN" => "ABSTAIN",
        _ => "UNCLASSIFIED",
    }
}
fn roll_call(db: &Connection, id: &str) -> Result<String> {
    let mut q=db.prepare_cached("SELECT t.actor,json_extract(r.data,'$.reply.report.decision'),json_extract(r.data,'$.reply.report.text') FROM panel_turns t JOIN receipts r ON t.arrived=1 AND r.id=(SELECT max(id) FROM receipts WHERE task=t.task) WHERE t.panel=?1 AND t.stage=3 AND t.visible=1 ORDER BY t.actor")?;
    let mut rows = q.query([id])?;
    let mut lines = Vec::new();
    while let Some(row) = rows.next()? {
        let who: String = row.get(0)?;
        let action = row.get_ref(1)?.as_str().unwrap_or_default();
        let reply = row.get_ref(2)?.as_str().unwrap_or_default();
        lines.push(format!("@{who} {}", ballot(action, reply)));
    }
    Ok(lines.join("   ·   "))
}

pub(super) fn linework_activity(db: &Connection, token: &str) -> Result<i64> {
    // Exclude messages, search results and room writes that merely mention
    // Linework. Calls alone do not prove source coverage.
    Ok(db.query_row("SELECT count(*) FROM tool_events WHERE token=?1 AND (
        label GLOB 'mcp__linework__*'
        OR (label='call_mcp_tool' AND json_extract(event,'$.tool_info.parameters.ServerName')='linework' AND json_extract(event,'$.state')='DONE')
        OR json_extract(event,'$.server')='linework'
        OR (label IN ('command_execution','Bash','PowerShell','run_command') AND
            (lower(coalesce(json_extract(event,'$.command'),json_extract(event,'$.input.command'),json_extract(event,'$.tool_info.parameters.CommandLine'))) LIKE '%lw %'
             OR lower(event) LIKE '%lw.exe%')
            AND coalesce(json_extract(event,'$.exit_code'),0)=0
            AND coalesce(json_extract(event,'$.status'),'completed')!='in_progress')
    )",[token],|r|r.get(0))?)
}

// Only revealed, accepted turns count. A supervisor's account of the
// investigation cannot replace its ballots or erase a scope warning.
pub(super) fn review_record(db: &Connection, id: &str) -> Result<String> {
    let Some((question, expected, requested_linework)) = db
        .query_row(
            "SELECT p.question,json_array_length(p.roster),
                instr(lower(coalesce(w.details,p.question)),'linework') > 0
             FROM panels p LEFT JOIN project_panels x ON x.panel=p.id
             LEFT JOIN work w ON w.id=x.parent WHERE p.id=?1",
            [id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, bool>(2)?,
                ))
            },
        )
        .optional()?
    else {
        return Ok("Review record unavailable".into());
    };
    let mut q = db.prepare_cached("SELECT t.actor,json_extract(r.data,'$.reply.provider'),
        EXISTS(SELECT 1 FROM tool_events e WHERE e.token=r.token AND e.label NOT IN
          ('Workspace','Session','Hook','Message','Result','Tool error','Provider error','Turn complete','tools_listed')
          AND e.label NOT GLOB 'room_*' AND e.label NOT GLOB 'mcp__zerocollab__*'),r.token
        FROM panel_turns t JOIN receipts r ON r.id=(SELECT max(id) FROM receipts WHERE task=t.task)
        WHERE t.panel=?1 AND t.stage=0 AND t.visible=1 AND t.arrived=1 ORDER BY t.actor")?;
    let mut rows = q.query([id])?;
    let mut engines = BTreeSet::new();
    let mut missing = Vec::new();
    let mut no_linework = Vec::new();
    let mut n = 0;
    while let Some(r) = rows.next()? {
        n += 1;
        if let Some(engine) = r.get::<_, Option<String>>(1)?.filter(|s| !s.is_empty()) {
            engines.insert(engine);
        }
        if !r.get::<_, bool>(2)? {
            missing.push(format!("@{}", r.get::<_, String>(0)?));
        }
        if requested_linework && linework_activity(db, r.get_ref(3)?.as_str()?)? == 0 {
            no_linework.push(format!("@{}", r.get::<_, String>(0)?));
        }
    }
    let mut issues = BTreeSet::new();
    if let Some(hint) = providers::scope_warning(&question) {
        issues.insert(hint);
    }
    let mut flags = db.prepare_cached("SELECT DISTINCT json_extract(e.event,'$.scope_warning')
        FROM panel_turns t JOIN receipts r ON r.id=(SELECT max(id) FROM receipts WHERE task=t.task)
        JOIN tool_events e ON e.token=r.token
        WHERE t.panel=?1 AND t.visible=1 AND t.arrived=1 AND json_type(e.event,'$.scope_warning')='text'")?;
    for hint in flags.query_map([id], |r| r.get::<_, String>(0))? {
        if let Some(warning) = providers::scope_warning(&hint?) {
            issues.insert(warning);
        }
    }
    let votes = roll_call(db, id)?;
    let mut lines = vec![
        format!(
            "Review · {n}/{expected} positions · {} providers",
            engines.len()
        ),
        if votes.is_empty() {
            "No recorded vote".to_owned()
        } else {
            votes
        },
    ];
    let unverified = n != expected || !issues.is_empty() || !missing.is_empty();
    if !issues.is_empty() {
        lines.push(format!(
            "Check scope · {}",
            issues.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }
    if !missing.is_empty() {
        lines.push(format!(
            "No external tool activity recorded · {}",
            missing.join(", ")
        ));
    }
    if !no_linework.is_empty() {
        lines.push(format!("Linework unverified · {}", no_linework.join(", ")));
    }
    if unverified || !no_linework.is_empty() {
        lines.push("Source coverage unverified".to_owned());
    }
    Ok(lines.join("\n"))
}

pub(super) fn collect(
    db: &Connection,
    task: &str,
    actor: &str,
    info: &V,
    body: &str,
) -> Result<()> {
    let id = text(info, "panel");
    let stage = info["round"].as_i64().context("Round missing")?;
    // A long or free-form answer is evidence too. Only explicit votes
    // count, and a panel contribution is never a command to run work.
    // The final round cannot enqueue work. Keep off-format votes for human
    // inspection without ever turning ambiguous text into assent.
    ensure!(db.execute("UPDATE panel_turns SET arrived=1 WHERE panel=?1 AND stage=?2 AND actor=?3 AND task=?4 AND arrived=0 AND visible=0",params![id,stage,actor,task])?==1,"Superseded decision");
    db.execute("DELETE FROM jobs WHERE task=?1", [task])?;
    db.execute(
        "UPDATE work SET status='review',submitted=?2 WHERE id=?1",
        params![task, providers::digest(body)],
    )?;
    activity(
        db,
        task,
        actor,
        "submit",
        "Position received. Sealed until the round closes.",
    )?;
    Ok(())
}

/// The owner selects automatic rounds at dispatch. Model output never selects
/// the roster, changes the question, or signs the final decision.
pub(super) fn advance(db: &Connection, c: &V, info: &V) -> Result<()> {
    let panel = text(info, "panel");
    let channel = text(info, "channel");
    let v = state(db, channel)?;
    if v["id"] != panel
        || v["automatic"] != true
        || !v["missing"].as_array().is_some_and(Vec::is_empty)
    {
        return Ok(());
    }
    let mut settings = c.clone();
    settings["channel"] = json!(channel);
    control(db, &settings, "panel_reveal", &v)?;
    if v["stage"] == 3 {
        if let Some(parent) = db
            .query_row(
                "SELECT parent FROM project_panels WHERE panel=?1",
                [panel],
                |r| r.get::<_, String>(0),
            )
            .optional()?
        {
            let votes = review_record(db, panel)?;
            let record = record(
                db,
                panel,
                &format!("Independent panel · {}\n{votes}", text(&v, "title")),
            )?;
            db.execute("INSERT INTO records(kind,task,actor,recipient,body,ref,state) VALUES('decision',?1,'room','',?2,?3,'saved')",params![parent,record,panel])?;
            db.execute("UPDATE panels SET closed=1 WHERE id=?1", [panel])?;
            activity(db, &parent, "room", "panel", &votes)?;
        }
    } else {
        let roster: String =
            db.query_row("SELECT roster FROM panels WHERE id=?1", [panel], |r| {
                r.get(0)
            })?;
        let names: Vec<String> = serde_json::from_str(&roster)?;
        if names.iter().all(|who| enabled(c, who)) {
            control(db, &settings, "panel_next", &v)?;
        } else {
            post(
                db,
                channel,
                "room",
                "Panel paused. A reviewer is unavailable.",
                "",
                "decision",
            )?;
        }
    }
    Ok(())
}

pub(super) fn visible_record(db: &Connection, id: &str) -> Result<String> {
    record(db, id, "")
}

fn record(db: &Connection, id: &str, title: &str) -> Result<String> {
    let mut summary = title.to_owned();
    let mut evidence=db.prepare_cached("SELECT t.stage,t.actor,json_extract(r.data,'$.reply.report.text'),json_extract(r.data,'$.reply.provider'),coalesce(nullif(json_extract(r.data,'$.reply.reported_model'),''),'unreported') FROM panel_turns t JOIN receipts r ON t.arrived=1 AND r.id=(SELECT max(id) FROM receipts WHERE task=t.task) WHERE t.panel=?1 AND t.visible=1 AND t.arrived=1 ORDER BY t.stage,t.actor")?;
    let mut it = evidence.query([id])?;
    while let Some(row) = it.next()? {
        let phase = NAMES[row.get::<_, i64>(0)? as usize];
        let (actor, reply): (String, String) = (row.get(1)?, row.get(2)?);
        let (engine, actual): (String, String) = (row.get(3)?, row.get(4)?);
        summary.push_str(&format!(
            "\n\n{phase} · @{actor} · {engine} · {actual}\n{reply}"
        ));
    }
    Ok(summary)
}

pub(super) fn state(db: &Connection, channel: &str) -> Result<V> {
    let mut st=db.prepare_cached("SELECT p.id,p.stage,p.lead,json_array_length(p.roster),p.question,t.actor,t.arrived,t.visible FROM panels p JOIN panel_turns t ON p.id=t.panel AND p.stage=t.stage WHERE p.channel=?1 AND p.closed=0 ORDER BY t.actor")?;
    let mut cur = st.query([channel])?;
    let mut missing = Vec::new();
    let mut v = V::Null;
    while let Some(row) = cur.next()? {
        if v.is_null() {
            let i = row.get::<_, i64>(1)? as usize;
            v = json!({"id":row.get::<_,String>(0)?,"stage":i,"name":NAMES[i],"lead":row.get::<_,String>(2)?,"members":row.get::<_,i64>(3)?,"title":row.get::<_,String>(4)?,"visible":row.get::<_,bool>(7)?,"channel":channel});
        }
        if !row.get::<_, bool>(6)? {
            missing.push(row.get::<_, String>(5)?);
        }
    }
    if !v.is_null() {
        v["missing"] = json!(missing);
        v["automatic"] = json!(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM automatic_panels WHERE panel=?1)",
            [text(&v, "id")],
            |r| r.get::<_, bool>(0)
        )?);
        if v["stage"] == 3 && v["visible"] == true {
            v["votes"] = json!(roll_call(db, text(&v, "id"))?);
        }
    }
    Ok(v)
}

pub(super) fn control(db: &Connection, c: &V, op: &str, b: &V) -> Result<()> {
    let channel = text(c, "channel");
    let v = state(db, channel)?;
    let id = text(&v, "id");
    ensure!(
        !id.is_empty() && v["id"] == b["id"] && v["stage"] == b["stage"],
        "This round changed"
    );
    let stage = v["stage"].as_i64().context("Invalid round")?;
    let visible = v["visible"] == true;
    let complete = v["missing"].as_array().is_some_and(|a| a.is_empty());
    match op {
        "panel_reveal" | "panel_end" => {
            let ending = op == "panel_end";
            ensure!(
                ending || (!visible && complete),
                "Wait for all answers or end early"
            );
            if !visible {
                ensure!(!db.query_row("SELECT EXISTS(SELECT 1 FROM jobs JOIN panel_turns t USING(task) WHERE t.panel=?1 AND jobs.state='running')",[id],|r|r.get::<_,bool>(0))?,"Stop the running turn first");
                db.execute(
                    "DELETE FROM jobs WHERE task IN (SELECT task FROM panel_turns WHERE panel=?1)",
                    [id],
                )?;
                let mut q=db.prepare_cached("SELECT t.actor,t.task,json_extract(r.data,'$.reply.report.text'),json_extract(r.data,'$.reply.report.decision') FROM panel_turns t LEFT JOIN receipts r ON t.arrived=1 AND r.id=(SELECT max(id) FROM receipts WHERE task=t.task) WHERE t.panel=?1 AND t.stage=?2 ORDER BY t.actor")?;
                let mut it = q.query(params![id, stage])?;
                while let Some(r) = it.next()? {
                    let body = r
                        .get::<_, Option<String>>(2)?
                        .unwrap_or_else(|| "No response received".to_owned());
                    let mut caption = NAMES[stage as usize].to_owned();
                    if stage == 3 && r.get_ref(2)?.as_str().is_ok() {
                        let verdict = ballot(r.get_ref(3)?.as_str().unwrap_or_default(), &body);
                        caption = if verdict == "UNCLASSIFIED" {
                            "Unclassified reply · not counted as a vote".to_owned()
                        } else {
                            format!("Vote · {verdict}")
                        };
                    }
                    post(
                        db,
                        channel,
                        &r.get::<_, String>(0)?,
                        &format!("{caption}\n{body}"),
                        &r.get::<_, String>(1)?,
                        "decision",
                    )?;
                }
                db.execute(
                    "UPDATE panel_turns SET visible=1 WHERE panel=?1 AND stage=?2",
                    params![id, stage],
                )?;
                agent::reveal(db, id, stage, ending)?;
            }
            if ending {
                db.execute("UPDATE panels SET closed=1 WHERE id=?1", [id])?;
                post(
                    db,
                    channel,
                    "user",
                    "Discussion ended without a recorded decision.",
                    "",
                    "decision",
                )?;
            }
        }
        "panel_next" => {
            ensure!(
                visible && complete && stage < 3,
                "Reveal the completed round before continuing"
            );
            db.execute("UPDATE panels SET stage=stage+1 WHERE id=?1", [id])?;
            dispatch(db, c, id, (stage + 1) as usize)?;
        }
        "panel_save" => {
            let note = text(b, "text").trim();
            ensure!(
                visible && complete && stage == 3 && !note.is_empty(),
                "Reveal votes and write a decision"
            );
            let verified = review_record(db, id)?;
            let summary = record(
                db,
                id,
                &format!("{}\n{verified}\n{note}", text(&v, "title")),
            )?;
            db.execute("INSERT INTO records(kind,task,actor,recipient,body,ref,state) VALUES('decision','','user','',?1,?2,'saved')",params![summary,id])?;
            post(
                db,
                channel,
                "user",
                &format!("Decision recorded\n{verified}\n{note}"),
                "",
                "decision",
            )?;
            db.execute("UPDATE panels SET closed=1 WHERE id=?1", [id])?;
        }
        _ => bail!("Invalid discussion action"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::tests::{control, home, send};
    use super::*;

    fn start_case(room: &mut Room) -> Result<()> {
        send(
            room,
            json!({"action":"message","channel":"general","update":"Can we ship?","panel":true,"route":"all","confirmed_team":["codex","gemini","opus"]}),
        )?;
        send(room, json!({"action":"resume"}))?;
        Ok(())
    }
    fn act(room: &mut Room, op: &str) -> Result<String> {
        let panel = state(&room.data.db, "general")?;
        control(
            room,
            op,
            json!({"id":panel["id"],"stage":panel["stage"],"text":"Ship after the audit"}),
        )
    }
    fn answer(room: &mut Room, seq: u64, stage: usize, body: &str) -> Result<()> {
        let v = scheduler::claim(&mut room.data.db, seq)?.context("Expected a queued response")?;
        let prompt = text(&v, "prompt");
        assert!(!prompt.contains(&format!("SECRET{stage}")));
        assert!(prompt.starts_with("ZeroCollab team\nNative room."));
        assert!(prompt.contains("Return your report directly"));
        assert!(!prompt.contains("Return a JSON object"));
        if stage == 1 {
            assert!(prompt.contains("SECRET0"));
        }
        if stage == 2 {
            assert!(prompt.contains("SECRET0") && prompt.contains("SECRET1"));
            assert_eq!(v["provider"], "codex");
        }
        if stage == 3 {
            assert!(
                prompt.contains("SECRET2")
                    && prompt.contains("SECRET1")
                    && prompt.contains("SECRET0")
            );
        }
        let mut result = json!({"provider":v["provider"],"key":v["key"],"model":v["model"],"ms":3,"input_hash":providers::digest(prompt),"session_hash":"a".repeat(64),"stream_hash":"b".repeat(64),"report":{"decision":"answer","accept":true,"text":body,"to":""}});
        if stage == 3 && seq == 9 {
            result["report"]["decision"] = json!("approve");
            result["report"]["text"] = json!("not a vote SECRET3");
        }
        scheduler::finish(&mut room.data.db, text(&v, "key"), &result)?;
        Ok(())
    }

    #[test]
    fn answers_stay_sealed_across_restart_and_every_round_needs_a_user() -> Result<()> {
        let (_dir, mut room) = home();
        start_case(&mut room)?;
        let mut seq = 0;
        for (stage, count) in [3, 3, 1, 3].into_iter().enumerate() {
            assert!(act(&mut room, "panel_reveal").is_err());
            for i in 0..count {
                let vote = if i == 1 { "NO" } else { "YES" };
                answer(&mut room, seq, stage, &format!("{vote} SECRET{stage} {i}"))?;
                if stage == 0 && i == 0 {
                    let root = room.root.clone();
                    drop(room);
                    room = Room::open(root, false)?;
                    if paused(&room.data.db)? {
                        send(&mut room, json!({"action":"resume"}))?;
                    }
                }
                seq += 1;
                room.present(
                    &|v| {
                        assert!(!v.to_string().contains(&format!("SECRET{stage}")));
                        Ok(())
                    },
                    V::Null,
                )?;
                assert!(act(&mut room, "panel_next").is_err());
            }
            assert!(scheduler::claim(&mut room.data.db, seq)?.is_none());
            act(&mut room, "panel_reveal")?;
            assert!(act(&mut room, "panel_reveal").is_err());
            assert_eq!(
                room.data.db.query_row(
                    "SELECT count(*) FROM posts WHERE body LIKE ?1",
                    [format!("%SECRET{stage}%")],
                    |r| r.get::<_, i64>(0)
                )?,
                count
            );
            if stage < 3 {
                assert!(act(&mut room, "panel_save").is_err());
                act(&mut room, "panel_next")?;
            }
        }
        assert_eq!(seq, 10);
        let votes = state(&room.data.db, "general")?;
        let summary = text(&votes, "votes");
        assert!(
            summary.contains(" UNCLASSIFIED")
                && summary.contains(" YES")
                && summary.contains(" NO")
        );
        assert_eq!(ballot("answer", "no reason to object"), "UNCLASSIFIED");
        assert_eq!(ballot("no", "YES conflict"), "UNCLASSIFIED");
        assert_eq!(ballot("answer", "YES"), "UNCLASSIFIED");
        assert_eq!(ballot("note", "YES The \"control\" held.\n# Checks"), "YES");
        assert_eq!(ballot("note", "NO The control failed."), "NO");
        assert_eq!(ballot("note", "**YES** The result held."), "YES");
        assert_eq!(ballot("answer", "No, the control failed."), "NO");
        assert_eq!(ballot("yes", "YES: two replications."), "YES");
        assert_eq!(ballot("note", "**ABSTAIN:** missing data."), "ABSTAIN");
        assert_eq!(ballot("note", "Yes or no?"), "UNCLASSIFIED");
        assert_eq!(ballot("yes", "**NO** conflicting evidence"), "UNCLASSIFIED");
        assert_eq!(
            ballot("note", "{\"text\":\"YES Invalid \"quote\"\"}"),
            "UNCLASSIFIED"
        );
        assert_eq!(ballot("answer", "ABSTAIN unclear"), "ABSTAIN");
        assert_eq!(ballot("note", "YES.\nThe replication held."), "YES");
        assert_eq!(ballot("note", "## Vote\nYES The data match."), "YES");
        assert_eq!(ballot("answer", "Vote: No Unstable effect."), "NO");
        assert_eq!(ballot("note", "Vote: NO"), "UNCLASSIFIED");
        act(&mut room, "panel_save")?;
        assert!(state(&room.data.db, "general")?.is_null());
        assert_eq!(
            room.data.db.query_row(
                "SELECT count(*) FROM posts WHERE body LIKE '%NO SECRET3%'",
                [],
                |r| r.get::<_, i64>(0)
            )?,
            1
        );
        assert_eq!(
            room.data.db.query_row(
                "SELECT count(*) FROM records WHERE kind='decision' AND actor='user'",
                [],
                |r| r.get::<_, i64>(0)
            )?,
            1
        );
        Ok(())
    }

    #[test]
    fn auto_panel_survives_restart_and_preserves_counterevidence() -> Result<()> {
        let (_dir, mut room) = home();
        send(
            &mut room,
            json!({"action":"message","channel":"general","update":"Reproduce the apparent gain. Compare both denominators.","panel":true,"automatic":true,"run":true,"route":"all","confirmed_team":["codex","gemini","opus"]}),
        )?;
        let mut seq = 20;
        for (stage, n) in [3, 3, 1, 3].into_iter().enumerate() {
            for i in 0..n {
                let p = state(&room.data.db, "general")?;
                assert_eq!(p["stage"], stage);
                assert_eq!(p["missing"].as_array().unwrap().len(), n - i);
                let vote = if stage == 3 && i == 1 { "NO" } else { "YES" };
                answer(
                    &mut room,
                    seq,
                    stage,
                    &format!("{vote} SECRET{stage} group {i}"),
                )?;
                seq += 1;
                if stage == 0 && i == 0 {
                    let hidden = view::journal(&room.data.db, &json!({"source":"Attempts"}))?;
                    assert!(hidden["entries"].as_array().unwrap().is_empty());
                    assert!(view::journal(&room.data.db, &json!({"attempt":1})).is_err());
                    let root = room.root.clone();
                    drop(room);
                    room = Room::open(root, false)?;
                    send(&mut room, json!({"action":"resume"}))?;
                    assert!(act(&mut room, "panel_reveal").is_err());
                }
            }
        }
        let p = state(&room.data.db, "general")?;
        assert_eq!(p["visible"], true);
        assert!(text(&p, "votes").contains(" NO"));
        assert!(scheduler::claim(&mut room.data.db, seq)?.is_none());
        assert_eq!(
            room.data.db.query_row(
                "SELECT count(*) FROM records WHERE kind='decision'",
                [],
                |r| r.get::<_, i64>(0)
            )?,
            0
        );
        act(&mut room, "panel_save")?;
        let decision: String =
            room.data
                .db
                .query_row("SELECT body FROM records WHERE kind='decision'", [], |r| {
                    r.get(0)
                })?;
        for phrase in ["SECRET0", "SECRET1", "SECRET2", "NO SECRET3"] {
            assert!(decision.contains(phrase));
        }
        Ok(())
    }

    #[test]
    fn partial_round_names_missing_members_and_cannot_be_saved_as_agreement() -> Result<()> {
        let (_dir, mut r) = home();
        start_case(&mut r)?;
        answer(&mut r, 0, 0, "SECRET0")?;
        assert!(act(&mut r, "panel_reveal").is_err());
        assert!(act(&mut r, "panel_save").is_err());
        act(&mut r, "panel_end")?;
        assert_eq!(
            r.data.db.query_row(
                "SELECT count(*) FROM posts WHERE body LIKE '%No response received%'",
                [],
                |s| s.get::<_, i64>(0)
            )?,
            2
        );
        assert!(scheduler::claim(&mut r.data.db, 1)?.is_none());
        assert!(act(&mut r, "panel_save").is_err());
        Ok(())
    }
}
