# Foldmark Studio 10.2.1 — Convert completeness fix

**Status: published 2026-12-19 and marked Latest** —
[v10.2.1](https://github.com/abdullahhassan5147-ops/foldmark-studio/releases/tag/v10.2.1) (tag `v10.2.1`, commit `8684cb8`, 13 assets on the release page
(11 uploaded assets including `SHA256SUMS.txt`, plus GitHub's 2 source archives)). The Latitude retest of the 10.2.1 binary
itself is still pending (see Evidence below); the PASS numbers there
are 10.2.0's.

Patch fixing defects reproduced on a real low-end laptop:

- **Convert completeness:** fit decisions now use the same model-profile
  token counter as final package enforcement, including citation,
  header/receipt, and omitted-list overhead. A package that claims
  "preserved complete" now contains every chunk, omits nothing, and
  truncates nothing; otherwise it plainly says CONVERSION OVER BUDGET
  and names the budget needed for a complete conversion.
- **Silent zero-index:** indexing a nonexistent path is now a loud
  error (CLI exit 1, MCP error, core `IndexStats.error`), never a
  silent zero-document success.
- **`--out` with `--json`:** convert, optimize, and goal now write the
  output file AND print JSON; previously the file was silently skipped.
- **Token estimator consistency:** evidence/omitted token counts and
  budget accounting use the receipt's model-profile counter, not the
  cheap internal estimator.

## Evidence (honest PASS/FAIL)

Latitude 7480 (i7-6600U, 8 GB), 10.2.0 binary, SHA-256 verified,
aggregate metrics only:

| Check | Result | Verdict |
|---|---|---|
| Index 1-PDF folder | 174 ms, 4.3 MB peak, exit 0 | PASS |
| Index 35-file study folder | 2.19 s, 142.8 MB peak, exit 0 | PASS (vs 1,457 MB / abort in 10.0) |
| Idle daemon RAM / CPU | 4.9 MB / 0.000% over 10 s | PASS (<100 MB, <1%) |
| Goal convert completeness | 112/132 chunks omitted despite "preserved complete" warning | **FAIL in 10.2.0** — this patch fixes the cause |
| Silent zero-index, `--out --json`, estimator mismatch | reproduced | fixed in 10.2.1 |

The fix is proven by the regression invariant
`preserved_complete_never_omits_or_truncates` (every fixture budget:
complete claim ⇒ all chunks present, none omitted/truncated, within
budget; otherwise CONVERSION OVER BUDGET). A Latitude retest of the
10.2.1 binary has **not** been run yet, so on-machine convert
completeness is pending, not claimed. UI-daemon indexing path,
installer first-run, and Galaxy A12 remain unmeasured.

Known limits unchanged: installer unsigned (SmartScreen), Android
debug-signed sideload, self-authored eval set.
