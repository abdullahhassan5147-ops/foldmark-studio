# Foldmark browser extension — package for any AI

Select files (or clip the page), state a goal, choose the AI and a token
budget, **preview** the cited package, tick explicit approval, then insert it
into the chat box on ChatGPT, Gemini, Claude, Muse, or any AI chat page —
or copy/download it instead. Foldmark never presses Send.

**Status: install from source. Not on the Chrome Web Store / Edge Add-ons /
Firefox Add-ons yet.** The insert flow is implemented against the standard
chat-input shapes (`textarea`, `contenteditable`, `role="textbox"`) and
appends below any existing draft; it has not been live-verified against each
site's current DOM, so the clipboard fallback is a first-class path, not an
afterthought.

## The workflow

1. **Add sources** — drop/choose text files (read in the popup only), or clip
   the current selection/page. Or switch to daemon mode (below).
2. **Goal, AI, budget** — the AI choice sets the token safety margin,
   the same values as the engine's model profiles (exact GPT 0%,
   Gemini 10%, Claude/Llama 12%, Muse/other generic 15% — see
   documentation/token-accuracy.md and contracts.json). Local-mode
   token counts are still rough estimates; the margin is withheld
   from the ceiling before assembly. The popup pre-selects
   ChatGPT/Gemini/Claude when the current tab is one of those sites.
3. **Preview, then approve** — the package, before/after token figures,
   passages in vs removed (with reasons, inside the package), and a
   low-confidence warning when the goal barely matches. Changing any input
   invalidates the preview and the approval.
4. **Insert / copy / download** — insert requires the approval checkbox,
   targets the current tab's chat box, keeps your existing draft, and never
   sends. If no chat box is found, copy is offered instead.

## Two engines, honestly

- **Local mode** (no daemon): a small keyword ranker in the popup over the
  text you selected. Its token counts are rough local estimates (not the
  engine's exact GPT BPE or calibrated profiles — use daemon mode for
  those). PDFs/binaries are refused plainly.
- **Daemon mode** (full engine): needs `foldmark serve` running on this
  computer (127.0.0.1:8765). Uses your indexed folders with citations,
  secret masking and receipts via `POST /api/goal`. If the daemon is not
  answering, the popup says so and local mode still works.

## Install (developer mode)

- Chrome/Edge: `chrome://extensions` → Developer mode → Load unpacked →
  choose this `integrations/browser/` folder.
- Firefox: `about:debugging` → This Firefox → Load Temporary Add-on →
  choose `manifest.json`. (Firefox MV3 differences, including optional host
  permissions, may require adjustments; treat Firefox as untested until
  verified.)

## Permissions, honestly

| Permission | Why |
|---|---|
| `activeTab` + `scripting` | Only the tab you invoked Foldmark on, only when you click Clip or Insert: read the selection, or write the approved package into the chat box. |
| `storage` | Keep your clips in extension-local storage. Selected files are never stored. |
| `clipboardWrite` | The Copy fallback. |
| optional host `http://127.0.0.1:8765/*` | Daemon mode only. Requested at the moment you preview in daemon mode, never at install; decline it and local mode still works. |

No `<all_urls>`, no host permissions for AI sites, no reading other tabs,
**no scraping behind logins**, no uploads, no analytics. Browser-internal
pages and strict-CSP pages will refuse clipping/insertion; the popup says so
plainly and offers copy instead.

## Limits

- Local-mode ranking is deliberately small; for PDFs, big folders, masking
  and receipts, run the daemon or use the app/CLI/MCP.
- Chat sites change their DOM; if insert misses, copy/paste always works.
- Clips are stored per browser profile until you clear them.
- Support: GitHub Issues via the popup link (public — no private details).
