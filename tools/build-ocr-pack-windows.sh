#!/usr/bin/env bash
# Build the bundled Windows OCR pack (tesseract eng+urd) from pinned
# upstream sources, cross-compiled static with MinGW on Linux.
#
# Output (in $1, default dist/):
#   foldmark-ocr-eng-urd-windows-x64.zip   separate release asset;
#                                          unzip beside foldmark.exe
#   ocr-pack/ocr/...                       staging tree the NSIS
#                                          installer includes via
#                                          -DOCR_DIR=../../dist/ocr-pack
# Layout matches discovery in crates/foldmark-core/src/extract.rs:
#   ocr/tesseract.exe
#   ocr/tessdata/{eng,urd}.traineddata   (tessdata_fast, Apache-2.0)
#   ocr/ocr-pack.json                    SHA-256 pins for all three
#   ocr/licenses/...                     upstream licence texts
# Foldmark executes the bundled binary only if every pin matches.
#
# Every download is SHA-256 pinned below and verified before use.
# tessdata_fast eng/urd hashes also match Ubuntu noble's
# tesseract-ocr-eng/urd 1:4.1.0-2 packages (checked 2026-12-19).
# No osd.traineddata: Foldmark always passes --psm 6, and osd alone
# is ~10.6 MB. No libtiff/libarchive/libcurl/OpenMP/graphics: PNG +
# JPEG input only, no extra DLLs, no libgomp.
#
# Requires: curl, tar, cmake, python3, x86_64-w64-mingw32-{gcc,g++,
# strip,objdump} (apt: gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64).
# ENABLE_NATIVE is OFF: CI CPUs have AVX-512, user laptops may not.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="${1:-$ROOT/dist}"
WORK="${OCR_WORK:-/tmp/foldmark-ocr-build}"
PREFIX="$WORK/prefix"
SRC="$WORK/src"
JOBS="${OCR_JOBS:-$(nproc 2>/dev/null || echo 2)}"
mkdir -p "$DIST" "$SRC" "$PREFIX"

TESSDATA_COMMIT="87416418657359cb625c412a48b6e1d6d41c29bd"
# name|url|sha256
DOWNLOADS=(
  "zlib-1.3.1.tar.gz|https://github.com/madler/zlib/releases/download/v1.3.1/zlib-1.3.1.tar.gz|9a93b2b7dfdac77ceba5a558a580e74667dd6fede4585b91eefb60f03b72df23"
  "libpng-1.6.44.tar.gz|https://github.com/pnggroup/libpng/archive/refs/tags/v1.6.44.tar.gz|0ef5b633d0c65f780c4fced27ff832998e71478c13b45dfb6e94f23a82f64f7c"
  "libjpeg-turbo-3.0.4.tar.gz|https://github.com/libjpeg-turbo/libjpeg-turbo/releases/download/3.0.4/libjpeg-turbo-3.0.4.tar.gz|99130559e7d62e8d695f2c0eaeef912c5828d5b84a0537dcb24c9678c9d5b76b"
  "leptonica-1.84.1.tar.gz|https://github.com/DanBloomberg/leptonica/releases/download/1.84.1/leptonica-1.84.1.tar.gz|2b3e1254b1cca381e77c819b59ca99774ff43530209b9aeb511e1d46588a64f6"
  "tesseract-5.3.4.tar.gz|https://github.com/tesseract-ocr/tesseract/archive/refs/tags/5.3.4.tar.gz|141afc12b34a14bb691a939b4b122db0d51bd38feda7f41696822bacea7710c7"
  "eng.traineddata|https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/$TESSDATA_COMMIT/eng.traineddata|7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2"
  "urd.traineddata|https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/$TESSDATA_COMMIT/urd.traineddata|62e8250ce2a994106e313a82e26a516a39e2cf159d0ce3c5b5008387fd0d555f"
  "tessdata-LICENSE|https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/$TESSDATA_COMMIT/LICENSE|"
)
for entry in "${DOWNLOADS[@]}"; do
  IFS='|' read -r name url sha <<<"$entry"
  if [ -n "$sha" ] && [ -f "$SRC/$name" ] \
     && echo "$sha  $SRC/$name" | sha256sum -c - >/dev/null 2>&1; then
    echo "cached  $name (sha256 ok)"
  else
    echo "fetch   $name"
    curl --fail -sL -o "$SRC/$name.tmp" "$url"
    mv "$SRC/$name.tmp" "$SRC/$name"
    if [ -n "$sha" ]; then echo "$sha  $SRC/$name" | sha256sum -c -; fi
  fi
done
# Licence text is not hash-pinned (it is not executed); still require
# it to actually be the Apache-2.0 text, not an error page.
grep -q "Apache License" "$SRC/tessdata-LICENSE"

for t in zlib-1.3.1 libpng-1.6.44 libjpeg-turbo-3.0.4 leptonica-1.84.1 tesseract-5.3.4; do
  [ -d "$SRC/$t" ] || tar --no-same-owner -xzf "$SRC/$t.tar.gz" -C "$SRC"
done

cat > "$WORK/toolchain-mingw.cmake" <<EOF
set(CMAKE_SYSTEM_NAME Windows)
set(CMAKE_SYSTEM_PROCESSOR x86_64)
set(CMAKE_C_COMPILER x86_64-w64-mingw32-gcc)
set(CMAKE_CXX_COMPILER x86_64-w64-mingw32-g++)
set(CMAKE_RC_COMPILER x86_64-w64-mingw32-windres)
set(CMAKE_FIND_ROOT_PATH "$PREFIX")
set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)
set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_PACKAGE ONLY)
set(CMAKE_FIND_LIBRARY_SUFFIXES ".a")
EOF

build() { # name source-dir extra-cmake-args...
  local name="$1" src="$2"; shift 2
  echo "== build $name"
  # Pinned leptonica 1.84.1 declares cmake_minimum_required(3.1.3).
  # CMake 4 removed compatibility below 3.5 and errors at configure
  # time. CMAKE_POLICY_VERSION_MINIMUM is CMake's external override
  # for exactly this: it raises the policy floor to 3.5 without
  # patching hash-pinned upstream sources. Older CMake ignores it.
  cmake -S "$src" -B "$WORK/build-$name" \
    -DCMAKE_POLICY_VERSION_MINIMUM=3.5 \
    -DCMAKE_TOOLCHAIN_FILE="$WORK/toolchain-mingw.cmake" \
    -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_INSTALL_PREFIX="$PREFIX" \
    -DCMAKE_PREFIX_PATH="$PREFIX" \
    -DBUILD_SHARED_LIBS=OFF \
    -DCMAKE_C_FLAGS="-O2" -DCMAKE_CXX_FLAGS="-O2" \
    "$@" >/dev/null
  cmake --build "$WORK/build-$name" -j"$JOBS" >/dev/null
  cmake --install "$WORK/build-$name" >/dev/null
  # Static only: a stray DLL/import-lib in the prefix would silently
  # become a runtime dependency on the user's machine.
  find "$PREFIX" -name '*.dll' -o -name '*.dll.a' | while read -r f; do
    echo "removing non-static artifact: $f"; rm -f "$f"
  done
}

build zlib "$SRC/zlib-1.3.1"
# zlib installs libzlibstatic.a on MinGW; give FindZLIB the name it
# searches for so libpng/leptonica link the static archive.
if [ -f "$PREFIX/lib/libzlibstatic.a" ] && [ ! -f "$PREFIX/lib/libz.a" ]; then
  cp "$PREFIX/lib/libzlibstatic.a" "$PREFIX/lib/libz.a"
fi
build libpng "$SRC/libpng-1.6.44" \
  -DPNG_SHARED=OFF -DPNG_STATIC=ON -DPNG_TESTS=OFF -DPNG_TOOLS=OFF \
  -DZLIB_ROOT="$PREFIX"
# WITH_SIMD=OFF: no nasm requirement in CI; JPEG decode is not the
# bottleneck next to LSTM OCR.
build libjpeg-turbo "$SRC/libjpeg-turbo-3.0.4" \
  -DENABLE_SHARED=OFF -DENABLE_STATIC=ON -DWITH_TURBOJPEG=OFF \
  -DWITH_SIMD=OFF -DWITH_JPEG8=ON
build leptonica "$SRC/leptonica-1.84.1" \
  -DENABLE_ZLIB=ON -DENABLE_PNG=ON -DENABLE_JPEG=ON \
  -DENABLE_GIF=OFF -DENABLE_TIFF=OFF -DENABLE_WEBP=OFF \
  -DENABLE_OPENJPEG=OFF -DBUILD_PROG=OFF -DSW_BUILD=OFF
# Tesseract links -lWs2_32 (capital W); MinGW ships libws2_32.a and
# Linux filesystems are case-sensitive, so provide the capitalised
# name in the prefix and put the prefix on the linker search path.
WS2="$(x86_64-w64-mingw32-gcc -print-file-name=libws2_32.a)"
[ -f "$WS2" ] && ln -sf "$WS2" "$PREFIX/lib/libWs2_32.a"
# LEPT_TIFF_RESULT=1: try_run() cannot execute a Windows binary while
# cross-compiling; leptonica above is built without TIFF, so the
# probe's honest result is "no TIFF" (1), not a guess.
build tesseract "$SRC/tesseract-5.3.4" \
  -DBUILD_TRAINING_TOOLS=OFF -DBUILD_TESTS=OFF \
  -DGRAPHICS_DISABLED=ON -DDISABLE_CURL=ON -DDISABLE_ARCHIVE=ON \
  -DDISABLE_TIFF=ON -DOPENMP_BUILD=OFF -DENABLE_NATIVE=OFF -DSW_BUILD=OFF \
  -DINSTALL_CONFIGS=OFF -DLEPT_TIFF_RESULT=1 \
  -DCMAKE_EXE_LINKER_FLAGS="-static -static-libgcc -static-libstdc++ -Wl,--no-insert-timestamp -L$PREFIX/lib"

EXE="$PREFIX/bin/tesseract.exe"
[ -f "$EXE" ] || { echo "FAIL: $EXE not built"; exit 1; }
x86_64-w64-mingw32-strip "$EXE"
echo "== DLL dependencies (must be Windows system DLLs only)"
DLLS="$(x86_64-w64-mingw32-objdump -p "$EXE" | awk '/DLL Name:/ {print $3}')"
echo "$DLLS"
if echo "$DLLS" | grep -qiE 'libgcc|libstdc|libwinpthread|zlib|libpng|libjpeg|lept|tesseract|libgomp'; then
  echo "FAIL: non-system DLL dependency above"; exit 1
fi

STAGE="$DIST/ocr-pack"
rm -rf "$STAGE"
mkdir -p "$STAGE/ocr/tessdata" "$STAGE/ocr/licenses"
cp "$EXE" "$STAGE/ocr/tesseract.exe"
cp "$SRC/eng.traineddata" "$SRC/urd.traineddata" "$STAGE/ocr/tessdata/"
cp "$SRC/tesseract-5.3.4/LICENSE" "$STAGE/ocr/licenses/tesseract-LICENSE.txt"
cp "$SRC/tessdata-LICENSE" "$STAGE/ocr/licenses/tessdata-LICENSE.txt"
cp "$SRC/leptonica-1.84.1/leptonica-license.txt" "$STAGE/ocr/licenses/leptonica-license.txt"
cp "$SRC/zlib-1.3.1/LICENSE" "$STAGE/ocr/licenses/zlib-LICENSE.txt"
cp "$SRC/libpng-1.6.44/LICENSE" "$STAGE/ocr/licenses/libpng-LICENSE.txt"
cp "$SRC/libjpeg-turbo-3.0.4/LICENSE.md" "$STAGE/ocr/licenses/libjpeg-turbo-LICENSE.md"

python3 - "$STAGE" "$DIST/foldmark-ocr-eng-urd-windows-x64.zip" <<'PY'
import hashlib, json, pathlib, sys, zipfile
stage, zippath = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
def sha(p): return hashlib.sha256(p.read_bytes()).hexdigest()
ocr = stage / "ocr"
# "sha256" (the binary pin) MUST stay first: discovery parses the
# first "sha256" value as the binary hash (extract.rs).
manifest = {
    "sha256": sha(ocr / "tesseract.exe"),
    "eng_sha256": sha(ocr / "tessdata/eng.traineddata"),
    "urd_sha256": sha(ocr / "tessdata/urd.traineddata"),
    "name": "foldmark-ocr-eng-urd",
    "platform": "windows-x64",
    "tesseract_version": "5.3.4",
    "leptonica_version": "1.84.1",
    "tessdata": "tessdata_fast 4.1.0 (eng+urd, Apache-2.0)",
    "bytes": {str(p.relative_to(ocr)): p.stat().st_size
              for p in sorted(ocr.rglob("*")) if p.is_file()},
}
(ocr / "ocr-pack.json").write_text(json.dumps(manifest, indent=2) + "\n")
with zipfile.ZipFile(zippath, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    for p in sorted(stage.rglob("*")):
        if p.is_file():
            info = zipfile.ZipInfo(str(p.relative_to(stage)),
                                   date_time=(2026, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            z.writestr(info, p.read_bytes())
print(json.dumps(manifest, indent=2))
print(f"zip: {zippath} {zippath.stat().st_size} bytes "
      f"sha256={sha(zippath)}")
PY
echo "OCR pack built: $DIST/foldmark-ocr-eng-urd-windows-x64.zip"
echo "installer staging: $STAGE (makensis -DOCR_DIR=../../dist/ocr-pack)"
