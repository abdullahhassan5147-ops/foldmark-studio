# Privacy — Foldmark Studio

Short version: **Foldmark runs on your device. There is no account, no
cloud, and no telemetry. This program will not transfer any information
to other networked systems unless specifically requested by the user or
the person installing or operating it.**

## What stays on your device

- Your files are indexed and searched locally. The desktop daemon binds
  `127.0.0.1` only and refuses non-loopback Host/Origin requests (a
  website cannot POST to it; DNS rebinding is refused) — it is not
  reachable from your network or other browser tabs.
- The Android app declares **zero permissions** (no internet permission
  at all), so it cannot upload anything.
- Indexes, sessions, receipts and the audit log live in Foldmark's local
  data directory (`foldmark status` shows where; `FOLDMARK_HOME`
  overrides). The audit log records time, tool, goal, budget, token
  counts and hashes — never document content.
- Secret/PII masking is best-effort, pattern-based, and runs before
  packaging across content, titles, paths, source names, citations and
  JSON/receipt surfaces (receipts carry counts, never values). Known
  shapes are covered, including encoded/markup-split/split-secret
  variants within bounded spans, `Bearer`/`Basic` scheme values split
  across a newline, and explicit `credential`/`session_id`/`cookie`/
  `session`/`auth` assignments; homoglyph keywords, bare encoded
  secrets with no keyword or known prefix, short all-letter values
  after a space, a 5th chained pure-alpha split fragment,
  pure-lowercase base64 after `Basic`, and novel token formats can
  pass. It is a safety net,
  not a guarantee: read a package before pasting it anywhere, and
  remember the receiving chat's terms apply to what you paste.

## The only outbound paths — all explicit, all yours

1. **You paste a package into an AI chat.** That is you sending an excerpt
   of your files to that service, under its terms. Foldmark itself sends
   nothing.
2. **Complaints/support.** The local support queue transmits nothing.
   Choosing to file on GitHub opens a **public** issue in your browser,
   with a warning first. Do not include private documents or personal
   details in a public issue.
3. **Optional model packs** are separate downloads you explicitly choose
   and install from a file; nothing downloads silently, and Core works
   offline forever without them.
4. **Shared vaults** are files you export and hand to people yourself.
   Passphrase-encrypted vaults use OS-CSPRNG salt/nonce (Windows
   BCryptGenRandom, /dev/urandom elsewhere; the WASM build refuses to
   export rather than use weak randomness) and the MAC authenticates
   all metadata. Integrity-signed-only vaults are labelled not private. Role labels are advisory policy recorded
   in the manifest — not enforced access control, and not DRM.

## Updates

Foldmark currently makes **no update checks** and no network requests of
its own. If an update check is ever added, it will be opt-in, off by
default, ask for explicit consent first, send nothing but a version
fetch, and be documented here before it ships.

## Browser extension / integrations

The browser extension requests minimal permissions
(`activeTab`, `scripting`, `storage`, `clipboardWrite`) and host access
to `127.0.0.1` only. It does not scrape behind logins and uploads
nothing. VS Code/Obsidian doors are local clients of the same engine.

Detail: [documentation/privacy.md](documentation/privacy.md) ·
[documentation/complaints.md](documentation/complaints.md)
