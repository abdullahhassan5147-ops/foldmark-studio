# CLI reference

```
foldmark index <folder-or-file>     Index (incremental; unchanged files are reused)
foldmark goal "<goal>" [options]    Cited evidence package within a token budget
foldmark search "<query>"           Ranked search with reasons
foldmark status                     Index, sessions, audit and watcher state
foldmark serve [--port 8765] [--root FOLDER]
                                    Local daemon + UI at http://127.0.0.1:8765
foldmark mcp                        MCP server over stdio (for AI agents)
foldmark bench <folder>             Honest speed numbers
foldmark eval <folder> <queries>    Golden-question retrieval check
foldmark audit [--limit N]          What context was given to which tool
foldmark sessions                   Agent sessions and delta state
foldmark version                    Print version (--version, -V also work)
foldmark help                       This list (--help, -h also work)
```

## goal options

| Option | Meaning |
|---|---|
| `--budget N` | Token budget, default 8000. A hard ceiling; counts are estimates and labelled as such. |
| `--model NAME` | Recorded in the package header (default `any`). |
| `--session ID` | Delta mode: only material not already sent in that session. |
| `--new-session` | Start a session; its id is printed to stderr. |
| `--pin CHUNK_ID` | Force-include a chunk (repeatable). Chunk ids come from `foldmark goal ... --json` (the `chunk_id` field) and the local API. Note: `search` itself has no `--json` flag; extra words are part of the query. |
| `--exclude CHUNK_ID` | Force-exclude a chunk (repeatable). |
| `--out FILE` | Write the package to a file instead of stdout. |
| `--json` | Machine-readable result: package, evidence, omitted, manifest. |

## Notes (verified against 8.0.0; re-verify against 9.0.0)

- There is no per-command help: `foldmark goal --help` treats `--help` as
  the goal text, and `foldmark serve --help` starts the server. Use
  top-level `foldmark help`.
- An unrecognised `--flag` on `goal` is ignored, and a non-numeric
  `--budget` falls back to the 8000 default.
- `foldmark index` on a path that does not exist is not an error; it
  indexes nothing and leaves the existing index untouched.
- Files with under ~30 characters of extractable text are counted as
  skipped. Always-skipped folders include `.git`, `node_modules`,
  `target`, `.venv` and `vendor`.
- `search` prints "No matches. Index a folder first" whenever a query
  finds nothing, even with a healthy index; check `foldmark status`.

## Data locations

- Index, sessions and audit log live in Foldmark's local data directory
  (override with `FOLDMARK_HOME`; `foldmark status` shows where).
- Earlier indexes are migrated read-only on first run; earlier
  installations are never modified.
- Put patterns in `.foldmarkignore` inside a folder and matching files are
  never indexed. One pattern per line; `#` starts a comment; a trailing
  `/` matches a folder; `*` is a wildcard.

## eval

`foldmark eval <folder> <queries.tsv>` runs golden questions. Each TSV line
is `query<TAB>expected substring`. It reports pass/fail per question
(expected text in the top 5 hits) and exits non-zero on any failure, so it
can gate a release. A sample corpus and queries ship in `sample-corpus/`
and `documentation/queries.tsv`.

## Token profiles and safety margin (9.0)

`--model NAME` records the destination; the app/demo model-profile
selector (any/openai/anthropic/gemini/llama/urdu) additionally withholds
a hard-budget safety margin (4–12%) from the requested ceiling before
assembly. Receipts record profile + margin. Measured per-profile error
rates: BENCHMARKS-9.md / EVAL.md (measured 2026-12-19);
method in token-accuracy.md.

## Packs, vaults, support, images (10.0)

```bash
foldmark pack status|list [--json]     # ledger: core + two optional packs
foldmark pack install <file.fmpack>    # MiniLM or multilingual, pinned-hash verified
foldmark pack test                     # sample cosines incl. English↔Urdu
foldmark vault export <file> [--name N] [--role viewer|editor|admin]
                   [--expires-days N] [--passphrase-env VAR]
foldmark vault inspect <file> [--json]
foldmark vault import <file> [--passphrase-env VAR]
foldmark support add "<message>" [--kind bug] [--platform P]
foldmark support list [--json]
foldmark support export [--out FILE]
foldmark support done|sent <id>
foldmark image <file> [--model-profile P] [--json] [--write-resized FILE]
```

Passphrases come from environment variables only, never argv. Without a
passphrase a vault is integrity-signed only and labelled not private.
`--write-resized` writes a plan sidecar, not pixels (core has no image
codec) and says so. Budgets below 200 tokens warn explicitly instead of
silently growing. See vaults.md, private-support.md,
packs-multilingual.md, images-diagrams.md.
