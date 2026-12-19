# Council packet

Generated 2026-12-19 18:03 UTC from SHA-bound evidence.

- Binary sha256: `fcbccd3714ef45ea02ac80250445d2172cc68513c2ab0fe80c54bf6a27a7e2e2`
- Source manifest sha256: `9fbc968729ddf684c5f4e06dd56d14b0da4a8b03889055b5ec31c0395e4da898`
- Git head: `5a2c2792bd6a6b35e77e8da4ad5c82db46960dff` dirty=False
- Fixtures: 5/5

## Fixtures
- PASS 001-panic-multibyte
- PASS 002-env-mask
- PASS 003-corrupt-search
- PASS 004-parity-cli-mcp
- PASS 005-invariant-budget

## Claim ledger
# Claim ledger

Rule: no claim wider than its evidence. Every row is bound to the
exact binary/commit it was measured on (12-hex sha prefix); a row
never transfers to a newer binary without a rerun and a new row.
IDs are unique (verifier enforces). UNBACKED = owed, not claimed.

| ID | Claim | Evidence |
|---|---|---|
| C-001 | Multibyte panic fixture converts rc=0 | 84a1f85fd149 fixture 001 |
| C-002 | Env-prefix secrets masked in convert | 84a1f85fd149 fixture 002 |
| C-003 | Corrupt index search JSON incomplete + nonzero rc | 84a1f85fd149 fixture 003 |
| C-004 | CLI/MCP masking parity on fixture | 84a1f85fd149 fixture 004 |
| C-005 | Invalid budget rc2; valid budget upper bound honoured | 84a1f85fd149 fixture 005 |
| C-006 | Latitude hardware performance (superseded by C-014) | UNBACKED-SUPERSEDED |
| C-007 | WASM parity (superseded by C-008) | UNBACKED-SUPERSEDED |
| C-008 | WASM parity search+goal via node | 84a1f85fd149 expand platform_parity |
| C-009 | BUD02 margin policy loud incomplete, upper<=budget (policy sign-off owed, Abdullah) | 84a1f85fd149 expand budget_oracle |
| C-010 | C1 goal/--out/vault completeness not laundered (builder tests) | 84a1f85fd149 council tests |
| C-011 | C3 filename/entry/split/PEM masking boundary (builder tests) | 84a1f85fd149 council tests |
| C-012 | C4 oversize typed cap + save failure nonzero/dirty | 84a1f85fd149 council tests |
| C-013 | C6 SIGPIPE-safe OCR + setsid orphan pipe-holder kill | 84a1f85fd149 council tests |
| C-014 | C7 Latitude synthetic 1000-doc, final R1b binary only: search warm 100/164ms cold 578ms, daemon 7.2MB idle 0.203s/20s ~1.0% (1000-doc root); <100ms and <1% targets MISS; clean-install/real corpus untested | win a82f1ff25b83 hash-verified on Latitude, linux 84a1f85fd149 same source |
| C-015 | Residuals R1-R5 + R1b token/bearer_token split continuation | 84a1f85fd149 residuals tests + workspace 175/0 |
| C-016 | Windows job/_job compile fix, zero warnings windows-gnu check (formerly duplicate C-006) | 84a1f85fd149 cargo check |
| C-017 | OCR O6 lang scoring + nonzero Failed + O2 unreliable warning (formerly duplicate C-007) | 84a1f85fd149 expand ocr_corpus |
| C-018 | Unblock1 masking Bearer/Basic split + keyword scope + chained alpha; skipped-doc/plain-zip completeness (builder red r6/r7 green, residuals 6/6) | e0375d1a7f74 residuals tests, workspace 177/0 |
| C-019 | Harness fixtures 5/5 + expand 15/0/2 SKIP (coverage, clean-install) on 10.2.2 tree | e0375d1a7f74 harness run+expand, source 4f6ce0b12e5f |
| C-020 | Non-author residual fixes: masking fixed-point/compound keywords (r8), selective-goal omission loud budget>=500; workspace 178/0, harness 5/5 + expand 15/0/2 | c7c32323657f harness run+expand, source 9b8f8a8e7915, win 47a0db7e133f same source |
| C-021 | BUD02 margin-wins signed Abdullah 2026-12-19; exact-fit T=656 upper=624 preserved=80.3 loud incomplete + raise-budget-to-at-least-759 hint; Latitude exact win search warm 162/166 cold 315ms, daemon 7.0MB idle 0.436%/25s, <100ms MISS, clean-install/real corpus untested | fcbccd3714ef workspace 179/0 harness expand budget_oracle hint=True; win 0b257629f745 hash-verified Latitude synthetic |
| C-022 | 10.2.2 claim scope is ONLY C-021 + C-022; C-001..C-020 are historical rows bound to older binaries and do NOT transfer to fcbccd3714ef/0b257629f745. Narrowed notes exact text in documentation/release-10.2.2-draft.md included in packet. Idle corrected 0.109/25=0.436% single window. | fcbccd3714ef packet/notes |


## State / residuals
# State

Council BLOCK ship stands until re-vote. Phase 1 NOT passed yet.
No push/publish/claim. Every number below is bound to the binary
it was measured on; numbers never transfer across binaries.

History: C1a-C6 wave 4843f84 (linux add6c1c7c96d), residuals R1-R5
84038a5 + watcher ae46491 (linux 069b5dcadd2f, win d61ce584af71:
Latitude synthetic search warm 110-162ms cold 456ms, daemon 7.1MB
idle ~1.1% 1000-doc root, empty-home 3.6MB 0.000s/10s), R1b
c5ab438, harness 98cfd6c (linux 84a1f85fd149, win a82f1ff25b83:
Latitude synthetic search warm 100/164ms cold 578ms, daemon 7.2MB
idle 0.203s/20s ~1.0% 1000-doc root). Targets <100ms search and
<1% idle MISS on both binaries. Clean-install + real corpus
UNTESTED on both. Workspace 175/0 on 84a1f85fd149 source.

Unblock wave 2026-12-19: non-author residuals rerun filed
(foldmark-audit/NONAUTHOR-RESIDUALS-RERUN-2026-12-19.md, FAIL:
Bearer split, keyword scope, chained alpha, skipped-doc goal
high/complete/100, plain-zip silent). Step 1 fix bcbf815
(red residuals r6/r7, green 6/6). Step 2 ledger/verifier binding
393aaef. Step 4 version 10.2.2 in tree (ede3661+439e173+76940f8,
unpublished; npm hashes.json still 10.2.1 published assets,
Android not bumped). Step 3 builder rerun: workspace 177/0,
harness fixtures 5/5, expand 15/0/2 SKIP, VERIFY PASS, gate
BLOCKED Council only, on linux e0375d1a7f74 / win 870696455ded
(source 4f6ce0b12e5f). Non-author exact-hash PASS all areas
with residuals (selective omission silence, confidence numeric
1 vs label medium, masking cosmetics, packet HEAD stale);
residual fixes landed, final linux c7c32323657f / win
47a0db7e133f (source 9b8f8a8e7915), workspace 178/0, harness
5/5 + expand 15/0/2, VERIFY PASS. Latitude re-measure of
47a0db7e133f owed (session egress 403, no bypass) before any Council re-vote.
Host key pinned SHA256:vxohfvPVOqirBlhaoNGnOODXLslgby+g2EQSRWP6DtI
StrictHostKeyChecking=yes, no bypass.
BUD02 signed Abdullah 2026-12-19 margin-wins + numeric raise-budget
hint (red test first, T=656 upper=624 preserved=80.3 loud hint>=759).
Final linux fcbccd3714ef / win 0b257629f745, workspace 179/0,
harness 5/5 expand 15/0/2 SKIP. Latitude exact win 0b257629f745
hash-verified synthetic 1000-doc: index 742ms complete, search
cold 315 warm 162/166ms (<200 PASS, <100 target MISS), goal-convert
loud selective + raise hint, invalid budget rc2, daemon 6.9-7.0MB
idle 0.109s/25s=0.436% + second window 0.172s/25s=0.688% (<1% both windows). Clean-install/real
corpus still UNTESTED.
Owed: coverage, clean-install, real
corpus, OCR rotated corpus, setsid-redirect race, macOS scan.


## Narrowed release notes (draft, exact text Council approves)
# Foldmark Studio 10.2.2 — DRAFT, unpublished, Council BLOCK stands

Narrowed hardening patch. No new features. Draft only: nothing
pushed, published, or claimed until Council re-vote + Abdullah
sign-off. BUD02 margin-wins signed by Abdullah 2026-12-19.

## Fixed
- Masking: `Bearer`/`Basic` scheme values split across a newline
  (`Bearer\n<token>`) are now masked; short same-line Bearer values
  too. Explicit `credential`/`credentials`/`session_id`/
  `session-id`/`sessionid`/`cookie`/`set-cookie`/`session`/`auth`
  assignments (`key = value`, `key: value`, cookie headers) are now
  masked. Chained pure-alpha split-secret fragments (up to 4
  continuation lines) are masked.
- Completeness: a file skipped entirely at index time (empty,
  corrupt, unsupported, too large) is no longer forgotten — goal,
  search, documents and daemon status report the corpus incomplete,
  preservation unknown, confidence capped below "high". Plain
  archive files (.zip/.rar/.7z/.tar/.gz/.tgz/.bz2/.xz) in an indexed
  folder are named skipped/unsupported exclusions instead of being
  silently ignored.
- Evidence binding: claim-ledger IDs are unique; every number is
  bound to the exact binary it was measured on.

## Honest limits (read before relying on this)
- Masking is best-effort and pattern-based, not a guarantee. It can
  still pass: homoglyph keywords, bare encoded secrets with no
  keyword or known prefix, short all-letter values after a space,
  a 5th chained pure-alpha split fragment, pure-lowercase base64
  after `Basic`, novel token formats. Read a package before pasting
  it anywhere.
- No safety claim is made for masking. No <100 ms search claim:
  Latitude synthetic 1000-doc search warm 162/166 ms cold 315 ms
  on win 0b257629f745 (<200 pass, <100 MISS). Daemon 7.0 MB idle
  0.109s/25s=0.436% and 0.172s/25s=0.688% in two windows only; no general <1% claim.
- Clean-install and real-corpus behaviour UNTESTED. Coverage
  UNMEASURED. Setsid race, macOS scan, OCR rotated corpus open.
  Selective omission warning loud only at budget>=500.
- Installer unsigned; Android debug-signed and NOT version-bumped
  (not a 10.2.2 Android build); npm hashes.json still points at
  published 10.2.1 assets until refill at publish — do not label
  either surface 10.2.2.
- BUD02 signed margin-wins: exact-fit T=656 upper=624 preserved
  80.3% loud incomplete, warning says raise budget to at least 759.
  Hint proven exact in oracle case, not a universal guarantee.


## Verdict (Council fills; gate reads this line)
VERDICT: PENDING
