//! Typed completeness: `Complete | Incomplete(LossLedger)`.
//!
//! Council Step 1 (GREAT-COUNCIL-2026-12-19): warnings were droppable
//! strings, and every surface re-derived "incomplete" by substring
//! matching — a loss whose wording lacked the magic substring read
//! as success. This module is the single typed verdict every surface
//! (CLI / MCP / daemon JSON / WASM / UI) renders.
//!
//! Semantics: **Incomplete = the output does not fully satisfy the
//! source + request contract** — content lost, unread or outside the
//! extracted scope; budget forced omission or was exceeded; the run
//! was cancelled; input empty/skipped; evidence insufficient; the
//! archive unverifiable; warnings overflowed their cap. Notices that
//! lose nothing (masking disabled by request, OCR text used,
//! complete-corpus-fits, possible contradiction, table kept in
//! original form) stay in `warnings` and do NOT make Incomplete.
//!
//! Fail-closed migration boundary: `LossLedger::from_warnings`
//! classifies legacy/persisted warning strings. Known notices are
//! allowlisted, known prefixes map to categories, and anything
//! unrecognised becomes an `Unknown` loss event — new warning
//! wording can never silently read as Complete. Producers that can
//! emit typed events directly (ZIP accounting, extraction boundary,
//! modes) do so; the classifier is for boundaries where only strings
//! survived (persisted document warnings, goal warnings).

use crate::json::Value;

/// What kind of contract failure a loss event records. Serialised
/// as a stable snake_case code; consumers must not parse `detail`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LossCategory {
    PartialExtraction,
    MissingContent,
    CorruptContent,
    UnsupportedContent,
    UnextractedScope,
    OcrIncomplete,
    SanitizedContent,
    BudgetOmission,
    BoundViolation,
    Cancelled,
    EmptyInput,
    SkippedInput,
    InsufficientEvidence,
    WarningsOverflow,
    UnverifiableArchive,
    Unknown,
}

impl LossCategory {
    pub fn code(self) -> &'static str {
        match self {
            LossCategory::PartialExtraction => "partial_extraction",
            LossCategory::MissingContent => "missing_content",
            LossCategory::CorruptContent => "corrupt_content",
            LossCategory::UnsupportedContent => "unsupported_content",
            LossCategory::UnextractedScope => "unextracted_scope",
            LossCategory::OcrIncomplete => "ocr_incomplete",
            LossCategory::SanitizedContent => "sanitized_content",
            LossCategory::BudgetOmission => "budget_omission",
            LossCategory::BoundViolation => "bound_violation",
            LossCategory::Cancelled => "cancelled",
            LossCategory::EmptyInput => "empty_input",
            LossCategory::SkippedInput => "skipped_input",
            LossCategory::InsufficientEvidence => "insufficient_evidence",
            LossCategory::WarningsOverflow => "warnings_overflow",
            LossCategory::UnverifiableArchive => "unverifiable_archive",
            LossCategory::Unknown => "unknown",
        }
    }
}

/// One accounted loss. `lost`/`total`/`unit` are present only when
/// the producer actually counted (e.g. 1 of 2 content entries);
/// unknown stays unknown and is omitted from JSON, never invented.
#[derive(Clone, Debug, PartialEq)]
pub struct LossEvent {
    /// Stable machine code, e.g. `zip:crc-mismatch`,
    /// `zip:partial-loss`, `budget_omission`, `unknown_warning`.
    pub code: String,
    pub category: LossCategory,
    /// Human detail, identical to the warning string surfaces show.
    pub detail: String,
    pub lost: Option<usize>,
    pub total: Option<usize>,
    pub unit: Option<String>,
}

impl LossEvent {
    pub fn new(code: impl Into<String>, category: LossCategory,
               detail: impl Into<String>) -> LossEvent {
        LossEvent { code: code.into(), category, detail: detail.into(),
                    lost: None, total: None, unit: None }
    }
    pub fn counted(mut self, lost: usize, total: usize,
                   unit: impl Into<String>) -> LossEvent {
        self.lost = Some(lost);
        self.total = Some(total);
        self.unit = Some(unit.into());
        self
    }
    pub fn to_json(&self) -> Value {
        let mut pairs = vec![
            ("code", Value::s(self.code.clone())),
            ("category", Value::s(self.category.code())),
            ("detail", Value::s(self.detail.clone())),
        ];
        if let Some(lost) = self.lost {
            pairs.push(("lost", Value::n(lost as f64)));
        }
        if let Some(total) = self.total {
            pairs.push(("total", Value::n(total as f64)));
        }
        if let Some(unit) = &self.unit {
            pairs.push(("unit", Value::s(unit.clone())));
        }
        Value::obj(pairs)
    }
}

/// Bounded event list. Overflow is counted, never silent, and is
/// itself incompleteness.
pub const MAX_LEDGER_EVENTS: usize = 50;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LossLedger {
    pub events: Vec<LossEvent>,
    pub overflow: usize,
}

impl LossLedger {
    pub fn new() -> LossLedger { LossLedger::default() }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty() && self.overflow == 0
    }

    pub fn push(&mut self, event: LossEvent) {
        if self.events.len() < MAX_LEDGER_EVENTS {
            // Exact duplicates (same code+detail, e.g. a document
            // warning re-emitted through two paths) count once.
            if !self.events.iter().any(|e| e.code == event.code
                && e.detail == event.detail) {
                self.events.push(event);
            }
        } else {
            self.overflow += 1;
        }
    }

    pub fn merge(&mut self, other: LossLedger) {
        for event in other.events { self.push(event); }
        self.overflow += other.overflow;
    }

    /// Sum of counted losses where producers counted them.
    /// `None` when no event carries a count (unknown, not zero).
    pub fn counted_lost(&self) -> Option<(usize, usize)> {
        let mut lost = 0usize;
        let mut total = 0usize;
        let mut any = false;
        for e in &self.events {
            if let (Some(l), Some(t)) = (e.lost, e.total) {
                lost += l;
                total += t;
                any = true;
            }
        }
        if any { Some((lost, total)) } else { None }
    }

    /// Classify legacy/persisted warning strings. Fail-closed:
    /// unrecognised wording is an `Unknown` loss, never Complete.
    pub fn from_warnings(warnings: &[String]) -> LossLedger {
        let mut ledger = LossLedger::new();
        for w in warnings {
            if let Some(event) = classify_warning(w) {
                ledger.push(event);
            }
        }
        ledger
    }

    pub fn to_json(&self) -> Value {
        Value::obj(vec![
            ("status", Value::s(if self.is_empty() {
                "complete" } else { "incomplete" })),
            ("complete", Value::Bool(self.is_empty())),
            ("events", Value::Arr(
                self.events.iter().map(|e| e.to_json()).collect())),
            ("overflow", Value::n(self.overflow as f64)),
        ])
    }

    /// Machine-parseable one-liner for MCP/CLI footers:
    /// `completeness=complete` or
    /// `completeness=incomplete events=N overflow=M lost=L/T`.
    pub fn status_line(&self) -> String {
        if self.is_empty() {
            return "completeness=complete".to_string();
        }
        let mut s = format!(
            "completeness=incomplete events={} overflow={}",
            self.events.len(), self.overflow);
        if let Some((lost, total)) = self.counted_lost() {
            s.push_str(&format!(" lost={lost}/{total}"));
        }
        s
    }
}

/// The typed verdict. `Complete` carries no ledger by construction:
/// there is no way to represent "complete with losses".
#[derive(Clone, Debug, PartialEq)]
pub enum Completeness {
    Complete,
    Incomplete(LossLedger),
}

impl Default for Completeness {
    fn default() -> Self { Completeness::Complete }
}

impl Completeness {
    pub fn from_ledger(ledger: LossLedger) -> Completeness {
        if ledger.is_empty() { Completeness::Complete }
        else { Completeness::Incomplete(ledger) }
    }
    pub fn from_warnings(warnings: &[String]) -> Completeness {
        Completeness::from_ledger(LossLedger::from_warnings(warnings))
    }
    pub fn is_complete(&self) -> bool {
        matches!(self, Completeness::Complete)
    }
    pub fn ledger(&self) -> LossLedger {
        match self {
            Completeness::Complete => LossLedger::new(),
            Completeness::Incomplete(l) => l.clone(),
        }
    }
    pub fn merge(&mut self, other: Completeness) {
        let mut ledger = self.ledger();
        ledger.merge(other.ledger());
        *self = Completeness::from_ledger(ledger);
    }
    pub fn push(&mut self, event: LossEvent) {
        let mut ledger = self.ledger();
        ledger.push(event);
        *self = Completeness::from_ledger(ledger);
    }
    pub fn to_json(&self) -> Value { self.ledger().to_json() }
    pub fn status_line(&self) -> String { self.ledger().status_line() }
}

/// True when a warning string classifies as loss (not a notice).
/// Surfaces use this to decide which warnings must travel inside
/// the artifact itself (C1: completeness unavoidable).
pub fn is_loss_warning(w: &str) -> bool {
    classify_warning(w).is_some()
}

/// Notices that lose nothing. Allowlist is exact-prefix based and
/// deliberately short: adding a notice here is a claim that the
/// output is still complete, reviewed as such.
fn is_notice(w: &str) -> bool {
    w.starts_with("masking disabled")
        || w.starts_with("Complete corpus fits the budget")
        || w.starts_with("Possible contradiction:")
        || w.starts_with("markdown table conversion would lose cells; kept original")
        || w == "pdf: text from local OCR (no text layer)"
}

/// Parse `...: X of Y <unit> ...` counts from partial-loss style
/// warnings so persisted strings re-derive lost/total.
fn parse_counted(w: &str) -> Option<(usize, usize, String)> {
    // find " of " with a number immediately before it
    let bytes = w.as_bytes();
    let mut i = 0;
    while i + 4 < w.len() {
        if &bytes[i..i + 4] == b" of " {
            let mut start = i;
            while start > 0 && bytes[start - 1].is_ascii_digit() {
                start -= 1;
            }
            if start < i {
                if let Ok(lost) = w[start..i].parse::<usize>() {
                    let rest = &w[i + 4..];
                    let digits: usize = rest.chars()
                        .take_while(|c| c.is_ascii_digit())
                        .map(|c| c.len_utf8()).sum();
                    if digits > 0 {
                        if let Ok(total) = rest[..digits].parse::<usize>() {
                            let unit = rest[digits..].trim_start()
                                .split(|c: char| !c.is_ascii_alphabetic()
                                    && c != ' ')
                                .next().unwrap_or("")
                                .trim().to_string();
                            if total > 0 && lost <= total {
                                return Some((lost, total,
                                    if unit.is_empty() {
                                        "items".to_string()
                                    } else { unit }));
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }
    None
}

fn classify_warning(w: &str) -> Option<LossEvent> {
    if is_notice(w) { return None; }
    let lower = w.to_ascii_lowercase();
    let (code, category): (&str, LossCategory) =
        if w.contains("zip:partial-loss") {
            ("zip:partial-loss", LossCategory::PartialExtraction)
        } else if w.contains("zip:crc-mismatch") {
            ("zip:crc-mismatch", LossCategory::CorruptContent)
        } else if w.contains("zip:truncated") {
            ("zip:truncated", LossCategory::CorruptContent)
        } else if w.contains("zip:central-only") {
            ("zip:central-only", LossCategory::MissingContent)
        } else if w.contains("zip:local-only") {
            ("zip:local-only", LossCategory::UnverifiableArchive)
        } else if w.contains("zip:no-central-directory") {
            ("zip:no-central-directory", LossCategory::UnverifiableArchive)
        } else if w.contains("zip:header-mismatch") {
            ("zip:header-mismatch", LossCategory::CorruptContent)
        } else if w.contains("zip:encrypted") {
            ("zip:encrypted", LossCategory::UnsupportedContent)
        } else if w.contains("zip:unsupported-method") {
            ("zip:unsupported-method", LossCategory::UnsupportedContent)
        } else if w.contains("zip:zip64") {
            ("zip:zip64-unsupported", LossCategory::UnsupportedContent)
        } else if w.contains("zip:size-mismatch") {
            ("zip:size-mismatch", LossCategory::CorruptContent)
        } else if w.contains("warnings-overflow") {
            ("warnings_overflow", LossCategory::WarningsOverflow)
        } else if w.contains("ocr_missing") || w.contains("ocr_disabled")
            || w.contains("ocr_timeout") || w.contains("ocr:timeout")
            || w.contains("ocr:truncated") || w.contains("ocr:page-unreadable")
            || w.contains("ocr:deadline") || w.contains("no_ocr_text")
            || lower.contains("metadata only") {
            ("ocr_incomplete", LossCategory::OcrIncomplete)
        } else if w.contains("no extractable text") {
            ("empty_input", LossCategory::EmptyInput)
        } else if w.starts_with("skipped") || w.contains("WARNING skipped")
            || w.contains("not indexed") {
            ("skipped_input", LossCategory::SkippedInput)
        } else if lower.contains("cancelled") {
            ("cancelled", LossCategory::Cancelled)
        } else if w.contains("INSUFFICIENT EVIDENCE")
            || w.contains("INCOMPLETE CONVERSION")
            || w.starts_with("Nothing indexed")
            || w.starts_with("No evidence matched")
            || w.starts_with("Nothing new for this goal") {
            ("insufficient_evidence", LossCategory::InsufficientEvidence)
        } else if w.contains("CONVERSION OVER BUDGET")
            || w.contains("BUDGET TOO SMALL")
            || lower.contains("truncated to fit")
            || lower.contains("omitting/truncating")
            || w.starts_with("Delta session:")
            || lower.contains("below the 200-token minimum")
            || lower.contains("below 200 tokens") {
            ("budget_omission", LossCategory::BudgetOmission)
        } else if w.contains("BUDGET EXCEEDED")
            || lower.contains("exceeds budget")
            || lower.contains("upper bound") && lower.contains("exceeds") {
            ("bound_violation", LossCategory::BoundViolation)
        } else if lower.contains("replacement/control/private-use")
            || lower.contains("had no unicode mapping")
            || lower.contains("glyphs") && lower.contains("dropped") {
            ("sanitized_content", LossCategory::SanitizedContent)
        } else if lower.contains("preservation") && lower.contains("damaged") {
            ("preservation_damaged", LossCategory::PartialExtraction)
        } else if w.starts_with("pdf:") {
            // PDF degradation warnings (fallback, unreliable layer,
            // uncertain math): extraction is not provably complete.
            ("pdf_degraded", LossCategory::PartialExtraction)
        } else if lower.contains("incomplete") || lower.contains("partial") {
            ("partial_extraction", LossCategory::PartialExtraction)
        } else {
            // Fail closed: unrecognised warning wording is loss
            // until a human classifies it as a notice above.
            ("unknown_warning", LossCategory::Unknown)
        };
    let mut event = LossEvent::new(code, category, w.to_string());
    // Only partial-loss wording counts lost/total; other "X of Y"
    // phrasing (goal terms matched, glyphs) is not a loss count.
    if code == "zip:partial-loss" {
        if let Some((lost, total, unit)) = parse_counted(w) {
            event = event.counted(lost, total, unit);
        }
    }
    Some(event)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ledger(warnings: &[&str]) -> LossLedger {
        LossLedger::from_warnings(
            &warnings.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn notices_do_not_make_incomplete() {
        for w in [
            "masking disabled by request: secrets/PII are NOT removed",
            "Complete corpus fits the budget (100 of 200 content tokens): preserved complete in source order, no selection omissions.",
            "Possible contradiction: A says 5, B says 7",
            "markdown table conversion would lose cells; kept original tables",
            "pdf: text from local OCR (no text layer)",
        ] {
            assert!(ledger(&[w]).is_empty(), "notice classified as loss: {w}");
        }
        assert_eq!(Completeness::from_warnings(&[]), Completeness::Complete);
    }

    #[test]
    fn unknown_warning_fails_closed() {
        let l = ledger(&["some brand new degradation nobody classified"]);
        assert!(!l.is_empty());
        assert_eq!(l.events[0].category, LossCategory::Unknown);
        assert!(l.status_line().starts_with("completeness=incomplete"));
    }

    #[test]
    fn partial_loss_counts_parse() {
        let l = ledger(&["zip:partial-loss: slides: 1 of 2 content entries could NOT be read (ppt/slides/slide2.xml [zip:encrypted]); extracted text is INCOMPLETE"]);
        assert_eq!(l.events.len(), 1);
        assert_eq!(l.events[0].lost, Some(1));
        assert_eq!(l.events[0].total, Some(2));
        assert_eq!(l.counted_lost(), Some((1, 2)));
        assert!(l.status_line().contains("lost=1/2"), "{}", l.status_line());
        let json = l.to_json().to_string_compact();
        assert!(json.contains("\"status\":\"incomplete\""), "{json}");
        assert!(json.contains("\"lost\":1"), "{json}");
    }

    #[test]
    fn loss_categories_classify() {
        let cases: &[(&str, LossCategory)] = &[
            ("removed 3 replacement/control/private-use characters from extracted text",
             LossCategory::SanitizedContent),
            ("no extractable text in empty.md: input is empty",
             LossCategory::EmptyInput),
            ("budget 300 enforced by omitting/truncating material (4 omitted-section entries)",
             LossCategory::BudgetOmission),
            ("optimization cancelled; output is the last completed stage",
             LossCategory::Cancelled),
            ("INSUFFICIENT EVIDENCE: only 1 of 5 goal terms matched",
             LossCategory::InsufficientEvidence),
            ("WARNING warnings-overflow: 5 more warning(s) not listed",
             LossCategory::WarningsOverflow),
            ("deck.pptx: indexed from embedded metadata only — ocr_timeout: killed",
             LossCategory::OcrIncomplete),
            ("skipped_empty: a.txt is empty (0 bytes), not indexed",
             LossCategory::SkippedInput),
        ];
        for (w, cat) in cases {
            let l = ledger(&[w]);
            assert_eq!(l.events.len(), 1, "{w}");
            assert_eq!(l.events[0].category, *cat, "{w}");
        }
    }

    #[test]
    fn ledger_cap_overflow_is_incomplete_and_counted() {
        let mut l = LossLedger::new();
        for i in 0..(MAX_LEDGER_EVENTS + 7) {
            l.push(LossEvent::new("x", LossCategory::Unknown,
                                  format!("loss {i}")));
        }
        assert_eq!(l.events.len(), MAX_LEDGER_EVENTS);
        assert_eq!(l.overflow, 7);
        assert!(!l.is_empty());
        // duplicates count once
        let mut l2 = LossLedger::new();
        let e = LossEvent::new("zip:partial-loss",
            LossCategory::PartialExtraction, "same detail");
        l2.push(e.clone());
        l2.push(e);
        assert_eq!(l2.events.len(), 1);
    }
}
