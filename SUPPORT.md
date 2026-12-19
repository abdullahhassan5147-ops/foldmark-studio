# Support

Customer support is the number one priority for Foldmark Studio. If
something is wrong, confusing or missing, we want to hear about it, verify
it, fix genuine problems as soon as possible, and reply helpfully.

## How to get help or complain

1. **In the app or on the website** — use the *Complaints & support*
   section. It fills in your Foldmark version and platform for you and
   opens a ready-made GitHub issue. Press "Submit new issue" there to send.
2. **Directly on GitHub** —
   <https://github.com/abdullahhassan5147-ops/foldmark-studio/issues/new?template=complaint.yml>
3. **No GitHub account?** Use "Copy instead" in the complaints form and
   paste the text wherever you reach us.

## Privacy warning — please read

GitHub issues are **public**. Anyone can read what you write there. Do not
include passwords, private documents, or personal details. If your problem
involves a private file, describe the file type and the behaviour in
general terms; that is almost always enough to reproduce it.

Why GitHub? The website is static and the apps are local-first, so neither
can write to the maintainer's laptop directly. GitHub Issues is the
reachable inbox; every complaint is then mirrored to the maintainer's
laptop (`D:\FoldMark\complaints`) by `tools/complaints-sync.py`, checked
every few hours, verified for whether it is genuine and reproducible, and
answered on the issue. The local private support queue (`foldmark support add/list/export`)
transmits nothing; a hosted private endpoint is designed, not deployed,
pending maintainer approval. The public warning above stands for GitHub.

## 10.2 specifics that help us help you

- Which **door** you used: app, CLI, MCP, VS Code, browser extension/
  bookmarklet, Obsidian, or Android share sheet/widget.
- Which **pack** is installed (`foldmark pack status`: none / MiniLM / multilingual) and, for package problems, the proof
  receipt figures (tokens used/saved, masked count, engine, model token
  profile + margin) — these contain no document content.
- Package/intent surprises (10.2): tell us the exact goal wording and
  whether you expected conversion/preservation or selective retrieval,
  plus corpus size vs budget — intent misrouting is a first-class bug.
- Token-count surprises: tell us the profile, requested budget and what
  the destination model reported. That feeds the measured error-rate
  table in BENCHMARKS-9.md; accuracy complaints are first-class bugs.

## What to include

- Foldmark version (app header, or `foldmark version`)
- Platform (Windows / Android / Web / Linux / macOS) and device if relevant
- What you did, what you expected, what happened instead
- The smallest steps that reproduce it, if you can
- Error messages and file types involved — never private file contents

## What happens next

- Complaints are checked regularly (aim: every few hours; best-effort,
  not a guaranteed response time).
- Each one is verified: is it genuine, and can it be reproduced?
- Genuine issues are fixed as soon as possible and the fix is noted in the
  changelog; the issue gets a reply explaining the outcome either way.
- Spam and abuse are closed without ceremony, so real complaints get the
  attention.

Thank you for telling us. A complaint we can reproduce is a gift.

## Private route (10.0)

If a report contains anything private, do not post it publicly. Queue it
locally instead: `foldmark support add "…"` (or "Queue privately" in the
app). It is redacted on your computer, stored only there, and
`foldmark support export` makes a bundle you can send through a channel you
trust. Nothing is transmitted by Foldmark itself.
