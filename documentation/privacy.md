# Privacy and trust model

- **Local-first.** Indexing, search and packaging happen on your device.
  The desktop daemon binds 127.0.0.1 only. The Android app declares no
  internet permission at all, so it cannot upload anything.
- **No account, no cloud, no telemetry.** Nothing phones home.
- **Masking before packaging.** Secrets and conservative PII patterns
  (keys, tokens, passwords, bearer tokens, emails, card numbers,
  CNIC-shaped ids) are masked in the text that enters the index, so they
  cannot leak into a package. Masking is pattern-based, not a guarantee —
  treat packages as you would any excerpt of your files.
- **Per-folder rules.** `.foldmarkignore` patterns exclude files from
  indexing entirely.
- **Audit log.** Every package records time, tool, goal, budget, tokens,
  chunk count, SHA-256 and session id in the local audit log.
  Document content is never logged. `foldmark audit` reads it back.
- **Reproducible packages.** Each package carries a SHA-256 manifest; the
  same index and goal produce the same package and the same hash.
- **Complaints are the one outbound path, and they are explicit.** The
  complaints form opens a public GitHub issue in your browser with a clear
  warning. Nothing is sent silently. See complaints.md.
- **Optional packs.** Smart/Pro model packs are separate downloads you
  explicitly choose; they are not bundled and never download silently.
  Core works offline forever. Browser/Obsidian/VS Code doors are local
  clients; the browser skeleton requests no broad host access and does
  not scrape behind logins.
