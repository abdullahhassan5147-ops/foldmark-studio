# Foldmark Studio for Android

The Rust core compiled to WebAssembly inside a Java WebView shell (MainActivity + quick-goal widget).
No Kotlin, no Gradle, **zero permissions** (no `INTERNET` permission, so the
app cannot upload anything), minSdk 26 / targetSdk 34.

- Version: **10.2.1** (versionCode 1021, set in `build-apk.sh` via aapt2
  `--version-code`/`--version-name`; the manifest carries no version
  attributes, by design — one place to bump).
- Output: `android/foldmark-studio-10.2.1.apk`, debug-signed for sideloading.
  **Not** a Play Store release build; no release keystore exists yet
  (generate one only with Abdullah present, backed up in two places).

## Rebuild (exact command)

Requirements: Rust with `wasm32-unknown-unknown` target, JDK 17, Android SDK
platform 34 + build-tools 34.0.0, `ANDROID_HOME` set. Then, from the repo
root:

```sh
bash android/build-apk.sh
# -> android/foldmark-studio-10.2.1.apk
adb install -r android/foldmark-studio-10.2.1.apk   # or copy to phone and open
```

The script rebuilds the WASM core, copies `mobile/index.html` as the app UI,
embeds the WASM as base64, compiles the Java shell, packages with aapt2,
zipaligns, debug-signs and verifies the signature. Every step is visible in
the script; there are no plugin downloads.

## Doors (share sheet, widget)

- **Share sheet:** Foldmark is a share target ("Share to Foldmark").
  Shared text lands in the goal box for review; small shared text files are
  read the same way; PDFs/documents get an honest note to use **Choose
  files** so the engine extracts them properly. Nothing is auto-sent.
- **Quick-goal widget:** one tap opens the app at the goal box. No
  background updates, no data shown, no permissions.
- **Zero permissions kept** — `build-apk.sh` now fails the build if
  `aapt2 dump permissions` shows any `uses-permission`.
- The build stamps 10.2.1 into the copied mobile UI asset (including
  10.1 strings), so the APK is correctly versioned even if
  `mobile/index.html` lags the core pass.
- The debug keystore persists at `~/.foldmark/foldmark-debug.keystore`
  (override with `FOLDMARK_DEBUG_KEYSTORE_DIR`), outside the wiped
  build directory, so `adb install -r` keeps working across rebuilds.

## Before rebuilding 10.2.1 — checklist

- [ ] Core version string bumped to 10.2.1 (package footer / `foldmark version`).
- [ ] Rebuild with the command above, then verify: APK size, zero
      permissions (script gate + `aapt2 dump permissions`), signature,
      share-sheet + widget on a real device, and a Galaxy A12 install test.
- [ ] Delete or archive stale APKs from previous versions (+ `.idsig`)
      so packaging cannot pick up an old build.
