# winget manifest — prepared, not submitted

Three-file manifest set for **Foldmark Studio 10.2.1**
(`FoldmarkStudio.FoldmarkStudio`), matching the NSIS installer in
`packaging/windows/foldmark.nsi`: nullsoft type, **per-user scope**
(no admin), silent switch **`/S`**.

## Before this can be submitted (in order)

1. **Hash filled (2026-12-19)** from the live v10.2.1 release
   `SHA256SUMS.txt`, `Foldmark-Studio-10.2.1-Setup.exe` line:
   `542C2E79509BA58C4B62463A7DF702389A98BE27E61B50D32DDD4ECE1D7236BB`.
   **Refill it if the release workflow is synced/re-run** — that
   clobber-rebuilds the v10.2.1 assets, so this hash goes stale.
   Never invent or copy a hash from anywhere but SHA256SUMS.txt.
2. **Validate + test on Windows** (the Latitude):
   ```bat
   winget validate --manifest packaging\winget
   winget install --manifest packaging\winget
   winget list FoldmarkStudio.FoldmarkStudio
   winget uninstall --manifest packaging\winget
   ```
   `winget install --manifest` needs the local-manifest setting enabled
   (`winget settings --enable LocalManifestFiles`). Confirm: no admin
   prompt, app under `%LOCALAPPDATA%\Programs\Foldmark Studio`, Start
   Menu entry launches the UI, uninstall leaves the Foldmark data
   directory untouched.
3. **Submit** to [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs):
   fork, copy the three files to
   `manifests/f/FoldmarkStudio/FoldmarkStudio/10.2.1/`, open a PR.
   Disclose in the PR that the installer is currently unsigned
   (SmartScreen warning expected) — winget accepts unsigned installers,
   but hiding it helps nobody. Automated validation in that repo will
   download the installer and check the hash and silent install.
4. **Each release:** new version folder with updated `PackageVersion`,
   `InstallerUrl`, `InstallerSha256`, `DisplayVersion` and
   `ReleaseNotesUrl` — or `wingetcreate update` to generate it. Keep
   this folder in sync with whatever was actually merged upstream.

Nothing here has been submitted; there is no winget package to install
yet, so docs must not claim `winget install foldmark` works until the
PR is merged and the package appears in the community repository.
