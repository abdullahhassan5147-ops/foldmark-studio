# Foldmark Studio 8.0.0

Your files, ready for any AI — local-first, cited, token-budgeted
context packages. Nothing leaves your machine.

## What's new
- Faster: cold index ~2.6x vs 7.0 on the same corpus/machine
  (106 ms → 40 ms median), unchanged re-index under 1 ms, search
  0.209 → 0.137 ms/query, goal package 1.22 → 0.95 ms. Binary is
  ~2.5% larger; method and honest ranges in BENCHMARKS-8.md.
- Better retrieval: 256-dim IDF-weighted concept vectors, subword
  features, larger synonym/concept map, typo-tolerant fuzzy expansion,
  coverage/heading reranking. Expanded golden set: 25/25 (7.0: 18/25).
- Real in-browser sample demo on the website — goal, budget, cited
  package, omitted list, nothing uploaded:
  https://abdullahhassan5147-ops.github.io/foldmark-studio/demo.html
- Clearer three-step flow in app and website.
- Alpha VS Code extension, bookmarklet, Obsidian workflow
  (integrations/ in the repo).
- Android 8.0.0 APK, still zero permissions (no internet permission).
- Data in ~/.foldmark8; 7.0/6.0 indexes migrate read-only.

## Install
- Windows: Foldmark-Studio-8.0.0-Setup.exe (per-user, no admin).
  The installer is not yet code-signed, so Windows SmartScreen may
  warn; verify SHA256SUMS.txt. Signing is in progress.
- Android: foldmark-studio-8.0.0.apk (sideload; debug-signed, not
  Play Store yet).
- Source: foldmark-studio-8.0.0-source.zip, or build with
  `cargo build --release` (zero external crates).

Support: open an issue or use the complaints section in the app/
website. GitHub issues are public — no private documents or passwords.
