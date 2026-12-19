// Foldmark Studio Obsidian plugin — SKELETON (desktop only).
// Thin client over the local `foldmark` CLI: index the vault, build a cited
// package for a goal, save it as a Markdown note under Foldmark/ with the
// proof receipt when reported. No network, no telemetry, notes never leave
// the machine through this plugin. Mobile: CLI unavailable, stated plainly.
"use strict";
const { Plugin, Notice, PluginSettingTab, Setting, Modal, addIcon } = require("obsidian");
const { execFile } = require("child_process");
const path = require("path");

const DEFAULTS = { binaryPath: "foldmark", tokenBudget: 8000, outputFolder: "Foldmark", indexBeforeBuild: true };

function parseGoalOutput(stdout) {
  const text = String(stdout || "");
  try {
    const j = JSON.parse(text);
    if (j && typeof j === "object") {
      const src = j.receipt || j.proof || j;
      const pick = (...ks) => {
        for (const k of ks) { if (src[k] != null) return src[k]; if (j[k] != null) return j[k]; }
        return null;
      };
      const saved = pick("saved_tokens", "tokens_saved", "tokens_saved_vs_dump");
      const masked = pick("masked", "masked_count", "secrets_masked");
      const engine = pick("engine", "engine_used", "tier");
      return { packageText: typeof j.package === "string" ? j.package : text,
               receipt: (saved != null || masked != null || engine != null)
                 ? { tokens_saved: saved, masked, engine } : null };
    }
  } catch (e) { /* plain-text package */ }
  return { packageText: text, receipt: null };
}

class GoalModal extends Modal {
  constructor(app, initial, onSubmit) {
    super(app); this.initial = initial || ""; this.onSubmit = onSubmit;
  }
  onOpen() {
    const { contentEl } = this;
    contentEl.createEl("h2", { text: "Foldmark: goal for this package" });
    const input = contentEl.createEl("textarea", {
      attr: { rows: 4, style: "width:100%",
              placeholder: "e.g. What did I decide about the database migration?" } });
    input.value = this.initial;
    const btn = contentEl.createEl("button", { text: "Build cited package" });
    btn.addEventListener("click", () => {
      const goal = input.value.trim();
      if (!goal) { new Notice("State a goal first."); return; }
      this.close(); this.onSubmit(goal);
    });
    input.focus();
  }
  onClose() { this.contentEl.empty(); }
}

class FoldmarkPlugin extends Plugin {
  async onload() {
    addIcon("foldmark",
      '<rect x="22" y="14" width="62" height="72" rx="4" fill="none" stroke="currentColor" stroke-width="5"/>' +
      '<rect x="22" y="14" width="14" height="72" fill="currentColor"/>' +
      '<rect x="44" y="22" width="4" height="56" fill="#a64b1f"/>' +
      '<g fill="currentColor"><rect x="52" y="34" width="30" height="6" rx="3"/>' +
      '<rect x="52" y="47" width="24" height="6" rx="3"/>' +
      '<rect x="52" y="60" width="28" height="6" rx="3"/></g>');
    this.settings = Object.assign({}, DEFAULTS, await this.loadData());
    this.statusBar = this.addStatusBarItem();
    this.statusBar.setText("Foldmark");
    this.addRibbonIcon("foldmark", "Foldmark: build cited package",
      () => this.buildPackage());
    this.addCommand({ id: "build-package", name: "Build cited context package for a goal",
      callback: () => this.buildPackage() });
    this.addCommand({ id: "index-vault", name: "Index this vault",
      callback: () => this.indexVault(true) });
    this.addCommand({ id: "status", name: "Show index status",
      callback: () => this.showStatus() });
    this.addCommand({ id: "vault-export", name: "Export shared vault (viewer, signed)",
      callback: () => this.vaultExport() });
    this.addCommand({ id: "pack-status", name: "Pack status (ledger, not tiers)",
      callback: () => this.packStatus() });
    this.addCommand({ id: "support-queue", name: "Queue complaint privately",
      callback: () => this.supportQueue() });
    this.addSettingTab(new FoldmarkSettingTab(this.app, this));
  }
  onunload() {}

  vaultPath() {
    const adapter = this.app.vault.adapter;
    return adapter && adapter.basePath ? adapter.basePath : null;
  }
  run(args) {
    return new Promise((resolve, reject) => {
      execFile(this.settings.binaryPath || "foldmark", args,
        { cwd: this.vaultPath() || undefined, maxBuffer: 32 * 1024 * 1024 },
        (err, stdout, stderr) => {
          if (err) {
            reject(new Error(err.code === "ENOENT"
              ? "foldmark binary not found. Install Foldmark Studio 10.2 and set its path in plugin settings."
              : (stderr || err.message || "foldmark failed").trim()));
            return;
          }
          resolve(stdout);
        });
    });
  }
  async indexVault(showNotice) {
    const vault = this.vaultPath();
    if (!vault) { new Notice("Foldmark plugin needs a local vault path (desktop)."); return; }
    const out = await this.run(["index", vault]);
    if (showNotice) new Notice(`Foldmark: ${out.trim().split("\n")[0]}`);
  }
  async vaultExport() {
    const vault = this.vaultPath();
    if (!vault) { new Notice("Foldmark plugin needs a local vault path (desktop)."); return; }
    const dest = path.join(vault, "foldmark-vault.fmvault");
    const out = await this.run(["vault", "export", dest, "--name", "obsidian", "--role", "viewer"]);
    new Notice(`Foldmark: ${out.trim().split("\n")[0]}`);
  }
  async packStatus() {
    const out = await this.run(["pack", "status"]);
    new Notice(out.trim().split("\n").slice(0, 4).join(" · "));
  }
  async supportQueue() {
    new GoalModal(this.app, "", async (message) => {
      const out = await this.run(["support", "add", message, "--platform", "obsidian"]);
      new Notice(`Foldmark: ${out.trim()}`);
    }).open();
  }
  async showStatus() {
    try { new Notice((await this.run(["status"])).trim().split("\n").slice(0, 3).join(" · ")); }
    catch (e) { new Notice(`Foldmark: ${e.message}`); }
  }
  async buildPackage() {
    const editor = this.app.workspace.activeEditor?.editor;
    const selection = editor ? editor.getSelection().trim() : "";
    new GoalModal(this.app, selection.slice(0, 300), async (goal) => {
      try {
        if (this.settings.indexBeforeBuild) await this.indexVault(false);
        const stdout = await this.run(["goal", goal, "--budget",
          String(Math.max(200, Number(this.settings.tokenBudget) || 8000)), "--json"]);
        const { packageText, receipt } = parseGoalOutput(stdout);
        if (!packageText.trim()) throw new Error("Empty package — index the vault first.");
        const folder = this.settings.outputFolder || "Foldmark";
        if (!this.app.vault.getAbstractFileByPath(folder)) {
          await this.app.vault.createFolder(folder);
        }
        const stamp = new Date().toISOString().slice(0, 10);
        const slug = goal.toLowerCase().replace(/[^a-z0-9]+/g, "-").slice(0, 48) || "package";
        const receiptLine = receipt
          ? `\n> Proof receipt: ${receipt.tokens_saved != null ? `~${receipt.tokens_saved} tokens saved · ` : ""}` +
            `${receipt.masked != null ? `${receipt.masked} secret(s) masked · ` : ""}` +
            `engine: ${receipt.engine || "not reported"}\n`
          : "\n> Proof receipt: not reported by this engine build.\n";
        const notePath = path.posix.join(folder, `${stamp}-${slug}.md`);
        const existing = this.app.vault.getAbstractFileByPath(notePath);
        const content = packageText + "\n" + receiptLine;
        if (existing) await this.app.vault.modify(existing, content);
        else await this.app.vault.create(notePath, content);
        await navigator.clipboard.writeText(packageText).catch(() => {});
        this.statusBar.setText(receipt && receipt.tokens_saved != null
          ? `Foldmark: saved ~${receipt.tokens_saved} tok` : "Foldmark: package ready");
        new Notice(`Foldmark package saved to ${notePath} and copied to clipboard.`);
      } catch (e) { new Notice(`Foldmark: ${e.message}`); }
    }).open();
  }
}

class FoldmarkSettingTab extends PluginSettingTab {
  constructor(app, plugin) { super(app, plugin); this.plugin = plugin; }
  display() {
    const { containerEl } = this;
    containerEl.empty();
    containerEl.createEl("h2", { text: "Foldmark Studio" });
    const save = async () => this.plugin.saveData(this.plugin.settings);
    new Setting(containerEl).setName("foldmark binary path")
      .setDesc("Leave as foldmark if it is on your PATH.")
      .addText((t) => t.setValue(this.plugin.settings.binaryPath)
        .onChange(async (v) => { this.plugin.settings.binaryPath = v.trim() || "foldmark"; await save(); }));
    new Setting(containerEl).setName("Token budget")
      .addText((t) => t.setValue(String(this.plugin.settings.tokenBudget))
        .onChange(async (v) => { this.plugin.settings.tokenBudget = Math.max(200, Number(v) || 8000); await save(); }));
    new Setting(containerEl).setName("Output folder in vault")
      .addText((t) => t.setValue(this.plugin.settings.outputFolder)
        .onChange(async (v) => { this.plugin.settings.outputFolder = v.trim() || "Foldmark"; await save(); }));
    new Setting(containerEl).setName("Index vault before building")
      .addToggle((t) => t.setValue(this.plugin.settings.indexBeforeBuild)
        .onChange(async (v) => { this.plugin.settings.indexBeforeBuild = v; await save(); }));
  }
}

module.exports = FoldmarkPlugin;
module.exports.parseGoalOutput = parseGoalOutput;
