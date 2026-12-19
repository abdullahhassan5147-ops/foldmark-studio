# Bundled OCR pack (tesseract eng+urd) — design + implemented discovery

## Problem (Latitude, measured)
Tesseract absent on Abdullah's Latitude: images were indexed as
placeholder boilerplate (vision-cost text), silently. Fixed: such
images are NOT indexed; `ocr_missing` is counted and warned in CLI
human + JSON, daemon `/api/index` JSON, and the web UI note. They
are not remembered as permanently skipped, so installing tesseract
and re-indexing retries them.

## Implemented now (code)
Discovery order in `crates/foldmark-core/src/extract.rs`
(`tesseract_program`):
1. `$FOLDMARK_TESSERACT` explicit path.
2. Bundled pack beside the executable:
   ```
   ocr/tesseract[.exe]
   ocr/tessdata/eng.traineddata
   ocr/tessdata/urd.traineddata
   ocr/ocr-pack.json   {"sha256": "<pinned binary hash>", ...}
   ```
   The bundled binary is executed **only if** its SHA-256 matches
   the pinned manifest and both eng+urd tessdata are present;
   unpinned/incomplete/mismatched packs are refused. Note: a
   manifest beside the binary detects corruption, not tampering by
   someone who can write the folder — authenticity comes from
   verifying the whole pack against release SHA256SUMS at install
   and discovery falls through to PATH. `--tessdata-dir ocr/tessdata`
   is passed so eng+urd work without a system install.
3. `tesseract` on PATH.

`ocr_status()` reports `available|missing|disabled` (probed once);
image plans carry `ocr_status` in JSON and loud advice when missing.

## Packaging (next release step, not yet shipped)
- Build/fetch tesseract per platform in release CI (Windows first —
  the Latitude case), strip, include `eng`+`urd` tessdata only
  (~15–25 MB; optional pack, never in the core budget gate).
- CI writes `ocr/ocr-pack.json` with the binary SHA-256 and
  tessdata hashes; hashes also published in release `SHA256SUMS`.
- Installer (NSIS) gains an optional, default-on OCR component;
  portable zip ships `ocr/` beside `foldmark.exe`.
- First-run: no download, no network — bundled or PATH or loud
  `ocr_missing`. A future `foldmark ocr install` may fetch the pack
  only on explicit user command, verifying the pinned hash from the
  signed release manifest before unpacking; never silent download.
- Licence: tesseract Apache-2.0, tessdata Apache-2.0; ship notices
  in `ocr/LICENSE`.

## Honest limits
Pack not yet built/shipped: until then Windows users need a system
tesseract install, and Foldmark says so loudly instead of faking
image indexing. OCR accuracy (esp. Urdu handwriting) unmeasured.
