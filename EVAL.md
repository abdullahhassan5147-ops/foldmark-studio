# Foldmark 9.0 evaluation — token accuracy, retrieval, preservation

Measured 2026-12-19. Every number below was produced by running the
code or the named reference tokenizer; corpora and limits are stated.
Failures are listed, not hidden.

## 1. Token counting accuracy

### Exact profiles (GPT)

`gpt-cl100k` and `gpt-o200k` embed the real cl100k_base (100,256
tokens, 456,277 B compressed) and o200k_base (199,998 tokens,
1,049,315 B compressed) merge tables and run byte-level BPE with the
published pre-tokenization patterns. Merge-table size evaluation:
full tables are ~1.5 MB compressed — too big for the old 1 MB claim,
well inside the approved 10–20 MB budget, so they ship embedded
rather than as a separate exact-tokenizer pack. Data: OpenAI
tiktoken (MIT), attribution in `crates/foldmark-core/data/ATTRIBUTION.md`.

Verification: reference counts generated with tiktoken itself on
fixtures covering English, Roman Urdu, Urdu script, math/Greek,
emoji, CJK, code, JSON and numbers/tables — Foldmark counts match
exactly on all fixtures (unit test `exact_bpe_reference_counts`).
Cross-check on a real file: Repomix reported 171,527 tokens for its
src5 pack; Foldmark exact o200k count of that file: 171,537
(different tokenizer settings on their side; 0.006% apart).

### Estimator profiles (Claude / Gemini / Llama / Generic)

Feature-based estimators (words/subwords, digit chunks, punctuation,
script classes, Roman-Urdu interaction), coefficients fit by
non-negative least squares. Reference tokenizers: Llama-3 BPE
(Xenova/llama3-tokenizer), community Claude tokenizer approximation
(Xenova/claude-tokenizer — **approximate reference, not Anthropic's
tokenizer**), Gemma-2 SentencePiece as a **Gemini proxy (not exact
Gemini)**. GPT rows below are the estimator's error against exact
tiktoken, shown for calibration quality; shipped GPT profiles are
exact, not estimators.

Corpora: 432 samples (~406k chars) — English prose, Rust/Python code,
Markdown, Roman Urdu, Urdu script, numbers/tables, JSON, math,
emoji, CJK. Held-out test split: 140 samples. MAPE = mean absolute
percentage error vs reference count.

| Profile (estimator) | Held-out MAPE | p95 | Max | Worst categories (MAPE) |
|---|---|---|---|---|
| cl100k (for reference) | 3.12% | 7.62% | 10.95% | emoji 6.4, urdu 5.7, code-py 4.9 |
| o200k (for reference) | 3.08% | 7.08% | 13.84% | urdu 5.5, emoji 4.9, code-py 4.7 |
| llama | 3.31% | 9.39% | 15.65% | urdu 7.8, emoji 7.0, code-py 5.0 |
| claude (approx ref) | 2.39% | 7.00% | 12.23% | cjk 5.4, urdu 3.7, english 3.5 |
| gemini (gemma proxy) | 2.11% | 5.21% | 12.46% | urdu 5.8, cjk 3.5, markdown 3.2 |

Per-category MAPE highlights: Roman Urdu 1.3–2.5% (was ~30% under
the 8.0 heuristic), numbers/tables 0.3–1.1%, JSON 0.3–1.7%, math
1.0–3.5%, English 1.8–3.5%, code 1.7–5.0%. The 8.0 estimator on the
same held-out set: MAPE 17.7–29.4%, max 68–76%.

Safety margins for hard budgets (upper bound = estimate × (1+margin)
+ 4): claude/llama 12%, gemini 10%, generic 15%, exact GPT 0%.
Margins cover held-out p95 with headroom; max observed error can
still exceed the margin on individual short texts, which receipts
label as estimates. Budget compliance is enforced against the upper
bound in Goal and Optimize.

## 2. Retrieval eval (200 questions, generated)

Deterministic generated corpus (40 topic documents) and questions,
stratified per plan §24. **Generated, not human-labelled** — it
regression-tests retrieval paths; it does not prove real-world
quality. The human-written sample-corpus set remains separate.

| Category | Recall@5 |
|---|---|
| exact identifier | 40/40 |
| paraphrase / synonym-only | 40/40 |
| typo | 20/20 |
| multilingual (Roman Urdu + Urdu script) | 29/30 |
| table/code identifier | 20/20 |
| multi-term | 20/20 |
| negative (not in corpus) | 30/30 |
| **Total** | **199/200** |

Sole failure, verbatim: multilingual `waqt ki qadar→schedule`
(waqt = time; the schedule document is found via deadline concepts
but ranks below top-5 against this generated corpus). (8.0 had no comparable set;
its 25/25 was on a 7-chunk corpus. On that same human set, 9.0 also
scores **25/25**.)

Confidence regression (support feedback 2026-12-19): the nonsense
goal "quantum banana submarine maintenance schedule" previously
showed a chunk at 100% relevance for matching only "schedule". Now
relevance is coverage-normalised (that chunk scores 0.20), confidence
is `low` (1/5 terms), and the package/CLI/JSON state plainly that
there is no good evidence for the goal. Regression-tested.

## 3. Answer quality vs token reduction (proxy, measured)

Design: for golden questions with known expected evidence, measure
(a) whether the expected evidence is inside the goal package at
budgets 500/2,000/8,000, (b) citation verification rate, (c) median
token savings vs naive dump. This is a proxy — no human/LLM judge
scored answer text. A full study would add blind human rating of
answers produced from packages vs full-dump baselines at equal
budgets; that needs volunteers and is not claimed here.

Measured on the 100 exact/paraphrase/multi-term eval questions:

| Budget | Answered (evidence in package) | Citations verified | Median saved vs naive |
|---|---|---|---|
| 500 | 100/100 | 100% | 90.2% |
| 2,000 | 100/100 | 100% | 86.1% |
| 8,000 | 100/100 | 100% | 86.1% |

No unconditional
"8k beats 80k" claim is made anywhere in 9.0: savings depend on
corpus and goal, and every receipt shows the measured numbers for
that package.

## 4. Information preservation (Convert / Optimize)

Preservation = unique numbers + capitalised entities + math symbols
retained after vs before (same extractor both sides; page furniture
excluded). MT1003-style fixture (integrals ∫₀^∞, fractions, matrices,
Greek α/β/γ/θ, superscripts, tables): Convert preserves all symbols
and table cells (unit-tested); Optimize without a budget on the
fixture with boilerplate+duplicates: reduction >10%, preservation
≥95% (unit test), unique facts (87.5, 1,234, Lahore, √π/2, 0.25)
retained. Optimize with a forcing budget reports the measured loss
and names omitted sections — e.g. README at 2,000 tokens: −48.5%
tokens, 72.1% preservation, 7 sections omitted and named.

Limits: preservation extraction is heuristic (numbers/entities/math
symbols), not semantic entailment. Diagrams/images in PDFs are not
extracted (no OCR bundled; scanned PDFs error honestly). Math
extraction from real publisher PDFs (ligatures, two-column layout,
equation images) is not benchmarked here — the fixture is text-layer
math. That is the next honest gap to close.

## 5. Smart pack honesty

No neural model runs in 9.0 core. `foldmark-embed` ships the model
registry (bge-small-en-v1.5 int8 MIT recommended Smart; all-MiniLM-L6-v2
Apache-2.0 Lite; multilingual-e5-small MIT Pro), pinned-hash manifest
format (hashes currently `UNPINNED` — no artefact released), a real
WordPiece tokenizer, int8 embedding store in the FM9 optional
section, and documented hybrid fusion weights. `foldmark pack
status` states runtime not bundled / no download performed; install
refuses with exit 5. Receipts label the engine
`core/concept (BM25 + concept vectors; no neural model)` unless a
caller supplies dense vectors, in which case it says so.
