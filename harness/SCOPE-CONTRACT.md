# Scope contract

Allowed dirty paths (verifier enforces):
- `crates/`
- `harness/`
- `Cargo.toml`
- `Cargo.lock`
- `.gitignore`
- `README.md`
- `PRIVACY.md`
- `server.json`
- `npm/package.json`
- `packaging/windows/foldmark.nsi`

Forbidden without explicit Abdullah approval: push, publish,
release, crates.io/npm upload, public claims, laptop-browser use,
modifying user university files. Tree-sitter is a separate later
project. Ship to users only after fixes + Council + Latitude gate.

Scope extended 2026-12-19 unblock wave (steps 1-4): masking-bound
docs (README/PRIVACY) and version-bump surfaces only. No other
docs/packaging/distribution files without explicit approval.
