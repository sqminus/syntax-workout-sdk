# SYN-N37 compatibility with the 1.0.5 parser

Command output stays on the 1.0.5 grammar. This file records what the vendored TypeScript parser and formatter do with the markdown produced by `StartWorkout`, `EditSet`, `DeleteSet`, and `FinishWorkout`. The oracle sources were not modified.

- Parser commit: `57d0cae0b0631b5d862191e4fb19a20ef222e349` (`yuanjiadesu/syntax` `main`, the 1.0.5 parser pinned by the SYN-N03 manifest)
- Candidates are built in `oracle_reads_command_output` (`crates/markdown/tests/syn_n37.rs`) from `push-day.workout.md`, `hybrid-half-sim.workout.md`, `unstarted-strength.workout.md`, and an empty document. They are written to a temp directory and deleted after the run.
- Command: `node crates/markdown/tests/oracle/run-oracle.mjs crates/markdown/tests/oracle/src <temp dir>`
- The runner is the same one recorded for SYN-N29: it copies the vendored sources, rewrites relative imports from `.js` to `.ts`, and calls `parseAndValidate` and `formatWorkout`.
- Node used for this record: v22.23.4

## What it reads

`parseAndValidate` accepts every candidate (`valid: true`, no validation errors).

| candidate | read back |
| --- | --- |
| `StartWorkout` on an empty file, `# 2026-02-19 Push` | `date` `2026-02-19`, `title` `Push`, no exercises |
| `StartWorkout` on `unstarted-strength.workout.md` | `date` `2026-06-06`, `title` `Strength`, Bench Press `80kg × 5`, Squat `100kg × 3` |
| `EditSet` on push day, bench set 1 → `82.5kg × 5 @RPE8.5 "felt strong"` | `weight` 82.5, `unit` `kg`, `reps` 5, `rpe` 8.5, `note` `felt strong`. The warmup set and the third set stay. |
| `DeleteSet` of that same bench line | Bench Press has two sets (`40kg × 10` warmup, then `80kg × 5`). The session note stays `Session notes here.` |
| `FinishWorkout` on push day | `metadata.status` is `finished`. `heart_rate` is still read as `heartRate` `152avg / 171max`. Sets and the note are unchanged. |
| `FinishWorkout` on the hybrid file | `metadata.type` stays `hybrid`, `metadata.status` is `finished`, `location` stays `box` |

`status: finished` is an ordinary metadata line. The 1.0.5 types have no finished flag. The parser stores the key on `metadata`, and `formatWorkout` prints `status: finished` again because `status` is not in `META_KEY_DISPLAY`.

## What it does not keep

Same limit as SYN-N29, now on lines `EditSet` wrote. A distance × time load is dropped. `50m × 2:40 @160kg` is stored as `distance` `50m` and `duration` `2:40`, with no `weight`. `200m × 1:55 @50kg "2×24kg"` keeps the distance, the duration, and the note, and drops 50kg. The untouched sled line `50m × 2:40 @152kg @RPE8 *warmup* "opener"` still keeps RPE, warmup, and the note, and still drops 152kg. `6kg × 100` is still weight × reps.

`formatEqualsInput` is false for every candidate. `formatWorkout` inserts `source: syntax` when `source` is absent, appends the `---` / `*syntax*` watermark, and prints a set that has a duration and no weight or reps as the duration alone. On the edited push-day file that turns `5km × 25:00` into `25:00`, a bare `5km` into an empty `- ` line, and `Pace: 5:30/km` into the note `"Pace: 5:30/km"`. On the edited hybrid file, `50m × 2:40 @160kg` comes back as `2:40`. This prototype does not apply those rewrites. Removing the one edited or inserted line from a candidate restores the source bytes.

## `edited-hybrid.workout.md`

`EditSet` changed sled set 0 to `50m × 2:40 @160kg` and farmers carry to `200m × 1:55 @50kg "2×24kg"`.

### Fields from `parseAndValidate`

`formatEqualsInput`: false

Validation:

```json
{
  "valid": true,
  "errors": []
}
```

Sled Push and Farmers Carry from the parsed log (the load is absent on both):

```json
{
  "name": "Sled Push",
  "sets": [
    {
      "distance": "50m",
      "duration": "2:40"
    },
    {
      "warmup": true,
      "note": "opener",
      "rpe": 8,
      "distance": "50m",
      "duration": "2:40"
    }
  ]
}
```

```json
{
  "name": "Farmers Carry",
  "sets": [
    {
      "note": "2×24kg",
      "distance": "200m",
      "duration": "1:55"
    }
  ]
}
```

No set in that log has `weight` 160, 152, or 50. Wall balls still have `weight` 6.

### `formatWorkout` output

````markdown
# 2026-11-19 Hybrid Half Sim

type: hybrid
location: box
source: syntax

## SkiErg
- 40kg × 8 *warmup*
- 1:30 @RPE6

## Run
- 1:45

## Sled Push
- 2:40
- 2:40 @RPE8 *warmup* "opener"

## Run
- 1:50 @RPE7

## Farmers Carry
- 1:55 "2×24kg"

## Run
- 

## Wall Balls
- 6kg × 100
- 6kg × 100 @RPE9 "unbroken"

## Bench Press
- 80kg × 5

---
*syntax*
````

## `finished-push.workout.md`

`FinishWorkout` inserted `status: finished` after `heart_rate`. The parser kept the inserted key and the pre-existing sets.

### Fields from `parseAndValidate`

`formatEqualsInput`: false

Validation:

```json
{
  "valid": true,
  "errors": []
}
```

```json
{
  "date": "2026-02-19",
  "title": "Push Day A",
  "metadata": {
    "bodyweight": "78kg",
    "heartRate": "152avg / 171max",
    "location": "Home Gym",
    "status": "finished"
  }
}
```

Bench Press set 1 is still `weight` 80, `reps` 5, `rpe` 8, `note` `felt strong`. The blockquote is still `Session notes here.`

### `formatWorkout` metadata and the first exercise

````markdown
# 2026-02-19 Push Day A

bodyweight: 78kg
location: Home Gym
heart_rate: 152avg / 171max
status: finished
source: syntax

## Bench Press
- 40kg × 10 *warmup*
- 80kg × 5 @RPE8 "felt strong"
- 80kg × 5
````

The rest of the formatter output drops running distance the same way as above, then writes the note, `---`, and `*syntax*`.

## `edited-push.workout.md`

The replacement line is read in full: `weight` 82.5, `reps` 5, `rpe` 8.5, `note` `felt strong`, `unit` `kg`. `formatWorkout` prints that line back as `82.5kg × 5 @RPE8.5 "felt strong"`. The other strength sets round-trip. The running lines are rewritten as described above.

## `deleted-push.workout.md`

Bench Press has two sets. The deleted `80kg × 5 @RPE8 "felt strong"` line is not in the parsed log. Overhead press, pull-ups, the plank, and the session note are unchanged. `formatWorkout` prints the two remaining bench sets and rewrites the running lines.

## `started-empty.workout.md` and `started-strength.workout.md`

The empty start parses as date `2026-02-19`, title `Push`, and no exercises or metadata. The strength start parses as date `2026-06-06`, title `Strength`, Bench Press `80 × 5`, and Squat `100 × 3`. `formatWorkout` inserts `source: syntax` and the watermark on both, and otherwise reprints the heading and the two strength sets.
