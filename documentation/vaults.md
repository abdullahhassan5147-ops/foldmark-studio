# Shared vaults

A vault bundle (`.fmvault`) is your whole index as one file, made to hand to a
class or team: they import it and can search and build cited goal packages
from your material without your source files.

```bash
foldmark vault export class.fmvault --name "PF class" --role viewer --expires-days 90
FOLDMARK_VAULT_PW='…' foldmark vault export class.fmvault --passphrase-env FOLDMARK_VAULT_PW
foldmark vault inspect class.fmvault      # manifest (unauthenticated until import)
foldmark vault import class.fmvault --passphrase-env FOLDMARK_VAULT_PW
```

## Encryption vs signing — read this

- **With a passphrase:** the payload is encrypted. PBKDF2-HMAC-SHA256
  (210,000 iterations) derives keys; ChaCha20 encrypts; HMAC-SHA256
  (encrypt-then-MAC) authenticates. A wrong passphrase or any tampering is
  refused before anything is merged. The passphrase is read from an
  environment variable only, never from the command line (argv leaks into
  process lists and shell history).
- **Without a passphrase:** the bundle is integrity-signed only. Anyone with
  the file can read it. The manifest says so (`"encrypted": false`,
  "NOT private"). Signing proves it was not altered; it is not privacy.

Crypto primitives are dependency-free implementations pinned by published
test vectors (HMAC RFC 4231, PBKDF2 vectors, ChaCha20 RFC 8439) in the unit
tests. Random salt/nonce/bundle-key come from the OS CSPRNG only
(`/dev/urandom` on Linux/macOS/Android, `BCryptGenRandom` on Windows);
where no CSPRNG is available (the manual-ABI WASM build) export refuses
rather than deriving predictable bytes from the clock. Envelope v2's MAC
covers all metadata (name, role, expiry, manifest counts/titles/flags,
salt, iterations, nonce) plus ciphertext — editing `viewer` to `admin`
fails import. v1 bundles are refused; re-export them. `inspect` shows
the manifest labelled UNAUTHENTICATED until import verifies it.

## Roles are policy, not DRM

The intended policy is: `viewer` may inspect/search/build goal
packages; `editor` may also re-export; `admin` may also change roles.
Be clear about what that means today: the role is an **advisory label
in the manifest, not enforced access control** — Foldmark's commands
do not currently check the role on import, merge or re-export, and the
UI offers no role controls. Roles record the exporter's intent for
people and tools that choose to respect it. They cannot stop someone
who has the file from reading or re-exporting it, with Foldmark or
with other tools — no local format can. Treat an unencrypted vault
like a photocopy, and use a passphrase when the contents are private.

## Trust

Imported documents get `vault://<name>/<title>` paths (source paths are
hashed, never exported), carry prompt-injection labels from export time,
and are treated as untrusted shared content. Expiry is checked on import.
Sync is deliberately file-based: email it, USB it, put it in a shared
folder. There is no Foldmark server and no account.
