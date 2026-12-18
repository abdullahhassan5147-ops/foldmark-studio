# Foldmark Studio 9.0.0

The invisible layer: cited, token-budgeted context arrives inside the tool
you already use — editor, browser, notes, terminal, phone share sheet —
with a proof receipt showing tokens saved, secrets masked and the engine
used. Opening Foldmark shows proof, health and control, not a chore.

## Highlights

- **Proof Mode receipts** in the app, demo and integrations: tokens used /
  saved vs whole-folder dump, masked count (never values), engine, and
  model token profile + safety margin. Figures the engine does not report
  are labelled missing, never estimated to fill the gap.
- **Model-family token profiles** (Any/OpenAI/Claude/Gemini/Llama/Urdu)
  with a hard-budget safety margin withheld from your ceiling. Measured
  per-profile error rates: see BENCHMARKS-9.md / EVAL.md (coordinator
  fills from measurement runs; documentation/token-accuracy.md explains
  the method and holds the table).
- **Resource tiers, honestly:** Core is included and fully offline.
  Smart (~25–40 MB model) and Pro (~120–180 MB multilingual/reranker/OCR)
  packs are optional separate downloads, **not bundled** in the installer
  or APK, and never download silently.
- **Many doors:** VS Code extension improved (commands, walkthrough,
  status-bar receipt, MCP config), browser extension skeleton (clip &
  package, minimal permissions, no login scraping), Obsidian plugin
  skeleton, updated bookmarklet, Android share-sheet target and
  quick-goal widget.
- **Onboarding:** first cited package in under a minute — tier, folder or
  sample, one goal, receipt. No account, ever.
- **Accessibility & Urdu:** skip links, visible focus, labels, reduced
  motion, contrast-checked palette, and an Urdu RTL toggle for key
  strings (English default; detailed copy still English, labelled so).
- **Android 9.0.0**, still zero permissions (build now fails if any
  permission sneaks in), debug-signed sideload APK, not Play Store.
- **Packaging budget gate** (`packaging/budget-gate.sh`) run by the
  release workflow: Core size budgets, zero-permission APK, no model
  pack bundled into Core.

## Downloads

- Windows: Foldmark-Studio-9.0.0-Setup.exe (per-user, no admin; unsigned
  until signing lands — SmartScreen may warn about an unrecognised
  publisher, which is expected for an unsigned installer).
- Android: foldmark-studio-9.0.0.apk (Android 8.0/API 26+, sideload).
- Source: foldmark-studio-9.0.0-source.zip, or `cargo build --release`.
- SHA256SUMS.txt covers all assets.

## Honest limits

Token counts are estimates (profiles + margins + published error rates
manage that risk; they do not erase it). Core ranking is lexical/concept
based unless you add an optional pack. Integrations marked alpha/skeleton
are install-from-source, not store listings. Support: SUPPORT.md —
complaints checked every few hours, every one answered; GitHub issues
are public, so no private details there.


Thanks to the tester who tried the nonsense goal "quantum banana submarine maintenance schedule" and caught relevance reading 100% on a single matched word, plus a budget preset/slider mismatch (350 vs 400). Both are fixed in 9.0 with regression tests; retest and test-swap offers warmly accepted.
