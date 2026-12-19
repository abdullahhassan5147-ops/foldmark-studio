// Foldmark browser extension — popup logic.
//
// Flow: select files / clip page -> goal + AI + budget -> PREVIEW ->
// explicit approval checkbox -> insert into the current page's chat box
// (never presses Send), or copy/download instead. Any change to the inputs
// invalidates the preview and the approval.
//
// Permissions: activeTab+scripting (only the tab you invoked it on, only on
// your click), storage (clips), clipboardWrite (copy fallback). The local
// daemon host (127.0.0.1:8765) is an OPTIONAL permission requested only if
// you choose daemon mode. No other hosts, no login scraping, no uploads.
"use strict";
const api = typeof browser !== "undefined" ? browser : chrome;
const $ = (id) => document.getElementById(id);
const estTokens = (s) => Math.max(1, Math.ceil(String(s || "").length / 4));
const fmt = (n) => Number(n || 0).toLocaleString("en-US");
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) =>
  ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

const TARGETS = {
  chatgpt: { label: "ChatGPT", profile: "gpt-o200k", margin: 0,
             hosts: ["chatgpt.com", "chat.openai.com"] },
  gemini:  { label: "Gemini", profile: "gemini", margin: 10,
             hosts: ["gemini.google.com"] },
  claude:  { label: "Claude", profile: "claude", margin: 12,
             hosts: ["claude.ai"] },
  muse:    { label: "Muse", profile: "generic", margin: 15, hosts: [] },
  other:   { label: "your AI chat", profile: "generic", margin: 15, hosts: [] },
};
const TEXT_EXT = /\.(md|markdown|txt|text|csv|tsv|json|jsonl|ya?ml|toml|ini|cfg|log|py|js|mjs|ts|tsx|jsx|rs|go|java|c|h|cpp|hpp|cs|rb|php|sh|html?|css|xml|svg|tex|bib|sql|r|swift|kt|scala|pl|lua|diff|patch)$/i;

/* sources: [{kind:"file"|"clip", name, text, url?}] — files live in popup
   memory only; clips persist in extension storage (as before). */
let sources = [];
let previewPkg = null;      /* {pkg, used, budget, before, included, omitted, engine, low} */
let activeTab = null;

async function getClips() {
  const store = await api.storage.local.get({ clips: [] });
  return store.clips || [];
}
async function setClips(clips) { await api.storage.local.set({ clips }); }

function renderSources() {
  $("sources").innerHTML = sources.map((s, i) =>
    `<li><span class="t">${esc(s.name)}</span>` +
    `<span class="u">${s.kind} · ~${fmt(estTokens(s.text))} tok</span>` +
    `<button type="button" data-remove="${i}" aria-label="Remove ${esc(s.name)}">Remove</button></li>`
  ).join("");
}
$("sources").addEventListener("click", async (e) => {
  const btn = e.target.closest("[data-remove]");
  if (!btn) return;
  const [gone] = sources.splice(Number(btn.dataset.remove), 1);
  if (gone && gone.kind === "clip") {
    const clips = (await getClips()).filter((c) => c.captured !== gone.captured);
    await setClips(clips);
  }
  renderSources(); invalidate();
});

/* Any input change kills the preview + approval: what you approved is
   exactly what gets inserted, or nothing does. */
function invalidate() {
  previewPkg = null;
  $("approve").checked = false;
  $("approve").disabled = true;
  $("insert").disabled = true;
  $("copy").disabled = true;
  $("download").disabled = true;
  if ($("preview-text").value) {
    $("preview-text").value = "";
    $("receipt").textContent = "";
    $("pkg-note").textContent = "Inputs changed — preview again before sharing anything.";
    $("pkg-note").className = "note";
  }
}
["goal", "target", "budget"].forEach((id) =>
  $(id).addEventListener("input", () => { invalidate(); syncInsertLabel(); }));
document.querySelectorAll('input[name="source-mode"]').forEach((r) =>
  r.addEventListener("change", invalidate));

function syncInsertLabel() {
  const t = TARGETS[$("target").value] || TARGETS.other;
  $("insert").textContent = "Insert into " + t.label;
  const margin = t.margin;
  const requested = Number($("budget").value) || 8000;
  $("budget-note").textContent =
    `${t.label}: ${margin}% safety margin withheld — built to ` +
    `${fmt(Math.max(100, Math.floor(requested * (1 - margin / 100))))} of your ` +
    `${fmt(requested)}-token ceiling. Counts are estimates.`;
}

/* budget slider <-> number, exact both ways */
const range = $("budget-range"), budgetEl = $("budget");
function syncBudget(from) {
  if (from === "range") budgetEl.value = range.value;
  else {
    if (budgetEl.value.trim() === "" || isNaN(Number(budgetEl.value))) return;
    range.value = Math.min(64000, Math.max(500, Number(budgetEl.value)));
  }
  range.setAttribute("aria-valuetext", fmt(Number(budgetEl.value) || 0) + " tokens");
  invalidate(); syncInsertLabel();
}
range.addEventListener("input", () => syncBudget("range"));
budgetEl.addEventListener("input", () => syncBudget("number"));
budgetEl.addEventListener("change", () => {
  budgetEl.value = Math.min(1000000, Math.max(200, Number(budgetEl.value) || 8000));
  syncBudget("number");
});

/* ---------- files ---------- */
async function addFiles(fileObjs) {
  const skipped = [];
  let total = sources.reduce((a, s) => a + s.text.length, 0);
  for (const f of fileObjs) {
    if (!TEXT_EXT.test(f.name) && !/^text\//.test(f.type || "")) {
      skipped.push(f.name + " (not plain text)"); continue;
    }
    if (f.size > 2 * 1024 * 1024) { skipped.push(f.name + " (over 2 MB)"); continue; }
    if (total + f.size > 20 * 1024 * 1024) { skipped.push(f.name + " (20 MB popup limit)"); continue; }
    let text;
    try { text = await f.text(); } catch (e) { skipped.push(f.name + " (unreadable)"); continue; }
    if (text.includes("\u0000")) { skipped.push(f.name + " (binary)"); continue; }
    total += text.length;
    sources = sources.filter((s) => !(s.kind === "file" && s.name === f.name));
    sources.push({ kind: "file", name: f.name, text });
  }
  renderSources(); invalidate();
  const note = $("clip-note");
  note.className = "note" + (skipped.length ? " err" : " ok");
  note.textContent =
    (sources.length ? `${sources.length} source${sources.length === 1 ? "" : "s"} ready. ` : "") +
    (skipped.length
      ? `Skipped: ${skipped.slice(0, 5).join(", ")}${skipped.length > 5 ? " …" : ""}. ` +
        "For PDFs and binaries, index the folder with the daemon and use daemon mode."
      : "");
}
$("pick").addEventListener("click", () => $("file-input").click());
$("file-input").addEventListener("change", (e) => {
  addFiles([...e.target.files]); e.target.value = "";
});
const dz = $("dropzone");
["dragenter", "dragover"].forEach((ev) => dz.addEventListener(ev, (e) => {
  e.preventDefault(); dz.classList.add("drag");
}));
["dragleave", "drop"].forEach((ev) => dz.addEventListener(ev, (e) => {
  e.preventDefault(); dz.classList.remove("drag");
}));
dz.addEventListener("drop", (e) => {
  if (e.dataTransfer?.files?.length) addFiles([...e.dataTransfer.files]);
});

/* ---------- clip current page/selection (activeTab, your click) ---------- */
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
    const clip = { ...result, captured: new Date().toISOString() };
    const clips = await getClips();
    clips.push(clip);
    await setClips(clips);
    sources.push({
      kind: "clip", name: clip.title, captured: clip.captured, url: clip.url,
      text: (clip.selection || "(no selection clipped — title/URL only)") +
            "\nSource: " + clip.url,
    });
    renderSources(); invalidate();
    note.className = "note ok";
    note.textContent = clip.selection
      ? "Clipped your selection. Add more, or preview below."
      : "Clipped page title + URL (no selection). Select text first for evidence.";
  } catch (e) {
    note.className = "note err";
    note.textContent = "This page refuses clipping (browser-internal page or strict " +
      "site policy). Copy the text into a file instead — nothing was sent anywhere.";
  }
});
$("clear").addEventListener("click", async () => {
  sources = [];
  await setClips([]);
  renderSources(); invalidate();
  $("clip-note").textContent = "All sources cleared from this browser.";
  $("clip-note").className = "note";
});

/* ---------- package builders ---------- */
function localPackage(goal, budget, target) {
  const STOP = new Set("the and for with what when where which who whom this that these those from into about explain describe summarise summarize tell give show how why does did are was were has have had will would can could should".split(" "));
  const terms = [...new Set(goal.toLowerCase().match(/[\p{L}\p{N}]+/gu) || [])]
    .filter((w) => w.length > 2 && !STOP.has(w));
  const chunks = [];
  let before = 0;
  for (const s of sources) {
    before += estTokens(s.text);
    const lines = s.text.split("\n");
    let buf = [], start = 1;
    const flush = (end) => {
      const text = buf.join("\n").trim();
      if (text) chunks.push({ name: s.name, start, end, text, tokens: estTokens(text) });
      buf = [];
    };
    lines.forEach((ln, i) => {
      if (/^#{1,6}\s/.test(ln) && buf.join("").trim()) flush(i);
      if (!buf.length) start = i + 1;
      buf.push(ln);
      if (buf.join("\n").length > 900 || (ln.trim() === "" && buf.join("\n").length > 300))
        flush(i + 1);
    });
    flush(lines.length);
  }
  const scored = chunks.map((c) => {
    const low = c.text.toLowerCase();
    const matched = terms.filter((t) => low.includes(t));
    const hits = matched.reduce((a, t) => a + low.split(t).length - 1, 0);
    return { ...c, matched, score: terms.length ? hits / Math.sqrt(c.tokens) : 1,
             coverage: terms.length ? matched.length / terms.length : 1 };
  }).sort((a, b) => b.score - a.score);
  const topCoverage = scored.length ? Math.max(...scored.map((c) => c.coverage)) : 0;
  const header = "# Foldmark context package\n\n**Goal:** " + goal +
    "\n**For:** " + target.label + "\n**Budget:** ~" + fmt(budget) + " tokens (estimate)\n" +
    "Answer only from the evidence below, cite passages inline as [n], and say " +
    "plainly where evidence runs out.\n";
  let used = estTokens(header) + 16;
  const included = [], omitted = [];
  for (const c of scored) {
    const cite = `${c.name}, lines ${c.start}–${c.end}`;
    const cost = c.tokens + 14;
    if (c.score <= 0) { omitted.push({ cite, reason: "no goal terms matched" }); continue; }
    if (used + cost > budget) {
      omitted.push({ cite, reason: "would have crossed the budget" }); continue;
    }
    included.push({ ...c, cite }); used += cost;
  }
  const low = topCoverage < 0.34;
  const pkg = (low
      ? "WARNING — low confidence: very little of the goal matched these sources. " +
        "Say plainly where evidence runs out; do not fill gaps from memory.\n\n"
      : "") +
    header + "\n" +
    included.map((c, i) => `## [${i + 1}] ${c.cite}\n${c.text}`).join("\n\n") +
    (omitted.length
      ? "\n\n## Left out (removed, with reasons)\n" +
        omitted.slice(0, 20).map((o) => `- ${o.cite} — ${o.reason}`).join("\n")
      : "") +
    "\n\n---\nAssembled locally by the Foldmark browser extension from sources " +
    "you selected. Nothing was uploaded.\n";
  return { pkg, used, budget, before, included: included.length,
           omitted: omitted.length, low,
           engine: "browser-local keyword ranker (not the full engine)" };
}

async function daemonError(r, action, advice) {
  let detail = "";
  try {
    const body = await r.text();
    try { const j = JSON.parse(body); detail = j.error || j.message || ""; }
    catch (e) { detail = body.trim().slice(0, 300); }
  } catch (e) { /* no readable body; the advice still stands */ }
  return new Error("the local daemon could not " + action + " (" + r.status + ")" +
    (detail ? ": " + detail.replace(/\.+$/, "") : "") +
    (/check|try again/i.test(detail) ? "." : " — " + advice + "."));
}

async function daemonPackage(goal, budget, target) {
  /* Optional permission, requested only now, only for the local daemon. */
  const granted = await api.permissions.request({
    origins: ["http://127.0.0.1:8765/*"],
  });
  if (!granted) throw new Error("permission for 127.0.0.1:8765 was declined — " +
    "local mode still works, or allow it to use your indexed folders.");
  let status;
  try {
    const r = await fetch("http://127.0.0.1:8765/api/status");
    if (!r.ok) throw await daemonError(r, "report its status",
      "it may still be starting, or busy with a long index or package — wait a moment and try again");
    status = await r.json();
  } catch (e) {
    throw new Error("local daemon not answering on 127.0.0.1:8765. Start it with " +
      "`foldmark serve`, or use local mode with selected files. (" + e.message + ")");
  }
  const requested = Number(budgetEl.value) || 8000;
  const r = await fetch("http://127.0.0.1:8765/api/goal", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      goal, budget, requested_budget: requested,
      model: target.label, model_profile: target.profile,
      mode: "goal", safety_margin_pct: target.margin,
      session_id: "", pin: [], exclude: [],
    }),
  });
  if (!r.ok) throw await daemonError(r, "prepare that package",
    "make sure a folder is indexed and the goal and budget are set, then try again");
  const data = await r.json();
  const saved = data.receipt?.saved_tokens ?? data.receipt?.tokens_saved ?? data.saved_tokens ?? null;
  return {
    pkg: data.package || "",
    used: data.used || estTokens(data.package || ""),
    budget: data.budget || budget,
    before: saved != null ? (data.used || 0) + saved : (status.tokens ?? null),
    included: (data.evidence || []).length,
    omitted: (data.omitted || []).length,
    low: !!(data.insufficient_evidence || (data.confidence != null && data.confidence < 0.35)),
    engine: "local daemon " + (status.version || "") + " (indexed folder)",
  };
}

/* ---------- preview -> approve -> insert/copy/download ---------- */
$("preview").addEventListener("click", async () => {
  const note = $("pkg-note");
  const goal = $("goal").value.trim();
  const target = TARGETS[$("target").value] || TARGETS.other;
  const requested = Math.max(200, Number(budgetEl.value) || 8000);
  const budget = Math.max(100, Math.floor(requested * (1 - target.margin / 100)));
  const mode = document.querySelector('input[name="source-mode"]:checked').value;
  if (!goal) { note.textContent = "State the goal first — one plain sentence."; note.className = "note err"; $("goal").focus(); return; }
  if (mode === "local" && !sources.length) {
    note.textContent = "Add files or clip this page first — or switch to daemon mode.";
    note.className = "note err"; return;
  }
  $("preview").disabled = true;
  note.className = "note"; note.textContent = "Assembling preview…";
  try {
    previewPkg = mode === "daemon"
      ? await daemonPackage(goal, requested, target)
      : localPackage(goal, budget, target);
    $("preview-text").value = previewPkg.pkg;
    const cut = previewPkg.before
      ? Math.round((1 - previewPkg.used / previewPkg.before) * 100) : null;
    $("receipt").textContent =
      `Before ${previewPkg.before != null ? "~" + fmt(previewPkg.before) + " tok" : "unknown"} → ` +
      `after ~${fmt(previewPkg.used)} tok of ${fmt(previewPkg.budget)} budget` +
      (cut != null && cut > 0 ? ` (${cut}% fewer)`
        : cut != null ? " (source so small the package header outweighs it)" : "") +
      ` · ${previewPkg.included} passages in, ${previewPkg.omitted} removed (listed in the package)` +
      ` · engine: ${previewPkg.engine}. Token counts are estimates.`;
    $("approve").disabled = false;
    $("approve").checked = false;
    $("insert").disabled = true;      /* until approval is ticked */
    $("copy").disabled = false;
    $("download").disabled = false;
    note.className = previewPkg.low ? "note err" : "note ok";
    note.textContent = previewPkg.low
      ? "Low confidence: very little of your goal matched. The warning is written into the package header."
      : "Preview ready. Nothing has been shared — read it, then approve to insert, or copy instead.";
  } catch (e) {
    previewPkg = null;
    note.className = "note err";
    note.textContent = e.message;
  } finally {
    $("preview").disabled = false;
  }
});
$("approve").addEventListener("change", () => {
  $("insert").disabled = !($("approve").checked && previewPkg);
});

$("insert").addEventListener("click", async () => {
  const note = $("pkg-note");
  if (!previewPkg || !$("approve").checked) {
    note.textContent = "Preview and tick the approval first — nothing is inserted without it.";
    note.className = "note err"; return;
  }
  try {
    const [tab] = await api.tabs.query({ active: true, currentWindow: true });
    if (!tab?.id) throw new Error("no active tab");
    const [{ result }] = await api.scripting.executeScript({
      target: { tabId: tab.id },
      args: [previewPkg.pkg],
      func: (text) => {
        /* Runs in the page, only after explicit approval in the popup.
           Finds the chat input (textarea or contenteditable), appends the
           package below any existing draft, and never presses Send. */
        const visible = (el) => {
          const r = el.getBoundingClientRect();
          const st = getComputedStyle(el);
          return r.width > 80 && r.height > 24 && st.display !== "none" &&
                 st.visibility !== "hidden";
        };
        const candidates = [
          ...document.querySelectorAll(
            'textarea, [contenteditable="true"], div[role="textbox"]'),
        ].filter((el) => visible(el) && !el.disabled && !el.readOnly);
        if (!candidates.length) return { ok: false, why: "no chat input found" };
        const score = (el) => {
          const r = el.getBoundingClientRect();
          let s = r.width * Math.min(r.height, 200);
          const hint = ((el.getAttribute("placeholder") || "") + " " +
                        (el.getAttribute("aria-label") || "") + " " +
                        (el.id || "")).toLowerCase();
          if (/message|prompt|ask|chat|reply/.test(hint)) s *= 3;
          if (el === document.activeElement) s *= 2;
          return s;
        };
        candidates.sort((a, b) => score(b) - score(a));
        const el = candidates[0];
        el.focus();
        const existing = (el.value != null ? el.value : el.innerText || "").trim();
        const toInsert = existing ? "\n\n" + text : text;
        if (el.tagName === "TEXTAREA" || el.tagName === "INPUT") {
          const setter = Object.getOwnPropertyDescriptor(
            Object.getPrototypeOf(el), "value")?.set;
          const next = (el.value || "") + toInsert;
          if (setter) setter.call(el, next); else el.value = next;
          el.dispatchEvent(new Event("input", { bubbles: true }));
          el.dispatchEvent(new Event("change", { bubbles: true }));
        } else {
          const sel = window.getSelection();
          const range = document.createRange();
          range.selectNodeContents(el);
          range.collapse(false);           /* caret at end: keep the draft */
          sel.removeAllRanges(); sel.addRange(range);
          const done = document.execCommand &&
                       document.execCommand("insertText", false, toInsert);
          if (!done) {
            el.textContent = (el.innerText || "") + toInsert;
            el.dispatchEvent(new InputEvent("input",
              { bubbles: true, inputType: "insertText", data: toInsert }));
          }
        }
        return { ok: true, kind: el.tagName.toLowerCase(),
                 keptDraft: existing.length > 0 };
      },
    });
    if (result?.ok) {
      note.className = "note ok";
      note.textContent = "Inserted into the chat box" +
        (result.keptDraft ? " below your existing draft" : "") +
        ". Review it there and press Send yourself — Foldmark never sends.";
      $("approve").checked = false;
      $("insert").disabled = true;
    } else {
      throw new Error("no chat input found on this page");
    }
  } catch (e) {
    note.className = "note err";
    note.textContent = "Could not insert here (" + e.message + "). " +
      "Use Copy instead and paste it yourself — the package is unchanged.";
  }
});

$("copy").addEventListener("click", async () => {
  if (!previewPkg) return;
  const note = $("pkg-note");
  try {
    await navigator.clipboard.writeText(previewPkg.pkg);
    note.className = "note ok";
    note.textContent = "Copied. Paste it into any AI chat and press Send yourself.";
  } catch (e) {
    $("preview-text").select();
    document.execCommand("copy");
    note.className = "note ok";
    note.textContent = "Copied from the preview box. Paste it into any AI chat.";
  }
});
$("download").addEventListener("click", () => {
  if (!previewPkg) return;
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([previewPkg.pkg], { type: "text/markdown" }));
  a.download = "foldmark-package.md"; a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 4000);
  $("pkg-note").textContent = "Saved foldmark-package.md.";
  $("pkg-note").className = "note ok";
});

/* ---------- boot: detect the AI on this tab, restore clips ---------- */
(async () => {
  try {
    const [tab] = await api.tabs.query({ active: true, currentWindow: true });
    activeTab = tab;
    let host = "";
    try { host = new URL(tab?.url || "").hostname; } catch (e) {}
    const hit = Object.entries(TARGETS).find(([, t]) => t.hosts.includes(host));
    if (hit) {
      $("target").value = hit[0];
      $("tab-note").textContent =
        `This tab looks like ${hit[1].label}. Insert targets its chat box, after your approval.`;
    } else {
      $("tab-note").textContent = host
        ? `Current tab: ${host}. Pick the AI above; insert works on any page with a chat box, after your approval.`
        : "Pick the AI above. Insert works on the current tab's chat box, after your approval.";
    }
  } catch (e) {
    $("tab-note").textContent = "Pick the AI above; copy always works as a fallback.";
  }
  const clips = await getClips();
  for (const c of clips) {
    sources.push({
      kind: "clip", name: c.title, captured: c.captured, url: c.url,
      text: (c.selection || "(no selection clipped — title/URL only)") +
            "\nSource: " + c.url,
    });
  }
  renderSources();
  syncInsertLabel();
  invalidate();
})();


/* ---------- Urdu RTL toggle ----------
   English default; key static strings switch to Urdu with dir=rtl.
   Dynamic status notes and the package itself stay in their original
   language (the note under the title says so). No Hindi/Devanagari.
   Choice persists in extension-local storage only. */
(() => {
  const UR = {
    "lang-note": "کلیدی عنوانات اردو میں ہیں؛ اسٹیٹس پیغامات اور پیکج اپنی اصل زبان میں رہتے ہیں۔",
    "sub": "فائلیں اندر، حوالہ جات والا ایک پیکج باہر — ChatGPT، Gemini، Claude، Muse یا کسی بھی AI چیٹ کے لیے۔ جب تک آپ پیش نظارہ دیکھ کر منظوری نہ دیں، کچھ بھی داخل یا بھیجا نہیں جاتا۔",
    "add-h": "فائلیں شامل کریں، یا یہ صفحہ کلپ کریں",
    "drop": "متن فائلیں یہاں چھوڑیں",
    "choose": "فائلیں منتخب کریں",
    "clip": "انتخاب / صفحہ کلپ کریں",
    "clear": "تمام ذرائع صاف کریں",
    "from": "پیکج کہاں سے بنے",
    "goal-h": "مقصد، AI، بجٹ",
    "goal": "مقصد",
    "goal-ph": "مثال: خلاصہ کریں کہ یہ فائلیں ٹوکن بجٹ کے بارے میں کیا کہتی ہیں",
    "target": "AI جسے آپ بھیج رہے ہیں",
    "budget": "ٹوکن بجٹ (اندازہ)",
    "preview-h": "پیش نظارہ، پھر منظوری",
    "preview": "پیکج کا پیش نظارہ",
    "preview-label": "پیکج کا پیش نظارہ — بانٹنے سے پہلے پڑھیں",
    "approve": "میں نے یہ پیکج پڑھ لیا ہے اور اسے موجودہ صفحے کے چیٹ خانے میں داخل کرنے کی منظوری دیتا ہوں۔ Foldmark Send نہیں دبائے گا — یہ آپ کا کام رہے گا۔",
    "copy": "اس کے بجائے نقل کریں",
    "download": ".md ڈاؤن لوڈ کریں",
  };
  const EN = {}, ENPH = {};
  document.querySelectorAll("[data-i18n]").forEach((el) => {
    EN[el.getAttribute("data-i18n")] = el.textContent;
  });
  document.querySelectorAll("[data-i18n-ph]").forEach((el) => {
    ENPH[el.getAttribute("data-i18n-ph")] = el.getAttribute("placeholder");
  });
  const btn = $("lang-btn");
  function apply(lang) {
    const ur = lang === "ur";
    document.documentElement.lang = ur ? "ur" : "en";
    document.documentElement.dir = ur ? "rtl" : "ltr";
    document.querySelectorAll("[data-i18n]").forEach((el) => {
      const k = el.getAttribute("data-i18n");
      el.textContent = ur && UR[k] ? UR[k] : (EN[k] != null ? EN[k] : el.textContent);
    });
    document.querySelectorAll("[data-i18n-ph]").forEach((el) => {
      const k = el.getAttribute("data-i18n-ph");
      el.setAttribute("placeholder", ur && UR[k] ? UR[k] : ENPH[k]);
    });
    if (btn) {
      btn.textContent = ur ? "English" : "اردو";
      btn.setAttribute("aria-pressed", ur ? "true" : "false");
      btn.setAttribute("aria-label",
        ur ? "Switch language to English" : "زبان اردو میں بدلیں");
    }
    const note = $("lang-note");
    if (note) note.hidden = !ur;
    try { api.storage.local.set({ foldmarkLang: lang }); } catch (e) {}
  }
  if (btn) btn.addEventListener("click", () =>
    apply(document.documentElement.lang === "ur" ? "en" : "ur"));
  (async () => {
    let saved = null;
    try { saved = (await api.storage.local.get({ foldmarkLang: null })).foldmarkLang; }
    catch (e) {}
    apply(saved === "ur" ? "ur" : "en"); /* English is the default */
  })();
})();
