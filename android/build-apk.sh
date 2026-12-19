#!/usr/bin/env bash
# Build the Foldmark Studio 10.2 Android APK without Gradle.
#
# Why no Gradle: the app is one Java file, one HTML file and the Rust core
# compiled to WebAssembly. The Android build-tools alone (aapt2, d8,
# zipalign, apksigner) are enough, which keeps the build fast, auditable
# and free of plugin downloads. Android Studio can also open this folder,
# but it is not required.
#
# Requirements:
#   - Rust with the wasm32-unknown-unknown target
#       rustup target add wasm32-unknown-unknown
#   - JDK 17 (javac, keytool)
#   - Android SDK platform 34 + build-tools 34.0.0
#       sdkmanager "platforms;android-34" "build-tools;34.0.0"
#   - ANDROID_HOME set (or ANDROID_SDK_ROOT), JAVA_HOME optional
#
# Output: android/foldmark-studio-10.2.1.apk (versionName 10.2.1, versionCode 1021) (debug-signed; installable by
# sideloading, NOT a Play Store release build).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ANDROID_DIR="$ROOT/android"
SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}"
BUILD_TOOLS="$SDK/build-tools/34.0.0"
PLATFORM="$SDK/platforms/android-34/android.jar"
WORK="$ANDROID_DIR/build"
APK="$ANDROID_DIR/foldmark-studio-10.2.1.apk"

for tool in "$BUILD_TOOLS/aapt2" "$BUILD_TOOLS/d8" "$BUILD_TOOLS/zipalign" "$BUILD_TOOLS/apksigner"; do
  [ -x "$tool" ] || { echo "Missing $tool — install build-tools 34.0.0" >&2; exit 1; }
done
[ -f "$PLATFORM" ] || { echo "Missing $PLATFORM — install platforms;android-34" >&2; exit 1; }
command -v javac >/dev/null || { echo "javac not found — install JDK 17" >&2; exit 1; }
command -v cargo >/dev/null || { echo "cargo not found — install Rust" >&2; exit 1; }

echo "== Rust core -> WebAssembly =="
(cd "$ROOT" && cargo build --release -p foldmark-wasm --target wasm32-unknown-unknown)
WASM="$ROOT/target/wasm32-unknown-unknown/release/foldmark_wasm.wasm"

echo "== Assemble assets =="
rm -rf "$WORK"
mkdir -p "$WORK/assets" "$WORK/classes"
cp "$ROOT/mobile/index.html" "$WORK/assets/index.html"
# Stamp 10.2.1 into the APK copy only (never edits mobile/ itself).
sed -i 's/Foldmark Studio 8\.0/Foldmark Studio 10.2/g; s/Foldmark Studio 9\.0/Foldmark Studio 10.2/g; s/Foldmark Studio 9\.1/Foldmark Studio 10.2/g; s/>8\.0</>10.2</g; s/>9\.0</>10.2</g; s/>10\.0</>10.2</g; s/8\.0\.0/10.2.1/g; s/9\.0\.0/10.2.1/g; s/10\.0\.0/10.2.1/g; s/Foldmark Studio 10\.0/Foldmark Studio 10.2/g; s/Foldmark Studio 10\.1/Foldmark Studio 10.2/g; s/>10\.1</>10.2</g; s/10\.1\.0/10.2.1/g; s/10\.2\.0/10.2.1/g' \
  "$WORK/assets/index.html"
python3 - "$WASM" "$WORK/assets/foldmark-wasm.js" <<'PY'
import base64, sys
data = open(sys.argv[1], "rb").read()
with open(sys.argv[2], "w") as f:
    f.write('window.FOLDMARK_WASM_BASE64="')
    f.write(base64.b64encode(data).decode())
    f.write('";\n')
print(f"wasm {len(data)} bytes embedded as base64")
PY

echo "== Compile resources (generates R.java for the widget) =="
mkdir -p "$WORK/gen"
"$BUILD_TOOLS/aapt2" compile --dir "$ANDROID_DIR/app/src/main/res" -o "$WORK/res.zip"
"$BUILD_TOOLS/aapt2" link -I "$PLATFORM" "$WORK/res.zip" \
  --manifest "$ANDROID_DIR/app/src/main/AndroidManifest.xml" \
  --min-sdk-version 26 --target-sdk-version 34 \
  --version-code 1021 --version-name 10.2.1 \
  --java "$WORK/gen" \
  -o "$WORK/unsigned.apk"

echo "== Compile Java shell (MainActivity + QuickGoalWidget) =="
find "$ANDROID_DIR/app/src/main/java" "$WORK/gen" -name '*.java' > "$WORK/sources.txt"
javac -encoding UTF-8 -source 17 -target 17 -cp "$PLATFORM" -d "$WORK/classes" \
  @"$WORK/sources.txt"
"$BUILD_TOOLS/d8" --lib "$PLATFORM" --min-api 26 --output "$WORK" \
  $(find "$WORK/classes" -name '*.class')

echo "== Package APK =="
(cd "$WORK" && zip -q unsigned.apk classes.dex && zip -q -r unsigned.apk assets)
"$BUILD_TOOLS/zipalign" -f 4 "$WORK/unsigned.apk" "$WORK/aligned.apk"

# Release signing readiness (9.1): if the maintainer provides a release
# keystore via env, sign with it; otherwise debug-sign for sideloading.
# Foldmark never generates a release key silently — key custody is the
# maintainer's decision (see documentation/android.md).
if [ -n "${FOLDMARK_KEYSTORE:-}" ]; then
  echo "== Sign (release keystore from FOLDMARK_KEYSTORE) =="
  : "${FOLDMARK_KEYSTORE_PASS:?set FOLDMARK_KEYSTORE_PASS}"
  : "${FOLDMARK_KEY_ALIAS:?set FOLDMARK_KEY_ALIAS}"
  "$BUILD_TOOLS/apksigner" sign --ks "$FOLDMARK_KEYSTORE" \
    --ks-pass "pass:$FOLDMARK_KEYSTORE_PASS" \
    --key-pass "pass:${FOLDMARK_KEY_PASS:-$FOLDMARK_KEYSTORE_PASS}" \
    --ks-key-alias "$FOLDMARK_KEY_ALIAS" \
    --out "$APK" "$WORK/aligned.apk"
else
  echo "== Sign (debug key; set FOLDMARK_KEYSTORE for release signing) =="
  # Debug keystore MUST persist outside $WORK (wiped every build) or
  # every rebuild is a new signing identity and `adb install -r` breaks.
  KEYSTORE_DIR="${FOLDMARK_DEBUG_KEYSTORE_DIR:-$HOME/.foldmark}"
  mkdir -p "$KEYSTORE_DIR"
  KEYSTORE="$KEYSTORE_DIR/foldmark-debug.keystore"
  if [ ! -f "$KEYSTORE" ]; then
    keytool -genkeypair -keystore "$KEYSTORE" -storepass android -keypass android \
      -alias foldmark-debug -keyalg RSA -keysize 2048 -validity 3650 \
      -dname "CN=Foldmark Studio Debug,O=Foldmark,C=PK" >/dev/null 2>&1
    chmod 600 "$KEYSTORE" 2>/dev/null || true
  fi
  "$BUILD_TOOLS/apksigner" sign --ks "$KEYSTORE" --ks-pass pass:android \
    --key-pass pass:android --out "$APK" "$WORK/aligned.apk"
fi
"$BUILD_TOOLS/apksigner" verify "$APK"

echo "== Verify zero permissions (hard gate) =="
if ! PERMS="$("$BUILD_TOOLS/aapt2" dump permissions "$APK")"; then
  echo "FAIL: aapt2 dump permissions failed; cannot verify zero permissions." >&2
  exit 1
fi
echo "$PERMS"
if echo "$PERMS" | grep -q "uses-permission"; then
  echo "FAIL: APK declares permissions; Foldmark Android must declare zero." >&2
  exit 1
fi
echo "Zero permissions confirmed."
"$BUILD_TOOLS/aapt2" dump badging "$APK" | grep -E "package:|uses-permission" || true

echo "Built $APK ($(du -h "$APK" | cut -f1))"
echo "Install with: adb install -r $APK   (or copy to the phone and open it)"
