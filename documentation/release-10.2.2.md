# Foldmark Studio 10.2.2 — narrowed hardening patch

Narrowed hardening patch. No new features. Council 3/3
APPROVE-NARROWED; Abdullah go-ahead 2026-12-19. Published as Latest
2026-12-20 after clean-install smoke of the exact release assets
passed on Linux and Windows (Latitude) and SHA256SUMS verification
passed 9/9; rollback is 10.2.1. BUD02 margin-wins signed by Abdullah
2026-12-19.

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
- Packaging: the six store/extension PNG icons are also stored as
  `.b64` text (like the Windows `.ico.b64`) and restored/verified
  byte-for-byte by the consistency gate, so text-only checkouts and
  CI no longer fail on missing icons.
- Packaging: the OCR pack build sets CMake's policy floor to 3.5
  (`CMAKE_POLICY_VERSION_MINIMUM`), because pinned leptonica
  declares CMake 3.1.3 and CMake 4 refuses policy versions below
  3.5; the consistency gate now guards this flag.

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
- Clean-install smoke of the exact release assets passed on Linux
  and Windows (Latitude): fresh home, version/index/search/convert,
  secret masked, doctor healthy; SHA256SUMS verified 9/9.
  Real-corpus behaviour UNTESTED. Coverage UNMEASURED. Setsid race,
  macOS scan, OCR rotated corpus open. Selective omission warning
  loud only at budget>=500.
- Installer unsigned; Android is excluded from 10.2.2 and remains 10.2.1 on the
  v10.2.1 release (debug-signed, not a 10.2.2 Android build);
  npm remains 10.2.1 pointing at published 10.2.1 assets, not
  refilled in this one-channel release — neither surface is
  labelled 10.2.2.
- BUD02 signed margin-wins: exact-fit T=656 upper=624 preserved
  80.3% loud incomplete, warning says raise budget to at least 759.
  Hint proven exact in oracle case, not a universal guarantee.
- New classic seal logo (approved design) wired into app, browser,
  VS Code, Obsidian, Android launcher, store and Windows icons.
