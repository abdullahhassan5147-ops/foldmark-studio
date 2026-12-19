# Evaluation — Foldmark 10.1 additions (2026-12-19)

Companion to EVAL.md (token accuracy, 302-question retrieval, budget
proxy — unchanged, still the record for those). This file adds the
real-world preservation eval and the held-out discipline. Measured
against the 10.0.0 baseline binary; re-run on the 10.1 binary before
quoting as 10.1. Failures first.

## 1. Real math PDF preservation — FAIL (28.8%)

Method and full table: BENCHMARKS-10.1.md §1, reproducible via
`tools/bench-math-preservation.py <pdf> --foldmark <binary>` (aggregate
counts only; safe on private material — it never prints content).

Summary: on a real 42-page calculus study PDF, `convert` preserved 28.8%
of text-layer math symbols (∂/∇/√/∞/relations/arrows: 0%), inflated
106,322 chars of text layer into 829,630 chars containing 57,729 U+FFFD
replacement characters, and reported success. EVAL.md §4's fixture result
(all symbols preserved) does not transfer to real PDFs with this font/
encoding structure. Until fixed, every preservation claim must carry that
scope. The fix bar: ≥95% aggregate preservation with near-zero U+FFFD on
this class of file, or an explicit low-confidence/refusal report —
protected content must never be silently mangled.

Known unknowns the harness cannot see: reading-order errors, fraction
numerator/denominator swaps, integral limits detached from the integral
(the integral glyph itself is absent from this PDF's text layer — 0
counted — as are encoded super/subscripts; they are positioned glyphs).
Symbol counting is a floor, not semantic verification.

## 2. Held-out discipline

- Corpus split dev/held-out 80/20 by seeded hash before queries exist
  (`tools/bench-harness.py`, seed 101). Tune on dev; publish held-out.
- Held-out exact-marker recall: 36/36 (200 docs), 204/204 (1,000 docs).
  Easy-case evidence only; it does not replace paraphrase/typo/negative
  categories in EVAL.md §2, which remain self-authored and therefore
  weaker than independent labelling.
- Any future tuning that touches held-out questions retires them: new
  seed, new split, old numbers stay published with their seed.

## 3. Failure visibility rules (binding for 10.1+)

1. Every eval/bench run lists its failures by id; a run with failures
   exits non-zero. No silent skips: missing artifact/tool = SKIP/NOT RUN
   printed, never PASS.
2. Preservation reports state what was lost (categories + counts), not
   just a percentage.
3. Unknown is reported as unknown (unmeasured platform, unjudged answer
   quality, unencoded glyph) — never interpolated.
4. Numbers carry binary version, corpus, seed and machine class. A number
   without those four is not publishable.

## 10.1 result (2026-12-19)

Fixed and re-measured: preservation **99.95%** (2,103/2,104 symbols),
U+FFFD/control chars 0, fractions 7/8, all other categories 100%.
The ≥95% bar above is met on this file class; reading order remains
weaker than poppler and compressed-xref PDFs use fallback + warning.
