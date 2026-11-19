# Changelog

## Unreleased

- CI job `ios-xcframework` builds `SyntaxWorkoutFFI.xcframework` (ios-arm64 and ios-arm64-simulator) with `bindings/swift/scripts/build-xcframework.sh` and uploads the zip, generated Swift, and `SHA256SUMS` as the `SyntaxWorkoutFFI-xcframework` artifact (90 days).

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
