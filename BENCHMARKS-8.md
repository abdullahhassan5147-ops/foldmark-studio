# Foldmark 8.0 core benchmarks (7.0 vs 8.0, same machine, same day)

Measured 2026-12-18 on the build VM (AMD EPYC 9D64, 4 vCPUs visible,
shared/noisy host), release builds, zero external crates in both versions.
Method: the built-in `foldmark bench <corpus>` command, run interleaved
(7.0, 8.0, 7.0, 8.0, …) to cancel host drift — 5 rounds on the large
corpus, 3 on the sample corpus. Medians are the headline; ranges show
the noise. Two single-run outliers (one 8.0 search at 0.230 ms, one 8.0
save at 25.2 ms) are included in the ranges, not hidden.

Corpora:

- **Large:** the 5.0 source tree (`foldmark-audit/src5`) — 78 indexed
  files (+1 skipped), 651 chunks, ~163,320 tokens. Same corpus as the
  6.0/7.0 numbers.
- **Sample:** `sample-corpus` — 3 files, 7 chunks, ~230 tokens. Too
  small to rank speed; included for completeness.

## Large corpus (78 files / 651 chunks)

| Measure | 7.0 median (range) | 8.0 median (range) | Verdict |
|---|---|---|---|
| Cold index | 106 ms (72–119) | **40 ms (37–51)** | ~2.6× faster |
| Re-index unchanged | 15 ms (13–17) | **<1 ms (0 ms at integer-ms resolution)** | fast path, no rebuild |
| Search | 0.209 ms/q (0.202–0.216) | **0.137 ms/q (0.131–0.230)** | ~35% faster at median |
| Goal package 8k | 1.222 ms (1.208–1.266) | **0.946 ms (0.926–0.993)** | ~23% faster |
| Index save | 4.4 ms (3.9–4.9) | 4.4 ms (4.0–25.2) | comparable (one host outlier) |
| Index load | 22.8 ms (20.7–23.9) | **15.5 ms (14.9–16.8)** | ~32% faster |
| Index file | 1,390 KB | **1,094 KB** | 21% smaller |
| Binary | 997 KiB (1,021,312 B) | 1,022 KiB (1,046,832 B) | **25 KiB larger (+2.5%)** |
| WASM | ~320 KB (7.0 report) | 325,600 B | comparable |

Search is 1,200 queries (6 fixed queries × 200 rounds, full
`search_hits`); goal is 50 packages at an 8,000-token budget. Note the
8.0 search returns at most 128 hits where 7.0 returned up to 200
(every surface displays ≤12; the goal pool uses 48), which is part of
the search gain and is called out rather than buried.

## Sample corpus (3 files / 7 chunks)

| Measure | 7.0 | 8.0 |
|---|---|---|
| Cold index | 1 ms | 0 ms |
| Re-index unchanged | 0 ms | 0 ms |
| Search | 0.002–0.004 ms/q | 0.002–0.003 ms/q |
| Goal package 8k | 0.010–0.023 ms | 0.009–0.013 ms |
| Index file | 6 KB | 5 KB |

## Retrieval quality (golden questions)

`documentation/queries.tsv` was expanded from 4 to 25 queries against
`sample-corpus`, adding synonym-only queries (`irrigation`, `lease`,
`moisture`, `borrow`, `payment`), typo queries (`waterng`, `overdu`)
and more exact ones. Expected substrings were verified against the
corpus text.

| Eval set | 7.0 | 8.0 |
|---|---|---|
| Original 4 queries | 4/4 | 4/4 |
| Expanded 25 queries (top 5) | 18/25 | **25/25** |

All seven 7.0 failures were the synonym/typo queries; 8.0 passes them
via the expanded concept map and trigram fuzzy expansion. Honest
caveat: 7 chunks is a tiny corpus, so "top 5" is a weak bar — this
shows the new expansion paths work end to end, not a general retrieval
benchmark. There is still no neural embedding model; the semantic
signal is offline hashed concept vectors (now 256-dim, IDF-weighted,
with prefix/trigram subword features).

## Tests

`cargo test --release`: **22/22 pass** (7.0: 17/17). New tests cover
synonym-only and typo search with why-reasons, coverage-vs-repetition
ranking, 256-dim normalised vectors, top-k limiting, FM7→8.0 index
migration (7.0 file byte-identical afterwards), FM8 persistence
round-trip, masking fast path, stopword ordering/tokeniser callback
equivalence, and SHA-256 padding boundaries.

## What got slower or larger, honestly

- **Binary +25 KiB** (expanded concept map + fuzzy/migration code).
- **Index save is not faster** — same median; quantization and the
  interned vocabulary spend their win on file size and load time.
- **Corpus-change rebuilds do more work** (256-dim IDF-weighted
  vectors, trigram index) — still net faster cold because tokenisation,
  masking and hashing got cheaper, but the margin comes from those.
- Fuzzy expansion only fires for query terms absent from the index
  (a deliberate speed/precision trade); a typo that happens to be a
  real rare term will not be "corrected".
