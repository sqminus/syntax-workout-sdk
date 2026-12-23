#!/usr/bin/env bash
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
DIST="$HERE/dist"
cd "$ROOT"

if [[ -z "${ANDROID_NDK_HOME:-}" ]]; then
  ANDROID_NDK_HOME=$(
    for ndk in "$HOME/Library/Android/sdk/ndk/"*; do
      if [[ -f "$ndk/source.properties" ]]; then
        printf '%s\n' "$ndk"
      fi
    done | LC_ALL=C sort -V | tail -n 1
  )
fi
if [[ ! -f "$ANDROID_NDK_HOME/source.properties" ]]; then
  echo "Set ANDROID_NDK_HOME to an installed Android NDK directory." >&2
  exit 1
fi
export ANDROID_NDK_HOME

cargo ndk -t arm64-v8a -t x86_64 --platform 29 -o "$DIST/jniLibs" \
  build --release -p syntax-workout-uniffi

# WHY: UniFFI reads interface metadata directly from the packaged Android ELF.
cargo run --manifest-path bindings/swift/Cargo.toml --features cli --bin uniffi-bindgen -- \
  generate --library "$DIST/jniLibs/arm64-v8a/libsyntax_workout_uniffi.so" \
  --language kotlin --config "$HERE/uniffi.toml" --out-dir "$DIST/kotlin" --no-format

(
  cd "$DIST"
  checksums=$(shasum -a 256 \
    jniLibs/arm64-v8a/libsyntax_workout_uniffi.so \
    jniLibs/x86_64/libsyntax_workout_uniffi.so \
    kotlin/com/yuanjiasu/syntax/sdk/syntax_workout_uniffi.kt)
  printf '%s\n' "$checksums" > artifact.sha256
)
