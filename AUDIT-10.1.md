# Audit — Foldmark 10.1 (2026-12-19, read-only audit of the 10.0 tree)

Scope: advertised (README.md, packaging/, documentation/) vs implemented
(CLI help/binary behaviour, manifests, workflow files). README and Rust
were not edited by this audit; every fix below is a recommendation for
the owning workstream. Severity: **B**locker for 10.1 claims, **M**ajor,
**m**inor.

## 1. Advertised vs implemented

| # | Claim (where) | Reality | Sev |
|---|---|---|---|
| 1 | "Math extraction aims to preserve integrals, fractions, matrices…" (README, Three modes) | On a real 42-page calculus PDF, `convert` preserved 28.8% of symbols and emitted 57,729 U+FFFD in 829,630 chars while reporting success (BENCHMARKS-10.1.md §1). Aim ≠ outcome; no warning path exists. | **B** |
| 2 | Title "Foldmark Studio 9.1", download links → v9.1.0 (README L1–10) vs "What is new in 10.0", installer `Foldmark-Studio-10.0.0-Setup.exe` (L50, L145) | Tree is 10.0.0 (all crate versions, NSIS, APK script, workflow). README header/links are a release behind. | **B** |
| 3 | Android: download `foldmark-studio-9.0.0.apk` (README L179) | `android/build-apk.sh` builds `foldmark-studio-10.0.0.apk` (versionCode 1000); `android/README.md` says 9.1.0/910. Three versions, one product. | **B** |
| 4 | "`foldmark version` prints `foldmark 9.0.0`" (README L234) | Prints `foldmark 10.0.0`. Commands table also omits convert/optimize/tokens/doctor/pack/vault/support/image, which exist. | M |
| 5 | MCP "(5 tools…)" (README L229) vs "MCP grew to 12 tools" (L79), documentation/mcp.md "12 tools in 10.0" | 12 is current; table is stale. | M |
| 6 | "single file under 1 MB" (README L174) | Linux binary measured 3,598,608 B (3.43 MiB); BENCHMARKS-10.md says 3,511 KB. Claim false since BPE tables embedded; still inside the <20 MB core target. | M |
| 7 | Benchmarks table + "Tests 17/17; golden 4/4" (README L252–264) | 7.0-era numbers presented as current; superseded by BENCHMARKS-10.md/EVAL.md (302/302). | M |
| 8 | "Token counts are estimates" (Honest limits) vs exact GPT BPE (L50s, EVAL.md) | Both half-true: GPT profiles exact, others estimators. Limits section contradicts the feature section. | m |
| 9 | "Smart/Pro packs" (Honest limits, documentation/privacy.md) | Naming retired in 10.0 ("packs, not tiers"); leftovers confuse. | m |
| 10 | OCR: "auto-runs when installed… scanned PDFs fall back to pdftoppm+tesseract" (README 9.1 notes) vs "no OCR bundled; scanned PDFs error honestly" (EVAL.md §4) | Reconcilable (external tools, not bundled) but wording invites opposite readings; state once, precisely. | m |
| 11 | "First package in under a minute", "in seconds" | Plausible from harness timings; never measured end-to-end on the Latitude/A12. Label unmeasured or measure. | m |
| 12 | Browser extension "skeleton… minimal permissions" (README) | Accurate: manifest v0.2.0, permissions activeTab/scripting/storage/clipboardWrite + host 127.0.0.1 only. No ChatGPT/Gemini/Claude/Muse integration yet — that is 10.2, do not pre-claim. | OK |
| 13 | Android zero permissions, share-sheet, widget, debug-signed, not Play Store | Verified: manifest has 0 `uses-permission`, SEND/SEND_MULTIPLE + QuickGoalWidget present, debug-signing stated. | OK |
| 14 | No account/cloud/telemetry; daemon 127.0.0.1 only; masking pattern-based, not a guarantee | Consistent across README/privacy/SIGNING; launcher binds loopback. Masking limits stated honestly. | OK |
| 15 | Vault roles viewer/editor/admin "(policy, not DRM)", signed-only labelled not private | Honest scoping present. Keep. | OK |
| 16 | Eval 302/302 | Real but self-authored/generated; EVAL.md says so. README quotes it without that caveat nearby. | m |

## 2. Version-sync inventory (fix in one sweep at 10.1 version bump)

Current truth: crates 10.0.0 · NSIS default 10.0.0 (VIProductVersion
10.0.0.0) · APK 10.0.0/1000 · release workflow 10.0.0 · budget-gate
10.0.0 · mobile/UI footer 10.0.0. Stale: README title/links (9.1),
README APK name (9.0.0), README version-command (9.0.0), android/README
(9.1.0/910), packaging/README (9.0.0 throughout, incl. asset table and
budget-gate description), packaging/SIGNING.md (steps still framed
around publishing 7.0.0 first), UI/docs CSS comments (9.0, cosmetic).
Recommendation: single `VERSION` source consumed by NSIS/APK/gate/workflow
defines, plus a grep-based version-consistency check in the budget gate
that fails on any `9.x`/`10.0` string outside changelog/history files
once 10.1 lands. The release-workflow version was deliberately **not**
bumped by this audit (coordinator owns publishing).

## 3. Platform accuracy

- **Windows:** installer (per-user, no admin) + portable `foldmark.exe`
  exist in the workflow; unsigned + SmartScreen guidance is honest.
  Portable route is not presented in README install section — add it
  (zip with exe + README + SHA256SUMS; no registry/PATH writes).
  No Windows timing measured on target hardware.
- **Linux:** build-from-source only. No release binary, no Fedora
  package, despite "Build from source (Windows, Linux, macOS)".
  `packaging/fedora/foldmark.spec` is now prepared (unbuilt, untested —
  see packaging/DISTRIBUTION-10.1.md). CI runs ubuntu only; Fedora/RPM
  and macOS are unverified claims until built there.
- **Android:** sideload APK, API 26+, zero permissions, in-memory index
  per session — stated. No A12 timing measured; Play Store absent and
  stated. Release signing not done (debug-signed), stated.
- **Browser:** Chromium/Firefox skeleton manifest present; not in any
  store, install-from-source. Store listings are 10.2+ work.

## 4. Distribution checklist (10.1)

- [ ] Windows installer + portable zip, both in SHA256SUMS.txt
- [ ] Linux x86_64 tarball (binary + README + licence) in release assets
- [ ] Fedora: build/test `packaging/fedora/foldmark.spec` on Fedora;
      COPR or release-attached RPM only after a clean `rpmbuild` + install test
- [ ] Android APK (debug-signed, labelled) in SHA256SUMS.txt
- [ ] Source zip; checksums verified by budget gate before release
- [ ] Signing: SignPath application is maintainer-only (policy already in
      README); until approved, unsigned + SmartScreen + checksum guidance
      stays in release notes. Never self-sign.
- [ ] Update check: **none exists today** (good). If added: opt-in only,
      off by default, explicit consent dialog naming what is sent (nothing
      but a version fetch), no auto-download/install, documented in
      PRIVACY.md before shipping. See packaging/DISTRIBUTION-10.1.md.
- [ ] Version sweep (§2) + budget gate green with no SKIP on release assets
- [ ] Demo/website version strings match release; tutorial commands re-run
