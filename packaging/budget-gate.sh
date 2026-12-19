#!/usr/bin/env bash
# Foldmark 10.0 budget gate — resource discipline without size panic.
#
# Abdullah 2026-12-19: usability first, go big if needed, try stay
# under 10-20 MB total. Budgets: installer/APK/exe <= 20 MiB soft ceiling,
# Core complete offline; Optional packs are separate downloads and must
# never be bundled into Core artifacts. This gate checks what exists in
# dist/ (and the repo surfaces) and fails loudly on regressions.
# Missing artifacts are reported as SKIP, not silently passed, so a
# release run that forgot the APK cannot look green.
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
VERSION="10.2.0"
MAX_INSTALLER="${FM_MAX_INSTALLER_BYTES:-20971520}"  # 20 MiB
MAX_APK="${FM_MAX_APK_BYTES:-20971520}"              # 20 MiB
MAX_EXE="${FM_MAX_EXE_BYTES:-20971520}"              # 20 MiB
MAX_HTML="${FM_MAX_HTML_BYTES:-163840}"              # 160 KiB per surface
WAIVE="${FM_BUDGET_WAIVE:-}"
FAIL=0

note() { printf '%s\n' "$*"; }
waived() { case ",$WAIVE," in *",$1:"*|*",$1,"*) return 0;; *) return 1;; esac; }

check_size() { # name path max
  local name="$1" path="$2" max="$3"
  if [ ! -f "$path" ]; then
    note "SKIP  $name — not present ($path)"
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
  if grep -RIn -- "$pattern" "$@" >/dev/null 2>&1; then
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
check_size apk       "$DIST/foldmark-studio-$VERSION.apk"       "$MAX_APK"
check_size exe       "$DIST/foldmark.exe"                       "$MAX_EXE"
check_size ui-html   "$ROOT/ui/index.html"                      "$MAX_HTML"
check_size site-html "$ROOT/docs/index.html"                    "$MAX_HTML"
check_size demo-html "$ROOT/docs/demo.html"                     "$MAX_HTML"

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
         "$ROOT/packaging/windows/foldmark.nsi" \
         "$ROOT/android/build-apk.sh"; do
  if grep -q "$VERSION" "$f"; then
    note "PASS  version $VERSION in ${f#"$ROOT"/}"
  else
    note "FAIL  version $VERSION missing in ${f#"$ROOT"/}"
    FAIL=1
  fi
done

# Zero-permission APK, when both the APK and aapt2 are available.
APK="$DIST/foldmark-studio-$VERSION.apk"
AAPT2="$(command -v aapt2 || true)"
if [ -z "$AAPT2" ] && [ -n "${ANDROID_HOME:-}" ]; then
  AAPT2=$(ls "$ANDROID_HOME"/build-tools/*/aapt2 2>/dev/null | sort | tail -n 1)
fi
if [ -f "$APK" ] && [ -n "$AAPT2" ] && [ -x "$AAPT2" ]; then
  if "$AAPT2" dump permissions "$APK" | grep -q "uses-permission"; then
    note "FAIL  apk-permissions — APK declares permissions; must be zero"
    FAIL=1
  else
    note "PASS  apk-permissions — zero permissions"
  fi
else
  note "SKIP  apk-permissions — APK or aapt2 not available here"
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
  note "SKIP  smart-pack — pack asset not present"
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
  note "SKIP  multilingual-pack — pack asset not present"
fi

# No tier picker in shipped surfaces (packs are a ledger list, 10.0).
check_absent tier-picker 'name="fm-tier"' "$ROOT/ui" "$ROOT/docs" "$ROOT/mobile"

if [ "$FAIL" -ne 0 ]; then
  note "Budget gate FAILED. Fix it, or waive explicitly with FM_BUDGET_WAIVE=name:reason."
  exit 1
fi
note "Budget gate passed (skips listed above are not passes)."
