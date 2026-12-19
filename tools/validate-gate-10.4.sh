#!/bin/sh
# Foldmark 10.4 quality-validation gate (see BENCHMARKS-10.4.md / EVAL-10.4.md).
# Runs the automated validation suite plus a failure-injection self-test
# proving the gate can go red. Deliberately NOT wired into eval-gate.sh yet:
# as of the first 10.4 run it has real failures (listed in BENCHMARKS-10.4.md)
# and wiring it in before those are fixed would only teach people to ignore
# a red gate. Wire it in when it passes; keep the failures published until then.
set -eu
cd "$(dirname "$0")/.."
BIN="${1:-target/release/foldmark}"
[ -x "$BIN" ] || { echo "FAIL: binary not found: $BIN (NOT RUN, not PASS)"; exit 1; }

python3 tools/validate-10.4.py --foldmark "$BIN"

# Failure-reporting self-test: injected failure must exit non-zero and be
# listed by id. If this ever exits 0, the gate itself is broken.
set +e
OUT=$(python3 tools/validate-10.4.py --foldmark "$BIN" --docs 20 --inject-failure 2>&1)
CODE=$?
set -e
[ "$CODE" -ne 0 ] || { echo "FAIL: --inject-failure exited 0; gate cannot fail"; exit 1; }
echo "$OUT" | grep -q "reporting-injected-failure" \
  || { echo "FAIL: injected failure not listed by id"; exit 1; }
echo "failure-injection self-test ok (exit $CODE, failure listed by id)"
echo "10.4 VALIDATION GATE PASS"
