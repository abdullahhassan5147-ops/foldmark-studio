# Privacy and trust model

- **Local-first.** Indexing, search and packaging happen on your device.
  The desktop daemon binds 127.0.0.1 only. The Android app declares no
  internet permission at all, so it cannot upload anything.
- **No account, no cloud, no telemetry.** Nothing phones home.
- **Masking before packaging.** Secrets and conservative PII patterns
  (keys, tokens, passwords, bearer tokens, emails, card numbers,
  CNIC-shaped ids) are masked in the text that enters the index and on
  title/path/source/citation surfaces. Masking is best-effort and
  pattern-based, not a guarantee — known shapes are covered, novel or
  obfuscated-beyond-bounded-spans secrets can pass —
  treat packages as you would any excerpt of your files.
- **Per-folder rules.** `.foldmarkignore` patterns exclude files from
  indexing entirely.
- **Audit log.** Every package records time, tool, goal, budget, tokens,
  chunk count, SHA-256 and session id in the local audit log.
  Document content is never logged. `foldmark audit` reads it back.
- **Reproducible packages.** Each package carries a SHA-256 manifest; the
  same index and goal produce the same package and the same hash.
- **The only outbound paths are explicit and yours** (same list as
  PRIVACY.md): (1) you paste/insert a package into an AI chat — that is
  you sending an excerpt to that service under its terms; (2)
  complaints/support — the local queue transmits nothing, and choosing
  to file opens a **public** GitHub issue in your browser with a clear
  warning first (see complaints.md); (3) optional model packs —
  separate downloads you explicitly choose and install from a file,
  never silent, not bundled, Core works offline forever without them;
  (4) shared vaults — files you export and hand to people yourself
  (passphrase-encrypted, or integrity-signed only and labelled not
  private). Nothing is sent silently on any of these paths.
- **Integrations.** Browser/Obsidian/VS Code doors are local clients;
  the browser extension requests no broad host access, does not scrape
  behind logins, and inserts into a chat box only after your explicit
  approval (it never presses Send).
