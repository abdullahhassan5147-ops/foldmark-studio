# Foldmark integrations — many doors, one engine

Small, honest bridges between Foldmark and the tools you already use.
Everything here is local: no integration uploads your files, selections or
goals anywhere, and none scrapes behind logins. Each door should take
under a minute to install and under a minute to a first cited package.

| Integration | What it is | Status |
|---|---|---|
| [VS Code extension](vscode/README.md) | Commands (selection/folder/goal package, index, search, status, MCP config, support), status-bar proof receipt, getting-started walkthrough — shelling out to the local `foldmark` CLI. | Alpha 0.3.0, install from source; not on the Marketplace |
| [Browser extension](browser/README.md) | MV3: select files, goal + budget, preview cited package, explicit approval, insert into ChatGPT/Gemini/Claude/Muse chat box (never presses Send) or clipboard fallback. Minimal permissions, no `<all_urls>`. | 0.3.0, load unpacked; not in any web store |
| [Browser bookmarklet](bookmarklet.md) | Copies page title, URL, date, estimated tokens and your selection as Markdown to save into an indexed folder. | Works today; clipboard only |
| [Obsidian plugin](obsidian-plugin/README.md) | Desktop plugin: index vault, goal package saved as a note + copied, receipt shown. | 0.2.0, install from source; not in Community Plugins |
| [Obsidian workflow](obsidian.md) | Index your vault, export packages as plain Markdown notes (`foldmark goal --out`). | Works today; no plugin needed |
| Android share sheet / widget | "Share to Foldmark" target + quick-goal widget in the Android app. | In the Android APK; zero permissions |

Also built into Foldmark itself (see the main documentation): an **MCP
server** (`foldmark mcp`) for AI agents and editors (Cursor/Windsurf/
JetBrains via MCP config), a **CLI** for scripts, and a local **HTTP API**
from the daemon (`foldmark serve`, 127.0.0.1 only).

Tier honesty applies to every door: **Core is included and offline;
MiniLM / multilingual model packs are optional separate downloads, not bundled** with
Foldmark or any integration. A tier setting in an integration records a
preference only.
