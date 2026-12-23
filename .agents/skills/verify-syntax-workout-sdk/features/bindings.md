# Native bindings

Drive loads freshly built extensions from scratch using `examples/strength/straight-sets.json`. This checks native calls directly. Use `just bindings-napi` and `just bindings-py` for package-level tests.

| Surface | Driver | Required evidence |
|---|---|---|
| Node | Load the copied .node addon, call parseWorkout twice, validateWorkout and countSets | `node.json` contains Push Day A. Serialization is stable, validation is clean, set count is 3 and malformed JSON throws. |
| Python | Load the PyO3 extension, parse_workout, validate_workout and compute_tree_stats | Push Day A validates. `python.json` records 3 sets, 14 reps and 1120 kg. |
| Swift | On macOS with Swift, run `bash bindings/swift/scripts/check-host.sh` | Regenerated sources match the checkout and Rust and Swift JSONL reports match byte for byte in `drive.log`. Other hosts record a skip. |

Android is separate. Use `bash bindings/kotlin/check.sh` with the prerequisites in `bindings/kotlin/README.md`.
