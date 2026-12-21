# ZeroCollab

[Running a project and building the app](../README.md) · [Approved completion plan](COMPLETION-PLAN.md) · [Product requirements and progress](PRODUCT.md)

| Area | Source |
| --- | --- |
| Desktop and project settings | [Startup](../src/main.rs), [interface](../src/studio/) |
| Durable work | [Rooms](../src/room.rs), [queue](../src/room_scheduler.rs), [changes](../src/room_ops.rs) |
| Research record | [Decisions](../src/room_decisions.rs), [material](../src/room_materials.rs), [backups](../src/room_backup.rs) |
| Tools | [Providers](../src/providers.rs), [workers](../src/bin/), [agent skills](../agent-skills/) |
| Verification and distribution | [Tests](../tests/), [room tests](../src/room_tests.rs), [Windows installer](../installer.wxs) |

## Engineering method

- Prefer Rust for new code unless the platform requires another language.
- Use Linework (`lw`) for file operations. Read the owning code before changing it.
- Start from a first-principles bound and predict before measuring. Check the reference against a planted fault. Use machine code and counters for hot paths. Classify limits and challenge the result after each run. The research hub's `topics/own-stack-method.md` describes the full method.
