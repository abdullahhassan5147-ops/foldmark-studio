# Bundled OCR pack (tesseract eng+urd)

## Problem (Latitude, measured)
Tesseract absent on Abdullah's Latitude: images were indexed as
placeholder boilerplate (vision-cost text), silently. Fixed in two
parts: such images are NOT indexed (`ocr_missing` is counted and
warned in CLI human + JSON, daemon `/api/index` JSON, and the web UI
note; they are retried on re-index, never remembered as permanently
skipped), and the Windows build now ships the OCR engine itself so
the missing case is rare instead of default.

## Discovery (code)
Order in `crates/foldmark-core/src/extract.rs` (`tesseract_program`):
1. `$FOLDMARK_TESSERACT` explicit path.
2. Bundled pack beside the executable:
   ```
   ocr/tesseract[.exe]
   ocr/tessdata/eng.traineddata
   ocr/tessdata/urd.traineddata
   ocr/ocr-pack.json   {"sha256": ..., "eng_sha256": ..., "urd_sha256": ...}
   ocr/licenses/...
   ```
   The pack is used **only if** the SHA-256 of the binary **and**
   both tessdata files match `ocr-pack.json`; unpinned, incomplete
   or mismatched packs are refused and discovery falls through to
   PATH. Note: a manifest beside the binary detects corruption, not
   tampering by someone who can write the folder — authenticity
   comes from verifying the installer/zip against the release
   `SHA256SUMS.txt`. `--tessdata-dir ocr/tessdata` is passed so
   eng+urd work without a system install.
3. `tesseract` on PATH.

`ocr_status()` reports `available|missing|disabled` (probed once);
image plans carry `ocr_status` in JSON and loud advice when missing.
OCR runs as `tesseract stdin stdout --psm 6 -l eng+urd` with
`OMP_THREAD_LIMIT=1` unless the user set it: tesseract's OpenMP
build spin-waits catastrophically on contended/low-core machines
(measured in the build VM: >5 min wall vs ~0.5 s CPU for one page).
The bundled binary is built without OpenMP at all.

## The pack (built in release CI)
`tools/build-ocr-pack-windows.sh` cross-compiles a static Windows
x86_64 `tesseract.exe` on the Linux release runner from
SHA-256-pinned upstream sources — no third-party prebuilt binary:

| Component | Version | Licence | Role |
|---|---|---|---|
| tesseract | 5.3.4 | Apache-2.0 | OCR engine (LSTM) |
| leptonica | 1.84.1 | BSD-style | image I/O |
| zlib | 1.3.1 | zlib | PNG compression |
| libpng | 1.6.44 | libpng | PNG input |
| libjpeg-turbo | 3.0.4 | IJG/BSD/zlib | JPEG input |
| tessdata_fast eng+urd | 4.1.0, commit `87416418…` | Apache-2.0 | language data |

Deliberately excluded: `osd.traineddata` (~10.6 MB; Foldmark always
passes `--psm 6`), libtiff/libarchive/libcurl/graphics/OpenMP, and
`-march=native` (`ENABLE_NATIVE=OFF` — CI CPUs have AVX-512, user
laptops may not). The result depends only on Windows system DLLs;
the build script fails if a non-system DLL creeps in. Licence texts
ship in `ocr/licenses/`. tessdata_fast is the smaller/faster data
variant (eng 4,113,088 B, urd 1,398,718 B; hashes identical to
Ubuntu noble's `tesseract-ocr-eng/urd` 1:4.1.0-2) — accuracy is
below the ~23 MB `tessdata_best` eng model; that trade is what
keeps the installer inside its 20 MiB budget.

Measured build (2026-12-19, MinGW 13 cross-build in the dev VM):
`tesseract.exe` 7,344,128 B, depending only on `KERNEL32.dll` +
`msvcrt.dll`; installed `ocr/` tree 12,892,965 B; zip 6,294,274 B;
NSIS installer grows by ~5.0 MB compressed (well inside the
20 MiB installer budget). CI rebuilds from the same pins; the
per-build manifest + release `SHA256SUMS.txt` pin the result.

Shipping shape, all three from the same staging tree:
- **Installer**: optional, default-on NSIS component
  (`-DOCR_DIR=../../dist/ocr-pack`); uninstall removes `ocr\`.
- **Separate asset**: `foldmark-ocr-eng-urd-windows-x64.zip`
  (unzip beside `foldmark.exe`), listed in `SHA256SUMS.txt`.
- **Budget gate** (`packaging/budget-gate.sh`): zip ≤ 16 MiB and
  manifest pins re-verified against zip contents, or the release
  fails. The pack is never inside `foldmark.exe` or the APK.

No download at first run, no network: bundled, PATH, or loud
`ocr_missing`. A future `foldmark ocr install` may fetch the pack
only on explicit user command, verifying the pinned hash from the
release manifest before unpacking; never a silent download.

## Measured (synthetic, no private images)
`tools/ocr-synthetic-test.py` generates English/Urdu/math/table
PNGs locally and OCRs them exactly as Foldmark does. Native
tesseract 5.3.4 + the same tessdata_fast files, contended build VM
(wall times inflated; ~0.5 s CPU/page): English token recall 0.97,
Urdu 0.81 (one line partially garbled, one dropped), math tokens
1.00 but `^` read as `*`, table tokens 0.93 with structure
flattened. The built Windows `tesseract.exe` under Wine scored
English 0.97, Urdu 0.85, math 1.00 tokens (`^`→`*`), table 1.00.
Tesseract eng+urd is not a math OCR engine and `--psm 6`
does not preserve tables; nobody should claim otherwise. Urdu
handwriting is unmeasured and expected to be poor.

## Honest limits
- Windows x64 only for now. Linux/macOS/Android use a system
  tesseract (Fedora spec `Recommends: tesseract`) or loud
  `ocr_missing`.
- Scanned-PDF OCR still needs poppler `pdftoppm` on PATH (not
  bundled); image OCR needs nothing else.
- The pack binary is unsigned, like the installer.
- Not yet measured on the Latitude itself; first install there is
  the gate (index an image folder: no `ocr_missing`, sane CPU/RAM).
