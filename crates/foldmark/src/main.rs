//! Foldmark Studio 6.0 — one binary, three faces:
//!   foldmark serve   daemon + human UI (http://127.0.0.1:8765)
//!   foldmark mcp     MCP server over stdio for AI agents
//!   foldmark goal|search|index|status   CLI
use foldmark_core::json::{parse, Value};
use foldmark_core::{now_secs, Index};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

const VERSION: &str = "6.0.0";
const UI_HTML: &str = include_str!("../../../ui/index.html");
const MCP_TOOLS: &[&str] = &["foldmark_goal", "foldmark_search", "foldmark_status", "foldmark_index"];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(|s| s.as_str()).unwrap_or("help");
    match cmd {
        "serve" => serve(&args[1..]),
        "mcp" => mcp(),
        "index" => cli_index(&args[1..]),
        "goal" | "export" => cli_goal(&args[1..], cmd == "export"),
        "search" => cli_search(&args[1..]),
        "status" => cli_status(),
        "bench" => cli_bench(&args[1..]),
        "version" | "--version" | "-V" => println!("foldmark {VERSION}"),
        _ => print_help(),
    }
}

fn print_help() {
    println!("Foldmark Studio {VERSION} — verifiable, offline, token-budgeted evidence for AI\n");
    println!("USAGE:");
    println!("  foldmark serve [--port 8765] [--root <folder>]   daemon + UI at http://127.0.0.1:8765");
    println!("  foldmark mcp                                     MCP server (stdio) for AI agents");
    println!("  foldmark index <folder-or-file>                  index sources");
    println!("  foldmark goal \"<goal>\" [--budget 8000] [--model claude-sonnet] [--out pkg.md]");
    println!("  foldmark search \"<query>\" [--limit 10]");
    println!("  foldmark status");
    println!("  foldmark bench <folder>                          honest performance numbers");
    println!("\nData dir: ~/.foldmark6 (override with FOLDMARK_HOME). Nothing leaves this machine.");
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone())
}

// ---------------- CLI ----------------

fn cli_index(args: &[String]) {
    let path = match args.first() {
        Some(p) => p.clone(),
        None => { eprintln!("usage: foldmark index <folder-or-file>"); std::process::exit(2); }
    };
    let mut idx = Index::load();
    let stats = idx.index_path(Path::new(&path));
    match idx.save() {
        Ok(_) => println!("Indexed {} files ({} skipped) — {} documents, {} chunks, ~{} tokens in {} ms",
            stats.indexed, stats.skipped, stats.documents, stats.chunks, stats.tokens, stats.ms),
        Err(e) => { eprintln!("save failed: {e}"); std::process::exit(1); }
    }
}

fn cli_goal(args: &[String], _export: bool) {
    let goal = match args.iter().find(|a| !a.starts_with("--")) {
        Some(g) => g.clone(),
        None => { eprintln!("usage: foldmark goal \"<goal>\" [--budget 8000]"); std::process::exit(2); }
    };
    let budget: usize = flag(args, "--budget").and_then(|v| v.parse().ok()).unwrap_or(8000);
    let model = flag(args, "--model").unwrap_or_else(|| "claude-sonnet".into());
    let idx = Index::load();
    let r = idx.goal(&goal, budget, &model, &[], &[]);
    for w in &r.warnings { eprintln!("warning: {w}"); }
    eprintln!("[foldmark] {} evidence chunks, {} omitted, ~{} of {} tokens",
        r.evidence.len(), r.omitted.len(), r.used_tokens, r.budget_tokens);
    if let Some(out) = flag(args, "--out") {
        std::fs::write(&out, &r.package_markdown).expect("write package");
        println!("Wrote {out}");
    } else {
        println!("{}", r.package_markdown);
    }
}

fn cli_search(args: &[String]) {
    let query = match args.iter().find(|a| !a.starts_with("--")) {
        Some(q) => q.clone(),
        None => { eprintln!("usage: foldmark search \"<query>\""); std::process::exit(2); }
    };
    let limit: usize = flag(args, "--limit").and_then(|v| v.parse().ok()).unwrap_or(10);
    let idx = Index::load();
    let started = Instant::now();
    let hits = idx.search_scored(&query);
    for (ci, score) in hits.iter().take(limit) {
        let chunk = &idx.chunks[*ci];
        let doc = idx.doc_of(chunk);
        let title = doc.map(|d| d.title.as_str()).unwrap_or("?");
        let snippet: String = chunk.text.chars().take(160).collect::<String>()
            .replace('\n', " ");
        println!("{:.2}  [{}] {}\n      {}", score, title, chunk.heading, snippet);
    }
    eprintln!("[foldmark] {} hits in {:.2} ms", hits.len(), started.elapsed().as_secs_f64() * 1000.0);
}

fn cli_status() {
    let idx = Index::load();
    println!("Foldmark {VERSION}");
    println!("documents: {}", idx.documents.len());
    println!("chunks:    {}", idx.chunks.len());
    println!("tokens:    ~{}", idx.total_tokens());
    println!("roots:     {}", idx.roots.join(", "));
}

fn cli_bench(args: &[String]) {
    let path = args.first().cloned().unwrap_or_else(|| ".".into());
    let mut idx = Index::new();
    let stats = idx.index_path(Path::new(&path));
    println!("index: {} files, {} docs, {} chunks, ~{} tokens in {} ms",
        stats.indexed, stats.documents, stats.chunks, stats.tokens, stats.ms);
    let queries = ["token budget evidence", "congestion control", "database normalization",
                   "the system design", "error handling"];
    for q in queries {
        let t = Instant::now();
        let mut hits = 0;
        for _ in 0..20 { hits = idx.search_scored(q).len(); }
        println!("search {q:?}: {hits} hits, {:.3} ms/query",
            t.elapsed().as_secs_f64() * 1000.0 / 20.0);
    }
    let t = Instant::now();
    let r = idx.goal("explain the main concepts with evidence", 8000, "claude-sonnet", &[], &[]);
    println!("goal: {} evidence, ~{} tokens, {:.2} ms",
        r.evidence.len(), r.used_tokens, t.elapsed().as_secs_f64() * 1000.0);
    if let Ok(meta) = std::fs::metadata(std::env::current_exe().unwrap_or_default()) {
        println!("binary: {} bytes", meta.len());
    }
}

// ---------------- shared JSON views ----------------

fn status_json(idx: &Index, started: Instant) -> Value {
    Value::obj(vec![
        ("version", Value::s(VERSION)),
        ("documents", Value::n(idx.documents.len() as f64)),
        ("chunks", Value::n(idx.chunks.len() as f64)),
        ("tokens_indexed", Value::n(idx.total_tokens() as f64)),
        ("roots", Value::Arr(idx.roots.iter().cloned().map(Value::s).collect())),
        ("mcp", Value::obj(vec![
            ("running", Value::Bool(true)),
            ("tools", Value::Arr(MCP_TOOLS.iter().map(|t| Value::s(*t)).collect())),
        ])),
        ("uptime_secs", Value::n(started.elapsed().as_secs() as f64)),
    ])
}

fn documents_json(idx: &Index) -> Value {
    Value::Arr(idx.documents.iter().map(|d| Value::obj(vec![
        ("id", Value::s(d.id.clone())),
        ("path", Value::s(d.path.clone())),
        ("title", Value::s(d.title.clone())),
        ("kind", Value::s(d.kind.clone())),
        ("bytes", Value::n(d.bytes as f64)),
        ("chunks", Value::n(d.chunk_ids.len() as f64)),
        ("tokens", Value::n(d.tokens as f64)),
        ("modified", Value::n(d.modified as f64)),
    ])).collect())
}

fn goal_json(idx: &Index, body: &Value) -> Value {
    let goal = body.get("goal").and_then(|v| v.as_str()).unwrap_or("");
    let budget = body.get("budget_tokens").and_then(|v| v.as_f64()).unwrap_or(8000.0) as usize;
    let model = body.get("model").and_then(|v| v.as_str()).unwrap_or("claude-sonnet");
    let pinned = body.str_list("pinned");
    let excluded = body.str_list("excluded");
    let r = idx.goal(goal, budget, model, &pinned, &excluded);
    Value::obj(vec![
        ("goal", Value::s(r.goal)),
        ("budget_tokens", Value::n(r.budget_tokens as f64)),
        ("used_tokens", Value::n(r.used_tokens as f64)),
        ("model", Value::s(r.model)),
        ("evidence", Value::Arr(r.evidence.iter().map(|e| Value::obj(vec![
            ("chunk_id", Value::s(e.chunk_id.clone())),
            ("doc_id", Value::s(e.doc_id.clone())),
            ("title", Value::s(e.title.clone())),
            ("path", Value::s(e.path.clone())),
            ("citation", Value::s(e.citation.clone())),
            ("heading", Value::s(e.heading.clone())),
            ("text", Value::s(e.text.clone())),
            ("tokens", Value::n(e.tokens as f64)),
            ("score", Value::n(e.score)),
            ("pinned", Value::Bool(e.pinned)),
        ])).collect())),
        ("omitted", Value::Arr(r.omitted.iter().map(|o| Value::obj(vec![
            ("chunk_id", Value::s(o.chunk_id.clone())),
            ("title", Value::s(o.title.clone())),
            ("citation", Value::s(o.citation.clone())),
            ("tokens", Value::n(o.tokens as f64)),
            ("score", Value::n(o.score)),
            ("reason", Value::s(o.reason.clone())),
        ])).collect())),
        ("package_markdown", Value::s(r.package_markdown)),
        ("warnings", Value::Arr(r.warnings.into_iter().map(Value::s).collect())),
    ])
}

fn search_json(idx: &Index, query: &str, limit: usize) -> Value {
    let hits = idx.search_scored(query);
    let max = hits.first().map(|(_, s)| *s).unwrap_or(1.0).max(0.0001);
    Value::Arr(hits.iter().take(limit).map(|(ci, score)| {
        let chunk = &idx.chunks[*ci];
        let doc = idx.doc_of(chunk);
        let snippet: String = chunk.text.chars().take(280).collect();
        Value::obj(vec![
            ("chunk_id", Value::s(chunk.id.clone())),
            ("title", Value::s(doc.map(|d| d.title.clone()).unwrap_or_default())),
            ("path", Value::s(doc.map(|d| d.path.clone()).unwrap_or_default())),
            ("citation", Value::s(doc.map(|d| foldmark_core::citation(d, chunk)).unwrap_or_default())),
            ("snippet", Value::s(snippet)),
            ("tokens", Value::n(chunk.tokens as f64)),
            ("score", Value::n((score / max * 100.0).round() / 100.0)),
        ])
    }).collect())
}

// ---------------- daemon / HTTP ----------------

fn serve(args: &[String]) {
    let port: u16 = flag(args, "--port").and_then(|v| v.parse().ok()).unwrap_or(8765);
    let mut idx = Index::load();
    if let Some(root) = flag(args, "--root") {
        let stats = idx.index_path(Path::new(&root));
        println!("[foldmark] indexed {} files from {root} ({} docs, {} chunks)",
            stats.indexed, stats.documents, stats.chunks);
        let _ = idx.save();
    }
    let shared = Arc::new(Mutex::new(idx));
    let started = Instant::now();

    // folder watcher: poll roots every 5s, reindex on mtime change
    {
        let shared = Arc::clone(&shared);
        std::thread::spawn(move || {
            let mut snapshot: Vec<(String, u64)> = Vec::new();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(5));
                let roots = { shared.lock().unwrap().roots.clone() };
                let mut current: Vec<(String, u64)> = Vec::new();
                for root in &roots { collect_mtimes(Path::new(root), &mut current); }
                current.sort();
                if !snapshot.is_empty() && current != snapshot {
                    let mut guard = shared.lock().unwrap();
                    for root in &roots { guard.index_path(Path::new(root)); }
                    let _ = guard.save();
                    println!("[foldmark] sources changed — reindexed ({} docs, {} chunks)",
                        guard.documents.len(), guard.chunks.len());
                }
                snapshot = current;
            }
        });
    }

    let listener = TcpListener::bind(("127.0.0.1", port))
        .unwrap_or_else(|e| { eprintln!("cannot bind 127.0.0.1:{port}: {e}"); std::process::exit(1); });
    println!("[foldmark] daemon on http://127.0.0.1:{port}  (UI + API, Ctrl+C to stop)");
    println!("[foldmark] MCP for agents: run `foldmark mcp` (stdio)");
    for stream in listener.incoming() {
        if let Ok(stream) = stream {
            let shared = Arc::clone(&shared);
            std::thread::spawn(move || handle_http(stream, shared, started));
        }
    }
}

fn collect_mtimes(path: &Path, out: &mut Vec<(String, u64)>) {
    if path.is_file() {
        if let Ok(m) = std::fs::metadata(path) {
            let t = m.modified().ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs()).unwrap_or(0);
            out.push((path.to_string_lossy().to_string(), t));
        }
        return;
    }
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if name.starts_with('.') || name == "node_modules" || name == "target" { continue; }
                collect_mtimes(&p, out);
            } else {
                collect_mtimes(&p, out);
            }
        }
    }
}

fn handle_http(mut stream: TcpStream, shared: Arc<Mutex<Index>>, started: Instant) {
    let mut reader = BufReader::new(match stream.try_clone() { Ok(s) => s, Err(_) => return });
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() { return; }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 { return; }
    let method = parts[0].to_string();
    let raw_path = parts[1].to_string();
    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() { return; }
        if line == "\r\n" || line == "\n" || line.is_empty() { break; }
        let lower = line.to_ascii_lowercase();
        if let Some(v) = lower.strip_prefix("content-length:") {
            content_length = v.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0u8; content_length.min(4 * 1024 * 1024)];
    if !body.is_empty() { let _ = reader.read_exact(&mut body); }
    let body_text = String::from_utf8_lossy(&body).to_string();

    let (path, query) = match raw_path.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (raw_path.clone(), String::new()),
    };
    let params = parse_query(&query);

    let (status, content_type, payload): (u16, &str, String) = match (method.as_str(), path.as_str()) {
        ("GET", "/") | ("GET", "/index.html") => (200, "text/html; charset=utf-8", UI_HTML.to_string()),
        ("GET", "/api/status") => {
            let idx = shared.lock().unwrap();
            (200, "application/json", status_json(&idx, started).to_string_compact())
        }
        ("GET", "/api/documents") => {
            let idx = shared.lock().unwrap();
            (200, "application/json", documents_json(&idx).to_string_compact())
        }
        ("GET", "/api/search") => {
            let q = params.get("q").cloned().unwrap_or_default();
            let limit: usize = params.get("limit").and_then(|v| v.parse().ok()).unwrap_or(20);
            let idx = shared.lock().unwrap();
            (200, "application/json", search_json(&idx, &q, limit).to_string_compact())
        }
        ("POST", "/api/index") => {
            let body = parse(&body_text).unwrap_or(Value::Null);
            let path = body.get("path").and_then(|v| v.as_str()).unwrap_or("").to_string();
            if path.is_empty() || !Path::new(&path).exists() {
                (400, "application/json", Value::obj(vec![
                    ("error", Value::s(format!("path not found: {path}")))]).to_string_compact())
            } else {
                let mut idx = shared.lock().unwrap();
                let stats = idx.index_path(Path::new(&path));
                let _ = idx.save();
                (200, "application/json", Value::obj(vec![
                    ("indexed", Value::n(stats.indexed as f64)),
                    ("skipped", Value::n(stats.skipped as f64)),
                    ("documents", Value::n(stats.documents as f64)),
                    ("chunks", Value::n(stats.chunks as f64)),
                    ("tokens", Value::n(stats.tokens as f64)),
                    ("ms", Value::n(stats.ms as f64)),
                ]).to_string_compact())
            }
        }
        ("POST", "/api/goal") => {
            let body = parse(&body_text).unwrap_or(Value::Null);
            let idx = shared.lock().unwrap();
            (200, "application/json", goal_json(&idx, &body).to_string_compact())
        }
        ("POST", "/api/export") => {
            let body = parse(&body_text).unwrap_or(Value::Null);
            let idx = shared.lock().unwrap();
            let goal = body.get("goal").and_then(|v| v.as_str()).unwrap_or("");
            let budget = body.get("budget_tokens").and_then(|v| v.as_f64()).unwrap_or(8000.0) as usize;
            let model = body.get("model").and_then(|v| v.as_str()).unwrap_or("claude-sonnet");
            let r = idx.goal(goal, budget, model, &body.str_list("pinned"), &body.str_list("excluded"));
            let slug: String = goal.chars().filter(|c| c.is_alphanumeric() || *c == ' ')
                .take(40).collect::<String>().trim().replace(' ', "-").to_ascii_lowercase();
            (200, "application/json", Value::obj(vec![
                ("filename", Value::s(format!("foldmark-{}.md",
                    if slug.is_empty() { "package".into() } else { slug }))),
                ("markdown", Value::s(r.package_markdown)),
            ]).to_string_compact())
        }
        _ => (404, "application/json",
              Value::obj(vec![("error", Value::s("not found"))]).to_string_compact()),
    };

    let response = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{}",
        if status == 200 { "OK" } else if status == 400 { "Bad Request" } else { "Not Found" },
        payload.len(), payload);
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn parse_query(q: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(url_decode(k), url_decode(v));
        }
    }
    map
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => { out.push(b' '); i += 1; }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                if let Ok(v) = u8::from_str_radix(hex, 16) { out.push(v); i += 3; }
                else { out.push(bytes[i]); i += 1; }
            }
            b => { out.push(b); i += 1; }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

// ---------------- MCP server (stdio JSON-RPC) ----------------

fn mcp() {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut idx = Index::load();
    let started = Instant::now();
    for line in stdin.lock().lines() {
        let line = match line { Ok(l) => l, Err(_) => break };
        if line.trim().is_empty() { continue; }
        let req = match parse(&line) { Ok(v) => v, Err(_) => continue };
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let params = req.get("params").cloned().unwrap_or(Value::Null);
        if method.starts_with("notifications/") { continue; }
        let result: Result<Value, (i64, String)> = match method.as_str() {
            "initialize" => Ok(Value::obj(vec![
                ("protocolVersion", Value::s(
                    params.get("protocolVersion").and_then(|v| v.as_str())
                        .unwrap_or("2024-11-05"))),
                ("capabilities", Value::obj(vec![
                    ("tools", Value::obj(vec![])),
                ])),
                ("serverInfo", Value::obj(vec![
                    ("name", Value::s("foldmark")),
                    ("version", Value::s(VERSION)),
                ])),
                ("instructions", Value::s(
                    "Foldmark gives you verifiable, token-budgeted evidence from the user's \
                     local documents. Call foldmark_goal with a goal and token budget to get \
                     a cited evidence package; foldmark_search for raw hits; \
                     foldmark_status to see what is indexed; foldmark_index to add a folder.")),
            ])),
            "ping" => Ok(Value::obj(vec![])),
            "tools/list" => Ok(Value::obj(vec![("tools", Value::Arr(vec![
                tool_def("foldmark_goal",
                    "Get a cited, token-budgeted evidence package for a goal from the user's local documents. Includes omitted-material review.",
                    vec![("goal", "string", "What you need evidence for"),
                         ("budget_tokens", "number", "Token budget, e.g. 8000"),
                         ("model", "string", "Target model name (optional)")],
                    vec!["goal"]),
                tool_def("foldmark_search",
                    "Search indexed documents, ranked BM25 hits with citations.",
                    vec![("query", "string", "Search query"),
                         ("limit", "number", "Max hits (optional)")],
                    vec!["query"]),
                tool_def("foldmark_status",
                    "What is indexed: documents, chunks, tokens, roots.",
                    vec![], vec![]),
                tool_def("foldmark_index",
                    "Index a local folder or file so it becomes searchable evidence.",
                    vec![("path", "string", "Absolute folder or file path")],
                    vec!["path"]),
            ]))])),
            "tools/call" => {
                let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(Value::Null);
                match name {
                    "foldmark_goal" => {
                        let goal = args.get("goal").and_then(|v| v.as_str()).unwrap_or("");
                        let budget = args.get("budget_tokens").and_then(|v| v.as_f64())
                            .unwrap_or(8000.0) as usize;
                        let model = args.get("model").and_then(|v| v.as_str())
                            .unwrap_or("agent");
                        let r = idx.goal(goal, budget, model, &[], &[]);
                        let mut text = r.package_markdown.clone();
                        text.push_str(&format!(
                            "\n[foldmark: {} evidence chunks, {} omitted, ~{} of {} tokens]",
                            r.evidence.len(), r.omitted.len(), r.used_tokens, r.budget_tokens));
                        Ok(mcp_text(&text, false))
                    }
                    "foldmark_search" => {
                        let q = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
                        let limit = args.get("limit").and_then(|v| v.as_f64())
                            .unwrap_or(10.0) as usize;
                        Ok(mcp_text(&search_json(&idx, q, limit).to_string_compact(), false))
                    }
                    "foldmark_status" => Ok(mcp_text(
                        &status_json(&idx, started).to_string_compact(), false)),
                    "foldmark_index" => {
                        let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                        if path.is_empty() || !Path::new(path).exists() {
                            Ok(mcp_text(&format!("path not found: {path}"), true))
                        } else {
                            let stats = idx.index_path(Path::new(path));
                            let _ = idx.save();
                            Ok(mcp_text(&format!(
                                "Indexed {} files ({} skipped): {} documents, {} chunks, ~{} tokens in {} ms",
                                stats.indexed, stats.skipped, stats.documents,
                                stats.chunks, stats.tokens, stats.ms), false))
                        }
                    }
                    _ => Err((-32602, format!("unknown tool: {name}"))),
                }
            }
            _ => Err((-32601, format!("method not found: {method}"))),
        };
        let response = match result {
            Ok(r) => Value::obj(vec![
                ("jsonrpc", Value::s("2.0")), ("id", id), ("result", r)]),
            Err((code, message)) => Value::obj(vec![
                ("jsonrpc", Value::s("2.0")), ("id", id),
                ("error", Value::obj(vec![
                    ("code", Value::n(code as f64)),
                    ("message", Value::s(message)),
                ]))]),
        };
        let _ = writeln!(stdout, "{}", response.to_string_compact());
        let _ = stdout.flush();
    }
    let _ = now_secs();
}

fn tool_def(name: &str, desc: &str, props: Vec<(&str, &str, &str)>, required: Vec<&str>) -> Value {
    let properties: Vec<(String, Value)> = props.into_iter().map(|(n, t, d)| {
        (n.to_string(), Value::obj(vec![
            ("type", Value::s(t)), ("description", Value::s(d))]))
    }).collect();
    let mut prop_map = std::collections::BTreeMap::new();
    for (k, v) in properties { prop_map.insert(k, v); }
    Value::obj(vec![
        ("name", Value::s(name)),
        ("description", Value::s(desc)),
        ("inputSchema", Value::obj(vec![
            ("type", Value::s("object")),
            ("properties", Value::Obj(prop_map)),
            ("required", Value::Arr(required.into_iter().map(Value::s).collect())),
        ])),
    ])
}

fn mcp_text(text: &str, is_error: bool) -> Value {
    Value::obj(vec![
        ("content", Value::Arr(vec![Value::obj(vec![
            ("type", Value::s("text")),
            ("text", Value::s(text)),
        ])])),
        ("isError", Value::Bool(is_error)),
    ])
}
