# syntax-workout-sdk

Syntax stores workouts and plans in plain Markdown. The SDK includes a
source-preserving Markdown editor, a CLI and MCP server for local vaults, and a
JSON workout-tree library for Rust, Node.js, and Python.

[![crates.io](https://img.shields.io/crates/v/syntax-workout-core.svg)](https://crates.io/crates/syntax-workout-core)
[![npm](https://img.shields.io/npm/v/@syntax-workout/sdk.svg)](https://www.npmjs.com/package/@syntax-workout/sdk)
[![PyPI](https://img.shields.io/pypi/v/syntax-workout-sdk.svg)](https://pypi.org/project/syntax-workout-sdk/)
[![CI](https://github.com/sqminus/syntax-workout-sdk/actions/workflows/ci.yml/badge.svg)](https://github.com/sqminus/syntax-workout-sdk/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)

## Try a Syntax vault

Run these commands from a checkout of this repository with Rust installed.

```sh
cargo install --locked --path crates/cli
vault=$(mktemp -d)
mkdir -p "$vault/workouts"
cat > "$vault/workouts/2026-01-05_180000.workout.md" <<'EOF'
# 2026-01-05 Upper Body

status: finished

## Bench Press
- 60kg × 8 *warmup*
- 80kg × 5 @RPE8
EOF

syntax --vault "$vault" summary --json
syntax --vault "$vault" next set --title 'Upper Body' --exercise 'Bench Press | 3×5'
syntax --vault "$vault" next show --json
syntax --vault "$vault" validate --json
```

The summary reports one workout, one working set, and 400 kg of volume. The
plan is written to `next.md`. Use the same commands with the path to your own
vault when ready.

### Connect an MCP client

If your client supports local stdio servers with an `mcpServers` configuration,
add the following entry. Replace both absolute paths. Run `command -v syntax`
to find the installed binary and `printf '%s\n' "$vault"` to show the demo path.

```json
{
  "mcpServers": {
    "syntax": {
      "command": "/absolute/path/to/syntax",
      "args": ["--vault", "/absolute/path/to/vault", "mcp"]
    }
  }
}
```

Restart or reload your client and ask it to call `syntax_summary` and
`syntax_next_show`. Use [SKILL.md](SKILL.md) as agent guidance and
[FORMAT.md](FORMAT.md) when building tools that read or write vault files.

## Install the JSON workout-tree library

The examples below use version 0.3.x.

**Rust**

```toml
[dependencies]
syntax-workout-core = "0.3"
```

The minimum supported Rust version is 1.89. Enable the `ts` feature to derive
[`ts_rs::TS`](https://docs.rs/ts-rs) for every public type.

**Node.js**

```sh
npm install "@syntax-workout/sdk@^0.3"
```

**Python**

```sh
python -m pip install "syntax-workout-sdk>=0.3,<0.4"
```

## Workspace

| Path | Package | What it is |
|------|---------|------------|
| [`crates/core`](crates/core) | `syntax-workout-core` (crates.io) | Workout tree types, builder, `Visit`/`Fold`, validation, stats. The JSON shape is the cross-language contract. |
| [`crates/markdown`](crates/markdown) | `syntax-workout-markdown` | Source-preserving parser and editor for `.workout.md`, plus `next.md` plans and routines. |
| [`crates/import`](crates/import) | `syntax-workout-import` | Pure Strong and Hevy CSV import planning into `.workout.md`; `syntax-import` binary behind the `cli` feature. |
| [`crates/cli`](crates/cli) | `syntax-cli` | The `syntax` CLI and its stdio MCP server (`syntax mcp`) for querying and planning a workout vault. |
| [`bindings/napi`](bindings/napi) | `@syntax-workout/sdk` (npm) | Node.js binding for `syntax-workout-core` via napi-rs. |
| [`bindings/python`](bindings/python) | `syntax-workout-sdk` (PyPI) | Python binding for `syntax-workout-core` via PyO3/maturin, with type stubs. |
| [`bindings/swift`](bindings/swift) | `syntax-workout-uniffi` | UniFFI value API over `syntax-workout-markdown`; Swift package and iOS XCFramework. |
| [`bindings/kotlin`](bindings/kotlin) | — | Android Kotlin bindings generated from the same UniFFI crate. |
| [`catalog`](catalog) | — | The standard exercise catalog (`exercise-catalog.json`) and its sync pipeline. |

The Markdown and import crates work directly with vault files. The CLI uses
the JSON core's shared weight conversion and 1RM calculation.

## Core concept

Every workout is a tree of `Node`s. Leaf nodes are individual sets; inner nodes group them into exercises, blocks, sessions, days, weeks, phases, and programs.

```
Program
  Week
    Day
      Session ("Upper Hypertrophy")
        Block (Sequential)           -- straight sets
          Exercise ("Bench Press")
            Set [100kg x 5]
            Set [100kg x 5]
        Block (Parallel)             -- superset
          Exercise ("DB Row")
            Set [30kg x 10]
          Exercise ("Lateral Raise")
            Set [12.5kg x 15]
        Block (Circuit {rounds: 3})  -- circuit
          Exercise ("Squat")
            Set [60kg x 15]
          Exercise ("Push-up")
            Set [20 reps]
          Exercise ("Plank")
            Set [60s]
```

Each `Node` carries a `kind`, a `payload`, optional `children`, and open-ended `metadata`.

## Quick example

**Rust** (builder API)

```rust
use syntax_workout_core::builder::*;
use syntax_workout_core::{ExecutionMode, Intensity};
use syntax_workout_core::measure::WeightUnit;

let workout = WorkoutBuilder::new("w1")
    .sport("strength")
    .date("2026-03-29")
    .root(session("Upper Hypertrophy", |s| {
        s.block(ExecutionMode::Parallel, |b| {
            b.name("Superset A")
             .rest(90.0)
             .exercise("DB Row", |e| {
                 e.set(vec![weight(30.0, WeightUnit::Kg), reps(10)], Some(rpe(8.0)));
             })
             .exercise("Incline Press", |e| {
                 e.set(vec![weight(25.0, WeightUnit::Kg), reps(12)], None);
             });
        });
    }))
    .build();

let json = serde_json::to_string_pretty(&workout).unwrap();
```

**Node.js** (parse + validate)

```js
import { readFileSync } from 'fs';
import { parseWorkout, validateWorkout, countSets, computeTreeStats } from '@syntax-workout/sdk';

const json = readFileSync('examples/strength/supersets.json', 'utf-8');

// Parse and round-trip through Rust types
const workout = JSON.parse(parseWorkout(json));
console.log(workout.sport); // "strength"

// Validate only (returns error strings, empty = valid)
const errors = validateWorkout(json);

// Count total sets
const sets = countSets(json);

// Sets, reps, volume (kg), and estimated 1RM per exercise
const stats = JSON.parse(computeTreeStats(json));
```

**Python** (parse + validate)

```python
import syntax_workout_sdk

json_str = open("examples/strength/supersets.json").read()

# Parse into Python dict
workout = syntax_workout_sdk.parse_workout(json_str)
print(workout["sport"])  # "strength"

# Validate only
errors = syntax_workout_sdk.validate_workout(json_str)

# Count sets
count = syntax_workout_sdk.count_sets(json_str)

# Sets, reps, volume (kg), and estimated 1RM per exercise
stats = syntax_workout_sdk.compute_tree_stats(json_str)
```

## ExecutionMode

Controls how children of a `Block` node are performed.

| Mode | Meaning | Example |
|------|---------|---------|
| `Sequential` | Finish all sets of exercise A, then B | Straight sets |
| `Parallel` | Alternate sets across exercises | Supersets, giant sets |
| `Circuit { rounds: N }` | Cycle through all exercises N times | Circuit training |
| `Custom(String)` | User-defined | AMRAP, EMOM |

## Measure variants

| Variant | Fields | Example |
|---------|--------|---------|
| `Reps` | `u32` | `Reps(10)` |
| `Weight` | `amount: f64, unit: Kg\|Lbs` | `Weight { 80.0, Kg }` |
| `Distance` | `amount: f64, unit: Meters\|Kilometers\|Miles` | `Distance { 5.0, Km }` |
| `Duration` | `seconds: f64` | `Duration { 180.0 }` |
| `Pace` | `per: DistanceUnit, seconds: f64` | `Pace { Km, 330.0 }` |
| `HeartRate` | `bpm: u32` | `HeartRate { 145 }` |
| `Calories` | `u32` | `Calories(350)` |
| `Custom` | `name: String, value: Value` | `Custom { "elevation", 150 }` |

## Intensity variants

| Variant | Fields | Example |
|---------|--------|---------|
| `PercentOfMax` | `f64` (0.0-1.0) | `PercentOfMax(0.80)` |
| `RPE` | `f64` (1-10) | `RPE(8.5)` |
| `RIR` | `u32` | `RIR(2)` |
| `Bodyweight` | -- | `Bodyweight` |
| `Custom` | `name: String, value: Value` | `Custom { "zone", 3 }` |

## Examples

See [`examples/`](examples/) for JSON workout files covering strength, endurance, and mixed modalities.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for the build and check commands, and
[SECURITY.md](SECURITY.md) to report a vulnerability. Changes are listed in
[CHANGELOG.md](CHANGELOG.md).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.
The [exercise catalog](catalog/README.md) and the
[Hevy](crates/import/tests/fixtures/hevy/README.md) and
[Strong](crates/import/tests/fixtures/strong/README.md) fixture credits list
the terms for third-party material.
