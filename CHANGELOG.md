# Changelog

## Unreleased

- `syntax-workout-import` deduplicates re-imports, skips conflicts instead of overwriting, and ships `syntax-import` behind the `cli` feature. `syntax-import plan` indexes `--out`, skips byte-identical sidecars, and refuses to overwrite a file, follow a symlink, or write through a symlinked `--out`. Property tests cover round-trip, non-panicking rejection, editable markdown, idempotent re-import, and unknown headers.
- `syntax-workout-import` also maps Hevy CSV: four unit-column layouts, `set_type`, `superset_id` (including 0), minute-precision English dates, and exercise blocks split when `set_index` does not increase. Strong behavior is unchanged.
- `syntax-workout-import` (`crates/import`, `publish = false`) plans a Strong CSV import. It detects layouts B, C, and D, maps them into the existing `.workout.md` grammar, resolves an explicit IANA timezone (including DST folds and gaps), and returns a manifest plus a byte-exact `source.csv`. It does not read or write the filesystem. Hevy, dedup, and the CLI are later slices. The crate does not depend on `syntax-workout-core` and does not change the markdown grammar.
- CI writes `head_sha` into the `SyntaxWorkoutFFI-xcframework` manifest (`SHA256SUMS`) and checks out that same commit before building. On `pull_request` that is `pull_request.head.sha`, not the merge ref (`github.sha`). On `push` and `workflow_dispatch` it is the commit being published. `source_commit` is the same SHA. The publish gate refuses the artifact when `head_sha` is missing, does not match that commit, or is the merge ref. Non-PR concurrency groups must include `github.run_id`, and `cancel-in-progress` may be true only for `pull_request`.
- `StartWorkout`, `EditSet`, `DeleteSet`, and `FinishWorkout` edit a supported `.workout.md` by changing the target line or inserting one line. `FinishWorkout` writes `status: finished`; finishing again is rejected. Semantics are in `evidence/SYN-N37/commands.md`. The vendored 1.0.5 parser reads the results back, and still drops a load on a distance × time set; see `evidence/SYN-N37/compat.md`.
- CI job `ios-xcframework` builds `SyntaxWorkoutFFI.xcframework` (ios-arm64 and ios-arm64-simulator) with `bindings/swift/scripts/build-xcframework.sh` and uploads the zip, generated Swift, and `SHA256SUMS` as the `SyntaxWorkoutFFI-xcframework` artifact (90 days).
- `.workout.md`: a distance × time set may carry one trailing load, `@<number>kg` or `@<number>lbs` (for example `50m × 2:40 @152kg`). `AddSet` writes that line and still writes an unloaded distance × time set unchanged. `type: hybrid` is metadata and is not inserted. The vendored 1.0.5 parser still drops the load; see `evidence/SYN-N29/compat.md`.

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
