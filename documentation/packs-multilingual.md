# Language packs (10.0): MiniLM English + multilingual Urdu/English

Core is complete offline. Two optional packs add neural dense retrieval.
Packs are a ledger list, never tiers; nothing downloads silently; install
verifies a pinned SHA-256 and exact size before accepting a file.

| Pack | File | Size | SHA-256 (pinned) |
|---|---|---|---|
| MiniLM English (all-MiniLM-L6-v2, int8) | `foldmark-minilm-l6-v2.fmpack` | 23,252,641 B | `deb41cf53184d934520db54577187ea582c1aadb101b32ed95dc359a2e9e8164` |
| Multilingual Urdu+English (paraphrase-multilingual-MiniLM-L12-v2, int8, vocab-pruned) | `foldmark-multilingual-l12.fmpack` | 42,550,799 B | `507a1ddd92ddb567e196365fd5453880c106af2736e9b9acaf92fc354ecb1d33` |

```bash
foldmark pack install foldmark-multilingual-l12.fmpack
foldmark pack status
foldmark pack test
```

## How the multilingual pack fits in 42.5 MB

The upstream model (Apache-2.0, 118M parameters) is mostly its 250,037-token
XLM-R embedding matrix (~96M parameters); the transformer body is ~21M.
`tools/make-multilingual-pack.py` keeps the specials, every Arabic-script
token (14,644 — Urdu script complete), the top 33,000 Latin tokens, and
short ASCII tokens: 50,416 of 250,002 vocabulary rows survive, then int8
quantization. Scripts outside Latin/Arabic degrade to `<unk>` — stated in
the pack manifest, not hidden. The converter verifies pinned upstream
hashes and is deterministic.

The runtime gained a SentencePiece unigram (Viterbi) tokenizer beside the
existing BERT WordPiece path; both run in the same dependency-free Rust
BERT engine. Embedding stores are per-model: a store built with one pack
refuses queries from the other instead of silently mixing vector spaces.

Evaluated and not shipped: `multilingual-e5-small` (MIT, same body size,
needs query/passage prefixes; full pack too large) and
`distiluse-base-multilingual-cased-v2` (Apache-2.0, larger). Licence and
size facts were checked on Hugging Face on 2026-12-19. Note: `foldmark
pack list` may still show registry entries for planned models (e.g.
BGE / multilingual-E5) with legacy internal tier labels — those are
not shipped, not downloadable, and not tiers you can pick; the two
packs in the table above are the shipped ones.

## Measured (2026-12-19, throttled shared VM — label your comparisons)

`foldmark pack test` cosines with the multilingual pack: cat/kitten 0.750,
cat/revenue 0.050, password-reset/forgot-credentials 0.298,
English "exam and fees" vs the same meaning in Urdu script **0.603**,
vs an unrelated English hostel topic 0.254. Embedding speed on that VM was
~296 ms per embedding (12 layers); the daemon keeps the pack resident and
index embedding is parallel, but a cold CLI search pays one query embedding.
No Galaxy A12 timing exists yet — do not quote one.
