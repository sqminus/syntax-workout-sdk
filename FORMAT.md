# Syntax Markdown format

A vault is a folder containing UTF-8 text files. The table lists the main file types.

| Path relative to the vault | Purpose |
| --- | --- |
| `workouts/<timestamp>.workout.md` | One workout session per file |
| `next.md` | One planned session |
| `programs/<slug>.md` | Reusable routines |
| `coach.md` | Free-form coaching context |
| `exercises.json` | Custom exercise catalog |

## Workout sessions

Use a `# YYYY-MM-DD Title` heading, optional `key: value` metadata before the
first exercise, and one `## Exercise Name` section per exercise occurrence.
Repeated exercise names are allowed. Use `status: finished` for a completed
session. Use `> ` lines for notes and `- ` lines for sets.

```markdown
# 2026-01-05 Upper Body

status: finished

## Bench Press
- 60kg × 8 *warmup*
- 80kg × 5 @RPE8 "Last set"

## Pull-Up
- BW × 8

## Rowing
- 500m × 2:05
```

| Set form | Example |
| --- | --- |
| Load and reps | `80kg × 5`, `135lbs × 5`, `BW × 8` |
| Time or distance | `45s`, `500m` |
| Distance and time | `500m × 2:05` |
| Distance and time with a load | `50m × 2:40 @152kg` |
| Labeled entry | `pace: 5:00/km` |

The canonical separator is `×`. A set may have an RPE, a `*warmup*` marker, or
one double-quoted note. Warmup sets are excluded from working volume and PRs.

The [Markdown parser](crates/markdown/src/lib.rs) preserves source bytes on
read and format. Documents with unsupported constructs such as fenced streams,
laps, or unrecognized set lines are read-only for SDK edit commands. Use
`syntax validate --json` for diagnostics.

## Plans and routines

Use a `# Title` and an `## Exercises` section with one `- Name` or
`- Name | Target` per line. Targets are free text. For `next.md`, optional
`note:` and `scheduled: YYYY-MM-DD` metadata come before the exercises section.

```markdown
# Upper Body

note: Repeat the previous working load
scheduled: 2026-01-06

## Exercises
- Bench Press | 3×5 @ 80kg
- Pull-Up
```

Routines use the same exercise entries and can include an `## Targets`
section after the exercise list, with items such as `- chest: 60`. Use
`syntax next set` and `syntax routine set` to write the canonical format.
