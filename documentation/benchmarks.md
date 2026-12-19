# Benchmarks: 7.0 vs 6.0

Method: `foldmark bench <folder>` on the same corpus used for the 6.0
numbers (the Foldmark 5.0 source tree: 78 files, 651 chunks, ~163,320
tokens in 7.0's chunking), on the same VM, release build, three runs.
Search is 1,200 queries (6 queries x 200 rounds); goal is 50 packages at
an 8,000-token budget. The 6.0 figures are the recorded 6.0 completion
numbers; the 6.0 binary was not re-run for this table.

| Measure | 6.0 (recorded) | 7.0 (3 runs) | Verdict |
|---|---|---|---|
| Cold index | 436-628 ms | 58-106 ms | **~5-8x faster** |
| Re-index unchanged folder | full re-index | 13-54 ms, 0 files reprocessed | **new: incremental** |
| Search | 0.005-0.093 ms/query | 0.198-0.252 ms/query | slower — see below |
| Goal package (8k budget) | ~1-2 ms | 1.22-1.64 ms | comparable, low end |
| Index save / load | — | ~4 ms / ~21 ms (1,390 KB file) | new binary format |
| Binary size | ~740 KB | 997 KB | larger — see below |
| Android APK | — | 180 KB in 7.0 (2.3 MB in 10.1), zero permissions | new |
| WebAssembly core | — | ~320 KB in 7.0 | new |

## The honest trade-offs

- **Search is slower than 6.0's** because 6.0 search was BM25 only,
  while 7.0 search is hybrid: stemming, identifier splitting,
  synonym/concept expansion, concept-vector cosine, phrase, freshness
  and quality signals, plus a human-readable reason for every hit.
  0.2 ms is still far below human perception, and the result quality is
  the point of 7.0. We report the number rather than hide it.
- **The binary is larger** because 7.0 extracts spreadsheets, slides,
  e-books and images, masks PII, keeps sessions/audit, and embeds the
  redesigned UI. (Historical 7.0 note; 10.1 binary is ~3.8 MB with exact BPE tables.)
- **Indexing is where users feel speed**, and there 7.0 is several times
  faster cold and near-instant warm: unchanged files are reused, and the
  daemon re-indexes only what changed, about a second after a save.

Golden-question check: `foldmark eval sample-corpus
documentation/queries.tsv` passes 4/4 (expected text in top 5).
Unit tests: 67/67 pass in 10.1 (`cargo test --release`); 17/17 was 7.0.


## 9.0 benchmark coverage (expanded)

9.0 sign-off requires the coverage matrix in
[token-accuracy.md](token-accuracy.md): student, code, documents,
mixed Urdu/English and adversarial corpora, each measured for
recall@budget, citation precision, token savings vs whole-folder dump,
**token-estimate error per model-family profile**, latency p50/p95 and
masking safety, with question subsets (exact identifier, paraphrase,
typo, multilingual, table/slide, multi-hop, not-in-corpus) reported
separately. Measured figures land in `BENCHMARKS-9.md` and `EVAL.md`
at the repo root, filled by the coordinator from dated runs on frozen,
hashed corpora with reproduction commands; until then those cells are
measured tables in BENCHMARKS-9.md/EVAL.md. Method rules: same corpus, same
machine, interleaved runs, failures published, competitor comparison
(Repomix/Gitingest) at the same budgets with their wins stated.
