#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
mkdir -p .verification
run=$(mktemp -d "$PWD/.verification/run.XXXXXXXX")
echo "Evidence: $run"
phase=launch
finish() {
    local status=$?
    if [[ -d $run/work ]]; then
        "$steps/cleanup.sh" "$run" || { phase=cleanup; status=1; }
    fi
    printf '%s\n' "$status" > "$run/status"
    printf '{"phase":"%s","exit_code":%d,"swift":"%s"}\n' \
        "$phase" "$status" "$(cat "$run/swift" 2>/dev/null || echo untested)" > "$run/summary.json"
    cat "$run/summary.json"
    exit "$status"
}
trap finish EXIT
for phase in launch doctor drive; do
    "$steps/$phase.sh" "$run" 2>&1 | tee "$run/$phase.log"
done
phase=complete
