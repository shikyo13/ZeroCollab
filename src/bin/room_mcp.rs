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
    if std::env::args().nth(1).as_deref() == Some("--call") {
        let name = std::env::args()
            .nth(2)
            .ok_or_else(|| anyhow::anyhow!("Usage: --call TOOL [JSON], or pipe JSON on stdin"))?;
        let args = if let Some(arg) = std::env::args().nth(3) {
            serde_json::from_str(&arg)?
        } else {
            serde_json::from_reader(std::io::stdin().lock())?
        };
        #[cfg(feature = "desktop")]
        if name == "team_handoff" {
            println!("{}", zerocollab::providers::stage_team_handoff(&args)?);
            return Ok(());
        }
        let run = Run::from_env()?;
        let args = protocol::arguments(&name, args)?;
        let answer = run.send(&name, &args, 0)?;
        println!("{answer}");
        return Ok(());
    }
    protocol::serve(&Run::from_env()?, std::io::stdin().lock(), std::io::stdout().lock())
}

#[cfg(feature = "desktop")]
fn journal(mut args: impl Iterator<Item = String>) -> anyhow::Result<()> {
    use rusqlite::{Connection, OpenFlags};
    use std::io::Write;
    let kind = args.next().unwrap_or_else(|| "history".to_owned());
    let needle = args.collect::<Vec<_>>().join(" ");
    let query = zerocollab::workspace::room::agent::journal_sql(&kind)?;
    let path = std::path::PathBuf::from(
        std::env::var_os("ZEROCOLLAB_JOURNAL")
            .ok_or_else(|| anyhow::anyhow!("Run from a ZeroCollab project turn"))?,
    );
    if zerocollab::transport::is_relay(&path) {
        let response = Run::from_env()?.send(
            "room_read",
            &serde_json::json!({"section": format!("journal/{kind}"), "query":needle}),
            0,
        )?;
        let mut out = std::io::BufWriter::new(std::io::stdout().lock());
        for item in response["items"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("Missing project record"))?
        {
            writeln!(out, "{item}")?;
        }
        out.flush()?;
        return Ok(());
    }
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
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
