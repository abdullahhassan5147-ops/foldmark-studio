//! Foldmark for Android and the browser: the same Rust core, compiled to
//! WebAssembly, behind a tiny manual C ABI (no wasm-bindgen, no JS deps).
//!
//! JS side protocol:
//!   const ptr = fm_alloc(len); write bytes into memory; call a function;
//!   read the JSON result from fm_result_ptr()/fm_result_len().
//!
//! Everything runs on-device. Nothing is uploaded anywhere.

use foldmark_core::json::Value;
use foldmark_core::extract::mask_secrets;
use foldmark_core::{citation, loss::Completeness, GoalOptions, Index};
use std::sync::Mutex;

static INDEX: Mutex<Option<Index>> = Mutex::new(None);
static RESULT: Mutex<Vec<u8>> = Mutex::new(Vec::new());

fn with_index<R>(f: impl FnOnce(&mut Index) -> R) -> R {
    let mut guard = INDEX.lock().unwrap();
    let index = guard.get_or_insert_with(Index::new);
    f(index)
}

fn set_result(text: String) -> i32 {
    let mut guard = RESULT.lock().unwrap();
    *guard = text.into_bytes();
    guard.len() as i32
}

unsafe fn read_str(ptr: *const u8, len: usize) -> String {
    if ptr.is_null() || len == 0 {
        return String::new();
    }
    let bytes = std::slice::from_raw_parts(ptr, len);
    String::from_utf8_lossy(bytes).into_owned()
}

unsafe fn read_bytes(ptr: *const u8, len: usize) -> Vec<u8> {
    if ptr.is_null() || len == 0 {
        return Vec::new();
    }
    std::slice::from_raw_parts(ptr, len).to_vec()
}

/// Allocate `len` bytes in WASM memory for JS to write into.
#[no_mangle]
pub extern "C" fn fm_alloc(len: usize) -> *mut u8 {
    // Exact-length boxed slice: fm_dealloc reconstructs the identical
    // layout. (with_capacity may over-allocate; freeing with a smaller
    // capacity than allocated is UB.)
    let buf = vec![0u8; len.max(1)].into_boxed_slice();
    Box::leak(buf).as_mut_ptr()
}

/// Free a buffer from fm_alloc.
#[no_mangle]
pub unsafe extern "C" fn fm_dealloc(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        drop(Box::from_raw(std::slice::from_raw_parts_mut(ptr, len.max(1))));
    }
}

/// Pointer to the last JSON result.
#[no_mangle]
pub extern "C" fn fm_result_ptr() -> *const u8 {
    RESULT.lock().unwrap().as_ptr()
}

/// Length of the last JSON result.
#[no_mangle]
pub extern "C" fn fm_result_len() -> usize {
    RESULT.lock().unwrap().len()
}

/// Clear the whole index.
#[no_mangle]
pub extern "C" fn fm_reset() {
    *INDEX.lock().unwrap() = Some(Index::new());
}

/// Add a document from raw file bytes (PDF/DOCX/XLSX/text/code/...).
/// Returns chunks indexed; result JSON has the running totals.
#[no_mangle]
pub unsafe extern "C" fn fm_add_document(
    name_ptr: *const u8,
    name_len: usize,
    data_ptr: *const u8,
    data_len: usize,
) -> i32 {
    let name = read_str(name_ptr, name_len);
    let bytes = read_bytes(data_ptr, data_len);
    // B1-c: partial extraction must not collapse to bare counts.
    // Warnings (zip:partial-loss etc.) and hard-failure reasons
    // travel in the result JSON; partial documents are indexed
    // with warnings stored, failures name why added_chunks is 0.
    let (chunks, documents, total_chunks, tokens, warnings) =
        with_index(|index| {
            let (added, warnings) =
                index.add_document_bytes_with_warnings(&name, &bytes);
            (added, index.documents.len(), index.chunks.len(),
             index.total_tokens(), warnings)
        });
    set_result(
        Value::obj(vec![
            ("added_chunks", Value::n(chunks as f64)),
            ("documents", Value::n(documents as f64)),
            ("chunks", Value::n(total_chunks as f64)),
            ("tokens", Value::n(tokens as f64)),
            ("warnings", Value::Arr(
                warnings.iter().map(|w| Value::s(mask_secrets(w))).collect())),
            ("completeness",
                Completeness::from_warnings(&warnings).to_json()),
        ])
        .to_string_compact(),
    )
}

/// Index status as JSON.
#[no_mangle]
pub extern "C" fn fm_status() -> i32 {
    let json = with_index(|index| {
        let docs: Vec<Value> = index
            .documents
            .iter()
            .map(|d| {
                Value::obj(vec![
                    ("title", Value::s(mask_secrets(&d.title))),
                    ("path", Value::s(mask_secrets(&d.path))),
                    ("kind", Value::s(d.kind.clone())),
                    ("chunks", Value::n(d.chunk_ids.len() as f64)),
                    ("tokens", Value::n(d.tokens as f64)),
                    ("warnings", Value::Arr(
                        d.warnings.iter().map(|w| Value::s(mask_secrets(w))).collect())),
                    ("completeness", d.completeness().to_json()),
                ])
            })
            .collect();
        let mut top = Completeness::Complete;
        for d in &index.documents { top.merge(d.completeness()); }
        Value::obj(vec![
            ("version", Value::s(foldmark_core::VERSION)),
            ("documents", Value::n(index.documents.len() as f64)),
            ("chunks", Value::n(index.chunks.len() as f64)),
            ("tokens", Value::n(index.total_tokens() as f64)),
            ("document_list", Value::Arr(docs)),
            ("completeness", top.to_json()),
        ])
        .to_string_compact()
    });
    set_result(json)
}

/// Hybrid search. Result JSON: {hits:[{score,citation,heading,line,snippet,why[]}]}
#[no_mangle]
pub unsafe extern "C" fn fm_search(ptr: *const u8, len: usize, limit: usize) -> i32 {
    let query = read_str(ptr, len);
    let json = with_index(|index| {
        let hits: Vec<Value> = index
            .search_hits_top(&query, limit.max(1))
            .iter()
            .map(|hit| {
                let chunk = &index.chunks[hit.chunk_index];
                let doc = index.doc_of(chunk);
                let (cite, title) = match doc {
                    Some(doc) => (citation(doc, chunk), mask_secrets(&doc.title)),
                    None => (String::new(), String::new()),
                };
                let snippet: String = mask_secrets(
                    &chunk.text.chars().take(280).collect::<String>());
                Value::obj(vec![
                    ("score", Value::n((hit.score * 100.0).round() / 100.0)),
                    ("citation", Value::s(cite)),
                    ("title", Value::s(title)),
                    ("heading", Value::s(mask_secrets(&chunk.heading))),
                    ("line", Value::n(chunk.start_line as f64)),
                    ("snippet", Value::s(snippet)),
                    (
                        "why",
                        Value::Arr(hit.why.iter().map(|w| Value::s(w.clone())).collect()),
                    ),
                    ("path", Value::s(doc.map(|d| mask_secrets(&d.path))
                        .unwrap_or_default())),
                    ("warnings", Value::Arr(doc.map(|d| d.warnings.iter()
                        .map(|w| Value::s(mask_secrets(w))).collect())
                        .unwrap_or_default())),
                    ("completeness", doc.map(|d| d.completeness())
                        .unwrap_or_default().to_json()),
                ])
            })
            .collect();
        let mut top = Completeness::Complete;
        for hit in index.search_hits_top(&query, limit.max(1)) {
            if let Some(d) = index.doc_of(&index.chunks[hit.chunk_index]) {
                top.merge(d.completeness());
            }
        }
        Value::obj(vec![("hits", Value::Arr(hits)),
                        ("completeness", top.to_json())]).to_string_compact()
    });
    set_result(json)
}

/// Goal package. Result JSON mirrors the desktop /api/goal response:
/// {package, used, budget, evidence[], omitted[], manifest{sha256}, confidence, receipt}
#[no_mangle]
pub unsafe extern "C" fn fm_goal(ptr: *const u8, len: usize, budget: usize) -> i32 {
    fm_goal_profile(ptr, len, budget, std::ptr::null(), 0, std::ptr::null(), 0)
}

/// Goal with explicit model profile + intent override (empty = default).
/// Profile names match contracts.json / tokens::ModelProfile::parse.
#[no_mangle]
pub unsafe extern "C" fn fm_goal_profile(
    ptr: *const u8, len: usize, budget: usize,
    profile_ptr: *const u8, profile_len: usize,
    intent_ptr: *const u8, intent_len: usize,
) -> i32 {
    let goal = read_str(ptr, len);
    let profile = read_str(profile_ptr, profile_len);
    let intent = read_str(intent_ptr, intent_len);
    let json = with_index(|index| {
        let opts = GoalOptions {
            budget, // honour caller budget; small budgets stub loudly in core, never silently raised
            model_profile: foldmark_core::tokens::ModelProfile::parse(&profile),
            intent_override: if intent.is_empty() { None } else { Some(intent.clone()) },
            ..GoalOptions::default()
        };
        let result = index.goal_with(&goal, &opts);
        let evidence: Vec<Value> = result
            .evidence
            .iter()
            .map(|e| {
                Value::obj(vec![
                    ("citation", Value::s(mask_secrets(&e.citation))),
                    ("title", Value::s(mask_secrets(&e.title))),
                    ("path", Value::s(mask_secrets(&e.path))),
                    ("heading", Value::s(mask_secrets(&e.heading))),
                    ("score", Value::n((e.score * 100.0).round() / 100.0)),
                    ("tokens", Value::n(e.tokens as f64)),
                    (
                        "why",
                        Value::Arr(e.why.iter().map(|w| Value::s(w.clone())).collect()),
                    ),
                    ("text", Value::s(e.text.clone())),
                ])
            })
            .collect();
        let omitted: Vec<Value> = result
            .omitted
            .iter()
            .map(|o| {
                Value::obj(vec![
                    ("citation", Value::s(mask_secrets(&o.citation))),
                    ("title", Value::s(mask_secrets(&o.title))),
                    ("reason", Value::s(o.reason.clone())),
                    ("score", Value::n((o.score * 100.0).round() / 100.0)),
                ])
            })
            .collect();
        Value::obj(vec![
            ("package", Value::s(result.package_markdown.clone())),
            ("used", Value::n(result.used_tokens as f64)),
            ("budget", Value::n(result.budget_tokens as f64)),
            ("evidence", Value::Arr(evidence)),
            ("omitted", Value::Arr(omitted)),
            (
                "manifest",
                Value::obj(vec![("sha256", Value::s(result.manifest_sha256.clone()))]),
            ),
            ("confidence", Value::n(result.confidence)),
            ("confidence_label", Value::s(result.confidence_label.clone())),
            ("warnings", Value::Arr(result.warnings.iter()
                .map(|w| Value::s(mask_secrets(w))).collect())),
            ("completeness", result.completeness.to_json()),
            ("insufficient_evidence", Value::Bool(result.insufficient_evidence)),
            ("preservation_unknown", Value::Bool(result.preservation_unknown)),
            ("cancelled", Value::Bool(result.cancelled)),
            (
                "receipt",
                Value::obj(vec![
                    ("tokens_used", Value::n(result.receipt.tokens_used as f64)),
                    ("naive_dump_tokens", Value::n(result.receipt.naive_dump_tokens as f64)),
                    ("saved_pct", Value::n(result.receipt.saved_pct)),
                    ("citations", Value::n(result.receipt.citations as f64)),
                    ("citations_verified", Value::n(result.receipt.citations_verified as f64)),
                    ("masked_count", Value::n(result.receipt.masked_count as f64)),
                    ("engine", Value::s(result.receipt.engine.clone())),
                    ("model_profile", Value::s(result.receipt.model_profile.clone())),
                    ("token_exact", Value::Bool(result.receipt.token_exact)),
                ]),
            ),
        ])
        .to_string_compact()
    });
    set_result(json)
}
