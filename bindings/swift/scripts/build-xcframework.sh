#!/usr/bin/env bash
# Build SyntaxWorkoutFFI.xcframework for iOS device and simulator.
#
# The host dylib exists only so uniffi-bindgen can read the interface.
# The XCFramework contains release static libraries for:
#   aarch64-apple-ios
#   aarch64-apple-ios-sim
# Generated Swift, the header, and the module map must match
# bindings/swift/generated/ byte for byte (same command as check.sh).
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
SWIFT_DIR=$(cd "$HERE/.." && pwd)
ROOT=$(cd "$SWIFT_DIR/../.." && pwd)
PIN="$SWIFT_DIR/toolchain.toml"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "build-xcframework.sh needs macOS, Xcode, and the iOS SDK." >&2
  exit 1
fi

pin() {
  grep -E "^$1 = " "$PIN" | head -1 | sed -E 's/^[^=]*= *"([^"]*)".*/\1/'
}

rust_pin=$(pin rust)
uniffi_pin=$(pin uniffi)

cd "$ROOT"

rustc --version | grep -q " $rust_pin "
grep -q "version = \"=$uniffi_pin\"" "$SWIFT_DIR/Cargo.toml"
grep -q "channel = \"$rust_pin\"" "$ROOT/rust-toolchain.toml"
grep -F -q '"aarch64-apple-ios"' "$ROOT/rust-toolchain.toml"
grep -F -q '"aarch64-apple-ios-sim"' "$ROOT/rust-toolchain.toml"

xcodebuild -version >/dev/null
if ! xcrun --sdk iphoneos --show-sdk-path >/dev/null 2>&1; then
  if [[ -d /Applications/Xcode.app/Contents/Developer ]]; then
    echo "Selecting /Applications/Xcode.app so the iOS SDK is available." >&2
    sudo xcode-select -s /Applications/Xcode.app/Contents/Developer
  fi
fi
xcrun --sdk iphoneos --show-sdk-path >/dev/null
xcrun --sdk iphonesimulator --show-sdk-path >/dev/null

find_python() {
  if [[ -n "${PYTHON:-}" && -x "${PYTHON}" ]]; then
    PY="${PYTHON}"
    return
  fi
  if [[ "${RUNNER_ENVIRONMENT:-}" == "self-hosted" && "${RUNNER_OS:-}" == "macOS" && -x /opt/homebrew/bin/python3.12 ]]; then
    PY=/opt/homebrew/bin/python3.12
    return
  fi
  if command -v python3 >/dev/null 2>&1; then
    PY=$(command -v python3)
    return
  fi
  if [[ -x /opt/homebrew/bin/python3.12 ]]; then
    PY=/opt/homebrew/bin/python3.12
    return
  fi
  if [[ -x /opt/homebrew/bin/python3 ]]; then
    PY=/opt/homebrew/bin/python3
    return
  fi
  echo "python3 is required to stamp the artifact head SHA" >&2
  exit 1
}

# On a pull_request run the checkout is refs/pull/N/merge. git rev-parse HEAD
# and github.sha are that merge commit. CI stamps pull_request.head.sha
# instead, and refuses to stamp the merge ref. Local builds stamp HEAD, with
# -dirty when the worktree is not clean.
checkout_sha=$(git rev-parse HEAD)
if [[ -n "$(git status --porcelain)" ]]; then
  if [[ -n "${CI:-}" ]]; then
    echo "CI checkout has uncommitted changes; refusing to stamp SHA256SUMS." >&2
    git status --porcelain >&2
    exit 1
  fi
  SOURCE_COMMIT="${checkout_sha}-dirty"
else
  SOURCE_COMMIT="${checkout_sha}"
fi

if [[ -n "${CI:-}" ]]; then
  find_python
  SOURCE_COMMIT=$("$PY" "$ROOT/.github/scripts/check-artifact-manifest.py" select --checkout-sha "$checkout_sha")
  if [[ ! "$SOURCE_COMMIT" =~ ^[0-9a-f]{40}$ ]]; then
    echo "artifact head SHA is not a commit: ${SOURCE_COMMIT}" >&2
    exit 1
  fi
fi

echo "artifact head sha: $SOURCE_COMMIT"
echo "toolchain: rust $rust_pin, uniffi $uniffi_pin"

# Same generation path as scripts/check.sh, against the host dynamic library.
# SDKROOT would force both Apple targets onto one SDK, so drop it for cargo.
env -u SDKROOT cargo build -p syntax-workout-uniffi
env -u SDKROOT cargo build -p syntax-workout-uniffi --features cli --bin uniffi-bindgen

target_dir="${CARGO_TARGET_DIR:-$ROOT/target}"
host_lib="$target_dir/debug/libsyntax_workout_uniffi.dylib"
if [[ ! -f "$host_lib" ]]; then
  echo "missing host library for uniffi-bindgen: $host_lib" >&2
  ls -l "$target_dir/debug"/libsyntax_workout_uniffi.* >&2 || true
  exit 1
fi
generated=$(mktemp -d)
trap 'rm -rf "$generated"' EXIT
cargo run -q -p syntax-workout-uniffi --features cli --bin uniffi-bindgen -- \
  generate --library "$host_lib" --language swift --out-dir "$generated" --no-format

echo "diff generated bindings against bindings/swift/generated"
diff -ru "$SWIFT_DIR/generated" "$generated"

for target in aarch64-apple-ios aarch64-apple-ios-sim; do
  env -u SDKROOT cargo rustc --release --lib -p syntax-workout-uniffi \
    --target "$target" --crate-type staticlib
done

ios_lib="$target_dir/aarch64-apple-ios/release/libsyntax_workout_uniffi.a"
sim_lib="$target_dir/aarch64-apple-ios-sim/release/libsyntax_workout_uniffi.a"
if [[ ! -f "$ios_lib" || ! -f "$sim_lib" ]]; then
  echo "missing release static library" >&2
  echo "device: $ios_lib" >&2
  echo "simulator: $sim_lib" >&2
  exit 1
fi

OUT="$ROOT/target/xcframework"
rm -rf "$OUT"
mkdir -p "$OUT/headers"
cp "$generated/syntax_workout_uniffiFFI.h" "$OUT/headers/syntax_workout_uniffiFFI.h"
# xcodebuild recognizes the module map only under this name.
cp "$generated/syntax_workout_uniffiFFI.modulemap" "$OUT/headers/module.modulemap"
cp "$generated/syntax_workout_uniffi.swift" "$OUT/syntax_workout_uniffi.swift"

COPYFILE_DISABLE=1 xcodebuild -create-xcframework \
  -library "$ios_lib" -headers "$OUT/headers" \
  -library "$sim_lib" -headers "$OUT/headers" \
  -output "$OUT/SyntaxWorkoutFFI.xcframework"

xc="$OUT/SyntaxWorkoutFFI.xcframework"
for slice in ios-arm64 ios-arm64-simulator; do
  [[ -f "$xc/$slice/libsyntax_workout_uniffi.a" ]]
  [[ -f "$xc/$slice/Headers/syntax_workout_uniffiFFI.h" ]]
  [[ -f "$xc/$slice/Headers/module.modulemap" ]]
done

slice_ids=$(
  /usr/libexec/PlistBuddy -c 'Print :AvailableLibraries' "$xc/Info.plist" \
    | sed -n 's/^.*LibraryIdentifier = //p' \
    | sort \
    | paste -sd' ' -
)
echo "xcframework slices: $slice_ids"
[[ "$slice_ids" == "ios-arm64 ios-arm64-simulator" ]]

if command -v xattr >/dev/null 2>&1; then
  xattr -cr "$xc"
fi

staging=$(mktemp -d)
trap 'rm -rf "$generated" "$staging"' EXIT
cp -R "$xc" "$staging/SyntaxWorkoutFFI.xcframework"
cp "$OUT/syntax_workout_uniffi.swift" "$staging/syntax_workout_uniffi.swift"
(
  cd "$staging"
  COPYFILE_DISABLE=1 zip -r -X -y "$OUT/SyntaxWorkoutFFI.xcframework.zip" \
    SyntaxWorkoutFFI.xcframework \
    syntax_workout_uniffi.swift
)

hash_file() {
  shasum -a 256 "$1" | awk '{print $1}'
}

{
  printf 'head_sha: %s\n' "$SOURCE_COMMIT"
  printf 'source_commit: %s\n' "$SOURCE_COMMIT"
  printf '%s  %s\n' "$(hash_file "$OUT/SyntaxWorkoutFFI.xcframework.zip")" "SyntaxWorkoutFFI.xcframework.zip"
  printf '%s  %s\n' "$(hash_file "$OUT/syntax_workout_uniffi.swift")" "syntax_workout_uniffi.swift"
} > "$OUT/SHA256SUMS"

grep -E -q '^head_sha: [0-9a-f]{40}(-dirty)?$' "$OUT/SHA256SUMS"
grep -E -q '^source_commit: [0-9a-f]{40}(-dirty)?$' "$OUT/SHA256SUMS"
head_line=$(grep -E '^head_sha: ' "$OUT/SHA256SUMS" | awk '{print $2}')
source_line=$(grep -E '^source_commit: ' "$OUT/SHA256SUMS" | awk '{print $2}')
if [[ "$head_line" != "$source_line" ]]; then
  echo "head_sha and source_commit differ: ${head_line} ${source_line}" >&2
  exit 1
fi
grep -E -q '^[0-9a-f]{64}  SyntaxWorkoutFFI\.xcframework\.zip$' "$OUT/SHA256SUMS"
grep -E -q '^[0-9a-f]{64}  syntax_workout_uniffi\.swift$' "$OUT/SHA256SUMS"
(
  cd "$OUT"
  grep -E '^[0-9a-f]{64}  ' SHA256SUMS | shasum -a 256 -c -
)

# Refuse to publish an artifact whose head_sha is missing, wrong, or the
# pull_request merge ref. The upload step runs only after this succeeds.
if [[ -n "${CI:-}" ]]; then
  "$PY" "$ROOT/.github/scripts/check-artifact-manifest.py" publish --manifest "$OUT/SHA256SUMS"
fi

# The zip must carry both slices, the header, the module map, and the Swift file.
verify=$(mktemp -d)
trap 'rm -rf "$generated" "$staging" "$verify"' EXIT
unzip -q "$OUT/SyntaxWorkoutFFI.xcframework.zip" -d "$verify"
diff -q "$OUT/syntax_workout_uniffi.swift" "$verify/syntax_workout_uniffi.swift"
diff -q "$SWIFT_DIR/generated/syntax_workout_uniffi.swift" "$verify/syntax_workout_uniffi.swift"
for slice in ios-arm64 ios-arm64-simulator; do
  [[ -f "$verify/SyntaxWorkoutFFI.xcframework/$slice/libsyntax_workout_uniffi.a" ]]
  diff -q "$generated/syntax_workout_uniffiFFI.h" \
    "$verify/SyntaxWorkoutFFI.xcframework/$slice/Headers/syntax_workout_uniffiFFI.h"
  diff -q "$generated/syntax_workout_uniffiFFI.modulemap" \
    "$verify/SyntaxWorkoutFFI.xcframework/$slice/Headers/module.modulemap"
done

echo
echo "wrote $OUT/SyntaxWorkoutFFI.xcframework.zip"
echo "wrote $OUT/syntax_workout_uniffi.swift"
echo "wrote $OUT/SHA256SUMS"
cat "$OUT/SHA256SUMS"
