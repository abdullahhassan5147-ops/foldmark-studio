// Foldmark Studio VS Code extension — ALPHA skeleton.
//
// Deliberately thin: all intelligence lives in the local `foldmark` CLI
// (index / goal / search). This extension only shells out to it with
// execFile (no shell, so goals/selections are passed as single arguments
// and cannot inject commands), then copies the cited package to the
// clipboard. Nothing is sent anywhere; Foldmark itself is local-first.

const vscode = require('vscode');
const { execFile } = require('child_process');

function config() {
  const c = vscode.workspace.getConfiguration('foldmark');
  return {
    binary: c.get('binaryPath') || 'foldmark',
    budget: Math.max(200, Number(c.get('tokenBudget')) || 8000),
    model: c.get('model') || 'any',
    indexBeforeBuild: c.get('indexBeforeBuild') !== false,
    openPackage: c.get('openPackage') === true,
  };
}

function runFoldmark(args, cwd) {
  const { binary } = config();
  return new Promise((resolve, reject) => {
    execFile(binary, args, { cwd, maxBuffer: 32 * 1024 * 1024 }, (err, stdout, stderr) => {
      if (err) {
        if (err.code === 'ENOENT') {
          reject(new Error(
            `Could not find the foldmark binary ("${binary}"). ` +
            'Install Foldmark Studio, then set "foldmark.binaryPath" in Settings ' +
            'if it is not on your PATH.'));
        } else {
          reject(new Error((stderr || err.message || 'foldmark failed').trim()));
        }
        return;
      }
      resolve({ stdout, stderr });
    });
  });
}

function workspaceRoot() {
  const folders = vscode.workspace.workspaceFolders;
  return folders && folders.length ? folders[0].uri.fsPath : undefined;
}

async function indexWorkspace(showResult) {
  const root = workspaceRoot();
  if (!root) throw new Error('Open a folder/workspace first — Foldmark indexes folders.');
  const { stdout } = await runFoldmark(['index', root], root);
  if (showResult) vscode.window.showInformationMessage(`Foldmark: ${stdout.trim()}`);
  return stdout;
}

async function buildContext() {
  const cfg = config();
  const editor = vscode.window.activeTextEditor;
  const selection = editor && !editor.selection.isEmpty
    ? editor.document.getText(editor.selection).trim()
    : '';

  // Selection becomes the goal seed; otherwise ask. The user can always edit.
  const goal = await vscode.window.showInputBox({
    title: 'Foldmark: context package goal',
    prompt: `Goal for the cited package (budget ~${cfg.budget} tokens, copied to clipboard)`,
    value: selection ? selection.replace(/\s+/g, ' ').slice(0, 300) : '',
    placeHolder: 'e.g. How does authentication work in this codebase?',
    ignoreFocusOut: true,
  });
  if (!goal || !goal.trim()) return;

  await vscode.window.withProgress(
    { location: vscode.ProgressLocation.Notification, title: 'Foldmark: building context package…' },
    async () => {
      const root = workspaceRoot();
      if (cfg.indexBeforeBuild && root) await indexWorkspace(false);
      const { stdout, stderr } = await runFoldmark(
        ['goal', goal.trim(), '--budget', String(cfg.budget), '--model', cfg.model], root);
      if (!stdout.trim()) throw new Error('Foldmark returned an empty package. Index a folder first.');
      await vscode.env.clipboard.writeText(stdout);
      if (cfg.openPackage) {
        const doc = await vscode.workspace.openTextDocument({ language: 'markdown', content: stdout });
        await vscode.window.showTextDocument(doc, { preview: true });
      }
      const note = (stderr || '').trim();
      vscode.window.showInformationMessage(
        'Foldmark: cited context package copied to clipboard — paste it into any AI chat.' +
        (note ? ` (${note})` : ''));
    });
}

async function search() {
  const query = await vscode.window.showInputBox({
    title: 'Foldmark: search indexed files',
    prompt: 'Ranked search with reasons, over everything Foldmark has indexed',
    ignoreFocusOut: true,
  });
  if (!query || !query.trim()) return;
  const { stdout } = await runFoldmark(['search', query.trim(), '--limit', '20'], workspaceRoot());
  const channel = vscode.window.createOutputChannel('Foldmark Search');
  channel.clear();
  channel.appendLine(stdout);
  channel.show(true);
}

function activate(context) {
  const wrap = (fn) => async () => {
    try { await fn(); }
    catch (e) { vscode.window.showErrorMessage(`Foldmark: ${e.message}`); }
  };
  context.subscriptions.push(
    vscode.commands.registerCommand('foldmark.buildContext', wrap(buildContext)),
    vscode.commands.registerCommand('foldmark.indexWorkspace', wrap(() => indexWorkspace(true))),
    vscode.commands.registerCommand('foldmark.search', wrap(search)),
  );
}

function deactivate() {}

module.exports = { activate, deactivate };
