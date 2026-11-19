# SYN-N29 compatibility with the 1.0.5 parser

The workout Markdown stays 1.0.5-compatible. This file records what the vendored TypeScript parser and formatter actually do with the three `syn-n29` fixtures. The oracle sources were not modified.

- Parser commit: `57d0cae0b0631b5d862191e4fb19a20ef222e349` (`yuanjiadesu/syntax` `main`, the 1.0.5 parser pinned by the SYN-N03 manifest)
- Command: `node crates/markdown/tests/oracle/run-oracle.mjs crates/markdown/tests/oracle/src crates/markdown/tests/fixtures/syn-n29`
- The runner copies `parser.ts`, `format.ts`, `validation.ts`, `sanitize.ts`, and `types.ts` into a temp directory, rewrites relative imports from `.js` to `.ts`, and calls `parseAndValidate` and `formatWorkout` via `node --experimental-strip-types`
- Node used for this record: v22.23.4

## Reading

The 1.0.5 parser accepts every fixture (`valid: true`, no validation errors). On `distance × time @load` it stores `distance` and `duration` and does not store the load. `@RPE`, `*warmup*`, and a quoted note are still read. `6kg × 100` is still weight × reps. `type: hybrid` is metadata.

`formatWorkout` prints a set that has a duration and no weight or reps as the duration alone, so a distance × time line comes back as the time only (`50m × 2:40 @152kg` becomes `2:40`, `25m × 0:45 @300lbs` becomes `0:45`). The distance-only `200m` run has neither a duration nor a weight, so `formatSet` emits no token and that line is `- ` (dash, space). The formatter also inserts `source: syntax` when `source` is absent, appends the `---` / `*syntax*` watermark, and rewrites the laps separator row. `formatEqualsInput` is false for all three files.

## `hybrid-half-sim.workout.md`

Loaded lines the parser kept, with the load absent:

| source line | fields kept |
| --- | --- |
| `50m × 2:40 @152kg` | `distance` `50m`, `duration` `2:40` |
| `50m × 2:40 @152kg @RPE8 *warmup* "opener"` | those, plus `rpe` 8, `warmup` true, `note` `opener` |
| `200m × 1:55 @48kg "2×24kg"` | `distance` `200m`, `duration` `1:55`, `note` `2×24kg` |

No set in the parsed log has `weight` 152, 48, or a load unit on those lines. `6kg × 100` still has `weight` 6, `unit` `kg`, `reps` 100. The three `Run` exercises stay separate.

### Fields from `parseAndValidate`

`formatEqualsInput`: false

Validation:

```json
{
  "valid": true,
  "errors": []
}
```

Parsed log:

```json
{
  "date": "2026-11-19",
  "title": "Hybrid Half Sim",
  "metadata": {
    "type": "hybrid",
    "location": "box"
  },
  "exercises": [
    {
      "name": "SkiErg",
      "sets": [
        {
          "warmup": true,
          "weight": 40,
          "unit": "kg",
          "reps": 8
        },
        {
          "rpe": 6,
          "duration": "1:30"
        }
      ]
    },
    {
      "name": "Run",
      "sets": [
        {
          "distance": "400m",
          "duration": "1:45"
        }
      ]
    },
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
    },
    {
      "name": "Run",
      "sets": [
        {
          "rpe": 7,
          "distance": "400m",
          "duration": "1:50"
        }
      ]
    },
    {
      "name": "Farmers Carry",
      "sets": [
        {
          "note": "2×24kg",
          "distance": "200m",
          "duration": "1:55"
        }
      ]
    },
    {
      "name": "Run",
      "sets": [
        {
          "distance": "200m"
        }
      ]
    },
    {
      "name": "Wall Balls",
      "sets": [
        {
          "weight": 6,
          "unit": "kg",
          "reps": 100
        },
        {
          "note": "unbroken",
          "rpe": 9,
          "weight": 6,
          "unit": "kg",
          "reps": 100
        }
      ]
    },
    {
      "name": "Bench Press",
      "sets": [
        {
          "weight": 80,
          "unit": "kg",
          "reps": 5
        }
      ]
    }
  ],
  "notes": []
}
```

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

## `sled-push-lbs.workout.md`

`25m × 0:45 @300lbs` is `distance` `25m` and `duration` `0:45`. The second line also keeps `rpe` 9, `warmup` true, and `note` `first push`. Neither set has `weight` 300 or `unit` `lbs`. The formatter writes `0:45` and `0:45 @RPE9 *warmup* "first push"`.

### Fields from `parseAndValidate`

`formatEqualsInput`: false

Validation:

```json
{
  "valid": true,
  "errors": []
}
```

Parsed log:

```json
{
  "date": "2026-11-19",
  "title": "Sled Push Lbs",
  "metadata": {
    "type": "hybrid"
  },
  "exercises": [
    {
      "name": "Sled Push",
      "sets": [
        {
          "distance": "25m",
          "duration": "0:45"
        },
        {
          "warmup": true,
          "note": "first push",
          "rpe": 9,
          "distance": "25m",
          "duration": "0:45"
        }
      ]
    },
    {
      "name": "Run",
      "sets": [
        {
          "distance": "100m",
          "duration": "0:20"
        }
      ]
    }
  ],
  "notes": []
}
```

### `formatWorkout` output

````markdown
# 2026-11-19 Sled Push Lbs

type: hybrid
source: syntax

## Sled Push
- 0:45
- 0:45 @RPE9 *warmup* "first push"

## Run
- 0:20

---
*syntax*
````

## `hybrid-with-laps.workout.md`

The file parses, including the laps table. The Roxzone row is a lap named `Roxzone` (`summary.distance` 80, `summary.duration` 25, `summary.avg_hr` 148, `trigger` `Manual`). `50m × 2:40 @152kg "race"` keeps `distance`, `duration`, and `note`, and drops 152kg. The formatter writes that set as `2:40 "race"` and reprints the laps table, including the Roxzone row, with a spaced separator line.

### Fields from `parseAndValidate`

`formatEqualsInput`: false

Validation:

```json
{
  "valid": true,
  "errors": []
}
```

Parsed log:

```json
{
  "date": "2026-11-19",
  "title": "Hybrid With Laps",
  "metadata": {
    "type": "hybrid",
    "distance": "1km"
  },
  "exercises": [
    {
      "name": "Run",
      "sets": [
        {
          "rpe": 6,
          "distance": "400m",
          "duration": "1:40"
        }
      ]
    },
    {
      "name": "Sled Push",
      "sets": [
        {
          "note": "race",
          "distance": "50m",
          "duration": "2:40"
        }
      ]
    },
    {
      "name": "Wall Balls",
      "sets": [
        {
          "weight": 6,
          "unit": "kg",
          "reps": 100
        }
      ]
    }
  ],
  "notes": [],
  "laps": [
    {
      "trigger": "Distance",
      "name": "Run",
      "summary": {
        "distance": 400,
        "duration": 100,
        "avg_hr": 155
      }
    },
    {
      "trigger": "Manual",
      "name": "Roxzone",
      "summary": {
        "distance": 80,
        "duration": 25,
        "avg_hr": 148
      }
    },
    {
      "trigger": "Manual",
      "name": "Sled Push",
      "summary": {
        "distance": 50,
        "duration": 160,
        "avg_hr": 170
      }
    }
  ]
}
```

### `formatWorkout` output

````markdown
# 2026-11-19 Hybrid With Laps

type: hybrid
distance: 1km
source: syntax

## Run
- 1:40 @RPE6

## Sled Push
- 2:40 "race"

## Wall Balls
- 6kg × 100

```laps
| # | Name | Distance | Duration | Avg HR | Trigger |
| --- | --- | --- | --- | --- | --- |
| 1 | Run | 400m | 1:40 | 155 | distance |
| 2 | Roxzone | 80m | 0:25 | 148 | manual |
| 3 | Sled Push | 50m | 2:40 | 170 | manual |
```

---
*syntax*
````

