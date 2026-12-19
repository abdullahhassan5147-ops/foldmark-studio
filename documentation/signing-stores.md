# Signing and store readiness (current at 10.2.1)

Nothing here has been submitted, purchased, or account-created. This is
the checklist and who must act. Detailed SignPath preparation,
including the maintainer-only MFA steps:
`documentation/signpath-checklist.md`; research: `packaging/SIGNING.md`.

## Windows installer signing

- Recommended: **SignPath Foundation** (free for open source, Pakistan
  eligible). Unsigned public releases exist (through 10.2.1), so the
  application precondition is met; acceptance is discretionary and
  includes a visibility/reputation check, so deferral until the project
  has more external signals is possible. CI would sign the installer/exe. Signing does not instantly remove SmartScreen warnings —
  reputation builds with downloads.
- Microsoft Trusted Signing: not eligible. Paid OV certificate: costs more
  than a student budget and still warns initially.
- Until signed: download copy states the installer is unsigned and building
  from source avoids the question.

## Android

- Current APK: debug-signed sideload, zero permissions (not even internet).
- Play Store needs: a release keystore (keep it backed up; losing it ends
  updates), a Play Console account (one-time fee), a privacy policy URL,
  and target-API compliance. The build script accepts a keystore via
  environment variables when Abdullah provides one; no keystore was created
  in this build.
- Verify on the physical Galaxy A12 before any store claim.

## Extension stores

- VS Code Marketplace + Open VSX: extension is 0.4.0 alpha, publisher/
  namespace `foldmark-studio` fixed in `package.json`, linux-x64 VSIX
  built and inspected; no publisher/namespace created yet. Manual VSIX
  upload needs no token; do not build the plan around an Azure DevOps
  PAT (global PATs are being retired — see
  `integrations/vscode/PUBLISHING.md`). Windows VSIX still needs a
  Latitude build + smoke test before it may ship.
- Obsidian community plugins: submission PR to obsidian-releases; manifest
  0.2.0.
- Browser stores: extension 0.3.0, store zip + Edge 300×300 logo built
  (`packaging/store-assets/`), manifest blockers fixed 2026-12-19;
  screenshots and live DOM verification still owed. Firefox AMO and
  Edge Add-ons are free; Chrome Web Store has a one-time US$5 developer
  fee that conflicts with the free-only constraint — Abdullah's
  decision, flagged in `packaging/browser-stores.md`.

All fees/accounts are Abdullah's decisions; Muse prepares artefacts and
copy, and says plainly what is unsigned, sideload-only, or alpha.
