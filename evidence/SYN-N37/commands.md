# SYN-N37 command semantics

`StartWorkout`, `EditSet`, `DeleteSet`, and `FinishWorkout` edit a supported `.workout.md` the same way `AddSet` does. A command changes the target line, or inserts one new line. Every other byte stays as it was, including exercise numbering, metadata key spelling, notes, `---`, and `*syntax*`. The document is reparsed after the splice. If that parse is read-only, the command is rejected and the caller's source is left untouched.

A document that already contains an unpreserved construct is read-only. Every command on it returns `unsupported_syntax` (`EditError::ReadOnly`) before index or field checks, and the source is not modified.

Indexes are positions in this parse. `ExerciseRef` is the exercise index. A set index counts sets of that exercise only. Nothing writes a set id. Duplicate exercise names stay distinct because the index, not the name, selects the block.

`SetDraft` formatting is the `AddSet` canonical line, including `50m × 2:40 @152kg`. `EditSet` replaces the whole set body with that line. It is not a patch of one annotation.

## StartWorkout

Inserts one heading line at byte 0:

| date | title | line |
| --- | --- | --- |
| `YYYY-MM-DD` | text | `# {date} {title}` |
| `YYYY-MM-DD` | absent | `# {date}` |
| absent | text | `# {title}` |

The date check is the parser's 10-character `YYYY-MM-DD` pattern, not a calendar date. Empty or whitespace-only fields are absent. A title must be one line: control characters, including newlines, are `invalid_heading`. Both fields absent is `invalid_heading` (`StartWorkout needs a date or a title`).

If the document already has a `#` heading, the result is `already_started`. The existing heading is not rewritten, so a prose date or a different title is preserved.

The new line uses the file's newline (`\n`, `\r\n`, or `\r`). On an empty file the result is the heading plus that newline.

## EditSet

Replaces the text after the `- ` marker on the addressed set line. Indentation before the marker and the line ending stay. The new text is the canonical set line.

| condition | code | source |
| --- | --- | --- |
| exercise index past the end | `unknown_exercise` | unchanged |
| set index past that exercise's sets | `unknown_set` | unchanged |
| draft rejected by the `AddSet` writer (`60m`, quote in a note, weight without a unit, reps without a load) | `invalid_set` | unchanged |

A line that already matches the draft is a successful candidate and is byte-identical to the input.

## DeleteSet

Removes the addressed set line, including its line ending. The exercise heading stays, including when it was the exercise's only set. The same index errors as `EditSet` apply. No `> set removed` note is inserted.

## FinishWorkout

A workout is finished when a metadata line has key `status` and value `finished`, compared without regard to case. The 1.0.5 grammar has no separate finished flag; this is an ordinary `key: value` line.

| document | result |
| --- | --- |
| no heading and no exercise | `not_started`, source unchanged |
| a `status` value of `finished` | `already_finished`, source unchanged |
| some other `status` value, and a heading or an exercise | that line is replaced by `status: finished` |
| no `status` line | one `status: finished` line is inserted |

The insertion point is the end of the last metadata line before the first exercise, or the end of the heading when there is no metadata, or byte 0 when the file has exercises and neither. The line ending matches the file. Finishing does not lock the file: `AddSet`, `EditSet`, and `DeleteSet` still apply. `StartWorkout` still sees the heading and returns `already_started`.

## Read-only files

`run-with-streams.workout.md`, `drop-set.workout.md`, and `hybrid-with-laps.workout.md` reject all four commands with `unsupported_syntax`. `format` stays equal to the input. On a read-only file this wins over `already_started` and `unknown_set`.
