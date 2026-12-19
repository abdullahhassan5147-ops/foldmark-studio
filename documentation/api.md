# Local HTTP API

`foldmark serve` binds **127.0.0.1 only** (default port 8765) and serves
the app UI plus this JSON API. Nothing is exposed to the network.

| Endpoint | Description |
|---|---|
| `GET /` | The app UI (embedded in the binary). |
| `GET /api/status` | `{version, documents, chunks, tokens, roots[], uptime_secs, sessions, audit_entries, watcher:{mode,last_scan_ms,changed_files}}` |
| `GET /api/documents` | `{documents:[{id,title,path,kind,chunks,tokens,modified_secs,pinned}]}` |
| `GET /api/search?q=&limit=` | `{hits:[{chunk_id,score,citation,title,path,heading,line,snippet,why[]}]}` |
| `GET /api/audit` | `{entries:[{time_secs,tool,goal,budget,used,chunks,sha256}]}` |
| `GET /api/sessions` | Session list with delta state. |
| `POST /api/index` `{path}` | `{indexed,skipped,unchanged,removed,documents,chunks,tokens,ms}` |
| `POST /api/goal` `{goal,budget,model,model_profile,safety_margin_pct,requested_budget,session_id,pin[],exclude[]}` | `{package,used,budget,session_id,evidence:[{citation,score,tokens,why,text}],omitted:[{citation,reason,score}],manifest:{sha256,created_secs,delta_chunks},warnings[],receipt:{saved_tokens,masked_count,engine,model_profile,margin_pct},preservation:{...}}` |
| `POST /api/export` | Same body as goal; returns `{filename,package,used,budget,manifest}` for download. |
| `GET /api/pack` | Pack ledger: installed/active pack, registry, pinned hashes. |
| `GET /api/doctor` | Health checks (index integrity, masking, migration). |
| `GET /api/image?path=` | Vision-token estimates per model + resize plan. |
| `GET /api/support` | Local private support queue entries (nothing transmitted). |
| `POST /api/support` `{message,kind,platform}` | Queue a complaint locally (redacted first). |
| `POST /api/goal` with `mode:"convert"|"optimize"` | Real Convert/Optimize engine over the indexed corpus, with preservation report. |

The watcher is an adaptive metadata scan every 500 ms with a 350 ms
debounce and incremental re-indexing. It is polling, honestly labelled in
`/api/status`, not native OS filesystem events.

## Proof receipt (9.0)

Goal responses may carry a `receipt` object (or top-level fields):
`tokens_saved`, `masked`, `engine`, plus `model_profile` /
`safety_margin_pct` for token accuracy. Clients (app UI, VS Code,
Obsidian) display these when present and say plainly when absent —
they never invent figures. `model_profile` is one of
`generic|gpt-o200k|gpt-cl100k|claude|gemini|llama`; see token-accuracy.md.
MiniLM / multilingual packs are optional downloads, not bundled; `engine` on the
receipt is the honest record of what actually ran.
