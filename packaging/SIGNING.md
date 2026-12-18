# Code signing: research, recommendation, and maintainer steps

Researched 2026-12-18 against Microsoft's current documentation,
SignPath Foundation's published conditions, and CA list prices checked
in December 2026. Prices and eligibility change; re-check before paying
anyone.

## The short version

**Recommendation: apply to SignPath Foundation (free) once the unsigned
7.0.0 release is public.** It is the only route that is both free and
available to an individual developer in Pakistan. Microsoft's own cheap
service is closed to individuals outside the US/Canada, and a traditional
certificate costs roughly $100–$700+/year plus hardware/cloud key storage
for exactly the same SmartScreen treatment.

Until then the installer ships **unsigned**, with honest release notes
(see "What to tell users now" below). Do **not** self-sign: a self-signed
certificate is not trusted by Windows and makes the warning worse, not
better.

## Why SmartScreen warns at all

SmartScreen reputation is built per publisher identity and per file over
downloads/time. A brand-new unsigned installer has no reputation, so
Windows shows "Windows protected your PC" with the publisher listed as
unknown. Signing with a recognised certificate does not remove the
warning on day one either — since 2024 even EV certificates no longer
bypass SmartScreen (Microsoft removed that behaviour) — but a consistent
signing identity lets reputation accumulate across releases instead of
restarting from zero every version. That accumulation is the real prize.

## The options, honestly

### 1. SignPath Foundation — free for open source ✅ recommended

SignPath Foundation holds a code-signing certificate in its own name and
signs qualifying open-source projects' CI-built binaries through
SignPath.io. The publisher shown to users is "SignPath Foundation".
Microsoft's own signing-options page lists it for open-source projects.

Conditions (from signpath.org/terms.html, checked 2026-12-18):

- OSI-approved licence, no commercial dual-licensing, no proprietary
  components. Foldmark: MIT `LICENSE` in the repo root, zero external
  crates — qualifies on this point.
- No malware / potentially unwanted programs; no hacking tools.
- Actively maintained, documented functionality, and **already released
  in the form to be signed** — so the unsigned 7.0.0 installer must be
  published first, then apply.
- Sign only your own project/binaries, built verifiably from source by
  an automated build (our GitHub Actions release workflow). Locally
  built binaries cannot be signed this way.
- MFA for all team members on GitHub and SignPath; named Authors /
  Reviewers / Approvers; **every release needs manual approval** by an
  approver in SignPath.
- A public **"Code signing policy"** section on the project home page
  and download/release pages, including the exact attribution
  *"Free code signing provided by SignPath.io, certificate by SignPath
  Foundation"*, team roles, and a privacy statement (ours is easy:
  "This program will not transfer any information to other networked
  systems unless specifically requested by the user or the person
  installing or operating it" — true: no telemetry, daemon binds
  127.0.0.1 only).
- Signed binaries must carry product-name and product-version metadata,
  consistent per build. Done: `crates/foldmark/build.rs` embeds the
  version resource ("Foldmark Studio", version from `Cargo.toml`) and
  the NSIS installer carries matching `VIProductVersion` metadata.
- Acceptance is discretionary and includes a project-reputation check
  ("we cannot sign binaries based on source code that nobody knows").
  A brand-new project may be told to come back with more history. That
  is the main risk, and it costs nothing but time.

Cost: **$0**. No identity documents, no payment, no hardware token —
the key stays in SignPath's HSM. Country: no Pakistan restriction
published; eligibility is about the project, not the maintainer's
residence.

### 2. Microsoft Azure Artifact Signing (formerly Trusted Signing) — not available to us

Microsoft's managed signing service: Basic tier $9.99/month (~$120/year,
5,000 signatures/month), no token, CI-friendly, reputation builds over
time. It would be the obvious paid choice — **except eligibility**:
publicly trusted certificates go to organisations in the US, Canada, EU,
UK (Microsoft's options page; the quickstart lists a few more countries
for organisations) and to **individual developers in the US and Canada
only**. An individual in Pakistan cannot enrol, and it does not accept
free/trial Azure subscriptions. Revisit only if eligibility expands or
the project ever signs as an organisation in a listed country.

### 3. Traditional OV / IV certificate from a CA — the paid fallback

Available worldwide, including to verified individuals (some CAs call
the individual product IV). December 2026 list prices for one year:
roughly **$99–$129 at the cheap end** (Certum via resellers, SSL.com)
up to $529–$996 (GlobalSign/Sectigo/DigiCert direct). Since June 2023
the private key must live on FIPS-certified hardware or a cloud HSM —
no downloadable `.pfx` — so add either a USB token (SSL.com lists a
YubiKey at $379; some CAs bundle a token) or a cloud-signing
subscription (e.g. SSL.com eSigner from ~$180/year, Certum SimplySign
often bundled). Realistic first-year total for a solo developer:
**~$200–$500**, renewing yearly (certificates are now capped at
~460 days validity). Identity validation: government ID and address
verification with the CA, several business days. Publisher name shown
is your legal name. SmartScreen: same reputation-building as SignPath.

### 4. EV certificate — not worth it

$349–$1,272/year at list, registered organisations only (individuals
cannot get EV), stricter vetting. Its one famous benefit — instant
SmartScreen bypass — was removed by Microsoft in 2024. EV is still
needed for kernel-driver signing and some enterprise procurement;
neither applies here. Do not buy EV for Foldmark.

### 5. Self-signed — never for public releases

Free and instant, and useless publicly: Windows does not trust the
certificate, SmartScreen blocks harder, and users would have to install
your root certificate by hand (which nobody should ever be asked to
do). Fine for local testing only. Shipping unsigned with honest notes
is strictly better.

### Also worth knowing: Microsoft Store (MSIX)

Publishing an MSIX package through the Microsoft Store gets free
Microsoft re-signing and no SmartScreen warnings, worldwide. It means
Store packaging/certification and a Partner Center account, and the
Store build is a different distribution channel from the GitHub
installer. A reasonable later addition; not a substitute for signing
the direct-download installer, and not needed to fix the GitHub release.

## Exact steps for the maintainer (Abdullah) — SignPath route

These need you personally; nobody should do them in your name:

1. **Publish the unsigned 7.0.0 release first** (installer + exe + APK +
   source zip + SHA256SUMS). SignPath requires the project to already
   be released in the form to be signed.
2. **Turn on MFA** on your GitHub account if it is not already on
   (required for all team members).
3. **Add the "Code signing policy" section** to the README / website /
   release page (text can be prepared for you; it must include the
   attribution line, team roles, and the privacy statement above).
   Add it when applying, or immediately on approval — SignPath checks.
4. **Apply at signpath.org** (Open Source → apply) as the repository
   owner: project name, repository URL, MIT licence, description,
   download/release URL, artifacts to sign (`foldmark.exe` and
   `Foldmark-Studio-<version>-Setup.exe`), build method (GitHub
   Actions). No payment, no identity documents.
5. **Wait for review** (days to a couple of weeks; possibly a
   reputation-based "not yet"). Answer their questions yourself.
6. On approval: create the SignPath organisation/project/signing
   policy/artifact configurations, install the SignPath GitHub app on
   the repo, create a least-privilege CI user, and put its API token in
   the repo secret `SIGNPATH_API_TOKEN` yourself. Then the workflow in
   `signing-workflow.example.yml` can be activated (moved into
   `.github/workflows/` and merged into the release flow).
7. For every signed release afterwards: approve the signing request in
   SignPath when the email arrives (manual approval is a condition).

NSIS note to raise with SignPath when configuring: signing needs two
requests per release — sign `foldmark.exe` first, build the installer
around the signed exe, then sign the installer. Ask how they want the
NSIS-generated uninstaller handled in the artifact configuration.

## What to tell users now (unsigned 7.0.0 release notes)

> **Windows SmartScreen:** the 7.0.0 installer is not yet code-signed,
> so Windows may show "Windows protected your PC" because the publisher
> is not yet recognised. That warning means "new and unknown", not
> "known harmful". If you downloaded from this official release page,
> choose **More info → Run anyway**. You can verify the download first:
> compare its SHA-256 with `SHA256SUMS` in this release, or build from
> the source zip yourself. Code signing is being arranged through
> SignPath Foundation's free programme for open-source projects; once
> approved, signed releases will build SmartScreen reputation over time.

## Sources (checked 2026-12-18)

- Microsoft, "Code signing options for Windows app developers":
  https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options
- SignPath Foundation conditions: https://signpath.org/terms.html
- SignPath GitHub Actions connector docs:
  https://docs.signpath.io/trusted-build-systems/github
- CA list-price comparisons checked December 2026 (SSL.com, DigiCert,
  Sectigo, GlobalSign, Certum): https://my-ssl.com/learn/code-signing-certificate-price
  and https://onesign.global/blog/industry-news/code-signing-certificate-prices-2026/
