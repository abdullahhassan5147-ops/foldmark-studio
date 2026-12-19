# Version bump plan — 10.3 and 10.4, with docs-consistency gate

Current truth (2026-12-19): **Latest release is
[v10.2.1](https://github.com/abdullahhassan5147-ops/foldmark-studio/releases/tag/v10.2.1)**, published 2026-12-19 (tag `v10.2.1`, commit
`8684cb8`, 13 assets on the release page (11 uploaded assets including `SHA256SUMS.txt`, plus GitHub's 2 source archives)); `contracts.json` says
10.2.1, matching the published release. Compliant Reddit posting
continued after that verification (r/SideProject update posted
2026-12-19). The Latitude retest of 10.2.1 is still pending. For future
bumps, surfaces must label a version in-tree/unreleased until CI,
assets, SHA256SUMS and Latest are verified. Support sweep first/always;
registries and mini-FoldBench proceed per ROADMAP/SPEC-11; IR work is
allowed now (10-user IR gate removed by Abdullah override 2026-12-19).
Per SPEC-11: 10.3 = reliability/stabilisation (browser integration
verification, plan: `documentation/plan-10.2.md`, proceeds in parallel as
distribution work; its unchecked boxes remain its gate). 10.4 =
extraction/preservation; automatic context management stays experimental
until measured. No version is claimed shipped until its gate passes and
artifacts are verified live.

## Bump procedure (same for 10.3.0 and 10.4.0; patch = x.y.1)

1. Decide scope freeze; unfinished items move to the next version or ship
   labelled experimental with the gap stated. No half-built claims.
2. Update `contracts.json` first: `version`, `version_code`
   (10.2.0 → 1020, so 10.3.0 → 1030, 10.4.0 → 1040; never reuse/decrease).
3. Run `python3 tools/check-consistency.py`; fix every FAIL it names —
   it is the checklist, not a suggestion. Known surfaces it covers:
   `crates/*/Cargo.toml` (4 crates), `crates/foldmark-core/src/lib.rs`
   VERSION, README, `docs/index.html`, `docs/demo.html`,
   `mobile/index.html`, `android/build-apk.sh`, `android/README.md`,
   `packaging/windows/foldmark.nsi` (+ `VIProductVersion "<v>.0"`),
   `packaging/budget-gate.sh`, `packaging/release-workflow.yml`,
   `.github/workflows/release.yml`, `packaging/README.md`,
   `packaging/fedora/foldmark.spec`.
4. Then sweep what the checker may not cover (grep the old version,
   excluding `target/`, `Cargo.lock`, historical `release-*.md`,
   old BENCHMARKS/EVAL files, and changelog history):
   `documentation/tutorial.md`, `documentation/cli.md`,
   `documentation/android.md`, `ui/index.html`,
   `android/app/src/main/AndroidManifest.xml`, extension manifests
   (browser/VS Code 0.3.0, Obsidian 0.2.0 — bump only if they changed,
   and say so), `SUPPORT.md` version-specific heading, `ROADMAP.md`
   shipped/next markers.
5. Historical numbers stay historical and labelled: e.g. "2.3 MB APK
   (10.1)", "tests 67/67 in 10.1", math preservation "measured in 10.1,
   carried over" — never silently re-date a measurement to the new
   version. Re-measure or carry over with the label.
6. New `documentation/release-<version>.md` + changelog entry at the top
   of `documentation/changelog.md`: what changed, tests/eval counts
   (eval stays "self-authored, not independent"), honest limits
   (unsigned/debug-signed/alpha) updated only if actually changed.
7. Build artifacts from CI/tag, verify installer/exe/APK/source/packs/
   SHA256SUMS on the release page, install-smoke each artifact, then
   flip README/website download links (checker enforces the strings;
   a human verifies the links resolve).
8. Proofread + code-review gates re-run evidence themselves before
   publish; audit gate must be able to FAIL (test it by breaking a
   version string on a scratch copy and watching it exit non-zero).

## 10.3-specific docs work (reliability; browser plan in parallel)

- Rename-or-alias decision for `documentation/plan-10.2.md`: either
  `git mv` to `plan-10.3.md` and update ROADMAP + inbound links in the
  same commit, or keep the name with its "carried to 10.3" header.
  Do not leave both files diverging.
- Extension docs: per-site verification record (ChatGPT/Gemini/Claude/
  Muse: works / unsupported-with-reason), permissions audit, clipboard
  fallback, never-Send proof; store listing copy only when packaging is
  actually store-ready. Extension version bump independent of app version.
- Performance debt carried from 10.1 (search 112 ms at 1,000 docs,
  idle CPU 1.2%): publish new measurements or keep publishing the miss.
- `documentation/svelte-decision.md` says "revisit for 10.2 extension" —
  stale trigger; update the decision record during 10.3 either way.
- `documentation/benchmarks.md` still leads with 10.1 test counts
  (67/67) — refresh or label historical at 10.3.

## 10.4-specific docs work (extraction/preservation)

- Delta-context design doc before code claims: what counts as changed,
  citation/receipt proof for deltas, failure mode when the base package
  is missing/stale, experimental flag name and how to turn it off.
- Privacy: delta state is local-only; document where it is stored, how
  to delete it, and that nothing is transmitted.
- Benchmark: tokens saved vs full package on a named corpus, plus a
  correctness check that delta + base reconstructs the full package;
  publish failures. No "automatic" claim until measured.
- ROADMAP: automatic context management stays "(experimental)" until
  measured; adoption items do not move earlier to fill a thin 10.4, and
  adoption is a reported metric, not a gate on IR/11.0 (override 2026-12-19).

## Consistency traps found 2026-12-19 (fix at next bump, or now if trivial)

- `SUPPORT.md` heading "10.1 specifics" → 10.2 (fixed in this prep run).
- `documentation/signing-stores.md` titled "(10.0)" → retitle and link
  `documentation/signpath-checklist.md` (fixed in this prep run).
- Old growth drafts claim "180 KB Android" (7.0-era) → ~2.3 MB (10.1);
  superseded by `foldmark-audit/growth-prep-10.2-2026-12-19.md`.
- `documentation/plan-10.2.md` filename vs 10.3 scope (see above).
- Test counts differ by version on purpose (66/66 → 67/67 → 68/68);
  every surface must name its version next to its count.
