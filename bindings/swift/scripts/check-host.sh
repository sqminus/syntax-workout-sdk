#!/usr/bin/env bash
# Host-side binding checks that do not need the Linux .so toolchain.
# Regenerates Swift from the host dynamic library and diffs it against
# bindings/swift/generated, then compares the Rust and Swift boundary reports.
# macOS uses libsyntax_workout_uniffi.dylib and DYLD_LIBRARY_PATH.
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "check-host.sh runs on macOS. The Linux .so build stays in check.sh." >&2
  exit 1
fi

HERE=$(cd "$(dirname "$0")" && pwd)
SWIFT_DIR=$(cd "$HERE/.." && pwd)
ROOT=$(cd "$SWIFT_DIR/../.." && pwd)
PIN="$SWIFT_DIR/toolchain.toml"

pin() {
  grep -E "^$1 = " "$PIN" | head -1 | sed -E 's/^[^=]*= *"([^"]*)".*/\1/'
}

rust_pin=$(pin rust)
uniffi_pin=$(pin uniffi)

cd "$ROOT"

rustc --version
swift --version | head -1
rustc --version | grep -q " $rust_pin "
grep -q "version = \"=$uniffi_pin\"" "$SWIFT_DIR/Cargo.toml"
grep -q "channel = \"$rust_pin\"" "$ROOT/rust-toolchain.toml"

cargo test -p syntax-workout-uniffi
cargo build -p syntax-workout-uniffi
cargo build -p syntax-workout-uniffi --features cli --bin uniffi-bindgen

target_dir="${CARGO_TARGET_DIR:-$ROOT/target}"
lib="$target_dir/debug/libsyntax_workout_uniffi.dylib"
if [[ ! -f "$lib" ]]; then
  echo "missing host library for uniffi-bindgen: $lib" >&2
  ls -l "$target_dir/debug"/libsyntax_workout_uniffi.* >&2 || true
  exit 1
fi

generated=$(mktemp -d)
cargo run -q -p syntax-workout-uniffi --features cli --bin uniffi-bindgen -- \
  generate --library "$lib" --language swift --out-dir "$generated" --no-format
diff -ru "$SWIFT_DIR/generated" "$generated"
rm -rf "$generated"

report=$(mktemp -d)
cargo run -q -p syntax-workout-uniffi --bin boundary-report -- "$ROOT" \
  > "$report/rust.jsonl" 2> "$report/rust.err"
if [[ -s "$report/rust.err" ]]; then
  echo "Rust report wrote to stderr; a panic left the boundary" >&2
  cat "$report/rust.err" >&2
  exit 1
fi

swift_build="${SWIFT_BUILD_PATH:-$SWIFT_DIR/.build}"
(
  cd "$SWIFT_DIR"
  swift build --disable-sandbox --build-path "$swift_build" \
    -Xlinker -L -Xlinker "$target_dir/debug" \
    -Xlinker -rpath -Xlinker "$target_dir/debug" \
    -Xlinker -lsyntax_workout_uniffi
)
bin=$(find "$swift_build" -type f -name boundary-compare -perm -111 | head -1)
[[ -n "$bin" ]]
DYLD_LIBRARY_PATH="$target_dir/debug${DYLD_LIBRARY_PATH:+:$DYLD_LIBRARY_PATH}" \
  "$bin" "$ROOT" > "$report/swift.jsonl" 2> "$report/swift.err"
if [[ -s "$report/swift.err" ]]; then
  echo "Swift report wrote to stderr; a panic left the boundary" >&2
  cat "$report/swift.err" >&2
  exit 1
fi
diff -u "$report/rust.jsonl" "$report/swift.jsonl"

echo
echo "toolchain: rust $rust_pin, uniffi $uniffi_pin, host dylib"
echo "bindings regenerated with: uniffi-bindgen generate --library libsyntax_workout_uniffi.dylib --language swift --no-format"
echo "comparison: byte-for-byte match, $(wc -l < "$report/rust.jsonl") cases"
python3 - "$report/rust.jsonl" <<'PY'
import json
import sys
for line in open(sys.argv[1], encoding="utf-8"):
    item = json.loads(line)
    if item["status"] == "ok":
        print(f"ok   {item['case']:40} {item.get('editability', '')}")
    else:
        code = item["code"] if item["code"] is not None else "-"
        print(f"err  {item['case']:40} {item['kind']:22} {code}")
PY
echo
echo "full report:"
cat "$report/rust.jsonl"
rm -rf "$report"
