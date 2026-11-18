# Fixture provenance

- The existing implementation and its rebuild plan have been inspected internally. No source
  files or real user data have been copied into this public repository.
- The private workspace manifest reports version `0.1.0`; it does not establish the App Store
  release version.
- The inspected native project settings report iOS marketing version `1.0.5`; Android Gradle
  reports version name `1.0.2` and version code `5`. These are repository settings, not
  independently verified current store listings.
- The separate `syntax-workout-sdk` currently represents workouts as JSON trees and publishes
  Rust, Node, and Python interfaces. It has no Swift/UniFFI binding or released-app Markdown
  adapter yet; fixture work must keep this distinction visible.
- The compatibility shape was characterized from the existing Markdown parser/formatter and
  templates: `*.workout.md` uses a dated H1, key/value metadata, exercise H2/H3 headings,
  set lines, blockquote notes, and optional fenced stream/lap blocks. Plans use H1 plus
  `Targets` and `Exercises` sections; settings include `.syntax/config.yaml`,
  `preferences.md`, and `exercises.json`.
- These examples are synthetic and intentionally contain no user workout records.
- Before publishing fixtures as a compatibility baseline, identify the exact released build,
  map its routes/features/entitlements/API effects, and construct synthetic cases reviewed
  against observable released behavior.

## SYN-N03 additions

The workout files listed in `README.md` were written for the slice parity corpus. Names,
weights, routes, and the HealthKit UUID are invented. Nothing was copied from `Test-vault/`,
a personal export, or the released app's interface.

The grammar follows `yuanjiadesu/syntax` at `57d0cae0b0631b5d862191e4fb19a20ef222e349`
(`packages/core/src/parser.ts` blob `7f97555c7f70afb6b6f46d4a46669e546def78e7` and
`packages/core/src/format.ts` blob `d300fed6eef491879e88b18725846fe81c140bc7`). Those blobs
are the same on `dev`. The files already in this directory before that pass were left
byte-identical. Parsed and formatted results are recorded outside this repository.
