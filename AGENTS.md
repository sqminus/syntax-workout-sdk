# AGENTS.md

Rust core with napi, Python, Swift, and Kotlin bindings. Default branch: `master`.
Toolchains are pinned in `rust-toolchain.toml` and `bindings/swift/toolchain.toml`.

## Quick Entry (mise + just)

`.mise.toml` pins `just` 1.59.0, Node 22, and Python 3.12. Rust 1.100.0 stays in `rust-toolchain.toml` (rustup). Swift 6.3.3 stays in `bindings/swift/toolchain.toml`. The napi CI job installs Node 20 for npm; the Rust job installs Node 22 because workspace tests run the TypeScript oracle.

    mise install
    just --list
    just l0                   # L0: cargo fmt, hygiene gates, workspace tests
    just l1                   # L1: l0 + clippy + rustdoc + ci-lints + catalog-test
    bash scripts/verify l0    # fallback when `just` is not installed
    bash scripts/verify l1

`just l0` is the fast inner loop. `just l1` and `just verify` run fmt, lint, doc, test, hygiene, ci-lints, and catalog-test. The raw commands below stay the source of truth.

## Code map

Paths are repo-relative; `scripts/verify_lib/code_map.py` fails if any path here goes missing.

- `crates/core/src/lib.rs`, `crates/core/src/stats.rs`, `crates/core/src/builder.rs` — core workout tree types, 1RM/volume stats, and builders.
- `crates/markdown/src/lib.rs`, `crates/markdown/src/parse.rs`, `crates/markdown/src/edit.rs` — source-preserving `.workout.md` parser and editor.
- `crates/markdown/src/plan.rs`, `crates/markdown/src/routine.rs`, `crates/markdown/src/goals.rs`, `crates/markdown/src/schedule.rs` — `next.md`, `programs/*.md`, `goals.md`, and `schedule.md` parsers and renderers.
- `crates/import/src/lib.rs`, `crates/import/src/model.rs`, `crates/import/src/read.rs` — CSV/JSON workout importers and conflict-checked import planner.
- `crates/cli/src/lib.rs`, `crates/cli/src/mcp.rs`, `crates/cli/src/vault.rs`, `crates/cli/src/validate.rs` — `syntax` CLI, MCP server, vault index, and validator.
- `bindings/swift/src/lib.rs`, `bindings/swift/src/planning.rs`, `bindings/swift/src/report.rs` — UniFFI value API for Swift and Kotlin.
- `bindings/kotlin/build-android.sh`, `bindings/kotlin/uniffi.toml` — Android UniFFI build configuration.
- `bindings/napi/src/lib.rs`, `bindings/python/src/lib.rs` — Node.js (napi-rs) and Python (PyO3) bindings.
- `scripts/verify`, `scripts/verify_lib/comment_hygiene.py`, `scripts/verify_lib/source_hygiene.py`, `scripts/verify_lib/size_gate.py`, `scripts/verify_lib/committed_binaries.py`, `scripts/verify_lib/code_map.py` — L0/L1 runner and static quality gates.
- `scripts/size-gate-allowlist.json` — ratcheted caps for legacy oversized files and functions (may only shrink).

## Style rules

- Comments explain why, not what. Prefer a clearer name or smaller function over a comment. `scripts/verify_lib/comment_hygiene.py` enforces both slop bans (banners, numbered steps, commented-out code, bare suppressions) and the comment allowlist (`///`/`//!`, license, issue/URL, rule-named directive, or `WHY:`/`SAFETY:`/`INVARIANT:`/`WORKAROUND:`) repo-wide across all code and config files with zero diff-only exceptions.
- Production source (`crates/*/src/`, `bindings/*/src/`) must not contain card/checklist IDs (`SYN-Nxx`, `CT-Nxx`, `B-xxx`), hardcoded 40-char commit SHAs, or process wording (`Surveyor`, `Shipwright`, `verifier`, `device gate`, `device result`). Enforced by `scripts/verify_lib/source_hygiene.py`.
- New production files must be ≤400 lines and functions ≤50 lines (`scripts/verify_lib/size_gate.py`). Grandfathered legacy entries in `scripts/size-gate-allowlist.json` may only shrink, never grow.
- Workspace Clippy forbids `unsafe`, bare `#[allow(...)]` (use `#[expect(..., reason = "...")]`), `dbg!`, `todo!`, `unimplemented!`, `.unwrap()`, and `.expect()` in production code (`clippy.toml` permits `.unwrap()` and `.expect()` in `#[cfg(test)]`).

## Commands (`.github/workflows/ci.yml` is the source of truth)

    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets --all-features -- -D warnings
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
    cargo test --workspace --all-features
    bash scripts/verify hygiene
    cd bindings/napi && npm install && npm run build && npm test
    cd bindings/python && python -m venv .venv && .venv/bin/pip install maturin pytest \
      && .venv/bin/maturin develop && .venv/bin/pytest tests/
    bash bindings/swift/scripts/install-swift.sh && bash bindings/swift/scripts/check.sh
    bash bindings/swift/scripts/build-xcframework.sh   # macOS only
    python3 .github/scripts/check-ci-lints.py --self-test
    python3 .github/scripts/check-ci-lints.py
    python3 .github/scripts/check-artifact-manifest.py --self-test
    python3 -m unittest catalog/test_sync_catalog.py

## Hard rules

- `check.sh` must pass: regenerated Swift must match `bindings/swift/generated/`.
- Never commit compiled libraries or archives (`.xcframework`, `.so`, `.a`, `.dylib`, `.dll`, `.node`, `.whl`); enforced by `scripts/verify_lib/committed_binaries.py`.
- Do not edit `publish.yml`, secrets or branch protection. Do not publish.
- Binary release assets come from `.github/workflows/release-artifacts.yml` and must not be added to `publish.yml`.

## verify-syntax-workout-sdk

Run `bash .agents/skills/verify-syntax-workout-sdk/scripts/verify-syntax-workout-sdk.sh`
for the scratch-vault and bindings journeys. Claude and Cursor link to the same skill.
Use `just l1` or `bash scripts/verify l1` for the local gate.
When SDK behaviour, CLI flags, formats or bindings change, run
`/maintain-verification-skill` and update the skill’s feature maps and drive
scripts in the same PR.
