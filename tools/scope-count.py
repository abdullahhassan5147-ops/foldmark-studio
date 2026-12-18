#!/usr/bin/env python3
"""Count shipped surface measurably: Rust LOC, tests, CLI commands, MCP tools,
docs files/words, surfaces. Run against this tree and the 9.1 tree for an
honest comparison. No hand-waved feature counts."""
import pathlib, re, sys

def count(root):
    root = pathlib.Path(root)
    rust = list(root.glob('crates/*/src/*.rs'))
    loc = sum(len(p.read_text(errors='ignore').splitlines()) for p in rust)
    tests = sum(p.read_text(errors='ignore').count('#[test]') for p in rust)
    main = (root/'crates/foldmark/src/main.rs').read_text(errors='ignore')
    mcp = len(set(re.findall(r'"foldmark_[a-z_]+"', main)))
    docs = list((root/'documentation').glob('*.md')) + [root/'README.md', root/'EVAL.md', root/'BENCHMARKS-9.md', root/'BENCHMARKS-10.md']
    docs = [d for d in docs if d.exists()]
    words = sum(len(d.read_text(errors='ignore').split()) for d in docs)
    surfaces = [root/'ui/index.html', root/'docs/index.html', root/'docs/demo.html', root/'mobile/index.html']
    surf_bytes = sum(p.stat().st_size for p in surfaces if p.exists())
    integrations = [root/'integrations/vscode/extension.js', root/'integrations/browser/popup.js',
                    root/'integrations/obsidian-plugin/main.js', root/'integrations/bookmarklet.js']
    int_loc = sum(len(p.read_text(errors='ignore').splitlines()) for p in integrations if p.exists())
    return dict(rust_files=len(rust), rust_loc=loc, unit_tests=tests, mcp_tools=mcp,
                doc_files=len(docs), doc_words=words, surface_bytes=surf_bytes,
                integration_loc=int_loc)

if __name__ == '__main__':
    for label, root in [('this tree', '.'), ('9.1 tree', '../foldmark-91-work')]:
        try:
            c = count(root)
            print(label, root)
            for k, v in c.items():
                print(f'  {k}: {v}')
        except Exception as e:
            print(label, 'unavailable:', e)
