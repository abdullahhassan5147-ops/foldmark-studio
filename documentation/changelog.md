# Changelog

## 10.2.2 — 2026-12-20 (Latest; narrowed hardening; [release](https://github.com/abdullahhassan5147-ops/foldmark-studio/releases/tag/v10.2.2))

Masking/completeness hardening, BUD02 margin-wins with numeric
raise-budget hint. Android and npm remain 10.2.1, not labelled
10.2.2. See documentation/release-10.2.2.md.

## 10.2.1 — 2026-12-19 ( [release](https://github.com/abdullahhassan5147-ops/foldmark-studio/releases/tag/v10.2.1))

Convert completeness fix, from a real Latitude 7480 test of 10.2.0
(aggregate metrics only): indexing PASS (174 ms / 4.3 MB peak on a
1-PDF folder; 2.19 s / 142.8 MB peak on a 35-file study folder; no
abort), idle daemon PASS (4.9 MB RAM, 0.000% CPU over 10 s; targets
<100 MB, <1%), but goal-mode convert FAIL — the warning claimed
"preserved complete" while 112 of 132 chunks were omitted by
package-overhead truncation. 10.2.1 makes fit decisions use the
same profile counter as final enforcement (citations, header,
omitted list included): "preserved complete" now implies every
chunk present, nothing omitted or truncated, or the package plainly
says CONVERSION OVER BUDGET and names the budget needed. Also:
nonexistent index path is a loud error (was silent zero-document
success), `--out` with `--json` writes the file AND prints JSON,
evidence/omitted token counts use the receipt profile counter.
Regression invariant `preserved_complete_never_omits_or_truncates`
covers every budget in the fixture. Latitude retest of 10.2.1
itself is still pending — the PASS numbers above are 10.2.0's, and
convert completeness on that machine is not yet re-measured.
See documentation/release-10.2.1.md.

## 10.2.0 — 2026-12-19

Processing Intelligence: intent-aware pipelines, adaptive budgeting
(complete corpus preserved when it fits), single-source diversity fix,
source-order output. Plus 10.1 patch: index abort, daemon CPU/RAM,
mode routing, pin/exclude, profile contract, consistency audit.
Tests 68/68, eval 302/302 (self-authored).

## 10.1.0 — 2026-12-19

Reliability and real-world performance; Version 10 era iteration.

- Mathematical PDF extraction preservation 28.8% → 99.95% of symbols on a
  real 42-page calculus corpus (aggregate metrics only); garbage eliminated.
- Protected content + reproducible preservation reports (unknown = unknown).
- Goal pipeline: decomposition, RRF fusion, MMR, parent-child, prerequisites,
  contradiction flags, explicit insufficient-evidence state.
- Intelligent compression representation selection; audit fixes with
  regression tests. Tests 67/67 (60 core + 7 embed; 66/66 at initial 10.1.0 release), eval 302/302 (self-authored set, unchanged from 10.0; not independent — see EVAL.md).
- Four-control UI, drag-and-drop, before/after ledger, Urdu RTL key strings (mobile English-only);
  browser extension preview → approval → insert/clipboard, never Send.
- Benchmarks publish failures (search CLI 112 ms at 1,000 docs; idle CPU 1.2%).

## 10.0.0 — 2026-12-19

The bound ledger: multilingual dense retrieval, shared vaults, private
support, images/diagrams, packs-not-tiers redesign.

- Multilingual Urdu+English pack (42.5 MB, vocab-pruned, pinned hash),
  SentencePiece unigram tokenizer, per-model embedding stores.
- Shared vaults: encrypted-or-signed bundles, roles, expiry, injection
  labels. Private support queue (redacted, local, nothing sent).
- `foldmark image` vision-token plans; SVG/Mermaid/DOT/PlantUML indexing;
  PNG/JPEG metadata extraction; representation optimizer widened.
- Eval 302/302 (+54 hand-written; Urdu language-hint ranking; self-authored set, not independent labelling).
- Bound-ledger UI/website/demo, receipt first, Urdu RTL key strings (not full translation; mobile English-only), MCP 12 tools,
  integration commands for vault/pack/support/image.
- Playtest fixes: diagram indexing, weak-filler omission, tiny-budget
  warning, footer version.

## 9.1.0 — 2026-12-19

Smart pack ships for real; eval completed; OCR automatic.

- Dependency-free MiniLM BERT runtime (int8 pack, pinned hashes,
  `foldmark pack install/test`); dense fusion in Goal/Search.
- Eval 248/248 (waqt failure fixed; +48 hand-written questions).
- Tesseract OCR auto-detect (eng+urd), scanned-PDF OCR fallback,
  image vision-token estimates.
- Code-signing policy in README; Android release-keystore env support.

## 9.0.0 — 2026-12-19

The invisible layer: proof receipts, token profiles, many doors.

- Proof Mode receipt UI (app/demo/integrations): tokens saved, masked
  count, engine, model profile + safety margin; graceful when absent.
- Model-family token profiles (Any/OpenAI/Claude/Gemini/Llama/Urdu)
  with hard-budget safety margins; measured error rates in
  BENCHMARKS-9.md/EVAL.md (measured 2026-12-19).
- Tier picker Core/Smart/Pro with honest pack status: Smart/Pro are
  optional separate downloads, not bundled; Core offline-complete.
- Onboarding <60s, accessibility pass, Urdu RTL toggle (key strings).
- VS Code extension 0.2.0 (commands, walkthrough, status receipt, MCP
  config), browser extension skeleton, Obsidian plugin skeleton,
  bookmarklet update, Android share sheet + widget, zero permissions.
- Packaging 9.0.0 + budget gate in release workflow.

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
