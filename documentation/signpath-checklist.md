# SignPath Foundation signing — preparation checklist (10.2.1)

Status at 10.2.1 (re-verified 2026-12-19): **not applied, not
approved, installer unsigned.** v10.2.1 is the live Latest release.
Nothing here was submitted or account-created. Full research and options
comparison: `packaging/SIGNING.md` (checked 2026-12-18; re-check
signpath.org/terms.html on application day — conditions change).
Example CI flow, inactive on purpose: `packaging/signing-workflow.example.yml`.

Why SignPath: free for qualifying open source, publisher shown as
"SignPath Foundation", key stays in their HSM, no Pakistan restriction
published. Signing does **not** instantly remove SmartScreen warnings;
a consistent identity lets reputation accumulate across releases.
Acceptance is discretionary and includes a project-reputation/visibility
check — a new, low-visibility project may be told "not yet" and invited
to reapply once it has more external signals (users, references,
sustained activity). That is a timing risk, not a quality verdict, and
applying costs nothing. Do not pay for a certificate as a reflex if
deferred; revisit after growth milestones.

## Eligibility self-check (all must be true before applying)

- [x] OSI-approved licence, no commercial dual-licensing, no proprietary
      components. Foldmark: MIT `LICENSE` at repo root (verified
      2026-12-19), zero external crates.
- [x] Already released in the form to be signed: public unsigned
      v10.2.1 release (installer + exe + APK + source + SHA256SUMS) is
      live. Still eyeball the release page on application day.
- [x] Binaries built verifiably from source by automated CI:
      `.github/workflows/release.yml` builds exe + installer on
      GitHub-hosted runners (verified in tree 2026-12-19). Locally
      built binaries cannot be signed — the signed flow must reuse CI
      artifacts, per `packaging/signing-workflow.example.yml`.
- [x] Product-name/product-version metadata in code:
      `crates/foldmark/build.rs` version resource + NSIS
      `VIProductVersion "${VERSION}.0"` (verified in tree). Not yet
      re-verified on the shipped 10.2.1 exe/installer binaries
      themselves — do that before applying.
- [x] No malware/PUA/hacking-tool functionality; sign only own binaries.
- [x] Public "Code signing policy" section: already in `README.md`
      (roles, privacy statement, exact attribution line) — but worded
      conditionally ("Once approved: *Free code signing…*") because
      that is the truth today. On approval, remove the conditional in
      the same change that ships the first signed build; also mirror
      it on the website/download page if not already there.
- [ ] GitHub MFA for Abdullah — **unknown from the repo; only he can
      confirm.** This is the one eligibility item prep cannot verify.
- [ ] Reputation/visibility: acceptance is discretionary; a new
      low-visibility project may be deferred. Nothing to fix in code.

## Abdullah-only steps — MFA and identity (nobody does these for him)

These need Abdullah personally, in his own accounts. Muse prepares text
and config; it must never hold his passwords, TOTP seeds, recovery codes,
or API tokens, and must not create the accounts.

1. **GitHub MFA**: GitHub → Settings → Password and authentication →
   enable two-factor authentication (authenticator app preferred).
   Save recovery codes offline (not in the repo, not in chat).
   Required for all team members under SignPath conditions.
2. **SignPath account**: create it himself when applying/approved;
   enable MFA there too; save its recovery codes offline the same way.
3. **Apply** at signpath.org (Open Source programme) as repository owner:
   project name, repo URL, MIT licence, description, release/download
   URL, artifacts to sign (`foldmark.exe`,
   `Foldmark-Studio-<version>-Setup.exe`), build method (GitHub Actions).
   No payment, no identity documents expected.
4. **Answer review questions himself**; if deferred for visibility, note
   the exact reason/date in the audit folder and set a reapply trigger
   (e.g. first external users/references), rather than reapplying blindly.
5. On approval, in order: create SignPath account first, accept the OSS
   organisation invitation, confirm the CI-user email (per SignPath's
   onboarding emails); create organisation/project/signing policy/
   artifact configurations (artifact root element `<zip-file>` for
   GitHub Actions artifacts); install the SignPath GitHub app on the
   repo; enable GitHub Actions as trusted build system.
6. **CI token**: create a least-privilege SignPath CI user and paste its
   API token himself into GitHub repo secret `SIGNPATH_API_TOKEN`
   (Settings → Secrets and variables → Actions). Never commit it, never
   paste it into chat/docs. Set the four non-secret variables listed in
   `packaging/signing-workflow.example.yml`.
7. **Every signed release**: a named approver (Abdullah) manually
   approves each signing request in SignPath — a Foundation condition,
   two requests per release (exe first, then installer built around the
   signed exe). Budget the wait into release day; CI blocks until approval.
8. Ask SignPath how they want the NSIS-generated uninstaller handled in
   the artifact configuration before the first production signing.
   Use their self-signed test certificate first; production certificate
   is ordered only after they review the setup.

## Code signing policy text (publish on approval/application)

Publish in README + website + release/download pages; SignPath checks.
Fill roles truthfully (solo maintainer today — do not invent reviewers):

> ## Code signing policy
>
> Free code signing provided by SignPath.io, certificate by SignPath
> Foundation.
>
> Roles: Author, Reviewer and Approver — Abdullah Hassan
> (repository owner). Every release signing request is manually approved
> by the Approver in SignPath; only binaries built by this repository's
> GitHub Actions release workflow from tagged source are signed.
>
> Privacy: this program will not transfer any information to other
> networked systems unless specifically requested by the user or the
> person installing or operating it. Foldmark has no telemetry and its
> local daemon binds 127.0.0.1 only.

Until approval, download copy must keep stating the installer is
unsigned, SmartScreen may warn ("More info → Run anyway" only from the
official release page), SHA-256 verification against `SHA256SUMS`, and
building from source as the alternative. Never self-sign public builds.

## After first signed release — verification gate

- [ ] `Get-AuthenticodeSignature` on exe + installer: status Valid,
      signer SignPath Foundation, timestamp present.
- [ ] Fresh-VM install: record exact SmartScreen behaviour (may still
      warn until reputation builds — publish what is observed, not hoped).
- [ ] Update README/website/tutorial/release notes: remove "unsigned"
      only for artifacts actually signed; Android stays debug-signed
      sideload until its own release-keystore/Play steps are done.
- [ ] Changelog entry naming the first signed version.
