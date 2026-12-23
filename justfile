# Local entrypoints for the commands in AGENTS.md.
# CI source of truth: .github/workflows/ci.yml

set shell := ["bash", "-euo", "pipefail", "-c"]

# List available recipes.
default:
    @just --list

# Fast inner loop: cargo fmt, static hygiene gates, then workspace tests.
l0: fmt hygiene test

# fmt, lint, doc, test, hygiene, ci-lints, and catalog-test.
l1: fmt lint doc test hygiene ci-lints catalog-test

# Alias of l1.
verify: l1

# Static quality gates (comment-hygiene, source-hygiene, size-gate, committed-binaries, code-map).
hygiene:
    bash scripts/verify hygiene

# cargo fmt --all -- --check
fmt:
    cargo fmt --all -- --check

# cargo clippy --workspace --all-targets --all-features -- -D warnings
lint:
    cargo clippy --workspace --all-targets --all-features -- -D warnings

# RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps

# cargo test --workspace --all-features
test:
    cargo test --workspace --all-features

# CI lint self-test, workflow lint, and artifact-manifest self-test.
ci-lints:
    python3 .github/scripts/check-ci-lints.py --self-test
    python3 .github/scripts/check-ci-lints.py
    python3 .github/scripts/check-artifact-manifest.py --self-test

# python3 -m unittest catalog/test_sync_catalog.py catalog/test_localize.py
catalog-test:
    python3 -m unittest catalog/test_sync_catalog.py catalog/test_localize.py

# cd bindings/napi && npm install && npm run build && npm test
bindings-napi:
    cd bindings/napi && npm install && npm run build && npm test

# Python binding: venv, maturin develop, pytest.
bindings-py:
    cd bindings/python && python -m venv .venv && .venv/bin/pip install maturin pytest && .venv/bin/maturin develop && .venv/bin/pytest tests/

# Swift binding check. macOS runs check-host.sh (CI swift-host). Other hosts run install-swift.sh and check.sh (CI swift).
swift-check:
    #!/usr/bin/env bash
    set -euo pipefail
    if [[ "$(uname -s)" == "Darwin" ]]; then
        bash bindings/swift/scripts/check-host.sh
    else
        bash bindings/swift/scripts/install-swift.sh
        bash bindings/swift/scripts/check.sh
    fi

# bash bindings/swift/scripts/build-xcframework.sh (macOS only)
swift-xcframework:
    bash bindings/swift/scripts/build-xcframework.sh
