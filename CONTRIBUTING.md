# Contributing to Foldmark Studio

Thanks for helping. Foldmark is a local-first, offline context layer for
AI chats: your files, cited and token-budgeted, without leaving your
computer. Contributions that protect that promise are the most valuable.

## Ground rules

- **Local-first is non-negotiable.** No telemetry, no accounts, no silent
  network calls, no uploading user files — in any door (CLI, daemon,
  Android, browser, editor plugins). An update check, if ever added, is
  opt-in with explicit consent (see PRIVACY.md).
- **Honest numbers.** Every performance/quality claim needs a measured
  run: binary version, corpus, seed and machine class. Failures are
  published, not hidden. Unknown is reported as unknown. See
  BENCHMARKS-10.1.md / EVAL-10.1.md for the format and the failure rules.
- **Preservation before compression.** Never silently mangle protected
  content (math, tables, code, citations). If extraction is unreliable,
  say so in the output — a loud warning beats confident garbage.
- **Small and fast on low-end hardware.** Reference machine: Dell
  Latitude 7480 (i7-6600U, 8 GB) and Galaxy A12. Core stays under 20 MB,
  works fully offline, and optional model packs stay separate downloads.
- **Zero-permission Android.** The APK declares no permissions. Keep it
  that way; a feature needing a permission needs maintainer discussion
  first.

## Getting started

```sh
cargo build --release
cargo test --release
./target/release/foldmark index sample-corpus
./target/release/foldmark goal "garden watering" --budget 2000
python3 tools/bench-harness.py --foldmark target/release/foldmark
python3 tools/bench-math-preservation.py <a-math.pdf> --foldmark target/release/foldmark
```

## Especially wanted

- Real-world PDFs/documents that extract badly (math, two-column,
  scanned) — as **aggregate reports** from
  `tools/bench-math-preservation.py`, or synthetic fixtures. Never attach
  private documents to public issues.
- Held-out eval questions authored independently of the ranker
  (see EVAL-10.1.md §2 for the split discipline).
- Fedora/Linux packaging testing (`packaging/fedora/`), Windows portable
  testing, Android testing on low-end phones.
- Urdu localization review (proper RTL; English remains default).

## Pull requests

Keep changes focused; include the measured before/after for anything
touching retrieval, extraction, tokens or speed; run the test suite and
the bench harness; update docs in the same PR when behaviour changes.
Version strings live in many places — if you bump one, grep for the rest
(see AUDIT-10.1.md §2).

## Reporting problems

Support is the top priority. Use the in-app complaints section or
[GitHub Issues](https://github.com/abdullahhassan5147-ops/foldmark-studio/issues)
— note issues are **public**: no passwords, private documents or
personal details. See SUPPORT.md.
