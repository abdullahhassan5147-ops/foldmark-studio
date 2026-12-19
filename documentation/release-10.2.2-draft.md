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
