//! Foldmark smart pack — 9.1 ships a real MiniLM runtime (bert.rs).
//!
//! What this crate IS: the model registry (which models, which tier,
//! licence, size, dimension), the pinned-hash manifest format a pack
//! download must satisfy before it is trusted, a hand-rolled WordPiece
//! tokenizer (the tokenization half of BERT-family embedding models),
//! int8-quantized embedding storage + cosine math, mean pooling, and
//! the hybrid-fusion scoring that combines BM25 / concept / dense
//! signals with an explainable decomposition.
//!
//! What this crate is NOT: a neural inference runtime. No ONNX (or any
//! other) model executes in Foldmark 9.0 core, no model file is bundled,
//! and nothing is downloaded. [`pack_status`] says so in machine-readable
//! form, and the engine label everywhere in Foldmark stays
//! "core/concept" until a real runtime lands behind this interface.
//! The pieces here are the plug-in surface: when a runtime arrives it
//! supplies `Vec<f32>` embeddings, and storage/fusion/receipts already
//! know what to do with them. Tests use synthetic vectors and say so.
//!
//! Zero external crates, like the rest of Foldmark core.

use std::collections::HashMap;

pub mod bert;

// ---------- model registry ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// Core ships in the base download; no model.
    Core,
    /// Optional ~25–40 MB download (planned, not bundled in 9.0 core).
    Smart,
    /// Optional ~120–180 MB download (planned, not bundled in 9.0 core).
    Pro,
}

impl Tier {
    pub fn label(&self) -> &'static str {
        match self {
            Tier::Core => "core",
            Tier::Smart => "smart",
            Tier::Pro => "pro",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ModelEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub tier: Tier,
    pub dim: usize,
    pub params_millions: f32,
    /// Approximate int8-quantized ONNX size on disk, MB (public figures,
    /// plan §5.1; verify against the actual artefact before any release).
    pub int8_mb: f32,
    pub license: &'static str,
    pub context_tokens: usize,
    pub languages: &'static str,
    /// Prefixes the model family expects (e5: "query: " / "passage: ").
    pub query_prefix: &'static str,
    pub passage_prefix: &'static str,
    pub recommended: bool,
    pub notes: &'static str,
}

/// The registry. Sizes/licences are the researched plan figures
/// (PLAN-9.0 §5.1); no entry is downloadable through Foldmark yet and
/// none has a pinned hash until a real artefact is chosen, built and
/// hashed — see [`Manifest`]. Inventing a hash here would be theatre.
pub fn registry() -> &'static [ModelEntry] {
    &[
        ModelEntry {
            id: "bge-small-en-v1.5-int8",
            name: "BGE small English v1.5 (int8 ONNX)",
            tier: Tier::Smart,
            dim: 384,
            params_millions: 33.4,
            int8_mb: 33.0,
            license: "MIT",
            context_tokens: 512,
            languages: "English",
            query_prefix: "",
            passage_prefix: "",
            recommended: false,
            notes: "Planned Smart default; not yet shipped as a pack (9.1 ships MiniLM).",
        },
        ModelEntry {
            id: "all-minilm-l6-v2-int8",
            name: "all-MiniLM-L6-v2 (int8 ONNX)",
            tier: Tier::Smart,
            dim: 384,
            params_millions: 22.7,
            int8_mb: 23.0,
            license: "Apache-2.0",
            context_tokens: 256,
            languages: "English",
            query_prefix: "",
            passage_prefix: "",
            recommended: true,
            notes: "Shipped in 9.1 as foldmark-minilm-l6-v2.fmpack (23.3 MB, int8, pinned hashes); real BERT runtime in bert.rs.",
        },
        ModelEntry {
            id: "paraphrase-multilingual-minilm-l12-v2-pruned-int8",
            name: "Paraphrase multilingual MiniLM L12 (vocab-pruned int8)",
            tier: Tier::Smart,
            dim: 384,
            params_millions: 118.0,
            int8_mb: 42.5,
            license: "Apache-2.0",
            context_tokens: 256,
            languages: "Latin + Arabic/Urdu scripts (pruned from 50+ languages)",
            query_prefix: "",
            passage_prefix: "",
            recommended: true,
            notes: "Shipped in 10.0 as foldmark-multilingual-l12.fmpack (42.5 MB, int8, vocab pruned 250002 -> 50416 keeping Latin + Arabic-Urdu, pinned hashes); SentencePiece unigram runtime in bert.rs/lib.rs.",
        },
        ModelEntry {
            id: "multilingual-e5-small-int8",
            name: "Multilingual E5 small (int8 ONNX)",
            tier: Tier::Pro,
            dim: 384,
            params_millions: 118.0,
            int8_mb: 115.0,
            license: "MIT",
            context_tokens: 512,
            languages: "100+ incl. Urdu",
            query_prefix: "query: ",
            passage_prefix: "passage: ",
            recommended: false,
            notes: "Evaluated for 10.0 and not shipped: same 118M XLM-R body as the paraphrase model, full int8 118 MB, needs query:/passage: prefixes. The pruned paraphrase pack covers Urdu at 42.5 MB.",
        },
    ]
}

pub fn model_by_id(id: &str) -> Option<&'static ModelEntry> {
    registry().iter().find(|m| m.id == id)
}

// ---------- pinned-hash manifest ----------

/// A pack manifest: the contract a downloaded model artefact must
/// satisfy. Text format (one `key = value` per line, `#` comments):
///
/// ```text
/// foldmark-pack-manifest = 1
/// model_id = bge-small-en-v1.5-int8
/// file = model_quantized.onnx
/// bytes = 34000000
/// sha256 = <64 lowercase hex chars, pinned at release time>
/// license = MIT
/// dim = 384
/// ```
///
/// `sha256 = UNPINNED` is the only honest value before a real artefact
/// exists; [`Manifest::is_pinned`] is false and install must refuse.
#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub version: u32,
    pub model_id: String,
    pub file: String,
    pub bytes: u64,
    /// 64-char lowercase hex, or the literal "UNPINNED".
    pub sha256: String,
    pub license: String,
    pub dim: usize,
}

impl Manifest {
    /// Template manifest for a registry model, hash honestly UNPINNED.
    pub fn template(model: &ModelEntry) -> Manifest {
        Manifest {
            version: 1,
            model_id: model.id.to_string(),
            file: "model_quantized.onnx".to_string(),
            bytes: 0,
            sha256: "UNPINNED".to_string(),
            license: model.license.to_string(),
            dim: model.dim,
        }
    }

    pub fn is_pinned(&self) -> bool {
        self.sha256.len() == 64
            && self.sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && self.sha256.bytes().any(|b| b != b'0')
            && self.bytes > 0
    }

    pub fn to_text(&self) -> String {
        format!(
            "# Foldmark smart-pack manifest v{}\n\
             foldmark-pack-manifest = {}\n\
             model_id = {}\n\
             file = {}\n\
             bytes = {}\n\
             sha256 = {}\n\
             license = {}\n\
             dim = {}\n",
            self.version, self.version, self.model_id, self.file,
            self.bytes, self.sha256, self.license, self.dim
        )
    }

    pub fn parse(text: &str) -> Result<Manifest, String> {
        let (mut version, mut model_id, mut file, mut bytes, mut sha256, mut license, mut dim) =
            (None, None, None, None, None, None, None);
        for (lineno, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line
                .split_once('=')
                .ok_or_else(|| format!("manifest line {}: expected key = value", lineno + 1))?;
            let (key, value) = (key.trim(), value.trim());
            match key {
                "foldmark-pack-manifest" => {
                    version = Some(value.parse().map_err(|_| "bad manifest version")?)
                }
                "model_id" => model_id = Some(value.to_string()),
                "file" => file = Some(value.to_string()),
                "bytes" => bytes = Some(value.parse().map_err(|_| "bad bytes")?),
                "sha256" => sha256 = Some(value.to_ascii_lowercase()),
                "license" => license = Some(value.to_string()),
                "dim" => dim = Some(value.parse().map_err(|_| "bad dim")?),
                other => return Err(format!("manifest line {}: unknown key {other}", lineno + 1)),
            }
        }
        let m = Manifest {
            version: version.ok_or("manifest missing foldmark-pack-manifest")?,
            model_id: model_id.ok_or("manifest missing model_id")?,
            file: file.ok_or("manifest missing file")?,
            bytes: bytes.ok_or("manifest missing bytes")?,
            sha256: sha256.ok_or("manifest missing sha256")?,
            license: license.ok_or("manifest missing license")?,
            dim: dim.ok_or("manifest missing dim")?,
        };
        if m.version != 1 {
            return Err(format!("unsupported manifest version {}", m.version));
        }
        if m.sha256 != "unpinned" && !m.is_pinned() && m.bytes > 0 {
            return Err("sha256 must be 64 lowercase hex chars (or UNPINNED)".into());
        }
        if m.file.contains('/') || m.file.contains('\\') || m.file.contains("..") {
            return Err("manifest file must be a bare filename".into());
        }
        Ok(m)
    }

    /// Verify artefact bytes against the pin. `actual_sha256_hex` is
    /// computed by the caller (foldmark-core owns SHA-256); this checks
    /// size + hash + that the manifest was pinned at all.
    pub fn verify(&self, actual_bytes: u64, actual_sha256_hex: &str) -> Result<(), String> {
        if !self.is_pinned() {
            return Err(
                "manifest hash is UNPINNED: no released artefact exists to verify against"
                    .into(),
            );
        }
        if actual_bytes != self.bytes {
            return Err(format!(
                "size mismatch: manifest {} bytes, file {} bytes",
                self.bytes, actual_bytes
            ));
        }
        if !actual_sha256_hex.eq_ignore_ascii_case(&self.sha256) {
            return Err("sha256 mismatch: refusing untrusted model file".into());
        }
        Ok(())
    }
}

// ---------- pack status (the honest label) ----------

#[derive(Clone, Debug)]
pub struct PackStatus {
    /// Is a neural inference runtime compiled into this build? Yes (9.1).
    pub runtime_bundled: bool,
    /// Has any model been downloaded by Foldmark? No — downloads are not
    /// performed by this build at all.
    pub download_performed: bool,
    /// Model ids present on disk (always empty until a runtime + pinned
    /// artefact ship; kept as a list so the shape is stable).
    pub installed: Vec<String>,
    /// Engine label shown in receipts/UI. Never claims neural retrieval
    /// that did not happen.
    pub engine_label: &'static str,
    pub detail: &'static str,
}

pub fn pack_status() -> PackStatus {
    PackStatus {
        runtime_bundled: true,
        download_performed: false,
        installed: Vec::new(),
        engine_label: "core/concept (BM25 + concept vectors; no neural model)",
        detail: "10.0 bundles a real BERT runtime for two optional packs: \
                 MiniLM English (23.3 MB) and multilingual L12 Urdu+English \
                 (42.5 MB, vocab-pruned), both Apache-2.0 and pinned-hash \
                 verified on `foldmark pack install <file>`. Nothing is \
                 downloaded automatically. Without a pack, retrieval is \
                 the core BM25 + concept-vector engine, labelled as such.",
    }
}

/// Install hint shown instead of pretending to install.
pub fn install_hint(model_id: &str) -> String {
    if model_id == bert::MINILM_MODEL_ID {
        return format!(
            "Download foldmark-minilm-l6-v2.fmpack ({} bytes, sha256 {}) \
             from the Foldmark release page, then run \
             `foldmark pack install <path-to-pack>`. The pack is verified \
             against pinned hashes before use; nothing is downloaded \
             automatically.",
            bert::MINILM_PACK_BYTES,
            bert::MINILM_PACK_SHA256
        );
    }
    match model_by_id(model_id) {
        Some(m) => format!(
            "Pack '{}' ({} tier, ~{:.0} MB int8, {}) cannot be installed by this \
             build: the model runtime is not bundled and no pinned artefact has \
             been released (manifest sha256 is UNPINNED). Nothing was downloaded. \
             Core retrieval keeps working offline; watch the Foldmark releases \
             page for a Smart-pack build with a pinned manifest.",
            m.id,
            m.tier.label(),
            m.int8_mb,
            m.license
        ),
        None => format!(
            "Unknown pack '{model_id}'. Run `foldmark pack list` for the registry. \
             Nothing was downloaded."
        ),
    }
}

// ---------- WordPiece tokenizer ----------

/// Minimal WordPiece tokenizer (BERT-family): lowercase, split on
/// whitespace/punctuation, greedy longest-match with `##` continuations,
/// `[UNK]` for words with no full segmentation. This is the real
/// tokenization algorithm the Smart-pack models use; it needs the
/// model's `vocab.txt` at runtime, which ships with the (future) pack.
#[derive(Clone, Debug, Default)]
pub struct WordPiece {
    vocab: HashMap<String, u32>,
    pub unk_id: u32,
    pub cls_id: u32,
    pub sep_id: u32,
    pub pad_id: u32,
}

impl WordPiece {
    pub fn from_vocab_lines<'a>(lines: impl Iterator<Item = &'a str>) -> WordPiece {
        let mut vocab = HashMap::new();
        for (i, line) in lines.enumerate() {
            let token = line.trim_end_matches(['\r', '\n']);
            if !token.is_empty() {
                vocab.insert(token.to_string(), i as u32);
            }
        }
        let get = |t: &str, vocab: &HashMap<String, u32>| vocab.get(t).copied().unwrap_or(0);
        WordPiece {
            unk_id: get("[UNK]", &vocab),
            cls_id: get("[CLS]", &vocab),
            sep_id: get("[SEP]", &vocab),
            pad_id: get("[PAD]", &vocab),
            vocab,
        }
    }

    pub fn vocab_size(&self) -> usize {
        self.vocab.len()
    }

    /// Basic tokenization: lowercase, whitespace split, punctuation as
    /// its own tokens (BERT "basic tokenizer" behaviour, accents kept).
    fn basic_tokens(text: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut cur = String::new();
        for c in text.chars() {
            if c.is_whitespace() {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            } else if c.is_alphanumeric() || c == '_' {
                cur.extend(c.to_lowercase());
            } else {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                out.push(c.to_string());
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
        out
    }

    /// Encode to token ids with [CLS]/[SEP], truncated to `max_len`.
    pub fn encode(&self, text: &str, max_len: usize) -> Vec<u32> {
        let mut ids = vec![self.cls_id];
        for word in Self::basic_tokens(text) {
            if ids.len() + 1 >= max_len.max(2) {
                break;
            }
            self.encode_word(&word, &mut ids, max_len);
        }
        ids.truncate(max_len.max(2) - 1);
        ids.push(self.sep_id);
        ids
    }

    fn encode_word(&self, word: &str, ids: &mut Vec<u32>, max_len: usize) {
        // BERT caps word length; longer words are [UNK] wholesale.
        if word.chars().count() > 100 {
            ids.push(self.unk_id);
            return;
        }
        let chars: Vec<(usize, char)> = word.char_indices().collect();
        let mut start = 0usize; // char index
        let mut pieces: Vec<u32> = Vec::new();
        while start < chars.len() {
            let mut end = chars.len();
            let mut found: Option<u32> = None;
            while end > start {
                let byte_start = chars[start].0;
                let byte_end = if end < chars.len() { chars[end].0 } else { word.len() };
                let piece = if start == 0 {
                    word[byte_start..byte_end].to_string()
                } else {
                    format!("##{}", &word[byte_start..byte_end])
                };
                if let Some(&id) = self.vocab.get(&piece) {
                    found = Some(id);
                    break;
                }
                end -= 1;
            }
            match found {
                Some(id) => {
                    pieces.push(id);
                    start = end;
                }
                None => {
                    ids.push(self.unk_id);
                    return;
                }
            }
        }
        for id in pieces {
            if ids.len() + 1 < max_len.max(2) {
                ids.push(id);
            }
        }
    }
}


// ---------- SentencePiece unigram tokenizer (10.0 multilingual) ----------

/// SentencePiece unigram tokenizer (XLM-R family): Viterbi search
/// over token scores, `▁` word-boundary marker, `<s>`/`</s>` wrap.
/// Vocab + scores come from the pack (pruned to Latin + Arabic-Urdu
/// scripts for the 10.0 multilingual pack); characters outside the
/// kept scripts degrade to `<unk>`, never a panic. Normalisation is
/// lowercase + whitespace collapse — an approximation of the
/// upstream precompiled charsmap, stated in the pack docs.
#[derive(Clone, Debug, Default)]
pub struct SentencePiece {
    vocab: HashMap<String, (u32, f32)>,
    max_token_chars: usize,
    pub unk_id: u32,
    pub cls_id: u32,
    pub sep_id: u32,
}

impl SentencePiece {
    /// Lines of `score<TAB>token`; line number = pack-local id.
    pub fn from_scored_lines<'a>(lines: impl Iterator<Item = &'a str>) -> SentencePiece {
        let mut vocab = HashMap::new();
        let mut max_token_chars = 1usize;
        for (i, line) in lines.enumerate() {
            if line.is_empty() { continue; }
            let Some((score, token)) = line.split_once('\t') else { continue };
            let score: f32 = score.parse().unwrap_or(-20.0);
            max_token_chars = max_token_chars.max(token.chars().count());
            vocab.insert(token.to_string(), (i as u32, score));
        }
        let get = |t: &str, v: &HashMap<String, (u32, f32)>| {
            v.get(t).map(|&(id, _)| id).unwrap_or(0)
        };
        SentencePiece {
            unk_id: get("<unk>", &vocab),
            cls_id: get("<s>", &vocab),
            sep_id: get("</s>", &vocab),
            vocab, max_token_chars,
        }
    }

    pub fn vocab_size(&self) -> usize { self.vocab.len() }

    pub fn encode(&self, text: &str, max_len: usize) -> Vec<u32> {
        // lowercase, collapse whitespace, ▁ before each word
        let mut norm = String::new();
        let mut last_space = true;
        for c in text.chars() {
            if c.is_whitespace() {
                last_space = true;
            } else {
                if last_space { norm.push('\u{2581}'); }
                norm.extend(c.to_lowercase());
                last_space = false;
            }
        }
        let chars: Vec<char> = norm.chars().collect();
        let n = chars.len();
        // Viterbi: best score to each position + backpointer
        const UNK_PENALTY: f32 = -20.0;
        let mut best = vec![f32::NEG_INFINITY; n + 1];
        let mut back: Vec<Option<(usize, u32)>> = vec![None; n + 1];
        best[0] = 0.0;
        for i in 0..n {
            if best[i] == f32::NEG_INFINITY { continue; }
            // unknown single char
            if best[i] + UNK_PENALTY > best[i + 1] {
                best[i + 1] = best[i] + UNK_PENALTY;
                back[i + 1] = Some((i, self.unk_id));
            }
            let mut piece = String::new();
            for j in i..n.min(i + self.max_token_chars) {
                piece.push(chars[j]);
                if let Some(&(id, score)) = self.vocab.get(&piece) {
                    if best[i] + score > best[j + 1] {
                        best[j + 1] = best[i] + score;
                        back[j + 1] = Some((i, id));
                    }
                }
            }
        }
        let mut ids_rev = Vec::new();
        let mut pos = n;
        while pos > 0 {
            match back[pos] {
                Some((prev, id)) => { ids_rev.push(id); pos = prev; }
                None => break,
            }
        }
        ids_rev.reverse();
        let mut ids = vec![self.cls_id];
        ids.extend(ids_rev);
        ids.truncate(max_len.max(2) - 1);
        ids.push(self.sep_id);
        ids
    }
}

// ---------- quantized vectors + pooling ----------

/// Int8-quantized embedding: 384-dim ≈ 384 bytes + scale, per plan §3.
#[derive(Clone, Debug, PartialEq)]
pub struct QuantizedVector {
    pub scale: f32,
    pub data: Vec<i8>,
}

impl QuantizedVector {
    pub fn quantize(v: &[f32]) -> QuantizedVector {
        let max_abs = v.iter().map(|x| x.abs()).fold(0.0f32, f32::max);
        let scale = if max_abs > 0.0 { max_abs / 127.0 } else { 1.0 };
        QuantizedVector {
            scale,
            data: v.iter()
                .map(|x| (x / scale).round().clamp(-127.0, 127.0) as i8)
                .collect(),
        }
    }

    pub fn dequantize(&self) -> Vec<f32> {
        self.data.iter().map(|&b| b as f32 * self.scale).collect()
    }

    pub fn dim(&self) -> usize {
        self.data.len()
    }

    /// Cosine against a float query without dequantizing the store:
    /// dot in int8×float, norms from the quantized values.
    pub fn cosine_f32(&self, query: &[f32]) -> f32 {
        if self.data.len() != query.len() || query.is_empty() {
            return 0.0;
        }
        let (mut dot, mut nq, mut nv) = (0f64, 0f64, 0f64);
        for (i, &b) in self.data.iter().enumerate() {
            let v = b as f64 * self.scale as f64;
            let q = query[i] as f64;
            dot += v * q;
            nv += v * v;
            nq += q * q;
        }
        if nv <= 0.0 || nq <= 0.0 {
            return 0.0;
        }
        (dot / (nv.sqrt() * nq.sqrt())) as f32
    }
}

pub fn l2_normalize(v: &mut [f32]) {
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in v.iter_mut() {
            *x /= norm;
        }
    }
}

/// Attention-masked mean pooling over token embeddings (the pooling
/// BGE/MiniLM/E5 sentence models use), then L2-normalize.
pub fn mean_pool(token_vectors: &[Vec<f32>], mask: &[u32]) -> Vec<f32> {
    let dim = token_vectors.first().map(|v| v.len()).unwrap_or(0);
    let mut out = vec![0f32; dim];
    let mut count = 0usize;
    for (i, tv) in token_vectors.iter().enumerate() {
        if mask.get(i).copied().unwrap_or(1) == 0 || tv.len() != dim {
            continue;
        }
        for (o, x) in out.iter_mut().zip(tv.iter()) {
            *o += x;
        }
        count += 1;
    }
    if count > 0 {
        for o in out.iter_mut() {
            *o /= count as f32;
        }
    }
    l2_normalize(&mut out);
    out
}

// ---------- embedding store (FM9 optional section payload) ----------

/// Chunk embeddings for one model. Serializes to the byte payload the
/// FM9 index stores in its optional `embeddings-v1` section; the core
/// index owns the section framing, this owns the payload format.
#[derive(Clone, Debug, Default)]
pub struct EmbeddingStore {
    pub model_id: String,
    pub dim: usize,
    /// (chunk_id, vector) in insertion order.
    pub entries: Vec<(String, QuantizedVector)>,
}

impl EmbeddingStore {
    pub fn new(model_id: &str, dim: usize) -> EmbeddingStore {
        EmbeddingStore { model_id: model_id.to_string(), dim, entries: Vec::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn upsert(&mut self, chunk_id: &str, vector: &[f32]) -> Result<(), String> {
        if vector.len() != self.dim {
            return Err(format!(
                "embedding dim {} does not match store dim {}",
                vector.len(),
                self.dim
            ));
        }
        let q = QuantizedVector::quantize(vector);
        if let Some(slot) = self.entries.iter_mut().find(|(id, _)| id == chunk_id) {
            slot.1 = q;
        } else {
            self.entries.push((chunk_id.to_string(), q));
        }
        Ok(())
    }

    pub fn get(&self, chunk_id: &str) -> Option<&QuantizedVector> {
        self.entries.iter().find(|(id, _)| id == chunk_id).map(|(_, v)| v)
    }

    /// Top-k chunk ids by cosine to a float query vector.
    pub fn search(&self, query: &[f32], k: usize) -> Vec<(String, f32)> {
        let mut scored: Vec<(String, f32)> = self
            .entries
            .iter()
            .map(|(id, v)| (id.clone(), v.cosine_f32(query)))
            .filter(|(_, s)| *s > 0.0)
            .collect();
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        scored.truncate(k);
        scored
    }

    /// Payload: model_id (len+utf8), dim u32, count u32, then per entry
    /// chunk_id (len+utf8), scale f32, dim int8 bytes. All LE.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(64 + self.entries.len() * (self.dim + 32));
        let mut put_str = |buf: &mut Vec<u8>, s: &str| {
            buf.extend_from_slice(&(s.len() as u32).to_le_bytes());
            buf.extend_from_slice(s.as_bytes());
        };
        put_str(&mut buf, &self.model_id);
        buf.extend_from_slice(&(self.dim as u32).to_le_bytes());
        buf.extend_from_slice(&(self.entries.len() as u32).to_le_bytes());
        for (id, v) in &self.entries {
            put_str(&mut buf, id);
            buf.extend_from_slice(&v.scale.to_le_bytes());
            buf.extend(v.data.iter().map(|&b| b as u8));
        }
        buf
    }

    pub fn from_bytes(buf: &[u8]) -> Result<EmbeddingStore, String> {
        struct R<'a> {
            buf: &'a [u8],
            pos: usize,
        }
        impl<'a> R<'a> {
            fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
                if self.pos + n > self.buf.len() {
                    return Err("embedding section truncated".into());
                }
                let s = &self.buf[self.pos..self.pos + n];
                self.pos += n;
                Ok(s)
            }
            fn u32(&mut self) -> Result<u32, String> {
                Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
            }
            fn s(&mut self) -> Result<String, String> {
                let n = self.u32()? as usize;
                if n > 1_000_000 {
                    return Err("embedding section corrupt: string too long".into());
                }
                Ok(String::from_utf8_lossy(self.take(n)?).to_string())
            }
        }
        let mut r = R { buf, pos: 0 };
        let model_id = r.s()?;
        let dim = r.u32()? as usize;
        if dim == 0 || dim > 8192 {
            return Err("embedding section corrupt: bad dim".into());
        }
        let count = r.u32()? as usize;
        if count > 10_000_000 {
            return Err("embedding section corrupt: bad count".into());
        }
        let mut entries = Vec::with_capacity(count.min(1_000_000));
        for _ in 0..count {
            let id = r.s()?;
            let scale = f32::from_le_bytes(r.take(4)?.try_into().unwrap());
            let raw = r.take(dim)?;
            entries.push((
                id,
                QuantizedVector { scale, data: raw.iter().map(|&b| b as i8).collect() },
            ));
        }
        Ok(EmbeddingStore { model_id, dim, entries })
    }
}

// ---------- hybrid fusion ----------

/// Explainable score decomposition for one candidate (plan §5.2: no
/// black-box scores). `dense` is None when no pack vector was used —
/// which, in 9.0 core, is always, unless a caller supplies vectors.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScoreParts {
    pub bm25_norm: f32,
    pub concept_cosine: f32,
    pub dense_cosine: Option<f32>,
    pub fused: f32,
}

/// Documented fusion weights, tuned by hand on the golden sets and
/// stated here rather than hidden: BM25 carries exact identifiers,
/// concept cosine carries paraphrase, dense (when present) is the
/// strongest semantic signal but never allowed to bury exact matches.
pub const W_BM25: f32 = 1.0;
pub const W_CONCEPT: f32 = 0.40;
pub const W_DENSE: f32 = 0.60;

pub fn fuse(bm25_norm: f32, concept_cosine: f32, dense_cosine: Option<f32>) -> ScoreParts {
    let fused = W_BM25 * bm25_norm
        + W_CONCEPT * concept_cosine.max(0.0)
        + dense_cosine.map(|d| W_DENSE * d.max(0.0)).unwrap_or(0.0);
    ScoreParts { bm25_norm, concept_cosine, dense_cosine, fused }
}

/// Reciprocal-rank fusion over ranked id lists (plan §5.2 candidate
/// union). Returns (id, rrf_score) sorted descending.
pub fn reciprocal_rank_fusion(lists: &[&[String]], weights: &[f32], k: f32) -> Vec<(String, f32)> {
    let mut scores: HashMap<&str, f32> = HashMap::new();
    for (li, list) in lists.iter().enumerate() {
        let w = weights.get(li).copied().unwrap_or(1.0);
        for (rank, id) in list.iter().enumerate() {
            *scores.entry(id.as_str()).or_insert(0.0) += w / (k + rank as f32 + 1.0);
        }
    }
    let mut out: Vec<(String, f32)> =
        scores.into_iter().map(|(id, s)| (id.to_string(), s)).collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_is_honest_and_complete() {
        let reg = registry();
        assert_eq!(reg.len(), 4);
        let rec: Vec<_> = reg.iter().filter(|m| m.recommended).collect();
        assert_eq!(rec.len(), 2);
        assert!(rec.iter().any(|m| m.id == "all-minilm-l6-v2-int8"));
        assert!(rec.iter().any(|m| m.id == "paraphrase-multilingual-minilm-l12-v2-pruned-int8"));
        assert!(rec.iter().all(|m| m.license == "Apache-2.0"));
        assert!(reg.iter().any(|m| m.id == "all-minilm-l6-v2-int8" && m.license == "Apache-2.0"));
        assert!(reg.iter().any(|m| m.id == "paraphrase-multilingual-minilm-l12-v2-pruned-int8" && m.languages.contains("Urdu") && m.license == "Apache-2.0"));
        let status = pack_status();
        assert!(status.runtime_bundled && !status.download_performed);
        assert!(status.installed.is_empty());
        assert!(status.engine_label.contains("no neural model"));
        assert!(install_hint("bge-small-en-v1.5-int8").contains("Nothing was downloaded"));
        assert!(install_hint("all-minilm-l6-v2-int8").contains("pack install"));
    }

    #[test]
    fn manifest_round_trip_and_pin_rules() {
        let m = Manifest::template(model_by_id("bge-small-en-v1.5-int8").unwrap());
        assert!(!m.is_pinned(), "template must be honestly unpinned");
        let parsed = Manifest::parse(&m.to_text()).unwrap();
        assert_eq!(parsed.model_id, m.model_id);
        assert!(parsed.verify(10, "abc").is_err(), "unpinned must refuse verify");
        let pinned = Manifest {
            bytes: 123,
            sha256: "a".repeat(64),
            ..m.clone()
        };
        assert!(pinned.is_pinned());
        assert!(pinned.verify(123, &"a".repeat(64)).is_ok());
        assert!(pinned.verify(124, &"a".repeat(64)).is_err());
        assert!(pinned.verify(123, &"b".repeat(64)).is_err());
        assert!(Manifest::parse("foldmark-pack-manifest = 1\nmodel_id = x\n").is_err());
        assert!(Manifest::parse(&m.to_text().replace("model_quantized.onnx", "../evil.onnx")).is_err());
    }

    #[test]
    fn wordpiece_greedy_segmentation() {
        let vocab = ["[PAD]", "[UNK]", "[CLS]", "[SEP]", "water", "##ing", "tomato", "##es", "deep", ".", "un", "##believ", "##able"];
        let tok = WordPiece::from_vocab_lines(vocab.iter().copied());
        let ids = tok.encode("Watering tomatoes deep.", 16);
        assert_eq!(ids, vec![tok.cls_id, 4, 5, 6, 7, 8, 9, tok.sep_id]);
        // unsegmentable word -> single [UNK], neighbours survive
        let ids = tok.encode("water zzzqqq deep", 16);
        assert_eq!(ids, vec![tok.cls_id, 4, tok.unk_id, 8, tok.sep_id]);
        // truncation keeps [SEP]
        let ids = tok.encode("water water water water", 4);
        assert_eq!(ids.len(), 4);
        assert_eq!(*ids.last().unwrap(), tok.sep_id);
    }

    #[test]
    fn quantized_cosine_and_store_with_synthetic_vectors() {
        // Synthetic vectors only — no model produced these.
        let mut store = EmbeddingStore::new("synthetic-test", 4);
        store.upsert("a", &[1.0, 0.0, 0.0, 0.0]).unwrap();
        store.upsert("b", &[0.9, 0.1, 0.0, 0.0]).unwrap();
        store.upsert("c", &[0.0, 0.0, 1.0, 0.0]).unwrap();
        assert!(store.upsert("bad", &[1.0, 2.0]).is_err());
        let hits = store.search(&[1.0, 0.0, 0.0, 0.0], 2);
        assert_eq!(hits[0].0, "a");
        assert!(hits[0].1 > 0.99, "cos {}", hits[0].1);
        assert_eq!(hits[1].0, "b");
        // round-trip through the FM9 section payload
        let back = EmbeddingStore::from_bytes(&store.to_bytes()).unwrap();
        assert_eq!(back.model_id, "synthetic-test");
        assert_eq!(back.entries.len(), 3);
        assert_eq!(back.get("b").unwrap().dim(), 4);
        assert!(EmbeddingStore::from_bytes(&[1, 2, 3]).is_err());
        // quantization error is small
        let q = QuantizedVector::quantize(&[0.5, -0.25, 0.125, 0.0]);
        let d = q.dequantize();
        assert!((d[0] - 0.5).abs() < 0.01 && (d[1] + 0.25).abs() < 0.01);
    }

    #[test]
    fn mean_pool_and_fusion() {
        let pooled = mean_pool(
            &[vec![1.0, 0.0], vec![0.0, 1.0], vec![9.0, 9.0]],
            &[1, 1, 0],
        );
        assert!((pooled[0] - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.001);
        let no_dense = fuse(1.0, 0.5, None);
        assert!(no_dense.dense_cosine.is_none());
        assert!((no_dense.fused - 1.2).abs() < 0.001);
        let with_dense = fuse(1.0, 0.5, Some(0.5));
        assert!(with_dense.fused > no_dense.fused);
        let a = vec!["x".to_string(), "y".to_string()];
        let b = vec!["y".to_string(), "z".to_string()];
        let rrf = reciprocal_rank_fusion(&[&a, &b], &[1.0, 1.0], 60.0);
        assert_eq!(rrf[0].0, "y", "in both lists wins: {rrf:?}");
    }
}
