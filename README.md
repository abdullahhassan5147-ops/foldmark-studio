# Foldmark Studio 7.0

[![Release](https://img.shields.io/github/v/release/abdullahhassan5147-ops/foldmark-studio)](https://github.com/abdullahhassan5147-ops/foldmark-studio/releases/tag/v7.0.0)
[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](LICENSE)
[![Release build](https://github.com/abdullahhassan5147-ops/foldmark-studio/actions/workflows/release.yml/badge.svg)](https://github.com/abdullahhassan5147-ops/foldmark-studio/actions/workflows/release.yml)

**Your files, ready for any AI, in seconds, without leaving your computer.**

**[⬇ Download for Windows](https://github.com/abdullahhassan5147-ops/foldmark-studio/releases/tag/v7.0.0)** ·
**[⬇ Android APK](https://github.com/abdullahhassan5147-ops/foldmark-studio/releases/tag/v7.0.0)** ·
**[Website](https://abdullahhassan5147-ops.github.io/foldmark-studio/)** ·
**[Tutorial](documentation/tutorial.md)**

```sh
foldmark index ~/notes
foldmark goal "exam prep: loops and arrays, practice problems, no answers" --budget 8000
# → one cited, token-budgeted package, ready to paste into any AI chat
```

Foldmark is a living local context layer that sits underneath whatever AI you
already use. Point it at your folders. State a goal and a token budget. It
hands back one package of the passages that actually bear on that goal — each
with a citation, a note on why it was included, and a list of what was left
out and why. Paste that package into ChatGPT, Claude, Gemini or a local
model, or hand it to an agent over MCP. Your files themselves never move.

It is not a chatbot. It is not a cloud drive. There is no account, no cloud,
and no telemetry.

**New here? Start with the [tutorial](documentation/tutorial.md)** — install,
first index, first package, every command, MCP setup, privacy, and support,
step by step.

## What is new in 7.0

- **Faster.** Cold indexing is several times faster than 6.0 on the same
  corpus, re-indexing unchanged folders reuses the existing index, and goal
  packages are prepared in about a millisecond. See
  [documentation/benchmarks.md](documentation/benchmarks.md) for honest
  numbers and method, including where 7.0 is slower.
- **Living index.** The daemon watches your folders with an adaptive
  metadata scan (500 ms) and re-indexes only what changed, usually within a
  second of saving a file. Git branch and recent commits are read from
  `.git` directly, without invoking Git.
- **Richer extraction.** Text, Markdown, code (with function/class symbol
  headings), HTML, email, PDF text, DOCX/ODT, XLSX/ODS spreadsheets,
  PPTX/ODP slides, EPUB, CSV/TSV and structured data, plus image metadata.
  Optional local OCR through Tesseract when `FOLDMARK_OCR=1` is set — never
  an upload.
- **Intelligent retrieval.** BM25 over an inverted index, light stemming,
  identifier splitting (`snake_case`, `camelCase`), synonym/concept
  expansion, a 128-dimension hashed concept vector, phrase bonus, freshness
  and source-quality nudges, pinned sources, MMR diversification,
  near-duplicate removal, and a hard token budget that is never exceeded.
  Every hit explains itself: *why included*, and what was omitted.
- **Stateful sessions.** Agents can open a session and receive *delta*
  packages — only material not already sent — through MCP, the CLI or the
  local API.
- **Trust.** Local-first, secret and PII masking before anything is
  packaged, per-folder `.foldmarkignore` privacy rules, an audit log of
  what context was given to which tool, and a SHA-256 manifest on every
  package so it is reproducible and checkable.
- **Android app.** The same Rust core compiled to WebAssembly inside a
  roughly 180 KB APK with *no internet permission*. Built for low-end
  phones; see [documentation/android.md](documentation/android.md).
- **Complaints and support.** A complaints section in the app, the Android
  app and the website, routed to GitHub Issues and mirrored to the
  maintainer's laptop. Support is the first priority — see
  [SUPPORT.md](SUPPORT.md).

## Install

### Windows installer

Download **`Foldmark-Studio-7.0.0-Setup.exe`** from the
[7.0.0 release](https://github.com/abdullahhassan5147-ops/foldmark-studio/releases)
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

Then open <http://127.0.0.1:8765>. The binary is a single file under 1 MB
with the UI embedded; copy it onto your `PATH` to type just `foldmark`.

### Android

Download **`foldmark-studio-7.0.0.apk`** from the
[releases page](https://github.com/abdullahhassan5147-ops/foldmark-studio/releases)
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
| `foldmark mcp` | MCP server over stdio for AI agents (5 tools, protocol 2024-11-05). |
| `foldmark bench <folder>` | Honest speed numbers on your own corpus. |
| `foldmark eval <folder> <queries.tsv>` | Golden-question retrieval check; exits non-zero on failure. |
| `foldmark audit [--limit N]` | What context was given to which tool, with hashes. |
| `foldmark sessions` | Agent sessions and delta state. |
| `foldmark version` | Prints `foldmark 7.0.0` (`--version`, `-V` also work). |
| `foldmark help` | The full command list (`--help`, `-h` also work). Note: there is no per-command help — `foldmark goal --help` treats `--help` as the goal. |

Reference: [documentation/cli.md](documentation/cli.md) ·
[documentation/mcp.md](documentation/mcp.md) ·
[documentation/api.md](documentation/api.md)

Data lives in `~/.foldmark7` (`%USERPROFILE%\.foldmark7` on Windows;
override with `FOLDMARK_HOME`). A 6.0 index in `~/.foldmark6` is migrated
read-only on first run; 6.0 itself is never modified. Put patterns in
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

Tests: `cargo test --release` 17/17; golden questions
(`foldmark eval sample-corpus documentation/queries.tsv`) 4/4.

## Support and complaints

Support is the number one priority. Complaints are checked every few
hours, verified, genuine problems fixed as soon as possible, and every
complaint answered. Use the *Complaints & support* section in the app,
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
| Benchmarks vs 6.0 | [documentation/benchmarks.md](documentation/benchmarks.md) |
| Design notes and colour theory | [documentation/design-notes.md](documentation/design-notes.md) |
| Changelog and migration from 6.0 | [documentation/changelog.md](documentation/changelog.md) |
| Support | [SUPPORT.md](SUPPORT.md) |

## Honest limits

- Token counts are estimates, and are labelled as such everywhere. Leave a
  small margin for tight context windows.
- The "semantic" signal is an offline hashed concept vector with synonym
  and trigram features — not a neural embedding model. It is fast and
  private; it is not magic. Ranking needs some shared vocabulary with your
  goal; pinning exists for exactly that case.
- Scanned PDFs with no text layer need the optional local OCR path
  (`FOLDMARK_OCR=1`, desktop only).
- The watcher is adaptive metadata polling with incremental re-indexing,
  not native OS filesystem events. In practice changes land in about a
  second; we say so plainly rather than claim otherwise.
- Files with under ~30 characters of extractable text are skipped as too
  small to cite.
- Masking is pattern-based, not a guarantee. Read a package before pasting
  it anywhere, and remember a cloud chat's terms apply to what you paste.
- The Android APK is debug-signed for sideloading, not a Play Store
  release, and its index is in-memory per session. There is no iOS app.
- Complaints are public on GitHub until a private route exists; every
  form says so before the send button.

## Licence

MIT. See [LICENSE](LICENSE).
