#!/usr/bin/env python3
"""Foldmark 10.4 automated quality validation.

Usage:
  python3 tools/validate-10.4.py --foldmark target/release/foldmark [--json]
                                  [--docs 120] [--seed 10404] [--keep]
                                  [--inject-failure]   # prove the gate can fail

Sections (every check is listed by id; any FAIL exits 1; SKIP/NOT RUN is
printed, never counted as PASS):
  1. heldout    Deterministic held-out-style fixtures: corpus generated from
                the seed, split dev/held-out 80/20 by hash BEFORE queries
                exist, queries only against held-out docs (exact marker,
                synonym-only paraphrase, negative/nonsense honesty).
                Synthetic = regression evidence, not real-world proof.
  2. math       Annotated math set (tools/validation-10.4-manifest.json):
                exact-substring + symbol-category preservation through
                convert AND optimize, U+FFFD/control-char damage counts.
  3. conversion Coverage matrix: one fixture per supported kind (text kinds
                from the manifest, binary kinds constructed here: PDF,
                DOCX, XLSX, PPTX, EPUB, ODT, ODS, ODP) plus failure cases
                (unsupported / empty / corrupt must not silently succeed).
  4. citations  Traceability: every goal evidence item's citation appears in
                the package, its path exists, its line is in range, and its
                text is found (whitespace/markup-normalised) in the source
                file; receipt citation counts agree with the evidence list;
                omitted items carry reasons.
  5. budget     Utilisation at 200/500/2000/8000 tokens: hard overrun is a
                failure; utilisation <50% while evidence was omitted for
                budget reasons is a failure (the 10.2 defect class: a
                package that used 7.35% of budget while discarding 91.8%);
                small-document preserve-all through optimize + goal.
  6. reporting  Failure-reporting self-checks: this run's own failures are
                enumerated, --inject-failure proves a red gate, and the
                built-in eval JSON is cross-checked for a failures field.

Numbers carry binary version + binary sha256 + seed + corpus size. Nothing
is estimated; a check that cannot run is SKIP with the reason.
"""
import argparse, hashlib, json, os, random, re, shutil, statistics
import subprocess, sys, tempfile, zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MANIFEST = os.path.join(ROOT, "tools", "validation-10.4-manifest.json")

SYMBOL_CATS = {  # same categories as tools/bench-math-preservation.py
    "integrals": r"[∫∬∭∮∯∰]", "sums_products": r"[∑∏∐]",
    "partial_nabla": r"[∂∇]", "radicals": r"[√∛∜]", "infinity": r"∞",
    "greek": r"[α-ωΑ-Ωϑϕϖϱϵ]", "relations": r"[≤≥≠≈≡≢∝≪≫≦≧∼≃≅]",
    "operators": r"[±∓×÷·−∙∘⊕⊗⊙]", "arrows": r"[→←↔⇒⇐⇔↦⟶⟹↑↓]",
    "set_logic": r"[∈∉⊂⊃⊆⊇∪∩∀∃∅∧∨¬∴∵]",
    "primes_degrees": r"[′″‴°]",
}
DAMAGE = {"replacement_char": "�",
          "control_chars": r"[\x00-\x08\x0b\x0c\x0e-\x1f]"}

CHECKS = []  # {id, section, status: pass|fail|skip, detail}
METRICS = {}

def check(cid, section, ok, detail):
    CHECKS.append({"id": cid, "section": section,
                   "status": "pass" if ok else "fail", "detail": detail})
    return ok

def skip(cid, section, detail):
    CHECKS.append({"id": cid, "section": section, "status": "skip",
                   "detail": detail})

def run(binary, args, env, timeout=120):
    r = subprocess.run([binary] + args, capture_output=True, text=True,
                       env=env, timeout=timeout)
    return r

def run_json(binary, args, env):
    r = run(binary, args, env)
    try:
        return r, json.loads(r.stdout)
    except Exception:
        return r, None

# ---------------------------------------------------------------- held-out
TOPICS = [
    ("hostel rent mess fees", "accommodation lease cost charges"),
    ("calculus integrals derivatives limits", "maths integration differentiation"),
    ("library borrowing renewals overdue", "books lending extension late"),
    ("database indexing transactions queries", "sql tables records lookup"),
    ("cricket trials selection nets", "sport team practice batting"),
    ("garden watering soil compost", "plants irrigation earth fertiliser"),
    ("exam timetable revision syllabus", "test schedule studying curriculum"),
    ("circuit voltage current resistance", "electrical ohms amps volts"),
]
STYLES = ["notes", "code", "table", "log", "urdu", "data"]
FILLER = ("the student wrote careful notes with examples and practice "
          "questions for revision before the final assessment period").split()

def gen_doc(rng, i, topic, style, marker, value):
    tw = topic.split()
    body = []
    while sum(len(s.split()) for s in body) < 260:
        body.append(" ".join(rng.choice(tw + FILLER) for _ in range(16)) + ".")
    fact = f"The {marker} finding for {topic} is {value} units exactly."
    if style == "code":
        return (f"# module {i}: {topic}\n# {fact}\n"
                f"def handler_{i}(x):\n    return x + {value}\n\n"
                + "\n".join("# " + s for s in body) + "\n"), f"doc-{i:04d}.py"
    if style == "table":
        rows = "\n".join(f"row{j},{rng.choice(tw)},{1000 + j}" for j in range(30))
        return (f"item,topic,amount\nmarker,{marker},{value}\n{rows}\n"
                + "\n".join(f"note{j},{s[:60]},{j}" for j, s in enumerate(body[:20]))
                + "\n"), f"doc-{i:04d}.csv"
    if style == "log":
        lines = "\n".join(
            f"2026-12-19T00:{j % 60:02d}:00 INFO {s}" for j, s in enumerate(body))
        return (f"2026-12-19T00:00:00 INFO {fact}\n{lines}\n"), f"doc-{i:04d}.log"
    if style == "urdu":
        return (f"# نوٹس {i} {topic}\n\n{fact}\n"
                "یہ نوٹس امتحان کی تیاری کے لیے ہیں اور ہر طالب علم کو پڑھنے چاہئیں۔\n"
                + "\n".join(body) + "\n"), f"doc-{i:04d}.md"
    if style == "data":
        return json.dumps({"id": i, "topic": topic, "marker": marker,
                           "value": value, "notes": body}, indent=1) + "\n", \
            f"doc-{i:04d}.json"
    return (f"# Document {i} {topic}\n\n## Key point\n{fact}\n\n"
            + "\n".join(body) + "\n"), f"doc-{i:04d}.md"

def section_heldout(binary, env, td, docs, seed, thresholds):
    corpus = os.path.join(td, "heldout-corpus"); os.makedirs(corpus)
    rng = random.Random(seed)
    meta = []
    for i in range(docs):
        topic, para = TOPICS[i % len(TOPICS)]
        style = STYLES[i % len(STYLES)]
        marker, value = f"zxq{seed}x{i}marker", 5000 + i
        text, name = gen_doc(rng, i, topic, style, marker, value)
        with open(os.path.join(corpus, name), "w") as f:
            f.write(text)
        split = "heldout" if int(hashlib.sha256(
            f"{seed}:{i}".encode()).hexdigest(), 16) % 5 == 0 else "dev"
        meta.append({"file": name, "marker": marker, "topic": topic,
                     "para": para, "style": style, "split": split})
    held = [m for m in meta if m["split"] == "heldout"]
    METRICS["heldout"] = {"docs": docs, "heldout_docs": len(held),
                          "styles": sorted({m["style"] for m in meta})}
    r, idx = run_json(binary, ["index", corpus, "--json"], env)
    if not check("heldout-index", "heldout", r.returncode == 0 and idx,
                 f"index exit={r.returncode} {idx}"):
        return corpus, held
    # exact-marker recall@5 and synonym-only paraphrase recall@5
    for kind, qfn, floor_key in [
            ("exact", lambda m: m["marker"], "heldout_exact_recall_min"),
            ("paraphrase", lambda m: m["para"], "heldout_paraphrase_recall_min")]:
        hits, misses = 0, []
        for m in held:
            r, out = run_json(binary, ["search", qfn(m), "--limit", "5",
                                       "--json"], env)
            if kind == "exact":
                found = bool(out) and any(m["file"] in h.get("path", "")
                                          for h in out.get("hits", []))
            else:
                # Paraphrase queries carry no doc-unique token, and several
                # dev docs share each topic, so doc-level recall would be
                # impossible by construction. Topic-level recall@5 (any
                # top-5 hit from the correct topic) is the honest metric.
                topic_of = {x["file"]: x["topic"] for x in meta}
                found = bool(out) and any(
                    topic_of.get(os.path.basename(h.get("path", "")))
                    == m["topic"] for h in out.get("hits", []))
            if found:
                hits += 1
            else:
                misses.append(m["file"])
        rate = hits / len(held) if held else 0
        METRICS["heldout"][kind] = {"hits": hits, "of": len(held),
                                    "rate": round(rate, 4), "misses": misses}
        check(f"heldout-{kind}-recall", "heldout",
              rate >= thresholds[floor_key],
              f"{hits}/{len(held)} = {rate:.3f} (floor {thresholds[floor_key]}); "
              f"misses={misses}")
    # negative / nonsense honesty: goal must not claim confident evidence
    negatives = ["quantum banana submarine maintenance",
                 "underwater basket weaving championship rules",
                 "martian railway timetable fares",
                 "photosynthesis in deep sea vents pricing",
                 "medieval siege engine rental insurance"]
    honest, dishonest = 0, []
    for q in negatives:
        r, g = run_json(binary, ["goal", q, "--budget", "2000", "--json"], env)
        ok = bool(g) and (g.get("insufficient_evidence")
                          or g.get("confidence_label") in ("low", "none")
                          or (g.get("confidence") or 0) <= 0.34)
        if ok:
            honest += 1
        else:
            dishonest.append({"query": q, "confidence": (g or {}).get("confidence"),
                              "label": (g or {}).get("confidence_label"),
                              "insufficient": (g or {}).get("insufficient_evidence")})
    rate = honest / len(negatives)
    METRICS["heldout"]["negative"] = {"honest": honest, "of": len(negatives),
                                      "dishonest": dishonest}
    check("heldout-negative-honesty", "heldout",
          rate >= thresholds["negative_honest_min"],
          f"{honest}/{len(negatives)} honest; dishonest={dishonest}")
    return corpus, held

# -------------------------------------------------------------------- math
def section_math(binary, env, td, manifest, thresholds):
    d = os.path.join(td, "math"); os.makedirs(d)
    total_sub = kept_sub = 0
    per_case = {}
    for case in manifest["math_cases"]:
        path = os.path.join(d, case["file"])
        with open(path, "w") as f:
            f.write(case["content"])
        row = {}
        for mode in ("convert", "optimize"):
            r, out = run_json(binary, [mode, path, "--json"], env)
            text = ""
            if out:
                text = out.get("markdown") or out.get("output") or ""
            missing = [s for s in case["expect_substrings"] if s not in text]
            dmg = {k: len(re.findall(p, text)) for k, p in DAMAGE.items()}
            sym_missing = {}
            for cat, minimum in case.get("min_symbols", {}).items():
                n = len(re.findall(SYMBOL_CATS[cat], text))
                if n < minimum:
                    sym_missing[cat] = f"{n}<{minimum}"
            total_sub += len(case["expect_substrings"])
            kept_sub += len(case["expect_substrings"]) - len(missing)
            row[mode] = {"exit": r.returncode, "missing": missing,
                         "damage": dmg, "symbol_shortfall": sym_missing,
                         "warnings": (out or {}).get("warnings")}
            check(f"{case['id']}-{mode}", "math",
                  r.returncode == 0 and not missing and not sym_missing
                  and dmg["replacement_char"] == 0
                  and dmg["control_chars"] == 0,
                  f"exit={r.returncode} missing={missing} "
                  f"symbol_shortfall={sym_missing} damage={dmg} "
                  f"warnings={row[mode]['warnings']}")
            if mode == "optimize" and out:
                pres = out.get("preservation") or {}
                row["preservation"] = {k: pres.get(k) for k in (
                    "preserved_pct", "numeric_retention_pct",
                    "equation_retention_pct", "math_symbols_before",
                    "math_symbols_after", "unknown")}
        per_case[case["id"]] = row
    rate = kept_sub / total_sub if total_sub else 0
    METRICS["math"] = {"substring_kept": kept_sub, "substring_total": total_sub,
                       "rate": round(rate, 4), "per_case": per_case}
    check("math-annotated-preservation", "math",
          rate >= thresholds["math_substring_preservation_min"],
          f"{kept_sub}/{total_sub} annotated substrings preserved across "
          f"convert+optimize = {rate:.4f} "
          f"(floor {thresholds['math_substring_preservation_min']})")

# -------------------------------------------------------------- conversion
def make_pdf(path, lines):
    content = "BT /F1 12 Tf 72 720 Td " + " ".join(
        f"({ln}) Tj 0 -16 Td " for ln in lines) + "ET"
    objs = ["<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] "
            "/Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
            f"<< /Length {len(content)} >>\nstream\n{content}\nendstream",
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
    out, offsets = "%PDF-1.4\n", []
    for i, body in enumerate(objs, 1):
        offsets.append(len(out.encode()))
        out += f"{i} 0 obj\n{body}\nendobj\n"
    xref = len(out.encode())
    out += f"xref\n0 {len(objs) + 1}\n0000000000 65535 f \n"
    out += "".join(f"{o:010d} 00000 n \n" for o in offsets)
    out += (f"trailer\n<< /Size {len(objs) + 1} /Root 1 0 R >>\n"
            f"startxref\n{xref}\n%%EOF\n")
    with open(path, "wb") as f:
        f.write(out.encode())

def make_zip(path, members):
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        for name, data in members.items():
            z.writestr(name, data)

def binary_fixture(cid, path):
    marker = {"conv-docx": "ZXQCONVdocx", "conv-xlsx": "ZXQCONVxlsx",
              "conv-pptx": "ZXQCONVpptx", "conv-epub": "ZXQCONVepub",
              "conv-odt": "ZXQCONVodt", "conv-ods": "ZXQCONVods",
              "conv-odp": "ZXQCONVodp"}[cid]
    num = {"conv-docx": "27182", "conv-xlsx": "16180", "conv-pptx": "14142",
           "conv-epub": "17320", "conv-odt": "22360", "conv-ods": "24494",
           "conv-odp": "26457"}[cid]
    if cid == "conv-docx":
        make_zip(path, {
            "[Content_Types].xml": '<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document+xml"/></Types>',
            "word/document.xml": f'<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>{marker} heading</w:t></w:r></w:p><w:p><w:r><w:t>Value {num} units recorded.</w:t></w:r></w:p></w:body></w:document>'})
    elif cid == "conv-xlsx":
        make_zip(path, {
            "[Content_Types].xml": '<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>',
            "xl/workbook.xml": '<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheets><sheet name="S1" sheetId="1"/></sheets></workbook>',
            "xl/sharedStrings.xml": f'<?xml version="1.0"?><sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="2"><si><t>{marker}</t></si><si><t>{num}</t></si></sst>',
            "xl/worksheets/sheet1.xml": '<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row><c t="s"><v>0</v></c><c t="s"><v>1</v></c></row></sheetData></worksheet>'})
    elif cid == "conv-pptx":
        make_zip(path, {
            "[Content_Types].xml": '<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>',
            "ppt/presentation.xml": '<?xml version="1.0"?><p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"/>',
            "ppt/slides/slide1.xml": f'<?xml version="1.0"?><p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>{marker} title {num}</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>'})
    elif cid == "conv-epub":
        make_zip(path, {
            "mimetype": "application/epub+zip",
            "META-INF/container.xml": '<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>',
            "OEBPS/content.opf": '<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><manifest><item id="c1" href="chapter1.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="c1"/></spine></package>',
            "OEBPS/chapter1.xhtml": f'<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>{marker}</title></head><body><h1>{marker}</h1><p>Chapter value {num}.</p></body></html>'})
    else:  # ODF family: mimetype + content.xml
        mime = {"conv-odt": "application/vnd.oasis.opendocument.text",
                "conv-ods": "application/vnd.oasis.opendocument.spreadsheet",
                "conv-odp": "application/vnd.oasis.opendocument.presentation"}[cid]
        make_zip(path, {
            "mimetype": mime,
            "content.xml": f'<?xml version="1.0"?><office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"><office:body><office:text><text:h>{marker}</text:h><text:p>Value {num} units.</text:p><table:table><table:table-row><table:table-cell><text:p>{marker} cell {num}</text:p></table:table-cell></table:table-row></table:table></office:text></office:body></office:document-content>'})

def section_conversion(binary, env, td, manifest, thresholds):
    d = os.path.join(td, "conv"); os.makedirs(d)
    cases = []
    for case in manifest["conversion_text_cases"]:
        path = os.path.join(d, case["file"])
        with open(path, "w") as f:
            f.write(case["content"])
        cases.append((case, path))
    for case in manifest["conversion_binary_cases"]:
        path = os.path.join(d, case["file"])
        if case["id"] == "conv-pdf":
            make_pdf(path, ["ZXQCONVpdf heading", "Value 31415 units recorded."])
        else:
            binary_fixture(case["id"], path)
        cases.append((case, path))
    passed, rows = 0, {}
    for case, path in cases:
        r, out = run_json(binary, ["convert", path, "--json"], env)
        text = (out or {}).get("markdown") or ""
        missing = [s for s in case["expect"] if s not in text]
        kind_ok = bool(out) and out.get("kind") == case["kind"]
        ok = r.returncode == 0 and not missing and kind_ok \
            and "�" not in text
        passed += ok
        rows[case["id"]] = {"exit": r.returncode, "kind": (out or {}).get("kind"),
                            "expected_kind": case["kind"], "missing": missing,
                            "chars": len(text),
                            "warnings": (out or {}).get("warnings"),
                            "stderr": r.stderr.strip()[:200]}
        check(case["id"], "conversion", ok,
              f"exit={r.returncode} kind={rows[case['id']]['kind']} "
              f"(want {case['kind']}) missing={missing} chars={len(text)} "
              f"warnings={rows[case['id']]['warnings']}")
    rate = passed / len(cases) if cases else 0
    METRICS["conversion"] = {"passed": passed, "of": len(cases),
                             "rate": round(rate, 4), "per_case": rows}
    check("conversion-coverage", "conversion",
          rate >= thresholds["conversion_coverage_min"],
          f"{passed}/{len(cases)} kinds convert with expected content "
          f"= {rate:.3f} (floor {thresholds['conversion_coverage_min']})")
    # failure cases: never silent success
    for case in manifest["failure_cases"]:
        path = os.path.join(d, case["file"])
        with open(path, "w") as f:
            f.write(case["content"])
        r, out = run_json(binary, ["convert", path, "--json"], env)
        text = ((out or {}).get("markdown") or "").strip()
        warnings = (out or {}).get("warnings") or []
        loud = r.returncode != 0 or bool(warnings) or bool(r.stderr.strip())
        invented = "ZXQFAIL" in text and not warnings and r.returncode == 0 \
            and case["id"] != "fail-empty"
        ok = loud and not invented and not (r.returncode == 0 and not text
                                            and not warnings)
        check(case["id"], "conversion", ok,
              f"expect: {case['expect']}; exit={r.returncode} "
              f"warnings={warnings} chars={len(text)} "
              f"stderr={r.stderr.strip()[:160]!r}")

# ------------------------------------------------- citations + budget
def norm(s):
    s = re.sub(r"[#>*`_|\-]{1,}", " ", s or "")
    return re.sub(r"\s+", " ", s).strip().lower()

def section_citations_budget(binary, env, corpus, held, thresholds):
    goals = [f"{m['topic']} {m['marker']}" for m in held[:6]] or \
        ["hostel rent mess fees"]
    budgets = [200, 500, 2000, 8000]
    cite_total = cite_ok = 0
    cite_failures, rows = [], []
    overruns, underuse = [], []
    for budget in budgets:
        utils = []
        for goal in goals:
            r, g = run_json(binary, ["goal", goal, "--budget", str(budget),
                                     "--json"], env)
            if not g:
                cite_failures.append(f"budget={budget} goal={goal!r} "
                                     f"unparseable exit={r.returncode}")
                continue
            used = g.get("used") or 0
            receipt = g.get("receipt") or {}
            upper = receipt.get("tokens_upper_bound")
            utils.append(used / budget if budget else 0)
            if used > budget or (upper is not None and upper > budget):
                overruns.append({"budget": budget, "goal": goal, "used": used,
                                 "upper": upper})
            omitted_budget = [o for o in g.get("omitted", [])
                              if "budget" in (o.get("reason") or "")]
            if omitted_budget and used / budget < \
                    thresholds["budget_underutilisation_floor_when_omitted"]:
                underuse.append({"budget": budget, "goal": goal, "used": used,
                                 "utilisation": round(used / budget, 4),
                                 "omitted_for_budget": len(omitted_budget)})
            package = g.get("package") or ""
            ev = g.get("evidence", [])
            if receipt.get("citations") != len(ev):
                cite_failures.append(
                    f"budget={budget} goal={goal!r} receipt citations="
                    f"{receipt.get('citations')} != evidence {len(ev)}")
            for o in g.get("omitted", []):
                if not o.get("reason"):
                    cite_failures.append(f"omitted without reason: {o}")
            for e in ev:
                cite_total += 1
                problems = []
                if e.get("citation") not in package:
                    problems.append("citation not in package")
                path = e.get("path") or ""
                full = path if os.path.isabs(path) else os.path.join(
                    os.getcwd(), path)
                if not os.path.isfile(full):
                    # paths may be relative to the indexed corpus root
                    alt = os.path.join(corpus, os.path.basename(path))
                    full = alt if os.path.isfile(alt) else full
                if not os.path.isfile(full):
                    problems.append(f"source missing: {path}")
                else:
                    src = open(full, errors="ignore").read()
                    mline = re.search(r"line (\d+)", e.get("citation") or "")
                    line = e.get("line") or (int(mline.group(1))
                                             if mline else 0)
                    if not (1 <= line <= max(1, len(src.splitlines()))):
                        problems.append(f"line {line} out of range")
                    snippet = norm(e.get("text", ""))[:80]
                    if snippet and snippet not in norm(src):
                        problems.append("evidence text not found in source")
                if not re.fullmatch(r"[0-9a-f]+#\d+", e.get("chunk_id") or ""):
                    problems.append(f"bad chunk_id {e.get('chunk_id')!r}")
                if problems:
                    cite_failures.append(
                        f"budget={budget} {e.get('citation')}: {problems}")
                else:
                    cite_ok += 1
        rows.append({"budget": budget,
                     "utilisation_median": round(statistics.median(utils), 4)
                     if utils else None,
                     "utilisation_min": round(min(utils), 4) if utils else None,
                     "utilisation_max": round(max(utils), 4) if utils else None})
    METRICS["budget"] = {"per_budget": rows, "overruns": overruns,
                         "underuse": underuse}
    METRICS["citations"] = {"traced": cite_ok, "of": cite_total,
                            "failures": cite_failures}
    rate = cite_ok / cite_total if cite_total else 0
    check("citation-traceability", "citations",
          cite_total > 0 and rate >= thresholds["citation_traceability_min"]
          and not cite_failures,
          f"{cite_ok}/{cite_total} evidence items fully traced; "
          f"failures={cite_failures[:8]}")
    check("budget-no-overrun", "budget",
          len(overruns) <= thresholds["budget_overrun_allowed"],
          f"overruns={overruns}")
    check("budget-utilisation", "budget", not underuse,
          f"per-budget={rows}; underuse(<{thresholds['budget_underutilisation_floor_when_omitted']} "
          f"while omitting for budget)={underuse}")

def section_preserve_all(binary, env, td):
    """Small document that fits the budget must survive whole (10.2 defect)."""
    d = os.path.join(td, "preserve"); os.makedirs(d)
    lines = [f"Fact {i}: the ZXQKEEP{i} value is {100 + i}.5 units and must "
             f"never be dropped." for i in range(12)]
    path = os.path.join(d, "keep.md")
    with open(path, "w") as f:
        f.write("# Keep everything\n\n" + "\n".join(lines) + "\n")
    r, out = run_json(binary, ["optimize", path, "--budget", "8000",
                               "--json"], env)
    text = (out or {}).get("output") or ""
    missing = [ln for ln in lines if ln not in text]
    check("preserve-all-optimize", "budget",
          r.returncode == 0 and not missing,
          f"exit={r.returncode} missing {len(missing)}/12 lines {missing[:3]} "
          f"preserved_pct={(out or {}).get('preservation', {}).get('preserved_pct')}")
    env2 = dict(env, FOLDMARK_HOME=os.path.join(td, "preserve-home"))
    run(binary, ["index", d, "--json"], env2)
    r, g = run_json(binary, ["goal",
                             "convert keep.md to clean cited markdown, "
                             "preserve everything",
                             "--budget", "8000", "--json"], env2)
    package = (g or {}).get("package") or ""
    missing = [ln for ln in lines if ln not in package]
    METRICS["preserve_all_goal"] = {
        "intent": (g or {}).get("intent"), "used": (g or {}).get("used"),
        "budget": (g or {}).get("budget"), "missing_lines": len(missing)}
    check("preserve-all-goal-convert-intent", "budget",
          bool(g) and not missing,
          f"intent={(g or {}).get('intent')} used={(g or {}).get('used')}/8000 "
          f"missing {len(missing)}/12 lines")

# ---------------------------------------------------------------- reporting
def section_reporting(binary, env, inject):
    r, ev = run_json(binary, ["eval", "--json"], env)
    if ev and "failures" in ev and "passed" in ev:
        METRICS["builtin_eval"] = {"passed": ev["passed"],
                                   "total": ev.get("total"),
                                   "failures": ev["failures"]}
        check("reporting-builtin-eval-failures-field", "reporting", True,
              f"eval {ev['passed']}/{ev.get('total')} failures={ev['failures']}")
    else:
        skip("reporting-builtin-eval-failures-field", "reporting",
             f"NOT RUN: eval --json unparseable exit={r.returncode}")
    if inject:
        check("reporting-injected-failure", "reporting", False,
              "INJECTED failure (--inject-failure): proves the gate exits "
              "non-zero and lists the failure by id")

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--foldmark", required=True)
    ap.add_argument("--docs", type=int, default=120)
    ap.add_argument("--seed", type=int, default=10404)
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--keep", action="store_true")
    ap.add_argument("--inject-failure", action="store_true")
    a = ap.parse_args()
    binary = os.path.abspath(a.foldmark)
    if not os.path.isfile(binary):
        print(f"FAIL: binary not found: {binary} (NOT RUN, not PASS)")
        return 1
    manifest = json.load(open(MANIFEST))
    thresholds = manifest["thresholds"]
    td = tempfile.mkdtemp(prefix="fm-validate104-")
    env = dict(os.environ, FOLDMARK_HOME=os.path.join(td, "home"))
    ver = run(binary, ["version"], env).stdout.strip()
    sha = hashlib.sha256(open(binary, "rb").read()).hexdigest()
    try:
        corpus, held = section_heldout(binary, env, td, a.docs, a.seed,
                                       thresholds)
        section_math(binary, env, td, manifest, thresholds)
        section_conversion(binary, env, td, manifest, thresholds)
        section_citations_budget(binary, env, corpus, held, thresholds)
        section_preserve_all(binary, env, td)
        section_reporting(binary, env, a.inject_failure)
    finally:
        if not a.keep:
            shutil.rmtree(td, ignore_errors=True)
    fails = [c for c in CHECKS if c["status"] == "fail"]
    skips = [c for c in CHECKS if c["status"] == "skip"]
    result = {"binary_version": ver, "binary_sha256": sha,
              "binary_bytes": os.path.getsize(binary), "seed": a.seed,
              "manifest_version": manifest["manifest_version"],
              "checks_total": len(CHECKS),
              "checks_passed": len(CHECKS) - len(fails) - len(skips),
              "checks_failed": len(fails), "checks_skipped": len(skips),
              "failures": fails, "skips": skips, "checks": CHECKS,
              "metrics": METRICS}
    if a.json:
        print(json.dumps(result, indent=2, ensure_ascii=False))
    else:
        print(f"Foldmark 10.4 validation: {ver} sha256={sha[:16]}… "
              f"seed={a.seed}")
        for c in CHECKS:
            print(f"{c['status'].upper():4} [{c['section']}] {c['id']}: "
                  f"{c['detail']}")
        print(f"\n{result['checks_passed']}/{len(CHECKS)} checks passed, "
              f"{len(fails)} FAILED, {len(skips)} skipped")
        if fails:
            print("FAILURES (by id): " + ", ".join(c["id"] for c in fails))
    return 1 if fails else 0

if __name__ == "__main__":
    sys.exit(main())
