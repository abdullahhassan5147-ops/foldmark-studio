// Foldmark browser extension skeleton — popup logic.
// Clips live in extension-local storage. Packaging is local Markdown assembly
// with an honest token estimate and receipt. No network, no login scraping:
// only the active tab, only when the user clicks Clip (activeTab permission).
"use strict";
const api = typeof browser !== "undefined" ? browser : chrome;
const $ = (id) => document.getElementById(id);
const estTokens = (s) => Math.ceil(String(s || "").length / 4);

async function getClips() {
  const store = await api.storage.local.get({ clips: [] });
  return store.clips || [];
}
async function setClips(clips) { await api.storage.local.set({ clips }); }

function render(clips) {
  $("clip-count").textContent = clips.length ? `(${clips.length})` : "";
  $("clips-empty").hidden = clips.length > 0;
  $("clips").innerHTML = clips.map((c, i) =>
    `<li><div class="t">${escapeHtml(c.title)}</div>` +
    `<div class="u">${escapeHtml(c.url)} · ~${estTokens(c.selection)} tok clipped</div>` +
    `<button type="button" class="quiet" data-remove="${i}" aria-label="Remove clip ${i + 1}">Remove</button></li>`
  ).join("");
}
function escapeHtml(s) {
  return String(s ?? "").replace(/[&<>"']/g, (c) =>
    ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
}

$("clips").addEventListener("click", async (e) => {
  const btn = e.target.closest("[data-remove]");
  if (!btn) return;
  const clips = await getClips();
  clips.splice(Number(btn.dataset.remove), 1);
  await setClips(clips); render(clips);
});

$("clip").addEventListener("click", async () => {
  const note = $("clip-note");
  try {
    const [tab] = await api.tabs.query({ active: true, currentWindow: true });
    if (!tab?.id) throw new Error("no active tab");
    const [{ result }] = await api.scripting.executeScript({
      target: { tabId: tab.id },
      func: () => ({
        title: document.title || "Untitled page",
        url: location.href,
        selection: String(window.getSelection?.() || "").trim(),
      }),
    });
    const clips = await getClips();
    clips.push({ ...result, captured: new Date().toISOString() });
    await setClips(clips); render(clips);
    note.textContent = result.selection
      ? "Clipped your selection. Add more, or package below."
      : "Clipped page title + URL (no selection). Select text first for evidence.";
  } catch (e) {
    note.textContent = "This page refuses clipping (browser-internal page or strict site policy). " +
      "Copy the text manually into a note instead — nothing was sent anywhere.";
  }
});

function buildPackage(clips) {
  const goal = $("goal").value.trim() || "Use the evidence below.";
  const budget = Math.max(200, Number($("budget").value) || 8000);
  const header = `# Foldmark clip package\n\n**Goal:** ${goal}\n**Budget:** ~${budget} tokens (estimate)\n\n` +
    "Answer using ONLY the evidence below. Cite sources inline. If evidence is insufficient, say what is missing.\n";
  let used = estTokens(header), included = [], omitted = [];
  for (const c of clips) {
    const block = `\n## ${c.title}\nSource: ${c.url}\nCaptured: ${c.captured}\n\n${c.selection || "(no selection clipped — title/URL only)"}\n`;
    if (used + estTokens(block) > budget && included.length) { omitted.push(c); continue; }
    included.push(block); used += estTokens(block);
  }
  const total = clips.reduce((a, c) => a + estTokens(c.selection), 0);
  const pkg = header + included.join("") +
    (omitted.length ? `\n## Omitted (over budget)\n${omitted.map((c) => `- ${c.title} — ${c.url}`).join("\n")}\n` : "") +
    "\n---\nAssembled locally by the Foldmark browser extension skeleton. Nothing was uploaded.\n";
  return { pkg, used, budget, saved: Math.max(0, total - used), included: included.length, omitted: omitted.length };
}

$("copy").addEventListener("click", async () => {
  const clips = await getClips();
  if (!clips.length) { $("pkg-note").textContent = "Clip something first."; return; }
  const r = buildPackage(clips);
  await navigator.clipboard.writeText(r.pkg);
  $("pkg-note").textContent = "Copied. Paste it into any AI chat, or save it into an indexed folder.";
  $("receipt").textContent = `Proof receipt (estimate): ${r.used} tokens used of ${r.budget} budget · ` +
    `${r.saved} tokens saved vs all clipped text · ${r.included} clips in, ${r.omitted} omitted · engine: browser skeleton (local Markdown assembly)`;
});
$("download").addEventListener("click", async () => {
  const clips = await getClips();
  if (!clips.length) { $("pkg-note").textContent = "Clip something first."; return; }
  const r = buildPackage(clips);
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([r.pkg], { type: "text/markdown" }));
  a.download = "foldmark-clip-package.md"; a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 4000);
  $("pkg-note").textContent = "Saved foldmark-clip-package.md — put it in a folder Foldmark indexes.";
});
$("clear").addEventListener("click", async () => {
  await setClips([]); render([]); $("receipt").textContent = "";
  $("pkg-note").textContent = "Clips cleared from this browser.";
});

getClips().then(render);
