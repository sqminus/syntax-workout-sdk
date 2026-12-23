#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
run_path "$1"
mkdir "$work"
echo "$1" > "$1/work/.owner"
use_run "$1"
set -x
mkdir "$work/workouts"
cp crates/markdown/tests/fixtures/syn-n05/push-day.workout.md "$work/workouts/"
cargo build --locked -p syntax-cli -p syntax-workout-napi
if [[ $(uname -s) == Darwin ]]; then
    cargo rustc --locked -p syntax-workout-python --lib -- -C link-arg=-undefined -C link-arg=dynamic_lookup
else
    cargo build --locked -p syntax-workout-python
fi
