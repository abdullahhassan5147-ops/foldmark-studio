#!/usr/bin/env python3
"""Aggregate math-symbol preservation measurement for a PDF.

PRIVACY: prints ONLY aggregate counts/percentages. Extracted or converted
text is held in a temp dir / memory and never printed, logged, or written
into the repo. Safe to run on private study material.

Usage:
  python3 tools/bench-math-preservation.py <file.pdf> [--foldmark PATH] [--json]

Method (reproducible):
  before = `pdftotext -layout` text layer (poppler). A second `pdftotext`
  (raw reading order) pass is counted as a layout-sensitivity check.
  after  = `foldmark convert <file.pdf> --out <tmp>` output, if --foldmark
           is given (or found on PATH / target/release). Without a binary
           this is extraction-only and preservation is reported as null,
           never estimated.
  Counts are per symbol category (same regexes both sides). Preservation
  per category = min(after, before) / before, so symbol *inflation* (e.g.
  a converter spelling symbols out or duplicating) cannot score >100%;
  the raw after/before ratio is reported beside it.
  A page is "damaged" if its extracted text contains U+FFFD, a private-use
  codepoint (U+E000-U+F8FF, typical of unmapped math fonts), a missing-
  glyph box, or >=3 isolated-symbol lines (<=3 chars, no alphanumeric:
  the classic signature of a detached fraction/integral limit). This is a
  heuristic floor, not a semantic check: a page can be damaged in ways
  this cannot see (wrong reading order, fraction numerator/denominator
  swapped), and unknown stays unknown.
"""
import argparse, json, os, re, shutil, subprocess, sys, tempfile

CATEGORIES = {
    "integrals": r"[∫∬∭∮∯∰]",
    "sums_products": r"[∑∏∐]",
    "partial_nabla": r"[∂∇]",
    "radicals": r"[√∛∜]",
    "infinity": r"∞",
    "greek": r"[α-ωΑ-Ωϑϕϖϱϵ]",
    "superscripts": r"[⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ⁿⁱ]|\^(?=[\w({+-])",
    "subscripts": r"[₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎ₐₑₕᵢⱼₖₗₘₙₒₚᵣₛₜᵤᵥₓ]|_(?=[\w({+-])",
    "fractions": r"[½⅓⅔¼¾⅕⅖⅗⅘⅙⅚⅛⅜⅝⅞⁄]|\b\d+\s*/\s*\d+\b",
    "relations": r"[≤≥≠≈≡≢∝≪≫≦≧∼≃≅]",
    "operators": r"[±∓×÷·−∙∘⊕⊗⊙]",
    "arrows": r"[→←↔⇒⇐⇔↦⟶⟹↑↓]",
    "set_logic": r"[∈∉⊂⊃⊆⊇∪∩∀∃∅∧∨¬∴∵]",
    "delimiters": r"[⟨⟩⌊⌋⌈⌉‖|]",
    "primes_degrees": r"[′″‴°]",
}
COMPILED = {k: re.compile(v) for k, v in CATEGORIES.items()}
DAMAGE = {
    "replacement_char": re.compile("�"),
    "private_use": re.compile(r"[\ue000-\uf8ff]"),
    "missing_glyph_box": re.compile(r"[□■]"),
    "control_chars": re.compile(r"[\x00-\x08\x0b\x0c\x0e-\x1f]"),
}

def counts(text):
    return {k: len(rx.findall(text)) for k, rx in COMPILED.items()}

def damage(text):
    pages = text.split("\f")
    if pages and not pages[-1].strip():
        pages.pop()
    out = {k: len(rx.findall(text)) for k, rx in DAMAGE.items()}
    damaged, empty, iso_lines = 0, 0, 0
    for page in pages:
        iso = sum(1 for ln in page.splitlines()
                  if 0 < len(ln.strip()) <= 3 and not any(c.isalnum() for c in ln.strip()))
        iso_lines += iso
        if len(page.strip()) < 30:
            empty += 1
        if (DAMAGE["replacement_char"].search(page) or DAMAGE["private_use"].search(page)
                or DAMAGE["missing_glyph_box"].search(page) or iso >= 3):
            damaged += 1
    out.update(pages=len(pages), damaged_pages=damaged, near_empty_pages=empty,
               isolated_symbol_lines=iso_lines)
    return out

def pdftotext(pdf, layout):
    cmd = ["pdftotext"] + (["-layout"] if layout else []) + [pdf, "-"]
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit(f"pdftotext failed ({r.returncode}); is poppler installed?")
    return r.stdout

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("pdf")
    ap.add_argument("--foldmark", help="path to foldmark binary for convert pass")
    ap.add_argument("--json", action="store_true")
    a = ap.parse_args()
    if not os.path.isfile(a.pdf):
        sys.exit("no such file")
    before_text = pdftotext(a.pdf, layout=True)
    raw_text = pdftotext(a.pdf, layout=False)
    before, raw = counts(before_text), counts(raw_text)
    result = {
        "file_bytes": os.path.getsize(a.pdf),
        "extracted_chars_layout": len(before_text),
        "extracted_chars_raw": len(raw_text),
        "before_counts": before,
        "before_total": sum(before.values()),
        "raw_mode_total": sum(raw.values()),
        "layout_sensitivity_pct": round(100 * abs(sum(before.values()) - sum(raw.values()))
                                        / max(1, sum(before.values())), 2),
        "damage_before": damage(before_text),
        "preservation": None,
    }
    binary = a.foldmark or shutil.which("foldmark") or (
        "target/release/foldmark" if os.path.exists("target/release/foldmark") else None)
    if binary:
        with tempfile.TemporaryDirectory() as td:
            out = os.path.join(td, "converted.md")
            env = dict(os.environ, FOLDMARK_HOME=os.path.join(td, "home"))
            r = subprocess.run([binary, "convert", a.pdf, "--out", out],
                               capture_output=True, text=True, env=env, timeout=600)
            if r.returncode != 0 or not os.path.exists(out):
                result["convert_error"] = f"exit {r.returncode}"
            else:
                with open(out, encoding="utf-8", errors="replace") as f:
                    after_text = f.read()
                after = counts(after_text)
                ver = subprocess.run([binary, "version"], capture_output=True, text=True)
                per = {}
                for k in CATEGORIES:
                    b, n = before[k], after[k]
                    per[k] = {"before": b, "after": n,
                              "preserved_pct": round(100 * min(n, b) / b, 2) if b else None,
                              "raw_ratio_pct": round(100 * n / b, 2) if b else None}
                tb, ta = sum(before.values()), sum(after.values())
                result["preservation"] = {
                    "binary_version": ver.stdout.strip(),
                    "after_chars": len(after_text),
                    "per_category": per,
                    "overall_preserved_pct": round(100 * sum(min(after[k], before[k])
                                                             for k in CATEGORIES) / tb, 2) if tb else None,
                    "overall_raw_ratio_pct": round(100 * ta / tb, 2) if tb else None,
                    "damage_after": damage(after_text),
                }
    if a.json:
        print(json.dumps(result, indent=2))
        return
    print(f"pages={result['damage_before']['pages']} chars={result['extracted_chars_layout']} "
          f"symbols_before={result['before_total']} raw_mode_total={result['raw_mode_total']} "
          f"layout_sensitivity={result['layout_sensitivity_pct']}%")
    for k, v in before.items():
        print(f"  {k:16s} {v}")
    d = result["damage_before"]
    print(f"damaged_pages={d['damaged_pages']}/{d['pages']} near_empty={d['near_empty_pages']} "
          f"FFFD={d['replacement_char']} PUA={d['private_use']} box={d['missing_glyph_box']} "
          f"isolated_symbol_lines={d['isolated_symbol_lines']}")
    p = result["preservation"]
    if p:
        print(f"convert ({p['binary_version']}): overall_preserved={p['overall_preserved_pct']}% "
              f"raw_ratio={p['overall_raw_ratio_pct']}% after_chars={p['after_chars']}")
        for k, v in p["per_category"].items():
            print(f"  {k:16s} {v['before']} -> {v['after']}  preserved={v['preserved_pct']}%")
    else:
        print("preservation: NOT MEASURED (no foldmark binary; extraction-only)")

if __name__ == "__main__":
    main()
