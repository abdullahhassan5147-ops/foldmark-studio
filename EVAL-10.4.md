# Evaluation — Foldmark 10.4 validation additions (2026-12-19)

Companion to EVAL.md (token accuracy, 302-question retrieval, budget proxy)
and EVAL-10.1.md (real-PDF preservation, held-out discipline, failure-
visibility rules). This file records the automated quality-validation
suite added for 10.4 and its first measured run. Full tables:
BENCHMARKS-10.4.md. Failures first.

**Provenance warning:** the suite is 10.4; the binary measured reports
`foldmark 10.1.0` (sha256 `b0c2222a…b4c87e`, 3,948,432 bytes) because two
release builds timed out under parallel load while the tree already says
10.2.0 in `contracts.json`. No number here is a 10.2/10.4-binary number.
Re-run before quoting; do not re-label.

## 1. What the suite is

`tools/validate-10.4.py` (stdlib-only) + frozen expectations in
`tools/validation-10.4-manifest.json` (manifest v1, seed 10404) +
`tools/validate-gate-10.4.sh`. 50 checks in six sections, each listed by
id, any failure exits 1, SKIP/NOT RUN printed and never counted as PASS:

1. **Held-out-style fixtures** — 120 generated docs, 6 styles (notes, code,
   CSV table, log, Urdu-script, JSON), dev/held-out split by seeded hash
   before queries exist; exact-marker, synonym-paraphrase and
   negative-honesty queries against held-out docs only.
2. **Math accuracy, annotated** — 5 hand-annotated cases; exact substrings
   + symbol-category minimums through convert *and* optimize; U+FFFD /
   control-char damage counts.
3. **Conversion coverage** — 24 kinds (16 text, 8 binary constructed
   deterministically: PDF/DOCX/XLSX/PPTX/EPUB/ODT/ODS/ODP) + 4 failure
   cases that must not silently succeed.
4. **Citation traceability** — citation in package, source exists, cited
   line in range, evidence text found in source, receipt counts agree,
   omitted items carry reasons.
5. **Budget utilisation** — 200/500/2,000/8,000; hard overrun fails;
   <50% utilisation while omitting for budget fails (the 10.2 defect
   class); small-document preserve-all through optimize and goal.
6. **Failure reporting** — failures enumerated by id; `--inject-failure`
   proves the gate can go red; built-in eval failures field cross-checked.

Expectations are frozen in the manifest: if a case fails, fix the product
or retire the case under a new seed/manifest version — never edit an
expectation to match broken output silently. Any tuning against seed
10404 fixtures retires the seed (same rule as EVAL-10.1.md §2).

## 2. First run: 48/50, two real failures

1. **`budget-no-overrun`** — at a 200-token goal budget, 6/6 packages
   exceeded the budget on the receipt upper bound (207–239 vs 200) and 3/6
   on tokens used (204 vs 200), despite the CLI calling the budget a hard
   bound including safety margin. Clean at 500/2,000/8,000.
2. **`fail-empty`** — converting an empty `.md` exits 0, empty output, no
   warning. Unsupported/corrupt inputs fail loudly; empty does not.

Passing, measured: held-out exact 31/31, paraphrase (topic-level, labelled)
26/31 = 0.839 with misses listed in BENCHMARKS-10.4.md §1, negative honesty
5/5; math substrings 80/80 across convert+optimize, zero damage chars;
conversion 24/24 kinds; citations 154/154 traced; budget utilisation
medians 0.74–0.95 with zero under-utilisation-while-omitting at 120 docs
(but the check fired at 20 docs — corpus-size-sensitive, quoted with size);
preserve-all 12/12 lines via optimize and via goal, though the goal
reported intent `explain` on this binary, so convert-intent recognition is
unmeasured, not passed.

The gate is not wired into `tools/eval-gate.sh` until the two failures are
fixed; the failures stay published here and in BENCHMARKS-10.4.md §0.

## 3. What this does not prove

- Real-world quality: fixtures are synthetic/self-authored. Independent
  held-out questions and judged answers are still missing (EVAL.md §3).
- Real-file fidelity: binary fixtures are minimal valid packages; the only
  real-file conversion evidence remains the 42-page math PDF
  (BENCHMARKS-10.1.md). Reading order and fraction structure are not
  measured by substring/symbol counting.
- Current-binary behaviour: everything above is 10.1.0. Intent-aware
  budgeting, bounded-memory indexing and the rest of the 10.2+ work are
  NOT MEASURED by this suite until it is re-run on that binary.
- Latitude/Galaxy A12 performance of the suite itself.

## 4. Gates run (2026-12-19, this VM)

| Gate | Outcome |
|---|---|
| `validate-10.4.py --docs 120` | 48/50, exit 1 — failures §2 |
| `validate-10.4.py --docs 20 --inject-failure` | 47/51, injected failure listed by id, non-zero exit (gate can fail) |
| `check-consistency.py` | PASS (contract 10.2.0) |
| `foldmark eval --json` | 302/302, failures [] |
| `foldmark eval sample-corpus documentation/queries.tsv` | 25/25 |
| `cargo build --release -p foldmark` | TIMED OUT at 600 s and again at 550 s under parallel load |
| `cargo test --release` | PASS — 72 core + 8 embed + 0 wasm, 0 failed (tree code at 10.2.0; test binaries, not the stale release binary) |

