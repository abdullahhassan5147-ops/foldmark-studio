//! Foldmark 7.0 core engine.
//!
//! A living local context layer: incremental parallel indexing, hybrid
//! retrieval (BM25 + stemmed/synonym concept vectors + phrase/freshness
//! signals, MMR-diversified), stateful agent sessions with delta packages,
//! an audit log of every package handed out, and reproducible hashed
//! manifests. Local-first, zero external crates, one binary.

pub mod extract;
pub mod inflate;
pub mod json;
pub mod sha256;

use extract::{chunk_text, estimate_tokens, extract_text, kind_of, mask_secrets, stem, terms};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::UNIX_EPOCH;
#[cfg(not(target_arch = "wasm32"))]
use std::time::SystemTime;

pub const VERSION: &str = "7.0.0";
const SEMANTIC_DIMS: usize = 128;

#[derive(Clone, Debug)]
pub struct Chunk {
    pub id: String,
    pub doc_id: String,
    pub heading: String,
    pub text: String,
    pub tokens: usize,
    pub start_line: usize,
    /// (term, weighted frequency) sorted by term — compact, cache-friendly.
    pub term_freq: Vec<(String, u32)>,
    pub len_terms: usize,
    /// Hashed concept vector (stemmed terms + synonyms + trigrams), L2-normalised.
    pub vector: Vec<f32>,
    pub content_hash: String,
    /// Integer term ids (assigned at rebuild) for fast similarity merges.
    pub term_ids: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct Document {
    pub id: String,
    pub path: String,
    pub title: String,
    pub kind: String,
    pub bytes: u64,
    pub modified: u64,
    pub chunk_ids: Vec<String>,
    pub tokens: usize,
    pub pinned: bool,
}

#[derive(Default)]
pub struct Index {
    pub documents: Vec<Document>,
    pub chunks: Vec<Chunk>,
    pub roots: Vec<String>,
    df: HashMap<String, u32>,
    /// term -> [(chunk_index, weighted tf)]
    postings: HashMap<String, Vec<(u32, u32)>>,
    avg_len: f64,
    doc_pos: HashMap<String, usize>,
    /// concept name -> indexed terms carrying that concept (fast expansion)
    concept_terms: HashMap<String, Vec<String>>,
}

#[derive(Clone, Debug, Default)]
pub struct IndexStats {
    pub indexed: usize,
    pub skipped: usize,
    pub unchanged: usize,
    pub removed: usize,
    pub documents: usize,
    pub chunks: usize,
    pub tokens: usize,
    pub ms: u128,
}

fn hash_id(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

const SKIP_DIRS: &[&str] = &[
    ".git", "node_modules", "target", ".foldmark", ".foldmark6", ".foldmark7",
    "__pycache__", ".venv", "venv", ".idea", ".next", "vendor", ".svn", ".hg",
];
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

// ---------- privacy / ignore rules ----------

/// Per-folder rules from `.foldmarkignore` (one pattern per line, `#`
/// comments). Patterns match as: `*.ext`, `name*`, `*name*`, or a path
/// substring. Anything matching is never indexed.
#[derive(Clone, Default)]
pub struct IgnoreRules {
    patterns: Vec<String>,
}

impl IgnoreRules {
    pub fn load(root: &Path) -> IgnoreRules {
        let mut patterns = Vec::new();
        let base = if root.is_file() { root.parent().map(|p| p.to_path_buf()) } else { Some(root.to_path_buf()) };
        if let Some(base) = base {
            if let Ok(text) = std::fs::read_to_string(base.join(".foldmarkignore")) {
                for line in text.lines() {
                    let line = line.trim();
                    if !line.is_empty() && !line.starts_with('#') {
                        patterns.push(line.replace('\\', "/").to_ascii_lowercase());
                    }
                }
            }
        }
        IgnoreRules { patterns }
    }
    pub fn ignores(&self, path: &str) -> bool {
        if self.patterns.is_empty() { return false; }
        let p = path.replace('\\', "/").to_ascii_lowercase();
        let name = p.rsplit('/').next().unwrap_or(&p);
        self.patterns.iter().any(|pat| {
            if let Some(ext) = pat.strip_prefix("*.") {
                name.ends_with(&format!(".{ext}"))
            } else if let Some(prefix) = pat.strip_suffix('*') {
                name.starts_with(prefix) || p.contains(&format!("/{prefix}"))
            } else {
                p.contains(pat.as_str())
            }
        })
    }
}

// ---------- concept vectors (offline "semantic" signal) ----------

/// Small, hand-kept synonym/concept map. This is not an embedding model and
/// Foldmark does not pretend otherwise: it lets "car" find "vehicle",
/// "exam" find "viva", etc., entirely offline, in microseconds.
fn concepts(term: &str) -> &'static [&'static str] {
    match term {
        "car" | "vehicle" | "automobile" => &["vehicle"],
        "exam" | "viva" | "test" | "quiz" | "sessional" | "final" => &["assessment"],
        "homework" | "assignment" | "task" => &["assignment"],
        "lecture" | "class" | "lesson" => &["lecture"],
        "notes" | "note" | "summary" | "revision" => &["notes"],
        "code" | "program" | "software" | "script" => &["code"],
        "bug" | "error" | "fault" | "crash" => &["error"],
        "fast" | "speed" | "performance" | "latency" | "slow" => &["performance"],
        "price" | "cost" | "budget" | "money" | "expense" => &["money"],
        "buy" | "purchase" | "order" => &["buy"],
        "photo" | "picture" | "image" | "screenshot" => &["image"],
        "video" | "movie" | "film" | "episode" | "anime" => &["video"],
        "book" | "novel" | "chapter" | "reading" => &["book"],
        "database" | "sql" | "table" | "query" => &["database"],
        "network" | "tcp" | "udp" | "packet" | "protocol" => &["network"],
        "security" | "privacy" | "password" | "secret" => &["security"],
        "ai" | "model" | "llm" | "agent" | "chatbot" => &["ai"],
        "context" | "prompt" | "token" | "evidence" => &["context"],
        "file" | "document" | "folder" | "directory" => &["file"],
        "search" | "find" | "lookup" | "retriev" | "retrieval" => &["search"],
        "university" | "college" | "campus" | "semester" => &["university"],
        "teacher" | "professor" | "instructor" | "sir" => &["teacher"],
        "student" | "pupil" => &["student"],
        "health" | "doctor" | "medicine" | "hospital" => &["health"],
        "food" | "meal" | "recipe" | "cooking" => &["food"],
        "travel" | "trip" | "flight" | "hotel" | "journey" => &["travel"],
        "game" | "gaming" | "player" => &["game"],
        "music" | "song" | "album" => &["music"],
        "job" | "career" | "work" | "internship" => &["work"],
        "project" | "build" | "develop" | "development" => &["project"],
        _ => &[],
    }
}

fn hash_term(term: &str, seed: u64) -> u64 {
    let mut h = seed ^ 0xcbf29ce484222325;
    for b in term.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn concept_vector(term_freq: &[(String, u32)]) -> Vec<f32> {
    let mut v = vec![0f32; SEMANTIC_DIMS];
    let add = |v: &mut Vec<f32>, key: &str, weight: f32| {
        let h = hash_term(key, 0x9e3779b97f4a7c15);
        let idx = (h % SEMANTIC_DIMS as u64) as usize;
        let sign = if (h >> 63) == 1 { -1.0 } else { 1.0 };
        v[idx] += sign * weight;
    };
    for (term, tf) in term_freq {
        let w = 1.0 + (*tf as f32).ln();
        add(&mut v, term, w);
        for c in concepts(term) {
            add(&mut v, &format!("concept:{c}"), w * 1.4);
        }
        // character trigrams help identifiers / typos meet halfway
        let chars: Vec<char> = term.chars().collect();
        if chars.len() >= 5 {
            for win in chars.windows(3) {
                let tri: String = win.iter().collect();
                add(&mut v, &format!("tri:{tri}"), w * 0.18);
            }
        }
    }
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in v.iter_mut() { *x /= norm; }
    }
    v
}

fn query_vector(query_terms: &[String]) -> Vec<f32> {
    let tf: Vec<(String, u32)> = query_terms.iter().cloned().map(|t| (t, 2)).collect();
    concept_vector(&tf)
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

// ---------- indexing ----------

struct ProcessedFile {
    doc: Document,
    chunks: Vec<Chunk>,
}

fn process_file(path: &Path) -> Result<ProcessedFile, String> {
    let path_str = path.to_string_lossy().to_string();
    let kind = kind_of(&path_str).ok_or("unsupported")?;
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > MAX_FILE_BYTES || meta.len() == 0 { return Err("size".into()); }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let text = extract_text(kind, &path_str, &bytes)?;
    if text.trim().len() < 30 { return Err("empty".into()); }
    let doc_id = hash_id(&path_str);
    let title = title_of(path, &text, kind);
    let modified = meta.modified().ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs()).unwrap_or(0);
    let raw_chunks = chunk_text(&text, kind);
    if raw_chunks.is_empty() { return Err("no chunks".into()); }
    let mut chunk_ids = Vec::with_capacity(raw_chunks.len());
    let mut doc_tokens = 0usize;
    let mut chunks = Vec::with_capacity(raw_chunks.len());
    for (i, rc) in raw_chunks.into_iter().enumerate() {
        let masked = mask_secrets(&rc.text);
        let tokens = estimate_tokens(&masked);
        doc_tokens += tokens;
        let mut tf_map: HashMap<String, u32> = HashMap::new();
        let mut len = 0usize;
        for t in terms(&masked) { *tf_map.entry(t).or_insert(0) += 1; len += 1; }
        for t in terms(&rc.heading) { *tf_map.entry(t).or_insert(0) += 3; len += 3; }
        for t in terms(&title) { *tf_map.entry(t).or_insert(0) += 1; len += 1; }
        let mut term_freq: Vec<(String, u32)> = tf_map.into_iter().collect();
        term_freq.sort_by(|a, b| a.0.cmp(&b.0));
        let vector = concept_vector(&term_freq);
        let content_hash = sha256::sha256_hex(masked.as_bytes())[..16].to_string();
        let id = format!("{doc_id}#{i}");
        chunk_ids.push(id.clone());
        chunks.push(Chunk {
            id, doc_id: doc_id.clone(), heading: rc.heading, text: masked,
            tokens, start_line: rc.start_line, term_freq,
            len_terms: len.max(1), vector, content_hash, term_ids: Vec::new(),
        });
    }
    Ok(ProcessedFile {
        doc: Document {
            id: doc_id, path: path_str, title, kind: kind.to_string(),
            bytes: meta.len(), modified, chunk_ids, tokens: doc_tokens, pinned: false,
        },
        chunks,
    })
}

fn collect_files(path: &Path, rules: &IgnoreRules, out: &mut Vec<PathBuf>) {
    if path.is_file() {
        if kind_of(&path.to_string_lossy()).is_some() && !rules.ignores(&path.to_string_lossy()) {
            out.push(path.to_path_buf());
        }
        return;
    }
    let entries = match std::fs::read_dir(path) { Ok(e) => e, Err(_) => return };
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if SKIP_DIRS.contains(&name.as_str()) || (name.starts_with('.') && name.len() > 1) {
                continue;
            }
            dirs.push(p);
        } else if kind_of(&p.to_string_lossy()).is_some()
            && !rules.ignores(&p.to_string_lossy()) {
            out.push(p);
        }
    }
    for d in dirs { collect_files(&d, rules, out); }
}

fn title_of(path: &Path, text: &str, kind: &str) -> String {
    if matches!(kind, "markdown" | "text" | "document" | "ebook") {
        for line in text.lines().take(30) {
            let t = line.trim();
            if let Some(h) = t.strip_prefix("# ") {
                if !h.trim().is_empty() { return h.trim().chars().take(100).collect(); }
            }
        }
    }
    path.file_name().map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string())
}

/// Git context for a project root, read directly from `.git` (no git binary,
/// no shell). Returns (branch, last commit subject) when available.
pub fn git_context(root: &Path) -> Option<(String, String)> {
    let git = root.join(".git");
    let head = std::fs::read_to_string(git.join("HEAD")).ok()?;
    let branch = head.trim().strip_prefix("ref: refs/heads/")
        .map(|s| s.to_string())
        .unwrap_or_else(|| head.trim().chars().take(12).collect());
    let mut subject = String::new();
    if let Ok(log) = std::fs::read_to_string(git.join("logs/HEAD")) {
        if let Some(last) = log.lines().last() {
            if let Some((_, msg)) = last.split_once('\t') {
                subject = msg.trim().chars().take(120).collect();
            }
        }
    }
    Some((branch, subject))
}

impl Index {
    pub fn new() -> Index { Index::default() }
    pub fn total_tokens(&self) -> usize { self.chunks.iter().map(|c| c.tokens).sum() }

    /// Index a file or folder. Incremental: files whose size+mtime match
    /// the existing index are reused untouched (the common case for a
    /// living index), changed/new files are processed in parallel across
    /// CPU cores, deleted files drop out.
    pub fn index_path(&mut self, root: &Path) -> IndexStats {
        let started = std::time::Instant::now();
        let mut stats = IndexStats::default();
        let root_str = root.to_string_lossy().to_string();
        if !self.roots.contains(&root_str) { self.roots.push(root_str.clone()); }
        let rules = IgnoreRules::load(root);

        let mut files = Vec::new();
        collect_files(root, &rules, &mut files);
        files.sort();
        files.dedup();

        // existing docs under this root, keyed by path
        let prefix = root_str.trim_end_matches(['/', '\\']).to_string();
        let under_root = |p: &str| {
            p == prefix || p.starts_with(&format!("{prefix}/")) || p.starts_with(&format!("{prefix}\\"))
        };
        let mut existing: HashMap<String, (Document, Vec<Chunk>)> = HashMap::new();
        {
            let mut chunks_by_doc: HashMap<String, Vec<Chunk>> = HashMap::new();
            for c in self.chunks.drain(..) {
                chunks_by_doc.entry(c.doc_id.clone()).or_default().push(c);
            }
            let mut kept_docs = Vec::new();
            for d in self.documents.drain(..) {
                if under_root(&d.path) {
                    let chunks = chunks_by_doc.remove(&d.id).unwrap_or_default();
                    existing.insert(d.path.clone(), (d, chunks));
                } else {
                    kept_docs.push(d);
                }
            }
            self.documents = kept_docs;
            // put back chunks of kept documents, in document order
            let kept_ids: Vec<String> = self.documents.iter().map(|d| d.id.clone()).collect();
            for id in kept_ids {
                if let Some(chunks) = chunks_by_doc.remove(&id) {
                    self.chunks.extend(chunks);
                }
            }
        }

        // decide reuse vs process
        let mut to_process: Vec<PathBuf> = Vec::new();
        let mut reused: Vec<(Document, Vec<Chunk>)> = Vec::new();
        let mut seen_paths: HashSet<String> = HashSet::new();
        for file in &files {
            let path_str = file.to_string_lossy().to_string();
            seen_paths.insert(path_str.clone());
            let meta = std::fs::metadata(file).ok();
            let (size, modified) = meta.as_ref().map(|m| {
                (m.len(), m.modified().ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs()).unwrap_or(0))
            }).unwrap_or((0, 0));
            if let Some((doc, chunks)) = existing.remove(&path_str) {
                if doc.bytes == size && doc.modified == modified && !chunks.is_empty() {
                    stats.unchanged += 1;
                    reused.push((doc, chunks));
                    continue;
                }
            }
            to_process.push(file.clone());
        }
        stats.removed = existing.keys().filter(|p| !seen_paths.contains(*p)).count();

        // parallel processing with a shared work counter
        let processed: Vec<Option<ProcessedFile>> = {
            let counter = AtomicUsize::new(0);
            let slots: Vec<std::sync::Mutex<Option<ProcessedFile>>> =
                to_process.iter().map(|_| std::sync::Mutex::new(None)).collect();
            let threads = std::thread::available_parallelism()
                .map(|n| n.get()).unwrap_or(4).min(16).max(1);
            if threads == 1 || to_process.len() < 4 {
                for (i, f) in to_process.iter().enumerate() {
                    if let Ok(p) = process_file(f) {
                        *slots[i].lock().unwrap() = Some(p);
                    }
                }
            } else {
                std::thread::scope(|scope| {
                    for _ in 0..threads {
                        scope.spawn(|| loop {
                            let i = counter.fetch_add(1, Ordering::Relaxed);
                            if i >= to_process.len() { break; }
                            if let Ok(p) = process_file(&to_process[i]) {
                                *slots[i].lock().unwrap() = Some(p);
                            }
                        });
                    }
                });
            }
            slots.into_iter().map(|m| m.into_inner().unwrap()).collect()
        };

        for (doc, chunks) in reused {
            self.documents.push(doc);
            self.chunks.extend(chunks);
        }
        for item in processed {
            match item {
                Some(p) => {
                    stats.indexed += 1;
                    self.documents.push(p.doc);
                    self.chunks.extend(p.chunks);
                }
                None => stats.skipped += 1,
            }
        }
        // stable order: documents by path, chunks grouped by document
        self.documents.sort_by(|a, b| a.path.cmp(&b.path));
        let order: HashMap<String, usize> = self.documents.iter().enumerate()
            .map(|(i, d)| (d.id.clone(), i)).collect();
        self.chunks.sort_by_key(|c| order.get(&c.doc_id).copied().unwrap_or(usize::MAX));

        self.rebuild_stats();
        stats.documents = self.documents.len();
        stats.chunks = self.chunks.len();
        stats.tokens = self.total_tokens();
        stats.ms = started.elapsed().as_millis();
        stats
    }

    fn rebuild_stats(&mut self) {
        self.df.clear();
        self.postings.clear();
        self.doc_pos.clear();
        for (i, d) in self.documents.iter().enumerate() {
            self.doc_pos.insert(d.id.clone(), i);
        }
        let mut total_len = 0usize;
        for (i, chunk) in self.chunks.iter().enumerate() {
            total_len += chunk.len_terms;
            for (term, tf) in &chunk.term_freq {
                *self.df.entry(term.clone()).or_insert(0) += 1;
                self.postings.entry(term.clone()).or_default().push((i as u32, *tf));
            }
        }
        self.avg_len = if self.chunks.is_empty() { 1.0 }
            else { total_len as f64 / self.chunks.len() as f64 };
        // integer term ids for fast MMR similarity
        let mut term_id: HashMap<String, u32> = HashMap::with_capacity(self.df.len());
        for term in self.df.keys() {
            let id = term_id.len() as u32;
            term_id.insert(term.clone(), id);
        }
        for chunk in self.chunks.iter_mut() {
            chunk.term_ids = chunk.term_freq.iter()
                .filter_map(|(term, _)| term_id.get(term).copied()).collect();
            chunk.term_ids.sort_unstable();
        }
        self.concept_terms.clear();
        for term in self.df.keys() {
            for c in concepts(term) {
                self.concept_terms.entry(c.to_string()).or_default().push(term.clone());
            }
        }
    }

    pub fn doc_of(&self, chunk: &Chunk) -> Option<&Document> {
        self.doc_pos.get(&chunk.doc_id).map(|&i| &self.documents[i])
    }

    /// Add (or replace) a document from raw bytes held in memory.
    /// Used by the mobile/WASM build where files arrive from a picker,
    /// not a filesystem path. Returns the number of chunks indexed.
    pub fn add_document_bytes(&mut self, name: &str, bytes: &[u8]) -> usize {
        let Some(kind) = kind_of(name) else { return 0 };
        let Ok(text) = extract_text(kind, name, bytes) else { return 0 };
        self.add_text_document(name, kind, &text)
    }

    /// Add (or replace) a document from already-extracted text.
    pub fn add_text_document(&mut self, name: &str, kind: &str, text: &str) -> usize {
        if text.trim().len() < 30 { return 0; }
        let doc_id = hash_id(name);
        self.documents.retain(|d| d.id != doc_id);
        self.chunks.retain(|c| c.doc_id != doc_id);
        let title = {
            let first = text.lines().find(|l| l.trim_start().starts_with("# "))
                .map(|l| l.trim_start().trim_start_matches('#').trim().to_string());
            match first {
                Some(h) if !h.is_empty() && h.len() < 120 => h,
                _ => name.rsplit(['/', '\\']).next().unwrap_or(name).to_string(),
            }
        };
        let raw_chunks = chunk_text(text, kind);
        if raw_chunks.is_empty() { self.rebuild_stats(); return 0; }
        let mut chunk_ids = Vec::with_capacity(raw_chunks.len());
        let mut doc_tokens = 0usize;
        for (i, rc) in raw_chunks.into_iter().enumerate() {
            let masked = mask_secrets(&rc.text);
            let tokens = estimate_tokens(&masked);
            doc_tokens += tokens;
            let mut tf_map: HashMap<String, u32> = HashMap::new();
            let mut len = 0usize;
            for t in terms(&masked) { *tf_map.entry(t).or_insert(0) += 1; len += 1; }
            for t in terms(&rc.heading) { *tf_map.entry(t).or_insert(0) += 3; len += 3; }
            for t in terms(&title) { *tf_map.entry(t).or_insert(0) += 1; len += 1; }
            let mut term_freq: Vec<(String, u32)> = tf_map.into_iter().collect();
            term_freq.sort_by(|a, b| a.0.cmp(&b.0));
            let vector = concept_vector(&term_freq);
            let content_hash = sha256::sha256_hex(masked.as_bytes())[..16].to_string();
            let id = format!("{doc_id}#{i}");
            chunk_ids.push(id.clone());
            self.chunks.push(Chunk {
                id, doc_id: doc_id.clone(), heading: rc.heading, text: masked,
                tokens, start_line: rc.start_line, term_freq,
                len_terms: len.max(1), vector, content_hash, term_ids: Vec::new(),
            });
        }
        let count = chunk_ids.len();
        self.documents.push(Document {
            id: doc_id, path: name.to_string(), title, kind: kind.to_string(),
            bytes: text.len() as u64, modified: now_secs(), chunk_ids,
            tokens: doc_tokens, pinned: false,
        });
        self.rebuild_stats();
        count
    }
}

// ---------- retrieval ----------

#[derive(Clone, Debug)]
pub struct Hit {
    pub chunk_index: usize,
    pub score: f64,
    pub why: Vec<String>,
}

fn expand_query(query: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in terms(query) {
        if seen.insert(t.clone()) { out.push(t); }
    }
    out
}

impl Index {
    /// Hybrid ranking: BM25 over postings (exact + stemmed), concept-vector
    /// cosine for semantic neighbours, phrase bonus, heading/title weight
    /// (baked into tf), freshness and source-quality nudges. Returns hits
    /// sorted by score with human-readable reasons.
    pub fn search_hits(&self, query: &str) -> Vec<Hit> {
        let qterms = expand_query(query);
        if qterms.is_empty() || self.chunks.is_empty() { return Vec::new(); }
        let n_chunks = self.chunks.len();
        let n = n_chunks as f64;
        let (k1, b) = (1.2f64, 0.75f64);
        // Dense score arrays + touched list: no hashing in the hot loop.
        let mut scores = vec![0f64; n_chunks];
        let mut matched_mask = vec![0u64; n_chunks];
        let mut touched: Vec<usize> = Vec::new();

        for (qi, term) in qterms.iter().enumerate() {
            let Some(posting) = self.postings.get(term) else { continue };
            let df = posting.len() as f64;
            let idf = ((n - df + 0.5) / (df + 0.5) + 1.0).ln();
            for &(ci, tf) in posting {
                let ci = ci as usize;
                if scores[ci] == 0.0 && matched_mask[ci] == 0 { touched.push(ci); }
                let chunk = &self.chunks[ci];
                let tf = tf as f64;
                let norm = 1.0 - b + b * (chunk.len_terms as f64 / self.avg_len);
                scores[ci] += idf * (tf * (k1 + 1.0)) / (tf + k1 * norm);
                if qi < 64 { matched_mask[ci] |= 1u64 << qi; }
            }
        }
        // concept expansion: terms sharing a concept with the query
        let mut expansion: Vec<&String> = Vec::new();
        for term in &qterms {
            for c in concepts(term) {
                if let Some(terms_for_concept) = self.concept_terms.get(*c) {
                    expansion.extend(terms_for_concept.iter());
                }
            }
        }
        if !expansion.is_empty() {
            expansion.sort();
            expansion.dedup();
            for term in expansion {
                if qterms.contains(term) { continue; }
                if let Some(posting) = self.postings.get(term) {
                    let df = posting.len() as f64;
                    let idf = ((n - df + 0.5) / (df + 0.5) + 1.0).ln();
                    for &(ci, tf) in posting {
                        let ci = ci as usize;
                        if scores[ci] == 0.0 && matched_mask[ci] == 0 { touched.push(ci); }
                        let chunk = &self.chunks[ci];
                        let tf = tf as f64;
                        let norm = 1.0 - b + b * (chunk.len_terms as f64 / self.avg_len);
                        scores[ci] += 0.45 * idf * (tf * (k1 + 1.0)) / (tf + k1 * norm);
                    }
                }
            }
        }
        if touched.is_empty() { return Vec::new(); }

        let qvec = query_vector(&qterms);
        let phrase = query.trim().to_ascii_lowercase();
        let has_phrase = phrase.split_whitespace().count() >= 2 && phrase.len() >= 8;
        let now = now_secs();
        let max_bm25 = touched.iter().map(|&ci| scores[ci])
            .fold(0.0f64, f64::max).max(0.0001);

        let mut candidates: Vec<usize> = touched;
        if candidates.len() > 256 {
            candidates.select_nth_unstable_by(256, |&a, &b|
                scores[b].partial_cmp(&scores[a]).unwrap_or(std::cmp::Ordering::Equal));
            candidates.truncate(256);
        }

        let mut hits: Vec<Hit> = candidates.into_iter().map(|ci| {
            let bm25 = scores[ci];
            let chunk = &self.chunks[ci];
            let cos = cosine(&qvec, &chunk.vector).max(0.0) as f64;
            let mut score = bm25 + cos * max_bm25 * 0.35;
            let mut why: Vec<String> = Vec::new();
            if cos > 0.25 { why.push("close in meaning".into()); }
            if has_phrase && bm25 > max_bm25 * 0.25
                && chunk.text.to_ascii_lowercase().contains(&phrase) {
                score *= 1.5;
                why.push("exact phrase".into());
            }
            if let Some(doc) = self.doc_of(chunk) {
                let age_days = now.saturating_sub(doc.modified) / 86_400;
                if age_days <= 7 { score *= 1.06; why.push("recently changed".into()); }
                else if age_days <= 30 { score *= 1.03; }
                match doc.kind.as_str() {
                    "markdown" | "document" | "code" | "ebook" => score *= 1.04,
                    "data" | "table" => score *= 0.97,
                    _ => {}
                }
                if doc.pinned { score *= 1.15; why.push("pinned source".into()); }
            }
            Hit { chunk_index: ci, score, why }
        }).filter(|h| h.score > 0.0).collect();

        hits.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
        hits.truncate(200);
        for hit in hits.iter_mut() {
            let ci = hit.chunk_index;
            let mask = matched_mask[ci];
            if mask != 0 {
                let names: Vec<String> = qterms.iter().enumerate()
                    .filter(|(i, _)| *i < 64 && (mask >> i) & 1 == 1)
                    .take(4).map(|(_, t)| format!("\u{201c}{t}\u{201d}")).collect();
                if !names.is_empty() {
                    hit.why.insert(0, format!("matches {}", names.join(", ")));
                }
            }
            let chunk = &self.chunks[ci];
            if !chunk.heading.is_empty() {
                let heading_terms: HashSet<String> = terms(&chunk.heading).into_iter().collect();
                if qterms.iter().any(|t| heading_terms.contains(t)) {
                    hit.why.push(format!("heading \u{201c}{}\u{201d}", chunk.heading));
                }
            }
        }
        hits
    }

    /// Back-compatible scored search: (chunk_index, score) pairs.
    pub fn search_scored(&self, query: &str) -> Vec<(usize, f64)> {
        self.search_hits(query).into_iter().map(|h| (h.chunk_index, h.score)).collect()
    }
}

// ---------- goal evidence packages ----------

#[derive(Clone, Debug)]
pub struct Evidence {
    pub chunk_id: String,
    pub doc_id: String,
    pub title: String,
    pub path: String,
    pub citation: String,
    pub heading: String,
    pub text: String,
    pub tokens: usize,
    pub score: f64,
    pub pinned: bool,
    pub why: Vec<String>,
    pub content_hash: String,
}

#[derive(Clone, Debug)]
pub struct Omitted {
    pub chunk_id: String,
    pub title: String,
    pub citation: String,
    pub tokens: usize,
    pub score: f64,
    pub reason: String,
}

#[derive(Clone, Debug)]
pub struct GoalResult {
    pub goal: String,
    pub budget_tokens: usize,
    pub used_tokens: usize,
    pub model: String,
    pub evidence: Vec<Evidence>,
    pub omitted: Vec<Omitted>,
    pub package_markdown: String,
    pub warnings: Vec<String>,
    /// SHA-256 of the rendered package: reproducible, checkable.
    pub manifest_sha256: String,
    pub session_id: Option<String>,
    /// Chunks in this package that the session had not seen before.
    pub delta_chunks: usize,
}

pub fn citation(doc: &Document, chunk: &Chunk) -> String {
    if chunk.heading.is_empty() {
        format!("[{} · line {}]", doc.title, chunk.start_line)
    } else {
        format!("[{} · {} · line {}]", doc.title, chunk.heading, chunk.start_line)
    }
}


/// Jaccard similarity over term sets, for MMR diversification.
pub struct GoalOptions {
    pub budget: usize,
    pub model: String,
    pub pinned: Vec<String>,
    pub excluded: Vec<String>,
    /// Chunk content hashes already sent in this session (delta mode).
    pub already_sent: HashSet<String>,
    pub session_id: Option<String>,
}

impl Default for GoalOptions {
    fn default() -> Self {
        GoalOptions {
            budget: 8000, model: "any".into(), pinned: Vec::new(),
            excluded: Vec::new(), already_sent: HashSet::new(), session_id: None,
        }
    }
}

impl Index {
    pub fn goal(&self, goal: &str, budget: usize, model: &str,
                pinned: &[String], excluded: &[String]) -> GoalResult {
        self.goal_with(goal, &GoalOptions {
            budget, model: model.to_string(),
            pinned: pinned.to_vec(), excluded: excluded.to_vec(),
            ..Default::default()
        })
    }

    pub fn goal_with(&self, goal: &str, opts: &GoalOptions) -> GoalResult {
        let mut warnings = Vec::new();
        let budget = opts.budget.max(200);
        let reserve = 240usize.min(budget / 4);
        let content_budget = budget - reserve;
        let pinned_set: HashSet<&str> = opts.pinned.iter().map(|s| s.as_str()).collect();
        let excluded_set: HashSet<&str> = opts.excluded.iter().map(|s| s.as_str()).collect();

        let hits = self.search_hits(goal);
        let max_score = hits.first().map(|h| h.score).unwrap_or(1.0).max(0.0001);
        let hit_of: HashMap<usize, &Hit> = hits.iter().map(|h| (h.chunk_index, h)).collect();

        // candidate pool: pinned first, then ranked hits (bounded for MMR)
        let mut pool: Vec<usize> = Vec::new();
        for (i, c) in self.chunks.iter().enumerate() {
            if pinned_set.contains(c.id.as_str()) { pool.push(i); }
        }
        for h in hits.iter().take(48) {
            if !pool.contains(&h.chunk_index) { pool.push(h.chunk_index); }
        }

        let mut evidence: Vec<Evidence> = Vec::new();
        let mut evidence_idx: Vec<usize> = Vec::new();
        let mut omitted: Vec<Omitted> = Vec::new();
        let mut used = 0usize;
        let mut seen_keys: HashSet<String> = HashSet::new();
        let mut per_doc: HashMap<String, usize> = HashMap::new();
        let mut delta_chunks = 0usize;

        let norm_score = |ci: usize| -> f64 {
            hit_of.get(&ci).map(|h| (h.score / max_score * 100.0).round() / 100.0).unwrap_or(0.0)
        };
        let omit = |omitted: &mut Vec<Omitted>, ci: usize, reason: &str| {
            if omitted.len() < 60 {
                let chunk = &self.chunks[ci];
                if let Some(doc) = self.doc_of(chunk) {
                    omitted.push(Omitted {
                        chunk_id: chunk.id.clone(), title: doc.title.clone(),
                        citation: citation(doc, chunk), tokens: chunk.tokens,
                        score: norm_score(ci), reason: reason.to_string(),
                    });
                }
            }
        };

        // Greedy MMR selection: relevance, minus similarity to what is
        // already in, per token spent. Pinned chunks go first regardless.
        let mut remaining: Vec<usize> = pool.clone();
        // max similarity to already-selected evidence, updated incrementally
        // when a chunk is selected (keeps MMR O(pool * selected), not cubic)
        let mut max_sim: HashMap<usize, f64> = HashMap::new();
        let pinned_remaining = |remaining: &[usize], chunks: &[Chunk]| {
            remaining.iter().any(|&r| pinned_set.contains(chunks[r].id.as_str()))
        };
        while !remaining.is_empty() {
            let mut best_pos: Option<usize> = None;
            let mut best_value = f64::NEG_INFINITY;
            let any_pinned = pinned_remaining(&remaining, &self.chunks);
            for (pos, &ci) in remaining.iter().enumerate() {
                let chunk = &self.chunks[ci];
                let is_pinned = pinned_set.contains(chunk.id.as_str());
                if any_pinned && !is_pinned { continue; }
                let rel = hit_of.get(&ci).map(|h| h.score / max_score).unwrap_or(0.05);
                let sim = max_sim.get(&ci).copied().unwrap_or(0.0);
                let density = rel / (1.0 + (chunk.tokens as f64 / 900.0));
                let value = if is_pinned { 10.0 + rel } else { density - 0.45 * sim };
                if value > best_value { best_value = value; best_pos = Some(pos); }
            }
            let Some(pos) = best_pos else { break };
            let ci = remaining.remove(pos);
            let chunk = &self.chunks[ci];
            let Some(doc) = self.doc_of(chunk) else { continue };
            let is_pinned = pinned_set.contains(chunk.id.as_str());
            let score = norm_score(ci);

            if excluded_set.contains(chunk.id.as_str()) {
                omit(&mut omitted, ci, "excluded by you");
                continue;
            }
            if !is_pinned && opts.already_sent.contains(&chunk.content_hash) {
                omit(&mut omitted, ci, "already sent in this session (delta mode)");
                continue;
            }
            let key = chunk.content_hash.clone();
            if !is_pinned && seen_keys.contains(&key) {
                omit(&mut omitted, ci, "near-duplicate of included evidence");
                continue;
            }
            let doc_count = *per_doc.get(&doc.id).unwrap_or(&0);
            if !is_pinned && doc_count >= 6 {
                omit(&mut omitted, ci, "diversity cap for this source");
                continue;
            }
            let cost = chunk.tokens + 28;
            if used + cost > content_budget {
                if is_pinned && evidence.is_empty() && content_budget > 80 {
                    let keep_chars = content_budget.saturating_sub(28) * 4;
                    let truncated: String = chunk.text.chars().take(keep_chars).collect();
                    let tokens = estimate_tokens(&truncated);
                    used += tokens + 28;
                    seen_keys.insert(key);
                    *per_doc.entry(doc.id.clone()).or_insert(0) += 1;
                    evidence_idx.push(ci);
                    for &r in &remaining {
                        let s = cosine(&self.chunks[r].vector, &self.chunks[ci].vector).max(0.0) as f64;
                        let e = max_sim.entry(r).or_insert(0.0);
                        if s > *e { *e = s; }
                    }
                    delta_chunks += 1;
                    evidence.push(Evidence {
                        chunk_id: chunk.id.clone(), doc_id: doc.id.clone(),
                        title: doc.title.clone(), path: doc.path.clone(),
                        citation: citation(doc, chunk), heading: chunk.heading.clone(),
                        text: format!("{truncated}\n…[truncated to fit budget]"),
                        tokens, score, pinned: true,
                        why: vec!["pinned by you".into()],
                        content_hash: chunk.content_hash.clone(),
                    });
                    warnings.push("A pinned chunk was truncated to fit the budget.".into());
                    continue;
                }
                omit(&mut omitted, ci, "over token budget");
                continue;
            }
            used += cost;
            seen_keys.insert(key);
            *per_doc.entry(doc.id.clone()).or_insert(0) += 1;
            evidence_idx.push(ci);
            for &r in &remaining {
                let s = cosine(&self.chunks[r].vector, &self.chunks[ci].vector).max(0.0) as f64;
                let e = max_sim.entry(r).or_insert(0.0);
                if s > *e { *e = s; }
            }
            if !opts.already_sent.contains(&chunk.content_hash) { delta_chunks += 1; }
            let mut why = hit_of.get(&ci).map(|h| h.why.clone()).unwrap_or_default();
            if is_pinned { why.insert(0, "pinned by you".into()); }
            evidence.push(Evidence {
                chunk_id: chunk.id.clone(), doc_id: doc.id.clone(),
                title: doc.title.clone(), path: doc.path.clone(),
                citation: citation(doc, chunk), heading: chunk.heading.clone(),
                text: chunk.text.clone(), tokens: chunk.tokens, score,
                pinned: is_pinned, why, content_hash: chunk.content_hash.clone(),
            });
            if used >= content_budget { break; }
        }
        // report the strongest leftovers we never reached
        for &ci in remaining.iter().take(20) {
            omit(&mut omitted, ci, "lower ranked than included evidence");
        }

        if evidence.is_empty() {
            warnings.push(if self.chunks.is_empty() {
                "Nothing indexed yet. Index a folder first.".into()
            } else if !opts.already_sent.is_empty() {
                "Nothing new for this goal in this session — everything relevant was already sent.".into()
            } else {
                "No evidence matched this goal. Try different words or index more sources.".into()
            });
        }

        let mut package = render_package(goal, &opts.model, budget, &evidence, &omitted, opts.session_id.as_deref());
        while estimate_tokens(&package) > budget {
            match evidence.iter().rposition(|e| !e.pinned) {
                Some(pos) => {
                    let dropped = evidence.remove(pos);
                    omitted.insert(0, Omitted {
                        chunk_id: dropped.chunk_id, title: dropped.title,
                        citation: dropped.citation, tokens: dropped.tokens,
                        score: dropped.score,
                        reason: "over token budget (package overhead)".into(),
                    });
                    package = render_package(goal, &opts.model, budget, &evidence, &omitted, opts.session_id.as_deref());
                }
                None => break,
            }
        }
        let manifest_sha256 = sha256::sha256_hex(package.as_bytes());
        GoalResult {
            goal: goal.to_string(), budget_tokens: budget,
            used_tokens: estimate_tokens(&package), model: opts.model.clone(),
            evidence, omitted, package_markdown: package, warnings,
            manifest_sha256, session_id: opts.session_id.clone(), delta_chunks,
        }
    }
}

fn render_package(goal: &str, model: &str, budget: usize,
                  evidence: &[Evidence], omitted: &[Omitted],
                  session_id: Option<&str>) -> String {
    let mut out = String::new();
    out.push_str("# Foldmark evidence package\n\n");
    out.push_str(&format!("**Goal:** {goal}\n"));
    out.push_str(&format!("**Target model:** {model} · **Budget:** ~{budget} tokens (estimate)"));
    if let Some(s) = session_id {
        out.push_str(&format!(" · **Session:** {s} (delta: only material not already sent)"));
    }
    out.push_str("\n\nAnswer the goal using ONLY the evidence below. Cite sources inline ");
    out.push_str("using the bracketed citations. If the evidence is insufficient, say what is missing ");
    out.push_str("instead of guessing.\n\n## Evidence\n\n");
    for (i, e) in evidence.iter().enumerate() {
        out.push_str(&format!("### {}. {} {}\n\n{}\n\n", i + 1, e.citation,
            if e.pinned { "(pinned)" } else { "" }, e.text.trim()));
    }
    if !omitted.is_empty() {
        out.push_str("## Omitted material (review)\n\n");
        out.push_str("Relevant material left out of this package:\n\n");
        for o in omitted.iter().take(20) {
            out.push_str(&format!("- {} — ~{} tokens — {}\n", o.citation, o.tokens, o.reason));
        }
        out.push('\n');
    }
    out.push_str("---\nGenerated locally by Foldmark Studio 7.0. No data left this machine.\n");
    out
}

// ---------- sessions + audit ----------

#[derive(Clone, Debug, Default)]
pub struct Session {
    pub id: String,
    pub created_secs: u64,
    pub sent_hashes: HashSet<String>,
    pub goals: Vec<String>,
}

#[derive(Default)]
pub struct SessionStore {
    pub sessions: HashMap<String, Session>,
}

impl SessionStore {
    pub fn load() -> SessionStore {
        let path = data_dir().join("sessions.json");
        let mut store = SessionStore::default();
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(root) = json::parse(&text) {
                if let Some(arr) = root.get("sessions").and_then(|v| v.as_arr()) {
                    for s in arr {
                        let id = s.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        if id.is_empty() { continue; }
                        store.sessions.insert(id.clone(), Session {
                            id,
                            created_secs: s.get("created_secs").and_then(|v| v.as_f64()).unwrap_or(0.0) as u64,
                            sent_hashes: s.str_list("sent_hashes").into_iter().collect(),
                            goals: s.str_list("goals"),
                        });
                    }
                }
            }
        }
        store
    }
    pub fn save(&self) -> Result<(), String> {
        let dir = data_dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let sessions: Vec<json::Value> = self.sessions.values().map(|s| {
            let mut hashes: Vec<String> = s.sent_hashes.iter().cloned().collect();
            hashes.sort();
            json::Value::obj(vec![
                ("id", json::Value::s(s.id.clone())),
                ("created_secs", json::Value::n(s.created_secs as f64)),
                ("sent_hashes", json::Value::Arr(hashes.into_iter().map(json::Value::s).collect())),
                ("goals", json::Value::Arr(s.goals.iter().cloned().map(json::Value::s).collect())),
            ])
        }).collect();
        let root = json::Value::obj(vec![("version", json::Value::n(7.0)),
            ("sessions", json::Value::Arr(sessions))]);
        std::fs::write(dir.join("sessions.json"), root.to_string_compact())
            .map_err(|e| e.to_string())
    }
    pub fn get_or_create(&mut self, id: Option<&str>) -> String {
        if let Some(id) = id {
            if !id.is_empty() {
                self.sessions.entry(id.to_string()).or_insert_with(|| Session {
                    id: id.to_string(), created_secs: now_secs(), ..Default::default()
                });
                return id.to_string();
            }
        }
        let id = format!("s-{}", &sha256::sha256_hex(
            format!("{}-{}", now_secs(), std::process::id()).as_bytes())[..10]);
        self.sessions.insert(id.clone(), Session {
            id: id.clone(), created_secs: now_secs(), ..Default::default()
        });
        id
    }
}

#[derive(Clone, Debug)]
pub struct AuditEntry {
    pub time_secs: u64,
    pub tool: String,
    pub goal: String,
    pub budget: usize,
    pub used: usize,
    pub chunks: usize,
    pub sha256: String,
    pub session_id: String,
}

/// Append one line to the audit log: what context was handed to which
/// tool, when, and its hash. The goal text is the user's own words; no
/// document content is logged.
pub fn audit_append(entry: &AuditEntry) {
    let dir = data_dir();
    if std::fs::create_dir_all(&dir).is_err() { return; }
    let value = json::Value::obj(vec![
        ("time_secs", json::Value::n(entry.time_secs as f64)),
        ("tool", json::Value::s(entry.tool.clone())),
        ("goal", json::Value::s(entry.goal.clone())),
        ("budget", json::Value::n(entry.budget as f64)),
        ("used", json::Value::n(entry.used as f64)),
        ("chunks", json::Value::n(entry.chunks as f64)),
        ("sha256", json::Value::s(entry.sha256.clone())),
        ("session_id", json::Value::s(entry.session_id.clone())),
    ]);
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true)
        .open(dir.join("audit.jsonl")) {
        let _ = writeln!(f, "{}", value.to_string_compact());
    }
}

pub fn audit_read(limit: usize) -> Vec<AuditEntry> {
    let path = data_dir().join("audit.jsonl");
    let Ok(text) = std::fs::read_to_string(&path) else { return Vec::new() };
    let mut entries: Vec<AuditEntry> = text.lines().filter_map(|line| {
        let v = json::parse(line).ok()?;
        Some(AuditEntry {
            time_secs: v.get("time_secs").and_then(|x| x.as_f64()).unwrap_or(0.0) as u64,
            tool: v.get("tool").and_then(|x| x.as_str()).unwrap_or("").into(),
            goal: v.get("goal").and_then(|x| x.as_str()).unwrap_or("").into(),
            budget: v.get("budget").and_then(|x| x.as_f64()).unwrap_or(0.0) as usize,
            used: v.get("used").and_then(|x| x.as_f64()).unwrap_or(0.0) as usize,
            chunks: v.get("chunks").and_then(|x| x.as_f64()).unwrap_or(0.0) as usize,
            sha256: v.get("sha256").and_then(|x| x.as_str()).unwrap_or("").into(),
            session_id: v.get("session_id").and_then(|x| x.as_str()).unwrap_or("").into(),
        })
    }).collect();
    entries.reverse();
    entries.truncate(limit);
    entries
}

// ---------- persistence (binary, fast) + 6.0 migration ----------

pub fn data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("FOLDMARK_HOME") { return PathBuf::from(d); }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".foldmark7")
}

fn legacy_data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("FOLDMARK_HOME") { return PathBuf::from(d); }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".foldmark6")
}

struct BinWriter { buf: Vec<u8> }
impl BinWriter {
    fn u32(&mut self, v: u32) { self.buf.extend_from_slice(&v.to_le_bytes()); }
    fn u64(&mut self, v: u64) { self.buf.extend_from_slice(&v.to_le_bytes()); }
    fn f32(&mut self, v: f32) { self.buf.extend_from_slice(&v.to_le_bytes()); }
    fn s(&mut self, v: &str) {
        self.u32(v.len() as u32);
        self.buf.extend_from_slice(v.as_bytes());
    }
    fn str_list(&mut self, v: &[String]) {
        self.u32(v.len() as u32);
        for s in v { self.s(s); }
    }
}

struct BinReader<'a> { buf: &'a [u8], pos: usize }
impl<'a> BinReader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.pos + n > self.buf.len() { return Err("index file truncated".into()); }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn s(&mut self) -> Result<String, String> {
        let n = self.u32()? as usize;
        Ok(String::from_utf8_lossy(self.take(n)?).to_string())
    }
    fn str_list(&mut self) -> Result<Vec<String>, String> {
        let n = self.u32()? as usize;
        let mut out = Vec::with_capacity(n.min(1_000_000));
        for _ in 0..n { out.push(self.s()?); }
        Ok(out)
    }
}

impl Index {
    pub fn save(&self) -> Result<PathBuf, String> {
        let dir = data_dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join("index.fm7");
        let mut w = BinWriter { buf: Vec::with_capacity(1 << 20) };
        w.buf.extend_from_slice(b"FM7IDX01");
        w.str_list(&self.roots);
        w.u32(self.documents.len() as u32);
        for d in &self.documents {
            w.s(&d.id); w.s(&d.path); w.s(&d.title); w.s(&d.kind);
            w.u64(d.bytes); w.u64(d.modified); w.u64(d.tokens as u64);
            w.buf.push(if d.pinned { 1 } else { 0 });
            w.str_list(&d.chunk_ids);
        }
        w.u32(self.chunks.len() as u32);
        for c in &self.chunks {
            w.s(&c.id); w.s(&c.doc_id); w.s(&c.heading); w.s(&c.text);
            w.u64(c.tokens as u64); w.u64(c.start_line as u64);
            w.u64(c.len_terms as u64); w.s(&c.content_hash);
            w.u32(c.term_freq.len() as u32);
            for (term, tf) in &c.term_freq { w.s(term); w.u32(*tf); }
            w.u32(c.vector.len() as u32);
            for v in &c.vector { w.f32(*v); }
        }
        // write-then-rename so a crash never corrupts the index
        let tmp = dir.join("index.fm7.tmp");
        std::fs::write(&tmp, &w.buf).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
        Ok(path)
    }

    pub fn load() -> Index {
        if let Ok(idx) = Self::load_binary(&data_dir().join("index.fm7")) {
            return idx;
        }
        // migrate a 6.0 JSON index if present (read-only; 6.0 untouched)
        Self::load_legacy_json(&legacy_data_dir().join("index.json"))
            .unwrap_or_else(|_| Index::new())
    }

    fn load_binary(path: &Path) -> Result<Index, String> {
        let buf = std::fs::read(path).map_err(|e| e.to_string())?;
        if buf.len() < 8 || &buf[..8] != b"FM7IDX01" { return Err("bad magic".into()); }
        let mut r = BinReader { buf: &buf, pos: 8 };
        let mut idx = Index::new();
        idx.roots = r.str_list()?;
        let ndocs = r.u32()? as usize;
        for _ in 0..ndocs {
            let id = r.s()?; let path = r.s()?; let title = r.s()?; let kind = r.s()?;
            let bytes = r.u64()?; let modified = r.u64()?; let tokens = r.u64()? as usize;
            let pinned = r.take(1)?[0] == 1;
            let chunk_ids = r.str_list()?;
            idx.documents.push(Document {
                id, path, title, kind, bytes, modified, tokens, pinned, chunk_ids,
            });
        }
        let nchunks = r.u32()? as usize;
        for _ in 0..nchunks {
            let id = r.s()?; let doc_id = r.s()?; let heading = r.s()?; let text = r.s()?;
            let tokens = r.u64()? as usize;
            let start_line = r.u64()? as usize;
            let len_terms = r.u64()? as usize;
            let content_hash = r.s()?;
            let nterms = r.u32()? as usize;
            let mut term_freq = Vec::with_capacity(nterms.min(100_000));
            for _ in 0..nterms {
                let term = r.s()?;
                let tf = r.u32()?;
                term_freq.push((term, tf));
            }
            let ndims = r.u32()? as usize;
            let mut vector = Vec::with_capacity(ndims.min(4096));
            for _ in 0..ndims { vector.push(r.f32()?); }
            idx.chunks.push(Chunk {
                id, doc_id, heading, text, tokens, start_line, term_freq,
                len_terms: len_terms.max(1), vector, content_hash, term_ids: Vec::new(),
            });
        }
        idx.rebuild_stats();
        Ok(idx)
    }

    fn load_legacy_json(path: &Path) -> Result<Index, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let root = json::parse(&text)?;
        let mut idx = Index::new();
        idx.roots = root.str_list("roots");
        if let Some(docs) = root.get("documents").and_then(|v| v.as_arr()) {
            for d in docs {
                idx.documents.push(Document {
                    id: d.get("id").and_then(|v| v.as_str()).unwrap_or("").into(),
                    path: d.get("path").and_then(|v| v.as_str()).unwrap_or("").into(),
                    title: d.get("title").and_then(|v| v.as_str()).unwrap_or("").into(),
                    kind: d.get("kind").and_then(|v| v.as_str()).unwrap_or("text").into(),
                    bytes: d.get("bytes").and_then(|v| v.as_f64()).unwrap_or(0.0) as u64,
                    modified: d.get("modified").and_then(|v| v.as_f64()).unwrap_or(0.0) as u64,
                    tokens: d.get("tokens").and_then(|v| v.as_f64()).unwrap_or(0.0) as usize,
                    pinned: false,
                    chunk_ids: d.str_list("chunk_ids"),
                });
            }
        }
        let titles: HashMap<String, String> = idx.documents.iter()
            .map(|d| (d.id.clone(), d.title.clone())).collect();
        if let Some(chunks) = root.get("chunks").and_then(|v| v.as_arr()) {
            for c in chunks {
                let text = c.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let heading = c.get("heading").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let doc_id = c.get("doc_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let mut tf_map: HashMap<String, u32> = HashMap::new();
                let mut len = 0usize;
                for t in terms(&text) { *tf_map.entry(t).or_insert(0) += 1; len += 1; }
                for t in terms(&heading) { *tf_map.entry(t).or_insert(0) += 3; len += 3; }
                if let Some(title) = titles.get(&doc_id) {
                    for t in terms(title) { *tf_map.entry(t).or_insert(0) += 1; len += 1; }
                }
                let mut term_freq: Vec<(String, u32)> = tf_map.into_iter().collect();
                term_freq.sort_by(|a, b| a.0.cmp(&b.0));
                let vector = concept_vector(&term_freq);
                let content_hash = sha256::sha256_hex(text.as_bytes())[..16].to_string();
                idx.chunks.push(Chunk {
                    id: c.get("id").and_then(|v| v.as_str()).unwrap_or("").into(),
                    doc_id, heading, text,
                    tokens: c.get("tokens").and_then(|v| v.as_f64()).unwrap_or(0.0) as usize,
                    start_line: c.get("start_line").and_then(|v| v.as_f64()).unwrap_or(1.0) as usize,
                    term_freq, len_terms: len.max(1), vector, content_hash, term_ids: Vec::new(),
                });
            }
        }
        idx.rebuild_stats();
        Ok(idx)
    }
}

pub fn now_secs() -> u64 {
    // wasm32-unknown-unknown has no clock; SystemTime::now() panics there.
    #[cfg(target_arch = "wasm32")]
    { 0 }
    #[cfg(not(target_arch = "wasm32"))]
    { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }
}

/// Stem a single word (re-exported for the CLI's query echo).
pub fn stem_word(w: &str) -> String { stem(&w.to_ascii_lowercase()) }

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("foldmark7-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("networks.md"),
            "# TCP Congestion\nTCP congestion control uses slow start, congestion avoidance, \
             fast retransmit and fast recovery. The congestion window grows exponentially \
             during slow start until ssthresh is reached and then grows linearly.\n\n\
             # UDP\nUDP is connectionless and unreliable, used for DNS and streaming where \
             latency matters more than reliability or ordered delivery of packets.\n").unwrap();
        std::fs::write(dir.join("databases.md"),
            "# Normalization\nDatabase normalization reduces redundancy. First normal form \
             requires atomic values. Second normal form removes partial dependencies. \
             Third normal form removes transitive dependencies from relations.\n").unwrap();
        std::fs::write(dir.join("secret.md"),
            "# Keys\napi_key = hunter2secretvalue\nContact abdullah@example.com for access. \
             This paragraph exists so the file is long enough to index properly.\n").unwrap();
        dir
    }

    #[test]
    fn goal_finds_evidence_with_why_and_manifest() {
        let dir = sample_dir("goal");
        let mut idx = Index::new();
        let stats = idx.index_path(&dir);
        assert_eq!(stats.indexed, 3);
        let r = idx.goal("explain TCP congestion control slow start", 2000, "claude-sonnet", &[], &[]);
        assert!(!r.evidence.is_empty());
        assert!(r.evidence[0].text.contains("congestion"));
        assert!(!r.evidence[0].why.is_empty());
        assert_eq!(r.manifest_sha256.len(), 64);
        assert!(r.used_tokens <= 2000, "used {}", r.used_tokens);
        // secrets never reach a package
        let r2 = idx.goal("api key contact access", 4000, "gpt-5", &[], &[]);
        assert!(!r2.package_markdown.contains("hunter2secretvalue"));
        assert!(!r2.package_markdown.contains("abdullah@example.com"));
    }

    #[test]
    fn incremental_reindex_reuses_unchanged() {
        let dir = sample_dir("incr");
        let mut idx = Index::new();
        let first = idx.index_path(&dir);
        assert_eq!(first.indexed, 3);
        let second = idx.index_path(&dir);
        assert_eq!(second.indexed, 0, "nothing should reprocess: {second:?}");
        assert_eq!(second.unchanged, 3);
        std::fs::write(dir.join("networks.md"),
            "# QUIC\nQUIC is a transport protocol over UDP with built-in encryption, \
             multiplexed streams and connection migration for mobile clients.\n").unwrap();
        let third = idx.index_path(&dir);
        assert_eq!(third.indexed, 1);
        assert_eq!(third.unchanged, 2);
        assert!(!idx.search_hits("QUIC migration").is_empty());
        std::fs::remove_file(dir.join("databases.md")).unwrap();
        let fourth = idx.index_path(&dir);
        assert_eq!(fourth.removed, 1);
        assert!(idx.search_hits("normalization redundancy").is_empty());
    }

    #[test]
    fn delta_sessions_send_only_new_material() {
        let dir = sample_dir("delta");
        let mut idx = Index::new();
        idx.index_path(&dir);
        let first = idx.goal("TCP congestion UDP database normalization", 4000, "gpt-5", &[], &[]);
        assert!(!first.evidence.is_empty());
        let sent: HashSet<String> = first.evidence.iter().map(|e| e.content_hash.clone()).collect();
        let second = idx.goal_with("TCP congestion UDP database normalization", &GoalOptions {
            budget: 4000, model: "gpt-5".into(), already_sent: sent,
            session_id: Some("s-test".into()), ..Default::default()
        });
        assert!(second.evidence.iter().all(|e| !first.evidence.iter()
            .any(|f| f.content_hash == e.content_hash)));
        assert!(second.omitted.iter().any(|o| o.reason.contains("already sent")));
    }

    #[test]
    fn synonym_concept_search() {
        let dir = sample_dir("syn");
        let mut idx = Index::new();
        idx.index_path(&dir);
        // "viva" never appears in the corpus; concept expansion via
        // assessment-related terms should still not crash and exact terms win
        let hits = idx.search_hits("database viva preparation");
        assert!(!hits.is_empty());
        assert!(idx.chunks[hits[0].chunk_index].text.contains("normalization"));
    }

    #[test]
    fn pin_exclude_and_budget() {
        let dir = sample_dir("pin");
        let mut idx = Index::new();
        idx.index_path(&dir);
        let all = idx.goal("TCP congestion", 4000, "gpt-5", &[], &[]);
        let first = all.evidence[0].chunk_id.clone();
        let r = idx.goal("TCP congestion", 4000, "gpt-5", &[], &[first.clone()]);
        assert!(r.evidence.iter().all(|e| e.chunk_id != first));
        let r2 = idx.goal("unrelated zzzqqq", 4000, "gpt-5", &[first.clone()], &[]);
        assert!(r2.evidence.iter().any(|e| e.chunk_id == first && e.pinned));
        let small = idx.goal("TCP UDP database normalization congestion", 300, "gpt-5", &[], &[]);
        assert!(small.used_tokens <= 300, "used {}", small.used_tokens);
    }

    #[test]
    fn ignore_rules() {
        let dir = sample_dir("ignore");
        std::fs::write(dir.join(".foldmarkignore"), "secret.md\n*.log\n").unwrap();
        std::fs::write(dir.join("debug.log"),
            "log line about TCP congestion and slow start behaviour in detail here.\n").unwrap();
        let mut idx = Index::new();
        let stats = idx.index_path(&dir);
        assert_eq!(stats.documents, 2, "secret.md and debug.log must be skipped");
    }

    #[test]
    fn binary_persistence_round_trip() {
        let dir = sample_dir("persist");
        let home = std::env::temp_dir().join(format!("foldmark7-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::env::set_var("FOLDMARK_HOME", &home);
        let mut idx = Index::new();
        idx.index_path(&dir);
        idx.save().unwrap();
        let loaded = Index::load();
        assert_eq!(loaded.documents.len(), idx.documents.len());
        assert_eq!(loaded.chunks.len(), idx.chunks.len());
        assert!(!loaded.search_hits("congestion window").is_empty());
        std::env::remove_var("FOLDMARK_HOME");
    }
}
