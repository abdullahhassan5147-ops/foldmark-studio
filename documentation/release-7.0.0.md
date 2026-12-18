# Foldmark Studio 7.0.0

**Your files, ready for any AI, in seconds, without leaving your computer.**

Foldmark is a living local context layer underneath any AI. Index a folder once;
Foldmark keeps it current and answers you — or your AI agent — with exactly the
evidence needed: cited, deduplicated, secret-masked and fitted to a token budget,
with an honest list of what was left out and why. No accounts, no cloud, no
telemetry. The daemon binds `127.0.0.1` only.

## Download

- **Windows:** `Foldmark-Studio-7.0.0-Setup.exe` — double-click installer
  (per-user, no admin needed), Start Menu shortcut, uninstaller included.
  `foldmark.exe` is also attached for people who prefer a single binary.
- **Android:** `foldmark-studio-7.0.0.apk` — about 180 KB, **zero permissions**,
  fully offline. Sideload it (allow install from your browser/files app).
  Debug-signed for now; a Play Store release is a later step.
- **Source:** `foldmark-studio-7.0.0-source.zip`, or clone the repo and
  `cargo build --release`. Zero external crates.

> **Windows SmartScreen:** the installer is not code-signed yet, so Windows may
> show "Windows protected your PC". Click **More info → Run anyway** if you trust
> this download from the official repo. Signing is being arranged; the route and
> status are documented in `packaging/windows/README.md`. Verify downloads against
> `SHA256SUMS.txt`.

## New in 7.0

- **Android app** — the same Rust core compiled to WebAssembly in a tiny shell.
  Pick files, state a goal, get a cited package; copy/share/save it. Works
  phone-only, offline, on low-end devices.
- **Windows installer** and a redesigned, fully responsive website and app UI
  (paper-notebook design built on explicit colour theory; verified at
  360/390/430 px).
- **Living index** — parallel incremental indexing, folder watching, Git
  branch/commit context, broader extraction (DOCX/ODT, XLSX/ODS, PPTX/ODP, EPUB,
  PDF text, HTML, email, code symbols, CSV/TSV, image metadata, optional local OCR).
- **Hybrid retrieval** — BM25 + stemming + identifier splitting + synonym/concept
  expansion + hashed concept vectors, phrase/freshness/quality signals, MMR
  diversification, hard token budgets, line-level citations, why-included
  explanations, omitted-material list, SHA-256 package manifests.
- **Stateful sessions** — agents get delta context (only what is new) via CLI,
  MCP and the local HTTP API.
- **Trust** — secret/PII masking before packaging, `.foldmarkignore` privacy
  rules, audit log of what context was shared (never the content itself).
- **Tutorial** — step-by-step guide from install to MCP setup:
  `documentation/tutorial.md`.
- **Complaints & support** — in-app/website complaints section; support is the
  first priority, complaints are checked every few hours, verified, and genuine
  problems fixed as soon as possible. See `SUPPORT.md`. Note GitHub issues are
  public — never include passwords or private documents.

## Performance (same corpus as 6.0: 78 files, 651 chunks)

Cold index 58–106 ms (6.0: 436–628 ms, roughly 5–8× faster); unchanged re-index
13–54 ms with zero files reprocessed; 8,000-token goal package 1.22–1.64 ms.
Hybrid search is slower per query than 6.0's BM25-only search because it does
more work; the trade-off is documented in `documentation/benchmarks.md`.

## Known limits

Token counts are labelled estimates. The semantic signal is offline hashed
concept vectors, not a neural embedding model. The watcher uses adaptive polling
(about a second to notice saves), not OS filesystem events. Scanned PDFs need
optional local OCR on desktop. Android index is per-session for now. Installer
unsigned (see SmartScreen note above). No iOS version yet.

## Start here

1. Install (above), then follow the tutorial: `documentation/tutorial.md`.
2. `foldmark index <folder>`, then `foldmark goal "your goal" --budget 8000`.
3. Or run `foldmark serve` and open http://127.0.0.1:8765.
4. Agents: point your MCP client at `foldmark mcp`.

Found a problem? Use the complaints section in the app/website or open an issue —
genuine reports are fixed first.

<!-- release build fix: installer script paths -->
