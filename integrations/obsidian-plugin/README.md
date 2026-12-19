# Foldmark Obsidian plugin — skeleton

Desktop-only plugin skeleton: ribbon/command to index your vault and build a
cited, token-budgeted package for a goal via the local `foldmark` CLI, saved
as a Markdown note under `Foldmark/` (configurable) and copied to clipboard.
Shows the proof receipt (tokens saved / masked / engine) when the engine
reports one; says so plainly when it does not.

**Status: skeleton, install from source. Not in Obsidian Community Plugins yet.**
The no-plugin vault workflow in [../obsidian.md](../obsidian.md) works today
without this.

## Install from source

1. Install Foldmark Studio 10.2 (the `foldmark` binary must be on PATH, or set
   its path in plugin settings).
2. Copy this folder to `<vault>/.obsidian/plugins/foldmark-studio/`
   (contains `manifest.json`, `main.js`, `styles.css`).
3. Obsidian → Settings → Community plugins → enable **Foldmark Studio**.

## Honest limits

- Desktop only (`isDesktopOnly`): it shells out to the local CLI, which
  mobile Obsidian cannot do. On phones use the Foldmark Android app.
- Citations are Foldmark's section/line citations, not `[[wikilinks]]`;
  your notes are never rewritten. Package notes are new files; re-running
  the same goal on the same day overwrites that day's package note.
- Packs, not tiers: Core is included and offline; the optional MiniLM
  (23.3 MB) and multilingual (42.5 MB) packs are separate downloads,
  not bundled with the plugin or Foldmark Core. The plugin's legacy
  tier dropdown records a preference only — it downloads nothing,
  selects no pack, and changes no behaviour.
- Nothing is uploaded. If your vault syncs (Obsidian Sync/iCloud/Syncthing),
  package notes sync like any other note — that is your sync choice.
- Support: GitHub Issues (public) — see ../../SUPPORT.md.
