use zerocollab::{protocol, transport::Run};

fn main() -> anyhow::Result<()> {
    #[cfg(feature = "desktop")]
    if std::env::args().nth(1).as_deref() == Some("--journal") {
        return journal(std::env::args().skip(2));
    }
    if std::env::args().nth(1).as_deref() == Some("--tools") {
        println!("{}", protocol::project_tools());
        return Ok(());
    }
    let run = Run::from_env()?;
    if std::env::args().nth(1).as_deref() == Some("--call") {
        let name = std::env::args()
            .nth(2)
            .ok_or_else(|| anyhow::anyhow!("Usage: --call TOOL [JSON], or pipe JSON on stdin"))?;
        let args = if let Some(arg) = std::env::args().nth(3) {
            serde_json::from_str(&arg)?
        } else {
            serde_json::from_reader(std::io::stdin().lock())?
        };
        let args = protocol::arguments(&name, args)?;
        let answer = run.send(&name, &args, 0)?;
        println!("{answer}");
        return Ok(());
    }
    protocol::serve(&run, std::io::stdin().lock(), std::io::stdout().lock())
}

#[cfg(feature = "desktop")]
fn journal(mut args: impl Iterator<Item = String>) -> anyhow::Result<()> {
    use rusqlite::{Connection, OpenFlags};
    use std::io::Write;
    let db = Connection::open_with_flags(
        std::env::var_os("ZEROCOLLAB_JOURNAL")
            .ok_or_else(|| anyhow::anyhow!("Run from a ZeroCollab project turn"))?,
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let kind = args.next().unwrap_or_else(|| "history".to_owned());
    let query = match kind.as_str() {
        "tasks" => {
            "SELECT json_object('id',w.id,'title',w.title,'owner',w.owner,'status',w.status,'details',w.details,'next',w.next,'parent',s.parent) AS doc FROM work w LEFT JOIN subtasks s ON w.id=s.child WHERE w.id NOT IN (SELECT task FROM chat_dispatch)"
        }
        "history" => {
            "SELECT json_object('id',id,'task',task,'by',actor,'kind',kind,'body',body,'at',created) AS doc FROM history WHERE task NOT IN (SELECT task FROM panel_turns WHERE visible=0) ORDER BY id"
        }
        "posts" => {
            "SELECT json_object('id',id,'channel',channel,'by',actor,'kind',kind,'task',task,'body',body,'at',created) AS doc FROM posts WHERE NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=posts.task AND t.visible=0) ORDER BY id"
        }
        "records" => {
            "SELECT json_object('id',id,'by',actor,'kind',kind,'task',task,'text',body,'state',state,'result',result,'reference',ref,'at',created) AS doc FROM records WHERE NOT EXISTS(SELECT 1 FROM panel_turns t WHERE t.task=records.task AND t.visible=0) ORDER BY id"
        }
        "turns" => {
            "SELECT json_object('id',id,'run',run,'by',actor,'task',task,'turn',turn,'phase',phase,'reason',reason,'at',created,'data',json_remove(data,'$.reply.key')) AS doc FROM receipts WHERE task NOT IN (SELECT task FROM panel_turns WHERE visible=0) ORDER BY id"
        }
        "prompts" => {
            "SELECT json_object('id',rowid,'run',run,'by',actor,'model',model,'effort',effort,'task',task,'prompt',prompt,'error',error,'saved',json_remove((SELECT data FROM pending_replies p WHERE p.token=attempts.token),'$.reply.key'),'at',started) AS doc FROM attempts WHERE task NOT IN (SELECT task FROM panel_turns WHERE visible=0) ORDER BY rowid"
        }
        "tools" => {
            "SELECT json_object('id',e.id,'attempt',a.rowid,'run',a.run,'by',a.actor,'task',a.task,'tool',e.label,'event',json(e.event),'at',e.created) AS doc FROM tool_events e JOIN attempts a ON e.token=a.token WHERE a.task NOT IN (SELECT task FROM panel_turns WHERE visible=0) ORDER BY e.id"
        }
        _ => anyhow::bail!("Choose tasks, history, posts, records, turns, prompts or tools"),
    };
    let needle = args.collect::<Vec<_>>().join(" ");
    let mut statement = db.prepare(&format!(
        "SELECT doc FROM ({query}) WHERE ?1='' OR instr(lower(doc),lower(?1))>0"
    ))?;
    let mut rows = statement.query([needle])?;
    let mut stdout = std::io::BufWriter::new(std::io::stdout().lock());
    while let Some(row) = rows.next()? {
        writeln!(stdout, "{}", row.get_ref(0)?.as_str()?)?;
    }
    stdout.flush()?;
    Ok(())
}
