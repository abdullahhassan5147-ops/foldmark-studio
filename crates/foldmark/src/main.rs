//! Foldmark Studio — one binary: CLI, local daemon + UI, MCP server.
//!
//! Three modes: Convert (faithful extraction), Optimize (no-question
//! token optimisation with measured preservation), Goal (cited
//! evidence package with Proof Mode receipt + confidence).
//!
//! The living context layer under any AI. Everything runs on this machine;
//! the daemon binds 127.0.0.1 only AND validates Host/Origin (loopback
//! binding alone is not a security boundary: any website can POST to
//! 127.0.0.1, and DNS rebinding can read responses). Cross-origin and
//! non-loopback-Host requests are refused. There is no account, cloud
//! or telemetry anywhere in this program.

use foldmark_core::extract::mask_secrets;
use foldmark_core::json::Value;
use foldmark_core::tokens::ModelProfile;
use foldmark_core::{
    audit_append, audit_count, audit_read, data_dir, doctor, embed, eval, git_context, media, modes,
    now_secs, support, tokens, vault, AuditEntry, GoalOptions, GoalResult, Index,
    IndexOptions, IndexStats, SessionStore, VERSION,
};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// Staged by build.rs from the workspace-root ui/index.html (canonical)
// or the packaged crates/foldmark/ui/index.html copy (crates.io build).
const UI_HTML: &str = include_str!(concat!(env!("OUT_DIR"), "/index.html"));

/// Cooperative cancellation for daemon index/goal work. POST
/// /api/cancel sets both; each operation clears its flag at start.
/// The cancel endpoint does not take the index mutex, so it works
/// while an index/goal holds it.
static INDEX_CANCEL: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static GOAL_CANCEL: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
fn cancel_flag(flag: &'static std::sync::atomic::AtomicBool)
    -> std::sync::Arc<std::sync::atomic::AtomicBool> {
    // GoalOptions/IndexOptions take an Arc; bridge by mirroring the
    // static into a fresh Arc at operation start and having
    // /api/cancel set the statics that a watcher thread mirrors.
    // Simpler: operations pass this Arc and /api/cancel sets every
    // registered Arc.
    let arc = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
        flag.load(std::sync::atomic::Ordering::Relaxed)));
    if let Ok(mut reg) = CANCEL_REGISTRY.lock() {
        reg.retain(|a| std::sync::Arc::strong_count(a) > 1);
        reg.push(std::sync::Arc::clone(&arc));
    }
    arc
}
static CANCEL_REGISTRY: Mutex<Vec<std::sync::Arc<std::sync::atomic::AtomicBool>>> =
    Mutex::new(Vec::new());
fn request_cancel() {
    INDEX_CANCEL.store(true, std::sync::atomic::Ordering::Relaxed);
    GOAL_CANCEL.store(true, std::sync::atomic::Ordering::Relaxed);
    if let Ok(reg) = CANCEL_REGISTRY.lock() {
        for a in reg.iter() {
            a.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

fn main() {
    // Piping into `head` must not panic with Broken pipe (zero crates,
    // so reset SIGPIPE to default via libc signal directly). Threads
    // writing to subprocess/socket pipes block SIGPIPE locally so
    // EPIPE is an error there, not a process kill (C6).
    #[cfg(unix)]
    unsafe {
        extern "C" { fn signal(signum: i32, handler: usize) -> usize; }
        signal(13, 0);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(|s| s.as_str()).unwrap_or("help");
    match cmd {
        "index" => cli_index(&args),
        "goal" | "export" => cli_goal(&args),
        "search" => cli_search(&args),
        "status" => cli_status(&args),
        "serve" => serve(&args),
        "mcp" => mcp(),
        "bench" => cli_bench(&args),
        "eval" => cli_eval(&args),
        "pack" => cli_pack(&args),
        "doctor" => cli_doctor(&args),
        "convert" => cli_convert(&args),
        "optimize" | "optimise" => cli_optimize(&args),
        "tokens" => cli_tokens(&args),
        "audit" => cli_audit(&args),
        "vault" => cli_vault(&args),
        "support" => cli_support(&args),
        "image" => cli_image(&args),
        "sessions" => cli_sessions(&args),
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

THREE MODES
  foldmark convert <file> [--out FILE] [--json]
                                      Faithful extraction to Markdown (tables/code/math preserved)
  foldmark optimize <file> [--budget N] [--model-profile P] [--out FILE] [--json]
                                      No-question optimisation: representation selection,
                                      dedup/boilerplate removal, measured preservation %
  foldmark goal \"<goal>\" [options]    Cited evidence package within a token budget,
                                      with Proof Mode receipt + confidence

COMMANDS
  foldmark index <folder-or-file> [--json]
                                      Index (incremental; unchanged files are reused)
  foldmark search \"<query>\" [--limit N] [--json]
                                      Ranked search with reasons + goal-term coverage
  foldmark status [--json]            Index, sessions, audit, engine and pack state
  foldmark doctor [--json]            Health checks (index integrity, masking, migration)
  foldmark pack status|list [--json]  Smart-pack registry + honest runtime status
  foldmark pack install <file.fmpack> Install a pack (MiniLM or multilingual, pinned-hash verified)
  foldmark pack test                  Embed sample sentences and show cosines
  foldmark tokens <file|-> [--model-profile P] [--json]
                                      Token count (exact BPE for GPT profiles)
  foldmark serve [--port 8765] [--root FOLDER]
                                      Local daemon + UI at http://127.0.0.1:8765
  foldmark mcp                        MCP server over stdio (for AI agents)
  foldmark bench <folder> [--json]    Honest speed numbers
  foldmark eval [--json]              Built-in deterministic 302-question eval
  foldmark eval <folder> <queries>    Golden-question retrieval check (TSV)
  foldmark audit [--limit N] [--json] What context was given to which tool
  foldmark sessions [--json]          Agent sessions and delta state
  foldmark vault export <file> [--name N] [--role viewer|editor|admin]
                     [--expires-days N] [--passphrase-env VAR]
                                      Export index as a shared vault bundle
                                      (encrypted with passphrase, else signed-only)
  foldmark vault inspect <file> [--json]
                                      Manifest, role, expiry, injection labels
  foldmark vault import <file> [--passphrase-env VAR]
                                      Verify + merge a vault into the index
  foldmark support add \"<message>\" [--kind bug] [--platform P]
                                      Queue a complaint locally (redacted first)
  foldmark support list|export [--out FILE]|done <id>
                                      Local private support queue (nothing sent)
  foldmark image <file> [--model-profile P] [--json] [--write-resized FILE]
                                      Vision-token estimates per model + resize plan
  foldmark version

GOAL / OPTIMIZE OPTIONS
  --budget N          Token budget (default 8000; hard bound incl. safety margin)
  --model NAME        Recorded in the package (default: any)
  --model-profile P   gpt-o200k | gpt-cl100k | claude | gemini | llama | generic
                      (GPT profiles count exactly via embedded BPE tables;
                       others are calibrated estimators with a safety margin)
  --session ID        Delta mode: only material not already sent in ID
  --new-session       Start a session and print its id
  --pin CHUNK_ID      Force-include a chunk (repeatable)
  --exclude CHUNK_ID  Force-exclude a chunk (repeatable)
  --out FILE          Write output to FILE instead of stdout
  --json              Machine-readable result (receipt + confidence included)

EXIT CODES
  0 ok · 1 error / unhealthy doctor / eval failures · 2 usage error
  3 index missing or empty (goal/search) · 4 budget impossible
  5 pack missing / not installable in this build · 6 permission error

Data lives in ~/.foldmark9 (override with FOLDMARK_HOME). An 8.0 index in
~/.foldmark8 (7.0 in ~/.foldmark7, 6.0 in ~/.foldmark6) is migrated
read-only on first run; older installs are untouched.
Per-folder privacy: put patterns in .foldmarkignore or .foldmark9ignore
inside a folder and matching files are never indexed.
Packs (10.0): a real BERT runtime is bundled for two optional packs —
MiniLM English (23.3 MB) and multilingual Urdu+English L12 (42.5 MB,
vocab-pruned) — verified against pinned hashes on install. Without a
pack, core BM25 + concept retrieval runs and receipts label the engine
honestly.");
}

/// Save the index only when something actually changed. Rewriting
/// + fsyncing the whole index file on every incremental no-op (and
/// formerly on every search/goal) was the dominant per-CLI wall
/// cost on large indexes: internal incremental work is tens of ms,
/// the resave was seconds. A migration/recovery/new index
/// (`loaded_from != "FM9"`) is always persisted as FM9.
fn index_needs_save(idx: &Index, stats: &IndexStats, embeddings_changed: bool) -> bool {
    stats.changed || embeddings_changed || idx.loaded_from != "FM9"
}

/// Returns Some(error) when saving was needed and failed (C4):
/// callers must surface it in their result and exit/status, never
/// report clean success for state that was not persisted.
fn save_index_if_needed(idx: &mut Index, stats: &IndexStats,
                        embeddings_changed: bool) -> Option<String> {
    if index_needs_save(idx, stats, embeddings_changed) {
        match idx.save() {
            // The on-disk form is FM9 now; a long-lived daemon must
            // not re-save on every later no-op index just because
            // it originally loaded a migration source.
            Ok(_) => { idx.loaded_from = "FM9".into(); None }
            Err(e) => {
                eprintln!("ERROR: could not save index: {e}");
                Some(format!(
                    "save_failed: index could not be saved ({e}); \
                     indexed state is NOT persisted (incomplete)"))
            }
        }
    } else { None }
}

/// Exit code for `foldmark goal`: 3 when the index is empty (same
/// as search, in both text and --json modes — previously goal
/// --json on an empty index exited 0), else 4 when the package
/// could not meet its budget, else 0. Empty takes precedence: no
/// package was produced from evidence at all.
fn goal_exit_code(index_empty: bool, over_budget: bool) -> i32 {
    if index_empty { 3 } else if over_budget { 4 } else { 0 }
}

fn flag(args: &[String], name: &str) -> Option<String> {
    for (i, a) in args.iter().enumerate() {
        if a == name {
            return args.get(i + 1).cloned();
        }
        if let Some(v) = a.strip_prefix(name).and_then(|r| r.strip_prefix('=')) {
            return Some(v.to_string());
        }
    }
    None
}
fn flag_all(args: &[String], name: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (i, a) in args.iter().enumerate() {
        if a == name {
            if let Some(v) = args.get(i + 1) { out.push(v.clone()); }
        } else if let Some(v) = a.strip_prefix(name)
            .and_then(|r| r.strip_prefix('=')) {
            out.push(v.to_string());
        }
    }
    out
}

/// Strict numeric flag (wave2): `--budget abc|-5|10.5|huge`,
/// `--budget=abc` and bare `--budget` silently dropped the hard
/// bound and exited 0. Invalid is now a loud usage error rc=2,
/// never a silent default. `default: None` = flag optional.
fn usize_flag(args: &[String], name: &str, default: Option<usize>) -> Option<usize> {
    let mut found: Option<Option<String>> = None;
    for (i, a) in args.iter().enumerate() {
        if a == name {
            // value missing if next token absent or another flag;
            // "-5" is a (invalid) value, not a flag
            found = Some(match args.get(i + 1) {
                Some(v) if !v.starts_with("--") => Some(v.clone()),
                _ => None,
            });
        } else if let Some(v) = a.strip_prefix(name)
            .and_then(|r| r.strip_prefix('=')) {
            found = Some(Some(v.to_string()));
        }
    }
    match found {
        None => default,
        Some(None) => {
            eprintln!("Usage error: {name} requires a non-negative integer value");
            std::process::exit(2);
        }
        Some(Some(v)) => match v.parse::<usize>() {
            Ok(n) => Some(n),
            Err(_) => {
                eprintln!("Usage error: invalid {name} value {v:?}: \
                           must be a non-negative integer");
                std::process::exit(2);
            }
        },
    }
}
/// Warnings JSON with secrets masked at emission: a warning can
/// carry an entry/filename (zip partial-loss names), and JSON is
/// an AI surface. Masking is fixed-point, so re-masking is safe.
fn warnings_json(warnings: &[String]) -> Value {
    Value::Arr(warnings.iter().map(|w| Value::s(mask_secrets(w))).collect())
}
fn completeness_json(c: &foldmark_core::loss::Completeness) -> Value {
    c.to_json()
}

fn has_flag(args: &[String], name: &str) -> bool { args.iter().any(|a| a == name) }

/// Fail loudly on BOTH channels: human message on stderr, and —
/// when --json was requested — a JSON error object on stdout, so
/// machine consumers never get empty stdout + exit 1 (corrupt
/// pdf/docx convert did exactly that; index already did this).
fn exit_with_error(args: &[String], message: &str, code: i32) -> ! {
    if has_flag(args, "--json") {
        println!("{}", Value::obj(vec![
            ("error", Value::s(message.to_string())),
        ]).to_string_compact());
    }
    eprintln!("{message}");
    std::process::exit(code);
}

fn cli_index(args: &[String]) {
    let Some(path) = args.get(1) else {
        eprintln!("Usage: foldmark index <folder-or-file>");
        std::process::exit(2);
    };
    if !Path::new(path).exists() {
        if has_flag(args, "--json") {
            println!("{}", Value::obj(vec![
                ("error", Value::s(format!("path does not exist: {}", mask_secrets(path)))),
                ("indexed", Value::n(0.0)), ("documents", Value::n(0.0)),
                ("chunks", Value::n(0.0)),
            ]).to_string_compact());
        }
        eprintln!("Index failed: path does not exist: {}", mask_secrets(path));
        std::process::exit(1);
    }
    let mut idx = Index::load();
    let stats = idx.index_path(Path::new(path));
    if let Some(e) = &stats.error {
        eprintln!("Index failed: {e}");
        std::process::exit(1);
    }
    let embeddings_changed = ensure_embeddings(&mut idx);
    let save_error = save_index_if_needed(&mut idx, &stats, embeddings_changed);
    let mut stats = stats;
    if let Some(e) = &save_error { stats.warnings.push(e.clone()); }
    if has_flag(args, "--json") {
        println!("{}", Value::obj(vec![
            ("indexed", Value::n(stats.indexed as f64)),
            ("unchanged", Value::n(stats.unchanged as f64)),
            ("skipped", Value::n(stats.skipped as f64)),
            ("removed", Value::n(stats.removed as f64)),
            ("documents", Value::n(stats.documents as f64)),
            ("chunks", Value::n(stats.chunks as f64)),
            ("tokens", Value::n(stats.tokens as f64)),
            ("ms", Value::n(stats.ms as f64)),
            ("ocr_missing", Value::n(stats.ocr_missing as f64)),
            ("warnings", warnings_json(&stats.warnings)),
            ("warnings_overflow", Value::n(stats.warnings_overflow as f64)),
            ("completeness", completeness_json(&stats.completeness())),
            ("save_error", save_error.clone().map(Value::s)
                .unwrap_or(Value::Null)),
            ("loaded_from", Value::s(idx.loaded_from.clone())),
        ]).to_string_compact());
        if save_error.is_some() { std::process::exit(6); }
        return;
    }
    println!(
        "Indexed {} new/changed, {} unchanged (reused), {} skipped, {} removed — {} documents, {} chunks, ~{} tokens in {} ms",
        stats.indexed, stats.unchanged, stats.skipped, stats.removed,
        stats.documents, stats.chunks, stats.tokens, stats.ms);
    for w in &stats.warnings { eprintln!("Warning: {}", mask_secrets(w)); }
    eprintln!("{}", stats.completeness().status_line());
    if save_error.is_some() { std::process::exit(6); }
    if let Some((branch, subject)) = git_context(Path::new(path)) {
        println!("Project: git branch {branch}{}",
            if subject.is_empty() { String::new() } else { format!(" · last commit: {subject}") });
    }
}


// ---------- smart pack (MiniLM, 9.1) ----------

fn pack_file_path() -> PathBuf {
    if let Ok(p) = std::env::var("FOLDMARK_PACK") {
        return PathBuf::from(p);
    }
    // Active pack recorded at install time; multilingual preferred
    // when both are installed and no active file exists.
    let dir = data_dir().join("packs");
    if let Ok(active) = std::fs::read_to_string(dir.join("active.txt")) {
        // Only known pack filenames: a planted active.txt must not
        // traverse to an arbitrary path.
        match active.trim() {
            "foldmark-minilm-l6-v2.fmpack" => return dir.join("foldmark-minilm-l6-v2.fmpack"),
            "foldmark-multilingual-l12.fmpack" => return dir.join("foldmark-multilingual-l12.fmpack"),
            _ => {}
        }
    }
    let ml = dir.join("foldmark-multilingual-l12.fmpack");
    if ml.exists() { return ml; }
    dir.join("foldmark-minilm-l6-v2.fmpack")
}

fn known_pack(bytes_len: u64, sha: &str) -> Option<(&'static str, &'static str)> {
    // (model_id, installed filename)
    if bytes_len == embed::bert::MINILM_PACK_BYTES && sha == embed::bert::MINILM_PACK_SHA256 {
        Some((embed::bert::MINILM_MODEL_ID, "foldmark-minilm-l6-v2.fmpack"))
    } else if bytes_len == embed::bert::ML_PACK_BYTES && sha == embed::bert::ML_PACK_SHA256 {
        Some((embed::bert::ML_MODEL_ID, "foldmark-multilingual-l12.fmpack"))
    } else {
        None
    }
}

fn load_pack() -> Option<&'static embed::bert::BertPack> {
    static PACK: std::sync::OnceLock<Option<embed::bert::BertPack>> =
        std::sync::OnceLock::new();
    PACK.get_or_init(|| {
        let path = pack_file_path();
        let bytes = std::fs::read(&path).ok()?;
        // BertPack::load verifies the FULL pack SHA-256 against the
        // compiled pins on every load; a same-size tampered pack is
        // refused, not merely size-checked.
        if bytes.len() as u64 != embed::bert::MINILM_PACK_BYTES
            && bytes.len() as u64 != embed::bert::ML_PACK_BYTES
        {
            eprintln!("Warning: pack at {} has wrong size; ignoring it. Reinstall with `foldmark pack install`.", path.display());
            return None;
        }
        match embed::bert::BertPack::load(&bytes) {
            Ok(pack) => Some(pack),
            Err(e) => {
                eprintln!("Warning: smart pack failed to load ({e}); core retrieval only.");
                None
            }
        }
    }).as_ref()
}

fn pack_installed() -> bool { load_pack().is_some() }

/// Chunk ids present in the embedding store, as a set. The store's
/// own `get` is a linear scan, so checking coverage chunk-by-chunk
/// with it was O(chunks x entries) string compares — quadratic on
/// exactly the large indexes that can least afford it.
fn embedding_ids(idx: &Index) -> std::collections::HashSet<&str> {
    idx.embeddings.as_ref()
        .map(|s| s.entries.iter().map(|(id, _)| id.as_str()).collect())
        .unwrap_or_default()
}

/// True when the store already carries a vector for every chunk
/// under `model_id` (when given). Pure check, no pack load.
fn embeddings_cover(idx: &Index, model_id: Option<&str>) -> bool {
    let Some(store) = &idx.embeddings else { return false };
    if let Some(model) = model_id {
        if store.model_id != model { return false; }
    }
    if store.entries.len() < idx.chunks.len() { return false; }
    let ids = embedding_ids(idx);
    idx.chunks.iter().all(|c| ids.contains(c.id.as_str()))
}

/// Model id implied by the installed pack's filename, without
/// loading (reading + SHA-verifying + parsing) the pack itself.
/// None for an explicit FOLDMARK_PACK path we cannot classify.
fn installed_pack_model() -> Option<&'static str> {
    match pack_file_path().file_name().and_then(|n| n.to_str()) {
        Some("foldmark-minilm-l6-v2.fmpack") => Some(embed::bert::MINILM_MODEL_ID),
        Some("foldmark-multilingual-l12.fmpack") => Some(embed::bert::ML_MODEL_ID),
        _ => None,
    }
}

/// Embed chunks that lack dense vectors (only when the pack is
/// installed). Bounded so a huge corpus cannot hang indexing; the
/// bound is reported, never silent. Returns true if the store changed.
/// Called from index/vault-import paths only: search and goal are
/// read-only and must never embed or resave (dense vectors are
/// built at index time, as `pack install` already tells the user).
fn ensure_embeddings(idx: &mut Index) -> bool {
    // Fast paths that must not load the 23-42 MB pack (read + full
    // SHA-256 verify + parse) just to confirm nothing is missing:
    // no pack file installed, or the store already covers every
    // chunk under the installed pack's model.
    if !pack_file_path().exists() { return false; }
    if let Some(model) = installed_pack_model() {
        if embeddings_cover(idx, Some(model)) { return false; }
    }
    let Some(pack) = load_pack() else { return false };
    if embeddings_cover(idx, Some(&pack.model_id)) { return false; }
    let mut store = idx.embeddings.take().unwrap_or_else(||
        embed::EmbeddingStore::new(&pack.model_id, pack.dim()));
    if store.model_id != pack.model_id || store.dim != pack.dim() {
        store = embed::EmbeddingStore::new(&pack.model_id, pack.dim());
    }
    let have: std::collections::HashSet<&str> = store.entries.iter()
        .map(|(id, _)| id.as_str()).collect();
    let todo: Vec<(String, String)> = idx.chunks.iter()
        .filter(|c| !have.contains(c.id.as_str()))
        .take(5000)
        .map(|c| (c.id.clone(), c.text.chars().take(2000).collect()))
        .collect();
    if todo.len() == 5000 {
        eprintln!("Note: smart-pack embedding capped at 5000 new chunks this run; re-run index to continue.");
    }
    // Embed in parallel across cores; the pack is read-only.
    let threads = std::thread::available_parallelism()
        .map(|n| n.get()).unwrap_or(1).min(4); // cap: low-end CPU/RAM, same as indexing
    let mut changed = false;
    if !todo.is_empty() {
        let per = todo.len().div_ceil(threads);
        let results: Vec<Vec<(String, Vec<f32>)>> = std::thread::scope(|scope| {
            let handles: Vec<_> = todo.chunks(per).map(|batch| {
                scope.spawn(move || {
                    batch.iter()
                        .filter_map(|(id, text)| pack.embed(text).ok().map(|v| (id.clone(), v)))
                        .collect::<Vec<_>>()
                })
            }).collect();
            handles.into_iter().map(|h| h.join().unwrap_or_default()).collect()
        });
        for batch in results {
            for (id, v) in batch {
                if store.upsert(&id, &v).is_ok() { changed = true; }
            }
        }
    }
    idx.embeddings = Some(store);
    changed
}

fn dense_query_for(idx: &Index, text: &str) -> Option<Vec<f32>> {
    let store = idx.embeddings.as_ref()?;
    if store.is_empty() { return None; }
    let pack = load_pack()?;
    // Vectors from a different model are not comparable; never mix.
    if store.model_id != pack.model_id { return None; }
    pack.embed(text).ok()
}

fn run_goal(idx: &Index, goal: &str, budget: usize, model: &str,
            pinned: Vec<String>, excluded: Vec<String>,
            session_id: Option<String>, tool: &str) -> (GoalResult, Option<String>) {
    run_goal_profile(idx, goal, budget, model, pinned, excluded, session_id, tool, None)
}

#[allow(clippy::too_many_arguments)]
fn run_goal_profile(idx: &Index, goal: &str, budget: usize, model: &str,
            pinned: Vec<String>, excluded: Vec<String>,
            session_id: Option<String>, tool: &str,
            profile: Option<ModelProfile>) -> (GoalResult, Option<String>) {
    run_goal_profile_intent(idx, goal, budget, model, pinned, excluded,
                            session_id, tool, profile, None)
}

#[allow(clippy::too_many_arguments)]
fn run_goal_profile_intent(idx: &Index, goal: &str, budget: usize, model: &str,
            pinned: Vec<String>, excluded: Vec<String>,
            session_id: Option<String>, tool: &str,
            profile: Option<ModelProfile>,
            intent_override: Option<String>) -> (GoalResult, Option<String>) {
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
        already_sent, session_id: sid.clone(), dense_query: dense_query_for(idx, goal),
        model_profile: profile,
        low_memory: std::env::var_os("FOLDMARK_LOW_MEMORY").is_some(),
        cancel: Some(cancel_flag(&GOAL_CANCEL)),
        intent_override,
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
    let budget: usize = usize_flag(args, "--budget", Some(8000)).unwrap();
    let model = flag(args, "--model").unwrap_or_else(|| "any".into());
    let session_id = if has_flag(args, "--new-session") {
        let mut store = SessionStore::load();
        let id = store.get_or_create(None);
        let _ = store.save();
        Some(id)
    } else {
        flag(args, "--session")
    };
    let profile = flag(args, "--model-profile").map(|p| {
        ModelProfile::parse(&p).unwrap_or_else(|| {
            eprintln!("Unknown --model-profile {p} (gpt-o200k|gpt-cl100k|claude|gemini|llama|generic)");
            std::process::exit(2);
        })
    });
    // Read-only: goal never embeds or resaves the index (that made
    // every CLI goal pay a full index rewrite + fsync, and could
    // embed up to 5000 chunks inline). Dense vectors are built by
    // `foldmark index`; a stale/absent store simply means core
    // retrieval, labelled honestly in the receipt.
    let idx = Index::load();
    let index_empty = idx.chunks.is_empty();
    if index_empty {
        eprintln!("Index is empty. Index a folder first: foldmark index <folder>");
        if !has_flag(args, "--json") { std::process::exit(3); }
        // --json still prints the (empty) result below, then exits
        // 3 like search does — empty-index rc must not depend on
        // output format.
    }
    let (result, sid) = run_goal_profile(&idx, goal, budget, &model,
        flag_all(args, "--pin"), flag_all(args, "--exclude"), session_id, "cli", profile);
    let over_budget = result.receipt.tokens_upper_bound > result.budget_tokens;
    if over_budget {
        eprintln!("Warning: budget {} could not be met (upper bound {}); package overhead alone exceeds it.",
            result.budget_tokens, result.receipt.tokens_upper_bound);
    }
    for w in &result.warnings { eprintln!("Note: {w}"); }
    eprintln!("Confidence: {} ({:.0}% of goal terms matched) · receipt: ~{} tokens ({} profile{}), naive dump ~{}, saved {:.1}%",
        result.confidence_label, result.confidence * 100.0,
        result.receipt.tokens_used, result.receipt.model_profile,
        if result.receipt.token_exact { ", exact" } else { ", estimate" },
        result.receipt.naive_dump_tokens, result.receipt.saved_pct);
    if let Some(out) = flag(args, "--out") {
        // --out must write the file even with --json (json goes to
        // stdout); silently writing nothing was a Latitude repro.
        if let Err(e) = std::fs::write(&out, &result.package_markdown) {
            eprintln!("Could not write {out}: {e}"); std::process::exit(1);
        }
        eprintln!("Wrote {out}");
    }
    if has_flag(args, "--json") {
        println!("{}", goal_json_value(&result).to_string_compact());
    } else if let Some(out) = flag(args, "--out") {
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
    // Documented exits: 3 index empty, 4 budget impossible. Output
    // is still printed above, but neither is ever exit 0.
    let code = goal_exit_code(index_empty, over_budget);
    if code != 0 {
        std::process::exit(code);
    }
}

fn cli_search(args: &[String]) {
    let Some(query) = args.get(1) else {
        eprintln!("Usage: foldmark search \"<query>\" [--limit N]");
        std::process::exit(2);
    };
    let limit: usize = usize_flag(args, "--limit", Some(10)).unwrap();
    // Read-only, like goal: search never embeds or resaves.
    let idx = Index::load();
    let started = Instant::now();
    let dq = dense_query_for(&idx, query);
    let hits = idx.search_hits_dense(query, limit, dq.as_deref());
    let elapsed = started.elapsed();
    if has_flag(args, "--json") {
        // Reuse the hits just computed: search_json used to re-run
        // the whole search (and re-embed the dense query) itself.
        println!("{}", search_json(&idx, &hits).to_string_compact());
        if idx.load_error.is_some() { std::process::exit(1); }
        if idx.chunks.is_empty() { std::process::exit(3); }
        return;
    }
    if let Some(e) = &idx.load_error {
        eprintln!("ERROR: corrupt index: {e}; search results are INCOMPLETE");
        std::process::exit(1);
    }
    if hits.is_empty() {
        println!("No matches. Index a folder first: foldmark index <folder>");
        if idx.chunks.is_empty() { std::process::exit(3); }
        return;
    }
    for hit in hits.iter().take(limit) {
        let chunk = &idx.chunks[hit.chunk_index];
        let citation = idx.doc_of(chunk)
            .map(|d| foldmark_core::citation(d, chunk)).unwrap_or_default();
        let snippet: String = chunk.text.chars().take(180).collect::<String>()
            .replace('\n', " ");
        println!("{:6.2}  (coverage {:.0}%)  {}", hit.score, hit.coverage * 100.0, citation);
        println!("        {snippet}…");
        if !hit.why.is_empty() {
            println!("        why: {}", hit.why.join("; "));
        }
    }
    println!("\n{} hits shown in {:.3} ms", hits.len(), elapsed.as_secs_f64() * 1000.0);
}

fn cli_status(args: &[String]) {
    let idx = Index::load();
    if has_flag(args, "--json") {
        let watcher = WatcherState { mode: "cli".into(), last_scan_ms: 0, changed_files: 0, cached_status: None, last_error: None };
        println!("{}", status_json(&idx, Instant::now(), &watcher).to_string_compact());
        if idx.load_error.is_some() { std::process::exit(1); }
        return;
    }
    let store = SessionStore::load();
    let audit = audit_read(1000);
    println!("Foldmark {VERSION}");
    println!("Documents: {}   Chunks: {}   Indexed tokens: ~{}",
        idx.documents.len(), idx.chunks.len(), idx.total_tokens());
    println!("Roots: {}", if idx.roots.is_empty() { "(none yet)".into() } else { idx.roots.iter().map(|r| mask_secrets(r)).collect::<Vec<_>>().join(", ") });
    println!("Sessions: {}   Audit entries: {}", store.sessions.len(), audit.len());
    println!("Data: {} (loaded from {})", data_dir().display(),
        if idx.loaded_from.is_empty() { "new" } else { &idx.loaded_from });
    println!("Engine: {}", idx.engine_label(pack_installed()));
    let pack = embed::pack_status();
    println!("Smart pack: runtime bundled {}, download performed {}, installed {}",
        pack.runtime_bundled, pack.download_performed, if pack_installed() { 1 } else { 0 });
    if let Some(e) = &idx.load_error {
        eprintln!("ERROR: corrupt index: {e}");
        std::process::exit(1);
    }
}

fn cli_audit(args: &[String]) {
    let limit: usize = usize_flag(args, "--limit", Some(20)).unwrap();
    if has_flag(args, "--json") {
        println!("{}", audit_json(limit).to_string_compact());
        return;
    }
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

fn cli_sessions(args: &[String]) {
    let store = SessionStore::load();
    if has_flag(args, "--json") {
        let sessions: Vec<Value> = store.sessions.values().map(|s| Value::obj(vec![
            ("id", Value::s(s.id.clone())),
            ("created_secs", Value::n(s.created_secs as f64)),
            ("chunks_sent", Value::n(s.sent_hashes.len() as f64)),
            ("goals", Value::n(s.goals.len() as f64)),
        ])).collect();
        println!("{}", Value::obj(vec![("sessions", Value::Arr(sessions))]).to_string_compact());
        return;
    }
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
    let Some(path) = args.get(1).filter(|a| !a.starts_with("--")) else {
        exit_with_error(args, "Usage: foldmark bench <folder> [--json]", 2);
    };
    let root = Path::new(path);
    if !root.exists() {
        exit_with_error(args, &format!("Bench failed: path does not exist: {}", mask_secrets(path)), 1);
    }
    let json = has_flag(args, "--json");
    let mut idx = Index::new();
    let stats = idx.index_path(root);
    if let Some(e) = &stats.error {
        exit_with_error(args, &format!("Bench failed: {e}"), 1);
    }
    let again = idx.index_path(root);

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
    let search_ms = search_total.as_secs_f64() * 1000.0
        / (rounds * queries.len()) as f64;

    let mut goal_total = Duration::ZERO;
    let goal_rounds = 50;
    for _ in 0..goal_rounds {
        let t = Instant::now();
        let _ = idx.goal("explain the main ideas with evidence", 8000, "bench", &[], &[]);
        goal_total += t.elapsed();
    }
    let goal_ms = goal_total.as_secs_f64() * 1000.0 / goal_rounds as f64;

    // persistence round-trip in a temp home
    let tmp = std::env::temp_dir().join(format!("foldmark9-bench-{}", std::process::id()));
    std::env::set_var("FOLDMARK_HOME", &tmp);
    let t = Instant::now();
    let _ = idx.save();
    let save_ms = t.elapsed().as_secs_f64() * 1000.0;
    let t = Instant::now();
    let loaded = Index::load();
    let load_ms = t.elapsed().as_secs_f64() * 1000.0;
    std::env::remove_var("FOLDMARK_HOME");
    let index_bytes = std::fs::metadata(tmp.join("index.fm9")).map(|m| m.len()).unwrap_or(0);
    // 10.0: token-table + pack load latency (cold-ish: first count
    // in this process loads exactly one BPE table, lazily).
    let mut token_rows: Vec<(&str, usize, f64)> = Vec::new();
    for (label, profile) in [("gpt-o200k", ModelProfile::GptO200k),
                             ("gpt-cl100k", ModelProfile::GptCl100k)] {
        let t = Instant::now();
        let n = tokens::count_tokens("Foldmark bench token counting sample text.", profile);
        token_rows.push((label, n.tokens, t.elapsed().as_secs_f64() * 1000.0));
    }
    let t = Instant::now();
    let pack_row = load_pack().map(|pack| {
        (pack.model_id.clone(), pack.layers,
         t.elapsed().as_secs_f64() * 1000.0)
    });
    let binary_bytes = std::env::current_exe().ok()
        .and_then(|exe| std::fs::metadata(&exe).ok())
        .map(|meta| meta.len());

    if json {
        // Real JSON, one object on stdout, nothing else: bench
        // --json used to print the human report verbatim.
        println!("{}", Value::obj(vec![
            ("version", Value::s(VERSION)),
            ("root", Value::s(root.display().to_string())),
            ("index_cold", Value::obj(vec![
                ("files", Value::n(stats.indexed as f64)),
                ("chunks", Value::n(stats.chunks as f64)),
                ("tokens", Value::n(stats.tokens as f64)),
                ("ms", Value::n(stats.ms as f64)),
            ])),
            ("index_incremental", Value::obj(vec![
                ("unchanged", Value::n(again.unchanged as f64)),
                ("reprocessed", Value::n(again.indexed as f64)),
                ("ms", Value::n(again.ms as f64)),
            ])),
            ("search", Value::obj(vec![
                ("ms_per_query", Value::n(search_ms)),
                ("queries", Value::n((rounds * queries.len()) as f64)),
            ])),
            ("goal", Value::obj(vec![
                ("ms_per_package", Value::n(goal_ms)),
                ("packages", Value::n(goal_rounds as f64)),
                ("budget_tokens", Value::n(8000.0)),
            ])),
            ("persist", Value::obj(vec![
                ("save_ms", Value::n(save_ms)),
                ("load_ms", Value::n(load_ms)),
                ("documents", Value::n(loaded.documents.len() as f64)),
                ("index_bytes", Value::n(index_bytes as f64)),
            ])),
            ("tokens", Value::Arr(token_rows.iter().map(|(label, n, ms)| {
                Value::obj(vec![
                    ("profile", Value::s(*label)),
                    ("tokens", Value::n(*n as f64)),
                    ("first_count_ms", Value::n(*ms)),
                ])
            }).collect())),
            ("pack", match &pack_row {
                Some((model_id, layers, ms)) => Value::obj(vec![
                    ("installed", Value::Bool(true)),
                    ("model_id", Value::s(model_id.clone())),
                    ("layers", Value::n(*layers as f64)),
                    ("load_ms", Value::n(*ms)),
                ]),
                None => Value::obj(vec![("installed", Value::Bool(false))]),
            }),
            ("binary_bytes", binary_bytes
                .map(|b| Value::n(b as f64)).unwrap_or(Value::Null)),
        ]).to_string_compact());
        return;
    }
    println!("Foldmark {VERSION} bench — {}", root.display());
    println!("Index (cold):      {} files, {} chunks, ~{} tokens in {} ms",
        stats.indexed, stats.chunks, stats.tokens, stats.ms);
    println!("Index (incremental): {} unchanged reused, {} reprocessed in {} ms",
        again.unchanged, again.indexed, again.ms);
    println!("Search:            {:.3} ms/query ({} queries)",
        search_ms, rounds * queries.len());
    println!("Goal package:      {:.3} ms/package ({} packages, 8000-token budget)",
        goal_ms, goal_rounds);
    println!("Persist:           save {:.1} ms, load {:.1} ms ({} docs, index file {} KB)",
        save_ms, load_ms, loaded.documents.len(), index_bytes / 1024);
    for (label, n, ms) in &token_rows {
        println!("Tokens {label}:    {} tokens, first count {:.1} ms (includes lazy BPE table load if cold)",
            n, ms);
    }
    match &pack_row {
        Some((model_id, layers, ms)) => println!(
            "Pack:              {} ({} layers) load+check {:.1} ms",
            model_id, layers, ms),
        None => println!("Pack:              none installed (core retrieval)"),
    }
    if let Some(bytes) = binary_bytes {
        println!("Binary:            {} KB", bytes / 1024);
    }
}

/// Golden-question check: queries file with `query<TAB>expected substring`
/// per line. Reports how often the expected text is in the top-5 hits.
fn cli_eval(args: &[String]) {
    if args.get(1).map(|a| a.starts_with("--")).unwrap_or(true) {
        // Built-in deterministic 302-question eval (generated corpus;
        // see EVAL.md for what this does and does not prove).
        let report = eval::run_eval();
        if has_flag(args, "--json") {
            println!("{}", eval_json(&report).to_string_compact());
        } else {
            println!("Foldmark {VERSION} built-in eval: {} questions, corpus {} documents / {} chunks (generated, deterministic)",
                report.total, report.corpus_documents, report.corpus_chunks);
            for (cat, score) in &report.per_category {
                println!("  {cat:<14} {}/{}", score.passed, score.total);
            }
            println!("  TOTAL          {}/{}", report.passed, report.total);
            for b in &report.budgets {
                println!("  budget {:>5}: answered {}/{} · citations verified {:.1}% · median saved {:.1}%",
                    b.budget, b.answered, b.questions,
                    b.citation_verified_pct, b.median_saved_pct);
            }
            if !report.failures.is_empty() {
                println!("Failures ({}):", report.failures.len());
                for f in &report.failures { println!("  FAIL {f}"); }
            }
        }
        if report.passed < report.total { std::process::exit(1); }
        return;
    }
    let (Some(folder), Some(queries_path)) = (args.get(1), args.get(2)) else {
        eprintln!("Usage: foldmark eval [--json] | foldmark eval <folder> <queries.tsv>");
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


// ---------- 9.0 commands: pack / doctor / convert / optimize / tokens ----------

fn profile_flag(args: &[String]) -> ModelProfile {
    match flag(args, "--model-profile") {
        Some(p) => ModelProfile::parse(&p).unwrap_or_else(|| {
            eprintln!("Unknown --model-profile {p} (gpt-o200k|gpt-cl100k|claude|gemini|llama|generic)");
            std::process::exit(2);
        }),
        None => ModelProfile::Generic,
    }
}

fn cli_pack(args: &[String]) {
    let sub = args.get(1).map(|s| s.as_str()).unwrap_or("status");
    match sub {
        "status" | "list" => {
            if has_flag(args, "--json") {
                println!("{}", pack_json().to_string_compact());
                return;
            }
            let pack = embed::pack_status();
            println!("Smart pack status (Foldmark {VERSION})");
            println!("  model runtime bundled: {}", pack.runtime_bundled);
            println!("  download performed:    {}", pack.download_performed);
            println!("  installed packs:       {}", if pack_installed() { 1 } else { 0 });
            if pack_installed() {
                if let Some(pack) = load_pack() {
                    println!("  active pack:           {} ({} layers, {})", pack.model_id, pack.layers, pack_file_path().display());
                }
            }
            println!("  engine: {}", pack.engine_label);
            println!("  {}", pack.detail);
            println!("\nPacks (a ledger list, not tiers — core is complete without any pack):");
            for m in embed::registry() {
                println!("  {:<28} {:<6} {:>5.0} MB int8  dim {}  {:<10} {}{}",
                    m.id, m.tier.label(), m.int8_mb, m.dim, m.license, m.languages,
                    if m.recommended { "  (recommended)" } else { "" });
                println!("      {}", m.notes);
            }
        }
        "install" => {
            let arg = args.get(2).map(|s| s.as_str()).unwrap_or("");
            if arg.is_empty() {
                eprintln!("Usage: foldmark pack install <file.fmpack>  (download foldmark-minilm-l6-v2.fmpack from the release page)");
                std::process::exit(2);
            }
            if !arg.ends_with(".fmpack") {
                eprintln!("{}", embed::install_hint(arg));
                std::process::exit(5);
            }
            // Size precheck before reading: a multi-GB file must not
            // be loaded into RAM to discover it is not a pack.
            match std::fs::metadata(arg) {
                Ok(m) if m.len() != embed::bert::MINILM_PACK_BYTES
                    && m.len() != embed::bert::ML_PACK_BYTES => {
                    eprintln!("Refusing pack: {} bytes matches no pinned artefact ({} / {}). Nothing installed.",
                        m.len(), embed::bert::MINILM_PACK_BYTES, embed::bert::ML_PACK_BYTES);
                    std::process::exit(5);
                }
                Ok(_) => {}
                Err(e) => { eprintln!("Could not read {arg}: {e}"); std::process::exit(1); }
            }
            let bytes = match std::fs::read(arg) {
                Ok(b) => b,
                Err(e) => { eprintln!("Could not read {arg}: {e}"); std::process::exit(1); }
            };
            let sha = foldmark_core::sha256::sha256_hex(&bytes);
            let Some((model_id, filename)) = known_pack(bytes.len() as u64, &sha) else {
                eprintln!("Refusing pack: size/hash matches no pinned artefact (MiniLM {} bytes / multilingual {} bytes). Nothing installed.",
                    embed::bert::MINILM_PACK_BYTES, embed::bert::ML_PACK_BYTES);
                std::process::exit(5);
            };
            if let Err(e) = embed::bert::BertPack::load(&bytes) {
                eprintln!("Refusing pack: {e}");
                std::process::exit(5);
            }
            let dest = data_dir().join("packs").join(filename);
            if let Some(parent) = dest.parent() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    eprintln!("Could not create {}: {e}", parent.display());
                    std::process::exit(6);
                }
            }
            let tmp_dest = dest.with_extension("fmpack.tmp");
            match std::fs::write(&tmp_dest, &bytes)
                .and_then(|()| std::fs::rename(&tmp_dest, &dest)) {
                Ok(()) => {
                    if let Err(e) = std::fs::write(
                        data_dir().join("packs").join("active.txt"), filename) {
                        eprintln!("Warning: pack installed but active.txt not written: {e}");
                    }
                    println!("Installed {} ({} bytes, pinned hash verified) to {}. Dense retrieval is now active for goal/search after indexing.",
                        model_id, bytes.len(), dest.display());
                }
                Err(e) => { eprintln!("Could not write {}: {e}", dest.display()); std::process::exit(6); }
            }
        }
        "test" => {
            let Some(pack) = load_pack() else {
                eprintln!("No smart pack installed. {}", embed::install_hint(embed::bert::MINILM_MODEL_ID));
                std::process::exit(5);
            };
            let samples = [
                "The cat sits on the mat.",
                "A kitten is resting on a rug.",
                "Quarterly revenue grew by twelve percent.",
                "How do I reset my password?",
                "I forgot my login credentials.",
                "The exam is on Monday and the fees deadline is 15 January.",
                "امتحان پیر کو ہے اور فیس کی آخری تاریخ پندرہ جنوری ہے۔",
                "Hostel mess charges are due before the fifth of the month.",
            ];
            let started = Instant::now();
            let vecs: Vec<Vec<f32>> = samples.iter()
                .map(|t| pack.embed(t).expect("embed sample")).collect();
            let cos = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>();
            for (i, t) in samples.iter().enumerate() {
                println!("{i}: {t}");
            }
            println!("cos(0,1) paraphrase = {:.3}", cos(&vecs[0], &vecs[1]));
            println!("cos(0,2) unrelated  = {:.3}", cos(&vecs[0], &vecs[2]));
            println!("cos(3,4) paraphrase = {:.3}", cos(&vecs[3], &vecs[4]));
            println!("cos(5,6) english-urdu same meaning = {:.3}", cos(&vecs[5], &vecs[6]));
            println!("cos(5,7) english-english different topic = {:.3}", cos(&vecs[5], &vecs[7]));
            println!("pack: {} ({} layers)", pack.model_id, pack.layers);
            println!("{} embeddings in {:.1} ms ({:.1} ms each), dim {}",
                samples.len(), started.elapsed().as_secs_f64() * 1000.0,
                started.elapsed().as_secs_f64() * 1000.0 / samples.len() as f64, pack.dim());
        }
        "manifest" => {
            let id = args.get(2).map(|s| s.as_str()).unwrap_or("");
            match embed::model_by_id(id) {
                Some(m) => print!("{}", embed::Manifest::template(m).to_text()),
                None => {
                    eprintln!("Unknown pack {id}. Run: foldmark pack list");
                    std::process::exit(5);
                }
            }
        }
        other => {
            eprintln!("Unknown pack subcommand: {other} (status|list|install|test|manifest)");
            std::process::exit(2);
        }
    }
}

fn cli_doctor(args: &[String]) {
    let idx = Index::load();
    let report = doctor(&idx);
    if has_flag(args, "--json") {
        println!("{}", doctor_json(&report).to_string_compact());
    } else {
        println!("Foldmark {} doctor", report.version);
        println!("Data: {} · loaded from {} · {} documents, {} chunks, ~{} tokens",
            report.data_dir, report.loaded_from, report.documents,
            report.chunks, report.tokens);
        println!("Engine: {}", report.engine);
        for c in &report.checks {
            println!("  [{:<4}] {:<16} {}", c.status, c.name, c.detail);
        }
        println!("{}", if report.healthy() { "Healthy." } else { "Problems found (see fail checks)." });
    }
    if !report.healthy() { std::process::exit(1); }
    if idx.chunks.is_empty() { std::process::exit(3); }
}

/// Bounded read for convert/optimize (C4): never load an oversize
/// file whole; typed input_too_large error, nonzero exit.
fn read_input_file_capped(args: &[String], usage: &str) -> (String, Vec<u8>) {
    let Some(path) = args.get(1) else {
        exit_with_error(args, usage, 2);
    };
    let cap = modes::MAX_INPUT_BYTES;
    if path == "-" {
        let mut buf = Vec::new();
        let _ = std::io::stdin().take(cap as u64 + 1).read_to_end(&mut buf);
        if buf.len() > cap {
            exit_with_error(args,
                &modes::input_too_large_error("stdin.txt", buf.len()), 1);
        }
        return ("stdin.txt".to_string(), buf);
    }
    if let Ok(m) = std::fs::metadata(path) {
        if m.len() as usize > cap {
            exit_with_error(args,
                &modes::input_too_large_error(path, m.len() as usize), 1);
        }
    }
    match std::fs::File::open(path) {
        Ok(file) => {
            let mut buf = Vec::new();
            if let Err(e) = file.take(cap as u64 + 1).read_to_end(&mut buf) {
                exit_with_error(args,
                    &format!("Could not read {}: {e}", mask_secrets(path)), 1);
            }
            if buf.len() > cap {
                exit_with_error(args,
                    &modes::input_too_large_error(path, buf.len()), 1);
            }
            (path.clone(), buf)
        }
        Err(e) => {
            let code = if e.kind() == std::io::ErrorKind::PermissionDenied { 6 } else { 1 };
            exit_with_error(args, &format!("Could not read {}: {e}", mask_secrets(path)), code);
        }
    }
}

fn read_capped_path(path: &str) -> Result<Vec<u8>, String> {
    let cap = modes::MAX_INPUT_BYTES;
    if let Ok(m) = std::fs::metadata(path) {
        if m.len() as usize > cap {
            return Err(modes::input_too_large_error(path, m.len() as usize));
        }
    }
    let file = std::fs::File::open(path)
        .map_err(|e| format!("cannot read {}: {e}", mask_secrets(path)))?;
    let mut buf = Vec::new();
    file.take(cap as u64 + 1).read_to_end(&mut buf)
        .map_err(|e| format!("cannot read {}: {e}", mask_secrets(path)))?;
    if buf.len() > cap {
        return Err(modes::input_too_large_error(path, buf.len()));
    }
    Ok(buf)
}


/// C1b: an artifact written to a file must carry its warnings and
/// completeness verdict inside the file; stdout/JSON disclosure
/// does not travel with a detached partial output.
fn artifact_text(body: &str, warnings: &[String],
                 completeness: &foldmark_core::loss::Completeness,
                 budget: Option<usize>,
                 profile: foldmark_core::tokens::ModelProfile) -> String {
    let footer = format!("{}\n<!-- foldmark artifact: {} -->\n",
        mcp_warnings_suffix(warnings), completeness.status_line());
    let mut text = format!("{body}{footer}");
    if let Some(budget) = budget {
        // Keep the hard bound for the artifact as written: trim the
        // body, never the footer (warnings must travel).
        let note = "\n[Foldmark: artifact body trimmed so body+warnings+completeness fit the budget; completeness=incomplete]\n";
        let mut trimmed_body = body.to_string();
        while tokens::count_tokens(&text, profile).upper_bound > budget
            && !trimmed_body.is_empty() {
            let mut cut = trimmed_body.len() * 3 / 4;
            if cut == trimmed_body.len() {
                cut = trimmed_body.len().saturating_sub(1);
            }
            while cut > 0 && !trimmed_body.is_char_boundary(cut) {
                cut -= 1;
            }
            trimmed_body.truncate(cut);
            text = format!("{trimmed_body}{note}{footer}");
        }
        if tokens::count_tokens(&text, profile).upper_bound > budget {
            // Footer alone exceeds a tiny budget: stub naming loss.
            let mut stub = format!(
                "[Foldmark INCOMPLETE: budget {budget} too small for artifact+warnings; {} warning(s), completeness=incomplete]\n",
                warnings.len());
            while !stub.is_empty()
                && tokens::count_tokens(&stub, profile).upper_bound > budget {
                let mut cut = stub.len() * 3 / 4;
                if cut == stub.len() { cut = stub.len().saturating_sub(1); }
                while cut > 0 && !stub.is_char_boundary(cut) { cut -= 1; }
                stub.truncate(cut);
            }
            return stub;
        }
    }
    text
}

fn write_output(args: &[String], text: &str, summary: String) {
    write_output_artifact(args, text, text, summary)
}

fn write_output_artifact(args: &[String], stdout_text: &str,
                         artifact: &str, summary: String) {
    if let Some(out) = flag(args, "--out") {
        match std::fs::write(&out, artifact) {
            Ok(()) => println!("Wrote {out} ({summary})"),
            Err(e) => {
                exit_with_error(args, &format!("Could not write {out}: {e}"), 1);
            }
        }
    } else {
        print!("{stdout_text}");
        eprintln!("{summary}");
    }
}

fn cli_convert(args: &[String]) {
    let (name, bytes) = read_input_file_capped(args,
        "Usage: foldmark convert <file> [--out FILE] [--model-profile P] [--json] [--no-mask]");
    let profile = profile_flag(args);
    match modes::convert_bytes(&name, &bytes, profile, !has_flag(args, "--no-mask")) {
        Ok(r) => {
            let artifact = artifact_text(&r.markdown, &r.warnings,
                &r.completeness, None, profile);
            if let Some(out) = flag(args, "--out") {
                if let Err(e) = std::fs::write(&out, &artifact) {
                    exit_with_error(args, &format!("Could not write {out}: {e}"), 1);
                }
                eprintln!("Wrote {out}");
            }
            if has_flag(args, "--json") {
                println!("{}", Value::obj(vec![
                    ("source", Value::s(r.source_name.clone())),
                    ("kind", Value::s(r.kind.clone())),
                    ("out", flag(args, "--out").map(Value::s).unwrap_or(Value::Null)),
                    ("markdown", Value::s(r.markdown.clone())),
                    ("chars", Value::n(r.chars as f64)),
                    ("masked_count", Value::n(r.masked_count as f64)),
                    ("tokens", Value::n(r.tokens.tokens as f64)),
                    ("model_profile", Value::s(r.tokens.profile.id())),
                    ("token_exact", Value::Bool(r.tokens.exact)),
                    ("warnings", warnings_json(&r.warnings)),
                    ("completeness", completeness_json(&r.completeness)),
                ]).to_string_compact());
                return;
            }
            for w in &r.warnings { eprintln!("Note: {}", mask_secrets(w)); }
            eprintln!("{}", r.completeness.status_line());
            write_output_artifact(args, &r.markdown, &artifact, format!(
                "{} · {} chars · ~{} tokens ({} profile{}) · {} masked",
                r.kind, r.chars, r.tokens.tokens, r.tokens.profile.id(),
                if r.tokens.exact { ", exact" } else { ", estimate" }, r.masked_count));
        }
        Err(e) => {
            exit_with_error(args, &format!("Convert failed: {e}"), 1);
        }
    }
}

fn pct_or_null(v: Option<f64>) -> Value {
    match v {
        Some(p) => Value::n((p * 10.0).round() / 10.0),
        None => Value::Null, // unknown: category not detected
    }
}

fn preservation_json(p: &modes::PreservationReport) -> Value {
    Value::obj(vec![
        ("preserved_pct", pct_or_null(p.overall_retention_pct)),
        ("original_tokens", Value::n(p.original_tokens as f64)),
        ("optimized_tokens", Value::n(p.optimized_tokens as f64)),
        ("reduction_pct", Value::n((p.reduction_pct * 10.0).round() / 10.0)),
        ("numeric_retention_pct", pct_or_null(p.numeric_retention_pct)),
        ("equation_retention_pct", pct_or_null(p.equation_retention_pct)),
        ("table_retention_pct", pct_or_null(p.table_retention_pct)),
        ("code_retention_pct", pct_or_null(p.code_retention_pct)),
        ("negation_retention_pct", pct_or_null(p.negation_retention_pct)),
        ("numbers_before", Value::n(p.numbers_before as f64)),
        ("numbers_after", Value::n(p.numbers_after as f64)),
        ("entities_before", Value::n(p.entities_before as f64)),
        ("entities_after", Value::n(p.entities_after as f64)),
        ("math_symbols_before", Value::n(p.math_symbols_before as f64)),
        ("math_symbols_after", Value::n(p.math_symbols_after as f64)),
        ("equations_before", Value::n(p.equations_before as f64)),
        ("equations_after", Value::n(p.equations_after as f64)),
        ("protected_spans_before", Value::n(p.protected_spans_before as f64)),
        ("damaged_sections", Value::Arr(p.damaged_sections.iter().cloned().map(Value::s).collect())),
        ("unknown", Value::Arr(p.unknown.iter().cloned().map(Value::s).collect())),
        ("excluded_page_furniture", Value::n(p.excluded_page_furniture as f64)),
        ("method", Value::s(p.method.clone())),
    ])
}

fn cli_optimize(args: &[String]) {
    let (name, bytes) = read_input_file_capped(args,
        "Usage: foldmark optimize <file> [--budget N] [--model-profile P] [--out FILE] [--json] [--no-mask] [--allow-protected-changes] [--low-memory]");
    let opts = modes::OptimizeOptions {
        profile: profile_flag(args),
        budget: usize_flag(args, "--budget", None),
        mask: !has_flag(args, "--no-mask"),
        allow_protected_changes: has_flag(args, "--allow-protected-changes"),
        low_memory: has_flag(args, "--low-memory"),
        cancel: None,
    };
    match modes::optimize_bytes(&name, &bytes, &opts) {
        Ok(r) => {
            let artifact = artifact_text(&r.output, &r.warnings,
                &r.completeness, opts.budget, opts.profile);
            if let Some(out) = flag(args, "--out") {
                if let Err(e) = std::fs::write(&out, &artifact) {
                    exit_with_error(args, &format!("Could not write {out}: {e}"), 1);
                }
                eprintln!("Wrote {out}");
            }
            if has_flag(args, "--json") {
                println!("{}", Value::obj(vec![
                    ("source", Value::s(r.source_name.clone())),
                    ("kind", Value::s(r.kind.clone())),
                    ("out", flag(args, "--out").map(Value::s).unwrap_or(Value::Null)),
                    ("output", Value::s(r.output.clone())),
                    ("before_tokens", Value::n(r.before.tokens as f64)),
                    ("after_tokens", Value::n(r.after.tokens as f64)),
                    ("after_upper_bound", Value::n(r.after.upper_bound as f64)),
                    ("reduction_pct", Value::n((r.reduction_pct * 10.0).round() / 10.0)),
                    ("model_profile", Value::s(r.after.profile.id())),
                    ("token_exact", Value::Bool(r.after.exact)),
                    ("margin_pct", Value::n(r.after.margin_pct)),
                    ("preservation", preservation_json(&r.preservation)),
                    ("actions", Value::Arr(r.actions.iter().cloned().map(Value::s).collect())),
                    ("omitted_sections", Value::Arr(r.omitted_sections.iter().cloned().map(Value::s).collect())),
                    ("masked_count", Value::n(r.masked_count as f64)),
                    ("warnings", warnings_json(&r.warnings)),
                    ("completeness", completeness_json(&r.completeness)),
                ]).to_string_compact());
                if let Some(budget) = opts.budget {
                    if r.after.upper_bound > budget {
                        eprintln!("Warning: upper bound {} exceeds budget {budget}", r.after.upper_bound);
                        std::process::exit(4);
                    }
                }
                return;
            }
            for w in &r.warnings { eprintln!("Note: {}", mask_secrets(w)); }
            eprintln!("{}", r.completeness.status_line());
            write_output_artifact(args, &r.output, &artifact, format!(
                "~{} -> ~{} tokens ({:.1}% reduction, {} profile{}) · preservation {} (numbers {}/{}, entities {}/{}, math {}/{}) · actions: {}",
                r.before.tokens, r.after.tokens, r.reduction_pct,
                r.after.profile.id(), if r.after.exact { ", exact" } else { ", estimate" },
                match r.preservation.overall_retention_pct {
                    Some(p) => format!("{p:.1}%"),
                    None => "unknown (incomplete extraction or nothing protected detected)".to_string(),
                },
                r.preservation.numbers_after, r.preservation.numbers_before,
                r.preservation.entities_after, r.preservation.entities_before,
                r.preservation.math_symbols_after, r.preservation.math_symbols_before,
                if r.actions.is_empty() { "none".to_string() } else { r.actions.join("; ") }));
            if let Some(budget) = opts.budget {
                if r.after.upper_bound > budget {
                    eprintln!("Warning: upper bound {} exceeds budget {budget}", r.after.upper_bound);
                    std::process::exit(4);
                }
            }
        }
        Err(e) => {
            exit_with_error(args, &format!("Optimize failed: {e}"), 1);
        }
    }
}

fn cli_tokens(args: &[String]) {
    let (name, bytes) = read_input_file_capped(args,
        "Usage: foldmark tokens <file|-> [--model-profile P] [--json]");
    let text = String::from_utf8_lossy(&bytes);
    let profiles: Vec<ModelProfile> = if flag(args, "--model-profile").is_some() {
        vec![profile_flag(args)]
    } else {
        vec![ModelProfile::GptO200k, ModelProfile::GptCl100k, ModelProfile::Claude,
             ModelProfile::Gemini, ModelProfile::Llama, ModelProfile::Generic]
    };
    let counts: Vec<tokens::TokenCount> =
        profiles.iter().map(|p| tokens::count_tokens(&text, *p)).collect();
    if has_flag(args, "--json") {
        println!("{}", Value::obj(vec![
            ("source", Value::s(mask_secrets(&name))),
            ("chars", Value::n(text.chars().count() as f64)),
            ("counts", Value::Arr(counts.iter().map(|c| Value::obj(vec![
                ("profile", Value::s(c.profile.id())),
                ("tokens", Value::n(c.tokens as f64)),
                ("upper_bound", Value::n(c.upper_bound as f64)),
                ("exact", Value::Bool(c.exact)),
                ("margin_pct", Value::n(c.margin_pct)),
                ("reference", Value::s(c.profile.reference_note())),
            ])).collect())),
        ]).to_string_compact());
        return;
    }
    println!("{}: {} chars", mask_secrets(&name), text.chars().count());
    for c in counts {
        println!("  {:<12} {:>8} tokens{} (upper bound {}) — {}",
            c.profile.id(), c.tokens,
            if c.exact { " exact" } else { " estimate" },
            c.upper_bound, c.profile.reference_note());
    }
}

// ---------- JSON views shared by API + MCP ----------

/// Resolve a state file the same way core does (current data dir,
/// then read-only legacy dirs) without loading its contents.
fn state_file(name: &str) -> PathBuf {
    let path = data_dir().join(name);
    if path.exists() || std::env::var_os("FOLDMARK_HOME").is_some() {
        return path;
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| ".".into());
    for dir in [".foldmark8", ".foldmark7"] {
        let candidate = PathBuf::from(&home).join(dir).join(name);
        if candidate.exists() { return candidate; }
    }
    path
}

/// Count cache keyed by (path, size, mtime): a status refresh is two
/// stat calls, not a re-read/re-parse. Recomputed only when the file
/// actually changed.
type CountCache = Mutex<Option<(PathBuf, u64, u128, usize)>>;
fn cached_count(cache: &CountCache, name: &str, compute: fn() -> usize) -> usize {
    let path = state_file(name);
    let (size, mtime) = std::fs::metadata(&path).map(|m| {
        (m.len(), m.modified().ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos()).unwrap_or(0))
    }).unwrap_or((0, 0));
    if let Ok(guard) = cache.lock() {
        if let Some((p, sz, mt, n)) = &*guard {
            if *p == path && *sz == size && *mt == mtime { return *n; }
        }
    }
    let n = compute();
    if let Ok(mut guard) = cache.lock() {
        *guard = Some((path, size, mtime, n));
    }
    n
}

fn audit_entries_cached() -> usize {
    static CACHE: std::sync::OnceLock<CountCache> = std::sync::OnceLock::new();
    cached_count(CACHE.get_or_init(|| Mutex::new(None)), "audit.jsonl", audit_count)
}

fn sessions_cached() -> usize {
    static CACHE: std::sync::OnceLock<CountCache> = std::sync::OnceLock::new();
    cached_count(CACHE.get_or_init(|| Mutex::new(None)), "sessions.json",
        || SessionStore::load().sessions.len())
}

/// Is a verified smart pack present? Size+magic alone proved
/// nothing (a same-size tampered file reported as a live model), so
/// this verifies the full SHA-256, cached by (path, size, mtime) so
/// status refreshes do not re-hash 23-42 MB every time.
fn pack_present_light() -> Option<&'static str> {
    static CACHE: Mutex<Option<(PathBuf, u64, u64, Option<&'static str>)>> =
        Mutex::new(None);
    let path = pack_file_path();
    let meta = std::fs::metadata(&path).ok()?;
    let size = meta.len();
    let mtime = meta.modified().ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs()).unwrap_or(0);
    if let Ok(cache) = CACHE.lock() {
        if let Some((p, s, m, model)) = &*cache {
            if *p == path && *s == size && *m == mtime {
                return *model;
            }
        }
    }
    let model = std::fs::read(&path).ok().and_then(|bytes| {
        let sha = foldmark_core::sha256::sha256_hex(&bytes);
        known_pack(bytes.len() as u64, &sha).map(|(id, _)| id)
    });
    if let Ok(mut cache) = CACHE.lock() {
        *cache = Some((path, size, mtime, model));
    }
    model
}

fn pack_registry_json() -> Value {
    Value::Arr(embed::registry().iter().map(|m| Value::obj(vec![
        ("id", Value::s(m.id)),
        ("name", Value::s(m.name)),
        ("tier", Value::s(m.tier.label())),
        ("dim", Value::n(m.dim as f64)),
        ("params_millions", Value::n(m.params_millions as f64)),
        ("int8_mb", Value::n(m.int8_mb as f64)),
        ("license", Value::s(m.license)),
        ("context_tokens", Value::n(m.context_tokens as f64)),
        ("languages", Value::s(m.languages)),
        ("recommended", Value::Bool(m.recommended)),
        ("manifest_sha256", Value::s(if m.id == embed::bert::MINILM_MODEL_ID {
            embed::bert::MINILM_PACK_SHA256
        } else if m.id == embed::bert::ML_MODEL_ID {
            embed::bert::ML_PACK_SHA256
        } else { "UNPINNED" })),
        ("notes", Value::s(m.notes)),
    ])).collect())
}

/// pack_json shape, but metadata-only (no weight loading).
fn pack_json_light() -> Value {
    let pack = embed::pack_status();
    let present = pack_present_light();
    Value::obj(vec![
        ("runtime_bundled", Value::Bool(pack.runtime_bundled)),
        ("download_performed", Value::Bool(pack.download_performed)),
        ("installed", Value::Arr(match present {
            Some(model) => vec![Value::s(model)],
            None => Vec::new(),
        })),
        ("engine_label", Value::s(match present {
            Some(model) => format!("core/concept + dense ({model})"),
            None => pack.engine_label.to_string(),
        })),
        ("detail", Value::s(pack.detail)),
        ("registry", pack_registry_json()),
    ])
}

/// Bounded status: counts are cached on file metadata, the pack is
/// checked by size+magic, nothing is loaded or parsed per refresh.
/// (Was: SessionStore::load() + audit_read(10000) + load_pack() on
/// every UI refresh — 1.2-1.7 s with a 100k-line audit log, measured.)
fn status_json(idx: &Index, started: Instant, watcher: &WatcherState) -> Value {
    Value::obj(vec![
        ("version", Value::s(VERSION)),
        ("documents", Value::n(idx.documents.len() as f64)),
        ("chunks", Value::n(idx.chunks.len() as f64)),
        ("tokens", Value::n(idx.total_tokens() as f64)),
        ("roots", Value::Arr(idx.roots.iter().map(|r| Value::s(mask_secrets(r))).collect())),
        ("uptime_secs", Value::n(started.elapsed().as_secs() as f64)),
        ("sessions", Value::n(sessions_cached() as f64)),
        ("audit_entries", Value::n(audit_entries_cached() as f64)),
        ("loaded_from", Value::s(if idx.loaded_from.is_empty() { "new".to_string() } else { idx.loaded_from.clone() })),
        ("load_error", match &idx.load_error { Some(e) => Value::s(mask_secrets(e)), None => Value::Null }),
        ("completeness", {
            let mut c = idx.corpus_completeness();
            if idx.load_error.is_some() {
                c.push(foldmark_core::loss::LossEvent::new(
                    "index_load_error",
                    foldmark_core::loss::LossCategory::SkippedInput,
                    "index failed to load; counts may be empty"));
            }
            completeness_json(&c)
        }),
        ("engine", Value::s(idx.engine_label(pack_present_light().is_some()))),
        ("pack", pack_json_light()),
        ("watcher", Value::obj(vec![
            ("mode", Value::s(watcher.mode.clone())),
            ("last_scan_ms", Value::n(watcher.last_scan_ms as f64)),
            ("changed_files", Value::n(watcher.changed_files as f64)),
            ("last_error", match &watcher.last_error {
                Some(e) => Value::s(mask_secrets(e)), None => Value::Null }),
        ])),
    ])
}

fn documents_json(idx: &Index) -> Value {
    let docs: Vec<Value> = idx.documents.iter().map(|d| Value::obj(vec![
        ("id", Value::s(d.id.clone())),
        ("title", Value::s(mask_secrets(&d.title))),
        // B2-a: mask filename secrets at emission; stored path
        // remains the local identity/reuse key.
        ("path", Value::s(mask_secrets(&d.path))),
        ("kind", Value::s(d.kind.clone())),
        ("chunks", Value::n(d.chunk_ids.len() as f64)),
        ("tokens", Value::n(d.tokens as f64)),
        ("modified_secs", Value::n(d.modified as f64)),
        ("pinned", Value::Bool(d.pinned)),
        ("warnings", warnings_json(&d.warnings)),
        ("completeness", completeness_json(&d.completeness())),
    ])).collect();
    let top = idx.corpus_completeness();
    Value::obj(vec![("documents", Value::Arr(docs)),
                    ("completeness", completeness_json(&top))])
}

/// Serialise already-computed hits. Callers run the search once;
/// this must not re-search or re-embed the query.
fn search_json(idx: &Index, hits: &[foldmark_core::Hit]) -> Value {
    let mut top = foldmark_core::loss::Completeness::Complete;
    // Corrupt index (wave2): hits=[] merged nothing, so search
    // JSON claimed completeness=complete on a failed load.
    if idx.load_error.is_some() {
        top.push(foldmark_core::loss::LossEvent::new(
            "index_load_error",
            foldmark_core::loss::LossCategory::SkippedInput,
            "index failed to load; search results may be empty or incomplete"));
    }
    for hit in hits {
        if let Some(d) = idx.doc_of(&idx.chunks[hit.chunk_index]) {
            top.merge(d.completeness());
        }
    }
    if let Some(w) = idx.skipped_warning() {
        top.merge(foldmark_core::loss::Completeness::from_warnings(&[w]));
    }
    let hits: Vec<Value> = hits.iter().map(|hit| {
        let chunk = &idx.chunks[hit.chunk_index];
        let doc = idx.doc_of(chunk);
        Value::obj(vec![
            ("score", Value::n((hit.score * 100.0).round() / 100.0)),
            ("coverage", Value::n((hit.coverage * 1000.0).round() / 1000.0)),
            ("citation", Value::s(doc.map(|d| foldmark_core::citation(d, chunk)).unwrap_or_default())),
            ("title", Value::s(doc.map(|d| mask_secrets(&d.title)).unwrap_or_default())),
            ("path", Value::s(doc.map(|d| mask_secrets(&d.path)).unwrap_or_default())),
            ("heading", Value::s(mask_secrets(&chunk.heading))),
            ("line", Value::n(chunk.start_line as f64)),
            ("chunk_id", Value::s(chunk.id.clone())),
            ("snippet", Value::s(mask_secrets(
                &chunk.text.chars().take(280).collect::<String>()))),
            ("why", Value::Arr(hit.why.iter().cloned().map(Value::s).collect())),
            ("warnings", doc.map(|d| warnings_json(&d.warnings)).unwrap_or_else(|| Value::Arr(vec![]))),
            ("completeness", completeness_json(&doc
                .map(|d| d.completeness())
                .unwrap_or_default())),
        ])
    }).collect();
    Value::obj(vec![
        ("hits", Value::Arr(hits)),
        ("load_error", match &idx.load_error {
            Some(e) => Value::s(mask_secrets(e)), None => Value::Null }),
        ("warnings", match &idx.load_error {
            Some(e) => warnings_json(&[format!(
                "corrupt index: {}; search results are INCOMPLETE", e)]),
            None => Value::Arr(vec![]),
        }),
        ("completeness", completeness_json(&top)),
    ])
}

fn receipt_json(r: &GoalResult) -> Value {
    let rec = &r.receipt;
    Value::obj(vec![
        ("tokens_used", Value::n(rec.tokens_used as f64)),
        ("budget_tokens", Value::n(rec.budget_tokens as f64)),
        ("naive_dump_tokens", Value::n(rec.naive_dump_tokens as f64)),
        ("saved_tokens", Value::n(rec.saved_tokens as f64)),
        ("saved_pct", Value::n((rec.saved_pct * 10.0).round() / 10.0)),
        ("citations", Value::n(rec.citations as f64)),
        ("citations_verified", Value::n(rec.citations_verified as f64)),
        ("masked_count", Value::n(rec.masked_count as f64)),
        ("injection_flagged", Value::n(rec.injection_flagged as f64)),
        ("engine", Value::s(rec.engine.clone())),
        ("model_profile", Value::s(rec.model_profile.clone())),
        ("token_exact", Value::Bool(rec.token_exact)),
        ("margin_pct", Value::n(rec.margin_pct)),
        ("tokens_upper_bound", Value::n(rec.tokens_upper_bound as f64)),
        ("latency_ms", rec.latency_ms.map(Value::n).unwrap_or(Value::Null)),
        ("omitted_count", Value::n(rec.omitted_count as f64)),
        ("omitted_reasons", Value::Arr(rec.omitted_reasons.iter().map(|(reason, n)| {
            Value::obj(vec![
                ("reason", Value::s(reason.clone())),
                ("count", Value::n(*n as f64)),
            ])
        }).collect())),
    ])
}

fn pack_json() -> Value {
    let pack = embed::pack_status();
    Value::obj(vec![
        ("runtime_bundled", Value::Bool(pack.runtime_bundled)),
        ("download_performed", Value::Bool(pack.download_performed)),
        ("installed", Value::Arr(match load_pack() {
            Some(p) => vec![Value::s(p.model_id.clone())],
            None => Vec::new(),
        })),
        ("engine_label", Value::s(match load_pack() {
            Some(p) => format!("core/concept + dense ({})", p.model_id),
            None => pack.engine_label.to_string(),
        })),
        ("detail", Value::s(pack.detail)),
        ("registry", pack_registry_json()),
    ])
}

fn doctor_json(report: &foldmark_core::DoctorReport) -> Value {
    Value::obj(vec![
        ("version", Value::s(report.version.clone())),
        ("data_dir", Value::s(report.data_dir.clone())),
        ("loaded_from", Value::s(report.loaded_from.clone())),
        ("documents", Value::n(report.documents as f64)),
        ("chunks", Value::n(report.chunks as f64)),
        ("tokens", Value::n(report.tokens as f64)),
        ("engine", Value::s(report.engine.clone())),
        ("healthy", Value::Bool(report.healthy())),
        ("checks", Value::Arr(report.checks.iter().map(|c| Value::obj(vec![
            ("name", Value::s(c.name.clone())),
            ("status", Value::s(c.status.clone())),
            ("detail", Value::s(c.detail.clone())),
        ])).collect())),
    ])
}

fn eval_json(report: &eval::EvalReport) -> Value {
    Value::obj(vec![
        ("total", Value::n(report.total as f64)),
        ("passed", Value::n(report.passed as f64)),
        ("corpus_documents", Value::n(report.corpus_documents as f64)),
        ("corpus_chunks", Value::n(report.corpus_chunks as f64)),
        ("per_category", Value::Arr(report.per_category.iter().map(|(cat, sc)| {
            Value::obj(vec![
                ("category", Value::s(cat.clone())),
                ("passed", Value::n(sc.passed as f64)),
                ("total", Value::n(sc.total as f64)),
            ])
        }).collect())),
        ("failures", Value::Arr(report.failures.iter().cloned().map(Value::s).collect())),
        ("budgets", Value::Arr(report.budgets.iter().map(|b| Value::obj(vec![
            ("budget", Value::n(b.budget as f64)),
            ("questions", Value::n(b.questions as f64)),
            ("answered", Value::n(b.answered as f64)),
            ("citation_verified_pct", Value::n(b.citation_verified_pct)),
            ("median_saved_pct", Value::n(b.median_saved_pct)),
        ])).collect())),
    ])
}

fn goal_json_value(r: &GoalResult) -> Value {
    // C1a: preservation measured evidence-vs-package is trivially
    // 100% and says nothing about omitted chunks or a partially
    // extracted source. Invalidate (null/unknown) unless the
    // package is complete with nothing omitted or truncated.
    let mut preservation = modes::preservation_report(
        &r.evidence.iter().map(|e| e.text.as_str())
            .collect::<Vec<_>>().join("\n"),
        &r.package_markdown);
    if r.preservation_unknown || !r.completeness.is_complete()
        || r.receipt.omitted_count > 0
        || r.evidence.iter().any(|e| e.truncated)
        || r.insufficient_evidence || r.cancelled {
        modes::invalidate_preservation(&mut preservation,
            "goal package is incomplete/selective or source extraction was partial; evidence-vs-package retention is not preservation vs the original");
    }
    Value::obj(vec![
        ("package", Value::s(r.package_markdown.clone())),
        ("used", Value::n(r.used_tokens as f64)),
        ("budget", Value::n(r.budget_tokens as f64)),
        ("session_id", r.session_id.clone().map(Value::s).unwrap_or(Value::Null)),
        ("evidence", Value::Arr(r.evidence.iter().map(|e| Value::obj(vec![
            ("chunk_id", Value::s(e.chunk_id.clone())),
            ("citation", Value::s(mask_secrets(&e.citation))),
            ("title", Value::s(mask_secrets(&e.title))),
            ("path", Value::s(mask_secrets(&e.path))),
            ("heading", Value::s(mask_secrets(&e.heading))),
            ("score", Value::n(e.score)),
            ("tokens", Value::n(e.tokens as f64)),
            ("pinned", Value::Bool(e.pinned)),
            ("why", Value::Arr(e.why.iter().cloned().map(Value::s).collect())),
            ("masked_count", Value::n(e.masked_count as f64)),
            ("injection_flags", Value::Arr(e.injection_flags.iter().cloned().map(Value::s).collect())),
            ("text", Value::s(e.text.clone())),
        ])).collect())),
        ("omitted", Value::Arr(r.omitted.iter().map(|o| Value::obj(vec![
            ("chunk_id", Value::s(o.chunk_id.clone())),
            ("citation", Value::s(mask_secrets(&o.citation))),
            ("title", Value::s(mask_secrets(&o.title))),
            ("tokens", Value::n(o.tokens as f64)),
            ("score", Value::n(o.score)),
            ("reason", Value::s(o.reason.clone())),
        ])).collect())),
        ("warnings", warnings_json(&r.warnings)),
        ("completeness", completeness_json(&r.completeness)),
        ("confidence", Value::n((r.confidence * 1000.0).round() / 1000.0)),
        ("confidence_label", Value::s(r.confidence_label.clone())),
        ("goal_terms", Value::Arr(r.goal_terms.iter().cloned().map(Value::s).collect())),
        ("subqueries", Value::Arr(r.subqueries.iter().cloned().map(Value::s).collect())),
        ("intent", Value::s(r.intent.clone())),
        ("insufficient_evidence", Value::Bool(r.insufficient_evidence)),
        ("missing_terms", Value::Arr(r.missing_terms.iter().cloned().map(Value::s).collect())),
        ("contradictions", Value::Arr(r.contradictions.iter().cloned().map(Value::s).collect())),
        ("cancelled", Value::Bool(r.cancelled)),
        ("matched_terms", Value::Arr(r.matched_terms.iter().cloned().map(Value::s).collect())),
        ("receipt", receipt_json(r)),
        ("preservation_unknown", Value::Bool(r.preservation_unknown)),
        ("preservation", preservation_json(&preservation)),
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
    /// Last computed /api/status body, served while the index mutex
    /// is held by a long index/goal so refresh never blocks behind it.
    cached_status: Option<Value>,
    /// Residual R5: last watcher save failure, surfaced in
    /// /api/status (was stderr-only, invisible to UI/API users).
    last_error: Option<String>,
}

fn path_hash(path: &Path) -> u64 {
    // FNV-1a over the path string: snapshot keys without storing every
    // path string in RAM (large trees: this was megabytes of Strings).
    let mut h: u64 = 0xcbf29ce484222325;
    for b in path.to_string_lossy().as_bytes() {
        h ^= *b as u64; h = h.wrapping_mul(0x100000001b3);
    }
    h
}

type Snapshot = HashMap<u64, (u64, u64)>;

/// Per-root snapshots (root -> path-hash -> (size, modified_secs)).
/// The watcher honours exactly what the indexer honours — core
/// SKIP_DIRS, dot-directories and per-root .foldmarkignore — so a
/// change inside node_modules/.venv/vendor or an ignored file no
/// longer triggers a reindex of everything. Capped like the indexer
/// (200k files) so snapshot memory is bounded (~5 MB worst case).
fn snapshot_roots(roots: &[String]) -> Vec<(String, Snapshot)> {
    roots.iter().map(|root| {
        let rules = foldmark_core::IgnoreRules::load(Path::new(root));
        let mut out = Snapshot::new();
        snapshot_path(Path::new(root), &rules, &mut out, 0);
        (root.clone(), out)
    }).collect()
}

fn snapshot_path(path: &Path, rules: &foldmark_core::IgnoreRules,
                 out: &mut Snapshot, depth: usize) {
    if depth > 32 || out.len() >= 200_000 { return; }
    if path.is_file() {
        if foldmark_core::extract::kind_of(&path.to_string_lossy()).is_none() { return; }
        if !rules.is_empty() && rules.ignores(&path.to_string_lossy()) { return; }
        if let Ok(m) = std::fs::metadata(path) {
            let modified = m.modified().ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs()).unwrap_or(0);
            out.insert(path_hash(path), (m.len(), modified));
        }
        return;
    }
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if is_dir {
                if foldmark_core::SKIP_DIRS.contains(&name.as_ref())
                    || (name.starts_with('.') && name.len() > 1) {
                    continue;
                }
                if !rules.is_empty() && rules.ignores(&p.to_string_lossy()) {
                    continue;
                }
                snapshot_path(&p, rules, out, depth + 1);
            } else {
                snapshot_path(&p, rules, out, depth + 1);
            }
            if out.len() >= 200_000 { return; }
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
        let _ = save_index_if_needed(&mut idx, &stats, false);
    }
    let shared = Arc::new(Mutex::new(idx));
    let watcher = Arc::new(Mutex::new(WatcherState {
        mode: "adaptive (2-60s metadata scan, cost-bounded, incremental reindex)".into(),
        last_scan_ms: 0, changed_files: 0, cached_status: None, last_error: None,
    }));
    let started = Instant::now();
    // Pre-warm the status count caches off-thread so the first UI
    // refresh doesn't pay the one-time sessions/audit count.
    std::thread::spawn(|| { let _ = sessions_cached(); let _ = audit_entries_cached(); });

    // Living watcher: cheap metadata scans; only changed roots reindex,
    // and reindexing itself reuses unchanged files. Typical change-to-
    // searchable latency is under a second, versus 6.0's 5 s full poll.
    {
        let shared = Arc::clone(&shared);
        let watcher = Arc::clone(&watcher);
        std::thread::spawn(move || {
            // Empty baseline: first scan diffs against nothing, so
            // files edited while the daemon was off reindex on startup
            // (review B2; incremental fast path makes this cheap).
            let mut snapshot: Vec<(String, Snapshot)> = Vec::new();
            // Adaptive interval: scanning a large tree every 500 ms burned
            // double-digit idle CPU on a Latitude (Abdullah 2026-12-19).
            // Interval = clamp(scan_ms * 120, 2s, 60s) => scan cost <=0.83%
            // (C7 residual: x20 measured ~4% idle CPU on Latitude with
            // a 1000-doc root, violating the <1% idle target; large
            // roots trade change-detection latency for idle cost)
            // of one core worst case, typically far less.
            let mut interval_ms: u64 = 2000;
            loop {
                std::thread::sleep(Duration::from_millis(interval_ms));
                // Never queue behind a long index/goal just to scan:
                // if the index is busy, skip this round entirely.
                let roots: Vec<String> = match shared.try_lock() {
                    Ok(idx) => idx.roots.clone(),
                    Err(_) => continue,
                }.into_iter().filter(|r| Path::new(r).exists()).collect();
                if roots.is_empty() { continue; }
                let scan_started = Instant::now();
                let current = snapshot_roots(&roots);
                let scan_ms = scan_started.elapsed().as_millis() as u64;
                interval_ms = (scan_ms.saturating_mul(120)).clamp(2000, 60000);
                // Diff per root; only roots that actually changed
                // reindex (previously every root reindexed on any
                // change, despite the comment claiming otherwise).
                let mut changed = 0usize;
                let mut changed_roots: Vec<String> = Vec::new();
                for (root, cur) in &current {
                    let prev = snapshot.iter()
                        .find(|(r, _)| r == root).map(|(_, snap)| snap);
                    let n = match prev {
                        Some(prev) => cur.iter()
                            .filter(|(p, v)| prev.get(*p) != Some(v)).count()
                            + prev.keys().filter(|p| !cur.contains_key(*p)).count(),
                        None => cur.len(),
                    };
                    if n > 0 {
                        changed += n;
                        changed_roots.push(root.clone());
                    }
                }
                if let Ok(mut w) = watcher.lock() {
                    w.last_scan_ms = scan_ms as u128;
                    w.changed_files = changed;
                }
                if !changed_roots.is_empty() {
                    // debounce: let editors finish writing
                    std::thread::sleep(Duration::from_millis(350));
                    {
                        let mut idx = shared.lock().unwrap();
                        let mut agg = IndexStats::default();
                        for root in &changed_roots {
                            let s = idx.index_path(Path::new(root));
                            agg.changed |= s.changed;
                        }
                        let save_err = save_index_if_needed(&mut idx, &agg, false);
                        if let Ok(mut w) = watcher.lock() {
                            w.last_error = save_err;
                            w.cached_status = None;
                        }
                    }
                    // Baseline = pre-reindex snapshot: edits made
                    // during reindex diff on the next scan (B2).
                    snapshot = current;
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

/// Loopback Host/Origin validation. Binding 127.0.0.1 does not stop
/// a website POSTing to the daemon (simple request, no CORS preflight)
/// or DNS rebinding reading responses; Host must be loopback and any
/// Origin must be loopback (or absent, for curl/CLI clients).
fn host_is_loopback(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    let name = if let Some(rest) = h.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        h.split(':').next().unwrap_or("")
    };
    matches!(name, "127.0.0.1" | "localhost" | "::1")
}
fn origin_is_loopback(origin: &str) -> bool {
    let o = origin.trim().to_ascii_lowercase();
    if o == "null" { return false; }
    let Some(rest) = o.strip_prefix("http://").or_else(|| o.strip_prefix("https://"))
        else { return false };
    host_is_loopback(rest.split('/').next().unwrap_or(""))
}
fn request_allowed(host: Option<&str>, origin: Option<&str>,
                   sec_fetch_site: Option<&str>) -> Result<(), &'static str> {
    match host {
        Some(h) if host_is_loopback(h) => {}
        _ => return Err("non-loopback Host refused"),
    }
    if let Some(o) = origin {
        if !origin_is_loopback(o) {
            return Err("cross-origin request refused");
        }
    }
    if let Some(s) = sec_fetch_site {
        if s.eq_ignore_ascii_case("cross-site") {
            return Err("cross-site request refused");
        }
    }
    Ok(())
}

const MAX_HEADER_LINE: usize = 8192;
const MAX_HEADERS: usize = 64;
const MAX_BODY: usize = 4 * 1024 * 1024;

fn read_bounded_line(reader: &mut BufReader<TcpStream>, buf: &mut String)
    -> Option<usize> {
    // Read at most MAX_HEADER_LINE+1 bytes for one line.
    let mut limited = reader.by_ref().take((MAX_HEADER_LINE + 1) as u64);
    match limited.read_line(buf) {
        Ok(n) if n <= MAX_HEADER_LINE => Some(n),
        _ => None,
    }
}

fn handle_http(mut stream: TcpStream, shared: Arc<Mutex<Index>>,
               watcher: Arc<Mutex<WatcherState>>, started: Instant) {
    // C6: a client disconnect must yield EPIPE on write, not kill
    // the daemon via SIGPIPE (main resets it to default for `| head`).
    #[cfg(unix)]
    unsafe {
        extern "C" {
            fn sigemptyset(set: *mut u8) -> i32;
            fn sigaddset(set: *mut u8, signum: i32) -> i32;
            fn pthread_sigmask(how: i32, set: *const u8,
                               oldset: *mut u8) -> i32;
        }
        let mut set = [0u8; 128];
        sigemptyset(set.as_mut_ptr());
        sigaddset(set.as_mut_ptr(), 13);
        pthread_sigmask(0, set.as_ptr(), std::ptr::null_mut());
    }
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let respond = |stream: &mut TcpStream, status: u16, ctype: &str, payload: &str| {
        let response = format!(
            "HTTP/1.1 {status} {}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{}",
            if status == 200 { "OK" } else { "Error" }, payload.len(), payload);
        let _ = stream.write_all(response.as_bytes());
    };
    let mut request_line = String::new();
    if read_bounded_line(&mut reader, &mut request_line).is_none() { return; }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    let mut content_length: Option<usize> = None;
    let mut host: Option<String> = None;
    let mut origin: Option<String> = None;
    let mut sec_fetch_site: Option<String> = None;
    let mut content_type: Option<String> = None;
    let mut headers = 0usize;
    loop {
        let mut line = String::new();
        match read_bounded_line(&mut reader, &mut line) {
            Some(0) | None => return,
            _ => {}
        }
        if line.trim().is_empty() { break; }
        headers += 1;
        if headers > MAX_HEADERS {
            respond(&mut stream, 431, "application/json",
                    "{\"error\":\"too many headers\"}");
            return;
        }
        if let Some((k, v)) = line.split_once(':') {
            let (k, v) = (k.trim(), v.trim());
            if k.eq_ignore_ascii_case("content-length") {
                if content_length.is_some() {
                    respond(&mut stream, 400, "application/json",
                            "{\"error\":\"duplicate Content-Length\"}");
                    return;
                }
                match v.parse::<usize>() {
                    Ok(n) => content_length = Some(n),
                    Err(_) => {
                        respond(&mut stream, 400, "application/json",
                                "{\"error\":\"bad Content-Length\"}");
                        return;
                    }
                }
            } else if k.eq_ignore_ascii_case("host") {
                host = Some(v.to_string());
            } else if k.eq_ignore_ascii_case("origin") {
                origin = Some(v.to_string());
            } else if k.eq_ignore_ascii_case("sec-fetch-site") {
                sec_fetch_site = Some(v.to_string());
            } else if k.eq_ignore_ascii_case("content-type") {
                content_type = Some(v.to_ascii_lowercase());
            } else if k.eq_ignore_ascii_case("transfer-encoding") {
                respond(&mut stream, 400, "application/json",
                        "{\"error\":\"chunked transfer-encoding not supported\"}");
                return;
            }
        }
    }
    if let Err(why) = request_allowed(host.as_deref(), origin.as_deref(),
                                       sec_fetch_site.as_deref()) {
        respond(&mut stream, 403, "application/json",
                &format!("{{\"error\":\"{why}\"}}"));
        return;
    }
    let content_length = content_length.unwrap_or(0);
    if content_length > MAX_BODY {
        respond(&mut stream, 413, "application/json",
                "{\"error\":\"request body too large\"}");
        return;
    }
    if method == "POST" && content_length > 0 {
        match content_type.as_deref() {
            Some(ct) if ct.starts_with("application/json") => {}
            _ => {
                respond(&mut stream, 415, "application/json",
                        "{\"error\":\"POST requires application/json\"}");
                return;
            }
        }
    }
    let mut body = vec![0u8; content_length];
    if !body.is_empty() && reader.read_exact(&mut body).is_err() {
        respond(&mut stream, 400, "application/json",
                "{\"error\":\"truncated body\"}");
        return;
    }
    let body_text = String::from_utf8_lossy(&body).to_string();

    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), parse_query(q)),
        None => (target.clone(), HashMap::new()),
    };

    let (status, content_type, payload) = route(
        &method, &path, &query, &body_text, &shared, &watcher, started);
    respond(&mut stream, status, content_type, &payload);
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
            // Never block a refresh behind a long index/goal holding
            // the index mutex: serve the last computed status (marked
            // busy) until the lock frees.
            match shared.try_lock() {
                Ok(idx) => {
                    let w = watcher.lock().unwrap().clone();
                    let status = status_json(&idx, started, &w);
                    if let Ok(mut w) = watcher.lock() {
                        w.cached_status = Some(status.clone());
                    }
                    json_ok(status)
                }
                Err(_) => {
                    let cached = watcher.lock().ok()
                        .and_then(|w| w.cached_status.clone());
                    match cached {
                        Some(Value::Obj(mut fields)) => {
                            fields.insert("busy".to_string(), Value::Bool(true));
                            json_ok(Value::Obj(fields))
                        }
                        _ => json_ok(Value::obj(vec![
                            ("version", Value::s(VERSION)),
                            ("busy", Value::Bool(true)),
                            ("documents", Value::n(0.0)),
                            ("chunks", Value::n(0.0)),
                            ("tokens", Value::n(0.0)),
                            ("roots", Value::Arr(Vec::new())),
                            ("sessions", Value::n(sessions_cached() as f64)),
                            ("audit_entries", Value::n(audit_entries_cached() as f64)),
                        ])),
                    }
                }
            }
        }
        ("GET", "/api/documents") => {
            let idx = shared.lock().unwrap();
            json_ok(documents_json(&idx))
        }
        ("GET", "/api/search") => {
            let q = query.get("q").cloned().unwrap_or_default();
            let limit: usize = query.get("limit").and_then(|v| v.parse().ok()).unwrap_or(12);
            let idx = shared.lock().unwrap();
            let dq = dense_query_for(&idx, &q);
            let hits = idx.search_hits_dense(&q, limit, dq.as_deref());
            json_ok(search_json(&idx, &hits))
        }
        ("GET", "/api/pack") => json_ok(pack_json()),
        ("GET", "/api/doctor") => {
            let idx = shared.lock().unwrap();
            json_ok(doctor_json(&doctor(&idx)))
        }
        ("GET", "/api/audit") => {
            let limit: usize = query.get("limit").and_then(|v| v.parse().ok())
                .unwrap_or(50).min(1000);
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
        ("POST", "/api/cancel") => {
            request_cancel();
            json_ok(Value::obj(vec![("cancelled", Value::Bool(true))]))
        }
        ("POST", "/api/index") => {
            let Ok(v) = foldmark_core::json::parse(body) else {
                return (400, "application/json", "{\"error\":\"bad json\"}".into());
            };
            let Some(path) = v.get("path").and_then(|x| x.as_str()) else {
                return (400, "application/json", "{\"error\":\"path required\"}".into());
            };
            if !Path::new(path).exists() {
                return (400, "application/json",
                    "{\"error\":\"that folder does not exist — check the path and try again\"}".into());
            }
            INDEX_CANCEL.store(false, std::sync::atomic::Ordering::Relaxed);
            let mut idx = shared.lock().unwrap();
            let mut stats = idx.index_path_with(Path::new(path), &IndexOptions {
                low_memory: false,
                cancel: Some(cancel_flag(&INDEX_CANCEL)),
            });
            let save_error = save_index_if_needed(&mut idx, &stats, false);
            if let Some(e) = &save_error { stats.warnings.push(e.clone()); }
            let body = Value::obj(vec![
                ("indexed", Value::n(stats.indexed as f64)),
                ("skipped", Value::n(stats.skipped as f64)),
                ("unchanged", Value::n(stats.unchanged as f64)),
                ("removed", Value::n(stats.removed as f64)),
                ("documents", Value::n(stats.documents as f64)),
                ("chunks", Value::n(stats.chunks as f64)),
                ("tokens", Value::n(stats.tokens as f64)),
                ("ms", Value::n(stats.ms as f64)),
                ("cancelled", Value::Bool(stats.cancelled)),
                ("ocr_missing", Value::n(stats.ocr_missing as f64)),
                ("warnings", warnings_json(&stats.warnings)),
                ("warnings_overflow", Value::n(stats.warnings_overflow as f64)),
                ("completeness", completeness_json(&stats.completeness())),
                ("save_error", save_error.clone().map(Value::s)
                    .unwrap_or(Value::Null)),
            ]);
            if save_error.is_some() {
                (500, "application/json", body.to_string_compact())
            } else { json_ok(body) }
        }
        ("POST", "/api/goal") | ("POST", "/api/export") => {
            let Ok(v) = foldmark_core::json::parse(body) else {
                return (400, "application/json", "{\"error\":\"bad json\"}".into());
            };
            let goal = v.get("goal").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let budget = match v.get("budget") {
                None => 8000usize,
                Some(x) => match x.as_f64()
                    .or_else(|| x.as_str().and_then(|t| t.trim().parse::<f64>().ok())) {
                    Some(n) if n >= 0.0 => n as usize,
                    _ => return (400, "application/json",
                        "{\"error\":\"budget must be a non-negative number\"}".into()),
                },
            };
            let model = v.get("model").and_then(|x| x.as_str()).unwrap_or("any").to_string();
            let session_id = v.get("session_id").and_then(|x| x.as_str())
                .filter(|s| !s.is_empty()).map(|s| s.to_string());
            let profile = v.get("model_profile").and_then(|x| x.as_str())
                .and_then(ModelProfile::parse);
            let idx = shared.lock().unwrap();
            let mode = v.get("mode").and_then(|x| x.as_str()).unwrap_or("goal");
            if mode == "convert" || mode == "optimize" {
                // Real Convert/Optimize engine over the indexed corpus,
                // cited by document (audit 2026-12-19: UI modes were
                // previously Goal with synthetic text).
                let excluded: std::collections::HashSet<String> =
                    v.str_list("exclude").into_iter().collect();
                let mut corpus = String::new();
                // B1-c: partial-extraction warnings of included
                // documents travel with corpus convert/optimize.
                let mut corpus_warnings: Vec<String> = Vec::new();
                for doc in idx.documents.iter().filter(|d| !excluded.contains(&d.id)) {
                    corpus_warnings.extend(doc.warnings.iter().cloned());
                    corpus.push_str(&format!("\n\n## {} ({})\n", mask_secrets(&doc.title), mask_secrets(&doc.path)));
                    for chunk in idx.chunks.iter().filter(|c| c.doc_id == doc.id) {
                        corpus.push_str(&chunk.text);
                        corpus.push_str("\n");
                    }
                }
                let prof = profile.unwrap_or(ModelProfile::Generic);
                if mode == "convert" {
                    let mut r = modes::convert_text("indexed-corpus.md", "markdown", &corpus, prof, true);
                    r.warnings.splice(0..0, corpus_warnings.iter().cloned());
                    r.completeness = foldmark_core::loss::Completeness::
                        from_warnings(&r.warnings);
                    let mut corpus_preservation =
                        modes::preservation_report(&corpus, &r.markdown);
                    if !r.completeness.is_complete() {
                        modes::invalidate_preservation(
                            &mut corpus_preservation,
                            "indexed corpus contains partially-extracted documents");
                    }
                    let package = artifact_text(&r.markdown, &r.warnings,
                        &r.completeness, None, prof);
                    return json_ok(Value::obj(vec![
                        ("package", Value::s(package)),
                        ("used", Value::n(r.tokens.tokens as f64)),
                        ("budget", Value::n(budget as f64)),
                        ("mode", Value::s("convert")),
                        ("evidence", Value::Arr(vec![])),
                        ("omitted", Value::Arr(vec![])),
                        ("warnings", warnings_json(&r.warnings)),
                        ("completeness", completeness_json(&r.completeness)),
                        ("confidence", if r.completeness.is_complete() {
                            Value::n(1.0) } else { Value::Null }),
                        ("confidence_label", Value::s(
                            if r.completeness.is_complete() { "high" }
                            else { "unknown" })),
                        ("insufficient_evidence", Value::Bool(
                            idx.documents.is_empty()
                            || !r.completeness.is_complete())),
                        ("receipt", Value::obj(vec![
                            ("saved_tokens", Value::n(0.0)),
                            ("masked_count", Value::n(r.masked_count as f64)),
                            ("engine", Value::s("convert engine (indexed corpus)")),
                            ("model_profile", Value::s(prof.id())),
                            ("margin_pct", Value::n(prof.margin() * 100.0)),
                        ])),
                        ("preservation", preservation_json(&corpus_preservation)),
                    ]));
                }
                let opts = modes::OptimizeOptions {
                    profile: prof, budget: Some(budget), mask: true,
                    allow_protected_changes: false, low_memory: false, cancel: None,
                };
                let mut r = modes::optimize_text("indexed-corpus.md", "markdown", &corpus, &opts);
                if !foldmark_core::loss::Completeness::
                    from_warnings(&corpus_warnings).is_complete() {
                    modes::invalidate_preservation(&mut r.preservation,
                        "indexed corpus contains partially-extracted documents");
                }
                r.warnings.splice(0..0, corpus_warnings.iter().cloned());
                r.refresh_completeness();
                let package = artifact_text(&r.output, &r.warnings,
                    &r.completeness, Some(budget), prof);
                return json_ok(Value::obj(vec![
                    ("package", Value::s(package)),
                    ("used", Value::n(r.after.tokens as f64)),
                    ("budget", Value::n(budget as f64)),
                    ("mode", Value::s("optimize")),
                    ("evidence", Value::Arr(vec![])),
                    ("omitted", Value::Arr(r.omitted_sections.iter().map(|s| Value::obj(vec![
                        ("citation", Value::s(s.clone())),
                        ("reason", Value::s("omitted by optimize budget")),
                        ("tokens", Value::n(0.0)), ("score", Value::n(0.0)),
                        ("title", Value::s("")), ("chunk_id", Value::s("")),
                    ])).collect())),
                    ("warnings", warnings_json(&r.warnings)),
                    ("completeness", completeness_json(&r.completeness)),
                    ("confidence", if r.completeness.is_complete() {
                        Value::n(1.0) } else { Value::Null }),
                    ("confidence_label", Value::s(
                        if r.completeness.is_complete() { "high" }
                        else { "unknown" })),
                    ("insufficient_evidence", Value::Bool(
                        idx.documents.is_empty()
                        || !r.completeness.is_complete())),
                    ("receipt", Value::obj(vec![
                        ("saved_tokens", Value::n(
                            r.before.tokens.saturating_sub(r.after.tokens) as f64)),
                        ("masked_count", Value::n(r.masked_count as f64)),
                        ("engine", Value::s("optimize engine (representation selection)")),
                        ("model_profile", Value::s(prof.id())),
                        ("margin_pct", Value::n(prof.margin() * 100.0)),
                    ])),
                    ("preservation", preservation_json(&r.preservation)),
                ]));
            }
            GOAL_CANCEL.store(false, std::sync::atomic::Ordering::Relaxed);
            let intent_override = v.get("intent").and_then(|x| x.as_str())
                .map(|s| s.to_string());
            let (result, _sid) = run_goal_profile_intent(&idx, &goal, budget, &model,
                v.str_list("pin"), v.str_list("exclude"), session_id, "api", profile,
                intent_override);
            if path == "/api/export" {
                json_ok(Value::obj(vec![
                    ("filename", Value::s("foldmark-package.md")),
                    ("package", Value::s(result.package_markdown.clone())),
                    ("used", Value::n(result.used_tokens as f64)),
                    ("budget", Value::n(result.budget_tokens as f64)),
                    ("warnings", warnings_json(&result.warnings)),
                    ("completeness", completeness_json(&result.completeness)),
                    ("manifest", Value::obj(vec![
                        ("sha256", Value::s(result.manifest_sha256.clone())),
                    ])),
                ]))
            } else {
                json_ok(goal_json_value(&result))
            }
        }
        ("GET", "/api/support") => {
            let entries = support::load_queue(&support::queue_path());
            json_ok(Value::obj(vec![("entries",
                Value::Arr(entries.iter().map(support::entry_to_json).collect()))]))
        }
        ("POST", "/api/support") => {
            let Ok(v) = foldmark_core::json::parse(body) else {
                return (400, "application/json", "{\"error\":\"bad json\"}".into());
            };
            let message = v.get("message").and_then(|x| x.as_str()).unwrap_or("");
            if message.trim().is_empty() {
                return (400, "application/json", "{\"error\":\"message required\"}".into());
            }
            let entry = support::new_entry(
                v.get("kind").and_then(|x| x.as_str()).unwrap_or("bug"),
                v.get("platform").and_then(|x| x.as_str()).unwrap_or("web"),
                VERSION, message);
            match support::add_to_queue(&support::queue_path(), entry) {
                Ok((e, dup)) => json_ok(Value::obj(vec![
                    ("id", Value::s(e.id)), ("duplicate", Value::Bool(dup)),
                    ("priority", Value::s(e.priority)),
                    ("redacted_count", Value::n(e.redacted_count as f64)),
                    ("note", Value::s("queued locally; nothing sent")),
                ])),
                Err(e) => (500, "application/json",
                    Value::obj(vec![("error", Value::s(e))]).to_string_compact()),
            }
        }
        ("GET", "/api/image") => {
            let Some(path) = query.get("path") else {
                return (400, "application/json", "{\"error\":\"path required\"}".into());
            };
            match std::fs::read(path) {
                Ok(bytes) => json_ok(image_plan_json(
                    &media::plan_image(path, &bytes, ModelProfile::Generic, true))),
                Err(e) => (404, "application/json",
                    Value::obj(vec![("error", Value::s(e.to_string()))]).to_string_compact()),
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

/// Strict MCP numeric argument (wave2): budget:"50" silently
/// became 8000, budget:-5 an empty package, budget:1e30 an
/// overflowing receipt. Present-but-invalid is a loud tool error.
fn mcp_usize(args: &Value, key: &str, default: Option<usize>,
             max: usize) -> Result<Option<usize>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Num(n)) if n.is_finite() && n.fract() == 0.0
            && *n >= 0.0 && *n <= max as f64 => Ok(Some(*n as usize)),
        Some(_) => Err(format!(
            "invalid {key}: must be an integer between 0 and {max}")),
    }
}

fn index_stamp() -> Option<(std::time::SystemTime, u64)> {
    std::fs::metadata(data_dir().join("index.fm9")).ok()
        .and_then(|m| m.modified().ok().map(|t| (t, m.len())))
}

fn mcp() {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut idx = Index::load();
    let mut stamp = index_stamp();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() { continue; }
        // Protocol strictness (wave2): invalid JSON was silently
        // skipped (client hangs); notifications got error replies.
        let req = match foldmark_core::json::parse(&line) {
            Ok(v) => v,
            Err(_) => {
                let err = Value::obj(vec![
                    ("jsonrpc", Value::s("2.0")),
                    ("id", Value::Null),
                    ("error", Value::obj(vec![
                        ("code", Value::n(-32700.0)),
                        ("message", Value::s("parse error")),
                    ])),
                ]);
                let _ = writeln!(stdout, "{}", err.to_string_compact());
                let _ = stdout.flush();
                continue;
            }
        };
        let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");
        // Notifications (no id, or notifications/*) never get a reply.
        if req.get("id").is_none() || method.starts_with("notifications/") {
            continue;
        }
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        if method.is_empty() {
            let err = Value::obj(vec![
                ("jsonrpc", Value::s("2.0")),
                ("id", id),
                ("error", Value::obj(vec![
                    ("code", Value::n(-32600.0)),
                    ("message", Value::s("invalid request: missing method")),
                ])),
            ]);
            let _ = writeln!(stdout, "{}", err.to_string_compact());
            let _ = stdout.flush();
            continue;
        }
        let params = req.get("params").cloned().unwrap_or(Value::Null);
        // Stale index (wave2): external CLI indexing while the
        // server runs was invisible (silent empty hits). Reload
        // when the index file changed under us.
        if method == "tools/call" {
            let tool = params.get("name").and_then(|v| v.as_str())
                .unwrap_or("");
            if matches!(tool, "foldmark_goal" | "foldmark_search"
                        | "foldmark_status" | "foldmark_doctor") {
                let now = index_stamp();
                if now != stamp {
                    idx = Index::load();
                    stamp = now;
                }
            }
        }
        let result = match method {
            "initialize" => Value::obj(vec![
                ("protocolVersion", Value::s(
                    match params.get("protocolVersion")
                        .and_then(|v| v.as_str()) {
                        Some(v @ ("2024-11-05" | "2025-03-26"
                                  | "2025-06-18")) => v.to_string(),
                        _ => "2024-11-05".to_string(),
                    })),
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
                tool_def("foldmark_pack_status",
                    "Pack status. 10.0 bundles a BERT runtime for two optional packs (MiniLM English, multilingual Urdu+English), pinned-hash verified. Without a pack, retrieval is core BM25 + concept vectors.",
                    vec![], vec![]),
                tool_def("foldmark_doctor",
                    "Index health report: integrity, migration state, masking self-test, pack status.",
                    vec![], vec![]),
                tool_def("foldmark_convert",
                    "Convert a local file to clean cited Markdown (no question needed). Secrets masked and counted.",
                    vec![("path", "string", "Absolute path to file")],
                    vec!["path"]),
                tool_def("foldmark_optimize",
                    "Optimize a local file for AI input: representation selection, dedup, optional budget, measured preservation.",
                    vec![("path", "string", "Absolute path to file"),
                         ("budget", "number", "Optional token budget")],
                    vec!["path"]),
                tool_def("foldmark_image_plan",
                    "Vision-token estimates per model family + resize plan + OCR/metadata text for a local image.",
                    vec![("path", "string", "Absolute path to image")],
                    vec!["path"]),
                tool_def("foldmark_vault_inspect",
                    "Inspect a shared vault bundle manifest (role, expiry, injection labels) without importing it.",
                    vec![("path", "string", "Absolute path to .fmvault file")],
                    vec!["path"]),
                tool_def("foldmark_support_add",
                    "Queue a complaint in the local private support queue (redacted first; nothing is transmitted).",
                    vec![("message", "string", "What happened"),
                         ("kind", "string", "bug|question|feature")],
                    vec!["message"]),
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
                        match mcp_usize(&args, "budget", Some(8000), 10_000_000) {
                            Err(e) => mcp_text(&e, true),
                            Ok(budget) => {
                                let model = args.get("model")
                                    .and_then(|v| v.as_str()).unwrap_or("mcp-agent");
                                let session_id = args.get("session_id")
                                    .and_then(|v| v.as_str())
                                    .filter(|s| !s.is_empty())
                                    .map(|s| s.to_string());
                                let (result, sid) = run_goal(&idx, goal,
                                    budget.unwrap(), model,
                                    args.str_list("pin"),
                                    args.str_list("exclude"),
                                    session_id, "mcp");
                                mcp_text(&mcp_goal_text(&result,
                                    sid.as_deref()), false)
                            }
                        }
                    }
                    "foldmark_search" => {
                        let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
                        match mcp_usize(&args, "limit", Some(10), 1000) {
                            Err(e) => mcp_text(&e, true),
                            Ok(limit) => {
                                let dq = dense_query_for(&idx, query);
                                let hits = idx.search_hits_dense(
                                    query, limit.unwrap(), dq.as_deref());
                                mcp_text(&search_json(&idx, &hits)
                                    .to_string_compact(),
                                    idx.load_error.is_some())
                            }
                        }
                    }
                    "foldmark_index" => {
                        let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                        let mut stats = idx.index_path(Path::new(path));
                        if let Some(e) = &stats.error {
                            mcp_text(&format!("Index failed: {e}"), true)
                        } else {
                        let save_error =
                            save_index_if_needed(&mut idx, &stats, false);
                        if let Some(e) = &save_error {
                            stats.warnings.push(e.clone());
                        }
                        stamp = index_stamp();
                        mcp_text(&(format!(
                            "Indexed {} new/changed, {} unchanged, {} skipped, {} removed. Now {} documents, {} chunks, ~{} tokens ({} ms). {}",
                            stats.indexed, stats.unchanged, stats.skipped, stats.removed,
                            stats.documents, stats.chunks, stats.tokens, stats.ms,
                            stats.completeness().status_line())
                            + &if stats.warnings.is_empty() { String::new() } else {
                                format!(" Warnings: {}",
                                    stats.warnings.iter()
                                        .map(|w| mask_secrets(w))
                                        .collect::<Vec<_>>().join(" | "))
                            }
                            + &if stats.warnings_overflow > 0 {
                                format!(" (+{} more warnings, overflow)",
                                        stats.warnings_overflow)
                            } else { String::new() }),
                            save_error.is_some())
                        }
                    }
                    "foldmark_status" => {
                        let watcher = WatcherState {
                            mode: "mcp (no daemon watcher)".into(),
                            last_scan_ms: 0, changed_files: 0, cached_status: None, last_error: None,
                        };
                        mcp_text(&status_json(&idx, Instant::now(), &watcher).to_string_compact(), false)
                    }
                    "foldmark_pack_status" => {
                        mcp_text(&pack_json().to_string_compact(), false)
                    }
                    "foldmark_doctor" => {
                        mcp_text(&doctor_json(&doctor(&idx)).to_string_compact(), false)
                    }
                    "foldmark_convert" => {
                        let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                        match read_capped_path(path) {
                            Ok(bytes) => match modes::convert_bytes(path, &bytes, ModelProfile::Generic, true) {
                                Ok(r) => mcp_text(&mcp_convert_text(&r), false),
                                Err(e) => mcp_text(&e, true),
                            },
                            Err(e) => mcp_text(&e, true),
                        }
                    }
                    "foldmark_optimize" => {
                        let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                        match mcp_usize(&args, "budget", None, 10_000_000) {
                            Err(e) => mcp_text(&e, true),
                            Ok(budget) => match read_capped_path(path) {
                                Ok(bytes) => match modes::optimize_bytes(path, &bytes,
                                    &modes::OptimizeOptions { profile: ModelProfile::Generic, budget, mask: true, ..Default::default() }) {
                                    Ok(r) => mcp_text(&mcp_optimize_text(&r), false),
                                    Err(e) => mcp_text(&e, true),
                                },
                                Err(e) => mcp_text(&e, true),
                            },
                        }
                    }
                    "foldmark_image_plan" => {
                        let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                        match std::fs::read(path) {
                            Ok(bytes) => mcp_text(&image_plan_json(
                                &media::plan_image(path, &bytes, ModelProfile::Generic, true))
                                .to_string_compact(), false),
                            Err(e) => mcp_text(&format!("cannot read {}: {e}", mask_secrets(path)), true),
                        }
                    }
                    "foldmark_vault_inspect" => {
                        let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                        match std::fs::read_to_string(path) {
                            Ok(bundle) => match vault::inspect_vault(&bundle) {
                                Ok(m) => mcp_text(&format!(
                                    "Vault '{}' (UNAUTHENTICATED manifest — verified only on import): role {}, {}, {} documents ({} incomplete), {} chunks, ~{} tokens, expired={}, injection-flagged: {}",
                                    m.name, m.role.label(),
                                    if m.encrypted { "encrypted" } else { "signed only, NOT private" },
                                    m.documents,
                                    m.incomplete_docs.map(|n| n.to_string())
                                        .unwrap_or_else(|| "unknown".into()),
                                    m.chunks, m.tokens, m.expired(),
                                    m.injection_flagged_docs.join("; ")), false),
                                Err(e) => mcp_text(&e, true),
                            },
                            Err(e) => mcp_text(&format!("cannot read {}: {e}", mask_secrets(path)), true),
                        }
                    }
                    "foldmark_support_add" => {
                        let message = args.get("message").and_then(|v| v.as_str()).unwrap_or("");
                        let entry = support::new_entry(
                            args.get("kind").and_then(|v| v.as_str()).unwrap_or("bug"),
                            "mcp", VERSION, message);
                        match support::add_to_queue(&support::queue_path(), entry) {
                            Ok((e, dup)) => mcp_text(&format!(
                                "{} {} priority {} redacted {} — queued locally, nothing transmitted.",
                                if dup { "already queued" } else { "queued" },
                                e.id, e.priority, e.redacted_count), false),
                            Err(e) => mcp_text(&e, true),
                        }
                    }
                    "foldmark_audit" => {
                        match mcp_usize(&args, "limit", Some(20), 10000) {
                            Err(e) => mcp_text(&e, true),
                            Ok(limit) => mcp_text(
                                &audit_json(limit.unwrap()).to_string_compact(),
                                false),
                        }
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

/// MCP warning lines. An MCP consumer is the primary AI surface:
/// extraction warnings (zip:partial-loss above all) must travel
/// with the text, never be discarded while the body is returned
/// as plain success (B1-b).
fn mcp_warnings_suffix(warnings: &[String]) -> String {
    let mut out = String::new();
    for w in warnings {
        // a warning must not be able to close its own comment
        out.push_str(&format!(
            "\n<!-- foldmark warning: {} -->",
            mask_secrets(w).replace("-->", "-- >")));
    }
    out
}

fn mcp_convert_text(r: &modes::ConvertResult) -> String {
    format!("{}{}\n<!-- foldmark convert: {} tokens, {} masked, {} -->",
        r.markdown, mcp_warnings_suffix(&r.warnings),
        r.tokens.tokens, r.masked_count, r.completeness.status_line())
}

/// MCP goal text whose FULL token upper bound (package + warnings
/// + receipt + completeness) fits the budget (PAR03: appending a
/// receipt JSON after a budget-sized package measured 429 tokens
/// against a 100 budget). Compact receipt; if still over, the
/// package body is trimmed at a char boundary and the trim is
/// labelled Incomplete — the bound is never silently exceeded.
fn mcp_goal_text(result: &GoalResult, sid: Option<&str>) -> String {
    let budget = result.budget_tokens;
    let mut footer = String::new();
    for w in &result.warnings {
        footer.push_str(&format!("\n<!-- foldmark warning: {} -->",
            mask_secrets(w).replace("-->", "-- >")));
    }
    footer.push_str(&format!(
        "\n<!-- foldmark receipt: used {} of {} tokens, confidence {} ({:.0}% terms), sha256 {}, {}{} -->\n",
        result.used_tokens, budget, result.confidence_label,
        result.confidence * 100.0,
        &result.manifest_sha256[..result.manifest_sha256.len().min(12)],
        result.completeness.status_line(),
        sid.map(|id| format!(", session {id}")).unwrap_or_default()));
    let mut text = format!("{}{}", result.package_markdown, footer);
    if tokens::count_tokens(&text, ModelProfile::Generic).upper_bound <= budget {
        return text;
    }
    // Trim body, keep footer (warnings/completeness must travel).
    let note = "\n[Foldmark MCP: package trimmed so package+warnings+receipt fit the budget; completeness=incomplete]\n";
    let mut body = result.package_markdown.clone();
    loop {
        text = format!("{body}{note}{footer}");
        if tokens::count_tokens(&text, ModelProfile::Generic).upper_bound <= budget
            || body.is_empty() {
            break;
        }
        let mut cut = body.len() * 3 / 4;
        if cut == body.len() { cut = body.len().saturating_sub(1); }
        while cut > 0 && !body.is_char_boundary(cut) { cut -= 1; }
        body.truncate(cut);
    }
    if tokens::count_tokens(&text, ModelProfile::Generic).upper_bound > budget {
        // Footer alone exceeds a tiny budget: stub naming the loss.
        let mut stub = format!(
            "[Foldmark MCP: budget {budget} too small for package+warnings+receipt; {} warning(s), completeness=incomplete]\n",
            result.warnings.len());
        while !stub.is_empty()
            && tokens::count_tokens(&stub, ModelProfile::Generic).upper_bound > budget {
            let mut cut = stub.len() * 3 / 4;
            if cut == stub.len() { cut = stub.len().saturating_sub(1); }
            while cut > 0 && !stub.is_char_boundary(cut) { cut -= 1; }
            stub.truncate(cut);
        }
        return stub;
    }
    text
}

fn mcp_optimize_text(r: &modes::OptimizeResult) -> String {
    // Preservation is unknown (None) on partial extraction: never
    // print the legacy preserved_pct 100.0% for a document whose
    // missing entries were never measured (B1-b).
    let preservation = match r.preservation.overall_retention_pct {
        Some(p) => format!("{p:.1}%"),
        None => "unknown (extraction incomplete or nothing protected detected)".to_string(),
    };
    format!("{}{}\n<!-- foldmark optimize: {} -> {} tokens ({:.1}% reduction), preservation {}, {}, actions: {} -->",
        r.output, mcp_warnings_suffix(&r.warnings),
        r.before.tokens, r.after.tokens, r.reduction_pct,
        preservation, r.completeness.status_line(), r.actions.join("; "))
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

// ---------- 10.0 commands: vault / support / image ----------

fn passphrase_from(args: &[String]) -> Option<String> {
    // Passphrases come from an env var, never argv (shell history).
    flag(args, "--passphrase-env").and_then(|var| std::env::var(var).ok())
        .filter(|p| !p.is_empty())
}

fn cli_vault(args: &[String]) {
    let sub = args.get(1).map(|s| s.as_str()).unwrap_or("");
    match sub {
        "export" => {
            let Some(file) = args.get(2) else {
                eprintln!("Usage: foldmark vault export <file.fmvault> [--name N] [--role viewer|editor|admin] [--expires-days N] [--passphrase-env VAR]");
                std::process::exit(2);
            };
            let idx = Index::load();
            if idx.documents.is_empty() {
                eprintln!("Nothing indexed yet; index a folder before exporting a vault.");
                std::process::exit(3);
            }
            let role = flag(args, "--role").unwrap_or_else(|| "viewer".into());
            let Some(role) = vault::Role::parse(&role) else {
                eprintln!("Unknown role {role} (viewer|editor|admin)");
                std::process::exit(2);
            };
            let name = flag(args, "--name").unwrap_or_else(|| "vault".into());
            let expires: u64 = flag(args, "--expires-days")
                .and_then(|v| v.parse().ok()).unwrap_or(0);
            let pass = passphrase_from(args);
            let exp = match vault::export_vault(&idx, &name, role, expires, pass.as_deref()) {
                Ok(e) => e,
                Err(e) => { eprintln!("{e}"); std::process::exit(6); }
            };
            if let Err(e) = std::fs::write(file, &exp.bundle_json) {
                eprintln!("Could not write {file}: {e}");
                std::process::exit(6);
            }
            println!("Vault '{}' exported to {} — {} documents, {} chunks, ~{} tokens, role {}, {}.",
                name, file, exp.manifest.documents, exp.manifest.chunks,
                exp.manifest.tokens, role.label(),
                if exp.manifest.encrypted {
                    "encrypted with passphrase (ChaCha20+HMAC-SHA256)"
                } else {
                    "integrity-signed only — NOT private (set --passphrase-env to encrypt)"
                });
            if !exp.manifest.injection_flagged_docs.is_empty() {
                println!("Injection-flagged documents in manifest: {}",
                    exp.manifest.injection_flagged_docs.join("; "));
            }
        }
        "inspect" => {
            let Some(file) = args.get(2) else {
                eprintln!("Usage: foldmark vault inspect <file.fmvault> [--json]");
                std::process::exit(2);
            };
            let bundle = std::fs::read_to_string(file).unwrap_or_else(|e| {
                eprintln!("Could not read {file}: {e}"); std::process::exit(1);
            });
            match vault::inspect_vault(&bundle) {
                Ok(m) => {
                    if has_flag(args, "--json") {
                        println!("{}", Value::obj(vec![
                            ("name", Value::s(m.name.clone())),
                            ("role", Value::s(m.role.label())),
                            ("encrypted", Value::Bool(m.encrypted)),
                            ("expired", Value::Bool(m.expired())),
                            ("expires_secs", Value::n(m.expires_secs as f64)),
                            ("documents", Value::n(m.documents as f64)),
                            ("incomplete_docs", m.incomplete_docs
                                .map(|n| Value::n(n as f64))
                                .unwrap_or(Value::Null)),
                            ("chunks", Value::n(m.chunks as f64)),
                            ("tokens", Value::n(m.tokens as f64)),
                            ("doc_titles", Value::Arr(m.doc_titles.iter().cloned().map(Value::s).collect())),
                            ("injection_flagged_docs", Value::Arr(m.injection_flagged_docs.iter().cloned().map(Value::s).collect())),
                            ("authenticated", Value::Bool(m.authenticated)),
                        ]).to_string_compact());
                    } else {
                        println!("Vault '{}' (manifest UNAUTHENTICATED until import verifies it) — role {}, {}, {} documents ({} incomplete), {} chunks, ~{} tokens{}",
                            m.name, m.role.label(),
                            if m.encrypted { "encrypted" } else { "signed only, NOT private" },
                            m.documents,
                            m.incomplete_docs.map(|n| n.to_string())
                                .unwrap_or_else(|| "unknown".into()),
                            m.chunks, m.tokens,
                            if m.expired() { ", EXPIRED" } else { "" });
                        for t in &m.doc_titles { println!("  - {t}"); }
                        for f in &m.injection_flagged_docs {
                            println!("  ! injection-flagged: {f}");
                        }
                    }
                }
                Err(e) => { eprintln!("{e}"); std::process::exit(1); }
            }
        }
        "import" => {
            let Some(file) = args.get(2) else {
                eprintln!("Usage: foldmark vault import <file.fmvault> [--passphrase-env VAR]");
                std::process::exit(2);
            };
            let bundle = std::fs::read_to_string(file).unwrap_or_else(|e| {
                eprintln!("Could not read {file}: {e}"); std::process::exit(1);
            });
            let mut idx = Index::load();
            match vault::import_vault(&mut idx, &bundle, passphrase_from(args).as_deref()) {
                Ok((docs, chunks, m)) => {
                    ensure_embeddings(&mut idx);
                    if let Err(e) = idx.save() {
                        eprintln!("ERROR: save_failed: imported vault could not be persisted ({e}); import is NOT saved (incomplete)");
                        std::process::exit(6);
                    }
                    println!("Imported vault '{}' (role {}): {} documents ({} incomplete), {} chunks merged with vault provenance. Imported content is untrusted; injection labels apply.",
                        m.name, m.role.label(), docs,
                        m.incomplete_docs.map(|n| n.to_string())
                            .unwrap_or_else(|| "unknown".into()),
                        chunks);
                }
                Err(e) => { eprintln!("{e}"); std::process::exit(1); }
            }
        }
        _ => {
            eprintln!("Usage: foldmark vault export|inspect|import ...");
            std::process::exit(2);
        }
    }
}

fn cli_support(args: &[String]) {
    let sub = args.get(1).map(|s| s.as_str()).unwrap_or("list");
    let path = support::queue_path();
    match sub {
        "add" => {
            let Some(message) = args.get(2) else {
                eprintln!("Usage: foldmark support add \"<message>\" [--kind bug|question|feature] [--platform P]");
                std::process::exit(2);
            };
            let entry = support::new_entry(
                &flag(args, "--kind").unwrap_or_else(|| "bug".into()),
                &flag(args, "--platform").unwrap_or_else(|| std::env::consts::OS.into()),
                VERSION, message);
            match support::add_to_queue(&path, entry) {
                Ok((e, dup)) => println!(
                    "{} {} (priority {}, redacted {} span(s)) — queued locally at {}. Nothing has been sent; export and send it however you choose.",
                    if dup { "Already queued as" } else { "Queued" },
                    e.id, e.priority, e.redacted_count, path.display()),
                Err(e) => { eprintln!("Could not queue: {e}"); std::process::exit(6); }
            }
        }
        "list" => {
            let entries = support::load_queue(&path);
            if has_flag(args, "--json") {
                println!("{}", Value::obj(vec![("entries",
                    Value::Arr(entries.iter().map(support::entry_to_json).collect()))])
                    .to_string_compact());
                return;
            }
            if entries.is_empty() {
                println!("Support queue is empty ({}).", path.display());
            }
            for e in &entries {
                println!("{} [{}] {} {} — {}", e.id, e.status, e.priority, e.kind,
                    e.message.chars().take(90).collect::<String>());
            }
        }
        "export" => {
            let entries = support::load_queue(&path);
            let md = support::export_markdown(&entries);
            write_output(args, &md, format!("{} support entr(ies) exported (redacted locally)", entries.len()));
        }
        "done" | "sent" => {
            let Some(id) = args.get(2) else {
                eprintln!("Usage: foldmark support {sub} <id>");
                std::process::exit(2);
            };
            match support::set_status(&path, id, sub) {
                Ok(true) => println!("{id} marked {sub}."),
                Ok(false) => { eprintln!("No queue entry {id}"); std::process::exit(1); }
                Err(e) => { eprintln!("{e}"); std::process::exit(6); }
            }
        }
        _ => {
            eprintln!("Usage: foldmark support add|list|export|done|sent ...");
            std::process::exit(2);
        }
    }
}

fn image_plan_json(plan: &media::ImagePlan) -> Value {
    Value::obj(vec![
        ("name", Value::s(plan.name.clone())),
        ("format", Value::s(plan.format.clone())),
        ("width", Value::n(plan.width as f64)),
        ("height", Value::n(plan.height as f64)),
        ("bytes", Value::n(plan.bytes as f64)),
        ("vision_estimates", Value::Arr(plan.estimates.iter().map(|e| Value::obj(vec![
            ("family", Value::s(e.family)),
            ("tokens", Value::n(e.tokens as f64)),
            ("exact", Value::Bool(e.exact)),
            ("formula", Value::s(e.formula)),
        ])).collect())),
        ("resize_options", Value::Arr(plan.resize_options.iter().map(|o| Value::obj(vec![
            ("width", Value::n(o.width as f64)),
            ("height", Value::n(o.height as f64)),
            ("gpt_tokens", Value::n(o.gpt_tokens as f64)),
        ])).collect())),
        ("recommended", plan.recommended.as_ref().map(|o| Value::obj(vec![
            ("width", Value::n(o.width as f64)),
            ("height", Value::n(o.height as f64)),
            ("gpt_tokens", Value::n(o.gpt_tokens as f64)),
        ])).unwrap_or(Value::Null)),
        ("metadata_text", Value::s(plan.metadata_text.clone())),
        ("ocr_text", plan.ocr_text.clone().map(Value::s).unwrap_or(Value::Null)),
        ("ocr_status", Value::s(plan.ocr_status)),
        ("text_tokens", plan.text_tokens.map(|n| Value::n(n as f64)).unwrap_or(Value::Null)),
        ("advice", Value::Arr(plan.advice.iter().cloned().map(Value::s).collect())),
    ])
}

fn cli_image(args: &[String]) {
    let (name, bytes) = read_input_file_capped(args,
        "Usage: foldmark image <file> [--model-profile P] [--json] [--write-resized FILE]");
    let plan = media::plan_image(&name, &bytes, profile_flag(args), true);
    if let Some(out) = flag(args, "--write-resized") {
        // Explicit only, new file, never overwrite the original.
        // Without an image codec in core we write a plan sidecar and
        // say so — pretending to resize would be theatre.
        let sidecar = format!("{out}.foldmark-plan.md");
        let body = format!(
            "# Resize plan for {}\n\nOriginal: {}x{} ({} bytes)\nRecommended: {}\n\nFoldmark core has no image codec, so it did not rewrite pixels. \
             Resize with your image tool to the recommended size, or send the text representation below.\n\n{}\n",
            plan.name, plan.width, plan.height, plan.bytes,
            plan.recommended.as_ref().map(|o| format!("{}x{} (~{} GPT vision tokens)", o.width, o.height, o.gpt_tokens))
                .unwrap_or_else(|| "keep original size".into()),
            plan.advice.join("\n"));
        match std::fs::write(&sidecar, body) {
            Ok(()) => eprintln!("Wrote resize plan sidecar {sidecar} (no pixels rewritten; core has no image codec)."),
            Err(e) => { eprintln!("Could not write {sidecar}: {e}"); std::process::exit(6); }
        }
    }
    if has_flag(args, "--json") {
        println!("{}", image_plan_json(&plan).to_string_compact());
        return;
    }
    println!("{} — {}, {}x{} pixels, {} KB", plan.name, plan.format,
        plan.width, plan.height, plan.bytes / 1024);
    for e in &plan.estimates {
        println!("  vision {:<7} ~{} tokens (estimate; {})", e.family, e.tokens, e.formula);
    }
    if let Some(tt) = plan.text_tokens {
        println!("  text representation ~{tt} tokens (metadata/OCR)");
    }
    for o in &plan.resize_options {
        println!("  resize {}x{} -> ~{} GPT vision tokens", o.width, o.height, o.gpt_tokens);
    }
    for a in &plan.advice { println!("  {a}"); }
    if !plan.metadata_text.trim().is_empty() {
        println!("\nEmbedded metadata text:\n{}", plan.metadata_text);
    }
    if let Some(ocr) = &plan.ocr_text {
        println!("\nOCR text (local tesseract):\n{ocr}");
    }
}

#[cfg(test)]
mod index_perf_tests {
    use super::{embeddings_cover, goal_exit_code, goal_json_value,
                index_needs_save, mcp_convert_text, mcp_optimize_text};
    use foldmark_core::{embed, Index, IndexStats};

    #[test]
    fn goal_exit_code_empty_is_3_regardless_of_format() {
        // Empty index: 3 (same as search) even though --json still
        // prints a result; over-budget alone is 4; empty wins.
        assert_eq!(goal_exit_code(true, false), 3);
        assert_eq!(goal_exit_code(true, true), 3);
        assert_eq!(goal_exit_code(false, true), 4);
        assert_eq!(goal_exit_code(false, false), 0);
    }


    #[test]
    fn mcp_convert_optimize_surface_partial_loss_warnings() {
        // B1-b negative test: a pptx with an encrypted slide2 used
        // to return slide 1 only over MCP, isError:false, no
        // warning, and optimize claimed preservation 100.0%.
        fn crc32(data: &[u8]) -> u32 {
            let mut crc = 0xFFFF_FFFFu32;
            for &b in data {
                crc ^= b as u32;
                for _ in 0..8 {
                    crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 }
                          else { crc >> 1 };
                }
            }
            !crc
        }
        fn entry(name: &str, flags: u16, data: &[u8]) -> Vec<u8> {
            let mut v = Vec::new();
            v.extend_from_slice(b"PK\x03\x04");
            v.extend_from_slice(&20u16.to_le_bytes());
            v.extend_from_slice(&flags.to_le_bytes());
            v.extend_from_slice(&0u16.to_le_bytes());
            v.extend_from_slice(&[0u8; 4]);
            v.extend_from_slice(&crc32(data).to_le_bytes());
            v.extend_from_slice(&(data.len() as u32).to_le_bytes());
            v.extend_from_slice(&(data.len() as u32).to_le_bytes());
            v.extend_from_slice(&(name.len() as u16).to_le_bytes());
            v.extend_from_slice(&0u16.to_le_bytes());
            v.extend_from_slice(name.as_bytes());
            v.extend_from_slice(data);
            v
        }
        let mut pptx = entry("ppt/slides/slide1.xml", 0,
            b"<p:sld><a:t>Slide one numbers 42 and 17 here</a:t></p:sld>");
        pptx.extend(entry("ppt/slides/slide2.xml", 1, b"encrypted-slide"));
        let c = foldmark_core::modes::convert_bytes(
            "deck.pptx", &pptx,
            foldmark_core::tokens::ModelProfile::Generic, true).unwrap();
        let text = mcp_convert_text(&c);
        assert!(text.contains("Slide one"), "{text}");
        assert!(text.contains("zip:partial-loss") && text.contains("slide2.xml"),
            "MCP convert dropped the warning: {text}");
        assert!(text.contains("INCOMPLETE"), "{text}");
        let o = foldmark_core::modes::optimize_bytes(
            "deck.pptx", &pptx,
            &foldmark_core::modes::OptimizeOptions::default()).unwrap();
        let text = mcp_optimize_text(&o);
        assert!(text.contains("zip:partial-loss"), "MCP optimize dropped warning: {text}");
        assert!(text.contains("preservation unknown"),
            "MCP optimize must not claim a preservation % on partial input: {text}");
        assert!(!text.contains("preservation 100"),
            "false 100% preservation claim: {text}");
    }

    #[test]
    fn c1a_goal_json_preserved_pct_null_on_partial_or_omitted() {
        // Council C1a: preservation was measured evidence-vs-package
        // (trivially 100%) even when the source was partial or
        // chunks were omitted. It must be null (unknown) then.
        let mut idx = Index::new();
        idx.add_text_document_with_warnings("archive.zip", "markdown",
            "# Integrals\nThe integral of x squared is x cubed over three, value 42 and 17.",
            vec!["zip:partial-loss: 1 of 2 entries could not be extracted (lost=1/2)".into()]);
        let r = idx.goal("convert everything verbatim preserve everything",
                         8000, "gpt-4o", &[], &[]);
        let v = goal_json_value(&r);
        let pct = v.get("preservation")
            .and_then(|p| p.get("preserved_pct")).cloned();
        assert_eq!(pct, Some(foldmark_core::json::Value::Null),
            "partial goal preserved_pct must be null, got {pct:?}");
        // Retrieval with omitted chunks: also not 100%.
        let mut idx = Index::new();
        let mut body = String::new();
        for i in 0..40 {
            body.push_str(&format!(
                "## Section {i}\nTopic{i} zebra{i} value {} with several ordinary words making a real chunk of study text here.\n\n", i * 7));
        }
        idx.add_text_document("big.md", "markdown", &body);
        let r = idx.goal("zebra topic value", 600, "gpt-4o", &[], &[]);
        assert!(r.receipt.omitted_count > 0, "fixture must omit");
        let v = goal_json_value(&r);
        let pct = v.get("preservation")
            .and_then(|p| p.get("preserved_pct")).cloned();
        assert_eq!(pct, Some(foldmark_core::json::Value::Null),
            "omitted-chunk goal preserved_pct must be null, got {pct:?}");
    }

    #[test]
    fn completeness_status_on_mcp_and_json_surfaces() {
        // Typed-ledger counterexamples (DESIGN-LOSS-LEDGER-A):
        // loss whose wording lacks "partial-loss"/"INCOMPLETE"
        // must still be marked incomplete on MCP, and JSON
        // surfaces must carry a machine completeness verdict
        // instead of forcing consumers to string-match warnings.
        // (a) sanitised characters in markdown convert
        let c = foldmark_core::modes::convert_bytes(
            "notes.md",
            "# Title\n\nReal content here \u{FFFD} more content follows.\n".as_bytes(),
            foldmark_core::tokens::ModelProfile::Generic, true).unwrap();
        assert!(!c.warnings.is_empty(), "fixture must warn: {:?}", c.warnings);
        let text = mcp_convert_text(&c);
        assert!(text.contains("completeness=incomplete"),
            "MCP convert sanitised loss not marked incomplete: {text}");
        // (b) empty input convert
        let c = foldmark_core::modes::convert_bytes(
            "empty.md", b"  \n",
            foldmark_core::tokens::ModelProfile::Generic, true).unwrap();
        let text = mcp_convert_text(&c);
        assert!(text.contains("completeness=incomplete"),
            "MCP convert empty input not marked incomplete: {text}");
        // (c) clean convert is explicitly complete
        let c = foldmark_core::modes::convert_bytes(
            "notes.md", b"# Title\n\nReal content here, nothing lost.\n",
            foldmark_core::tokens::ModelProfile::Generic, true).unwrap();
        let text = mcp_convert_text(&c);
        assert!(text.contains("completeness=complete"),
            "MCP convert clean input must say complete: {text}");
        // (d) optimize budget omission
        let doc = (0..60).map(|i| format!(
            "## Section {i}\n\nContent {i} with numbers {} and {} and enough prose to matter here.\n",
            i * 7 + 1, i * 13 + 2)).collect::<String>();
        let o = foldmark_core::modes::optimize_bytes(
            "big.md", doc.as_bytes(),
            &foldmark_core::modes::OptimizeOptions {
                budget: Some(300), ..Default::default() }).unwrap();
        assert!(!o.omitted_sections.is_empty()
            || o.warnings.iter().any(|w| w.contains("budget")),
            "fixture must omit: {:?} {:?}", o.omitted_sections, o.warnings);
        let text = mcp_optimize_text(&o);
        assert!(text.contains("completeness=incomplete"),
            "MCP optimize budget omission not marked incomplete: {text}");
        // (e) JSON surfaces carry completeness
        let mut idx = Index::new();
        idx.add_text_document("notes.md", "markdown",
            "# Congestion\nTCP congestion control uses slow start and \
             congestion avoidance to probe bottleneck bandwidth.\n");
        let hits = idx.search_hits_dense("congestion", 5, None);
        let sj = super::search_json(&idx, &hits).to_string_compact();
        assert!(sj.contains("\"completeness\""),
            "search JSON has no completeness verdict: {sj}");
        let dj = super::documents_json(&idx).to_string_compact();
        assert!(dj.contains("\"completeness\""),
            "documents JSON has no completeness verdict: {dj}");
        let (result, _sid) = super::run_goal(&idx, "congestion", 8000,
            "test", Vec::new(), Vec::new(), None, "test");
        let gj = super::goal_json_value(&result).to_string_compact();
        assert!(gj.contains("\"completeness\""),
            "goal JSON has no completeness verdict: {gj}");
    }

    #[test]
    fn save_only_when_state_changed() {
        let mut idx = Index::new();
        idx.loaded_from = "FM9".into();
        let noop = IndexStats::default();
        assert!(!index_needs_save(&idx, &noop, false),
            "incremental no-op must not rewrite the index file");
        let changed = IndexStats { changed: true, ..Default::default() };
        assert!(index_needs_save(&idx, &changed, false));
        assert!(index_needs_save(&idx, &noop, true),
            "new embeddings must be persisted");
        idx.loaded_from = "FM8 (read-only migration)".into();
        assert!(index_needs_save(&idx, &noop, false),
            "migration source must be persisted as FM9 once");
    }

    #[test]
    fn embeddings_cover_requires_every_chunk_and_model() {
        let mut idx = Index::new();
        idx.add_text_document("notes.md", "markdown",
            "# Congestion\nTCP congestion control uses slow start and \
             congestion avoidance to probe bottleneck bandwidth while \
             keeping queues short and latency low for other flows.\n");
        assert!(!idx.chunks.is_empty());
        assert!(!embeddings_cover(&idx, Some("model-a")),
            "no store covers nothing");
        let mut store = embed::EmbeddingStore::new("model-a", 4);
        for c in &idx.chunks {
            store.upsert(&c.id, &[1.0, 0.0, 0.0, 0.0]).unwrap();
        }
        idx.embeddings = Some(store);
        assert!(embeddings_cover(&idx, Some("model-a")));
        assert!(!embeddings_cover(&idx, Some("model-b")),
            "vectors from another model do not cover");
        // A chunk added after embedding is not covered.
        idx.add_text_document("more.md", "markdown",
            "# Pacing\nPacket pacing spreads transmissions evenly over \
             time to avoid bursts that overflow bottleneck queues and \
             inflate latency for competing flows sharing the link.\n");
        assert!(!embeddings_cover(&idx, Some("model-a")));
    }
}

#[cfg(test)]
mod http_guard_tests {
    use super::{host_is_loopback, origin_is_loopback, request_allowed};

    #[test]
    fn loopback_host_and_origin_only() {
        assert!(host_is_loopback("127.0.0.1:8765"));
        assert!(host_is_loopback("localhost:8765"));
        assert!(host_is_loopback("[::1]:8765"));
        assert!(!host_is_loopback("evil.example.com"));
        assert!(!host_is_loopback("127.0.0.1.evil.com"));
        assert!(origin_is_loopback("http://127.0.0.1:8765"));
        assert!(!origin_is_loopback("https://evil.example.com"));
        assert!(!origin_is_loopback("null"));
        // DNS rebinding: loopback IP but attacker Host
        assert!(request_allowed(Some("evil.example.com"), None, None).is_err());
        // cross-origin POST from a website
        assert!(request_allowed(Some("127.0.0.1:8765"),
                                Some("https://evil.example.com"), None).is_err());
        assert!(request_allowed(Some("127.0.0.1:8765"), None,
                                Some("cross-site")).is_err());
        // own UI and curl
        assert!(request_allowed(Some("127.0.0.1:8765"),
                                Some("http://127.0.0.1:8765"),
                                Some("same-origin")).is_ok());
        assert!(request_allowed(Some("localhost"), None, None).is_ok());
        assert!(request_allowed(None, None, None).is_err());
    }
}
