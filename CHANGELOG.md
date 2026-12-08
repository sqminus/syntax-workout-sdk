# Changelog

All notable changes to this project are documented here. The format is based
on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). The published
packages (`syntax-workout-core`, `@syntax-workout/sdk`, `syntax-workout-sdk`)
share one version.

## Unreleased

## 0.3.0

### Changed (breaking for Rust consumers)

- `syntax-workout-core`: the public enums `NodeKind`, `NodePayload`, `Measure`, `WeightUnit`, `DistanceUnit`, `Intensity`, `ExecutionMode`, `StreamMetric`, `StreamData`, and `LapTrigger` are `#[non_exhaustive]`. A `match` outside the crate needs a wildcard arm. The JSON format is unchanged.
- `syntax-workout-core`: `ts-rs` is optional behind the new `ts` feature, so plain Rust builds no longer compile it. The Node.js binding enables it. The TypeScript declarations in `bindings/napi/generated/` have the same types and now include doc comments.

### Added

- A Markdown format reference, CLI and MCP quickstart, and portable agent skill for Syntax vaults.
- Python exposes `compute_tree_stats`. Node.js and Python stats use the same 1RM and weight-conversion logic as Rust.
- `syntax-workout-core`: `WorkoutBuilder::try_build` returns `Result<Workout, BuilderError>`; `build` still panics without a root and documents it. `ValidationError` implements `Display` (`"<node_id>: <message>"`) and `std::error::Error`. `BuilderError`, `ValidationError`, and `StreamValidationError` are re-exported at the crate root. Every public item is documented, with runnable examples.
- Node.js: `computeTreeStats` is exported from `index.js`, and `index.d.ts` declares all four functions (it was empty). `npm test` runs every file in `__tests__/`.
- Python: type stubs (`syntax_workout_sdk.pyi`); maturin installs them with `py.typed`.
- Workspace: `rust-version = "1.89"`, shared `[workspace.lints]` (`unsafe_code = "forbid"`, `missing_docs`, Clippy), and CI checks for `cargo fmt`, `cargo clippy -D warnings`, and `cargo doc` with `-D warnings`. `CONTRIBUTING.md` and `SECURITY.md`.
- `syntax-cli` (`crates/cli`, `publish = false`): the `syntax` CLI and stdio MCP server for a workout vault: `summary`, `history`, `pr`, `exercises` (list, add, rm), `routine` (list, show, set, rm), `validate`, `next` (show, set, clear), and `coach show`.
- `catalog/`: the 1,125-exercise standard catalog, its sync pipeline, and a dedup gate.
- Android Kotlin bindings (`bindings/kotlin`) generated from the shared UniFFI crate; the Swift and Kotlin boundary covers parse, edit commands, headings, plans, and routines.
- `syntax-workout-markdown` (`crates/markdown`, `publish = false`): a source-preserving `.workout.md` parser and editor (`AddSet`, plus the edit commands listed below), compatibility checks against captured legacy parser results, and pinned UniFFI Swift bindings (`bindings/swift`).
- `syntax-workout-import` deduplicates re-imports, skips conflicts instead of overwriting, and ships `syntax-import` behind the `cli` feature. `syntax-import plan` indexes `--out`, skips byte-identical sidecars, and refuses to overwrite a file, follow a symlink, or write through a symlinked `--out`. Property tests cover round-trip, non-panicking rejection, editable markdown, idempotent re-import, and unknown headers.
- `syntax-workout-import` also maps Hevy CSV: four unit-column layouts, `set_type`, `superset_id` (including 0), minute-precision English dates, and exercise blocks split when `set_index` does not increase. Strong behavior is unchanged.
- `syntax-workout-import` (`crates/import`, `publish = false`) plans a Strong CSV import. It detects layouts B, C, and D, maps them into the existing `.workout.md` grammar, resolves an explicit IANA timezone (including DST folds and gaps), and returns a manifest plus a byte-exact `source.csv`. It does not read or write the filesystem. The crate does not depend on `syntax-workout-core` and does not change the markdown grammar.
- CI writes `head_sha` into the `SyntaxWorkoutFFI-xcframework` manifest (`SHA256SUMS`) and checks out that same commit before building. On `pull_request` that is `pull_request.head.sha`, not the merge ref (`github.sha`). On `push` and `workflow_dispatch` it is the commit being published. `source_commit` is the same SHA. The publish gate refuses the artifact when `head_sha` is missing, does not match that commit, or is the merge ref. Non-PR concurrency groups must include `github.run_id`, and `cancel-in-progress` may be true only for `pull_request`.
- `StartWorkout`, `EditSet`, `DeleteSet`, and `FinishWorkout` edit a supported `.workout.md` by changing the target line or inserting one line. `FinishWorkout` writes `status: finished`; finishing again is rejected. Semantics are in `evidence/SYN-N37/commands.md`. Syntax 1.0.5 read these outputs back and dropped a load on a distance × time set; see `evidence/SYN-N37/compat.md`.
- CI job `ios-xcframework` builds `SyntaxWorkoutFFI.xcframework` (ios-arm64 and ios-arm64-simulator) with `bindings/swift/scripts/build-xcframework.sh` and uploads the zip, generated Swift, and `SHA256SUMS` as the `SyntaxWorkoutFFI-xcframework` artifact (7 days for pull requests, 90 days for default-branch and manual runs).
- `.workout.md`: a distance × time set may carry one trailing load, `@<number>kg` or `@<number>lbs` (for example `50m × 2:40 @152kg`). `AddSet` writes that line and still writes an unloaded distance × time set unchanged. `type: hybrid` is metadata and is not inserted. The vendored 1.0.5 parser still drops the load; see `evidence/SYN-N29/compat.md`.

### Internal

- `crates/import/src/convert.rs` and `crates/cli/src/commands.rs` are split into focused submodules. Behavior and public paths are unchanged.

## 0.2.0 - 2026-04-03

- `Workout` schema 1.1.0: optional `streams` (index-aligned sensor channels with `StreamMetric` and typed `StreamData`) and `laps` (`Lap`, `LapTrigger`, `summary_keys`). 1.0 documents still deserialize.
- `stats`: `compute_tree_stats` and the `SetCounter`, `RepCounter`, `VolumeCalculator`, `ExerciseVolumeCalculator`, and `AllStatsVisitor` visitors (sets, reps, volume in kg, Epley 1RM).
- Node.js binding: `computeTreeStats` in the native addon.
- Endurance examples with streams and laps.

## 0.1.0

Initial release.

- Recursive `Node` tree ADT with `NodeKind` (Set, Exercise, Block, Session, Day, Week, Phase, Program, Custom)
- `Measure` variants: Reps, Weight, Distance, Duration, Pace, HeartRate, Calories, Custom
- `Intensity` variants: PercentOfMax, RPE, RIR, Bodyweight, Custom
- `ExecutionMode`: Sequential, Parallel, Circuit, Custom
- `Workout` envelope with schema versioning
- Builder API for ergonomic Rust construction
- Visitor trait (`Visit`) with ancestor path context
- Fold trait for tree transformations
- Validation pass (kind/payload matching, structural rules)
- Node.js binding via napi-rs: `parseWorkout`, `validateWorkout`, `countSets`
- Python binding via PyO3/maturin: `parse_workout`, `validate_workout`, `count_sets`, `to_json`
- JSON example workouts: strength, endurance, mixed
