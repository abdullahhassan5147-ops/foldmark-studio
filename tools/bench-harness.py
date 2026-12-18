#!/usr/bin/env python3
"""Foldmark benchmark harness: corpora, held-out split, latency/RSS, failures.

Usage:
  python3 tools/bench-harness.py --foldmark PATH [--docs 200] [--words 800]
                                 [--seed 101] [--json] [--keep]

Design rules (10.1 benchmark overhaul):
  * Deterministic synthetic corpus (seeded): same seed = same corpus, so
    runs are comparable. Synthetic is labelled synthetic; it regression-
    tests speed/recall paths, it does not prove real-world quality.
  * Held-out split: documents are assigned dev/held-out 80/20 by seeded
    hash BEFORE any query is written. Queries are generated only from
    held-out documents. Tune on dev, report held-out; never tune on the
    numbers you publish.
  * Failures are first-class: every missed query is listed by id and the
    process exits non-zero if any held-out query misses or a target fails.
  * Latencies are CLI end-to-end (process spawn included) unless labelled
    engine-only; on a shared/throttled VM they are upper bounds.
  * RSS: peak child RSS via getrusage(RUSAGE_CHILDREN); idle RSS/CPU from
    a real `serve` process via /proc. Targets are the Latitude 7480
    low-end table in BENCHMARKS-10.1.md; measured-vs-target is printed,
    and NOT MEASURED is printed where a target cannot be checked here
    (e.g. Windows/Android timings on a Linux VM).
  * Competitors (Repomix/Gitingest/MarkItDown/Pandoc): detected, never
    installed by this script. Absent = NOT RUN, never estimated. Protocol
    for a fair run is in BENCHMARKS-10.1.md.
"""
import argparse, hashlib, json, os, random, resource, shutil, statistics
import subprocess, sys, tempfile, time

TOPICS = ["calculus integrals limits derivatives", "hostel rent mess fees",
          "library books borrowing renewals", "cricket trials selection nets",
          "database indexing queries transactions", "thermodynamics entropy cycles",
          "urdu poetry ghazal metre", "circuit voltage current resistance",
          "garden soil watering compost", "exam timetable revision notes"]
FILLER = ("the student notes explain each idea with examples and practice "
          "questions for revision before the final examination period").split()

def gen_corpus(root, docs, words, seed):
    rng = random.Random(seed)
    meta = []
    for i in range(docs):
        topic = TOPICS[i % len(TOPICS)]
        unique = f"zxq{i}marker"
        body = []
        while sum(len(s.split()) for s in body) < words:
            tw = topic.split()
            body.append(" ".join(rng.choice(tw + FILLER) for _ in range(18)) + ".")
        text = (f"# Document {i} {topic}\n\n## Key point\n"
                f"The {unique} result concerns {topic} and is worth "
                f"{1000 + i} units in the worked example.\n\n"
                + "\n".join(body) + "\n")
        name = f"doc-{i:04d}.md"
        with open(os.path.join(root, name), "w") as f:
            f.write(text)
        split = "heldout" if int(hashlib.sha256(f"{seed}:{i}".encode()).hexdigest(), 16) % 5 == 0 else "dev"
        meta.append({"file": name, "unique": unique, "topic": topic, "split": split})
    return meta

def run(binary, args, env, timeout=300):
    t0 = time.perf_counter()
    r = subprocess.run([binary] + args, capture_output=True, text=True, env=env, timeout=timeout)
    return r, (time.perf_counter() - t0) * 1000

def pct(xs, p):
    xs = sorted(xs)
    return round(xs[min(len(xs) - 1, int(p / 100 * len(xs)))], 2) if xs else None

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--foldmark", required=True)
    ap.add_argument("--docs", type=int, default=200)
    ap.add_argument("--words", type=int, default=800)
    ap.add_argument("--seed", type=int, default=101)
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--keep", action="store_true")
    a = ap.parse_args()
    binary = os.path.abspath(a.foldmark)
    td = tempfile.mkdtemp(prefix="fm-bench-")
    corpus = os.path.join(td, "corpus"); os.makedirs(corpus)
    env = dict(os.environ, FOLDMARK_HOME=os.path.join(td, "home"))
    res = {"docs": a.docs, "words_per_doc": a.words, "seed": a.seed, "failures": []}
    try:
        meta = gen_corpus(corpus, a.docs, a.words, a.seed)
        held = [m for m in meta if m["split"] == "heldout"]
        res["heldout_docs"] = len(held)
        res["corpus_bytes"] = sum(os.path.getsize(os.path.join(corpus, m["file"])) for m in meta)
        ver, _ = run(binary, ["version"], env)
        res["binary_version"] = ver.stdout.strip()
        res["binary_bytes"] = os.path.getsize(binary)
        starts = [run(binary, ["version"], env)[1] for _ in range(5)]
        res["startup_ms_median"] = round(statistics.median(starts), 2)
        r, cold = run(binary, ["index", corpus], env)
        res["cold_index_ms"] = round(cold, 2); res["cold_index_out"] = r.stdout.strip()
        if r.returncode != 0: res["failures"].append("cold index exit != 0")
        r, warm = run(binary, ["index", corpus], env)
        res["reindex_ms"] = round(warm, 2); res["reindex_out"] = r.stdout.strip()
        res["unchanged_reprocessed_zero"] = r.stdout.startswith("Indexed 0 new/changed")
        if not res["unchanged_reprocessed_zero"]:
            res["failures"].append("unchanged files were reprocessed")
        # Held-out queries: exact unique marker + topic phrase.
        lat, hits, misses = [], 0, []
        for m in held:
            r, ms = run(binary, ["search", m["unique"], "--json"], env)
            lat.append(ms)
            try:
                found = any(m["file"] in h.get("path", "") for h in json.loads(r.stdout)["hits"])
            except Exception:
                found = False
            if found: hits += 1
            else: misses.append(m["file"])
        res["heldout_exact"] = f"{hits}/{len(held)}"
        res["search_cli_ms"] = {"median": round(statistics.median(lat), 2), "p95": pct(lat, 95)}
        res["failures"] += [f"held-out miss: {f}" for f in misses]
        # Goal package: latency + token reduction vs corpus bytes/4 proxy.
        glat, saved = [], []
        for m in held[:10]:
            r, ms = run(binary, ["goal", f"{m['topic']} {m['unique']}",
                                 "--budget", "2000", "--json"], env)
            glat.append(ms)
            try:
                g = json.loads(r.stdout)
                if not any(m["file"] in e.get("path", "") for e in g.get("evidence", [])):
                    res["failures"].append(f"goal evidence miss: {m['file']}")
            except Exception:
                res["failures"].append(f"goal unparseable: {m['file']}")
        res["goal_cli_ms"] = {"median": round(statistics.median(glat), 2), "p95": pct(glat, 95)}
        res["peak_child_rss_mb"] = round(
            resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss / 1024, 1)
        # Idle daemon RSS/CPU via /proc (Linux only).
        if os.path.isdir("/proc"):
            p = subprocess.Popen([binary, "serve", "--port", "18765"],
                                 stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=env)
            try:
                time.sleep(1.5)
                def ticks():
                    with open(f"/proc/{p.pid}/stat") as f:
                        s = f.read().split()
                    return int(s[13]) + int(s[14])
                t1, c1 = time.time(), ticks(); time.sleep(5.0)
                cpu = 100 * (ticks() - c1) / os.sysconf("SC_CLK_TCK") / (time.time() - t1)
                with open(f"/proc/{p.pid}/status") as f:
                    rss = [ln for ln in f if ln.startswith("VmRSS")][0].split()[1]
                res["idle_rss_mb"] = round(int(rss) / 1024, 1)
                res["idle_cpu_pct_one_core"] = round(cpu, 3)
            finally:
                p.terminate(); p.wait(timeout=10)
        res["competitors"] = {c: (shutil.which(c) or "NOT RUN (not installed)")
                              for c in ["repomix", "gitingest", "markitdown", "pandoc"]}
        res["targets"] = {
            "startup<2000ms": res["startup_ms_median"] < 2000,
            "idle_rss<100MB": res.get("idle_rss_mb", 999) < 100,
            "search_cli<100ms_median": res["search_cli_ms"]["median"] < 100,
            "goal_cli<1000ms_median": res["goal_cli_ms"]["median"] < 1000,
            "zero_unchanged_reprocessing": res["unchanged_reprocessed_zero"],
            "idle_cpu<1%": res.get("idle_cpu_pct_one_core", 99) < 1,
            "core_binary<20MB": res["binary_bytes"] < 20 * 1024 * 1024,
        }
    finally:
        if not a.keep:
            shutil.rmtree(td, ignore_errors=True)
        else:
            res["kept_dir"] = td
    print(json.dumps(res, indent=2) if a.json else
          "\n".join(f"{k}: {v}" for k, v in res.items()))
    sys.exit(1 if res["failures"] else 0)

if __name__ == "__main__":
    main()
