// Foldmark browser extension (MV3, 10.1 workflow) — background service worker.
// Deliberately minimal: the keyboard command clips the selection (or page
// title/URL) from the ACTIVE tab into extension storage. Packaging, preview,
// approval and insert all live in the popup. No host access to arbitrary
// sites, no login scraping, no network calls from here.
"use strict";
const api = typeof browser !== "undefined" ? browser : chrome;
api.commands?.onCommand?.addListener(async (command) => {
  if (command !== "clip-selection") return;
  const [tab] = await api.tabs.query({ active: true, currentWindow: true });
  if (!tab?.id) return;
  try {
    const [{ result }] = await api.scripting.executeScript({
      target: { tabId: tab.id },
      func: () => ({
        title: document.title || "Untitled page",
        url: location.href,
        selection: String(window.getSelection?.() || "").trim(),
      }),
    });
    const store = await api.storage.local.get({ clips: [] });
    store.clips.push({ ...result, captured: new Date().toISOString() });
    await api.storage.local.set({ clips: store.clips });
  } catch (e) {
    // Browser-internal pages and strict-CSP pages refuse scripting; that is
    // expected and honest — the popup explains it. Nothing is retried.
    console.warn("Foldmark clip refused on this page:", e?.message || e);
  }
});
