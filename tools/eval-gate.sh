#!/bin/sh
# Foldmark 10.0 CI regression gate (see BENCHMARKS-10.md / EVAL.md).
# Thresholds: tests pass, built-in eval >= 295/302 (measured 302/302;
# measured 302/302) with no category
# below 70%, human golden set 25/25, binary <= 20 MB.
set -eu
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

cargo test --release
cargo build --release -p foldmark
BIN=target/release/foldmark

# Binary size ceiling (Abdullah's 10-20 MB budget; hard fail above 20 MB)
SIZE=$(stat -c%s "$BIN" 2>/dev/null || stat -f%z "$BIN")
echo "binary: $SIZE bytes"
[ "$SIZE" -le 20971520 ] || { echo "FAIL: binary over 20 MB"; exit 1; }

# Built-in 302-question eval (exit 1 if any failure; gate allows >=295)
set +e
OUT=$("$BIN" eval --json)
set -e
echo "$OUT" | python3 -c '
import json, sys
r = json.load(sys.stdin)
assert r["total"] == 302, r["total"]
assert r["passed"] >= 295, "eval passed %d/302" % r["passed"]
for c in r["per_category"]:
    rate = c["passed"] / c["total"]
    assert rate >= 0.70, "%s recall %.2f" % (c["category"], rate)
for b in r["budgets"]:
    assert b["citation_verified_pct"] >= 99.0
print("eval gate ok: %d/302" % r["passed"])
'

# Human golden questions on the sample corpus must stay perfect
"$BIN" eval sample-corpus documentation/queries.tsv > /dev/null
echo "golden gate ok: 25/25"

# Exact BPE spot checks (reference counts from tiktoken)
echo "Hello world, this is a test of token counting accuracy." > /tmp/fm9-gate.txt
"$BIN" tokens /tmp/fm9-gate.txt --model-profile gpt-o200k | grep -q "12 tokens exact"
echo "token gate ok"
echo "ALL GATES PASS"
