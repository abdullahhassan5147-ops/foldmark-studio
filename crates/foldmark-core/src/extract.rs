//! Document extraction + chunking + secret masking.
//! Ported in spirit from Foldmark 5.0 extract.js, reduced to what 6.0 needs.
use crate::inflate::unzlib;

pub fn kind_of(path: &str) -> Option<&'static str> {
    let ext = path.rsplit('.').next()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "txt" | "text" | "log" => "text",
        "md" | "markdown" | "rst" | "adoc" => "markdown",
        "pdf" => "pdf",
        "docx" => "docx",
        "html" | "htm" => "html",
        "csv" | "tsv" => "table",
        "json" | "jsonl" => "data",
        "eml" | "mbox" => "email",
        "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "h" | "cpp" | "hpp" | "java"
        | "go" | "rb" | "php" | "sh" | "toml" | "yaml" | "yml" | "ini" | "cfg" | "sql"
        | "css" | "xml" | "swift" | "kt" | "lua" | "pl" | "r" | "scala" | "hs" | "ml" => "code",
        _ => return None,
    })
}

pub fn extract_text(kind: &str, bytes: &[u8]) -> Result<String, String> {
    match kind {
        "pdf" => extract_pdf(bytes),
        "docx" => extract_docx(bytes),
        "html" => Ok(strip_html(&lossy(bytes))),
        "email" => Ok(extract_email(&lossy(bytes))),
        _ => Ok(lossy(bytes)),
    }
}

fn lossy(bytes: &[u8]) -> String {
    // strip BOM, tolerate invalid UTF-8
    let b = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) { &bytes[3..] } else { bytes };
    String::from_utf8_lossy(b).replace("\r\n", "\n")
}

pub fn strip_html(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut chars = html.chars().peekable();
    let mut skip_tag: Option<String> = None;
    while let Some(c) = chars.next() {
        if c == '<' {
            let mut tag = String::new();
            for c2 in chars.by_ref() {
                if c2 == '>' { break; }
                tag.push(c2);
            }
            let name: String = tag.trim_start_matches('/')
                .chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>()
                .to_ascii_lowercase();
            if tag.starts_with('/') {
                if skip_tag.as_deref() == Some(name.as_str()) { skip_tag = None; }
                if matches!(name.as_str(), "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4") {
                    out.push('\n');
                }
            } else if matches!(name.as_str(), "script" | "style" | "head") {
                skip_tag = Some(name);
            } else if name == "br" {
                out.push('\n');
            } else if matches!(name.as_str(), "h1" | "h2" | "h3" | "h4") {
                out.push_str("\n## ");
            }
        } else if skip_tag.is_none() {
            out.push(c);
        }
    }
    decode_entities(&out)
}

fn decode_entities(s: &str) -> String {
    s.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">")
        .replace("&quot;", "\"").replace("&#39;", "'").replace("&nbsp;", " ")
}

fn extract_email(raw: &str) -> String {
    let mut out = String::new();
    let mut in_headers = true;
    for line in raw.lines() {
        if in_headers {
            if line.is_empty() { in_headers = false; out.push('\n'); continue; }
            let lower = line.to_ascii_lowercase();
            if lower.starts_with("subject:") || lower.starts_with("from:")
                || lower.starts_with("to:") || lower.starts_with("date:") {
                out.push_str(line);
                out.push('\n');
            }
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Best-effort PDF text: inflate FlateDecode streams, pull Tj/TJ/'/" strings.
pub fn extract_pdf(bytes: &[u8]) -> Result<String, String> {
    let mut out = String::new();
    let mut i = 0usize;
    let needle = b"stream";
    while i + needle.len() < bytes.len() {
        if &bytes[i..i + needle.len()] == needle
            && (i == 0 || !bytes[i - 1].is_ascii_alphabetic()) {
            let mut start = i + needle.len();
            if bytes.get(start) == Some(&b'\r') { start += 1; }
            if bytes.get(start) == Some(&b'\n') { start += 1; }
            if let Some(end_rel) = find(&bytes[start..], b"endstream") {
                let mut end = start + end_rel;
                while end > start && matches!(bytes[end - 1], b'\n' | b'\r') { end -= 1; }
                let raw = &bytes[start..end];
                let decoded = unzlib(raw).unwrap_or_else(|_| raw.to_vec());
                pdf_text_from_content(&decoded, &mut out);
                out.push('\n');
                i = start + end_rel + 9;
                continue;
            }
        }
        i += 1;
    }
    let cleaned = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.len() < 20 {
        return Err("pdf: no extractable text (scanned/OCR needed)".into());
    }
    Ok(wrap_lines(&cleaned, 100))
}

fn wrap_lines(s: &str, width: usize) -> String {
    let mut out = String::new();
    let mut col = 0;
    for word in s.split(' ') {
        if col + word.len() > width { out.push('\n'); col = 0; }
        if col > 0 { out.push(' '); col += 1; }
        out.push_str(word);
        col += word.len();
    }
    out
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn pdf_text_from_content(content: &[u8], out: &mut String) {
    let s = String::from_utf8_lossy(content);
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'(' {
            if let Some((text, next)) = pdf_literal(&s, i) {
                // only keep if followed (soon) by a text-showing operator or inside TJ array
                let tail = &s[next..(next + 40).min(s.len())];
                if tail.contains("Tj") || tail.contains("TJ") || tail.contains(']')
                    || tail.trim_start().starts_with('\'') || tail.trim_start().starts_with('"') {
                    out.push_str(&text);
                    out.push(' ');
                }
                i = next;
                continue;
            }
        }
        if bytes[i] == b'T' && i + 1 < bytes.len() && bytes[i + 1] == b'd' {
            out.push('\n');
        }
        i += 1;
    }
}

fn pdf_literal(s: &str, start: usize) -> Option<(String, usize)> {
    let bytes = s.as_bytes();
    let mut i = start + 1;
    let mut depth = 1;
    let mut out = String::new();
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => {
                i += 1;
                if i >= bytes.len() { break; }
                match bytes[i] {
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'(' => out.push('('),
                    b')' => out.push(')'),
                    b'\\' => out.push('\\'),
                    b'0'..=b'7' => {
                        let mut val = (bytes[i] - b'0') as u32;
                        for _ in 0..2 {
                            if i + 1 < bytes.len() && (b'0'..=b'7').contains(&bytes[i + 1]) {
                                i += 1;
                                val = val * 8 + (bytes[i] - b'0') as u32;
                            } else { break; }
                        }
                        if let Some(c) = char::from_u32(val) { out.push(c); }
                    }
                    _ => {}
                }
                i += 1;
            }
            b'(' => { depth += 1; out.push('('); i += 1; }
            b')' => {
                depth -= 1;
                i += 1;
                if depth == 0 { return Some((out, i)); }
                out.push(')');
            }
            _ => {
                // copy one UTF-8 char
                let rest = &s[i..];
                let c = rest.chars().next()?;
                out.push(c);
                i += c.len_utf8();
            }
        }
    }
    None
}

/// DOCX = zip with word/document.xml. Minimal zip reader (stored + deflate).
pub fn extract_docx(bytes: &[u8]) -> Result<String, String> {
    let xml = zip_entry(bytes, "word/document.xml")
        .ok_or_else(|| "docx: word/document.xml not found".to_string())?;
    let xml = String::from_utf8_lossy(&xml).to_string();
    let mut out = String::new();
    let mut rest = xml.as_str();
    loop {
        if let Some(p) = rest.find("<w:p") {
            out.push('\n');
            rest = &rest[p + 4..];
            continue;
        }
        if let Some(p) = rest.find("<w:t") {
            if let Some(gt) = rest[p..].find('>') {
                let after = &rest[p + gt + 1..];
                if let Some(end) = after.find("</w:t>") {
                    out.push_str(&decode_entities(&after[..end]));
                    rest = &after[end + 6..];
                    continue;
                }
            }
        }
        break;
    }
    if out.trim().len() < 10 { return Err("docx: no text".into()); }
    Ok(out)
}

pub fn zip_entry(bytes: &[u8], wanted: &str) -> Option<Vec<u8>> {
    let mut i = 0usize;
    while i + 30 <= bytes.len() {
        if &bytes[i..i + 4] != b"PK\x03\x04" { i += 1; continue; }
        let method = u16::from_le_bytes([bytes[i + 8], bytes[i + 9]]);
        let csize = u32::from_le_bytes([bytes[i + 18], bytes[i + 19], bytes[i + 20], bytes[i + 21]]) as usize;
        let nlen = u16::from_le_bytes([bytes[i + 26], bytes[i + 27]]) as usize;
        let elen = u16::from_le_bytes([bytes[i + 28], bytes[i + 29]]) as usize;
        let name_start = i + 30;
        if name_start + nlen + elen > bytes.len() { return None; }
        let name = String::from_utf8_lossy(&bytes[name_start..name_start + nlen]).to_string();
        let data_start = name_start + nlen + elen;
        if name == wanted {
            if csize == 0 || data_start + csize > bytes.len() {
                // sizes in data descriptor; scan to next PK
                let end = find(&bytes[data_start..], b"PK\x03\x04")
                    .map(|p| data_start + p).unwrap_or(bytes.len());
                let raw = &bytes[data_start..end];
                return match method {
                    0 => Some(raw.to_vec()),
                    8 => crate::inflate::inflate(raw).ok(),
                    _ => None,
                };
            }
            let raw = &bytes[data_start..data_start + csize];
            return match method {
                0 => Some(raw.to_vec()),
                8 => crate::inflate::inflate(raw).ok(),
                _ => None,
            };
        }
        if csize == 0 { i = data_start + 1; } else { i = data_start + csize; }
    }
    None
}

// ---------- chunking ----------

#[derive(Clone, Debug)]
pub struct RawChunk {
    pub heading: String,
    pub text: String,
    pub start_line: usize,
}

const MAX_CHUNK_CHARS: usize = 1100;
const MIN_CHUNK_CHARS: usize = 80;

/// Split into heading-aware chunks. Markdown ATX headings and ALL-CAPS /
/// numbered headings update the current heading context.
pub fn chunk_text(text: &str) -> Vec<RawChunk> {
    let mut chunks: Vec<RawChunk> = Vec::new();
    let mut heading = String::new();
    let mut buf = String::new();
    let mut buf_line = 1usize;

    let flush = |buf: &mut String, chunks: &mut Vec<RawChunk>, heading: &str, line: usize| {
        let t = buf.trim().to_string();
        if t.len() >= MIN_CHUNK_CHARS || (t.len() >= 30 && chunks.is_empty()) {
            chunks.push(RawChunk { heading: heading.to_string(), text: t, start_line: line });
        } else if !t.is_empty() {
            if let Some(last) = chunks.last_mut() {
                if last.heading == heading {
                    last.text.push('\n');
                    last.text.push_str(&t);
                    return;
                }
            }
            if t.len() >= 30 {
                chunks.push(RawChunk { heading: heading.to_string(), text: t, start_line: line });
            }
        }
        buf.clear();
    };

    for (idx, line) in text.lines().enumerate() {
        let lineno = idx + 1;
        if let Some(h) = heading_of(line) {
            flush(&mut buf, &mut chunks, &heading, buf_line);
            heading = h;
            buf_line = lineno;
            continue;
        }
        if buf.is_empty() { buf_line = lineno; }
        // paragraph break flush for long buffers
        if line.trim().is_empty() && buf.len() > MAX_CHUNK_CHARS / 2 {
            flush(&mut buf, &mut chunks, &heading, buf_line);
            buf_line = lineno + 1;
            continue;
        }
        if buf.len() + line.len() > MAX_CHUNK_CHARS && buf.len() > 200 {
            flush(&mut buf, &mut chunks, &heading, buf_line);
            buf_line = lineno;
        }
        // very long single lines (minified code / wrapped pdf) get hard-split
        if line.len() > MAX_CHUNK_CHARS {
            let mut rest = line;
            while rest.len() > MAX_CHUNK_CHARS {
                let mut cut = MAX_CHUNK_CHARS;
                while cut > 0 && !rest.is_char_boundary(cut) { cut -= 1; }
                let (head, tail) = rest.split_at(cut);
                if !buf.is_empty() { buf.push('\n'); }
                buf.push_str(head);
                flush(&mut buf, &mut chunks, &heading, buf_line);
                buf_line = lineno;
                rest = tail;
            }
            buf.push_str(rest);
            buf.push('\n');
            continue;
        }
        buf.push_str(line);
        buf.push('\n');
    }
    flush(&mut buf, &mut chunks, &heading, buf_line);
    chunks
}

fn heading_of(line: &str) -> Option<String> {
    let t = line.trim();
    if t.starts_with('#') {
        let h = t.trim_start_matches('#').trim();
        if !h.is_empty() && h.len() < 140 { return Some(h.to_string()); }
    }
    // numbered heading: "3.2 Token Budgeting"
    if t.len() > 4 && t.len() < 90 {
        let mut parts = t.splitn(2, ' ');
        if let (Some(num), Some(rest)) = (parts.next(), parts.next()) {
            let num_ok = num.chars().all(|c| c.is_ascii_digit() || c == '.')
                && num.chars().any(|c| c.is_ascii_digit())
                && !num.ends_with("..");
            if num_ok && rest.chars().next().map(|c| c.is_uppercase()).unwrap_or(false)
                && !rest.ends_with('.') && rest.split_whitespace().count() <= 8 {
                return Some(t.to_string());
            }
        }
    }
    None
}

// ---------- tokens & terms ----------

/// Rough token estimate (GPT/Claude-class BPE): ~4 chars/token prose,
/// denser for code/symbols. Honest approximation, labelled as estimate.
pub fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() { return 0; }
    let chars = text.chars().count() as f64;
    let words = text.split_whitespace().count() as f64;
    let symbols = text.chars().filter(|c| !c.is_alphanumeric() && !c.is_whitespace()).count() as f64;
    let est = (chars / 4.0).max(words * 1.25) + symbols * 0.35;
    est.ceil() as usize
}

const STOPWORDS: &[&str] = &[
    "the","a","an","and","or","of","to","in","is","are","was","were","be","been","for","on",
    "with","as","at","by","it","this","that","these","those","from","an","or","but","not",
    "have","has","had","will","would","can","could","should","may","might","do","does","did",
    "i","you","he","she","we","they","my","your","his","her","our","their","me","him","us",
    "them","what","which","who","whom","when","where","why","how","all","any","each","into",
    "than","then","so","such","if","about","over","under","more","most","other","some","no",
    "only","own","same","too","very","just","also","there","here","out","up","down","off",
];

pub fn terms(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        if c.is_alphanumeric() || c == '_' {
            cur.extend(c.to_lowercase());
        } else {
            if cur.len() >= 2 && !STOPWORDS.contains(&cur.as_str()) {
                out.push(std::mem::take(&mut cur));
            } else {
                cur.clear();
            }
        }
    }
    if cur.len() >= 2 && !STOPWORDS.contains(&cur.as_str()) { out.push(cur); }
    out
}

// ---------- secret masking ----------

/// Mask obvious secrets before evidence leaves the machine (5.0 behaviour).
pub fn mask_secrets(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        out.push_str(&mask_line(line));
        out.push('\n');
    }
    if !text.ends_with('\n') && out.ends_with('\n') { out.pop(); }
    out
}

fn mask_line(line: &str) -> String {
    let lower = line.to_ascii_lowercase();
    for key in ["api_key", "apikey", "api-key", "secret", "password", "passwd", "token",
                "authorization", "bearer ", "private_key", "access_key"] {
        if let Some(pos) = lower.find(key) {
            // mask value after ':' or '=' or space following the key
            let after = &line[pos + key.len()..];
            if let Some(sep) = after.find(|c| c == ':' || c == '=') {
                let keep = pos + key.len() + sep + 1;
                return format!("{} [MASKED]", &line[..keep]);
            }
            if key == "bearer " {
                return format!("{}[MASKED]", &line[..pos + key.len()]);
            }
        }
    }
    // known token shapes anywhere in the line
    let mut result = line.to_string();
    for prefix in ["sk-", "sk_live_", "rk_live_", "ghp_", "gho_", "github_pat_", "AKIA",
                   "xoxb-", "xoxp-", "AIza", "-----BEGIN"] {
        if let Some(pos) = result.find(prefix) {
            let end = result[pos..].find(char::is_whitespace)
                .map(|e| pos + e).unwrap_or(result.len());
            if end - pos >= prefix.len() + 6 {
                result.replace_range(pos..end, "[MASKED]");
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chunks_respect_headings() {
        let text = format!("# Intro\n{}\n# Methods\n{}", "alpha ".repeat(60), "beta ".repeat(60));
        let chunks = chunk_text(&text);
        assert!(chunks.len() >= 2);
        assert_eq!(chunks[0].heading, "Intro");
        assert!(chunks.iter().any(|c| c.heading == "Methods"));
    }
    #[test]
    fn masking() {
        assert!(mask_secrets("api_key = abc123xyz").contains("[MASKED]"));
        assert!(!mask_secrets("api_key = abc123xyz").contains("abc123xyz"));
        assert!(mask_secrets("key sk-1234567890abcdef here").contains("[MASKED]"));
        assert_eq!(mask_secrets("normal text about tokens"), "normal text about tokens");
    }
    #[test]
    fn tokens_sane() {
        let t = estimate_tokens("The quick brown fox jumps over the lazy dog.");
        assert!((8..=20).contains(&t), "got {t}");
    }
    #[test]
    fn html_strip() {
        let h = strip_html("<html><head><title>x</title></head><body><h1>Hi</h1><p>Body &amp; more</p><script>evil()</script></body></html>");
        assert!(h.contains("Hi") && h.contains("Body & more") && !h.contains("evil"));
    }
}
