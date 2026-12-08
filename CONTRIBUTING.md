# Contributing

Thanks for helping. Bug reports and pull requests are welcome on GitHub.

## Setup

- Rust is pinned in [`rust-toolchain.toml`](rust-toolchain.toml); `rustup`
  installs it on first use. Add the lint tools once:
  `rustup component add rustfmt clippy`. The crates support Rust 1.89 and
  later (`rust-version` in [`Cargo.toml`](Cargo.toml)); do not use newer std
  APIs without raising it.
- Python 3.12 builds the PyO3 binding. PyO3 0.23 rejects Python 3.14+, so point
  Cargo at 3.12 when your default `python3` is newer:
  `export PYO3_PYTHON=$(command -v python3.12)`.
- Node.js 22 for `bindings/napi`.
- Swift checks run on macOS; the Swift and UniFFI pins are in
  [`bindings/swift/toolchain.toml`](bindings/swift/toolchain.toml).

## Checks

CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)) is the source of
truth. Run what your change touches before opening a pull request:

```sh
# Rust
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
cargo test --workspace --all-features

# Node.js
cd bindings/napi && npm install && npm run build && npm test

# Python
cd bindings/python && python3.12 -m venv .venv \
  && .venv/bin/pip install maturin pytest \
  && .venv/bin/maturin develop && .venv/bin/pytest tests/

# Swift (macOS)
bash bindings/swift/scripts/check-host.sh

# CI scripts and catalog
python3 .github/scripts/check-ci-lints.py --self-test   # needs PyYAML, see .github/requirements-ci-lint.txt
python3 .github/scripts/check-ci-lints.py
python3 .github/scripts/check-artifact-manifest.py --self-test
python3 -m unittest catalog/test_sync_catalog.py
```

## Rules

- **Formats are contracts.** Do not change the serialized JSON of
  `syntax-workout-core`, the `.workout.md` grammar, or the N-API, PyO3, and
  UniFFI signatures without a changelog entry that calls out the break.
- **Generated code is checked in.** `bindings/swift/generated/` must match what
  `check-host.sh` regenerates; commit the regenerated files with the change.
  `bindings/napi/generated/*.ts` is rewritten by `cargo test` (the `ts` feature
  of `syntax-workout-core`); commit it too. Keep `bindings/napi/index.d.ts` and
  `bindings/python/syntax_workout_sdk.pyi` in sync with the exported functions.
- **Lints are shared.** Every crate uses `[workspace.lints]`: no `unsafe`, and
  public items need docs. Prefer fixing a lint to `#[allow]`; when an allow is
  needed, add a one-line reason.
- **Fixtures and evidence stay.** Do not delete `evidence/` or test fixtures.
- Release workflows are maintained separately from feature changes.

## Release dry run

Push a `release/<version>` branch to run the **Publish** workflow in dry-run
mode. It checks the package versions, builds and tests the native Node.js
targets, installs the npm tarball and Python distributions, and dry-runs the
crate upload. The workflow also supports manual dispatch after it is on the
default branch. Pushing a matching `v<version>` tag runs the checks and then
uploads the verified packages to the registries.

## Pull requests

- Branch from `master` and keep each pull request to one logical change.
- Add or update tests, and add a line under `## Unreleased` in
  [`CHANGELOG.md`](CHANGELOG.md) for user-visible changes.
- Write commit messages in the imperative mood, e.g. `Add Hevy superset ids`.

By contributing, you agree that your work is dual-licensed under
[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), as the project is.
