//! Protected-content detection (10.1): math equations, numbers with
//! units, code, tables, and negation/exception statements.
//!
//! These are the spans an optimizer must not silently alter: dropping
//! a "not", changing "-2.5 kg" to "2.5", or reflowing a table cell
//! changes meaning while barely moving token counts. Detection is
//! deliberately conservative (over-protect rather than miss), purely
//! lexical, deterministic and offline — the same input always yields
//! the same spans, so preservation metrics built on them reproduce.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProtectedKind {
    Math,
    NumberUnit,
    Code,
    Table,
    Negation,
}

impl ProtectedKind {
    pub fn label(&self) -> &'static str {
        match self {
            ProtectedKind::Math => "math",
            ProtectedKind::NumberUnit => "number/unit",
            ProtectedKind::Code => "code",
            ProtectedKind::Table => "table",
            ProtectedKind::Negation => "negation/exception",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ProtectedSpan {
    pub kind: ProtectedKind,
    /// Byte range in the source text.
    pub start: usize,
    pub end: usize,
    pub text: String,
}

pub const MATH_SYMBOLS: &str =
    "∫∑∏√π∞αβγθλμΔ∂∇≤≥≠±×÷∈∀∃⇒⇔→←↦⊂⊆∪∩∅°′″⁻⁰¹²³⁴⁵⁶⁷⁸⁹₀₁₂₃₄₅₆₇₈₉≈∝⊥∥∠∴∵";

const UNITS: &[&str] = &[
    "kg", "mg", "µg", "ug", "km", "cm", "mm", "nm", "µm", "ms", "µs", "us", "ns",
    "min", "mins", "hr", "hrs", "hz", "khz", "mhz", "ghz", "kb", "mb", "gb", "tb",
    "kib", "mib", "gib", "mol", "pa", "kpa", "mpa", "kw", "mw", "mv", "ma", "ohm",
    "ohms", "rad", "deg", "rpm", "km/h", "m/s", "m/s²", "kg/m³", "g/cm³",
    "m", "g", "s", "h", "n", "w", "v", "a", "k", "l", "ml", "Ω", "°c", "°f",
];


fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Scan numeric claims: signed numbers with thousands separators,
/// decimals, scientific notation, fractions, percents, ranges and
/// trailing units / leading currency. Returns (start, end, normalised)
/// where normalised keeps sign and unit, so "-2.5 kg" != "2.5 kg" and
/// "87.5%" != "87.5". Numbers glued to identifiers (MT1003) are not
/// claims. A trailing "1,234" at end of input is handled (the old
/// extractor indexed one past the end there and panicked).
pub fn numeric_claims(text: &str) -> Vec<(usize, usize, String)> {
    // Bounded memory: the scanner materialises a (offset, char)
    // vector (16 bytes/char). On a 10 MB line that alone was
    // ~160 MB, and preservation calls this repeatedly. Large
    // inputs are scanned in 64 KB cores with a 512-byte context
    // window on each side; only claims starting inside the core
    // are kept, so results match whole-text scanning except for
    // claims longer than the window (normalised form is capped
    // in the scanner, consistently on both sides).
    const CORE: usize = 64 * 1024;
    if text.len() <= CORE * 2 {
        return numeric_claims_scan(text);
    }
    let mut out = Vec::new();
    let mut core_start = 0usize;
    while core_start < text.len() {
        let mut core_end = (core_start + CORE).min(text.len());
        while core_end < text.len() && !text.is_char_boundary(core_end) {
            core_end += 1;
        }
        let mut win_start = core_start.saturating_sub(512);
        while win_start > 0 && !text.is_char_boundary(win_start) {
            win_start -= 1;
        }
        let mut win_end = (core_end + 512).min(text.len());
        while win_end < text.len() && !text.is_char_boundary(win_end) {
            win_end += 1;
        }
        // A claim cannot start inside an alphanumeric run that
        // began before the core (identifier/number continuation).
        let mut skip_until = core_start;
        if core_start > 0 {
            let prev = text[..core_start].chars().next_back();
            let first = text[core_start..].chars().next();
            if matches!(prev, Some(c) if c.is_alphanumeric())
                && matches!(first, Some(c) if c.is_alphanumeric())
            {
                skip_until = core_start + text[core_start..]
                    .find(|c: char| !c.is_alphanumeric())
                    .unwrap_or(text.len() - core_start);
            }
        }
        for (a, b, norm) in numeric_claims_scan(&text[win_start..win_end]) {
            let start = win_start + a;
            if start >= skip_until && start < core_end {
                out.push((start, win_start + b, norm));
            }
        }
        core_start = core_end;
    }
    out
}

fn numeric_claims_scan(text: &str) -> Vec<(usize, usize, String)> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let n = chars.len();
    let byte_at = |i: usize| -> usize {
        if i < n { chars[i].0 } else { text.len() }
    };
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < n {
        let (bpos, c) = chars[i];
        // currency prefix: Rs 500, $5, €5
        let mut start = i;
        let mut prefix = String::new();
        if matches!(c, '$' | '€' | '£' | '¥')
            && i + 1 < n && chars[i + 1].1.is_ascii_digit()
        {
            prefix.push(c);
            start = i;
            i += 1;
        } else if (c == 'R' || c == 'r')
            && i + 2 < n
            && (chars[i + 1].1 == 's' || chars[i + 1].1 == 'S')
            && chars[i + 2].1 == ' '
            && i + 3 < n
            && chars[i + 3].1.is_ascii_digit()
            && (i == 0 || !is_word_char(chars[i - 1].1))
        {
            prefix.push_str("Rs");
            start = i;
            i += 3;
        }
        let c = if i < n { chars[i].1 } else { '\0' };
        let sign = (c == '-' || c == '−' || c == '+')
            && i + 1 < n
            && chars[i + 1].1.is_ascii_digit()
            && (i == start
                && (i == 0
                    || matches!(chars[i - 1].1, ' ' | '\t' | '\n' | '(' | '[' | '=' | '<' | '>' | ':' | '≤' | '≥' | '≈' | '±')));
        let digit_start = if sign { i + 1 } else { i };
        if digit_start >= n || !chars[digit_start].1.is_ascii_digit() {
            i = start + 1;
            continue;
        }
        // glued to an identifier on the left (MT1003, x2) -> not a claim
        if prefix.is_empty()
            && start > 0
            && (chars[start - 1].1.is_alphabetic() || chars[start - 1].1 == '_')
        {
            i = digit_start + 1;
            while i < n && chars[i].1.is_ascii_digit() { i += 1; }
            continue;
        }
        let mut j = digit_start;
        let mut norm = String::new();
        if !prefix.is_empty() {
            norm.push_str(&prefix);
        }
        if sign {
            norm.push(if c == '+' { '+' } else { '-' });
        }
        // integer part with thousands separators: 1,234 / 1,234,567
        while j < n {
            if chars[j].1.is_ascii_digit() {
                norm.push(chars[j].1);
                j += 1;
            } else if chars[j].1 == ','
                && j + 3 < n
                && chars[j + 1].1.is_ascii_digit()
                && chars[j + 2].1.is_ascii_digit()
                && chars[j + 3].1.is_ascii_digit()
                && (j + 4 >= n || !chars[j + 4].1.is_ascii_digit())
            {
                j += 1; // drop separator, digits follow
            } else {
                break;
            }
        }
        // fraction 3/4 (only when it is not a date-like a/b/c chain)
        if j + 1 < n
            && chars[j].1 == '/'
            && chars[j + 1].1.is_ascii_digit()
            && !norm.contains('.')
        {
            let mut k = j + 1;
            let mut den = String::new();
            while k < n && chars[k].1.is_ascii_digit() {
                den.push(chars[k].1);
                k += 1;
            }
            if !(k < n && chars[k].1 == '/') {
                norm.push('/');
                norm.push_str(&den);
                j = k;
            }
        } else {
            // decimal part
            if j + 1 < n && chars[j].1 == '.' && chars[j + 1].1.is_ascii_digit() {
                norm.push('.');
                j += 1;
                while j < n && chars[j].1.is_ascii_digit() {
                    norm.push(chars[j].1);
                    j += 1;
                }
            }
            // scientific notation 1.5e-3 / 2E6
            if j < n && (chars[j].1 == 'e' || chars[j].1 == 'E') {
                let mut k = j + 1;
                let mut exp_sign = "";
                if k < n && (chars[k].1 == '-' || chars[k].1 == '−' || chars[k].1 == '+') {
                    exp_sign = if chars[k].1 == '+' { "+" } else { "-" };
                    k += 1;
                }
                if k < n && chars[k].1.is_ascii_digit() {
                    norm.push('e');
                    norm.push_str(exp_sign);
                    while k < n && chars[k].1.is_ascii_digit() {
                        norm.push(chars[k].1);
                        k += 1;
                    }
                    j = k;
                }
            }
        }
        // range tail: 10-20, 10–20 (kept as one claim so splitting a
        // range is detected); a hyphen before a word is not a range.
        let mut end = j;
        if j + 1 < n
            && matches!(chars[j].1, '-' | '–' | '—')
            && chars[j + 1].1.is_ascii_digit()
            && !norm.contains('/')
        {
            let mut k = j + 1;
            let mut tail = String::new();
            while k < n
                && (chars[k].1.is_ascii_digit()
                    || (chars[k].1 == '.' && k + 1 < n && chars[k + 1].1.is_ascii_digit()))
            {
                tail.push(chars[k].1);
                k += 1;
            }
            norm.push('-');
            norm.push_str(&tail);
            end = k;
        }
        // percent / unit suffix (attached or single-space separated)
        if end < n && chars[end].1 == '%' {
            norm.push('%');
            end += 1;
        } else {
            let mut u = end;
            if u < n && chars[u].1 == ' ' {
                u += 1;
            }
            // longest unit match at u, word-boundary after it
            let rest: String = chars[u..].iter().take(6).map(|&(_, ch)| ch).collect();
            let rest_lower = rest.to_lowercase();
            let mut best: Option<&str> = None;
            for unit in UNITS {
                if rest_lower.starts_with(unit) {
                    let after = u + unit.chars().count();
                    let boundary = after >= n || !chars[after].1.is_alphabetic();
                    // single-letter units must be attached or clearly
                    // spaced units, not the start of the next word
                    if boundary && best.map(|b| unit.len() > b.len()).unwrap_or(true) {
                        best = Some(unit);
                    }
                }
            }
            if let Some(unit) = best {
                // avoid eating "5 a" (article) / "5 h" prose: single
                // letter units only when attached or uppercase-ish
                // context is ambiguous; require attachment for a/l.
                let attached = u == end;
                if unit.len() > 1 || attached || !matches!(unit, "a" | "l") {
                    norm.push(' ');
                    norm.push_str(unit);
                    end = u + unit.chars().count();
                }
            }
        }
        let _ = bpos;
        if norm.len() > 160 {
            let total = norm.len();
            let mut cut = 120.min(norm.len());
            while cut > 0 && !norm.is_char_boundary(cut) { cut -= 1; }
            norm.truncate(cut);
            norm.push_str(&format!("[{total} chars]"));
        }
        out.push((byte_at(start), byte_at(end), norm));
        i = end.max(start + 1);
    }
    out
}

/// Normalised numeric claims only (sign + value + unit).
pub fn extract_numeric_claims(text: &str) -> Vec<String> {
    numeric_claims(text).into_iter().map(|(_, _, s)| s).collect()
}

fn normalize_eq(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| if c == '−' { '-' } else { c })
        .collect()
}

/// Equations: LaTeX spans ($..$, $$..$$, \(..\), \[..\], environments)
/// and lines/segments with a relation (=, ≤, ≥, ≠, ≈, ⇒) involving
/// math symbols, variables or operators. Normalised by removing
/// whitespace, so reflowing an equation is fine but changing a term
/// is detected.
pub fn extract_equations(text: &str) -> Vec<String> {
    // Fast path: no relation symbol and no math delimiter means no
    // equations. This is the common huge-input case (CSV, prose
    // line) where the full scan built a Vec<char> of the document.
    if !text.bytes().any(|b| matches!(b, b'=' | b'$'))
        && !text.contains(['\u{2264}', '\u{2265}', '\u{2260}',
                            '\u{2248}', '\u{21d2}', '\u{21d4}'])
        && !text.contains("\\(") && !text.contains("\\[")
    {
        return Vec::new();
    }
    // Chunk at line boundaries so the scanner's Vec<char> stays
    // bounded; a single huge line is split at sentence/semicolon
    // boundaries. LaTeX spans crossing a chunk boundary are the
    // only loss, and both preservation sides chunk the same way.
    const CORE: usize = 64 * 1024;
    if text.len() <= CORE * 2 {
        return extract_equations_scan(text);
    }
    let mut out = Vec::new();
    let mut start = 0usize;
    while start < text.len() {
        let mut end = (start + CORE).min(text.len());
        if end < text.len() {
            // prefer last newline in the second half of the window
            let window = &text[start..end];
            end = match window.rfind('\n') {
                Some(pos) if pos > CORE / 2 => start + pos + 1,
                _ => {
                    let mut e = end;
                    while e < text.len() && !text.is_char_boundary(e) {
                        e += 1;
                    }
                    e
                }
            };
        }
        out.extend(extract_equations_scan(&text[start..end]));
        start = end;
    }
    out
}

fn extract_equations_scan(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // LaTeX spans first; remember their ranges to avoid double count
    let mut latex_ranges: Vec<(usize, usize)> = Vec::new();
    for (open, close) in [("$$", "$$"), ("\\[", "\\]"), ("\\(", "\\)"), ("$", "$")] {
        let mut from = 0usize;
        while let Some(rel) = text[from..].find(open) {
            let s = from + rel;
            if latex_ranges.iter().any(|&(a, b)| s >= a && s < b) {
                from = s + open.len();
                continue;
            }
            let inner_start = s + open.len();
            match text[inner_start..].find(close) {
                Some(rel2) if rel2 > 0 && rel2 < 2000 => {
                    let e = inner_start + rel2 + close.len();
                    let inner = &text[inner_start..inner_start + rel2];
                    if inner.chars().any(|c| c.is_alphanumeric()) {
                        out.push(normalize_eq(inner));
                        latex_ranges.push((s, e));
                    }
                    from = e;
                }
                _ => break,
            }
        }
    }
    // Equation cores around relation symbols, so an equation inside
    // a sentence ("For f(x) = x^2, the derivative...") is tracked
    // as itself, not as the whole sentence.
    {
        let chars: Vec<char> = text.chars().collect();
        let math_char = |c: char| {
            c.is_alphanumeric() || MATH_SYMBOLS.contains(c)
                || matches!(c, '^' | '_' | '(' | ')' | '[' | ']' | '{' | '}'
                    | '+' | '-' | '−' | '*' | '/' | '.' | ',' | '|' | '!' | '\'')
        };
        for (idx, &c) in chars.iter().enumerate() {
            if !matches!(c, '=' | '≤' | '≥' | '≠' | '≈') {
                continue;
            }
            let mut lo = idx;
            while lo > 0 {
                let prev = chars[lo - 1];
                if math_char(prev) {
                    lo -= 1;
                } else if prev == ' ' && lo > 1 && math_char(chars[lo - 2]) {
                    lo -= 1;
                } else {
                    break;
                }
                if idx - lo > 80 { break; }
            }
            let mut hi = idx + 1;
            while hi < chars.len() {
                let next = chars[hi];
                if math_char(next) {
                    hi += 1;
                } else if next == ' ' && hi + 1 < chars.len() && math_char(chars[hi + 1]) {
                    hi += 1;
                } else {
                    break;
                }
                if hi - idx > 80 { break; }
            }
            let core: String = chars[lo..hi].iter().collect();
            let core = core.trim().trim_matches(|ch| matches!(ch, ',' | '.' | '|' | '(' | ')'));
            let symbolic = core.chars().any(|ch| ch.is_ascii_digit() || MATH_SYMBOLS.contains(ch))
                || core.split('=').any(|side| side.trim().chars().count() <= 3);
            // prose "the result = good" has long alphabetic sides
            let prose = core.split(['=', '≤', '≥', '≠', '≈']).any(|side| {
                side.split_whitespace().filter(|w| w.chars().count() > 3
                    && w.chars().all(|ch| ch.is_alphabetic())).count() >= 2
            });
            if symbolic && !prose && core.chars().count() >= 3 {
                let norm = normalize_eq(core);
                out.push(norm);
            }
        }
    }
    for line in text.lines() {
        for seg in line.split([';', '。']) {
            let t = seg.trim();
            if t.len() < 3 || t.len() > 400 {
                continue;
            }
            let has_relation = t.chars().any(|c| matches!(c, '=' | '≤' | '≥' | '≠' | '≈' | '⇒' | '⇔'));
            if !has_relation {
                continue;
            }
            let mathy = t.chars().any(|c| MATH_SYMBOLS.contains(c))
                || t.chars().any(|c| matches!(c, '^' | '_' | '/' | '*' | '+' | '(' | ')'))
                || t.split('=').all(|side| {
                    let side = side.trim();
                    side.chars().count() <= 12
                        && side.chars().any(|c| c.is_alphabetic())
                });
            // prose "the result = good" is not an equation: require a
            // digit, math symbol or short symbolic side
            let symbolic = t.chars().any(|c| c.is_ascii_digit() || MATH_SYMBOLS.contains(c))
                || t.split('=').any(|side| side.trim().chars().count() <= 3);
            if mathy && symbolic {
                let norm = normalize_eq(t.trim_matches(|c| matches!(c, '|' | '#' | '>' | '-')));
                let covered = out.iter().any(|core| norm.contains(core.as_str()));
                if !norm.is_empty() && !covered && !out.contains(&norm) {
                    out.push(norm);
                }
            }
        }
    }
    out
}

/// Sentences carrying negation/exception meaning, normalised.
/// Streaming single pass: the old version split the whole document
/// into sentence Strings, lowercased each, and re-split it once
/// per negation word (~30x) — a major cost on 500k-row inputs.
/// Sentence text retained is capped at 600 chars (consistent on
/// both sides of a preservation comparison).
pub fn extract_negations(text: &str) -> Vec<String> {
    fn is_negation_word(w: &str) -> bool {
        matches!(w,
            "not" | "no" | "never" | "none" | "neither" | "nor"
            | "cannot" | "can't" | "won't" | "don't" | "doesn't"
            | "didn't" | "isn't" | "aren't" | "wasn't" | "weren't"
            | "mustn't" | "shouldn't" | "without" | "except"
            | "unless" | "forbidden" | "prohibited" | "disallowed"
            | "excluded" | "excludes" | "exception" | "fail"
            | "fails" | "invalid" | "illegal")
    }
    let mut out = Vec::new();
    let mut sentence = String::new();
    let mut word = String::new();
    let mut prev_word = String::new();
    let mut hit = false;
    let mut prev_char: Option<char> = None;
    let mut chars = text.chars().peekable();
    // flush current word into the negation check
    macro_rules! flush_word {
        () => {
            if !word.is_empty() {
                if is_negation_word(&word)
                    || (prev_word == "only" && word == "if")
                    || (prev_word == "no" && word == "longer")
                {
                    hit = true;
                }
                prev_word = std::mem::take(&mut word);
            }
        };
    }
    macro_rules! flush_sentence {
        () => {
            flush_word!();
            if hit {
                let norm = sentence.to_lowercase()
                    .split_whitespace().collect::<Vec<_>>().join(" ");
                let norm = norm.trim_matches(
                    |c| matches!(c, '#' | '>' | '-' | '*' | '|'))
                    .trim().to_string();
                if norm.len() >= 8 {
                    out.push(norm);
                }
            }
            sentence.clear();
            prev_word.clear();
            hit = false;
        };
    }
    while let Some(c) = chars.next() {
        if sentence.len() < 600 {
            sentence.push(c);
        }
        if c.is_alphanumeric() || c == '\'' {
            if word.len() < 24 {
                word.extend(c.to_lowercase());
            }
        } else {
            flush_word!();
        }
        if matches!(c, '.' | '!' | '?' | '\n') {
            // decimal point inside a number is not a boundary
            let decimal = c == '.'
                && prev_char.map(|p| p.is_ascii_digit()).unwrap_or(false)
                && chars.peek().map(|n| n.is_ascii_digit()).unwrap_or(false);
            if !decimal {
                flush_sentence!();
            }
        }
        prev_char = Some(c);
    }
    flush_sentence!();
    let _ = hit;
    out
}

pub fn split_sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut prev: Option<char> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        cur.push(c);
        if matches!(c, '.' | '!' | '?' | '\n') {
            // decimal point inside a number is not a boundary
            if c == '.'
                && prev.map(|p| p.is_ascii_digit()).unwrap_or(false)
                && chars.peek().map(|n| n.is_ascii_digit()).unwrap_or(false)
            {
                prev = Some(c);
                continue;
            }
            let t = cur.trim().trim_matches(['#', '>', '-', '*', '|'])
                .trim().to_string();
            if t.len() >= 3 {
                out.push(t);
            }
            cur.clear();
        }
        prev = Some(c);
    }
    let t = cur.trim().to_string();
    if t.len() >= 3 {
        out.push(t);
    }
    out
}

/// Markdown-table cells (separator row excluded), trimmed.
pub fn extract_table_cells(text: &str) -> Vec<String> {
    let mut cells = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0usize;
    while i < lines.len() {
        let is_header = lines[i].trim_start().starts_with('|')
            && i + 1 < lines.len()
            && lines[i + 1].contains("---")
            && lines[i + 1].trim_start().starts_with('|');
        if is_header {
            let mut j = i;
            while j < lines.len() && lines[j].trim_start().starts_with('|') {
                if !lines[j].contains("---") {
                    for cell in lines[j].trim().trim_matches('|').split('|') {
                        let cell = cell.trim().replace("\\|", "|");
                        if !cell.is_empty() {
                            cells.push(cell);
                        }
                    }
                }
                j += 1;
            }
            i = j;
        } else {
            i += 1;
        }
    }
    cells
}

/// Fenced code blocks and inline code spans, exact text.
pub fn extract_code_spans(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_fence = false;
    let mut buf = String::new();
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            if in_fence {
                out.push(buf.trim_end().to_string());
                buf.clear();
                in_fence = false;
            } else {
                in_fence = true;
            }
            continue;
        }
        if in_fence {
            buf.push_str(line);
            buf.push('\n');
        }
    }
    if in_fence && !buf.trim().is_empty() {
        out.push(buf.trim_end().to_string());
    }
    // inline code (outside fences is approximated: backtick pairs on
    // lines that are not fence markers)
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            continue;
        }
        let mut rest = line;
        while let Some(s) = rest.find('`') {
            let after = &rest[s + 1..];
            match after.find('`') {
                Some(e) if e > 0 && e < 200 => {
                    out.push(after[..e].to_string());
                    rest = &after[e + 1..];
                }
                _ => break,
            }
        }
    }
    out
}

/// Detect protected spans with byte ranges. Overlapping spans of
/// different kinds are all reported (a number inside an equation is
/// both); callers that need a partition should use
/// `line_is_protected` / section-level checks.
pub fn detect_protected(text: &str) -> Vec<ProtectedSpan> {
    let mut spans: Vec<ProtectedSpan> = Vec::new();
    // fenced code
    let mut offset = 0usize;
    let mut fence_start: Option<usize> = None;
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with("```") {
            match fence_start {
                None => fence_start = Some(offset),
                Some(s) => {
                    let e = offset + line.len();
                    spans.push(ProtectedSpan {
                        kind: ProtectedKind::Code,
                        start: s,
                        end: e,
                        text: text[s..e].to_string(),
                    });
                    fence_start = None;
                }
            }
        }
        offset += line.len();
    }
    if let Some(s) = fence_start {
        spans.push(ProtectedSpan {
            kind: ProtectedKind::Code,
            start: s,
            end: text.len(),
            text: text[s..].to_string(),
        });
    }
    // markdown tables
    let lines: Vec<&str> = text.lines().collect();
    let mut line_offsets: Vec<usize> = Vec::with_capacity(lines.len());
    {
        let mut o = 0usize;
        for l in text.split_inclusive('\n') {
            line_offsets.push(o);
            o += l.len();
        }
        while line_offsets.len() < lines.len() {
            line_offsets.push(text.len());
        }
    }
    let mut i = 0usize;
    while i < lines.len() {
        if lines[i].trim_start().starts_with('|')
            && i + 1 < lines.len()
            && lines[i + 1].contains("---")
        {
            let mut j = i;
            while j < lines.len() && lines[j].trim_start().starts_with('|') {
                j += 1;
            }
            let s = line_offsets[i];
            let e = if j < line_offsets.len() { line_offsets[j] } else { text.len() };
            spans.push(ProtectedSpan {
                kind: ProtectedKind::Table,
                start: s,
                end: e,
                text: text[s..e].to_string(),
            });
            i = j;
        } else {
            i += 1;
        }
    }
    // numeric claims
    for (s, e, norm) in numeric_claims(text) {
        spans.push(ProtectedSpan {
            kind: ProtectedKind::NumberUnit,
            start: s,
            end: e,
            text: norm,
        });
    }
    // math / negation lines (line granularity: transforms work on lines)
    let mut o = 0usize;
    for line in text.split_inclusive('\n') {
        let t = line.trim();
        if !t.is_empty() {
            if line_has_math(t) {
                spans.push(ProtectedSpan {
                    kind: ProtectedKind::Math,
                    start: o,
                    end: o + line.len(),
                    text: t.to_string(),
                });
            }
            if !extract_negations(t).is_empty() {
                spans.push(ProtectedSpan {
                    kind: ProtectedKind::Negation,
                    start: o,
                    end: o + line.len(),
                    text: t.to_string(),
                });
            }
        }
        o += line.len();
    }
    spans.sort_by_key(|s| (s.start, s.end));
    spans
}

pub fn line_has_math(line: &str) -> bool {
    if line.contains('$') || line.contains("\\(") || line.contains("\\[") {
        return true;
    }
    let symbols = line.chars().filter(|c| MATH_SYMBOLS.contains(*c)).count();
    if symbols >= 2 {
        return true;
    }
    if symbols >= 1 && line.chars().any(|c| matches!(c, '=' | '<' | '>' | '^' | '_')) {
        return true;
    }
    // plain equation x^2 + y^2 = r^2 / f(x) = 3x + 1
    line.contains('=')
        && line.chars().any(|c| c.is_ascii_digit())
        && line.chars().any(|c| matches!(c, '^' | '_' | '*' | '/' | '('))
}

pub fn line_is_protected(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() {
        return false;
    }
    if t.starts_with("```") || t.starts_with('|') || t.contains('`') {
        return true;
    }
    // One cheap scan first: only pay for the numeric-claim scanner
    // when a digit exists, and for math checks when a symbol or
    // relation exists. (This runs per line in several transforms.)
    let mut has_digit = false;
    let mut has_math_symbol = false;
    for c in t.chars() {
        if c.is_ascii_digit() {
            has_digit = true;
        } else if !c.is_ascii() && MATH_SYMBOLS.contains(c) {
            has_math_symbol = true;
            break;
        }
    }
    if has_math_symbol || line_has_math(t) {
        return true;
    }
    if has_digit && !numeric_claims(t).is_empty() {
        return true;
    }
    !extract_negations(t).is_empty()
}

/// Count protected spans without materialising them (the
/// preservation report only needs the count; `detect_protected`
/// clones every span's text, which on a 500k-row table is the
/// whole document again).
pub fn count_protected_spans(text: &str) -> usize {
    let mut count = 0usize;
    let mut in_fence = false;
    let mut in_table = false;
    let mut prev_was_table_header_candidate = false;
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with("```") {
            if in_fence {
                count += 1;
            }
            in_fence = !in_fence;
            prev_was_table_header_candidate = false;
            continue;
        }
        if in_fence {
            continue;
        }
        if t.starts_with('|') {
            if prev_was_table_header_candidate && line.contains("---") {
                count += 1; // one table span
                in_table = true;
            }
            prev_was_table_header_candidate = !in_table;
        } else {
            in_table = false;
            prev_was_table_header_candidate = false;
        }
        if !t.is_empty() {
            if line_has_math(t) {
                count += 1;
            }
            if !extract_negations(t).is_empty() {
                count += 1;
            }
        }
    }
    if in_fence {
        count += 1;
    }
    count + numeric_claims(text).len()
}

pub fn contains_protected(text: &str) -> bool {
    text.lines().any(line_is_protected)
}

/// Common LaTeX -> Unicode rendering, for representation candidates.
/// Only adopted when the caller explicitly allows protected-content
/// changes; it is a rendering change, not a lossless transform.
pub fn latex_to_unicode(text: &str) -> String {
    const MAP: &[(&str, &str)] = &[
        ("\\alpha", "α"), ("\\beta", "β"), ("\\gamma", "γ"), ("\\delta", "δ"),
        ("\\epsilon", "ε"), ("\\theta", "θ"), ("\\lambda", "λ"), ("\\mu", "μ"),
        ("\\pi", "π"), ("\\sigma", "σ"), ("\\phi", "φ"), ("\\omega", "ω"),
        ("\\Delta", "Δ"), ("\\Sigma", "Σ"), ("\\Omega", "Ω"), ("\\infty", "∞"),
        ("\\int", "∫"), ("\\sum", "∑"), ("\\prod", "∏"), ("\\partial", "∂"),
        ("\\nabla", "∇"), ("\\leq", "≤"), ("\\le", "≤"), ("\\geq", "≥"),
        ("\\ge", "≥"), ("\\neq", "≠"), ("\\ne", "≠"), ("\\approx", "≈"),
        ("\\pm", "±"), ("\\times", "×"), ("\\div", "÷"), ("\\cdot", "·"),
        ("\\in", "∈"), ("\\forall", "∀"), ("\\exists", "∃"),
        ("\\Rightarrow", "⇒"), ("\\rightarrow", "→"), ("\\to", "→"),
        ("\\leftarrow", "←"), ("\\subset", "⊂"), ("\\subseteq", "⊆"),
        ("\\cup", "∪"), ("\\cap", "∩"), ("\\emptyset", "∅"),
        ("\\sqrt", "√"), ("\\hat", "^"), ("\\bar", "¯"),
    ];
    let mut out = text.to_string();
    // \frac{a}{b} -> (a)/(b), innermost-ish by repeated passes
    for _ in 0..8 {
        let Some(pos) = out.find("\\frac{") else { break };
        let rest = &out[pos + 6..];
        let Some(close1) = matching_brace(rest) else { break };
        let num = &rest[..close1];
        let after = &rest[close1 + 1..];
        if !after.starts_with('{') {
            break;
        }
        let Some(close2) = matching_brace(&after[1..]) else { break };
        let den = &after[1..1 + close2];
        let replacement = format!("({num})/({den})");
        let total_len = 6 + close1 + 1 + 1 + close2 + 1;
        out.replace_range(pos..pos + total_len, &replacement);
    }
    for (from, to) in MAP {
        out = out.replace(from, to);
    }
    // strip math delimiters and simple braces: $x^{2}$ -> x^2, _{0} -> _0
    out = out.replace("$$", "").replace("\\[", "").replace("\\]", "")
        .replace("\\(", "").replace("\\)", "").replace('$', "");
    let mut cleaned = String::with_capacity(out.len());
    let mut chars = out.chars().peekable();
    while let Some(c) = chars.next() {
        if (c == '^' || c == '_') && chars.peek() == Some(&'{') {
            cleaned.push(c);
            chars.next();
            for inner in chars.by_ref() {
                if inner == '}' {
                    break;
                }
                cleaned.push(inner);
            }
        } else {
            cleaned.push(c);
        }
    }
    cleaned
}

fn matching_brace(s: &str) -> Option<usize> {
    let mut depth = 1usize;
    for (i, c) in s.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_claims_sign_unit_percent_scientific() {
        let claims = extract_numeric_claims(
            "temp -2.5 °C, mass 1,234 kg, score 87.5%, rate 1.5e-3 m/s, ratio 3/4, fee Rs 500, range 10-20 min, code MT1003, year 2026");
        for want in ["-2.5 °c", "1234 kg", "87.5%", "1.5e-3 m/s", "3/4", "Rs500", "10-20 min"] {
            assert!(claims.iter().any(|c| c == want), "missing {want} in {claims:?}");
        }
        assert!(!claims.iter().any(|c| c == "1003"), "identifier number leaked: {claims:?}");
    }

    #[test]
    fn numeric_claims_trailing_thousands_no_panic() {
        // regression: old extractor indexed chars[j+4] when j+3 == len-1
        assert_eq!(extract_numeric_claims("total 1,234"), vec!["1234".to_string()]);
        assert_eq!(extract_numeric_claims("1,234"), vec!["1234".to_string()]);
    }

    #[test]
    fn equations_and_negations_detected() {
        let text = "For $f(x) = x^2$, f'(x) = 2x. The integral ∫₀^∞ e^(−x²) dx = √π/2.\n\
                    Students must not submit late work except with approval. \
                    This is not optional unless the dean agrees.";
        let eqs = extract_equations(text);
        assert!(eqs.iter().any(|e| e.contains("f(x)=x^2")), "{eqs:?}");
        assert!(eqs.iter().any(|e| e.contains('∫')), "{eqs:?}");
        let negs = extract_negations(text);
        assert_eq!(negs.len(), 2, "{negs:?}");
        assert!(line_is_protected("Do not divide by zero."));
        assert!(!line_is_protected("The library opens in the morning."));
    }

    #[test]
    fn tables_and_code_detected() {
        let text = "| Topic | Marks |\n| --- | --- |\n| Integrals | 25 |\n\n```rust\nlet x = 1;\n```\nUse `cargo test` now.";
        assert_eq!(extract_table_cells(text), vec!["Topic", "Marks", "Integrals", "25"]);
        let code = extract_code_spans(text);
        assert!(code.iter().any(|c| c.contains("let x = 1;")), "{code:?}");
        assert!(code.iter().any(|c| c == "cargo test"), "{code:?}");
        let spans = detect_protected(text);
        assert!(spans.iter().any(|s| s.kind == ProtectedKind::Table));
        assert!(spans.iter().any(|s| s.kind == ProtectedKind::Code));
    }

    #[test]
    fn latex_to_unicode_common() {
        let out = latex_to_unicode("$\\alpha + \\frac{x}{y} \\leq \\sqrt{z}$ and $x^{2}$");
        assert!(out.contains('α') && out.contains("(x)/(y)") && out.contains('≤')
            && out.contains("√") && out.contains("x^2"), "{out}");
    }
    #[test]
    fn negations_phrases_and_chunked_numeric_claims() {
        let negs = extract_negations(
            "This is only if approved. It is no longer valid. \
             Students must not cheat. All good here.");
        assert_eq!(negs.len(), 3, "{negs:?}");
        // Chunked scanning (>128KB) matches whole-text scanning.
        let mut big = String::new();
        for i in 0..20000 {
            big.push_str(&format!(
                "Row {i} value {}.5 kg score {}% temp -{} C. ",
                i % 1000, i % 100, i % 40));
        }
        assert!(big.len() > 128 * 1024);
        let chunked = extract_numeric_claims(&big);
        let whole: Vec<String> = numeric_claims_scan(&big)
            .into_iter().map(|(_, _, n)| n).collect();
        assert_eq!(chunked, whole);
        // Equations fast path and count-only spans.
        assert!(extract_equations("a,b,c\n1,2,3\n").is_empty());
        let text = "| A | B |\n| --- | --- |\n| x | 5 |\n\n```\nlet a = 1;\n```\nDo not divide by 0.\n";
        assert!(count_protected_spans(text) >= 3);
        assert!(line_is_protected("value 42 kg"));
        assert!(!line_is_protected("the library opens in the morning"));
    }

}
