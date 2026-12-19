# Packaging Foldmark Studio

How the Windows executable and installer are built, locally and in CI.
Everything here is relative-path based: no machine-specific paths, so the
same commands run on a developer machine and on a GitHub-hosted runner.

## What you get

| Artifact | What it is |
|---|---|
| `foldmark.exe` | Single-file Windows x86_64 binary (CLI + daemon/UI + MCP, UI embedded). No DLLs to install: the MinGW CRT is statically linked and only Windows system DLLs are used. |
| `Foldmark-Studio-10.2.2-Setup.exe` | NSIS installer. Per-user install to `%LOCALAPPDATA%\Programs\Foldmark Studio`, **no administrator rights needed**. Start Menu shortcuts (app = daemon + browser, daemon console, command-line help, README, uninstall), registered uninstaller in Settings → Apps, optional user-PATH entry and desktop shortcut, and a default-on OCR component (bundled tesseract eng+urd, hash-verified at runtime; see `documentation/ocr-pack.md`). Uninstall never touches your Foldmark data directory (index/data; see `foldmark status`). |

| `foldmark-ocr-eng-urd-windows-x64.zip` | The same OCR pack as a separate asset: unzip beside `foldmark.exe` (creates `ocr\`). Built from SHA-256-pinned tesseract/leptonica/zlib/libpng/libjpeg-turbo sources + tessdata_fast eng/urd by `tools/build-ocr-pack-windows.sh`; only Windows system DLLs needed. |

All are **unsigned** for now. Windows SmartScreen will show
"Windows protected your PC" for the downloaded installer because the
publisher is not yet recognised — that is expected for a new unsigned
release, not a sign the file is known harmful. From the official release
page: **More info → Run anyway**. See [SIGNING.md](SIGNING.md) for the
plan to fix this properly (free, via SignPath Foundation).

## Build locally (Linux cross-compile, current steps)

Prerequisites (Debian/Ubuntu names):

```sh
sudo apt-get install -y gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64 nsis cmake
rustup target add x86_64-pc-windows-gnu
```

Build, from the repository root:

```sh
# 1. Windows binary. Static CRT so users need no MinGW DLLs.
RUSTFLAGS="-C target-feature=+crt-static" \
  cargo build --release -p foldmark --target x86_64-pc-windows-gnu

# 2. OCR pack (pinned sources; also writes the separate zip asset).
mkdir -p dist
bash tools/build-ocr-pack-windows.sh dist

# 3. Installer (output directory must exist first; OCR_DIR adds the
#    default-on OCR component — omit it for a no-OCR installer).
makensis -DOCR_DIR=../../dist/ocr-pack packaging/windows/foldmark.nsi
# -> dist/Foldmark-Studio-10.2.1-Setup.exe

# 4. Collect release artifacts + checksums.
cp target/x86_64-pc-windows-gnu/release/foldmark.exe dist/
cp android/foldmark-studio-10.2.1.apk dist/          # if built; see android/build-apk.sh
cp foldmark-studio-10.2.1-source.zip dist/           # if present
(cd dist && sha256sum * > SHA256SUMS)
```

`crates/foldmark/build.rs` embeds the Windows version resource
(product name "Foldmark Studio", version from `Cargo.toml`, icon from
`packaging/windows/foldmark.ico`) when a resource compiler is available
(`x86_64-w64-mingw32-windres` from the MinGW package, or `rc.exe` under
MSVC). Without one the build still succeeds, just without metadata —
signing programmes require that metadata, so release builds should have
MinGW installed.

The NSIS script (`packaging/windows/foldmark.nsi`) takes overridable
defines; defaults are relative to the script itself:

```sh
makensis -DVERSION=10.2.1 \
         -DEXE_PATH=../../target/x86_64-pc-windows-gnu/release/foldmark.exe \
         -DOUTFILE=../../dist/Foldmark-Studio-10.2.1-Setup.exe \
         packaging/windows/foldmark.nsi
```

(Override paths are relative to `packaging/windows/` — `makensis` changes into the script's directory before resolving paths — or give absolute paths.)

Silent install / uninstall (per-user, still no admin):

```bat
Foldmark-Studio-10.2.1-Setup.exe /S
"%LOCALAPPDATA%\Programs\Foldmark Studio\Uninstall.exe" /S
```

## Build on Windows instead

With Rust + NSIS installed on Windows, either target works:

```bat
rustup target add x86_64-pc-windows-msvc
cargo build --release -p foldmark --target x86_64-pc-windows-msvc
mkdir dist
makensis /DEXE_PATH=..\..\target\x86_64-pc-windows-msvc\release\foldmark.exe ^
         /DOUTFILE=..\..\dist\Foldmark-Studio-10.2.1-Setup.exe ^
         packaging\windows\foldmark.nsi
```

(MSVC builds link the CRT statically only with
`RUSTFLAGS=-C target-feature=+crt-static`; without it users need the
Microsoft Visual C++ runtime. The MinGW route above avoids the question,
which is why releases use it.)

## Exact CI commands (GitHub Actions, ubuntu runner)

These are the commands the release workflow runs; they are also the
commands SignPath Foundation will verify as the origin of signed
binaries later, so keep them boring and reproducible:

```yaml
- name: Install MinGW + NSIS
  run: sudo apt-get update && sudo apt-get install -y gcc-mingw-w64-x86-64 nsis

- name: Add Windows target
  run: rustup target add x86_64-pc-windows-gnu

- name: Build foldmark.exe (static CRT, version resource embedded)
  env:
    RUSTFLAGS: "-C target-feature=+crt-static"
  run: cargo build --release -p foldmark --target x86_64-pc-windows-gnu

- name: Build installer
  run: |
    mkdir -p dist
    makensis packaging/windows/foldmark.nsi
    cp target/x86_64-pc-windows-gnu/release/foldmark.exe dist/

- name: Checksums
  run: cd dist && sha256sum * > SHA256SUMS
```

Notes for CI:

- `makensis` does not create the output directory — `mkdir -p dist` first.
- `makensis` changes into the script's directory (`packaging/windows/`)
  before resolving paths; the script's defaults account for that, and any
  `-D` path overrides must be relative to `packaging/windows/` (or absolute).
- Do not add signing steps to the release workflow until the SignPath
  application is approved; see `signing-workflow.example.yml` in this
  folder (deliberately **not** under `.github/workflows/`, so it never runs).
- The Android APK and source zip are built by their own steps
  (`android/build-apk.sh`; source zip excludes `target/`, `dist/`,
  `android/build/` and `*.apk`) and copied into `dist/` before checksums.

## Files in this folder

| File | Purpose |
|---|---|
| `windows/foldmark.nsi` | NSIS installer script (the source of truth for the installer). |
| `windows/launch-foldmark.cmd` | Installed launcher: health-checks http://127.0.0.1:8765/ with `curl.exe`; starts `foldmark.exe serve` minimized only if nothing answers, polls up to ~15 s, then opens the browser (no duplicate daemons, no blind sleep). |
| `windows/foldmark.ico` | App/installer icon (classic letterpress seal — deep green, burgundy, antique gold, cream; source `packaging/logo/foldmark-icon.svg`, regenerated by `tools/make-icons.py`). |
| `SIGNING.md` | Code-signing research, recommendation, and the exact steps the maintainer must do personally. |
| `signing-workflow.example.yml` | Inactive GitHub Actions skeleton for SignPath signing once approved. |

## Publish order (docs must not run ahead of the release)

Docs/Pages/README may call a version "current" only **after** its GitHub
release tag and installer asset are live — otherwise every download link
404s (this happened with 10.2.1). Before pushing any change that presents
a new version as current, and again after the release workflow finishes:

```sh
bash tools/check-publish-order.sh            # version from contracts.json
bash tools/check-publish-order.sh --dry-run  # print the URLs only
```

It `curl --fail`s `releases/tag/v<VERSION>` and the
`Foldmark-Studio-<VERSION>-Setup.exe` asset and exits non-zero if either
is not live. The release workflow runs it as its last step; the
consistency gate (`tools/check-consistency.py`) checks statically that
the guard exists and is wired in, without needing the network.

## Publishing the GitHub release (one manual step)

The release workflow lives at `packaging/release-workflow.yml`. It must be
copied to `.github/workflows/release.yml` in the repository to run — the
automation that pushes code here does not have GitHub's separate
"workflows" permission, so a human with repo access adds that one file
(GitHub web UI: Add file → Create new file → name it
`.github/workflows/release.yml` → paste the contents → commit). That push
triggers the workflow, which tests, builds the Windows installer,
`foldmark.exe`, the Android APK and the source zip, and creates the
`v10.2.1` GitHub release with checksums.

## 10.2.1 release assets

| Asset | Built by |
|---|---|
| `Foldmark-Studio-10.2.1-Setup.exe` | NSIS (`packaging/windows/foldmark.nsi`, default VERSION 10.2.1) |
| `foldmark.exe` | `cargo build --release -p foldmark --target x86_64-pc-windows-gnu` (static CRT) |
| `foldmark-studio-10.2.1.apk` | `bash android/build-apk.sh` (versionCode 1021, zero permissions, debug-signed) |
| `foldmark-studio-10.2.1-source.zip` | `git archive --format=zip --prefix="foldmark-studio-10.2.1/" HEAD` |
| `foldmark-minilm-l6-v2.fmpack` | Optional English pack, pinned hash |
| `foldmark-multilingual-l12.fmpack` | Optional Urdu+English pack, pinned hash |
| `foldmark-studio-10.2.1-linux-x86_64.tar.gz` | Static musl Linux x86_64 binary + README + LICENSE (CI matrix job `unix-binaries`) |
| `foldmark-studio-10.2.1-macos-arm64.tar.gz` | macOS Apple Silicon binary + README + LICENSE, ad-hoc signed only (see below) |
| `foldmark-studio-10.2.1-macos-x86_64.tar.gz` | macOS Intel binary + README + LICENSE, ad-hoc signed only (see below) |
| `SHA256SUMS.txt` | `sha256sum` over the assets above, including the three tarballs |

## Linux / macOS tarballs

Prepared with AI assistance; the maintainer reviews and syncs the
workflow. The `unix-binaries` matrix job in `release-workflow.yml`
builds all three, smoke-tests the native-arch ones (`--version` /
`--help` from the extracted tarball), uploads them as workflow
artifacts, and the release job downloads them into `dist/` before
checksums and the budget gate (each tarball ≤ 20 MiB, no `.fmpack`
bundled). A failed or missing tarball blocks the release.

- **Linux x86_64** is a static musl build
  (`x86_64-unknown-linux-musl`): no glibc version floor, runs on any
  reasonably current x86_64 distro. Extract and run:
  `tar -xzf foldmark-studio-10.2.1-linux-x86_64.tar.gz`, then
  `./foldmark-studio-10.2.1-linux-x86_64/foldmark --help`.
- **macOS arm64 / x86_64** (macOS 11 Big Sur or later) are **ad-hoc
  signed only — not Developer ID signed and not notarized** (that needs
  a paid Apple Developer account; this project ships free). Gatekeeper
  will warn on first launch for a downloaded tarball. Honest options:
  right-click the binary → Open, or clear quarantine yourself with
  `xattr -dr com.apple.quarantine <extracted-folder>` after verifying
  the tarball against `SHA256SUMS.txt`. Do not describe these builds as
  signed or notarized anywhere.

The VS Code extension (`integrations/vscode/`) is **not** a release asset
yet: it is alpha and install-from-source (`npm run package` there produces a
`.vsix` locally). Add it to the workflow only when it is ready to support.

Reminder: the live workflow is `.github/workflows/release.yml`, and the
GitHub App used for automation lacks the "workflows" permission — updating
the live copy of this file for 10.2.1 needs the repo owner (web UI edit on
his laptop), exactly as in 7.0. Prepare `packaging/release-workflow.yml`,
do not try to push the workflow path.


## 10.2.1 budget gate

`bash packaging/budget-gate.sh dist` enforces the Core resource budgets
(installer/APK/exe ≤ 20 MiB soft ceiling each, each HTML surface ≤ 160 KiB),
zero-permission APK (when `aapt2` is available), no model pack bundled into the installer/APK (model packs are separate release assets; the OCR pack is the one deliberate installer component and its zip ≤ 16 MiB with manifest pins re-verified), correct `127.0.0.1` loopback, no Devanagari in
surfaces, and 10.2.1 version consistency. Missing artifacts report SKIP, not
PASS. Waivers must be explicit: `FM_BUDGET_WAIVE=name:reason`.
The release workflow runs the gate before creating/updating the release.
Coordinator publishes; this file only prepares packaging.
