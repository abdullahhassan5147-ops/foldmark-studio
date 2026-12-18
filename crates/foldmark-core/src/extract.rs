//! Extraction, chunking, token estimation, stemming and masking.
//!
//! 9.0: allocation-light tokenisation (terms counted in place, binary-search
//! stopwords, ASCII fast paths) and a masking fast path that leaves ordinary
//! lines untouched without lowercasing or copying them. Extraction formats
//! are unchanged from 7.0 (Office/OpenDocument, EPUB, PDF, HTML, email,
//! image metadata + optional local OCR, code-symbol headings).

use crate::inflate::{inflate, unzlib};

pub fn kind_of(path: &str) -> Option<&'static str> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    if !name.contains('.') {
        return if ["readme", "license", "makefile", "dockerfile"]
            .iter().any(|n| name.eq_ignore_ascii_case(n)) {
            Some("text")
        } else {
            None
        };
    }
    let ext = name.rsplit('.').next()?;
    // lowercase the extension into a stack buffer; no allocation per file
    if ext.len() > 8 || !ext.is_ascii() { return None; }
    let mut buf = [0u8; 8];
    buf[..ext.len()].copy_from_slice(ext.as_bytes());
    buf[..ext.len()].make_ascii_lowercase();
    let ext = std::str::from_utf8(&buf[..ext.len()]).ok()?;
    Some(match ext {
        "txt" | "text" | "log" | "org" | "tex" | "bib" => "text",
        "md" | "markdown" | "rst" | "adoc" => "markdown",
        "pdf" => "pdf",
        "docx" | "odt" => "document",
        "xlsx" | "ods" => "spreadsheet",
        "pptx" | "odp" => "slides",
        "epub" => "ebook",
        "html" | "htm" | "xhtml" => "html",
        "csv" | "tsv" => "table",
        "json" | "jsonl" | "toml" | "yaml" | "yml" | "xml" | "ini" | "cfg" => "data",
        "eml" | "mbox" => "email",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff" => "image",
        "svg" => "diagram",
        "mmd" | "mermaid" | "dot" | "gv" | "puml" | "plantuml" => "diagram",
        "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "mjs" | "c" | "h" | "cpp" | "hpp"
        | "cc" | "java" | "go" | "rb" | "php" | "sh" | "bash" | "zsh" | "ps1" | "bat"
        | "sql" | "css" | "scss" | "swift" | "kt" | "kts" | "lua" | "pl" | "r"
        | "scala" | "hs" | "ml" | "cs" | "fs" | "dart" | "vue" | "svelte" => "code",
        _ => return None,
    })
}

pub fn extract_text(kind: &str, path: &str, bytes: &[u8]) -> Result<String, String> {
    match kind {
        "pdf" => extract_pdf(bytes),
        "document" => extract_office(bytes, &["word/document.xml", "content.xml"]),
        "slides" => extract_slides(bytes),
        "spreadsheet" => extract_spreadsheet(bytes),
        "ebook" => extract_epub(bytes),
        "html" => Ok(strip_html(&lossy(bytes))),
        "email" => Ok(extract_email(&lossy(bytes))),
        "image" => Ok(extract_image(path, bytes)),
        "diagram" => Ok(extract_diagram(path, bytes)),
        _ => Ok(lossy(bytes)),
    }
}

fn lossy(bytes: &[u8]) -> String {
    let b = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) { &bytes[3..] } else { bytes };
    // UTF-16LE with BOM (common for Windows text exports)
    if b.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = b[2..].chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&units).replace("\r\n", "\n");
    }
    let text = String::from_utf8_lossy(b);
    if text.contains('\r') {
        text.replace("\r\n", "\n")
    } else {
        text.into_owned()
    }
}

// ---------- HTML / email ----------

pub fn strip_html(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut chars = html.chars().peekable();
    let mut skip: Option<String> = None;
    while let Some(c) = chars.next() {
        if c == '<' {
            let mut tag = String::new();
            for c2 in chars.by_ref() {
                if c2 == '>' { break; }
                tag.push(c2);
            }
            let closing = tag.starts_with('/');
            let name: String = tag.trim_start_matches('/')
                .chars().take_while(|c| c.is_ascii_alphanumeric())
                .collect::<String>().to_ascii_lowercase();
            if closing {
                if skip.as_deref() == Some(name.as_str()) { skip = None; }
                if matches!(name.as_str(), "p" | "div" | "li" | "tr" | "section" | "article" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" | "pre") {
                    out.push('\n');
                }
            } else if matches!(name.as_str(), "script" | "style" | "head" | "svg" | "noscript") {
                skip = Some(name);
            } else if name == "br" {
                out.push('\n');
            } else if matches!(name.as_str(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6") {
                out.push_str("\n## ");
            } else if name == "li" {
                out.push_str("\n- ");
            }
        } else if skip.is_none() {
            out.push(c);
        }
    }
    let decoded = decode_entities(&out);
    // collapse 3+ blank lines
    let mut result = String::with_capacity(decoded.len());
    let mut blanks = 0;
    for line in decoded.lines() {
        if line.trim().is_empty() {
            blanks += 1;
            if blanks <= 1 { result.push('\n'); }
        } else {
            blanks = 0;
            result.push_str(line.trim_end());
            result.push('\n');
        }
    }
    result
}

pub fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        if let Some(end) = tail.find(';').filter(|&e| e <= 12) {
            let ent = &tail[1..end];
            let decoded = match ent {
                "amp" => Some("&".into()), "lt" => Some("<".into()),
                "gt" => Some(">".into()), "quot" => Some("\"".into()),
                "apos" | "#39" => Some("'".into()), "nbsp" => Some(" ".into()),
                "mdash" => Some("—".into()), "ndash" => Some("–".into()),
                "hellip" => Some("…".into()),
                _ => ent.strip_prefix("#x").and_then(|h| u32::from_str_radix(h, 16).ok())
                    .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse::<u32>().ok()))
                    .and_then(char::from_u32).map(|c| c.to_string()),
            };
            if let Some(d) = decoded {
                out.push_str(&d);
                rest = &tail[end + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[pos + 1..];
    }
    out.push_str(rest);
    out
}

fn extract_email(raw: &str) -> String {
    let mut out = String::new();
    let mut in_headers = true;
    for line in raw.lines() {
        if in_headers {
            if line.is_empty() { in_headers = false; out.push('\n'); continue; }
            let lower = line.to_ascii_lowercase();
            if ["subject:", "from:", "to:", "date:"].iter().any(|h| lower.starts_with(h)) {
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

// ---------- PDF ----------

pub fn extract_pdf(bytes: &[u8]) -> Result<String, String> {
    let mut out = String::new();
    let mut i = 0usize;
    while i + 6 < bytes.len() {
        if &bytes[i..i + 6] == b"stream" && (i == 0 || !bytes[i - 1].is_ascii_alphabetic()) {
            let mut start = i + 6;
            if bytes.get(start) == Some(&b'\r') { start += 1; }
            if bytes.get(start) == Some(&b'\n') { start += 1; }
            if let Some(end_rel) = find_bytes(&bytes[start..], b"endstream") {
                let mut end = start + end_rel;
                while end > start && matches!(bytes[end - 1], b'\n' | b'\r') { end -= 1; }
                let raw = &bytes[start..end];
                // FlateDecode streams inflate; uncompressed streams
                // are parsed directly (both occur in real PDFs).
                match unzlib(raw) {
                    Ok(decoded) => {
                        pdf_text_from_content(&decoded, &mut out);
                        out.push('\n');
                    }
                    Err(_) => {
                        pdf_text_from_content(raw, &mut out);
                        out.push('\n');
                    }
                }
                i = start + end_rel + 9;
                continue;
            }
        }
        i += 1;
    }
    let cleaned = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.len() < 20 {
        // Scanned PDF: try local OCR chain pdftoppm -> tesseract when
        // both are installed (9.1). Honest error otherwise.
        if ocr_enabled() {
            if let Some(text) = ocr_scanned_pdf(bytes) {
                return Ok(text);
            }
        }
        return Err("pdf: no extractable text (scanned PDF; install poppler-utils + tesseract for local OCR, or set FOLDMARK_OCR=1)".into());
    }
    Ok(wrap_lines(&cleaned, 100))
}

fn ocr_scanned_pdf(bytes: &[u8]) -> Option<String> {
    use std::io::Write;
    // pdftoppm reads the PDF from stdin and writes PNG pages to stdout
    // only for a single page; use a temp dir for multi-page safety,
    // capped at 20 pages so a huge scan cannot hang indexing.
    let dir = std::env::temp_dir().join(format!("foldmark-ocr-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    let pdf_path = dir.join("in.pdf");
    std::fs::write(&pdf_path, bytes).ok()?;
    let status = std::process::Command::new("pdftoppm")
        .arg("-png").arg("-r").arg("200")
        .arg("-f").arg("1").arg("-l").arg("20")
        .arg(&pdf_path).arg(dir.join("page"))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .ok()?;
    if !status.success() {
        let _ = std::fs::remove_dir_all(&dir);
        return None;
    }
    let mut pages: Vec<_> = std::fs::read_dir(&dir).ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().map(|e| e == "png").unwrap_or(false))
        .collect();
    pages.sort();
    let mut out = String::new();
    for (i, page) in pages.iter().enumerate() {
        if let Ok(png) = std::fs::read(page) {
            if let Some(text) = run_ocr(&png) {
                out.push_str(&format!("\n[page {} OCR]\n{text}\n", i + 1));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::io::stdout().flush();
    if out.trim().len() >= 20 { Some(out) } else { None }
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

pub fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() { return None; }
    hay.windows(needle.len()).position(|w| w == needle)
}

fn pdf_text_from_content(content: &[u8], out: &mut String) {
    let text = String::from_utf8_lossy(content);
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '(' => {
                let (s, next) = pdf_literal(&chars, i);
                out.push_str(&s);
                i = next;
            }
            '<' if i + 1 < chars.len() && chars[i + 1] != '<' => {
                // hex string <48656C6C6F>
                let mut j = i + 1;
                let mut hex = String::new();
                while j < chars.len() && chars[j] != '>' {
                    if chars[j].is_ascii_hexdigit() { hex.push(chars[j]); }
                    j += 1;
                }
                if hex.len() >= 4 && hex.len() % 2 == 0 {
                    let bytes: Vec<u8> = (0..hex.len()).step_by(2)
                        .filter_map(|k| u8::from_str_radix(&hex[k..k + 2], 16).ok()).collect();
                    // UTF-16BE if it looks like it, else latin-ish
                    if bytes.len() >= 4 && bytes.iter().step_by(2).filter(|&&b| b == 0).count() * 2 > bytes.len() / 2 {
                        let units: Vec<u16> = bytes.chunks_exact(2)
                            .map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
                        out.push_str(&String::from_utf16_lossy(&units));
                    } else {
                        out.push_str(&String::from_utf8_lossy(&bytes));
                    }
                }
                i = j + 1;
            }
            'T' if i + 1 < chars.len() && matches!(chars[i + 1], 'd' | 'D' | '*') => {
                out.push('\n');
                i += 2;
            }
            _ => i += 1,
        }
    }
}

fn pdf_literal(chars: &[char], start: usize) -> (String, usize) {
    let mut out = String::new();
    let mut i = start + 1;
    let mut depth = 1;
    while i < chars.len() {
        match chars[i] {
            '\\' if i + 1 < chars.len() => {
                match chars[i + 1] {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    '(' => out.push('('),
                    ')' => out.push(')'),
                    '\\' => out.push('\\'),
                    c if c.is_ascii_digit() => {
                        let mut val = 0u32;
                        let mut n = 0;
                        while n < 3 && i + 1 + n < chars.len() && chars[i + 1 + n].is_ascii_digit() {
                            val = val * 8 + chars[i + 1 + n].to_digit(8).unwrap_or(0);
                            n += 1;
                        }
                        if let Some(c) = char::from_u32(val) { out.push(c); }
                        i += n;
                    }
                    _ => {}
                }
                i += 2;
            }
            '(' => { depth += 1; out.push('('); i += 1; }
            ')' => {
                depth -= 1;
                i += 1;
                if depth == 0 { break; }
                out.push(')');
            }
            c => { out.push(c); i += 1; }
        }
    }
    (out, i)
}

// ---------- ZIP-based formats (Office, OpenDocument, EPUB) ----------

/// List (name, method, compressed range) by scanning local file headers.
pub fn zip_entries(bytes: &[u8]) -> Vec<(String, u16, usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 30 <= bytes.len() {
        if &bytes[i..i + 4] != b"PK\x03\x04" {
            i += 1;
            continue;
        }
        let method = u16::from_le_bytes([bytes[i + 8], bytes[i + 9]]);
        let comp_size = u32::from_le_bytes([bytes[i + 18], bytes[i + 19], bytes[i + 20], bytes[i + 21]]) as usize;
        let name_len = u16::from_le_bytes([bytes[i + 26], bytes[i + 27]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[i + 28], bytes[i + 29]]) as usize;
        let name_start = i + 30;
        if name_start + name_len > bytes.len() { break; }
        let name = String::from_utf8_lossy(&bytes[name_start..name_start + name_len]).to_string();
        let data_start = name_start + name_len + extra_len;
        if comp_size > 0 && data_start + comp_size <= bytes.len() {
            out.push((name, method, data_start, comp_size));
            i = data_start + comp_size;
        } else {
            // sizes in data descriptor / central directory: search next header
            // and treat the span before it (minus descriptor) as data. Only
            // record it if we can still inflate it later via central dir.
            match find_bytes(&bytes[data_start..], b"PK\x03\x04") {
                Some(rel) => {
                    let span = rel.saturating_sub(16);
                    if span > 0 { out.push((name, method, data_start, span)); }
                    i = data_start + rel;
                }
                None => break,
            }
        }
    }
    out
}

pub fn zip_entry(bytes: &[u8], wanted: &str) -> Option<Vec<u8>> {
    for (name, method, start, size) in zip_entries(bytes) {
        if name == wanted {
            return zip_read(bytes, method, start, size);
        }
    }
    // central-directory fallback for entries local scan missed
    zip_entry_central(bytes, wanted)
}

fn zip_read(bytes: &[u8], method: u16, start: usize, size: usize) -> Option<Vec<u8>> {
    let raw = bytes.get(start..start + size)?;
    match method {
        0 => Some(raw.to_vec()),
        8 => inflate(raw).ok(),
        _ => None,
    }
}

fn zip_entry_central(bytes: &[u8], wanted: &str) -> Option<Vec<u8>> {
    // find End Of Central Directory
    if bytes.len() < 22 { return None; }
    let mut eocd = None;
    for i in (0..=bytes.len() - 22).rev() {
        if &bytes[i..i + 4] == b"PK\x05\x06" { eocd = Some(i); break; }
    }
    let eocd = eocd?;
    let cd_offset = u32::from_le_bytes([bytes[eocd + 16], bytes[eocd + 17], bytes[eocd + 18], bytes[eocd + 19]]) as usize;
    let mut i = cd_offset;
    while i + 46 <= bytes.len() && &bytes[i..i + 4] == b"PK\x01\x02" {
        let method = u16::from_le_bytes([bytes[i + 10], bytes[i + 11]]);
        let comp_size = u32::from_le_bytes([bytes[i + 20], bytes[i + 21], bytes[i + 22], bytes[i + 23]]) as usize;
        let name_len = u16::from_le_bytes([bytes[i + 28], bytes[i + 29]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[i + 30], bytes[i + 31]]) as usize;
        let comment_len = u16::from_le_bytes([bytes[i + 32], bytes[i + 33]]) as usize;
        let local_off = u32::from_le_bytes([bytes[i + 42], bytes[i + 43], bytes[i + 44], bytes[i + 45]]) as usize;
        if i + 46 + name_len > bytes.len() { break; }
        let name = String::from_utf8_lossy(&bytes[i + 46..i + 46 + name_len]).to_string();
        if name == wanted && local_off + 30 <= bytes.len() {
            let ln = u16::from_le_bytes([bytes[local_off + 26], bytes[local_off + 27]]) as usize;
            let le = u16::from_le_bytes([bytes[local_off + 28], bytes[local_off + 29]]) as usize;
            let start = local_off + 30 + ln + le;
            return zip_read(bytes, method, start, comp_size);
        }
        i += 46 + name_len + extra_len + comment_len;
    }
    None
}

/// Extract visible text from Office/OpenDocument XML: text nodes joined,
/// paragraph/row breaks preserved.
pub fn xml_text(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len() / 2);
    let mut rest = xml;
    loop {
        let Some(lt) = rest.find('<') else {
            out.push_str(&decode_entities(rest));
            break;
        };
        out.push_str(&decode_entities(&rest[..lt]));
        let Some(gt_rel) = rest[lt..].find('>') else { break };
        let tag = &rest[lt + 1..lt + gt_rel];
        let name = tag.trim_start_matches('/').split([' ', '/']).next().unwrap_or("");
        let local = name.rsplit(':').next().unwrap_or(name);
        if tag.starts_with('/') {
            match local {
                "p" | "h" | "row" | "tr" | "li" | "slide" => out.push('\n'),
                "tab" => out.push('\t'),
                _ => {}
            }
        } else {
            match local {
                "tab" => out.push('\t'),
                "br" => out.push('\n'),
                "c" | "cell" | "tc" => out.push('\t'),
                _ => {}
            }
        }
        rest = &rest[lt + gt_rel + 1..];
    }
    out.lines().map(|l| l.trim_end()).collect::<Vec<_>>().join("\n")
}

fn extract_office(bytes: &[u8], candidates: &[&str]) -> Result<String, String> {
    for cand in candidates {
        if let Some(data) = zip_entry(bytes, cand) {
            let text = xml_text(&lossy(&data));
            if text.trim().len() >= 20 { return Ok(text); }
        }
    }
    Err("document: no extractable text".into())
}

fn extract_slides(bytes: &[u8]) -> Result<String, String> {
    let mut names: Vec<String> = zip_entries(bytes).into_iter()
        .map(|(n, _, _, _)| n)
        .filter(|n| (n.starts_with("ppt/slides/slide") && n.ends_with(".xml")) || n == "content.xml")
        .collect();
    names.sort();
    names.dedup();
    let mut out = String::new();
    for (idx, name) in names.iter().enumerate() {
        if let Some(data) = zip_entry(bytes, name) {
            let text = xml_text(&lossy(&data));
            if !text.trim().is_empty() {
                out.push_str(&format!("\n## Slide {}\n", idx + 1));
                out.push_str(text.trim());
                out.push('\n');
            }
        }
    }
    if out.trim().len() < 20 { return Err("slides: no extractable text".into()); }
    Ok(out)
}

fn extract_spreadsheet(bytes: &[u8]) -> Result<String, String> {
    // xlsx: shared strings + sheet cells; ods: content.xml tables
    if let Some(content) = zip_entry(bytes, "content.xml") {
        let text = xml_text(&lossy(&content));
        if text.trim().len() >= 20 { return Ok(text); }
    }
    let shared: Vec<String> = zip_entry(bytes, "xl/sharedStrings.xml")
        .map(|d| {
            let xml = lossy(&d);
            // each <si> is one string, possibly several <t> runs
            xml.split("<si>").skip(1).map(|part| {
                let end = part.find("</si>").unwrap_or(part.len());
                xml_text(&part[..end]).replace('\n', " ").trim().to_string()
            }).collect()
        }).unwrap_or_default();

    let mut sheet_names: Vec<String> = zip_entries(bytes).into_iter()
        .map(|(n, _, _, _)| n)
        .filter(|n| n.starts_with("xl/worksheets/sheet") && n.ends_with(".xml"))
        .collect();
    sheet_names.sort();
    sheet_names.dedup();

    let mut out = String::new();
    for (idx, name) in sheet_names.iter().enumerate() {
        let Some(data) = zip_entry(bytes, name) else { continue };
        let xml = lossy(&data);
        out.push_str(&format!("\n## Sheet {}\n", idx + 1));
        for row in xml.split("<row").skip(1) {
            let row_end = row.find("</row>").unwrap_or(row.len().min(4000));
            let row = &row[..row_end];
            let mut cells: Vec<String> = Vec::new();
            for cell in row.split("<c ").skip(1) {
                let is_shared = cell.contains("t=\"s\"");
                let is_inline = cell.contains("t=\"inlineStr\"") || cell.contains("t=\"str\"");
                if let Some(v) = between(cell, "<v>", "</v>") {
                    if is_shared {
                        if let Ok(i) = v.trim().parse::<usize>() {
                            cells.push(shared.get(i).cloned().unwrap_or_default());
                            continue;
                        }
                    }
                    cells.push(v.trim().to_string());
                } else if is_inline {
                    if let Some(t) = between(cell, "<t>", "</t>")
                        .or_else(|| between(cell, "<t xml:space=\"preserve\">", "</t>")) {
                        cells.push(decode_entities(t));
                    }
                }
            }
            if cells.iter().any(|c| !c.trim().is_empty()) {
                out.push_str(&cells.join("\t"));
                out.push('\n');
            }
        }
    }
    if out.trim().len() < 20 {
        // fall back to shared strings alone (still searchable)
        if !shared.is_empty() { return Ok(shared.join("\n")); }
        return Err("spreadsheet: no extractable cells".into());
    }
    Ok(out)
}

fn between<'a>(s: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = s.find(open)? + open.len();
    let end = s[start..].find(close)? + start;
    Some(&s[start..end])
}

fn extract_epub(bytes: &[u8]) -> Result<String, String> {
    let mut names: Vec<String> = zip_entries(bytes).into_iter()
        .map(|(n, _, _, _)| n)
        .filter(|n| n.ends_with(".xhtml") || n.ends_with(".html") || n.ends_with(".htm"))
        .collect();
    names.sort();
    names.dedup();
    let mut out = String::new();
    for name in &names {
        if let Some(data) = zip_entry(bytes, name) {
            out.push_str(&strip_html(&lossy(&data)));
            out.push('\n');
        }
    }
    if out.trim().len() < 20 { return Err("ebook: no extractable text".into()); }
    Ok(out)
}

// ---------- images ----------

fn ocr_enabled() -> bool {
    // 9.1: OCR runs automatically when tesseract is installed locally;
    // FOLDMARK_OCR=0 disables, =1 forces the attempt. Never uploads.
    !matches!(std::env::var("FOLDMARK_OCR").as_deref(), Ok("0"))
}

/// Run local tesseract on image bytes via stdin. Tries eng+urd first
/// (Abdullah's users mix English and Urdu), falls back to eng, then
/// to tesseract's default language. Returns None when tesseract is
/// not installed or finds nothing usable.
fn run_ocr(bytes: &[u8]) -> Option<String> {
    use std::io::Write;
    for lang in [Some("eng+urd"), Some("eng"), None] {
        let mut cmd = std::process::Command::new("tesseract");
        cmd.arg("stdin").arg("stdout").arg("--psm").arg("6");
        if let Some(l) = lang {
            cmd.arg("-l").arg(l);
        }
        let Ok(mut child) = cmd
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
        else {
            return None; // tesseract not installed
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(bytes);
        }
        if let Ok(output) = child.wait_with_output() {
            if output.status.success() {
                let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if text.len() >= 20 {
                    return Some(text);
                }
            }
        }
    }
    None
}

/// Estimated vision-token cost of sending this image to a multimodal
/// model (OpenAI-style tiling: 85 base + 170 per 512px tile after
/// fitting into 2048px and scaling the short side to 768). Labelled
/// an estimate wherever shown; other providers differ.
pub fn vision_token_estimate(w: u32, h: u32) -> usize {
    if w == 0 || h == 0 {
        return 0;
    }
    let (mut w, mut h) = (w as f64, h as f64);
    let scale = (2048.0 / w.max(h)).min(1.0);
    w *= scale;
    h *= scale;
    let scale2 = 768.0 / w.min(h);
    if scale2 < 1.0 {
        w *= scale2;
        h *= scale2;
    }
    let tiles = (w / 512.0).ceil() * (h / 512.0).ceil();
    85 + 170 * tiles as usize
}

fn extract_image(path: &str, bytes: &[u8]) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let mut lines = vec![format!("# {name}")];
    if let Some((w, h, fmt)) = image_dimensions(bytes) {
        lines.push(format!("Image: {fmt}, {w} x {h} pixels, {} KB.", bytes.len() / 1024));
        if w > 0 && h > 0 {
            let est = vision_token_estimate(w, h);
            lines.push(format!(
                "Estimated vision cost if sent to a multimodal AI: ~{est} tokens (tiling estimate). OCR text below, when present, usually costs far less."
            ));
            if w.max(h) > 2048 {
                lines.push(
                    "Tip: downscaling the long side to 1568px keeps diagram text readable for most models and cuts vision tokens.".into(),
                );
            }
        }
    } else {
        lines.push(format!("Image file, {} KB.", bytes.len() / 1024));
    }
    let meta = image_metadata_text(bytes);
    if !meta.trim().is_empty() {
        lines.push("Text embedded in image metadata:".into());
        lines.push(meta);
    }
    lines.push("Run `foldmark image <file>` for per-model vision-token estimates and a resize plan.".into());
    if ocr_enabled() {
        match run_ocr(bytes) {
            Some(text) => {
                lines.push("Text found in image (local OCR, tesseract):".into());
                lines.push(text);
            }
            None => lines.push(
                "No OCR text extracted (tesseract not installed or no text found). Install tesseract for local OCR; Foldmark never uploads images.".into(),
            ),
        }
    } else {
        lines.push("OCR disabled via FOLDMARK_OCR=0.".into());
    }
    lines.join("\n")
}

fn image_dimensions(b: &[u8]) -> Option<(u32, u32, &'static str)> {
    if b.len() > 24 && &b[0..8] == b"\x89PNG\r\n\x1a\n" {
        let w = u32::from_be_bytes([b[16], b[17], b[18], b[19]]);
        let h = u32::from_be_bytes([b[20], b[21], b[22], b[23]]);
        return Some((w, h, "PNG"));
    }
    if b.len() > 10 && &b[0..6] == b"GIF89a" || b.len() > 10 && &b[0..6] == b"GIF87a" {
        let w = u16::from_le_bytes([b[6], b[7]]) as u32;
        let h = u16::from_le_bytes([b[8], b[9]]) as u32;
        return Some((w, h, "GIF"));
    }
    if b.len() > 4 && b[0] == 0xFF && b[1] == 0xD8 {
        let mut i = 2usize;
        while i + 9 < b.len() {
            if b[i] != 0xFF { i += 1; continue; }
            let marker = b[i + 1];
            if (0xC0..=0xCF).contains(&marker) && marker != 0xC4 && marker != 0xC8 && marker != 0xCC {
                let h = u16::from_be_bytes([b[i + 5], b[i + 6]]) as u32;
                let w = u16::from_be_bytes([b[i + 7], b[i + 8]]) as u32;
                return Some((w, h, "JPEG"));
            }
            let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
            if len < 2 { break; }
            i += 2 + len;
        }
        return Some((0, 0, "JPEG"));
    }
    None
}


/// Public wrapper for media planning (10.0).
pub fn image_dimensions_pub(b: &[u8]) -> Option<(u32, u32, &'static str)> {
    image_dimensions(b)
}

/// Local OCR if tesseract is installed (10.0 public wrapper).
pub fn ocr_image(bytes: &[u8]) -> Option<String> {
    if ocr_enabled() { run_ocr(bytes) } else { None }
}

/// Text embedded in the image file itself: PNG tEXt/iTXt chunks,
/// JPEG COM segments. Structure is parsed; PNG CRCs are not
/// verified (metadata is advisory text, never trusted as code).
pub fn image_metadata_text(b: &[u8]) -> String {
    let mut out: Vec<String> = Vec::new();
    if b.len() > 8 && &b[0..8] == b"\x89PNG\r\n\x1a\n" {
        let mut i = 8usize;
        while i + 12 <= b.len() {
            let len = u32::from_be_bytes([b[i], b[i+1], b[i+2], b[i+3]]) as usize;
            let kind = &b[i+4..i+8];
            let start = i + 8;
            let end = start.saturating_add(len).min(b.len());
            if kind == b"tEXt" || kind == b"iTXt" {
                let data = &b[start..end];
                if let Some(z) = data.iter().position(|&c| c == 0) {
                    let key = String::from_utf8_lossy(&data[..z]).to_string();
                    let mut rest = &data[z+1..];
                    if kind == b"iTXt" {
                        // skip compression flag/method + language + translated key
                        let mut skips = 0;
                        let mut idx = 2usize;
                        while idx < rest.len() && skips < 2 {
                            if rest[idx] == 0 { skips += 1; }
                            idx += 1;
                        }
                        rest = &rest[idx.min(rest.len())..];
                    }
                    let val = String::from_utf8_lossy(rest).trim().to_string();
                    if !val.is_empty() { out.push(format!("{key}: {val}")); }
                }
            }
            if kind == b"IEND" { break; }
            i = end + 4; // CRC
        }
    } else if b.len() > 4 && b[0] == 0xFF && b[1] == 0xD8 {
        let mut i = 2usize;
        while i + 4 < b.len() {
            if b[i] != 0xFF { i += 1; continue; }
            let marker = b[i + 1];
            if marker == 0xDA { break; } // start of scan
            let len = u16::from_be_bytes([b[i+2], b[i+3]]) as usize;
            if len < 2 || i + 2 + len > b.len() { break; }
            if marker == 0xFE {
                let val = String::from_utf8_lossy(&b[i+4..i+2+len]).trim().to_string();
                if !val.is_empty() { out.push(val); }
            }
            i += 2 + len;
        }
    }
    out.join("\n")
}

/// Diagram text extraction (10.0): SVG labels, Mermaid/DOT/PlantUML
/// node + edge text in reading order. The diagram becomes a normal
/// indexed document instead of an unsupported file (9.1 playtest).
pub fn extract_diagram(path: &str, bytes: &[u8]) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let text = lossy(bytes);
    let lower = name.to_ascii_lowercase();
    let mut lines = vec![format!("# {name} (diagram)")];
    if lower.ends_with(".svg") || text.contains("<svg") {
        // title/desc/text elements + aria-labels, in document order
        let mut rest = text.as_str();
        loop {
            let next = ["<title", "<desc", "<text"].iter()
                .filter_map(|tag| rest.find(tag).map(|i| (i, *tag)))
                .min_by_key(|(i, _)| *i);
            let Some((i, tag)) = next else { break };
            let after = &rest[i..];
            let Some(gt) = after.find('>') else { break };
            let close = format!("</{}>", &tag[1..]);
            let Some(end) = after.find(&close) else { break };
            let inner = strip_html(&after[gt+1..end]);
            let inner = inner.trim().to_string();
            if !inner.is_empty() { lines.push(inner); }
            rest = &after[end + close.len()..];
        }
        if lines.len() == 1 {
            lines.push("SVG diagram with no embedded text labels. Send the image or add <title>/<text> labels.".into());
        }
    } else {
        // Mermaid / DOT / PlantUML source: keep node labels and edges,
        // drop styling directives that carry no meaning for a reader.
        for line in text.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with("%%") || t.starts_with("skinparam")
                || t.starts_with("style ") || t.starts_with("classDef")
                || t.starts_with("linkStyle") {
                continue;
            }
            lines.push(t.to_string());
        }
    }
    lines.join("\n")
}

// ---------- chunking ----------

#[derive(Clone, Debug)]
pub struct RawChunk {
    pub heading: String,
    pub text: String,
    pub start_line: usize,
}

const MAX_CHUNK_CHARS: usize = 1200;
const MIN_CHUNK_CHARS: usize = 80;

pub fn chunk_text(text: &str, kind: &str) -> Vec<RawChunk> {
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
                    buf.clear();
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
        if let Some(h) = heading_of(line, kind) {
            flush(&mut buf, &mut chunks, &heading, buf_line);
            heading = h;
            buf_line = lineno;
            // keep the heading line itself in the chunk for code symbols
            if kind == "code" || kind == "diagram" {
                buf.push_str(line);
                buf.push('\n');
            }
            continue;
        }
        if buf.is_empty() { buf_line = lineno; }
        if line.trim().is_empty() && buf.len() > MAX_CHUNK_CHARS / 2 {
            flush(&mut buf, &mut chunks, &heading, buf_line);
            buf_line = lineno + 1;
            continue;
        }
        if buf.len() + line.len() > MAX_CHUNK_CHARS && buf.len() > 200 {
            flush(&mut buf, &mut chunks, &heading, buf_line);
            buf_line = lineno;
        }
        if line.len() > MAX_CHUNK_CHARS {
            let mut rest = line;
            while rest.len() > MAX_CHUNK_CHARS {
                let mut cut = MAX_CHUNK_CHARS;
                while cut > 0 && !rest.is_char_boundary(cut) { cut -= 1; }
                let (head, tail) = rest.split_at(cut);
                if !buf.is_empty() && !buf.ends_with('\n') { buf.push('\n'); }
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

fn heading_of(line: &str, kind: &str) -> Option<String> {
    let t = line.trim();
    if t.starts_with('#') && kind != "code" {
        let h = t.trim_start_matches('#').trim();
        if !h.is_empty() && h.len() < 140 { return Some(h.to_string()); }
    }
    if kind == "code" || kind == "diagram" {
        // function / class / type declarations become the heading, so a
        // citation can say [main.rs · fn serve · line 227]
        for kw in ["fn ", "pub fn ", "async fn ", "pub async fn ", "def ", "class ",
                   "struct ", "enum ", "trait ", "impl ", "function ", "func ",
                   "public class ", "interface ", "type "] {
            if let Some(rest) = t.strip_prefix(kw) {
                let name: String = rest.chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                if name.len() >= 2 {
                    let label = kw.trim().trim_start_matches("pub ").trim_start_matches("async ");
                    return Some(format!("{label} {name}"));
                }
            }
        }
        return None;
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
    // ALL-CAPS heading
    if t.len() >= 4 && t.len() <= 70
        && t.chars().any(|c| c.is_alphabetic())
        && t.chars().filter(|c| c.is_alphabetic()).all(|c| c.is_uppercase())
        && t.split_whitespace().count() <= 8 {
        return Some(title_case(t));
    }
    None
}

fn title_case(s: &str) -> String {
    s.split_whitespace().map(|w| {
        let lower = w.to_ascii_lowercase();
        let mut c = lower.chars();
        match c.next() {
            Some(first) => first.to_ascii_uppercase().to_string() + c.as_str(),
            None => String::new(),
        }
    }).collect::<Vec<_>>().join(" ")
}

// ---------- tokens, terms, stemming ----------

pub fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() { return 0; }
    let (mut chars, mut words, mut symbols) = (0usize, 0usize, 0usize);
    let mut in_word = false;
    if text.is_ascii() {
        for &b in text.as_bytes() {
            chars += 1;
            if b.is_ascii_whitespace() {
                in_word = false;
            } else {
                if !in_word { words += 1; in_word = true; }
                if !b.is_ascii_alphanumeric() { symbols += 1; }
            }
        }
    } else {
        for c in text.chars() {
            chars += 1;
            if c.is_whitespace() { in_word = false; }
            else {
                if !in_word { words += 1; in_word = true; }
                if !c.is_alphanumeric() { symbols += 1; }
            }
        }
    }
    let est = (chars as f64 / 4.0).max(words as f64 * 1.25) + symbols as f64 * 0.35;
    est.ceil() as usize
}

/// Sorted for binary search (checked by a unit test).
const STOPWORDS: &[&str] = &[
    "a", "aap", "ab", "about", "agar", "all", "also", "an", "and", "any", "are", "as",
    "at", "aur", "be", "been", "between", "bhi", "but", "by", "can", "could", "did", "do",
    "does", "down", "each", "for", "from", "had", "hai", "hain", "has", "have", "he", "her",
    "here", "him", "his", "ho", "how", "i", "if", "in", "into", "is", "it", "just",
    "kab", "kahan", "kaise", "kar", "karo", "ke", "ki", "ko", "kuch", "kya", "kyun", "lekin",
    "main", "may", "me", "mein", "mera", "meri", "might", "more", "most", "mujhe", "my", "nahi",
    "no", "not", "of", "off", "on", "only", "or", "other", "our", "out", "over", "own",
    "par", "per", "phir", "same", "se", "she", "should", "so", "some", "such", "tha", "than",
    "that", "the", "their", "them", "then", "there", "these", "they", "thi", "this", "those", "through",
    "to", "toh", "too", "tum", "under", "up", "us", "use", "used", "using", "very", "via",
    "was", "we", "were", "what", "when", "where", "which", "who", "whom", "why", "will", "with",
    "within", "woh", "would", "yeh", "you", "your",
];

/// Urdu-script function words (2 bytes/char, so the ASCII length gate
/// below cannot cover them).
const URDU_STOPWORDS: &[&str] = &[
    "ہے", "ہیں", "کا", "کی", "کے", "کو", "میں", "سے", "اور", "یا", "بھی",
    "نہیں", "کیا", "کب", "کہاں", "کیسے", "کیوں", "میرا", "میری", "مجھے",
    "یہ", "وہ", "پر", "تھا", "تھی", "اگر", "لیکن", "پھر", "اب",
];

fn is_stopword(w: &str) -> bool {
    if !w.is_ascii() {
        return URDU_STOPWORDS.contains(&w);
    }
    // every ASCII stopword is 1-7 chars; skip the search for longer terms
    w.len() <= 7 && STOPWORDS.binary_search(&w).is_ok()
}

/// Light suffix stemming so "indexing / indexed / indexes" meet in the
/// middle. Deliberately conservative: wrong stems hurt exact search.
/// In-place: no allocation.
pub fn stem_in_place(w: &mut String) {
    if w.len() <= 4 { return; }
    for (suffix, replacement) in [
        ("ational", "ate"), ("iveness", "ive"), ("fulness", "ful"), ("ousness", "ous"),
        ("ies", "y"), ("ing", ""), ("edly", ""), ("ed", ""), ("ly", ""), ("es", ""), ("s", ""),
    ] {
        if let Some(base) = w.strip_suffix(suffix) {
            if base.len() >= 3 && !base.ends_with('s') {
                let base_len = base.len();
                w.truncate(base_len);
                w.push_str(replacement);
                // undouble final consonant: "stopping" -> "stop"
                if suffix == "ing" || suffix == "ed" {
                    let b = w.as_bytes();
                    let n = b.len();
                    if n >= 2 && b[n - 1] == b[n - 2]
                        && !matches!(b[n - 1], b'a' | b'e' | b'i' | b'o' | b'u') {
                        w.pop();
                    }
                }
                return;
            }
        }
    }
}

pub fn stem(word: &str) -> String {
    let mut w = word.to_string();
    stem_in_place(&mut w);
    w
}

/// Visit every indexable term in `text` (lowercased, stemmed, stopwords
/// removed, snake_case/camelCase identifiers also split into parts).
/// The callback receives a borrowed term backed by a reused buffer, so
/// counting terms into a map allocates only for terms not already present.
pub fn for_each_term(text: &str, f: &mut impl FnMut(&str)) {
    fn emit(cur: &mut String, f: &mut impl FnMut(&str)) {
        if cur.len() >= 2 && !is_stopword(cur) {
            if cur.contains('_') {
                // whole identifier first (as in 7.0), then its parts
                let whole = cur.clone();
                stem_in_place(cur);
                f(cur);
                for part in whole.split('_') {
                    if part.len() >= 3 && !is_stopword(part) {
                        let mut p = part.to_string();
                        stem_in_place(&mut p);
                        f(&p);
                    }
                }
            } else {
                stem_in_place(cur);
                f(cur);
            }
        }
        cur.clear();
    }
    let mut cur = String::with_capacity(24);
    let mut prev_lower = false;
    if text.is_ascii() {
        for &b in text.as_bytes() {
            if b.is_ascii_alphanumeric() || b == b'_' {
                if b.is_ascii_uppercase() && prev_lower && cur.len() >= 3 {
                    // camelCase boundary: emit the head, keep building the
                    // whole identifier as head_rest so parts still index
                    let head = cur.clone();
                    emit(&mut cur.clone(), f);
                    cur = head;
                    cur.push('_');
                }
                prev_lower = b.is_ascii_lowercase();
                cur.push(b.to_ascii_lowercase() as char);
            } else {
                prev_lower = false;
                emit(&mut cur, f);
            }
        }
    } else {
        for c in text.chars() {
            if c.is_alphanumeric() || c == '_' {
                if c.is_uppercase() && prev_lower && cur.len() >= 3 {
                    let head = cur.clone();
                    emit(&mut cur.clone(), f);
                    cur = head;
                    cur.push('_');
                }
                prev_lower = c.is_lowercase();
                cur.extend(c.to_lowercase());
            } else {
                prev_lower = false;
                emit(&mut cur, f);
            }
        }
    }
    emit(&mut cur, f);
}

pub fn terms(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for_each_term(text, &mut |t| out.push(t.to_string()));
    out
}

// ---------- masking: secrets + PII ----------

/// Mask and report how many spans were masked (Proof Mode receipt).
/// Count = mask markers introduced by masking (pre-existing "[MASKED]"
/// text in the source is not counted).
pub fn mask_secrets_counted(text: &str) -> (String, usize) {
    let masked = mask_secrets(text);
    let count = |t: &str| t.matches("[MASKED]").count() + t.matches("[EMAIL]").count();
    let n = count(&masked).saturating_sub(count(text));
    (masked, n)
}

pub fn mask_secrets(text: &str) -> String {
    // Fast path: most lines contain nothing maskable. A line needs the
    // full treatment only if it has an '@' (email), a digit (card/CNIC),
    // or one of the secret keywords / token prefixes. Ordinary lines are
    // copied straight into the output: no lowercasing, no per-line alloc.
    let mut out = String::with_capacity(text.len());
    for (i, line) in text.lines().enumerate() {
        if i > 0 { out.push('\n'); }
        if line_needs_masking(line) {
            out.push_str(&mask_line(line));
        } else {
            out.push_str(line);
        }
    }
    if text.ends_with('\n') { out.push('\n'); }
    out
}

const MASK_KEYWORDS: &[&str] = &[
    "api_key", "apikey", "api-key", "secret", "password", "passwd",
    "access_token", "auth_token", "private_key", "access_key",
    "client_secret", "authorization", "bearer ",
];
const MASK_PREFIXES: &[&str] = &[
    "sk-", "sk_live_", "rk_live_", "ghp_", "gho_", "ghu_", "github_pat_",
    "AKIA", "xoxb-", "xoxp-", "AIza", "-----BEGIN", "glpat-",
    "hf_", "npm_", "pypi-", "dop_v1_", "sk-proj-",
];

fn line_needs_masking(line: &str) -> bool {
    let bytes = line.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'@' || b.is_ascii_digit() { return true; }
        // only positions that can start a keyword/prefix pay for matching
        let lower = b.to_ascii_lowercase();
        if matches!(lower, b'a' | b'b' | b'c' | b'd' | b'g' | b'h' | b'n' | b'p' | b's' | b'x' | b'-') {
            let rest = &line[i..];
            for kw in MASK_KEYWORDS {
                if rest.len() >= kw.len()
                    && rest.as_bytes()[..kw.len()].eq_ignore_ascii_case(kw.as_bytes()) {
                    return true;
                }
            }
            for pre in MASK_PREFIXES {
                if rest.starts_with(pre) { return true; }
            }
        }
    }
    false
}

fn mask_line(line: &str) -> String {
    let lower = line.to_ascii_lowercase();
    for key in ["api_key", "apikey", "api-key", "secret", "password", "passwd",
                "access_token", "auth_token", "private_key", "access_key",
                "client_secret", "authorization"] {
        if let Some(pos) = lower.find(key) {
            let after = &line[pos + key.len()..];
            if let Some(sep) = after.find([':', '=']) {
                if sep <= 4 {
                    let keep = pos + key.len() + sep + 1;
                    return format!("{} [MASKED]", &line[..keep]);
                }
            }
        }
    }
    if let Some(pos) = lower.find("bearer ") {
        let end = line[pos + 7..].find(char::is_whitespace)
            .map(|e| pos + 7 + e).unwrap_or(line.len());
        if end - (pos + 7) >= 8 {
            return format!("{}[MASKED]{}", &line[..pos + 7], &line[end..]);
        }
    }
    let mut result = line.to_string();
    for prefix in ["sk-", "sk_live_", "rk_live_", "ghp_", "gho_", "ghu_", "github_pat_",
                   "AKIA", "xoxb-", "xoxp-", "AIza", "-----BEGIN", "glpat-",
                   "hf_", "npm_", "pypi-", "dop_v1_", "sk-proj-"] {
        let mut search_from = 0;
        while let Some(rel) = result[search_from..].find(prefix) {
            let pos = search_from + rel;
            let end = result[pos..].find(|c: char| c.is_whitespace() || c == '"' || c == '\'')
                .map(|e| pos + e).unwrap_or(result.len());
            if end - pos >= prefix.len() + 6 {
                result.replace_range(pos..end, "[MASKED]");
                search_from = pos + 8;
            } else {
                search_from = pos + prefix.len();
            }
        }
    }
    mask_pii(&result)
}

/// Mask emails, card-like numbers, CNIC-like IDs and long phone numbers.
/// Conservative on purpose: course codes and dates must survive.
fn mask_pii(line: &str) -> String {
    // Multi-token shapes first (spaced IBAN / CNIC / phone), which a
    // per-token pass cannot see.
    let line_owned = mask_spaced_pii(line);
    let line = &line_owned;
    let mut out = String::with_capacity(line.len());
    for token in line.split_inclusive(char::is_whitespace) {
        let trimmed = token.trim();
        let core = trimmed.trim_matches(|c| matches!(c, '"' | '\'' | '(' | ')' | ',' | ';' | '<' | '>'));
        let masked = if is_email(core) {
            "[EMAIL]".to_string()
        } else if is_card_like(core) || is_cnic_like(core) || is_cnic_plain(core)
            || is_iban_like(core) || is_phone_like(core) {
            "[MASKED]".to_string()
        } else {
            token.to_string()
        };
        if masked != token && !token.trim().is_empty() {
            // preserve surrounding whitespace/punctuation roughly
            let lead_len = token.len() - token.trim_start().len();
            let trail_len = token.len() - token.trim_end().len();
            out.push_str(&token[..lead_len]);
            out.push_str(&masked);
            out.push_str(&token[token.len() - trail_len..]);
        } else {
            out.push_str(token);
        }
    }
    out
}


/// Scan a line for spaced/dashed PII shapes and replace each span with
/// [MASKED]: IBAN in groups of 4, CNIC 5-7-1 with '-' or ' ', Pakistani
/// mobile numbers (+92 / 0092 / 03xx with optional separators).
/// Validators (IBAN mod-97, exact digit counts) keep course codes,
/// dates and ordinary numbers intact.
fn mask_spaced_pii(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0usize;
    while i < bytes.len() {
        // candidate starts at a word boundary
        let boundary = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'+');
        if boundary {
            if let Some(end) = match_iban_span(&line[i..]) {
                out.push_str("[MASKED]");
                i += end;
                continue;
            }
            if let Some(end) = match_cnic_span(&line[i..]) {
                out.push_str("[MASKED]");
                i += end;
                continue;
            }
            if let Some(end) = match_phone_span(&line[i..]) {
                out.push_str("[MASKED]");
                i += end;
                continue;
            }
        }
        // copy one char (UTF-8 safe)
        let ch_len = line[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        out.push_str(&line[i..i + ch_len]);
        i += ch_len;
    }
    out
}

fn digit_run(s: &str, start: usize, count: usize) -> bool {
    s.as_bytes().get(start..start + count)
        .map(|b| b.iter().all(|c| c.is_ascii_digit()))
        .unwrap_or(false)
}

/// CNIC: 5 digits, sep, 7 digits, sep, 1 digit (sep '-' or ' ', same both).
fn match_cnic_span(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if b.len() < 15 || !digit_run(s, 0, 5) {
        return None;
    }
    let sep = b[5];
    if sep != b'-' && sep != b' ' {
        return None;
    }
    if !digit_run(s, 6, 7) || b.get(13) != Some(&sep) || !digit_run(s, 14, 1) {
        return None;
    }
    // not part of a longer digit run
    if b.get(15).map(|c| c.is_ascii_digit()).unwrap_or(false) {
        return None;
    }
    Some(15)
}

/// Pakistani mobile: (+92|0092|0) 3XX sep? XXXXXXX, sep '-' or ' ' or none.
fn match_phone_span(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = 0usize;
    if s.starts_with("+92") {
        i = 3;
    } else if s.starts_with("0092") {
        i = 4;
    } else if s.starts_with('0') {
        i = 1;
    } else {
        return None;
    }
    if b.get(i) == Some(&b' ') || b.get(i) == Some(&b'-') {
        i += 1;
    }
    // subscriber part must start with 3 (mobile ranges)
    if b.get(i) != Some(&b'3') || !digit_run(s, i, 3) {
        return None;
    }
    i += 3;
    if b.get(i) == Some(&b' ') || b.get(i) == Some(&b'-') {
        i += 1;
    }
    if !digit_run(s, i, 7) {
        return None;
    }
    i += 7;
    if b.get(i).map(|c| c.is_ascii_digit()).unwrap_or(false) {
        return None;
    }
    Some(i)
}

/// IBAN: 2 letters, 2 digits, then alnum groups (spaces allowed),
/// total 15–34 alnum chars, mod-97 == 1.
fn match_iban_span(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if b.len() < 15
        || !b[0].is_ascii_alphabetic()
        || !b[1].is_ascii_alphabetic()
        || !b[2].is_ascii_digit()
        || !b[3].is_ascii_digit()
    {
        return None;
    }
    // Collect alnum chars allowing single spaces between groups of 4.
    // Remember the longest prefix that is a valid IBAN (mod-97 == 1);
    // trailing words after a spaced IBAN must not invalidate it.
    let mut compact = String::new();
    let mut i = 0usize;
    let mut best: Option<usize> = None;
    while i < b.len() && compact.len() < 34 {
        if b[i].is_ascii_alphanumeric() {
            compact.push((b[i] as char).to_ascii_uppercase());
            i += 1;
            if compact.len() >= 15 && iban_mod97_ok(&compact) {
                best = Some(i);
            }
        } else if b[i] == b' ' && compact.len() >= 4 && compact.len() % 4 == 0
            && b.get(i + 1).map(|c| c.is_ascii_alphanumeric()).unwrap_or(false)
        {
            i += 1;
        } else {
            break;
        }
    }
    best
}

fn iban_mod97_ok(iban: &str) -> bool {
    if iban.len() < 15 || iban.len() > 34 {
        return false;
    }
    let rearranged: String = iban[4..].chars().chain(iban[..4].chars()).collect();
    let mut rem: u32 = 0;
    for c in rearranged.chars() {
        if let Some(d) = c.to_digit(10) {
            rem = (rem * 10 + d) % 97;
        } else if c.is_ascii_alphabetic() {
            let v = (c as u32) - ('A' as u32) + 10;
            rem = (rem * 10 + v / 10) % 97;
            rem = (rem * 10 + v % 10) % 97;
        } else {
            return false;
        }
    }
    rem == 1
}

fn is_iban_like(s: &str) -> bool {
    let compact: String = s.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    compact.len() == s.len()
        && compact.len() >= 15
        && compact.as_bytes()[0].is_ascii_alphabetic()
        && compact.as_bytes()[1].is_ascii_alphabetic()
        && iban_mod97_ok(&compact.to_ascii_uppercase())
}

fn is_phone_like(s: &str) -> bool {
    match_phone_span(s) == Some(s.len())
}

/// CNIC without dashes: exactly 13 digits. (A 13-digit Luhn-valid card
/// is masked either way; ordinary 13-digit references are rare enough
/// that privacy wins — documented in EVAL/privacy notes.)
fn is_cnic_plain(s: &str) -> bool {
    s.len() == 13 && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_email(s: &str) -> bool {
    let mut parts = s.split('@');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(user), Some(domain), None) => {
            !user.is_empty() && domain.contains('.')
                && domain.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))
                && user.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '+' | '%'))
        }
        _ => false,
    }
}

fn is_card_like(s: &str) -> bool {
    let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    (13..=19).contains(&digits.len())
        && s.chars().all(|c| c.is_ascii_digit() || c == '-' || c == ' ')
        && digits.len() >= 13
        // Luhn check to avoid masking long reference numbers
        && luhn_ok(&digits)
}

fn luhn_ok(digits: &str) -> bool {
    let mut sum = 0u32;
    for (i, c) in digits.chars().rev().enumerate() {
        let mut d = c.to_digit(10).unwrap_or(0);
        if i % 2 == 1 {
            d *= 2;
            if d > 9 { d -= 9; }
        }
        sum += d;
    }
    sum % 10 == 0
}

fn is_cnic_like(s: &str) -> bool {
    // Pakistani CNIC shape: 35202-1234567-1
    let parts: Vec<&str> = s.split('-').collect();
    parts.len() == 3
        && parts[0].len() == 5 && parts[1].len() == 7 && parts[2].len() == 1
        && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_respect_headings_and_code_symbols() {
        let text = format!("# Intro\n{}\n# Methods\n{}", "alpha ".repeat(60), "beta ".repeat(60));
        let chunks = chunk_text(&text, "markdown");
        assert!(chunks.len() >= 2);
        assert_eq!(chunks[0].heading, "Intro");

        let code = format!("fn serve() {{\n{}\n}}\nfn main() {{\n{}\n}}",
            "    let x = compute();\n".repeat(30), "    run();\n".repeat(30));
        let chunks = chunk_text(&code, "code");
        assert!(chunks.iter().any(|c| c.heading == "fn serve"), "{:?}",
            chunks.iter().map(|c| &c.heading).collect::<Vec<_>>());
    }

    #[test]
    fn masking_secrets_and_pii() {
        assert!(mask_secrets("api_key = abc123xyz").contains("[MASKED]"));
        assert!(!mask_secrets("api_key = abc123xyz").contains("abc123xyz"));
        assert!(mask_secrets("mail me at abdullah@example.com please").contains("[EMAIL]"));
        assert!(mask_secrets("card 4242 4242 4242 4242 ok").contains("4242") == false
            || mask_secrets("card 4242424242424242 ok").contains("[MASKED]"));
        assert!(mask_secrets("id 35202-1234567-1 here").contains("[MASKED]"));
        assert_eq!(mask_secrets("normal text about tokens"), "normal text about tokens");
        assert_eq!(mask_secrets("MT1003 sessional on 2026-12-18"), "MT1003 sessional on 2026-12-18");
        // 9.0: IBAN (spaced + compact, mod-97 validated), phone, CNIC forms
        assert!(!mask_secrets("IBAN PK36 SCBL 0000 0011 2345 6702 please").contains("SCBL"));
        assert!(!mask_secrets("iban PK36SCBL0000001123456702 ok").contains("SCBL"));
        assert!(!mask_secrets("call 0300-1234567 today").contains("0300"));
        assert!(!mask_secrets("call +92 300 1234567 today").contains("1234567"));
        assert!(!mask_secrets("call 00923001234567 today").contains("1234567"));
        assert!(!mask_secrets("cnic 35202 1234567 1 here").contains("35202"));
        assert!(!mask_secrets("cnic 3520212345671 here").contains("35202"));
        // lookalikes survive: invalid IBAN checksum, short numbers, dates
        assert!(mask_secrets("ref PK36 SCBL 0000 0011 2345 6703 end").contains("SCBL"));
        assert_eq!(mask_secrets("room 300, batch 2026, code MT1003"), "room 300, batch 2026, code MT1003");
        let (_, n) = mask_secrets_counted("api_key = abc123xyz\nmail a@b.com");
        assert_eq!(n, 2);
    }

    #[test]
    fn stemming_and_identifiers() {
        assert_eq!(stem("indexing"), stem("indexed"));
        let t = terms("foldmark_goal retrievalIndex");
        assert!(t.iter().any(|x| x == "foldmark"));
        assert!(t.iter().any(|x| x == "goal"));
        assert!(t.iter().any(|x| x == "retriev" || x == "retrieval"));
    }

    #[test]
    fn html_and_entities() {
        let h = strip_html("<html><head><title>x</title></head><body><h1>Hi</h1><p>Body &amp; more &#8212; yes</p><script>evil()</script></body></html>");
        assert!(h.contains("Hi") && h.contains("Body & more — yes") && !h.contains("evil"));
    }

    #[test]
    fn stopwords_sorted_and_terms_callback_matches() {
        assert!(STOPWORDS.windows(2).all(|w| w[0] < w[1]));
        let mut via_cb = Vec::new();
        for_each_term("The foldmark_goal retrievalIndex indexes documents",
            &mut |t| via_cb.push(t.to_string()));
        assert_eq!(via_cb, terms("The foldmark_goal retrievalIndex indexes documents"));
        assert!(!via_cb.iter().any(|t| t == "the"));
    }

    #[test]
    fn masking_fast_path_keeps_ordinary_lines() {
        let text = "plain prose about gardens and libraries\nlet x = compute_value();\n";
        assert_eq!(mask_secrets(text), text);
        // token prefixes without '=' or digits must still be masked
        assert!(!mask_secrets("token ghp_abcdefghijklmnop here").contains("ghp_"));
        assert!(!mask_secrets("Authorization: Bearer abcdefghijklmnop").contains("abcdefghijklmnop"));
        assert!(!mask_secrets("PASSWORD=hunter2value").contains("hunter2value"));
    }

    #[test]
    fn tokens_sane() {
        let t = estimate_tokens("The quick brown fox jumps over the lazy dog.");
        assert!((8..=20).contains(&t), "got {t}");
    }
}
