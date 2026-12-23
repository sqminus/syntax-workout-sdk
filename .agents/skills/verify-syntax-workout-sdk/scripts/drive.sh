#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
use_run "$1"
set -x
bin=$CARGO_TARGET_DIR/debug
cli() { "$bin/syntax" --vault "$work" --json "$@"; }
cli validate --strict > "$run/validate.json"
cli summary > "$run/stats.json"
cli next set --title Push --exercise 'Bench Press | 5x5' > "$run/set.json"
cp "$work/next.md" "$run/next.md"
cli next show > "$run/show.json"
cli next set --title Push --exercise 'Bench Press | 5x5' > "$run/repeat.json"
cmp "$run/next.md" "$work/next.md"
cmp crates/markdown/tests/fixtures/syn-n05/push-day.workout.md "$work/workouts/push-day.workout.md"
rc=0
cli pr --exercise missing > "$run/error.json" || rc=$?
test "$rc" = 1
python3 -I - "$run" > "$run/digests.txt" <<'PY'
import hashlib, json, sys
from pathlib import Path
run = Path(sys.argv[1])
def read(name):
    return json.loads((run / (name + ".json")).read_bytes())
assert read("validate")["ok"] and read("validate")["file_count"] == 1
stats = read("stats")
assert (stats["workout_count"], stats["total_sets"], stats["total_volume_kg"]) == (1, 10, 1539.57)
assert "missing" in read("error")["error"]
plan = (run / "next.md").read_bytes()
for name in ("set", "show", "repeat"):
    data = read(name)
    assert data["title"] == "Push" and data["markdown"].encode() == plan
    assert data["exercises"] == [{"name": "Bench Press", "target": "5x5"}]
    print(hashlib.sha256(data["markdown"].encode()).hexdigest(), name)
PY
cargo test --locked -p syntax-workout-markdown --test markdown_prototype
cargo test --locked -p syntax-workout-import --test import

ext=so
if [[ $(uname -s) == Darwin ]]; then ext=dylib; fi
cp "$bin/libsyntax_workout_sdk.$ext" "$work/syntax_workout_sdk.so"
cp "$bin/libsyntax_workout_napi.$ext" "$work/sdk.node"
sample=examples/strength/straight-sets.json
python3 -I - "$work" "$sample" > "$run/python.json" <<'PY'
import json, sys
from pathlib import Path
sys.path.insert(0, sys.argv[1])
import syntax_workout_sdk as sdk
raw = Path(sys.argv[2]).read_text()
assert sdk.parse_workout(raw)["root"]["name"] == "Push Day A"
assert sdk.validate_workout(raw) == []
stats = sdk.compute_tree_stats(raw)
assert (stats["total_sets"], stats["total_reps"], stats["total_volume_kg"]) == (3, 14, 1120)
print(json.dumps(stats))
PY
node - "$work/sdk.node" "$sample" > "$run/node.json" <<'JS'
const assert = require('node:assert/strict')
const sdk = require(process.argv[2])
const raw = require('node:fs').readFileSync(process.argv[3], 'utf8')
const result = sdk.parseWorkout(raw)
assert.equal(JSON.parse(result).root.name, 'Push Day A')
assert.equal(sdk.parseWorkout(result), result)
assert.equal(sdk.countSets(result), 3)
assert.deepEqual(sdk.validateWorkout(result), [])
assert.throws(() => sdk.parseWorkout('not json'), /parse error/)
console.log(result)
JS
if [[ $ext == dylib ]] && swift --version; then
    echo failed > "$run/swift"
    TMPDIR="$work" SWIFT_BUILD_PATH="$work/swift" bash bindings/swift/scripts/check-host.sh
    echo passed > "$run/swift"
else
    echo skipped > "$run/swift"
fi
