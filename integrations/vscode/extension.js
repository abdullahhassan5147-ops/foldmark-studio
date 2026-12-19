// Foldmark Studio VS Code extension — ALPHA (not on the Marketplace yet).
// Thin by design: intelligence lives in the local `foldmark` CLI, resolved
// setting > bundled bin/<platform>-<arch>/ > PATH (see resolveBinary).
// Shells out
// with execFile (no shell; goals are single arguments), copies the cited
// package, and surfaces the Proof Mode receipt (tokens_saved / masked /
// engine) when reported — never inventing figures when absent. No network.
"use strict";
let vscode;
try { vscode = require("vscode"); } catch (e) { vscode = null; }
const { execFile } = require("child_process");
const fs = require("fs");
const os = require("os");
const path = require("path");
let statusBar = null, output = null, extensionPath = null;

/** Bundled-binary location for a platform-specific VSIX, e.g.
 *  bin/linux-x64/foldmark, bin/win32-x64/foldmark.exe,
 *  bin/darwin-arm64/foldmark. <platform>/<arch> are Node's
 *  process.platform/process.arch values (win32, not windows). */
function bundledBinaryPath(extPath, platform, arch) {
  if (!extPath) return null;
  const exe = platform === "win32" ? "foldmark.exe" : "foldmark";
  return path.join(extPath, "bin", `${platform}-${arch}`, exe);
}

function isFile(p) {
  try { return fs.statSync(p).isFile(); } catch (e) { return false; }
}

/** Resolve which foldmark to run. Order, first match wins:
 *  1. explicit `foldmark.binaryPath` setting (non-empty; `~/` expanded),
 *  2. bundled bin/<platform>-<arch>/foldmark[.exe] inside this extension
 *     (present only in platform-specific VSIX builds; chmod +x on Unix
 *     because VSIX extraction / packaging on Windows can drop the bit),
 *  3. `foldmark`/`foldmark.exe` on PATH.
 *  Pure apart from the existence/chmod probes, which are injectable for
 *  tests. Returns {command, source: "setting"|"bundled"|"path", bundledPath}. */
function resolveBinary(opts) {
  const o = opts || {};
  const platform = o.platform || process.platform;
  const arch = o.arch || process.arch;
  const extPath = o.extensionPath !== undefined ? o.extensionPath : extensionPath;
  const exists = o.exists || isFile;
  const bundledPath = bundledBinaryPath(extPath, platform, arch);
  const configured = typeof o.configured === "string" ? o.configured.trim() : "";
  if (configured) {
    const command = configured === "~" ? os.homedir()
      : configured.startsWith("~/") || configured.startsWith("~\\")
        ? path.join(os.homedir(), configured.slice(2)) : configured;
    return { command, source: "setting", bundledPath };
  }
  if (bundledPath && exists(bundledPath)) {
    if (platform !== "win32" && o.ensureExecutable !== false) {
      try { fs.accessSync(bundledPath, fs.constants.X_OK); }
      catch (e) { try { fs.chmodSync(bundledPath, 0o755); } catch (e2) {} }
    }
    return { command: bundledPath, source: "bundled", bundledPath };
  }
  return { command: platform === "win32" ? "foldmark.exe" : "foldmark",
           source: "path", bundledPath };
}

function config() {
  const c = vscode.workspace.getConfiguration("foldmark");
  const resolved = resolveBinary({ configured: c.get("binaryPath") || "" });
  return {
    binary: resolved.command,
    binarySource: resolved.source,
    bundledPath: resolved.bundledPath,
    budget: Math.max(200, Number(c.get("tokenBudget")) || 8000),
    model: c.get("model") || "any",
    indexBeforeBuild: c.get("indexBeforeBuild") !== false,
    openPackage: c.get("openPackage") === true,
    showStatusBar: c.get("showStatusBar") !== false,
  };
}

/** Parse `goal --json` ({package, receipt:{tokens_saved,masked,engine}} or
 *  top-level fields); fall back to plain package text, receipt=null. Pure. */
function parseGoalOutput(stdout) {
  const text = String(stdout || "");
  try {
    const j = JSON.parse(text);
    if (j && typeof j === "object") {
      const src = j.receipt || j.proof || j;
      const pick = (...keys) => {
        for (const k of keys) {
          if (src[k] != null) return src[k];
          if (j[k] != null) return j[k];
        }
        return null;
      };
      const saved = pick("tokens_saved", "tokens_saved_vs_dump", "saved_tokens");
      const masked = pick("masked", "masked_count", "secrets_masked");
      const engine = pick("engine", "engine_used", "tier");
      return {
        packageText: typeof j.package === "string" ? j.package : text,
        used: j.used != null ? j.used : null,
        receipt: (saved != null || masked != null || engine != null)
          ? { tokens_saved: saved, masked, engine } : null,
      };
    }
  } catch (e) { /* plain-text package from an older binary */ }
  return { packageText: text, used: null, receipt: null };
}

function receiptSummary(receipt) {
  if (!receipt) return "no receipt reported by this engine build";
  const bits = [];
  if (receipt.tokens_saved != null)
    bits.push(`saved ~${Number(receipt.tokens_saved).toLocaleString()} tokens`);
  if (receipt.masked != null) bits.push(`${receipt.masked} secret(s) masked`);
  if (receipt.engine) bits.push(`engine: ${receipt.engine}`);
  return bits.join(" · ") || "receipt present but empty";
}

function runFoldmark(args, cwd) {
  const { binary, binarySource, bundledPath } = config();
  return new Promise((resolve, reject) => {
    execFile(binary, args, { cwd, maxBuffer: 32 * 1024 * 1024 },
      (err, stdout, stderr) => {
        if (err) {
          reject(new Error(err.code === "ENOENT"
            ? binarySource === "setting"
              ? `Could not find the foldmark binary at "foldmark.binaryPath" ` +
                `("${binary}"). Fix that setting, or clear it to use the ` +
                "bundled binary / PATH lookup."
              : binarySource === "bundled"
                ? `The bundled foldmark binary ("${binary}") could not be ` +
                  "started — it may be for the wrong CPU/OS. Set " +
                  '"foldmark.binaryPath" to a working Foldmark install.'
                : `Could not find foldmark: no bundled binary for this ` +
                  `platform (${bundledPath || "bin/<platform>-<arch>/foldmark"}) ` +
                  "and none on your PATH. Install Foldmark Studio, or set " +
                  '"foldmark.binaryPath".'
            : (stderr || err.message || "foldmark failed").trim()));
          return;
        }
        resolve({ stdout, stderr });
      });
  });
}

function workspaceRoot() {
  const f = vscode.workspace.workspaceFolders;
  return f && f.length ? f[0].uri.fsPath : undefined;
}
function setStatus(text, tooltip) {
  if (!statusBar) return;
  statusBar.text = text;
  statusBar.tooltip = tooltip || "Foldmark Studio — click for index status";
  statusBar.show();
}
async function indexFolder(folder, showResult) {
  const { stdout } = await runFoldmark(["index", folder], folder);
  if (showResult) vscode.window.showInformationMessage(`Foldmark: ${stdout.trim()}`);
  return stdout;
}
async function indexWorkspace(showResult) {
  const root = workspaceRoot();
  if (!root) throw new Error("Open a folder/workspace first — Foldmark indexes folders.");
  return indexFolder(root, showResult);
}

async function buildContext(folderOverride) {
  const cfg = config();
  const editor = vscode.window.activeTextEditor;
  const selection = editor && !editor.selection.isEmpty
    ? editor.document.getText(editor.selection).trim() : "";
  const goal = await vscode.window.showInputBox({
    title: "Foldmark: context package goal",
    prompt: `Goal for the cited package (budget ~${cfg.budget} tokens, copied to clipboard)`,
    value: selection ? selection.replace(/\s+/g, " ").slice(0, 300) : "",
    placeHolder: "e.g. How does authentication work in this codebase?",
    ignoreFocusOut: true,
  });
  if (!goal || !goal.trim()) return;
  await vscode.window.withProgress(
    { location: vscode.ProgressLocation.Notification,
      title: "Foldmark: building context package…" },
    async () => {
      const root = folderOverride || workspaceRoot();
      if (cfg.indexBeforeBuild && root) await indexFolder(root, false);
      const { stdout, stderr } = await runFoldmark(
        ["goal", goal.trim(), "--budget", String(cfg.budget),
         "--model", cfg.model, "--json"], root);
      const { packageText, receipt } = parseGoalOutput(stdout);
      if (!packageText.trim())
        throw new Error("Foldmark returned an empty package. Index a folder first.");
      await vscode.env.clipboard.writeText(packageText);
      if (cfg.openPackage) {
        const doc = await vscode.workspace.openTextDocument(
          { language: "markdown", content: packageText });
        await vscode.window.showTextDocument(doc, { preview: true });
      }
      const summary = receiptSummary(receipt);
      setStatus(receipt && receipt.tokens_saved != null
        ? `$(bookmark) Foldmark: saved ~${Number(receipt.tokens_saved).toLocaleString()} tok`
        : "$(bookmark) Foldmark: package copied",
        `Last package — ${summary}. Click for index status.`);
      const note = (stderr || "").trim();
      vscode.window.showInformationMessage(
        "Foldmark: cited context package copied — paste it into any AI chat. " +
        `Proof receipt: ${summary}.` + (note ? ` (${note})` : ""));
    });
}

async function packageFolder(uri) {
  let folder = uri && uri.fsPath ? uri.fsPath : null;
  if (folder) {
    try { if (!fs.statSync(folder).isDirectory()) folder = path.dirname(folder); }
    catch (e) { folder = null; }
  }
  if (!folder) {
    const picked = await vscode.window.showOpenDialog({
      canSelectFolders: true, canSelectFiles: false, canSelectMany: false,
      openLabel: "Index this folder with Foldmark",
    });
    if (!picked || !picked.length) return;
    folder = picked[0].fsPath;
  }
  await buildContext(folder);
}

async function search() {
  const query = await vscode.window.showInputBox({
    title: "Foldmark: search indexed files",
    prompt: "Ranked search with reasons, over everything Foldmark has indexed",
    ignoreFocusOut: true,
  });
  if (!query || !query.trim()) return;
  const { stdout } = await runFoldmark(["search", query.trim()], workspaceRoot());
  output.clear(); output.appendLine(stdout); output.show(true);
}

async function status() {
  const { stdout } = await runFoldmark(["status"], workspaceRoot());
  output.clear(); output.appendLine(stdout); output.show(true);
  setStatus("$(bookmark) Foldmark",
    `Foldmark status: ${stdout.trim().split(/\n/)[0] || "shown in output"}. Click to refresh.`);
}

async function configureMcp() {
  const root = workspaceRoot();
  if (!root) throw new Error("Open a workspace first — MCP config lives in .vscode/mcp.json.");
  const cfg = config();
  const dir = path.join(root, ".vscode");
  const file = path.join(dir, "mcp.json");
  let data = { servers: {} };
  if (fs.existsSync(file)) {
    try { data = JSON.parse(fs.readFileSync(file, "utf8")); }
    catch (e) {
      throw new Error(".vscode/mcp.json exists but is not valid JSON; fix it " +
        "first — Foldmark will not overwrite it.");
    }
    if (!data.servers || typeof data.servers !== "object") data.servers = {};
  }
  const answer = await vscode.window.showInformationMessage(
    `Add a "foldmark" MCP server (command: ${cfg.binary} mcp) to ` +
    ".vscode/mcp.json? Other servers are preserved." +
    (cfg.binarySource === "bundled"
      ? " That is the extension's bundled binary; re-run this command " +
        "after an extension update so the path stays current."
      : ""),
    { modal: true }, "Add Foldmark MCP");
  if (answer !== "Add Foldmark MCP") return;
  data.servers.foldmark = { type: "stdio", command: cfg.binary, args: ["mcp"] };
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(file, JSON.stringify(data, null, 2) + "\n");
  const doc = await vscode.workspace.openTextDocument(file);
  await vscode.window.showTextDocument(doc);
  vscode.window.showInformationMessage(
    "Foldmark MCP server added. Your agent can now request cited packages directly.");
}

async function simpleCommand(args, title) {
  const { stdout } = await runFoldmark(args, workspaceRoot());
  output.clear(); output.appendLine(stdout); output.show(true);
  vscode.window.showInformationMessage(`Foldmark: ${title}`);
}
async function vaultExport() {
  const root = workspaceRoot();
  if (!root) throw new Error("Open a workspace first.");
  const dest = path.join(root, "foldmark-vault.fmvault");
  await simpleCommand(["vault", "export", dest, "--name", "workspace", "--role", "viewer"],
    `vault exported (signed only, not private without a passphrase): ${dest}`);
}
async function imagePlan(uri) {
  let file = uri && uri.fsPath ? uri.fsPath : null;
  if (!file) {
    const picked = await vscode.window.showOpenDialog({
      canSelectFiles: true, canSelectMany: false,
      filters: { Images: ["png", "jpg", "jpeg", "gif", "webp", "svg"] },
      openLabel: "Plan this image with Foldmark" });
    if (!picked || !picked.length) return;
    file = picked[0].fsPath;
  }
  await simpleCommand(["image", file], "image plan in output");
}
async function supportQueue() {
  const message = await vscode.window.showInputBox({
    title: "Foldmark: queue a complaint privately",
    prompt: "Redacted locally and queued on this computer. Nothing is sent.",
    ignoreFocusOut: true });
  if (!message || !message.trim()) return;
  await simpleCommand(["support", "add", message.trim(), "--platform", "vscode"],
    "queued privately (nothing sent)");
}
async function openSupport() {
  await vscode.env.openExternal(vscode.Uri.parse(
    "https://github.com/abdullahhassan5147-ops/foldmark-studio/issues/new?template=complaint.yml"));
  vscode.window.showInformationMessage(
    "Support opens GitHub Issues — they are public, so no passwords or " +
    "private code. Complaints are checked regularly (aim: every few hours; best-effort).");
}

function activate(context) {
  extensionPath = context.extensionPath ||
    (context.extensionUri && context.extensionUri.fsPath) || null;
  output = vscode.window.createOutputChannel("Foldmark");
  const wrap = (fn) => async (...args) => {
    try { await fn(...args); }
    catch (e) { vscode.window.showErrorMessage(`Foldmark: ${e.message}`); }
  };
  if (config().showStatusBar) {
    statusBar = vscode.window.createStatusBarItem(
      vscode.StatusBarAlignment.Right, 90);
    statusBar.command = "foldmark.status";
    setStatus("$(bookmark) Foldmark");
    context.subscriptions.push(statusBar);
  }
  context.subscriptions.push(
    output,
    vscode.commands.registerCommand("foldmark.buildContext", wrap(() => buildContext())),
    vscode.commands.registerCommand("foldmark.packageFolder", wrap(packageFolder)),
    vscode.commands.registerCommand("foldmark.indexWorkspace", wrap(() => indexWorkspace(true))),
    vscode.commands.registerCommand("foldmark.search", wrap(search)),
    vscode.commands.registerCommand("foldmark.status", wrap(status)),
    vscode.commands.registerCommand("foldmark.configureMcp", wrap(configureMcp)),
    vscode.commands.registerCommand("foldmark.openSupport", wrap(openSupport)),
    vscode.commands.registerCommand("foldmark.vaultExport", wrap(vaultExport)),
    vscode.commands.registerCommand("foldmark.imagePlan", wrap(imagePlan)),
    vscode.commands.registerCommand("foldmark.supportQueue", wrap(supportQueue)),
    vscode.commands.registerCommand("foldmark.packStatus", wrap(() => simpleCommand(["pack", "status"], "pack status in output"))),
  );
}
function deactivate() {}
module.exports = { activate, deactivate, parseGoalOutput, receiptSummary,
  resolveBinary, bundledBinaryPath };
