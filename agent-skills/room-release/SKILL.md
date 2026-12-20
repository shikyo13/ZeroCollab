---
name: room-release
description: Use when a change is ready to ship, or after a release installs.
version: 5
---

# Releases

1. Merge the reviewed change when authorized. Keep the package version in Cargo.toml, Cargo.lock and installer.wxs aligned.
2. Follow the Windows build commands in README.md from the repository root. Package the app, provider worker, room tool and pairing script in one ZeroCollab MSI.
3. Check the installed change and record the result on the task. Keep room data and credentials out of the installer and out of Git.

The pre-Rust release is archived. Do not rebuild it or maintain a second app.
