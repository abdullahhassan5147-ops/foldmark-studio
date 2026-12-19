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
foldmark eval                       Built-in 302-question eval (self-authored set; see EVAL.md)
foldmark eval <folder> <queries>    Golden-question retrieval check
foldmark audit [--limit N]          What context was given to which tool
foldmark convert <file>             Faithful Markdown extraction
foldmark optimize <file>            Smaller representation + preservation report
foldmark tokens <file|->            Token count (exact BPE for GPT profiles)
foldmark doctor                     Health checks
foldmark pack status|install|test   Optional neural packs (pinned-hash verified)
foldmark vault export|inspect|import  Shared vault bundles
foldmark support add|list|export    Local private support queue (nothing sent)
foldmark image <file>               Vision-token estimates + resize plan
foldmark sessions                   Agent sessions and delta state
foldmark version                    Print version (--version, -V also work)
foldmark help                       This list (--help, -h also work)
```

## goal options

| Option | Meaning |
|---|---|
| `--budget N` | Token budget, default 8000. A hard ceiling; GPT profiles exact BPE; other profiles calibrated estimators, labelled. |
| `--model NAME` | Recorded in the package header (default `any`). |
| `--model-profile P` | generic\|gpt-o200k\|gpt-cl100k\|claude\|gemini\|llama (margins 15/0/0/12/10/12%). |
| `--session ID` | Delta mode: only material not already sent in that session. |
| `--new-session` | Start a session; its id is printed to stderr. |
| `--pin CHUNK_ID` | Force-include a chunk (repeatable). Chunk ids come from `foldmark goal ... --json` (the `chunk_id` field) and the local API. `search --limit N --json` is supported. |
| `--exclude CHUNK_ID` | Force-exclude a chunk (repeatable). |
| `--out FILE` | Write the package to a file instead of stdout. |
| `--json` | Machine-readable result: package, evidence, omitted, manifest. |

## Notes (verified against 10.2.0; nonexistent-path behaviour updated for 10.2.1)

- There is no per-command help: `foldmark goal --help` treats `--help` as
  the goal text, and `foldmark serve --help` starts the server. Use
  top-level `foldmark help`.
- An unrecognised `--flag` on `goal` is ignored, and a non-numeric
  `--budget` falls back to the 8000 default.
- `foldmark index` on a path that does not exist is a loud error
  (CLI exit 1, MCP error) since 10.2.1 — never a silent zero-document
  success. (In 10.2.0 and earlier it silently indexed nothing.)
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

## Token profiles and safety margin

`--model NAME` records the destination. The engine's model profiles are
`gpt-o200k` / `gpt-cl100k` (exact embedded BPE, 0% margin), `gemini`
(10%), `claude` / `llama` (12%) and `generic` (alias `any`, 15%); the
estimator profiles withhold that hard-budget safety margin from the
requested ceiling before assembly, so estimator error eats the margin
first. There is no separate Urdu profile — Urdu/mixed text uses
`generic` unless you know the destination model. Receipts record
profile + margin. Measured per-profile error rates: BENCHMARKS-9.md /
EVAL.md (measured 2026-12-19); method in token-accuracy.md.

## Packs, vaults, support, images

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
`--role` records an advisory viewer/editor/admin label in the manifest;
it is not enforced on import or re-export (policy, not DRM — see
vaults.md).
`--write-resized` writes a plan sidecar, not pixels (core has no image
codec) and says so. Budgets below 200 tokens warn explicitly instead of
silently growing. See vaults.md, private-support.md,
packs-multilingual.md, images-diagrams.md.
