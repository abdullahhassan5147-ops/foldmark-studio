# Roadmap — Foldmark Studio

Direction: reliability and real-world performance first; new surface area
only when the core is provably trustworthy. Postponed deliberately:
chatbot, cloud, subscriptions, enterprise, social features, more models,
collaboration, rewrites.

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
See documentation/release-10.2.0.md.

## 10.3 — Browser integration verification (next; plan: documentation/plan-10.2.md)

Extension for ChatGPT / Gemini / Claude / Muse verified in the real
sites, minimal permissions, clipboard fallback; no login scraping;
store-ready packaging. Builds on the shipped 0.3.0 extension — nothing
claimed until verified in the real sites. (This was the original 10.2
plan; 10.2 shipped as Processing Intelligence instead, and the plan's
unchecked acceptance boxes carry over here.)

## 10.4 — Automatic context management (experimental)

Incremental delta context: only what changed since the last package,
with the same citation/receipt proof. Experimental flag until measured.

## 10.5 — Adoption

Independent benchmark demonstration (held-out questions by non-authors,
blind-judged answers at equal budgets — the "ultimate benchmark"),
tutorials, university/FOSS outreach, support responsiveness.

## 11 — Commercial (only if earned)

Considered only after 10.x reliability and adoption are demonstrated.
Anything commercial must keep Core complete, offline and private;
no tier may hold privacy or correctness hostage.
