//! Convert / Optimize modes (Goal mode lives in lib.rs).
//!
//! The three modes from the external 8.0 review:
//! - **Convert**: faithful extraction to clean Markdown/text. No
//!   summarising, no dropping: structure, tables, code and math
//!   symbols are preserved as extracted; secrets/PII are masked
//!   (counted, and can be disabled explicitly).
//! - **Optimize**: no-question optimisation of a large document for AI
//!   input. Representation selection (tables → compact CSV, prose →
//!   prose, code → code), boilerplate/dedup removal, whitespace
//!   compaction, and — only if a budget forces it — section-aware
//!   selection with omitted sections named. Information preservation
//!   (numbers, entities, math symbols) is measured before/after and
//!   reported, never assumed.
//! - **Goal**: cited evidence package for a question (lib.rs).
//!
//! Token counts before/after use the model profile (exact BPE for
//! GPT profiles), so reduction claims are measured, not vibes.

use crate::extract::{extract_text_with_warnings, kind_of, mask_secrets, mask_secrets_counted, mask_warnings};
use crate::loss::{Completeness, LossCategory, LossEvent};
use crate::protect::{
    contains_protected, count_protected_spans, extract_code_spans, extract_equations,
    extract_negations, extract_numeric_claims, extract_table_cells, latex_to_unicode,
    line_is_protected, MATH_SYMBOLS,
};
use crate::tokens::{count_tokens, estimate_profile_fast, ModelProfile, TokenCount};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct ConvertResult {
    pub source_name: String,
    pub kind: String,
    pub markdown: String,
    pub chars: usize,
    pub masked_count: usize,
    pub tokens: TokenCount,
    pub warnings: Vec<String>,
    /// Typed Complete/Incomplete verdict (loss.rs): derived
    /// fail-closed from warnings at construction and refreshed
    /// whenever extraction warnings are spliced in, so no surface
    /// re-derives incompleteness by substring matching.
    pub completeness: Completeness,
}

/// C4 typed input cap for convert/optimize, matching the index
/// per-file cap: oversize input is refused loudly, never processed
/// unbounded and reported complete.
pub const MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;

pub fn input_too_large_error(name: &str, bytes: usize) -> String {
    format!(
        "input_too_large: {} is {bytes} bytes, over the {MAX_INPUT_BYTES}-byte \
         convert/optimize cap; nothing was converted (incomplete) \u{2014} \
         split the file or index it in parts",
        mask_secrets(name))
}

fn check_input_cap(name: &str, bytes: usize) -> Result<(), String> {
    if bytes > MAX_INPUT_BYTES {
        Err(input_too_large_error(name, bytes))
    } else { Ok(()) }
}

fn dedupe_warnings(warnings: &mut Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    warnings.retain(|w| seen.insert(w.clone()));
}

pub fn convert_bytes(name: &str, bytes: &[u8], profile: ModelProfile,
                     mask: bool) -> Result<ConvertResult, String> {
    check_input_cap(name, bytes.len())?;
    let kind = kind_of(name).ok_or_else(|| format!(
        "unsupported file type: {}", mask_secrets(name)))?;
    let (text, warnings) = extract_text_with_warnings(kind, name, bytes)?;
    let mut result = convert_text(name, kind, &text, profile, mask);
    result.warnings.splice(0..0, warnings);
    dedupe_warnings(&mut result.warnings);
    result.completeness = Completeness::from_warnings(&result.warnings);
    Ok(result)
}

fn read_capped(path: &std::path::Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let name = path.to_string_lossy();
    if let Ok(m) = std::fs::metadata(path) {
        check_input_cap(&name, m.len() as usize)?;
    }
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    file.take(MAX_INPUT_BYTES as u64 + 1).read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    check_input_cap(&name, buf.len())?;
    Ok(buf)
}

pub fn convert_path(path: &std::path::Path, profile: ModelProfile,
                    mask: bool) -> Result<ConvertResult, String> {
    let bytes = read_capped(path)?;
    convert_bytes(&path.to_string_lossy(), &bytes, profile, mask)
}

/// Loud empty result (validation 10.4 `fail-empty`): converting an
/// empty/whitespace-only input faithfully yields empty output, but
/// that must never be a silent success — the caller may have picked
/// the wrong file, or extraction may have found no text layer.
fn empty_input_warning(name: &str, text: &str) -> Option<String> {
    if text.trim().is_empty() {
        Some(format!(
            "no extractable text in {}: input is empty or whitespace-only, \
             so the output is empty", mask_secrets(name)))
    } else {
        None
    }
}

pub fn convert_text(name: &str, kind: &str, text: &str, profile: ModelProfile,
                    mask: bool) -> ConvertResult {
    // Residual R3: direct text API obeys same cap as bytes/path;
    // oversize is a loud incomplete stub, never unbounded processing.
    if text.len() > MAX_INPUT_BYTES {
        let warnings = vec![input_too_large_error(name, text.len())];
        let markdown = format!("[Foldmark INCOMPLETE: {}]\n", warnings[0]);
        let tokens = count_tokens(&markdown, profile);
        return ConvertResult {
            source_name: mask_secrets(name), kind: kind.to_string(),
            chars: markdown.chars().count(), markdown, masked_count: 0,
            tokens, completeness: Completeness::from_warnings(&warnings),
            warnings,
        };
    }
    let mut warnings = Vec::new();
    if let Some(w) = empty_input_warning(name, text) {
        warnings.push(w);
    }
    // C3: unterminated PEM is incomplete even though body is masked.
    warnings.extend(mask_warnings(text));
    let (body, masked_count) = if mask {
        mask_counted_fast(text)
    } else {
        warnings.push("masking disabled by request: secrets/PII are NOT removed".into());
        (text.to_string(), 0)
    };
    let markdown = match kind {
        "table" => csv_to_markdown_table(&body),
        "code" => {
            // Extension only, masked: a secret-bearing filename
            // must not leak through the fence language tag.
            let lang = name.rsplit('.').next().unwrap_or("");
            let lang: String = mask_secrets(lang).chars()
                .filter(|c| c.is_ascii_alphanumeric()
                    || matches!(c, '+' | '#' | '-'))
                .take(20).collect();
            format!("```{lang}\n{}\n```\n", body.trim_end())
        }
        _ => ensure_trailing_newline(&body),
    };
    let tokens = count_tokens(&markdown, profile);
    ConvertResult {
        // B2-a: source_name is emitted to CLI JSON / MCP; a secret in
        // the filename must not leak there even though the body is masked.
        source_name: mask_secrets(name),
        kind: kind.to_string(),
        chars: markdown.chars().count(),
        markdown,
        masked_count,
        tokens,
        completeness: Completeness::from_warnings(&warnings),
        warnings,
    }
}

fn ensure_trailing_newline(s: &str) -> String {
    if s.ends_with('\n') { s.to_string() } else { format!("{s}\n") }
}

/// CSV/TSV → Markdown table (faithful: every cell kept, ragged rows
/// padded to the widest row, separator after the first non-empty row).

/// CSV/TSV -> Markdown table (faithful: every cell kept, ragged
/// rows padded to the widest row, separator after the first
/// non-empty row). Two streaming passes; the old version
/// materialised every cell of a 500k-row table at once.
fn csv_to_markdown_table(text: &str) -> String {
    let delim = if text.lines().next().map(|l| l.contains('\t')).unwrap_or(false) {
        '\t'
    } else {
        ','
    };
    let width = text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| split_csv_line(l, delim).len())
        .max().unwrap_or(0);
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    let mut first = true;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let mut cells: Vec<String> = split_csv_line(line, delim).into_iter()
            .map(|c| c.trim().replace('|', "\\|")).collect();
        cells.resize(width, String::new());
        out.push_str("| ");
        out.push_str(&cells.join(" | "));
        out.push_str(" |\n");
        if first {
            first = false;
            out.push_str("| ");
            out.push_str(&vec!["---"; width].join(" | "));
            out.push_str(" |\n");
        }
    }
    out
}

/// Quote a CSV cell when it contains a comma, quote or newline, so
/// representation changes never shift columns (the old compact_csv
/// rejoined split cells bare and corrupted quoted cells like "a,b").
pub(crate) fn csv_cell(cell: &str) -> String {
    if cell.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", cell.replace('"', "\"\""))
    } else {
        cell.to_string()
    }
}

fn split_csv_line(line: &str, delim: char) -> Vec<String> {
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            in_quotes = true;
        } else if c == delim {
            cells.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    cells.push(cur);
    cells
}

// ---------- Optimize ----------

#[derive(Clone, Debug)]
pub struct OptimizeOptions {
    pub profile: ModelProfile,
    /// Hard token budget (upper-bound compliance). None = lossless-ish
    /// compaction only (dedup/boilerplate/representation). Setting a
    /// budget is the explicit instruction that whole sections may be
    /// omitted (named + measured); kept sections are never rewritten.
    pub budget: Option<usize>,
    pub mask: bool,
    /// Explicit permission to alter protected content (math, numbers/
    /// units, code, tables, negations): e.g. LaTeX -> Unicode, or
    /// replacing a duplicated protected block with a reference.
    /// Default false: protected sections pass through unmodified.
    pub allow_protected_changes: bool,
    /// Low-memory mode: skip candidate generation that clones the
    /// document several times; single-pass transforms only.
    pub low_memory: bool,
    /// Cooperative cancellation, checked between pipeline stages.
    pub cancel: Option<Arc<AtomicBool>>,
}

impl Default for OptimizeOptions {
    fn default() -> Self {
        OptimizeOptions {
            profile: ModelProfile::Generic,
            budget: None,
            mask: true,
            allow_protected_changes: false,
            low_memory: false,
            cancel: None,
        }
    }
}

impl OptimizeOptions {
    fn cancelled(&self) -> bool {
        self.cancel.as_ref().map(|c| c.load(Ordering::Relaxed)).unwrap_or(false)
    }
}

/// Reproducible preservation measurement. Retention is multiset-based
/// (removing 99 of 100 identical equations is a loss, not 100%),
/// sign/unit-aware for numbers, and `None` means *unknown* — the
/// category was not detected in the original, so no percentage is
/// claimed for it. The only exclusions are disclosed page-number
/// furniture (`excluded_page_furniture`); nothing is silently
/// dropped from the denominator.
#[derive(Clone, Debug, Default)]
pub struct PreservationReport {
    pub numbers_before: usize,
    pub numbers_after: usize,
    pub entities_before: usize,
    pub entities_after: usize,
    pub math_symbols_before: usize,
    pub math_symbols_after: usize,
    /// Weighted retained fraction 0..100 across detected categories.
    /// Legacy field: when nothing was detected this is 100.0 but
    /// `overall_retention_pct` is None (unknown) — prefer that.
    /// NaN when extraction was degraded and preservation vs the
    /// original file is unknown (never a false 100%).
    pub preserved_pct: f64,
    pub original_tokens: usize,
    pub optimized_tokens: usize,
    pub reduction_pct: f64,
    pub token_profile: String,
    pub numeric_retention_pct: Option<f64>,
    pub equation_retention_pct: Option<f64>,
    pub table_retention_pct: Option<f64>,
    pub code_retention_pct: Option<f64>,
    pub negation_retention_pct: Option<f64>,
    pub overall_retention_pct: Option<f64>,
    pub equations_before: usize,
    pub equations_after: usize,
    pub table_cells_before: usize,
    pub table_cells_after: usize,
    pub protected_spans_before: usize,
    /// Sections (by heading, or "(preamble)") where protected items
    /// present in the original are missing from the output.
    pub damaged_sections: Vec<String>,
    /// Categories with no detected originals: retention unknown.
    pub unknown: Vec<String>,
    /// Standalone page-number lines excluded from numeric retention
    /// (disclosed, counted — not silently forgiven).
    pub excluded_page_furniture: usize,
    /// How the numbers were produced, for reproducibility.
    pub method: String,
}

#[derive(Clone, Debug)]
pub struct OptimizeResult {
    pub source_name: String,
    pub kind: String,
    pub output: String,
    pub before: TokenCount,
    pub after: TokenCount,
    pub reduction_pct: f64,
    pub preservation: PreservationReport,
    pub actions: Vec<String>,
    pub omitted_sections: Vec<String>,
    pub masked_count: usize,
    pub warnings: Vec<String>,
    /// Typed Complete/Incomplete verdict (loss.rs). Incomplete on
    /// partial extraction, budget omission/overrun, cancellation,
    /// empty input or preservation damage; preservation is never
    /// 100% (unknown instead) when this is Incomplete due to
    /// extraction loss.
    pub completeness: Completeness,
    /// True when cancellation stopped the pipeline early; `output`
    /// is the best completed stage, preservation still measured.
    pub cancelled: bool,
    /// Representation candidates considered, with measured scores.
    pub candidates: Vec<RepresentationCandidate>,
}


/// Above this size the optimizer switches to a bounded pipeline:
/// sampled representation choice, streaming transforms only, and
/// sampled preservation measurement (all disclosed in actions /
/// the preservation method). The old pipeline generated full
/// representation candidates, cloned the document per stage, and
/// re-scanned it ~10x for preservation: a 10 MB single line took
/// ~50 s / 228 MB and a 500k-row CSV did not finish in 120 s.
const LARGE_INPUT_BYTES: usize = 1_500_000;

/// Conservative prescreen: can `mask_secrets_counted` possibly
/// change this text? Masking per line is the single most expensive
/// stage on digit-dense input (every CSV row "needs masking"
/// because it contains a digit, then pays ~30 substring scans).
/// This single byte pass triggers the full masker on anything
/// that could match: '@', secret keywords, known token prefixes,
/// PEM markers, bearer, or a digit run of 10+ digits (phone/card/
/// CNIC shapes) across every separator the masker accepts —
/// space, tab, dash, dot, slash, backslash, underscore, brackets
/// and '+' (extract::pii_sep_len plus ()/[]/+), plus non-ASCII
/// bytes (NBSP/narrow NBSP between groups) — or an IBAN-shaped
/// token. The separator set MUST stay a superset of the masker's:
/// when it lacked ()/, "+92 (300) 1234567" in a large input was
/// prescreened as clean and leaked unmasked. Anything else is
/// provably untouched by the masker, so skipping it changes
/// nothing.
fn mask_could_match(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut digit_run = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'@' {
            return true;
        }
        // Obfuscated masking shapes (entities, percent/JSON
        // escapes, markup-split keywords, fullwidth/zero-width):
        // prescreen must stay a superset of the masker or large
        // inputs leak those shapes unmasked.
        if matches!(b, b'&' | b'%' | b'<' | b'*' | b'`' | b'~') {
            return true;
        }
        if b == b'\\' && bytes.get(i + 1) == Some(&b'u') {
            return true;
        }
        if b == 0xEF || (b == 0xE2 && bytes.get(i + 1) == Some(&0x80)) {
            return true; // fullwidth/BOM, zero-width lead bytes
        }
        if b.is_ascii_digit() {
            digit_run += 1;
            if digit_run >= 10 {
                return true;
            }
        } else if (matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'-' | b'.' | b'+' | b'('
                            | b')' | b'[' | b']' | b'/' | b'\\' | b'_')
                   || b >= 0x80)
            && digit_run > 0
        {
            // separator inside a possible phone/card/CNIC shape:
            // keep counting digits across it
        } else {
            digit_run = 0;
        }
        // keyword/prefix candidates dispatched by first byte, so
        // ordinary text pays ~1-3 short comparisons per candidate
        let lower = b.to_ascii_lowercase();
        // Explicit lists, not KEYWORDS indices (wave2: index
        // dispatch pointed 'b' at "private key", so bearer-only
        // large inputs skipped masking entirely).
        let (kws, pres): (&[&str], &[&str]) = match lower {
            b'a' => (&["api_key", "apikey", "api-key", "api key",
                       "access_token", "access token", "auth_token",
                       "auth token", "access_key", "access key",
                       "authorization"], &["AKIA", "AIza"]),
            b'b' => (&["bearer"], &[]),
            b'c' => (&["client_secret", "client secret"], &[]),
            b'd' => (&[], &["dop_v1_"]),
            b'e' => (&[], &["eyJ"]),
            b'g' => (&[], &["ghp_", "gho_", "ghu_", "github_pat_",
                            "glpat-"]),
            b'h' => (&[], &["hf_"]),
            b'n' => (&[], &["npm_"]),
            b'p' => (&["password", "passwd", "pwd", "passphrase",
                       "pass_phrase", "pass phrase", "private_key",
                       "private key"], &["pypi-"]),
            b's' => (&["secret", "secret_key", "secret key"],
                     &["sk-", "sk_live_", "sk-proj-"]),
            b't' => (&["token"], &[]),
            b'x' => (&[], &["xoxb-", "xoxp-"]),
            b'-' => (&[], &["-----BEGIN"]),
            b'r' => (&[], &["rk_live_"]),
            _ => (&[], &[]),
        };
        if !kws.is_empty() || !pres.is_empty() {
            let rest = &text[i..];
            for kw in kws {
                if rest.len() >= kw.len()
                    && rest.as_bytes()[..kw.len()]
                        .eq_ignore_ascii_case(kw.as_bytes())
                {
                    return true;
                }
            }
            for pre in pres {
                // case-insensitive except eyJ (JWT header shape)
                if *pre == "eyJ" {
                    if rest.starts_with(pre) { return true; }
                } else if rest.len() >= pre.len()
                    && rest.as_bytes()[..pre.len()]
                        .eq_ignore_ascii_case(pre.as_bytes()) {
                    return true;
                }
            }
        }
        // IBAN shape: 2 letters + 2 digits starting a long token
        if b.is_ascii_alphabetic()
            && i + 3 < bytes.len()
            && bytes[i + 1].is_ascii_alphabetic()
            && bytes[i + 2].is_ascii_digit()
            && bytes[i + 3].is_ascii_digit()
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            // alnum count across group separators too, so spaced/
            // dashed/slashed IBANs trigger like compact ones
            let mut alnum = 0usize;
            let mut j = i;
            while j < bytes.len() {
                if bytes[j].is_ascii_alphanumeric() {
                    alnum += 1;
                    if alnum >= 15 {
                        return true;
                    }
                    j += 1;
                } else if matches!(bytes[j], b' ' | b'\t' | b'-' | b'/' | b'\\')
                    && alnum >= 4 && alnum % 4 == 0
                    && bytes.get(j + 1)
                        .map(|c| c.is_ascii_alphanumeric()).unwrap_or(false)
                {
                    j += 1;
                } else {
                    break;
                }
            }
            if alnum >= 15 {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn mask_counted_fast(text: &str) -> (String, usize) {
    if text.len() > 256 * 1024 && !mask_could_match(text) {
        (text.to_string(), 0)
    } else {
        mask_secrets_counted(text)
    }
}

/// Deterministic evenly-spaced sample (head/middle/tail windows)
/// for bounded preservation measurement on large inputs.
fn sample_text(text: &str, budget_bytes: usize) -> String {
    if text.len() <= budget_bytes {
        return text.to_string();
    }
    let windows = 8usize;
    let win = budget_bytes / windows;
    let mut out = String::with_capacity(budget_bytes + windows * 2);
    for w in 0..windows {
        let mut start = text.len() * w / windows;
        while start > 0 && !text.is_char_boundary(start) {
            start -= 1;
        }
        let mut end = (start + win).min(text.len());
        while end < text.len() && !text.is_char_boundary(end) {
            end += 1;
        }
        out.push_str(&text[start..end]);
        out.push_str("\n\n");
    }
    out
}

/// Cap the omitted-sections report: at most 50 names (each
/// truncated), plus a summary entry with the true total. The
/// uncapped list was 832 KB of JSON on a many-section document.
fn cap_omitted_sections(omitted: Vec<String>) -> Vec<String> {
    // Omitted names are section headings emitted to JSON/report/
    // package footer: mask like every other title surface (B2-a),
    // even when optimize ran with mask=false on the body.
    const MAX_OMITTED: usize = 50;
    if omitted.len() <= MAX_OMITTED {
        return omitted.into_iter()
            .map(|t| truncate_chars(&mask_secrets(&t), 120)).collect();
    }
    let total = omitted.len();
    let mut capped: Vec<String> = omitted.into_iter().take(MAX_OMITTED)
        .map(|t| truncate_chars(&mask_secrets(&t), 120)).collect();
    capped.push(format!(
        "(+{} more omitted sections; {total} total, list capped)",
        total - MAX_OMITTED));
    capped
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}...", s.chars().take(max).collect::<String>())
    }
}

/// Extraction was degraded (partial ZIP loss, OCR truncation,
/// dropped glyphs, ...): preservation measured against the
/// EXTRACTED text says nothing about the original file, so every
/// retention percentage becomes unknown (None / NaN legacy field)
/// instead of a false 100% (B1-b).
pub fn invalidate_preservation(report: &mut PreservationReport, reason: &str) {
    report.overall_retention_pct = None;
    report.numeric_retention_pct = None;
    report.equation_retention_pct = None;
    report.table_retention_pct = None;
    report.code_retention_pct = None;
    report.negation_retention_pct = None;
    report.preserved_pct = f64::NAN;
    report.unknown.push(format!(
        "preservation vs original file unknown: {reason}"));
    report.method = format!(
        "{}; INVALIDATED vs original: {reason} — counts above cover \
         extracted text only", report.method);
}

impl OptimizeResult {
    /// Re-derive the typed verdict from current warnings plus
    /// structural facts (omitted sections / cancellation) that
    /// must be Incomplete even if warning wording changes.
    pub fn refresh_completeness(&mut self) {
        let mut c = Completeness::from_warnings(&self.warnings);
        if !self.omitted_sections.is_empty()
            && !self.warnings.iter().any(|w| w.contains("omitting/truncating")
                || w.contains("BUDGET")) {
            c.push(LossEvent::new("budget_omission",
                LossCategory::BudgetOmission,
                format!("{} section(s) omitted to fit the budget",
                        self.omitted_sections.len())));
        }
        if self.cancelled
            && !self.warnings.iter().any(|w| w.contains("cancelled")) {
            c.push(LossEvent::new("cancelled", LossCategory::Cancelled,
                "optimization cancelled; output is partial"));
        }
        self.completeness = c;
    }
}

pub fn optimize_bytes(name: &str, bytes: &[u8],
                      opts: &OptimizeOptions) -> Result<OptimizeResult, String> {
    check_input_cap(name, bytes.len())?;
    let kind = kind_of(name).ok_or_else(|| format!(
        "unsupported file type: {}", mask_secrets(name)))?;
    let (text, warnings) = extract_text_with_warnings(kind, name, bytes)?;
    let mut result = optimize_text(name, kind, &text, opts);
    // Notices that lose nothing (e.g. OCR text used) do not
    // invalidate preservation; typed incompleteness does, so a
    // partial extraction can never report preservation 100%.
    if !Completeness::from_warnings(&warnings).is_complete() {
        invalidate_preservation(&mut result.preservation,
            &format!("extraction was incomplete/degraded ({})",
                     warnings.join("; ")));
    }
    result.warnings.splice(0..0, warnings);
    dedupe_warnings(&mut result.warnings);
    result.refresh_completeness();
    Ok(result)
}

pub fn optimize_path(path: &std::path::Path,
                     opts: &OptimizeOptions) -> Result<OptimizeResult, String> {
    let bytes = read_capped(path)?;
    optimize_bytes(&path.to_string_lossy(), &bytes, opts)
}

pub fn optimize_text(name: &str, kind: &str, text: &str,
                     opts: &OptimizeOptions) -> OptimizeResult {
    // Residual R3: same cap as bytes/path (see convert_text).
    if text.len() > MAX_INPUT_BYTES {
        let warnings = vec![input_too_large_error(name, text.len())];
        let output = format!("[Foldmark INCOMPLETE: {}]\n", warnings[0]);
        let after = count_tokens(&output, opts.profile);
        let mut preservation = PreservationReport::default();
        invalidate_preservation(&mut preservation,
            "input over convert/optimize cap; nothing was optimized");
        return OptimizeResult {
            source_name: mask_secrets(name), kind: kind.to_string(),
            output, before: after.clone(), after, reduction_pct: 0.0,
            preservation, actions: vec!["refused: input_too_large".into()],
            omitted_sections: Vec::new(), masked_count: 0,
            completeness: Completeness::from_warnings(&warnings),
            warnings, cancelled: false, candidates: Vec::new(),
        };
    }
    let mut warnings = Vec::new();
    if let Some(w) = empty_input_warning(name, text) {
        warnings.push(w);
    }
    warnings.extend(mask_warnings(text));
    let mut actions: Vec<String> = Vec::new();
    let mut candidates: Vec<RepresentationCandidate> = Vec::new();
    let large = text.len() > LARGE_INPUT_BYTES;
    let (masked_text, masked_count) = if opts.mask {
        mask_counted_fast(text)
    } else {
        warnings.push("masking disabled by request".into());
        (text.to_string(), 0)
    };
    let before = count_tokens(&masked_text, opts.profile);
    let mut cancelled = false;
    // Large inputs: keep only a sample of the original for
    // preservation measurement and move (not clone) the masked
    // text into the pipeline, bounding peak copies.
    let masked_sample = if large {
        actions.push(format!(
            "large input ({} bytes): bounded pipeline — sampled              representation choice, streaming transforms, sampled              preservation measurement", text.len()));
        Some(sample_text(&masked_text, 256 * 1024))
    } else {
        None
    };
    let (mut work, masked_keep) = if large {
        (masked_text, None)
    } else {
        (masked_text.clone(), Some(masked_text))
    };

    if kind == "code" && !opts.allow_protected_changes {
        // Code is protected wholesale: repeated lines, duplicate
        // blocks and blank lines are semantics, not boilerplate.
        // (The old pipeline stripped repeated lines from code too.)
        actions.push("code preserved verbatim (protected; use allow_protected_changes to compact)".into());
    } else if kind == "table" {
        if large {
            // Choose the representation on a 128 KB sample, then
            // apply it streaming; generating every candidate at
            // full size (plus a preservation report per candidate)
            // was the 500k-row CSV blow-up.
            let sample_end = {
                let mut e = (128 * 1024).min(work.len());
                while e > 0 && work.as_bytes()[e - 1] != b'\n' {
                    e -= 1;
                }
                if e == 0 {
                    let mut e = work.len().min(128 * 1024);
                    while e > 0 && !work.is_char_boundary(e) { e -= 1; }
                    e
                } else { e }
            };
            let sample = work[..sample_end].to_string();
            let cands = representation_candidates(&sample, kind, opts.profile);
            let mut best_name = "original".to_string();
            let mut best_tokens = usize::MAX;
            for c in &cands {
                if c.alters_protected && !opts.allow_protected_changes {
                    continue;
                }
                if c.name == "markdown table" {
                    continue; // not streamed; never wins on size
                }
                let ok = match c.preservation_pct {
                    Some(pct) => pct >= 99.999,
                    None => !c.alters_protected,
                };
                if ok && c.tokens < best_tokens {
                    best_tokens = c.tokens;
                    best_name = c.name.clone();
                }
            }
            if best_name != "original" {
                actions.push(format!(
                    "representation: {best_name} (chosen on 128 KB sample, applied streaming; cells verified on sample)"));
                work = match best_name.as_str() {
                    "compact CSV" => compact_csv(&work),
                    "TSV" => table_as(&work, '\t'),
                    _ => work,
                };
            }
        } else {
            let masked_ref = masked_keep.as_deref().unwrap_or(&work);
            let (chosen, cands) = choose_representation(masked_ref, kind, opts);
            candidates = cands;
            if chosen.name != "original" {
                actions.push(format!(
                    "representation: {} ({} tokens, measured; cells verified)",
                    chosen.name, chosen.tokens));
            }
            work = chosen.text;
        }
    } else {
        // 1. Markdown tables inside prose -> compact CSV (quoted
        //    cells; only adopted when every cell survives).
        if kind != "code" && !large {
            let (converted, n) = markdown_tables_to_csv(&work);
            if n > 0 && retention_of_cells(&work, &converted) >= 1.0 {
                actions.push(format!("representation: {n} markdown table(s) -> compact CSV (cells verified)"));
                work = converted;
            } else if n > 0 {
                warnings.push("markdown table conversion would lose cells; kept original tables".into());
            }
        }
        // 1b. JSON array-of-objects -> schema + rows candidate.
        if kind == "data" && !large && !opts.low_memory && !opts.cancelled() {
            let (chosen, cands) = choose_representation(&work, kind, opts);
            candidates = cands;
            if chosen.name != "original" && chosen.tokens < count_tokens(&work, opts.profile).tokens {
                actions.push(format!(
                    "representation: {} ({} tokens, measured)", chosen.name, chosen.tokens));
                work = chosen.text;
            }
        }
        // 1c. Measured representation choices (kv blocks, bullets),
        //     never over protected lines unless explicitly allowed.
        if kind != "code" && !large && !opts.cancelled() {
            let (converted, notes) = representation_choices(
                &work, opts.profile, opts.allow_protected_changes);
            actions.extend(notes);
            work = converted;
        }
        // 1d. LaTeX -> Unicode only with explicit permission.
        if opts.allow_protected_changes && work.contains('\\') && !opts.cancelled() {
            let converted = latex_to_unicode(&work);
            let b = count_tokens(&work, opts.profile).tokens;
            let a = count_tokens(&converted, opts.profile).tokens;
            if a < b {
                actions.push(format!(
                    "representation: LaTeX -> Unicode ({b} -> {a} tokens; protected change allowed by flag)"));
                work = converted;
            }
        }
        // 2. Boilerplate: repeated short lines + page numbers, but
        //    never a line carrying protected content.
        if !opts.cancelled() {
            let (work2, removed_boiler) = strip_boilerplate(&work);
            if removed_boiler > 0 {
                actions.push(format!("removed {removed_boiler} boilerplate line(s) (repeated headers/footers/page numbers; protected lines kept)"));
            }
            work = work2;
        }
        // 3. Duplicate blocks: unprotected duplicates removed;
        //    protected duplicates kept verbatim unless allowed, in
        //    which case a reference replaces the copy.
        if !opts.cancelled() {
            let (work3, dupes, refs) = dedupe_blocks(&work, opts.allow_protected_changes);
            if dupes > 0 {
                actions.push(format!("removed {dupes} duplicate block(s)"));
            }
            if refs > 0 {
                actions.push(format!("replaced {refs} duplicate protected block(s) with references (allowed by flag)"));
            }
            work = work3;
        }
        // 4. Whitespace compaction, fence-aware: code blocks and
        //    protected lines are not reflowed.
        if !opts.cancelled() {
            let compacted = compact_whitespace(&work, kind != "code");
            if compacted.len() < work.len() {
                actions.push("whitespace compaction (blank lines, trailing space, hyphen joins; code fences untouched)".into());
            }
            work = compacted;
        }
    }
    if opts.cancelled() {
        cancelled = true;
        warnings.push("optimization cancelled; output is the last completed stage".into());
    }

    // 5. Budget enforcement (explicit user instruction): section-aware
    //    selection, protected-dense sections first, omitted named.
    let mut omitted_sections: Vec<String> = Vec::new();
    if let Some(budget) = opts.budget {
        let count = count_tokens(&work, opts.profile);
        if count.upper_bound > budget && !cancelled {
            // Select, measure, and if unit-token accounting
            // underestimated the final count (generic profile's
            // exact-BPE worst case), re-select at a scaled budget
            // rather than hard-trimming the tail — tail trimming
            // destroyed the protected-first distribution.
            let mut select_budget = budget;
            let (selected, omitted) = loop {
                let (sel, om) = select_to_budget(&work, select_budget, opts.profile);
                let ub = count_tokens(&sel, opts.profile).upper_bound;
                if ub <= budget || select_budget <= 8 {
                    break (sel, om);
                }
                let scaled = (select_budget as f64
                    * budget as f64 / ub as f64 * 0.98) as usize;
                if scaled >= select_budget {
                    break (sel, om);
                }
                select_budget = scaled.max(1);
            };
            let omitted_total = omitted.len();
            omitted_sections = cap_omitted_sections(omitted);
            actions.push(format!(
                "budget selection: protected content first, then highest-density material, within {budget} tokens; {omitted_total} section(s) affected (named in report, list capped)"));
            work = selected;
        }
        // Hard bound, verified on the FINAL text: section selection
        // estimates the omitted-sections footer, and long/token-dense
        // titles blew it (budget 2000 -> upper 2009 exact / 2061
        // generic, exit 4 with the package still emitted). Trim
        // until the measured upper bound actually fits; the CLI
        // exit-4 path then means only "budget below the estimator's
        // minimum bound" or a cancelled run.
        if !cancelled && count_tokens(&work, opts.profile).upper_bound > budget {
            work = hard_trim_to_budget(&work, budget, opts.profile);
            actions.push(format!(
                "hard trim: output trimmed until measured upper bound fits {budget} tokens"));
            if omitted_sections.is_empty() {
                omitted_sections.push("(hard-trimmed tail)".to_string());
            }
        }
    }

    let after = count_tokens(&work, opts.profile);
    if let Some(budget) = opts.budget {
        // Budget enforcement must never be silent: the old path
        // returned rc0 with warnings=[] while dropping most of
        // the document (and, below ~200, while exceeding the
        // budget itself).
        if after.upper_bound > budget {
            warnings.push(format!(
                "BUDGET EXCEEDED: output upper bound {} tokens exceeds                  budget {budget}{}; raise the budget to at least {}",
                after.upper_bound,
                if cancelled { " (run was cancelled)" } else { "" },
                after.upper_bound));
        } else if !omitted_sections.is_empty() && budget >= before.tokens {
            warnings.push(format!(
                "budget {budget} equals/exceeds the measured estimate                  ({} tokens) but not its safety upper bound ({} tokens,                  estimator margin); material was omitted to keep the                  upper bound within budget — use an exact-tokenizer                  profile or raise the budget to at least {} to keep                  everything",
                before.tokens, before.upper_bound, before.upper_bound));
            warnings.push(format!(
                "budget {budget} enforced by omitting/truncating \
                 material ({} omitted-section entries in report; \
                 output upper bound {} tokens); preservation is \
                 measured in the report — raise the budget to at least \
                 {} to keep everything", omitted_sections.len(),
                 after.upper_bound, before.upper_bound));
        } else if !omitted_sections.is_empty() {
            warnings.push(format!(
                "budget {budget} enforced by omitting/truncating                  material ({} omitted-section entries in report;                  output upper bound {} tokens); preservation is                  measured in the report — raise the budget to at least                  {} to keep everything", omitted_sections.len(),
                after.upper_bound, before.upper_bound));
        }
        if budget < 200 {
            warnings.push(format!(
                "budget {budget} is below 200 tokens: output is a                  minimal protected-content selection (upper bound                  {} tokens), not a complete document",
                after.upper_bound));
        }
    }
    let preservation = match (&masked_keep, &masked_sample) {
        (Some(full), _) => preservation_report_profile(full, &work, opts.profile),
        (None, Some(sample)) => {
            let after_sample = sample_text(&work, 256 * 1024);
            let mut report = preservation_report_profile(
                sample, &after_sample, opts.profile);
            report.original_tokens = before.tokens;
            report.optimized_tokens = after.tokens;
            report.reduction_pct = if before.tokens > 0 {
                (before.tokens as f64 - after.tokens as f64)
                    / before.tokens as f64 * 100.0
            } else { 0.0 };
            report.method = format!(
                "SAMPLED preservation (large input): {} — measured on                  deterministic 8-window samples (<=256 KB) of the                  original and output at matching fractions; token                  totals are full-document counts", report.method);
            report
        }
        _ => preservation_report_profile(&work, &work, opts.profile),
    };
    if let Some(pct) = preservation.overall_retention_pct {
        if pct < 99.0 && opts.budget.is_none() && !opts.allow_protected_changes {
            warnings.push(format!(
                "preservation {pct:.1}% without a budget — damaged: {}",
                preservation.damaged_sections.join("; ")));
        }
    }
    let mut result = OptimizeResult {
        // B2-a: source_name is emitted to CLI JSON / MCP; a secret in
        // the filename must not leak there even though the body is masked.
        source_name: mask_secrets(name),
        kind: kind.to_string(),
        reduction_pct: if before.tokens > 0 {
            (before.tokens as f64 - after.tokens as f64) / before.tokens as f64 * 100.0
        } else {
            0.0
        },
        output: work,
        before,
        after,
        preservation,
        actions,
        omitted_sections,
        masked_count,
        completeness: Completeness::Complete, // refreshed below
        warnings,
        cancelled,
        candidates,
    };
    result.refresh_completeness();
    result
}

fn retention_of_cells(before: &str, after: &str) -> f64 {
    let b = extract_table_cells(before);
    if b.is_empty() {
        return 1.0;
    }
    // cells may now live in CSV rows: check each cell text survives
    let mut pool: HashMap<String, usize> = HashMap::new();
    for line in after.lines() {
        for cell in split_csv_line(line, ',') {
            *pool.entry(cell.trim().to_string()).or_insert(0) += 1;
        }
        for cell in line.trim().trim_matches('|').split('|') {
            *pool.entry(cell.trim().to_string()).or_insert(0) += 1;
        }
    }
    let kept = b.iter().filter(|c| {
        match pool.get_mut(*c) {
            Some(n) if *n > 0 => { *n -= 1; true }
            _ => false,
        }
    }).count();
    kept as f64 / b.len() as f64
}

// ---------- intelligent compression: representation candidates ----------

#[derive(Clone, Debug)]
pub struct RepresentationCandidate {
    pub name: String,
    pub text: String,
    pub tokens: usize,
    /// Overall preservation vs the original (None = unknown).
    pub preservation_pct: Option<f64>,
    /// 0..1 structural fidelity heuristic (headings/rows/fences kept).
    pub structure_score: f64,
    /// True when adopting it alters protected content.
    pub alters_protected: bool,
    pub chosen: bool,
}

fn structure_score(before: &str, after: &str) -> f64 {
    let count = |t: &str, pred: &dyn Fn(&str) -> bool| {
        t.lines().filter(|l| pred(l.trim())).count()
    };
    let feats: Vec<(usize, usize)> = vec![
        (count(before, &|l| l.starts_with('#')), count(after, &|l| l.starts_with('#'))),
        (count(before, &|l| l.starts_with("```")), count(after, &|l| l.starts_with("```"))),
        (count(before, &|l| l.starts_with('|')), count(after, &|l| l.starts_with('|') || l.contains(','))),
        (count(before, &|l| !l.is_empty()), count(after, &|l| !l.is_empty())),
    ];
    let mut total = 0.0;
    let mut n = 0.0;
    for (b, a) in feats {
        if b > 0 {
            total += (a as f64 / b as f64).min(1.0);
            n += 1.0;
        }
    }
    if n == 0.0 { 1.0 } else { total / n }
}

/// Generate representation candidates for a document and score each
/// by measured tokens, preservation and structure. Candidates:
/// original, table as CSV / TSV / Markdown, JSON schema+rows,
/// LaTeX->Unicode, repeated-section dedupe with references.
pub fn representation_candidates(text: &str, kind: &str,
                                 profile: ModelProfile) -> Vec<RepresentationCandidate> {
    if text.len() > LARGE_INPUT_BYTES {
        // Bounded: do not materialise full-size candidates or a
        // preservation report per candidate. Callers that need a
        // representation choice on large input sample first (see
        // optimize_text's table path).
        return vec![RepresentationCandidate {
            name: "original".into(),
            tokens: count_tokens(text, profile).tokens,
            preservation_pct: None,
            structure_score: 1.0,
            alters_protected: false,
            chosen: true,
            text: String::new(),
        }];
    }
    let mut raw: Vec<(String, String, bool)> = vec![
        ("original".into(), text.to_string(), false),
    ];
    if kind == "table" {
        raw.push(("compact CSV".into(), compact_csv(text), false));
        raw.push(("TSV".into(), table_as(text, '\t'), false));
        raw.push(("markdown table".into(), csv_to_markdown_table(text), false));
    }
    if kind == "data" {
        if let Some(schema_rows) = json_schema_rows(text) {
            raw.push(("JSON schema+rows".into(), schema_rows, false));
        }
    }
    if text.contains('\\') && (text.contains('$') || text.contains("\\frac")
        || text.contains("\\alpha") || text.contains("\\int")) {
        raw.push(("LaTeX as Unicode".into(), latex_to_unicode(text), true));
    }
    let (deduped, _, refs) = dedupe_blocks(text, true);
    if refs > 0 {
        raw.push(("duplicate sections as references".into(), deduped, true));
    }
    let (md_csv, n_tables) = markdown_tables_to_csv(text);
    if n_tables > 0 && kind != "table" {
        raw.push(("markdown tables as CSV".into(), md_csv, false));
    }
    // dedupe identical candidate texts, keep first (least invasive)
    let mut seen: HashSet<String> = HashSet::new();
    raw.retain(|(_, t, _)| seen.insert(t.clone()));
    raw.into_iter().map(|(name, cand_text, alters)| {
        let tokens = count_tokens(&cand_text, profile).tokens;
        let report = preservation_report_profile(text, &cand_text, profile);
        RepresentationCandidate {
            name,
            tokens,
            preservation_pct: report.overall_retention_pct,
            structure_score: structure_score(text, &cand_text),
            alters_protected: alters,
            chosen: false,
            text: cand_text,
        }
    }).collect()
}

/// Pick the smallest candidate meeting the preservation floor
/// (default 100% of detected protected content) without altering
/// protected content unless allowed. Falls back to the original —
/// never to a lossy candidate — when nothing qualifies.
pub fn choose_representation(text: &str, kind: &str,
                             opts: &OptimizeOptions) -> (RepresentationCandidate, Vec<RepresentationCandidate>) {
    let mut cands = representation_candidates(text, kind, opts.profile);
    let floor = 100.0f64;
    let mut best: Option<usize> = None;
    for (i, c) in cands.iter().enumerate() {
        if c.alters_protected && !opts.allow_protected_changes {
            continue;
        }
        // unknown preservation (nothing detected) is acceptable only
        // for non-altering candidates; known loss below floor is not
        let ok = match c.preservation_pct {
            Some(p) => p >= floor - 0.001,
            None => !c.alters_protected,
        };
        if !ok || c.structure_score < 0.5 {
            continue;
        }
        if best.map(|b| c.tokens < cands[b].tokens).unwrap_or(true) {
            best = Some(i);
        }
    }
    let idx = best.unwrap_or(0);
    cands[idx].chosen = true;
    (cands[idx].clone(), cands)
}


fn table_as(text: &str, delim: char) -> String {
    let mut out = String::with_capacity(text.len() + 1);
    for l in text.lines().filter(|l| !l.trim().is_empty()) {
        let src = if l.contains('\t') { '\t' } else { ',' };
        for (i, c) in split_csv_line(l, src).into_iter().enumerate() {
            if i > 0 {
                out.push(delim);
            }
            let c = c.trim();
            if delim == ',' {
                out.push_str(&csv_cell(c));
            } else {
                out.push_str(&c.replace('\t', " "));
            }
        }
        out.push('\n');
    }
    if out.is_empty() {
        out.push('\n');
    }
    out
}

/// JSON array of flat objects -> "schema: k1,k2\nrows as CSV".
/// Returns None for anything else (nested values are JSON-encoded
/// into their cell so nothing is dropped).
fn json_schema_rows(text: &str) -> Option<String> {
    let value = crate::json::parse(text.trim()).ok()?;
    let arr = value.as_arr()?;
    if arr.len() < 3 {
        return None;
    }
    let mut keys: Vec<String> = Vec::new();
    for item in arr {
        let crate::json::Value::Obj(map) = item else { return None };
        for k in map.keys() {
            if !keys.contains(k) {
                keys.push(k.clone());
            }
        }
    }
    if keys.is_empty() || keys.len() > 64 {
        return None;
    }
    let mut out = format!("schema: {}\n", keys.join(","));
    for item in arr {
        let crate::json::Value::Obj(map) = item else { return None };
        let cells: Vec<String> = keys.iter().map(|k| {
            let cell = match map.get(k) {
                None | Some(crate::json::Value::Null) => String::new(),
                Some(crate::json::Value::Str(s)) => s.clone(),
                Some(crate::json::Value::Bool(b)) => b.to_string(),
                Some(crate::json::Value::Num(n)) => {
                    if n.fract() == 0.0 && n.abs() < 9.0e15 {
                        format!("{}", *n as i64)
                    } else {
                        format!("{n}")
                    }
                }
                Some(other) => other.to_string_compact(),
            };
            csv_cell(&cell)
        }).collect();
        out.push_str(&cells.join(","));
        out.push('\n');
    }
    Some(out)
}

fn representation_choices(text: &str, profile: ModelProfile,
                          allow_protected: bool) -> (String, Vec<String>) {
    let mut notes = Vec::new();
    let mut work = text.to_string();

    // key: value blocks (>=4 consecutive, same-ish keys) -> CSV rows
    {
        let lines: Vec<&str> = work.lines().collect();
        let mut out: Vec<String> = Vec::new();
        let mut i = 0usize;
        let mut converted = 0usize;
        while i < lines.len() {
            let mut j = i;
            let mut pairs: Vec<(String, String)> = Vec::new();
            while j < lines.len() {
                let t = lines[j].trim();
                match t.split_once(':') {
                    Some((k, v)) if !k.is_empty() && k.chars().count() <= 32
                        && k.split_whitespace().count() <= 3
                        && !v.trim().is_empty()
                        && !t.starts_with("http")
                        && (allow_protected || !line_is_protected(t)) => {
                        if v.trim().is_empty() { break; }
                        pairs.push((k.trim().to_string(), v.trim().to_string()));
                        j += 1;
                    }
                    _ => break,
                }
            }
            if pairs.len() >= 4 {
                let original = lines[i..j].join("\n");
                let mut csv = String::from("key,value\n");
                for (k, v) in &pairs {
                    csv.push_str(&format!("{},{}\n", csv_cell(k), csv_cell(v)));
                }
                let before = count_tokens(&original, profile).tokens;
                let after = count_tokens(csv.trim_end(), profile).tokens;
                if after < before {
                    out.push("```csv".into());
                    out.push(csv.trim_end().to_string());
                    out.push("```".into());
                    converted += 1;
                    notes.push(format!(
                        "representation: key=value block -> CSV rows ({before} -> {after} tokens, measured)"));
                    i = j;
                    continue;
                }
            }
            out.push(lines[i].to_string());
            i += 1;
        }
        if converted > 0 { work = out.join("\n") + "\n"; }
    }

    // short bullet lists (>=5 items, each <=60 chars) -> one
    // semicolon line, only when measured cheaper
    {
        let lines: Vec<&str> = work.lines().collect();
        let mut out: Vec<String> = Vec::new();
        let mut i = 0usize;
        while i < lines.len() {
            let mut j = i;
            let mut items: Vec<String> = Vec::new();
            while j < lines.len() {
                let t = lines[j].trim();
                if (t.starts_with("- ") || t.starts_with("* "))
                    && t.chars().count() <= 62
                    && (allow_protected || !line_is_protected(t)) {
                    items.push(t[2..].trim().to_string());
                    j += 1;
                } else { break; }
            }
            if items.len() >= 5 {
                let original = lines[i..j].join("\n");
                let joined = items.join("; ");
                let before = count_tokens(&original, profile).tokens;
                let after = count_tokens(&joined, profile).tokens;
                if after < before {
                    out.push(joined);
                    notes.push(format!(
                        "representation: {}-item bullet list -> semicolon line ({before} -> {after} tokens, measured)",
                        items.len()));
                    i = j;
                    continue;
                }
            }
            out.push(lines[i].to_string());
            i += 1;
        }
        work = out.join("\n") + "\n";
    }
    (work, notes)
}


fn compact_csv(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 1);
    for l in text.lines().filter(|l| !l.trim().is_empty()) {
        let delim = if l.contains('\t') { '\t' } else { ',' };
        for (i, c) in split_csv_line(l, delim).into_iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&csv_cell(c.trim()));
        }
        out.push('\n');
    }
    if out.is_empty() {
        out.push('\n');
    }
    out
}


fn markdown_tables_to_csv(text: &str) -> (String, usize) {
    // Streaming with one-line lookahead; table rows are buffered
    // only until we know the table has >= 3 rows.
    let mut out = String::with_capacity(text.len());
    let mut converted = 0usize;
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let is_table = line.trim_start().starts_with('|')
            && lines.peek().map(|n| n.contains("---")).unwrap_or(false);
        if is_table {
            let mut rows: Vec<String> = Vec::new();
            let mut raw: Vec<&str> = vec![line];
            let mut cur = line;
            loop {
                if !cur.contains("---") {
                    let cells: Vec<String> = cur.trim().trim_matches('|')
                        .split('|').map(|c| csv_cell(c.trim())).collect();
                    rows.push(cells.join(","));
                }
                match lines.peek() {
                    Some(n) if n.trim_start().starts_with('|') => {
                        cur = lines.next().unwrap();
                        raw.push(cur);
                    }
                    _ => break,
                }
            }
            if rows.len() >= 3 {
                out.push_str("```csv\n");
                for row in rows {
                    out.push_str(&row);
                    out.push('\n');
                }
                out.push_str("```\n");
                converted += 1;
                continue;
            }
            for r in raw {
                out.push_str(r);
                out.push('\n');
            }
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    (out, converted)
}


fn strip_boilerplate(text: &str) -> (String, usize) {
    // Hash-keyed line counts (FNV-1a + length), capped map: the
    // old HashMap<String, _> cloned every short line of the
    // document. A hash collision could in principle merge two
    // distinct lines' counts; with 64-bit hashes at document
    // scale that probability is negligible, and protected lines
    // are never removed regardless.
    fn line_key(t: &str) -> (u64, usize) {
        let mut h: u64 = 0xcbf29ce484222325;
        for b in t.bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        (h, t.len())
    }
    let mut counts: HashMap<(u64, usize), usize> = HashMap::new();
    let mut page_number_lines = 0usize;
    for line in text.lines() {
        let t = line.trim();
        if !t.is_empty() && t.len() <= 4
            && t.chars().all(|c| c.is_ascii_digit())
        {
            page_number_lines += 1;
        }
        if !t.is_empty() && t.chars().count() <= 80
            && counts.len() < 200_000
        {
            *counts.entry(line_key(t)).or_insert(0) += 1;
        }
    }
    // Page numbers are only furniture when there are several of
    // them (a lone standalone number is data until proven otherwise).
    let mut removed = 0usize;
    let mut seen: HashSet<(u64, usize)> = HashSet::new();
    let mut out = String::with_capacity(text.len());
    let mut in_fence = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("```") {
            in_fence = !in_fence;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if in_fence {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        let is_page_number = page_number_lines >= 3
            && !t.is_empty()
            && t.chars().all(|c| c.is_ascii_digit())
            && t.len() <= 4;
        // A repeated line carrying protected content (a repeated
        // "must not ..." rule, a repeated equation) is content.
        let key = line_key(t);
        let repeated = counts.get(&key).copied().unwrap_or(0) >= 4
            && !t.starts_with('#')
            && t.chars().any(|c| c.is_alphabetic())
            && !line_is_protected(t);
        if is_page_number {
            removed += 1;
            continue;
        }
        if repeated {
            if seen.contains(&key) {
                removed += 1;
                continue;
            }
            seen.insert(key);
        }
        out.push_str(line);
        out.push('\n');
    }
    // preserve the old no-trailing-newline shape
    if !text.ends_with('\n') && out.ends_with('\n') {
        out.pop();
    }
    (out, removed)
}


fn dedupe_blocks(text: &str, allow_protected: bool) -> (String, usize, usize) {
    // Hash of the whitespace-normalised block, computed streaming:
    // the old key materialised the normalised block (a 10 MB
    // single-line document became a second 10 MB key string, and
    // split_whitespace collected 2M word slices).
    fn block_key(block: &str) -> (u64, usize) {
        let mut h: u64 = 0xcbf29ce484222325;
        let mut norm_len = 0usize;
        let mut in_ws = true;
        for c in block.chars() {
            if c.is_whitespace() {
                if !in_ws {
                    h ^= b' ' as u64;
                    h = h.wrapping_mul(0x100000001b3);
                    norm_len += 1;
                    in_ws = true;
                }
            } else {
                let mut buf = [0u8; 4];
                for b in c.encode_utf8(&mut buf).bytes() {
                    h ^= b as u64;
                    h = h.wrapping_mul(0x100000001b3);
                }
                norm_len += 1;
                in_ws = false;
            }
        }
        (h, norm_len)
    }
    let mut seen: HashMap<(u64, usize), usize> = HashMap::new();
    let mut removed = 0usize;
    let mut refs = 0usize;
    let mut out = String::with_capacity(text.len());
    let mut first_block = true;
    for (idx, block) in text.split("\n\n").enumerate() {
        let key = block_key(block);
        let mut emit: Option<String> = None;
        let mut skip = false;
        if key.1 >= 40 {
            if let Some(&first) = seen.get(&key) {
                if contains_protected(block) && !allow_protected {
                    // protected duplicate: keep verbatim
                } else if contains_protected(block) {
                    let title = block.lines().next().unwrap_or("").trim()
                        .chars().take(60).collect::<String>();
                    emit = Some(format!(
                        "[duplicate of block {} above: {} — identical protected content, see first occurrence]",
                        first + 1, title));
                    refs += 1;
                } else {
                    removed += 1;
                    skip = true;
                }
            } else {
                seen.insert(key, idx);
            }
        }
        if skip {
            // removed blocks still occupied a separator slot in
            // the old join; keep output shape equivalent
            if !first_block {
                out.push_str("\n\n");
            }
            first_block = false;
            continue;
        }
        if !first_block {
            out.push_str("\n\n");
        }
        first_block = false;
        match emit {
            Some(e) => out.push_str(&e),
            None => out.push_str(block),
        }
    }
    (out, removed, refs)
}


fn compact_whitespace(text: &str, prose: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank_run = 0usize;
    let mut in_fence = false;
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            out.push_str(line.trim_end());
            out.push('\n');
            blank_run = 0;
            continue;
        }
        if in_fence {
            // code block: verbatim, including blank lines and
            // trailing spaces (they can be string content)
            out.push_str(line);
            out.push('\n');
            continue;
        }
        let line = line.trim_end();
        if line.is_empty() {
            blank_run += 1;
            if blank_run <= 1 {
                out.push('\n');
            }
            continue;
        }
        blank_run = 0;
        // hyphenated line-break join: "informa-\ntion" -> "information"
        // (never on a protected line: "well-\nknown" in a rule or an
        // equation split across lines must not be rewritten)
        if prose && line.ends_with('-') && lines.peek().is_some()
            && !line_is_protected(line)
        {
            let next = lines.peek().unwrap().trim_start();
            if next.chars().next().map(|c| c.is_lowercase()).unwrap_or(false)
                && line.chars().rev().nth(1)
                    .map(|c| c.is_alphabetic()).unwrap_or(false)
            {
                out.push_str(&line[..line.len() - 1]);
                continue;
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Last-resort hard trim: shrink `text` until its measured
/// upper-bound token count fits `budget`. The omitted-sections
/// footer is preserved when it fits in half the budget (omitted
/// names also live in `omitted_sections`); otherwise it is replaced
/// by a short truncation note. Body is cut at a paragraph/sentence/
/// line boundary near the scaled target, re-measured each round —
/// never estimated once and hoped. Returns "" for budget 0; a
/// budget below the estimator's minimum upper bound (generic: 4)
/// cannot be met by any output and the CLI reports exit 4.
fn hard_trim_to_budget(text: &str, budget: usize, profile: ModelProfile) -> String {
    hard_trim_inner(text, budget, profile, true)
}

fn hard_trim_inner(text: &str, budget: usize, profile: ModelProfile,
                   note: bool) -> String {
    if budget == 0 { return String::new(); }
    if count_tokens(text, profile).upper_bound <= budget {
        return text.to_string();
    }
    // split off an existing Foldmark footer so trimming the body
    // does not eat the omitted-sections disclosure first
    let (mut body, mut footer) = match text.find("[Foldmark optimize:") {
        Some(pos) => (text[..pos].trim_end().to_string(),
                      format!("\n{}\n", text[pos..].trim())),
        None => (text.trim_end().to_string(),
                 if note {
                     "\n[Foldmark optimize: truncated to fit budget]\n".to_string()
                 } else { String::new() }),
    };
    if budget < 24
        || count_tokens(&footer, profile).upper_bound > budget / 2 {
        footer = if budget < 24 || !note {
            String::new()
        } else {
            "\n[Foldmark optimize: truncated to fit budget]\n".to_string()
        };
    }
    for _ in 0..64 {
        let candidate = format!("{body}{footer}");
        if count_tokens(&candidate, profile).upper_bound <= budget {
            return candidate;
        }
        if body.is_empty() { break; }
        let footer_upper = count_tokens(&footer, profile).upper_bound;
        let body_upper = count_tokens(&body, profile).upper_bound.max(1);
        let allowed = budget.saturating_sub(footer_upper).max(1);
        let ratio = allowed as f64 / body_upper as f64;
        let mut cut = ((body.len() as f64 * ratio * 0.97) as usize)
            .min(body.len().saturating_sub(1));
        // char boundary
        while cut > 0 && !body.is_char_boundary(cut) { cut -= 1; }
        // prefer a clean boundary in the last fifth of the kept part
        let mut window_start = cut * 4 / 5;
        // cut is char-aligned but cut*4/5 need not be: slicing
        // there panicked on Urdu/emoji/CJK at small budgets.
        while window_start > 0 && !body.is_char_boundary(window_start) {
            window_start -= 1;
        }
        let window = &body[window_start..cut];
        if let Some(rel) = window.rfind("\n\n")
            .or_else(|| window.rfind(". "))
            .or_else(|| window.rfind('\n')) {
            cut = window_start + rel + 1;
        }
        body.truncate(cut);
        body = body.trim_end().to_string();
    }
    // Degenerate budgets: shrink the whole candidate until it fits
    // (or is empty, whose upper bound is the estimator minimum).
    let mut candidate = format!("{body}{footer}");
    while !candidate.is_empty()
        && count_tokens(&candidate, profile).upper_bound > budget {
        let mut cut = candidate.len() * 9 / 10;
        if cut == candidate.len() { cut = candidate.len() - 1; }
        while cut > 0 && !candidate.is_char_boundary(cut) { cut -= 1; }
        candidate.truncate(cut);
    }
    candidate
}

/// Omitted-sections footer, name-capped: full names only when they
/// fit in a third of the budget (they always live, capped, in the
/// report's omitted_sections); a 40-title footer must not eat the
/// content. `total` is the true omitted count even when `names`
/// is the capped list.
fn omitted_footer(names: &[String], total: usize, budget: usize,
                  profile: ModelProfile, truncated: bool) -> String {
    let full = if truncated {
        format!("\n[Foldmark optimize: truncated to fit budget; {total} section(s) omitted: {}]\n",
                names.join("; "))
    } else {
        format!("[Foldmark optimize: {total} section(s) omitted to fit budget: {}]\n",
                names.join("; "))
    };
    if total == names.len()
        && count_tokens(&full, profile).upper_bound <= (budget / 3).max(24)
    {
        full
    } else if truncated {
        format!("\n[Foldmark optimize: truncated to fit budget; {total} section(s) omitted, names in report]\n")
    } else {
        format!("[Foldmark optimize: {total} section(s) omitted to fit budget, names in report]\n")
    }
}

fn contains_negation_word(slice: &str) -> bool {
    // Length+first-byte dispatch; the naive 14-way comparison per
    // word dominated budget selection on prose-heavy documents.
    slice.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .any(|w| {
            let first = w.as_bytes().first()
                .map(|b| b.to_ascii_lowercase()).unwrap_or(0);
            let candidates: &[&str] = match (w.len(), first) {
                (3, b'n') => &["not"],
                (4, b'n') => &["none"],
                (4, b'f') => &["fail"],
                (5, b'n') => &["never"],
                (5, b'f') => &["fails"],
                (6, b'e') => &["except"],
                (6, b'u') => &["unless"],
                (6, b'c') => &["cannot"],
                (7, b'w') => &["without"],
                (7, b'i') => &["invalid", "illegal"],
                (7, b'n') => &["neither"],
                (9, b'f') => &["forbidden"],
                (10, b'p') => &["prohibited"],
                _ => return false,
            };
            candidates.iter().any(|n| w.eq_ignore_ascii_case(n))
        })
}

fn unit_tokens(text: &str, profile: ModelProfile) -> usize {
    if profile.is_exact() {
        count_tokens(text, profile).upper_bound.max(1)
    } else {
        let est = estimate_profile_fast(text, profile) as f64;
        // Generic's final count is the exact-BPE worst case, which
        // can exceed the fast estimate on code/math; pad unit
        // accounting so selection rarely needs rescaling.
        let pad = if profile == ModelProfile::Generic { 1.02 } else { 1.0 };
        (est * (1.0 + profile.margin()) * pad).ceil() as usize
    }
    .max(1)
}

/// Budget selection at sub-section granularity, protected content
/// first. The old whole-section selection dropped entire sections
/// to fit, so at a 200-token budget equation/code retention was
/// ~33-50% and even a generous budget lost ~6% of numbers in
/// omitted sections while keeping prose elsewhere. Now:
/// 1. split into units (headings are context; fence blocks, table
///    rows with their header, equation/negation/numeric lines and
///    protected sentences are protected units; prose paragraphs
///    split into sentences);
/// 2. select protected units first by protected-items-per-token,
///    so if the budget can hold all protected content it does,
///    whatever prose must go;
/// 3. fill remaining budget with prose by information density;
/// 4. emit in original order with section headings and table
///    headers re-attached to the units that need them.
/// Token accounting is per unit (linear), never trial-rendering
/// the growing output (the old sentence loop was quadratic).
fn select_to_budget(text: &str, budget: usize,
                    profile: ModelProfile) -> (String, Vec<String>) {
    #[derive(Clone, Copy, PartialEq)]
    enum Kind { Prose, Protected, TableRow, CodeLine }
    struct Unit {
        start: usize,
        end: usize,
        section: usize,
        kind: Kind,
        items: usize,
        tokens: usize,
        density: f64,
        header: Option<(usize, usize)>, // table header+separator range
    }
    fn protected_items(slice: &str, kind: Kind) -> usize {
        match kind {
            Kind::TableRow => {
                // cells + numeric claims, approximated by digit
                // groups and cell count (exact extraction per row
                // of a 500k-row table is the blow-up being fixed)
                let cells = slice.matches('|').count().saturating_sub(1).max(1);
                let mut groups = 0usize;
                let mut in_digits = false;
                for b in slice.bytes() {
                    if b.is_ascii_digit() {
                        if !in_digits { groups += 1; in_digits = true; }
                    } else if b != b'.' {
                        in_digits = false;
                    }
                }
                cells + groups
            }
            Kind::CodeLine => 2,
            _ => {
                // Cheap gates first: most prose units have no
                // digit/math/code at all, and running four
                // extractors per unit dominated large-input
                // budget selection.
                let has_digit = slice.bytes().any(|b| b.is_ascii_digit());
                let numeric = if has_digit {
                    extract_numeric_claims(slice).len()
                } else { 0 };
                let equations = if slice.contains(['=', '$'])
                    || slice.chars().any(|c| !c.is_ascii()
                        && MATH_SYMBOLS.contains(c))
                {
                    extract_equations(slice).len() * 2
                } else { 0 };
                let code = if slice.contains('`') {
                    extract_code_spans(slice).len() * 2
                } else { 0 };
                let negations = if contains_negation_word(slice) {
                    extract_negations(slice).len() * 2
                } else { 0 };
                numeric + equations + code + negations
            }
        }
    }
    fn prose_density(slice: &str, tokens: usize) -> f64 {
        let mut uniq: HashSet<u64> = HashSet::new();
        for word in slice.split_whitespace().take(256) {
            let mut h: u64 = 0xcbf29ce484222325;
            for b in word.bytes() {
                h ^= b.to_ascii_lowercase() as u64;
                h = h.wrapping_mul(0x100000001b3);
            }
            uniq.insert(h);
        }
        uniq.len() as f64 / tokens.max(1) as f64
    }

    let mut sections: Vec<String> = vec!["(preamble)".to_string()];
    let mut headings: Vec<Option<(usize, usize)>> = vec![None];
    let mut units: Vec<Unit> = Vec::new();

    let line_count = text.matches('\n').count() + 1;
    if line_count > 80_000 {
        // Grouped mode for huge line counts (500k-row CSV/table):
        // blocks of lines are the units, so unit count stays
        // bounded. A table header found near the top is
        // re-attached to selected blocks that lack it.
        let group = line_count.div_ceil(60_000);
        let mut table_header: Option<(usize, usize)> = None;
        {
            let mut off = 0usize;
            let mut prev: Option<(usize, usize, &str)> = None;
            for (i, line) in text.split_inclusive('\n').enumerate() {
                if i > 200 { break; }
                let t = line.trim();
                if t.starts_with('|') && t.contains("---") {
                    if let Some((ps, _, _)) = prev {
                        table_header = Some((ps, off + line.len()));
                    }
                    break;
                }
                prev = Some((off, off + line.len(), line));
                off += line.len();
            }
        }
        let mut block_start = 0usize;
        let mut block_lines = 0usize;
        let mut off = 0usize;
        let push_block = |units: &mut Vec<Unit>, sections: &mut Vec<String>,
                              headings: &mut Vec<Option<(usize, usize)>>,
                              start: usize, end: usize| {
            if text[start..end].trim().is_empty() {
                return;
            }
            let section = sections.len();
            sections.push(format!("lines block {}", section));
            headings.push(None);
            let slice = &text[start..end];
            let items = protected_items(slice, Kind::TableRow);
            let tokens = unit_tokens(slice, profile);
            units.push(Unit {
                start, end, section,
                kind: if items > 0 { Kind::Protected } else { Kind::Prose },
                items, tokens,
                density: prose_density(slice, tokens),
                header: table_header,
            });
        };
        for line in text.split_inclusive('\n') {
            off += line.len();
            block_lines += 1;
            if block_lines >= group {
                push_block(&mut units, &mut sections, &mut headings,
                           block_start, off);
                block_start = off;
                block_lines = 0;
            }
        }
        if block_start < text.len() {
            push_block(&mut units, &mut sections, &mut headings,
                       block_start, text.len());
        }
    } else {
        // Detailed unit parse.
        let mut para: Option<(usize, usize)> = None;
        let mut table_header: Option<(usize, usize)> = None;
        let mut fence: Option<(usize, Vec<(usize, usize)>)> = None;
        let lines: Vec<(usize, &str)> = {
            let mut v = Vec::new();
            let mut off = 0usize;
            for line in text.split_inclusive('\n') {
                v.push((off, line));
                off += line.len();
            }
            v
        };
        macro_rules! flush_para {
            () => {
                if let Some((ps, pe)) = para.take() {
                    let slice = &text[ps..pe];
                    if slice.trim().is_empty() {
                        // nothing
                    } else if pe - ps > 400 {
                        // sentence units
                        let mut sstart = ps;
                        let mut idx = ps;
                        let bytes = text.as_bytes();
                        while idx < pe {
                            if bytes[idx] == b'.'
                                && idx + 1 < pe && bytes[idx + 1] == b' '
                            {
                                let send = idx + 1;
                                push_unit(&mut units, text, sstart, send,
                                          sections.len() - 1, profile);
                                sstart = send + 1;
                                idx = send + 1;
                            } else {
                                idx += 1;
                            }
                        }
                        if sstart < pe {
                            push_unit(&mut units, text, sstart, pe,
                                      sections.len() - 1, profile);
                        }
                    } else {
                        push_unit(&mut units, text, ps, pe,
                                  sections.len() - 1, profile);
                    }
                }
            };
        }
        fn push_unit(units: &mut Vec<Unit>, text: &str, start: usize,
                     end: usize, section: usize, profile: ModelProfile) {
            let slice = &text[start..end];
            if slice.trim().is_empty() {
                return;
            }
            let items = protected_items(slice, Kind::Prose);
            let tokens = unit_tokens(slice, profile);
            units.push(Unit {
                start, end, section,
                kind: if items > 0 { Kind::Protected } else { Kind::Prose },
                items, tokens,
                density: prose_density(slice, tokens),
                header: None,
            });
        }
        let mut i = 0usize;
        while i < lines.len() {
            let (off, line) = lines[i];
            let end = off + line.len();
            let t = line.trim();
            if let Some((fstart, mut flines)) = fence.take() {
                if t.starts_with("```") {
                    if end - fstart <= 2400 {
                        let slice = &text[fstart..end];
                        let tokens = unit_tokens(slice, profile);
                        units.push(Unit {
                            start: fstart, end,
                            section: sections.len() - 1,
                            kind: Kind::Protected,
                            items: protected_items(slice, Kind::Prose).max(2),
                            tokens, density: 1.0, header: None,
                        });
                    } else {
                        for (ls, le) in flines.drain(..) {
                            if text[ls..le].trim().is_empty() {
                                continue;
                            }
                            let tokens = unit_tokens(&text[ls..le], profile) + 4;
                            units.push(Unit {
                                start: ls, end: le,
                                section: sections.len() - 1,
                                kind: Kind::CodeLine, items: 2,
                                tokens, density: 1.0, header: None,
                            });
                        }
                    }
                } else {
                    flines.push((off, end));
                    fence = Some((fstart, flines));
                }
                i += 1;
                continue;
            }
            if t.starts_with("```") {
                flush_para!();
                fence = Some((off, Vec::new()));
                table_header = None;
                i += 1;
                continue;
            }
            if t.starts_with('#') && t.len() > 1 {
                flush_para!();
                sections.push(t.trim_start_matches('#').trim().to_string());
                headings.push(Some((off, end)));
                table_header = None;
                i += 1;
                continue;
            }
            // table header + separator
            if t.starts_with('|')
                && i + 1 < lines.len()
                && lines[i + 1].1.trim().starts_with('|')
                && lines[i + 1].1.contains("---")
            {
                flush_para!();
                table_header = Some((off, lines[i + 1].0 + lines[i + 1].1.len()));
                i += 2;
                continue;
            }
            if t.starts_with('|') && table_header.is_some() {
                flush_para!();
                let tokens = unit_tokens(line, profile);
                units.push(Unit {
                    start: off, end, section: sections.len() - 1,
                    kind: Kind::TableRow,
                    items: protected_items(line, Kind::TableRow),
                    tokens, density: 1.0, header: table_header,
                });
                i += 1;
                continue;
            }
            if t.is_empty() {
                flush_para!();
                i += 1;
                continue;
            }
            table_header = None;
            let cheap_protected = t.bytes().any(|b| b.is_ascii_digit())
                && (t.contains(',') || t.contains('='));
            if cheap_protected || line_is_protected(t) {
                flush_para!();
                let tokens = unit_tokens(line, profile);
                units.push(Unit {
                    start: off, end, section: sections.len() - 1,
                    kind: Kind::Protected,
                    items: protected_items(line, Kind::Prose).max(1),
                    tokens, density: 1.0, header: None,
                });
                i += 1;
                continue;
            }
            match para {
                None => para = Some((off, end)),
                Some((ps, _)) => {
                    para = Some((ps, end));
                    if end - ps > 1200 {
                        flush_para!();
                    }
                }
            }
            i += 1;
        }
        flush_para!();
        if let Some((fstart, flines)) = fence.take() {
            // unterminated fence: treat collected lines as code
            if flines.is_empty() {
                push_unit(&mut units, text, fstart, text.len(),
                          sections.len() - 1, profile);
            } else {
                for (ls, le) in flines {
                    if text[ls..le].trim().is_empty() {
                        continue;
                    }
                    let tokens = unit_tokens(&text[ls..le], profile) + 4;
                    units.push(Unit {
                        start: ls, end: le, section: sections.len() - 1,
                        kind: Kind::CodeLine, items: 2, tokens,
                        density: 1.0, header: None,
                    });
                }
            }
        }
    }

    if units.is_empty() {
        return (String::new(), vec!["(empty document)".to_string()]);
    }

    // Footer reserve sized from section titles (the footer lists
    // them when they fit in a third of the budget); under-reserving
    // caused a rescale that dropped protected units.
    let title_chars: usize = sections.iter().map(|t| t.len() + 2).sum();
    let footer_reserve = if budget >= 60 {
        (24 + title_chars / 6).min(120).min(budget / 4)
            .max(28.min(budget / 4))
    } else if budget >= 24 { 14 } else { 0 };
    let effective = budget.saturating_sub(footer_reserve)
        .saturating_sub(budget / 50);
    let heading_cost: Vec<usize> = headings.iter().map(|h| match h {
        Some((a, b)) => unit_tokens(&text[*a..*b], profile),
        None => 0,
    }).collect();

    let mut selected = vec![false; units.len()];
    let mut section_paid = vec![false; sections.len()];
    let mut header_paid: HashSet<(usize, usize)> = HashSet::new();
    let mut used = 0usize;
    let try_select = |idx: usize, selected: &mut Vec<bool>,
                          section_paid: &mut Vec<bool>,
                          header_paid: &mut HashSet<(usize, usize)>,
                          used: &mut usize| -> bool {
        let u = &units[idx];
        let mut cost = u.tokens;
        if !section_paid[u.section] {
            cost += heading_cost[u.section];
        }
        if let Some(h) = u.header {
            if !header_paid.contains(&h)
                && !(u.start >= h.0 && u.start < h.1)
            {
                cost += unit_tokens(&text[h.0..h.1], profile);
            }
        }
        if *used + cost <= effective {
            *used += cost;
            selected[idx] = true;
            section_paid[u.section] = true;
            if let Some(h) = u.header {
                header_paid.insert(h);
            }
            true
        } else {
            false
        }
    };

    // Phase 1: protected units, most protected items per token
    // first, round-robin across categories (equation / code /
    // table / negation / numeric) so a tight budget does not
    // starve one category entirely (old whole-section selection:
    // equation 33%, code 50% at budget 200 on the report fixture).
    let category = |u: &Unit| -> usize {
        let slice = &text[u.start..u.end];
        match u.kind {
            Kind::CodeLine => 1,
            Kind::TableRow => 2,
            _ if slice.trim_start().starts_with("```") => 1,
            _ if slice.contains('$') || slice.contains('=') => 0,
            _ if contains_negation_word(slice) => 3,
            _ => 4,
        }
    };
    let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); 5];
    for (i, u) in units.iter().enumerate() {
        if u.kind != Kind::Prose {
            buckets[category(u)].push(i);
        }
    }
    for bucket in buckets.iter_mut() {
        bucket.sort_by(|&a, &b| {
            let da = units[a].items as f64 / units[a].tokens.max(1) as f64;
            let db = units[b].items as f64 / units[b].tokens.max(1) as f64;
            db.total_cmp(&da)
                .then(units[a].tokens.cmp(&units[b].tokens))
                .then(a.cmp(&b))
        });
    }
    // Round-robin only matters when protected content does not
    // all fit; when it fits, order is irrelevant. Each round
    // takes the best remaining unit of each category.
    let mut cursor = vec![0usize; 5];
    loop {
        let mut progressed = false;
        for cat in 0..5 {
            while cursor[cat] < buckets[cat].len() {
                let idx = buckets[cat][cursor[cat]];
                cursor[cat] += 1;
                if try_select(idx, &mut selected, &mut section_paid,
                              &mut header_paid, &mut used) {
                    progressed = true;
                    break;
                }
                // does not fit now; a smaller unit later in this
                // bucket might, so keep scanning this category
                progressed = true;
            }
        }
        if !progressed
            || cursor.iter().zip(buckets.iter())
                .all(|(c, b)| *c >= b.len())
        {
            break;
        }
    }
    // Phase 2: prose by density.
    let mut prose_idx: Vec<usize> = units.iter().enumerate()
        .filter(|(_, u)| u.kind == Kind::Prose)
        .map(|(i, _)| i).collect();
    prose_idx.sort_by(|&a, &b| {
        units[b].density.total_cmp(&units[a].density).then(a.cmp(&b))
    });
    for idx in prose_idx {
        try_select(idx, &mut selected, &mut section_paid,
                   &mut header_paid, &mut used);
    }

    let omitted_titles: Vec<String> = {
        let mut affected = vec![false; sections.len()];
        for (i, u) in units.iter().enumerate() {
            if !selected[i] {
                affected[u.section] = true;
            }
        }
        sections.iter().enumerate()
            .filter(|(i, _)| affected[*i])
            .map(|(_, t)| t.clone()).collect()
    };

    if !selected.iter().any(|s| *s) {
        // Nothing fits whole: truncate the densest protected unit
        // (or first unit) to the allowance, measured.
        let best = units.iter().enumerate()
            .max_by(|(_, a), (_, b)| {
                let da = (a.items + 1) as f64 / a.tokens.max(1) as f64;
                let db = (b.items + 1) as f64 / b.tokens.max(1) as f64;
                da.total_cmp(&db)
            }).map(|(i, _)| i).unwrap_or(0);
        let footer = omitted_footer(
            &cap_omitted_sections(omitted_titles.clone()),
            omitted_titles.len(), budget, profile, true);
        let allowance = budget.saturating_sub(
            count_tokens(&footer, profile).upper_bound);
        let mut out = if allowance > 0 {
            hard_trim_inner(&text[units[best].start..units[best].end],
                            allowance, profile, false)
        } else {
            String::new()
        };
        if budget >= 24 {
            out.push_str(&footer);
        }
        return (out, omitted_titles);
    }

    // Emit in original order, re-attaching headings/table headers.
    let mut out = String::new();
    let mut emitted_heading = vec![false; sections.len()];
    let mut in_code_run = false;
    let mut prev_table_header: Option<(usize, usize)> = None;
    for (i, u) in units.iter().enumerate() {
        if !selected[i] {
            prev_table_header = None;
            continue;
        }
        if u.kind != Kind::CodeLine && in_code_run {
            out.push_str("```\n\n");
            in_code_run = false;
        }
        if !emitted_heading[u.section] {
            if let Some((a, b)) = headings[u.section] {
                out.push_str(text[a..b].trim_end());
                out.push_str("\n\n");
            }
            emitted_heading[u.section] = true;
        }
        if let Some(h) = u.header {
            let unit_has_header = u.start >= h.0 && u.start < h.1;
            if !unit_has_header && prev_table_header != Some(h) {
                out.push_str(text[h.0..h.1].trim_end());
                out.push('\n');
            }
            prev_table_header = Some(h);
        } else {
            prev_table_header = None;
        }
        if u.kind == Kind::CodeLine && !in_code_run {
            out.push_str("```\n");
            in_code_run = true;
        }
        out.push_str(text[u.start..u.end].trim_end());
        out.push('\n');
        if u.kind == Kind::Prose {
            out.push('\n');
        }
    }
    if in_code_run {
        out.push_str("```\n");
    }
    if !omitted_titles.is_empty() && budget >= 24 {
        out.push('\n');
        out.push_str(&omitted_footer(
            &cap_omitted_sections(omitted_titles.clone()),
            omitted_titles.len(), budget, profile, false));
    }
    (out, omitted_titles)
}

// ---------- preservation measurement ----------

/// Numeric values only (legacy helper; sign/unit-aware claims are in
/// `crate::protect::extract_numeric_claims`). Delegates to the
/// protected-content scanner, which fixed the old extractor's
/// out-of-bounds panic on a trailing thousands number ("1,234" at
/// end of input) and its blindness to signs/units/percents.
pub fn extract_numbers(text: &str) -> Vec<String> {
    extract_numeric_claims(text)
}

pub fn extract_entities(text: &str) -> Vec<String> {
    // Individual capitalised words (names, places, headings). The
    // before/after comparison uses the same extractor, so sentence-
    // initial capitals bias both sides equally.
    text.split(|c: char| !(c.is_alphanumeric() || c == '-'))
        .filter(|w| {
            w.len() >= 3
                && w.chars().next().map(|c| c.is_uppercase()).unwrap_or(false)
                && w.chars().any(|c| c.is_lowercase())
        })
        .map(|w| w.to_string())
        .collect()
}

pub fn count_math_symbols(text: &str) -> usize {
    text.chars().filter(|c| MATH_SYMBOLS.contains(*c)).count()
}

/// Multiset retention: how many of `before` items survive in `after`,
/// counting duplicates. (The old report used unique sets, so deleting
/// 99 copies of an equation still scored 100%.)
fn multiset_retained(before: &[String], after: &[String]) -> usize {
    let mut pool: HashMap<&str, usize> = HashMap::new();
    for a in after {
        *pool.entry(a.as_str()).or_insert(0) += 1;
    }
    let mut kept = 0usize;
    for b in before {
        if let Some(n) = pool.get_mut(b.as_str()) {
            if *n > 0 {
                *n -= 1;
                kept += 1;
            }
        }
    }
    kept
}

fn pct(kept: usize, total: usize) -> Option<f64> {
    if total == 0 {
        None
    } else {
        Some(kept as f64 / total as f64 * 100.0)
    }
}

/// Standalone page-number lines (furniture only when there are >= 3).
fn page_furniture_claims(text: &str) -> Vec<String> {
    let nums: Vec<String> = text.lines()
        .map(|l| l.trim())
        .filter(|t| !t.is_empty() && t.len() <= 4
            && t.chars().all(|c| c.is_ascii_digit()))
        .map(|t| t.to_string())
        .collect();
    if nums.len() >= 3 { nums } else { Vec::new() }
}

pub fn preservation_report(before: &str, after: &str) -> PreservationReport {
    preservation_report_profile(before, after, ModelProfile::Generic)
}

pub fn preservation_report_profile(before: &str, after: &str,
                                   profile: ModelProfile) -> PreservationReport {
    let original_tokens = count_tokens(before, profile).tokens;
    let optimized_tokens = count_tokens(after, profile).tokens;

    // Numbers: sign/unit-aware claims, multiset. Page furniture is
    // excluded from the denominator only when disclosed here.
    let furniture = page_furniture_claims(before);
    let mut numbers_before = extract_numeric_claims(before);
    let mut excluded = 0usize;
    if !furniture.is_empty() {
        // Exclude every disclosed furniture occurrence from the
        // denominator (matching against `after` first would let an
        // unrelated "1" elsewhere in the document mask page-number
        // removal, or vice versa).
        let mut furniture_pool: HashMap<&str, usize> = HashMap::new();
        for f in &furniture {
            *furniture_pool.entry(f.as_str()).or_insert(0) += 1;
        }
        numbers_before.retain(|claim| {
            match furniture_pool.get_mut(claim.as_str()) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    excluded += 1;
                    false
                }
                _ => true,
            }
        });
    }
    let numbers_after_claims = extract_numeric_claims(after);
    let numbers_kept = multiset_retained(&numbers_before, &numbers_after_claims);

    let entities_before = extract_entities(before);
    let entities_after = extract_entities(after);
    // entities: unique names (a name mentioned once still counts as
    // retained; repetition is not information for names)
    let uniq_before: Vec<String> = entities_before.iter().cloned()
        .collect::<HashSet<_>>().into_iter().collect();
    let entities_kept = multiset_retained(&uniq_before, &entities_after);

    let math_counts = |t: &str| -> HashMap<char, usize> {
        let mut m: HashMap<char, usize> = HashMap::new();
        for c in t.chars() {
            if !c.is_ascii() && MATH_SYMBOLS.contains(c) {
                *m.entry(c).or_insert(0) += 1;
            }
        }
        m
    };
    let math_before_map = math_counts(before);
    let math_after_map = math_counts(after);
    let math_before_total: usize = math_before_map.values().sum();
    let math_kept: usize = math_before_map.iter()
        .map(|(c, n)| (*n).min(math_after_map.get(c).copied().unwrap_or(0)))
        .sum();
    let math_before = math_before_total;

    let equations_before = extract_equations(before);
    let equations_after = extract_equations(after);
    let equations_kept = multiset_retained(&equations_before, &equations_after);

    let cells_before = extract_table_cells(before);
    // cells may have moved into CSV rows: pool from both forms
    // (only when the original had table cells — pooling every CSV
    // cell of a 500k-row output was pure waste otherwise)
    let mut cells_after = extract_table_cells(after);
    for line in if cells_before.is_empty() {
        Vec::new()
    } else {
        after.lines().collect::<Vec<_>>()
    } {
        if line.contains(',') && !line.trim_start().starts_with('|') {
            for cell in split_csv_line(line, ',') {
                let cell = cell.trim().to_string();
                if !cell.is_empty() {
                    cells_after.push(cell);
                }
            }
        }
    }
    let cells_kept = multiset_retained(&cells_before, &cells_after);

    let code_before = extract_code_spans(before);
    let code_after = extract_code_spans(after);
    let code_kept = multiset_retained(&code_before, &code_after);

    let neg_before = extract_negations(before);
    let neg_after = extract_negations(after);
    let neg_kept = multiset_retained(&neg_before, &neg_after);

    let categories: [(&str, usize, usize); 7] = [
        ("numbers/units", numbers_kept, numbers_before.len()),
        ("entities", entities_kept, uniq_before.len()),
        ("math symbols", math_kept, math_before),
        ("equations", equations_kept, equations_before.len()),
        ("table cells", cells_kept, cells_before.len()),
        ("code spans", code_kept, code_before.len()),
        ("negations/exceptions", neg_kept, neg_before.len()),
    ];
    let total: usize = categories.iter().map(|c| c.2).sum();
    let retained: usize = categories.iter().map(|c| c.1).sum();
    let overall = pct(retained, total);
    let unknown: Vec<String> = categories.iter()
        .filter(|c| c.2 == 0)
        .map(|c| format!("{}: none detected in original, retention unknown", c.0))
        .collect();

    PreservationReport {
        numbers_before: numbers_before.len(),
        numbers_after: numbers_kept,
        entities_before: uniq_before.len(),
        entities_after: entities_kept,
        math_symbols_before: math_before,
        math_symbols_after: math_kept,
        preserved_pct: overall.unwrap_or(100.0),
        original_tokens,
        optimized_tokens,
        reduction_pct: if original_tokens > 0 {
            (original_tokens as f64 - optimized_tokens as f64)
                / original_tokens as f64 * 100.0
        } else {
            0.0
        },
        token_profile: profile.id().to_string(),
        numeric_retention_pct: pct(numbers_kept, numbers_before.len()),
        equation_retention_pct: pct(equations_kept, equations_before.len()),
        table_retention_pct: pct(cells_kept, cells_before.len()),
        code_retention_pct: pct(code_kept, code_before.len()),
        negation_retention_pct: pct(neg_kept, neg_before.len()),
        overall_retention_pct: overall,
        equations_before: equations_before.len(),
        equations_after: equations_kept,
        table_cells_before: cells_before.len(),
        table_cells_after: cells_kept,
        protected_spans_before: count_protected_spans(before),
        damaged_sections: damaged_sections(before, after),
        unknown,
        excluded_page_furniture: excluded,
        method: "multiset retention of sign/unit-aware numeric claims, \
                 normalised equations, table cells (markdown or CSV), \
                 exact code spans, negation/exception sentences, unique \
                 entities and math-symbol counts; None = category not \
                 detected (unknown, not 100%); page-number furniture \
                 excluded only when counted in excluded_page_furniture"
            .to_string(),
    }
}

/// Sections of `before` whose protected items are missing from
/// `after`, named by heading with the missing items summarised.
fn damaged_sections(before: &str, after: &str) -> Vec<String> {
    // global pools of what survived
    let after_numbers = extract_numeric_claims(after);
    let after_eqs = extract_equations(after);
    let after_negs = extract_negations(after);
    let after_cells = extract_table_cells(after);
    let mut sections: Vec<(String, String)> = Vec::new();
    let mut title = "(preamble)".to_string();
    let mut body = String::new();
    for line in before.lines() {
        let t = line.trim();
        if t.starts_with('#') && !body.trim().is_empty() {
            sections.push((title.clone(), std::mem::take(&mut body)));
            title = t.trim_start_matches('#').trim().to_string();
        } else if t.starts_with('#') {
            title = t.trim_start_matches('#').trim().to_string();
        }
        body.push_str(line);
        body.push('\n');
    }
    sections.push((title, body));
    if sections.len() <= 1 {
        // fall back to paragraphs
        sections = before.split("\n\n").enumerate()
            .map(|(i, p)| (format!("paragraph {}", i + 1), p.to_string()))
            .collect();
    }
    let furniture: HashSet<String> = page_furniture_claims(before).into_iter().collect();
    let mut damaged = Vec::new();
    // Bounded scan: naming damaged sections must not re-scan an
    // unbounded document section by section.
    for (title, body) in sections.into_iter().take(5000) {
        let mut missing: Vec<String> = Vec::new();
        let nums: Vec<String> = extract_numeric_claims(&body).into_iter()
            .filter(|n| !furniture.contains(n)).collect();
        let kept = multiset_retained(&nums, &after_numbers);
        if kept < nums.len() {
            missing.push(format!("{} numeric claim(s)", nums.len() - kept));
        }
        let eqs = extract_equations(&body);
        let kept = multiset_retained(&eqs, &after_eqs);
        if kept < eqs.len() {
            let example = eqs.iter()
                .find(|e| !after_eqs.contains(e))
                .map(|e| e.chars().take(48).collect::<String>())
                .unwrap_or_default();
            missing.push(format!("{} equation(s) e.g. {example}", eqs.len() - kept));
        }
        let negs = extract_negations(&body);
        let kept = multiset_retained(&negs, &after_negs);
        if kept < negs.len() {
            missing.push(format!("{} negation/exception statement(s)", negs.len() - kept));
        }
        let cells = extract_table_cells(&body);
        if !cells.is_empty() {
            // cells may now be CSV; a cell present anywhere counts
            let kept = cells.iter().filter(|c| {
                after_cells.contains(c) || after.contains(c.as_str())
            }).count();
            if kept < cells.len() {
                missing.push(format!("{} table cell(s)", cells.len() - kept));
            }
        }
        if !missing.is_empty() {
            damaged.push(format!("{}: missing {}", mask_secrets(&title), missing.join(", ")));
            if damaged.len() >= 20 {
                break;
            }
        }
    }
    damaged
}

#[cfg(test)]
mod tests {
    use super::*;

    const MATH_DOC: &str = "# MT1003 Calculus\n\n\
        The integral ∫₀^∞ e^(−x²) dx = √π/2 appears in probability. \
        For f(x) = x³, the derivative f′(x) = 3x² and ∫ x² dx = x³/3 + C. \
        The fraction (a+b)/(c−d) and matrix A = [[1, 2], [3, 4]] with det(A) = −2. \
        Greek letters α, β, γ, θ and Δx → 0 as ε → 0. \
        Lahore campus recorded 1,234 students scoring 87.5 percent in 2026.\n\n\
        | Topic | Marks | Weight |\n| --- | --- | --- |\n\
        | Integrals | 25 | 0.25 |\n| Derivatives | 20 | 0.20 |\n| Matrices | 15 | 0.15 |\n";

    #[test]
    fn optimize_non_ascii_small_budget_never_panics() {
        // Extreme BUD05: Urdu / emoji-ZWJ / CJK at budget 100
        // aborted rc=134 (char-boundary slice in hard trim).
        for (name, unit) in [
            ("urdu", "امتحان پیر کو ہے اور فیس کی آخری تاریخ پندرہ جنوری ہے۔ خوراک ۵۰۰ ملی گرام۔ "),
            ("emoji", "family 👨‍👩‍👧‍👦 dose 500 mg and flags 🇵🇰🇵🇰 study notes here. "),
            ("cjk", "患者は500ミリグラムを服用します。これは試験のメモです。"),
        ] {
            let doc = unit.repeat(80);
            for budget in [0usize, 1, 10, 50, 100, 101, 200] {
                let r = optimize_text("notes.md", "markdown", &doc,
                    &OptimizeOptions { budget: Some(budget),
                                       ..Default::default() });
                assert!(r.after.upper_bound <= budget.max(4),
                    "{name} budget {budget}: upper {} output {:?}",
                    r.after.upper_bound, r.output);
                if budget > 0 && budget < 200 {
                    assert!(!r.completeness.is_complete(),
                        "{name} budget {budget} must be Incomplete");
                }
            }
        }
        // Typed completeness: clean convert Complete, sanitised
        // convert Incomplete without any magic substring.
        let clean = convert_bytes("n.md", b"# T\n\nReal content here.\n",
            ModelProfile::Generic, true).unwrap();
        assert!(clean.completeness.is_complete(), "{:?}", clean.warnings);
        let dirty = convert_bytes("n.md",
            "# T\n\nReal \u{FFFD} content here follows.\n".as_bytes(),
            ModelProfile::Generic, true).unwrap();
        assert!(!dirty.completeness.is_complete());
    }

    #[test]
    fn convert_preserves_math_and_tables() {
        let r = convert_text("mt1003.md", "markdown", MATH_DOC,
                             ModelProfile::GptO200k, true);
        for needle in ["∫₀^∞", "√π/2", "x³/3", "[[1, 2], [3, 4]]", "α", "Δx",
                       "| Integrals | 25 |"] {
            assert!(r.markdown.contains(needle), "lost {needle}");
        }
        assert!(r.tokens.exact && r.tokens.tokens > 0);
        let csv = convert_text("b.csv", "table", "month,amount\nJanuary,45000\n",
                               ModelProfile::Generic, true);
        assert!(csv.markdown.contains("| month | amount |"));
        assert!(csv.markdown.contains("| January | 45000 |"));
    }

    #[test]
    fn empty_input_is_loud_never_silent_success() {
        // Validation 10.4 `fail-empty` regression: convert on an
        // empty .md exited 0 with empty output and no warning.
        for bytes in [&b""[..], b"  \n\n\t\n"] {
            let r = convert_bytes("empty.md", bytes, ModelProfile::Generic, true)
                .expect("empty markdown converts faithfully to empty output");
            assert!(r.markdown.trim().is_empty(), "{:?}", r.markdown);
            assert!(r.warnings.iter().any(|w| w.contains("no extractable text")),
                "empty convert must warn, got {:?}", r.warnings);
            let o = optimize_bytes("empty.md", bytes, &OptimizeOptions::default())
                .expect("empty markdown optimizes to empty output");
            assert!(o.output.trim().is_empty(), "{:?}", o.output);
            assert!(o.warnings.iter().any(|w| w.contains("no extractable text")),
                "empty optimize must warn, got {:?}", o.warnings);
        }
        // Non-empty input must not gain the warning.
        let r = convert_bytes("note.md", b"# Title\n\nReal content here.\n",
                              ModelProfile::Generic, true).unwrap();
        assert!(!r.warnings.iter().any(|w| w.contains("no extractable text")),
            "{:?}", r.warnings);
    }

    #[test]
    fn optimize_lossless_preservation_and_reduction() {
        let mut doc = String::from(MATH_DOC);
        // boilerplate + duplicate protected paragraph + blank bloat
        for page in 1..=6 {
            doc.push_str(&format!("\n\nFoldmark University — Confidential\n{page}\n\n\n\n"));
            doc.push_str("The integral ∫₀^∞ e^(−x²) dx = √π/2 appears in probability. \
                          For f(x) = x³, the derivative f′(x) = 3x² and ∫ x² dx = x³/3 + C.\n");
        }
        let r = optimize_text("mt1003.md", "markdown", &doc,
                              &OptimizeOptions { profile: ModelProfile::GptO200k,
                                                 ..Default::default() });
        assert!(r.after.tokens < r.before.tokens, "must shrink: {} -> {}",
            r.before.tokens, r.after.tokens);
        // Each needle checked on its own. (The old assertion was
        // `contains(needle) || contains("1,234")`, which passed for
        // every needle as long as "1,234" survived — a faulty test
        // that could not catch loss of equations or entities.)
        for needle in ["∫₀^∞", "√π/2", "87.5", "Lahore", "0.25"] {
            assert!(r.output.contains(needle), "lost {needle} in:\n{}", r.output);
        }
        assert!(r.output.contains("1,234") || r.output.contains("1234"),
            "lost student count in:\n{}", r.output);
        // Protected duplicates are kept verbatim by default: the
        // integral paragraph occurs in MATH_DOC plus 6 repeats.
        assert_eq!(r.output.matches("appears in probability").count(), 7,
            "protected duplicates must not be deduped without the flag:\n{}", r.output);
        assert_eq!(r.preservation.numeric_retention_pct, Some(100.0),
            "report {:?}", r.preservation);
        assert_eq!(r.preservation.equation_retention_pct, Some(100.0),
            "report {:?}", r.preservation);
        assert_eq!(r.preservation.table_retention_pct, Some(100.0),
            "report {:?}", r.preservation);
        assert!(r.preservation.excluded_page_furniture >= 6,
            "page furniture exclusion must be disclosed: {:?}", r.preservation);
        assert!(r.preservation.unknown.iter().any(|u| u.contains("negation")),
            "absent category must be unknown, not 100%: {:?}", r.preservation.unknown);
        assert!(!r.actions.is_empty());
        // With explicit permission, duplicates become references and
        // the document shrinks much more; loss is then measured.
        let r2 = optimize_text("mt1003.md", "markdown", &doc,
                              &OptimizeOptions { profile: ModelProfile::GptO200k,
                                                 allow_protected_changes: true,
                                                 ..Default::default() });
        assert!(r2.after.tokens < r.after.tokens,
            "allowed dedupe must shrink more: {} vs {}", r2.after.tokens, r.after.tokens);
        assert!(r2.output.contains("duplicate of block"), "{}", r2.output);
        assert!(r2.preservation.equation_retention_pct.unwrap() < 100.0,
            "deduped equations must show as loss: {:?}", r2.preservation);
    }

    #[test]
    fn preservation_multiset_sign_and_unknown() {
        // deleting copies counts; sign loss counts; absent = unknown
        let before = "x = 1 and x = 1 and x = 1. Temp -2.5 kg at 87.5%.";
        let after = "x = 1. Temp 2.5 kg at 87.5.";
        let r = preservation_report(before, after);
        assert!(r.equation_retention_pct.unwrap() < 100.0, "{r:?}");
        assert!(r.numeric_retention_pct.unwrap() < 100.0, "{r:?}");
        assert_eq!(r.table_retention_pct, None);
        assert!(r.unknown.iter().any(|u| u.contains("table")), "{:?}", r.unknown);
        assert!(!r.damaged_sections.is_empty(), "{r:?}");
        // nothing detected at all -> overall unknown, not 100%
        let r2 = preservation_report("hello world", "hello");
        assert_eq!(r2.overall_retention_pct, None);
    }

    #[test]
    fn optimize_code_and_csv_cells_protected() {
        let code = "fn a() {\n    return null;\n}\nfn b() {\n    return null;\n}\nfn c() {\n    return null;\n}\nfn d() {\n    return null;\n}\n";
        let r = optimize_text("x.rs", "code", code, &OptimizeOptions::default());
        assert_eq!(r.output.matches("return null;").count(), 4,
            "repeated code lines are semantics:\n{}", r.output);
        // quoted CSV cell containing a comma must not shift columns
        let csv = "name,note\n\"Ali, A.\",\"score 87.5, pass\"\nSara,ok\n";
        let r = optimize_text("x.csv", "table", csv, &OptimizeOptions::default());
        assert!(r.output.contains("Ali, A."), "cell lost: {}", r.output);
        assert_eq!(r.preservation.numeric_retention_pct, Some(100.0), "{:?}", r.preservation);
        assert!(!r.candidates.is_empty() && r.candidates.iter().any(|c| c.chosen));
    }

    #[test]
    fn optimize_json_schema_rows_and_negation_kept() {
        let mut json = String::from("[");
        for i in 0..20 {
            if i > 0 { json.push(','); }
            json.push_str(&format!(
                "{{\"name\":\"student{i}\",\"marks\":{},\"passed\":true}}", 50 + i));
        }
        json.push(']');
        let r = optimize_text("x.json", "data", &json, &OptimizeOptions::default());
        assert!(r.output.contains("schema: marks,name,passed") || r.output.contains("schema:"),
            "{}", r.output);
        assert!(r.after.tokens < r.before.tokens);
        assert_eq!(r.preservation.numeric_retention_pct, Some(100.0), "{:?}", r.preservation);
        // repeated negation rule is never boilerplate-stripped
        let doc = "Rules.\n\nStudents must not cheat in exams.\n\nFiller text here.\n\nStudents must not cheat in exams.\n\nMore filler.\n\nStudents must not cheat in exams.\n\nEven more.\n\nStudents must not cheat in exams.\n";
        let r = optimize_text("rules.md", "markdown", doc, &OptimizeOptions::default());
        assert_eq!(r.output.matches("must not cheat").count(), 4, "{}", r.output);
        assert_eq!(r.preservation.negation_retention_pct, Some(100.0), "{:?}", r.preservation);
    }

    #[test]
    fn optimize_cancel_and_low_memory() {
        let cancel = Arc::new(AtomicBool::new(true));
        let r = optimize_text("x.md", "markdown", MATH_DOC,
            &OptimizeOptions { cancel: Some(cancel), low_memory: true,
                               ..Default::default() });
        assert!(r.cancelled);
        assert!(r.output.contains("∫₀^∞"));
    }

    #[test]
    fn optimize_budget_names_omitted_sections() {
        let mut doc = String::new();
        for i in 0..10 {
            doc.push_str(&format!(
                "## Section {i} Topic{i}\n{} The value is {} and Lahore recorded {} students in 2026.\n\n",
                "Detailed explanation with unique material about calculus integrals derivatives matrices. ".repeat(6),
                100 + i, 1000 + i));
        }
        let r = optimize_text("big.md", "markdown", &doc,
                              &OptimizeOptions { profile: ModelProfile::GptCl100k,
                                                 budget: Some(400),
                                                 ..Default::default() });
        assert!(r.after.upper_bound <= 400,
            "upper bound {} > budget", r.after.upper_bound);
        assert!(!r.omitted_sections.is_empty());
        assert!(r.output.contains("omitted to fit budget"));
        assert!(r.preservation.preserved_pct < 100.0,
            "budget loss must be measured, got {:.1}", r.preservation.preserved_pct);
        assert!(r.preservation.numbers_before > r.preservation.numbers_after);
    }

    #[test]
    fn bud02_exact_fit_margin_wins_with_raise_budget_hint() {
        // BUD02 signed by Abdullah 2026-12-19: margin upper bound
        // wins over exact-fit; loss loud + numeric raise hint.
        let mut doc = String::from("# Title\n");
        for i in 0..60 {
            doc.push_str(&format!("word{i} dose {i} mg alpha beta gamma. "));
        }
        doc.push('\n');
        let t = count_tokens(&doc, ModelProfile::Generic).tokens;
        let r = optimize_text("bo.md", "markdown", &doc,
                              &OptimizeOptions { profile: ModelProfile::Generic,
                                                 budget: Some(t),
                                                 ..Default::default() });
        assert!(r.after.upper_bound <= t,
            "hard bound broken: upper {} > budget {t}", r.after.upper_bound);
        assert!(!r.completeness.is_complete(),
            "exact-fit margin loss must be loud incomplete");
        let hint = format!("raise the budget to at least {}",
                           r.before.upper_bound);
        assert!(r.warnings.iter().any(|w| w.contains(&hint)),
            "missing numeric hint '{hint}' in {:?}", r.warnings);
    }

    #[test]
    fn optimize_budget_hard_bound_long_titles() {
        // Regression: budget 2000 came back upper 2009 (exact) /
        // 2061 (generic) because the omitted-sections footer was
        // estimated from title chars/4. Long token-dense titles
        // must still land within the measured hard bound.
        let mut doc = String::new();
        for i in 0..40 {
            doc.push_str(&format!(
                "## Section {i} MT1003-Calculus-2026-12-18-Lahore-35202-Section-{i}-Detailed-Analysis-Of-Integrals-And-Derivatives-Part-{i}\n{} The value is {} in 2026.\n\n",
                "Detailed explanation with unique material about calculus integrals derivatives matrices vectors eigenvalues. ".repeat(8),
                1000 + i));
        }
        for profile in [ModelProfile::GptO200k, ModelProfile::Generic] {
            for budget in [2000usize, 500, 200, 50] {
                let r = optimize_text("big.md", "markdown", &doc,
                    &OptimizeOptions { profile, budget: Some(budget),
                                       ..Default::default() });
                assert!(r.after.upper_bound <= budget,
                    "{profile:?} budget {budget}: upper {} overruns",
                    r.after.upper_bound);
                assert!(!r.omitted_sections.is_empty());
                assert!(r.output.contains("Section")
                    || r.output.contains("Detailed"),
                    "budget {budget} kept no content: {:?}", r.output);
            }
        }
        // single huge block, no headings: also hard-bounded
        let one = "Sentence about integrals and derivatives in Lahore. ".repeat(400);
        let r = optimize_text("one.md", "markdown", &one,
            &OptimizeOptions { profile: ModelProfile::Generic,
                               budget: Some(300), ..Default::default() });
        assert!(r.after.upper_bound <= 300,
            "single block upper {} > 300", r.after.upper_bound);
    }
    #[test]
    fn optimize_tiny_budgets_hard_bound_and_warnings() {
        // Adversarial item 4: optimize budget 0/10 -> 65 tokens,
        // rc0, warnings=[]. Now: upper bound <= budget always,
        // and enforcement is never silent.
        let mut doc = String::new();
        for i in 0..30 {
            doc.push_str(&format!(
                "## Section {i}\n{} The value is {} kg and x{i} = {}.\n\n",
                "Detailed calculus material about integrals and derivatives. ".repeat(4),
                100 + i, i * 3));
        }
        for budget in [0usize, 1, 10, 50, 100, 199, 200] {
            let r = optimize_text("x.md", "markdown", &doc,
                &OptimizeOptions { budget: Some(budget),
                                   ..Default::default() });
            assert!(r.after.upper_bound <= budget,
                "budget {budget}: upper bound {} output {:?}",
                r.after.upper_bound, r.output);
            assert!(!r.warnings.is_empty(),
                "budget {budget}: enforcement must warn, got none");
            assert!(r.omitted_sections.len() <= 51,
                "omitted list capped: {}", r.omitted_sections.len());
        }
    }

    #[test]
    fn optimize_protected_first_subsection_selection() {
        // Adversarial item 6: whole-section selection lost most
        // equations/code at budget 200 and ~6% of numbers even at
        // a generous budget. Protected units are selected first.
        let mut doc = String::new();
        for i in 0..30 {
            doc.push_str(&format!(
                "## S{i}\nProse about topic{i} with filler words repeated here for length and context padding in this section.\nEquation: $x_{i} + y_{i} = {}$ and value {} kg.\n```rust\nlet v{i} = compute_{i}({});\n```\n\n",
                i * 3, 100 + i, i * 7));
        }
        // Generous budget: all protected content fits, so numeric /
        // equation / code retention must be 100% even though prose
        // is omitted.
        let r = optimize_text("x.md", "markdown", &doc,
            &OptimizeOptions { budget: Some(2000),
                               ..Default::default() });
        assert!(r.after.upper_bound <= 2000,
            "upper {} > 2000", r.after.upper_bound);
        assert_eq!(r.preservation.numeric_retention_pct, Some(100.0),
            "numeric retention {:?} output:\n{}",
            r.preservation.numeric_retention_pct, r.output);
        assert_eq!(r.preservation.equation_retention_pct, Some(100.0),
            "equation retention {:?}", r.preservation.equation_retention_pct);
        assert_eq!(r.preservation.code_retention_pct, Some(100.0),
            "code retention {:?}", r.preservation.code_retention_pct);
        // Tight budget: protected retention must beat the old
        // whole-section ~33% equation / 50% code by a wide margin.
        let r = optimize_text("x.md", "markdown", &doc,
            &OptimizeOptions { budget: Some(200),
                               ..Default::default() });
        assert!(r.after.upper_bound <= 200);
        let eq = r.preservation.equation_retention_pct.unwrap_or(0.0);
        let code = r.preservation.code_retention_pct.unwrap_or(0.0);
        assert!(eq >= 7.0 && code >= 5.0,
            "budget200 eq {eq}% code {code}% output:\n{}", r.output);
        assert!(!r.warnings.is_empty());
    }

    #[test]
    fn optimize_omitted_sections_capped() {
        let mut doc = String::new();
        for i in 0..300 {
            doc.push_str(&format!(
                "## Section number {i} with a reasonably long title here\nContent {i} value {} kg.\n\n",
                i));
        }
        let r = optimize_text("x.md", "markdown", &doc,
            &OptimizeOptions { budget: Some(200),
                               ..Default::default() });
        assert!(r.omitted_sections.len() <= 51,
            "omitted {} entries", r.omitted_sections.len());
        let bytes: usize = r.omitted_sections.iter().map(|s| s.len()).sum();
        assert!(bytes < 10_000, "omitted bytes {bytes}");
        assert!(r.after.upper_bound <= 200);
    }

    #[test]
    fn mask_prescreen_never_skips_secrets() {
        // Large clean input: prescreen skips the masker.
        let clean = "row,value,score\n".repeat(30_000);
        assert!(!mask_could_match(&clean));
        // Anything maskable must trigger the full masker.
        for secret in [
            "api_key = abc123",
            "password: hunter2",
            "mail me at a@b.com please",
            "card 4242 4242 4242 4242",
            "phone 0300 1234567",
            // separator variants the prescreen once reset on:
            // brackets/slash split the digit run below 10 and the
            // large-input fast path leaked the number unmasked
            "phone +92 (300) 1234567",
            "phone (0300) 1234567",
            "phone (+92) 300 1234567",
            "phone +92/300/1234567",
            "phone 0300/1234567",
            "phone +92 (300) 123-4567",
            "phone 0300\\1234567",
            "cnic 35202/1234567/1",
            "card 4242/4242/4242/4242",
            "token sk-abcdefghijklmnop",
            "Authorization: Bearer abcdefghijklmnop",
            "api key filenameSecret123",
            "token filenameSecret123",
            "-----BEGIN PRIVATE KEY-----",
            "iban PK36SCBL0000001123456702",
            // obfuscated shapes (coder B): prescreen superset
            "api_key&#61;s3cr3tValue987",
            "api_key%3Ds3cr3tValue987",
            "api_key\\u003ds3cr3tValue987",
            "api**_key** = s3cr3tValue987",
            "<b>api_key</b>=s3cr3tValue987",
            "api_key\u{ff1d}s3cr3tValue987",
            "api_key = abc123XYZ9 [Source: n.md] def456UVW8",
        ] {
            let mut big = "filler text here\n".repeat(20_000);
            big.push_str(secret);
            assert!(mask_could_match(&big), "prescreen missed {secret:?}");
            let (masked, n) = mask_counted_fast(&big);
            assert!(n > 0, "secret not masked: {secret:?} n={n}");
            for leak in ["a@b.com", "4242 4242", "4242", "sk-abcdefghij",
                         "hunter2", "0300 1234567", "1234567", "35202", "filenameSecret123",
                         "s3cr3tValue987", "abc123XYZ9", "def456UVW8"] {
                assert!(!masked.contains(leak),
                    "leaked {leak:?} from {secret:?}");
            }
        }
    }

    #[test]
    fn partial_pptx_optimize_no_false_preservation_source_masked() {
        // MCP optimize claimed preservation 100% on a pptx missing
        // an encrypted slide; source_name leaked filename secret.
        fn crc32(data: &[u8]) -> u32 {
            let mut crc = 0xFFFF_FFFFu32;
            for &b in data {
                crc ^= b as u32;
                for _ in 0..8 {
                    crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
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
        let name = "api_key=filenameSecret123.pptx";
        let c = convert_bytes(name, &pptx, ModelProfile::Generic, true).unwrap();
        assert!(c.warnings.join("; ").contains("zip:partial-loss"), "{:?}", c.warnings);
        assert!(!c.source_name.contains("filenameSecret123"),
            "convert source_name leaked: {}", c.source_name);
        let o = optimize_bytes(name, &pptx, &OptimizeOptions::default()).unwrap();
        assert!(o.warnings.join("; ").contains("zip:partial-loss"), "{:?}", o.warnings);
        assert!(!o.source_name.contains("filenameSecret123"),
            "optimize source_name leaked: {}", o.source_name);
        assert_eq!(o.preservation.overall_retention_pct, None,
            "preservation must be unknown on partial input, got {:?}",
            o.preservation.overall_retention_pct);
    }

}
