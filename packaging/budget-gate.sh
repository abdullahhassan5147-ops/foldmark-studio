#!/usr/bin/env bash
# Foldmark budget gate — resource discipline without size panic.
#
# Abdullah 2026-12-19: usability first, go big if needed, try stay
# under 10-20 MB total. Budgets: installer/APK/exe <= 20 MiB soft ceiling,
# Core complete offline; Optional packs are separate downloads and must
# never be bundled into Core artifacts. This gate checks what exists in
# dist/ (and the repo surfaces) and fails loudly on regressions.
# Missing release artifacts FAIL by default. For a dev-only surface
# check set FM_BUDGET_ALLOW_MISSING=1 (explicitly NOT a release pass).
#
# Usage:  bash packaging/budget-gate.sh [dist-dir]
# Waive a specific check with a reason, e.g.:
#   FM_BUDGET_WAIVE="installer: signed build grew, approved in PR #12" \
#     bash packaging/budget-gate.sh dist
# Overrides: FM_MAX_INSTALLER_BYTES, FM_MAX_APK_BYTES, FM_MAX_EXE_BYTES,
#            FM_MAX_HTML_BYTES
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="${1:-$ROOT/dist}"
VERSION="10.2.2"
ANDROID_VERSION="10.2.1"
MAX_INSTALLER="${FM_MAX_INSTALLER_BYTES:-20971520}"  # 20 MiB
MAX_APK="${FM_MAX_APK_BYTES:-20971520}"              # 20 MiB
MAX_EXE="${FM_MAX_EXE_BYTES:-20971520}"              # 20 MiB
MAX_HTML="${FM_MAX_HTML_BYTES:-163840}"              # 160 KiB per surface
WAIVE="${FM_BUDGET_WAIVE:-}"
FAIL=0

note() { printf '%s\n' "$*"; }
waived() { case ",$WAIVE," in *",$1:"?*) return 0;; *) return 1;; esac; }

check_size() { # name path max
  local name="$1" path="$2" max="$3"
  if [ ! -f "$path" ]; then
    if [ "${FM_BUDGET_ALLOW_MISSING:-}" = "1" ]; then
      note "SKIP  $name — not present ($path) [dev allowance, not a release pass]"
    else
      note "FAIL  $name — missing release artifact ($path)"
      FAIL=1
    fi
    return
  fi
  local size
  size=$(stat -c%s "$path" 2>/dev/null || stat -f%z "$path")
  if [ "$size" -le "$max" ]; then
    note "PASS  $name — $size bytes (budget $max)"
  elif waived "$name"; then
    note "WAIVED $name — $size bytes over budget $max (waiver: $WAIVE)"
  else
    note "FAIL  $name — $size bytes exceeds budget $max"
    FAIL=1
  fi
}

check_absent() { # name pattern files...
  local name="$1" pattern="$2"; shift 2
  local _f; for _f in "$@"; do
    if [ ! -e "$_f" ]; then note "FAIL  $name — path missing: $_f"; FAIL=1; return; fi
  done
  grep -RIn -- "$pattern" "$@" >/dev/null 2>&1; local _rc=$?
  if [ "$_rc" -gt 1 ]; then
    note "FAIL  $name — grep error (rc=$_rc)"; FAIL=1; return
  fi
  if [ "$_rc" -eq 0 ]; then
    if waived "$name"; then
      note "WAIVED $name — pattern present (waiver: $WAIVE)"
    else
      note "FAIL  $name — found forbidden pattern: $pattern"
      grep -RIn -- "$pattern" "$@" | head -n 10
      FAIL=1
    fi
  else
    note "PASS  $name"
  fi
}

note "== Foldmark $VERSION budget gate (dist: $DIST) =="
check_size installer "$DIST/Foldmark-Studio-$VERSION-Setup.exe" "$MAX_INSTALLER"
note "APK excluded from 10.2.2 per Council; Android remains $ANDROID_VERSION on v$ANDROID_VERSION"
if ls "$DIST"/*.apk >/dev/null 2>&1; then note "FAIL apk present in 10.2.2 dist"; FAIL=1; fi
check_size exe       "$DIST/foldmark.exe"                       "$MAX_EXE"
check_size ui-html   "$ROOT/ui/index.html"                      "$MAX_HTML"
check_size site-html "$ROOT/docs/index.html"                    "$MAX_HTML"
check_size demo-html "$ROOT/docs/demo.html"                     "$MAX_HTML"
check_size mobile-html "$ROOT/mobile/index.html"               "$MAX_HTML"
check_size source-zip "$DIST/foldmark-studio-$VERSION-source.zip" 52428800
check_size sha256sums "$DIST/SHA256SUMS.txt" 1048576
# Linux/macOS tarballs (same 20 MiB Core ceiling as exe/installer/APK).
# Missing tarballs FAIL a release run like every other asset above;
# FM_BUDGET_ALLOW_MISSING=1 remains the explicit dev-only allowance.
check_size linux-tarball    "$DIST/foldmark-studio-$VERSION-linux-x86_64.tar.gz"  "$MAX_EXE"
check_size macos-arm64-tarball "$DIST/foldmark-studio-$VERSION-macos-arm64.tar.gz" "$MAX_EXE"
check_size macos-x86_64-tarball "$DIST/foldmark-studio-$VERSION-macos-x86_64.tar.gz" "$MAX_EXE"

# Correct loopback only (a wrong-loopback typo shipped in surfaces once).
check_absent loopback-typo "128\.0\.0\.1" \
  "$ROOT/ui" "$ROOT/docs" "$ROOT/README.md" "$ROOT/SUPPORT.md" \
  "$ROOT/documentation" "$ROOT/integrations" "$ROOT/packaging" "$ROOT/android/app"

# No Hindi/Devanagari in surfaces (Urdu is welcome; Hindi is not, per user).
if python3 - "$ROOT" <<'PY'
import pathlib, sys
root = pathlib.Path(sys.argv[1])
bad = []
for d in ["ui", "docs", "documentation", "integrations"]:
    for p in (root / d).rglob("*"):
        if p.is_file() and p.suffix in {".html", ".md", ".js", ".json"}:
            t = p.read_text(errors="ignore")
            if any("\u0900" <= ch <= "\u097f" for ch in t):
                bad.append(str(p.relative_to(root)))
print("\n".join(bad))
sys.exit(1 if bad else 0)
PY
then
  note "PASS  no-devanagari"
else
  note "FAIL  no-devanagari — Devanagari found in surfaces above"
  FAIL=1
fi

# Version consistency in packaging/android surfaces.
for f in "$ROOT/packaging/release-workflow.yml" \
         "$ROOT/packaging/windows/foldmark.nsi"; do
  if grep -q "$VERSION" "$f"; then
    note "PASS  version $VERSION in ${f#"$ROOT"/}"
  else
    note "FAIL  version $VERSION missing in ${f#"$ROOT"/}"
    FAIL=1
  fi
done

# Android version stays separate.
if grep -q "$ANDROID_VERSION" "$ROOT/android/build-apk.sh"; then note "PASS android version $ANDROID_VERSION"; else note "FAIL android version"; FAIL=1; fi
# Zero-permission APK check only if an APK is present (excluded above).
APK="$DIST/foldmark-studio-$ANDROID_VERSION.apk"
AAPT2="$(command -v aapt2 || true)"
if [ -z "$AAPT2" ] && [ -n "${ANDROID_HOME:-}" ]; then
  AAPT2=$(ls "$ANDROID_HOME"/build-tools/*/aapt2 2>/dev/null | sort | tail -n 1)
fi
if [ -f "$APK" ]; then
  if [ -z "$AAPT2" ] || [ ! -x "$AAPT2" ]; then
    note "FAIL  apk-permissions — aapt2 not available to verify zero permissions"
    FAIL=1
  elif ! PERMS_OUT="$("$AAPT2" dump permissions "$APK")"; then
    note "FAIL  apk-permissions — aapt2 dump permissions failed"
    FAIL=1
  elif printf '%s' "$PERMS_OUT" | grep -q "uses-permission"; then
    note "FAIL  apk-permissions — APK declares permissions; must be zero"
    FAIL=1
  else
    note "PASS  apk-permissions — zero permissions"
  fi
elif true; then
  note "SKIP  apk-permissions — APK excluded from 10.2.2 per Council"
else
  note "FAIL  apk-permissions — APK missing"
  FAIL=1
fi

# The MiniLM smart pack ships as a SEPARATE optional asset (9.1), never
# inside Core artifacts. If present it must match the pinned hash/size.
PACK="$DIST/foldmark-minilm-l6-v2.fmpack"
if [ -f "$PACK" ]; then
  PSIZE=$(stat -c%s "$PACK" 2>/dev/null || stat -f%z "$PACK")
  PSHA=$(sha256sum "$PACK" | cut -d' ' -f1)
  if [ "$PSIZE" = "23252641" ] && [ "$PSHA" = "deb41cf53184d934520db54577187ea582c1aadb101b32ed95dc359a2e9e8164" ]; then
    note "PASS  smart-pack — pinned MiniLM pack ($PSIZE bytes)"
  else
    note "FAIL  smart-pack — size/hash mismatch ($PSIZE bytes, $PSHA)"
    FAIL=1
  fi
else
  if [ "${FM_BUDGET_ALLOW_MISSING:-}" = "1" ]; then
    note "SKIP  smart-pack — pack asset not present [dev allowance]"
  else
    note "FAIL  smart-pack — pack asset missing (release asset)"
    FAIL=1
  fi
fi

# Multilingual pack: separate optional asset, pinned hash/size (10.0).
MPACK="$DIST/foldmark-multilingual-l12.fmpack"
if [ -f "$MPACK" ]; then
  MSIZE=$(stat -c%s "$MPACK" 2>/dev/null || stat -f%z "$MPACK")
  MSHA=$(sha256sum "$MPACK" | cut -d' ' -f1)
  if [ "$MSIZE" = "42550799" ] && [ "$MSHA" = "507a1ddd92ddb567e196365fd5453880c106af2736e9b9acaf92fc354ecb1d33" ]; then
    note "PASS  multilingual-pack — pinned pack ($MSIZE bytes)"
  else
    note "FAIL  multilingual-pack — size/hash mismatch ($MSIZE bytes, $MSHA)"
    FAIL=1
  fi
else
  if [ "${FM_BUDGET_ALLOW_MISSING:-}" = "1" ]; then
    note "SKIP  multilingual-pack — pack asset not present [dev allowance]"
  else
    note "FAIL  multilingual-pack — pack asset missing (release asset)"
    FAIL=1
  fi
fi

# OCR pack: separate release asset (also the installer's default-on
# component). Must exist, fit its budget, and its ocr-pack.json pins
# must match the files inside the zip — the same check Foldmark does
# at runtime before executing the bundled tesseract.
OCRPACK="$DIST/foldmark-ocr-eng-urd-windows-x64.zip"
if [ -f "$OCRPACK" ]; then
  check_size ocr-pack "$OCRPACK" 16777216
  if python3 - "$OCRPACK" <<'PYEOF'
import hashlib, json, sys, zipfile
z = zipfile.ZipFile(sys.argv[1])
names = set(z.namelist())
need = {"ocr/tesseract.exe", "ocr/tessdata/eng.traineddata",
        "ocr/tessdata/urd.traineddata", "ocr/ocr-pack.json",
        "ocr/licenses/tesseract-LICENSE.txt",
        "ocr/licenses/tessdata-LICENSE.txt"}
missing = need - names
if missing:
    print("ocr-pack missing:", sorted(missing)); sys.exit(1)
m = json.loads(z.read("ocr/ocr-pack.json"))
for key, name in [("sha256", "ocr/tesseract.exe"),
                  ("eng_sha256", "ocr/tessdata/eng.traineddata"),
                  ("urd_sha256", "ocr/tessdata/urd.traineddata")]:
    got = hashlib.sha256(z.read(name)).hexdigest()
    if got != m.get(key):
        print(f"ocr-pack pin mismatch {key}: {got} != {m.get(key)}")
        sys.exit(1)
print("ocr-pack manifest pins verified")
PYEOF
  then
    note "PASS  ocr-pack-manifest — binary+eng+urd pins match zip contents"
  else
    note "FAIL  ocr-pack-manifest — pins do not match zip contents"
    FAIL=1
  fi
elif [ "${FM_BUDGET_ALLOW_MISSING:-}" = "1" ]; then
  note "SKIP  ocr-pack — pack asset not present [dev allowance]"
else
  note "FAIL  ocr-pack — pack asset missing (release asset)"
  FAIL=1
fi

# Packs must never be bundled inside Core artifacts.
#
# A pack FILENAME inside foldmark.exe is a reference, not bundled data:
# the binary legitimately names the packs for discovery
# (dir.join("foldmark-minilm-l6-v2.fmpack")), install prompts, and the
# UI install instructions. Grepping for the filename therefore false-
# positives on every correct build. Bundled data is proved instead by
# pack PAYLOAD bytes, which a reference cannot contain:
#   1. the exact pack-manifest header block (manifest text as written
#      by tools/make-*-pack.py; the exe holds the individual key/value
#      strings, never this contiguous block), and
#   2. when the pinned pack assets are present in dist (required for a
#      release, hash-verified above), 2 KiB slices of the actual pack
#      files every 1 MiB across each pack (any contiguous bundled
#      chunk over ~1 MiB therefore contains a needle).
# Containers are checked at entry level too: APK (zip) and tarball
# entries are listed and decompressed before scanning, and any
# *.fmpack entry fails outright. For the NSIS installer, whose payload
# is compressed, the payload file list in
# packaging/windows/foldmark.nsi must not name a pack, and if 7z is
# available its entry list is checked too. Together with the 20 MiB
# Core ceiling (packs are 23.3/42.6 MB), a bundled pack cannot pass
# silently. No waiver: this check ignores FM_BUDGET_WAIVE by design.
if python3 - "$DIST" "$VERSION" "$ROOT" <<'PYEOF'
import pathlib, subprocess, sys, tarfile, zipfile

dist, version, root = pathlib.Path(sys.argv[1]), sys.argv[2], pathlib.Path(sys.argv[3])
artifacts = [
    dist / f"Foldmark-Studio-{version}-Setup.exe",
    dist / "foldmark.exe",
    dist / f"foldmark-studio-{version}.apk",
    dist / f"foldmark-studio-{version}-linux-x86_64.tar.gz",
    dist / f"foldmark-studio-{version}-macos-arm64.tar.gz",
    dist / f"foldmark-studio-{version}-macos-x86_64.tar.gz",
]
# Exact manifest blocks from tools/make-minilm-pack.py /
# make-multilingual-pack.py. Contiguous pack data, not a reference.
needles = [
    (b"foldmark-pack-manifest = 1\n"
     b"model_id = all-minilm-l6-v2-int8\n"
     b"file = foldmark-minilm-l6-v2.fmpack\n"
     b"license = Apache-2.0\n"
     b"dim = 384\n"
     b"source_model_sha256 = 53aa51172d142c89d9012cce15ae4d6cc0ca6895895114379cacb4fab128d9db\n"),
    (b"foldmark-pack-manifest = 2\n"
     b"model_id = paraphrase-multilingual-minilm-l12-v2-pruned-int8\n"
     b"file = foldmark-multilingual-l12.fmpack\n"
     b"license = Apache-2.0\n"
     b"dim = 384\n"
     b"layers = 12\n"
     b"tokenizer = sentencepiece-unigram\n"),
]
for pack_name in ("foldmark-minilm-l6-v2.fmpack",
                  "foldmark-multilingual-l12.fmpack"):
    pack = dist / pack_name
    if pack.is_file():
        data = pack.read_bytes()
        for off in range(0, len(data) - 2048, 1024 * 1024):
            needles.append(data[off:off + 2048])
        needles.append(data[-2048:])

def scan(label, blob):
    for needle in needles:
        at = blob.find(needle)
        if at >= 0:
            print(f"FAIL  pack-not-bundled — pack payload ({len(needle)} bytes "
                  f"at offset {at}) found in {label}")
            return False
    return True

ok = True
checked = 0
for art in artifacts:
    if not art.is_file():
        continue  # missing artifacts already FAIL above (or dev SKIP)
    checked += 1
    if not scan(str(art), art.read_bytes()):
        ok = False
    if zipfile.is_zipfile(art):  # APK: entries, decompressed
        with zipfile.ZipFile(art) as z:
            for info in z.infolist():
                if info.filename.lower().endswith(".fmpack"):
                    print(f"FAIL  pack-not-bundled — pack entry "
                          f"{info.filename} inside {art}")
                    ok = False
                elif info.file_size > 128 * 1024 * 1024:
                    print(f"FAIL  pack-not-bundled — entry {info.filename} "
                          f"in {art} too large to verify "
                          f"({info.file_size} bytes decompressed)")
                    ok = False
                elif not scan(f"{art}!{info.filename}", z.read(info)):
                    ok = False
    elif tarfile.is_tarfile(art):  # tarballs: entries, decompressed
        with tarfile.open(art) as tf:
            for member in tf.getmembers():
                if member.name.lower().endswith(".fmpack"):
                    print(f"FAIL  pack-not-bundled — pack entry "
                          f"{member.name} inside {art}")
                    ok = False
                elif member.isfile() and member.size > 128 * 1024 * 1024:
                    print(f"FAIL  pack-not-bundled — entry {member.name} "
                          f"in {art} too large to verify "
                          f"({member.size} bytes decompressed)")
                    ok = False
                elif member.isfile():
                    extracted = tf.extractfile(member)
                    if extracted is not None and not scan(
                            f"{art}!{member.name}", extracted.read()):
                        ok = False

# NSIS payload list must not name a pack (installer payload is
# compressed, so raw scanning alone cannot see its file list).
nsi = root / "packaging" / "windows" / "foldmark.nsi"
if nsi.is_file():
    for line in nsi.read_text(errors="ignore").splitlines():
        stripped = line.strip()
        if stripped.lower().startswith("file") and ".fmpack" in stripped.lower():
            print(f"FAIL  pack-not-bundled — NSIS payload includes a pack: {stripped}")
            ok = False

# If 7z can list the installer, its entry names must not include a pack.
installer = artifacts[0]
seven = next((c for c in ("7z", "7zz") if subprocess.run(
    ["which", c], capture_output=True).returncode == 0), None)
if installer.is_file() and seven:
    listing = subprocess.run([seven, "l", "-slt", str(installer)],
                             capture_output=True, text=True)
    if listing.returncode == 0 and ".fmpack" in listing.stdout.lower():
        print(f"FAIL  pack-not-bundled — pack entry listed inside {installer}")
        ok = False

if ok and checked:
    print(f"PASS  pack-not-bundled — no pack payload in {checked} core "
          f"artifact(s); filename references are not bundled data")
elif ok:
    print("SKIP  pack-not-bundled — no core artifacts present to check")
sys.exit(0 if ok else 1)
PYEOF
then
  :
else
  FAIL=1
fi

# No tier picker in shipped surfaces (packs are a ledger list, 10.0).
check_absent tier-picker 'name="fm-tier"' "$ROOT/ui" "$ROOT/docs" "$ROOT/mobile"

if [ "$FAIL" -ne 0 ]; then
  note "Budget gate FAILED. Fix it, or waive explicitly with FM_BUDGET_WAIVE=name:reason."
  exit 1
fi
note "Budget gate passed."
