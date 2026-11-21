# AGENTS.md

Rust core with napi, Python and Swift bindings. Default branch: `master`.
Toolchains are pinned in `rust-toolchain.toml` and `bindings/swift/toolchain.toml`.

## Commands (`.github/workflows/ci.yml` is the source of truth)

    cargo test --workspace
    cd bindings/napi && npm install && npm run build && npm test
    cd bindings/python && python -m venv .venv && .venv/bin/pip install maturin pytest \
      && .venv/bin/maturin develop && .venv/bin/pytest tests/
    bash bindings/swift/scripts/install-swift.sh && bash bindings/swift/scripts/check.sh
    bash bindings/swift/scripts/build-xcframework.sh   # macOS only
    python3 .github/scripts/check-ci-lints.py --self-test
    python3 .github/scripts/check-ci-lints.py
    python3 .github/scripts/check-artifact-manifest.py --self-test

## Hard rules

- No private source.
- You may read `yuanjiadesu/syntax@9d25420` outside this repository as a behaviour reference; do not copy or translate it into this repository.
- Read-only checkout recipe: `git clone https://github.com/yuanjiadesu/syntax.git ~/ref/syntax-9d25420`, then `git -C ~/ref/syntax-9d25420 checkout --detach 9d25420`. Never add or commit that tree into this repository. Optionally run `chmod -R a-w ~/ref/syntax-9d25420`.
- `check.sh` must pass: regenerated Swift must match `bindings/swift/generated/`.
- Do not edit `publish.yml`, secrets or branch protection. Do not publish.
