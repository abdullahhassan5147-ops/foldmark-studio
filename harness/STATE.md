# State

Council 3/3 APPROVE-NARROWED 2026-12-19 freeze 61de6e6; publish needs Abdullah go + clean-install smoke. Phase1 narrowed passed.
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
