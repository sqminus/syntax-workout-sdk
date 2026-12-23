---
name: verify-syntax-workout-sdk
description: Verify workout parsing, editing, import, CLI persistence and native bindings in an isolated vault after SDK changes.
---

From the repo root in Codex, Claude or Cursor, run
`bash .agents/skills/verify-syntax-workout-sdk/scripts/verify-syntax-workout-sdk.sh`.
Use Bash, Git, pinned Rust, Python 3.12 and Node 22 on Linux or macOS.
Cargo needs cached dependencies or network access. On macOS install Swift for host parity.

1. **Launch** prints a fresh evidence path, copies the push-day fixture and builds the CLI and native modules in `target/debug`.
2. **Doctor** records the revision and tool versions and runs the built CLI.
3. **Drive** checks the [feature maps](features/README.md). Every vault command passes an explicit scratch path. A failed assertion stops the run.
4. **Evidence** includes phase logs, JSON responses, serialized Markdown and SHA-256 values. Read `summary.json` and `status` for the final outcome. Check the last phase log on failure. A skipped Swift check leaves host parity unverified.
5. **Cleanup** removes only the marked work directory on exit. Evidence and Cargo caches remain. After a hard interruption run `bash .agents/skills/verify-syntax-workout-sdk/scripts/cleanup.sh "$run"` with the printed absolute path.

Run `just l1` separately for the workspace gate.
