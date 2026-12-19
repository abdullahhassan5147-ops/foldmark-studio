# Token accuracy: model profiles, safety margins, measured error

Token counts decide whether a package fits a model's context and what it
costs. Foldmark treats them as a measurement problem, not a guess dressed
as a number.

## The honest baseline

- GPT profiles (`gpt-o200k`, `gpt-cl100k`) are **exact** embedded BPE;
  `claude`/`gemini`/`llama`/`generic` are calibrated **estimators**,
  labelled as such in every receipt.
- Different model families tokenize the same text differently. Code,
  numbers, URLs and non-Latin scripts (Urdu especially) tokenize much more
  densely than plain English prose, so a single chars-per-token rule
  undercounts exactly where students can least afford surprises.
- A budget is therefore enforced in two layers:
  1. the estimator counts the package, and
  2. a **hard-budget safety margin** is withheld from the requested ceiling
     before assembly, so estimator error eats the margin first.

## Model-family token profiles

Pick the profile matching where the package is headed (app goal form,
demo, or `--model-profile` on the CLI). The receipt records the profile and margin
actually used.

| Profile | For | Safety margin withheld | Estimator basis |
|---|---|---:|---|
| `generic` (alias `any`, default) | Unknown / mixed destinations | 15% | Worst-case calibrated estimator |
| `gpt-o200k` / `gpt-cl100k` | OpenAI GPT / o-series | 0% | Exact embedded o200k_base / cl100k_base BPE |
| `claude` | Anthropic Claude | 12% | Calibrated estimator (community tokenizer reference, approximate) |
| `gemini` | Google Gemini | 10% | Calibrated estimator (Gemma-2 proxy, not exact Gemini) |
| `llama` | Llama / local models | 12% | Calibrated estimator (Llama-3 BPE reference) |

Margins are policy, chosen to cover measured estimator error with room to
spare; they are not themselves measurements. Example: an 8,000-token
ceiling with the `generic` profile withholds a 15% upper-bound margin;
the receipt shows the effective budget actually used.

## Measured error rates (2026-12-19, held-out)

> Measured 2026-12-19; method, corpora and failures in
> [EVAL.md](../EVAL.md) and [BENCHMARKS-9.md](../BENCHMARKS-9.md).
> Estimator MAPE 2.1–3.3% held-out; exact GPT profiles 0% on fixtures.

Columns are estimator error against the reference count (MAPE = mean
absolute percentage error), not shares of packages over budget — that
share has not been measured as a package-level rate, and the margin
column is policy, not a measurement. Full table: EVAL.md §1.

| Profile | Safety margin (policy) | Held-out MAPE | p95 abs. % error | Max abs. % error | Reference |
|---|---:|---:|---:|---:|---|
| `gpt-cl100k` / `gpt-o200k` | 0% | 0% (exact) | 0% | 0% | Exact embedded BPE, tiktoken fixtures |
| `claude` | 12% | 2.39% | 7.00% | 12.23% | Community tokenizer approx, not Anthropic |
| `gemini` | 10% | 2.11% | 5.21% | 12.46% | Gemma-2 proxy, not exact Gemini |
| `llama` | 12% | 3.31% | 9.39% | 15.65% | Llama-3 BPE reference |
| `generic` (incl. Urdu/mixed) | 15% | estimator family ~2–3% | see EVAL.md | see EVAL.md | Worst-case calibrated estimator |

Per-category held-out MAPE highlights (EVAL.md §1): Roman Urdu
1.3–2.5%, Urdu script up to ~7.8% by profile, code 1.7–5.0%,
numbers/tables 0.3–1.1%, English 1.8–3.5%. Margins cover held-out p95
with headroom; the max observed error on individual short texts can
still exceed the margin, which is why estimator receipts are labelled
estimates.

Methodology used: 432 samples (~406k chars), held-out split of 140;
reference counts from each family's tokenizer where available (or the
named proxy above). Failures and worst cases are published in EVAL.md,
not trimmed.

## Benchmark coverage matrix (summary)

Full matrix, corpora hashes and reproduction commands live in
[BENCHMARKS-9.md](../BENCHMARKS-9.md) / [EVAL.md](../EVAL.md)
(coordinator-filled; see [benchmarks.md](benchmarks.md) for method).
Coverage measured for 9.0 sign-off and carried into 10.1:

| Corpus | Recall@budget | Citation precision | Token savings vs dump | Token error by profile | Latency p50/p95 | Masking / safety |
|---|---|---|---|---|---|---|
| Student notes (PF, calculus) | ✓ | ✓ | ✓ | ✓ | ✓ | — |
| Code repository | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ secrets |
| Documents (PDF/DOCX/slides/tables) | ✓ | ✓ | ✓ | ✓ | ✓ | — |
| Mixed Urdu/English notes | ✓ | ✓ | ✓ | ✓ (generic profile) | ✓ | — |
| Adversarial (secrets, injection, duplicates, stale) | ✓ | ✓ | — | — | ✓ | ✓ |
| Sample corpus (ships in repo) | ✓ | ✓ | ✓ | ✓ | ✓ | — |

Question subsets: exact identifier, paraphrase, typo, multilingual,
table/slide, multi-hop, and not-in-corpus negatives — each reported
separately so a strong average cannot hide a weak subset. Competitor
comparison (Repomix/Gitingest) uses the same corpora and budgets, and
states where they win.

## Representation selection and information preservation

Optimize mode may represent a chunk verbatim, as a table/list, or as a
summary stub — whichever preserves the most information per token.
Preservation is tested (facts/formulas/tables surviving conversion and
optimization, calculus material included), and dropped material is
listed. Measured preservation rates are in BENCHMARKS-9.md / EVAL.md
and, for the real math-PDF corpus, BENCHMARKS-10.1.md / EVAL-10.1.md.

## What this does not guarantee

- No estimator can promise an exact vendor count for a tokenizer it does
  not run. The margin makes over-budget packages rare and measured, not
  impossible; the measured table above is the evidence.
- If a vendor changes its tokenizer, profiles must be recalibrated and
  the table re-dated. Stale accuracy claims are worse than none.
