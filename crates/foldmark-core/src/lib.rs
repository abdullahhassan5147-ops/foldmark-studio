//! Foldmark 8.0 core engine.
//!
//! A living local context layer: incremental parallel indexing, hybrid
//! retrieval (BM25 + stemmed/synonym concept vectors + phrase/freshness
//! signals, MMR-diversified), stateful agent sessions with delta packages,
//! an audit log of every package handed out, and reproducible hashed
//! manifests. Local-first, zero external crates, one binary.
//!
//! 8.0 core work (speed + retrieval): interned vocabulary with precomputed
//! IDF and BM25 length norms, 256-dimension IDF-weighted concept vectors
//! with subword features, sparse query vectors, trigram fuzzy expansion
//! for typos, coverage/heading reranking, allocation-light tokenisation
//! and masking, and a compact quantized index format (FM8) that still
//! loads 7.0 (FM7) and 6.0 indexes read-only.

pub mod extract;
pub mod inflate;
pub mod json;
pub mod sha256;

use extract::{
    chunk_text, estimate_tokens, extract_text, for_each_term, kind_of, mask_secrets, stem,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::UNIX_EPOCH;
#[cfg(not(target_arch = "wasm32"))]
use std::time::SystemTime;

pub const VERSION: &str = "8.0.0";
const SEMANTIC_DIMS: usize = 256;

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
    /// Hashed concept vector (256-dim, IDF-weighted; stemmed terms +
    /// synonyms + subwords), L2-normalised. Filled by the index rebuild.
    pub vector: Vec<f32>,
    pub content_hash: String,
    /// Integer term ids aligned with `term_freq` (term_ids[i] is the id
    /// of term_freq[i].0), assigned at rebuild.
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

/// FxHash-style hasher (rotate/xor/multiply): std's SipHash is needlessly
/// expensive for the short trusted keys (terms, ids) hashed in hot loops.
/// Keys here are the user's own file contents, not attacker input to a
/// network service; the daemon binds loopback only.
#[derive(Default)]
pub struct FastHasher {
    hash: u64,
}

const FAST_SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;

impl std::hash::Hasher for FastHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.hash = (self.hash.rotate_left(5) ^ b as u64).wrapping_mul(FAST_SEED);
        }
    }
    #[inline]
    fn write_u32(&mut self, n: u32) {
        self.hash = (self.hash.rotate_left(5) ^ n as u64).wrapping_mul(FAST_SEED);
    }
    #[inline]
    fn write_u64(&mut self, n: u64) {
        self.hash = (self.hash.rotate_left(5) ^ n).wrapping_mul(FAST_SEED);
    }
    #[inline]
    fn write_usize(&mut self, n: usize) { self.write_u64(n as u64); }
    #[inline]
    fn finish(&self) -> u64 { self.hash }
}

pub type FastMap<K, V> =
    HashMap<K, V, std::hash::BuildHasherDefault<FastHasher>>;

#[derive(Default)]
pub struct Index {
    pub documents: Vec<Document>,
    pub chunks: Vec<Chunk>,
    pub roots: Vec<String>,
    /// Interned vocabulary: term -> term id (index into the vecs below).
    vocab: FastMap<String, u32>,
    vocab_terms: Vec<String>,
    /// term id -> [(chunk_index, weighted tf)]
    postings: Vec<Vec<(u32, u32)>>,
    /// Precomputed BM25 IDF per term id.
    idf: Vec<f32>,
    max_idf: f32,
    /// Precomputed BM25 denominator term per chunk: k1*(1-b+b*len/avg).
    chunk_norm: Vec<f32>,
    /// Document index per chunk (avoids hashing doc ids while ranking).
    chunk_doc: Vec<u32>,
    /// Sorted heading term ids per chunk (heading-match rerank + why).
    heading_term_ids: Vec<Vec<u32>>,
    avg_len: f64,
    doc_pos: FastMap<String, usize>,
    /// concept name -> term ids carrying that concept (fast expansion)
    concept_terms: FastMap<&'static str, Vec<u32>>,
    /// character-trigram hash -> term ids containing it (fuzzy expansion)
    trigram_terms: FastMap<u32, Vec<u32>>,
    /// Derived structures match documents/chunks (skip rebuild when an
    /// incremental re-index changed nothing).
    stats_current: bool,
    /// Files that produced no document (empty/unsupported/too short),
    /// path -> (size, modified). Remembered (and persisted) so a
    /// skipped file does not force a rebuild on every re-index.
    skipped_files: FastMap<String, (u64, u64)>,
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
    ".git", "node_modules", "target", ".foldmark", ".foldmark6", ".foldmark7", ".foldmark8",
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
    pub fn is_empty(&self) -> bool { self.patterns.is_empty() }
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
        "exam" | "viva" | "test" | "quiz" | "sessional" | "final" | "midterm" => &["assessment"],
        "homework" | "assignment" | "task" => &["assignment"],
        "lecture" | "class" | "lesson" => &["lecture"],
        "notes" | "note" | "summary" | "revision" => &["notes"],
        "code" | "program" | "software" | "script" => &["code"],
        "bug" | "error" | "fault" | "crash" | "exception" => &["error"],
        "fast" | "speed" | "performance" | "latency" | "slow" => &["performance"],
        "price" | "cost" | "budget" | "money" | "expense" | "payment" | "pay"
        | "salary" | "income" | "spend" | "spending" | "bill" | "invoice" | "fee"
        | "tax" | "amount" | "cash" | "bank" => &["money"],
        "buy" | "purchase" | "order" | "shop" => &["buy"],
        "photo" | "picture" | "image" | "screenshot" => &["image"],
        "video" | "movie" | "film" | "episode" | "anime" => &["video"],
        "book" | "novel" | "chapter" | "reading" | "library" | "catalogue"
        | "catalog" | "isbn" | "author" => &["book"],
        "loan" | "borrow" | "lend" => &["loan"],
        "overdue" => &["loan", "deadline"],
        "deadline" | "late" | "due" | "schedule" | "timetable" => &["deadline"],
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
        // 8.0 additions: everyday student/life vocabulary, so a query in
        // the user's words finds documents written in different words.
        "water" | "irrigation" | "irrigate" | "moisture" | "drought"
        | "hydration" | "rain" => &["water"],
        "rent" | "lease" | "landlord" | "tenant" | "housing" => &["rent"],
        "garden" | "plant" | "soil" | "compost" | "herb" | "seed" | "crop"
        | "vegetable" => &["garden"],
        "grade" | "marks" | "gpa" | "result" | "score" => &["grade"],
        "hostel" | "dorm" | "roommate" => &["hostel"],
        "bus" | "transport" | "route" | "commute" => &["transport"],
        "phone" | "mobile" | "android" | "smartphone" => &["phone"],
        "laptop" | "computer" | "pc" | "desktop" => &["computer"],
        "internet" | "wifi" | "online" | "website" | "web" => &["internet"],
        "meeting" | "call" | "discussion" => &["meeting"],
        "email" | "mail" | "message" | "inbox" => &["email"],
        "install" | "setup" | "configure" | "configuration" => &["install"],
        "download" | "upload" | "export" | "import" => &["transfer"],
        "delete" | "remove" | "erase" => &["delete"],
        "create" | "add" | "make" | "new" => &["create"],
        "fix" | "repair" | "solve" | "solution" => &["fix"],
        "problem" | "issue" | "question" => &["problem"],
        "important" | "priority" | "urgent" => &["priority"],
        _ => &[],
    }
}

fn hash_parts(parts: &[&[u8]]) -> u64 {
    let mut h: u64 = 0x9e3779b97f4a7c15 ^ 0xcbf29ce484222325;
    for part in parts {
        for &b in *part {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h ^= 0xff;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[inline]
fn add_feature(v: &mut [f32], hash: u64, weight: f32) {
    let idx = (hash % SEMANTIC_DIMS as u64) as usize;
    let sign = if (hash >> 63) == 1 { -1.0 } else { 1.0 };
    v[idx] += sign * weight;
}

/// Build a concept vector. `idf_weight[i]` scales term i (aligned with
/// `term_freq`); pass all-ones for the unweighted form. Features: the
/// stemmed term, its synonym concepts (x1.4), a 4-char prefix feature
/// (morphological neighbours meet), and character trigrams (typos and
/// identifiers meet halfway). No string formatting in the hot path:
/// features are hashed from byte slices directly.
fn build_vector(term_freq: &[(String, u32)], idf_weight: &[f32]) -> Vec<f32> {
    let mut v = vec![0f32; SEMANTIC_DIMS];
    for (i, (term, tf)) in term_freq.iter().enumerate() {
        let w = (1.0 + (*tf as f32).ln()) * idf_weight.get(i).copied().unwrap_or(1.0);
        add_feature(&mut v, hash_parts(&[term.as_bytes()]), w);
        for c in concepts(term) {
            add_feature(&mut v, hash_parts(&[b"concept:", c.as_bytes()]), w * 1.4);
        }
        let bytes = term.as_bytes();
        if bytes.len() >= 6 {
            add_feature(&mut v, hash_parts(&[b"pre:", &bytes[..4]]), w * 0.35);
        }
        if bytes.len() >= 5 {
            for win in bytes.windows(3) {
                add_feature(&mut v, hash_parts(&[b"tri:", win]), w * 0.15);
            }
        }
    }
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in v.iter_mut() { *x /= norm; }
    }
    v
}

pub fn concept_vector(term_freq: &[(String, u32)]) -> Vec<f32> {
    build_vector(term_freq, &[])
}

/// Sparse query vector: (dimension, weight) pairs, L2-normalised.
/// A query touches only a few dozen of the 256 dimensions, so cosine
/// against a chunk costs that many multiply-adds, not 256.
fn sparse_query_vector(qterms: &[String], idf_weight: &[f32]) -> Vec<(usize, f32)> {
    let tf: Vec<(String, u32)> = qterms.iter().cloned().map(|t| (t, 2)).collect();
    let dense = build_vector(&tf, idf_weight);
    dense.into_iter().enumerate().filter(|(_, x)| *x != 0.0).collect()
}

#[inline]
fn cosine_sparse(sparse: &[(usize, f32)], dense: &[f32]) -> f32 {
    sparse.iter()
        .map(|&(i, w)| w * dense.get(i).copied().unwrap_or(0.0))
        .sum()
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

/// Trigram hash for the fuzzy-expansion index (byte trigrams; consistent
/// between vocabulary terms and query terms).
fn trigram_hash(win: &[u8]) -> u32 {
    let mut h: u32 = 0x811c9dc5;
    for &b in win {
        h ^= b as u32;
        h = h.wrapping_mul(0x01000193);
    }
    h
}

// ---------- indexing ----------

struct ProcessedFile {
    doc: Document,
    chunks: Vec<Chunk>,
}

/// Count terms into `tf_map` without allocating a String per occurrence:
/// only terms not already in the map allocate.
fn count_terms(tf_map: &mut FastMap<String, u32>, len: &mut usize, text: &str, weight: u32) {
    for_each_term(text, &mut |t| {
        match tf_map.get_mut(t) {
            Some(v) => *v += weight,
            None => { tf_map.insert(t.to_string(), weight); }
        }
        *len += weight as usize;
    });
}

fn chunk_term_freq(text: &str, heading: &str, title: &str) -> (Vec<(String, u32)>, usize) {
    let mut tf_map: FastMap<String, u32> = FastMap::default();
    let mut len = 0usize;
    count_terms(&mut tf_map, &mut len, text, 1);
    count_terms(&mut tf_map, &mut len, heading, 3);
    count_terms(&mut tf_map, &mut len, title, 1);
    let mut term_freq: Vec<(String, u32)> = tf_map.into_iter().collect();
    term_freq.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    (term_freq, len.max(1))
}

fn process_file(path: &Path, size: u64, modified: u64) -> Result<ProcessedFile, String> {
    let path_str = path.to_string_lossy().to_string();
    let kind = kind_of(&path_str).ok_or("unsupported")?;
    if size > MAX_FILE_BYTES || size == 0 { return Err("size".into()); }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let text = extract_text(kind, &path_str, &bytes)?;
    if text.trim().len() < 30 { return Err("empty".into()); }
    let doc_id = hash_id(&path_str);
    let title = title_of(path, &text, kind);
    let raw_chunks = chunk_text(&text, kind);
    if raw_chunks.is_empty() { return Err("no chunks".into()); }
    let mut chunk_ids = Vec::with_capacity(raw_chunks.len());
    let mut doc_tokens = 0usize;
    let mut chunks = Vec::with_capacity(raw_chunks.len());
    for (i, rc) in raw_chunks.into_iter().enumerate() {
        let masked = mask_secrets(&rc.text);
        let tokens = estimate_tokens(&masked);
        doc_tokens += tokens;
        let (term_freq, len_terms) = chunk_term_freq(&masked, &rc.heading, &title);
        let content_hash = sha256::sha256_hex16(masked.as_bytes());
        let id = format!("{doc_id}#{i}");
        chunk_ids.push(id.clone());
        chunks.push(Chunk {
            id, doc_id: doc_id.clone(), heading: rc.heading, text: masked,
            tokens, start_line: rc.start_line, term_freq,
            len_terms, vector: Vec::new(), content_hash, term_ids: Vec::new(),
        });
    }
    Ok(ProcessedFile {
        doc: Document {
            id: doc_id, path: path_str, title, kind: kind.to_string(),
            bytes: size, modified, chunk_ids, tokens: doc_tokens, pinned: false,
        },
        chunks,
    })
}

fn collect_files(path: &Path, rules: &IgnoreRules, out: &mut Vec<PathBuf>) {
    fn wanted(path: &Path, rules: &IgnoreRules) -> bool {
        let name = path.file_name().map(|n| n.to_string_lossy());
        let Some(name) = name else { return false };
        if kind_of(&name).is_none() { return false; }
        rules.is_empty() || !rules.ignores(&path.to_string_lossy())
    }
    if path.is_file() {
        if wanted(path, rules) {
            out.push(path.to_path_buf());
        }
        return;
    }
    let entries = match std::fs::read_dir(path) { Ok(e) => e, Err(_) => return };
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if is_dir {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if SKIP_DIRS.contains(&name.as_ref())
                || (name.starts_with('.') && name.len() > 1) {
                continue;
            }
            dirs.push(entry.path());
        } else if wanted(&entry.path(), rules) {
            out.push(entry.path());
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
    /// CPU cores, deleted files drop out. When nothing changed, the
    /// derived search structures are kept as-is (no rebuild at all).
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
        // one stat per file, reused by both the fast path and processing
        let file_meta: Vec<(u64, u64)> = files.iter().map(|f| {
            std::fs::metadata(f).map(|m| {
                (m.len(), m.modified().ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs()).unwrap_or(0))
            }).unwrap_or((0, 0))
        }).collect();

        // existing docs under this root, keyed by path; chunks grouped by
        // document index (one id clone per document, not per chunk)
        let prefix = root_str.trim_end_matches(['/', '\\']).to_string();
        let prefix_slash = format!("{prefix}/");
        let prefix_back = format!("{prefix}\\");
        let under_root = |p: &str| {
            p == prefix || p.starts_with(&prefix_slash) || p.starts_with(&prefix_back)
        };
        // Fast path: the living-index common case. If every file under
        // this root already matches an indexed document (size+mtime)
        // and there are no extras either way, nothing can have changed:
        // return without draining, sorting or rebuilding anything.
        if self.stats_current {
            let by_path: FastMap<&str, &Document> = self.documents.iter()
                .filter(|d| under_root(&d.path))
                .map(|d| (d.path.as_str(), d)).collect();
            if by_path.len() <= files.len()
                && files.iter().zip(file_meta.iter()).all(|(f, &(size, modified))| {
                    let path = f.to_string_lossy();
                    match by_path.get(path.as_ref()) {
                        Some(d) => d.bytes == size && d.modified == modified
                            && !d.chunk_ids.is_empty(),
                        None => self.skipped_files.get(path.as_ref())
                            .map(|&(s, m)| s == size && m == modified)
                            .unwrap_or(false),
                    }
                }) {
                stats.unchanged = by_path.len();
                stats.skipped = files.len() - by_path.len();
                stats.documents = self.documents.len();
                stats.chunks = self.chunks.len();
                stats.tokens = self.total_tokens();
                stats.ms = started.elapsed().as_millis();
                return stats;
            }
        }

        let mut existing: FastMap<String, (Document, Vec<Chunk>)> = FastMap::default();
        {
            let documents = std::mem::take(&mut self.documents);
            let chunks = std::mem::take(&mut self.chunks);
            let mut chunks_by_doc: Vec<Vec<Chunk>> =
                (0..documents.len()).map(|_| Vec::new()).collect();
            let doc_index: FastMap<&str, usize> = documents.iter().enumerate()
                .map(|(i, d)| (d.id.as_str(), i)).collect();
            for c in chunks {
                if let Some(&i) = doc_index.get(c.doc_id.as_str()) {
                    chunks_by_doc[i].push(c);
                }
            }
            let mut kept_docs = Vec::new();
            let mut kept_chunks = Vec::new();
            for (d, chunks) in documents.into_iter().zip(chunks_by_doc) {
                if under_root(&d.path) {
                    existing.insert(d.path.clone(), (d, chunks));
                } else {
                    kept_docs.push(d);
                    kept_chunks.extend(chunks);
                }
            }
            self.documents = kept_docs;
            self.chunks = kept_chunks;
        }

        // decide reuse vs process (size+mtime from one stat per file,
        // passed through to the processor so it does not stat again)
        let mut to_process: Vec<(PathBuf, u64, u64)> = Vec::new();
        let mut reused: Vec<(Document, Vec<Chunk>)> = Vec::new();
        let mut changed_present = 0usize;
        for (file, &(size, modified)) in files.iter().zip(file_meta.iter()) {
            let path_str = file.to_string_lossy();
            if let Some((doc, chunks)) = existing.remove(path_str.as_ref()) {
                if doc.bytes == size && doc.modified == modified && !chunks.is_empty() {
                    stats.unchanged += 1;
                    reused.push((doc, chunks));
                    continue;
                }
                changed_present += 1;
            }
            to_process.push((file.clone(), size, modified));
        }
        // whatever is left in `existing` was deleted (changed files were
        // already removed from it above and counted separately)
        stats.removed = existing.len();
        drop(existing);

        // parallel processing with a shared work counter
        let processed: Vec<Option<ProcessedFile>> = {
            let counter = AtomicUsize::new(0);
            let slots: Vec<std::sync::Mutex<Option<ProcessedFile>>> =
                to_process.iter().map(|_| std::sync::Mutex::new(None)).collect();
            let threads = std::thread::available_parallelism()
                .map(|n| n.get()).unwrap_or(4).min(16).max(1)
                .min(to_process.len().max(1));
            if threads == 1 || to_process.len() < 4 {
                for (i, (f, size, modified)) in to_process.iter().enumerate() {
                    if let Ok(p) = process_file(f, *size, *modified) {
                        *slots[i].lock().unwrap() = Some(p);
                    }
                }
            } else {
                std::thread::scope(|scope| {
                    for _ in 0..threads {
                        scope.spawn(|| loop {
                            let i = counter.fetch_add(1, Ordering::Relaxed);
                            if i >= to_process.len() { break; }
                            let (f, size, modified) = &to_process[i];
                            if let Ok(p) = process_file(f, *size, *modified) {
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
        for (item, (file, size, modified)) in
            processed.into_iter().zip(to_process.iter()) {
            match item {
                Some(p) => {
                    stats.indexed += 1;
                    self.skipped_files.remove(&p.doc.path);
                    self.documents.push(p.doc);
                    self.chunks.extend(p.chunks);
                }
                None => {
                    stats.skipped += 1;
                    self.skipped_files.insert(
                        file.to_string_lossy().to_string(), (*size, *modified));
                }
            }
        }
        // forget skipped files under this root that no longer exist
        if !self.skipped_files.is_empty() {
            let present: std::collections::HashSet<String> = files.iter()
                .map(|f| f.to_string_lossy().to_string()).collect();
            self.skipped_files.retain(|path, _|
                !under_root(path) || present.contains(path));
        }
        // stable order: documents by path, chunks grouped by document
        self.documents.sort_by(|a, b| a.path.cmp(&b.path));
        let order: FastMap<&str, usize> = self.documents.iter().enumerate()
            .map(|(i, d)| (d.id.as_str(), i)).collect();
        self.chunks.sort_by_cached_key(|c| order.get(c.doc_id.as_str()).copied().unwrap_or(usize::MAX));

        // Rebuild only when the corpus actually changed: a file that
        // was skipped before and is skipped again changes nothing.
        let corpus_changed = stats.indexed > 0 || stats.removed > 0
            || (changed_present > 0 && stats.skipped > 0);
        if corpus_changed || !self.stats_current {
            // IDF changed (or first build): concept vectors are rebuilt
            // with the new IDF weights too.
            self.rebuild_stats(true);
        }
        stats.documents = self.documents.len();
        stats.chunks = self.chunks.len();
        stats.tokens = self.total_tokens();
        stats.ms = started.elapsed().as_millis();
        stats
    }

    /// Rebuild derived search structures from documents/chunks.
    /// `recompute_vectors` also rebuilds concept vectors with current
    /// IDF weights (needed after any corpus change; skipped on load
    /// when persisted vectors already carry them).
    fn rebuild_stats(&mut self, recompute_vectors: bool) {
        self.vocab.clear();
        self.vocab_terms.clear();
        self.postings.clear();
        for (ci, chunk) in self.chunks.iter_mut().enumerate() {
            chunk.term_ids.clear();
            chunk.term_ids.reserve(chunk.term_freq.len());
            for (term, tf) in &chunk.term_freq {
                let id = match self.vocab.get(term.as_str()) {
                    Some(&id) => id,
                    None => {
                        let id = self.vocab_terms.len() as u32;
                        self.vocab.insert(term.clone(), id);
                        self.vocab_terms.push(term.clone());
                        self.postings.push(Vec::new());
                        id
                    }
                };
                self.postings[id as usize].push((ci as u32, *tf));
                chunk.term_ids.push(id);
            }
        }
        self.finish_derived();
        if recompute_vectors {
            let max_idf = self.max_idf.max(0.0001);
            for chunk in self.chunks.iter_mut() {
                let mut buf = [0f32; 192];
                let weights: &[f32] = if chunk.term_ids.len() <= buf.len() {
                    for (i, &id) in chunk.term_ids.iter().enumerate() {
                        buf[i] = 0.30 + 0.70 * (self.idf[id as usize] / max_idf);
                    }
                    &buf[..chunk.term_ids.len()]
                } else {
                    // rare very dense chunk: heap weights instead
                    let v: Vec<f32> = chunk.term_ids.iter()
                        .map(|&id| 0.30 + 0.70 * (self.idf[id as usize] / max_idf))
                        .collect();
                    chunk.vector = build_vector(&chunk.term_freq, &v);
                    continue;
                };
                chunk.vector = build_vector(&chunk.term_freq, weights);
            }
        }
        self.stats_current = true;
    }

    /// Derived structures that depend only on postings/term_ids:
    /// IDF, BM25 norms, chunk->doc, heading term ids, concept and
    /// trigram expansion indexes. Shared by rebuild and FM8 load
    /// (load supplies vocab/postings/term_ids from the file directly,
    /// so no term string is ever re-hashed).
    fn finish_derived(&mut self) {
        self.doc_pos.clear();
        for (i, d) in self.documents.iter().enumerate() {
            self.doc_pos.insert(d.id.clone(), i);
        }
        self.chunk_doc = self.chunks.iter()
            .map(|c| self.doc_pos.get(c.doc_id.as_str()).copied().unwrap_or(0) as u32)
            .collect();
        let n = self.chunks.len() as f64;
        self.idf = self.postings.iter().map(|posting| {
            let df = posting.len() as f64;
            (((n - df + 0.5) / (df + 0.5)) + 1.0).ln() as f32
        }).collect();
        self.max_idf = self.idf.iter().copied().fold(0.0f32, f32::max);
        let total_len: usize = self.chunks.iter().map(|c| c.len_terms).sum();
        self.avg_len = if self.chunks.is_empty() { 1.0 }
            else { total_len as f64 / self.chunks.len() as f64 };
        let (k1, b) = (1.2f64, 0.75f64);
        self.chunk_norm = self.chunks.iter()
            .map(|c| (k1 * (1.0 - b + b * (c.len_terms as f64 / self.avg_len))) as f32)
            .collect();
        self.heading_term_ids = self.chunks.iter().map(|c| {
            let mut ids: Vec<u32> = Vec::new();
            if !c.heading.is_empty() {
                for_each_term(&c.heading, &mut |t| {
                    if let Some(&id) = self.vocab.get(t) {
                        ids.push(id);
                    }
                });
                ids.sort_unstable();
                ids.dedup();
            }
            ids
        }).collect();
        self.concept_terms.clear();
        self.trigram_terms.clear();
        for (id, term) in self.vocab_terms.iter().enumerate() {
            for c in concepts(term) {
                self.concept_terms.entry(c).or_default().push(id as u32);
            }
            let bytes = term.as_bytes();
            if bytes.len() >= 5 {
                // stack buffer: no allocation per vocabulary term
                let mut buf = [0u32; 40];
                let n = (bytes.len() - 2).min(buf.len());
                for (i, win) in bytes.windows(3).take(n).enumerate() {
                    buf[i] = trigram_hash(win);
                }
                let hashes = &mut buf[..n];
                hashes.sort_unstable();
                let mut prev = None;
                for &h in hashes.iter() {
                    if prev != Some(h) {
                        self.trigram_terms.entry(h).or_default().push(id as u32);
                        prev = Some(h);
                    }
                }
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
        if raw_chunks.is_empty() { self.rebuild_stats(true); return 0; }
        let mut chunk_ids = Vec::with_capacity(raw_chunks.len());
        let mut doc_tokens = 0usize;
        for (i, rc) in raw_chunks.into_iter().enumerate() {
            let masked = mask_secrets(&rc.text);
            let tokens = estimate_tokens(&masked);
            doc_tokens += tokens;
            let (term_freq, len_terms) = chunk_term_freq(&masked, &rc.heading, &title);
            let content_hash = sha256::sha256_hex16(masked.as_bytes());
            let id = format!("{doc_id}#{i}");
            chunk_ids.push(id.clone());
            self.chunks.push(Chunk {
                id, doc_id: doc_id.clone(), heading: rc.heading, text: masked,
                tokens, start_line: rc.start_line, term_freq,
                len_terms, vector: Vec::new(), content_hash, term_ids: Vec::new(),
            });
        }
        let count = chunk_ids.len();
        self.documents.push(Document {
            id: doc_id, path: name.to_string(), title, kind: kind.to_string(),
            bytes: text.len() as u64, modified: now_secs(), chunk_ids,
            tokens: doc_tokens, pinned: false,
        });
        self.rebuild_stats(true);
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
    let mut out: Vec<String> = Vec::new();
    for_each_term(query, &mut |t| {
        if !out.iter().any(|x| x == t) {
            out.push(t.to_string());
        }
    });
    out
}

/// Case-insensitive substring search without allocating a lowercased
/// copy of the haystack (the 7.0 phrase check lowercased every
/// candidate chunk on every query). `needle_lower` must be lowercase.
fn contains_ci(haystack: &str, needle_lower: &str) -> bool {
    let (h, n) = (haystack.as_bytes(), needle_lower.as_bytes());
    if n.is_empty() || n.len() > h.len() { return false; }
    let (first, second) = (n[0], n.get(1).copied().unwrap_or(0));
    let limit = h.len() - n.len();
    let mut i = 0usize;
    while i <= limit {
        // advance to the next possible start (first two bytes, folded)
        match h[i..=limit].iter()
            .position(|&b| b.to_ascii_lowercase() == first) {
            Some(rel) => i += rel,
            None => return false,
        }
        if h[i + 1].to_ascii_lowercase() == second
            && h[i..i + n.len()].eq_ignore_ascii_case(n) {
            return true;
        }
        i += 1;
    }
    false
}

impl Index {
    /// Hybrid ranking: BM25 over postings (exact + stemmed, precomputed
    /// IDF/norms), synonym-concept expansion, trigram fuzzy expansion
    /// for likely typos, 256-dim IDF-weighted concept-vector cosine,
    /// exact-phrase, query-coverage and heading bonuses, freshness and
    /// source-quality nudges. Sorted by score with human reasons.
    /// Up to 128 hits (7.0 returned up to 200; every surface displays
    /// far fewer, and the goal pool uses 48).
    pub fn search_hits(&self, query: &str) -> Vec<Hit> {
        self.search_hits_top(query, 128)
    }

    /// As `search_hits`, but only the top `limit` hits get reasons
    /// built. Callers that display 10 hits should not pay for 200.
    pub fn search_hits_top(&self, query: &str, limit: usize) -> Vec<Hit> {
        let qterms = expand_query(query);
        if qterms.is_empty() || self.chunks.is_empty() || limit == 0 {
            return Vec::new();
        }
        let n_chunks = self.chunks.len();
        // Dense score arrays + touched list: no hashing in the hot loop.
        let mut scores = vec![0f32; n_chunks];
        let mut matched_mask = vec![0u64; n_chunks];
        let mut touched: Vec<usize> = Vec::with_capacity(n_chunks.min(1024));
        // bit 63 of the mask marks "matched via expansion/fuzzy only"
        const EXPANSION_BIT: u64 = 1u64 << 63;

        let accumulate = |scores: &mut [f32], matched_mask: &mut [u64],
                          touched: &mut Vec<usize>, term_id: u32,
                          weight: f32, mask_bit: u64| {
            let idf = self.idf[term_id as usize] * weight;
            for &(ci, tf) in &self.postings[term_id as usize] {
                let ci = ci as usize;
                if matched_mask[ci] == 0 && scores[ci] == 0.0 {
                    touched.push(ci);
                }
                let tf = tf as f32;
                scores[ci] += idf * (tf * 2.2) / (tf + self.chunk_norm[ci]);
                matched_mask[ci] |= mask_bit;
            }
        };

        let mut qterm_ids: Vec<Option<u32>> = Vec::with_capacity(qterms.len());
        for (qi, term) in qterms.iter().enumerate() {
            let id = self.vocab.get(term.as_str()).copied();
            qterm_ids.push(id);
            if let Some(id) = id {
                let bit = if qi < 63 { 1u64 << qi } else { 0 };
                accumulate(&mut scores, &mut matched_mask, &mut touched, id, 1.0, bit);
            }
        }
        // synonym-concept expansion: terms sharing a concept with the query
        let mut expansion: Vec<u32> = Vec::new();
        for term in &qterms {
            for c in concepts(term) {
                if let Some(ids) = self.concept_terms.get(c) {
                    expansion.extend_from_slice(ids);
                }
            }
        }
        if !expansion.is_empty() {
            expansion.sort_unstable();
            expansion.dedup();
            for id in expansion {
                if qterm_ids.contains(&Some(id)) { continue; }
                accumulate(&mut scores, &mut matched_mask, &mut touched,
                           id, 0.45, EXPANSION_BIT);
            }
        }
        // Fuzzy expansion for query terms the index barely knows (typos,
        // unseen morphological variants): vocabulary terms sharing most
        // character trigrams, weighted by trigram Jaccard similarity.
        let mut fuzzy_names: Vec<String> = Vec::new();
        for (qi, term) in qterms.iter().enumerate() {
            let known = qterm_ids[qi]
                .map(|id| self.postings[id as usize].len())
                .unwrap_or(0);
            // only for terms the index does not know at all: a rare but
            // real term is probably exactly what the user meant, and
            // skipping fuzzy keeps ordinary queries fast
            if known > 0 || term.len() < 5 { continue; }
            let bytes = term.as_bytes();
            let mut q_hashes: Vec<u32> = bytes.windows(3).map(trigram_hash).collect();
            q_hashes.sort_unstable();
            q_hashes.dedup();
            let mut candidates: Vec<u32> = Vec::new();
            for h in &q_hashes {
                if let Some(ids) = self.trigram_terms.get(h) {
                    if ids.len() <= 1024 {
                        candidates.extend_from_slice(ids);
                    }
                }
            }
            if candidates.is_empty() { continue; }
            candidates.sort_unstable();
            // run-length count = shared distinct trigrams per term
            let mut scored: Vec<(f32, u32)> = Vec::new();
            let mut run_start = 0usize;
            for i in 1..=candidates.len() {
                if i == candidates.len() || candidates[i] != candidates[run_start] {
                    let shared = (i - run_start) as f32;
                    let id = candidates[run_start];
                    if Some(id) != qterm_ids[qi] {
                        let term_trigrams =
                            (self.vocab_terms[id as usize].len().saturating_sub(2)).max(1) as f32;
                        let union = q_hashes.len() as f32 + term_trigrams - shared;
                        let jaccard = shared / union.max(1.0);
                        if jaccard >= 0.34 {
                            scored.push((jaccard, id));
                        }
                    }
                    run_start = i;
                }
            }
            scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            for (jaccard, id) in scored.into_iter().take(6) {
                if qterm_ids.contains(&Some(id)) { continue; }
                fuzzy_names.push(self.vocab_terms[id as usize].clone());
                accumulate(&mut scores, &mut matched_mask, &mut touched,
                           id, 0.55 * jaccard, EXPANSION_BIT);
            }
        }
        if touched.is_empty() { return Vec::new(); }

        // sparse IDF-weighted query vector, aligned with chunk vectors
        let max_idf = self.max_idf.max(0.0001);
        let q_weights: Vec<f32> = qterm_ids.iter().map(|id| {
            let idf = id.map(|i| self.idf[i as usize]).unwrap_or(max_idf);
            0.30 + 0.70 * (idf / max_idf)
        }).collect();
        let qvec = sparse_query_vector(&qterms, &q_weights);
        let phrase = query.trim().to_ascii_lowercase();
        let has_phrase = phrase.split_whitespace().count() >= 2 && phrase.len() >= 8;
        let now = now_secs();
        let max_bm25 = touched.iter().map(|&ci| scores[ci])
            .fold(0.0f32, f32::max).max(0.0001);
        let n_qterms = qterms.len().min(63) as f32;

        // rerank only a bounded candidate pool (top-k by BM25-family score)
        let pool = 128usize;
        let mut candidates = touched;
        if candidates.len() > pool {
            candidates.select_nth_unstable_by(pool, |&a, &b|
                scores[b].total_cmp(&scores[a]));
            candidates.truncate(pool);
        }

        // why-reasons are recorded as flags here and only turned into
        // strings for hits that survive sorting/truncation
        const WHY_CLOSE: u8 = 1;
        const WHY_PHRASE: u8 = 2;
        const WHY_RECENT: u8 = 4;
        const WHY_PINNED: u8 = 8;
        let mut ranked: Vec<(usize, f64, u8)> = candidates.into_iter().map(|ci| {
            let bm25 = scores[ci];
            let chunk = &self.chunks[ci];
            let cos = cosine_sparse(&qvec, &chunk.vector).max(0.0);
            let mut score = bm25 + cos * max_bm25 * 0.40;
            let mut flags = 0u8;
            if cos > 0.25 { flags |= WHY_CLOSE; }
            // coverage: matching more distinct query terms beats one
            // term repeated (BM25 alone under-rewards breadth)
            if n_qterms >= 2.0 {
                let matched = (matched_mask[ci] & !EXPANSION_BIT).count_ones() as f32;
                score *= 0.80 + 0.40 * (matched / n_qterms);
            }
            // heading match: the chunk is *about* the query, not just
            // mentioning it
            let heading_ids = &self.heading_term_ids[ci];
            if !heading_ids.is_empty()
                && qterm_ids.iter().flatten()
                    .any(|id| heading_ids.binary_search(id).is_ok()) {
                score *= 1.08;
            }
            if has_phrase && bm25 > max_bm25 * 0.25
                && contains_ci(&chunk.text, &phrase) {
                score *= 1.5;
                flags |= WHY_PHRASE;
            }
            if let Some(doc) = self.documents.get(self.chunk_doc[ci] as usize) {
                let age_days = now.saturating_sub(doc.modified) / 86_400;
                if age_days <= 7 { score *= 1.06; flags |= WHY_RECENT; }
                else if age_days <= 30 { score *= 1.03; }
                match doc.kind.as_str() {
                    "markdown" | "document" | "code" | "ebook" => score *= 1.04,
                    "data" | "table" => score *= 0.97,
                    _ => {}
                }
                if doc.pinned { score *= 1.15; flags |= WHY_PINNED; }
            }
            (ci, score as f64, flags)
        }).filter(|&(_, score, _)| score > 0.0).collect();

        ranked.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));
        ranked.truncate(limit);
        let mut hits: Vec<Hit> = ranked.into_iter().map(|(ci, score, flags)| {
            let mut why: Vec<String> = Vec::new();
            if flags & WHY_CLOSE != 0 { why.push("close in meaning".into()); }
            if flags & WHY_PHRASE != 0 { why.push("exact phrase".into()); }
            if flags & WHY_RECENT != 0 { why.push("recently changed".into()); }
            if flags & WHY_PINNED != 0 { why.push("pinned source".into()); }
            Hit { chunk_index: ci, score, why }
        }).collect();
        for hit in hits.iter_mut() {
            let ci = hit.chunk_index;
            let mask = matched_mask[ci];
            let exact = mask & !EXPANSION_BIT;
            if exact != 0 {
                let names: Vec<String> = qterms.iter().enumerate()
                    .filter(|(i, _)| *i < 63 && (exact >> i) & 1 == 1)
                    .take(4).map(|(_, t)| format!("\u{201c}{t}\u{201d}")).collect();
                if !names.is_empty() {
                    hit.why.insert(0, format!("matches {}", names.join(", ")));
                }
            } else if mask & EXPANSION_BIT != 0 {
                // name the fuzzy neighbour when there is one in this chunk
                let chunk = &self.chunks[ci];
                let fuzzy_hit = fuzzy_names.iter().find(|name| {
                    chunk.term_freq.binary_search_by(|(t, _)| t.as_str().cmp(name)).is_ok()
                });
                match fuzzy_hit {
                    Some(name) => hit.why.insert(0,
                        format!("similar word \u{201c}{name}\u{201d}")),
                    None => hit.why.insert(0, "related terms".into()),
                }
            }
            let chunk = &self.chunks[ci];
            if !chunk.heading.is_empty() {
                let heading_ids = &self.heading_term_ids[ci];
                if qterm_ids.iter().flatten()
                    .any(|id| heading_ids.binary_search(id).is_ok()) {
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

        // only the hits the pool can use (48 + slack), with reasons
        let hits = self.search_hits_top(goal, 64);
        let max_score = hits.first().map(|h| h.score).unwrap_or(1.0).max(0.0001);
        let hit_of: FastMap<usize, &Hit> = hits.iter().map(|h| (h.chunk_index, h)).collect();

        // candidate pool: pinned first, then ranked hits (bounded for MMR)
        let mut pool: Vec<usize> = Vec::new();
        if !pinned_set.is_empty() {
            for (i, c) in self.chunks.iter().enumerate() {
                if pinned_set.contains(c.id.as_str()) { pool.push(i); }
            }
        }
        for h in hits.iter().take(48) {
            if !pool.contains(&h.chunk_index) { pool.push(h.chunk_index); }
        }
        let is_pinned_pool: Vec<bool> = pool.iter()
            .map(|&ci| pinned_set.contains(self.chunks[ci].id.as_str()))
            .collect();

        let mut evidence: Vec<Evidence> = Vec::new();
        let mut omitted: Vec<Omitted> = Vec::new();
        let mut used = 0usize;
        let mut seen_keys: HashSet<&str> = HashSet::new();
        let mut per_doc: Vec<usize> = vec![0; self.documents.len()];
        let mut delta_chunks = 0usize;

        let norm_score = |ci: usize| -> f64 {
            hit_of.get(&ci).map(|h| (h.score / max_score * 100.0).round() / 100.0).unwrap_or(0.0)
        };
        let omit = |omitted: &mut Vec<Omitted>, ci: usize, reason: &str| {
            if omitted.len() < 60 {
                let chunk = &self.chunks[ci];
                if let Some(doc) = self.documents.get(self.chunk_doc[ci] as usize) {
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
        // Pool positions are stable; `alive`/`max_sim` are plain arrays
        // aligned with the pool (no hashing in the selection loop).
        let mut alive = vec![true; pool.len()];
        let mut alive_count = pool.len();
        let mut max_sim = vec![0.0f64; pool.len()];
        while alive_count > 0 {
            let any_pinned = (0..pool.len()).any(|i| alive[i] && is_pinned_pool[i]);
            let mut best_pos: Option<usize> = None;
            let mut best_value = f64::NEG_INFINITY;
            for pos in 0..pool.len() {
                if !alive[pos] { continue; }
                let is_pinned = is_pinned_pool[pos];
                if any_pinned && !is_pinned { continue; }
                let ci = pool[pos];
                let chunk = &self.chunks[ci];
                let rel = hit_of.get(&ci).map(|h| h.score / max_score).unwrap_or(0.05);
                let density = rel / (1.0 + (chunk.tokens as f64 / 900.0));
                let value = if is_pinned { 10.0 + rel } else { density - 0.45 * max_sim[pos] };
                if value > best_value { best_value = value; best_pos = Some(pos); }
            }
            let Some(pos) = best_pos else { break };
            alive[pos] = false;
            alive_count -= 1;
            let ci = pool[pos];
            let chunk = &self.chunks[ci];
            let Some(doc) = self.documents.get(self.chunk_doc[ci] as usize) else { continue };
            let is_pinned = is_pinned_pool[pos];
            let score = norm_score(ci);

            if excluded_set.contains(chunk.id.as_str()) {
                omit(&mut omitted, ci, "excluded by you");
                continue;
            }
            if !is_pinned && opts.already_sent.contains(&chunk.content_hash) {
                omit(&mut omitted, ci, "already sent in this session (delta mode)");
                continue;
            }
            if !is_pinned && seen_keys.contains(chunk.content_hash.as_str()) {
                omit(&mut omitted, ci, "near-duplicate of included evidence");
                continue;
            }
            let doc_idx = self.chunk_doc[ci] as usize;
            if !is_pinned && per_doc[doc_idx] >= 6 {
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
                    seen_keys.insert(chunk.content_hash.as_str());
                    per_doc[doc_idx] += 1;
                    update_max_sim(self, &pool, &alive, &mut max_sim, ci);
                    delta_chunks += 1;
                    evidence.push(Evidence {
                        chunk_id: chunk.id.clone(), doc_id: doc.id.clone(),
                        title: doc.title.clone(), path: doc.path.clone(),
                        citation: citation(doc, chunk), heading: chunk.heading.clone(),
                        text: format!("{truncated}\n\u{2026}[truncated to fit budget]"),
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
            seen_keys.insert(chunk.content_hash.as_str());
            per_doc[doc_idx] += 1;
            update_max_sim(self, &pool, &alive, &mut max_sim, ci);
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
        let mut reported = 0;
        for pos in 0..pool.len() {
            if alive[pos] && reported < 20 {
                omit(&mut omitted, pool[pos], "lower ranked than included evidence");
                reported += 1;
            }
        }

        if evidence.is_empty() {
            warnings.push(if self.chunks.is_empty() {
                "Nothing indexed yet. Index a folder first.".into()
            } else if !opts.already_sent.is_empty() {
                "Nothing new for this goal in this session \u{2014} everything relevant was already sent.".into()
            } else {
                "No evidence matched this goal. Try different words or index more sources.".into()
            });
        }

        let mut package = render_package(goal, &opts.model, budget, &evidence, &omitted, opts.session_id.as_deref());
        let mut used_tokens = estimate_tokens(&package);
        while used_tokens > budget {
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
                    used_tokens = estimate_tokens(&package);
                }
                None => break,
            }
        }
        let manifest_sha256 = sha256::sha256_hex(package.as_bytes());
        GoalResult {
            goal: goal.to_string(), budget_tokens: budget,
            used_tokens, model: opts.model.clone(),
            evidence, omitted, package_markdown: package, warnings,
            manifest_sha256, session_id: opts.session_id.clone(), delta_chunks,
        }
    }
}

/// After selecting chunk `ci`, refresh every alive pool entry's maximum
/// similarity to the selected set (keeps MMR O(pool * selected)).
fn update_max_sim(index: &Index, pool: &[usize], alive: &[bool],
                  max_sim: &mut [f64], ci: usize) {
    let selected = &index.chunks[ci].vector;
    for pos in 0..pool.len() {
        if alive[pos] {
            let s = cosine(&index.chunks[pool[pos]].vector, selected).max(0.0) as f64;
            if s > max_sim[pos] { max_sim[pos] = s; }
        }
    }
}

fn render_package(goal: &str, model: &str, budget: usize,
                  evidence: &[Evidence], omitted: &[Omitted],
                  session_id: Option<&str>) -> String {
    use std::fmt::Write as _;
    let capacity = 512
        + evidence.iter().map(|e| e.text.len() + e.citation.len() + 16).sum::<usize>()
        + omitted.iter().take(20).map(|o| o.citation.len() + 48).sum::<usize>();
    let mut out = String::with_capacity(capacity);
    out.push_str("# Foldmark evidence package\n\n");
    let _ = write!(out, "**Goal:** {goal}\n");
    let _ = write!(out, "**Target model:** {model} \u{b7} **Budget:** ~{budget} tokens (estimate)");
    if let Some(s) = session_id {
        let _ = write!(out, " \u{b7} **Session:** {s} (delta: only material not already sent)");
    }
    out.push_str("\n\nAnswer the goal using ONLY the evidence below. Cite sources inline ");
    out.push_str("using the bracketed citations. If the evidence is insufficient, say what is missing ");
    out.push_str("instead of guessing.\n\n## Evidence\n\n");
    for (i, e) in evidence.iter().enumerate() {
        let _ = write!(out, "### {}. {} {}\n\n{}\n\n", i + 1, e.citation,
            if e.pinned { "(pinned)" } else { "" }, e.text.trim());
    }
    if !omitted.is_empty() {
        out.push_str("## Omitted material (review)\n\n");
        out.push_str("Relevant material left out of this package:\n\n");
        for o in omitted.iter().take(20) {
            let _ = write!(out, "- {} \u{2014} ~{} tokens \u{2014} {}\n",
                o.citation, o.tokens, o.reason);
        }
        out.push('\n');
    }
    out.push_str("---\nGenerated locally by Foldmark Studio 8.0. No data left this machine.\n");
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
        // 8.0 data dir first; a 7.0 sessions file is read (not modified)
        // until the first 8.0 save writes the new location.
        let path = data_dir().join("sessions.json");
        let path = if path.exists() { path }
            else { legacy_file("sessions.json").unwrap_or(path) };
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
        let root = json::Value::obj(vec![("version", json::Value::n(8.0)),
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
    let path = if path.exists() { path }
        else { legacy_file("audit.jsonl").unwrap_or(path) };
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

// ---------- persistence (binary, fast) + 7.0/6.0 migration ----------

fn home_dir() -> PathBuf {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| ".".into());
    PathBuf::from(home)
}

pub fn data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("FOLDMARK_HOME") { return PathBuf::from(d); }
    home_dir().join(".foldmark8")
}

/// A file in the 7.0 data dir, for read-only migration. With
/// FOLDMARK_HOME set there is one explicit home, so no fallback.
fn legacy_file(name: &str) -> Option<PathBuf> {
    if std::env::var_os("FOLDMARK_HOME").is_some() { return None; }
    let path = home_dir().join(".foldmark7").join(name);
    if path.exists() { Some(path) } else { None }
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
    /// Save as FM8: vocabulary stored once, chunks reference term ids,
    /// concept vectors int8-quantized (256 bytes/chunk instead of
    /// 1024). Write-then-rename so a crash never corrupts the index.
    pub fn save(&self) -> Result<PathBuf, String> {
        let dir = data_dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join("index.fm8");
        // Normally the interned vocabulary is current; if chunks were
        // assembled by hand without a rebuild, intern locally for saving.
        let aligned = self.chunks.iter()
            .all(|c| c.term_ids.len() == c.term_freq.len());
        let (local_vocab, local_ids);
        let (vocab_terms, chunk_ids): (&[String], Vec<&[u32]>) = if aligned {
            (&self.vocab_terms,
             self.chunks.iter().map(|c| c.term_ids.as_slice()).collect())
        } else {
            let mut map: FastMap<String, u32> = FastMap::default();
            let mut terms: Vec<String> = Vec::new();
            let mut ids: Vec<Vec<u32>> = Vec::with_capacity(self.chunks.len());
            for chunk in &self.chunks {
                let mut row = Vec::with_capacity(chunk.term_freq.len());
                for (term, _) in &chunk.term_freq {
                    let id = match map.get(term.as_str()) {
                        Some(&id) => id,
                        None => {
                            let id = terms.len() as u32;
                            map.insert(term.clone(), id);
                            terms.push(term.clone());
                            id
                        }
                    };
                    row.push(id);
                }
                ids.push(row);
            }
            local_vocab = terms;
            local_ids = ids;
            (&local_vocab, local_ids.iter().map(|r| r.as_slice()).collect())
        };
        let est = 4096
            + vocab_terms.iter().map(|t| t.len() + 4).sum::<usize>()
            + self.chunks.iter()
                .map(|c| c.text.len() + c.term_freq.len() * 8 + SEMANTIC_DIMS + 96)
                .sum::<usize>();
        let mut w = BinWriter { buf: Vec::with_capacity(est) };
        w.buf.extend_from_slice(b"FM8IDX01");
        w.str_list(&self.roots);
        w.u32(self.skipped_files.len() as u32);
        for (path, &(size, modified)) in &self.skipped_files {
            w.s(path); w.u64(size); w.u64(modified);
        }
        w.str_list(vocab_terms);
        w.u32(self.documents.len() as u32);
        for d in &self.documents {
            w.s(&d.id); w.s(&d.path); w.s(&d.title); w.s(&d.kind);
            w.u64(d.bytes); w.u64(d.modified); w.u64(d.tokens as u64);
            w.buf.push(if d.pinned { 1 } else { 0 });
            w.str_list(&d.chunk_ids);
        }
        w.u32(self.chunks.len() as u32);
        for (chunk, ids) in self.chunks.iter().zip(chunk_ids.iter()) {
            w.s(&chunk.id); w.s(&chunk.doc_id);
            w.s(&chunk.heading); w.s(&chunk.text);
            w.u64(chunk.tokens as u64); w.u64(chunk.start_line as u64);
            w.u64(chunk.len_terms as u64); w.s(&chunk.content_hash);
            w.u32(chunk.term_freq.len() as u32);
            for (id, (_, tf)) in ids.iter().zip(chunk.term_freq.iter()) {
                w.u32(*id);
                w.u32(*tf);
            }
            // int8 quantization with a per-vector scale; renormalised
            // on load, so cosine ranking is effectively unchanged.
            let max_abs = chunk.vector.iter().map(|x| x.abs())
                .fold(0.0f32, f32::max);
            let scale = if max_abs > 0.0 { max_abs / 127.0 } else { 1.0 };
            w.u32(chunk.vector.len() as u32);
            w.f32(scale);
            for v in &chunk.vector {
                w.buf.push((v / scale).round().clamp(-127.0, 127.0) as i8 as u8);
            }
        }
        let tmp = dir.join("index.fm8.tmp");
        std::fs::write(&tmp, &w.buf).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
        Ok(path)
    }

    /// Load the 8.0 index; fall back read-only to a 7.0 FM7 index, then
    /// a 6.0 JSON index. Older files are never modified; the next save
    /// writes FM8 in the 8.0 data dir.
    pub fn load() -> Index {
        if let Ok(d) = std::env::var("FOLDMARK_HOME") {
            let dir = PathBuf::from(d);
            if let Ok(idx) = Self::load_binary(&dir.join("index.fm8")) { return idx; }
            if let Ok(idx) = Self::load_binary(&dir.join("index.fm7")) { return idx; }
            return Self::load_legacy_json(&dir.join("index.json"))
                .unwrap_or_else(|_| Index::new());
        }
        if let Ok(idx) = Self::load_binary(&data_dir().join("index.fm8")) {
            return idx;
        }
        if let Ok(idx) = Self::load_binary(&home_dir().join(".foldmark7/index.fm7")) {
            return idx;
        }
        Self::load_legacy_json(&home_dir().join(".foldmark6/index.json"))
            .unwrap_or_else(|_| Index::new())
    }

    fn load_binary(path: &Path) -> Result<Index, String> {
        let buf = std::fs::read(path).map_err(|e| e.to_string())?;
        if buf.len() < 8 { return Err("index file too small".into()); }
        match &buf[..8] {
            b"FM8IDX01" => Self::load_fm8(&buf),
            b"FM7IDX01" => Self::load_fm7(&buf),
            _ => Err("bad magic".into()),
        }
    }

    fn load_fm8(buf: &[u8]) -> Result<Index, String> {
        let mut r = BinReader { buf, pos: 8 };
        let mut idx = Index::new();
        idx.roots = r.str_list()?;
        let nskipped = r.u32()? as usize;
        for _ in 0..nskipped {
            let path = r.s()?;
            let size = r.u64()?;
            let modified = r.u64()?;
            idx.skipped_files.insert(path, (size, modified));
        }
        idx.vocab_terms = r.str_list()?;
        idx.vocab = idx.vocab_terms.iter().enumerate()
            .map(|(i, t)| (t.clone(), i as u32)).collect();
        idx.postings = vec![Vec::new(); idx.vocab_terms.len()];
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
        idx.chunks.reserve(nchunks.min(1_000_000));
        for ci in 0..nchunks {
            let id = r.s()?; let doc_id = r.s()?; let heading = r.s()?; let text = r.s()?;
            let tokens = r.u64()? as usize;
            let start_line = r.u64()? as usize;
            let len_terms = r.u64()? as usize;
            let content_hash = r.s()?;
            let nterms = r.u32()? as usize;
            let mut term_freq = Vec::with_capacity(nterms.min(100_000));
            let mut term_ids = Vec::with_capacity(nterms.min(100_000));
            for _ in 0..nterms {
                let term_id = r.u32()?;
                let tf = r.u32()?;
                let term = idx.vocab_terms.get(term_id as usize)
                    .ok_or("index file corrupt: term id out of range")?;
                term_freq.push((term.clone(), tf));
                term_ids.push(term_id);
                idx.postings[term_id as usize].push((ci as u32, tf));
            }
            let ndims = r.u32()? as usize;
            let scale = r.f32()?;
            let raw = r.take(ndims.min(4096))?;
            let mut vector: Vec<f32> = raw.iter()
                .map(|&b| b as i8 as f32 * scale).collect();
            let norm = vector.iter().map(|x| x * x).sum::<f32>().sqrt();
            if norm > 0.0 {
                for x in vector.iter_mut() { *x /= norm; }
            }
            idx.chunks.push(Chunk {
                id, doc_id, heading, text, tokens, start_line, term_freq,
                len_terms: len_terms.max(1), vector, content_hash, term_ids,
            });
        }
        // vocab/postings/term_ids came from the file: only the cheap
        // derived structures need building, no term is re-hashed.
        idx.finish_derived();
        idx.stats_current = true;
        Ok(idx)
    }

    /// 7.0 format reader (read-only migration). Vectors are rebuilt at
    /// 256 dims with IDF weights; everything else carries over.
    fn load_fm7(buf: &[u8]) -> Result<Index, String> {
        let mut r = BinReader { buf, pos: 8 };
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
            for _ in 0..ndims { let _ = r.f32()?; } // 7.0 vector: superseded
            idx.chunks.push(Chunk {
                id, doc_id, heading, text, tokens, start_line, term_freq,
                len_terms: len_terms.max(1), vector: Vec::new(),
                content_hash, term_ids: Vec::new(),
            });
        }
        idx.rebuild_stats(true);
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
        let titles: FastMap<String, String> = idx.documents.iter()
            .map(|d| (d.id.clone(), d.title.clone())).collect();
        if let Some(chunks) = root.get("chunks").and_then(|v| v.as_arr()) {
            for c in chunks {
                let text = c.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let heading = c.get("heading").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let doc_id = c.get("doc_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let title = titles.get(&doc_id).map(|t| t.as_str()).unwrap_or("");
                let (term_freq, len_terms) = chunk_term_freq(&text, &heading, title);
                let content_hash = sha256::sha256_hex16(text.as_bytes());
                idx.chunks.push(Chunk {
                    id: c.get("id").and_then(|v| v.as_str()).unwrap_or("").into(),
                    doc_id, heading, text,
                    tokens: c.get("tokens").and_then(|v| v.as_f64()).unwrap_or(0.0) as usize,
                    start_line: c.get("start_line").and_then(|v| v.as_f64()).unwrap_or(1.0) as usize,
                    term_freq, len_terms, vector: Vec::new(),
                    content_hash, term_ids: Vec::new(),
                });
            }
        }
        idx.rebuild_stats(true);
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
        let dir = std::env::temp_dir().join(format!("foldmark8-{name}-{}", std::process::id()));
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
    fn synonym_and_fuzzy_search() {
        let mut idx = Index::new();
        idx.add_text_document("garden.md", "markdown",
            "# Garden\nTomatoes need deep watering twice a week in summer. \
             Basil prefers frequent light watering and wilts in dry soil.\
             Mint spreads aggressively in the herb bed near the fence.\n");
        idx.add_text_document("budget.csv", "table",
            "month,category,amount\nJanuary,Rent,45000\nJanuary,Groceries,18000\n\
             February,Rent,45000\nFebruary,Transport,6500\n");
        // synonym-only queries: the query word never appears in the corpus
        let hits = idx.search_hits("irrigation");
        assert!(!hits.is_empty(), "irrigation should find watering");
        assert!(idx.chunks[hits[0].chunk_index].text.contains("watering"));
        assert!(hits[0].why.iter().any(|w| w.contains("related")));
        let hits = idx.search_hits("lease");
        assert!(idx.chunks[hits[0].chunk_index].text.contains("Rent"));
        // typo: trigram fuzzy expansion finds the intended term
        let hits = idx.search_hits("waterng");
        assert!(!hits.is_empty(), "waterng should fuzzy-match watering");
        assert!(idx.chunks[hits[0].chunk_index].text.contains("watering"));
        assert!(hits[0].why.iter().any(|w| w.contains("similar word")),
            "why: {:?}", hits[0].why);
        // vectors are 256-dim and L2-normalised; top-k limit is honoured
        assert!(idx.chunks.iter().all(|c| c.vector.len() == 256));
        let norm: f32 = idx.chunks[0].vector.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 0.001, "norm {norm}");
        assert_eq!(idx.search_hits_top("watering rent", 1).len(), 1);
    }

    #[test]
    fn coverage_beats_repetition() {
        let mut idx = Index::new();
        idx.add_text_document("repeat.md", "markdown",
            "# Repeat\nalpha alpha alpha alpha alpha alpha alpha alpha \
             filler words to pad this chunk out to a similar length overall \
             so length normalisation does not decide the ranking by itself.\n");
        idx.add_text_document("broad.md", "markdown",
            "# Broad\nalpha beta gamma are the three signals discussed here \
             with filler words to pad this chunk out to a similar length \
             overall so the comparison stays about coverage not size.\n");
        let hits = idx.search_hits("alpha beta gamma");
        assert!(idx.chunks[hits[0].chunk_index].text.contains("beta"),
            "broad coverage should rank first: {:?}",
            hits.iter().map(|h| &idx.chunks[h.chunk_index].heading).collect::<Vec<_>>());
    }

    #[test]
    fn fm7_index_migrates_read_only() {
        // hand-build a minimal 7.0-format index file and load it
        let dir = std::env::temp_dir()
            .join(format!("foldmark8-fm7-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("index.fm7");
        let mut w = BinWriter { buf: Vec::new() };
        w.buf.extend_from_slice(b"FM7IDX01");
        w.str_list(&["/tmp".to_string()]);
        w.u32(1);
        w.s("doc1"); w.s("/tmp/notes.md"); w.s("Notes"); w.s("markdown");
        w.u64(100); w.u64(1_700_000_000); w.u64(20);
        w.buf.push(0);
        w.str_list(&["doc1#0".to_string()]);
        w.u32(1);
        w.s("doc1#0"); w.s("doc1"); w.s("Watering");
        w.s("Tomatoes need deep watering twice a week in summer heat.");
        w.u64(12); w.u64(1); w.u64(9); w.s("0123456789abcdef");
        w.u32(3);
        for (term, tf) in [("tomato", 1), ("water", 2), ("summer", 1)] {
            w.s(term); w.u32(tf);
        }
        w.u32(128);
        for _ in 0..128 { w.f32(0.0); }
        std::fs::write(&path, &w.buf).unwrap();
        let before = std::fs::read(&path).unwrap();
        let idx = Index::load_binary(&path).unwrap();
        assert_eq!(idx.documents.len(), 1);
        assert_eq!(idx.chunks[0].vector.len(), 256, "vectors rebuilt at 8.0 dims");
        assert!(!idx.search_hits("irrigation").is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), before, "7.0 file untouched");
    }

    #[test]
    fn binary_persistence_round_trip() {
        let dir = sample_dir("persist");
        let home = std::env::temp_dir().join(format!("foldmark8-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::env::set_var("FOLDMARK_HOME", &home);
        let mut idx = Index::new();
        idx.index_path(&dir);
        let saved = idx.save().unwrap();
        assert!(saved.ends_with("index.fm8"), "saved to {saved:?}");
        let loaded = Index::load();
        assert!(loaded.chunks.iter().all(|c| c.vector.len() == 256));
        assert_eq!(loaded.documents.len(), idx.documents.len());
        assert_eq!(loaded.chunks.len(), idx.chunks.len());
        assert!(!loaded.search_hits("congestion window").is_empty());
        std::env::remove_var("FOLDMARK_HOME");
    }
}
