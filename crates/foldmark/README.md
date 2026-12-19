# foldmark

**Foldmark Studio** — your files, ready for any AI, without leaving your
computer. One binary: CLI, local daemon + UI, and an MCP server over stdio.

```sh
cargo install foldmark
foldmark index ~/notes
foldmark goal "exam prep: loops and arrays, practice problems, no answers" --budget 8000
# → one cited, token-budgeted package, ready to paste into any AI chat
foldmark mcp   # MCP server over stdio, for AI agents
```

Three modes — **Convert** (file/folder → clean cited Markdown),
**Optimize** (same, smaller, with a before/after receipt), and **Goal**
(only the evidence for your goal, cited, within budget). No account, no
cloud, no telemetry; the daemon binds 127.0.0.1 only.

- Website: https://abdullahhassan5147-ops.github.io/foldmark-studio/
- Source, docs, releases: https://github.com/abdullahhassan5147-ops/foldmark-studio
- Library crates: `foldmark-core`, `foldmark-embed`

MIT licensed. Built by Abdullah with AI assistance.
