# Standard exercise catalog

Consumers use the checked-in `exercise-catalog.json`. To regenerate, run
`python3 catalog/sync_catalog.py` from the repository root with both source
repositories cloned under `~/dev/syntax-upstream`. Override these locations
with `--workout-guide-dir` and `--free-exercise-db-dir`. The generator reads
metadata from the commits in `sources.lock.json` and checks for the
corresponding pose frames in the local Workout Guide checkout.

`legacy-ios.json` is the pinned compatibility baseline. Changes to exercises,
synonyms, and source mappings belong in `curated_additions.json`. Keep existing
names and identifiers stable when regenerating. The catalog includes metadata
from [Free Exercise DB](https://github.com/yuhonas/free-exercise-db) under the
Unlicense. Illustration identifiers refer to [Workout Guide](https://github.com/bryllim/workout-guide)
frames by Bryl Lim adapted from [Everkinetic](https://github.com/everkinetic/data)
under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).
The pinned manifest in `sources.lock.json` links to the sources and recorded
changes for each frame. Mobile exports copy the SVGs and update `NOTICE`.

```sh
python3 catalog/sync_catalog.py --check --workout-guide-dir ~/dev/syntax-upstream/workout-guide
python3 -m unittest catalog/test_sync_catalog.py
python3 catalog/sync_catalog.py --export-ios ~/github/personal/syntax-app --workout-guide-dir ~/dev/syntax-upstream/workout-guide
python3 catalog/sync_catalog.py --export-android ~/github/personal/syntax-android --workout-guide-dir ~/dev/syntax-upstream/workout-guide
```

`syntax exercises --json` and `syntax_exercises` expose the reference catalog
as `builtin_exercises` alongside the vault's existing `exercises` and
`count` fields. For custom entries, repeat `--instructions` for each step
and use `--base-exercise NAME` to name the base exercise. MCP takes
`instructions` as an array and `base_exercise` as a string. Duplicate
errors include the canonical `matched` name. Use `--force` to override
a standard name or alias match and `--update` to edit a stored custom row.
