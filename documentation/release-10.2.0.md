# Foldmark Studio 10.2.0 — Processing Intelligence

Intent-aware processing. Conversion/preservation instructions are no
longer treated as retrieval queries. If the whole corpus fits the
budget, it is preserved complete in source order: zero selection
omissions, zero single-source diversity exclusions. Diversity caps
apply only across multiple sources under budget pressure and scale
with budget.

Also includes the 10.1 patch fixes: index timeout/abort, daemon
CPU/RAM (watcher adaptive scan, term interning, batched indexing,
streaming save, bounded status), Convert/Optimize daemon routing,
pin/exclude by document, model-profile contract, preservation report
on Goal packages, and a full consistency audit with proofread and
code-review gates.

Regression: calculus export collapse (36,565 → 3,007 tokens, 7.35%
budget use) reproduced as a test; complete-fit now preserves every
chunk. Tests 68/68. Eval 302/302 (self-authored set; not independent).
Math symbol preservation 99.95% measured in 10.1 on the real
42-page calculus corpus (2,103/2,104 symbols, aggregate only);
carried over, not re-measured for 10.2.

Correction (10.2.1, published 2026-12-19 and now Latest): the
"preserved complete / zero selection omissions" claim above was
falsified on a real Latitude test — overhead truncation omitted
112/132 chunks while the warning claimed completeness. Fixed in
10.2.1; see release-10.2.1.md. The claim as written holds only from
10.2.1, and its on-machine (Latitude) retest is pending.

Honest limits: installer unsigned (SmartScreen may warn), Android
debug-signed sideload, browser extension alpha/load-unpacked,
hosted private support endpoint not deployed.
