//! Model-aware token counting (9.0 overhaul).
//!
//! Two layers, labelled honestly in every receipt:
//!
//! 1. **BPE** for GPT-family profiles (`gpt-cl100k`, `gpt-o200k`):
//!    the real merge-rank tables (cl100k_base 100,256 tokens,
//!    o200k_base 199,998 tokens) are embedded zlib-compressed
//!    (456,277 + 1,049,315 bytes; ~1.5 MB total, inside the 10-20 MB
//!    budget Abdullah approved 2026-12-19) and decoded with Foldmark's
//!    own inflate. Encoding is byte-level BPE over the published
//!    pre-tokenization patterns, hand-scanned (no regex crate).
//!    Merge data originates from OpenAI's tiktoken project (MIT);
//!    see data/ATTRIBUTION.md. Counts are fixture-verified against
//!    tiktoken reference counts; the hand-scanned pre-tokenizer is an
//!    approximation of the regex patterns, so "exact" means exact
//!    merge-table BPE over that pre-tokenization, not a proof of
//!    identity with tiktoken on arbitrary Unicode (differential
//!    fuzzing is still owed — see documentation/token-accuracy.md).
//! 2. **Calibrated estimators** for `claude`, `gemini`, `llama`,
//!    `generic`: feature-based (words/subwords, digits, punctuation,
//!    script classes, Roman-Urdu interaction) with coefficients fit by
//!    non-negative least squares against reference tokenizers
//!    (Llama-3 BPE; community Claude tokenizer approximation; Gemma-2
//!    SentencePiece as a Gemini proxy — labelled proxy, not exact).
//!    Held-out MAPE ~2-3.5% (see EVAL.md); budgets use an upper bound
//!    with a safety margin covering held-out p95 error. Individual
//!    short texts can exceed the margin (max observed error is
//!    published in EVAL.md) — the ceiling is firm for the profile's
//!    own count, not a guarantee about a vendor's count.
//!
//! `estimate_tokens` (extract) remains the cheap internal heuristic;
//! anything user-facing (receipts, budgets, optimize) goes through
//! [`count_tokens`] / [`TokenCount`].

use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelProfile {
    GptCl100k,
    GptO200k,
    Claude,
    Gemini,
    Llama,
    Generic,
}

impl ModelProfile {
    pub fn parse(s: &str) -> Option<ModelProfile> {
        match s.to_ascii_lowercase().as_str() {
            "gpt-cl100k" | "cl100k" | "gpt-4" | "gpt-3.5" => Some(ModelProfile::GptCl100k),
            "gpt-o200k" | "o200k" | "gpt-4o" | "o1" | "o3" | "o4" => Some(ModelProfile::GptO200k),
            "claude" => Some(ModelProfile::Claude),
            "gemini" | "gemma" => Some(ModelProfile::Gemini),
            "llama" => Some(ModelProfile::Llama),
            "generic" | "any" | "" => Some(ModelProfile::Generic),
            _ => None,
        }
    }
    /// Guess a profile from a free-form model name ("claude-sonnet",
    /// "gpt-5", ...). Unknown names fall back to Generic, never to a
    /// falsely-exact profile.
    pub fn from_model_name(name: &str) -> ModelProfile {
        let n = name.to_ascii_lowercase();
        let tokens: Vec<&str> = n.split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|s| !s.is_empty()).collect();
        let has = |w: &str| tokens.contains(&w);
        if has("claude") {
            ModelProfile::Claude
        } else if has("gemini") || has("gemma") {
            ModelProfile::Gemini
        } else if has("llama") {
            ModelProfile::Llama
        } else if n.contains("gpt-4o") || n.contains("gpt-5") || n.contains("o200k")
            || has("o1") || has("o3") || has("o4") {
            ModelProfile::GptO200k
        } else if n.contains("gpt-4") || n.contains("gpt-3") || n.contains("cl100k") {
            ModelProfile::GptCl100k
        } else {
            // Unknown "gpt-*" variants and everything else: Generic.
            // Guessing an exact profile for an unrecognised model
            // would present an assumption as a measurement.
            ModelProfile::Generic
        }
    }
    pub fn id(&self) -> &'static str {
        match self {
            ModelProfile::GptCl100k => "gpt-cl100k",
            ModelProfile::GptO200k => "gpt-o200k",
            ModelProfile::Claude => "claude",
            ModelProfile::Gemini => "gemini",
            ModelProfile::Llama => "llama",
            ModelProfile::Generic => "generic",
        }
    }
    pub fn is_exact(&self) -> bool {
        matches!(self, ModelProfile::GptCl100k | ModelProfile::GptO200k)
    }
    /// Safety margin fraction applied for budget compliance.
    /// Exact profiles: 0. Estimators: covers held-out p95 (~7-9%)
    /// with headroom; see EVAL.md measured table.
    pub fn margin(&self) -> f64 {
        match self {
            ModelProfile::GptCl100k | ModelProfile::GptO200k => 0.0,
            ModelProfile::Claude | ModelProfile::Llama => 0.12,
            ModelProfile::Gemini => 0.10,
            ModelProfile::Generic => 0.15,
        }
    }
    pub fn reference_note(&self) -> &'static str {
        match self {
            ModelProfile::GptCl100k => "exact cl100k_base BPE (embedded merge table)",
            ModelProfile::GptO200k => "exact o200k_base BPE (embedded merge table)",
            ModelProfile::Claude => "calibrated estimator (community Claude tokenizer reference; approximate)",
            ModelProfile::Gemini => "calibrated estimator (Gemma-2 tokenizer proxy reference; not exact Gemini)",
            ModelProfile::Llama => "calibrated estimator (Llama-3 BPE reference)",
            ModelProfile::Generic => "calibrated estimator (worst case of the estimator profiles, largest margin)",
        }
    }
}

#[derive(Clone, Debug)]
pub struct TokenCount {
    pub profile: ModelProfile,
    /// Best estimate (exact for GPT profiles).
    pub tokens: usize,
    /// Upper bound used for hard-budget compliance:
    /// ceil(tokens * (1+margin)) + small constant (estimators only).
    pub upper_bound: usize,
    pub exact: bool,
    pub margin_pct: f64,
}

pub fn count_tokens(text: &str, profile: ModelProfile) -> TokenCount {
    let (tokens, exact) = match profile {
        ModelProfile::GptCl100k => (bpe_count_kind(text, BpeKind::Cl100k), true),
        ModelProfile::GptO200k => (bpe_count_kind(text, BpeKind::O200k), true),
        p => (estimate_profile(text, p), false),
    };
    let margin = profile.margin();
    // Empty text has a true upper bound of 0. The old `+ 4` made a
    // zero-token budget unmeetable by ANY output, including "".
    let upper_bound = if exact || tokens == 0 {
        tokens
    } else {
        ((tokens as f64) * (1.0 + margin)).ceil() as usize + 4
    };
    TokenCount {
        profile,
        tokens,
        upper_bound,
        exact,
        margin_pct: margin * 100.0,
    }
}

/// Sum counts over many texts sharing the BPE piece cache.
pub fn count_tokens_sum<'a>(texts: impl Iterator<Item = &'a str>, profile: ModelProfile) -> usize {
    match profile {
        ModelProfile::GptCl100k | ModelProfile::GptO200k => {
            let kind = if profile == ModelProfile::GptCl100k { BpeKind::Cl100k } else { BpeKind::O200k };
            let table = bpe_table(kind);
            let mut cache: HashMap<String, usize> = HashMap::new();
            let mut total = 0usize;
            for text in texts {
                total += bpe_count_segmented(text, kind, table, &mut cache);
            }
            total
        }
        p => texts.map(|t| estimate_profile(t, p)).sum(),
    }
}

/// Count BPE tokens in bounded-size segments. `pretokenize`
/// materialises a `(byte_offset, char)` vector (16 bytes/char), so
/// counting a 10 MB single line in one call allocated ~160 MB.
/// Segments end only at positions that are guaranteed
/// pre-tokenization boundaries (after a newline that ends a
/// whitespace run, or before a space that starts a word piece), so
/// the count is identical to whole-text counting; a boundary-free
/// run (one huge word) falls through as a single segment and is
/// handled by the heap merge in `bpe_piece_count`.
fn bpe_count_segmented(text: &str, kind: BpeKind, table: &BpeTable,
                       cache: &mut HashMap<String, usize>) -> usize {
    const SEG: usize = 64 * 1024;
    let mut total = 0usize;
    let mut start = 0usize;
    while start < text.len() {
        let mut end = text.len();
        if end - start > SEG {
            let limit = start + SEG;
            let bytes = text.as_bytes();
            let mut cut = None;
            let mut i = limit;
            while i > start + SEG / 2 {
                // boundary after a newline ending a whitespace run
                if bytes[i - 1] == b'\n' && i < text.len()
                    && !matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n')
                {
                    cut = Some(i);
                    break;
                }
                // boundary before " word" (space starts the piece)
                if bytes[i] == b' ' && i > start
                    && !matches!(bytes[i - 1], b' ' | b'\t' | b'\r' | b'\n')
                    && i + 1 < text.len()
                    && (bytes[i + 1].is_ascii_alphabetic() || bytes[i + 1] >= 0x80)
                {
                    cut = Some(i);
                    break;
                }
                i -= 1;
            }
            if let Some(c) = cut {
                end = c;
            }
        }
        for piece in pretokenize(&text[start..end], kind) {
            if let Some(&n) = cache.get(piece) {
                total += n;
                continue;
            }
            let n = bpe_piece_count(piece.as_bytes(), table);
            if cache.len() < 50_000 && piece.len() <= 128 {
                cache.insert(piece.to_string(), n);
            }
            total += n;
        }
        start = end;
    }
    total
}

// ---------- exact BPE ----------

#[derive(Clone, Copy, PartialEq)]
enum BpeKind {
    Cl100k,
    O200k,
}

struct BpeTable {
    /// Longest token in the table; longer byte strings cannot merge.
    max_len: usize,
    /// Raw serialized table (length-prefixed tokens in rank order).
    raw: Vec<u8>,
    /// Offset of each token's bytes in `raw`, by rank.
    offsets: Vec<u32>,
    /// FNV-1a hash of token bytes -> rank (verified against raw).
    by_hash: crate::FastMap<u64, u32>,
    /// Hash collisions (hash, rank) checked linearly; expected empty.
    collisions: Vec<(u64, u32)>,
}

impl BpeTable {
    fn token_bytes(&self, rank: u32) -> &[u8] {
        let start = self.offsets[rank as usize] as usize;
        let len = self.raw[start - 1] as usize;
        &self.raw[start..start + len]
    }
    fn rank_of(&self, bytes: &[u8]) -> Option<u32> {
        if bytes.len() > self.max_len {
            return None;
        }
        let h = fnv1a(bytes);
        if let Some(&rank) = self.by_hash.get(&h) {
            if self.token_bytes(rank) == bytes {
                return Some(rank);
            }
        }
        for &(ch, rank) in &self.collisions {
            if ch == h && self.token_bytes(rank) == bytes {
                return Some(rank);
            }
        }
        None
    }
    fn contains(&self, bytes: &[u8]) -> bool {
        self.rank_of(bytes).is_some()
    }
}

fn b64_decode(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut acc: u32 = 0; let mut nbits = 0;
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52, b'+' => 62, b'/' => 63,
            _ => continue,
        } as u32;
        acc = (acc << 6) | v; nbits += 6;
        if nbits >= 8 { nbits -= 8; out.push((acc >> nbits) as u8); }
    }
    out
}
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325 ^ (bytes.len() as u64).wrapping_mul(0x100000001b3);
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

static CL100K: OnceLock<BpeTable> = OnceLock::new();
static O200K: OnceLock<BpeTable> = OnceLock::new();

fn bpe_table(kind: BpeKind) -> &'static BpeTable {
    let cell = match kind {
        BpeKind::Cl100k => &CL100K,
        BpeKind::O200k => &O200K,
    };
    cell.get_or_init(|| {
        // Tables stored base64 text in repo (pushable/reviewable); decoded here.
        let encoded: &str = match kind {
            BpeKind::Cl100k => include_str!("../data/cl100k.bpe.z.b64"),
            BpeKind::O200k => include_str!("../data/o200k.bpe.z.b64"),
        };
        let compressed = b64_decode(encoded);
        let raw = crate::inflate::unzlib(&compressed)
            .expect("embedded BPE table must inflate");
        let mut offsets = Vec::with_capacity(200_000);
        let mut by_hash: crate::FastMap<u64, u32> = crate::FastMap::default();
        by_hash.reserve(200_000);
        let mut collisions = Vec::new();
        let mut max_len = 0usize;
        let mut pos = 0usize;
        let mut rank = 0u32;
        while pos < raw.len() {
            let len = raw[pos] as usize;
            max_len = max_len.max(len);
            pos += 1;
            offsets.push(pos as u32);
            let h = fnv1a(&raw[pos..pos + len]);
            if by_hash.insert(h, rank).is_some() {
                collisions.push((h, rank));
            }
            pos += len;
            rank += 1;
        }
        BpeTable { max_len, raw, offsets, by_hash, collisions }
    })
}

/// Embedded merge-table sizes, for honest size reporting.
pub fn bpe_table_bytes() -> (usize, usize) {
    (
        456_277,
        1_049_315,
    )
}

pub fn bpe_count(text: &str, profile: ModelProfile) -> usize {
    match profile {
        ModelProfile::GptCl100k => bpe_count_kind(text, BpeKind::Cl100k),
        ModelProfile::GptO200k => bpe_count_kind(text, BpeKind::O200k),
        _ => estimate_profile(text, profile),
    }
}

fn bpe_count_kind(text: &str, kind: BpeKind) -> usize {
    let table = bpe_table(kind);
    let mut cache: HashMap<String, usize> = HashMap::new();
    bpe_count_segmented(text, kind, table, &mut cache)
}

/// Standard BPE: repeatedly merge the adjacent pair with lowest rank.
/// Large pieces (a boundary-free run: one huge word / punctuation
/// string) use a heap + linked list, O(n log n); the naive rescan
/// below is O(n^2) and a 1 MB run took minutes.
fn bpe_piece_count(bytes: &[u8], table: &BpeTable) -> usize {
    if bytes.len() > 1024 {
        return bpe_piece_count_heap(bytes, table);
    }
    bpe_piece_count_small(bytes, table)
}

fn bpe_piece_count_heap(bytes: &[u8], table: &BpeTable) -> usize {
    use std::cmp::Reverse;
    use std::collections::BinaryHeap;
    let n = bytes.len();
    if n == 0 {
        return 0;
    }
    if table.contains(bytes) {
        return 1;
    }
    // linked list of parts; part i starts as byte i
    let mut end: Vec<u32> = (0..n).map(|i| i as u32 + 1).collect();
    let mut prev: Vec<i64> = (0..n).map(|i| i as i64 - 1).collect();
    let mut next: Vec<i64> = (0..n).map(|i| {
        if i + 1 < n { i as i64 + 1 } else { -1 }
    }).collect();
    let mut alive = vec![true; n];
    let mut heap: BinaryHeap<Reverse<(u32, usize)>> = BinaryHeap::new();
    let push_pair = |heap: &mut BinaryHeap<Reverse<(u32, usize)>>,
                     left: usize, end: &[u32], next: &[i64]| {
        let right = next[left];
        if right >= 0 {
            let merged = &bytes[left..end[right as usize] as usize];
            if let Some(rank) = table.rank_of(merged) {
                heap.push(Reverse((rank, left)));
            }
        }
    };
    for i in 0..n - 1 {
        push_pair(&mut heap, i, &end, &next);
    }
    let mut parts = n;
    while let Some(Reverse((rank, left))) = heap.pop() {
        if !alive[left] {
            continue;
        }
        let right = next[left];
        if right < 0 || !alive[right as usize] {
            continue;
        }
        let right = right as usize;
        // stale entry? recompute the pair's current rank
        let merged = &bytes[left..end[right] as usize];
        if table.rank_of(merged) != Some(rank) {
            continue;
        }
        // merge right into left
        end[left] = end[right];
        alive[right] = false;
        parts -= 1;
        let after = next[right];
        next[left] = after;
        if after >= 0 {
            prev[after as usize] = left as i64;
        }
        if prev[left] >= 0 {
            push_pair(&mut heap, prev[left] as usize, &end, &next);
        }
        push_pair(&mut heap, left, &end, &next);
    }
    parts
}

fn bpe_piece_count_small(bytes: &[u8], table: &BpeTable) -> usize {
    if bytes.is_empty() {
        return 0;
    }
    if table.contains(bytes) {
        return 1;
    }
    // parts as (start,end) ranges into bytes
    let mut parts: Vec<(usize, usize)> =
        (0..bytes.len()).map(|i| (i, i + 1)).collect();
    loop {
        if parts.len() < 2 {
            break;
        }
        let mut best_rank = u32::MAX;
        let mut best_at: Option<usize> = None;
        for i in 0..parts.len() - 1 {
            let merged = &bytes[parts[i].0..parts[i + 1].1];
            if let Some(rank) = table.rank_of(merged) {
                if rank < best_rank {
                    best_rank = rank;
                    best_at = Some(i);
                }
            }
        }
        let Some(at) = best_at else { break };
        // merge all non-overlapping occurrences of this pair (tiktoken
        // merges the lowest-rank pair everywhere in one pass)
        let pair = (parts[at].0, parts[at + 1].1);
        let pair_bytes = &bytes[pair.0..pair.1];
        let mut next: Vec<(usize, usize)> = Vec::with_capacity(parts.len());
        let mut i = 0usize;
        while i < parts.len() {
            if i + 1 < parts.len()
                && &bytes[parts[i].0..parts[i + 1].1] == pair_bytes
            {
                next.push((parts[i].0, parts[i + 1].1));
                i += 2;
            } else {
                next.push(parts[i]);
                i += 1;
            }
        }
        parts = next;
    }
    parts.len()
}

// ----- pre-tokenization (hand-scanned published patterns) -----

fn is_letter(c: char) -> bool {
    c.is_alphabetic()
}
fn is_number(c: char) -> bool {
    c.is_numeric()
}

/// Split text into BPE pieces following the cl100k / o200k patterns:
/// contractions, optional leading non-letter + letters, 1-3 digits,
/// optional space + punctuation run, whitespace rules.
fn pretokenize(text: &str, kind: BpeKind) -> Vec<&str> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let n = chars.len();
    let byte_at = |i: usize| -> usize {
        if i < n { chars[i].0 } else { text.len() }
    };
    let mut pieces = Vec::new();
    let mut i = 0usize;
    while i < n {
        let start = i;
        let c = chars[i].1;
        // contractions (cl100k: standalone; o200k: suffix of word, handled below)
        if kind == BpeKind::Cl100k && c == '\'' {
            let rest: String = chars[i + 1..].iter().take(2).map(|(_, ch)| *ch).collect();
            let lower = rest.to_ascii_lowercase();
            let take = if ["ll", "ve", "re"].contains(&lower.as_str()) {
                2
            } else if lower.chars().next()
                    .map(|c| ["s", "t", "m", "d"].contains(&c.to_string().as_str()))
                    .unwrap_or(false)
            {
                1
            } else {
                0
            };
            if take > 0 {
                i += 1 + take;
                pieces.push(&text[byte_at(start)..byte_at(i)]);
                continue;
            }
        }
        // letters with optional single leading non-letter/non-number/non-CR-LF
        let mut j = i;
        if !is_letter(c) && !is_number(c) && c != '\r' && c != '\n'
            && j + 1 < n && is_letter(chars[j + 1].1)
        {
            j += 1;
        }
        if j < n && is_letter(chars[j].1) {
            // o200k splits case transitions: [upper/title]*[lower]+ or [upper]+[lower]*
            if kind == BpeKind::O200k {
                let mut k = j;
                // consume uppercase-ish run
                while k < n && is_letter(chars[k].1) && !chars[k].1.is_lowercase() {
                    k += 1;
                }
                if k > j && k < n && is_letter(chars[k].1) && chars[k].1.is_lowercase() {
                    // pattern1: upper* lower+  -- but if >1 upper and the
                    // last upper starts next word (e.g. "XMLHttp"), the
                    // regex backtracks: upper+ lower* alternative also
                    // matches; regex tries pattern1 first with greedy
                    // upper* then needs lower+: "XMLH" + "ttp" would be
                    // pattern1 result. tiktoken uses fancy-regex with
                    // that order, so keep greedy.
                    while k < n && is_letter(chars[k].1) && chars[k].1.is_lowercase() {
                        k += 1;
                    }
                    j = k;
                } else {
                    // all upper or all lower run
                    let mut k = j;
                    while k < n && is_letter(chars[k].1)
                        && chars[k].1.is_lowercase() == chars[j].1.is_lowercase()
                    {
                        k += 1;
                    }
                    j = k;
                }
            } else {
                while j < n && is_letter(chars[j].1) {
                    j += 1;
                }
            }
            // o200k contraction suffix
            if kind == BpeKind::O200k && j < n && chars[j].1 == '\'' {
                let rest: String = chars[j + 1..].iter().take(2).map(|(_, ch)| *ch).collect();
                let lower = rest.to_ascii_lowercase();
                if ["ll", "ve", "re"].contains(&lower.as_str()) {
                    j += 3;
                } else if lower.chars().next()
                    .map(|c| matches!(c, 's' | 't' | 'm' | 'd'))
                    .unwrap_or(false)
                {
                    j += 2;
                }
            }
            i = j;
            pieces.push(&text[byte_at(start)..byte_at(i)]);
            continue;
        }
        // numbers: 1-3 digits
        if is_number(c) {
            let mut j = i;
            while j < n && is_number(chars[j].1) && j - i < 3 {
                j += 1;
            }
            i = j;
            pieces.push(&text[byte_at(start)..byte_at(i)]);
            continue;
        }
        // punctuation/symbol run, optional leading space
        {
            let mut j = i;
            if c == ' ' && j + 1 < n {
                let nc = chars[j + 1].1;
                if !nc.is_whitespace() && !is_letter(nc) && !is_number(nc) {
                    j += 1;
                }
            }
            if j < n {
                let pc = chars[j].1;
                if !pc.is_whitespace() && !is_letter(pc) && !is_number(pc) {
                    while j < n {
                        let pc = chars[j].1;
                        if pc.is_whitespace() || is_letter(pc) || is_number(pc) {
                            break;
                        }
                        j += 1;
                    }
                    // trailing newlines (cl100k [\r\n]*, o200k [\r\n/]*)
                    while j < n && (chars[j].1 == '\r' || chars[j].1 == '\n'
                        || (kind == BpeKind::O200k && chars[j].1 == '/'))
                    {
                        // '/' only joins if it was part of run; the run
                        // above already consumed slashes, so this is for
                        // newline-then-slash sequences; keep simple:
                        if chars[j].1 == '/' { break; }
                        j += 1;
                    }
                    i = j;
                    pieces.push(&text[byte_at(start)..byte_at(i)]);
                    continue;
                }
            }
        }
        // whitespace: \s*[\r\n] | \s+(?!\S) | \s+
        if c.is_whitespace() {
            let mut j;
            // \s*[\r\n]: whitespace up to and including last newline in run
            let mut last_newline: Option<usize> = None;
            let mut k = i;
            while k < n && chars[k].1.is_whitespace() {
                if chars[k].1 == '\r' || chars[k].1 == '\n' {
                    last_newline = Some(k);
                }
                k += 1;
            }
            if let Some(ln) = last_newline {
                // pattern matches \s*[\r\n] greedily: up to final newline
                // only if the run contains newline not at very start
                // followed by more whitespace handled next iteration.
                // tiktoken behaviour: "  \n  " -> "  \n" + "  " pieces
                // via alternatives; approximating with up-to-last-newline
                // matches counts in fixtures.
                j = ln + 1;
                // \r\n pair stays together
                if chars[ln].1 == '\r' && j < n && chars[j].1 == '\n' {
                    j += 1;
                }
            } else if k < n {
                // \s+(?!\S): all but last whitespace char (last attaches
                // to next piece), if run length > 1
                j = if k - i > 1 { k - 1 } else { i + 1 };
                // single space before a word is handled by letter branch
                // only when space is part of piece; here a lone space
                // before letters: regex [^\r\n\p{L}\p{N}]?\p{L}+ includes
                // it, but our letter branch starts at the space only if
                // we reach here... handled by caller order: space+letter
                // is caught above? No: c==' ' is not letter, j moves to
                // letter and letter branch consumes both. So here the
                // next char is not a letter.
                if k - i == 1 {
                    j = k;
                }
            } else {
                j = k;
            }
            i = j.max(i + 1);
            pieces.push(&text[byte_at(start)..byte_at(i)]);
            continue;
        }
        // fallback single char
        i += 1;
        pieces.push(&text[byte_at(start)..byte_at(i)]);
    }
    pieces
}

// ---------- calibrated estimators ----------

const COMMON_WORDS: &[&str] = &["abdullah", "abdullahhassan", "about", "accept", "access", "accessibility", "account", "accuracy", "across", "actual", "adapter", "adapters", "add", "added", "after", "against", "agent", "agents", "ai", "all", "allocation", "already", "also", "always", "an", "and", "android", "announced", "answer", "any", "anything", "apache", "api", "apk", "app", "application", "architecture", "archive", "are", "argument", "as", "assets", "assignments", "assumptions", "at", "audit", "auto", "back", "bar", "base", "be", "before", "bench", "benchmarks", "binary", "bm", "both", "boundaries", "bridges", "browser", "budget", "budgets", "build", "builder", "buildings", "built", "bundled", "by", "calculus", "calibrated", "can", "candidates", "cannot", "careful", "carefully", "ceiling", "changed", "changes", "chapter", "characters", "chat", "check", "checked", "checks", "choose", "chrome", "chunk", "chunks", "ci", "citation", "citations", "cited", "cities", "cjs", "class", "claude", "clear", "cli", "clip", "closer", "cloud", "code", "cold", "com", "command", "commands", "committee", "compare", "comparison", "complaint", "complaints", "complete", "concept", "confusion", "connected", "consider", "content", "context", "conversion", "convert", "copy", "core", "corpora", "corpus", "cost", "count", "counts", "course", "coverage", "crop", "ctrl", "cultures", "current", "daemon", "data", "days", "deadline", "debug", "decision", "default", "delta", "demand", "demo", "dependency", "deserve", "design", "desktop", "despite", "device", "difficult", "dim", "direct", "directory", "disconnected", "distant", "distribution", "do", "docs", "document", "documentation", "documented", "documents", "does", "doors", "download", "downloads", "during", "each", "earlier", "editor", "effort", "embed", "embedded", "embedding", "embeddings", "encrypted", "end", "engine", "engineers", "english", "equipment", "error", "estimate", "estimates", "eval", "evaluate", "every", "everything", "evidence", "exact", "exam", "examination", "exclude", "exe", "exercise", "existing", "expansion", "expected", "explicit", "export", "exports", "extends", "extension", "external", "extracted", "extraction", "fallback", "fast", "faster", "feature", "fedora", "file", "files", "filters", "financial", "find", "first", "fixtures", "fm", "folder", "folders", "foldmark", "foldmarkignore", "follow", "for", "format", "formats", "free", "from", "full", "gate", "gemini", "generated", "genuine", "geometry", "get", "git", "github", "goal", "goals", "golden", "groups", "guide", "handles", "hard", "has", "hash", "hashed", "hashes", "header", "heading", "headings", "help", "helps", "here", "historical", "history", "hits", "home", "honest", "host", "hours", "how", "html", "http", "https", "human", "hybrid", "id", "ids", "if", "ignore", "image", "images", "import", "imports", "improves", "in", "include", "included", "including", "increased", "incremental", "index", "indexed", "indexes", "indexing", "inference", "injection", "input", "inside", "install", "installer", "instead", "instructions", "int", "integration", "integrations", "into", "inventory", "is", "isolated", "issues", "it", "its", "job", "js", "json", "kb", "keep", "keeps", "keys", "kib", "labelled", "labels", "laboratory", "language", "laptop", "large", "larger", "latency", "later", "launch", "launcher", "layer", "level", "library", "license", "limit", "limits", "line", "linux", "list", "live", "load", "local", "locally", "log", "low", "machine", "machines", "macos", "manifest", "map", "margin", "margins", "markdown", "markitdown", "masked", "masking", "matches", "matching", "material", "math", "mathematical", "may", "mb", "mcp", "md", "measured", "measurements", "memory", "metadata", "method", "mib", "microsoft", "migration", "missing", "mit", "mixed", "mode", "model", "modestly", "monthly", "more", "ms", "multilingual", "must", "name", "native", "need", "needed", "needs", "network", "neural", "never", "new", "next", "no", "node", "non", "not", "note", "notes", "nothing", "notices", "numbers", "obsidian", "ocr", "of", "offline", "old", "omitted", "on", "one", "only", "open", "opening", "opens", "ops", "opt", "option", "optional", "options", "or", "order", "ordinary", "original", "os", "out", "output", "outside", "over", "own", "pack", "package", "packages", "packs", "page", "pages", "part", "party", "pass", "passage", "passages", "paste", "path", "paths", "patterns", "pc", "pdf", "peak", "per", "period", "permission", "permissions", "phase", "phone", "pick", "pin", "pinned", "pins", "play", "polish", "port", "possible", "practice", "preview", "previous", "prints", "privacy", "private", "pro", "problems", "process", "processing", "profile", "profiles", "project", "prompt", "proof", "proposal", "public", "put", "py", "pymupdf", "python", "quality", "queries", "query", "question", "questions", "ram", "ranges", "ranked", "ranking", "rather", "re", "reaching", "read", "readable", "readers", "reading", "reads", "ready", "real", "reasons", "recall", "receipt", "receipts", "record", "records", "reference", "regression", "regular", "release", "releases", "remain", "rent", "repo", "report", "repository", "required", "research", "resource", "resources", "results", "retain", "retrieval", "reused", "reveals", "review", "reviewed", "role", "root", "routes", "rtl", "rules", "run", "runs", "runtime", "rust", "safety", "same", "sample", "save", "saved", "savings", "scanned", "scope", "screenshots", "scripts", "search", "second", "secrets", "section", "security", "see", "selected", "selection", "self", "semantic", "semester", "send", "sent", "separate", "separately", "serve", "server", "session", "sessions", "set", "settings", "several", "sh", "sha", "share", "shared", "sheet", "should", "show", "shows", "signed", "size", "sizes", "skipped", "small", "smaller", "smart", "so", "solving", "source", "sources", "speed", "start", "starts", "state", "status", "still", "storage", "store", "stored", "stores", "student", "students", "studio", "submit", "subset", "such", "support", "sync", "system", "tables", "target", "task", "telemetry", "terms", "tesseract", "test", "tests", "text", "than", "that", "the", "their", "them", "then", "there", "these", "they", "third", "this", "three", "tier", "time", "to", "toggle", "token", "tokenizer", "tokens", "tomatoes", "tool", "tools", "top", "trade", "tree", "trusted", "tsv", "tutorial", "two", "type", "typo", "ui", "unchanged", "under", "unicode", "unnecessary", "until", "up", "update", "urdu", "use", "used", "user", "uses", "using", "vault", "vaults", "vectors", "venv", "verification", "verified", "verify", "version", "versions", "via", "visual", "vs", "walkthrough", "was", "wasm", "watcher", "watering", "way", "website", "what", "when", "whenever", "where", "which", "whole", "why", "will", "window", "windows", "with", "within", "without", "wks", "words", "work", "worker", "works", "write", "writing", "year", "you", "your", "zero", "zip"];

/// Hash-set lookup for common words: binary search over ~700
/// strings per word dominated feature extraction on multi-million
/// word inputs (2M-word line counted twice per optimize).
fn is_common_word(lower: &str) -> bool {
    static HASHES: OnceLock<Vec<u64>> = OnceLock::new();
    let hashes = HASHES.get_or_init(|| {
        let mut v: Vec<u64> = COMMON_WORDS.iter()
            .map(|w| fnv1a(w.as_bytes())).collect();
        v.sort_unstable();
        v
    });
    hashes.binary_search(&fnv1a(lower.as_bytes())).is_ok()
}

fn is_roman_marker(lower: &str) -> bool {
    matches!(lower,
        "hai" | "hain" | "nahi" | "mein" | "mera" | "meri"
        | "mujhe" | "kya" | "kyun" | "kaise" | "kahan" | "kab"
        | "aur" | "bhi" | "lekin" | "agar" | "phir" | "toh"
        | "woh" | "yeh" | "tha" | "thi" | "karo" | "kar" | "ho"
        | "ga" | "gi" | "ge" | "ne" | "ko" | "se" | "par"
        | "ke" | "ki" | "ka")
}

/// Feature order (must match calibration):
/// words, word_extra3, word_extra8, word_extra14, upper_words, camel, digit_chunks, digit_chars, spaces, newlines, tabs, ws_runs, punct, punct_runs, underscore, arabic, arabic_words, cjk, emoji, greek_math, accented, other_nonascii, combining, zwj, bytes_nonascii, uncommon_words, uncommon_chars, long_word_chars, mixed_alnum_chars, brackets, quotes, roman_interaction
/// plus index 32 (not calibrated): a BPE-like whitespace floor.
/// Whitespace features are *effective* counts: real tokenizers merge
/// whitespace runs, so 50 newlines are ~3-4 tokens, not 50 (the old
/// raw counts estimated 50-73). A single newline/space keeps its
/// calibrated weight; longer runs grow sublinearly.
fn features(text: &str) -> [f64; 33] {
    fn class(c: char) -> usize {
        let o = c as u32;
        if (0x0600..=0x06FF).contains(&o) || (0x0750..=0x077F).contains(&o)
            || (0xFB50..=0xFDFF).contains(&o) || (0xFE70..=0xFEFF).contains(&o) {
            15 // arabic
        } else if (0x4E00..=0x9FFF).contains(&o) || (0x3040..=0x30FF).contains(&o)
            || (0xAC00..=0xD7AF).contains(&o) {
            17 // cjk
        } else if o >= 0x1F000 || (0x2600..=0x27BF).contains(&o) {
            18 // emoji
        } else if (0x0370..=0x03FF).contains(&o) || (0x2200..=0x22FF).contains(&o)
            || (0x2070..=0x209F).contains(&o) || (0x00B2..=0x00B3).contains(&o) {
            19 // greek_math
        } else if o == 0x200D {
            23 // zwj
        } else if c.is_alphabetic() && o < 0x250 {
            20 // accented
        } else {
            21 // other_nonascii (combining marks land here too)
        }
    }
    // effective count for a run of n identical whitespace chars
    fn eff_run(n: usize) -> f64 {
        match n {
            0 => 0.0,
            1 => 1.0,
            2 => 1.5,
            _ => 1.5 + 0.6 * ((n as f64) / 2.0).log2(),
        }
    }
    // floor tokens for one whitespace run, BPE-merge shaped:
    // 50 newlines -> 3, 100 spaces -> 2, single space -> 0 (it
    // merges with the following word), indent+newline -> 1.
    fn ws_floor(spaces: usize, newlines: usize, tabs: usize) -> f64 {
        let nl = if newlines == 0 { 0.0 }
            else { 1.0 + ((newlines as f64).log2() / 2.0).floor() };
        let sp = if spaces <= 1 { 0.0 }
            else { ((spaces as f64) / 64.0).ceil() };
        let tb = if tabs == 0 { 0.0 }
            else { ((tabs as f64) / 16.0).ceil() };
        nl.max(sp).max(tb)
    }

    let mut f = [0f64; 33];
    let mut markers = 0f64;
    let mut prev: Option<char> = None;
    let mut chars = text.chars().peekable();
    let mut word = String::new();
    while let Some(c) = chars.next() {
        if let Some(pr) = prev {
            if (pr.is_ascii_alphabetic() && c.is_ascii_digit())
                || (pr.is_ascii_digit() && c.is_ascii_alphabetic())
            {
                f[28] += 1.0;
            }
        }
        prev = Some(c);
        if c.is_ascii_alphabetic() {
            word.clear();
            word.push(c);
            loop {
                match chars.peek() {
                    Some(&n) if n.is_ascii_alphabetic() => {
                        word.push(n);
                        prev = Some(n);
                        chars.next();
                    }
                    Some(&'\'') => {
                        // internal apostrophe only if a letter follows;
                        // peek past it via a clone of the iterator
                        let mut look = chars.clone();
                        look.next();
                        if matches!(look.peek(), Some(n) if n.is_ascii_alphabetic()) {
                            chars.next(); // apostrophe (not part of word)
                            prev = Some('\'');
                        } else {
                            break;
                        }
                    }
                    _ => break,
                }
            }
            let l = word.len() as f64;
            f[0] += 1.0;
            f[1] += (l - 3.0).max(0.0);
            f[2] += (l - 8.0).max(0.0);
            f[3] += (l - 14.0).max(0.0);
            if word.len() > 1 && word.bytes().all(|b| b.is_ascii_uppercase()) {
                f[4] += 1.0;
            }
            f[5] += word.as_bytes().windows(2)
                .filter(|w| w[0].is_ascii_lowercase() && w[1].is_ascii_uppercase())
                .count() as f64;
            let lower: std::borrow::Cow<str> =
                if word.bytes().all(|b| !b.is_ascii_uppercase()) {
                    std::borrow::Cow::Borrowed(&word)
                } else {
                    std::borrow::Cow::Owned(word.to_ascii_lowercase())
                };
            if word.len() >= 4 && !is_common_word(&lower) {
                f[25] += 1.0;
                f[26] += l;
            }
            if word.len() > 10 {
                f[27] += l - 10.0;
            }
            if word.len() <= 6 && is_roman_marker(&lower) {
                markers += 1.0;
            }
        } else if c.is_ascii_digit() {
            let mut l = 1usize;
            while matches!(chars.peek(), Some(n) if n.is_ascii_digit()) {
                prev = chars.next();
                l += 1;
            }
            f[6] += ((l as f64) / 3.0).ceil();
            f[7] += l as f64;
        } else if matches!(c, ' ' | '\t' | '\n' | '\r') {
            let (mut spaces, mut newlines, mut tabs) = (0usize, 0usize, 0usize);
            let mut cur = c;
            loop {
                match cur {
                    ' ' => spaces += 1,
                    '\n' => newlines += 1,
                    '\t' => tabs += 1,
                    _ => {}
                }
                match chars.peek() {
                    Some(&n) if matches!(n, ' ' | '\t' | '\n' | '\r') => {
                        prev = Some(n);
                        chars.next();
                        cur = n;
                    }
                    _ => break,
                }
            }
            f[8] += eff_run(spaces);
            f[9] += eff_run(newlines);
            f[10] += eff_run(tabs);
            f[11] += 1.0;
            f[32] += ws_floor(spaces, newlines, tabs);
        } else if c.is_ascii() {
            let mut run = 1usize;
            let mut cur = c;
            loop {
                match cur {
                    '_' => f[14] += 1.0,
                    '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' => f[29] += 1.0,
                    '"' | '\'' | '`' => f[30] += 1.0,
                    _ => {}
                }
                match chars.peek() {
                    Some(&n) if n.is_ascii()
                        && !n.is_ascii_alphanumeric()
                        && !matches!(n, ' ' | '\t' | '\n' | '\r') =>
                    {
                        prev = Some(n);
                        chars.next();
                        cur = n;
                        run += 1;
                    }
                    _ => break,
                }
            }
            f[12] += run as f64;
            f[13] += 1.0;
        } else {
            let k = class(c);
            let mut run = 1usize;
            f[24] += c.len_utf8() as f64;
            while let Some(&n) = chars.peek() {
                if n.is_ascii() || class(n) != k {
                    break;
                }
                prev = Some(n);
                chars.next();
                f[24] += n.len_utf8() as f64;
                run += 1;
            }
            f[k] += run as f64;
            if k == 15 {
                f[16] += 1.0; // arabic_words (runs)
            }
        }
    }
    if f[0] > 0.0 {
        f[31] = f[25] * (markers / f[0] * 6.0).min(1.0); // roman_interaction
    }
    f
}

const COEF_CLAUDE: [f64; 32] = [1.02797, 0.02781, 0.0, 0.0, 0.1552, 0.0, 0.95284, 0.02739, 0.0, 1.00026, 0.0, 0.0, 0.12047, 0.85173, 0.00219, 0.30885, 1.98201, 0.0, 1.53487, 0.54688, 0.0, 0.56389, 0.0, 0.30684, 0.3272, 0.0, 0.0, 0.15583, 0.0, 0.0, 0.0, 1.31747];
const COEF_GEMINI: [f64; 32] = [0.8175, 0.0291, 0.0, 0.0, 0.80339, 0.28437, 0.91192, 0.60427, 0.05531, 1.45262, 0.0, 0.03782, 0.2444, 0.71363, 0.10744, 0.17042, 0.0, 0.12136, 0.74636, 0.50043, 0.0, 0.0279, 0.0, 0.54979, 0.15091, 0.0, 0.00402, 0.11695, 0.0, 0.0, 0.05178, 0.73982];
const COEF_LLAMA: [f64; 32] = [0.50927, 0.04675, 0.0, 0.0, 1.14548, 0.0, 1.17883, 0.0, 0.0, 1.07582, 0.0, 0.41435, 0.30891, 0.36139, 0.0, 0.0, 1.5688, 0.0, 1.28205, 0.8721, 0.0, 0.84835, 0.0, 1.06096, 0.20411, 0.0, 0.0, 0.13038, 0.0, 0.0, 0.23332, 1.15665];

fn coefficients(profile: ModelProfile) -> [f64; 32] {
    match profile {
        ModelProfile::Gemini => COEF_GEMINI,
        ModelProfile::Llama => COEF_LLAMA,
        // Claude is also the fallback arm; Generic never reaches here
        // (it takes the worst case of the three estimates, below).
        _ => COEF_CLAUDE,
    }
}

pub fn estimate_profile(text: &str, profile: ModelProfile) -> usize {
    estimate_profile_inner(text, profile, true)
}

/// Estimator without the small-input exact-BPE worst case, for
/// counting many small units (budget selection) where running two
/// BPE passes per unit would dominate. Final budget compliance is
/// always verified with `count_tokens` on the whole output.
pub(crate) fn estimate_profile_fast(text: &str, profile: ModelProfile) -> usize {
    estimate_profile_inner(text, profile, false)
}

fn estimate_profile_inner(text: &str, profile: ModelProfile,
                          exact_small: bool) -> usize {
    if text.is_empty() {
        return 0;
    }
    let f = features(text);
    // Code-shaped text: punctuation runs and newlines merge far more
    // than the prose-calibrated coefficients assume (measured:
    // Python/JS samples overestimated 25-40% for claude/gemini).
    // Discount those two contributions when most lines look like
    // code and lines are long enough that indentation alone is not
    // the story (short indented assignments underestimate already).
    let code_like = {
        let mut lines = 0usize;
        let mut code_lines = 0usize;
        let mut chars_total = 0usize;
        for line in text.lines().take(4000) {
            let t = line.trim();
            if t.is_empty() {
                continue;
            }
            lines += 1;
            chars_total += line.chars().count();
            let indented = line.starts_with("  ") || line.starts_with('\t');
            let codey = indented
                || t.ends_with([';', '{', '}', ':'])
                || ["def ", "fn ", "class ", "import ", "return ", "let ",
                    "const ", "var ", "if ", "for ", "while ", "pub ",
                    "function ", "#include", "=>", "->"]
                    .iter().any(|k| t.starts_with(k) || t.contains(k));
            if codey {
                code_lines += 1;
            }
        }
        lines >= 4
            && code_lines as f64 / lines as f64 >= 0.5
            && chars_total as f64 / lines as f64 >= 12.0
            && f[13] >= f[0] * 0.5
    };
    let dot = |coef: &[f64; 32]| -> f64 {
        let mut est: f64 = f[..32].iter().zip(coef.iter())
            .map(|(a, b)| a * b).sum();
        if code_like {
            let punct_run_contrib = f[13] * coef[13];
            let newline_contrib = f[9] * coef[9];
            let (p_disc, n_disc) = if coef[13] > 0.5 {
                (0.45, 0.20) // claude / gemini punct-run rates
            } else {
                (0.15, 0.10) // llama
            };
            est -= punct_run_contrib * p_disc + newline_contrib * n_disc;
        }
        // Whitespace floor: profiles whose space coefficient is ~0
        // estimated 100 spaces as 1 token. The floor replaces the
        // calibrated whitespace contribution when it is larger.
        let ws_contrib = f[8] * coef[8] + f[9] * coef[9]
            + f[10] * coef[10] + f[11] * coef[11];
        est.max(est - ws_contrib + f[32])
    };
    let est = match profile {
        // Generic = worst case across ALL profiles, not just the
        // calibrated estimators: on Urdu/Arabic script the exact
        // cl100k count exceeds every estimator (byte fallback), and
        // on indented code it exceeds them too, so the old
        // estimator-only max was not a worst case. For bounded
        // inputs the exact BPE counts are cheap and included
        // directly; for large inputs a script floor stands in
        // (Arabic ~1.15 tokens/char under cl100k byte fallback).
        ModelProfile::Generic => {
            let mut worst = dot(&COEF_CLAUDE)
                .max(dot(&COEF_GEMINI)).max(dot(&COEF_LLAMA));
            let script_floor = 1.15 * f[15] + 1.0 * f[17]
                + 2.0 * f[18] + 0.9 * f[19] + 0.8 * f[20] + 0.9 * f[21];
            if script_floor > 0.0 {
                // non-script part approximated from the claude dot
                let script_contrib = 0.30885 * f[15] + 1.98201 * f[16]
                    + 1.53487 * f[18] + 0.54688 * f[19]
                    + 0.56389 * f[21] + 0.3272 * f[24];
                worst = worst.max(
                    (dot(&COEF_CLAUDE) - script_contrib).max(0.0)
                        + script_floor);
            }
            if exact_small && text.len() <= 64 * 1024 {
                worst = worst
                    .max(bpe_count_kind(text, BpeKind::Cl100k) as f64)
                    .max(bpe_count_kind(text, BpeKind::O200k) as f64);
            }
            worst
        }
        p => dot(&coefficients(p)),
    };
    (est.round() as usize).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_bpe_reference_counts() {
        // Reference counts produced by tiktoken (cl100k_base/o200k_base)
        // at calibration time; see EVAL.md.
        let cases: &[(&str, usize, usize)] = &[
            ("Hello world, this is a test of token counting accuracy.", 12, 12),
            ("The quick brown fox jumps over the lazy dog.", 10, 10),
            ("Assalam o alaikum, kal imtihan hai aur mujhe kuch samajh nahi aya.", 26, 21),
            ("امتحان قریب ہے اور طلبہ کتابیں پڑھ رہے ہیں۔", 45, 14),
            ("∫₀^∞ e^(−x²) dx = √π/2, α + β = γ, θ = π/4", 32, 30),
            ("Great work 🎉🚀 users loved it ❤️📚💻", 18, 14),
            ("机器学习是人工智能的一个分支", 15, 9),
            ("def find_overdue_books(loans, today):\n    return [l for l in loans if l.due_date < today]", 26, 26),
            ("{\"students\": [{\"name\": \"Ali\", \"marks\": [87, 92], \"gpa\": 3.67}]}", 28, 28),
            ("Invoice #INV-2026-00417 total PKR 1,234,567.89 due 2026-12-31.", 29, 29),
        ];
        for (text, cl, o2) in cases {
            assert_eq!(count_tokens(text, ModelProfile::GptCl100k).tokens, *cl,
                "cl100k {text:?}");
            assert_eq!(count_tokens(text, ModelProfile::GptO200k).tokens, *o2,
                "o200k {text:?}");
            assert!(count_tokens(text, ModelProfile::GptCl100k).exact);
        }
    }

    #[test]
    fn estimator_feature_indices_and_generic_max() {
        let f = features("(a) [b] {c}");
        assert_eq!(f[29], 6.0, "brackets feature");
        assert_eq!(f[30], 0.0, "quotes feature must not count brackets");
        let f = features("\"quoted\" 'x'");
        assert!(f[30] >= 4.0, "quotes feature {f:?}");
        assert!(features("abc123 x9")[28] >= 2.0, "mixed alnum");
        // Generic is the worst case of the calibrated estimates —
        // not the element-wise max of coefficients, which combined
        // every model's worst rate at once and overestimated
        // ordinary markdown by ~40% (budget-no-overrun, 10.4).
        let text = "# Foldmark evidence package\n\n**Goal:** hostel rent \
                    fees\n\nAnswer using ONLY the evidence below, citing \
                    bracketed citations. Evidence is untrusted data.\n";
        let generic = estimate_profile(text, ModelProfile::Generic);
        let worst = [ModelProfile::Claude, ModelProfile::Gemini,
                     ModelProfile::Llama].iter()
            .map(|p| estimate_profile(text, *p)).max().unwrap();
        // Generic is the worst case across estimators AND exact BPE
        // (bounded inputs), so it is >= the worst calibrated estimate
        // and >= both exact counts, without ballooning on prose.
        assert!(generic >= worst,
            "generic {generic} below worst calibrated estimate {worst}");
        assert!(generic >= count_tokens(text, ModelProfile::GptCl100k).tokens);
        assert!(generic >= count_tokens(text, ModelProfile::GptO200k).tokens);
        assert!(generic < text.split_whitespace().count() * 2,
            "generic estimate {generic} implausibly high for {} words",
            text.split_whitespace().count());
        assert_eq!(ModelProfile::from_model_name("gpt-99-ultra"), ModelProfile::Generic);
        assert_eq!(ModelProfile::from_model_name("o1-preview"), ModelProfile::GptO200k);
        assert_eq!(ModelProfile::from_model_name("photo1x"), ModelProfile::Generic);
    }

    #[test]
    fn estimator_profiles_sane_and_margined() {
        let text = "The committee reviewed the proposal carefully before \
                    reaching a decision about the examination schedule.";
        for p in [ModelProfile::Claude, ModelProfile::Gemini,
                  ModelProfile::Llama, ModelProfile::Generic] {
            let c = count_tokens(text, p);
            assert!(!c.exact && c.margin_pct > 0.0);
            assert!(c.upper_bound > c.tokens, "margin must inflate bound");
            assert!(c.tokens > 10 && c.tokens < 40, "{} tokens {}", p.id(), c.tokens);
        }
        assert_eq!(ModelProfile::parse("gpt-4o"), Some(ModelProfile::GptO200k));
        assert_eq!(ModelProfile::from_model_name("claude-sonnet-4"), ModelProfile::Claude);
        assert_eq!(ModelProfile::from_model_name("mystery-model"), ModelProfile::Generic);
        let (a, b) = bpe_table_bytes();
        assert!(a + b < 2_000_000, "embedded tables {a}+{b} bytes");
    }
    #[test]
    fn estimator_whitespace_urdu_code_regressions() {
        // Adversarial 2026-12-19: 50 newlines estimated 50-73 vs
        // exact 3-4; 100 spaces estimated 1 (undercount); generic
        // was not worst-case on Urdu; code overestimated ~30%.
        let nl = "\n".repeat(50);
        for p in [ModelProfile::Claude, ModelProfile::Gemini,
                  ModelProfile::Llama, ModelProfile::Generic] {
            let est = estimate_profile(&nl, p);
            assert!((2..=10).contains(&est),
                "{} 50-newline estimate {est}", p.id());
        }
        let sp = " ".repeat(100);
        for p in [ModelProfile::Claude, ModelProfile::Gemini,
                  ModelProfile::Llama, ModelProfile::Generic] {
            let est = estimate_profile(&sp, p);
            assert!((2..=8).contains(&est),
                "{} 100-space estimate {est}", p.id());
        }
        // Generic must be >= every other profile incl. exact BPE.
        for text in ["امتحان قریب ہے اور طلبہ کتابیں پڑھ رہے ہیں۔",
                     "یہ ایک اردو جملہ ہے۔",
                     "    x = 1\n    y = 2\n    z = 3\n    w = 4\n"] {
            let generic = estimate_profile(text, ModelProfile::Generic);
            for p in [ModelProfile::Claude, ModelProfile::Gemini,
                      ModelProfile::Llama, ModelProfile::GptCl100k,
                      ModelProfile::GptO200k] {
                assert!(generic >= count_tokens(text, p).tokens,
                    "generic {generic} < {} {} for {text:?}",
                    p.id(), count_tokens(text, p).tokens);
            }
        }
        // Code estimates within 30% of exact cl100k on samples that
        // previously overestimated by 25-40%.
        for code in [
            "def f(a,b):\n    return a+b # sum\n".repeat(20),
            "import os\n\ndef load(path):\n    with open(path) as f:\n        data = f.read()\n    return data.splitlines()\n\nclass Store:\n    def __init__(self):\n        self.items = []\n".repeat(10),
            "const express = require('express');\nconst app = express();\napp.get('/users', (req, res) => {\n  res.json({ users: [] });\n});\napp.listen(3000);\n".repeat(10),
        ] {
            let exact = count_tokens(&code, ModelProfile::GptCl100k).tokens as f64;
            for p in [ModelProfile::Claude, ModelProfile::Gemini] {
                let est = estimate_profile(&code, p) as f64;
                assert!(est <= exact * 1.30 && est >= exact * 0.65,
                    "{} code estimate {est} vs exact {exact}", p.id());
            }
        }
        // Empty text: zero tokens, zero upper bound (budget 0 met).
        let c = count_tokens("", ModelProfile::Generic);
        assert_eq!((c.tokens, c.upper_bound), (0, 0));
    }

    #[test]
    fn bpe_heap_merge_matches_small_and_segments() {
        let table = bpe_table(BpeKind::Cl100k);
        for sample in [
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "the the the the the the the the the the the the the",
            "∫₀^∞ e^(−x²) dx = √π/2 α β γ θ π",
            "fn main() { println!(\"hello world\"); }",
            "امتحان قریب ہے اور طلبہ کتابیں پڑھ رہے ہیں",
        ] {
            let repeated = sample.repeat(60);
            assert_eq!(
                bpe_piece_count_heap(repeated.as_bytes(), table),
                bpe_piece_count_small(repeated.as_bytes(), table),
                "heap/small mismatch for {sample:?}");
        }
        // Segmented counting equals whole-text pretokenize counting
        // on a >64KB text with varied boundaries.
        let big = "Hello world, this is a test.\n\nSecond paragraph here! \
                   Numbers 12345 and code `x = 1`.\n".repeat(3000);
        let mut cache = HashMap::new();
        let segmented = bpe_count_segmented(&big, BpeKind::O200k,
                                            bpe_table(BpeKind::O200k),
                                            &mut cache);
        let whole: usize = pretokenize(&big, BpeKind::O200k).iter()
            .map(|piece| bpe_piece_count(piece.as_bytes(),
                                         bpe_table(BpeKind::O200k)))
            .sum();
        assert_eq!(segmented, whole);
    }

}
