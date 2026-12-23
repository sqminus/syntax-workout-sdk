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

## Offline translations

Edit `catalog/locales/<tag>.json` in this repository. The `zh-Hans` pack
covers 350 names, 61 terms and 13 sets of instructions. The Chinese cues
adapt the English guidance on push-up hand spacing, plank duration and
squat depth to individual control and posture. The source hashes track
the original steps. They do not certify safety. Have a qualified coach
review these adaptations before distribution.

Keep the base catalog and every stored name in
English. A localized label or alias helps with display and search only.
After a selection, return the original exercise and retain its ID and
canonical name. Leave custom names and user text alone.

Schema 1 uses a language tag matching the file stem, an `exercises` object
keyed by stable catalog IDs and a `terms` object keyed by the original
`group.`, `equipment.` or `muscle.` token. Omit missing entries to keep the
English fallback. A minimal pack looks like this.

```json
{
  "schema": 1,
  "locale": "zh-Hans",
  "exercises": {
    "bench-press": {"name": "卧推", "aliases": ["平板卧推"]}
  },
  "terms": {"group.chest": "胸部", "equipment.barbell": "杠铃"}
}
```

- Use a nonempty name. Omit `aliases` when there are no alternatives.
  Multiple IDs may share a label. Show all candidates with distinguishing
  details, such as equipment and the original name. Export checks labels
  against both SDK and mobile names and aliases. For an intentional
  ambiguity, record the normalized label and sorted IDs in
  `REVIEWED_AMBIGUITIES` in `catalog/localize.py` and test both choices.
- Translate instructions as a complete ordered list after reviewing every
  source step. Include `sourceInstructionsSha256` with the SHA-256 of the
  compact UTF-8 JSON array of English steps, without ASCII escaping or a
  trailing newline. When the source changes, review the translation again
  or omit both fields to use English. Have a fluent reviewer check safety
  and exercise terminology before distribution.
- Keep app interface copy in the client. Existing CLI, SDK and binding
  behavior does not depend on the device locale.

Run the following commands from the SDK root. Substitute the path to the
mobile client for `../syntax`. The SDK checkout must include the Git commit
recorded in the client's `sdk/syntax-workout-sdk.rev`. The current English
catalog must match that commit byte for byte. Translation changes alone
can use a newer SDK checkout.

```sh
python3 -m unittest catalog/test_sync_catalog.py catalog/test_localize.py
python3 catalog/localize.py ../syntax --locale zh-Hans
python3 catalog/localize.py ../syntax --locale zh-Hans --check
```

The exporter compares IDs, English names, instructions and classification
tokens with the mobile catalog. It reports name and step coverage,
ambiguous search labels and changed IDs. It writes a pack and a sibling
manifest beneath `ios/Syntax/Catalog/`. Android copies the same files.
Run with `--check` to compare both files byte for byte without writing.

The manifest records the binary SDK pin, the SHA-256 of the raw mobile
catalog and the SHA-256 of the exported pack including its final newline.
The mapping digest covers the compact UTF-8 JSON array of
`[id, English name]` pairs sorted by ID with no trailing newline.
Include the translation source revision and pack digest in the review.
Update a client's independent pack checksum only after verifying the
export. Never edit generated copies by hand.
