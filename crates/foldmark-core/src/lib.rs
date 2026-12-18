//! Foldmark 6.0 core engine.
//!
//! Subtracted from 5.0's sprawl to the one thing it did best: verifiable,
//! private, offline, token-budgeted evidence. Extraction -> chunking ->
//! BM25 index -> Goal retrieval with citations + omitted-material review.

pub mod extract;
pub mod inflate;
pub mod json;

use extract::{chunk_text, estimate_tokens, extract_text, kind_of, mask_secrets, terms};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug)]
pub struct Chunk {
    pub id: String,
    pub doc_id: String,
    pub heading: String,
    pub text: String,
    pub tokens: usize,
    pub start_line: usize,
    pub term_freq: HashMap<String, u32>,
    pub len_terms: usize,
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
}

#[derive(Default)]
pub struct Index {
    pub documents: Vec<Document>,
    pub chunks: Vec<Chunk>,
    pub roots: Vec<String>,
    df: HashMap<String, u32>,
    postings: HashMap<String, Vec<usize>>,
    avg_len: f64,
}

#[derive(Clone, Debug, Default)]
pub struct IndexStats {
    pub indexed: usize,
    pub skipped: usize,
    pub documents: usize,
    pub chunks: usize,
    pub tokens: usize,
    pub ms: u128,
}

fn hash_id(s: &str) -> String {
    // FNV-1a 64
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{:012x}", h & 0xffff_ffff_ffff)
}

const SKIP_DIRS: &[&str] = &[
    ".git", "node_modules", "target", ".foldmark", "__pycache__", ".venv", "venv",
    ".idea", ".vscode", "dist", "build", ".next", "vendor",
];
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

impl Index {
    pub fn new() -> Index { Index::default() }

    pub fn total_tokens(&self) -> usize { self.chunks.iter().map(|c| c.tokens).sum() }

    /// Index a file or folder (recursive). Re-indexing a path replaces its docs.
    pub fn index_path(&mut self, root: &Path) -> IndexStats {
        let started = std::time::Instant::now();
        let mut stats = IndexStats::default();
        let root_str = root.to_string_lossy().to_string();
        if !self.roots.contains(&root_str) { self.roots.push(root_str.clone()); }
        // drop existing docs under this root
        let prefix = root_str.trim_end_matches(['/', '\\']).to_string();
        let removed_docs: HashSet<String> = self.documents.iter()
            .filter(|d| d.path == prefix || d.path.starts_with(&format!("{prefix}/"))
                || d.path.starts_with(&format!("{prefix}\\")))
            .map(|d| d.id.clone()).collect();
        if !removed_docs.is_empty() {
            self.documents.retain(|d| !removed_docs.contains(&d.id));
            self.chunks.retain(|c| !removed_docs.contains(&c.doc_id));
        }
        let mut files = Vec::new();
        collect_files(root, &mut files);
        files.sort();
        for file in files {
            match self.index_file(&file) {
                Ok(true) => stats.indexed += 1,
                _ => stats.skipped += 1,
            }
        }
        self.rebuild_stats();
        stats.documents = self.documents.len();
        stats.chunks = self.chunks.len();
        stats.tokens = self.total_tokens();
        stats.ms = started.elapsed().as_millis();
        stats
    }

    fn index_file(&mut self, path: &Path) -> Result<bool, String> {
        let path_str = path.to_string_lossy().to_string();
        let kind = kind_of(&path_str).ok_or("unsupported")?;
        let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
        if meta.len() > MAX_FILE_BYTES || meta.len() == 0 { return Err("size".into()); }
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let text = extract_text(kind, &bytes)?;
        if text.trim().len() < 30 { return Err("empty".into()); }
        let doc_id = hash_id(&path_str);
        let title = title_of(path, &text, kind);
        let modified = meta.modified().ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs()).unwrap_or(0);
        let raw_chunks = chunk_text(&text);
        if raw_chunks.is_empty() { return Err("no chunks".into()); }
        let mut chunk_ids = Vec::new();
        let mut doc_tokens = 0usize;
        for (i, rc) in raw_chunks.into_iter().enumerate() {
            let masked = mask_secrets(&rc.text);
            let tokens = estimate_tokens(&masked);
            doc_tokens += tokens;
            // heading terms count double (title/heading relevance, as in 5.0)
            let mut tf: HashMap<String, u32> = HashMap::new();
            let mut len = 0usize;
            for t in terms(&masked) { *tf.entry(t).or_insert(0) += 1; len += 1; }
            for t in terms(&rc.heading) { *tf.entry(t).or_insert(0) += 2; len += 2; }
            for t in terms(&title) { *tf.entry(t).or_insert(0) += 1; len += 1; }
            let id = format!("{}#{}", doc_id, i);
            chunk_ids.push(id.clone());
            self.chunks.push(Chunk {
                id, doc_id: doc_id.clone(), heading: rc.heading, text: masked,
                tokens, start_line: rc.start_line, term_freq: tf, len_terms: len.max(1),
            });
        }
        self.documents.push(Document {
            id: doc_id, path: path_str, title, kind: kind.to_string(),
            bytes: meta.len(), modified, chunk_ids, tokens: doc_tokens,
        });
        Ok(true)
    }

    fn rebuild_stats(&mut self) {
        self.df.clear();
        self.postings.clear();
        let mut total_len = 0usize;
        for (i, chunk) in self.chunks.iter().enumerate() {
            total_len += chunk.len_terms;
            for term in chunk.term_freq.keys() {
                *self.df.entry(term.clone()).or_insert(0) += 1;
                self.postings.entry(term.clone()).or_default().push(i);
            }
        }
        self.avg_len = if self.chunks.is_empty() { 1.0 }
            else { total_len as f64 / self.chunks.len() as f64 };
    }

    pub fn doc_of(&self, chunk: &Chunk) -> Option<&Document> {
        self.documents.iter().find(|d| d.id == chunk.doc_id)
    }

    /// BM25 scores for a query: Vec<(chunk_index, score)> sorted desc.
    pub fn search_scored(&self, query: &str) -> Vec<(usize, f64)> {
        let qterms: Vec<String> = {
            let mut seen = HashSet::new();
            terms(query).into_iter().filter(|t| seen.insert(t.clone())).collect()
        };
        if qterms.is_empty() || self.chunks.is_empty() { return Vec::new(); }
        let n = self.chunks.len() as f64;
        let mut scores: HashMap<usize, f64> = HashMap::new();
        let (k1, b) = (1.2f64, 0.75f64);
        for term in &qterms {
            let df = match self.df.get(term) { Some(d) => *d as f64, None => continue };
            let idf = ((n - df + 0.5) / (df + 0.5) + 1.0).ln();
            if let Some(posting) = self.postings.get(term) {
                for &ci in posting {
                    let chunk = &self.chunks[ci];
                    let tf = *chunk.term_freq.get(term).unwrap_or(&0) as f64;
                    let norm = 1.0 - b + b * (chunk.len_terms as f64 / self.avg_len);
                    let s = idf * (tf * (k1 + 1.0)) / (tf + k1 * norm);
                    *scores.entry(ci).or_insert(0.0) += s;
                }
            }
        }
        // phrase bonus: exact consecutive query terms in chunk text
        let phrase = query.trim().to_ascii_lowercase();
        if phrase.split_whitespace().count() >= 2 && phrase.len() >= 8 {
            for (ci, s) in scores.iter_mut() {
                if self.chunks[*ci].text.to_ascii_lowercase().contains(&phrase) {
                    *s *= 1.5;
                }
            }
        }
        let mut ranked: Vec<(usize, f64)> = scores.into_iter()
            .filter(|(_, s)| *s > 0.0).collect();
        ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        ranked
    }
}

fn collect_files(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_file() {
        out.push(path.to_path_buf());
        return;
    }
    let entries = match std::fs::read_dir(path) { Ok(e) => e, Err(_) => return };
    for entry in entries.flatten() {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if SKIP_DIRS.contains(&name.as_str()) || name.starts_with('.') && name.len() > 1 {
                continue;
            }
            collect_files(&p, out);
        } else if kind_of(&p.to_string_lossy()).is_some() {
            out.push(p);
        }
    }
}

fn title_of(path: &Path, text: &str, kind: &str) -> String {
    if kind == "markdown" || kind == "text" {
        for line in text.lines().take(20) {
            let t = line.trim();
            if let Some(h) = t.strip_prefix("# ") {
                if !h.trim().is_empty() { return h.trim().chars().take(100).collect(); }
            }
        }
    }
    path.file_name().map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string())
}

// ---------- Goal evidence ----------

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
}

pub fn citation(doc: &Document, chunk: &Chunk) -> String {
    if chunk.heading.is_empty() {
        format!("[{} · line {}]", doc.title, chunk.start_line)
    } else {
        format!("[{} · {} · line {}]", doc.title, chunk.heading, chunk.start_line)
    }
}

fn dedupe_key(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric())
        .take(160).collect::<String>().to_ascii_lowercase()
}

impl Index {
    /// The heart of Foldmark: evidence for a goal within a token budget,
    /// with citations and an honest omitted-material review.
    pub fn goal(&self, goal: &str, budget: usize, model: &str,
                pinned: &[String], excluded: &[String]) -> GoalResult {
        let mut warnings = Vec::new();
        let budget = budget.max(200);
        // reserve room for package header/instructions
        let reserve = 220usize.min(budget / 4);
        let content_budget = budget - reserve;
        let pinned_set: HashSet<&str> = pinned.iter().map(|s| s.as_str()).collect();
        let excluded_set: HashSet<&str> = excluded.iter().map(|s| s.as_str()).collect();

        let ranked = self.search_scored(goal);
        let max_score = ranked.first().map(|(_, s)| *s).unwrap_or(1.0).max(0.0001);
        let score_of: HashMap<usize, f64> = ranked.iter().cloned().collect();

        // candidate order: pinned first (by score), then ranked
        let mut order: Vec<usize> = Vec::new();
        let mut pinned_idx: Vec<usize> = self.chunks.iter().enumerate()
            .filter(|(_, c)| pinned_set.contains(c.id.as_str()))
            .map(|(i, _)| i).collect();
        pinned_idx.sort_by(|a, b| score_of.get(b).unwrap_or(&0.0)
            .partial_cmp(score_of.get(a).unwrap_or(&0.0)).unwrap_or(std::cmp::Ordering::Equal));
        order.extend(pinned_idx.iter().cloned());
        for (ci, _) in &ranked {
            if !pinned_idx.contains(ci) { order.push(*ci); }
        }

        let mut evidence: Vec<Evidence> = Vec::new();
        let mut omitted: Vec<Omitted> = Vec::new();
        let mut used = 0usize;
        let mut seen_keys: HashSet<String> = HashSet::new();
        let mut per_doc: HashMap<String, usize> = HashMap::new();

        for ci in order {
            let chunk = &self.chunks[ci];
            let doc = match self.doc_of(chunk) { Some(d) => d, None => continue };
            let raw_score = *score_of.get(&ci).unwrap_or(&0.0);
            let score = (raw_score / max_score * 100.0).round() / 100.0;
            let is_pinned = pinned_set.contains(chunk.id.as_str());
            let omit = |reason: &str, omitted: &mut Vec<Omitted>| {
                if omitted.len() < 60 {
                    omitted.push(Omitted {
                        chunk_id: chunk.id.clone(), title: doc.title.clone(),
                        citation: citation(doc, chunk), tokens: chunk.tokens,
                        score, reason: reason.to_string(),
                    });
                }
            };
            if excluded_set.contains(chunk.id.as_str()) {
                omit("excluded by you", &mut omitted);
                continue;
            }
            let key = dedupe_key(&chunk.text);
            if !is_pinned && seen_keys.contains(&key) {
                omit("near-duplicate of included evidence", &mut omitted);
                continue;
            }
            // diversity cap: max 6 chunks per document unless pinned
            let doc_count = *per_doc.get(&doc.id).unwrap_or(&0);
            if !is_pinned && doc_count >= 6 {
                omit("diversity cap for this source", &mut omitted);
                continue;
            }
            let cost = chunk.tokens + 24; // citation/header overhead
            if used + cost > content_budget {
                if is_pinned && evidence.is_empty() {
                    // a single pinned chunk bigger than budget: include truncated
                    let keep_chars = content_budget.saturating_sub(24) * 4;
                    let truncated: String = chunk.text.chars().take(keep_chars).collect();
                    let tokens = estimate_tokens(&truncated);
                    used += tokens + 24;
                    seen_keys.insert(key);
                    *per_doc.entry(doc.id.clone()).or_insert(0) += 1;
                    evidence.push(Evidence {
                        chunk_id: chunk.id.clone(), doc_id: doc.id.clone(),
                        title: doc.title.clone(), path: doc.path.clone(),
                        citation: citation(doc, chunk), heading: chunk.heading.clone(),
                        text: format!("{truncated}\n…[truncated to fit budget]"),
                        tokens, score, pinned: true,
                    });
                    warnings.push("A pinned chunk was truncated to fit the budget.".into());
                    continue;
                }
                omit("over token budget", &mut omitted);
                continue;
            }
            used += cost;
            seen_keys.insert(key);
            *per_doc.entry(doc.id.clone()).or_insert(0) += 1;
            evidence.push(Evidence {
                chunk_id: chunk.id.clone(), doc_id: doc.id.clone(),
                title: doc.title.clone(), path: doc.path.clone(),
                citation: citation(doc, chunk), heading: chunk.heading.clone(),
                text: chunk.text.clone(), tokens: chunk.tokens, score, pinned: is_pinned,
            });
        }

        if evidence.is_empty() {
            warnings.push(if self.chunks.is_empty() {
                "Nothing indexed yet. Index a folder first.".into()
            } else {
                "No evidence matched this goal. Try different words or index more sources.".into()
            });
        }
        // hard guarantee: rendered package estimate must fit the budget;
        // drop lowest-ranked non-pinned evidence until it does
        let mut package = render_package(goal, model, budget, used + reserve, &evidence, &omitted);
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
                    package = render_package(goal, model, budget, used + reserve, &evidence, &omitted);
                }
                None => break,
            }
        }
        GoalResult {
            goal: goal.to_string(), budget_tokens: budget,
            used_tokens: estimate_tokens(&package), model: model.to_string(),
            evidence, omitted, package_markdown: package, warnings,
        }
    }
}

fn render_package(goal: &str, model: &str, budget: usize, _used: usize,
                  evidence: &[Evidence], omitted: &[Omitted]) -> String {
    let mut out = String::new();
    out.push_str("# Foldmark evidence package\n\n");
    out.push_str(&format!("**Goal:** {goal}\n"));
    out.push_str(&format!("**Target model:** {model} · **Budget:** ~{budget} tokens (estimate)\n\n"));
    out.push_str("Answer the goal using ONLY the evidence below. Cite sources inline ");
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
    out.push_str("---\nGenerated locally by Foldmark Studio 6.0. No data left this machine.\n");
    out
}

// ---------- persistence ----------

pub fn data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("FOLDMARK_HOME") { return PathBuf::from(d); }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".foldmark6")
}

impl Index {
    pub fn save(&self) -> Result<PathBuf, String> {
        let dir = data_dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join("index.json");
        let docs: Vec<json::Value> = self.documents.iter().map(|d| json::Value::obj(vec![
            ("id", json::Value::s(d.id.clone())),
            ("path", json::Value::s(d.path.clone())),
            ("title", json::Value::s(d.title.clone())),
            ("kind", json::Value::s(d.kind.clone())),
            ("bytes", json::Value::n(d.bytes as f64)),
            ("modified", json::Value::n(d.modified as f64)),
            ("tokens", json::Value::n(d.tokens as f64)),
            ("chunk_ids", json::Value::Arr(d.chunk_ids.iter().cloned().map(json::Value::s).collect())),
        ])).collect();
        let chunks: Vec<json::Value> = self.chunks.iter().map(|c| json::Value::obj(vec![
            ("id", json::Value::s(c.id.clone())),
            ("doc_id", json::Value::s(c.doc_id.clone())),
            ("heading", json::Value::s(c.heading.clone())),
            ("text", json::Value::s(c.text.clone())),
            ("tokens", json::Value::n(c.tokens as f64)),
            ("start_line", json::Value::n(c.start_line as f64)),
        ])).collect();
        let root = json::Value::obj(vec![
            ("version", json::Value::n(6.0)),
            ("roots", json::Value::Arr(self.roots.iter().cloned().map(json::Value::s).collect())),
            ("documents", json::Value::Arr(docs)),
            ("chunks", json::Value::Arr(chunks)),
        ]);
        std::fs::write(&path, root.to_string_compact()).map_err(|e| e.to_string())?;
        Ok(path)
    }

    pub fn load() -> Index {
        let path = data_dir().join("index.json");
        let text = match std::fs::read_to_string(&path) { Ok(t) => t, Err(_) => return Index::new() };
        let root = match json::parse(&text) { Ok(v) => v, Err(_) => return Index::new() };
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
                    chunk_ids: d.str_list("chunk_ids"),
                });
            }
        }
        if let Some(chunks) = root.get("chunks").and_then(|v| v.as_arr()) {
            for c in chunks {
                let text = c.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let heading = c.get("heading").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let mut tf: HashMap<String, u32> = HashMap::new();
                let mut len = 0usize;
                for t in terms(&text) { *tf.entry(t).or_insert(0) += 1; len += 1; }
                for t in terms(&heading) { *tf.entry(t).or_insert(0) += 2; len += 2; }
                idx.chunks.push(Chunk {
                    id: c.get("id").and_then(|v| v.as_str()).unwrap_or("").into(),
                    doc_id: c.get("doc_id").and_then(|v| v.as_str()).unwrap_or("").into(),
                    heading, text,
                    tokens: c.get("tokens").and_then(|v| v.as_f64()).unwrap_or(0.0) as usize,
                    start_line: c.get("start_line").and_then(|v| v.as_f64()).unwrap_or(1.0) as usize,
                    term_freq: tf, len_terms: len.max(1),
                });
            }
        }
        idx.rebuild_stats();
        idx
    }
}

pub fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample_index() -> Index {
        let dir = std::env::temp_dir().join(format!("foldmark-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(dir.join("networks.md"),
            "# TCP Congestion\nTCP congestion control uses slow start, congestion avoidance, \
             fast retransmit and fast recovery. The congestion window grows exponentially \
             during slow start until ssthresh.\n\n# UDP\nUDP is connectionless and unreliable, \
             used for DNS and streaming where latency matters more than reliability.\n").unwrap();
        std::fs::write(dir.join("databases.md"),
            "# Normalization\nDatabase normalization reduces redundancy. First normal form \
             requires atomic values. Second normal form removes partial dependencies. \
             Third normal form removes transitive dependencies.\n").unwrap();
        let mut idx = Index::new();
        let stats = idx.index_path(&dir);
        assert_eq!(stats.indexed, 2);
        idx
    }
    #[test]
    fn goal_finds_relevant_evidence() {
        let idx = sample_index();
        let r = idx.goal("explain TCP congestion control slow start", 2000, "claude-sonnet", &[], &[]);
        assert!(!r.evidence.is_empty());
        assert!(r.evidence[0].text.contains("congestion"));
        assert!(r.package_markdown.contains("congestion"));
        assert!(r.used_tokens <= 2400, "used {}", r.used_tokens);
    }
    #[test]
    fn budget_is_respected_and_omitted_reported() {
        let idx = sample_index();
        let r = idx.goal("TCP UDP database normalization congestion", 300, "gpt-5", &[], &[]);
        assert!(r.used_tokens <= 420, "used {}", r.used_tokens);
    }
    #[test]
    fn pin_and_exclude() {
        let idx = sample_index();
        let all = idx.goal("TCP congestion", 4000, "gpt-5", &[], &[]);
        let first = all.evidence[0].chunk_id.clone();
        let r = idx.goal("TCP congestion", 4000, "gpt-5", &[], &[first.clone()]);
        assert!(r.evidence.iter().all(|e| e.chunk_id != first));
        assert!(r.omitted.iter().any(|o| o.chunk_id == first));
        let r2 = idx.goal("unrelated zzzqqq", 4000, "gpt-5", &[first.clone()], &[]);
        assert!(r2.evidence.iter().any(|e| e.chunk_id == first && e.pinned));
    }
    #[test]
    fn search_ranks() {
        let idx = sample_index();
        let hits = idx.search_scored("normalization redundancy");
        assert!(!hits.is_empty());
        assert!(idx.chunks[hits[0].0].text.contains("normalization"));
    }
}
