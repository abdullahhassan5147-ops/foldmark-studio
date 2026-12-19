# Benchmarks — Foldmark 10.1 (baseline failure + 10.1 measured results at end)

**Read this first.** The binary measured here reports `foldmark 10.0.0`
(3,598,608 bytes, Linux release). It is the baseline 10.1 must beat or
match; these numbers must be re-run against the 10.1 binary before they
are quoted as 10.1 results. Machine: shared, throttled build VM — timings
are upper bounds, not marketing, and are **not** Latitude 7480 timings.
Failures are published below, including a serious one. Nothing is
estimated except where labelled.

Reproduce everything:

```sh
python3 tools/bench-harness.py --foldmark target/release/foldmark --docs 200 --words 800
python3 tools/bench-harness.py --foldmark target/release/foldmark --docs 1000 --words 800
python3 tools/bench-math-preservation.py <any-math.pdf> --foldmark target/release/foldmark
```

## 1. Real-world math PDF — preservation FAILURE (the headline result)

A real 42-page multivariable-calculus study PDF (449,492 bytes; private
testing material — aggregate counts only, no content reproduced) was run
through `tools/bench-math-preservation.py`: symbol counts in the PDF text
layer (`pdftotext -layout`) vs counts in `foldmark convert` output, same
regexes both sides, preservation capped at 100% per category so symbol
inflation cannot score.

| Category | In PDF text layer | After `convert` | Preserved |
|---|---:|---:|---:|
| partial / nabla (∂ ∇) | 178 | 0 | 0% |
| radicals (√) | 102 | 0 | 0% |
| infinity (∞) | 38 | 0 | 0% |
| Greek letters | 168 | 129 | 76.8% |
| relations (≤ ≥ ≈ …) | 119 | 0 | 0% |
| operators (± × ÷ − …) | 821 | 7 | 0.9% |
| arrows (→ ⇒ …) | 169 | 0 | 0% |
| set / logic (∈ …) | 23 | 1 | 4.3% |
| fractions (patterns) | 8 | 5 | 62.5% |
| sums / products | 4 | 0 | 0% |
| delimiters (⟨ ⟩ ‖ …) | 462 | 648 | 100% (raw ratio 140%) |
| primes / degrees | 12 | 2 | 16.7% |
| **Overall** | **2,104** | — | **28.8%** |

Worse than symbol loss: `convert` emitted **829,630 chars** for a document
whose text layer is 106,322 chars, containing **57,729 U+FFFD replacement
characters** and 17,931 control characters. That is not degraded
extraction; it is garbage output presented as success (~574,936 estimated
tokens claimed for a ~106k-char document). The built-in PDF extractor
cannot handle this file's font/encoding structure, and — the reliability
bug — it does not detect that and say so.

Extraction-side facts (poppler, for reference): 42 pages, 0 near-empty
pages, 0 replacement/private-use/box glyphs, 2/42 pages flagged "damaged"
by the harness heuristic (≥3 isolated-symbol lines; 26 such lines total —
detached fraction/integral parts). Integral signs count **0** in the text
layer itself and unicode superscripts/subscripts count 0: in this PDF
they are positioned glyphs, not encoded characters, so no text-layer
extractor can "preserve" them as symbols — structure must be reconstructed
from positions or honestly reported as unknown. Layout vs raw reading
order gave identical symbol totals (2,104) here.

**10.1 acceptance bar:** this same file (or any equivalent real math PDF)
must either convert with ≥95% aggregate symbol preservation and near-zero
U+FFFD, or refuse/warn loudly with a preservation report. Silent garbage
is the one unacceptable outcome. The fixture-based claim in EVAL.md §4
("Convert preserves all symbols") is true only for text-layer-math
fixtures and must not be quoted for real publisher/study PDFs until this
passes.

## 2. Harness: held-out retrieval + latency/RSS (synthetic corpus)

`tools/bench-harness.py` generates a deterministic seeded corpus
(seed 101), splits documents dev/held-out 80/20 by hash **before** queries
exist, and queries only held-out documents (exact unique marker per doc).
Synthetic = regression/speed evidence, not real-world quality proof.
Every miss is listed and fails the run (exit 1). Latencies are CLI
end-to-end (process spawn + index load included), not engine-only.

| Measure | 200 docs / 1,136 chunks / ~294k tok | 1,000 docs / 5,721 chunks / ~1.47M tok |
|---|---:|---:|
| Held-out exact-marker recall | 36/36 | 204/204 |
| Goal evidence present (10 held-out goals, 2,000 budget) | 10/10 | 10/10 |
| Startup (`version`, median of 5) | 1.83 ms | 1.55 ms |
| Cold index (CLI wall) | 98.8 ms | 994 ms |
| Re-index unchanged | 0 reprocessed, 72 ms wall (0 ms engine) | 0 reprocessed, 211 ms wall (3 ms engine) |
| Search CLI median / p95 | 11.9 / 50.7 ms | 112.0 / 203.4 ms |
| Goal CLI median / p95 | 102.6 / 159.2 ms | 672.1 / 800.0 ms |
| Peak child RSS | 17.7 MB | 44.8 MB |
| Idle daemon RSS (index loaded) | 8.7 MB | 28.3 MB |
| Idle CPU (5 s window, 1 core) | 0.4% | 1.2% |

Notes: exact-marker recall is the easy case; paraphrase/negative quality
remains EVAL.md's 302-question set (self-authored, not independent).
Search/goal CLI latency is dominated by loading the index per invocation;
the daemon path avoids it and is the right surface for the <100 ms target
at scale — that daemon latency is **not yet measured** by this harness.

## 3. Low-end targets (Latitude 7480) — measured vs target, honestly

Targets from the 10.1 spec. "Measured" = this VM, 10.0.0 binary; the
Latitude itself has not run this harness yet, so every row is provisional.
(Update 2026-12-19: the Latitude later ran the 10.2.0 CLI directly —
indexing PASS, idle 4.9 MB / 0.000% CPU PASS, goal-convert
completeness FAIL, fixed in 10.2.1 with retest pending. That was not
this harness and does not close the search-at-scale row above; see
documentation/release-10.2.1.md.)

| Target | Target | Measured (200-doc) | Measured (1,000-doc) | Verdict |
|---|---|---|---|---|
| Startup | <2 s | 1.8 ms | 1.6 ms | PASS (huge margin) |
| Idle RSS | <100 MB | 8.7 MB | 28.3 MB | PASS |
| Search | <100 ms | 11.9 ms median CLI | 112 ms median CLI | PASS small / **FAIL at 1k docs via CLI**; daemon unmeasured |
| Goal package | <1 s reference | 103 ms median | 672 ms median | PASS |
| Unchanged reprocessing | zero | 0 files | 0 files | PASS |
| Idle CPU | <1% | 0.4% | 1.2% | PASS small / **FAIL at 1k docs** (watcher polling cost grows with corpus) |
| Core size | <20 MB | 3.43 MiB binary | same | PASS |
| Offline | fully | no network in any measured path | same | PASS (by design; not packet-captured) |

Not measured anywhere yet: Windows installer/startup on the Latitude,
Android (Galaxy A12) timings, daemon search latency, cold start with a
model pack installed, battery impact. Unknown = unknown.

## 4. Competitors — NOT RUN, protocol published instead

Repomix, Gitingest, MarkItDown and Pandoc are not installed in this
environment; the harness detects and reports them as NOT RUN. No
competitor number is estimated or quoted from memory. Fair-run protocol
when they are available: same frozen corpus (hash published), same token
budgets, same held-out questions, answer-evidence-in-package as the
quality proxy plus blind human rating if volunteers exist, wall time and
peak RSS on the same machine, failures listed per tool, versions pinned.
Whole-repo dumpers (Repomix/Gitingest) are expected to win when the corpus
fits the budget whole; the comparison that matters is at budgets where it
does not. MarkItDown/Pandoc are the right comparators for §1 conversion
fidelity — run `bench-math-preservation.py` counts against their output
on the same PDF before claiming anything.

## 5. Ultimate benchmark (spec): token reduction at maintained answer quality

Current evidence remains the EVAL.md proxy (evidence-in-package at
500/2,000/8,000 budgets; 97/100, 100/100, 100/100; median saved
92.9%/88.7%/88.7%). That is a proxy, not independently demonstrated answer
quality: no blind human/LLM judging has been run. 10.1 does not claim
otherwise. Closing this needs held-out questions authored by someone who
did not build the ranker, plus judged answers — listed in ROADMAP.md.

## 10.1 measured results (2026-12-19, 10.1.0 binary)

The baseline failure above was fixed in 10.1 and re-measured on the same
private 42-page calculus PDF (aggregate counts only): symbol preservation
**28.8% → 99.95%** (2,103/2,104; ∂/∇, √, ∞, Greek, relations, arrows,
operators 100%; fractions 7/8), U+FFFD and control characters **0**
(was 57,729 / 17,931), output 82,580 chars (was inflated 829k).
Optimize on the same PDF: 37,605 → 36,872 tokens, numeric/equation/math
retention 100%, negation 99.1%. Tests 67/67 (60 core + 7 embed; 66/66 at initial 10.1.0 release), built-in eval 302/302
(self-authored questions — see EVAL.md caveat), golden 25/25.
Daemon regression (2026-12-19): indexing 3,000 docs / 24,000 chunks in
~1.9 s, RSS ~91 MB; watcher scan 28 ms at adaptive 2–30 s interval
(was 59 ms every 500 ms). Failures still published: CLI search 112 ms at
1,000 docs (target <100 ms), idle CPU 1.2% in the earlier measurement.
