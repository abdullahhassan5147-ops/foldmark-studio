# Benchmarks — Foldmark 10.4 validation suite (first measured run)

**Read this first — provenance.** The validation suite below is new in 10.4,
but the binary measured in this first run reports `foldmark 10.1.0`
(3,948,432 bytes, sha256
`b0c2222afa43c8c5bedb41fcd6c5fda2abcd96156be41c0881bde6d985b4c87e`), while
the tree's `contracts.json` already says 10.2.0. Two `cargo build --release`
attempts timed out (600 s and 550 s) on the shared, heavily loaded build VM
while other work was compiling in parallel, so **no 10.2/10.4 binary has
been measured by this suite yet — that is NOT RUN, not PASS.** Every number
below is a 10.1.0-binary number and must be re-run, not re-labelled, when a
current binary exists. Machine: shared throttled VM, not the Latitude 7480.
Seed 10404, manifest v1. Failures are first and stay published until fixed.

Reproduce:

```sh
python3 tools/validate-10.4.py --foldmark target/release/foldmark --docs 120
python3 tools/validate-10.4.py --foldmark target/release/foldmark --docs 120 --json
sh tools/validate-gate-10.4.sh            # suite + failure-injection self-test
python3 tools/validate-10.4.py --foldmark target/release/foldmark --inject-failure
```

## 0. Result: 48/50 checks passed, 2 FAILED, 0 skipped (exit 1)

| # | Failure id | Measured |
|---|---|---|
| 1 | `budget-no-overrun` | At a 200-token goal budget, all 6/6 packages exceeded the budget on the receipt's upper bound (207–239 tokens vs 200) and 3/6 exceeded it on tokens used (204 vs 200). The CLI help calls the budget a "hard bound incl. safety margin" — at 200 tokens it is not. No overrun at 500/2,000/8,000. |
| 2 | `fail-empty` | `convert` on an empty `.md` exits 0 with empty output and no warning: silent empty success. Unsupported extension, corrupt DOCX and corrupt PDF all fail loudly (exit 1 with a reason) — only the empty case is silent. |

Both are product bugs found by the new suite, not fixture bugs; neither was
tuned away. The gate script is deliberately **not** wired into
`tools/eval-gate.sh` until these pass — a permanently red gate teaches
people to ignore it. Wire it in when green; keep this table until then.

## 1. Held-out-style fixtures (synthetic, seed 10404)

120 generated documents in 6 styles (notes, code, table/CSV, log,
Urdu-script notes, JSON data) over 8 topics; split dev/held-out 80/20 by
seeded hash **before** queries exist (31 held-out docs); queries only
against held-out docs. Synthetic = regression evidence, not real-world
quality proof. New seed (10404 ≠ bench-harness 101) so nothing was tuned
against these fixtures.

| Measure | Result | Floor |
|---|---:|---:|
| Exact-marker recall@5 (doc-level) | 31/31 = 1.000 | 0.95 |
| Synonym-only paraphrase recall@5 (topic-level*) | 26/31 = 0.839 | 0.50 |
| Negative/nonsense honesty (insufficient-evidence or low confidence) | 5/5 | 0.80 |

\* Paraphrase queries carry no doc-unique token and several dev docs share
each topic, so doc-level paraphrase recall would be impossible by
construction; topic-level recall@5 (any top-5 hit from the correct topic)
is the honest metric and is labelled as such in the suite. Misses, by held-
out doc: `doc-0031.py`, `doc-0044.csv`, `doc-0076.md`, `doc-0103.py`,
`doc-0111.log`.

## 2. Math accuracy — annotated set

5 hand-annotated cases in `tools/validation-10.4-manifest.json` (calculus,
linear algebra, TeX probability, units/negation, math table), expectations
frozen in the manifest: exact substrings (e.g. `∫₀^∞`, `√π/2`,
`0.886226925`, `λ₁ = −2.5`, `not 1.2345 g`, `never carry more than 2 A`),
per-category symbol minimums (same categories as
`tools/bench-math-preservation.py`), checked through **both** `convert` and
`optimize`, plus U+FFFD/control-character damage counts.

| Measure | Result |
|---|---:|
| Annotated substrings preserved (convert + optimize) | 80/80 = 1.000 |
| Symbol-category shortfalls | 0 |
| U+FFFD / control characters | 0 / 0 in all 10 runs |
| Optimize `preserved_pct` (product's own report) | 100 on all 5 cases |
| Optimize numeric retention | 100 on all 5 cases |

Scope honesty: these are text-layer fixtures authored by us. They do not
replace the real-PDF result in BENCHMARKS-10.1.md §1/§10.1 (99.95% on the
42-page calculus PDF), and reading-order/fraction-structure correctness is
still not measured by substring counting. Unknown stays unknown: the
product's own preservation report correctly lists undetected categories as
unknown (e.g. table cells/code spans where absent), and the suite records
that rather than scoring it 100%.

## 3. Conversion coverage

One fixture per supported kind: 16 text kinds from the manifest (txt, md,
csv, tsv, json, yaml, toml, xml, html, py, rs, svg, mmd, eml, log, bib)
plus 8 binary kinds constructed deterministically by the suite (PDF with
computed xref, DOCX, XLSX, PPTX, EPUB, ODT, ODS, ODP as minimal valid
packages). Pass = exit 0, reported `kind` matches, all expected markers/
values present, no U+FFFD.

| Measure | Result |
|---|---:|
| Kinds converting with expected content | 24/24 = 1.000 (floor 0.90) |
| Failure cases loud (unsupported / corrupt DOCX / corrupt PDF) | 3/4 — empty file silent (failure #2 above) |

Minimal-package fixtures prove the extraction path exists per kind; they do
not prove fidelity on real publisher files (complex DOCX styles, XLSX
formulas, scanned PDFs remain covered only by BENCHMARKS-10.1.md's real-PDF
measurement and are otherwise NOT MEASURED).

## 4. Citation traceability

Across 24 goal packages (6 goals × budgets 200/500/2,000/8,000) on the
held-out corpus: every evidence item's citation string appears in the
package, its source path exists, the cited line is in range, its text is
found (whitespace/markup-normalised) in the source file, `chunk_id` is
well-formed, receipt citation count equals the evidence count, and every
omitted item carries a reason.

| Measure | Result |
|---|---:|
| Evidence items fully traced | 154/154 = 1.000 |
| Receipt/evidence count mismatches | 0 |
| Omitted items without a reason | 0 |

## 5. Budget utilisation

Same 24 packages. Utilisation = tokens used / budget.

| Budget | Median | Min | Max | Overrun |
|---:|---:|---:|---:|---|
| 200 | 0.953 | 0.880 | 1.020 | **yes — failure #1** |
| 500 | 0.740 | 0.692 | 0.796 | no |
| 2,000 | 0.826 | 0.671 | 0.863 | no |
| 8,000 | 0.852 | 0.842 | 0.865 | no |

Under-utilisation check (the 10.2 defect class — 7.35% of budget used while
discarding 91.8%): utilisation <50% while evidence was omitted for budget
reasons occurred **0 times** at 120 docs. Sensitivity note: the same check
**did** fire in a 20-doc run (small corpus, `--docs 20`), so the floor is
corpus-size-sensitive and the 120-doc pass must not be quoted without its
corpus size.

Preserve-all (small document that fits): a 12-fact document through
`optimize --budget 8000` kept 12/12 lines (`preserved_pct` 100); through a
"convert … preserve everything" goal at 8,000 it also kept 12/12 lines —
but reported intent `explain` and used 654/8,000 tokens on this 10.1.0
binary, i.e. preservation happened because the document was small, not
because convert intent was recognised. Intent-aware behaviour is NOT
MEASURED on a current binary yet.

## 6. Failure reporting

- Every check is listed by id with its measured detail; any failure exits
  1; SKIP/NOT RUN is printed and never counted as PASS (0 skips this run).
- `--inject-failure` self-test: injected failure listed by id
  (`reporting-injected-failure`), run exits non-zero — the gate can fail.
  (In that 20-doc self-test run: 47/51 passed, failures `fail-empty`,
  `budget-no-overrun`, `budget-utilisation`, `reporting-injected-failure`.)
- Built-in eval cross-check: `eval --json` reports 302/302 with an empty
  `failures` list; golden set 25/25 (`eval sample-corpus
  documentation/queries.tsv`).

## 7. Gates run for this file

| Gate | Result |
|---|---|
| `tools/validate-10.4.py --docs 120` | 48/50, exit 1 (failures §0) |
| `tools/check-consistency.py` | PASS — "all surfaces agree with contracts.json" (contract 10.2.0, 12 MCP tools) |
| Built-in eval (`eval --json`) | 302/302, failures [] |
| Golden questions | 25/25 |
| `cargo build --release` (for a current binary) | **TIMED OUT twice** (600 s, 550 s) under parallel load; binary measured is therefore 10.1.0 |
| `cargo test --release` | PASS — 72 core + 8 embed, 0 failed (tree code 10.2.0) |

## 8. Not measured / next

- Everything above on a 10.2/10.4 binary (re-run, don't re-label).
- Real-file conversion fidelity beyond the one real math PDF (DOCX/XLSX/
  PPTX/EPUB from real tools, scanned PDFs).
- Independent held-out questions authored by someone who did not build the
  ranker, and judged answer quality (still a proxy — see EVAL.md §3).
- Latitude 7480 / Galaxy A12 timings for this suite.
