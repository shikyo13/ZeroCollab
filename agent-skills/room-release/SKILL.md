---
name: room-release
description: Use when a change is ready to ship, or after a release installs.
version: 5
---

# Releases

Use room_release for ZeroCollab itself. Keep the package version in Cargo.toml, Cargo.lock and installer.wxs aligned. A review names the full Git commit as its revision.

1. As the change author, submit check with the linked repository, base, commit and reviews. Read status with the returned ID. The team can also read intake.
2. As the assigned release manager, use stage with repository, commit and reviews. Rehearse the resulting release_id and manifest_sha. Check status for the installed manifest_sha.
3. Use request with release_id, manifest_sha, expected_manifest_sha and an idempotency_key. Save the deployment_id and finish the turn so the app can restart. Reuse the same key for a retry of that request.
4. After restart, use verify with deployment_id. Record the observed result on the task. Rollback uses expected_manifest_sha and an idempotency_key and targets the immediately previous installation.

The owner grants or revokes release management in Team. Stop takes precedence.
