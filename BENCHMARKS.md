# Benchmarks (measured 2026-12-18, build VM, 4 cores)

Corpus: Foldmark 5.0 source tree — 79 files, 79 documents, 779 chunks, ~209,847 tokens.

| Operation | Result |
|---|---|
| Index 79 files | 436–628 ms |
| Search query | 0.005–0.093 ms |
| Goal package (8000-token budget, 27 evidence chunks, ~7983 tokens used) | 1.07–2.32 ms |
| Sample corpus index (7 files incl. PDF + DOCX) | 21 ms |
| Binary size | 758,936 B Linux · ~710 KB Windows EXE |
| Peak RSS (goal run) | ~24.5 MB |

Reproduce: `foldmark bench <folder>`.
