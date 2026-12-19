#!/usr/bin/env python3
"""Thin serialized harness for Foldmark (wave2, expanded).

One file, stdlib only. Subcommands:
  run       fixtures -> SHA-bound evidence + heartbeat + graph
  verify    verifier scope = diff / tests / contract only
  gate      release gate (fails unless evidence fresh, fixtures
            pass, graph fresh, Council packet APPROVED)
  packet    generate COUNCIL-PACKET.md from evidence + ledger
  latitude  Latitude runner plan (dry-run default; --host to run)
  sync      laptop sync plan/copy with hash manifest (dry-run default)
  support   support-queue hook check via the binary
  retro     append a dated retro entry from latest evidence

Evidence is SHA-bound: binary sha256 + source-manifest sha256
(crates/**/*.rs, Cargo.toml/lock, harness registry+fixtures).
Stale evidence (source or binary moved) FAILS verify/gate.
No push/publish anywhere in this file.
"""
import argparse, hashlib, json, os, re, shutil, subprocess, sys, time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
HARNESS = ROOT / "harness"
EVIDENCE_DIR = HARNESS / "evidence"
HEARTBEAT = HARNESS / "HEARTBEAT.json"
GRAPH = HARNESS / "graph.json"
DEFAULT_BIN = ROOT / "target/release/foldmark"


def sha256_bytes(b): return hashlib.sha256(b).hexdigest()
def sha256_file(p): return sha256_bytes(Path(p).read_bytes())


def source_files():
    files = []
    for pat in ("crates/**/*.rs", "crates/**/Cargo.toml"):
        files += [p for p in ROOT.glob(pat) if "target" not in p.parts]
    files += [ROOT / "Cargo.toml", ROOT / "Cargo.lock",
              HARNESS / "registry.json", HARNESS / "harness.py"]
    files += [p for p in (HARNESS / "fixtures").rglob("*") if p.is_file()]
    files += [p for p in (HARNESS / "modules").rglob("*")
              if p.is_file() and "__pycache__" not in p.parts]
    return sorted(set(files))


def source_manifest():
    h = hashlib.sha256()
    entries = []
    for p in source_files():
        rel = str(p.relative_to(ROOT))
        digest = sha256_file(p)
        entries.append({"path": rel, "sha256": digest})
        h.update(rel.encode()); h.update(digest.encode())
    return h.hexdigest(), entries


def git_info():
    def run(*a):
        r = subprocess.run(["git", "-C", str(ROOT), *a],
                           capture_output=True, text=True)
        return r.stdout.strip() if r.returncode == 0 else ""
    head = run("rev-parse", "HEAD")
    gen = ("harness/evidence/", "harness/HEARTBEAT.json",
           "harness/graph.json", "harness/COUNCIL-PACKET.md")
    lines = [l for l in run("status", "--porcelain").splitlines()
             if not any(g in l for g in gen)]
    return {"head": head or None, "dirty": bool(lines),
            "dirty_files": lines[:50],
            "dirty_excludes": "generated harness evidence/packet"}


def heartbeat(status, evidence=None, binary_sha=None):
    HEARTBEAT.write_text(json.dumps({
        "updated_unix": int(time.time()), "status": status,
        "evidence": evidence, "binary_sha256": binary_sha,
    }, indent=2) + "\n")


def run_bin(binary, args, home, inp=None, timeout=60, env=None):
    env = {**os.environ, "FOLDMARK_HOME": str(home), "FOLDMARK_OCR": "0", **(env or {})}
    try:
        p = subprocess.run([str(binary), *args], capture_output=True,
                           text=True, timeout=timeout, env=env, input=inp)
        return p.returncode, p.stdout, p.stderr
    except subprocess.TimeoutExpired:
        return -99, "", "TIMEOUT"


def check_expect(expect, rc, out, err):
    problems = []
    if "rc" in expect and rc != expect["rc"]:
        problems.append(f"rc={rc} want {expect['rc']}")
    if expect.get("rc_nonzero") and rc == 0:
        problems.append("rc=0 want nonzero")
    for s in expect.get("stdout_contains", []):
        if s not in out: problems.append(f"stdout missing {s!r}")
    for s in expect.get("stdout_not_contains", []):
        if s in out: problems.append(f"stdout leaks {s!r}")
    for s in expect.get("stderr_not_contains", []):
        if s in err: problems.append(f"stderr contains {s!r}")
    return problems


def run_fixture(binary, fx, work):
    home = work / fx["id"]; home.mkdir(parents=True, exist_ok=True)
    kind, expect = fx["kind"], fx.get("expect", {})
    if kind == "convert":
        rc, out, err = run_bin(binary, ["convert",
            str(HARNESS / fx["input"]), "--json"], home)
        return rc, check_expect(expect, rc, out, err)
    if kind == "corrupt-search":
        (home / "index.fm9").write_bytes(b"garbage-not-an-index")
        rc, out, err = run_bin(binary, ["search", "alpha", "--json"], home)
        return rc, check_expect(expect, rc, out, err)
    if kind == "parity-cli-mcp":
        path = str(HARNESS / fx["input"])
        rc1, out1, _ = run_bin(binary, ["convert", path, "--json"], home)
        req = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "foldmark_convert",
                       "arguments": {"path": path}}}) + "\n"
        rc2, out2, _ = run_bin(binary, ["mcp"], home, inp=req)
        problems = check_expect(expect, rc1, out1, "")
        for s in expect.get("stdout_not_contains", []):
            if s in out2: problems.append(f"mcp leaks {s!r}")
        if "[MASKED]" not in out1 or "[MASKED]" not in out2:
            problems.append("masking marker missing on CLI or MCP")
        return rc1, problems
    if kind == "invariant-budget":
        path = str(HARNESS / fx["input"])
        problems = []
        rc, out, err = run_bin(binary,
            ["optimize", path, "--budget", "abc"], home)
        if rc != expect.get("invalid_rc", 2):
            problems.append(f"invalid budget rc={rc} want 2")
        budget = expect.get("budget", 200)
        rc, out, err = run_bin(binary,
            ["optimize", path, "--budget", str(budget), "--json"], home)
        try:
            upper = json.loads(out)["after_upper_bound"]
            if upper > budget:
                problems.append(f"upper {upper} > budget {budget}")
        except Exception:
            problems.append(f"optimize json unparseable rc={rc}")
        return rc, problems
    return -1, [f"unknown fixture kind {kind}"]


def build_graph(manifest_sha):
    nodes = []
    for p in sorted(ROOT.glob("crates/**/*.rs")):
        if "target" in p.parts: continue
        text = p.read_text(errors="replace")
        nodes.append({
            "path": str(p.relative_to(ROOT)),
            "lines": text.count("\n") + 1,
            "functions": len(re.findall(r"\bfn\s+\w+", text)),
            "tests": len(re.findall(r"#\[test\]", text)),
            "uses_crate": sorted(set(re.findall(r"use crate::(\w+)", text))),
        })
    graph = {"generated_unix": int(time.time()),
             "source_manifest_sha256": manifest_sha, "nodes": nodes}
    GRAPH.write_text(json.dumps(graph, indent=2) + "\n")
    return graph


def support_hook(binary, work):
    home = work / "support-home"; home.mkdir(parents=True, exist_ok=True)
    rc, out, err = run_bin(binary, ["support", "list"], home)
    return {"rc": rc, "output_head": (out or err).strip()[:200]}


def cmd_run(args):
    binary = Path(args.bin)
    if not binary.exists():
        print(f"FAIL binary missing: {binary}"); return 1
    binary_sha = sha256_file(binary)
    manifest_sha, entries = source_manifest()
    heartbeat("running", binary_sha=binary_sha)
    registry = json.loads((HARNESS / "registry.json").read_text())
    work = Path(f"/tmp/foldmark-harness-{os.getpid()}")
    shutil.rmtree(work, ignore_errors=True); work.mkdir(parents=True)
    results = []
    for fx in registry["fixtures"]:
        rc, problems = run_fixture(binary, fx, work)
        results.append({"id": fx["id"], "kind": fx["kind"], "rc": rc,
                        "pass": not problems, "problems": problems})
        print(f"{'PASS' if not problems else 'FAIL'} {fx['id']}"
              + (f" {problems}" if problems else ""))
    support = support_hook(binary, work)
    graph = build_graph(manifest_sha)
    evidence = {
        "schema": 1, "finished_unix": int(time.time()),
        "binary": {"path": str(binary), "sha256": binary_sha},
        "source_manifest_sha256": manifest_sha,
        "source_files": entries, "git": git_info(),
        "fixtures": results, "support_hook": support,
        "graph_nodes": len(graph["nodes"]),
        "summary": {"pass": sum(r["pass"] for r in results),
                    "total": len(results)},
    }
    EVIDENCE_DIR.mkdir(exist_ok=True)
    name = f"evidence-{int(time.time())}-{binary_sha[:12]}.json"
    (EVIDENCE_DIR / name).write_text(json.dumps(evidence, indent=2) + "\n")
    (EVIDENCE_DIR / "latest.json").write_text(
        json.dumps(evidence, indent=2) + "\n")
    ok = evidence["summary"]["pass"] == evidence["summary"]["total"]
    heartbeat("done" if ok else "failed", evidence=name,
              binary_sha=binary_sha)
    print(f"evidence harness/evidence/{name} "
          f"{evidence['summary']['pass']}/{evidence['summary']['total']} "
          f"binary_sha={binary_sha[:12]} source_sha={manifest_sha[:12]}")
    return 0 if ok else 1


def latest_evidence():
    p = EVIDENCE_DIR / "latest.json"
    return json.loads(p.read_text()) if p.exists() else None


def verify_problems(args):
    problems = []
    ev = latest_evidence()
    if ev is None:
        return ["no evidence: run harness first"]
    binary = Path(args.bin)
    if not binary.exists():
        problems.append(f"binary missing {binary}")
    elif sha256_file(binary) != ev["binary"]["sha256"]:
        problems.append("stale evidence: binary sha mismatch")
    manifest_sha, _ = source_manifest()
    if manifest_sha != ev["source_manifest_sha256"]:
        problems.append("stale evidence: source manifest sha mismatch")
    if ev["summary"]["pass"] != ev["summary"]["total"]:
        problems.append(f"fixtures failing: {ev['summary']}")
    # graph freshness
    if not GRAPH.exists():
        problems.append("graph.json missing")
    else:
        g = json.loads(GRAPH.read_text())
        if g.get("source_manifest_sha256") != manifest_sha:
            problems.append("graph stale vs source manifest")
    # heartbeat
    if not HEARTBEAT.exists():
        problems.append("heartbeat missing")
    else:
        hb = json.loads(HEARTBEAT.read_text())
        if hb.get("status") != "done":
            problems.append(f"heartbeat status {hb.get('status')}")
    # Claim ledger: IDs unique; every row bound to the exact
    # binary it was measured on (12-hex sha prefix) or UNBACKED.
    # Council root cause: requiring the CURRENT binary prefix
    # forced stale numbers to be rebound to new hashes. A row
    # citing an older binary stays valid for that binary only;
    # claiming it for a newer binary needs a new row + rerun.
    ledger = HARNESS / "CLAIM-LEDGER.md"
    if not ledger.exists():
        problems.append("CLAIM-LEDGER.md missing")
    else:
        seen_ids = set()
        for line in ledger.read_text().splitlines():
            if not line.startswith("| C-"):
                continue
            cid = line.split("|")[1].strip()
            if cid in seen_ids:
                problems.append(f"duplicate claim id: {cid}")
            seen_ids.add(cid)
            if not re.search(r"\b[0-9a-f]{12}\b", line) \
                    and "UNBACKED" not in line:
                problems.append(f"claim without bound evidence: {line[:80]}")
    # scope contract: git diff paths within allowlist
    contract = HARNESS / "SCOPE-CONTRACT.md"
    if not contract.exists():
        problems.append("SCOPE-CONTRACT.md missing")
    else:
        allow = [l.strip("- `") for l in contract.read_text().splitlines()
                 if l.startswith("- `")]
        r = subprocess.run(["git", "-C", str(ROOT), "status",
                            "--porcelain"], capture_output=True, text=True)
        if r.returncode == 0:
            for line in r.stdout.splitlines():
                path = line[3:].strip().strip('"')
                if path and allow and not any(
                        path.startswith(a.rstrip("*")) for a in allow):
                    problems.append(f"out-of-scope dirty path: {path}")
    return problems


def cmd_verify(args):
    problems = verify_problems(args)
    if args.tests:
        env = dict(os.environ)
        env["PATH"] = str(Path.home() / ".cargo/bin") + ":" + env["PATH"]
        r = subprocess.run(["cargo", "test", "--workspace"], cwd=ROOT,
                           env=env, capture_output=True, text=True,
                           timeout=1200)
        tail = [l for l in r.stdout.splitlines() if "test result" in l]
        print("\n".join(tail))
        if r.returncode != 0:
            problems.append("cargo test --workspace failed")
    for p in problems: print(f"FAIL {p}")
    print("VERIFY " + ("PASS" if not problems else "FAIL"))
    return 0 if not problems else 1


def cmd_gate(args):
    problems = verify_problems(args)
    packet = HARNESS / "COUNCIL-PACKET.md"
    if not packet.exists():
        problems.append("COUNCIL-PACKET.md missing")
    elif "VERDICT: APPROVE" not in packet.read_text():
        problems.append("Council packet not APPROVED (release blocked)")
    for p in problems: print(f"GATE-FAIL {p}")
    print("RELEASE GATE " + ("PASS" if not problems else "BLOCKED"))
    return 0 if not problems else 1


def cmd_packet(args):
    ev = latest_evidence()
    if ev is None:
        print("FAIL no evidence"); return 1
    ledger = (HARNESS / "CLAIM-LEDGER.md").read_text() \
        if (HARNESS / "CLAIM-LEDGER.md").exists() else "(no ledger)"
    state = (HARNESS / "STATE.md").read_text() \
        if (HARNESS / "STATE.md").exists() else "(no state)"
    notes_p = ROOT / "documentation" / "release-10.2.2.md"
    notes = notes_p.read_text() if notes_p.exists() else "(no notes)"
    fx = "\n".join(f"- {'PASS' if r['pass'] else 'FAIL'} {r['id']}"
                   for r in ev["fixtures"])
    packet = f"""# Council packet

Generated {time.strftime('%Y-%m-%d %H:%M %Z')} from SHA-bound evidence.

- Binary sha256: `{ev['binary']['sha256']}`
- Source manifest sha256: `{ev['source_manifest_sha256']}`
- Git head: `{ev['git'].get('head')}` dirty={ev['git'].get('dirty')}
- Fixtures: {ev['summary']['pass']}/{ev['summary']['total']}

## Fixtures
{fx}

## Claim ledger
{ledger}

## State / residuals
{state}

## Narrowed release notes (draft, exact text Council approves)
{notes}

## Verdict (Council fills; gate reads this line)
VERDICT: PENDING
"""
    (HARNESS / "COUNCIL-PACKET.md").write_text(packet)
    print("wrote harness/COUNCIL-PACKET.md (VERDICT: PENDING)")
    return 0


def cmd_latitude(args):
    ev = latest_evidence()
    plan = {
        "host": args.host, "dry_run": not args.host,
        "binary_sha256": ev["binary"]["sha256"] if ev else None,
        "steps": [
            "scp release binary + harness/fixtures to isolated Latitude dir",
            "verify sha256 on Latitude equals evidence binary sha",
            "run fixtures 001-005 + convert/optimize/search smoke",
            "measure idle RSS/CPU + index timing (aggregate only)",
            "fetch evidence json back; compare fixture results",
        ],
        "note": "No SSH performed without --host. Latitude numbers "
                "are the hardware gate; VM numbers are not proof.",
    }
    (HARNESS / "latitude-plan.json").write_text(
        json.dumps(plan, indent=2) + "\n")
    print(json.dumps(plan, indent=2))
    if args.host:
        print("FAIL live Latitude run not executed by thin harness; "
              "run plan steps via SSH and record evidence")
        return 1
    return 0


def cmd_sync(args):
    manifest_sha, entries = source_manifest()
    plan = {"dest": args.dest, "dry_run": not args.dest,
            "source_manifest_sha256": manifest_sha,
            "files": len(entries),
            "note": "Copy = source files + harness evidence; verify "
                    "manifest sha at dest. No sync without --dest."}
    if args.dest:
        dest = Path(args.dest); dest.mkdir(parents=True, exist_ok=True)
        for e in entries:
            src = ROOT / e["path"]; dst = dest / e["path"]
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(src, dst)
            assert sha256_file(dst) == e["sha256"], e["path"]
        (dest / "SYNC-MANIFEST.json").write_text(json.dumps(
            {"source_manifest_sha256": manifest_sha, "files": entries},
            indent=2) + "\n")
        plan["copied"] = len(entries)
    print(json.dumps(plan, indent=2))
    return 0


def cmd_support(args):
    work = Path(f"/tmp/foldmark-harness-{os.getpid()}")
    work.mkdir(parents=True, exist_ok=True)
    result = support_hook(Path(args.bin), work)
    (HARNESS / "support-status.json").write_text(
        json.dumps(result, indent=2) + "\n")
    print(json.dumps(result, indent=2))
    return 0 if result["rc"] == 0 else 1


def cmd_retro(args):
    ev = latest_evidence()
    if ev is None:
        print("FAIL no evidence"); return 1
    entry = (f"\n## Retro {time.strftime('%Y-%m-%d %H:%M %Z')}\n"
             f"- Evidence binary `{ev['binary']['sha256'][:12]}` "
             f"fixtures {ev['summary']['pass']}/{ev['summary']['total']}\n"
             f"- What worked / broke / next: (fill in)\n")
    with open(HARNESS / "RETRO.md", "a") as f:
        if (HARNESS / "RETRO.md").stat().st_size == 0 \
                if (HARNESS / "RETRO.md").exists() else True:
            f.write("# Retro log\n")
        f.write(entry)
    print("appended harness/RETRO.md")
    return 0


def cmd_expand(args):
    """Run thin expansion modules; SKIP (pass=None) is honest
    unmeasured, never counted as PASS. SHA-bound via evidence."""
    import importlib.util
    binary = Path(args.bin)
    if not binary.exists():
        print(f"FAIL binary missing: {binary}"); return 1
    heartbeat("running", binary_sha=sha256_file(binary))
    work = Path(f"/tmp/foldmark-harness-expand-{os.getpid()}")
    shutil.rmtree(work, ignore_errors=True); work.mkdir(parents=True)
    def run(a, home, timeout=60, env=None):
        return run_bin(binary, a, home, timeout=timeout, env=env)
    ctx = {"root": ROOT, "bin": binary, "work": work, "run": run}
    results = []
    for mp in sorted((HARNESS / "modules").glob("*.py")):
        if mp.name == "__init__.py": continue
        spec = importlib.util.spec_from_file_location(mp.stem, mp)
        mod = importlib.util.module_from_spec(spec); spec.loader.exec_module(mod)
        try:
            r = mod.check(ctx)
        except Exception as e:
            r = {"pass": False, "detail": f"exception {e!r}"}
        label = "PASS" if r["pass"] else ("SKIP" if r["pass"] is None else "FAIL")
        print(f"{label} {mp.stem}: {r['detail']}")
        results.append({"module": mp.stem, "pass": r["pass"],
                        "detail": r["detail"]})
    manifest_sha, _ = source_manifest()
    out = {"finished_unix": int(time.time()),
           "binary_sha256": sha256_file(binary),
           "source_manifest_sha256": manifest_sha, "modules": results,
           "summary": {"pass": sum(r["pass"] is True for r in results),
                       "fail": sum(r["pass"] is False for r in results),
                       "skip": sum(r["pass"] is None for r in results)}}
    EVIDENCE_DIR.mkdir(exist_ok=True)
    (EVIDENCE_DIR / "expand-latest.json").write_text(
        json.dumps(out, indent=2) + "\n")
    heartbeat("done" if out["summary"]["fail"] == 0 else "failed",
              evidence="expand-latest.json",
              binary_sha=out["binary_sha256"])
    print(f"expand {out['summary']} evidence harness/evidence/expand-latest.json")
    return 0 if out["summary"]["fail"] == 0 else 1

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", default=str(DEFAULT_BIN))
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("run"); sub.add_parser("packet")
    sub.add_parser("gate"); sub.add_parser("support")
    sub.add_parser("retro"); sub.add_parser("expand")
    v = sub.add_parser("verify"); v.add_argument("--tests", action="store_true")
    lat = sub.add_parser("latitude"); lat.add_argument("--host", default="")
    syn = sub.add_parser("sync"); syn.add_argument("--dest", default="")
    args = ap.parse_args()
    return {"run": cmd_run, "verify": cmd_verify, "gate": cmd_gate,
            "packet": cmd_packet, "latitude": cmd_latitude,
            "sync": cmd_sync, "support": cmd_support,
            "retro": cmd_retro, "expand": cmd_expand}[args.cmd](args)


if __name__ == "__main__":
    sys.exit(main())
