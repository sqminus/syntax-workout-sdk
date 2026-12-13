# AGENTS.md

Rust core with napi, Python and Swift bindings. Default branch: `master`.
Toolchains are pinned in `rust-toolchain.toml` and `bindings/swift/toolchain.toml`.

## Quick Entry (mise + just)

`.mise.toml` pins `just` 1.59.0, Node 22, and Python 3.12. Rust 1.100.0 stays in `rust-toolchain.toml` (rustup). Swift 6.3.3 stays in `bindings/swift/toolchain.toml`. The napi CI job installs Node 20 for npm; the Rust job installs Node 22 because workspace tests run the TypeScript oracle.

    mise install
    just --list
    just l0
    just l1

`just l0` is the fast inner loop. `just l1` and `just verify` run fmt, lint, doc, test, ci-lints, and catalog-test. The raw commands below stay the source of truth.

## Commands (`.github/workflows/ci.yml` is the source of truth)

    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets --all-features -- -D warnings
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
    cargo test --workspace --all-features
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
- Do not edit `publish.yml`, secrets or branch protection. Do not publish.
- Binary release assets come from `.github/workflows/release-artifacts.yml` and must not be added to `publish.yml`.
