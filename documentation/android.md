# Foldmark for Android

Many people have no laptop. Foldmark ships a dedicated
Android app designed for low-end phones (the reference device is a
Galaxy A12). There is no iOS app; that is a cost decision, stated plainly.

## How it works

The lightest credible path: **the same Rust core, compiled to
WebAssembly**, running in a WebView inside a one-file Java
shell. No Kotlin, no Gradle, no framework. The APK is about **2.3 MB** (10.1, exact BPE tables included),
declares **zero permissions** — in particular no INTERNET permission, so
the app physically cannot upload your files — and works fully offline.

- Pick files with the system file picker (documents, PDFs, spreadsheets,
  slides, e-books, code, text).
- State a goal and a token budget; get a cited package with
  why-included and left-out-and-why, exactly like desktop.
- Copy, share, or save the package as Markdown into any AI app.
- **Share to Foldmark:** Foldmark is a share-sheet target. Shared text lands in the goal box for review; small shared text files are read the same way; PDFs/documents get an honest note to use **Choose files** so the engine extracts them properly. Nothing is auto-sent.
- **Quick-goal widget:** one tap opens the app at the goal box. No background updates, no data shown.
- Complaints section included, with the public-GitHub warning; the link
  opens in the browser, outside the app.

## Install

Android 8.0 (API 26) or newer. Download `foldmark-studio-10.2.1.apk`
from the [v10.2.1 release page](https://github.com/abdullahhassan5147-ops/foldmark-studio/releases/tag/v10.2.1) (Latest, published 2026-12-19),
or build it yourself below, then copy it to the
phone and open it, or `adb install -r foldmark-studio-10.2.1.apk`.
The APK is debug-signed for sideloading; it is **not** a Play Store
release, and we do not pretend otherwise.

## Build it yourself

Requirements: Rust with `wasm32-unknown-unknown`, JDK 17, Android SDK
platform 34 and build-tools 34.0.0.

```sh
rustup target add wasm32-unknown-unknown
sdkmanager "platforms;android-34" "build-tools;34.0.0"
export ANDROID_HOME=$HOME/Android/Sdk
./android/build-apk.sh
```

The script compiles the core to WebAssembly, embeds it base64 in the
assets (stamping 10.2.1 into the copied UI), compiles the Java shell
(MainActivity + widget) with `javac`, dexes with `d8`, packages with
`aapt2` (versionName 10.2.1, versionCode 1021), aligns, signs, and
**fails the build if the APK declares any permission**. Every step is
visible in `android/build-apk.sh`.

## Performance and honest limits

- The engine is the desktop engine: the same extraction, masking,
  retrieval and packaging code, verified by running the WebAssembly
  build directly (index/search/goal over the sample corpus in
  milliseconds on the build machine; phone timings will be slower but
  the work per query is sub-millisecond class on desktop).
- Not yet verified on a physical Galaxy A12 — that check is Abdullah's
  to run, and the APK is delivered for exactly that.
- The phone index lives in memory for the session; files are picked per
  use rather than watched in the background. Background folder watching
  on Android needs scoped-storage permissions and is future work.
- Scanned PDFs need OCR, which is desktop-only for now.

## Release signing (9.1 readiness)

The APK is debug-signed for sideloading until the maintainer creates
a release keystore. Key custody is Abdullah's decision — no release
key is generated automatically. When ready:

1. Create the keystore once, offline, and back it up in two places:
   `keytool -genkeypair -keystore foldmark-release.keystore -alias foldmark -keyalg RSA -keysize 4096 -validity 10000`
2. Build with `FOLDMARK_KEYSTORE=... FOLDMARK_KEYSTORE_PASS=... FOLDMARK_KEY_ALIAS=foldmark bash android/build-apk.sh`.
3. Note: switching from debug to release signing means existing
   sideload installs must uninstall before upgrading (different
   signer). Play Store additionally needs a developer account and
   Play App Signing enrolment — maintainer actions, not automated.
