# Changelog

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
  fallback and 7.0 writes its own index in `~/.foldmark7`.
- CLI commands and MCP tool names carry over; goal options add
  `--session`, `--new-session`, `--pin`, `--exclude`, `--json`.
