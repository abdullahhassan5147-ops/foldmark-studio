#!/usr/bin/env python3
"""Consistency gate: contracts.json vs code vs current-facing surfaces.
Missing files FAIL. Exit 1 on drift. Run: python3 tools/check-consistency.py
"""
import base64, binascii, json, pathlib, re, sys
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
VERSION = C.get("version",""); VCODE = C.get("version_code"); AVERSION = C.get("android_version", VERSION); NVERSION = C.get("published_npm_version", AVERSION)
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
# Packaged UI copy (crates.io) must stay byte-identical to canonical UI.
_ui_root = ROOT / "ui/index.html"; _ui_pkg = ROOT / "crates/foldmark/ui/index.html"
if not _ui_pkg.is_file():
    fails.append("crates/foldmark/ui/index.html: MISSING FILE (crates.io package copy)")
elif _ui_root.is_file() and _ui_root.read_bytes() != _ui_pkg.read_bytes():
    fails.append("crates/foldmark/ui/index.html: differs from ui/index.html; run: cp ui/index.html crates/foldmark/ui/index.html")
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
  f"Foldmark-Studio-{VERSION}-Setup.exe",f"foldmark-studio-{AVERSION}.apk",
  f"foldmark {VERSION}"],
  ["under 1 MB","Smart/Pro packs","answer quality are measured"])
check("docs/index.html",[f"Foldmark-Studio-{VERSION}-Setup.exe",
  f"foldmark-studio-{AVERSION}.apk"],
  ["Placeholder, stated plainly","Extension skeleton",
   "every AI on your machine asks Foldmark first","checked every few hours</strong>"])
check("docs/demo.html",[f"releases/tag/v{VERSION}"])
check("mobile/index.html",[f"Foldmark Studio {AVERSION}",'id="profile"',
  'data-margin="0"','id="choose"'],
  [">10.0<","Studio 10.0</title>",'tabindex="0">Choose files'])
check("android/build-apk.sh",[f"foldmark-studio-{AVERSION}.apk",
  f"--version-name {AVERSION}",f"--version-code {VCODE}",
  "FOLDMARK_DEBUG_KEYSTORE_DIR",rf"10\.1\.0/{AVERSION}"],
  ['KEYSTORE="$WORK/debug.keystore"','dump permissions "$APK" || true'])
check("android/README.md",[f"**{AVERSION}**",f"versionCode {VCODE}",
  ".foldmark/foldmark-debug.keystore"])
check("packaging/windows/foldmark.nsi",
  [f'!define VERSION "{VERSION}"','VIProductVersion "${VERSION}.0"'],
  ["ESTIMATED_SIZE_KB 1500",f'VIProductVersion "{VERSION}.0"'])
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
check("documentation/changelog.md",[f"## {VERSION}"])
check(f"documentation/release-{VERSION}.md",[VERSION])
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
# --- Surfaces gate (adversarial audit 2026-12-19 items 1,8,9,10,12) ---
# 1: publish-order guard exists, curl --fail on the release tag, wired
# into the release workflow after release creation (static check only;
# the guard itself needs the network and runs post-release).
check("tools/check-publish-order.sh",
  ["curl --fail","releases/tag/v","Foldmark-Studio-"])
check("packaging/release-workflow.yml",
  ["tools/check-publish-order.sh","ESTIMATED_SIZE_KB=$(( EXE_KB + 512 ))"])
# 8: Urdu RTL on mobile + extension; no orphan tier strings in docs.
for path in ["mobile/index.html","integrations/browser/popup.html"]:
    check(path,['id="lang-btn"','data-i18n="lang-note"'],[])
check("mobile/index.html",['document.documentElement.dir = ur ? "rtl" : "ltr"'],[])
check("integrations/browser/popup.js",
  ['document.documentElement.dir = ur ? "rtl" : "ltr"'],[])
for path in ["docs/index.html","docs/demo.html"]:
    check(path,[],['"tier-legend"','"tier-core-desc"',
                   '"tier-smart-desc"','"tier-pro-desc"'])
# 9: store readiness -- icons wired, real gecko id, lazy VSCode activation.
check("integrations/browser/manifest.json",
  ['"icons"','icons/icon-128.png','"default_icon"',
   "foldmark-studio@abdullahhassan5147-ops.github.io"],
  ["example.invalid"])
check("integrations/vscode/package.json",
  ['"icon": "icon.png"',"onCommand:foldmark.buildContext",
   "onWalkthrough:foldmark.gettingStarted"],["onStartupFinished"])
# Store-manifest blockers fixed 2026-12-19 must not regress: Chrome caps
# description at 132; AMO needs data_collection_permissions + Firefox
# >=140 for it + background.scripts (Firefox runs no service worker);
# VS Code description stays <=200 and must not claim "not on Marketplace".
try:
    _bm = json.loads(read("integrations/browser/manifest.json") or "{}")
    if len(_bm.get("description","")) > 132:
        fails.append("browser manifest description >132 chars (Chrome cap)")
    _gecko = _bm.get("browser_specific_settings",{}).get("gecko",{})
    if _gecko.get("data_collection_permissions",{}).get("required") != ["none"]:
        fails.append("browser manifest: gecko data_collection_permissions != [none]")
    if float(_gecko.get("strict_min_version","0")) < 140.0:
        fails.append("browser manifest: strict_min_version <140 (data-collection consent)")
    if "background.js" not in _bm.get("background",{}).get("scripts",[]):
        fails.append("browser manifest: background.scripts missing (Firefox event page)")
    _vp = json.loads(read("integrations/vscode/package.json") or "{}")
    if len(_vp.get("description","")) > 200:
        fails.append("vscode package.json description >200 chars")
    if "Not on the Marketplace" in _vp.get("description",""):
        fails.append("vscode description claims unpublished (false once listed)")
except (json.JSONDecodeError, ValueError) as e:
    fails.append(f"store manifest parse: {e}")
check("integrations/obsidian-plugin/main.js",
  ['addIcon("foldmark"','addRibbonIcon("foldmark"'],[])
# PNG icons are also stored as .b64 text (same pattern as
# packaging/windows/foldmark.ico.b64): the repo snapshot transport is
# UTF-8-only, so binary PNGs do not reach GitHub and CI checkouts lack
# them. Materialize a missing PNG from its .b64, strictly: the .b64
# must decode (validate=True) to non-empty PNG-magic bytes, and a PNG
# already present must byte-match its .b64 (drift fails, not passes).
for path in ["integrations/browser/icons/icon-16.png",
             "integrations/browser/icons/icon-32.png",
             "integrations/browser/icons/icon-48.png",
             "integrations/browser/icons/icon-128.png",
             "integrations/vscode/icon.png",
             "integrations/obsidian-plugin/icon.png",
             "packaging/store-assets/icon-300.png",
             "packaging/logo/foldmark-icon-512.png"]:
    b64_path = ROOT / (path + ".b64")
    if not b64_path.is_file() or b64_path.stat().st_size == 0:
        fails.append(f"{path}.b64: icon source MISSING/EMPTY "
                     "(run tools/make-icons.py)")
        continue
    try:
        decoded = base64.b64decode(
            b"".join(b64_path.read_bytes().split()), validate=True)
    except (binascii.Error, ValueError) as e:
        fails.append(f"{path}.b64: invalid base64: {e}")
        continue
    if not decoded.startswith(b"\x89PNG\r\n\x1a\n"):
        fails.append(f"{path}.b64: decoded bytes are not a PNG")
        continue
    png_path = ROOT / path
    if png_path.is_file() and png_path.stat().st_size > 0:
        if png_path.read_bytes() != decoded:
            fails.append(f"{path}: PNG differs from {path}.b64 "
                         "(run tools/make-icons.py)")
    else:
        png_path.parent.mkdir(parents=True, exist_ok=True)
        png_path.write_bytes(decoded)
        print(f"restored {path} from {path}.b64 ({len(decoded)} bytes)")
for path in ["integrations/browser/icons/icon-16.png",
             "integrations/browser/icons/icon-32.png",
             "integrations/browser/icons/icon-48.png",
             "integrations/browser/icons/icon-128.png",
             "integrations/vscode/icon.png",
             "integrations/obsidian-plugin/icon.png",
             "integrations/obsidian-plugin/icon.svg",
             "packaging/store-assets/icon-300.png",
             "packaging/logo/foldmark-icon-512.png",
             "packaging/logo/foldmark-logo.svg",
             "packaging/logo/foldmark-icon.svg"]:
    if not (ROOT/path).is_file() or (ROOT/path).stat().st_size == 0:
        fails.append(f"{path}: icon MISSING/EMPTY (run tools/make-icons.py)")
# Windows ICO: same .b64 rule (ICO magic 00 00 01 00), byte-match drift.
_ico_b64 = ROOT / "packaging/windows/foldmark.ico.b64"
if not _ico_b64.is_file() or _ico_b64.stat().st_size == 0:
    fails.append("packaging/windows/foldmark.ico.b64: MISSING/EMPTY "
                 "(run tools/make-icons.py)")
else:
    try:
        _ico = base64.b64decode(
            b"".join(_ico_b64.read_bytes().split()), validate=True)
    except (binascii.Error, ValueError) as e:
        fails.append(f"packaging/windows/foldmark.ico.b64: invalid base64: {e}")
        _ico = b""
    if _ico and not _ico.startswith(b"\x00\x00\x01\x00"):
        fails.append("packaging/windows/foldmark.ico.b64: decoded bytes are not an ICO")
    _ico_path = ROOT / "packaging/windows/foldmark.ico"
    if _ico and _ico_path.is_file() and _ico_path.stat().st_size > 0:
        if _ico_path.read_bytes() != _ico:
            fails.append("packaging/windows/foldmark.ico: differs from .b64 "
                         "(run tools/make-icons.py)")
    elif _ico:
        _ico_path.write_bytes(_ico)
        print(f"restored packaging/windows/foldmark.ico from .b64 ({len(_ico)} bytes)")
# Classic seal favicon wired on every HTML surface; Android adaptive
# icon carries the classic palette.
for _html in ["ui/index.html", "docs/index.html", "docs/demo.html",
              "mobile/index.html"]:
    if 'rel="icon"' not in read(_html):
        fails.append(f"{_html}: favicon link missing (classic seal)")
check("android/app/src/main/res/drawable/ic_launcher_background.xml",
      ["#23483F"], [])
check("android/app/src/main/res/drawable/ic_launcher_foreground.xml",
      ["#7A2E2E", "#C9973F"], [])
# 10: launcher health-checks instead of duplicate daemon + blind sleep.
check("packaging/windows/launch-foldmark.cmd",
  ["curl.exe --fail",":healthy"],[])
# 12: docs size figure labelled approximate; empty-index exit codes noted.
check("docs/index.html",
  ["exact size varies by platform/build","exits <code>3</code>"],
  ["~3.9 MB binary"])
# --- Proofread blockers (2026-12-19): workflow sync, stale docs ---
# The two release workflows must be byte-identical: packaging/ is the
# reviewed copy, .github/ is what actually runs. Drift once left the
# publish-order guard and the real EstimatedSize out of the live
# workflow while the gate only checked the packaging copy.
_wf_github = (ROOT/".github/workflows/release.yml").read_bytes() \
    if (ROOT/".github/workflows/release.yml").is_file() else None
_wf_packaging = (ROOT/"packaging/release-workflow.yml").read_bytes() \
    if (ROOT/"packaging/release-workflow.yml").is_file() else None
if _wf_github is None or _wf_packaging is None:
    fails.append("release workflow missing (.github/workflows/release.yml "
                 "or packaging/release-workflow.yml)")
elif _wf_github != _wf_packaging:
    fails.append(".github/workflows/release.yml != "
                 "packaging/release-workflow.yml (sync them; diff the two files)")
for wf in ["packaging/release-workflow.yml", ".github/workflows/release.yml"]:
    check(wf, ["tools/check-publish-order.sh",
               "ESTIMATED_SIZE_KB=$(( EXE_KB + 512 ))",
               "makensis -DESTIMATED_SIZE_KB=$ESTIMATED_SIZE_KB"], [])
# Pinned leptonica declares CMake 3.1.3; CMake 4 errors below 3.5.
# The OCR build must keep the external policy floor (a snapshot push
# once silently dropped this fix and broke the release again).
check("tools/build-ocr-pack-windows.sh",
      ["-DCMAKE_POLICY_VERSION_MINIMUM=3.5"], [])
# The empty-index goal --json exit code was aligned to 3; docs must
# not keep presenting it as a known inconsistency.
for path in ["docs/index.html", "docs/demo.html", "README.md",
             "documentation/cli.md", "documentation/tutorial.md"]:
    check(path, [], ["Known inconsistency", "known inconsistency"])
# README test count must equal the actual #[test] count in the tree
# (it once said 85 when the tree had 108). Counted, never hand-copied.
_counts = {}
for _crate, _label in [("foldmark-core", "core"), ("foldmark-embed", "embed"),
                       ("foldmark", "binary"), ("foldmark-wasm", "wasm")]:
    _n = 0
    for _rs in sorted((ROOT/"crates"/_crate/"src").rglob("*.rs")):
        _n += _rs.read_text(errors="ignore").count("#[test]")
    _counts[_label] = _n
_total_tests = sum(_counts.values())
print(f"#[test] functions = {_total_tests} {_counts}")
check("README.md",
      [f"{_total_tests} `#[test]` functions "
       f"({_counts['core']} core + {_counts['embed']} embed "
       f"+ {_counts['binary']} binary;"],
      [])
# Current-facing binary size is ~4.2 MB (10.2.1); the 10.1-era
# ~3.8/~3.9/~4 MB figures must not come back on these surfaces.
# (Labelled historical notes elsewhere are records, not claims.)
for path in ["README.md", "docs/index.html"]:
    check(path, ["~4.2 MB"], ["~3.8 MB", "~3.9 MB", "~4 MB binary"])
if fails:
    print("\n".join("FAIL "+f for f in fails))
    print(f"consistency: {len(fails)} failure(s)"); sys.exit(1)
print("consistency: all surfaces agree with contracts.json")

# Android/npm must not be labelled with desktop VERSION when split.
if AVERSION != VERSION:
    for _p in ["README.md","docs/index.html","packaging/release-workflow.yml",".github/workflows/release.yml","packaging/budget-gate.sh"]:
        check(_p,[],[f"foldmark-studio-{VERSION}.apk"])
    check("npm/package.json",[f'"version": "{NVERSION}"'],[f'"version": "{VERSION}"'])
    check("server.json",[f'"version": "{NVERSION}"'],[f'"version": "{VERSION}"'])
    check("npm/bin/hashes.json",[NVERSION],[f"/v{VERSION}/"])
