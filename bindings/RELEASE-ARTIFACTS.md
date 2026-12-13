# Publish pinned SDK release artifacts

You publish four GitHub Release assets for one commit. The tag is `sdk-` plus the 40-character lowercase SHA of that commit.

## Assets

The release contains these four files.

- `SHA256SUMS`
- `SyntaxWorkoutFFI.xcframework.zip`
- `syntax_workout_uniffi.swift`
- `syntax-workout-android.zip`

Each download URL is `https://github.com/sqminus/syntax-workout-sdk/releases/download/sdk-<sha>/<file>`.

`<sha>` is the same 40-character lowercase SHA the app stores in `sdk/syntax-workout-sdk.rev`.

`SHA256SUMS` has these lines. Two spaces separate each hash from the file name. `head_sha` and `source_commit` are `<sha>`.

```text
head_sha: <sha>
source_commit: <sha>
<64 hex>  SyntaxWorkoutFFI.xcframework.zip
<64 hex>  syntax_workout_uniffi.swift
<64 hex>  syntax-workout-android.zip
```

`SyntaxWorkoutFFI.xcframework.zip` is the archive `bindings/swift/scripts/build-xcframework.sh` writes. It contains `SyntaxWorkoutFFI.xcframework` for `ios-arm64` and `ios-arm64-simulator`, and `syntax_workout_uniffi.swift`.

`syntax-workout-android.zip` contains these paths.

- `jniLibs/arm64-v8a/libsyntax_workout_uniffi.so`
- `jniLibs/x86_64/libsyntax_workout_uniffi.so`
- `kotlin/com/yuanjiasu/syntax/sdk/syntax_workout_uniffi.kt`

## Tag the commit

The tag must point at the commit whose full SHA is the suffix.

When `git rev-parse HEAD` prints the commit you want to publish, run these commands.

```sh
git tag "sdk-$(git rev-parse HEAD)"
git push origin "sdk-$(git rev-parse HEAD)"
```

Pushing the tag runs `.github/workflows/release-artifacts.yml`. The workflow creates the release when that tag has no release yet. The title is the tag. The notes are the line `commit: <sha>`.

When the release already exists, the workflow uploads the four files again and does not delete the release.

`v*` tags still only run `.github/workflows/publish.yml`. This workflow does not replace `.github/workflows/publish.yml`.

## Run without publishing

When you start this workflow with workflow_dispatch, the run uploads the workflow artifact `syntax-workout-sdk-release` and does not create a release.

## Android pin

The Android job uses NDK r27c and cargo-ndk 4.1.2.
