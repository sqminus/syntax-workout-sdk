#!/bin/bash
set -euo pipefail

echo "=== Cross-language consistency test ==="
echo ""

PASS=0
FAIL=0

for example in $(find examples -name '*.json' | sort); do
    name=$(basename "$example" .json)

    # Node.js round-trip via napi binding
    rust_json=$(cd bindings/napi && node -e "
        const { parseWorkout } = require('./index.js');
        const fs = require('fs');
        const json = fs.readFileSync('../../${example}', 'utf-8');
        console.log(parseWorkout(json));
    " 2>/dev/null)

    # Python round-trip via PyO3 binding
    python_json=$(python3 -c "
import syntax_workout_sdk
data = open('${example}').read()
print(syntax_workout_sdk.to_json(data))
" 2>/dev/null)

    if [ "$rust_json" = "$python_json" ]; then
        echo "  PASS: $name"
        PASS=$((PASS + 1))
    else
        echo "  FAIL: $name (Node.js vs Python output differs)"
        FAIL=$((FAIL + 1))
    fi
done

echo ""
echo "Results: $PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ] || exit 1
