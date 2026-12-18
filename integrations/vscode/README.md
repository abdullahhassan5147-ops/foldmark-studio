# Foldmark Studio for VS Code — alpha (9.0 surfaces, extension 0.2.0)

> **Alpha, install-from-source only.** This extension is **not** published on
> the VS Code Marketplace yet. It is a thin, honest skeleton: it shells out to
> the local `foldmark` CLI and copies the result to your clipboard. No
> telemetry, no network calls, no account — same local-first rules as
> Foldmark itself.

Build a **cited, token-budgeted context package** from your workspace and
paste it into any AI chat, instead of pasting whole files and burning your
usage limits.

## Commands

| Command | What it does |
|---|---|
| **Foldmark: Build context package for selection/goal** | Uses your current selection (right-click menu) or asks for a goal, re-indexes the workspace incrementally, runs `foldmark goal "<goal>" --budget N`, and copies the cited package to the clipboard. |
| **Foldmark: Index workspace** | Runs `foldmark index <workspace folder>` and shows the result. |
| **Foldmark: Search indexed files** | Runs `foldmark search "<query>"` and shows ranked hits with reasons in an output channel. |
| **Foldmark: Index a folder and build a package** | Explorer right-click or folder picker, then a goal package for that folder. |
| **Foldmark: Show index status** | `foldmark status` in the output channel; also the status-bar click action. |
| **Foldmark: Add MCP server config** | Merges a `foldmark` stdio server into `.vscode/mcp.json` after confirmation; other servers preserved, invalid JSON never overwritten. |
| **Foldmark: Support and complaints** | Opens the GitHub complaint form (public issues — no private code). |

Also: a **status-bar item** showing the last proof receipt (tokens saved)
when the engine reports one, `Ctrl+Alt+F` / `Cmd+Alt+F` to build a package,
and a **getting-started walkthrough** (tier → index → goal → optional MCP)
for first-package-in-under-a-minute onboarding.

## Settings

| Setting | Default | Meaning |
|---|---|---|
| `foldmark.binaryPath` | `foldmark` | Path to the binary. The Windows installer can put it on your PATH; otherwise set the full path. |
| `foldmark.tokenBudget` | `8000` | Hard token budget (counts are estimates, labelled in the package). |
| `foldmark.model` | `any` | Target model name recorded in the package header. |
| `foldmark.indexBeforeBuild` | `true` | Incremental re-index before building (unchanged files are reused). |
| `foldmark.openPackage` | `false` | Also open the package in an editor tab. |
| `foldmark.tier` | `core` | Tier preference. Core is included/offline; Smart/Pro packs are optional separate downloads, **not bundled** — selecting them downloads nothing and warns honestly. |
| `foldmark.showStatusBar` | `true` | Status-bar item with last receipt savings. |

## Install from source

You need Foldmark itself first (Windows installer, or `cargo build --release`
from the repo root — see the main README), and Node.js for packaging.

```sh
cd integrations/vscode
npm run package          # produces foldmark-studio-0.2.0.vsix via vsce
code --install-extension foldmark-studio-0.2.0.vsix
```

Or develop it live: open this folder in VS Code and press `F5`
(Extension Development Host), then run the commands from the Command Palette
(`Ctrl+Shift+P`).

No build step is needed for the extension code itself — it is plain
CommonJS JavaScript with zero dependencies.

## Honest limits

- Requires the `foldmark` binary installed separately; the extension does
  not bundle or download it.
- One workspace folder (the first) is indexed; multi-root workspaces index
  only the first folder for now.
- Search results are plain text in an output channel — no click-to-open yet.
- Proof receipt depends on the engine: if `foldmark goal --json` reports
  `tokens_saved`/`masked`/`engine`, they are shown; older/plain output
  degrades gracefully to "no receipt reported" — figures are never invented.
- Packages go to the clipboard (optionally an editor tab); there is no
  built-in chat, by design: paste into whichever AI you already use, or use
  Foldmark's MCP server with your agent instead.
- Not on the Marketplace: no auto-updates. Re-package to update.

## Privacy

The extension runs only the local `foldmark` binary via `execFile` (no
shell). Your code, selections and goals never leave your machine through
this extension. What you paste into an AI chat afterwards is your choice —
Foldmark's secret/PII masking and audit log apply to every package it builds.
