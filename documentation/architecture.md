# Architecture

One Rust workspace, **established libraries allowed where they improve usability (9.0 policy: usability first, ~10–20 MB total target, sizes documented honestly)**, three products from one core:

```
crates/foldmark-core   the engine: extraction, chunking, masking, index,
                       retrieval, goal packages, sessions, audit, persistence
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
  data, image metadata, optional local Tesseract OCR (`FOLDMARK_OCR=1`).
- **Chunking** is heading- and code-symbol-aware so citations can name a
  section and a line.
- **Masking** runs before packaging: API keys, tokens, password-like
  assignments, bearer tokens, known token prefixes, email addresses,
  Luhn-valid card numbers and CNIC-shaped identifiers.
- **Retrieval** is hybrid and offline: BM25 over inverted postings with
  dense score arrays (no hashing in the hot loop), light stemming,
  `snake_case`/`camelCase` splitting, synonym/concept expansion through a
  precomputed concept map, a 128-dimension hashed concept vector
  (synonym + trigram features), phrase bonus, freshness and source-quality
  nudges, and pinned-source boost. Full scoring runs only for the top
  candidates; human-readable `why` reasons are built only for returned
  hits. That is how search stays around 0.2 ms while explaining itself.
- **Goal packages** select evidence under a hard token budget with MMR
  diversification (concept-vector cosine, maintained incrementally),
  exact-duplicate removal, a per-source diversity cap, pin/exclude, and
  omitted-material reasons. The rendered package carries a SHA-256
  manifest, so the same index and goal reproduce the same package.
- **Sessions** persist in the local data directory; delta mode
  excludes chunk content hashes already sent.
- **Audit** appends one JSON line per package to the local audit log.
  Content is never logged.
- **Persistence** is a compact binary index (`index.fm8`), written to a
  temp file and renamed, so a crash cannot corrupt it. A 6.0 JSON index
  is migrated read-only as a fallback.

## Why zero dependencies?

The binary stays small (~1 MB desktop, ~320 KB of WebAssembly, 180 KB
APK), builds anywhere Rust builds, starts instantly, and has no supply
chain to audit. The cost is hand-written parsers; the honest limits are
listed in the README.

## 9.0 surfaces: the invisible layer

One engine, many doors: desktop app, website/demo, VS Code, browser
skeleton + bookmarklet, Obsidian plugin skeleton + vault workflow,
Android share sheet/widget, CLI, MCP, local HTTP API. Integrations are
thin clients; no retrieval logic is duplicated. Proof receipts and
model token profiles (with safety margins) are surface contracts:
engines report `tokens_saved`/`masked`/`engine` when they can, clients
display or honestly label absence. Smart/Pro model packs are optional
separate downloads listed in the packs ledger, never bundled into Core.
