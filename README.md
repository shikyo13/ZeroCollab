# ZeroCollab

By ZeroTheAbsolute.

https://github.com/user-attachments/assets/61d73fc6-82e7-41cd-bd32-218d66ecb2c3

ZeroCollab is a Windows desktop app for running research and development projects with a team of agents. It stores rooms, tasks, decisions and handoffs locally. The app, provider worker and room tool ship in one installer.

## Run a project

1. A new installation starts with an empty start window. Use its plus tile to create a project, open a folder or restore an archived project. Later ZeroCollab reopens your last project. The logo shows all projects at a glance: whether each team runs, who is at work, how far the work is and what waits for you. Select a tile to open the project, a face to open that agent, or the orange button to open what waits. **Close project** in the project menu returns to the start window, and the team goes on in the background. **Home** shows the current task, queue and what waits for you. Use **Link folder** in **Settings → Projects** to connect a working directory. Linked folders and project history are available to the team. Switching projects keeps the previous team's work running.
2. Sign in to the provider CLIs on this PC. ZeroCollab uses Codex (`codex`), Claude Code (`claude`) and Antigravity (`agy`). A new project has no agents yet. Add them in **Team**. The first one answers your messages and leads the work until you choose someone else in **Settings → Manager**. Choose provider and effort on each agent's card in **Team**, and roles and models in **Settings → Agents**. You can also connect a local chat server. Both places also remove an agent from the project. Its open tasks lose their owner, its messages and history stay, and its worktree is never deleted. Add the same name again to continue there. **Team presets** in **Team** keeps a whole team under a name, with models, effort, roles, looks, lead, backup and who is stopped, for every project on this PC. Choose one when you create a project, or select **Use here** to give the open project that team. Each project gets its own copy, so changing or deleting a preset changes no project.
3. Enter a goal at the bottom of **Board** and select **Start goal**. Without a linked folder, or with **Peer review**, the team needs agents from two providers. For an individual assignment, use **New task**. Agents run with their signed-in tools and can edit files, run commands, start other agents and use provider allowances. Choose **Separate Git worktree per agent** in **Settings → Projects** for persistent branches. Otherwise the team shares the selected folder. On Windows, the agents of all projects together, with every build and test they start, use at most a quarter of the processor. **Settings → General → Processor for agents** changes that share, and the change counts at once.
4. The edge of an open card shows its priority: red for urgent and high, yellow for normal, blue for low and someday. Open a card to inspect progress, steer the next turn, pause or retry. Cards that wait for you open on **Waiting for you**, one list with the questions of your agents and their finished work. Answer, approve or request changes there, and the next card opens. A decision can be undone for a few seconds, and the work it starts begins after that. Reviews and questions your agents ask each other are never on the board and need no approval. You can read them on the same page under **Between teammates**. If nobody can answer one, it waits for you there: send it again or drop it. Delete removes a card from the queue and board. Use Undo to restore it with its dependencies. Use **History → Records** to search older decisions, notes and results. **History → Attempts** shows the prompts, public answers and tool records the CLI provided. A requested model can differ from what the provider reports. Missing provider metadata stays unverified.
5. Closing the window during active or scheduled work minimizes ZeroCollab. Start it again, or select it in the taskbar, to bring the window back. To stop, use **Pause** or choose **Quit and interrupt work** in the project menu. A previously connected local team resumes its queue on restart. Check interrupted jobs for missing results before retrying.

To run the queue on a second computer, start the installed `zc-provider.exe --serve-room PRIVATE_IP:0` with the worker’s private IP address and the project as its working directory. The worker uses the current folder or `ZEROCOLLAB_WORKSPACE` and its own signed-in clients. In **Settings → Work queue → Network worker** on the project computer, paste the trusted worker’s one-use invitation within three minutes. Select **Stay available for new work** to connect before starting a goal, then **Connect worker**. Project tools reach the original room. Files stay on their respective computers. On Windows, the worker keeps to the share of the processor chosen in ZeroCollab on its own computer, or to a quarter.

In **Live**, select an agent or a handoff to open its task. The progress bar counts completed cards.

In **Chat**, type `@` to choose teammates anywhere in a message. Mention several people to send them the same message. Enter or Ctrl+Enter sends it. Shift+Enter starts a new line.

Choose **Chat → More → Shared browser** to open a page with the team. Select **Take control** to interact, **Release** to hand the page back, **Attach screenshot** to add the current view to your draft or **Stop** to close the project browser. The shared browser uses a temporary Edge, Chrome or Chromium profile. **Web research** opens a separate private window.

Agents can navigate, inspect elements, enter text, operate controls and manage tabs with `room_browser`. Screenshots appear in project chat and include an `image_url` that works with `room_image` and `room_markup`.

Use a team decision in **Chat** for independent positions, critiques, a proposal and votes. A project supervisor can also call a panel for a consequential decision. The room withholds each round's submissions until reveal. This separates ordinary delivery between participants sharing your account and files. Anyone with direct access to the local database can read its contents.

## Looks

ZeroCollab has two looks, **Comic** and **Console**. The key beside the light and motion keys switches between them: **Console look** in the comic and **Comic look** on the console. Each look has a light and a dark version. The motion key stops all animation, and ZeroCollab remembers it. Your projects, tasks and chats are the same in both looks.

## Existing projects

Upgrades retain Rust project data. The default location is `%LOCALAPPDATA%\ZeroCollab`. In **Settings → Projects → Import project or chat**, choose the earlier project folder to include its decision log and archived tasks, or select a database or coordination export. Use an empty, paused project for a project import. You can add a Codex or Claude JSONL conversation separately. Keep the original files. Import copies historical records and leaves old jobs, logins and approval rights inactive.

## ZeroCollab updates

In **Team**, select **Release manager** on one agent to grant permission. Selecting another agent transfers it. Select the current manager again to revoke it. The grant covers ZeroCollab itself. Stop cancels queued updates.

Use `room_review` with the full Git commit as the revision. The author can submit the approved change with `room_release check` and read status. The release manager can build the reviewed commit, rehearse the MSI in a temporary folder, request installation, verify the installed files and roll back to the immediately previous installation. An update restarts ZeroCollab after active turns finish.

## Build on Windows x64

Use Rust 1.94 or later with the MSVC toolchain, Windows build tools, CMake and WiX. From the repository root, run the following in PowerShell.

```powershell
cargo test --locked --release
cargo build --locked --release
wix build -arch x64 -bindpath build/cargo/release -bindpath . -intermediatefolder build/cargo/wix -pdbtype none -o build/ZeroCollab-1.2.1-x64.msi installer.wxs
```

`cargo run --release --locked` starts the desktop during development. Build all binaries before using provider workers. Live account and installed UI checks are opt-in.

For a separate build drive, set `CARGO_TARGET_DIR` and use its `release` folder as the WiX bind path and its `wix` folder for intermediates. Reuse that folder on each build so WiX replaces its cabinet. `ZC_TEST_TEMP` selects a directory for disposable test rooms. `ZC_EVIDENCE` selects the parent folder for retained live test records. Keep both outside the checkout.

[Source map](Docs/INDEX.md) · [Archived pre-Rust release 0.1.9](https://github.com/shikyo13/ZeroCollab/tree/archive/pre-rust-0.1.9)
