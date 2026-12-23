# Workouts and vault

Drive runs the built `syntax --vault "$work" --json` against a copy of `syn-n05/push-day.workout.md`.

| Journey | Driver | Required evidence |
|---|---|---|
| Parse and validate | `validate --strict` | `validate.json` reports one valid file. |
| Stats | `summary` | `stats.json` reports one workout, 10 sets and 1539.57 kg. |
| Write and reparse | `next set --title Push --exercise 'Bench Press \| 5x5'`, `next show`, repeat set | `set.json`, `show.json` and `repeat.json` preserve title and target. Markdown bytes match `next.md` and all SHA-256 values in `digests.txt` agree. The source workout stays unchanged. |
| Query error | `pr --exercise missing` | Exit 1 and an error naming the missing exercise in `error.json`. |
| Edit workout | `cargo test -p syntax-workout-markdown --test markdown_prototype` | `drive.log` shows byte-identical formatting, canonical set insertion, CRLF preservation and rejection of quoted notes. |
| Import | `cargo test -p syntax-workout-import --test import` | `drive.log` shows Strong and Hevy round-trips, repeated-key hashing, idempotent reimport and conflict protection. |
