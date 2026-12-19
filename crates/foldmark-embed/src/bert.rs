//! Real neural inference for the MiniLM smart pack (9.1).
//!
//! A small, dependency-free BERT encoder (MiniLM-L6-H384: 6 layers,
//! 12 heads, hidden 384, intermediate 1536) running int8-per-row
//! quantized weights from a `.fmpack` file built by
//! `tools/make-minilm-pack.py` from the official
//! sentence-transformers/all-MiniLM-L6-v2 weights (Apache-2.0).
//! The pack manifest pins the SHA-256 of the upstream safetensors and
//! vocab; loading verifies the FULL pack SHA-256 + size against the
//! compiled pins on every load (not only at install), so a same-size
//! tampered pack is refused. Tensor shapes are fully validated:
//! malformed packs return errors, never panic. Mean pooling + L2 normalize, as the
//! sentence-transformers model defines.
//!
//! This is genuine transformer inference — attention, LayerNorm,
//! GELU — not a hash trick. It is slower than the concept engine
//! (milliseconds per chunk, not microseconds), which is exactly why
//! it is an optional pack and core retrieval stays the default.

use std::collections::HashMap;

use crate::{SentencePiece, WordPiece};

pub const MINILM_MODEL_ID: &str = "all-minilm-l6-v2-int8";
pub const MINILM_SOURCE_SHA256: &str =
    "53aa51172d142c89d9012cce15ae4d6cc0ca6895895114379cacb4fab128d9db";
pub const MINILM_VOCAB_SHA256: &str =
    "07eced375cec144d27c900241f3e339478dec958f92fddbc551f295c992038a3";
/// SHA-256 of the .fmpack artefact produced by tools/make-minilm-pack.py
/// from the pinned upstream files (deterministic converter).
pub const MINILM_PACK_SHA256: &str =
    "deb41cf53184d934520db54577187ea582c1aadb101b32ed95dc359a2e9e8164";
pub const MINILM_PACK_BYTES: u64 = 23_252_641;

pub const ML_MODEL_ID: &str = "paraphrase-multilingual-minilm-l12-v2-pruned-int8";
pub const ML_SOURCE_SHA256: &str =
    "eaa086f0ffee582aeb45b36e34cdd1fe2d6de2bef61f8a559a1bbc9bd955917b";
pub const ML_TOKENIZER_SHA256: &str =
    "2c3387be76557bd40970cec13153b3bbf80407865484b209e655e5e4729076b8";
pub const ML_PACK_SHA256: &str =
    "507a1ddd92ddb567e196365fd5453880c106af2736e9b9acaf92fc354ecb1d33";
pub const ML_PACK_BYTES: u64 = 42_550_799;
pub const ML_VOCAB_SIZE: usize = 50_416;

const HIDDEN: usize = 384;
const HEADS: usize = 12;
const HEAD_DIM: usize = HIDDEN / HEADS;
const INTER: usize = 1536;

const MAX_POS: usize = 512;

enum Tensor {
    F32 { dims: Vec<usize>, data: Vec<f32> },
    /// rows x cols int8 with per-row scale.
    I8 { rows: usize, cols: usize, scale: Vec<f32>, data: Vec<i8> },
}

impl Tensor {
    fn as_f32(&self) -> &[f32] {
        match self {
            Tensor::F32 { data, .. } => data,
            Tensor::I8 { .. } => &[],
        }
    }
    fn dims(&self) -> Vec<usize> {
        match self {
            Tensor::F32 { dims, .. } => dims.clone(),
            Tensor::I8 { rows, cols, .. } => vec![*rows, *cols],
        }
    }
    /// y = W x + b, W row-major [out x in]. Dequantizes on the fly.
    fn matvec(&self, x: &[f32], bias: &[f32], out: &mut [f32]) {
        match self {
            Tensor::I8 { rows, cols, scale, data } => {
                for r in 0..*rows {
                    let row = &data[r * cols..(r + 1) * cols];
                    // 4 accumulators: breaks the FP dependency chain so
                    // the compiler can vectorize the int8->f32 dot.
                    let mut a = [0f32; 4];
                    let mut rc = row.chunks_exact(4);
                    let mut xc = x.chunks_exact(4);
                    for (rw, xw) in (&mut rc).zip(&mut xc) {
                        a[0] += rw[0] as f32 * xw[0];
                        a[1] += rw[1] as f32 * xw[1];
                        a[2] += rw[2] as f32 * xw[2];
                        a[3] += rw[3] as f32 * xw[3];
                    }
                    let mut acc = (a[0] + a[1]) + (a[2] + a[3]);
                    for (rw, xw) in rc.remainder().iter().zip(xc.remainder()) {
                        acc += *rw as f32 * xw;
                    }
                    out[r] = acc * scale[r] + bias.get(r).copied().unwrap_or(0.0);
                }
            }
            Tensor::F32 { data: w, .. } => {
                let cols = x.len();
                for (r, o) in out.iter_mut().enumerate() {
                    let row = &w[r * cols..(r + 1) * cols];
                    let mut acc = 0f32;
                    for c in 0..cols {
                        acc += row[c] * x[c];
                    }
                    *o = acc + bias.get(r).copied().unwrap_or(0.0);
                }
            }
        }
    }
    fn row_f32(&self, r: usize, out: &mut [f32]) {
        match self {
            Tensor::I8 { cols, scale, data, .. } => {
                let s = scale[r];
                for c in 0..*cols {
                    out[c] = data[r * cols + c] as f32 * s;
                }
            }
            Tensor::F32 { data: w, .. } => {
                let cols = out.len();
                out.copy_from_slice(&w[r * cols..(r + 1) * cols]);
            }
        }
    }
}

pub enum PackTokenizer {
    WordPiece(WordPiece),
    SentencePiece(SentencePiece),
}

pub struct BertPack {
    pub model_id: String,
    pub layers: usize,
    tokenizer: PackTokenizer,
    tensors: HashMap<String, Tensor>,
}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.pos.checked_add(n).map(|e| e > self.buf.len()).unwrap_or(true) {
            return Err("pack truncated".into());
        }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn bytes(&mut self) -> Result<&'a [u8], String> {
        let n = self.u32()? as usize;
        if n > 64_000_000 {
            return Err("pack corrupt: section too large".into());
        }
        self.take(n)
    }
}

impl BertPack {
    /// Parse and verify a .fmpack. Refuses anything whose manifest
    /// pins do not match the compiled-in upstream hashes.
    pub fn load(bytes: &[u8]) -> Result<BertPack, String> {
        // Full-artefact pin check on EVERY load. Manifest strings are
        // self-asserted; only the whole-file hash proves provenance.
        let sha = crate::sha256::sha256_hex(bytes);
        let pinned = (bytes.len() as u64 == MINILM_PACK_BYTES && sha == MINILM_PACK_SHA256)
            || (bytes.len() as u64 == ML_PACK_BYTES && sha == ML_PACK_SHA256);
        if !pinned {
            return Err("pack size/SHA-256 matches no pinned artefact; refusing (reinstall the pack)".into());
        }
        let mut r = Reader { buf: bytes, pos: 0 };
        if r.take(8)? != b"FMPACK1\n" {
            return Err("not a Foldmark pack (bad magic)".into());
        }
        let manifest = String::from_utf8_lossy(r.bytes()?).to_string();
        let get = |key: &str| -> Option<String> {
            manifest.lines().find_map(|l| {
                let (k, v) = l.split_once('=')?;
                if k.trim() == key { Some(v.trim().to_string()) } else { None }
            })
        };
        let model_id = get("model_id").unwrap_or_default();
        let (layers, expected_vocab) = match model_id.as_str() {
            MINILM_MODEL_ID => {
                if get("source_model_sha256").as_deref() != Some(MINILM_SOURCE_SHA256)
                    || get("source_vocab_sha256").as_deref() != Some(MINILM_VOCAB_SHA256)
                {
                    return Err("pack source hashes do not match pinned upstream; refusing".into());
                }
                (6usize, 30522usize)
            }
            ML_MODEL_ID => {
                if get("source_model_sha256").as_deref() != Some(ML_SOURCE_SHA256)
                    || get("source_tokenizer_sha256").as_deref() != Some(ML_TOKENIZER_SHA256)
                {
                    return Err("pack source hashes do not match pinned upstream; refusing".into());
                }
                if get("layers").as_deref() != Some("12")
                    || get("tokenizer").as_deref() != Some("sentencepiece-unigram")
                {
                    return Err("multilingual pack manifest mismatch".into());
                }
                (12usize, ML_VOCAB_SIZE)
            }
            _ => return Err(format!("unknown pack model_id {model_id}")),
        };
        let vocab = String::from_utf8_lossy(r.bytes()?).to_string();
        let tokenizer = if model_id == ML_MODEL_ID {
            PackTokenizer::SentencePiece(SentencePiece::from_scored_lines(vocab.lines()))
        } else {
            PackTokenizer::WordPiece(WordPiece::from_vocab_lines(vocab.lines()))
        };
        let vocab_size = match &tokenizer {
            PackTokenizer::WordPiece(w) => w.vocab_size(),
            PackTokenizer::SentencePiece(sp) => sp.vocab_size(),
        };
        if vocab_size != expected_vocab {
            return Err(format!("pack vocab size {vocab_size} != {expected_vocab}"));
        }
        let count = r.u32()? as usize;
        if count > 1000 {
            return Err("pack corrupt: tensor count".into());
        }
        let mut tensors = HashMap::new();
        for _ in 0..count {
            let name = String::from_utf8_lossy(r.bytes()?).to_string();
            if tensors.contains_key(&name) {
                return Err(format!("pack corrupt: duplicate tensor {name}"));
            }
            let ndim = r.u32()? as usize;
            if ndim == 0 || ndim > 4 {
                return Err("pack corrupt: tensor rank".into());
            }
            let mut dims = Vec::new();
            for _ in 0..ndim {
                dims.push(r.u32()? as usize);
            }
            let kind = r.take(1)?[0];
            let tensor = match kind {
                0 => {
                    let n: usize = dims.iter().try_fold(1usize, |a, &d| a.checked_mul(d))
                        .ok_or("pack corrupt: tensor size overflow")?;
                    let raw = r.take(n.checked_mul(4).ok_or("pack corrupt: tensor size overflow")?)?;
                    let mut v = Vec::with_capacity(n);
                    for i in 0..n {
                        let x = f32::from_le_bytes(raw[i * 4..i * 4 + 4].try_into().unwrap());
                        if !x.is_finite() { return Err("pack corrupt: non-finite weight".into()); }
                        v.push(x);
                    }
                    Tensor::F32 { dims, data: v }
                }
                1 => {
                    if dims.len() != 2 {
                        return Err("pack corrupt: int8 tensor not 2-D".into());
                    }
                    let (rows, cols) = (dims[0], dims[1]);
                    let raw_scale = r.take(rows.checked_mul(4).ok_or("pack corrupt: tensor size overflow")?)?;
                    let mut scale = Vec::with_capacity(rows);
                    for i in 0..rows {
                        let s = f32::from_le_bytes(
                            raw_scale[i * 4..i * 4 + 4].try_into().unwrap());
                        if !s.is_finite() || s == 0.0 {
                            return Err("pack corrupt: bad quantization scale".into());
                        }
                        scale.push(s);
                    }
                    let raw = r.take(rows.checked_mul(cols).ok_or("pack corrupt: tensor size overflow")?)?;
                    Tensor::I8 {
                        rows,
                        cols,
                        scale,
                        data: raw.iter().map(|&b| b as i8).collect(),
                    }
                }
                _ => return Err("pack corrupt: unknown tensor kind".into()),
            };
            tensors.insert(name, tensor);
        }
        if r.pos != bytes.len() {
            return Err("pack corrupt: trailing bytes".into());
        }
        let pack = BertPack { model_id, layers, tokenizer, tensors };
        pack.check_shapes(expected_vocab)?;
        Ok(pack)
    }

    fn t(&self, name: &str) -> Result<&Tensor, String> {
        self.tensors.get(name).ok_or_else(|| format!("pack missing tensor {name}"))
    }

    fn check_shapes(&self, vocab: usize) -> Result<(), String> {
        // Every tensor the forward pass touches, exact dims. A
        // malformed shape is an error here, not a slicing panic
        // (release builds abort on panic) inside matvec/row_f32.
        let expect = |name: &str, dims: &[usize]| -> Result<(), String> {
            let got = self.t(name)?.dims();
            if got != dims {
                return Err(format!("pack corrupt: {name} dims {got:?} != {dims:?}"));
            }
            Ok(())
        };
        expect("embeddings.word_embeddings.weight", &[vocab, HIDDEN])?;
        expect("embeddings.position_embeddings.weight", &[MAX_POS, HIDDEN])?;
        expect("embeddings.token_type_embeddings.weight", &[2, HIDDEN])?;
        expect("embeddings.LayerNorm.weight", &[HIDDEN])?;
        expect("embeddings.LayerNorm.bias", &[HIDDEN])?;
        for layer in 0..self.layers {
            let p = format!("encoder.layer.{layer}");
            for w in ["attention.self.query", "attention.self.key",
                      "attention.self.value", "attention.output.dense"] {
                expect(&format!("{p}.{w}.weight"), &[HIDDEN, HIDDEN])?;
                expect(&format!("{p}.{w}.bias"), &[HIDDEN])?;
            }
            expect(&format!("{p}.attention.output.LayerNorm.weight"), &[HIDDEN])?;
            expect(&format!("{p}.attention.output.LayerNorm.bias"), &[HIDDEN])?;
            expect(&format!("{p}.intermediate.dense.weight"), &[INTER, HIDDEN])?;
            expect(&format!("{p}.intermediate.dense.bias"), &[INTER])?;
            expect(&format!("{p}.output.dense.weight"), &[HIDDEN, INTER])?;
            expect(&format!("{p}.output.dense.bias"), &[HIDDEN])?;
            expect(&format!("{p}.output.LayerNorm.weight"), &[HIDDEN])?;
            expect(&format!("{p}.output.LayerNorm.bias"), &[HIDDEN])?;
        }
        Ok(())
    }

    pub fn dim(&self) -> usize {
        HIDDEN
    }

    /// Embed one text: WordPiece (max 256 tokens, the model's trained
    /// context), BERT forward, mean pool, L2 normalize.
    pub fn embed(&self, text: &str) -> Result<Vec<f32>, String> {
        let ids = match &self.tokenizer {
            PackTokenizer::WordPiece(w) => w.encode(text, 256),
            PackTokenizer::SentencePiece(sp) => sp.encode(text, 256),
        };
        self.embed_ids(&ids)
    }

    /// Token ids for inspection/tests (tokenizer plumbing proof).
    pub fn tokenize(&self, text: &str) -> Vec<u32> {
        match &self.tokenizer {
            PackTokenizer::WordPiece(w) => w.encode(text, 256),
            PackTokenizer::SentencePiece(sp) => sp.encode(text, 256),
        }
    }

    pub fn embed_ids(&self, ids: &[u32]) -> Result<Vec<f32>, String> {
        if ids.is_empty() {
            return Err("empty input".into());
        }
        if ids.len() > MAX_POS {
            return Err(format!("input {} tokens exceeds {MAX_POS} positions", ids.len()));
        }
        let n = ids.len();
        let vocab_rows = self.t("embeddings.word_embeddings.weight")?.dims()[0];
        if let Some(&bad) = ids.iter().find(|&&id| id as usize >= vocab_rows) {
            return Err(format!("token id {bad} out of vocabulary ({vocab_rows})"));
        }
        let word = self.t("embeddings.word_embeddings.weight")?;
        let pos = self.t("embeddings.position_embeddings.weight")?;
        let typ = self.t("embeddings.token_type_embeddings.weight")?;
        let mut x = vec![vec![0f32; HIDDEN]; n];
        let mut tmp = vec![0f32; HIDDEN];
        for i in 0..n {
            word.row_f32(ids[i] as usize, &mut x[i]);
            pos.row_f32(i, &mut tmp);
            for j in 0..HIDDEN {
                x[i][j] += tmp[j];
            }
            typ.row_f32(0, &mut tmp);
            for j in 0..HIDDEN {
                x[i][j] += tmp[j];
            }
        }
        layer_norm(
            &mut x,
            self.t("embeddings.LayerNorm.weight")?.as_f32(),
            self.t("embeddings.LayerNorm.bias")?.as_f32(),
        );
        for layer in 0..self.layers {
            let p = format!("encoder.layer.{layer}");
            // self-attention
            let mut q = vec![vec![0f32; HIDDEN]; n];
            let mut k = vec![vec![0f32; HIDDEN]; n];
            let mut v = vec![vec![0f32; HIDDEN]; n];
            for i in 0..n {
                self.t(&format!("{p}.attention.self.query.weight"))?.matvec(
                    &x[i],
                    self.t(&format!("{p}.attention.self.query.bias"))?.as_f32(),
                    &mut q[i],
                );
                self.t(&format!("{p}.attention.self.key.weight"))?.matvec(
                    &x[i],
                    self.t(&format!("{p}.attention.self.key.bias"))?.as_f32(),
                    &mut k[i],
                );
                self.t(&format!("{p}.attention.self.value.weight"))?.matvec(
                    &x[i],
                    self.t(&format!("{p}.attention.self.value.bias"))?.as_f32(),
                    &mut v[i],
                );
            }
            let scale = 1.0 / (HEAD_DIM as f32).sqrt();
            let mut attn = vec![vec![0f32; HIDDEN]; n];
            for head in 0..HEADS {
                let off = head * HEAD_DIM;
                for i in 0..n {
                    let mut scores = vec![0f32; n];
                    let mut max = f32::MIN;
                    for j in 0..n {
                        let mut s = 0f32;
                        for d in 0..HEAD_DIM {
                            s += q[i][off + d] * k[j][off + d];
                        }
                        scores[j] = s * scale;
                        if scores[j] > max {
                            max = scores[j];
                        }
                    }
                    let mut sum = 0f32;
                    for s in scores.iter_mut() {
                        *s = (*s - max).exp();
                        sum += *s;
                    }
                    for j in 0..n {
                        let w = scores[j] / sum;
                        for d in 0..HEAD_DIM {
                            attn[i][off + d] += w * v[j][off + d];
                        }
                    }
                }
            }
            // attention output + residual + LN
            for i in 0..n {
                let mut o = vec![0f32; HIDDEN];
                self.t(&format!("{p}.attention.output.dense.weight"))?.matvec(
                    &attn[i],
                    self.t(&format!("{p}.attention.output.dense.bias"))?.as_f32(),
                    &mut o,
                );
                for j in 0..HIDDEN {
                    x[i][j] += o[j];
                }
            }
            layer_norm(
                &mut x,
                self.t(&format!("{p}.attention.output.LayerNorm.weight"))?.as_f32(),
                self.t(&format!("{p}.attention.output.LayerNorm.bias"))?.as_f32(),
            );
            // feed-forward
            for i in 0..n {
                let mut mid = vec![0f32; INTER];
                self.t(&format!("{p}.intermediate.dense.weight"))?.matvec(
                    &x[i],
                    self.t(&format!("{p}.intermediate.dense.bias"))?.as_f32(),
                    &mut mid,
                );
                for m in mid.iter_mut() {
                    *m = gelu(*m);
                }
                let mut o = vec![0f32; HIDDEN];
                self.t(&format!("{p}.output.dense.weight"))?.matvec(
                    &mid,
                    self.t(&format!("{p}.output.dense.bias"))?.as_f32(),
                    &mut o,
                );
                for j in 0..HIDDEN {
                    x[i][j] += o[j];
                }
            }
            layer_norm(
                &mut x,
                self.t(&format!("{p}.output.LayerNorm.weight"))?.as_f32(),
                self.t(&format!("{p}.output.LayerNorm.bias"))?.as_f32(),
            );
        }
        let mask = vec![1u32; n];
        Ok(crate::mean_pool(&x, &mask))
    }
}

fn layer_norm(x: &mut [Vec<f32>], weight: &[f32], bias: &[f32]) {
    for row in x.iter_mut() {
        let mean = row.iter().sum::<f32>() / row.len() as f32;
        let var = row.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / row.len() as f32;
        let inv = 1.0 / (var + 1e-12).sqrt();
        for j in 0..row.len() {
            row[j] = (row[j] - mean) * inv * weight[j] + bias[j];
        }
    }
}

/// Exact GELU (erf form), as BERT config hidden_act=gelu.
fn gelu(x: f32) -> f32 {
    0.5 * x * (1.0 + erf(x / std::f32::consts::SQRT_2))
}

fn erf(x: f32) -> f32 {
    // Abramowitz-Stegun 7.1.26, |error| <= 1.5e-7.
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let x = x.abs();
    let t = 1.0 / (1.0 + 0.3275911 * x);
    let y = 1.0
        - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t
            + 0.254829592)
            * t
            * (-x * x).exp();
    sign * y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gelu_sanity() {
        assert!(gelu(0.0).abs() < 1e-6);
        assert!((gelu(1.0) - 0.8413).abs() < 1e-3);
        assert!((gelu(-1.0) + 0.1587).abs() < 1e-3);
    }

    #[test]
    fn load_refuses_garbage() {
        assert!(BertPack::load(b"not a pack").is_err());
        assert!(BertPack::load(b"FMPACK1\n").is_err());
        // same-size tamper: correct pinned size, wrong hash
        let fake = vec![0u8; MINILM_PACK_BYTES as usize];
        let err = BertPack::load(&fake).err().unwrap();
        assert!(err.contains("SHA-256"), "{err}");
    }
}
