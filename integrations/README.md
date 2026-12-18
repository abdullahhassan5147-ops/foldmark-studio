# Foldmark integrations

Small, honest bridges between Foldmark and the tools you already use.
Everything here is local: no integration uploads your files, selections or
goals anywhere.

| Integration | What it is | Status |
|---|---|---|
| [VS Code extension](vscode/README.md) | Commands to build a cited context package for your selection/goal (copied to clipboard), index the workspace, and search — by shelling out to the local `foldmark` CLI. | Alpha, install from source; not on the Marketplace |
| [Browser bookmarklet](bookmarklet.md) | Copies page title, URL, date and your selection as Markdown to save into an indexed folder. | Works today; clipboard only (browsers block more) |
| [Obsidian](obsidian.md) | Index your vault, and export packages as plain Markdown notes (`foldmark goal --out`). | Works today; no plugin |

Also built into Foldmark itself (see the main documentation): an **MCP
server** (`foldmark mcp`) for AI agents, a **CLI** for scripts, and a local
**HTTP API** from the daemon (`foldmark serve`, 128.0.0.1 only).
