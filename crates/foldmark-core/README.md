# foldmark-core

Core library of [Foldmark Studio](https://github.com/abdullahhassan5147-ops/foldmark-studio):
living local index, hybrid retrieval, cited token-budgeted context
packages, Proof Mode receipts, sessions and audit. Dependency-light
(only `foldmark-embed`), fully offline, no telemetry.

Most users want the `foldmark` binary crate instead:

```sh
cargo install foldmark
```

Embedded BPE merge tables under `data/` derive from OpenAI's tiktoken
(MIT); see `data/ATTRIBUTION.md`.

- Website: https://abdullahhassan5147-ops.github.io/foldmark-studio/
- Source: https://github.com/abdullahhassan5147-ops/foldmark-studio

MIT licensed. Built by Abdullah with AI assistance.
