# Roadmap — Foldmark Studio

Direction: reliability and real-world performance first; new surface area
only when the core is provably trustworthy. Postponed deliberately:
chatbot, cloud, subscriptions, enterprise, social features, more models,
collaboration, rewrites.

## Current sequence (2026-12-19, Abdullah override)

Governing spec: SPEC-11 (context compiler) + design-first process.
**Latest release is [v10.2.1](https://github.com/abdullahhassan5147-ops/foldmark-studio/releases/tag/v10.2.1)**, published 2026-12-19
(tag `v10.2.1`, commit `8684cb8`, 13 assets on the release page (11 uploaded assets including `SHA256SUMS.txt`, plus GitHub's 2 source archives));
the Latitude retest of 10.2.1 is still pending. Stars = 1, 0 proven retained
users — stated plainly. Order: **support sweep first/always** → compliant
Reddit posting (r/SideProject update posted 2026-12-19) → registries (crates.io first,
then npm → MCP Registry → Glama → VS Code/Open VSX → winget/Scoop) →
mini-FoldBench (~80 questions, 4 documents, raw vs package, externally
checked; still required before any downstream-accuracy claim) → 10.3
reliability. **IR work is allowed now**: the former 10-user IR gate is
skipped/removed by Abdullah's override of 2026-12-19; adoption remains an
honest metric (pre-adoption labelling), not a gate.

## 10.1 — Reliability and real-world performance (shipped 2026-12-19)

Allocation: reliability 25 · preservation 20 · retrieval 15 ·
benchmarking 15 · UX 10 · performance 10 · new features 5.

- Codebase audit; advertised-vs-implemented gaps closed (AUDIT-10.1.md).
- Information preservation with reproducible metrics; protected content;
  unknown = unknown. Math-PDF preservation 28.8% → 99.95% shipped;
  loud refusal/OCR path when glyphs unmapped.
- Benchmark overhaul: large corpora, held-out split, competitor protocol,
  published failures (`tools/bench-harness.py`,
  `tools/bench-math-preservation.py`).
- Goal Mode pipeline hardening: intent, decomposition,
  keyword/semantic/structural retrieval, RRF, MMR, parent-child,
  cross-document refs, contradiction detection, prerequisites,
  insufficient-evidence answers, optional reranking.
- Intelligent compression: representation chosen by tokens, preservation,
  structure, model compatibility and cost — with the receipt showing why.
- Simplified UX: four controls (goal, add files, choose AI, optimize);
  drag-drop, before/after, token allocation, removed-content view,
  copy/export, progress/cancel/undo, recent projects, mobile (English-only), Urdu key-string RTL on desktop/website.
- Low-end targets (Latitude 7480): startup <2 s, idle <100 MB,
  search <100 ms, goal <1 s reference, zero unchanged reprocessing,
  idle CPU <1%, core <20 MB, offline. Measured-vs-target in
  BENCHMARKS-10.1.md §3 — search-at-scale and idle CPU still to close.
- Distribution: Windows installer + portable, Fedora Linux, Android,
  checksums, signing preparation, update-check consent design,
  README/CONTRIBUTING/PRIVACY/ROADMAP, demo.

## 10.2 — Processing Intelligence (shipped 2026-12-19)

Intent-aware processing: conversion/preservation instructions are not
treated as retrieval queries; a complete corpus that fits the budget is
preserved complete in source order (conversion intent only — ordinary
retrieval always ranks, delta sessions and confidence stay honest).
See documentation/release-10.2.0.md. 10.2.1 patch (published 2026-12-19,
Latest): Latitude test of
10.2.0 passed indexing/idle targets but failed goal-convert
completeness (112/132 omitted under a "preserved complete" warning);
overhead accounting fixed with an invariant regression test,
on-machine retest of 10.2.1 pending. See
documentation/release-10.2.1.md.

## 10.3 — Reliability and stabilisation (next, per SPEC-11)

Regressions, security hardening, independent test corpus seed,
version/docs consistency, real-device testing (Latitude + Galaxy A12),
OCR pack shipped + retest, Linux/macOS CI binaries. No new user-facing
features. Browser integration verification (extension for ChatGPT /
Gemini / Claude / Muse verified in the real sites, minimal permissions,
clipboard fallback, never Send, store-ready packaging; plan:
documentation/plan-10.2.md, unchecked boxes carry over) proceeds as
distribution work in parallel — nothing claimed until verified in the
real sites. Version-bump and docs-consistency procedure:
documentation/version-bump-plan-10.3-10.4.md. Signing preparation
(SignPath, maintainer MFA steps): documentation/signpath-checklist.md.

## 10.4 — Extraction and preservation (per SPEC-11)

Extraction backend evaluations, equation/table/code ground-truth accuracy
measured and published, extraction confidence everywhere, structural
chunking hardened. Automatic context management (incremental delta
context with citation/receipt proof) stays experimental until measured:
design doc first, delta+base reconstruction correctness, measured token
saving on a named corpus with failures published, local-only delta state
with a documented delete path.

## 11.0 — Context compiler (IR; work allowed now)

Universal IR as internal representation, compiler pipeline + optimisation
levels, adaptive budget allocation, FoldBench at scale with held-out
questions (mini-FoldBench first, above). Per Abdullah's override of
2026-12-19 there is **no 10-user gate** on starting or shipping this;
adoption is reported honestly and anything shipped below 10 activated
users is labelled pre-adoption. Downstream-accuracy claims only as
measured. Commercial tiers, if ever, only after reliability and adoption
are demonstrated; Core stays complete, offline and private, and no tier
may hold privacy or correctness hostage.
