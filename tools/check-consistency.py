#!/usr/bin/env python3
"""Consistency gate: contracts.json vs code vs current-facing surfaces.
Missing files FAIL. Exit 1 on drift. Run: python3 tools/check-consistency.py
"""
import json, pathlib, re, sys
ROOT = pathlib.Path(__file__).resolve().parent.parent
fails = []
def read(path):
    p = ROOT / path
    if not p.is_file():
        fails.append(f"{path}: MISSING FILE"); return ""
    return p.read_text(errors="ignore")
def check(path, must=(), must_not=()):
    t = read(path)
    for s in must:
        if s not in t: fails.append(f"{path}: missing {s!r}")
    for s in must_not:
        if s in t: fails.append(f"{path}: stale/forbidden {s!r}")
    return t
try:
    C = json.loads(read("contracts.json") or "{}")
except json.JSONDecodeError as e:
    print(f"FAIL contracts.json: invalid JSON: {e}"); sys.exit(1)
VERSION = C.get("version",""); VCODE = C.get("version_code")
if not re.fullmatch(r"\d+\.\d+\.\d+", VERSION or ""):
    fails.append(f"contracts.json: bad version {VERSION!r}")
print(f"contract VERSION = {VERSION} (versionCode {VCODE})")
lib = read("crates/foldmark-core/src/lib.rs")
m = re.search(r'pub const VERSION: &str = "(\d+\.\d+\.\d+)"', lib)
if not m or m.group(1) != VERSION:
    fails.append("crates/foldmark-core/src/lib.rs: VERSION != contract")
for crate in ["foldmark-core","foldmark-embed","foldmark-wasm","foldmark"]:
    check(f"crates/{crate}/Cargo.toml", [f'version = "{VERSION}"'],
          ["10.1 core","10.1 pack","Studio 10.1:"])
tokens = read("crates/foldmark-core/src/tokens.rs")
if "ModelProfile::GptCl100k | ModelProfile::GptO200k => 0.0" not in tokens:
    fails.append("tokens.rs: GPT exact profiles must have 0 margin")
if "ModelProfile::Claude | ModelProfile::Llama => 0.12" not in tokens:
    fails.append("tokens.rs: claude/llama margin != 0.12")
if "ModelProfile::Gemini => 0.10" not in tokens:
    fails.append("tokens.rs: gemini margin != 0.10")
if "ModelProfile::Generic => 0.15" not in tokens:
    fails.append("tokens.rs: generic margin != 0.15")
bert = read("crates/foldmark-embed/src/bert.rs")
main = read("crates/foldmark/src/main.rs")
for fname, pack in C.get("packs",{}).items():
    if pack["sha256"] not in bert:
        fails.append(f"bert.rs: pack pin {fname} sha256 missing")
    if str(pack["bytes"]) not in bert.replace("_",""):
        fails.append(f"bert.rs: pack pin {fname} byte size missing")
check("README.md",[f"Foldmark Studio {VERSION}",f"v{VERSION}",
  f"Foldmark-Studio-{VERSION}-Setup.exe",f"foldmark-studio-{VERSION}.apk",
  f"foldmark {VERSION}"],
  ["under 1 MB","Smart/Pro packs","answer quality are measured"])
check("docs/index.html",[f"Foldmark-Studio-{VERSION}-Setup.exe",
  f"foldmark-studio-{VERSION}.apk"],
  ["Placeholder, stated plainly","Extension skeleton",
   "every AI on your machine asks Foldmark first","checked every few hours</strong>"])
check("docs/demo.html",[f"releases/tag/v{VERSION}"])
check("mobile/index.html",[f"Foldmark Studio {VERSION}",'id="profile"',
  'data-margin="0"','id="choose"'],
  [">10.0<","Studio 10.0</title>",'tabindex="0">Choose files'])
check("android/build-apk.sh",[f"foldmark-studio-{VERSION}.apk",
  f"--version-name {VERSION}",f"--version-code {VCODE}",
  "FOLDMARK_DEBUG_KEYSTORE_DIR",rf"10\.1\.0/{VERSION}"],
  ['KEYSTORE="$WORK/debug.keystore"','dump permissions "$APK" || true'])
check("android/README.md",[f"**{VERSION}**",f"versionCode {VCODE}",
  ".foldmark/foldmark-debug.keystore"])
check("packaging/windows/foldmark.nsi",
  [f'!define VERSION "{VERSION}"',f'VIProductVersion "{VERSION}.0"'])
check("packaging/budget-gate.sh",[f'VERSION="{VERSION}"',"FM_BUDGET_ALLOW_MISSING"],
  ["Missing artifacts are reported as SKIP, not silently passed"])
for wf in ["packaging/release-workflow.yml",".github/workflows/release.yml"]:
    check(wf,[f'VERSION: "{VERSION}"',f'TAG: "v{VERSION}"',
      "tools/check-consistency.py","curl --fail"])
check("packaging/README.md",[VERSION,f"versionCode {VCODE}"],["versionCode 1010"])
spec = read("packaging/fedora/foldmark.spec")
if not re.search(rf"^Version:\s*{re.escape(VERSION)}\s*$",spec,re.M):
    fails.append("packaging/fedora/foldmark.spec: Version != contract")
if f"{VERSION}-1" not in spec:
    fails.append("packaging/fedora/foldmark.spec: changelog missing current entry")
check("documentation/token-accuracy.md",["15%","12%","10%"],
  ["PLACEHOLDER","| `urdu` |"])
check("SUPPORT.md",["best-effort"],["- Complaints are checked every few hours.\n"])
check("PRIVACY.md",["BCryptGenRandom","DNS rebinding"])
for path in ["ui/index.html","docs/demo.html","mobile/index.html"]:
    t = read(path)
    for name, margin in re.findall(r'value="([\w-]+)" data-margin="(\d+)"',t):
        want = C.get("profiles",{}).get(name,{}).get("margin_pct")
        if want is None or int(margin) != want:
            fails.append(f"{path}: option {name} margin {margin} != contract {want}")
    if "dataset.margin) || 8" in t or "dataset.margin)||8" in t:
        fails.append(f"{path}: margin 0% bug pattern (|| 8) present")
demo = read("docs/demo.html")
n_docs = len(re.findall(r'\{ path:"sample/',demo))
if n_docs != C.get("demo_documents"):
    fails.append(f"docs/demo.html: {n_docs} sample docs != contract {C.get('demo_documents')}")
if r"[\p{L}\p{N}]" not in demo:
    fails.append("docs/demo.html: terms() must be Unicode-aware (Urdu)")
if "/[a-z0-9]+/g" in demo:
    fails.append("docs/demo.html: ASCII-only term regex present")
check("integrations/browser/README.md",["0%","10%","12%","15%"],["4%","6%","8% margin"])
check("integrations/browser/popup.js",[],["10.1 workflow","&& included.length"])
check("integrations/browser/background.js",[],["10.1 workflow"])
for path in ["integrations/vscode/README.md","integrations/vscode/extension.js",
  "integrations/vscode/package.json","integrations/obsidian-plugin/README.md",
  "integrations/obsidian-plugin/main.js","integrations/README.md",
  "integrations/obsidian.md","integrations/bookmarklet.md",
  "android/app/src/main/AndroidManifest.xml",
  "android/app/src/main/java/com/foldmark/studio/MainActivity.java"]:
    check(path,[],["Studio 10.0","Studio 10.1","Foldmark 10.0","Foldmark 10.1",
      "10.1 surfaces","10.0 surfaces","10.1 APK","9.0 adds",
      "bookmarklet 9.0","bookmarklet%209.0","Studio 9.0","Studio 9.1",
      "checked every few hours and answered"])
check("ROADMAP.md",["Processing Intelligence (shipped"],
  ["## 10.2 — Browser integration and seamless AI integration (next"])
check("documentation/plan-10.2.md",["carried to 10.3"])
tools = len(re.findall(r'tool_def\("foldmark_',main))
print(f"MCP tools in code = {tools}")
check("documentation/mcp.md",[f"{tools} tools"])
check("README.md",[f"({tools} tools"])
for path in ["README.md","docs/index.html","docs/demo.html","ui/index.html",
  "mobile/index.html","SUPPORT.md","PRIVACY.md","ROADMAP.md",
  "integrations/README.md","documentation/token-accuracy.md",
  "documentation/cli.md"]:
    check(path,(),["Smart/Pro","under 1 MB","PLACEHOLDER","signal is aborted",
      'profile: "openai"','profile: "anthropic"','value="openai"',
      'value="anthropic"',"Extension skeleton"])
check("ui/index.html",['value="gpt-o200k"','value="generic"',
  "timeout: 600000","/api/cancel"],[])
if fails:
    print("\n".join("FAIL "+f for f in fails))
    print(f"consistency: {len(fails)} failure(s)"); sys.exit(1)
print("consistency: all surfaces agree with contracts.json")
