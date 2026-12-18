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

use crate::extract::{extract_text_with_warnings, kind_of, mask_secrets_counted};
use crate::protect::{
    contains_protected, detect_protected, extract_code_spans, extract_equations,
    extract_negations, extract_numeric_claims, extract_table_cells, latex_to_unicode,
    line_is_protected, MATH_SYMBOLS,
};
use crate::tokens::{count_tokens, ModelProfile, TokenCount};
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
}

pub fn convert_bytes(name: &str, bytes: &[u8], profile: ModelProfile,
                     mask: bool) -> Result<ConvertResult, String> {
    let kind = kind_of(name).ok_or_else(|| format!("unsupported file type: {name}"))?;
    let (text, warnings) = extract_text_with_warnings(kind, name, bytes)?;
    let mut result = convert_text(name, kind, &text, profile, mask);
    result.warnings.splice(0..0, warnings);
    Ok(result)
}

pub fn convert_path(path: &std::path::Path, profile: ModelProfile,
                    mask: bool) -> Result<ConvertResult, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    convert_bytes(&path.to_string_lossy(), &bytes, profile, mask)
}

pub fn convert_text(name: &str, kind: &str, text: &str, profile: ModelProfile,
                    mask: bool) -> ConvertResult {
    let mut warnings = Vec::new();
    let (body, masked_count) = if mask {
        mask_secrets_counted(text)
    } else {
        warnings.push("masking disabled by request: secrets/PII are NOT removed".into());
        (text.to_string(), 0)
    };
    let markdown = match kind {
        "table" => csv_to_markdown_table(&body),
        "code" => {
            let lang = name.rsplit('.').next().unwrap_or("");
            format!("```{lang}\n{}\n```\n", body.trim_end())
        }
        _ => ensure_trailing_newline(&body),
    };
    let tokens = count_tokens(&markdown, profile);
    ConvertResult {
        source_name: name.to_string(),
        kind: kind.to_string(),
        chars: markdown.chars().count(),
        markdown,
        masked_count,
        tokens,
        warnings,
    }
}

fn ensure_trailing_newline(s: &str) -> String {
    if s.ends_with('\n') { s.to_string() } else { format!("{s}\n") }
}

/// CSV/TSV → Markdown table (faithful: every cell kept, ragged rows
/// padded to the widest row, separator after the first non-empty row).
fn csv_to_markdown_table(text: &str) -> String {
    let delim = if text.lines().next().map(|l| l.contains('\t')).unwrap_or(false) {
        '\t'
    } else {
        ','
    };
    let rows: Vec<Vec<String>> = text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|line| split_csv_line(line, delim).into_iter()
            .map(|c| c.trim().replace('|', "\\|")).collect())
        .collect();
    let width = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let mut out = String::new();
    for (i, mut cells) in rows.into_iter().enumerate() {
        cells.resize(width, String::new());
        out.push_str(&format!("| {} |\n", cells.join(" | ")));
        if i == 0 {
            out.push_str(&format!("| {} |\n", vec!["---"; width].join(" | ")));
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
    /// True when cancellation stopped the pipeline early; `output`
    /// is the best completed stage, preservation still measured.
    pub cancelled: bool,
    /// Representation candidates considered, with measured scores.
    pub candidates: Vec<RepresentationCandidate>,
}

pub fn optimize_bytes(name: &str, bytes: &[u8],
                      opts: &OptimizeOptions) -> Result<OptimizeResult, String> {
    let kind = kind_of(name).ok_or_else(|| format!("unsupported file type: {name}"))?;
    let (text, warnings) = extract_text_with_warnings(kind, name, bytes)?;
    let mut result = optimize_text(name, kind, &text, opts);
    result.warnings.splice(0..0, warnings);
    Ok(result)
}

pub fn optimize_path(path: &std::path::Path,
                     opts: &OptimizeOptions) -> Result<OptimizeResult, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    optimize_bytes(&path.to_string_lossy(), &bytes, opts)
}

pub fn optimize_text(name: &str, kind: &str, text: &str,
                     opts: &OptimizeOptions) -> OptimizeResult {
    let mut warnings = Vec::new();
    let mut actions: Vec<String> = Vec::new();
    let mut candidates: Vec<RepresentationCandidate> = Vec::new();
    let (masked_text, masked_count) = if opts.mask {
        mask_secrets_counted(text)
    } else {
        warnings.push("masking disabled by request".into());
        (text.to_string(), 0)
    };
    let before = count_tokens(&masked_text, opts.profile);
    let mut cancelled = false;
    let mut work = masked_text.clone();

    if kind == "code" && !opts.allow_protected_changes {
        // Code is protected wholesale: repeated lines, duplicate
        // blocks and blank lines are semantics, not boilerplate.
        // (The old pipeline stripped repeated lines from code too.)
        actions.push("code preserved verbatim (protected; use allow_protected_changes to compact)".into());
    } else if kind == "table" {
        let (chosen, cands) = choose_representation(&masked_text, kind, opts);
        candidates = cands;
        if chosen.name != "original" {
            actions.push(format!(
                "representation: {} ({} tokens, measured; cells verified)",
                chosen.name, chosen.tokens));
        }
        work = chosen.text;
    } else {
        // 1. Markdown tables inside prose -> compact CSV (quoted
        //    cells; only adopted when every cell survives).
        if kind != "code" {
            let (converted, n) = markdown_tables_to_csv(&work);
            if n > 0 && retention_of_cells(&work, &converted) >= 1.0 {
                actions.push(format!("representation: {n} markdown table(s) -> compact CSV (cells verified)"));
                work = converted;
            } else if n > 0 {
                warnings.push("markdown table conversion would lose cells; kept original tables".into());
            }
        }
        // 1b. JSON array-of-objects -> schema + rows candidate.
        if kind == "data" && !opts.low_memory && !opts.cancelled() {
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
        if kind != "code" && !opts.cancelled() {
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
            let (selected, omitted) = select_to_budget(&work, budget, opts.profile);
            omitted_sections = omitted;
            actions.push(format!(
                "budget selection: kept highest-density sections within {budget} tokens; {} section(s) omitted (named in report)",
                omitted_sections.len()));
            work = selected;
        }
    }

    let after = count_tokens(&work, opts.profile);
    let preservation = preservation_report_profile(&masked_text, &work, opts.profile);
    if let Some(pct) = preservation.overall_retention_pct {
        if pct < 99.0 && opts.budget.is_none() && !opts.allow_protected_changes {
            warnings.push(format!(
                "preservation {pct:.1}% without a budget — damaged: {}",
                preservation.damaged_sections.join("; ")));
        }
    }
    OptimizeResult {
        source_name: name.to_string(),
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
        warnings,
        cancelled,
        candidates,
    }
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
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let src = if l.contains('\t') { '\t' } else { ',' };
            split_csv_line(l, src).into_iter()
                .map(|c| {
                    let c = c.trim();
                    if delim == ',' { csv_cell(c) } else { c.replace('\t', " ") }
                })
                .collect::<Vec<_>>()
                .join(&delim.to_string())
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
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
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            split_csv_line(l, if l.contains('\t') { '\t' } else { ',' })
                .into_iter()
                .map(|c| csv_cell(c.trim()))
                .collect::<Vec<_>>()
                .join(",")
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

fn markdown_tables_to_csv(text: &str) -> (String, usize) {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<String> = Vec::new();
    let mut converted = 0usize;
    let mut i = 0usize;
    while i < lines.len() {
        let is_table = lines[i].trim_start().starts_with('|')
            && i + 1 < lines.len()
            && lines[i + 1].contains("---");
        if is_table {
            // collect table rows
            let mut rows: Vec<Vec<String>> = Vec::new();
            let mut j = i;
            while j < lines.len() && lines[j].trim_start().starts_with('|') {
                if !lines[j].contains("---") {
                    let cells: Vec<String> = lines[j]
                        .trim()
                        .trim_matches('|')
                        .split('|')
                        .map(|c| c.trim().to_string())
                        .collect();
                    rows.push(cells);
                }
                j += 1;
            }
            if rows.len() >= 3 {
                out.push("```csv".to_string());
                for row in rows {
                    out.push(row.iter().map(|c| csv_cell(c)).collect::<Vec<_>>().join(","));
                }
                out.push("```".to_string());
                converted += 1;
                i = j;
                continue;
            }
        }
        out.push(lines[i].to_string());
        i += 1;
    }
    (out.join("\n") + "\n", converted)
}

fn strip_boilerplate(text: &str) -> (String, usize) {
    let lines: Vec<&str> = text.lines().collect();
    let mut counts: HashMap<String, usize> = HashMap::new();
    for line in &lines {
        let t = line.trim();
        if !t.is_empty() && t.chars().count() <= 80 {
            *counts.entry(t.to_string()).or_insert(0) += 1;
        }
    }
    // Page numbers are only furniture when there are several of them
    // (a lone standalone number is data until proven otherwise).
    let page_number_lines = lines.iter().filter(|l| {
        let t = l.trim();
        !t.is_empty() && t.len() <= 4 && t.chars().all(|c| c.is_ascii_digit())
    }).count();
    let mut removed = 0usize;
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<&str> = Vec::new();
    let mut in_fence = false;
    for line in lines {
        let t = line.trim();
        if t.starts_with("```") {
            in_fence = !in_fence;
            out.push(line);
            continue;
        }
        if in_fence {
            out.push(line);
            continue;
        }
        let is_page_number = page_number_lines >= 3
            && !t.is_empty()
            && t.chars().all(|c| c.is_ascii_digit())
            && t.len() <= 4;
        // A repeated line carrying protected content (a repeated
        // "must not ..." rule, a repeated equation) is content.
        let repeated = counts.get(t).copied().unwrap_or(0) >= 4
            && !t.starts_with('#')
            && t.chars().any(|c| c.is_alphabetic())
            && !line_is_protected(t);
        if is_page_number {
            removed += 1;
            continue;
        }
        if repeated {
            if seen.contains(t) {
                removed += 1;
                continue;
            }
            seen.insert(t.to_string());
        }
        out.push(line);
    }
    (out.join("\n"), removed)
}

fn dedupe_blocks(text: &str, allow_protected: bool) -> (String, usize, usize) {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut removed = 0usize;
    let mut refs = 0usize;
    let mut out: Vec<String> = Vec::new();
    for (idx, block) in text.split("\n\n").enumerate() {
        let key = block.split_whitespace().collect::<Vec<_>>().join(" ");
        if key.chars().count() >= 40 {
            if let Some(&first) = seen.get(&key) {
                if contains_protected(block) && !allow_protected {
                    // protected duplicate: keep verbatim
                    out.push(block.to_string());
                    continue;
                }
                if contains_protected(block) {
                    let title = block.lines().next().unwrap_or("").trim()
                        .chars().take(60).collect::<String>();
                    out.push(format!(
                        "[duplicate of block {} above: {} — identical protected content, see first occurrence]",
                        first + 1, title));
                    refs += 1;
                } else {
                    removed += 1;
                }
                continue;
            }
            seen.insert(key, idx);
        }
        out.push(block.to_string());
    }
    (out.join("\n\n"), removed, refs)
}

fn compact_whitespace(text: &str, prose: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank_run = 0usize;
    let lines: Vec<&str> = text.lines().collect();
    let mut in_fence = false;
    for (idx, line) in lines.iter().enumerate() {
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
        if prose && line.ends_with('-') && idx + 1 < lines.len()
            && !line_is_protected(line)
        {
            let next = lines[idx + 1].trim_start();
            if next.chars().next().map(|c| c.is_lowercase()).unwrap_or(false)
                && line.chars().rev().nth(1).map(|c| c.is_alphabetic()).unwrap_or(false)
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

/// Split into sections by headings (or paragraphs), score density,
/// keep within budget, preserve order, name omitted sections.
fn select_to_budget(text: &str, budget: usize,
                    profile: ModelProfile) -> (String, Vec<String>) {
    #[derive(Clone)]
    struct Section {
        title: String,
        body: String,
        tokens: usize,
        density: f64,
        order: usize,
    }
    let mut sections: Vec<Section> = Vec::new();
    let mut title = "(preamble)".to_string();
    let mut body = String::new();
    let flush = |sections: &mut Vec<Section>, title: &str, body: &str| {
        if body.trim().is_empty() && sections.is_empty() {
            return;
        }
        let full = if title == "(preamble)" {
            body.to_string()
        } else {
            format!("{title}\n{body}")
        };
        let tokens = count_tokens(&full, profile).upper_bound.max(1);
        // density: unique terms + numbers + entities per token
        let mut uniq: HashSet<String> = HashSet::new();
        crate::extract::for_each_term(&full, &mut |t| {
            uniq.insert(t.to_string());
        });
        let facts = extract_numbers(&full).len() + extract_entities(&full).len();
        // protected-dense sections (equations, rules, tables) are
        // the last thing a budget should drop
        let protected_boost = if contains_protected(&full) { 1.6 } else { 1.0 };
        let density = (uniq.len() as f64 + facts as f64 * 3.0) / tokens as f64
            * protected_boost;
        let order = sections.len();
        sections.push(Section {
            title: title.trim_start_matches('#').trim().to_string(),
            body: full,
            tokens,
            density,
            order,
        });
    };
    for line in text.lines() {
        if line.trim_start().starts_with('#') && !body.trim().is_empty() {
            flush(&mut sections, &title, &body);
            title = line.trim().to_string();
            body = String::new();
        } else if line.trim_start().starts_with('#') {
            title = line.trim().to_string();
        } else {
            body.push_str(line);
            body.push('\n');
        }
    }
    flush(&mut sections, &title, &body);
    if sections.len() <= 1 {
        // fall back to paragraph selection
        let paras: Vec<&str> = text.split("\n\n").collect();
        if paras.len() > 1 {
            let joined = paras
                .iter()
                .enumerate()
                .map(|(i, p)| format!("## Part {}\n{}", i + 1, p))
                .collect::<Vec<_>>()
                .join("\n\n");
            return select_to_budget(&joined, budget, profile);
        }
        // single block over budget: truncate at sentence boundary, say so
        let mut out = String::new();
        for sentence in text.split_inclusive(". ") {
            let trial = format!("{out}{sentence}");
            if count_tokens(&trial, profile).upper_bound > budget {
                break;
            }
            out = trial;
        }
        return (out, vec!["(truncated single section)".to_string()]);
    }
    let mut ranked: Vec<usize> = (0..sections.len()).collect();
    ranked.sort_by(|&a, &b| sections[b].density.total_cmp(&sections[a].density));
    // reserve for the omitted-sections footer, sized from the titles
    let footer_chars: usize = sections.iter().map(|s| s.title.len() + 2).sum();
    let header_reserve = (footer_chars / 4 + 24).min(budget / 3).max(24.min(budget));
    let mut kept: HashSet<usize> = HashSet::new();
    let mut used = header_reserve;
    for &idx in &ranked {
        if used + sections[idx].tokens <= budget {
            used += sections[idx].tokens;
            kept.insert(idx);
        }
    }
    if kept.is_empty() && !sections.is_empty() {
        // Nothing fits whole: truncate the densest section at a
        // sentence boundary instead of blowing the budget (the old
        // code kept section 0 whole regardless of size).
        let best = ranked[0];
        let mut out = String::new();
        for sentence in sections[best].body.split_inclusive(". ") {
            let trial = format!("{out}{sentence}");
            if count_tokens(&trial, profile).upper_bound > budget.saturating_sub(40) {
                break;
            }
            out = trial;
        }
        let omitted: Vec<String> = sections.iter().enumerate()
            .filter(|(i, _)| *i != best)
            .map(|(_, sec)| sec.title.clone()).collect();
        out.push_str(&format!(
            "\n[Foldmark optimize: truncated to fit budget; {} section(s) omitted: {}]\n",
            omitted.len(), omitted.join("; ")));
        return (out, omitted);
    }
    let mut out = String::new();
    let mut omitted = Vec::new();
    for (i, sec) in sections.iter().enumerate() {
        if kept.contains(&i) {
            out.push_str(sec.body.trim_end());
            out.push_str("\n\n");
        } else {
            omitted.push(sec.title.clone());
            let _ = sec.order;
        }
    }
    if !omitted.is_empty() {
        out.push_str(&format!(
            "[Foldmark optimize: {} section(s) omitted to fit budget: {}]\n",
            omitted.len(),
            omitted.join("; ")
        ));
    }
    (out, omitted)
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

    let math_before: Vec<String> = before.chars()
        .filter(|c| MATH_SYMBOLS.contains(*c)).map(|c| c.to_string()).collect();
    let math_after: Vec<String> = after.chars()
        .filter(|c| MATH_SYMBOLS.contains(*c)).map(|c| c.to_string()).collect();
    let math_kept = multiset_retained(&math_before, &math_after);

    let equations_before = extract_equations(before);
    let equations_after = extract_equations(after);
    let equations_kept = multiset_retained(&equations_before, &equations_after);

    let cells_before = extract_table_cells(before);
    // cells may have moved into CSV rows: pool from both forms
    let mut cells_after = extract_table_cells(after);
    for line in after.lines() {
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
        ("math symbols", math_kept, math_before.len()),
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
        math_symbols_before: math_before.len(),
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
        protected_spans_before: detect_protected(before).len(),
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
    for (title, body) in sections {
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
            damaged.push(format!("{title}: missing {}", missing.join(", ")));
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
}
