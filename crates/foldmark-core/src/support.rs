//! Local private support queue (10.0).
//!
//! Complaints are captured locally first: secret/PII redaction on
//! capture (same masker as indexing, count shown), dedupe by
//! content hash, keyword triage, status tracking, one-bundle
//! export the user sends however they like. Nothing is transmitted
//! by Foldmark. The hosted private endpoint is a design doc
//! (documentation/private-support.md) until the maintainer chooses
//! one — this queue is the safe local half, shipped now.

use crate::extract::mask_secrets_counted;
use crate::json::Value;
use crate::now_secs;

#[derive(Clone, Debug)]
pub struct SupportEntry {
    pub id: String,
    pub created_secs: u64,
    pub kind: String,       // bug | question | feature | praise | other
    pub platform: String,
    pub version: String,
    pub message: String,    // redacted
    pub redacted_count: usize,
    pub priority: String,   // urgent | high | normal | low
    pub status: String,     // queued | sent | done
    pub content_hash: String,
}

pub fn triage_priority(message: &str) -> &'static str {
    let m = message.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| m.contains(w));
    if has(&["data loss", "deleted my", "lost my", "security", "leaked", "secret exposed",
             "crash", "crashes", "panic", "won't start", "wont start", "corrupt"]) {
        "urgent"
    } else if has(&["wrong result", "incorrect", "missing evidence", "budget exceeded",
                    "over budget", "not found", "broken", "error", "fails", "failed"]) {
        "high"
    } else if has(&["typo", "cosmetic", "colour", "color", "spacing", "suggestion", "feature request"]) {
        "low"
    } else {
        "normal"
    }
}

/// Build an entry with redaction applied. Caller dedupes.
pub fn new_entry(kind: &str, platform: &str, version: &str, message: &str) -> SupportEntry {
    let (redacted, redacted_count) = mask_secrets_counted(message.trim());
    let content_hash = crate::sha256::sha256_hex16(redacted.as_bytes());
    SupportEntry {
        id: format!("sup-{}", &content_hash[..8]),
        created_secs: now_secs(),
        kind: kind.to_string(),
        platform: platform.to_string(),
        version: version.to_string(),
        priority: triage_priority(&redacted).to_string(),
        message: redacted,
        redacted_count,
        status: "queued".into(),
        content_hash,
    }
}

pub fn entry_to_json(e: &SupportEntry) -> Value {
    Value::obj(vec![
        ("id", Value::s(e.id.clone())),
        ("created_secs", Value::n(e.created_secs as f64)),
        ("kind", Value::s(e.kind.clone())),
        ("platform", Value::s(e.platform.clone())),
        ("version", Value::s(e.version.clone())),
        ("message", Value::s(e.message.clone())),
        ("redacted_count", Value::n(e.redacted_count as f64)),
        ("priority", Value::s(e.priority.clone())),
        ("status", Value::s(e.status.clone())),
        ("content_hash", Value::s(e.content_hash.clone())),
    ])
}

pub fn entry_from_json(v: &Value) -> Option<SupportEntry> {
    Some(SupportEntry {
        id: v.get("id")?.as_str()?.to_string(),
        created_secs: v.get("created_secs")?.as_f64()? as u64,
        kind: v.get("kind")?.as_str()?.to_string(),
        platform: v.get("platform")?.as_str()?.to_string(),
        version: v.get("version")?.as_str()?.to_string(),
        message: v.get("message")?.as_str()?.to_string(),
        redacted_count: v.get("redacted_count")?.as_f64()? as usize,
        priority: v.get("priority")?.as_str()?.to_string(),
        status: v.get("status")?.as_str()?.to_string(),
        content_hash: v.get("content_hash")?.as_str()?.to_string(),
    })
}

pub fn queue_path() -> std::path::PathBuf {
    crate::data_dir().join("support-queue.jsonl")
}

pub fn load_queue(path: &std::path::Path) -> Vec<SupportEntry> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    text.lines().filter(|l| !l.trim().is_empty())
        .filter_map(|l| crate::json::parse(l).ok())
        .filter_map(|v| entry_from_json(&v))
        .collect()
}

pub fn save_queue(path: &std::path::Path, entries: &[SupportEntry]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let body: Vec<String> = entries.iter().map(|e| entry_to_json(e).to_string_compact()).collect();
    std::fs::write(path, body.join("\n") + if body.is_empty() { "" } else { "\n" })
        .map_err(|e| e.to_string())
}

/// Add to queue file. Returns (entry, was_duplicate).
pub fn add_to_queue(path: &std::path::Path, entry: SupportEntry)
    -> Result<(SupportEntry, bool), String> {
    let mut entries = load_queue(path);
    if let Some(existing) = entries.iter().find(|e| e.content_hash == entry.content_hash) {
        return Ok((existing.clone(), true));
    }
    entries.push(entry.clone());
    save_queue(path, &entries)?;
    Ok((entry, false))
}

pub fn set_status(path: &std::path::Path, id: &str, status: &str) -> Result<bool, String> {
    let mut entries = load_queue(path);
    let mut found = false;
    for e in entries.iter_mut() {
        if e.id == id { e.status = status.to_string(); found = true; }
    }
    if found { save_queue(path, &entries)?; }
    Ok(found)
}

/// One Markdown bundle the user can paste/send anywhere. Redaction
/// already applied at capture; the header says so.
pub fn export_markdown(entries: &[SupportEntry]) -> String {
    let mut out = String::from(
        "# Foldmark support bundle\n\nRedacted locally before export (secrets/PII masked). \
         Nothing was transmitted by Foldmark; send this file however you choose.\n");
    for e in entries {
        out.push_str(&format!(
            "\n## {} · {} · priority {} · status {}\n\n- Foldmark {} · {} · redacted {} span(s)\n\n{}\n",
            e.id, e.kind, e.priority, e.status, e.version, e.platform,
            e.redacted_count, e.message));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn redaction_triage_dedupe() {
        let e = new_entry("bug", "windows", "10.0.0",
            "App crash on start, my key sk-1234567890abcdefghijklmnopqrstuv was in the file");
        assert_eq!(e.priority, "urgent");
        assert!(e.redacted_count >= 1);
        assert!(!e.message.contains("sk-1234"));
        assert_eq!(triage_priority("a typo in the footer"), "low");
        assert_eq!(triage_priority("wrong result for my goal"), "high");
        let dir = std::env::temp_dir().join(format!("fm-support-test-{}", std::process::id()));
        let path = dir.join("q.jsonl");
        let (a, dup) = add_to_queue(&path, e.clone()).unwrap();
        assert!(!dup);
        let (_, dup2) = add_to_queue(&path, e).unwrap();
        assert!(dup2, "same content must dedupe");
        assert!(set_status(&path, &a.id, "done").unwrap());
        let loaded = load_queue(&path);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].status, "done");
        assert!(export_markdown(&loaded).contains("Redacted locally"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
