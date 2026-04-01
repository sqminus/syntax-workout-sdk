# RFC-001: Streams, Laps, and Cardio Support

**Date:** 2026-04-01
**Status:** Draft
**Author:** Yuanjia Su

---

## Problem

The SDK models workout *structure* (tree of nodes) and *point measurements* (Measures on leaf Sets) well. It cannot model:

1. **Time-series sensor data** — heart rate traces, GPS tracks, pace curves, power profiles, cadence streams. These are continuous recordings over the duration of a workout, sampled every 1-5 seconds.
2. **Laps and splits** — athlete-triggered or auto-distance intervals that divide a session into segments with per-segment summary statistics.
3. **Sport classification** — `sport` is currently a free-form `Option<String>` with no structure. Industry standard is a two-level sport + sub-sport taxonomy.

This matters because:

- HealthKit, Garmin, and Strava all provide rich time-series data that we currently discard at import time.
- Cardio workouts (runs, rides, swims) are fundamentally defined by their time-series — a run without HR/pace/GPS data is a stub.
- Laps are the primary unit of analysis for interval training, the most common training methodology for endurance athletes.
- The `Workout` struct has no place for any of this data.

## Industry Research

We studied five sources: Garmin FIT SDK, Strava API v3, Apple HealthKit, TCX/GPX standards, and open-source fitness repos. Key findings:

### Universal patterns

```
                    FIT              Strava           HealthKit          TCX
                    ───              ──────           ─────────          ───
Hierarchy:          Activity →       Activity →       HKWorkout →       Activity →
                    Session →        Laps             HKWorkoutActivity  Lap →
                    Lap →                             → HKWorkoutEvent   Track →
                    Record                                               Trackpoint

Time-series:        Record msgs      Streams          HKQuantitySample   Trackpoint
                    (1/sec,          (parallel         (associated by     children
                    per-field)       index-aligned     date overlap)      under Lap
                                    arrays)

Summary stats:      At Session       At Activity       At Workout +      At Lap
                    AND Lap level    level             Activity level     level

Sport type:         sport +          sport_type        HKWorkoutActivity  3 values:
                    sub_sport        (~50 enum)        Type (85 enum)     Run/Bike/
                    (rich enum)                                           Other
```

### Three consensus principles

1. **Summary stats live at every hierarchy level.** Session has totals, Laps have per-split aggregates, Records/Samples have instantaneous values.

2. **Time-series is separate from structure.** Structure says *what* happened (exercises, intervals). Streams say *how it felt* over time (HR, pace, power). They are connected by time, not by tree nesting. Strava fetches streams via a separate endpoint. HealthKit associates samples by date range. FIT interleaves Record messages in the file but logically they are a flat sequence indexed by timestamp.

3. **Sport + SubSport classification.** FIT uses two enums. Strava has ~50 sport_types. HealthKit has 85 activity types. All are more structured than a free-form string.

### The gap nobody fills

No platform cleanly unifies structured workout data (exercises → sets → reps/weight) with time-series sensor data. Strength-first apps (wger, Hevy, Strong) have zero time-series support. Cardio-first platforms (FIT, Strava) bolted on strength as an afterthought (Garmin's `SetMesg` is widely regarded as poorly documented and painful).

Our SDK's tree model is already the best available structure for strength training. Adding streams alongside (not inside) the tree gives us a unified model that neither camp has achieved.

## Design

### Principle: Structure + Streams, not Structure OR Streams

```
Workout
├── root: Node          STRUCTURE — what happened (tree of exercises, sets, blocks)
├── streams: Streams    TIME-SERIES — continuous sensor data over the workout
└── laps: Lap[]         INTERVALS — splits/segments with summary stats
```

The tree and streams are **orthogonal**. A strength workout may have a rich tree and no streams. A GPS run may have sparse structure (one Exercise, one Set) and dense streams. A CrossFit WOD may have both.

### New types

#### Streams (Strava-inspired, index-aligned)

```rust
/// A named channel of time-series sensor data.
///
/// All channels within a Streams struct share the same timestamps
/// array — entry `samples[i]` corresponds to `timestamps[i]`.
/// Missing values at a given index are represented as NaN.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct Stream {
    pub metric: StreamMetric,
    pub samples: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub enum StreamMetric {
    HeartRate,       // bpm
    Speed,           // m/s
    Cadence,         // rpm (cycling) or spm (running)
    Power,           // watts
    Altitude,        // meters above sea level
    Grade,           // percent gradient
    Temperature,     // celsius
    Custom(String),  // extensible
}

/// A GPS position with optional altitude.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct Position {
    pub lat: f64,
    pub lng: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub altitude: Option<f64>,
}

/// Time-series data associated with a workout.
///
/// Design: Strava-style columnar layout. All arrays are index-aligned —
/// timestamps[i], positions[i], and every channel.samples[i] refer to
/// the same moment in time.
///
/// This is separate from the Node tree intentionally. The tree describes
/// structure (exercises, sets, blocks). Streams describe continuous
/// sensor recordings over time. They are connected by time offsets,
/// not by parent-child nesting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct Streams {
    /// Seconds from workout start for each sample index.
    /// Monotonically increasing. Length defines the shared array size.
    pub timestamps: Vec<f64>,

    /// GPS positions, index-aligned with timestamps.
    /// None for indoor activities. Individual entries may be null
    /// (GPS signal loss).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub positions: Option<Vec<Option<Position>>>,

    /// Sensor data channels, all index-aligned with timestamps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub channels: Vec<Stream>,
}
```

**Why columnar (Strava) over row-per-sample (FIT)?**

- Columnar is natural for typed languages — each channel has a known unit/interpretation.
- Selective access — a chart component can read just the HeartRate channel without parsing all fields.
- Sparse data is explicit — a channel is simply absent if that sensor wasn't active.
- Compression-friendly — arrays of similar values (HR hovering around 140) compress well.

#### Laps (FIT-inspired, index-referenced)

```rust
/// How a lap boundary was triggered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub enum LapTrigger {
    Manual,          // athlete pressed lap button
    Distance,        // auto-lap every N meters
    Time,            // auto-lap every N seconds
    HeartRateZone,   // zone transition
    Auto,            // device-determined
    Custom(String),
}

/// A lap / split / interval within a workout.
///
/// Laps reference into the Streams arrays via start_index/end_index,
/// following Strava's design. This gives O(1) slicing of time-series
/// data for any lap.
///
/// Summary stats are pre-computed at write time to avoid recomputation.
/// Keys follow a flat namespace: "distance", "avg_hr", "max_hr",
/// "avg_speed", "total_calories", "elevation_gain", etc.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct Lap {
    /// Index into streams.timestamps for the start of this lap.
    pub start_index: usize,
    /// Index into streams.timestamps for the end of this lap (inclusive).
    pub end_index: usize,
    /// Pre-computed summary statistics for this lap.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub summary: BTreeMap<String, f64>,
    /// What triggered this lap boundary.
    pub trigger: LapTrigger,
    /// Optional display name (e.g., "Warmup", "Lap 3").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}
```

#### Sport classification (FIT-inspired, two-level)

```rust
/// Primary sport category.
///
/// Bounded enum for the primary category — UI can exhaustively
/// match on this. Based on FIT sport enum + Strava sport_type,
/// reduced to the categories relevant for a fitness tracker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub enum Sport {
    Running,
    Cycling,
    Swimming,
    Walking,
    Hiking,
    Strength,
    HIIT,
    Yoga,
    Rowing,
    Climbing,
    Skiing,
    Other,
}

/// Sub-sport is a free-form string for the specific variant.
///
/// Examples: "TrailRun", "PoolSwim", "OpenWater", "IndoorCycling",
/// "Bouldering", "CrossCountry".
///
/// Kept as String rather than enum because the long tail of sub-sports
/// is enormous (FIT has 100+, HealthKit has 85 types) and new ones
/// appear regularly. Consumers that need to match on sub_sport should
/// use case-insensitive comparison.
pub type SubSport = String;
```

#### Enhanced Workout struct

```rust
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct Workout {
    pub id: String,
    pub version: String,

    /// Primary sport classification.
    /// Replaces the previous Option<String> with a typed enum.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sport: Option<Sport>,

    /// Specific variant within the sport (e.g., "TrailRun" under Running).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sub_sport: Option<SubSport>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,

    /// The workout structure tree. Unchanged from v1.
    pub root: Node,

    /// Time-series sensor data (HR, GPS, pace, power, etc.).
    /// Optional — strength-only workouts may have no streams.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub streams: Option<Streams>,

    /// Laps / splits / intervals with summary statistics.
    /// Optional — not all workouts have laps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub laps: Vec<Lap>,

    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, serde_json::Value>,
}
```

### How different workout types are modeled

#### Strength (unchanged)

```
Workout { sport: Strength }
  root:
    Session "Upper Hypertrophy"
      Block (Parallel) "Superset A"
        Exercise "DB Row"
          Set [30kg × 10 @RPE8]
          Set [30kg × 10 @RPE8.5]
        Exercise "Incline Press"
          Set [25kg × 12]
          Set [25kg × 12]
  streams: None
  laps: []
```

#### Easy run (cardio with streams)

```
Workout { sport: Running, sub_sport: "Easy" }
  root:
    Session "Morning Run"
      Block (Sequential)
        Exercise "run"
          Set [10.47km, 3900s, Pace(372s/km), HR(126), Cal(716)]
  streams:
    timestamps: [0, 5, 10, 15, ...]          // every 5 seconds
    positions: [{51.5,-0.1}, {51.5,-0.1}, ...]
    channels:
      HeartRate: [85, 125, 130, 129, 128, ...]
      Speed:     [0, 2.5, 2.7, 2.8, ...]
      Altitude:  [45, 46, 48, 52, ...]
      Cadence:   [0, 168, 170, 172, ...]
  laps:
    [0..120, summary:{distance:1000, avg_hr:135}, trigger:Distance, name:"km 1"]
    [121..240, summary:{distance:1000, avg_hr:142}, trigger:Distance, name:"km 2"]
    ...
```

#### Interval run (structure + streams)

```
Workout { sport: Running, sub_sport: "Intervals" }
  root:
    Session "Track Session"
      Block (Sequential) "Warmup"
        Exercise "easy run"
          Set [2km, 720s, Pace(360s/km), HR(130)]
      Block (Circuit { rounds: 5 }) "Main Set"
        Exercise "400m hard"
          Set [400m, 84s, Pace(210s/km), HR(175)]
        Exercise "200m jog"
          Set [200m, 70s, Pace(350s/km), HR(145)]
      Block (Sequential) "Cooldown"
        Exercise "easy run"
          Set [1km, 360s, Pace(360s/km), HR(125)]
  streams:
    timestamps: [0, 1, 2, ...]      // every second (high resolution)
    positions: [...]
    channels:
      HeartRate: [75, 78, 82, ...]
      Speed: [0, 2.8, 2.9, ...]
      Cadence: [0, 170, 172, ...]
  laps:
    [0..720, summary:{distance:2000, avg_hr:130}, trigger:Manual, name:"Warmup"]
    [721..805, summary:{distance:400, avg_hr:172}, trigger:Manual, name:"Rep 1"]
    [806..876, summary:{distance:200, avg_hr:148}, trigger:Manual, name:"Rest 1"]
    ...
```

#### Pool swim (structure + swimming-specific)

```
Workout { sport: Swimming, sub_sport: "Pool" }
  root:
    Session "Morning Swim"
      Block (Sequential) "Warmup"
        Exercise "freestyle"
          Set [200m, 240s, HR(115)]
      Block (Circuit { rounds: 4 }) "Main Set"
        Exercise "freestyle"
          Set [100m, 95s, HR(155)]
        Exercise "rest"
          Set [30s]
  streams:
    timestamps: [0, 60, 120, ...]    // per-length, not per-second
    channels:
      HeartRate: [98, 110, 115, ...]
  laps:
    [0..3, summary:{distance:200, avg_hr:115, strokes:180}, name:"Warmup"]
    [4..5, summary:{distance:100, avg_hr:155, strokes:72}, name:"Rep 1"]
    ...
  metadata:
    pool_length: 25
    pool_unit: "Meters"
```

#### CrossFit / mixed (rich tree + streams)

```
Workout { sport: HIIT, sub_sport: "CrossFit" }
  root:
    Session "Fran"
      Block (Circuit { rounds: 1 })
        Exercise "thruster"
          Set [43kg × 21]
        Exercise "pull-up"
          Set [BW × 21]
        Exercise "thruster"
          Set [43kg × 15]
        Exercise "pull-up"
          Set [BW × 15]
        Exercise "thruster"
          Set [43kg × 9]
        Exercise "pull-up"
          Set [BW × 9]
  streams:
    timestamps: [0, 1, 2, ...]
    channels:
      HeartRate: [95, 120, 145, ...]
  laps: []
  metadata:
    wod_type: "21-15-9"
    total_time: "3:42"
```

## Relationship between tree and streams

```
TIME AXIS ──────────────────────────────────────────────────────▶

STRUCTURE (tree):
  [── Warmup Block ──][──── Main Set Block (5 × 400m/200m) ────][─ CD ─]
                       [rep1][rest][rep2][rest][rep3][rest]...

STREAMS (continuous):
  HR:    ▁▂▃▄▄▅▅▆▇▇█▇▆▅▇█▇▆▅▇█▇▆▅▇█▇▆▅▇█▇▆▅▃▂▁
  Speed: ▁▃▅▅▅▅▇▇▁▁▇▇▁▁▇▇▁▁▇▇▁▁▇▇▁▁▅▅▃▁
  GPS:   ○○○○○○○○○○○○○○○○○○○○○○○○○○○○○○○○

LAPS (segments):
  [── lap 1 ──][── lap 2 ──][── lap 3 ──][── lap 4 ──]...
  Each lap has: start_index, end_index → slice into streams
```

The tree has no time dimension — it describes logical structure. Streams have no structure — they are flat time-indexed arrays. Laps bridge the two by referencing stream indices and optionally corresponding to tree blocks.

A future enhancement could add `stream_range: Option<(usize, usize)>` to `Node` to link tree nodes to their time span in the streams, but this is not part of this RFC.

## Backwards compatibility

All new fields are optional or defaulted:

- `streams: Option<Streams>` — skipped if None
- `laps: Vec<Lap>` — skipped if empty (default `[]`)
- `sub_sport: Option<SubSport>` — skipped if None
- `sport: Option<Sport>` — **breaking**: changes from `Option<String>` to `Option<Sport>` enum

### Migration for `sport`

The `sport` field changes from a free-form string to a typed enum. Existing JSON files with `"sport": "strength"` will need the enum to deserialize `"strength"` → `Sport::Strength` (case-insensitive or via serde rename).

Existing values and their mapping:

| Current string | Sport enum | SubSport |
|---|---|---|
| `"strength"` | `Strength` | - |
| `"running"` | `Running` | - |
| `"run"` | `Running` | - |
| `"cycling"` | `Cycling` | - |
| `"swimming"` | `Swimming` | - |
| `"swim"` | `Swimming` | `"Pool"` or `"OpenWater"` |
| `"hiit"` | `HIIT` | - |
| `"yoga"` | `Yoga` | - |
| `"walk"` | `Walking` | - |
| `"hike"` | `Hiking` | - |
| Unknown | `Other` | original string as sub_sport |

### Schema version

Bump to `"1.1.0"` — additive, non-breaking for consumers that ignore unknown fields.

## Storage considerations

Streams can be large. A 1-hour run at 1Hz = 3,600 samples × 5 channels = 18,000 floats. At 8 bytes each, that's ~144KB uncompressed JSON, ~20KB gzipped.

For the Syntax app's file-based vault, recommended approach:

- `.workout.md` — contains the tree structure (exercises, sets, metadata) as before.
- `.workout.streams.json` — sidecar file with the Streams + Laps data, gzipped optional.
- On import from HealthKit/Garmin, both files are written.
- On read, the tree is always loaded; streams are loaded on demand (lazy).

This keeps the human-readable workout log clean and avoids bloating the vault with binary-ish data.

## What this does NOT cover

- **Editing streams** — streams are imported as-is from devices/APIs, never modified by the user.
- **Stream-to-tree linking** — explicitly connecting tree nodes to time ranges in streams (future RFC).
- **Prescriptive workouts** — planned workout templates (FIT Workout files, TrainingPeaks structured workouts). Separate concept from recorded activity data.
- **HRV / beat-to-beat data** — sub-second R-R interval data. Too specialized for v1; can use `Custom` StreamMetric if needed.
- **Multi-sport in the tree** — modeling a triathlon as multiple Sessions under a single Workout. The tree already supports this (Session children under a Day node). Streams would span the whole workout; laps would indicate sport transitions.

## Implementation plan

### Phase 1: SDK types (this RFC)

Add `Stream`, `Streams`, `Position`, `Lap`, `LapTrigger`, `Sport`, `SubSport` to the Rust crate. Update `Workout` struct. Update TypeScript mirror types. Add JSON examples for cardio workouts with streams. Bump to v1.1.0.

### Phase 2: Cardio in Syntax app

In `packages/core/src/bridge.ts`: synthesize Exercise + Set from cardio WorkoutLog metadata. In `healthKitMapping.ts`: populate ExerciseLog from HealthKit cardio data. In `treeStats.ts`: aggregate cardio measures (distance, duration, calories). In `BlueprintNode.tsx`: measure-driven rendering for all Set types.

### Phase 3: Stream import

In `healthKitSync.ts`: query HKQuantitySample (HR) and HKWorkoutRoute (GPS) and populate `Streams`. Write `.workout.streams.json` sidecar. In Blueprint: overlay HR sparkline on tree visualization.

### Phase 4: Lap support

Parse lap data from HealthKit `HKWorkoutEvent` (type=lap). Display lap splits in workout detail view. Lap-scoped summary stats.

## References

- [Garmin FIT SDK](https://developer.garmin.com/fit/overview/) — Activity → Session → Lap → Record hierarchy, Set message for strength, sport/sub_sport enums
- [Strava API v3](https://developers.strava.com/docs/reference/) — Streams (index-aligned parallel arrays), Laps with start_index/end_index, ~50 sport_types
- [Apple HealthKit](https://developer.apple.com/documentation/healthkit/hkworkout) — HKWorkout → HKWorkoutActivity → HKWorkoutEvent, associated HKQuantitySample, 85 activity types
- [TCX Schema](https://www8.garmin.com/xmlschemas/TrainingCenterDatabasev2.xsd) — Activity → Lap → Track → Trackpoint, summary stats on Lap
- [GPX 1.1](https://www.topografix.com/GPX/1/1/) — Track → TrackSegment → TrackPoint, Garmin extensions for HR/cadence/speed
