# Foldmark Studio 10.0.0 — the bound ledger

Your files, ready for any AI, without leaving your computer. 10.0 is the
platform leap: Urdu and English finally share one meaning space, indexes
can be shared as vaults, complaints can stay private, and every surface was
redesigned as a bound ledger — receipt first, packs as a ledger list, never
tiers.

## Highlights

- **Multilingual pack (optional, 42.5 MB):** paraphrase-multilingual-MiniLM
  pruned to Latin + Arabic-Urdu scripts, int8, pinned-hash verified.
  English↔Urdu same-meaning cosine 0.603 measured. Core stays complete
  offline; MiniLM English pack (23.3 MB) also remains.
- **Shared vaults:** `.fmvault` bundles, passphrase-encrypted or
  signed-only (labelled not private), viewer/editor/admin roles, expiry,
  injection labels.
- **Private support queue:** redacted, deduplicated, triaged, local only;
  nothing transmitted. Public GitHub route remains, with its warning.
- **Images & diagrams:** vision-token plans per model (labelled estimates),
  SVG/Mermaid/DOT/PlantUML indexing, image metadata extraction.
- **Eval 302/302** (self-authored set, not independent labelling) with failures published; budget proxy 97/100 at
  500 tokens, citations 100% verified.
- **Bound-ledger redesign:** app/website/demo/mobile, first screen is work,
  proof receipt before package, Urdu RTL key strings (detailed copy English; mobile English-only), dark theme. MCP 12 tools;
  VS Code/Obsidian/browser doors updated.

## Honest limits

Installer/APK unsigned or debug-signed until SignPath/Play steps complete
(see signing-stores.md). Multilingual pack covers Latin + Arabic-Urdu
scripts only; embedding is slow on weak CPUs (~296 ms/embedding on the
throttled build VM; no A12 timing yet). Vault roles are policy, not DRM;
Windows/WASM vault randomness is weaker than Linux/macOS. Vision tokens
are estimates. Hand-written eval questions are authored by us.

## Assets (CI-built)

Windows installer + `foldmark.exe`, Android APK (zero permissions), source
zip, both `.fmpack` files, SHA256SUMS. Verify hashes before installing
packs; `foldmark pack install` refuses anything off-pin.
