# Foldmark Studio for VS Code — alpha (extension 0.4.0)

> **Alpha, install-from-source only.** This extension is **not** published on
> the VS Code Marketplace or Open VSX yet. It is a thin, honest skeleton: it
> shells out to the local `foldmark` CLI and copies the result to your
> clipboard. No telemetry, no network calls, no account — same local-first
> rules as Foldmark itself.

## Which `foldmark` binary runs?

Resolution order, first match wins:

1. **`foldmark.binaryPath` setting**, if you set it (non-empty; `~/` is
   expanded). It always wins, exactly as given.
2. **Bundled binary** at `bin/<platform>-<arch>/foldmark[.exe]` inside the
   extension (e.g. `bin/linux-x64/foldmark`, `bin/win32-x64/foldmark.exe`,
   `bin/darwin-arm64/foldmark`), when the VSIX was built as a
   platform-specific package with that binary staged. On Unix the extension
   restores the executable bit (`chmod 0755`) if packaging dropped it.
3. **`foldmark` on your PATH** (the Windows installer can add it).

A plain `npm run package` build with nothing staged under `bin/` therefore
behaves like before: it needs your own Foldmark install. Nothing is ever
downloaded. Note: Alpine/musl is not a bundled target — the staged Linux
binary is a glibc build, so on Alpine set `foldmark.binaryPath` to a musl
build of your own.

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

Activation is lazy (`onCommand:*` + the walkthrough only — never
`onStartupFinished`), so the status-bar item appears after your first
Foldmark command or walkthrough, not at editor startup.

Also: a **status-bar item** showing the last proof receipt (tokens saved)
when the engine reports one, `Ctrl+Alt+F` / `Cmd+Alt+F` to build a package,
and a **getting-started walkthrough** (packs → index → goal → optional MCP)
for first-package-in-under-a-minute onboarding.

## Settings

| Setting | Default | Meaning |
|---|---|---|
| `foldmark.binaryPath` | *(empty = auto)* | Optional explicit binary path; overrides the bundled binary and PATH. Leave empty for bundled > PATH (see above). |
| `foldmark.tokenBudget` | `8000` | Hard token budget (GPT profiles exact BPE; other profiles calibrated estimators, labelled in the package). |
| `foldmark.model` | `any` | Target model name recorded in the package header. |
| `foldmark.indexBeforeBuild` | `true` | Incremental re-index before building (unchanged files are reused). |
| `foldmark.openPackage` | `false` | Also open the package in an editor tab. |
| `foldmark.showStatusBar` | `true` | Status-bar item with last receipt savings. |

## Install from source

You need Node.js for packaging. For the binary, either install Foldmark
itself (Windows installer, or `cargo build --release` from the repo root —
see the main README) so it is on your PATH, or stage a bundled binary for
your platform before packaging:

```sh
# from the repo root: stage the Linux x64 binary (local test build)
mkdir -p integrations/vscode/bin/linux-x64
cp target/release/foldmark integrations/vscode/bin/linux-x64/foldmark
chmod +x integrations/vscode/bin/linux-x64/foldmark
# bin/ is gitignored: staged binaries are build artifacts, never committed.

cd integrations/vscode
npm run package:linux-x64   # platform VSIX via vsce --target linux-x64
code --install-extension foldmark-studio-linux-x64-0.4.0.vsix
# or, with no staged binary (PATH lookup): npm run package
```

Or develop it live: open this folder in VS Code and press `F5`
(Extension Development Host), then run the commands from the Command Palette
(`Ctrl+Shift+P`).

No build step is needed for the extension code itself — it is plain
CommonJS JavaScript with zero dependencies.

## Honest limits

- The extension never downloads a binary. It uses your
  `foldmark.binaryPath` setting, else a binary bundled in a
  platform-specific VSIX build, else `foldmark` on PATH — a universal /
  unstaged build still requires your own Foldmark install.
- If MCP config was written pointing at the bundled binary, re-run
  **Foldmark: Add MCP server config** after an extension update: the
  bundled path lives inside the versioned extension folder.
- One workspace folder (the first) is indexed; multi-root workspaces index
  only the first folder for now.
- Search results are plain text in an output channel — no click-to-open yet.
- Proof receipt depends on the engine: if `foldmark goal --json` reports
  `tokens_saved`/`masked`/`engine`, they are shown; older/plain output
  degrades gracefully to "no receipt reported" — figures are never invented.
- Packages go to the clipboard (optionally an editor tab); there is no
  built-in chat, by design: paste into whichever AI you already use, or use
  Foldmark's MCP server with your agent instead.
- Not on the Marketplace or Open VSX: no auto-updates. Re-package to update.
  Maintainer publishing checklist: `PUBLISHING.md` (not shipped in the VSIX).

## Privacy

The extension runs only the local `foldmark` binary via `execFile` (no
shell). Your code, selections and goals never leave your machine through
this extension. What you paste into an AI chat afterwards is your choice —
Foldmark's secret/PII masking and audit log apply to every package it builds.
