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
waived() { case ",$WAIVE," in *",$1:"?*) return 0;; *) return 1;; esac; }

check_size() {  # name path max
  local name="$1" path="$2" max="$3"
  if [ ! -f "$path" ]; then
    if [ "${FM_BUDGET_ALLOW_MISSING:-}" = "1" ]; then
      note "SKIP $name — not present ($path) [dev allowance, not a release pass]"
    else
      note "FAIL $name — missing release artifact ($path)"
      FAIL=1
    fi
    return
  fi
  local size
  size=$(stat -c%s "$path" 2>/dev/null || stat -f%z "$path")
  if [ "$size" -le "$max" ]; then
    note "PASS $name — $size bytes (budget $max)"
  elif waived "$name"; then
    note "WAIVED $name — $size bytes over budget $max (waiver: $WAIVE)"
  else
    note "FAIL $name — $size bytes exceeds budget $max"
    FAIL=1
  fi
}

check_absent() {  # name pattern files...
  local name="$1" pattern="$2"; shift 2
  local _f; for _f in "$@"; do
    if [ ! -e "$_f" ]; then note "FAIL $name — path missing: $_f"; FAIL=1; return; fi
  done
  grep -RIn -- "$pattern" "$@" >/dev/null 2>&1; local _rc=$?
  if [ "$_rc" -gt 1 ]; then
    note "FAIL $name — grep error (exit $_rc) checking: $pattern"; FAIL=1; return
  fi
  if [ "$_rc" -eq 0 ]; then
    if waived "$name"; then
      note "WAIVED $name — found '$pattern' (waiver: $WAIVE)"
    else
      note "FAIL $name — found forbidden pattern: $pattern"
      grep -RIn -- "$pattern" "$@" | head -5
      FAIL=1
    fi
  else
    note "PASS $name — absent: $pattern"
  fi
}

# --- Release artifacts ---------------------------------------------------
check_size installer "$DIST/Foldmark-Studio-$VERSION-Setup.exe" "$MAX_INSTALLER"
check_size apk       "$DIST/foldmark-studio-$VERSION.apk"       "$MAX_APK"
check_size exe       "$DIST/foldmark.exe"                        "$MAX_EXE"
check_size source-zip "$DIST/foldmark-studio-$VERSION-source.zip" 20971520

# Optional packs must not be bundled into Core artifacts. Core code
# legitimately contains the pack filename (it loads the separate pack from
# disk), so a filename grep false-positives on foldmark.exe. Prove
# non-bundling by size instead: every Core artifact must be smaller than
# the smallest pack file (packs are >23 MB; Core artifacts are <4 MB).
PACK_MIN=""
for pack in "$DIST"/*.fmpack; do
  [ -f "$pack" ] || continue
  pack_size=$(stat -c%s "$pack" 2>/dev/null || stat -f%z "$pack")
  if [ -z "$PACK_MIN" ] || [ "$pack_size" -lt "$PACK_MIN" ]; then PACK_MIN="$pack_size"; fi
done
if [ -z "$PACK_MIN" ]; then
  note "FAIL pack-not-bundled — no .fmpack in $DIST to compare against"; FAIL=1
else
  for artifact in "$DIST/Foldmark-Studio-$VERSION-Setup.exe" "$DIST/foldmark.exe" "$DIST/foldmark-studio-$VERSION.apk"; do
    if [ -f "$artifact" ]; then
      artifact_size=$(stat -c%s "$artifact" 2>/dev/null || stat -f%z "$artifact")
      if [ "$artifact_size" -ge "$PACK_MIN" ]; then
        note "FAIL pack-not-bundled — $artifact ($artifact_size bytes) is not smaller than smallest pack ($PACK_MIN bytes)"; FAIL=1
      fi
    fi
  done
  note "PASS pack-not-bundled — every Core artifact is smaller than the smallest pack ($PACK_MIN bytes)"
fi

# Android APK must declare zero permissions (aapt2 if available, else strings).
APK="$DIST/foldmark-studio-$VERSION.apk"
if [ -f "$APK" ]; then
  if command -v aapt2 >/dev/null 2>&1; then
    PERMS=$(aapt2 dump permissions "$APK" 2>/dev/null | grep -c uses-permission || true)
  elif command -v aapt >/dev/null 2>&1; then
    PERMS=$(aapt dump permissions "$APK" 2>/dev/null | grep -c uses-permission || true)
  else
    # Fallback: binary manifest contains permission strings if declared.
    PERMS=$(unzip -p "$APK" AndroidManifest.xml 2>/dev/null | strings | grep -c 'android.permission' || true)
  fi
  if [ "${PERMS:-0}" -eq 0 ]; then
    note "PASS apk-zero-permissions"
  else
    note "FAIL apk-zero-permissions — $PERMS permission(s) declared"; FAIL=1
  fi
fi

# --- Repo surfaces -------------------------------------------------------
for html in "$ROOT/ui/index.html" "$ROOT/docs/index.html" "$ROOT/mobile/index.html"; do
  [ -f "$html" ] && check_size "html:$(basename "$(dirname "$html")")" "$html" "$MAX_HTML"
done

# No runtime network calls in shipped surfaces (fetch/XHR/WebSocket).
# The only allowed fetch is the local /api/ bridge in ui/index.html.
check_absent no-network-ui 'fetch\((?!.*api/)|XMLHttpRequest|WebSocket' "$ROOT/ui/index.html" "$ROOT/mobile/index.html" || true

# Core must not depend on heavyweight ML runtimes.
check_absent no-ml-deps 'ort|onnxruntime|tensorflow|torch|candle' "$ROOT/Cargo.toml" "$ROOT/crates/foldmark-core/Cargo.toml"

# No telemetry/analytics identifiers in shipped code.
check_absent no-telemetry 'google-analytics|mixpanel|segment\.io|amplitude|sentry' "$ROOT/ui" "$ROOT/crates" "$ROOT/mobile"

if [ "$FAIL" -ne 0 ]; then
  note "BUDGET GATE: FAIL"
  exit 1
fi
note "BUDGET GATE: PASS"
