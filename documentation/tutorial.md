# Foldmark Studio 10.2 — Tutorial

Your files, ready for any AI, in seconds, without leaving your computer.

This tutorial takes you from nothing installed to a cited evidence package
pasted into an AI chat, then through every command, agent access over MCP,
sessions, privacy controls, and support. Every command and flag shown here
checked against the 10.2.0 binary; command output below shows 10.2.0.
Downloads point at 10.2.1, the Latest release, published 2026-12-19
([v10.2.1](https://github.com/abdullahhassan5147-ops/foldmark-studio/releases/tag/v10.2.1)).
10.2.1 is the convert-completeness fix (also: a nonexistent index path
is now a loud error, and `--out` with `--json` writes the file);
behaviour changes are listed in
release-10.2.1.md, and its version strings print 10.2.1. Where the binary behaves in a
way that might surprise you, the tutorial says so plainly.

**Contents**

1. [What Foldmark does, in one paragraph](#1-what-foldmark-does-in-one-paragraph)
2. [Install](#2-install)
3. [First index](#3-first-index)
4. [Your first goal package](#4-your-first-goal-package)
5. [Using a package with an AI chat](#5-using-a-package-with-an-ai-chat)
6. [The app in your browser](#6-the-app-in-your-browser)
7. [Command walkthrough](#7-command-walkthrough)
8. [MCP: giving an agent access](#8-mcp-giving-an-agent-access)
9. [Sessions and delta packages](#9-sessions-and-delta-packages)
10. [Privacy, masking, audit, and `.foldmarkignore`](#10-privacy-masking-audit-and-foldmarkignore)
11. [Android](#11-android)
12. [Complaints and support](#12-complaints-and-support)
13. [FAQ and troubleshooting](#13-faq-and-troubleshooting)

---

## 1. What Foldmark does, in one paragraph

AI chats are only as good as what you put in front of them. Pasting whole
documents burns the context window; uploading files to someone else's server
gives up privacy; guessing which paragraphs matter is guesswork. Foldmark is
the librarian in between: it keeps a local index of your folders, and when
you state a **goal** and a **token budget**, it assembles one package of the
passages that actually bear on that goal — each with a citation, a note on
why it was included, and a list of what was left out and why. You paste that
package into any AI chat, or hand it to an agent over MCP. Your files
themselves never move, there is no account, no cloud, and no telemetry.

Foldmark is a **universal AI input optimizer** with three modes:
**Convert** (file/folder → clean cited Markdown, no question needed —
drop in a 200-page PDF and get an AI-ready version), **Optimize** (same
input, smaller, fitted to a token budget with a before/after receipt),
and **Goal** (only the evidence for your goal). Information preservation,
token accuracy is measured and answer quality proxied (not blind-judged)
  in BENCHMARKS-9.md /
EVAL.md — claims follow the data, not the other way round.

**Math and scientific material:** extraction aims to preserve integrals,
fractions, matrices, tables and diagram captions (calculus course
material is a named regression case). Scanned/handwritten math still
needs OCR and can mangle; if a formula comes out wrong, that is a bug —
report it via support with the file type, never the private file.

## 2. Install

Pick whichever route fits your machine. All three give you the same engine.

### Option A — Windows installer (easiest on Windows)

1. Go to the releases page:
   <https://github.com/abdullahhassan5147-ops/foldmark-studio/releases>
2. Download **`Foldmark-Studio-10.2.1-Setup.exe`** from the 10.2.1 release
   (Latest, published 2026-12-19).
3. Run it and follow the prompts. It installs the `foldmark` program and
   shortcuts for the app.

**SmartScreen note.** If the installer is not code-signed, Windows may show
a blue "Windows protected your PC" screen. That is Windows saying the
publisher is not yet recognised, not that the file is known to be harmful.
If you downloaded it from the official release page above and want to
proceed, click **More info**, then **Run anyway**. If you would rather not
trust an unsigned installer at all, build from source instead (Option B) —
that is the surest answer, and it takes one command.

### Option B — Build from source (Windows, Linux, macOS)

You need [Rust](https://rustup.rs) (stable). Foldmark has **zero external
crates**, so there is nothing to fetch from a package registry.

```sh
git clone https://github.com/abdullahhassan5147-ops/foldmark-studio.git
cd foldmark-studio
cargo build --release
```

The binary lands in `target/release/` — `foldmark` on Linux/macOS,
`foldmark.exe` on Windows. It is a single file (~4.2 MB in 10.2.1) with the app UI
embedded. Copy it somewhere on your `PATH` if you want to type just
`foldmark`; the examples below assume you have, or that you are running it
from the folder it lives in.

Check it works:

```sh
foldmark version     # prints: foldmark 10.2.0
foldmark help        # prints the full command list
```

### Option C — Android APK (sideload)

Many people have no laptop, so Foldmark ships a dedicated Android app: the same
Rust core compiled to WebAssembly inside a roughly 2.3 MB APK (10.1) with **zero
permissions** — in particular no internet permission, so it physically
cannot upload anything. It needs Android 8.0 (API 26) or newer.

1. Download **`foldmark-studio-10.2.1.apk`** (Latest, published
   2026-12-19) from the
   [releases page](https://github.com/abdullahhassan5147-ops/foldmark-studio/releases)
   onto the phone (or copy it over by cable).
2. Open the file. Android will ask whether to allow installing from this
   source — that is the normal sideload prompt; allow it for your file
   manager or browser, then tap **Install**.
3. Open **Foldmark Studio**, tap **Choose files**, state a goal, and copy or
   share the package into any AI app.

Honest limits: the APK is debug-signed for sideloading and is **not** on the
Play Store; the phone index lives in memory for the session (you pick files
per use rather than watching folders in the background); OCR is desktop-only.
There is no iOS app — that is a cost decision, stated plainly. Details:
[android.md](android.md).

## 3. First index

Point Foldmark at a folder. If you cloned the repository, it ships with a
tiny sample corpus you can practise on:

```sh
foldmark index sample-corpus
```

```text
Indexed 3 new/changed, 0 unchanged (reused), 0 skipped, 0 removed — 3 documents, 7 chunks, ~230 tokens in 6 ms
```

With your own material it is the same shape:

```sh
foldmark index ~/notes            # Linux / macOS
foldmark index D:\Notes           # Windows
foldmark index report.pdf         # a single file works too
```

What just happened:

- Foldmark walked the folder, extracted text (documents, spreadsheets,
  slides, e-books, email, code with function/class headings, CSV, HTML,
  image metadata, and more), split it into **chunks** along headings,
  counted tokens, and masked anything that looks like a secret or personal
  data *before* storing it.
- The index lives in Foldmark's local data directory (`foldmark status` shows where; override with `FOLDMARK_HOME`).
  Set the `FOLDMARK_HOME` environment variable to put it somewhere else.
- Indexing is **incremental**: run the same command again and unchanged
  files are reused, not reprocessed.

```text
Indexed 0 new/changed, 3 unchanged (reused), 0 skipped, 0 removed — 3 documents, 7 chunks, ~230 tokens in 0 ms
```

Two things worth knowing now rather than later:

- **Very small files are skipped.** A file whose extracted text is under
  about 30 characters is counted as `skipped` — there is not enough in it
  to cite. Folders like `.git`, `node_modules`, and `target` are always
  skipped, as is anything matching your [`.foldmarkignore`](#10-privacy-masking-audit-and-foldmarkignore).
- **A path that does not exist is a loud error (since 10.2.1).**
  `foldmark index` on a missing folder exits with an error instead of
  silently indexing nothing. Check the spelling and re-run.

See what you have:

```sh
foldmark status
```

```text
Foldmark 10.2.0
Documents: 3   Chunks: 7   Indexed tokens: ~230
Roots: sample-corpus
Sessions: 0   Audit entries: 0
Data: <local data directory>
```

## 4. Your first goal package

State what you need evidence for, and a token ceiling:

```sh
foldmark goal "how often should tomatoes be watered, and where should mint go?" --budget 2000
```

```markdown
# Foldmark evidence package

**Goal:** how often should tomatoes be watered, and where should mint go?
**Target model:** any · **Budget:** ~2000 tokens (estimate)

Answer the goal using ONLY the evidence below. Cite sources inline using the bracketed citations. If the evidence is insufficient, say what is missing instead of guessing.

## Evidence

### 1. [Garden Notes · Watering schedule · line 4]

Tomatoes need deep watering twice a week in summer. Basil prefers
frequent light watering and wilts quickly in dry soil. Mint spreads
aggressively, so keep it in its own pot away from the herb bed.

---
Generated locally by Foldmark Studio 10.2.0. No data left this machine.
```

Read a package like this:

- **The header** repeats your goal, the target model, and the budget.
  GPT-profile token counts are exact BPE; other profiles are calibrated
  estimates, labelled as such. The budget is a hard ceiling against the
  profile's own upper-bound count; a vendor's count on an individual
  short text can still exceed it (max observed estimator error is
  published in EVAL.md and can exceed the margin).
- **The instruction line** tells the receiving model to answer only from
  the evidence, cite inline, and admit gaps instead of guessing.
- **Evidence passages** are admitted in relevance order, each headed by a
  citation: document, section heading, and line. Pinned passages say
  `(pinned)`.
- **Omitted material**, when there is any, lists what was considered and
  set aside, with the reason — over budget, near-duplicate, below the
  relevance bar, excluded by you, or already sent in this session. This is
  your audit surface: if something important was left out, you can see it
  and pin it.
- **The footer** is the receipt: generated locally, nothing uploaded.
  Every package also carries a SHA-256 manifest (visible with `--json`
  and in the audit log), so the same index and goal reproduce the same
  package and the same hash.

Useful variations, all verified:

```sh
# Save to a file instead of printing; prints a one-line receipt
foldmark goal "monthly rent" --out package.md
# Wrote package.md (~146 of 8000 tokens, 1 chunks, sha256 3b32733605ab)

# Machine-readable: package, evidence with chunk ids, omitted, manifest
foldmark goal "monthly rent" --budget 2000 --json

# Record which model the package is for (default: any)
foldmark goal "monthly rent" --model claude --budget 4000
```

Budgets: `--budget` defaults to 8000. Smaller budgets force sharper
selection; larger ones admit more context. The budget is a ceiling, not a
target — if the honest evidence fits in 150 tokens, Foldmark sends 150.

## 5. Using a package with an AI chat

1. Make the package (previous section), in the app, or on Android.
2. Copy the whole thing, header and footer included.
3. Paste it into ChatGPT, Claude, Gemini, a local model — any chat — as
   your message. The instruction line at the top does the prompting work:
   the model answers from the evidence and cites it.
4. Follow up normally. If the answer reveals a gap, make a second package
   with a sharper goal, or pin the passage that was omitted.

One honest caveat: once you paste a package into a cloud AI chat, that
chat's privacy terms apply to what you pasted. Foldmark's job is to make
sure you paste the smallest, most relevant slice — masked, cited, and
reviewed by you first — instead of your whole hard drive.

## 6. The app in your browser

Everything the command line does, the local app does with buttons:

```sh
foldmark serve
```

```text
Foldmark 10.2.0 daemon at http://127.0.0.1:8765  (local only, Ctrl+C to stop)
```

Open <http://127.0.0.1:8765>. The daemon binds **127.0.0.1 only** — your
own machine, never the network. Options:

```sh
foldmark serve --port 9000            # a different port
foldmark serve --root ~/notes         # index this folder on startup
```

While the daemon runs, it watches your indexed folders with an adaptive
metadata scan (adaptive 2–60 s, cost-bounded, with a short debounce) and re-indexes only
what changed — in practice, within the adaptive scan interval after you save a file. It is
polling, honestly labelled as such in `status`, not native OS filesystem
events. The app also holds the audit trail and the complaints form, and
the same daemon serves a small JSON API documented in [api.md](api.md).

## 7. Command walkthrough

Core commands (run `foldmark help` for the full list incl. convert/optimize/tokens/doctor/pack/vault/support/image):

```text
foldmark index <folder-or-file>     Index (incremental; unchanged files are reused)
foldmark goal "<goal>" [options]    Cited evidence package within a token budget
foldmark search "<query>"           Ranked search with reasons
foldmark status                     Index, sessions, audit and watcher state
foldmark serve [--port 8765] [--root FOLDER]
                                    Local daemon + UI at http://127.0.0.1:8765
foldmark mcp                        MCP server over stdio (for AI agents)
foldmark bench <folder>             Honest speed numbers
foldmark eval <folder> <queries>    Golden-question retrieval check
foldmark audit [--limit N]          What context was given to which tool
foldmark sessions                   Agent sessions and delta state
foldmark version
```

### `foldmark index <folder-or-file>`

Covered in [section 3](#3-first-index). Incremental; safe to re-run.
Deleted files are removed from the index on the next run.

### `foldmark goal "<goal>" [options]`

Covered in [section 4](#4-your-first-goal-package). All options:

| Option | Meaning |
|---|---|
| `--budget N` | Token budget, default 8000. Hard ceiling; GPT profiles count exact BPE, other profiles are calibrated estimators (labelled, with safety margin). |
| `--model NAME` | Recorded in the package header (default `any`). |
| `--session ID` | Delta mode: only material not already sent in that session. |
| `--new-session` | Start a session; its id is printed to stderr. |
| `--pin CHUNK_ID` | Force-include a chunk (repeatable). |
| `--exclude CHUNK_ID` | Force-exclude a chunk (repeatable). |
| `--out FILE` | Write the package to a file instead of stdout. |
| `--json` | Machine-readable result: package, evidence, omitted, manifest. |

Chunk ids for `--pin` / `--exclude` come from `foldmark goal ... --json`
(the `chunk_id` field of each evidence item) or from the local API's
search endpoint. Example:

```sh
foldmark goal "monthly rent" --json            # note the chunk_id
foldmark goal "anything" --pin 'eb9886d67fb5b2dc#0' --budget 2000
foldmark goal "monthly rent" --exclude 'eb9886d67fb5b2dc#0' --budget 2000
```

An excluded chunk appears in the omitted list with the reason
`excluded by you`, so the decision is visible in the package itself.

Two parsing behaviours to know: an unrecognised `--flag` is ignored rather
than treated as an error, and a non-numeric `--budget` falls back to the
8000 default. If a package looks wrong, check your flags first.

### `foldmark search "<query>"`

Ranked hits with citations and a plain-words reason for each:

```sh
foldmark search "how often should tomatoes be watered"
```

```text
  5.26  [Garden Notes · Watering schedule · line 4]
        Tomatoes need deep watering twice a week in summer. Basil prefers…
        why: matches "tomato", "water"; close in meaning; recently changed; heading "Watering schedule"

1 hits in 0.047 ms
```

Search is hybrid: BM25 over an inverted index, light stemming, identifier
splitting (`snake_case`, `camelCase`), synonym/concept expansion, a
256-dimension hashed concept vector, phrase bonus, and freshness/quality
nudges. The "semantic" signal is offline hashed vectors, not a neural
model — fast, private, and explainable, and documented as such. `search --limit N --json` gives machine-readable hits.

### `foldmark status`

Documents, chunks, indexed tokens, roots, session and audit counts, and
where the data lives. Your first diagnostic for almost anything.

### `foldmark serve [--port 8765] [--root FOLDER]`

The local daemon and app — see [section 6](#6-the-app-in-your-browser).
Stop it with Ctrl+C.

### `foldmark mcp`

The MCP server over stdio, for AI agents — see
[section 8](#8-mcp-giving-an-agent-access). It speaks JSON-RPC on
stdin/stdout and prints nothing else; run it from an MCP client, not by
hand. (If you do run it in a terminal, it will sit silently waiting for
input — that is correct behaviour, Ctrl+C to stop.)

### `foldmark bench <folder>`

Honest speed numbers on your own corpus: cold index, incremental re-index,
search, goal packages, persistence, binary size.

```sh
foldmark bench sample-corpus
```

```text
Foldmark 10.2.0 bench — sample-corpus
Index (cold):      3 files, 7 chunks, ~230 tokens in 0 ms
Index (incremental): 3 unchanged reused, 0 reprocessed in 0 ms
Search:            0.002 ms/query (1200 queries)
Goal package:      0.013 ms/package (50 packages, 8000-token budget)
Persist:           save 0.2 ms, load 0.2 ms (3 docs, index file 6 KB)
Binary:            ~4.2 MB (10.2.1, exact BPE tables included)
```

Method and the 7.0-vs-6.0 comparison: [benchmarks.md](benchmarks.md).

### `foldmark eval <folder> <queries.tsv>`

A golden-question retrieval check, for when you want proof the index
answers what it should. Each line of the TSV is
`query<TAB>expected substring`; a question passes if the expected text is
in the top 5 hits. It exits non-zero on any failure, so it can gate a
release or a corpus change.

```sh
foldmark eval sample-corpus documentation/queries.tsv
```

```text
PASS  how often should tomatoes be watered  ->  watering
PASS  find overdue library loans  ->  overdue
PASS  monthly rent amount  ->  Rent
PASS  mint pot herb bed  ->  Mint

25/25 golden questions (sample-corpus queries.tsv)
```

### `foldmark audit [--limit N]`

What context was given to which tool, most recent first: time, tool
(`cli`, `api`, `mcp`), tokens used against budget, chunk count, package
hash, goal, and session if any. Document content is never logged.

```sh
foldmark audit --limit 2
```

```text
1797615098  cli     ~193/2000 tokens  1 chunks  sha256 dae34d98dbb3  tomato watering  [s-8c7802ef3e]
1797615098  cli     ~146/8000 tokens  1 chunks  sha256 3b32733605ab  monthly rent
```

### `foldmark sessions`

Lists agent sessions and their delta state (id, created, chunks sent,
goals). See [section 9](#9-sessions-and-delta-packages).

### `foldmark version` and `foldmark help`

`version` prints `foldmark 10.2.1` (10.2.0 in the captured output below) (`--version` and `-V` work too).
`help`, `--help`, and `-h` print the command list; running `foldmark` with
no arguments does the same. One quirk, verified: **there is no
per-command help** — `foldmark goal --help` treats `--help` as the goal
text, and `foldmark serve --help` starts the server. Use top-level
`foldmark help` and this tutorial.

## 8. MCP: giving an agent access

Foldmark speaks the Model Context Protocol (protocol version `2024-11-05`)
over stdio, so an agent or editor can ask your files questions without you
copying anything. Add it to your MCP client's configuration — the generic
shape most clients accept is:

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

If `foldmark` is not on the client's `PATH`, use the full path to the
binary as `command` (for example
`C:\\Foldmark\\foldmark.exe` on Windows, remembering to escape backslashes
in JSON, or `/home/you/foldmark-studio/target/release/foldmark` on Linux).
Index your folders first (`foldmark index ...`), or let the agent do it
with the index tool.

The agent gets twelve tools (full list in [mcp.md](mcp.md); the five core ones:

| Tool | Arguments | Returns |
|---|---|---|
| `foldmark_goal` | `goal` (required), `budget`, `model`, `session_id` | Cited evidence package (Markdown) with a trailing machine-readable comment: tokens used, chunk counts, SHA-256, session id. Pass `session_id` for delta packages. |
| `foldmark_search` | `query` (required), `limit` | JSON hits with score, citation, heading, line, snippet and `why` reasons. |
| `foldmark_index` | `path` (required) | Incremental indexing summary. |
| `foldmark_status` | — | Version, documents, chunks, tokens, roots, sessions, audit count. |
| `foldmark_audit` | `limit` | Recent audit entries: what context was given to which tool, with hashes. |

Notes from verifying against the real server:

- `foldmark_goal` also accepts `pin` and `exclude` arrays of chunk ids,
  and they work — but they are not advertised in the tool's input schema,
  so some clients may not offer them. The CLI and API expose them fully.
- If the agent does not name a model, packages are recorded as
  `mcp-agent`.
- Every `foldmark_goal` call is written to the local audit log
  (the local audit log) with time, tool, goal, budget, tokens used,
  chunk count, package hash and session id. Document content is never
  logged. Afterwards, `foldmark audit` shows you exactly what an agent
  asked for and what it was given.

Full reference: [mcp.md](mcp.md).

## 9. Sessions and delta packages

In a long conversation, re-sending the same evidence every turn wastes the
context window. A **session** remembers which chunks have already been
sent; later packages in that session contain only new material — a delta.

Start one:

```sh
foldmark goal "tomato watering" --new-session --budget 2000
# stderr: Session: s-8c7802ef3e (1 new chunks; reuse with --session s-8c7802ef3e for deltas)
```

The package header also records the session id. Reuse it:

```sh
foldmark goal "tomato watering" --session s-8c7802ef3e --budget 2000
```

Asking the same thing again returns an empty evidence section, an omitted
entry explaining `already sent in this session (delta mode)`, and a note on
stderr: `Nothing new for this goal in this session`. Ask something new and
only the new passages arrive:

```sh
foldmark goal "monthly rent and overdue library loans" --session s-8c7802ef3e --budget 2000
```

Sessions work the same way over MCP (`session_id` on `foldmark_goal`) and
the local API. `foldmark sessions` lists them:

```text
s-8c7802ef3e  created 1797615098  1 chunks sent  1 goals
```

## 10. Privacy, masking, audit, and `.foldmarkignore`

- **Local-first.** Indexing, search and packaging happen on your device.
  The daemon binds 127.0.0.1 only. The Android app declares no internet
  permission at all. No account, no cloud, no telemetry — nothing phones
  home.
- **Masking before packaging.** Secrets and conservative personal-data
  patterns (keys, tokens, passwords, bearer tokens, emails, card numbers,
  CNIC-shaped ids) are masked in the text that enters the index and on
  title/path/source/citation surfaces. Masking is best-effort and
  pattern-based, not a guarantee — known shapes are covered, novel or
  obfuscated-beyond-bounded-spans secrets can pass —
  treat packages as you would any excerpt of your files, and read one
  before you paste it anywhere.
- **`.foldmarkignore` — keep things out entirely.** Put this file inside a
  folder you index; matching files are never indexed. One pattern per
  line, `#` starts a comment, `*` is a wildcard, and patterns match as a
  path substring, so a folder name works:

  ```text
  # never index these
  private/
  *.log
  salary-notes.md
  ```

  Rules are read from the root you index. If you add a rule after files
  are already indexed, re-run `foldmark index <folder>`; newly ignored
  files drop out of the index. Anything outside the folders you chose to
  index is not in the index at all — indexing is opt-in by folder.
- **Audit log.** Every package records time, tool, goal, budget, tokens,
  chunk count, SHA-256 and session id in the local audit log.
  Document content is never logged. `foldmark audit` reads it back;
  delete the file if you want the trail gone.
- **Reproducible packages.** Each package carries a SHA-256 manifest; the
  same index and goal produce the same package and the same hash.
- **Where data lives.** Index, sessions and audit log in Foldmark's local
  data directory, overridable with
  `FOLDMARK_HOME`. A 6.0 index in `~/.foldmark6` is read as a fallback on
  first run and 7.0 writes its own index alongside; 6.0 itself is never
  modified.
- **Optional OCR.** Scanned PDFs with no text layer can be read with local
  Tesseract when `FOLDMARK_OCR (auto-detected; =0 disables)` is set (desktop only). It runs on your
  machine, never as an upload.

Full model: [privacy.md](privacy.md).

## 11. Android

Install is covered in [Option C](#option-c--android-apk-sideload). In use:
tap **Choose files** and pick documents, PDFs, spreadsheets, slides,
e-books, code or text; state a goal and a token budget; get the same cited
package with why-included and left-out-and-why as desktop; then copy,
share, or save it as Markdown into any AI app. The complaints section is
included too, with the public-GitHub warning; its link opens in the
browser, outside the app. Everything runs on the phone — with no internet
permission, it could not do otherwise. Details and limits:
[android.md](android.md).

## 12. Complaints and support

Support is the number one priority for Foldmark Studio. If something is
wrong, confusing or missing, say so — complaints are checked every few
hours, verified for whether they are genuine and reproducible, genuine
problems are fixed as soon as possible, and every complaint gets a reply
explaining the outcome either way. There are no fake response-time
guarantees; there is a real loop, described in
[../SUPPORT.md](../SUPPORT.md).

Three routes, same inbox:

1. **In the app, the Android app, or the website** — use the
   *Complaints & support* section. It fills in your Foldmark version and
   platform and opens a ready-made GitHub issue; you review it there and
   press **Submit new issue**. Nothing is sent until you do.
2. **Directly on GitHub** —
   <https://github.com/abdullahhassan5147-ops/foldmark-studio/issues/new?template=complaint.yml>
3. **No GitHub account?** Use **Copy instead** in the complaints form and
   paste the text wherever you reach us.

**Privacy warning — please read.** GitHub issues are **public**; anyone
can read what you write there. Do not include passwords, private documents,
or personal details. If your problem involves a private file, describe the
file type and the behaviour in general terms — that is almost always
enough to reproduce it.

What to include: Foldmark version (app header, or `foldmark version`),
platform and device, what you did, what you expected, what happened
instead, the smallest steps that reproduce it, and error messages copied
exactly. The issue template asks for kind (Bug / Complaint / Idea /
Question), version, and platform, and all three are required — that is
deliberate, so reports are actionable without a round-trip.

## 12b. Proof receipts, packs and token profiles

Every package can carry a **proof receipt**: tokens used/saved, secrets
masked, engine, and model token profile + safety margin. Pick the
profile for your destination model (generic/gpt-o200k/gpt-cl100k/claude/gemini/llama);
the margin (0% exact GPT, 10–15% estimators) is withheld from your ceiling before assembly.
The **core engine** is included and offline; optional model packs are
optional separate downloads, not bundled. Measured error rates:
BENCHMARKS-9.md / EVAL.md (measured 2026-12-19) and
[token-accuracy.md](token-accuracy.md). The Urdu RTL toggle is in the
desktop app and website header and translates key strings only
(English is the default, detailed copy stays English, and the
mobile/Android UI is English-only for now).

## 13. FAQ and troubleshooting

**Does Foldmark send my files to an AI?**
No. Foldmark prepares a package; you decide where it goes. Paste it into a
cloud chat, feed it to a local model, or keep it. Nothing leaves the
machine until you move it — and the audit log records every package made.

**Which AI does it work with?**
Any of them. The package is cited plain text, so it works in every chat
window; the MCP server works with agents and editors that speak the
protocol. Foldmark sits under the AI you already use.

**Why a token budget? Why not send everything?**
Because everything is mostly noise, and it costs more to send. Whether a
focused 8,000-token cited package answers *better* than 80,000 tokens of
everything is an empirical question being measured (BENCHMARKS-9.md /
EVAL.md) — not claimed unconditionally until demonstrated. What is
already true: cheaper, faster to read, cited and auditable, with the
omitted list to check the choices.

**"No matches" / "Nothing indexed yet" — what now?**
Index a folder first: `foldmark index <folder>`, then `foldmark status` to
confirm documents and chunks are above zero. (Search prints that same
"No matches. Index a folder first" line whenever a query finds nothing,
even with a healthy index — check `status` before assuming the worst.)
If a goal returns no
evidence, try different words — ranking needs some shared vocabulary with
your goal — or index more sources. The note on stderr says which case you
are in.

**I indexed a folder but a file is missing.**
Check, in order: is the file under ~30 characters of extractable text
(skipped as too small)? Does it match a `.foldmarkignore` pattern, or live
in an always-skipped folder (`.git`, `node_modules`, `target`, …)? Is it a
scanned PDF with no text layer (needs the optional local OCR,
`FOLDMARK_OCR (auto-detected; =0 disables)`, desktop only)? Did the path exist — since 10.2.1 a missing path is a loud error
(exit 1), so re-check the spelling if indexing failed.

**My files changed. Do I re-index?**
With `foldmark serve` running, no: the watcher re-indexes what changed,
about a second after saving. Without the daemon, re-run
`foldmark index <folder>` — it is incremental, so unchanged files are
reused and it is near-instant. In a session, the next package then
contains only the new material.

**`foldmark goal --help` gave me a package about "--help".**
Correct, and now you know: there is no per-command help. `foldmark help`
prints everything; this tutorial explains it.

**`foldmark mcp` just sits there doing nothing.**
It is waiting for an MCP client to speak JSON-RPC on stdin. That is
correct behaviour. Configure your client as in
[section 8](#8-mcp-giving-an-agent-access); Ctrl+C stops a hand-run copy.

**The port is taken / the app will not start.**
Another program (or another Foldmark daemon) is using 8765. Start on a
different port: `foldmark serve --port 9000`, then open
<http://127.0.0.1:9000>.

**Windows says it does not trust the installer / the binary.**
See the SmartScreen note in [Option A](#option-a--windows-installer-easiest-on-windows).
Building from source (Option B) avoids the question entirely.

**Android will not install the APK.**
Check the phone is Android 8.0 (API 26) or newer, and allow installs from
the app you opened the APK with when Android asks. The APK is debug-signed
for sideloading, not a Play Store release, so the prompt is expected.

**Can I keep something out entirely?**
Yes, three ways: do not index its folder; list it in `.foldmarkignore` so
it is never indexed; or `--exclude` a specific chunk from a specific
package. The first two are absolute.

**How do I know what an agent asked for?**
`foldmark audit`. Every package — app, CLI, or MCP — is recorded locally
with its goal, budget, size, and checksum. If it is not in the list, it
did not happen.

**Where is everything stored, and how do I start over?**
the local data directory (or `$FOLDMARK_HOME`): the index file, `sessions.json`,
`audit.jsonl`. Delete the folder and the next run starts clean; your
original files are never touched either way.

**Token counts look slightly different from my model's.**
For GPT profiles they should not: counts are exact embedded BPE
(cl100k/o200k). For Claude/Gemini/Llama/generic, counts are calibrated
estimates, labelled as such, and each model's tokenizer counts a little
differently — that is why those profiles withhold a safety margin
(10–15%) from your ceiling automatically before assembly, so estimator
error eats the margin first. You do not need to leave your own margin
on top; for a tight window, pick the profile matching your destination.

---

*Next: [CLI reference](cli.md) · [MCP reference](mcp.md) ·
[Local HTTP API](api.md) · [Privacy](privacy.md) ·
[Android](android.md) · [Benchmarks](benchmarks.md) ·
[Support](../SUPPORT.md)*
