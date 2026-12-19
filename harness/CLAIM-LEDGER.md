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
| C-022 | 10.2.2 claim scope is ONLY C-021 + C-022; C-001..C-020 are historical rows bound to older binaries and do NOT transfer to fcbccd3714ef/0b257629f745. Narrowed notes exact text in documentation/release-10.2.2-draft.md included in packet. Idle corrected 0.436% + second window 0.688%, two windows only. | fcbccd3714ef packet/notes |
