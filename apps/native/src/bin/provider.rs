fn main() -> anyhow::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let room = match args.next().as_deref().and_then(|v| v.to_str()) {
        Some("--local-chat") => {
            use std::io::Read;
            use zerocollab::providers::{MAX_FRAME, local_chat};
            anyhow::ensure!(args.next().is_none(), "Unexpected arguments");
            let mut buf = Vec::new();
            std::io::stdin()
                .lock()
                .take(MAX_FRAME as u64 + 1)
                .read_to_end(&mut buf)?;
            anyhow::ensure!(buf.len() <= MAX_FRAME, "Oversized local request");
            let frame = serde_json::from_slice(&buf)?;
            let reply =
                local_chat(&frame).unwrap_or_else(|e| serde_json::json!({"error":e.to_string()}));
            serde_json::to_writer(std::io::stdout().lock(), &reply)?;
            return Ok(());
        }
        Some("--serve-room") => {
            let address = args
                .next()
                .and_then(|v| v.into_string().ok())
                .ok_or_else(|| anyhow::anyhow!("Provide a private IP:port"))?;
            anyhow::ensure!(args.next().is_none(), "Unexpected arguments");
            return zerocollab::bridge::network::host(&address);
        }
        Some("--stdio") => false,
        Some("--room-stdio") => true,
        _ => anyhow::bail!("Use the ZeroCollab pairing command to start a worker"),
    };
    anyhow::ensure!(args.next().is_none(), "Unexpected arguments");
    zerocollab::bridge::worker_mode(room)
}
