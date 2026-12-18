# Benchmarks — Foldmark 10.0 (measured 2026-12-19)

All numbers measured on the build VM (shared, throttled — treat timings as
upper bounds, not marketing). Corpus and method labelled per figure.
Failures are listed. Nothing here is estimated except where labelled.

## Retrieval eval (core engine, no pack)

302 questions (200 generated + 102 hand-written; hand-written = authored by
us, not independent labelling): **302/302**.
exact 40/40 · paraphrase 40/40 · typo 20/20 · multilingual 30/30 ·
human-style 101/101 · table-code 20/20 · multi-term 20/20 · negative 31/31.
No failures. The final fix was a language hint: "urdu" in a query boosts
Urdu-script chunks.

Budget proxy: answered 97/100 at 500 tokens, 100/100 at 2,000, 100/100 at
8,000; citations verified 100% at every budget; median token saving vs
naive dump 92.9% / 88.7% / 88.7%.

## Multilingual pack

- Pack: 42,550,799 B, SHA-256
  `507a1ddd92ddb567e196365fd5453880c106af2736e9b9acaf92fc354ecb1d33`;
  vocab 250,002 → 50,416 kept (14,644 Arabic-script tokens).
- Cosines (`foldmark pack test`): cat/kitten 0.750 · cat/revenue 0.050 ·
  password-reset/forgot-credentials 0.298 · English exam+fees vs Urdu
  same-meaning **0.603** · vs unrelated English hostel topic 0.254.
- Speed on throttled VM: ~296 ms/embedding (12 layers); 5-document index
  with pack 4.68 s wall; pack search 200 ms. Daemon residency avoids
  reload; cold CLI pays one query embedding. No A12 timing measured.

## Speed (core)

- Binary: 3,511 KB (Linux release).
- documentation/ corpus (46 files, 177 chunks, ~28.7k tokens): cold index
  41 ms, incremental 0 ms, search 0.091 ms/query (1,200 queries), goal
  package 5.39 ms (50 packages, 8,000 budget), persist save 0.9 ms /
  load 3.1 ms.
- sample-corpus: search 0.002 ms/query, goal 0.165 ms/package.
- First token count (lazy BPE table load included): gpt-o200k ~91–94 ms,
  gpt-cl100k ~31–32 ms; subsequent counts are table-resident. Tables load
  per profile, only when used.

## Token accuracy

Exact GPT cl100k/o200k BPE (embedded merge tables); calibrated estimator
profiles for Claude/Gemini/Llama/generic with hard-budget safety margins.
Method and per-profile error: documentation/token-accuracy.md and EVAL.md.
Vision-token figures from `foldmark image` are labelled estimates with
formulas (GPT tiling; Claude ~(w×h)/750 capped; Gemini 258/768² tile) —
e.g. a 2400×1600 PNG: GPT ~1,105, Claude ~2,186, Gemini ~3,096 estimated
tokens; resized to 1024×683: GPT ~765.
