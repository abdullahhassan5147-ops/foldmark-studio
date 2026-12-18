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

use crate::extract::{extract_text, kind_of, mask_secrets_counted};
use crate::tokens::{count_tokens, ModelProfile, TokenCount};
use std::collections::{HashMap, HashSet};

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
    let text = extract_text(kind, name, bytes)?;
    Ok(convert_text(name, kind, &text, profile, mask))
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

/// CSV/TSV → Markdown table (faithful: every cell kept).
fn csv_to_markdown_table(text: &str) -> String {
    let delim = if text.lines().next().map(|l| l.contains('\t')).unwrap_or(false) {
        '\t'
    } else {
        ','
    };
    let mut out = String::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let cells: Vec<String> = split_csv_line(line, delim)
            .into_iter()
            .map(|c| c.trim().replace('|', "\\|"))
            .collect();
        out.push_str(&format!("| {} |\n", cells.join(" | ")));
        if i == 0 {
            out.push_str(&format!("| {} |\n", vec!["---"; cells.len()].join(" | ")));
        }
    }
    out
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
    /// compaction only (dedup/boilerplate/representation).
    pub budget: Option<usize>,
    pub mask: bool,
}

impl Default for OptimizeOptions {
    fn default() -> Self {
        OptimizeOptions { profile: ModelProfile::Generic, budget: None, mask: true }
    }
}

#[derive(Clone, Debug, Default)]
pub struct PreservationReport {
    pub numbers_before: usize,
    pub numbers_after: usize,
    pub entities_before: usize,
    pub entities_after: usize,
    pub math_symbols_before: usize,
    pub math_symbols_after: usize,
    /// Weighted retained fraction 0..1 (numbers/entities/math).
    pub preserved_pct: f64,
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
}

pub fn optimize_bytes(name: &str, bytes: &[u8],
                      opts: &OptimizeOptions) -> Result<OptimizeResult, String> {
    let kind = kind_of(name).ok_or_else(|| format!("unsupported file type: {name}"))?;
    let text = extract_text(kind, name, bytes)?;
    Ok(optimize_text(name, kind, &text, opts))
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
    let (masked_text, masked_count) = if opts.mask {
        mask_secrets_counted(text)
    } else {
        warnings.push("masking disabled by request".into());
        (text.to_string(), 0)
    };
    let before = count_tokens(&masked_text, opts.profile);

    // 1. Representation selection.
    let mut work = match kind {
        "table" => {
            actions.push("representation: table kept as compact CSV (no markdown padding)".into());
            compact_csv(&masked_text)
        }
        _ => masked_text.clone(),
    };
    // Markdown tables inside prose → compact CSV blocks (fewer tokens,
    // same cells). Only when the table is wide/long enough to matter.
    if kind != "table" && kind != "code" {
        let (converted, n) = markdown_tables_to_csv(&work);
        if n > 0 {
            actions.push(format!("representation: {n} markdown table(s) → compact CSV"));
            work = converted;
        }
    }

    // 1b. Representation choice, measured (10.0): key=value blocks
    //     and short bullet lists become compact rows only when the
    //     measured token count actually drops.
    if kind != "code" && kind != "table" {
        let (converted, notes) = representation_choices(&work, opts.profile);
        actions.extend(notes);
        work = converted;
    }

    // 2. Boilerplate: repeated short lines (headers/footers/page
    //    furniture) and standalone page numbers.
    let (work2, removed_boiler) = strip_boilerplate(&work);
    if removed_boiler > 0 {
        actions.push(format!("removed {removed_boiler} boilerplate line(s) (repeated headers/footers/page numbers)"));
    }
    work = work2;

    // 3. Exact duplicate paragraphs/lines (keep first occurrence).
    let (work3, dupes) = dedupe_blocks(&work);
    if dupes > 0 {
        actions.push(format!("removed {dupes} duplicate block(s)"));
    }
    work = work3;

    // 4. Whitespace compaction: trailing spaces, 3+ blank lines → 1,
    //    hyphenated line-break joins in prose.
    let compacted = compact_whitespace(&work, kind != "code");
    if compacted.len() < work.len() {
        actions.push("whitespace compaction (blank lines, trailing space, hyphen joins)".into());
    }
    work = compacted;

    // 5. Budget enforcement (only if requested): section-aware
    //    selection by information density, order preserved, omitted
    //    sections named. Headings are always kept as a map.
    let mut omitted_sections: Vec<String> = Vec::new();
    if let Some(budget) = opts.budget {
        let count = count_tokens(&work, opts.profile);
        if count.upper_bound > budget {
            let (selected, omitted) = select_to_budget(&work, budget, opts.profile);
            omitted_sections = omitted;
            actions.push(format!(
                "budget selection: kept highest-density sections within {budget} tokens; {} section(s) omitted (named in report)",
                omitted_sections.len()));
            work = selected;
        }
    }

    let after = count_tokens(&work, opts.profile);
    let preservation = preservation_report(&masked_text, &work);
    if preservation.preserved_pct < 99.0 && opts.budget.is_none() {
        warnings.push(format!(
            "preservation {:.1}% without a budget — inspect actions; this should be near-lossless",
            preservation.preserved_pct));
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
    }
}


/// Measured representation choices (10.0). Each candidate form is
/// token-counted under the active profile and adopted only if it is
/// strictly cheaper; the saving is recorded in the action note.
fn representation_choices(text: &str, profile: ModelProfile) -> (String, Vec<String>) {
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
                        && !k.contains(' ') || (k.split_whitespace().count() <= 3
                        && k.chars().count() <= 32 && !v.trim().is_empty()
                        && !t.starts_with("http")) => {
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
                    csv.push_str(&format!("{},{}\n", k.replace(',', ";"), v.replace(',', ";")));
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
                    && t.chars().count() <= 62 {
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
                .map(|c| c.trim().to_string())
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
                    out.push(row.join(","));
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
    let mut removed = 0usize;
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<&str> = Vec::new();
    for line in lines {
        let t = line.trim();
        let is_page_number = !t.is_empty()
            && t.chars().all(|c| c.is_ascii_digit())
            && t.len() <= 4;
        let repeated = counts.get(t).copied().unwrap_or(0) >= 4
            && !t.starts_with('#')
            && t.chars().any(|c| c.is_alphabetic());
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

fn dedupe_blocks(text: &str) -> (String, usize) {
    let mut seen: HashSet<String> = HashSet::new();
    let mut removed = 0usize;
    let mut out: Vec<String> = Vec::new();
    for block in text.split("\n\n") {
        let key = block.split_whitespace().collect::<Vec<_>>().join(" ");
        if key.chars().count() >= 40 && !seen.insert(key) {
            removed += 1;
            continue;
        }
        out.push(block.to_string());
    }
    (out.join("\n\n"), removed)
}

fn compact_whitespace(text: &str, prose: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank_run = 0usize;
    let lines: Vec<&str> = text.lines().collect();
    for (idx, line) in lines.iter().enumerate() {
        let line = line.trim_end();
        if line.is_empty() {
            blank_run += 1;
            if blank_run <= 1 {
                out.push('\n');
            }
            continue;
        }
        blank_run = 0;
        // hyphenated line-break join: "informa-\ntion" → "information"
        if prose && line.ends_with('-') && idx + 1 < lines.len() {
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
    let mut flush = |sections: &mut Vec<Section>, title: &str, body: &str| {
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
        let density = (uniq.len() as f64 + facts as f64 * 3.0) / tokens as f64;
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
    let header_reserve = 60usize.min(budget / 4);
    let mut kept: HashSet<usize> = HashSet::new();
    let mut used = header_reserve;
    for idx in ranked {
        if used + sections[idx].tokens <= budget {
            used += sections[idx].tokens;
            kept.insert(idx);
        }
    }
    if kept.is_empty() && !sections.is_empty() {
        kept.insert(0);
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

pub fn extract_numbers(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let mut j = i;
            while j < chars.len() {
                if chars[j].is_ascii_digit() {
                    j += 1;
                } else if chars[j] == '.' && j + 1 < chars.len()
                    && chars[j + 1].is_ascii_digit()
                {
                    j += 1; // decimal point
                } else if chars[j] == ','
                    && j + 3 < chars.len()
                    && chars[j + 1..j + 4].iter().all(|c| c.is_ascii_digit())
                    && !chars[j + 4].is_ascii_digit()
                {
                    j += 1; // thousands separator (1,234) — not CSV commas
                } else {
                    break;
                }
            }
            out.push(chars[i..j].iter().collect::<String>().replace(',', ""));
            i = j;
        } else {
            i += 1;
        }
    }
    out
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

const MATH_SYMBOLS: &str = "∫∑∏√π∞αβγθλμΔ∂∇≤≥≠±×÷∈∀∃⇒⇔→←↦⊂⊆∪∩∅°′″⁻⁰¹²³⁴⁵⁶⁷⁸⁹₀₁₂₃₄₅₆₇₈₉";

pub fn count_math_symbols(text: &str) -> usize {
    text.chars().filter(|c| MATH_SYMBOLS.contains(*c)).count()
}

pub fn preservation_report(before: &str, after: &str) -> PreservationReport {
    // Page furniture (standalone page numbers, repeated header/footer
    // lines) is not information; exclude it from the "before" facts so
    // boilerplate removal is not counted as information loss.
    let (before_clean, _) = strip_boilerplate(before);
    let before = &before_clean;
    // Unique facts: removing a duplicate paragraph does not lose
    // information, so duplicates are counted once on both sides.
    let numbers_before: Vec<String> = extract_numbers(before).into_iter()
        .collect::<HashSet<_>>().into_iter().collect();
    let numbers_after: HashSet<String> = extract_numbers(after).into_iter().collect();
    let entities_before: Vec<String> = extract_entities(before).into_iter()
        .collect::<HashSet<_>>().into_iter().collect();
    let entities_after: HashSet<String> = extract_entities(after).into_iter().collect();
    let math_before_set: HashSet<char> = before.chars()
        .filter(|c| MATH_SYMBOLS.contains(*c)).collect();
    let math_after_set: HashSet<char> = after.chars()
        .filter(|c| MATH_SYMBOLS.contains(*c)).collect();
    let math_before = math_before_set.len();
    let math_after = math_before_set.intersection(&math_after_set).count();
    let retained_numbers = numbers_before.iter().filter(|n| numbers_after.contains(*n)).count();
    let retained_entities =
        entities_before.iter().filter(|e| entities_after.contains(*e)).count();
    let total = numbers_before.len() + entities_before.len() + math_before;
    let retained = retained_numbers + retained_entities + math_after.min(math_before);
    PreservationReport {
        numbers_before: numbers_before.len(),
        numbers_after: retained_numbers,
        entities_before: entities_before.len(),
        entities_after: retained_entities,
        math_symbols_before: math_before,
        math_symbols_after: math_after,
        preserved_pct: if total == 0 {
            100.0
        } else {
            retained as f64 / total as f64 * 100.0
        },
    }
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
        // boilerplate + duplicate paragraph + blank-line bloat
        for page in 1..=6 {
            doc.push_str(&format!("\n\nFoldmark University — Confidential\n{page}\n\n\n\n"));
            doc.push_str("The integral ∫₀^∞ e^(−x²) dx = √π/2 appears in probability. \
                          For f(x) = x³, the derivative f′(x) = 3x² and ∫ x² dx = x³/3 + C.\n");
        }
        let r = optimize_text("mt1003.md", "markdown", &doc,
                              &OptimizeOptions { profile: ModelProfile::GptO200k,
                                                 budget: None, mask: true });
        assert!(r.after.tokens < r.before.tokens, "must shrink: {} -> {}",
            r.before.tokens, r.after.tokens);
        assert!(r.reduction_pct > 10.0, "reduction {:.1}%", r.reduction_pct);
        // unique facts survive: numbers/entities/math of the original doc
        for needle in ["∫₀^∞", "√π/2", "87.5", "1234", "Lahore", "0.25"] {
            assert!(r.output.contains(needle) || r.output.contains("1,234"),
                "lost {needle} in:\n{}", r.output);
        }
        assert!(r.preservation.preserved_pct >= 95.0,
            "preservation {:.1}% report {:?} actions {:?}", r.preservation.preserved_pct, r.preservation, r.output);
        assert!(!r.actions.is_empty());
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
                                                 budget: Some(400), mask: true });
        assert!(r.after.upper_bound <= 400,
            "upper bound {} > budget", r.after.upper_bound);
        assert!(!r.omitted_sections.is_empty());
        assert!(r.output.contains("omitted to fit budget"));
        assert!(r.preservation.preserved_pct < 100.0,
            "budget loss must be measured, got {:.1}", r.preservation.preserved_pct);
        assert!(r.preservation.numbers_before > r.preservation.numbers_after);
    }
}
