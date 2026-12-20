# syntax-workout-sdk

Workout tree algebra -- represent any physical workout as a recursive tree.

[![crates.io](https://img.shields.io/crates/v/syntax-workout-core.svg)](https://crates.io/crates/syntax-workout-core)
[![npm](https://img.shields.io/npm/v/@syntax-workout/sdk.svg)](https://www.npmjs.com/package/@syntax-workout/sdk)
[![PyPI](https://img.shields.io/pypi/v/syntax-workout-sdk.svg)](https://pypi.org/project/syntax-workout-sdk/)
[![CI](https://github.com/sqminus/syntax-workout-sdk/actions/workflows/ci.yml/badge.svg)](https://github.com/sqminus/syntax-workout-sdk/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)

## Install

**Rust**

```toml
[dependencies]
syntax-workout-core = "0.2"
```

The minimum supported Rust version is 1.89. Enable the `ts` feature to derive
[`ts_rs::TS`](https://docs.rs/ts-rs) for every public type.

**Node.js**

```sh
npm install @syntax-workout/sdk
```

**Python**

```sh
pip install syntax-workout-sdk
```

## Workspace

| Path | Package | What it is |
|------|---------|------------|
| [`crates/core`](crates/core) | `syntax-workout-core` (crates.io) | Workout tree types, builder, `Visit`/`Fold`, validation, stats. The JSON shape is the cross-language contract. |
| [`crates/markdown`](crates/markdown) | `syntax-workout-markdown` | Source-preserving parser and editor for `.workout.md`, plus `next.md` plans, routines, `goals.md`, and `schedule.md`. |
| [`crates/import`](crates/import) | `syntax-workout-import` | Pure Strong and Hevy CSV import planning into `.workout.md`; `syntax-import` binary behind the `cli` feature. |
| [`crates/cli`](crates/cli) | `syntax-cli` | The `syntax` CLI and its stdio MCP server (`syntax mcp`) for querying and planning a workout vault. |
| [`bindings/napi`](bindings/napi) | `@syntax-workout/sdk` (npm) | Node.js binding for `syntax-workout-core` via napi-rs. |
| [`bindings/python`](bindings/python) | `syntax-workout-sdk` (PyPI) | Python binding for `syntax-workout-core` via PyO3/maturin, with type stubs. |
| [`bindings/swift`](bindings/swift) | `syntax-workout-uniffi` | UniFFI value API over `syntax-workout-markdown`; Swift package and iOS XCFramework. |
| [`bindings/kotlin`](bindings/kotlin) | — | Android Kotlin bindings generated from the same UniFFI crate. |
| [`catalog`](catalog) | — | The standard exercise catalog (`exercise-catalog.json`) and its sync pipeline. |

`crates/markdown`, `crates/import`, and `crates/cli` do not depend on `crates/core`; the Markdown grammar and the JSON tree are separate formats.

## Calendar sessions

[examples/schedule.md](examples/schedule.md) is a shared Swift and Kotlin
fixture. Each `## YYYY-MM-DD Title` heading owns one local calendar date.
Dates must be real and unique. Entries sort by date when written. Status
defaults to `planned` and can also be `completed` or `skipped`.

| Optional key | Contract | Swift / Kotlin |
|---|---|---|
| `id` | Opaque, case-sensitive, unique within the file. Exactly 1–64 ASCII letters, digits, underscores or hyphens. Keep it when editing or moving. | `String?` / `String?` |
| `start` | Local 24-hour wall time `00:00`–`23:59`, two digits per component, without offset or time zone. | `String?` / `String?` |
| `duration` | 1–1440 whole elapsed minutes, decimal digits in Markdown and an integer in JSON. | `UInt32?` / `UInt?` |

Each key can be omitted independently. Missing fields read as null and are
omitted on write. Blank, repeated or invalid calendar fields are errors.
Use the start date even when a session ends after midnight. Without a start,
show a date-only session. Without duration the end is unspecified. Calendar
clients resolve local time in the user's zone and track events by vault and
session ID. Keep legacy entries without IDs date-based until assigned an ID.

### Agent workflow

Call the following MCP tools in order. Substitute the returned ID for `TOKEN`.

| Tool | Arguments |
|---|---|
| `syntax_schedule_set` | `{"date":"2026-12-10","title":"Leg Day","start":"07:05","duration":65}` |
| `syntax_schedule_set` | `{"date":"2026-12-10","id":"TOKEN","start":"08:00"}` |
| `syntax_schedule_move` | `{"id":"TOKEN","date":"2026-12-11"}` |
| `syntax_schedule_set` | `{"date":"2026-12-11","id":"TOKEN","status":"completed"}` |

Set edits by date. A new entry requires a title and gets a persisted ID
unless supplied. A legacy entry can take an explicit unused ID. Omitted
fields stay unchanged. An assigned ID cannot be replaced or reused on
another date. Move requires a known ID and keeps all other fields. Moving
to the current date is allowed. An occupied destination or invalid request
stops the write. Set, move and remove refuse to rewrite a schedule with
parse errors or warnings, so ignored lines survive. List, show and goal references
return the same calendar fields.

The CLI accepts `syntax schedule set --date 2026-12-10 --title "Leg Day" --id Leg_42-a --start 07:05 --duration 65`
and `syntax schedule move --id Leg_42-a --date 2026-12-11`. CLI creation
without an ID keeps the legacy format.

### Native fixture checks

Pass the fixture text to `readSchedule`. Check `errors` and `warnings` before saving.
The first entry is `Leg_42-a` on December 10, 07:05–08:10 local time.
The December 12 walk has all three fields absent. Both clients should
preserve the exercise and `venue` metadata, and reject a move to December 12.
Use the generated bindings with their matching native library.

```swift
let moved = try rescheduleEntry(markdown: source, id: "Leg_42-a", date: "2026-12-11")
let view = readSchedule(markdown: moved)
precondition(view.errors.isEmpty && view.entries[0].duration == 65)
let saved = try writeSchedule(entries: view.entries)
```

```kotlin
val moved = rescheduleEntry(source, "Leg_42-a", "2026-12-11")
val view = readSchedule(moved)
check(view.errors.isEmpty() && view.entries.first().duration == 65u)
val saved = writeSchedule(view.entries)
```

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
