# Browser integration plan (originally 10.2; carried to 10.3 as parallel distribution work)

Status: prepared 2026-12-19 after the 10.1 consistency audit. 10.2 shipped
as Processing Intelligence instead; this plan's unchecked acceptance
criteria are this plan's gate (10.3 itself is reliability/stabilisation per SPEC-11/ROADMAP). No half-built
features: every item ships only when its acceptance criteria pass, or it is
labelled experimental with the gap stated.

## Why this next
10.1 proved reliability (math preservation 99.95%, tests 67/67, failures
published). The adoption bottleneck is friction at the moment of use:
students live in ChatGPT/Gemini/Claude tabs. This puts Foldmark there.

## Scope
1. **Extension verified in real sites** (ChatGPT, Gemini, Claude, Muse):
   select files/folder → goal + budget → preview package + preservation
   report → explicit approval → insert into chat box. Never presses Send.
   Clipboard fallback always available. Minimal permissions
   (activeTab, scripting, storage, clipboardWrite; optional 127.0.0.1 daemon).
2. **Daemon pairing**: optional local daemon for folder indexing from the
   extension; clear offline/browser-local labelling when daemon absent.
3. **Store-ready packaging**: Chrome Web Store + Firefox AMO listing copy,
   privacy declarations, screenshots; submission only with maintainer account.
4. **Consistency gate**: `tools/check-consistency.py` in CI — version strings,
   download links, profile margins, tool counts must match code truth.
5. **Performance debt from 10.1**: CLI search <100 ms at 1,000 docs
   (was 112 ms), idle CPU <1% (was 1.2%), measured on reference corpus.
6. **Support**: hosted private endpoint decision documented for maintainer;
   local queue unchanged until he approves an account.

## Acceptance criteria
- [ ] Extension flow recorded working on each of the 4 sites (or site named
      as unsupported with reason); insert never auto-sends; approval step
      cannot be bypassed.
- [ ] Permissions audit: no `<all_urls>`, no login scraping, no telemetry.
- [ ] Clipboard fallback passes with sites' DOM changed/blocked.
- [ ] Consistency checker green in CI; zero stale version/download claims.
- [ ] Search/idle targets measured and published, failures included.
- [ ] Tests 67/67 or more passing, eval 302/302 (self-authored set), demo regression, budget gate green.
- [ ] README/website/demo/extension copy identical on version and claims.
- [ ] Urdu RTL extension popup; 360px layout zero overflow.

## Out of scope (postponed per roadmap)
Chatbot, cloud, subscriptions, enterprise, social, more models,
collaboration expansion, rewrite.
