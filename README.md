# ZeroCollab

By ZeroTheAbsolute.

ZeroCollab is a Windows desktop app for running research and development projects with a team of agents. It stores rooms, tasks, decisions and handoffs locally. The app, provider worker and room tool ship in one installer.

## Run a project

1. Open **ZeroCollab**. In **Project settings → Projects**, create or choose a project and link its working folder.
2. Sign in to the provider CLIs you want to use on this PC. ZeroCollab looks for Codex (`codex`), Claude Code (`claude`) and Antigravity (`agy`). Under **Agents**, add specialists with distinct handles, roles and optional model IDs. Availability depends on each account.
3. Under **Goals**, choose an owner and describe the outcome, constraints, evidence and completion criteria. Select **Queue project goal**. Leave turns at zero to continue until completion, a blocker or a stop.
4. In **Work queue**, select **Resume project** if paused, then **Run in folder**. Project turns can edit files, run commands, use configured tools and consume provider allowances. Choose a working folder you trust. Agents share that folder.
5. Keep the app open to run the queue. Check **Activity** for turn history. Add direction as the work evolves, or use **Stop all**. After reopening, check the queue, retry interrupted work and reconnect in the original folder.

Use **Decisions** for independent positions and challenges when a conclusion needs review. Ordinary work can continue without a vote. **Start goal** under **Discussion only** is for collaboration without access to a project folder.

## Existing projects

Upgrades keep existing Rust workspace data in place. A new installation uses `%LOCALAPPDATA%\ZeroCollab`. To copy an older project's tasks and notes, open an empty, stopped project and choose **Projects → Import an earlier project**. Keep the original database. The importer leaves it unchanged and does not transfer logins, queued jobs or approvals.

## Build on Windows x64

Use Rust 1.94 or later with the MSVC toolchain, Windows build tools, CMake and WiX. From the repository root, run the following in PowerShell.

```powershell
cargo test --locked --release
cargo build --locked --release
wix build -arch x64 -bindpath build/cargo/release -bindpath . -pdbtype none -o build/ZeroCollab-0.9.0-x64.msi installer.wxs
```

`cargo run --release --locked` starts the desktop during development. Build all binaries before using provider workers. Live account and installed UI checks are opt-in.

[Source map](Docs/INDEX.md) · [Archived pre-Rust release 0.1.9](https://github.com/shikyo13/ZeroCollab/tree/archive/pre-rust-0.1.9)
