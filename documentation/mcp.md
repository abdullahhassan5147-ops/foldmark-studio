# MCP reference

Foldmark speaks the Model Context Protocol over stdio:

```json
{
  "mcpServers": {
    "foldmark": { "command": "foldmark", "args": ["mcp"] }
  }
}
```

Protocol version `2024-11-05`. Tools:

| Tool | Arguments | Returns |
|---|---|---|
| `foldmark_goal` | `goal` (required), `budget`, `model`, `session_id` (also accepts `pin[]` / `exclude[]`, which work but are not advertised in the input schema) | Cited evidence package (Markdown) with a trailing machine-readable comment: tokens used, chunk counts, SHA-256, session id. Pass `session_id` for delta packages containing only material not already sent. |
| `foldmark_search` | `query` (required), `limit` | JSON hits with score, citation, heading, line, snippet and `why` reasons. |
| `foldmark_index` | `path` (required) | Incremental indexing summary. |
| `foldmark_status` | — | Version, documents, chunks, tokens, roots, sessions, audit count. |
| `foldmark_audit` | `limit` | Recent audit entries: what context was given to which tool, with hashes. |

Every `foldmark_goal` call is written to the local audit log with time, tool, goal, budget, tokens used,
chunk count, package hash and session id. Document content is never
logged.

If the client does not pass `model`, packages are recorded as `mcp-agent`.

9.0: goal results may include a proof receipt (`tokens_saved`,
`masked`, `engine`, model profile + safety margin) in the
machine-readable trailer. Agents should surface it, not recompute it.
