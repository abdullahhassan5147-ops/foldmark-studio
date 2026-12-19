# Svelte decision (2026-12-19)

Abdullah authorised Svelte if it genuinely improves the UI. Evaluated
honestly against the current surfaces:

| Surface | Lines | Bytes |
|---|---:|---:|
| ui/index.html (app, embedded in binary) | 1,992 | 121,973 |
| docs/index.html (website) | 1,135 | 69,189 |
| docs/demo.html | 1,332 | 83,736 |
| mobile/index.html | 323 | 15,624 |
| integrations/browser/popup.js | 493 | 22,161 |

## Decision: keep plain HTML/CSS/JS for 10.1.x; revisit for 10.2 extension

Why not Svelte now:
- The app UI is one self-contained file embedded via `include_str!`,
  zero build step, zero dependencies, works offline and in the APK
  WebView. Svelte adds a Node toolchain to every release build and a
  compiled bundle that must still be inlined into one file — the
  runtime saving is small (Svelte compiles away, but our JS is mostly
  fetch/render logic, not framework overhead).
- The real maintainability problem found in the consistency audit is
  duplicated logic across four HTML surfaces (rankers, i18n, receipt
  rendering), not the absence of components. A framework migration
  without first unifying those contracts would move the duplication,
  not remove it, and risks regressions in the exact week reliability
  is the product.
- Installer/core size and startup are unchanged or worse with a
  bundler step; plain file startup is already instant.

What we do instead (structured systems, no bloat):
- Single contract source: `tools/check-consistency.py` gate (version,
  profiles, margins, tool counts) + regression tests in
  `packaging/demo-regression.mjs`.
- Shared conventions documented here; new UI code follows the
  api()/receipt/profile contracts in ui/index.html.

Revisit trigger: if 10.2 browser-extension UI grows beyond the popup
(side panel, multi-file manager), prototype Svelte for the extension
only, measure bundle + startup against the 22 KB popup.js, and adopt
only if it wins on measured maintainability without store-review or
offline risk. Proofread + code-reviewer agents must approve either way.
