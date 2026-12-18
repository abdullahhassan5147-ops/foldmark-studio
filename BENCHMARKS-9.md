# Foldmark 9.0 benchmarks — measured, with coverage matrix

Measured 2026-12-19 on the build VM (shared/noisy host; treat absolute
ms as indicative, ratios as the signal), release build. Method:
`foldmark bench` (in-process, interleaved repeats, medians) plus CLI
wall-clock medians of 3 (includes process start; goal/optimize/tokens
also include one-time exact-BPE table load, ~50–60 ms — see below).
No number here is estimated; anything not measured says so.

## What changed in size (honest)

| | 8.0 | 9.0 | Why |
|---|---|---|---|
| Binary | 1,046,832 B | **2,860,056 B (2.73 MiB)** | Embedded exact BPE merge tables: cl100k 456,277 B + o200k 1,049,315 B compressed (~1.5 MB), plus Convert/Optimize/eval/doctor/pack code |
| External crates | 0 | 0 (core still zero-crate; BPE data is embedded, encoder is ours) | Merge data from OpenAI tiktoken (MIT), see `crates/foldmark-core/data/ATTRIBUTION.md` |
| Index (src5) | 1,094 KB | 1,099 KB (FM9) | masked counts + optional-section table |
| Goal package (src5, in-process) | 0.946 ms | **~8.5–9.3 ms** | Exact token counting + receipt + confidence. Correctness over microseconds (external review); still far below human perception, but ~9× slower than 8.0 and we say so |
| Cold index (src5) | 40 ms | 48–73 ms (noisy host) | Expanded concepts/masking |
| Search (src5) | 0.137 ms/q | 0.137–0.139 ms/q | unchanged |
| Index load | 15.5 ms | 14.9–15.2 ms | unchanged |
| Max RSS (goal, src5) | not measured | ~12 MB | BPE table + index resident |

Galaxy A12-class note: binary 2.7 MiB and ~12 MB RSS are fine; the
one-time BPE table inflate+hash build (~50–60 ms on this VM, likely
150–300 ms on an A12) happens once per process on first exact count.
Not measured on a real A12 in this session — flagged, not claimed.

## Coverage matrix

| Dimension | Covered | How |
|---|---|---|
| Corpus sizes | tiny (3 files/7 chunks), medium (docs ~40 files; generated 200 files), large (src5: 78 files/651 chunks/~163k tokens) | CLI medians below |
| Languages | English, Roman Urdu, Urdu script, mixed, CJK, emoji | generated medium corpus + token calibration corpora |
| Formats | md, txt, code (py/rs), PDF, DOCX, CSV, JSON, HTML | formats corpus, convert/optimize per file |
| Operations | cold index, warm re-index, search, goal package, convert, optimize, tokens, persist save/load | below |
| Memory / index size | RSS, index bytes, binary bytes | above |
| Token accuracy | exact BPE vs tiktoken fixtures; estimator MAPE per profile/corpus | EVAL.md |
| Retrieval quality | 200Q generated eval + 25Q human golden (sample corpus) | EVAL.md |
| Competitors | Repomix 1.19.0 and Gitingest run on src5 (below) | measured |
| Not covered | real A12 device, Windows/macOS timings, scanned-PDF OCR (not bundled), 200-page real PDF | stated, not faked |

## CLI wall-clock medians (ms, includes process start)

| Corpus | Cold index | Warm re-index | Search | Goal (4k, o200k) | Index size | Receipt saved vs naive |
|---|---|---|---|---|---|---|
| tiny sample (3 files) | 4.9 | 3.4 | 3.5 | 72 | 5.8 KB | −35.9% (index smaller than package overhead — receipt says so) |
| medium repo docs | 22.5 | 10.0 | 8.4 | 76 | 238 KB | 81.8% |
| medium generated 200 (en/roman/urdu/code/csv) | 42.6 | 26.6 | 18.9 | 93 | 1.25 MB | 98.7% |
| large src5 (78 files) | 92.7 | 29.0 | 24.1 | 112 | 1.13 MB | 97.6% |
| formats mixed (8 files) | 5.7 | 3.9 | 3.5 | 61 | 24 KB | 82.5% |

Goal CLI time is dominated by one-time BPE table load; in-process
goal packages are ~9 ms (src5) / 0.34 ms (sample). Warm re-index CLI
includes index load; in-process incremental re-index is 0 ms.

## Convert / Optimize per format (generated fixtures)

Convert tokens use the generic profile; optimize uses exact o200k.
HTML/Python fixtures are highly repetitive by construction, hence the
large dedup reductions — labelled synthetic, not typical documents.

| File | Convert ms | Convert tokens | Optimize before→after | Reduction | Preservation |
|---|---|---|---|---|---|
| doc.csv | 3.6 | 752 | 403→404 | −0.2% | 100% |
| doc.docx | 3.9 | 613 | 524→524 | 0% | 100% |
| doc.html | 4.3 | 338 | 274→13 | 95.3% (dedup) | 100% |
| doc.json | 3.4 | 981 | 854→854 | 0% | 100% |
| doc.md (math) | 3.5 | 803 | 725→724 | 0.1% | 100% |
| doc.pdf | 3.3 | 11 | 9→10 | −11% (tiny) | 100% |
| doc.py | 3.5 | 651 | 600→20 | 96.7% (dedup) | 100% |
| doc.txt | 3.4 | 428 | 361→360 | 0.3% | 100% |

Real-document example: `optimize README.md --budget 2000
--model-profile gpt-o200k` → 3,822→1,968 exact tokens (−48.5%),
preservation 72.1% (7 sections omitted, named), because a budget
forced selection. Without a budget, optimize is near-lossless
compaction and preservation is reported either way.

## Competitor comparison (src5, same machine, measured)

Different jobs, stated plainly: Repomix/Gitingest pack a whole repo
into one file; Foldmark Goal selects cited evidence for a question
within a budget. Whole-repo packing is the right tool when you truly
need everything; it is not a token-reduction method.

| Tool | Output tokens (exact o200k, counted by Foldmark) | Wall time | Notes |
|---|---|---|---|
| Repomix 1.19.0 | 171,537 (their count: 171,527) | ~3.6 s | 96 files incl. ones Foldmark skips; secret scan included |
| Gitingest (pip) | 167,788 (their estimate: ~168.5k) | ~1.6 s | 96 files |
| Foldmark naive dump (indexed chunks) | 146,310 | — | 78 indexed files only; not the same file set |
| Foldmark Goal 8k budget | 6,892 used, 95.3% saved vs naive, 24/24 citations verified | ~9 ms in-process after index | cited, budgeted, confidence-labelled |

Methodology for a fair future comparison: same file set, same
questions, answer-quality judged on golden QA (EVAL.md design),
token counts exact o200k for every tool's output.

## Regression gate

`tools/eval-gate.sh` runs: cargo test, built-in 200Q eval (≥180/200
and no category <70%), sample golden 25/25, exact-BPE fixture counts,
binary size ≤ 20 MB. Thresholds are in the script; failures exit 1.

## What got slower / larger, honestly

- Binary +1.8 MB (exact BPE tables). Within Abdullah's 10–20 MB
  budget; the 8.0 "1 MB" claim no longer applies and docs must not
  repeat it.
- Goal packages ~9× slower in-process (exact counting + receipt).
- First exact token count per process pays ~50–60 ms table load.
- Cold index somewhat slower on this noisy host (expanded masking /
  concepts); search and load unchanged.

## 9.1 update (2026-12-19)

- Eval: 248/248 (200 generated + 48 hand-written realistic);
  multilingual 30/30 (9.0: 29/30), human-style 48/48.
- MiniLM smart pack: ~44 ms/embedding on the build VM (single,
  int8); index-time embedding parallel across cores, cap 5000
  new chunks/run. Int8 cosines within ~0.003 of fp32 reference.
- Dense paraphrase playtest: "I cannot remember my sign-in details"
  ranks the password-recovery chunk first with the pack installed.
- Binary 3.47 MB (Linux release); pack separate 23.3 MB optional.
