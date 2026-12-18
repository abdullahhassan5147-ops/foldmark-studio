# Foldmark + Obsidian

Foldmark 9.0 adds an **Obsidian plugin skeleton** ([obsidian-plugin/](obsidian-plugin/README.md),
desktop-only, install from source, not in Community Plugins yet) — and for
the core workflow it doesn't need one. An Obsidian vault is just a folder of Markdown files, and
Foldmark indexes folders of Markdown files. This page documents the two
directions that work today, with the exact export format.

## 1. Index your vault (ask questions of your notes)

```sh
foldmark index "/path/to/Your Vault"
foldmark goal "What did I decide about the database migration?" --budget 6000
```

Recommended: keep Obsidian's own config and any private folders out of the
index with a `.foldmarkignore` file in the vault root:

```
.obsidian/
.trash/
private/
```

One pattern per line; `#` starts a comment; a trailing `/` matches a folder;
`*` is a wildcard. Matching files are never indexed.

Citations in packages use the note title, heading and line, e.g.
`[Database migration · Decision · line 14]` — enough to find the passage in
Obsidian in seconds. They are **not** `[[wikilinks]]`; Foldmark does not
rewrite your notes.

## 2. Save a package into your vault (export format)

`foldmark goal ... --out FILE` writes the package as plain Markdown, which
Obsidian renders as-is:

```sh
foldmark goal "Summarise my exam revision notes on sorting" \
  --budget 8000 --out "/path/to/Your Vault/Foldmark/sorting-package.md"
```

The exact format (verified against the package renderer) is:

```markdown
# Foldmark evidence package

**Goal:** Summarise my exam revision notes on sorting
**Target model:** any · **Budget:** ~8000 tokens (estimate)

Answer the goal using ONLY the evidence below. Cite sources inline using the
bracketed citations. If the evidence is insufficient, say what is missing
instead of guessing.

## Evidence

### 1. [Sorting notes · Quicksort · line 14]

<the passage, verbatim from your note>

### 2. [Algorithms lecture 6 · Complexity · line 88] (pinned)

<the passage, verbatim>

## Omitted material (review)

Relevant material left out of this package:

- [Sorting notes · Bubble sort · line 3] — ~210 tokens — lower relevance than included material

---
Generated locally by Foldmark Studio. No data left this machine.
```

Notes on the format:

- Plain CommonMark: headings, bold, lists, a horizontal rule. No
  Obsidian-specific syntax, no frontmatter — so it also works in any other
  Markdown tool, and pastes cleanly into an AI chat (that is its main job).
- If you want Obsidian properties/frontmatter (tags, aliases), add them
  yourself after export, or keep packages in a `Foldmark/` folder and tag
  that folder. Foldmark will not overwrite your edits — but re-running with
  the same `--out` path **will** replace the file, so use dated filenames
  for packages you annotate: `sorting-package-2026-12-18.md`.
- The "Omitted material" section is your review list: relevant passages left
  out to respect the budget, each with its reason. In Obsidian it reads as a
  checklist of notes you might pin next time (`--pin CHUNK_ID`; chunk ids
  come from `foldmark goal ... --json`).
- Secret/PII masking applies before export, exactly as for clipboard
  packages. Token counts are estimates and labelled as such.

## Honest limits

- Plugin is a skeleton: ribbon + commands + settings work via the local
  CLI, but there is no live sync and no mobile support (desktop only).
  The CLI workflow below remains fully supported.
- Attachments (PDFs, images) in the vault are indexed by Foldmark's normal
  extractors; Obsidian canvas files (`.canvas`, JSON) are treated as
  structured text at best — don't rely on them as evidence.
- If the vault is also synced (Obsidian Sync, iCloud, Syncthing), exported
  packages sync like any other note. That is your sync choice; Foldmark
  itself uploads nothing.
