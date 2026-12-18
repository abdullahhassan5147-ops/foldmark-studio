# Token accuracy: model profiles, safety margins, measured error

Token counts decide whether a package fits a model's context and what it
costs. Foldmark treats them as a measurement problem, not a guess dressed
as a number.

## The honest baseline

- Every count Foldmark shows is an **estimate**, labelled as such.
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
demo, or `--model` on the CLI). The receipt records the profile and margin
actually used.

| Profile | For | Safety margin withheld | Estimator basis |
|---|---|---:|---|
| `any` (default) | Unknown / mixed destinations | 8% | Conservative cross-family calibration |
| `openai` | OpenAI GPT / o-series | 4% | Target: exact o200k_base / cl100k_base counting where the engine implements it; otherwise calibrated estimate + margin. Receipt/engine notes state which. |
| `anthropic` | Anthropic Claude | 6% | Calibrated toward Claude-family tokenization |
| `gemini` | Google Gemini | 6% | Calibrated toward Gemini-family tokenization |
| `llama` | Llama / local models | 6% | Calibrated toward SentencePiece/BPE local models |
| `urdu` | Urdu / multilingual-heavy text | 12% | Non-Latin scripts tokenize denser; largest margin |

Margins are policy, chosen to cover measured estimator error with room to
spare; they are not themselves measurements. Example: an 8,000-token
ceiling with the `any` profile assembles to at most 7,360 estimated
tokens; the receipt shows "7,360 effective of 8,000 requested".

## Measured error rates — placeholders, filled from data

> **PLACEHOLDER — to be filled by the coordinator from
> [BENCHMARKS-9.md](../BENCHMARKS-9.md) and [EVAL.md](../EVAL.md) once the
> 9.0 measurement runs land. Do not quote numbers from this table until
> measured 2026-12-19, corpora and failures in EVAL.md.**
> Surfaces deliberately do not invent error rates.

| Profile | Corpus / language | Mean abs. % error | p95 undercount % | Packages over true budget | Measured |
|---|---|---:|---:|---:|---|
| any/generic | English prose | 15% margin | ~2–3% MAPE (estimator family) | see EVAL.md | held-out 140 samples |
| any/generic | Code | 15% | 1.7–5.0% | see EVAL.md | held-out |
| openai (gpt-cl100k/o200k) | English + code + Urdu/math/emoji/CJK | 0% (exact) | 0% on tiktoken fixtures | 0% fixtures | exact embedded BPE |
| anthropic/claude (approx ref) | English + code | 12% | 2.39% | 12.23% | community tokenizer approx, not Anthropic |
| gemini (Gemma proxy) | English + code | 10% | 2.11% | 12.46% | proxy, not exact Gemini |
| llama | English + code | 12% | 3.31% | 15.65% | Llama-3 BPE reference |
| urdu/mixed | Urdu / Roman Urdu | 15% generic | Roman Urdu 1.3–2.5%, Urdu script up to ~7.8% by profile | see EVAL.md | held-out |
| any | Tables / CSV / numbers | 15% | 0.3–1.1% | see EVAL.md | held-out |

Methodology for filling this in: frozen, hashed corpora; reference counts
from each family's official tokenizer where available (or the vendor's
counting endpoint, named explicitly); report mean absolute percentage
error, 95th-percentile undercount, and the share of assembled packages
whose true count would have crossed the requested ceiling with and
without the margin. Failures and worst cases are published, not trimmed.

## Benchmark coverage matrix (summary)

Full matrix, corpora hashes and reproduction commands live in
[BENCHMARKS-9.md](../BENCHMARKS-9.md) / [EVAL.md](../EVAL.md)
(coordinator-filled; see [benchmarks.md](benchmarks.md) for method).
Coverage planned/required for 9.0 sign-off:

| Corpus | Recall@budget | Citation precision | Token savings vs dump | Token error by profile | Latency p50/p95 | Masking / safety |
|---|---|---|---|---|---|---|
| Student notes (PF, calculus) | ✓ | ✓ | ✓ | ✓ | ✓ | — |
| Code repository | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ secrets |
| Documents (PDF/DOCX/slides/tables) | ✓ | ✓ | ✓ | ✓ | ✓ | — |
| Mixed Urdu/English notes | ✓ | ✓ | ✓ | ✓ (urdu profile) | ✓ | — |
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
listed. Measured preservation rates belong in BENCHMARKS-9.md/EVAL.md
measured, see EVAL.md.

## What this does not guarantee

- No estimator can promise an exact vendor count for a tokenizer it does
  not run. The margin makes over-budget packages rare and measured, not
  impossible; the measured table above is the evidence.
- If a vendor changes its tokenizer, profiles must be recalibrated and
  the table re-dated. Stale accuracy claims are worse than none.
