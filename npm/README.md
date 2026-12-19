# foldmark-studio-mcp

MCP server for **Foldmark Studio**: local, cited, token-budgeted context
packages from your own files. Nothing leaves your machine — no account,
no cloud, no telemetry.

```json
{
  "mcpServers": {
    "foldmark": {
      "command": "npx",
      "args": ["-y", "foldmark-studio-mcp"]
    }
  }
}
```

How it works: this package is a thin, zero-dependency launcher. On first
run it downloads the matching Foldmark binary from GitHub Releases,
verifies it against a SHA-256 pinned inside this package, caches it, and
execs it as `foldmark mcp` over stdio. Unverified bytes are never
executed; all diagnostics go to stderr so the MCP channel stays clean.

Already have Foldmark installed? Point the launcher at it and skip the
download:

```sh
FOLDMARK_BINARY=/path/to/foldmark npx -y foldmark-studio-mcp
```

Platforms: Windows x64, Linux x64, macOS arm64 and macOS x64 release
binaries. On any other platform, install via `cargo install foldmark`
or the
[GitHub release](https://github.com/abdullahhassan5147-ops/foldmark-studio/releases)
and set `FOLDMARK_BINARY`. The launcher errors clearly instead of
claiming support that does not exist.

- Website: https://abdullahhassan5147-ops.github.io/foldmark-studio/
- Source: https://github.com/abdullahhassan5147-ops/foldmark-studio

MIT licensed. Built by Abdullah with AI assistance.
