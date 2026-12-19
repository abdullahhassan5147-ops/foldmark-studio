# Packaging Foldmark Studio

How the Windows executable and installer are built, locally and in CI.
Everything here is relative-path based: no machine-specific paths, so the
same commands run on a developer machine and on a GitHub-hosted runner.

## What you get

| Artifact | What it is |
|---|---|
| `foldmark.exe` | Single-file Windows x86_64 binary (CLI + daemon/UI + MCP, UI embedded). No DLLs to install: the MinGW CRT is statically linked and only Windows system DLLs are used. |
| `Foldmark-Studio-10.2.0-Setup.exe` | NSIS installer. Per-user install to `%LOCALAPPDATA%\Programs\Foldmark Studio`, **no administrator rights needed**. Start Menu shortcuts (app = daemon + browser, daemon console, command-line help, README, uninstall), registered uninstaller in Settings → Apps, optional user-PATH entry and desktop shortcut. Uninstall never touches your Foldmark data directory (index/data; see `foldmark status`). |

Both are **unsigned** for now. Windows SmartScreen will show
"Windows protected your PC" for the downloaded installer because the
publisher is not yet recognised — that is expected for a new unsigned
release, not a sign the file is known harmful. From the official release
page: **More info → Run anyway**. See [SIGNING.md](SIGNING.md) for the
plan to fix this properly (free, via SignPath Foundation).

## Build locally (Linux cross-compile, current steps)

Prerequisites (Debian/Ubuntu names):

```sh
sudo apt-get install -y gcc-mingw-w64-x86-64 nsis
rustup target add x86_64-pc-windows-gnu
```

Build, from the repository root:

```sh
# 1. Windows binary. Static CRT so users need no MinGW DLLs.
RUSTFLAGS="-C target-feature=+crt-static" \
  cargo build --release -p foldmark --target x86_64-pc-windows-gnu

# 2. Installer (output directory must exist first).
mkdir -p dist
makensis packaging/windows/foldmark.nsi
# -> dist/Foldmark-Studio-10.2.0-Setup.exe

# 3. Collect release artifacts + checksums.
cp target/x86_64-pc-windows-gnu/release/foldmark.exe dist/
cp android/foldmark-studio-10.2.0.apk dist/          # if built; see android/build-apk.sh
cp foldmark-studio-10.2.0-source.zip dist/           # if present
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
makensis -DVERSION=10.2.0 \
         -DEXE_PATH=../../target/x86_64-pc-windows-gnu/release/foldmark.exe \
         -DOUTFILE=../../dist/Foldmark-Studio-10.2.0-Setup.exe \
         packaging/windows/foldmark.nsi
```

(Override paths are relative to `packaging/windows/` — `makensis` changes into the script's directory before resolving paths — or give absolute paths.)

Silent install / uninstall (per-user, still no admin):

```bat
Foldmark-Studio-10.2.0-Setup.exe /S
"%LOCALAPPDATA%\Programs\Foldmark Studio\Uninstall.exe" /S
```

## Build on Windows instead

With Rust + NSIS installed on Windows, either target works:

```bat
rustup target add x86_64-pc-windows-msvc
cargo build --release -p foldmark --target x86_64-pc-windows-msvc
mkdir dist
makensis /DEXE_PATH=..\..\target\x86_64-pc-windows-msvc\release\foldmark.exe ^
         /DOUTFILE=..\..\dist\Foldmark-Studio-10.2.0-Setup.exe ^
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
| `windows/launch-foldmark.cmd` | Installed launcher: starts `foldmark.exe serve` minimized, opens http://127.0.0.1:8765. |
| `windows/foldmark.ico` | App/installer icon (paper, clothbound green, rust margin line — same palette as the UI). |
| `SIGNING.md` | Code-signing research, recommendation, and the exact steps the maintainer must do personally. |
| `signing-workflow.example.yml` | Inactive GitHub Actions skeleton for SignPath signing once approved. |

## Publishing the GitHub release (one manual step)

The release workflow lives at `packaging/release-workflow.yml`. It must be
copied to `.github/workflows/release.yml` in the repository to run — the
automation that pushes code here does not have GitHub's separate
"workflows" permission, so a human with repo access adds that one file
(GitHub web UI: Add file → Create new file → name it
`.github/workflows/release.yml` → paste the contents → commit). That push
triggers the workflow, which tests, builds the Windows installer,
`foldmark.exe`, the Android APK and the source zip, and creates the
`v10.2.0` GitHub release with checksums.

## 10.2.0 release assets

| Asset | Built by |
|---|---|
| `Foldmark-Studio-10.2.0-Setup.exe` | NSIS (`packaging/windows/foldmark.nsi`, default VERSION 10.2.0) |
| `foldmark.exe` | `cargo build --release -p foldmark --target x86_64-pc-windows-gnu` (static CRT) |
| `foldmark-studio-10.2.0.apk` | `bash android/build-apk.sh` (versionCode 1010, zero permissions, debug-signed) |
| `foldmark-studio-10.2.0-source.zip` | `git archive --format=zip --prefix="foldmark-studio-10.2.0/" HEAD` |
| `foldmark-minilm-l6-v2.fmpack` | Optional English pack, pinned hash |
| `foldmark-multilingual-l12.fmpack` | Optional Urdu+English pack, pinned hash |
| `SHA256SUMS.txt` | `sha256sum` over the assets above |

The VS Code extension (`integrations/vscode/`) is **not** a release asset
yet: it is alpha and install-from-source (`npm run package` there produces a
`.vsix` locally). Add it to the workflow only when it is ready to support.

Reminder: the live workflow is `.github/workflows/release.yml`, and the
GitHub App used for automation lacks the "workflows" permission — updating
the live copy of this file for 10.2.0 needs the repo owner (web UI edit on
his laptop), exactly as in 7.0. Prepare `packaging/release-workflow.yml`,
do not try to push the workflow path.


## 10.2.0 budget gate

`bash packaging/budget-gate.sh dist` enforces the Core resource budgets
(installer/APK/exe ≤ 20 MiB soft ceiling each, each HTML surface ≤ 160 KiB),
zero-permission APK (when `aapt2` is available), no model pack bundled into the installer/APK (packs are separate release assets), correct `127.0.0.1` loopback, no Devanagari in
surfaces, and 10.2.0 version consistency. Missing artifacts report SKIP, not
PASS. Waivers must be explicit: `FM_BUDGET_WAIVE=name:reason`.
The release workflow runs the gate before creating/updating the release.
Coordinator publishes; this file only prepares packaging.
