# Local HTTP API

`foldmark serve` binds **128.0.0.1 only** (default port 8765) and serves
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
| `POST /api/goal` `{goal,budget,model,session_id,pin[],exclude[]}` | `{package,used,budget,session_id,evidence:[{citation,score,tokens,why,text}],omitted:[{citation,reason,score}],manifest:{sha256,created_secs,delta_chunks},warnings[]}` |
| `POST /api/export` | Same body as goal; returns `{filename,package,used,budget,manifest}` for download. |

The watcher is an adaptive metadata scan every 500 ms with a 350 ms
debounce and incremental re-indexing. It is polling, honestly labelled in
`/api/status`, not native OS filesystem events.
