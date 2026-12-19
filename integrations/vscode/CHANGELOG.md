# Changelog — Foldmark Studio VS Code extension (alpha)

Not published on the VS Code Marketplace or Open VSX yet; install from
source / a locally built VSIX. See README.md for the honest limits.

## 0.4.0 — unreleased

- Bundled-binary support: platform-specific VSIX builds can stage the
  `foldmark` binary at `bin/<platform>-<arch>/foldmark[.exe]`.
  Resolution order is now: explicit `foldmark.binaryPath` setting >
  bundled binary > `foldmark` on PATH. The setting's default is now
  empty (= auto); previously it defaulted to `"foldmark"`, which made
  "unset" indistinguishable from an explicit PATH request. If you set
  it explicitly before, your value still wins unchanged.
- On Unix the bundled binary is `chmod 0755` if the executable bit was
  lost in packaging/extraction.
- Marketplace metadata: `pricing: Free`, `preview: true`, gallery
  banner, homepage/bugs links, workspace-only extension kind, and
  untrusted/virtual workspace declarations. Still alpha, still
  unpublished.

## 0.3.0

- Alpha skeleton: build cited context packages, index, search, status,
  MCP config, vault export, image plan, support queue, pack status,
  getting-started walkthrough. Required a separately installed
  `foldmark` binary on PATH (or via `foldmark.binaryPath`).
