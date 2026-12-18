//! Foldmark Studio 8.0 — one binary: CLI, local daemon + UI, MCP server.
//!
//! The living context layer under any AI. Everything runs on this machine;
//! the daemon binds 127.0.0.1 only and there is no account, cloud or
//! telemetry anywhere in this program.

use foldmark_core::json::Value;
use foldmark_core::{
    audit_append, audit_read, data_dir, git_context, now_secs, AuditEntry,
    GoalOptions, GoalResult, Index, SessionStore, VERSION,
};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const UI_HTML: &str = include_str!("../../../ui/index.html");

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(|s| s.as_str()).unwrap_or("help");
    match cmd {
        "index" => cli_index(&args),
        "goal" | "export" => cli_goal(&args),
        "search" => cli_search(&args),
        "status" => cli_status(),
        "serve" => serve(&args),
        "mcp" => mcp(),
        "bench" => cli_bench(&args),
        "eval" => cli_eval(&args),
        "audit" => cli_audit(&args),
        "sessions" => cli_sessions(),
        "version" | "--version" | "-V" => println!("foldmark {VERSION}"),
        "help" | "--help" | "-h" => print_help(),
        other => {
            eprintln!("Unknown command: {other}\n");
            print_help();
            std::process::exit(2);
        }
    }
}

fn print_help() {
    println!("Foldmark Studio {VERSION} — your files, ready for any AI, without leaving your computer.

USAGE
  foldmark index <folder-or-file>     Index (incremental; unchanged files are reused)
  foldmark goal \"<goal>\" [options]    Cited evidence package within a token budget
  foldmark search \"<query>\"           Ranked search with reasons
  foldmark status                     Index, sessions, audit and watcher state
  foldmark serve [--port 8765] [--root FOLDER]
                                      Local daemon + UI at http://127.0.0.1:8765
  foldmark mcp                        MCP server over stdio (for AI agents)
  foldmark bench <folder>             Honest speed numbers
  foldmark eval <folder> <queries>    Golden-question retrieval check
  foldmark audit [--limit N]          What context was given to which tool
  foldmark sessions                   Agent sessions and delta state
  foldmark version

GOAL OPTIONS
  --budget N        Token budget (default 8000, estimate-labelled)
  --model NAME      Recorded in the package (default: any)
  --session ID      Delta mode: only material not already sent in ID
  --new-session     Start a session and print its id
  --pin CHUNK_ID    Force-include a chunk (repeatable)
  --exclude CHUNK_ID  Force-exclude a chunk (repeatable)
  --out FILE        Write the package to FILE instead of stdout
  --json            Machine-readable result

Data lives in ~/.foldmark8 (override with FOLDMARK_HOME). A 7.0 index in
~/.foldmark7 (or 6.0 in ~/.foldmark6) is migrated read-only on first run;
older installs are untouched.
Per-folder privacy: put patterns in .foldmarkignore inside a folder and
matching files are never indexed.");
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone())
}
fn flag_all(args: &[String], name: &str) -> Vec<String> {
    args.windows(2).filter(|w| w[0] == name).map(|w| w[1].clone()).collect()
}
fn has_flag(args: &[String], name: &str) -> bool { args.iter().any(|a| a == name) }

fn cli_index(args: &[String]) {
    let Some(path) = args.get(1) else {
        eprintln!("Usage: foldmark index <folder-or-file>");
        std::process::exit(2);
    };
    let mut idx = Index::load();
    let stats = idx.index_path(Path::new(path));
    if let Err(e) = idx.save() { eprintln!("Warning: could not save index: {e}"); }
    println!(
        "Indexed {} new/changed, {} unchanged (reused), {} skipped, {} removed — {} documents, {} chunks, ~{} tokens in {} ms",
        stats.indexed, stats.unchanged, stats.skipped, stats.removed,
        stats.documents, stats.chunks, stats.tokens, stats.ms);
    if let Some((branch, subject)) = git_context(Path::new(path)) {
        println!("Project: git branch {branch}{}",
            if subject.is_empty() { String::new() } else { format!(" · last commit: {subject}") });
    }
}

fn run_goal(idx: &Index, goal: &str, budget: usize, model: &str,
            pinned: Vec<String>, excluded: Vec<String>,
            session_id: Option<String>, tool: &str) -> (GoalResult, Option<String>) {
    let mut store = SessionStore::load();
    let (already_sent, sid) = match &session_id {
        Some(id) => {
            let id = store.get_or_create(Some(id));
            let sent = store.sessions.get(&id)
                .map(|s| s.sent_hashes.clone()).unwrap_or_default();
            (sent, Some(id))
        }
        None => (Default::default(), None),
    };
    let result = idx.goal_with(goal, &GoalOptions {
        budget, model: model.to_string(), pinned, excluded,
        already_sent, session_id: sid.clone(),
    });
    if let Some(id) = &sid {
        if let Some(session) = store.sessions.get_mut(id) {
            for e in &result.evidence { session.sent_hashes.insert(e.content_hash.clone()); }
            session.goals.push(goal.to_string());
        }
        let _ = store.save();
    }
    audit_append(&AuditEntry {
        time_secs: now_secs(), tool: tool.to_string(), goal: goal.to_string(),
        budget: result.budget_tokens, used: result.used_tokens,
        chunks: result.evidence.len(), sha256: result.manifest_sha256.clone(),
        session_id: sid.clone().unwrap_or_default(),
    });
    (result, sid)
}

fn cli_goal(args: &[String]) {
    let Some(goal) = args.get(1) else {
        eprintln!("Usage: foldmark goal \"<goal>\" [--budget N] [--session ID|--new-session] [--out FILE] [--json]");
        std::process::exit(2);
    };
    let budget: usize = flag(args, "--budget").and_then(|v| v.parse().ok()).unwrap_or(8000);
    let model = flag(args, "--model").unwrap_or_else(|| "any".into());
    let session_id = if has_flag(args, "--new-session") {
        let mut store = SessionStore::load();
        let id = store.get_or_create(None);
        let _ = store.save();
        Some(id)
    } else {
        flag(args, "--session")
    };
    let idx = Index::load();
    let (result, sid) = run_goal(&idx, goal, budget, &model,
        flag_all(args, "--pin"), flag_all(args, "--exclude"), session_id, "cli");
    for w in &result.warnings { eprintln!("Note: {w}"); }
    if has_flag(args, "--json") {
        println!("{}", goal_json_value(&result).to_string_compact());
        return;
    }
    if let Some(out) = flag(args, "--out") {
        match std::fs::write(&out, &result.package_markdown) {
            Ok(()) => println!("Wrote {out} (~{} of {} tokens, {} chunks, sha256 {})",
                result.used_tokens, result.budget_tokens,
                result.evidence.len(), &result.manifest_sha256[..12]),
            Err(e) => { eprintln!("Could not write {out}: {e}"); std::process::exit(1); }
        }
    } else {
        print!("{}", result.package_markdown);
    }
    if let Some(id) = sid {
        eprintln!("Session: {id} ({} new chunks; reuse with --session {id} for deltas)",
            result.delta_chunks);
    }
}

fn cli_search(args: &[String]) {
    let Some(query) = args.get(1) else {
        eprintln!("Usage: foldmark search \"<query>\" [--limit N]");
        std::process::exit(2);
    };
    let limit: usize = flag(args, "--limit").and_then(|v| v.parse().ok()).unwrap_or(10);
    let idx = Index::load();
    let started = Instant::now();
    let hits = idx.search_hits_top(query, limit);
    let elapsed = started.elapsed();
    if hits.is_empty() {
        println!("No matches. Index a folder first: foldmark index <folder>");
        return;
    }
    for hit in hits.iter().take(limit) {
        let chunk = &idx.chunks[hit.chunk_index];
        let citation = idx.doc_of(chunk)
            .map(|d| foldmark_core::citation(d, chunk)).unwrap_or_default();
        let snippet: String = chunk.text.chars().take(180).collect::<String>()
            .replace('\n', " ");
        println!("{:6.2}  {}", hit.score, citation);
        println!("        {snippet}…");
        if !hit.why.is_empty() {
            println!("        why: {}", hit.why.join("; "));
        }
    }
    println!("\n{} hits shown in {:.3} ms", hits.len(), elapsed.as_secs_f64() * 1000.0);
}

fn cli_status() {
    let idx = Index::load();
    let store = SessionStore::load();
    let audit = audit_read(1000);
    println!("Foldmark {VERSION}");
    println!("Documents: {}   Chunks: {}   Indexed tokens: ~{}",
        idx.documents.len(), idx.chunks.len(), idx.total_tokens());
    println!("Roots: {}", if idx.roots.is_empty() { "(none yet)".into() } else { idx.roots.join(", ") });
    println!("Sessions: {}   Audit entries: {}", store.sessions.len(), audit.len());
    println!("Data: {}", data_dir().display());
}

fn cli_audit(args: &[String]) {
    let limit: usize = flag(args, "--limit").and_then(|v| v.parse().ok()).unwrap_or(20);
    let entries = audit_read(limit);
    if entries.is_empty() {
        println!("No packages handed out yet.");
        return;
    }
    for e in entries {
        println!("{}  {:<6}  ~{}/{} tokens  {} chunks  sha256 {}  {}{}",
            e.time_secs, e.tool, e.used, e.budget, e.chunks,
            &e.sha256[..12.min(e.sha256.len())], e.goal,
            if e.session_id.is_empty() { String::new() } else { format!("  [{}]", e.session_id) });
    }
}

fn cli_sessions() {
    let store = SessionStore::load();
    if store.sessions.is_empty() {
        println!("No sessions yet. Start one: foldmark goal \"...\" --new-session");
        return;
    }
    let mut sessions: Vec<_> = store.sessions.values().collect();
    sessions.sort_by_key(|s| s.created_secs);
    for s in sessions {
        println!("{}  created {}  {} chunks sent  {} goals",
            s.id, s.created_secs, s.sent_hashes.len(), s.goals.len());
    }
}

fn cli_bench(args: &[String]) {
    let Some(path) = args.get(1) else {
        eprintln!("Usage: foldmark bench <folder>");
        std::process::exit(2);
    };
    let root = Path::new(path);
    let mut idx = Index::new();
    let stats = idx.index_path(root);
    println!("Foldmark {VERSION} bench — {}", root.display());
    println!("Index (cold):      {} files, {} chunks, ~{} tokens in {} ms",
        stats.indexed, stats.chunks, stats.tokens, stats.ms);
    let again = idx.index_path(root);
    println!("Index (incremental): {} unchanged reused, {} reprocessed in {} ms",
        again.unchanged, again.indexed, again.ms);

    let queries = ["congestion control", "database normalization", "token budget",
                   "evidence citations", "privacy masking", "indexing performance"];
    let mut search_total = Duration::ZERO;
    let rounds = 200;
    for _ in 0..rounds {
        for q in queries {
            let t = Instant::now();
            let _ = idx.search_hits(q);
            search_total += t.elapsed();
        }
    }
    println!("Search:            {:.3} ms/query ({} queries)",
        search_total.as_secs_f64() * 1000.0 / (rounds * queries.len()) as f64,
        rounds * queries.len());

    let mut goal_total = Duration::ZERO;
    let goal_rounds = 50;
    for _ in 0..goal_rounds {
        let t = Instant::now();
        let _ = idx.goal("explain the main ideas with evidence", 8000, "bench", &[], &[]);
        goal_total += t.elapsed();
    }
    println!("Goal package:      {:.3} ms/package ({} packages, 8000-token budget)",
        goal_total.as_secs_f64() * 1000.0 / goal_rounds as f64, goal_rounds);

    // persistence round-trip in a temp home
    let tmp = std::env::temp_dir().join(format!("foldmark8-bench-{}", std::process::id()));
    std::env::set_var("FOLDMARK_HOME", &tmp);
    let t = Instant::now();
    let _ = idx.save();
    let save_ms = t.elapsed().as_secs_f64() * 1000.0;
    let t = Instant::now();
    let loaded = Index::load();
    let load_ms = t.elapsed().as_secs_f64() * 1000.0;
    std::env::remove_var("FOLDMARK_HOME");
    let index_bytes = std::fs::metadata(tmp.join("index.fm8")).map(|m| m.len()).unwrap_or(0);
    println!("Persist:           save {:.1} ms, load {:.1} ms ({} docs, index file {} KB)",
        save_ms, load_ms, loaded.documents.len(), index_bytes / 1024);
    if let Ok(exe) = std::env::current_exe() {
        if let Ok(meta) = std::fs::metadata(&exe) {
            println!("Binary:            {} KB", meta.len() / 1024);
        }
    }
}

/// Golden-question check: queries file with `query<TAB>expected substring`
/// per line. Reports how often the expected text is in the top-5 hits.
fn cli_eval(args: &[String]) {
    let (Some(folder), Some(queries_path)) = (args.get(1), args.get(2)) else {
        eprintln!("Usage: foldmark eval <folder> <queries.tsv>");
        std::process::exit(2);
    };
    let mut idx = Index::new();
    idx.index_path(Path::new(folder));
    let text = std::fs::read_to_string(queries_path).unwrap_or_default();
    let (mut total, mut passed) = (0usize, 0usize);
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') { continue; }
        let mut parts = line.splitn(2, '\t');
        let (Some(query), Some(expected)) = (parts.next(), parts.next()) else { continue };
        total += 1;
        let hits = idx.search_hits(query);
        let ok = hits.iter().take(5).any(|h| {
            idx.chunks[h.chunk_index].text.to_ascii_lowercase()
                .contains(&expected.trim().to_ascii_lowercase())
        });
        if ok { passed += 1; }
        println!("{}  {query}  ->  {expected}", if ok { "PASS" } else { "FAIL" });
    }
    println!("\n{passed}/{total} golden questions in top 5");
    if total > 0 && passed < total { std::process::exit(1); }
}

// ---------- JSON views shared by API + MCP ----------

fn status_json(idx: &Index, started: Instant, watcher: &WatcherState) -> Value {
    let store = SessionStore::load();
    Value::obj(vec![
        ("version", Value::s(VERSION)),
        ("documents", Value::n(idx.documents.len() as f64)),
        ("chunks", Value::n(idx.chunks.len() as f64)),
        ("tokens", Value::n(idx.total_tokens() as f64)),
        ("roots", Value::Arr(idx.roots.iter().cloned().map(Value::s).collect())),
        ("uptime_secs", Value::n(started.elapsed().as_secs() as f64)),
        ("sessions", Value::n(store.sessions.len() as f64)),
        ("audit_entries", Value::n(audit_read(10000).len() as f64)),
        ("watcher", Value::obj(vec![
            ("mode", Value::s(watcher.mode.clone())),
            ("last_scan_ms", Value::n(watcher.last_scan_ms as f64)),
            ("changed_files", Value::n(watcher.changed_files as f64)),
        ])),
    ])
}

fn documents_json(idx: &Index) -> Value {
    let docs: Vec<Value> = idx.documents.iter().map(|d| Value::obj(vec![
        ("id", Value::s(d.id.clone())),
        ("title", Value::s(d.title.clone())),
        ("path", Value::s(d.path.clone())),
        ("kind", Value::s(d.kind.clone())),
        ("chunks", Value::n(d.chunk_ids.len() as f64)),
        ("tokens", Value::n(d.tokens as f64)),
        ("modified_secs", Value::n(d.modified as f64)),
        ("pinned", Value::Bool(d.pinned)),
    ])).collect();
    Value::obj(vec![("documents", Value::Arr(docs))])
}

fn search_json(idx: &Index, query: &str, limit: usize) -> Value {
    let hits: Vec<Value> = idx.search_hits_top(query, limit).iter().map(|hit| {
        let chunk = &idx.chunks[hit.chunk_index];
        let doc = idx.doc_of(chunk);
        Value::obj(vec![
            ("score", Value::n((hit.score * 100.0).round() / 100.0)),
            ("citation", Value::s(doc.map(|d| foldmark_core::citation(d, chunk)).unwrap_or_default())),
            ("title", Value::s(doc.map(|d| d.title.clone()).unwrap_or_default())),
            ("path", Value::s(doc.map(|d| d.path.clone()).unwrap_or_default())),
            ("heading", Value::s(chunk.heading.clone())),
            ("line", Value::n(chunk.start_line as f64)),
            ("chunk_id", Value::s(chunk.id.clone())),
            ("snippet", Value::s(chunk.text.chars().take(280).collect::<String>())),
            ("why", Value::Arr(hit.why.iter().cloned().map(Value::s).collect())),
        ])
    }).collect();
    Value::obj(vec![("hits", Value::Arr(hits))])
}

fn goal_json_value(r: &GoalResult) -> Value {
    Value::obj(vec![
        ("package", Value::s(r.package_markdown.clone())),
        ("used", Value::n(r.used_tokens as f64)),
        ("budget", Value::n(r.budget_tokens as f64)),
        ("session_id", r.session_id.clone().map(Value::s).unwrap_or(Value::Null)),
        ("evidence", Value::Arr(r.evidence.iter().map(|e| Value::obj(vec![
            ("chunk_id", Value::s(e.chunk_id.clone())),
            ("citation", Value::s(e.citation.clone())),
            ("title", Value::s(e.title.clone())),
            ("path", Value::s(e.path.clone())),
            ("heading", Value::s(e.heading.clone())),
            ("score", Value::n(e.score)),
            ("tokens", Value::n(e.tokens as f64)),
            ("pinned", Value::Bool(e.pinned)),
            ("why", Value::Arr(e.why.iter().cloned().map(Value::s).collect())),
            ("text", Value::s(e.text.clone())),
        ])).collect())),
        ("omitted", Value::Arr(r.omitted.iter().map(|o| Value::obj(vec![
            ("chunk_id", Value::s(o.chunk_id.clone())),
            ("citation", Value::s(o.citation.clone())),
            ("title", Value::s(o.title.clone())),
            ("tokens", Value::n(o.tokens as f64)),
            ("score", Value::n(o.score)),
            ("reason", Value::s(o.reason.clone())),
        ])).collect())),
        ("warnings", Value::Arr(r.warnings.iter().cloned().map(Value::s).collect())),
        ("manifest", Value::obj(vec![
            ("sha256", Value::s(r.manifest_sha256.clone())),
            ("created_secs", Value::n(now_secs() as f64)),
            ("delta_chunks", Value::n(r.delta_chunks as f64)),
        ])),
    ])
}

fn audit_json(limit: usize) -> Value {
    Value::obj(vec![("entries", Value::Arr(audit_read(limit).iter().map(|e| Value::obj(vec![
        ("time_secs", Value::n(e.time_secs as f64)),
        ("tool", Value::s(e.tool.clone())),
        ("goal", Value::s(e.goal.clone())),
        ("budget", Value::n(e.budget as f64)),
        ("used", Value::n(e.used as f64)),
        ("chunks", Value::n(e.chunks as f64)),
        ("sha256", Value::s(e.sha256.clone())),
        ("session_id", Value::s(e.session_id.clone())),
    ])).collect()))])
}

// ---------- daemon: HTTP API + living watcher ----------

#[derive(Clone)]
struct WatcherState {
    mode: String,
    last_scan_ms: u128,
    changed_files: usize,
}

fn snapshot_roots(roots: &[String]) -> HashMap<String, (u64, u64)> {
    // path -> (size, modified_secs); metadata only, no file reads
    let mut out = HashMap::new();
    for root in roots {
        snapshot_path(Path::new(root), &mut out, 0);
    }
    out
}

fn snapshot_path(path: &Path, out: &mut HashMap<String, (u64, u64)>, depth: usize) {
    if depth > 24 { return; }
    if path.is_file() {
        if let Ok(m) = std::fs::metadata(path) {
            let modified = m.modified().ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs()).unwrap_or(0);
            out.insert(path.to_string_lossy().to_string(), (m.len(), modified));
        }
        return;
    }
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if name.starts_with('.') || ["node_modules", "target", "__pycache__"].contains(&name.as_str()) {
                    continue;
                }
                snapshot_path(&p, out, depth + 1);
            } else {
                snapshot_path(&p, out, depth + 1);
            }
        }
    }
}

use std::time::UNIX_EPOCH;

fn serve(args: &[String]) {
    let port: u16 = flag(args, "--port").and_then(|v| v.parse().ok()).unwrap_or(8765);
    let mut idx = Index::load();
    if let Some(root) = flag(args, "--root") {
        let stats = idx.index_path(Path::new(&root));
        println!("Indexed {root}: {} documents, {} chunks ({} ms)",
            stats.documents, stats.chunks, stats.ms);
        let _ = idx.save();
    }
    let shared = Arc::new(Mutex::new(idx));
    let watcher = Arc::new(Mutex::new(WatcherState {
        mode: "adaptive (500 ms metadata scan, incremental reindex)".into(),
        last_scan_ms: 0, changed_files: 0,
    }));
    let started = Instant::now();

    // Living watcher: cheap metadata scans; only changed roots reindex,
    // and reindexing itself reuses unchanged files. Typical change-to-
    // searchable latency is under a second, versus 6.0's 5 s full poll.
    {
        let shared = Arc::clone(&shared);
        let watcher = Arc::clone(&watcher);
        std::thread::spawn(move || {
            let mut snapshot: HashMap<String, (u64, u64)> = HashMap::new();
            let mut first = true;
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let roots = { shared.lock().unwrap().roots.clone() };
                if roots.is_empty() { continue; }
                let scan_started = Instant::now();
                let current = snapshot_roots(&roots);
                let scan_ms = scan_started.elapsed().as_millis();
                if first {
                    snapshot = current;
                    first = false;
                    if let Ok(mut w) = watcher.lock() { w.last_scan_ms = scan_ms; }
                    continue;
                }
                let changed: Vec<String> = current.iter()
                    .filter(|(p, v)| snapshot.get(*p) != Some(v))
                    .map(|(p, _)| p.clone())
                    .chain(snapshot.keys().filter(|p| !current.contains_key(*p)).cloned())
                    .collect();
                if let Ok(mut w) = watcher.lock() {
                    w.last_scan_ms = scan_ms;
                    w.changed_files = changed.len();
                }
                if !changed.is_empty() {
                    // debounce: let editors finish writing
                    std::thread::sleep(Duration::from_millis(350));
                    let mut idx = shared.lock().unwrap();
                    for root in &roots {
                        idx.index_path(Path::new(root));
                    }
                    let _ = idx.save();
                    drop(idx);
                    snapshot = snapshot_roots(&roots);
                } else {
                    snapshot = current;
                }
            }
        });
    }

    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Could not bind 127.0.0.1:{port}: {e}");
            std::process::exit(1);
        }
    };
    println!("Foldmark {VERSION} daemon at http://127.0.0.1:{port}  (local only, Ctrl+C to stop)");
    for stream in listener.incoming() {
        if let Ok(stream) = stream {
            let shared = Arc::clone(&shared);
            let watcher = Arc::clone(&watcher);
            std::thread::spawn(move || handle_http(stream, shared, watcher, started));
        }
    }
}

fn handle_http(mut stream: TcpStream, shared: Arc<Mutex<Index>>,
               watcher: Arc<Mutex<WatcherState>>, started: Instant) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() { return; }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() { return; }
        if line.trim().is_empty() { break; }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse().unwrap_or(0);
            }
        }
    }
    let mut body = vec![0u8; content_length.min(4 * 1024 * 1024)];
    if !body.is_empty() { let _ = reader.read_exact(&mut body); }
    let body_text = String::from_utf8_lossy(&body).to_string();

    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), parse_query(q)),
        None => (target.clone(), HashMap::new()),
    };

    let (status, content_type, payload) = route(
        &method, &path, &query, &body_text, &shared, &watcher, started);
    let response = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{}",
        if status == 200 { "OK" } else { "Error" }, payload.len(), payload);
    let _ = stream.write_all(response.as_bytes());
}

fn route(method: &str, path: &str, query: &HashMap<String, String>, body: &str,
         shared: &Arc<Mutex<Index>>, watcher: &Arc<Mutex<WatcherState>>,
         started: Instant) -> (u16, &'static str, String) {
    let json_ok = |v: Value| (200, "application/json", v.to_string_compact());
    match (method, path) {
        ("GET", "/") | ("GET", "/index.html") => {
            (200, "text/html; charset=utf-8", UI_HTML.to_string())
        }
        ("GET", "/api/status") => {
            let idx = shared.lock().unwrap();
            let w = watcher.lock().unwrap().clone();
            json_ok(status_json(&idx, started, &w))
        }
        ("GET", "/api/documents") => {
            let idx = shared.lock().unwrap();
            json_ok(documents_json(&idx))
        }
        ("GET", "/api/search") => {
            let q = query.get("q").cloned().unwrap_or_default();
            let limit: usize = query.get("limit").and_then(|v| v.parse().ok()).unwrap_or(12);
            let idx = shared.lock().unwrap();
            json_ok(search_json(&idx, &q, limit))
        }
        ("GET", "/api/audit") => {
            let limit: usize = query.get("limit").and_then(|v| v.parse().ok()).unwrap_or(50);
            json_ok(audit_json(limit))
        }
        ("GET", "/api/sessions") => {
            let store = SessionStore::load();
            let mut sessions: Vec<Value> = store.sessions.values().map(|s| Value::obj(vec![
                ("id", Value::s(s.id.clone())),
                ("created_secs", Value::n(s.created_secs as f64)),
                ("chunks_sent", Value::n(s.sent_hashes.len() as f64)),
                ("goals", Value::n(s.goals.len() as f64)),
            ])).collect();
            sessions.sort_by(|a, b| {
                a.get("created_secs").and_then(|v| v.as_f64()).unwrap_or(0.0)
                    .partial_cmp(&b.get("created_secs").and_then(|v| v.as_f64()).unwrap_or(0.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            json_ok(Value::obj(vec![("sessions", Value::Arr(sessions))]))
        }
        ("POST", "/api/index") => {
            let Ok(v) = foldmark_core::json::parse(body) else {
                return (400, "application/json", "{\"error\":\"bad json\"}".into());
            };
            let Some(path) = v.get("path").and_then(|x| x.as_str()) else {
                return (400, "application/json", "{\"error\":\"path required\"}".into());
            };
            let mut idx = shared.lock().unwrap();
            let stats = idx.index_path(Path::new(path));
            let _ = idx.save();
            json_ok(Value::obj(vec![
                ("indexed", Value::n(stats.indexed as f64)),
                ("skipped", Value::n(stats.skipped as f64)),
                ("unchanged", Value::n(stats.unchanged as f64)),
                ("removed", Value::n(stats.removed as f64)),
                ("documents", Value::n(stats.documents as f64)),
                ("chunks", Value::n(stats.chunks as f64)),
                ("tokens", Value::n(stats.tokens as f64)),
                ("ms", Value::n(stats.ms as f64)),
            ]))
        }
        ("POST", "/api/goal") | ("POST", "/api/export") => {
            let Ok(v) = foldmark_core::json::parse(body) else {
                return (400, "application/json", "{\"error\":\"bad json\"}".into());
            };
            let goal = v.get("goal").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let budget = v.get("budget").and_then(|x| x.as_f64()).unwrap_or(8000.0) as usize;
            let model = v.get("model").and_then(|x| x.as_str()).unwrap_or("any").to_string();
            let session_id = v.get("session_id").and_then(|x| x.as_str())
                .filter(|s| !s.is_empty()).map(|s| s.to_string());
            let idx = shared.lock().unwrap();
            let (result, _sid) = run_goal(&idx, &goal, budget, &model,
                v.str_list("pin"), v.str_list("exclude"), session_id, "api");
            if path == "/api/export" {
                json_ok(Value::obj(vec![
                    ("filename", Value::s("foldmark-package.md")),
                    ("package", Value::s(result.package_markdown.clone())),
                    ("used", Value::n(result.used_tokens as f64)),
                    ("budget", Value::n(result.budget_tokens as f64)),
                    ("manifest", Value::obj(vec![
                        ("sha256", Value::s(result.manifest_sha256.clone())),
                    ])),
                ]))
            } else {
                json_ok(goal_json_value(&result))
            }
        }
        _ => (404, "application/json", "{\"error\":\"not found\"}".into()),
    }
}

fn parse_query(q: &str) -> HashMap<String, String> {
    q.split('&').filter_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        Some((url_decode(k), url_decode(v)))
    }).collect()
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => { out.push(b' '); i += 1; }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b => { out.push(b); i += 1; }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

// ---------- MCP server (stdio JSON-RPC) ----------

fn mcp() {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut idx = Index::load();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() { continue; }
        let Ok(req) = foldmark_core::json::parse(&line) else { continue };
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or(Value::Null);
        let result = match method {
            "initialize" => Value::obj(vec![
                ("protocolVersion", Value::s("2024-11-05")),
                ("capabilities", Value::obj(vec![("tools", Value::obj(vec![]))])),
                ("serverInfo", Value::obj(vec![
                    ("name", Value::s("foldmark")),
                    ("version", Value::s(VERSION)),
                ])),
            ]),
            "ping" => Value::obj(vec![]),
            "tools/list" => Value::obj(vec![("tools", Value::Arr(vec![
                tool_def("foldmark_goal",
                    "Get a cited, token-budgeted evidence package for a goal from the user's local indexed files. Pass session_id to receive only material not already sent in that session (delta mode). Every package is audit-logged with a SHA-256 manifest.",
                    vec![("goal", "string", "What you need evidence for"),
                         ("budget", "number", "Token budget (default 8000)"),
                         ("model", "string", "Your model name, recorded in the package"),
                         ("session_id", "string", "Optional session id for delta packages")],
                    vec!["goal"]),
                tool_def("foldmark_search",
                    "Ranked search over the user's local index, with citations and reasons.",
                    vec![("query", "string", "Search query"),
                         ("limit", "number", "Max hits (default 10)")],
                    vec!["query"]),
                tool_def("foldmark_index",
                    "Index a local folder or file (incremental; unchanged files are reused).",
                    vec![("path", "string", "Absolute path to folder or file")],
                    vec!["path"]),
                tool_def("foldmark_status",
                    "Index size, watched roots, sessions and audit count.",
                    vec![], vec![]),
                tool_def("foldmark_audit",
                    "Recent audit entries: what context was given to which tool, with hashes.",
                    vec![("limit", "number", "Max entries (default 20)")], vec![]),
            ]))]),
            "tools/call" => {
                let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(Value::Null);
                match name {
                    "foldmark_goal" => {
                        let goal = args.get("goal").and_then(|v| v.as_str()).unwrap_or("");
                        let budget = args.get("budget").and_then(|v| v.as_f64()).unwrap_or(8000.0) as usize;
                        let model = args.get("model").and_then(|v| v.as_str()).unwrap_or("mcp-agent");
                        let session_id = args.get("session_id").and_then(|v| v.as_str())
                            .filter(|s| !s.is_empty()).map(|s| s.to_string());
                        let (result, sid) = run_goal(&idx, goal, budget, model,
                            args.str_list("pin"), args.str_list("exclude"), session_id, "mcp");
                        let mut text = result.package_markdown.clone();
                        text.push_str(&format!("\n<!-- foldmark: used ~{} of {} tokens, {} chunks ({} new), sha256 {}",
                            result.used_tokens, result.budget_tokens,
                            result.evidence.len(), result.delta_chunks, result.manifest_sha256));
                        if let Some(id) = sid { text.push_str(&format!(", session {id}")); }
                        text.push_str(" -->\n");
                        mcp_text(&text, false)
                    }
                    "foldmark_search" => {
                        let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
                        let limit = args.get("limit").and_then(|v| v.as_f64()).unwrap_or(10.0) as usize;
                        mcp_text(&search_json(&idx, query, limit).to_string_compact(), false)
                    }
                    "foldmark_index" => {
                        let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                        let stats = idx.index_path(Path::new(path));
                        let _ = idx.save();
                        mcp_text(&format!(
                            "Indexed {} new/changed, {} unchanged, {} skipped, {} removed. Now {} documents, {} chunks, ~{} tokens ({} ms).",
                            stats.indexed, stats.unchanged, stats.skipped, stats.removed,
                            stats.documents, stats.chunks, stats.tokens, stats.ms), false)
                    }
                    "foldmark_status" => {
                        let watcher = WatcherState {
                            mode: "mcp (no daemon watcher)".into(),
                            last_scan_ms: 0, changed_files: 0,
                        };
                        mcp_text(&status_json(&idx, Instant::now(), &watcher).to_string_compact(), false)
                    }
                    "foldmark_audit" => {
                        let limit = args.get("limit").and_then(|v| v.as_f64()).unwrap_or(20.0) as usize;
                        mcp_text(&audit_json(limit).to_string_compact(), false)
                    }
                    other => mcp_text(&format!("Unknown tool: {other}"), true),
                }
            }
            "notifications/initialized" => continue,
            _ => {
                let err = Value::obj(vec![
                    ("jsonrpc", Value::s("2.0")),
                    ("id", id),
                    ("error", Value::obj(vec![
                        ("code", Value::n(-32601.0)),
                        ("message", Value::s(format!("method not found: {method}"))),
                    ])),
                ]);
                let _ = writeln!(stdout, "{}", err.to_string_compact());
                let _ = stdout.flush();
                continue;
            }
        };
        let response = Value::obj(vec![
            ("jsonrpc", Value::s("2.0")),
            ("id", id),
            ("result", result),
        ]);
        let _ = writeln!(stdout, "{}", response.to_string_compact());
        let _ = stdout.flush();
    }
}

fn tool_def(name: &str, desc: &str, props: Vec<(&str, &str, &str)>, required: Vec<&str>) -> Value {
    Value::obj(vec![
        ("name", Value::s(name)),
        ("description", Value::s(desc)),
        ("inputSchema", Value::obj(vec![
            ("type", Value::s("object")),
            ("properties", Value::Obj(props.into_iter().map(|(k, ty, d)| {
                (k.to_string(), Value::obj(vec![
                    ("type", Value::s(ty)),
                    ("description", Value::s(d)),
                ]))
            }).collect())),
            ("required", Value::Arr(required.into_iter().map(Value::s).collect())),
        ])),
    ])
}

fn mcp_text(text: &str, is_error: bool) -> Value {
    Value::obj(vec![
        ("content", Value::Arr(vec![Value::obj(vec![
            ("type", Value::s("text")),
            ("text", Value::s(text.to_string())),
        ])])),
        ("isError", Value::Bool(is_error)),
    ])
}

// keep PathBuf referenced for future CLI paths without warnings
#[allow(dead_code)]
fn _unused(_: PathBuf) {}
