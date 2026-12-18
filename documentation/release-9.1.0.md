# Foldmark Studio 9.1.0

The smart pack is real. 9.1 bundles a dependency-free MiniLM BERT
runtime; the optional model pack adds dense neural retrieval to
Goal and Search, fully offline, verified against pinned hashes.

## Highlights

- **MiniLM smart pack.** Download `foldmark-minilm-l6-v2.fmpack`
  (23.3 MB, Apache-2.0 sentence-transformers/all-MiniLM-L6-v2,
  int8-quantized, SHA-256 pinned in the binary) and run
  `foldmark pack install foldmark-minilm-l6-v2.fmpack`. Dense
  vectors fuse with BM25 + concept retrieval; receipts and search
  reasons say when dense matching contributed. `foldmark pack test`
  shows paraphrase vs unrelated cosines. Nothing downloads
  automatically; Core works exactly as before without the pack.
  Measured on our VM: ~44 ms per embedding; int8 cosines match the
  fp32 reference within ~0.003 on test sentences.
- **Eval 248/248.** The sole 9.0 failure (`waqt ki qadar → schedule`)
  is fixed (Roman-Urdu concept expansion), and 48 hand-written
  realistic questions over student-life documents were added.
  Multilingual is now 30/30, human-style 48/48. See EVAL.md.
- **OCR and images.** Local tesseract OCR now runs automatically
  when tesseract is installed (eng+urd, `FOLDMARK_OCR=0` disables);
  scanned PDFs fall back to pdftoppm + tesseract (20-page cap) with
  an honest error otherwise. Images report an estimated vision-token
  cost and downscale advice. Images are never uploaded.
- **Code-signing policy** published in the README (SignPath
  Foundation route; application is a maintainer action). Android
  release-signing readiness: build script accepts a maintainer
  keystore via environment; no release key is generated silently.
- UI: Smart tier card now describes the real pack and install
  command; version surfaces updated to 9.1.

## Downloads

- `Foldmark-Studio-9.1.0-Setup.exe` — Windows installer (unsigned;
  SmartScreen may warn — verify against `SHA256SUMS.txt`).
- `foldmark.exe` — portable Windows binary.
- `foldmark-studio-9.1.0.apk` — Android, zero permissions,
  debug-signed sideload (not Play Store).
- `foldmark-minilm-l6-v2.fmpack` — optional smart pack (23.3 MB).
- `foldmark-studio-9.1.0-source.zip` — source.
- `SHA256SUMS.txt` — checksums for all of the above.

## Honest limits

MiniLM is English-first; Urdu dense retrieval needs the planned
multilingual Pro pack (concept/BM25 Urdu support is unchanged).
Android remains debug-signed and the Windows installer unsigned
until maintainer signing steps complete. No real Galaxy A12 timing
yet. Shared vaults/sync/stores remain future phases.

Built with AI assistance, disclosed plainly. Support: GitHub Issues
or the complaints form in the app/website — genuine reports are
verified and fixed fast.
