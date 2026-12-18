# Foldmark Studio 6.0

**Verifiable, private, offline, token-budgeted evidence for AI — as a Rust core, a background daemon, an MCP server, a CLI, and a thin beautiful UI.**

Foldmark indexes your local documents (notes, PDFs, DOCX, code, HTML, email, tables) and answers one question extremely well:

> *"Give me the evidence for this goal, in N tokens, with citations — and tell me what you left out."*

Nothing leaves your machine. No accounts, no cloud, no telemetry. One binary, ~740 KB, zero runtime dependencies.

## Why 6.0 exists

Foldmark 5.0 was a powerful single-file HTML app, but its workflow — manually building context packages and pasting them into a chat — is exactly what AI agents are eliminating. 6.0 subtracts the feature sprawl and becomes **agent-native**:

- A **Rust core library** does extraction, chunking, BM25 indexing and goal retrieval.
- A **daemon** watches your folders, keeps the index fresh, and serves the human UI.
- An **MCP server** lets AI agents (Claude, ChatGPT, any MCP client) query your documents directly.
- A **CLI** does everything from the terminal.
- A **thin UI** (Google Docs calm × dark studio command bar) for humans who want to see and steer the evidence.

5.0 still works and is untouched; 6.0 prototypes alongside it.

## Quick start

### Windows

Download `foldmark.exe`, put it somewhere on your PATH (or just run it from its folder), then:

```bat
foldmark.exe index D:\Notes
foldmark.exe goal "Explain TCP congestion control" --budget 8000
foldmark.exe serve
```

Then open <http://127.0.0.1:8765> in your browser.

### Linux / macOS

```sh
./foldmark index ~/notes
./foldmark goal "Explain TCP congestion control" --budget 8000
./foldmark serve          # UI at http://127.0.0.1:8765
```

### Build from source

Requires a stable Rust toolchain (no other dependencies — the crate tree has **zero external crates**):

```sh
cargo build --release
./target/release/foldmark --help
cargo test --release
```

Cross-compile the Windows binary from Linux:

```sh
rustup target add x86_64-pc-windows-gnu   # plus a MinGW-w64 toolchain
cargo build --release --target x86_64-pc-windows-gnu
```

## The CLI, command by command

### `foldmark index <folder-or-file>`

Recursively indexes a folder (or one file). Supported: `.txt .md .rst .adoc .pdf .docx .html .csv .tsv .json .jsonl .eml .mbox` and source code (`.rs .py .js .ts .c .cpp .java .go .rb .php .sh .toml .yaml .sql .css .xml …`). Skips `.git`, `node_modules`, `target`, virtualenvs and other noise directories, files over 64 MB, and empty files. Re-indexing the same path replaces its old documents. The index persists in `~/.foldmark6/index.json` (override with the `FOLDMARK_HOME` environment variable).

```sh
foldmark index D:\University\Semester5
# Indexed 214 files (9 skipped) — 214 documents, 3912 chunks, ~612340 tokens in 1830 ms
```

PDF text extraction inflates FlateDecode streams and reads text-showing operators — good for born-digital PDFs; scanned PDFs need OCR (not in 6.0 yet) and are reported as skipped. DOCX is read from `word/document.xml`. Obvious secrets (API keys, `password = …`, bearer tokens, `sk-…`, `AKIA…`, private-key markers) are masked **before** anything is stored or shown.

### `foldmark goal "<goal>" [--budget N] [--model NAME] [--out FILE]`

The heart of Foldmark. Ranks every chunk against your goal (BM25 with heading/title boosting and a phrase bonus), then greedily fits the best evidence into the token budget with:

- a **citation** on every chunk — `[Title · Heading · line N]`
- **near-duplicate removal** and a per-source diversity cap
- an **omitted-material review**: relevant chunks that didn't fit, each with the reason (over budget / duplicate / diversity cap / excluded)
- a hard guarantee that the rendered package's estimated size fits the budget

Output is a Markdown evidence package you can paste into any AI chat, or save with `--out`. `--budget` defaults to 8000, `--model` to `claude-sonnet` (the name is recorded in the package; token counts are honest estimates, ~4 chars/token adjusted for words and symbols — they are labelled as estimates everywhere).

```sh
foldmark goal "Prepare me for the database normalization viva" --budget 6000 --out viva.md
```

### `foldmark search "<query>" [--limit N]`

Raw ranked search over the index — score, source, heading and a snippet per hit, with query latency printed. Default limit 10.

### `foldmark status`

Documents, chunks, indexed tokens and watched roots.

### `foldmark serve [--port 8765] [--root FOLDER]`

Starts the daemon: HTTP API + human UI on `127.0.0.1` only (never exposed to the network). `--root` indexes a folder at startup. The daemon polls watched roots every 5 seconds and re-indexes automatically when files change. `Ctrl+C` stops it.

### `foldmark mcp`

Runs the MCP server over stdio (see below). This is what you point an AI agent at.

### `foldmark bench <folder>`

Indexes a folder in memory and prints honest numbers: index time, per-query search latency, goal latency, binary size.

### `foldmark version` / `foldmark --help`

## MCP server (for AI agents)

Foldmark speaks the Model Context Protocol over stdio JSON-RPC (`initialize`, `ping`, `tools/list`, `tools/call`). Configure any MCP client to launch:

```json
{
  "mcpServers": {
    "foldmark": {
      "command": "foldmark",
      "args": ["mcp"]
    }
  }
}
```

Tools exposed:

| Tool | Arguments | Returns |
|---|---|---|
| `foldmark_goal` | `goal` (required), `budget_tokens`, `model` | Cited evidence package + omitted review, fitted to the budget |
| `foldmark_search` | `query` (required), `limit` | Ranked hits with citations and snippets (JSON) |
| `foldmark_status` | — | Documents/chunks/tokens/roots (JSON) |
| `foldmark_index` | `path` (required) | Indexes a folder/file, reports counts |

An agent can now ask your own documents for evidence mid-task instead of you copy-pasting context packages by hand.

## Human UI

`foldmark serve`, then <http://127.0.0.1:8765>. Design: Google-Docs calm (quiet paper sheet, toolbar, one blue reserved for interactive elements, progressive disclosure) crossed with a dark studio (Ctrl+K command palette, live agent/MCP status, dark variant).

- **Library panel** — indexed documents, add-folder + index, chunk search with pin-from-search.
- **Goal composer** — title-like goal input, model selector with context sizes, budget slider + meter (used/budget, % of model context).
- **Evidence cards** — citation, score bar, token count, expandable text, **pin** / **exclude** (re-runs the goal instantly).
- **Omitted panel** — everything left out, why, with one-click include.
- **Package preview** — the exact Markdown, copy or download.
- **Keyboard** — `Ctrl+K` palette, `Ctrl+Enter` build, `Ctrl+E` export, `1`/`2` tabs, `/` search, `?` shortcuts.
- Light/dark themes, persisted preferences, offline banner with recovery if the daemon stops.

Every control is wired to the real backend; there are no fake buttons.

## HTTP API

The daemon's API (all JSON, localhost only):

| Route | Body / params | Returns |
|---|---|---|
| `GET /api/status` | — | version, documents, chunks, tokens, roots, MCP tools, uptime |
| `GET /api/documents` | — | document list with kind/size/chunks/tokens |
| `GET /api/search?q=&limit=` | query | ranked hits |
| `POST /api/index` | `{path}` | indexed/skipped/documents/chunks/ms |
| `POST /api/goal` | `{goal, budget_tokens, model, pinned[], excluded[]}` | evidence, omitted, package_markdown, warnings |
| `POST /api/export` | same as goal | `{filename, markdown}` |

## Architecture

```
crates/
  foldmark-core/   extraction · chunking · secret masking · BM25 index
                   goal retrieval · token budgeting · citations · omitted review
                   (own JSON + DEFLATE implementations — zero dependencies)
  foldmark/        one binary: CLI + daemon (HTTP/UI/watcher) + MCP stdio server
ui/index.html      single-file UI, embedded into the binary at compile time
sample-corpus/     small demo corpus (Markdown notes)
```

Data flow: files → extraction → heading-aware chunks (~1100 chars, line numbers kept) → inverted index → BM25 ranking → budget fitting with dedupe/diversity/omitted accounting → cited Markdown package.

Design choices, honestly:

- **Zero external crates.** JSON, DEFLATE (for PDF/DOCX), HTTP and MCP are implemented in-tree. Builds offline, tiny binary, no supply-chain surface. The trade-off is fewer formats than 5.0 (no OCR, no spreadsheets, no images yet).
- **Token counts are estimates**, labelled as such. A real tokenizer per model is future work.
- **Index is a single JSON file** in `~/.foldmark6`. Simple and inspectable; a binary format can come when corpora get huge.
- **Polling watcher** (5 s) instead of OS file events — portable and good enough; native events are future work.

## Performance (measured, not promised)

On the build VM (4 cores), indexing the Foldmark 5.0 source tree (79 files, 779 chunks, ~210k tokens): **~0.45 s**. Search: **0.005–0.09 ms/query**. Goal package (8000-token budget): **~1–2 ms**. Binary: **~740 KB** Linux, **~710 KB** Windows. Peak memory for a goal run: **~25 MB**. Reproduce with `foldmark bench <folder>`. Target hardware is a Dell Latitude 7480 (i7-6600U, 8 GB) — this is comfortably inside it.

## Privacy & security

- Binds `127.0.0.1` only. No network calls, no telemetry, no accounts.
- Secrets are masked at index time, before storage.
- The index lives in your home directory; delete `~/.foldmark6` to erase everything.
- Evidence packages state they were generated locally.

## Status & limits (honest)

6.0 is a working prototype that runs end-to-end (CLI, daemon, UI, MCP all verified), built alongside 5.0. Known limits: no OCR/scanned-PDF support, no spreadsheet/image extraction, token estimates not exact tokenizers, polling watcher, single-user, unsigned binaries. The 5.0 feature set (visual packs, encrypted library, writer, conversations) was deliberately subtracted; what returns will return because it earns its place.

## Licence

MIT for the 6.0 code in this repository. Note: Foldmark 5.0 bundled third-party components with their own licensing/provenance questions that blocked its public release; 6.0's zero-dependency rewrite avoids bundling those components, but a full provenance review is still recommended before wide distribution.
