use zerocollab::{protocol, transport::Run};

fn main() -> anyhow::Result<()> {
    let run = Run::from_env()?;
    protocol::serve(&run, std::io::stdin().lock(), std::io::stdout().lock())
}
