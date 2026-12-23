#!/usr/bin/env bash
set -euo pipefail
steps=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
cd -P "$steps/../../../.."
[[ ! -L .verification ]]

run_path() {
    run=${1:?missing absolute evidence directory}
    [[ ${run%/*} == "$PWD/.verification" && ${run##*/} =~ ^run[.][[:alnum:]]{8}$ ]]
    [[ ! -L $run && -d $run ]]
    work=$run/work
}

use_run() {
    run_path "$1"
    [[ ! -L $work && -f $work/.owner && $(cat "$work/.owner") == "$run" ]]
    export CARGO_TARGET_DIR="$PWD/target"
    local pyo3_python
    pyo3_python="$(command -v python3)"
    export PYO3_PYTHON="$pyo3_python"
}
