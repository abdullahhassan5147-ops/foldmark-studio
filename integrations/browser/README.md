# Foldmark browser extension — skeleton

Clip a page or selection into a local list, then assemble a cited Markdown
package (goal + token budget + proof receipt estimate) to copy into any AI
chat or save into a folder Foldmark indexes.

**Status: skeleton, install from source. Not on the Chrome Web Store /
Edge Add-ons / Firefox Add-ons yet.**

## Install (developer mode)

- Chrome/Edge: `chrome://extensions` → Developer mode → Load unpacked →
  choose this `integrations/browser/` folder.
- Firefox: `about:debugging` → This Firefox → Load Temporary Add-on →
  choose `manifest.json`. (Firefox MV3 differences may require adjusting the
  background declaration; treat Firefox as untested until verified.)

## Permissions, honestly

| Permission | Why |
|---|---|
| `activeTab` + `scripting` | Read title/URL/selection of the tab you are on, only when you click Clip or press the shortcut. |
| `storage` | Keep your clips in extension-local storage. |
| `clipboardWrite` | Copy the assembled package. |
| host `http://127.0.0.1/*` | Reserved for an optional, user-initiated hand-off to the local Foldmark daemon. The skeleton does not call it yet; no other hosts are requested. |

No `<all_urls>`, no reading other tabs, **no scraping behind logins**, no
automation of AI chat sites, no uploads, no analytics. Browser-internal
pages and strict-CSP pages will refuse clipping; the popup says so plainly.

## Limits

- Packaging here is local Markdown assembly with estimated tokens — not the
  full Foldmark engine. For ranked retrieval over your folders, save clips
  into an indexed folder and use the app/CLI/MCP.
- Clips are stored per browser profile until you clear them.
- Support: GitHub Issues via the popup link (public — no private details).
