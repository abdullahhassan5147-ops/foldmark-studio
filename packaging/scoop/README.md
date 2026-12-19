# Scoop manifest — prepared, not submitted

`foldmark.json` for **Foldmark Studio 10.2.1**. Deliberately the
**portable** route: Scoop downloads the standalone `foldmark.exe`
release asset and shims it, instead of wrapping the NSIS installer
(which would fight Scoop over PATH entries, registry uninstall keys and
the install directory). Users who want Start Menu shortcuts and the
per-user installer should use the Setup.exe / winget instead — the
manifest `notes` say so.

`checkver` tracks GitHub releases and `autoupdate` rewrites the URL for
`v$version` and pulls the new hash from that release's `SHA256SUMS.txt`
(`$baseurl/SHA256SUMS.txt`), so a bucket with Excavator/GitHub Actions
auto-updates can keep it current without manual edits — provided every
release keeps shipping `foldmark.exe` + `SHA256SUMS.txt` with those
exact names.

## Before this can be used/submitted (in order)

1. **Hash filled (2026-12-19)** from the live v10.2.1 release
   `SHA256SUMS.txt`, `foldmark.exe` line:
   `7bba8cc51eb3f6b68020d1cf746cd8180759ce656031817f2b6c75347016152a`.
   **Refill it if the release workflow is synced/re-run** — that
   clobber-rebuilds the v10.2.1 assets, so this hash goes stale.
   Never invent a hash.
2. **Test on Windows** (the Latitude) from a local bucket:
   ```powershell
   scoop bucket add foldmark-local <path-to-a-folder-containing-foldmark.json>
   scoop install foldmark-local/foldmark
   foldmark version
   scoop uninstall foldmark
   ```
   Confirm the shim works, `foldmark serve` opens the UI, and uninstall
   leaves the Foldmark data directory untouched.
3. **Publish a bucket** (Scoop has no single central submission for a
   new app like this; the realistic routes are):
   - Own bucket repo, e.g. `abdullahhassan5147-ops/scoop-foldmark` with
     `bucket/foldmark.json` copied from here, then users run
     `scoop bucket add foldmark https://github.com/abdullahhassan5147-ops/scoop-foldmark`
     and `scoop install foldmark/foldmark`. Add the standard Scoop
     bucket GitHub Actions (Excavator) so `checkver`/`autoupdate` run
     automatically. This is Abdullah's repo to create.
   - Or, later and only with real usage/reputation, propose it to
     Scoop's `extras` bucket. Do not claim either exists until it does.

Nothing here has been submitted or published; docs must not claim
`scoop install foldmark` works until a bucket containing this manifest
(with the real hash) is actually live.
