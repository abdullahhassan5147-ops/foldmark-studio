# Foldmark Studio 6.0 — Reddit launch drafts

> **How to use these:** Abdullah posts these himself, from his own account, disclosing
> he's the author. No astroturfing, no alt accounts, no vote manipulation, no
> fabricated provenance. Post only **after** the GitHub repo is live and the link works.
> Space the posts out (days apart), reply to every comment honestly and on-topic,
> and check each subreddit's current rules in the sidebar before posting — rules change.
> Suggested order: r/SideProject first (lowest risk, feedback), then r/LocalLLaMA,
> then r/rust once there's a release binary people can download.

---

## 1. r/SideProject

**Rule risks:** Self-promotion is allowed here if you're a genuine participant and
transparent that it's your project. Don't spam; one post, engage in comments.
Avoid marketing-speak titles.

**Title options:**
- I built Foldmark: it turns your local documents into cited, token-budgeted evidence packages for AI — fully offline, one 740 KB binary
- My side project answers one question: "give me the evidence for this goal, in N tokens, with citations — and tell me what you left out"

**Body:**

Hi all — I'm the author of Foldmark Studio, and I just shipped 6.0.

**The problem:** I kept manually assembling context for AI chats — copying chunks
of PDFs, notes and code into a prompt, guessing at token counts, and having no
record of what I left out or where a claim came from.

**What Foldmark does:** It indexes your local documents (notes, PDFs, DOCX, code,
HTML, email, tables) and answers one question: *"Give me the evidence for this
goal, in N tokens, with citations — and tell me what you left out."*

**How it works:**
- `foldmark index ~/notes` — recursive indexing, secrets masked before storage
- `foldmark goal "Prepare me for the normalization viva" --budget 6000` — BM25
  ranking with heading boosts, near-duplicate removal, a per-source diversity cap,
  and a hard guarantee the package fits the budget. Every chunk carries a citation,
  and relevant material that didn't fit is listed with the reason.
- `foldmark serve` — a local UI (library, goal composer with budget meter, evidence
  cards you can pin/exclude, omitted panel, package preview, Ctrl+K palette)
- `foldmark mcp` — an MCP server, so AI agents can query your documents directly
  instead of you copy-pasting context by hand

**The constraints I set myself:** one binary (~740 KB), zero dependencies
(JSON/DEFLATE/HTTP/MCP implemented in-tree in Rust), binds 127.0.0.1 only,
no accounts/cloud/telemetry. Indexing 79 files takes ~0.45 s; building an
8,000-token package takes 1–2 ms; peak memory ~25 MB. It runs comfortably on
my old Dell Latitude.

**Honest limits:** token counts are labelled estimates, not exact tokenizers.
No OCR for scanned PDFs yet, no spreadsheet/image extraction, unsigned binaries,
polling file watcher. It's a working prototype built alongside the previous
version, and the README documents all of this.

Repo + live browser demo: https://github.com/abdullahhassan5147-ops/foldmark-studio

I'd genuinely like feedback — especially: would you rather query your documents
through an agent (MCP) or keep building packages yourself in a UI?

---

## 2. r/LocalLLaMA

**Rule risks:** This community is allergic to undisclosed self-promo and cloud
products. Lead with the local/offline angle, disclose authorship in the first
line, be technical, don't oversell, and be ready for hard questions about
tokenizer accuracy and comparisons with RAG stacks. Only post once the repo
and demo link actually work.

**Title options:**
- Foldmark: local, offline, token-budgeted evidence retrieval for your documents — MCP server + CLI, zero dependencies, nothing leaves your machine
- Instead of pasting context into chats, I made my documents answer agents directly (MCP, BM25, hard token budgets, citations + omitted-material review)

**Body:**

Disclosure: I'm the author. Foldmark Studio 6.0 is a local-first context engine
for people who run models/agents against their own documents and don't want
those documents leaving the machine.

**What it is:** A single ~740 KB Rust binary (zero external crates — JSON,
DEFLATE, HTTP and MCP are implemented in-tree) that indexes local files
(txt/md/PDF/DOCX/HTML/CSV/JSON/email/code), masks obvious secrets at index
time, chunks heading-aware with line numbers, and serves goal-based retrieval:

- **CLI:** `foldmark goal "Explain TCP congestion control" --budget 8000`
  returns a Markdown evidence package: BM25 ranking (heading/title boost,
  phrase bonus), near-duplicate removal, per-source diversity cap, citations
  on every chunk, and an omitted-material list explaining what didn't fit and why.
- **MCP:** `foldmark mcp` exposes `foldmark_goal`, `foldmark_search`,
  `foldmark_status`, `foldmark_index` over stdio, so an agent can pull cited
  evidence from your corpus mid-task within a token budget you control.
- **UI/daemon:** `foldmark serve` — localhost-only web UI with library, goal
  composer + budget meter, pin/exclude evidence cards, omitted panel, package
  preview, Ctrl+K. The daemon re-indexes watched folders automatically.

**Numbers (measured, reproducible via `foldmark bench`):** index 79 files /
779 chunks / ~210k tokens in 436–628 ms; search 0.005–0.093 ms; 8,000-token
goal package in 1.07–2.32 ms; peak RSS ~24.5 MB. Binds 127.0.0.1 only, no
telemetry, no accounts, index is an inspectable JSON file in `~/.foldmark6`.

**Where it's weak, honestly:** token counts are estimates (~4 chars/token
adjusted), labelled as such — no per-model tokenizer yet, so treat budgets as
approximate. BM25 only, no embeddings (deliberate: offline, tiny, explainable
ranking — but I'd like to hear if you'd trade that for vectors). No OCR, no
spreadsheets/images yet. Unsigned binaries.

Repo + in-browser mini-demo of the goal engine:
https://github.com/abdullahhassan5147-ops/foldmark-studio

Question for this sub: for agent context, do you prefer deterministic,
citable, budget-fitted retrieval like this, or embedding RAG despite the
opacity? Genuinely deciding where 6.1 goes.

---

## 3. r/rust

**Rule risks:** r/rust allows project posts ("show r/rust" style) but expects
technical substance, not marketing. Flair appropriately, talk about the
engineering trade-offs, and don't post until the code is public and builds
cleanly with `cargo build --release`. Expect scrutiny of the zero-dependency
claim — which is fine, it's true and verifiable in Cargo.toml.

**Title options:**
- Foldmark 6.0: a zero-dependency Rust binary (~740 KB) implementing its own JSON, DEFLATE, HTTP and MCP to serve cited, token-budgeted evidence from local documents
- I removed every crate from my project — own JSON/DEFLATE/HTTP/MCP in-tree — here's what that bought and what it cost

**Body:**

Disclosure: author here. Foldmark Studio 6.0 is a local, offline context
engine: it indexes your documents and answers "give me the evidence for this
goal, in N tokens, with citations, and tell me what you left out" via CLI,
a localhost daemon + UI, and an MCP server for AI agents.

The Rust-specific decision I want feedback on: **zero external crates.**
The workspace is two crates (`foldmark-core`: extraction, chunking, secret
masking, BM25, goal retrieval; `foldmark`: CLI + daemon + MCP stdio server,
UI embedded at compile time). JSON parsing/serialising, DEFLATE inflate
(for PDF FlateDecode streams and DOCX), the HTTP server and the MCP
JSON-RPC layer are all implemented in-tree.

**What it bought:** a 758,936-byte Linux binary (~710 KB Windows), offline
builds, no supply-chain surface, ~24.5 MB peak RSS, index of 79 files in
436–628 ms, goal packages in 1–2 ms. It runs happily on a 2017 Latitude.

**What it cost:** fewer formats (no OCR, spreadsheets or images yet — each
would mean writing or vendoring a lot), a polling file watcher instead of
OS events, a single JSON index file, and token counts that are honest
estimates rather than a real tokenizer. The README documents every one of
these trade-offs rather than hiding them.

**How the pieces work, briefly:**
- CLI: `index`, `goal --budget N`, `search`, `status`, `serve`, `mcp`, `bench`
- Goal retrieval: BM25 + heading/title boost + phrase bonus, greedy budget
  fitting with dedupe + diversity cap + omitted-material accounting
- MCP: stdio JSON-RPC, four tools (`foldmark_goal/search/status/index`)
- UI: single-file HTML embedded in the binary, Docs-calm × dark-studio,
  Ctrl+K palette, pin/exclude evidence, omitted panel, package preview

Repo: https://github.com/abdullahhassan5147-ops/foldmark-studio
(`cargo build --release && cargo test --release` — 12/12 tests.)

I'd especially value critique of the in-tree DEFLATE/JSON implementations
and whether you'd keep zero-deps or take the ecosystem crates at this point.
