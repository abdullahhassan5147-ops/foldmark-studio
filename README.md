# Foldmark Studio 10.2.2

<p align="center"><img src="packaging/logo/foldmark-logo.svg" alt="Foldmark Studio — folded pages, marked proof" width="720"></p>

> **Release status (2026-12-19): [v10.2.1](https://github.com/abdullahhassan5147-ops/foldmark-studio/releases/tag/v10.2.1) is the Latest
> release**, published 2026-12-19 (tag `v10.2.1`, commit `8684cb8`,
> 13 assets on the release page (11 uploaded assets including `SHA256SUMS.txt`, plus GitHub's 2 source archives). The Latitude retest of the
> 10.2.1 binary itself is still pending — see
> documentation/release-10.2.1.md.

[![Release](https://img.shields.io/github/v/release/abdullahhassan5147-ops/foldmark-studio)](https://github.com/abdullahhassan5147-ops/foldmark-studio/releases/tag/v10.2.1)
[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](LICENSE)
[![Release build](https://github.com/abdullahhassan5147-ops/foldmark-studio/actions/workflows/release.yml/badge.svg)](https://github.com/abdullahhassan5147-ops/foldmark-studio/actions/workflows/release.yml)

**Your files, ready for any AI, in seconds, without leaving your computer.**

**[⬇ Download for Windows](https://github.com/abdullahhassan5147-ops/foldmark-studio/releases/tag/v10.2.1)** ·
**[⬇ Android APK 10.2.1](https://github.com/abdullahhassan5147-ops/foldmark-studio/releases/tag/v10.2.1)** (Android remains 10.2.1; excluded from 10.2.2) ·
**[Website](https://abdullahhassan5147-ops.github.io/foldmark-studio/)** ·
**[Tutorial](documentation/tutorial.md)** ·
**[Try the sample demo](https://abdullahhassan5147-ops.github.io/foldmark-studio/demo.html)**

```sh
foldmark index ~/notes
foldmark goal "exam prep: loops and arrays, practice problems, no answers" --budget 8000
# → one cited, token-budgeted package, ready to paste into any AI chat
```

Foldmark 10.2 is **the invisible layer, made reliable**: a living local context layer underneath
whatever AI you already use — editor, browser, notes, terminal, phone share
sheet. You rarely open Foldmark; cited context arrives inside your tool, with
a proof receipt. Opening it shows proof, health and control, not a chore. Point it at your folders. State a goal and a token budget. It
hands back one package of the passages that actually bear on that goal — each
with a citation, a note on why it was included, and a list of what was left
out and why. Paste that package into ChatGPT, Claude, Gemini or a local
model, or hand it to an agent over MCP. Your files themselves never move.

It is not a chatbot. It is not a cloud drive. There is no account, no cloud,
and no telemetry.

**New here? Start with the [tutorial](documentation/tutorial.md)** — install,
first index, first package, every command, MCP setup, privacy, and support,
step by step.

## Three modes: Convert / Optimize / Goal

Foldmark is a universal AI input optimizer. **Convert**: file/folder →
clean cited Markdown, no question needed (drop in a 200-page PDF, get an
AI-ready version). **Optimize**: same input, smaller — deduplicated,
representation-selected, fitted to budget with a before/after receipt.
**Goal**: only the evidence for your goal, cited, within budget.
Information preservation is measured (BENCHMARKS-10.md / EVAL.md);
answer quality is proxied by evidence-in-package, not yet blind-judged
— the benchmark files state this plainly. Math extraction aims to
preserve integrals, fractions, matrices, tables and diagram captions
(calculus material is a regression case); scanned math needs OCR and
can mangle — report it.

## What is new in 10.2 — Processing Intelligence

Intent-aware processing: conversion/preservation instructions are no
longer treated as retrieval queries. If the whole corpus fits your
budget it is preserved complete in source order (conversion intent
only) — no selection omissions beyond masking/exclusions you set,
and no single-source diversity exclusions. Over budget, conversion
warns plainly that the package is selective. Diversity caps
apply only across multiple sources under budget pressure. Regression:
the calculus export that collapsed 36,565 → 3,007 tokens now preserves
complete when budget permits. Honest correction: 10.2.0 still broke
this on a real Latitude test (112/132 chunks omitted under a
"preserved complete" warning); 10.2.1 (Latest, published 2026-12-19) fixes the overhead accounting
and adds an invariant test, with the on-machine retest still pending
— see documentation/release-10.2.1.md. That same Latitude test
passed indexing (no abort, 4.3–142.8 MB peak) and idle targets
(4.9 MB RAM, 0.000% CPU). Metric: useful accurate information per
token, not tokens removed.

## What was new in 10.1 — reliability and real-world performance

The Version 10 era is about perfection through iteration. 10.1 audited the
whole codebase and fixed what real material exposed: mathematical PDF
extraction preservation on a real 42-page calculus corpus rose from 28.8%
to 99.95% of counted symbols (aggregate metrics only; categories with
no text-layer count, e.g. integrals, are excluded from both sides —
see BENCHMARKS-10.1.md), with replacement-character garbage eliminated
on that corpus. Protected content (equations, numbers, tables, code,
negations) survives optimization, every package carries a reproducible
preservation report, Goal Mode fuses keyword/semantic/structural retrieval
with prerequisite expansion and explicit insufficient-evidence states, and
the UI is four controls: goal, files, AI, optimize. Tests at 10.1: 67/67 (60 core + 7 embed). See
AUDIT-10.1.md, BENCHMARKS-10.1.md and EVAL-10.1.md — failures published.

## What is new in 10.0 — the bound ledger

10.0 is a platform leap, built around one idea: your files are a ledger, and
every package comes with its receipt first.

- **Multilingual dense retrieval, honestly sized.** A second optional pack:
  paraphrase-multilingual-MiniLM-L12-v2 (Apache-2.0) with its 250k-token
  vocabulary pruned to Latin + Arabic-Urdu scripts (50,416 rows kept),
  int8-quantized to **42.5 MB**, pinned SHA-256
  `507a1ddd…d33`. Urdu script, Roman Urdu and English share one meaning
  space (measured English↔Urdu same-meaning cosine 0.603 on 2026-12-19).
  New SentencePiece unigram tokenizer beside WordPiece; per-model embedding
  stores. Scripts outside Latin/Arabic degrade to `<unk>` — stated.
- **Packs, not tiers.** Core (included, offline) plus two optional packs as
  a ruled ledger list everywhere. No tier picker, no pricing-card theatre.
- **Shared vaults.** Export the index as one `.fmvault` bundle for a class
  or team: passphrase-encrypted (PBKDF2 + ChaCha20 + HMAC-SHA256) or
  integrity-signed only and labelled not private; viewer/editor/admin
  role labels (advisory policy recorded in the manifest, not enforced
  access control and not DRM); expiry; injection labels; source paths hashed.
- **Private support queue.** Complaints can be queued locally — redacted,
  deduplicated, triaged, exportable as a bundle — with nothing transmitted.
  The hosted-endpoint decision is documented, not silently deployed.
- **Images & diagrams.** `foldmark image` gives per-model vision-token
  estimates with formulas and resize options; SVG/Mermaid/DOT/PlantUML are
  indexed by labels and edges; PNG/JPEG embedded metadata is extracted.
- **Eval 302/302** (54 new hand-written questions incl. Urdu/Roman Urdu;
  the set is self-authored — 200 generated + 102 hand-written by us, not
  independent labelling; see EVAL.md). Budget proxy (10.0 measurement): 97/100
  answered at 500 tokens, 100/100 at 2000, citations 100% verified.
- **Bound-ledger redesign** of app/website/demo: warm paper/ink/rust/ochre,
  clothbound green, first screen is work, proof receipt before package,
  Urdu RTL chrome for key strings (detailed copy stays English; the
  mobile/Android UI is English-only for now). MCP grew to 12 tools; VS Code/Obsidian/browser
  doors gained vault/pack/support commands.
- Playtest fixes: diagrams index, weak filler omitted, tiny budgets warn
  instead of silently growing, footer version correct.

## What was new in 9.1

- **MiniLM pack is real** (called the "smart pack" in 9.1). A dependency-free MiniLM BERT runtime is
  bundled; the optional 23.3 MB `foldmark-minilm-l6-v2.fmpack`
  (Apache-2.0, pinned SHA-256) installs with
  `foldmark pack install <file>` and adds dense neural retrieval to
  Goal/Search, fully offline. Without it, Core retrieval is unchanged.
- **Eval 248/248.** The sole 9.0 failure (`waqt ki qadar`) is fixed;
  48 hand-written realistic questions added (248 total).
- **OCR + images.** Local tesseract OCR auto-runs when installed
  (eng+urd), scanned PDFs fall back to pdftoppm+tesseract, and images
  report an estimated vision-token cost with downscale advice.
- SignPath code-signing policy published (application needs the
  maintainer); Android release-signing readiness documented.

## What was new in 9.0

- **Proof Mode receipts.** Every package can show tokens used, tokens
  saved vs dumping the whole folder, secrets masked (count only), the
  engine used, and the model token profile + safety margin. Figures an
  engine build does not report are labelled missing — never invented.
- **Token accuracy, measured.** Model-family token profiles
  (gpt-o200k/gpt-cl100k exact; claude/gemini/llama/generic estimators)
  with a hard-budget safety margin withheld from your ceiling
  (0% exact GPT, 10–15% estimators), so estimator error eats
  the margin, not your budget. Measured per-profile error rates are
  published in `BENCHMARKS-9.md` / `EVAL.md` — measured 2026-12-19; see EVAL.md
  until the coordinator fills them from dated measurement runs; method
  and coverage matrix in
  [documentation/token-accuracy.md](documentation/token-accuracy.md).
- **Packs, not tiers (9.0 wording retired in 10.0).** Core is included,
  complete and fully offline; optional packs are separate downloads,
  **not bundled**, never silent, and Core never depends on them.
- **Many doors, one engine.** VS Code extension improved (selection/
  folder/goal commands, walkthrough, status-bar receipt, MCP config),
  browser extension (preview, explicit approval, insert or clipboard;
  minimal permissions, no login scraping), Obsidian plugin, updated bookmarklet,
  Android share-sheet target + quick-goal widget. Alpha doors
  are install-from-source, stated plainly. See
  [integrations/](integrations/README.md).
- **First package in under a minute:** pick a folder (or
  the sample), state one goal, get a cited package with a receipt.
  No account, ever.
- **Accessibility + Urdu RTL:** skip links, visible focus, labels,
  reduced-motion support, contrast-checked palette, and an Urdu
  (proper RTL) toggle for key strings; English is the default and
  detailed copy is still English, labelled as such.
- **Packaging budget gate** in the release workflow: Core size budgets,
  zero-permission APK check, no model pack bundled into Core.

Everything from 8.0 remains: ~2.6x faster cold index than 7.0, hybrid
retrieval (BM25 + concept vectors, typo-tolerant; golden set 25/25 on a
small corpus — caveats in benchmarks), real sample demo, living
incremental index, rich extraction, delta sessions, secret/PII masking,
`.foldmarkignore`, audit log, Android zero permissions, support built in.
Earlier indexes migrate read-only; your existing installation is never
modified in place.

## Install

### Windows installer

Download **`Foldmark-Studio-10.2.2-Setup.exe`** from the
[v10.2.2 release page](https://github.com/abdullahhassan5147-ops/foldmark-studio/releases/tag/v10.2.2) (prerelease until exact-asset smoke; 10.2.1 remains Latest until promotion)
and run it. If the installer is unsigned, Windows SmartScreen may show
"Windows protected your PC" — that means the publisher is not yet
recognised, not that the file is known to be harmful. From the official
release page, **More info → Run anyway** proceeds; building from source
below avoids the question entirely.

### Build from source (Windows, Linux, macOS)

You need Rust (stable). Zero external crates, so nothing is fetched:

```sh
git clone https://github.com/abdullahhassan5147-ops/foldmark-studio.git
cd foldmark-studio
cargo build --release
./target/release/foldmark index ~/notes
./target/release/foldmark goal "explain the token budget design" --budget 8000
./target/release/foldmark serve          # UI at http://127.0.0.1:8765
```

On Windows, after extracting the source zip:

```bat
cargo build --release
target\release\foldmark.exe index D:\Notes
target\release\foldmark.exe serve
```

Then open <http://127.0.0.1:8765>. The binary is a single file (~4.2 MB in 10.2.1, exact BPE tables included; exact size varies by platform/build)
with the UI embedded; copy it onto your `PATH` to type just `foldmark`.

### Android

Download **`foldmark-studio-10.2.1.apk`** from the
[v10.2.1 release page](https://github.com/abdullahhassan5147-ops/foldmark-studio/releases/tag/v10.2.1) (Latest)
(Android 8.0 / API 26 or newer), open it on the phone, allow the sideload
prompt, and install. Tap **Choose files**, state a goal, and copy or share
the package into any AI app. Everything runs on the phone. The APK is
debug-signed for sideloading; it is not on the Play Store. To build it
yourself:

```sh
rustup target add wasm32-unknown-unknown
./android/build-apk.sh
```

Details and honest limits: [documentation/android.md](documentation/android.md).

## Quick start

```sh
foldmark index ~/notes                                   # once; incremental after that
foldmark goal "what did we decide about pricing?" --budget 8000
foldmark search "pricing decision"                       # ranked hits, with reasons
foldmark serve                                           # app at http://127.0.0.1:8765
```

Paste the goal package — header, evidence, citations and all — into any AI
chat. The instruction line at the top tells the model to answer only from
the evidence, cite inline, and admit gaps instead of guessing. The full
walkthrough, with real output, is the
[tutorial](documentation/tutorial.md).

For AI agents over MCP, point your MCP client at the binary (use the full
path if `foldmark` is not on its `PATH`):

```json
{
  "mcpServers": {
    "foldmark": { "command": "foldmark", "args": ["mcp"] }
  }
}
```

## Commands

| Command | What it does |
|---|---|
| `foldmark index <folder-or-file>` | Index, incrementally; unchanged files are reused. |
| `foldmark goal "<goal>" [options]` | Cited evidence package within a token budget. Options: `--budget N` (default 8000), `--model NAME`, `--session ID`, `--new-session`, `--pin CHUNK_ID`, `--exclude CHUNK_ID`, `--out FILE`, `--json`. |
| `foldmark search "<query>"` | Ranked search with citations and match reasons. |
| `foldmark status` | Documents, chunks, tokens, roots, sessions, audit count. |
| `foldmark serve [--port 8765] [--root FOLDER]` | Local daemon + app UI at <http://127.0.0.1:8765>. Binds 127.0.0.1 only. |
| `foldmark mcp` | MCP server over stdio for AI agents (12 tools, protocol 2024-11-05). |
| `foldmark convert <file>` | Faithful Markdown extraction, protected content intact. |
| `foldmark optimize <file>` | Smaller representation, measured preservation report. |
| `foldmark tokens <file>` | Token count (exact BPE for GPT profiles). |
| `foldmark doctor` | Health checks: index integrity, masking, migration. |
| `foldmark pack status\|install\|test` | Optional neural packs, pinned-hash verified. |
| `foldmark vault export\|inspect\|import` | Shared vault bundles with roles and expiry. |
| `foldmark support add\|list\|export` | Local private support queue; nothing sent. |
| `foldmark image <file>` | Vision-token estimates and resize plan. |
| `foldmark bench <folder>` | Honest speed numbers on your own corpus. |
| `foldmark eval <folder> <queries.tsv>` | Golden-question retrieval check; exits non-zero on failure. |
| `foldmark audit [--limit N]` | What context was given to which tool, with hashes. |
| `foldmark sessions` | Agent sessions and delta state. |
| `foldmark version` | Prints `foldmark 10.2.2` (`--version`, `-V` also work). |
| `foldmark help` | The full command list (`--help`, `-h` also work). Note: there is no per-command help — `foldmark goal --help` treats `--help` as the goal. |

Reference: [documentation/cli.md](documentation/cli.md) ·
[documentation/mcp.md](documentation/mcp.md) ·
[documentation/api.md](documentation/api.md)

Data lives in Foldmark's local data directory (override with
`FOLDMARK_HOME`; `foldmark status` shows where). Indexes from earlier
versions are migrated read-only on first run; earlier installations are
never modified. Put patterns in
`.foldmarkignore` inside a folder and matching files are never indexed.

## Benchmarks, briefly

Same corpus as the 6.0 numbers (78 files, 651 chunks, ~163k tokens), same
machine, release build, three runs. Full method and trade-offs:
[documentation/benchmarks.md](documentation/benchmarks.md).

| Measure | 6.0 (recorded) | 7.0 | Verdict |
|---|---|---|---|
| Cold index | 436–628 ms | 58–106 ms | **~5–8× faster** |
| Re-index unchanged | full re-index | 13–54 ms, 0 reprocessed | new, incremental |
| Search | 0.005–0.093 ms/query | 0.198–0.252 ms/query | slower (hybrid + reasons vs BM25-only) |
| Goal package (8k) | ~1–2 ms | 1.22–1.64 ms | comparable |
| Binary | ~740 KB | 997 KB | larger (more extraction/UI) |
| Android APK | — | ~180 KB, zero permissions | new |

Historical table above is the 7.0 record. Current tree (10.2.2 narrowed hardening, prerelease until exact-asset
smoke; 10.2.1 remains Latest until promotion): 164 `#[test]` functions (149 core + 8 embed + 7 binary;
WASM not unit-tested) — count is static, pass status is CI's word,
not this line's; built-in eval
302/302 (`foldmark eval`) on our self-authored question set (not
independent labelling — caveat and method in EVAL.md); see
BENCHMARKS-10.1.md / EVAL-10.1.md.

### 9.0 benchmark coverage

Expanded coverage is a 9.0 sign-off requirement: student, code, document,
mixed Urdu/English and adversarial corpora × recall@budget, citation
precision, token savings, **token-estimate error per model profile**,
latency and masking safety, subsets reported separately. Figures land in
`BENCHMARKS-9.md` / `EVAL.md` (coordinator-filled from dated runs on
frozen hashed corpora; measured in EVAL.md, failures listed).
Matrix + methodology: [documentation/token-accuracy.md](documentation/token-accuracy.md)
and [documentation/benchmarks.md](documentation/benchmarks.md).

## Foldmark vs Repomix / Gitingest

Repomix/Gitingest pack a whole repo into one file — simpler, and better
when the model truly needs everything. Foldmark answers one goal within
one token budget: ranked cited passages, omitted-with-reasons, delta
sessions, masking, receipts, local/offline including Android. If your
folder fits the budget whole, dump it; if it does not — most days —
selection with proof beats volume.

## Support and complaints

Support is the number one priority. Complaints are checked regularly
(aim: every few hours — a best-effort aim, not a guaranteed response
time), verified, and genuine problems fixed as soon as possible. Use the *Complaints & support* section in the app,
Android app or website, or go straight to
[GitHub Issues](https://github.com/abdullahhassan5147-ops/foldmark-studio/issues/new?template=complaint.yml).
No GitHub account? The form's **Copy instead** button gives you the text
to send another way.

**Please read:** GitHub issues are **public** — anyone can read them. Do
not include passwords, private documents, or personal details. Full guide:
[SUPPORT.md](SUPPORT.md).

## Documentation

| Topic | File |
|---|---|
| **Tutorial (start here)** | [documentation/tutorial.md](documentation/tutorial.md) |
| CLI reference | [documentation/cli.md](documentation/cli.md) |
| MCP reference | [documentation/mcp.md](documentation/mcp.md) |
| Local HTTP API | [documentation/api.md](documentation/api.md) |
| Architecture | [documentation/architecture.md](documentation/architecture.md) |
| Privacy and trust model | [documentation/privacy.md](documentation/privacy.md) |
| Android app | [documentation/android.md](documentation/android.md) |
| Complaints architecture | [documentation/complaints.md](documentation/complaints.md) |
| Benchmarks | [documentation/benchmarks.md](documentation/benchmarks.md) |
| Token accuracy & profiles | [documentation/token-accuracy.md](documentation/token-accuracy.md) |
| Integrations (many doors) | [integrations/README.md](integrations/README.md) |
| Design notes and colour theory | [documentation/design-notes.md](documentation/design-notes.md) |
| Changelog and migration from 6.0 | [documentation/changelog.md](documentation/changelog.md) |
| Support | [SUPPORT.md](SUPPORT.md) |

## Honest limits

- GPT-profile token counts are exact (embedded cl100k/o200k BPE);
  other profiles are calibrated estimators, labelled as such. Model profiles withhold a
  safety margin automatically, and measured error rates are published
  (measured: exact GPT BPE; estimator MAPE 2.1–3.3% held-out) — but no estimator
  can promise an exact vendor tokenizer count.
- Core's "semantic" signal is an offline hashed concept vector with synonym
  and trigram features — not a neural embedding model. Neural embeddings
  are the optional MiniLM / multilingual packs, not bundled. It is fast and
  private; it is not magic. Ranking needs some shared vocabulary with your
  goal; pinning exists for exactly that case.
- Scanned PDFs with no text layer need the local OCR path. The Windows
  installer bundles a hash-verified tesseract eng+urd pack (default-on
  component; also a separate `foldmark-ocr-eng-urd-windows-x64.zip`
  release asset) — see `documentation/ocr-pack.md`. Elsewhere tesseract
  is auto-detected when installed; `FOLDMARK_OCR=0` disables, desktop only.
  Scanned-PDF OCR additionally needs poppler `pdftoppm` on PATH.
- The watcher is adaptive metadata polling with incremental re-indexing,
  not native OS filesystem events. In practice changes land in about a
  second; we say so plainly rather than claim otherwise.
- Files with under ~30 characters of extractable text are skipped as too
  small to cite.
- Masking is best-effort and pattern-based, not a guarantee. It covers
  content, titles, paths, source names, citations and JSON/receipt
  surfaces for known shapes: `key=value`/`key: value` (including
  explicit `credential`/`session_id`/`cookie`/`session`/`auth`
  assignments) and filename separators (space/dash/underscore),
  `Bearer`/`Basic` scheme values including newline-split, known token
  prefixes, PEM blocks, common PII, and encoded/markup-split/
  split-secret variants of those shapes within bounded spans. It does
  not catch everything: homoglyph keywords, bare encoded secrets with
  no keyword or known prefix, short all-letter values after a space,
  a 5th chained pure-alpha split fragment, pure-lowercase base64 after
  `Basic`, or novel token formats can pass.
  Read a package before pasting it anywhere, and remember a cloud
  chat's terms apply to what you paste.
- The Android APK is debug-signed for sideloading, not a Play Store
  release, and its index is in-memory per session. There is no iOS app.
- GitHub-issue complaints are public; every form says so before the send
  button. The local private support queue (`foldmark support`) transmits
  nothing; a hosted private endpoint is designed, not deployed.

## Licence

MIT. See [LICENSE](LICENSE).


## Code signing policy

Windows binaries are currently unsigned; SmartScreen may warn because
the publisher is not yet recognised. Verify downloads against
`SHA256SUMS.txt` in each release. Code signing is being arranged
through the SignPath Foundation free programme for open-source
projects. Once approved: *Free code signing provided by SignPath.io,
certificate by SignPath Foundation.*

Team roles: Author — Abdullah Hassan (maintainer); Reviewer/Approver —
Abdullah Hassan. Privacy: this program will not transfer any
information to other networked systems unless specifically requested
by the user or the person installing or operating it. There is no
telemetry; the daemon binds 127.0.0.1 only.
