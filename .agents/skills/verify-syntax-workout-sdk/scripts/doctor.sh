#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
use_run "$1"
set -x
git rev-parse HEAD
cargo --version
python3 --version
node --version
"$CARGO_TARGET_DIR/debug/syntax" --version
test -s "$work/workouts/push-day.workout.md"
