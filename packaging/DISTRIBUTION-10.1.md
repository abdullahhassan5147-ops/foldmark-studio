# Distribution plan — 10.1 (prepared, not published)

Status key: ✅ exists in tree · 🟡 prepared here, unbuilt/untested ·
⬜ not started · 🔒 maintainer-only step. Nothing in this file has been
published; the release workflow version is deliberately untouched until
the coordinator bumps it in one sweep (see AUDIT-10.1.md §2).

| Channel | Status | Notes |
|---|---|---|
| Windows installer (NSIS, per-user, no admin) | ✅ | `packaging/windows/foldmark.nsi`; unsigned, SmartScreen guidance in README |
| Windows portable | 🟡 | `foldmark.exe` already ships as a release asset; 10.1 adds a `Foldmark-Studio-<ver>-portable.zip` (exe + README + LICENSE) and README install text. No registry/PATH writes; data dir still per-user (`FOLDMARK_HOME` to relocate) |
| Linux x86_64 tarball | 🟡 | Add `foldmark-<ver>-linux-x86_64.tar.gz` (binary + README + LICENSE) to release workflow assets + SHA256SUMS. Build on the oldest practical glibc baseline; test on Fedora + Debian before claiming either |
| Fedora RPM | 🟡 | `packaging/fedora/foldmark.spec` prepared; **not built or install-tested**. Next: `rpmbuild` on Fedora, clean install/remove test, then decide COPR vs release-attached RPM. Do not advertise Fedora support until then |
| Android APK | ✅ | Sideload, API 26+, zero permissions, debug-signed and labelled; Play Store ⬜ (needs release signing + store account 🔒) |
| Source zip | ✅ | `git archive` in workflow; zero external crates, builds offline |
| Checksums | ✅ | `SHA256SUMS.txt` over all assets; budget gate must show no SKIP for release assets |
| Code signing (Windows) | 🔒 | SignPath Foundation application is maintainer-only; policy text already in README; `packaging/SIGNING.md` steps need refreshing from the 7.0 framing. Never self-sign |
| Update check | ⬜ by design | None exists. Consent design below must ship **before** any code |

## Update-check consent design (binding if ever implemented)

1. Off by default. First-run (or settings) opt-in dialog in plain
   language: what is checked, how often, exactly what leaves the device
   (a version fetch; no identifiers, no usage data), and how to turn it
   off. Declining is one click and permanent until changed in settings.
2. Check = fetch a static version file over HTTPS; compare locally.
   No auto-download, no auto-install: notify with a link to the release
   page and its SHA256SUMS; the user installs.
3. Failure is silent and offline behaviour is unchanged. No retry storms.
4. PRIVACY.md updated in the same release that adds it; the changelog
   calls it out. Android stays zero-permission, so no update check there.

## Release checklist (per release)

- [ ] One version sweep: crates, NSIS, APK script + android/README,
      workflow, budget gate, README title/links/names, UI/mobile/docs
      footers, packaging/README — grep for the old version outside
      changelog/history and get zero hits
- [ ] `cargo test --release`, eval gate, demo regression, budget gate
      (no SKIP on shipped assets)
- [ ] Bench harness + math-preservation re-run on the release binary;
      numbers updated with version/corpus/seed/machine
- [ ] Assets: installer, portable zip, exe, Linux tarball, APK, source
      zip, packs (separate), SHA256SUMS.txt covering all of them
- [ ] Release notes: unsigned/SmartScreen honesty, known failures,
      upgrade/migration note
