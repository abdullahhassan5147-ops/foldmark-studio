# Signing and store readiness (10.0)

Nothing here was submitted, purchased, or account-created during the 10.0
build. This is the checklist and who must act.

## Windows installer signing

- Recommended: **SignPath Foundation** (free for open source, Pakistan
  eligible). Apply after the unsigned public release exists; CI signs the
  installer/exe. Signing does not instantly remove SmartScreen warnings —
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

- VS Code Marketplace: publisher account + PAT; extension is 0.3.0 alpha.
- Obsidian community plugins: submission PR to obsidian-releases; manifest
  0.2.0.
- Chrome Web Store / Firefox AMO: developer account (Chrome has a one-time
  fee); the extension keeps minimal permissions and is labelled alpha, load-unpacked.

All fees/accounts are Abdullah's decisions; Muse prepares artefacts and
copy, and says plainly what is unsigned, sideload-only, or alpha.
