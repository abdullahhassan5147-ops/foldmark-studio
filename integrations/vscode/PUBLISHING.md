# Publishing the VS Code extension — maintainer checklist (Abdullah only)

Status: **alpha, published nowhere.** Nothing below has been done yet; every
account/agreement/token step is Abdullah's personally (identity + legal
agreement), nobody else can do them for him. Do not publish until a
platform VSIX has been installed and smoke-tested on that platform
(Windows x64 on the Latitude at minimum; the bundled binary is the whole
point, so an untested platform package must not ship).

Publisher/namespace id is already fixed in `package.json`:
**`foldmark-studio`**, extension name **`foldmark-studio`**, so the full id
is `foldmark-studio.foldmark-studio` on both registries. The id is
permanent once created on either registry — if it is taken there, stop and
change `publisher` in `package.json` first, before creating anything.

## 0. Build one VSIX per platform (same for both registries)

Stage **only** the target platform's binary, then package with `--target`.
Targets to ship (only ones actually built + tested): `win32-x64`,
`linux-x64`, `darwin-arm64`, `linux-arm64`, `darwin-x64`, `win32-arm64`.
Do **not** ship `alpine-*` with the glibc Linux binary, and do not ship a
universal (no-`--target`) VSIX containing one platform's binary.

```sh
# example: linux-x64 (repeat per target, swapping the staged binary)
rm -rf integrations/vscode/bin
mkdir -p integrations/vscode/bin/linux-x64
cp target/release/foldmark integrations/vscode/bin/linux-x64/foldmark
chmod +x integrations/vscode/bin/linux-x64/foldmark
cd integrations/vscode
npx --yes @vscode/vsce package --target linux-x64
# inspect before uploading anywhere:
unzip -l foldmark-studio-*.vsix   # bin/linux-x64/foldmark present, nothing stray
```

`bin/` and `*.vsix` are gitignored — staged binaries and packages are
build artifacts, never committed. Bump `version` in `package.json` for
every published build (registries reject re-uploading the same version);
keep the alpha/preview labelling until that is honestly no longer true.
For a pre-release channel use `vsce package --pre-release` (odd minor =
pre-release, even minor = release, per VS Code's convention).

## 1. VS Code Marketplace (Microsoft / Azure)

1. Sign in at <https://marketplace.visualstudio.com/manage> with the
   Microsoft account that will own the publisher.
2. **Create publisher**: ID `foldmark-studio` (must match `package.json`
   exactly, cannot be changed later), Name `Foldmark Studio`. Fill in
   description/website (the GitHub repo) if offered. Verified-publisher
   domain verification is optional and needs a domain you control — skip
   it unless/until Foldmark has one; never fake it.
3. Choose how CI/manual publishing authenticates. Microsoft now
   recommends federated identity over PATs, and global (all-organizations)
   Azure DevOps PATs were retired 2026-12-01, so prefer, in order:
   - **Manual upload (simplest first publish):** on the publisher page,
     **New extension → Visual Studio Code**, upload each platform VSIX.
     No token needed at all.
   - **GitHub Actions Trusted Publishing (for automation):** publisher
     page → your publisher → **Trusted Publishing → Create**: policy name
     e.g. `Release workflow`, repository owner `abdullahhassan5147-ops`,
     repository `foldmark-studio`, workflow filename (the exact file under
     `.github/workflows/` that will publish), environment only if the
     workflow uses one. The workflow job needs
     `permissions: { contents: read, id-token: write }`, Node 22+, and
     runs `npx @vscode/vsce publish --oidc` (vsce ≥ 4.0.0). Note the
     repo's automation currently lacks the GitHub `workflows` permission,
     so adding that workflow file is also a manual step for Abdullah.
   - **PAT (not recommended, only if the above are impossible):** note
     the retirement date is disputed in current sources (VS Code docs
     said 2026-12-01; Microsoft's DevOps blog reportedly moved it to
     2027-01-27) — either way a global PAT is a dying credential, so
     treat this as a last resort and re-check on the day. Create
     an Azure DevOps organization at <https://dev.azure.com> if you have
     none, then User settings → **Personal access tokens → New Token**:
     Organization **All accessible organizations**, Scopes **Custom
     defined → Show all scopes → Marketplace → Manage**, shortest expiry
     you can live with. Copy it once into a password manager / CI secret
     (`VSCE_PAT`), never into the repo or chat. Verify with
     `npx @vscode/vsce login foldmark-studio`, publish with
     `npx @vscode/vsce publish --packagePath <file>.vsix` per platform.
     Check current Microsoft guidance first — this route is being retired.
4. After publishing, install from the Marketplace on a clean profile and
   run **Foldmark: Index workspace** + **Build context package** to prove
   the bundled binary path works end-to-end before announcing anything.

## 2. Open VSX (Eclipse Foundation)

Same VSIX files as above; same id `foldmark-studio.foldmark-studio`.

1. Create an Eclipse account at <https://accounts.eclipse.org/user/register>.
   Fill in the **GitHub Username** field with exactly
   `abdullahhassan5147-ops` — Open VSX links the accounts by that string.
2. Log in at <https://open-vsx.org> with that GitHub account (account icon,
   top right → authorize).
3. Avatar → **Settings** (Profile) → **Log in with Eclipse** → authorize.
4. Click **Show Publisher Agreement**, read it to the bottom, click
   **Agree**. (This is the Open VSX Publisher Agreement, separate from the
   Eclipse Contributor Agreement.)
5. Avatar → **Settings → Access Tokens → Generate New Token**, description
   e.g. `foldmark-publish`. Copy the token immediately into a password
   manager / CI secret named `OVSX_PAT`; it is shown once. Never commit
   it or paste it into chat/issues.
6. Create the namespace (must equal `publisher` in `package.json`):
   `OVSX_PAT=<token> npx ovsx create-namespace foldmark-studio`
   Creating a namespace does not make you its verified owner; to claim
   ownership, follow Open VSX's namespace-claim process (issue on the
   EclipseFdn/open-vsx.org repo) once the first version is live.
7. Publish each platform VSIX:
   `OVSX_PAT=<token> npx ovsx publish <file>.vsix`
   The extension first appears **Deactivated** while Open VSX scanning
   runs; wait for it to activate, then install it in a VS Code-compatible
   editor that uses Open VSX (e.g. VSCodium) and smoke-test as above.

## Rules that do not change when publishing

- Alpha honesty stays in the listing until it is not alpha: display name,
  description and README already say so; keep `preview: true` meanwhile.
- No telemetry, no network calls, no account in the extension — a store
  listing does not change the product's local-first rules.
- Tokens (Azure PAT / Open VSX) live only in Abdullah's password manager
  and CI secrets. If one leaks, revoke it first, then rotate.
