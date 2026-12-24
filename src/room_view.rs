use super::*;
pub(super) fn rows(db: &Connection, sql: &str) -> Result<Vec<V>> {
    let mut q = db.prepare_cached(sql)?;
    let mut it = q.query([])?;
    let mut out = vec![];
    while let Some(r) = it.next()? {
        out.push(serde_json::from_slice(r.get_ref(0)?.as_str()?.as_bytes())?);
    }
    Ok(out)
}
pub(super) fn message(db: &Connection, request: &V) -> Result<V> {
    let id = request["post"].as_i64().context("Missing post")?;
    let body:String=db.query_row("SELECT p.body FROM posts p JOIN channels c ON c.id=p.channel WHERE p.id=?1 AND p.channel=?2 AND c.closed=0 AND NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=p.task AND t.visible=0)",params![id,text(request,"channel")],|r|r.get(0)).optional()?.context("Message unavailable")?;
    Ok(json!({"post":id,"channel":request["channel"],"action":request["action"],"text":body}))
}

fn earlier(db: &Connection, channel: &str, first: i64) -> Result<bool> {
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM posts p JOIN channels c ON c.id=p.channel WHERE p.channel=?1 AND p.id<?2 AND c.closed=0 AND NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=p.task AND t.visible=0))",params![channel,first], |r|r.get(0))?)
}

pub(super) fn page_messages(db: &Connection, request: &V) -> Result<V> {
    let channel = text(request, "channel");
    let newer = request["after"].is_i64();
    let (op, order, field) = if newer {
        (">", "ASC", "after")
    } else {
        ("<", "DESC", "before")
    };
    let edge = request[field].as_i64().context("Missing message")?;
    let mut q=db.prepare_cached(&format!("SELECT json_object('id',p.id,'channel',p.channel,'sender',p.actor,'text',substr(p.body,1,1024),'more',length(p.body)>1024,'task',p.task,'kind',p.kind,'time',p.created)
        FROM posts p JOIN channels c ON c.id=p.channel
        WHERE p.channel=?1 AND p.id{op}?2 AND c.closed=0
        AND NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=p.task AND t.visible=0)
        ORDER BY p.id {order} LIMIT 193"))?;
    let mut it = q.query(params![channel, edge])?;
    let mut messages: Vec<V> = Vec::new();
    while let Some(r) = it.next()? {
        messages.push(serde_json::from_str(r.get_ref(0)?.as_str()?)?);
    }
    let more = messages.len() > 192;
    messages.truncate(192);
    if !newer {
        messages.reverse();
    }
    let first = messages.first().and_then(|m| m["id"].as_i64()).unwrap_or(0);
    Ok(
        json!({"channel":channel,"messages":messages,"earlier":earlier(db,channel,first)?,"newer":!newer || more,"forward":newer}),
    )
}

fn index_turns(db: &Connection) -> Result<()> {
    let last: i64 = db.query_row("SELECT coalesce(max(id),0) FROM turn_headers", [], |r| {
        r.get(0)
    })?;
    let mut q=db.prepare_cached("SELECT r.id,a.rowid,r.actor,r.data,r.phase FROM receipts r LEFT JOIN attempts a ON a.token=r.token WHERE r.id>?1 ORDER BY r.id")?;
    let mut save = db.prepare_cached("INSERT INTO turn_headers VALUES(?1,?2,?3,?4,?5,?6,?7)")?;
    let mut it = q.query([last])?;
    while let Some(r) = it.next()? {
        let mut data: V = serde_json::from_str(r.get_ref(3)?.as_str()?)?;
        let bytes = data["bytes"].as_i64().unwrap_or_default();
        let reply = &mut data["reply"];
        let reported = !text(reply, "reported_model").is_empty();
        let ms = reply["ms"].as_i64().unwrap_or_default();
        if let Some(raw) = reply.as_object_mut() {
            for name in [
                "response",
                "trailer",
                "available_tools",
                "mcp_servers",
                "denials",
                "key",
            ] {
                raw.remove(name);
            }
        }
        let body = text(&reply["report"], "text");
        // Peer review links the exact submitted text to the verdict. Keep
        // the complete pair for its review tabs, including long deliverables.
        let mut preview = if matches!(r.get_ref(4)?.as_str()?, "review" | "deliver" | "correct") {
            body.to_owned()
        } else {
            body.chars().take(720).collect::<String>()
        };
        let more = body.len() != preview.len();
        if more {
            preview.push('…');
        }
        reply["report"] = json!({"decision":reply["report"]["decision"],"to":reply["report"]["to"],"text":preview,"more":more});
        save.execute(params![
            r.get::<_, i64>(0)?,
            r.get::<_, Option<i64>>(1)?,
            r.get::<_, String>(2)?,
            ms,
            bytes,
            reported,
            data.to_string()
        ])?;
    }
    Ok(())
}

/// Keep the dashboard small. Search the underlying project independently of
/// its recent-items window. Paging uses stable row ids, even during new turns.
pub(super) fn journal(db: &Connection, b: &V) -> Result<V> {
    let source = text(b, "source");
    let query = text(b, "query").trim();
    let before = b["before"].as_i64().unwrap_or(i64::MAX);
    if let Some(id) = b["attempt"].as_i64() {
        let detail:String=db.query_row("SELECT json_object('id',a.rowid,'task',a.task,'actor',a.actor,'run',a.run,'model',a.model,'effort',a.effort,'started',a.started,'ended',coalesce(r.created,p.created),'accepted',r.id IS NOT NULL,'error',a.error,'prompt',a.prompt,'receipt',json_remove(coalesce(r.data,p.data),'$.reply.key')) FROM attempts a LEFT JOIN receipts r ON r.token=a.token LEFT JOIN pending_replies p ON p.token=a.token WHERE a.rowid=?1 AND NOT EXISTS(SELECT 1 FROM panel_turns WHERE task=a.task AND visible=0)",[id],|r|r.get(0)).optional()?.context("Attempt unavailable or sealed")?;
        let mut detail: V = serde_json::from_str(&detail)?;
        let mut q=db.prepare_cached("SELECT e.id,e.label,e.created,e.event FROM tool_events e JOIN attempts a ON a.token=e.token WHERE a.rowid=?1 ORDER BY e.id")?;
        let mut rows = q.query([id])?;
        let mut events = Vec::new();
        while let Some(row) = rows.next()? {
            let payload = serde_json::from_str::<V>(row.get_ref(3)?.as_str()?)?;
            events.push(json!({"id":row.get::<_,i64>(0)?,"label":row.get::<_,String>(1)?,"time":row.get::<_,f64>(2)?,"event":payload}));
        }
        detail["events"] = json!(events);
        return Ok(json!({"detail":detail}));
    }
    let sheet = match source {
        "Attempts" => {
            "SELECT a.rowid id,a.task,a.actor,a.model kind,coalesce(a.error,CASE WHEN r.id IS NOT NULL THEN json_extract(r.data,'$.reply.report.text') WHEN p.token IS NOT NULL THEN 'Saved reply' WHEN j.id IS NOT NULL THEN 'Running' ELSE 'Interrupted' END) body,a.started created,a.prompt||' '||coalesce(p.data,'') extra FROM attempts a LEFT JOIN receipts r ON r.token=a.token LEFT JOIN pending_replies p ON p.token=a.token LEFT JOIN jobs j ON j.token=a.token"
        }
        "Tools" => {
            "SELECT e.id,a.task,a.actor,e.label kind,e.event body,e.created,a.model extra FROM tool_events e JOIN attempts a ON a.token=e.token"
        }
        "Chat" => {
            "SELECT p.id,p.task,p.actor,p.kind,p.body,p.created,c.title extra FROM posts p JOIN channels c ON c.id=p.channel"
        }
        "Changes" => "SELECT id,task,actor,kind,body,created,'' extra FROM history",
        "Imported" => {
            "SELECT id,'' task,'archive' actor,section kind,doc body,(SELECT min(created) FROM history WHERE kind='imported') created,'' extra FROM imported"
        }
        "Records" => {
            "SELECT id,task,actor,kind,body,created,coalesce(result,'')||' '||coalesce(ref,'') extra FROM records"
        }
        _ => bail!("Choose a project history"),
    };
    let sql = format!(
        "SELECT h.id,h.task,h.actor,h.kind,h.body,h.created,{} FROM ({sheet}) h WHERE h.id<?1 AND NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=h.task AND t.visible=0) AND (?2='' OR instr(lower(coalesce(h.body,'')||' '||coalesce(h.extra,'')||' '||coalesce(h.task,'')||' '||h.actor||' '||h.kind),lower(?2))>0) ORDER BY h.id DESC LIMIT 41",
        if source == "Attempts" {
            "''"
        } else {
            "h.extra"
        }
    );
    let mut q = db.prepare(&sql)?;
    let mut rows = q.query(params![before, query])?;
    let mut entries = Vec::new();
    while let Some(r) = rows.next()? {
        entries.push(json!({"id":r.get::<_,i64>(0)?,"task":r.get::<_,Option<String>>(1)?,"actor":r.get::<_,String>(2)?,"kind":r.get::<_,String>(3)?,"body":r.get::<_,Option<String>>(4)?,"time":r.get::<_,f64>(5)?,"extra":r.get::<_,Option<String>>(6)?}));
    }
    let next = if entries.len() > 40 {
        entries.pop();
        entries.last().map(|v| v["id"].clone())
    } else {
        None
    };
    Ok(json!({"entries":entries,"next":next,"source":source,"query":query,"before":b["before"]}))
}

impl Room {
    pub(super) fn present(
        &mut self,
        publish: &impl Fn(V) -> Result<()>,
        connection: V,
    ) -> Result<()> {
        let projects = rows(
            &self.catalog.db,
            "SELECT json_object('name',name,'id',id,'path',path,'archived',json(iif(archived,'true','false'))) FROM projects ORDER BY active DESC,name",
        )?;
        // There is none in the catalogue while no project is open.
        let project = projects
            .iter()
            .find(|p| p["id"] == self.id)
            .cloned()
            .unwrap_or_default();
        let mut state = self.data.room_snapshot()?;
        let db = &self.data.db;
        let c = config(db)?;
        let is_paused = paused(db)?;
        let jobs = rows(
            db,
            "SELECT json_object('id',j.id,'title',w.title,'chat',EXISTS(SELECT 1 FROM chat_dispatch q WHERE q.task=j.task),'asker',(SELECT r.actor FROM between_teammates m JOIN records r ON r.id=m.record WHERE m.task=j.task),'task_id',j.task,'phase',j.phase,'agent',j.actor,'state',j.state,'due',j.due,'remaining',max(0,j.due-unixepoch()),'reason',json_extract(j.info,'$.reason'),'step',json_extract(j.info,'$.step'),'failures',json_extract(j.info,'$.failures'),'automatic',json_extract(j.info,'$.automatic'),'started',json_extract(j.info,'$.started'),'steps',(SELECT count(*) FROM tool_events e WHERE e.token=j.token AND e.label NOT IN ('Result','Message')),'step_at',(SELECT e.created FROM tool_events e WHERE e.token=j.token ORDER BY e.id DESC LIMIT 1),'bytes',json_extract(j.info,'$.bytes'),'parent',json_extract(j.info,'$.parent'),'scope_warning',json_extract(j.info,'$.scope_warning'),'model',json_extract(j.info,'$.model'),'effort',(SELECT effort FROM attempts a WHERE a.token=j.token),'sealed',EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=j.task AND t.visible=0),'draft',CASE WHEN j.state='running' AND NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=j.task AND t.visible=0) THEN (SELECT substr(group_concat(piece,'' ORDER BY idx),-650) FROM (SELECT e.id as idx, json_extract(event,'$.text') AS piece FROM tool_events e WHERE e.token=j.token AND e.label='Message' ORDER BY e.id DESC LIMIT 32) AS tail) END,'tool',(SELECT label FROM tool_events e WHERE e.token=j.token AND e.label NOT IN ('Result','Message') AND NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=j.task AND t.visible=0) ORDER BY e.id DESC LIMIT 1)) FROM jobs j JOIN work w ON w.id=j.task ORDER BY (j.state='running') DESC,w.priority,j.due",
        )?;
        let sessions = rows(
            db,
            "SELECT json_object('id',id,'title',title) FROM channels WHERE closed=0 ORDER BY rowid",
        )?;
        let closed = rows(
            db,
            "SELECT json_object('id',id,'title',title) FROM channels WHERE closed=1 ORDER BY rowid DESC",
        )?;
        // Reserve the active chat's own window, even after another thread
        // has produced hundreds of posts. Search can still see recent peers.
        let messages = rows(db,"WITH current AS (SELECT id FROM posts WHERE channel=(SELECT json_extract(value,'$.channel') FROM options WHERE id=1) ORDER BY id DESC LIMIT 192),
                 recent AS (SELECT id FROM posts ORDER BY id DESC LIMIT 256),
                 visible AS (SELECT id FROM current UNION ALL SELECT id FROM (SELECT id FROM recent WHERE id NOT IN (SELECT id FROM current) ORDER BY id DESC LIMIT 256-(SELECT count(*) FROM current)))
            SELECT json_object('id',p.id,'channel',p.channel,'sender',p.actor,'text',substr(p.body,1,1024),'more',length(p.body)>1024,'task',p.task,'kind',p.kind,'time',p.created)
            FROM visible v JOIN posts p ON p.id=v.id JOIN channels c ON c.id=p.channel WHERE c.closed=0 AND NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=p.task AND t.visible=0) ORDER BY p.id")?;
        let records = rows(
            db,
            "SELECT json_object('id',id,'kind',kind,'task',task,'actor',actor,'pinned',EXISTS(SELECT 1 FROM pinned WHERE pinned.id=records.id),'to',recipient,'state',state,'time',created,'text',body,'revision',ref,'result',result,'proposal',(SELECT json_extract(p.operation,'$.action') FROM proposals p WHERE p.record=records.id)) FROM records WHERE NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=records.task AND t.visible=0) ORDER BY EXISTS(SELECT 1 FROM pinned WHERE pinned.id=records.id) DESC,(state='open') DESC,id DESC LIMIT 240",
        )?;
        index_turns(db)?;
        let receipts = rows(
            db,
            "SELECT json_object('id',r.id,'attempt',h.attempt,'task',r.task,'actor',r.actor,'turn',r.turn,'phase',r.phase,'run',r.run,'reason',r.reason,'question',(SELECT w.title FROM chat_dispatch q JOIN work w ON w.id=q.task WHERE q.task=r.task),'time',r.created,'bytes',h.bytes,'context_ids',json_extract(h.preview,'$.context_ids'),'skills',json_extract(h.preview,'$.skills'),'reply',json_extract(h.preview,'$.reply')) FROM receipts r JOIN turn_headers h ON h.id=r.id WHERE NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=r.task AND t.visible=0) ORDER BY r.id DESC LIMIT 96",
        )?;
        let tools = rows(
            db,
            "SELECT json_object('id',e.id,'agent',a.actor,'task_id',a.task,'run',a.run,'label',e.label,'warning',json_extract(e.event,'$.scope_warning'),'time',e.created,'status',iif(j.token IS NULL,'finished','running')) FROM tool_events e JOIN attempts a ON a.token=e.token LEFT JOIN jobs j ON j.token=e.token WHERE e.label NOT IN ('Result','Message') AND NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=a.task AND t.visible=0) ORDER BY e.id DESC LIMIT 96",
        )?;
        let usage = rows(
            db,
            "SELECT json_object('actor',h.actor,'turns',count(*),'ms',sum(ms),'bytes',sum(bytes),'reported',sum(reported)) FROM turn_headers h JOIN receipts r ON r.id=h.id WHERE NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=r.task AND t.visible=0) GROUP BY h.actor ORDER BY h.actor",
        )?;
        let mut cfg = c["agents"].clone();
        let mut people = vec![];
        let mut links = vec![];
        let mut runs = vec![];
        for (index, (k, v)) in cfg
            .as_object_mut()
            .context("Bad team")?
            .iter_mut()
            .enumerate()
        {
            let current = overview::turn(&jobs, k);
            let paused = is_paused || v["paused"] == true;
            let queued = jobs
                .iter()
                .filter(|r| r["agent"] == *k && r["state"] == "queued")
                .count();
            let engine = text(v, "engine").to_owned();
            let model = providers::profile_model(v)?.to_owned();
            let effort = providers::effort(&engine, &model, text(v, "effort")).to_owned();
            let previous: Option<(Option<String>, bool, Option<String>, Option<String>)> = db
                .prepare_cached(
                    "SELECT a.error, h.id IS NOT NULL, json_extract(h.preview,'$.reply.reported_model'),
                         json_extract(h.preview,'$.reply.reported_effort')
                 FROM attempts a LEFT JOIN receipts r ON r.token=a.token LEFT JOIN turn_headers h ON h.id=r.id
                 WHERE a.actor=?1 AND a.model=?2 AND a.effort=?3
                 AND NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=a.task AND t.visible=0)
                 ORDER BY a.rowid DESC LIMIT 1",
                )?
                .query_row(params![k, model, effort], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                })
                .optional()?;
            let reported = previous
                .as_ref()
                .map(|(_, _, model, effort)| json!({"model":model,"effort":effort}));
            let pending = jobs
                .iter()
                .find(|j| j["agent"] == *k && j["state"] == "queued")
                .or_else(|| jobs.iter().find(|j| j["agent"] == *k));
            let (status, detail) = if paused {
                ("stopped", String::new())
            } else if let Some(r) = current {
                ("working", text(r, "title").to_owned())
            } else if let Some(j) = pending {
                let reason = text(j, "reason").to_owned();
                match text(j, "state") {
                    "queued" if connection["connected"] != true => {
                        ("waiting", "No worker connected".to_owned())
                    }
                    "queued" if j["failures"].as_u64().unwrap_or_default() > 0 => {
                        ("retrying", reason)
                    }
                    "queued" => ("queued", reason),
                    "goal_pause" | "interrupted" => ("paused", reason),
                    "failed" => ("failed", reason),
                    _ => ("blocked", reason),
                }
            } else if connection["connected"] != true {
                ("offline", "No worker connected".to_owned())
            } else {
                match previous {
                    Some((Some(reason), ..)) => ("interrupted", reason),
                    Some((None, true, ..)) => ("idle", "Last turn completed".to_owned()),
                    _ => ("unverified", "No completed turn on this profile".to_owned()),
                }
            };
            v["detail"] = json!(detail);
            v["state"] = json!(status);
            v["queued"] = json!(queued);
            v["controls"] = json!({"selected":{"model":model,"effort":effort},"reported":reported});
            let mut person =
                json!({"id":k,"name":k,"order":index,"state":status,"model":model,"reason":detail});
            if let Some(r) = current {
                runs.push(r);
                person["task_title"] = r["title"].clone();
                person["task_id"] = r["task_id"].clone();
                person["activity"] = json!(r["tool"].as_str().unwrap_or(text(r, "title")));
            }
            if current.is_none()
                && let Some(j) = pending
            {
                person["task_id"] = j["task_id"].clone();
                person["task_title"] = j["title"].clone();
                person["activity"] = j["reason"].clone();
                if status == "queued" {
                    person["reason"] =
                        json!(format!("Next • {}\n{}", text(j, "phase"), text(j, "title")));
                }
            }
            if !paused
                && current.is_none()
                && status == "idle"
                && let Some(last) = receipts.iter().find(|r| r["actor"] == *k)
            {
                if let Some(t) = state["tasks"]
                    .as_array()
                    .and_then(|tasks| tasks.iter().find(|t| t["id"] == last["task"]))
                {
                    person["task_id"] = t["id"].clone();
                    person["task_title"] = t["title"].clone();
                } else if last["question"].is_string() {
                    person["task_title"] = last["question"].clone();
                }
                person["activity"] = json!(format!(
                    "{}   ·   {:.1}s",
                    text(&last["reply"]["report"], "decision"),
                    last["reply"]["ms"].as_f64().unwrap_or_default() / 1000.
                ));
            }
            people.push(person);
        }
        let mut seen = BTreeSet::new();
        for r in &receipts {
            let target = text(&r["reply"]["report"], "to").trim_start_matches('@');
            if matches!(
                text(&r["reply"]["report"], "decision"),
                "delegate" | "deliver" | "handoff"
            ) && !target.is_empty()
                && seen.insert(text(r, "actor"))
            {
                links.push(json!({"id":r["id"].to_string(),"from":r["actor"],"to":target,"kind":r["reply"]["report"]["decision"],"time":r["time"],"task_id":r["task"]}));
            }
        }
        let mut by_task = std::collections::HashMap::new();
        let tasks = state["tasks"].as_array_mut().context("No board")?;
        let archived = rows(
            db,
            "SELECT json_object('id',w.id,'title',w.title) FROM archived_cards a JOIN work w ON a.task=w.id WHERE NOT EXISTS(SELECT 1 FROM between_teammates m WHERE m.task=w.id) ORDER BY a.archived DESC",
        )?;
        if !archived.is_empty() {
            let hidden: BTreeSet<_> = archived.iter().map(|v| text(v, "id")).collect();
            tasks.retain(|t| !hidden.contains(text(t, "id")));
        }
        for (i, t) in tasks.iter_mut().enumerate() {
            // Receipts in management have abbreviated previews. Match the
            // full saved response and the room's own roll call, including
            // project submissions created before this version.
            if t["id"] == c["goal"]["id"]
                && let Some(submission) = t["evidence"].as_str()
                && let Some(receipt) = receipts.iter().find(|r| r["task"] == t["id"])
                && receipt["phase"] == "project"
            {
                let (body, record): (String, Option<String>) = db.query_row(
                    "SELECT json_extract(data,'$.reply.report.text'),
                     (SELECT body FROM posts WHERE task=receipts.task AND actor='room'
                       AND kind='decision' ORDER BY id DESC LIMIT 1)
                     FROM receipts WHERE id=?1",
                    [receipt["id"].as_i64().context("Receipt id missing")?],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                if submission == body.trim()
                    || record.as_deref().is_some_and(|note| {
                        submission
                            .strip_prefix(note)
                            .and_then(|s| s.strip_prefix("\n\n"))
                            == Some(body.trim())
                    })
                {
                    t["review_receipt"] = receipt["id"].clone();
                }
            }
            if t["recipient"].is_string() {
                t["transfer"] = json!({"to":t["recipient"]});
            }
            by_task.insert(text(t, "id").to_owned(), i);
            t["updates"] = json!([]);
            t["labels"] = json!([]);
        }
        for edit in rows(
            db,
            "SELECT json_object('task',task,'base',base,'path',path,'published',published) FROM file_edits",
        )? {
            if let Some(i) = by_task.get(text(&edit, "task")) {
                tasks[*i]["edit"] = edit;
            }
        }
        for row in rows(
            db,
            "SELECT json_object('task',task,'label',label) FROM tags",
        )? {
            if let Some(i) = by_task.get(text(&row, "task")) {
                tasks[*i]["labels"]
                    .as_array_mut()
                    .context("Task labels")?
                    .push(row["label"].clone());
            }
        }
        // The board does not have the messages a card waits for, so they come
        // with it.
        for row in rows(
            db,
            "SELECT json_object('task',e.task,'id',w.id,'title',w.title) FROM edge e JOIN between_teammates m ON m.task=e.dependency JOIN work w ON w.id=m.task WHERE w.status!='done'",
        )? {
            if let Some(i) = by_task.get(text(&row, "task")) {
                if tasks[*i]["after_messages"].is_null() {
                    tasks[*i]["after_messages"] = json!([]);
                }
                tasks[*i]["after_messages"]
                    .as_array_mut()
                    .context("Task messages")?
                    .push(json!({"id":row["id"],"title":row["title"]}));
            }
        }
        // Card signals. Counts only; the inspector reads the rows themselves.
        for (key, sql) in [
            (
                "open_reviews",
                "SELECT json_object('task',task,'n',count(*)) FROM records WHERE kind='review' AND state='open' AND task!='' GROUP BY task",
            ),
            (
                "open_followups",
                "SELECT json_object('task',task,'n',count(*)) FROM records WHERE kind='followup' AND state='open' AND task!='' GROUP BY task",
            ),
            (
                "attachments",
                "SELECT json_object('task',p.task,'n',count(*)) FROM material m JOIN posts p ON p.id=m.post WHERE p.task IS NOT NULL AND p.task!='' GROUP BY p.task",
            ),
            (
                "waiting_on",
                "SELECT json_object('task',e.task,'n',count(*)) FROM edge e LEFT JOIN work d ON d.id=e.dependency WHERE d.status IS NULL OR d.status!='done' GROUP BY e.task",
            ),
            (
                "changes_requested",
                "SELECT json_object('task',h.task,'n',1) FROM history h WHERE h.kind='revise' AND h.id=(SELECT max(id) FROM history WHERE task=h.task AND kind IN ('submit','deliver','revise','approve'))",
            ),
        ] {
            for row in rows(db, sql)? {
                if let Some(i) = by_task.get(text(&row, "task")) {
                    tasks[*i][key] = row["n"].clone();
                }
            }
        }
        for row in rows(
            db,
            "SELECT json_object('task',task,'by',actor,'kind',kind,'text',CASE WHEN length(body)>320 THEN substr(body,1,320)||'…' ELSE body END,'time',created,'id',id) FROM history WHERE task!='' AND NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=history.task AND t.visible=0) ORDER BY id DESC LIMIT 512",
        )? {
            if let Some(i) = by_task.get(text(&row, "task")) {
                tasks[*i]["updates"]
                    .as_array_mut()
                    .context("Task activity")?
                    .push(row);
            }
        }
        for r in &receipts {
            if let Some(i) = by_task.get(text(r, "task")) {
                let t = &mut tasks[*i];
                if t["status"] == "review" && t["review_summary"].is_null() {
                    let actor = text(r, "actor");
                    t["review_summary"] = json!(if t["approved"].is_string() {
                        "Accepted • ready to close".to_owned()
                    } else if r["phase"] == "review" {
                        format!("Reviewed by @{actor} • your decision")
                    } else {
                        format!("Submitted by @{actor} • your decision")
                    });
                }
            }
        }
        for row in &jobs {
            if let Some(i) = by_task.get(text(row, "task_id")) {
                let t = &mut tasks[*i];
                t["execution_state"] = row["state"].clone();
                t["job"] = row.clone();
                t["next_action_state"] = json!("ready");
            }
        }
        state["project_id"] = json!(self.id);
        state["stream_id"] = json!(self.stream);
        state["project_name"] = project["name"].clone();
        let mut audit = c["audit"].clone();
        audit["project_id"] = json!(self.id);
        let first = ops::lead(&c).ok().filter(|_| !is_paused);
        #[cfg(windows)]
        let release_manager = release::manager(db).unwrap_or_default();
        #[cfg(not(windows))]
        let release_manager = String::new();
        let runtime = json!({"release_manager":release_manager,"agents":cfg,"looks":c["looks"],"paused":is_paused,"project_id":self.id,"runs":runs,"waiting":waiting::list(db)?,"messages":messages::closed(db,None)?,"jobs":jobs,"link":connection,"limits":c["limits"],"exceptions":c["exceptions"],"responders":{"lead":first,"configured":{"lead":c["lead"],"backup":c["backup"]}},"goal":c["goal"]});
        let folders = rows(
            &self.catalog.db,
            "SELECT json_object('path',f.path) FROM linked_folders f JOIN projects p ON f.project=p.id WHERE p.active=1 ORDER BY f.path",
        )?;
        let panel = decisions::state(db, text(&c, "channel"))?;
        let first = messages
            .iter()
            .find(|m| m["channel"] == c["channel"])
            .and_then(|m| m["id"].as_i64())
            .unwrap_or(i64::MAX);
        let settings = json!({"earlier":earlier(db,text(&c,"channel"),first)?,"worktree_root":c["worktree_root"],"archived_tasks":archived,"panel":panel,"folders":folders,"project_name":project["name"],"repository":project["path"],"project_id":self.id,"sessions":sessions,"closed_chats":closed,"last_session":c["channel"],"materials":materials::library(db)?,"room_folder":self.root,"alerts":c["alerts"],"tools":c["tools"],"access":c["access"]});
        publish(json!({"type":"project_state","data":state}))?;
        publish(json!({"type":"settings","data":settings}))?;
        publish(json!({"type":"runtime_state","data":runtime}))?;
        publish(
            json!({"type":"management","data":{"audit":audit,"projects":projects,"presets":self.presets()?,"usage":usage,"records":records,"receipts":receipts,"activity":tools,"tools":["Tasks","Delegation","Reviews","Check-ins","Goals","Chat","Handoffs","Evidence","Decisions","Memory"]}}),
        )?;
        publish(
            json!({"type":"scene","data":{"project_id":self.id,"agents":people,"interactions":links}}),
        )?;
        publish(json!({"type":"history","messages":messages}))?;
        Ok(())
    }
}
