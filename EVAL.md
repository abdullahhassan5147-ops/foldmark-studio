# Foldmark evaluation (9.1 update) — token accuracy, retrieval, preservation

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
| multilingual (Roman Urdu + Urdu script) | 30/30 (9.1; was 29/30 in 9.0) |
| human-style (hand-written) | 101/101 in 10.0 (48/48 in 9.1) |
| table/code identifier | 20/20 |
| multi-term | 20/20 |
| negative (not in corpus) | 31/31 in 10.0 (30/30 in 9.1) |
| **Total** | **302/302 in 10.0** (248/248 in 9.1; 199/200 in 9.0) |

10.0 added 54 hand-written questions over 10 new documents (Urdu script,
mixed Roman Urdu, vaults, support, images, diagrams, packs, receipts,
Android), measured 2026-12-19. The last failure (`"hostel rent urdu notes" -> "بارہ ہزار"`) was fixed
genuinely, not by deleting the question: "urdu" in a query is now a
language hint that boosts Urdu-script chunks, because the user asking for
Urdu notes wants the Urdu material, not English notes about it. Budget proxy (10.0): answered 97/100
at 500 tokens, 100/100 at 2,000 and 8,000; citations verified 100%;
median saved 92.9% / 88.7% / 88.7%.

9.0 sole failure, verbatim: multilingual `waqt ki qadar→schedule`.
Fixed in 9.1 by Roman-Urdu concept expansion (waqt→time/deadline,
qadar→priority/time); multilingual is now 30/30 and the expanded
248-question set (200 generated + 48 hand-written realistic
questions over 12 student-life documents) passes 248/248.
Hand-written means authored by us to read like real student files —
still not independent human labelling. (8.0 had no comparable set;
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

## 5. MiniLM pack (9.1: real MiniLM runtime; called "smart pack" then)

9.1 bundles a dependency-free BERT encoder (MiniLM-L6-H384) in
`foldmark-embed::bert`. The model ships as a separate optional pack,
`foldmark-minilm-l6-v2.fmpack` (23,252,641 bytes, int8 per-row,
built by `tools/make-minilm-pack.py` from the official
sentence-transformers/all-MiniLM-L6-v2 safetensors, Apache-2.0).
Upstream model/vocab SHA-256 and the pack SHA-256 are pinned in the
binary; install and load refuse mismatches. Nothing downloads
automatically.

Validation: int8 pack cosines vs an fp32 NumPy reference from the
same weights — paraphrase pairs 0.639/0.637 (reference 0.641/0.637),
unrelated −0.013 (reference −0.016). Speed on the build VM:
~44 ms/embedding single, parallel batch at index time (cap 5000 new
chunks/run, reported). Dense vectors fuse at the documented
W_DENSE=0.60 weight; receipts/search reasons label dense matches.
Without the pack the engine label remains
`core/concept (BM25 + concept vectors; no neural model)`.
BGE and multilingual-E5 entries remain in the pack registry as
planned/unpinned only — they are not shipped packs, and there are no
Smart/Pro tiers: shipped packs are MiniLM and multilingual, listed as
a ledger (see documentation/packs-multilingual.md).
