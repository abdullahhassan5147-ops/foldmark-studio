#!/usr/bin/env python3
"""Consistency gate: version/download/claim drift across surfaces.

Code truth is crates/foldmark-core/src/lib.rs VERSION. Current-facing
surfaces must agree; historical release notes/changelog entries are exempt.
Exit 1 on any drift. Run: python3 tools/check-consistency.py
"""
import pathlib, re, sys
ROOT = pathlib.Path(__file__).resolve().parent.parent
lib = (ROOT / "crates/foldmark-core/src/lib.rs").read_text()
VERSION = re.search(r'pub const VERSION: &str = "([\d.]+)"', lib).group(1)
print(f"code VERSION = {VERSION}")
fails = []
def check(path, must_contain=(), must_not=()):
    t = (ROOT / path).read_text(errors="ignore")
    for s in must_contain:
        if s not in t: fails.append(f"{path}: missing {s!r}")
    for s in must_not:
        if s in t: fails.append(f"{path}: stale {s!r}")
for crate in ["foldmark-core", "foldmark-embed", "foldmark-wasm", "foldmark"]:
    check(f"crates/{crate}/Cargo.toml", [f'version = "{VERSION}"'])
check("README.md", [f"Foldmark Studio {VERSION}", f"v{VERSION}",
                    f"Foldmark-Studio-{VERSION}-Setup.exe",
                    f"foldmark-studio-{VERSION}.apk", f"foldmark {VERSION}"],
      ["under 1 MB", "5 tools", "Smart/Pro packs"])
check("docs/index.html", [f"Foldmark-Studio-{VERSION}-Setup.exe",
                          f"foldmark-studio-{VERSION}.apk"],
      ["still\n        10.0.0", "Placeholder, stated plainly", "Extension skeleton"])
check("docs/demo.html", [f"releases/tag/v{VERSION}"])
check("mobile/index.html", [f"Foldmark Studio {VERSION}"])
check("android/build-apk.sh", [f"foldmark-studio-{VERSION}.apk",
                               f"--version-name {VERSION}"])
check("packaging/windows/foldmark.nsi", [f'!define VERSION "{VERSION}"'])
check("packaging/budget-gate.sh", [f'VERSION="{VERSION}"'])
check("packaging/release-workflow.yml", [f'VERSION: "{VERSION}"', f'TAG: "v{VERSION}"'])
check("documentation/token-accuracy.md", ["15%", "12%", "10%", "exact"],
      ["PLACEHOLDER", "| `urdu` |"])
# MCP tool count: code vs docs
main = (ROOT / "crates/foldmark/src/main.rs").read_text()
tools = len(re.findall(r'tool_def\("foldmark_', main))
check("documentation/mcp.md", [f"{tools} tools"])
check("README.md", [f"({tools} tools"])
print(f"MCP tools in code = {tools}")
# absence sweep: stale claims must not survive on current surfaces
for path in ["README.md","docs/index.html","docs/demo.html","ui/index.html",
             "mobile/index.html","SUPPORT.md","PRIVACY.md","ROADMAP.md",
             "integrations/README.md","integrations/browser/popup.js",
             "documentation/token-accuracy.md","documentation/cli.md"]:
    check(path, (), ["Smart/Pro", "under 1 MB", "PLACEHOLDER",
                      "signal is aborted", 'profile: "openai"',
                      'profile: "anthropic"', 'value="openai"',
                      'value="anthropic"', "Extension skeleton"])
check("mobile/index.html", ["10.1"], [">10.0<", "Studio 10.0</title>"])
check("ui/index.html", ['value="gpt-o200k"', 'value="generic"',
                        "timeout: 600000"], [])
if fails:
    print("\n".join("FAIL " + f for f in fails)); sys.exit(1)
print("consistency: all surfaces agree")
