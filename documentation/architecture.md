# Architecture

One Rust workspace, **established libraries allowed where they improve usability (9.0 policy: usability first, ~10–20 MB total target, sizes documented honestly)**, three products from one core:

```
crates/foldmark-core   the engine: extraction, chunking, masking, index,
                       retrieval, goal packages, sessions, audit, persistence
crates/foldmark-embed  optional neural packs: dependency-free BERT runtime
                       (MiniLM / multilingual), pack registry and stores
crates/foldmark        desktop binary: CLI + local daemon/UI + MCP server
crates/foldmark-wasm   the same core compiled to WebAssembly (manual C ABI,
                       no wasm-bindgen) for Android and the browser
mobile/index.html      phone UI used by the Android app
ui/index.html          desktop app UI (embedded in the binary)
docs/index.html        website (static, GitHub Pages-ready)
android/               one-file Java shell + build-apk.sh (no Gradle)
```

## Engine

- **Indexing** is parallel (standard-library threads) and incremental:
  unchanged files (same size and modification time) are reused, deleted
  files are removed, and only new/changed files are processed.
- **Extraction** is hand-written and dependency-free: text/Markdown/code
  with symbol headings, HTML, email, PDF FlateDecode text, DOCX/ODT,
  XLSX/ODS, PPTX/ODP, EPUB (own DEFLATE inflater), CSV/TSV, structured
  data, image metadata, and local Tesseract OCR when installed
  (auto-detected; `FOLDMARK_OCR=0` disables, `=1` forces the attempt).
- **Chunking** is heading- and code-symbol-aware so citations can name a
  section and a line.
- **Masking** runs before packaging: API keys, tokens, password-like
  assignments, bearer tokens, known token prefixes, email addresses,
  Luhn-valid card numbers and CNIC-shaped identifiers.
- **Retrieval** is hybrid and offline: BM25 over inverted postings with
  dense score arrays (no hashing in the hot loop), light stemming,
  `snake_case`/`camelCase` splitting, synonym/concept expansion through a
  precomputed concept map, a 256-dimension hashed concept vector
  (synonym + trigram features), phrase bonus, freshness and source-quality
  nudges, and pinned-source boost. Full scoring runs only for the top
  candidates; human-readable `why` reasons are built only for returned
  hits, so search stays fast while explaining itself (timings:
  documentation/benchmarks.md).
- **Goal packages** select evidence under a hard token budget with MMR
  diversification (concept-vector cosine, maintained incrementally),
  exact-duplicate removal, a per-source diversity cap, pin/exclude, and
  omitted-material reasons. The rendered package carries a SHA-256
  manifest, so the same index and goal reproduce the same package.
- **Sessions** persist in the local data directory; delta mode
  excludes chunk content hashes already sent.
- **Audit** appends one JSON line per package to the local audit log.
  Content is never logged.
- **Persistence** is a compact binary index (`index.fm9`), written to a
  temp file and renamed, so a crash cannot corrupt it. Older indexes
  (`index.fm8`/`index.fm7`, and the 6.0 JSON index) are migrated
  read-only as a fallback.

## Dependencies: allowed, currently none external

The 9.0 policy allows established libraries where they improve
usability, but the current workspace still has **zero external crates**
(path dependencies between Foldmark's own crates only). The binary
stays small (~4.2 MB desktop in 10.2.1 including the exact BPE tables;
the Android APK is about 2.3 MB — see android.md), builds anywhere
Rust builds, starts instantly, and has no supply chain to audit. The
cost is hand-written parsers; the honest limits are listed in the
README.

## Surfaces: the invisible layer

One engine, many doors: desktop app, website/demo, VS Code, browser
extension + bookmarklet, Obsidian plugin + vault workflow,
Android share sheet/widget, CLI, MCP, local HTTP API. Integrations are
thin clients of the engine where they can be; the honest exception is
the small local keyword rankers in the browser popup, the website demo
and the desktop UI's dropped-files mode, which duplicate a simplified
ranking (and estimate tokens roughly) when no daemon is running —
those modes are labelled as local/simplified where they appear. Proof
receipts and model token profiles (with safety margins) are surface
contracts: the engine reports `saved_tokens`/`masked_count`/
`margin_pct`/`engine`, and clients display or honestly label absence.
MiniLM / multilingual model packs are optional separate downloads
listed in the packs ledger, never bundled into Core.
