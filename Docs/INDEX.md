# ZeroCollab

[Running a project and building the app](../README.md)

| Area | Source |
| --- | --- |
| Desktop and project settings | [Startup](../src/main.rs), [one window for each room](../src/one_window.rs), [interface](../src/studio/) |
| Pages | Each page gathers its facts and applies what was pressed, then the look draws it: [all projects and the start window](../src/studio/projects.rs), [Home](../src/studio/home.rs), [Board](../src/studio/board_view.rs), [task](../src/studio/task.rs) and its [form](../src/studio/task_form.rs), [priorities and their colors](../src/studio/priority.rs), [what waits for you](../src/studio/review.rs), [Chat](../src/studio/chat.rs), [Live](../src/studio/stage.rs), [Files](../src/studio/files.rs), [Team](../src/studio/team.rs), [removing a teammate](../src/studio/leave.rs) and [team presets](../src/studio/presets.rs), [what a team still needs](../src/studio/start.rs), [History](../src/studio/history.rs) with its [turn log](../src/studio/turn_log.rs), [settings](../src/studio/preferences.rs), [work queue](../src/studio/queue.rs), [status monitor](../src/studio/monitor.rs) |
| Shared drawing | [Text, keys, fields and dialogs](../src/studio/design.rs), [how a look restyles standard controls](../src/studio/looks.rs), [fonts and licences](../src/studio/fonts/), [font subsets](../art/fonts.py) |
| Comic look | [Drawing pieces](../src/studio/comic.rs), [pages](../src/studio/comic/), [robot poses](../src/studio/poses.rs) |
| Console look | [Drawing pieces](../src/studio/console.rs), [hardware parts](../src/studio/console/sheet.rs), [pages](../src/studio/console/) |
| Motion | [Shared movements](../src/studio/motion.rs), [how robots move](../src/studio/poses/rig.rs), [page turn](../src/studio/page_turn.rs), [cards that flip](../src/studio/turning.rs), [cards that change column](../src/studio/board_motion.rs), [approval splash](../src/studio/cheer.rs), [confirmations that go by themselves](../src/studio/confirm.rs), [displays lighting up](../src/studio/console/warm.rs) |
| Artwork | [Pose cut-outs](../art/poses.py), [their eyes](../art/eyes.py), [head cut-outs](../art/heads.py), [3D heads](../art/crew.py), [console materials](../art/materials.py), [jog wheel](../art/console.py) |
| Durable work | [Rooms](../src/room.rs), [queue](../src/room_scheduler.rs), [handing out work](../src/room_handout.rs), [changes](../src/room_ops.rs), [joining, leading and leaving the team](../src/room_members.rs), [team presets](../src/room_presets.rs), [what a team needs to start](../src/room_start.rs), [what waits for the owner](../src/room_waiting.rs) |
| Research record | [Decisions](../src/room_decisions.rs), [material](../src/room_materials.rs), [backups](../src/room_backup.rs) |
| Tools | [Providers](../src/providers.rs), [starting their programs](../src/runner.rs), [the share of the processor they may use](../src/limit.rs), [workers](../src/bin/), [agent skills](../agent-skills/) |
| Verification and distribution | [Tests](../tests/), [room tests](../src/room_tests.rs), [Windows installer](../installer.wxs) |
