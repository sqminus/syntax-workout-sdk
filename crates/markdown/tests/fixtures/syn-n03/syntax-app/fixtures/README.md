# Compatibility fixtures

This directory will contain synthetic, publishable Markdown examples and expected outcomes.
Every fixture must be reviewed for personal information before it is committed. Never put a
real vault, export, or workout history in this directory.

The baseline is being characterized from the released Syntax app and its tests. See
`provenance.md` for currently confirmed provenance and the remaining evidence needed before
fixtures can be described as representative of the App Store binary.

## Workout corpus

Synthetic `.workout.md` files live in `vault/workouts/`. They illustrate the public Markdown
grammar. They are not a personal training log.

| File | Edge |
| --- | --- |
| `2026-06-01_090000.workout.md` | Dated title, kg, bodyweight, warmup, RPE, set note, timed set, unknown metadata |
| `malformed.workout.md` | Unparsed set line and an empty metadata value |
| `legacy-title-no-date.workout.md` | Heading with no ISO date |
| `legacy-title-prose-date.workout.md` | Prose date kept as title text |
| `2026-06-04_090000.workout.md` | Filename date differs from the H1 date |
| `units-kg-lbs-bodyweight.workout.md` | kg, lbs, and bodyweight sets |
| `rpe-warmup-notes.workout.md` | Decimal RPE, warmup, quoted notes, blockquote |
| `timed-and-cardio.workout.md` | Timed sets and cardio distance/pace lines |
| `custom-and-duplicate-names.workout.md` | Custom name, numbered heading, duplicate name |
| `imported-strava.workout.md` | Strava-style source metadata |
| `imported-healthkit.workout.md` | Stored HealthKit identifiers |
| `streams-and-laps.workout.md` | Heart-rate, speed, position, and lap blocks |
| `empty.workout.md` | Zero bytes |
| `whitespace-only.workout.md` | A single newline |
| `malformed-unclosed-fence.workout.md` | Missing date, out-of-range set, unclosed fence |
| `external-edit.workout.md` | Comment and trailing line an external editor might add |
| `set-lifecycle-added.workout.md` | One logged set |
| `set-lifecycle-edited.workout.md` | That set after an edit |
| `set-lifecycle-deleted.workout.md` | Exercise kept, set line removed |
