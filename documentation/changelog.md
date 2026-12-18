# Changelog

## 8.0.0 — 2026-12-18

Faster, better retrieval, a real demo, integrations.

- Cold index ~2.6x faster than 7.0 on the same corpus/machine
  (106 ms → 40 ms median); unchanged re-index under 1 ms; search
  0.209 → 0.137 ms/query; goal 1.22 → 0.95 ms; index file smaller.
  Binary ~2.5% larger. See BENCHMARKS-8.md.
- Retrieval: 256-dim IDF-weighted concept vectors with subwords,
  larger synonym/concept map, typo-tolerant fuzzy expansion,
  coverage/heading reranking. Golden set expanded 4 → 25 questions:
  7.0 18/25, 8.0 25/25.
- Real in-browser sample demo on the website (nothing uploaded),
  answering a genuine user complaint about the old demo page.
- Three-step first-run flow in app/website; design evolved with the
  same documented colour theory.
- Alpha VS Code extension, browser bookmarklet, Obsidian workflow
  (integrations/).
- Data dir `~/.foldmark8` (FM8 format); 7.0/6.0 indexes migrate
  read-only. Android 8.0.0, still zero permissions.

## 7.0.0 — 2026-12-18

A living local context layer under any AI, plus a full redesign.

### Engine
- Parallel, incremental indexing (unchanged files reused); adaptive
  500 ms metadata watcher with debounce in the daemon.
- Extraction: code symbol headings, spreadsheets (XLSX/ODS), slides
  (PPTX/ODP), EPUB, email, image metadata, optional local OCR.
- Hybrid retrieval: BM25 + stemming + identifier splitting + concept
  expansion + hashed concept vectors + phrase/freshness/quality signals,
  with why-included reasons on every hit.
- Goal packages: hard token budget, MMR diversification, dedupe,
  per-source cap, pin/exclude, omitted reasons, SHA-256 manifest.
- Stateful sessions with delta packages (CLI, MCP, API).
- Secret/PII masking, `.foldmarkignore`, audit log.
- Fast binary index persistence; read-only 6.0 index migration.
- Git branch/recent-commit context read from `.git` directly.
- `bench` and golden-question `eval` commands.

### Surfaces
- Redesigned desktop UI and website (paper-and-ink editorial design,
  explicit colour theory — see design-notes.md), fully responsive.
- New Android app: Rust core as WebAssembly in a 180 KB APK with no
  internet permission.
- Complaints and support sections in app, Android and website, routed
  to GitHub Issues and mirrored to the maintainer's laptop.

### Migration from 6.0
- 6.0, 5.0 and 4.1 installations are untouched.
- On first run, a 6.0 index in `~/.foldmark6/index.json` is read as a
  fallback and 7.0 writes its own index in `~/.foldmark8`.
- CLI commands and MCP tool names carry over; goal options add
  `--session`, `--new-session`, `--pin`, `--exclude`, `--json`.
