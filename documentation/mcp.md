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
| `foldmark_pack_status` | — | Pack ledger: installed/active pack, pinned hashes, honest engine label. |
| `foldmark_doctor` | — | Health checks (index integrity, masking, migration). |
| `foldmark_convert` | `path` (required) | Faithful Markdown extraction of one file. |
| `foldmark_optimize` | `path` (required), `budget` | Smaller representation with measured preservation. |
| `foldmark_image_plan` | `path` (required) | Vision-token estimates per model + resize options (labelled estimates). |
| `foldmark_vault_inspect` | `path` (required) | Vault manifest: role, expiry, encryption, injection labels. No decryption. |
| `foldmark_support_add` | `message` (required) | Queue a complaint privately on this computer (redacted; nothing sent). |

12 tools in 10.1 (12 in 10.0, 7 in 9.1).

Every `foldmark_goal` call is written to the local audit log with time, tool, goal, budget, tokens used,
chunk count, package hash and session id. Document content is never
logged.

If the client does not pass `model`, packages are recorded as `mcp-agent`.

9.0: goal results may include a proof receipt (`tokens_saved`,
`masked`, `engine`, model profile + safety margin) in the
machine-readable trailer. Agents should surface it, not recompute it.
