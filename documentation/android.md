# Foldmark for Android

Many people have no laptop. Foldmark 7.0 therefore ships a dedicated
Android app designed for low-end phones (the reference device is a
Galaxy A12). There is no iOS app; that is a cost decision, stated plainly.

## How it works

The lightest credible path: **the same Rust core, compiled to
WebAssembly** (~320 KB), running in a WebView inside a one-file Java
shell. No Kotlin, no Gradle, no framework. The APK is about **180 KB**,
declares **zero permissions** — in particular no INTERNET permission, so
the app physically cannot upload your files — and works fully offline.

- Pick files with the system file picker (documents, PDFs, spreadsheets,
  slides, e-books, code, text).
- State a goal and a token budget; get a cited package with
  why-included and left-out-and-why, exactly like desktop.
- Copy, share, or save the package as Markdown into any AI app.
- Complaints section included, with the public-GitHub warning; the link
  opens in the browser, outside the app.

## Install

Android 8.0 (API 26) or newer. Copy `foldmark-studio-7.0.0.apk` to the
phone and open it, or `adb install -r foldmark-studio-7.0.0.apk`.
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
assets, compiles the Java shell with `javac`, dexes with `d8`, packages
with `aapt2`, aligns and signs. Every step is visible in
`android/build-apk.sh`.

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
