# Foldmark Studio for Android

The Rust core compiled to WebAssembly inside a one-file Java WebView shell.
No Kotlin, no Gradle, **zero permissions** (no `INTERNET` permission, so the
app cannot upload anything), minSdk 26 / targetSdk 34.

- Version: **8.0.0** (versionCode 800, set in `build-apk.sh` via aapt2
  `--version-code`/`--version-name`; the manifest carries no version
  attributes, by design — one place to bump).
- Output: `android/foldmark-studio-8.0.0.apk`, debug-signed for sideloading.
  **Not** a Play Store release build; no release keystore exists yet
  (generate one only with Abdullah present, backed up in two places).

## Rebuild (exact command)

Requirements: Rust with `wasm32-unknown-unknown` target, JDK 17, Android SDK
platform 34 + build-tools 34.0.0, `ANDROID_HOME` set. Then, from the repo
root:

```sh
bash android/build-apk.sh
# -> android/foldmark-studio-8.0.0.apk
adb install -r android/foldmark-studio-8.0.0.apk   # or copy to phone and open
```

The script rebuilds the WASM core, copies `mobile/index.html` as the app UI,
embeds the WASM as base64, compiles the Java shell, packages with aapt2,
zipaligns, debug-signs and verifies the signature. Every step is visible in
the script; there are no plugin downloads.

## Before rebuilding 8.0.0 — checklist

- [ ] `mobile/index.html` UI strings still say 7.0/8.0.0 (title, version
      badge, footer, complaint prefill). Bump them in the UI pass — the APK
      embeds that file verbatim.
- [ ] Core version string bumped (package footer / `foldmark version`).
- [ ] Rebuild with the command above, then verify: APK size, zero
      permissions (`aapt2 dump permissions`), signature, and a real install
      test on the Galaxy A12.
- [ ] Delete or archive the stale `foldmark-studio-8.0.0.apk` (+ `.idsig`)
      in this folder so release packaging cannot pick up the wrong file.
