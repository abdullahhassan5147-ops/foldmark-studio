//! Extraction, chunking, token estimation, stemming and masking.
//!
//! 9.0: allocation-light tokenisation (terms counted in place, binary-search
//! stopwords, ASCII fast paths) and a masking fast path that leaves ordinary
//! lines untouched without lowercasing or copying them. Extraction formats
//! are unchanged from 7.0 (Office/OpenDocument, EPUB, PDF, HTML, email,
//! image metadata + optional local OCR, code-symbol headings).

use crate::inflate::inflate_capped;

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

/// Extraction plus loud warnings (damage, fallback paths). Convert/
/// optimize surface these; nothing degrades silently.
pub fn extract_text_with_warnings(kind: &str, path: &str, bytes: &[u8])
    -> Result<(String, Vec<String>), String>
{
    if kind == "pdf" {
        let report = extract_pdf_report(bytes)?;
        return Ok((report.text, report.warnings));
    }
    if kind == "image" {
        // Loud, never placeholder: Err(ocr_missing:...) propagates;
        // metadata-only success carries an explicit warning.
        let (text, warnings) = extract_image_result(path, bytes)?;
        return Ok((text, warnings));
    }
    let text = extract_text(kind, path, bytes)?;
    let (cleaned, removed) = sanitize_extracted_text(&text);
    let mut warnings = Vec::new();
    if removed > 0 {
        warnings.push(format!(
            "removed {removed} replacement/control/private-use characters from extracted text"));
    }
    // only use the sanitised form when it actually removed garbage,
    // so code/data files keep their exact whitespace otherwise
    Ok((if removed > 0 { cleaned } else { text }, warnings))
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
        "image" => extract_image_result(path, bytes).map(|(t, _)| t),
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
                if tag.len() < 4096 {
                    tag.push(c2);
                }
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

/// Result of PDF extraction with damage accounting. `unmapped_ratio`
/// is the fraction of glyphs no ToUnicode/encoding could map; those
/// glyphs are dropped (never emitted as U+FFFD/control garbage).
#[derive(Clone, Debug, Default)]
pub struct PdfExtraction {
    pub text: String,
    pub warnings: Vec<String>,
    pub pages: usize,
    pub glyphs: usize,
    pub unmapped_glyphs: usize,
    pub removed_garbage_chars: usize,
    /// Math structures reconstructed from glyph geometry with enough
    /// evidence to emit LaTeX (`\frac{a}{b}`, `x^{2}`, `a_{i}`,
    /// `\sqrt{x}`): e.g. a fraction needs a drawn bar between a
    /// raised numerator and a lowered denominator; a script needs
    /// both a smaller font and a baseline offset.
    pub math_reliable: usize,
    /// Math structures inferred from weaker evidence (offset without
    /// a smaller font, or a raised/lowered pair with no fraction
    /// bar). These are emitted in plain notation (`(a)/(b)`,
    /// `x^(2)`), never as confident LaTeX, and counted here so the
    /// uncertainty is flagged instead of hidden.
    pub math_uncertain: usize,
}

impl PdfExtraction {
    pub fn unmapped_ratio(&self) -> f64 {
        if self.glyphs == 0 {
            0.0
        } else {
            self.unmapped_glyphs as f64 / self.glyphs as f64
        }
    }
}

pub fn extract_pdf(bytes: &[u8]) -> Result<String, String> {
    Ok(extract_pdf_report(bytes)?.text)
}

/// NOTE (10.3): LIBRARIES-10.2 recommends lopdf + pdf-extract as a
/// fallback, but neither crate is vendored in this tree nor present
/// in the offline cargo registry cache, and Cargo.lock has no such
/// entries, so they cannot be adopted offline. Until they are
/// vendored (with licence notices), the custom extractor below is
/// the fallback; it now does positional layout/math reconstruction
/// itself. Do not add the dependencies without vendoring: an
/// online-only dependency breaks the offline build.
///
/// Extract PDF text the way the format intends (10.1 blocker fix):
/// parse indirect objects, take only page content streams (never
/// font programs, ToUnicode CMaps, metadata or image streams — the
/// old scanner inflated every stream and parsed literal strings out
/// of font binaries, producing 829k chars of U+FFFD/control garbage
/// on a 42-page calculus PDF while claiming success), decode glyph
/// codes through each font's ToUnicode CMap (falling back to
/// /Differences glyph names, WinAnsi, and the Symbol encoding), then
/// sanitise. If too many glyphs cannot be mapped, extraction fails
/// loudly instead of returning garbage.
pub fn extract_pdf_report(bytes: &[u8]) -> Result<PdfExtraction, String> {
    let objects = parse_pdf_objects(bytes);
    let mut result = PdfExtraction::default();
    let fonts = pdf_fonts(&objects);
    let pages: Vec<&PdfObject> = objects
        .values()
        .filter(|o| is_page_dict(&o.dict))
        .collect();
    let mut page_texts: Vec<String> = Vec::new();
    if !pages.is_empty() {
        // deterministic page order: object number order matches the
        // page tree in practice for generated PDFs; /Kids order is
        // honoured when a Pages node lists it explicitly.
        let ordered = order_pages(&objects, &pages);
        result.pages = ordered.len();
        for page in ordered {
            let resources = page_font_resources(&objects, page);
            let mut text = String::new();
            for content_ref in content_refs(&page.dict) {
                if let Some(obj) = objects.get(&content_ref) {
                    if let Some(stream) = &obj.stream {
                        decode_content_stream(
                            stream, &resources, &fonts, &mut text, &mut result);
                    }
                }
            }
            page_texts.push(text);
        }
    }
    if page_texts.iter().all(|t| t.trim().len() < 20) {
        // No usable page tree (compressed xref/object streams, or a
        // minimal hand-made PDF): fall back to streams that actually
        // look like content streams, still skipping font/image/
        // metadata streams, still sanitising.
        let mut text = String::new();
        for obj in objects.values() {
            let Some(stream) = &obj.stream else { continue };
            if is_non_content_stream(&obj.dict) {
                continue;
            }
            if contains_bytes(stream, b"BT") && (contains_bytes(stream, b"Tj")
                || contains_bytes(stream, b"TJ"))
            {
                decode_content_stream(stream, &HashMap::new(), &fonts,
                                      &mut text, &mut result);
                text.push('\n');
            }
        }
        if text.trim().len() >= 20 {
            page_texts = vec![text];
            result.pages = result.pages.max(1);
            result.warnings.push(
                "pdf: page tree not readable; used content-stream fallback".into());
        }
    }
    let joined = page_texts.join("\n\n");
    let (cleaned, removed) = sanitize_extracted_text(&joined);
    let cleaned = repair_fraction_spacing(&cleaned);
    result.removed_garbage_chars = removed;
    result.text = cleaned;
    if result.unmapped_glyphs > 0 {
        result.warnings.push(format!(
            "pdf: {} of {} glyphs ({:.1}%) had no Unicode mapping and were dropped",
            result.unmapped_glyphs, result.glyphs,
            result.unmapped_ratio() * 100.0));
    }
    if removed > 0 {
        result.warnings.push(format!(
            "pdf: removed {removed} replacement/control/private-use characters"));
    }
    if result.math_uncertain > 0 {
        result.warnings.push(format!(
            "pdf: {} math structure(s) inferred without full geometric \
             evidence ({} reliable); uncertain ones are written in plain \
             notation such as (a)/(b) or x^(2), not LaTeX",
            result.math_uncertain, result.math_reliable));
    }
    let alnum = result.text.chars().filter(|c| c.is_alphanumeric()).count();
    let total = result.text.chars().count().max(1);
    if result.text.trim().len() < 20 {
        if ocr_enabled() {
            if let Some(text) = ocr_scanned_pdf(bytes) {
                result.text = sanitize_extracted_text(&text).0;
                result.warnings.push("pdf: text from local OCR (no text layer)".into());
                return Ok(result);
            }
        }
        return Err(if ocr_status() == "missing" {
            "ocr_missing: scanned PDF NOT indexed — tesseract not installed (also needs poppler-utils pdftoppm)".into()
        } else {
            "pdf: no extractable text (scanned PDF; local OCR found nothing usable)".into()
        });
    }
    if result.unmapped_ratio() > 0.25 || (alnum as f64 / total as f64) < 0.25 {
        // Loud refusal: returning this as "converted" would poison
        // every downstream package with silent symbol loss.
        if ocr_enabled() {
            if let Some(text) = ocr_scanned_pdf(bytes) {
                result.text = sanitize_extracted_text(&text).0;
                result.warnings.push(format!(
                    "pdf: text layer unreliable ({:.0}% glyphs unmapped); used local OCR instead",
                    result.unmapped_ratio() * 100.0));
                return Ok(result);
            }
        }
        return Err(format!(
            "pdf extraction unreliable: {:.0}% of glyphs have no Unicode mapping \
             ({} of {}); refusing to return garbage — install poppler-utils + \
             tesseract for local OCR, or convert with a tool that reads ToUnicode",
            result.unmapped_ratio() * 100.0,
            result.unmapped_glyphs, result.glyphs));
    }
    Ok(result)
}

/// Strip U+FFFD, control characters (except newline/tab) and
/// private-use codepoints; collapse horizontal whitespace runs and
/// blank-line bloat while keeping line structure. Returns the cleaned
/// text and how many garbage characters were removed.
pub fn sanitize_extracted_text(text: &str) -> (String, usize) {
    let mut removed = 0usize;
    let mut out = String::with_capacity(text.len());
    let mut blank_run = 0usize;
    for line in text.lines() {
        let mut cleaned = String::with_capacity(line.len());
        let mut last_space = true; // trims leading space too
        for c in line.chars() {
            match c {
                '\u{FFFD}' => removed += 1,
                c if ('\u{E000}'..='\u{F8FF}').contains(&c) => removed += 1,
                c if c.is_control() && c != '\t' => removed += 1,
                ' ' | '\t' => {
                    if !last_space {
                        cleaned.push(' ');
                        last_space = true;
                    }
                }
                c => {
                    cleaned.push(c);
                    last_space = false;
                }
            }
        }
        let cleaned = cleaned.trim_end();
        if cleaned.is_empty() {
            blank_run += 1;
            if blank_run <= 1 && !out.is_empty() {
                out.push('\n');
            }
        } else {
            blank_run = 0;
            out.push_str(cleaned);
            out.push('\n');
        }
    }
    (out.trim().to_string() + "\n", removed)
}

/// "1 / 2" -> "1/2" when both sides are digits (TJ kerning often
/// splits fractions); other slashes are left alone.
fn repair_fraction_spacing(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == ' '
            && i + 3 < chars.len()
            && chars[i + 1] == '/'
            && chars[i + 2] == ' '
            && out.chars().last().map(|c| c.is_ascii_digit()).unwrap_or(false)
            && chars[i + 3].is_ascii_digit()
        {
            out.push('/');
            i += 3;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

use std::collections::HashMap;

struct PdfObject {
    num: u32,
    dict: String,
    stream: Option<Vec<u8>>,
}

/// Parse indirect objects (`n g obj ... endobj`). Streams are decoded
/// only when FlateDecode (capped); other filters yield no stream
/// rather than garbage. Object streams / xref streams are not
/// expanded (the content-stream fallback covers those files, with a
/// warning).
fn parse_pdf_objects(bytes: &[u8]) -> HashMap<u32, PdfObject> {
    let mut objects = HashMap::new();
    // Aggregate retained-stream budget: per-stream caps alone let a
    // crafted PDF retain 100k x 64 MiB decoded streams.
    let mut retained_stream_bytes = 0usize;
    let mut search_from = 0usize;
    while let Some(rel) = find_bytes(&bytes[search_from..], b" obj") {
        let obj_kw = search_from + rel;
        // object number is the integer before " g obj"
        let header_start = {
            let mut i = obj_kw;
            while i > 0 && (bytes[i - 1].is_ascii_digit() || bytes[i - 1] == b' ') {
                i -= 1;
            }
            i
        };
        let header = String::from_utf8_lossy(&bytes[header_start..obj_kw]);
        let mut parts = header.split_whitespace();
        let num: Option<u32> = parts.next().and_then(|p| p.parse().ok());
        let body_start = obj_kw + 4;
        let Some(end_rel) = find_bytes(&bytes[body_start..], b"endobj") else {
            break;
        };
        let body_end = body_start + end_rel;
        search_from = body_end + 6;
        let Some(num) = num else { continue };
        if objects.len() > 100_000 {
            break;
        }
        let body = &bytes[body_start..body_end];
        let (dict, stream) = match find_bytes(body, b"stream") {
            Some(srel) if !is_stream_keyword_false_positive(body, srel) => {
                let dict = String::from_utf8_lossy(&body[..srel]).to_string();
                let mut data_start = srel + 6;
                if body.get(data_start) == Some(&b'\r') {
                    data_start += 1;
                }
                if body.get(data_start) == Some(&b'\n') {
                    data_start += 1;
                }
                let data_end = find_bytes(&body[data_start..], b"endstream")
                    .map(|e| data_start + e)
                    .unwrap_or(body.len());
                let mut raw = &body[data_start..data_end];
                while raw.last().map(|b| matches!(b, b'\n' | b'\r')).unwrap_or(false) {
                    raw = &raw[..raw.len() - 1];
                }
                let remaining = MAX_AGGREGATE_DECOMPRESSED_BYTES
                    .saturating_sub(retained_stream_bytes);
                let decoded = if remaining == 0 {
                    None
                } else if dict.contains("FlateDecode") {
                    crate::inflate::unzlib_capped(
                        raw, MAX_ZIP_ENTRY_BYTES.min(remaining)).ok()
                } else if dict.contains("/Filter") {
                    None // DCT/JBIG2/etc: not text, never guess
                } else if raw.len() <= remaining {
                    Some(raw.to_vec())
                } else {
                    None
                };
                if let Some(d) = &decoded {
                    retained_stream_bytes += d.len();
                }
                (dict, decoded)
            }
            _ => (String::from_utf8_lossy(body).to_string(), None),
        };
        objects.insert(num, PdfObject { num, dict, stream });
    }
    objects
}

fn is_stream_keyword_false_positive(body: &[u8], at: usize) -> bool {
    // "endstream" contains "stream"; a real stream keyword follows
    // the dictionary close ">>"
    at >= 3 && &body[at - 3..at] == b"end"
}

fn contains_bytes(hay: &[u8], needle: &[u8]) -> bool {
    find_bytes(hay, needle).is_some()
}

fn is_page_dict(dict: &str) -> bool {
    // /Type /Page but not /Type /Pages
    let mut rest = dict;
    while let Some(pos) = rest.find("/Type") {
        let after = rest[pos + 5..].trim_start();
        if let Some(after) = after.strip_prefix("/Page") {
            if !after.starts_with('s') {
                return true;
            }
        }
        rest = &rest[pos + 5..];
    }
    false
}

fn is_non_content_stream(dict: &str) -> bool {
    dict.contains("/FontFile")
        || dict.contains("/Subtype /Image")
        || dict.contains("/Subtype/Image")
        || dict.contains("/Type /Metadata")
        || dict.contains("/Type/Metadata")
        || dict.contains("/ObjStm")
        || dict.contains("/Type /XRef")
        || dict.contains("/Type/XRef")
        || dict.contains("beginbfchar")
        || dict.contains("/ToUnicode")
        || dict.contains("/BaseFont")
}

/// Parse `/Key N G R` reference.
fn dict_ref(dict: &str, key: &str) -> Option<u32> {
    let pos = dict.find(key)?;
    let after = dict[pos + key.len()..].trim_start();
    let mut parts = after.split_whitespace();
    let num: u32 = parts.next()?.parse().ok()?;
    let _gen: u32 = parts.next()?.parse().ok()?;
    if parts.next()? == "R" {
        Some(num)
    } else {
        None
    }
}

fn content_refs(dict: &str) -> Vec<u32> {
    let Some(pos) = dict.find("/Contents") else {
        return Vec::new();
    };
    let after = &dict[pos + "/Contents".len()..];
    let after = after.trim_start();
    if let Some(array) = after.strip_prefix('[') {
        let end = array.find(']').unwrap_or(array.len());
        let nums: Vec<u32> = array[..end]
            .split_whitespace()
            .filter_map(|p| p.parse().ok())
            .collect();
        // refs are (num gen R) triples; numbers come in pairs
        return nums.into_iter().step_by(2).collect();
    }
    dict_ref(dict, "/Contents").into_iter().collect()
}

fn order_pages<'a>(objects: &HashMap<u32, PdfObject>,
                   pages: &[&'a PdfObject]) -> Vec<&'a PdfObject> {
    // honour /Kids order from any Pages node that lists page refs
    for obj in objects.values() {
        if obj.dict.contains("/Type /Pages") || obj.dict.contains("/Type/Pages") {
            if let Some(kids_pos) = obj.dict.find("/Kids") {
                let after = &obj.dict[kids_pos..];
                if let Some(open) = after.find('[') {
                    if let Some(close) = after[open..].find(']') {
                        let nums: Vec<u32> = after[open + 1..open + close]
                            .split_whitespace()
                            .filter_map(|p| p.parse().ok())
                            .collect();
                        let ordered: Vec<&PdfObject> = nums
                            .into_iter()
                            .step_by(2)
                            .filter_map(|n| pages.iter().find(|p| p.num == n).copied())
                            .collect();
                        if ordered.len() == pages.len() && !ordered.is_empty() {
                            return ordered;
                        }
                    }
                }
            }
        }
    }
    let mut sorted: Vec<&PdfObject> = pages.to_vec();
    sorted.sort_by_key(|p| p.num);
    sorted
}

/// Font resource name (e.g. "F12") -> font object number, walking
/// /Resources (inline or referenced) and inheriting from /Parent.
fn page_font_resources(objects: &HashMap<u32, PdfObject>,
                       page: &PdfObject) -> HashMap<String, u32> {
    let mut resources = HashMap::new();
    let mut current = Some(page);
    let mut depth = 0;
    while let Some(obj) = current {
        depth += 1;
        if depth > 16 {
            break;
        }
        let mut dicts: Vec<&str> = vec![obj.dict.as_str()];
        if let Some(res_ref) = dict_ref(&obj.dict, "/Resources") {
            if let Some(res_obj) = objects.get(&res_ref) {
                dicts.push(res_obj.dict.as_str());
                if let Some(font_ref) = dict_ref(&res_obj.dict, "/Font") {
                    if let Some(font_obj) = objects.get(&font_ref) {
                        dicts.push(font_obj.dict.as_str());
                    }
                }
            }
        }
        for dict in dicts {
            parse_font_resource_dict(dict, &mut resources);
        }
        current = dict_ref(&obj.dict, "/Parent")
            .and_then(|n| objects.get(&n));
    }
    resources
}

fn parse_font_resource_dict(dict: &str, out: &mut HashMap<String, u32>) {
    // /F12 34 0 R patterns anywhere in a resources/font dict
    let tokens: Vec<&str> = dict.split_whitespace().collect();
    for w in tokens.windows(4) {
        if w[0].starts_with('/') && w[3] == "R" {
            if let (Ok(num), Ok(_gen)) = (w[1].parse::<u32>(), w[2].parse::<u32>()) {
                let name = w[0][1..].trim_matches(|c| matches!(c, '<' | '>' | '[' | ']'));
                if !name.is_empty()
                    && !matches!(name, "Type" | "Parent" | "Contents" | "Resources"
                        | "Font" | "ToUnicode" | "Encoding" | "BaseFont"
                        | "DescendantFonts" | "FontDescriptor" | "XObject"
                        | "ProcSet" | "MediaBox" | "CropBox" | "Annots")
                {
                    out.entry(name.to_string()).or_insert(num);
                }
            }
        }
    }
}

struct PdfFont {
    base_font: String,
    /// code -> unicode string, from ToUnicode CMap
    to_unicode: HashMap<u32, String>,
    code_len: usize,
    /// code -> glyph name, from /Differences
    differences: HashMap<u32, String>,
    is_symbol: bool,
}

fn pdf_fonts(objects: &HashMap<u32, PdfObject>) -> HashMap<u32, PdfFont> {
    let mut fonts = HashMap::new();
    for obj in objects.values() {
        if !obj.dict.contains("/BaseFont") {
            continue;
        }
        let base_font = obj.dict
            .split("/BaseFont")
            .nth(1)
            .map(|s| s.trim_start().trim_start_matches('/')
                .split_whitespace().next().unwrap_or("").to_string())
            .unwrap_or_default();
        let mut to_unicode = HashMap::new();
        let mut code_len = 1usize;
        if let Some(tu_ref) = dict_ref(&obj.dict, "/ToUnicode") {
            if let Some(tu_obj) = objects.get(&tu_ref) {
                if let Some(stream) = &tu_obj.stream {
                    let cmap = String::from_utf8_lossy(stream);
                    let (map, len) = parse_tounicode_cmap(&cmap);
                    to_unicode = map;
                    code_len = len;
                }
            }
        }
        // Type0 fonts: ToUnicode lives on the parent, encoding on
        // descendants; also check descendant for a CMap.
        if to_unicode.is_empty() {
            if let Some(desc) = dict_ref(&obj.dict, "/DescendantFonts") {
                if let Some(desc_obj) = objects.get(&desc) {
                    if let Some(tu_ref) = dict_ref(&desc_obj.dict, "/ToUnicode") {
                        if let Some(tu_obj) = objects.get(&tu_ref) {
                            if let Some(stream) = &tu_obj.stream {
                                let cmap = String::from_utf8_lossy(stream);
                                let (map, len) = parse_tounicode_cmap(&cmap);
                                to_unicode = map;
                                code_len = len;
                            }
                        }
                    }
                }
            }
        }
        let differences = parse_differences(&obj.dict, objects);
        let is_symbol = base_font.contains("Symbol")
            || base_font.contains("CMSY") || base_font.contains("MSAM")
            || base_font.contains("MSBM") || base_font.contains("CMEX");
        fonts.insert(obj.num, PdfFont {
            base_font, to_unicode, code_len, differences, is_symbol,
        });
    }
    fonts
}

fn parse_differences(dict: &str, objects: &HashMap<u32, PdfObject>) -> HashMap<u32, String> {
    let mut out = HashMap::new();
    let mut search_in: Vec<String> = vec![dict.to_string()];
    if let Some(enc_ref) = dict_ref(dict, "/Encoding") {
        if let Some(enc_obj) = objects.get(&enc_ref) {
            search_in.push(enc_obj.dict.clone());
        }
    }
    for text in &search_in {
        let Some(pos) = text.find("/Differences") else { continue };
        let after = &text[pos..];
        let Some(open) = after.find('[') else { continue };
        let Some(close) = after[open..].find(']') else { continue };
        let inner = &after[open + 1..open + close];
        let mut code: Option<u32> = None;
        for tok in inner.split_whitespace() {
            if let Ok(n) = tok.parse::<u32>() {
                code = Some(n);
            } else if let Some(name) = tok.strip_prefix('/') {
                if let Some(c) = code {
                    out.insert(c, name.to_string());
                    code = Some(c + 1);
                }
            }
        }
    }
    out
}

/// Parse a ToUnicode CMap: beginbfchar pairs and beginbfrange ranges
/// (both `<lo> <hi> <dst>` and `<lo> <hi> [<dst> ...]` forms).
/// Destination is UTF-16BE hex, possibly several codepoints.
fn parse_tounicode_cmap(cmap: &str) -> (HashMap<u32, String>, usize) {
    let mut map = HashMap::new();
    let mut code_len = 1usize;
    let hexes: Vec<&str> = cmap
        .split(|c| c == '<' || c == '>')
        .collect();
    // tokenise into <hex> groups and bare words in order
    #[derive(Debug)]
    enum Tok<'a> {
        Hex(&'a str),
        Word(&'a str),
    }
    let mut toks: Vec<Tok> = Vec::new();
    let mut rest = cmap;
    while !rest.is_empty() {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        if let Some(stripped) = rest.strip_prefix('<') {
            if stripped.starts_with('<') {
                toks.push(Tok::Word("<<"));
                rest = &stripped[1..];
                continue;
            }
            match stripped.find('>') {
                Some(end) => {
                    toks.push(Tok::Hex(&stripped[..end]));
                    rest = &stripped[end + 1..];
                }
                None => break,
            }
        } else if let Some(stripped) = rest.strip_prefix('[') {
            toks.push(Tok::Word("["));
            rest = stripped;
        } else if let Some(stripped) = rest.strip_prefix(']') {
            toks.push(Tok::Word("]"));
            rest = stripped;
        } else {
            let end = rest.find(|c: char| c.is_whitespace() || c == '<' || c == '[')
                .unwrap_or(rest.len());
            toks.push(Tok::Word(&rest[..end]));
            rest = &rest[end..];
        }
    }
    let _ = hexes;
    let parse_code = |hex: &str| -> Option<u32> {
        u32::from_str_radix(hex.trim(), 16).ok()
    };
    let decode_dst = |hex: &str| -> String {
        let hex = hex.trim();
        let bytes: Vec<u8> = (0..hex.len().saturating_sub(1))
            .step_by(2)
            .filter_map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
            .collect();
        if bytes.len() >= 2 && bytes.len() % 2 == 0 {
            let units: Vec<u16> = bytes.chunks_exact(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&units)
        } else {
            String::from_utf8_lossy(&bytes).to_string()
        }
    };
    let mut i = 0usize;
    let mut mode = "";
    while i < toks.len() {
        match &toks[i] {
            Tok::Word("beginbfchar") => mode = "bfchar",
            Tok::Word("beginbfrange") => mode = "bfrange",
            Tok::Word("endbfchar") | Tok::Word("endbfrange") => mode = "",
            Tok::Hex(src) if mode == "bfchar" => {
                if let Some(Tok::Hex(dst)) = toks.get(i + 1) {
                    if let Some(code) = parse_code(src) {
                        code_len = code_len.max((src.trim().len() / 2).max(1));
                        map.insert(code, decode_dst(dst));
                    }
                    i += 1;
                }
            }
            Tok::Hex(lo) if mode == "bfrange" => {
                let (Some(Tok::Hex(hi)), next) = (toks.get(i + 1), toks.get(i + 2)) else {
                    i += 1;
                    continue;
                };
                let (Some(lo_v), Some(hi_v)) = (parse_code(lo), parse_code(hi)) else {
                    i += 1;
                    continue;
                };
                code_len = code_len.max((lo.trim().len() / 2).max(1));
                match next {
                    Some(Tok::Hex(dst)) => {
                        // sequential destinations: last codepoint increments
                        let base = decode_dst(dst);
                        let mut chars: Vec<char> = base.chars().collect();
                        for code in lo_v..=hi_v.min(lo_v + 65535) {
                            map.insert(code, chars.iter().collect());
                            if let Some(last) = chars.last_mut() {
                                if let Some(next_c) = char::from_u32(*last as u32 + 1) {
                                    *last = next_c;
                                }
                            }
                        }
                        i += 2;
                    }
                    Some(Tok::Word("[")) => {
                        let mut code = lo_v;
                        let mut j = i + 3;
                        while j < toks.len() {
                            match &toks[j] {
                                Tok::Hex(dst) => {
                                    if code <= hi_v {
                                        map.insert(code, decode_dst(dst));
                                        code += 1;
                                    }
                                }
                                Tok::Word("]") => break,
                                _ => {}
                            }
                            j += 1;
                        }
                        i = j;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        i += 1;
    }
    (map, code_len)
}

/// One positioned text run from a PDF content stream (or any other
/// positional source such as pdf.js): decoded text, baseline origin
/// in points (PDF user space, y up), and effective font size.
#[derive(Clone, Debug)]
pub struct PositionedRun {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub size: f64,
}

impl PositionedRun {
    /// Rough advance width. Real glyph widths need the font's width
    /// table, which the custom extractor does not parse; 0.5em per
    /// character is close enough for gap/centre geometry (it is
    /// never used to alter the text itself).
    fn width(&self) -> f64 {
        self.text.chars().count() as f64 * 0.5 * self.size.max(1.0)
    }
    fn centre_x(&self) -> f64 {
        self.x + self.width() / 2.0
    }
}

/// A horizontal rule segment (fraction bar, sqrt overline, table
/// rule) in PDF user space.
#[derive(Clone, Copy, Debug)]
pub struct HorizontalBar {
    pub x1: f64,
    pub x2: f64,
    pub y: f64,
}

/// Result of layout reconstruction: text plus how many math
/// structures were emitted as LaTeX (reliable geometry) versus
/// plain notation (uncertain inference).
#[derive(Clone, Debug, Default)]
pub struct LayoutText {
    pub text: String,
    pub math_reliable: usize,
    pub math_uncertain: usize,
}

enum LayoutEvent {
    Run(PositionedRun),
    /// ET / T* / quote operator: a line break unless the next run
    /// geometrically continues the current line (script/fraction).
    SoftBreak,
}

/// Reconstruct reading-order text with layout-aware math from
/// positioned runs in stream order.
///
/// Reliable (LaTeX emitted):
/// - fraction: raised run(s) above a drawn horizontal bar and
///   lowered run(s) below it, both centred within the bar's span
///   -> `\frac{num}{den}`;
/// - superscript/subscript: smaller font (<= 0.85x base) with a
///   baseline offset of 0.22x-1.1x the base size -> `^{...}`/`_{...}`
///   (consecutive script runs group into one script);
/// - sqrt: a run spanned by an overline immediately after `√`
///   -> `\sqrt{...}`.
///
/// Uncertain (plain notation, counted, never confident LaTeX):
/// - raised/lowered centred pair with no bar -> `(num)/(den)`;
/// - baseline offset without a smaller font, hugging the previous
///   run -> `^(...)` / `_(...)`.
///
/// Everything else is preserved verbatim in stream order; new lines
/// come from vertical jumps beyond script range, column restarts,
/// and soft breaks. Second-order scripts (a script on a script,
/// offset ~0.15x base) are joined to the line without markup: the
/// characters survive, the nesting does not. That is a stated
/// limit, not a silent claim.
pub fn layout_runs_to_text(runs: &[PositionedRun], bars: &[HorizontalBar]) -> LayoutText {
    let events: Vec<LayoutEvent> = runs.iter().cloned().map(LayoutEvent::Run).collect();
    layout_events_to_text(&events, bars)
}

fn next_run(events: &[LayoutEvent], mut j: usize) -> Option<(usize, &PositionedRun)> {
    while j < events.len() {
        if let LayoutEvent::Run(r) = &events[j] {
            if !r.text.trim().is_empty() {
                return Some((j, r));
            }
        }
        j += 1;
    }
    None
}

fn layout_events_to_text(events: &[LayoutEvent], bars: &[HorizontalBar]) -> LayoutText {
    // Flatten to runs with soft-break markers kept as indices.
    let mut out = String::new();
    let mut reliable = 0usize;
    let mut uncertain = 0usize;
    let mut line_y: Option<f64> = None;
    let mut base_size = 0.0f64;
    // Dominant font size (char-weighted median): a line that starts
    // with a script-sized run must not redefine "base" as script
    // size, or every following script looks same-size/uncertain.
    let doc_base = {
        let mut sizes: Vec<(f64, usize)> = events.iter().filter_map(|e| match e {
            LayoutEvent::Run(r) if r.size > 0.0 && !r.text.trim().is_empty() => {
                Some((r.size, r.text.chars().count()))
            }
            _ => None,
        }).collect();
        sizes.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let total: usize = sizes.iter().map(|s| s.1).sum();
        let mut acc = 0usize;
        let mut median = 0.0f64;
        for (size, count) in sizes {
            acc += count;
            if acc * 2 >= total {
                median = size;
                break;
            }
        }
        median
    };
    let mut prev_end_x = f64::NEG_INFINITY;
    let mut prev_start_x = f64::NEG_INFINITY;
    let mut i = 0usize;

    let run_at = next_run;

    while i < events.len() {
        let run = match &events[i] {
            LayoutEvent::SoftBreak => {
                // Break unless the next run continues this line as
                // a script or fraction part.
                let continues = match (line_y, run_at(events, i + 1)) {
                    (Some(ly), Some((_, next))) if base_size > 0.0 => {
                        let dy = next.y - ly;
                        next.size <= 0.9 * base_size
                            && dy.abs() >= 0.18 * base_size
                            && dy.abs() <= 1.15 * base_size
                    }
                    _ => false,
                };
                if !continues && line_y.is_some() {
                    if !out.is_empty() && !out.ends_with('\n') {
                        out.push('\n');
                    }
                    line_y = None;
                    prev_end_x = f64::NEG_INFINITY;
                }
                i += 1;
                continue;
            }
            LayoutEvent::Run(r) => r.clone(),
        };
        if run.text.trim().is_empty() {
            // Whitespace-only run: a word gap at most.
            if line_y.is_some() && !out.ends_with([' ', '\n']) && !out.is_empty() {
                out.push(' ');
            }
            i += 1;
            continue;
        }
        let size = if run.size > 0.0 { run.size } else { 10.0 };

        // --- fraction starting a line (no baseline yet) ---
        if line_y.is_none() {
            if let Some((num, den, consumed, is_reliable)) =
                match_fraction(events, i, bars, None, size, false)
            {
                if is_reliable {
                    out.push_str(&format!("\\frac{{{num}}}{{{den}}}"));
                    reliable += 1;
                } else {
                    out.push_str(&format!("({num})/({den})"));
                    uncertain += 1;
                }
                // Main baseline sits a little below the bar, roughly
                // a quarter of the (estimated) base size under the
                // numerator's raised position.
                line_y = Some(run.y - 0.68 * (size / 0.73));
                base_size = size / 0.73;
                prev_end_x = run.x + run.width();
                prev_start_x = run.x;
                i = consumed;
                continue;
            }
            // plain line start
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(run.text.trim_start());
            line_y = Some(run.y);
            base_size = size;
            prev_end_x = run.x + run.width();
            prev_start_x = run.x;
            i += 1;
            continue;
        }

        let ly = line_y.unwrap();
        let base = if base_size > 0.0 { base_size.max(doc_base) } else { size };
        let dy = run.y - ly;
        let small = size <= 0.85 * base;
        let raised = dy >= 0.22 * base && dy <= 1.15 * base;
        let lowered = dy <= -0.22 * base && dy >= -1.15 * base;

        // --- fraction (bar-verified or centred pair) ---
        if raised && (small || size <= 1.05 * base) {
            if let Some((num, den, consumed, is_reliable)) =
                match_fraction(events, i, bars, Some(ly), base, small && dy >= 0.45 * base)
            {
                if is_reliable {
                    out.push_str(&format!("\\frac{{{num}}}{{{den}}}"));
                    reliable += 1;
                } else {
                    out.push_str(&format!("({num})/({den})"));
                    uncertain += 1;
                }
                prev_end_x = run.x + run.width();
                i = consumed;
                continue;
            }
        }

        // --- return to baseline: line started small (script or
        // fraction part), this is ordinary-size text resuming the
        // main baseline, not a script on the small text ---
        if doc_base > 0.0
            && base_size < 0.9 * doc_base
            && size >= 0.95 * doc_base
            && dy.abs() <= 1.15 * base
            && dy.abs() >= 0.18 * base
        {
            let gap = run.x - prev_end_x;
            if gap > 0.3 * base
                && !out.ends_with([' ', '\n', '(', '[', '{'])
                && !run.text.starts_with([' ', ',', '.', ';', ':', ')', ']'])
                && !out.is_empty()
            {
                out.push(' ');
            }
            out.push_str(&run.text);
            line_y = Some(run.y);
            base_size = size;
            prev_end_x = run.x + run.width();
            prev_start_x = run.x;
            i += 1;
            continue;
        }

        // --- superscript / subscript group ---
        // A script hugs the previous run horizontally: it starts
        // near where that run ended (limits under a big operator
        // may start up to ~1.5 base left of the operator's end).
        // A run back at the left margin is the next line, however
        // script-like its vertical offset looks.
        let script_x = run.x >= prev_end_x - 1.5 * base
            && run.x <= prev_end_x + 1.5 * base;
        if (raised || lowered) && script_x {
            let sup = raised;
            let mut group = String::new();
            let mut j = i;
            let mut last_end = prev_end_x;
            while let Some((idx, r)) = run_at(events, j) {
                let rdy = r.y - ly;
                let same_side = if sup {
                    rdy >= 0.22 * base && rdy <= 1.15 * base
                } else {
                    rdy <= -0.22 * base && rdy >= -1.15 * base
                };
                if !same_side || (r.y - run.y).abs() > 0.2 * base {
                    break;
                }
                if !group.is_empty()
                    && r.x - last_end > 0.3 * base
                    && !group.ends_with(' ')
                    && !r.text.starts_with([' ', ',', '.', ';', ':', ')', ']'])
                {
                    group.push(' ');
                }
                group.push_str(r.text.trim());
                last_end = r.x + r.width();
                j = idx + 1;
                // Only group runs that are themselves script-sized
                // or the first run; a following base-size run at a
                // script offset is more likely a new fragment.
                if r.size > 0.9 * base {
                    break;
                }
            }
            if !group.is_empty() {
                if small {
                    out.push_str(&format!(
                        "{}{{{group}}}",
                        if sup { "^" } else { "_" }
                    ));
                    reliable += 1;
                } else {
                    out.push_str(&format!(
                        "{}({group})",
                        if sup { "^" } else { "_" }
                    ));
                    uncertain += 1;
                }
                prev_end_x = last_end;
                i = j;
                continue;
            }
        }

        // --- new line / column ---
        let column_restart = run.x < prev_start_x - 2.0 * base && dy <= 0.05 * base;
        if dy <= -0.6 * base || dy >= 1.15 * base || column_restart {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(run.text.trim_start());
            line_y = Some(run.y);
            base_size = size;
            prev_end_x = run.x + run.width();
            prev_start_x = run.x;
            i += 1;
            continue;
        }

        // --- same line ---
        // sqrt overline: previous token ends with √ and a bar spans
        // this run just above it.
        let sqrt_bar = out.ends_with('√')
            && bars.iter().any(|b| {
                b.x1 <= run.x + 2.0
                    && b.x2 >= run.x + run.width() - 2.0
                    && b.y > run.y + 0.55 * size
                    && b.y < run.y + 1.5 * size
                    && (b.x2 - b.x1) < 40.0 * base
            });
        if sqrt_bar {
            out.pop(); // the √
            out.push_str(&format!("\\sqrt{{{}}}", run.text.trim()));
            reliable += 1;
        } else {
            let gap = run.x - prev_end_x;
            if gap > 0.3 * base
                && !out.ends_with([' ', '\n', '(', '[', '{'])
                && !run.text.starts_with([' ', ',', '.', ';', ':', ')', ']', '!', '?'])
                && !out.is_empty()
            {
                out.push(' ');
            }
            out.push_str(&run.text);
        }
        if size > base_size {
            base_size = size;
        }
        prev_end_x = run.x + run.width();
        prev_start_x = run.x;
        i += 1;
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    LayoutText { text: out, math_reliable: reliable, math_uncertain: uncertain }
}

/// Try to read a fraction whose numerator starts at event `i`.
/// Returns (numerator, denominator, next event index, reliable).
/// Reliable requires a drawn bar between numerator and denominator
/// spanning both centres; without a bar, a centred raised/lowered
/// pair is returned as uncertain. `line_y` is the main baseline
/// when known.
fn match_fraction(
    events: &[LayoutEvent],
    i: usize,
    bars: &[HorizontalBar],
    line_y: Option<f64>,
    base: f64,
    allow_uncertain: bool,
) -> Option<(String, String, usize, bool)> {
    let run_at = |mut j: usize| -> Option<(usize, &PositionedRun)> {
        while j < events.len() {
            if let LayoutEvent::Run(r) = &events[j] {
                if !r.text.trim().is_empty() {
                    return Some((j, r));
                }
            }
            j += 1;
        }
        None
    };
    let (_, first) = run_at(i)?;
    // A superscript sits ~0.37x base above the baseline, a display
    // numerator ~0.68x, an inline numerator ~0.4x. Height alone
    // cannot separate an inline numerator from a superscript that
    // happens to precede a fraction; the bar-width check below
    // (numerator spans most of its bar) does.
    // Candidate bar: below the numerator baseline, above where the
    // denominator will be, spanning the numerator centre, and not a
    // page-width rule.
    // Bar must overlap the numerator horizontally (its centre may
    // sit outside the bar when the numerator is multi-run and this
    // run is an edge fragment) and sit between numerator and the
    // main baseline.
    let bar = bars.iter()
        .filter(|b| {
            (b.x2 - b.x1) >= 3.0
                && (b.x2 - b.x1) < 40.0 * base.max(1.0)
                && b.y < first.y - 0.1 * base
                && b.y > first.y - 1.2 * base
                && b.x2 >= first.x - 3.0
                && b.x1 <= first.x + first.width() + 3.0
                && line_y.map(|ly| b.y > ly - 0.45 * base).unwrap_or(true)
        })
        .min_by(|a, b| {
            (first.y - a.y).abs().partial_cmp(&(first.y - b.y).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        });

    // Group runs in a y-band around the first run: the band admits
    // the numerator's own scripts (above it) while excluding the
    // main baseline and the denominator. Inner scripts join as
    // plain text inside the fraction; their characters survive.
    let group = |start: usize, y_ref: f64, y_lo: f64, y_hi: f64,
                 span: Option<&HorizontalBar>| {
        let mut text = String::new();
        let mut j = start;
        let mut last_end = f64::NEG_INFINITY;
        let mut centre_sum = 0.0;
        let mut count = 0usize;
        let mut min_x = f64::INFINITY;
        let mut max_end = f64::NEG_INFINITY;
        while let Some((idx, r)) = run_at(j) {
            if r.y < y_ref + y_lo || r.y > y_ref + y_hi {
                break;
            }
            if let Some(b) = span {
                if r.centre_x() < b.x1 - 0.5 * base
                    || r.centre_x() > b.x2 + 0.5 * base
                {
                    break;
                }
            }
            if !text.is_empty() && r.x - last_end > 0.3 * base && !text.ends_with(' ') {
                text.push(' ');
            }
            text.push_str(r.text.trim());
            centre_sum += r.centre_x();
            count += 1;
            min_x = min_x.min(r.x);
            max_end = max_end.max(r.x + r.width());
            last_end = r.x + r.width();
            j = idx + 1;
        }
        (text, j,
         if count > 0 { centre_sum / count as f64 } else { 0.0 },
         if count > 0 { max_end - min_x } else { 0.0 })
    };

    // Low (inline-height) numerator: group only same-height runs,
    // so a superscript before a display fraction cannot absorb
    // that fraction's numerator into its group.
    let num_y_hi = match line_y {
        Some(ly) if first.y - ly < 0.45 * base => 0.2 * base,
        _ => 0.65 * base,
    };
    let (num, after_num, num_centre, num_width) =
        group(i, first.y, -0.55 * base, num_y_hi, bar);
    if num.is_empty() {
        return None;
    }
    let (den_idx, den_first) = run_at(after_num)?;
    // Denominator must sit clearly below the numerator (and below
    // the bar when there is one), at script-ish size.
    if den_first.y > first.y - 0.55 * base {
        return None;
    }
    if let Some(b) = bar {
        if den_first.y >= b.y {
            return None;
        }
    }
    if den_first.size > 1.05 * base {
        return None;
    }
    let (den, after_den, den_centre, _den_width) =
        group(den_idx, den_first.y, -0.65 * base, 0.2 * base, bar);
    if den.is_empty() {
        return None;
    }
    match bar {
        Some(b) => {
            if den_centre < b.x1 - 0.5 * base || den_centre > b.x2 + 0.5 * base {
                return None;
            }
            // Low numerator (inline fraction height): it must span
            // a good part of its bar, else this is a superscript
            // standing before someone else's fraction.
            if let Some(ly) = line_y {
                if first.y - ly < 0.45 * base
                    && num_width < 0.45 * (b.x2 - b.x1)
                {
                    return None;
                }
            }
            Some((num, den, after_den, true))
        }
        None => {
            if !allow_uncertain {
                return None;
            }
            // No bar: only a centred pair counts, and only as
            // uncertain. A superscript followed by a subscript
            // (x^2_i) is offset, not centred, and is rejected here.
            // The denominator must also drop well below the main
            // baseline (fraction depth ~0.6x base, subscript ~0.35x).
            if let Some(ly) = line_y {
                if den_first.y > ly - 0.4 * base {
                    return None;
                }
            }
            let width = (first.width()).max(den_first.width()).max(base);
            if (num_centre - den_centre).abs() <= 0.35 * width {
                Some((num, den, after_den, false))
            } else {
                None
            }
        }
    }
}

/// Decode one content stream: text-showing operators with the
/// current font (Tf), positioning operators tracked as real
/// coordinates (BT resets the text matrix, Td/TD move relative to
/// the line start, Tm sets it, Ts is rise, TL leading), and
/// horizontal path segments (m/l/S, thin re) captured as fraction
/// bars / overlines. The positioned runs then go through
/// `layout_events_to_text` for script/fraction reconstruction.
/// Graphics operators other than bar segments are ignored.
fn decode_content_stream(stream: &[u8],
                         resources: &HashMap<String, u32>,
                         fonts: &HashMap<u32, PdfFont>,
                         out: &mut String,
                         stats: &mut PdfExtraction) {
    #[derive(Clone)]
    enum Operand {
        Str(Vec<u8>),
        Name(String),
        Num(f64),
        Array(Vec<Operand>),
    }
    let mut operands: Vec<Operand> = Vec::new();
    let mut current_font: Option<&PdfFont> = None;
    let mut font_size = 0.0f64;
    let mut rise = 0.0f64;
    let mut leading = 0.0f64;
    // Text position: line start + current point (points, y up).
    let (mut line_x, mut line_y) = (0.0f64, 0.0f64);
    let (mut pos_x, mut pos_y) = (0.0f64, 0.0f64);
    let mut tm_scale_y = 1.0f64;
    // Current transformation matrix (a b c d e f) + q/Q stack.
    // Generators (LaTeX/dvipdfmx) position text and fraction bars
    // in cm-translated frames; without the CTM their coordinates
    // are in different spaces and bars never match numerators.
    let mut ctm: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let mut ctm_stack: Vec<[f64; 6]> = Vec::new();
    let xform = |ctm: [f64; 6], x: f64, y: f64| -> (f64, f64) {
        (ctm[0] * x + ctm[2] * y + ctm[4], ctm[1] * x + ctm[3] * y + ctm[5])
    };
    // Path state for bar capture.
    let mut path_point: Option<(f64, f64)> = None;
    let mut pending_bars: Vec<HorizontalBar> = Vec::new();
    let mut events: Vec<LayoutEvent> = Vec::new();
    let mut bars: Vec<HorizontalBar> = Vec::new();
    let mut i = 0usize;
    let n = stream.len();

    let num = |operands: &[Operand], idx: usize| -> f64 {
        match operands.get(idx) {
            Some(Operand::Num(v)) => *v,
            _ => 0.0,
        }
    };

    while i < n {
        let c = stream[i];
        match c {
            b'%' => {
                while i < n && stream[i] != b'\n' {
                    i += 1;
                }
            }
            b'(' => {
                let (bytes, next) = pdf_literal_bytes(stream, i);
                operands.push(Operand::Str(bytes));
                i = next;
            }
            b'<' if stream.get(i + 1) == Some(&b'<') => {
                // inline dict (marked content): skip to >>
                let mut depth = 1usize;
                i += 2;
                while i + 1 < n && depth > 0 {
                    if &stream[i..i + 2] == b"<<" {
                        depth += 1;
                        i += 2;
                    } else if &stream[i..i + 2] == b">>" {
                        depth -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                operands.clear();
            }
            b'<' => {
                let mut j = i + 1;
                let mut hex = String::new();
                while j < n && stream[j] != b'>' {
                    if stream[j].is_ascii_hexdigit() {
                        hex.push(stream[j] as char);
                    }
                    j += 1;
                }
                if hex.len() % 2 == 1 {
                    hex.push('0');
                }
                let bytes: Vec<u8> = (0..hex.len()).step_by(2)
                    .filter_map(|k| u8::from_str_radix(&hex[k..k + 2], 16).ok())
                    .collect();
                operands.push(Operand::Str(bytes));
                i = (j + 1).min(n);
            }
            b'[' => {
                // array operand: strings and numbers (TJ)
                let mut items = Vec::new();
                i += 1;
                while i < n && stream[i] != b']' {
                    match stream[i] {
                        b'(' => {
                            let (bytes, next) = pdf_literal_bytes(stream, i);
                            items.push(Operand::Str(bytes));
                            i = next;
                        }
                        b'<' if stream.get(i + 1) != Some(&b'<') => {
                            let mut j = i + 1;
                            let mut hex = String::new();
                            while j < n && stream[j] != b'>' {
                                if stream[j].is_ascii_hexdigit() {
                                    hex.push(stream[j] as char);
                                }
                                j += 1;
                            }
                            if hex.len() % 2 == 1 {
                                hex.push('0');
                            }
                            let bytes: Vec<u8> = (0..hex.len()).step_by(2)
                                .filter_map(|k| u8::from_str_radix(&hex[k..k + 2], 16).ok())
                                .collect();
                            items.push(Operand::Str(bytes));
                            i = (j + 1).min(n);
                        }
                        b'/' => {
                            let start = i + 1;
                            let mut j = start;
                            while j < n && !stream[j].is_ascii_whitespace()
                                && !matches!(stream[j], b'/' | b'[' | b']' | b'(' | b')' | b'<' | b'>')
                            {
                                j += 1;
                            }
                            items.push(Operand::Name(
                                String::from_utf8_lossy(&stream[start..j]).to_string()));
                            i = j;
                        }
                        c if c.is_ascii_whitespace() => i += 1,
                        _ => {
                            let start = i;
                            while i < n && !stream[i].is_ascii_whitespace()
                                && !matches!(stream[i], b']' | b'(' | b'<')
                            {
                                i += 1;
                            }
                            if let Ok(v) = String::from_utf8_lossy(&stream[start..i])
                                .parse::<f64>()
                            {
                                items.push(Operand::Num(v));
                            }
                        }
                    }
                }
                i = (i + 1).min(n);
                operands.push(Operand::Array(items));
            }
            b'/' => {
                let start = i + 1;
                let mut j = start;
                while j < n && !stream[j].is_ascii_whitespace()
                    && !matches!(stream[j], b'/' | b'[' | b']' | b'(' | b')' | b'<' | b'>')
                {
                    j += 1;
                }
                operands.push(Operand::Name(
                    String::from_utf8_lossy(&stream[start..j]).to_string()));
                i = j;
            }
            c if c.is_ascii_whitespace() => i += 1,
            _ => {
                let start = i;
                while i < n && !stream[i].is_ascii_whitespace()
                    && !matches!(stream[i], b'/' | b'[' | b']' | b'(' | b')' | b'<' | b'>' | b'%')
                {
                    i += 1;
                }
                if start == i {
                    i += 1;
                    continue;
                }
                let word = String::from_utf8_lossy(&stream[start..i]).to_string();
                if let Ok(v) = word.parse::<f64>() {
                    operands.push(Operand::Num(v));
                    continue;
                }
                // operator: consume operands
                match word.as_str() {
                    "q" => ctm_stack.push(ctm),
                    "Q" => {
                        if let Some(prev) = ctm_stack.pop() {
                            ctm = prev;
                        }
                    }
                    "cm" => {
                        let m = [
                            num(&operands, 0), num(&operands, 1),
                            num(&operands, 2), num(&operands, 3),
                            num(&operands, 4), num(&operands, 5),
                        ];
                        // new CTM = m x old CTM (m applies first)
                        ctm = [
                            m[0] * ctm[0] + m[1] * ctm[2],
                            m[0] * ctm[1] + m[1] * ctm[3],
                            m[2] * ctm[0] + m[3] * ctm[2],
                            m[2] * ctm[1] + m[3] * ctm[3],
                            m[4] * ctm[0] + m[5] * ctm[2] + ctm[4],
                            m[4] * ctm[1] + m[5] * ctm[3] + ctm[5],
                        ];
                    }
                    "Tf" => {
                        if let Some(Operand::Name(name)) = operands.first() {
                            current_font = resources.get(name)
                                .and_then(|num| fonts.get(num));
                        }
                        let sz = num(&operands, 1);
                        if sz > 0.0 {
                            font_size = sz;
                        }
                    }
                    "Ts" => rise = num(&operands, 0),
                    "TL" => leading = num(&operands, 0),
                    "BT" => {
                        line_x = 0.0;
                        line_y = 0.0;
                        pos_x = 0.0;
                        pos_y = 0.0;
                        tm_scale_y = 1.0;
                        rise = 0.0;
                    }
                    "ET" => events.push(LayoutEvent::SoftBreak),
                    "T*" => {
                        line_y -= leading;
                        pos_x = line_x;
                        pos_y = line_y;
                        events.push(LayoutEvent::SoftBreak);
                    }
                    "Td" | "TD" => {
                        let (tx, ty) = (num(&operands, 0), num(&operands, 1));
                        if word == "TD" {
                            leading = -ty;
                        }
                        line_x += tx;
                        line_y += ty;
                        pos_x = line_x;
                        pos_y = line_y;
                    }
                    "Tm" => {
                        // a b c d e f: e/f translation, d vertical
                        // scale (some generators put the size here
                        // with Tf 1).
                        let d = num(&operands, 3);
                        if d.abs() > 0.01 {
                            tm_scale_y = d.abs();
                        }
                        line_x = num(&operands, 4);
                        line_y = num(&operands, 5);
                        pos_x = line_x;
                        pos_y = line_y;
                    }
                    "Tj" | "'" | "\"" => {
                        if word != "Tj" {
                            line_y -= leading;
                            pos_x = line_x;
                            pos_y = line_y;
                            events.push(LayoutEvent::SoftBreak);
                        }
                        if let Some(Operand::Str(bytes)) = operands.last() {
                            let bytes = bytes.clone();
                            let mut text = String::new();
                            decode_glyphs(&bytes, current_font, &mut text, stats);
                            let scale = (ctm[2] * ctm[2] + ctm[3] * ctm[3]).sqrt();
                            let size = effective_size(font_size, tm_scale_y)
                                * if scale > 0.01 { scale } else { 1.0 };
                            let (ux, uy) = xform(ctm, pos_x, pos_y + rise);
                            let run = PositionedRun { text, x: ux, y: uy, size };
                            pos_x += run.width() / if scale > 0.01 { scale } else { 1.0 };
                            events.push(LayoutEvent::Run(run));
                        }
                    }
                    "TJ" => {
                        if let Some(Operand::Array(items)) = operands.last() {
                            let items = items.clone();
                            let mut text = String::new();
                            for item in items {
                                match item {
                                    Operand::Str(bytes) => {
                                        decode_glyphs(&bytes, current_font,
                                                      &mut text, stats)
                                    }
                                    Operand::Num(v) if v < -180.0 => text.push(' '),
                                    _ => {}
                                }
                            }
                            let scale = (ctm[2] * ctm[2] + ctm[3] * ctm[3]).sqrt();
                            let size = effective_size(font_size, tm_scale_y)
                                * if scale > 0.01 { scale } else { 1.0 };
                            let (ux, uy) = xform(ctm, pos_x, pos_y + rise);
                            let run = PositionedRun { text, x: ux, y: uy, size };
                            pos_x += run.width() / if scale > 0.01 { scale } else { 1.0 };
                            events.push(LayoutEvent::Run(run));
                        }
                    }
                    // --- path painting: fraction bars / overlines ---
                    "m" => {
                        path_point = Some(xform(ctm, num(&operands, 0), num(&operands, 1)));
                    }
                    "l" => {
                        let (x, y) = xform(ctm, num(&operands, 0), num(&operands, 1));
                        if let Some((px, py)) = path_point {
                            if (y - py).abs() < 0.6 && (x - px).abs() >= 3.0 {
                                pending_bars.push(HorizontalBar {
                                    x1: px.min(x), x2: px.max(x), y,
                                });
                            }
                        }
                        path_point = Some((x, y));
                    }
                    "re" => {
                        let (x, y, w, h) = (
                            num(&operands, 0), num(&operands, 1),
                            num(&operands, 2), num(&operands, 3),
                        );
                        if h.abs() <= 2.0 && w.abs() >= 3.0 {
                            let (ax, ay) = xform(ctm, x, y + h / 2.0);
                            let (bx, _) = xform(ctm, x + w, y + h / 2.0);
                            pending_bars.push(HorizontalBar {
                                x1: ax.min(bx), x2: ax.max(bx), y: ay,
                            });
                        }
                        path_point = None;
                    }
                    "S" | "s" | "f" | "f*" | "B" | "B*" | "b" | "b*" => {
                        bars.append(&mut pending_bars);
                        path_point = None;
                    }
                    "n" => {
                        pending_bars.clear();
                        path_point = None;
                    }
                    _ => {}
                }
                operands.clear();
            }
        }
    }
    // Bars painted with an operator we did not list still count if
    // they were constructed; clipping paths (W n) were cleared above.
    bars.append(&mut pending_bars);
    let layout = layout_events_to_text(&events, &bars);
    stats.math_reliable += layout.math_reliable;
    stats.math_uncertain += layout.math_uncertain;
    out.push_str(&layout.text);
    if !out.ends_with('\n') {
        out.push('\n');
    }
}

fn effective_size(font_size: f64, tm_scale_y: f64) -> f64 {
    // Generators either set a real Tf size with Tm scale 1, or Tf 1
    // with the size in Tm's d component. Multiplying is correct for
    // the second and harmless for the first; a large Tf size with a
    // large Tm scale would double-count, so only apply the scale
    // when the Tf size is nominal.
    if font_size > 0.0 && font_size <= 2.0 && tm_scale_y > 2.0 {
        font_size * tm_scale_y
    } else if font_size > 0.0 {
        font_size
    } else {
        tm_scale_y.max(10.0)
    }
}

fn decode_glyphs(bytes: &[u8], font: Option<&PdfFont>,
                 out: &mut String, stats: &mut PdfExtraction) {
    let Some(font) = font else {
        // no font known: keep printable ASCII only, count the rest
        for &b in bytes {
            stats.glyphs += 1;
            if (0x20..0x7f).contains(&b) || b == b'\n' || b == b'\t' {
                out.push(b as char);
            } else {
                stats.unmapped_glyphs += 1;
            }
        }
        return;
    };
    if !font.to_unicode.is_empty() {
        let step = font.code_len.max(1);
        let mut i = 0usize;
        while i < bytes.len() {
            let take = step.min(bytes.len() - i);
            let mut code: u32 = 0;
            for &b in &bytes[i..i + take] {
                code = (code << 8) | b as u32;
            }
            stats.glyphs += 1;
            match font.to_unicode.get(&code) {
                Some(s) => out.push_str(s),
                None if take == 1 && (0x20..0x7f).contains(&(code as u8)) => {
                    out.push(code as u8 as char)
                }
                None => stats.unmapped_glyphs += 1,
            }
            i += take;
        }
        return;
    }
    // no ToUnicode: Differences glyph names, then Symbol / WinAnsi
    for &b in bytes {
        stats.glyphs += 1;
        if let Some(name) = font.differences.get(&(b as u32)) {
            match glyph_name_to_unicode(name) {
                Some(s) => out.push_str(&s),
                None => stats.unmapped_glyphs += 1,
            }
        } else if font.is_symbol {
            match symbol_encoding_char(b) {
                Some(c) => out.push(c),
                None => stats.unmapped_glyphs += 1,
            }
        } else if (0x20..0x7f).contains(&b) || b == b'\n' || b == b'\t' {
            out.push(b as char);
        } else if let Some(c) = winansi_char(b) {
            out.push(c);
        } else {
            stats.unmapped_glyphs += 1;
        }
    }
    let _ = &font.base_font;
}

/// Literal string starting at `(`: raw bytes with escapes resolved
/// (octal, \n, \(, line continuation). Returns bytes + next index.
fn pdf_literal_bytes(data: &[u8], start: usize) -> (Vec<u8>, usize) {
    let mut out = Vec::new();
    let mut i = start + 1;
    let mut depth = 1usize;
    while i < data.len() {
        match data[i] {
            b'\\' if i + 1 < data.len() => {
                match data[i + 1] {
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    b'b' => out.push(8),
                    b'f' => out.push(12),
                    b'(' => out.push(b'('),
                    b')' => out.push(b')'),
                    b'\\' => out.push(b'\\'),
                    b'\n' => {}
                    b'\r' => {
                        if data.get(i + 2) == Some(&b'\n') {
                            i += 1;
                        }
                    }
                    c if c.is_ascii_digit() => {
                        let mut val: u32 = 0;
                        let mut n = 0;
                        while n < 3 && i + 1 + n < data.len()
                            && data[i + 1 + n].is_ascii_digit()
                        {
                            val = val * 8 + (data[i + 1 + n] - b'0') as u32;
                            n += 1;
                        }
                        out.push((val & 0xff) as u8);
                        i += n - 1; // + common i += 2 below = backslash + digits
                    }
                    c => out.push(c),
                }
                i += 2;
            }
            b'(' => {
                depth += 1;
                out.push(b'(');
                i += 1;
            }
            b')' => {
                depth -= 1;
                i += 1;
                if depth == 0 {
                    break;
                }
                out.push(b')');
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    (out, i)
}

fn winansi_char(b: u8) -> Option<char> {
    Some(match b {
        0x80 => '€', 0x82 => '‚', 0x83 => 'ƒ', 0x84 => '„', 0x85 => '…',
        0x86 => '†', 0x87 => '‡', 0x88 => 'ˆ', 0x89 => '‰', 0x8a => 'Š',
        0x8b => '‹', 0x8c => 'Œ', 0x8e => 'Ž', 0x91 => '\u{2018}',
        0x92 => '\u{2019}', 0x93 => '\u{201c}', 0x94 => '\u{201d}',
        0x95 => '•', 0x96 => '–', 0x97 => '—', 0x98 => '˜', 0x99 => '™',
        0x9a => 'š', 0x9b => '›', 0x9c => 'œ', 0x9e => 'ž', 0x9f => 'Ÿ',
        0xa0 => ' ', 0xa1..=0xff => b as char,
        _ => return None,
    })
}

/// Adobe Symbol encoding (also a decent approximation for CMSY/MSAM
/// when no ToUnicode exists): Greek letters on Latin keys + math.
fn symbol_encoding_char(b: u8) -> Option<char> {
    Some(match b {
        b'a' => 'α', b'b' => 'β', b'c' => 'χ', b'd' => 'δ', b'e' => 'ε',
        b'f' => 'φ', b'g' => 'γ', b'h' => 'η', b'i' => 'ι', b'j' => 'ϕ',
        b'k' => 'κ', b'l' => 'λ', b'm' => 'μ', b'n' => 'ν', b'o' => 'ο',
        b'p' => 'π', b'q' => 'θ', b'r' => 'ρ', b's' => 'σ', b't' => 'τ',
        b'u' => 'υ', b'v' => 'ϖ', b'w' => 'ω', b'x' => 'ξ', b'y' => 'ψ',
        b'z' => 'ζ',
        b'A' => 'Α', b'B' => 'Β', b'C' => 'Χ', b'D' => 'Δ', b'E' => 'Ε',
        b'F' => 'Φ', b'G' => 'Γ', b'H' => 'Η', b'I' => 'Ι', b'K' => 'Κ',
        b'L' => 'Λ', b'M' => 'Μ', b'N' => 'Ν', b'O' => 'Ο', b'P' => 'Π',
        b'Q' => 'Θ', b'R' => 'Ρ', b'S' => 'Σ', b'T' => 'Τ', b'U' => 'Υ',
        b'W' => 'Ω', b'X' => 'Ξ', b'Y' => 'Ψ', b'Z' => 'Ζ',
        0x22 => '∀', 0x24 => '∃', 0x27 => '∋', 0x2a => '∗', 0x2d => '−',
        0x40 => '≅', 0x5c => '∴', 0x5e => '⊥', 0x60 => '‾',
        0xa0 => '€', 0xa1 => 'ϒ', 0xa2 => '′', 0xa3 => '≤', 0xa4 => '⁄',
        0xa5 => '∞', 0xa6 => 'ƒ', 0xa7 => '♣', 0xa8 => '♦', 0xa9 => '♥',
        0xaa => '♠', 0xab => '↔', 0xac => '←', 0xad => '↑', 0xae => '→',
        0xaf => '↓', 0xb0 => '°', 0xb1 => '±', 0xb2 => '″', 0xb3 => '≥',
        0xb4 => '×', 0xb5 => '∝', 0xb6 => '∂', 0xb7 => '•', 0xb8 => '÷',
        0xb9 => '≠', 0xba => '≡', 0xbb => '≈', 0xbc => '…', 0xbd => '⏐',
        0xbe => '⎯', 0xbf => '↵', 0xc0 => 'ℵ', 0xc1 => 'ℑ', 0xc2 => 'ℜ',
        0xc3 => '℘', 0xc4 => '⊗', 0xc5 => '⊕', 0xc6 => '∅', 0xc7 => '∩',
        0xc8 => '∪', 0xc9 => '⊃', 0xca => '⊇', 0xcb => '⊄', 0xcc => '⊂',
        0xcd => '⊆', 0xce => '∈', 0xcf => '∉', 0xd0 => '∠', 0xd1 => '∇',
        0xd2 => '®', 0xd3 => '©', 0xd4 => '™', 0xd5 => '∏', 0xd6 => '√',
        0xd7 => '⋅', 0xd8 => '¬', 0xd9 => '∧', 0xda => '∨', 0xdb => '⇔',
        0xdc => '⇐', 0xdd => '⇑', 0xde => '⇒', 0xdf => '⇓', 0xe0 => '◊',
        0xe1 => '〈', 0xe2 => '®', 0xe3 => '©', 0xe4 => '™',
        0xe5 => '∑', 0xe6 => '⎛', 0xe7 => '⎜', 0xe8 => '⎝', 0xe9 => '⎡',
        0xea => '⎢', 0xeb => '⎣', 0xec => '⎧', 0xed => '⎨', 0xee => '⎩',
        0xf1 => '〉', 0xf2 => '∫', 0xf3 => '⌠', 0xf4 => '⎮', 0xf5 => '⌡',
        0xf6 => '⎞', 0xf7 => '⎟', 0xf8 => '⎠', 0xf9 => '⎤', 0xfa => '⎥',
        0xfb => '⎦', 0xfc => '⎫', 0xfd => '⎬', 0xfe => '⎭',
        0x20..=0x7e => b as char,
        _ => return None,
    })
}

/// Adobe glyph names (incl. TeX/CM variants) -> Unicode.
fn glyph_name_to_unicode(name: &str) -> Option<String> {
    let name = name.split('.').next().unwrap_or(name);
    // uniXXXX / uXXXXX forms
    if let Some(hex) = name.strip_prefix("uni") {
        if hex.len() == 4 {
            if let Some(c) = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32) {
                return Some(c.to_string());
            }
        }
    }
    if name.len() == 1 {
        return Some(name.to_string());
    }
    let s = match name {
        "alpha" => "α", "beta" => "β", "gamma" => "γ", "delta" => "δ",
        "epsilon" | "epsilon1" | "varepsilon" => "ε", "zeta" => "ζ",
        "eta" => "η", "theta" | "theta1" | "vartheta" => "θ",
        "iota" => "ι", "kappa" => "κ", "lambda" => "λ", "mu" => "μ",
        "nu" => "ν", "xi" => "ξ", "pi" | "pi1" | "varpi" => "π",
        "rho" | "rho1" | "varrho" => "ρ", "sigma" | "sigma1" | "varsigma" => "σ",
        "tau" => "τ", "upsilon" | "upsilon1" => "υ", "phi" | "phi1" | "varphi" => "φ",
        "chi" => "χ", "psi" => "ψ", "omega" | "omega1" => "ω",
        "Alpha" => "Α", "Beta" => "Β", "Gamma" => "Γ", "Delta" => "Δ",
        "Epsilon" => "Ε", "Zeta" => "Ζ", "Eta" => "Η", "Theta" => "Θ",
        "Iota" => "Ι", "Kappa" => "Κ", "Lambda" => "Λ", "Mu" => "Μ",
        "Nu" => "Ν", "Xi" => "Ξ", "Pi" => "Π", "Rho" => "Ρ",
        "Sigma" => "Σ", "Tau" => "Τ", "Upsilon" => "Υ", "Phi" => "Φ",
        "Chi" => "Χ", "Psi" => "Ψ", "Omega" => "Ω",
        "integral" => "∫", "integraltext" => "∫", "summation" => "∑",
        "product" => "∏", "coproduct" => "∐", "radical" => "√",
        "infinity" => "∞", "partialdiff" => "∂", "gradient" => "∇",
        "element" => "∈", "notelement" => "∉", "suchthat" => "∋",
        "arrowright" => "→", "arrowleft" => "←", "arrowboth" => "↔",
        "arrowup" => "↑", "arrowdown" => "↓", "arrowdblright" => "⇒",
        "arrowdblleft" => "⇐", "arrowdblboth" => "⇔",
        "lessequal" => "≤", "greaterequal" => "≥", "notequal" => "≠",
        "approxequal" => "≈", "equivalence" => "≡", "proportional" => "∝",
        "similar" => "∼", "congruent" => "≅", "lessmuch" => "≪",
        "greatermuch" => "≫", "minus" => "−", "plusminus" => "±",
        "multiply" => "×", "divide" => "÷", "periodcentered" => "·",
        "bullet" => "•", "asteriskmath" => "∗", "circleplus" => "⊕",
        "circletimes" => "⊗", "circledot" => "⊙", "union" => "∪",
        "intersection" => "∩", "propersubset" => "⊂", "propersuperset" => "⊃",
        "reflexsubset" => "⊆", "reflexsuperset" => "⊇",
        "notsubset" => "⊄", "emptyset" => "∅", "forall" => "∀",
        "exists" => "∃", "logicaland" => "∧", "logicalor" => "∨",
        "logicalnot" => "¬", "therefore" => "∴", "because" => "∵",
        "perpendicular" => "⊥", "angle" => "∠", "aleph" => "ℵ",
        "Ifraktur" => "ℑ", "Rfraktur" => "ℜ", "weierstrass" => "℘",
        "prime" => "′", "second" => "″", "degree" => "°",
        "angleleft" => "⟨", "angleright" => "⟩",
        "braceleft" => "{", "braceright" => "}", "bracketleft" => "[",
        "bracketright" => "]", "parenleft" => "(", "parenright" => ")",
        "bar" => "|", "bardbl" => "‖", "slash" => "/", "backslash" => "\\",
        "hyphen" => "-", "endash" => "–", "emdash" => "—",
        "space" => " ", "zero" => "0", "one" => "1", "two" => "2",
        "three" => "3", "four" => "4", "five" => "5", "six" => "6",
        "seven" => "7", "eight" => "8", "nine" => "9",
        "plus" => "+", "equal" => "=", "less" => "<", "greater" => ">",
        "comma" => ",", "period" => ".", "colon" => ":", "semicolon" => ";",
        "question" => "?", "exclam" => "!", "quoteleft" => "‘",
        "quoteright" => "’", "quotedblleft" => "“", "quotedblright" => "”",
        "fi" => "fi", "fl" => "fl", "ffi" => "ffi", "ffl" => "ffl", "ff" => "ff",
        "dotlessi" => "ı", "dotlessj" => "ȷ",
        _ => return None,
    };
    Some(s.to_string())
}


fn ocr_scanned_pdf(bytes: &[u8]) -> Option<String> {
    use std::io::Write;
    // pdftoppm reads the PDF from stdin and writes PNG pages to stdout
    // only for a single page; use a temp dir for multi-page safety,
    // capped at 20 pages so a huge scan cannot hang indexing.
    static OCR_COUNTER: std::sync::atomic::AtomicUsize =
        std::sync::atomic::AtomicUsize::new(0);
    let n = OCR_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir()
        .join(format!("foldmark-ocr-{}-{n}", std::process::id()));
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


pub fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() { return None; }
    let first = needle[0];
    let mut i = 0usize;
    while i + needle.len() <= hay.len() {
        match hay[i..].iter().position(|&b| b == first) {
            Some(rel) => {
                i += rel;
                if i + needle.len() > hay.len() {
                    return None;
                }
                if &hay[i..i + needle.len()] == needle {
                    return Some(i);
                }
                i += 1;
            }
            None => return None,
        }
    }
    None
}

// ---------- ZIP-based formats (Office, OpenDocument, EPUB) ----------

/// List (name, method, data start, compressed size, declared
/// uncompressed size) by scanning local file headers. Declared size
/// is 0 when the header defers to a data descriptor/central dir;
/// when present it lets zip_read refuse a bomb WITHOUT inflating.
pub fn zip_entries(bytes: &[u8]) -> Vec<(String, u16, usize, usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 30 <= bytes.len() {
        if &bytes[i..i + 4] != b"PK\x03\x04" {
            i += 1;
            continue;
        }
        let method = u16::from_le_bytes([bytes[i + 8], bytes[i + 9]]);
        let comp_size = u32::from_le_bytes([bytes[i + 18], bytes[i + 19], bytes[i + 20], bytes[i + 21]]) as usize;
        let uncomp_size = u32::from_le_bytes([bytes[i + 22], bytes[i + 23], bytes[i + 24], bytes[i + 25]]) as usize;
        let name_len = u16::from_le_bytes([bytes[i + 26], bytes[i + 27]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[i + 28], bytes[i + 29]]) as usize;
        let name_start = i + 30;
        if name_start.checked_add(name_len).map(|e| e > bytes.len()).unwrap_or(true) { break; }
        let name = String::from_utf8_lossy(&bytes[name_start..name_start + name_len]).to_string();
        let Some(data_start) = name_start.checked_add(name_len + extra_len) else { break };
        if out.len() > 20_000 { break; }
        if comp_size > 0
            && data_start.checked_add(comp_size).map(|e| e <= bytes.len()).unwrap_or(false) {
            out.push((name, method, data_start, comp_size, uncomp_size));
            i = data_start + comp_size;
        } else {
            // sizes in data descriptor / central directory: search next header
            // and treat the span before it (minus descriptor) as data. Only
            // record it if we can still inflate it later via central dir.
            match find_bytes(&bytes[data_start..], b"PK\x03\x04") {
                Some(rel) => {
                    let span = rel.saturating_sub(16);
                    if span > 0 { out.push((name, method, data_start, span, uncomp_size)); }
                    i = data_start + rel;
                }
                None => break,
            }
        }
    }
    out
}

/// Per-entry decompressed ceiling (zip-bomb guard).
const MAX_ZIP_ENTRY_BYTES: usize = 32 * 1024 * 1024;
/// Aggregate decompressed ceiling across ALL entries/streams of one
/// document. Per-entry caps alone are not a bound: 100 entries x
/// 32 MiB retained is a RAM-exhaustion attack on an 8 GB machine.
/// 32 MiB of extracted XML/text is already >8M tokens of AI context
/// and extraction copies it several times (XML -> text -> masked ->
/// JSON), so anything larger is refused loudly, never truncated
/// silently and never emitted as a 50 MB "successful" convert.
const MAX_AGGREGATE_DECOMPRESSED_BYTES: usize = 32 * 1024 * 1024;

/// Shared decompression budget for one document extraction.
/// `exceeded` records WHY an entry was refused for size, so callers
/// can fail with an explicit decompression-limit error instead of
/// the misleading "no extractable text" / silent partial output.
struct DecompressBudget { remaining: usize, exceeded: Option<String> }
impl DecompressBudget {
    fn new() -> Self {
        DecompressBudget { remaining: MAX_AGGREGATE_DECOMPRESSED_BYTES, exceeded: None }
    }
    #[cfg(test)]
    fn with_cap(cap: usize) -> Self {
        DecompressBudget { remaining: cap, exceeded: None }
    }
    fn cap(&self) -> usize { MAX_ZIP_ENTRY_BYTES.min(self.remaining) }
    fn charge(&mut self, n: usize) -> bool {
        if n > self.remaining {
            self.exceeded = Some(format!(
                "aggregate decompressed size exceeds the {} MiB cap",
                MAX_AGGREGATE_DECOMPRESSED_BYTES / (1024 * 1024)));
            return false;
        }
        self.remaining -= n;
        true
    }
    fn limit_error(&self, what: &str) -> Option<String> {
        self.exceeded.as_ref().map(|why| format!(
            "{what}: decompression limit exceeded ({why}); refusing \
             possible zip-bomb instead of truncating silently"))
    }
}

pub fn zip_entry(bytes: &[u8], wanted: &str) -> Option<Vec<u8>> {
    zip_entry_budgeted(bytes, wanted, &mut DecompressBudget::new())
}

fn zip_entry_budgeted(bytes: &[u8], wanted: &str,
                      budget: &mut DecompressBudget) -> Option<Vec<u8>> {
    for (name, method, start, size, uncomp) in zip_entries(bytes) {
        if name == wanted {
            return zip_read(bytes, method, start, size, uncomp, budget);
        }
    }
    // central-directory fallback for entries local scan missed
    zip_entry_central(bytes, wanted, budget)
}

fn zip_read(bytes: &[u8], method: u16, start: usize, size: usize,
            declared_uncomp: usize,
            budget: &mut DecompressBudget) -> Option<Vec<u8>> {
    let end = start.checked_add(size)?;
    let raw = bytes.get(start..end)?;
    let cap = budget.cap();
    // Declared-size precheck: refuse before spending CPU/RAM
    // inflating a bomb up to the cap. A lying header still hits
    // inflate_capped + charge() below, so this is speed, not trust.
    if declared_uncomp > cap {
        budget.exceeded = Some(format!(
            "entry declares {declared_uncomp} decompressed bytes, beyond              the remaining decompression budget of {cap} bytes"));
        return None;
    }
    if cap == 0 {
        budget.exceeded = Some(format!(
            "aggregate decompressed size exceeds the {} MiB cap",
            MAX_AGGREGATE_DECOMPRESSED_BYTES / (1024 * 1024)));
        return None;
    }
    let out = match method {
        0 if size <= cap => raw.to_vec(),
        0 => {
            budget.exceeded = Some(format!(
                "stored entry of {size} bytes exceeds the remaining \
                 decompression budget of {cap} bytes"));
            return None;
        }
        8 => match inflate_capped(raw, cap) {
            Ok(out) => out,
            Err(e) => {
                if e.contains("output too large") {
                    budget.exceeded = Some(format!(
                        "entry decompresses beyond the remaining \
                         decompression budget of {cap} bytes"));
                }
                return None;
            }
        },
        _ => return None,
    };
    if !budget.charge(out.len()) { return None; }
    Some(out)
}

fn zip_entry_central(bytes: &[u8], wanted: &str, budget: &mut DecompressBudget) -> Option<Vec<u8>> {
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
        let uncomp_size = u32::from_le_bytes([bytes[i + 24], bytes[i + 25], bytes[i + 26], bytes[i + 27]]) as usize;
        let name_len = u16::from_le_bytes([bytes[i + 28], bytes[i + 29]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[i + 30], bytes[i + 31]]) as usize;
        let comment_len = u16::from_le_bytes([bytes[i + 32], bytes[i + 33]]) as usize;
        let local_off = u32::from_le_bytes([bytes[i + 42], bytes[i + 43], bytes[i + 44], bytes[i + 45]]) as usize;
        if i.checked_add(46 + name_len).map(|e| e > bytes.len()).unwrap_or(true) { break; }
        let name = String::from_utf8_lossy(&bytes[i + 46..i + 46 + name_len]).to_string();
        if name == wanted
            && local_off.checked_add(30).map(|e| e <= bytes.len()).unwrap_or(false)
        {
            let ln = u16::from_le_bytes([bytes[local_off + 26], bytes[local_off + 27]]) as usize;
            let le = u16::from_le_bytes([bytes[local_off + 28], bytes[local_off + 29]]) as usize;
            let start = local_off.checked_add(30 + ln + le)?;
            return zip_read(bytes, method, start, comp_size, uncomp_size, budget);
        }
        i = i.checked_add(46 + name_len + extra_len + comment_len)?;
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

/// Natural (numeric-aware) ordering: slide2 < slide10, sheet2 <
/// sheet10, chapter2 < chapter10. Plain lexical sort put slide10
/// before slide2. Digit runs compare by value (leading zeros
/// ignored, then by run length); everything else bytewise.
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0usize, 0usize);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let (mut i2, mut j2) = (i, j);
            while i2 < a.len() && a[i2].is_ascii_digit() { i2 += 1; }
            while j2 < b.len() && b[j2].is_ascii_digit() { j2 += 1; }
            let da = &a[i..i2];
            let db = &b[j..j2];
            let ta = &da[da.iter().position(|c| *c != b'0').unwrap_or(da.len())..];
            let tb = &db[db.iter().position(|c| *c != b'0').unwrap_or(db.len())..];
            // more significant digits = larger number; equal length
            // compares lexicographically = numerically
            match ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb)) {
                Ordering::Equal => {}
                ord => return ord,
            }
            i = i2;
            j = j2;
        } else {
            match a[i].cmp(&b[j]) {
                Ordering::Equal => { i += 1; j += 1; }
                ord => return ord,
            }
        }
    }
    (a.len() - i).cmp(&(b.len() - j)).then_with(|| a.cmp(b))
}

fn extract_office(bytes: &[u8], candidates: &[&str]) -> Result<String, String> {
    let mut budget = DecompressBudget::new();
    for cand in candidates {
        if let Some(data) = zip_entry_budgeted(bytes, cand, &mut budget) {
            let text = xml_text(&lossy(&data));
            if text.trim().len() >= 20 { return Ok(text); }
        }
        if let Some(e) = budget.limit_error("document") { return Err(e); }
    }
    Err("document: no extractable text".into())
}

fn extract_slides(bytes: &[u8]) -> Result<String, String> {
    let mut names: Vec<String> = zip_entries(bytes).into_iter()
        .map(|(n, _, _, _, _)| n)
        .filter(|n| (n.starts_with("ppt/slides/slide") && n.ends_with(".xml")) || n == "content.xml")
        .collect();
    names.sort_by(|a, b| natural_cmp(a, b));
    names.dedup();
    let mut out = String::new();
    let mut budget = DecompressBudget::new();
    for (idx, name) in names.iter().enumerate() {
        if let Some(data) = zip_entry_budgeted(bytes, name, &mut budget) {
            let text = xml_text(&lossy(&data));
            if !text.trim().is_empty() {
                if out.len() + text.len() > MAX_AGGREGATE_DECOMPRESSED_BYTES {
                    return Err(format!(
                        "slides: extracted text exceeds the {} MiB aggregate cap; \
                         refusing possible zip-bomb instead of truncating silently",
                        MAX_AGGREGATE_DECOMPRESSED_BYTES / (1024 * 1024)));
                }
                // label with the slide's own number when the entry
                // name carries one (slide10.xml -> Slide 10), so a
                // missing slide never renumbers the rest
                let num: usize = name
                    .trim_end_matches(".xml")
                    .chars().rev().take_while(|c| c.is_ascii_digit())
                    .collect::<String>().chars().rev().collect::<String>()
                    .parse().unwrap_or(idx + 1);
                out.push_str(&format!("\n## Slide {}\n", num));
                out.push_str(text.trim());
                out.push('\n');
            }
        }
        if let Some(e) = budget.limit_error("slides") { return Err(e); }
    }
    if out.trim().len() < 20 { return Err("slides: no extractable text".into()); }
    Ok(out)
}

fn extract_spreadsheet(bytes: &[u8]) -> Result<String, String> {
    let mut budget = DecompressBudget::new();
    // xlsx: shared strings + sheet cells; ods: content.xml tables
    if let Some(content) = zip_entry_budgeted(bytes, "content.xml", &mut budget) {
        let text = xml_text(&lossy(&content));
        if text.trim().len() >= 20 { return Ok(text); }
    }
    if let Some(e) = budget.limit_error("spreadsheet") { return Err(e); }
    let shared: Vec<String> = zip_entry_budgeted(bytes, "xl/sharedStrings.xml", &mut budget)
        .map(|d| {
            let xml = lossy(&d);
            // each <si> is one string, possibly several <t> runs
            xml.split("<si>").skip(1).map(|part| {
                let end = part.find("</si>").unwrap_or(part.len());
                xml_text(&part[..end]).replace('\n', " ").trim().to_string()
            }).collect()
        }).unwrap_or_default();
    if let Some(e) = budget.limit_error("spreadsheet") { return Err(e); }

    let mut sheet_names: Vec<String> = zip_entries(bytes).into_iter()
        .map(|(n, _, _, _, _)| n)
        .filter(|n| n.starts_with("xl/worksheets/sheet") && n.ends_with(".xml"))
        .collect();
    sheet_names.sort_by(|a, b| natural_cmp(a, b));
    sheet_names.dedup();

    let mut out = String::new();
    for (idx, name) in sheet_names.iter().enumerate() {
        let Some(data) = zip_entry_budgeted(bytes, name, &mut budget) else {
            if let Some(e) = budget.limit_error("spreadsheet") { return Err(e); }
            continue;
        };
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
        .map(|(n, _, _, _, _)| n)
        .filter(|n| n.ends_with(".xhtml") || n.ends_with(".html") || n.ends_with(".htm"))
        .collect();
    names.sort_by(|a, b| natural_cmp(a, b));
    names.dedup();
    let mut out = String::new();
    let mut budget = DecompressBudget::new();
    for name in &names {
        if let Some(data) = zip_entry_budgeted(bytes, name, &mut budget) {
            let text = strip_html(&lossy(&data));
            // check BEFORE adding: no full-entry overshoot, and
            // refuse loudly instead of silently dropping chapters
            if out.len() + text.len() > MAX_AGGREGATE_DECOMPRESSED_BYTES {
                return Err(format!(
                    "ebook: extracted text exceeds the {} MiB aggregate cap; \
                     refusing possible zip-bomb instead of truncating silently",
                    MAX_AGGREGATE_DECOMPRESSED_BYTES / (1024 * 1024)));
            }
            out.push_str(&text);
            out.push('\n');
        }
        if let Some(e) = budget.limit_error("ebook") { return Err(e); }
    }
    if out.trim().len() < 20 { return Err("ebook: no extractable text".into()); }
    Ok(out)
}

// ---------- images ----------

fn ocr_enabled() -> bool {
    !matches!(std::env::var("FOLDMARK_OCR").as_deref(), Ok("0"))
}

/// Why OCR produced no text. `Missing` (tesseract absent — the
/// Latitude FAIL: images silently indexed as placeholder text) must
/// never be conflated with `NoText` (ran, found nothing).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OcrOutcome {
    Text(String),
    Missing,
    NoText,
    Disabled,
}

/// Tesseract discovery, in order: $FOLDMARK_TESSERACT, hash-verified
/// bundled pack beside the executable (`ocr/tesseract[.exe]` +
/// `ocr/tessdata/{eng,urd}.traineddata` + `ocr/ocr-pack.json` pinning
/// the binary SHA-256 — see documentation/ocr-pack.md), then PATH.
/// A bundled binary whose hash does not match its manifest is
/// refused, never executed.
fn tesseract_program() -> (std::path::PathBuf, Option<std::path::PathBuf>) {
    // Cached: hashing the bundled binary per image is waste on
    // low-end hardware. Env override is read before caching so
    // tests/operators can point elsewhere per process.
    if std::env::var_os("FOLDMARK_TESSERACT").is_none() {
        static CACHED: std::sync::OnceLock<
            (std::path::PathBuf, Option<std::path::PathBuf>)> =
            std::sync::OnceLock::new();
        return CACHED.get_or_init(tesseract_program_uncached).clone();
    }
    tesseract_program_uncached()
}

fn tesseract_program_uncached() -> (std::path::PathBuf, Option<std::path::PathBuf>) {
    if let Ok(p) = std::env::var("FOLDMARK_TESSERACT") {
        if !p.trim().is_empty() { return (p.into(), None); }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let ocr = dir.join("ocr");
            let bin = ocr.join(if cfg!(windows) { "tesseract.exe" } else { "tesseract" });
            let tessdata = ocr.join("tessdata");
            // eng+urd must both be present: an incomplete pack is
            // refused, never silently degraded to eng-only.
            if bin.is_file() && bundled_ocr_hash_ok(&ocr, &bin)
                && tessdata.join("eng.traineddata").is_file()
                && tessdata.join("urd.traineddata").is_file() {
                return (bin, Some(tessdata));
            }
        }
    }
    ("tesseract".into(), None)
}

fn bundled_ocr_hash_ok(ocr_dir: &std::path::Path, bin: &std::path::Path) -> bool {
    let Ok(manifest) = std::fs::read_to_string(ocr_dir.join("ocr-pack.json")) else {
        return false; // unpinned bundled binary: refuse
    };
    let Some(pinned) = manifest.split("\"sha256\"").nth(1)
        .and_then(|rest| rest.split('"').nth(1)) else { return false };
    if pinned.len() != 64 || !pinned.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    match std::fs::read(bin) {
        Ok(bytes) => crate::sha256::sha256_hex(&bytes).eq_ignore_ascii_case(pinned),
        Err(_) => false,
    }
}

/// "available" | "missing" | "disabled" — probed once, cached.
pub fn ocr_status() -> &'static str {
    static STATUS: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    if !ocr_enabled() { return "disabled"; }
    STATUS.get_or_init(|| {
        let (prog, _) = tesseract_program();
        match std::process::Command::new(&prog).arg("--version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null()).status() {
            Ok(st) if st.success() => "available",
            _ => "missing",
        }
    })
}

pub fn run_ocr_outcome(bytes: &[u8]) -> OcrOutcome {
    use std::io::Write;
    if !ocr_enabled() { return OcrOutcome::Disabled; }
    let (prog, tessdata) = tesseract_program();
    for lang in [Some("eng+urd"), Some("eng"), None] {
        let mut cmd = std::process::Command::new(&prog);
        cmd.arg("stdin").arg("stdout").arg("--psm").arg("6");
        if let Some(l) = lang { cmd.arg("-l").arg(l); }
        if let Some(td) = &tessdata { cmd.arg("--tessdata-dir").arg(td); }
        let Ok(mut child) = cmd
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
        else {
            return OcrOutcome::Missing;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(bytes);
        }
        if let Ok(output) = child.wait_with_output() {
            if output.status.success() {
                let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if text.len() >= 20 { return OcrOutcome::Text(text); }
            }
        }
    }
    OcrOutcome::NoText
}

fn run_ocr(bytes: &[u8]) -> Option<String> {
    match run_ocr_outcome(bytes) {
        OcrOutcome::Text(t) => Some(t),
        _ => None,
    }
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

/// Image extraction that refuses placeholder indexing: with no OCR
/// text and no embedded metadata there is nothing truthful to index,
/// so this errors loudly (`ocr_missing:` / `no_ocr_text:` /
/// `ocr_disabled:`) instead of returning vision-cost boilerplate
/// that search then treats as document content.
fn extract_image_result(path: &str, bytes: &[u8])
    -> Result<(String, Vec<String>), String>
{
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let meta = image_metadata_text(bytes);
    let has_meta = meta.trim().len() >= 20;
    let mut warnings = Vec::new();
    let ocr = run_ocr_outcome(bytes);
    if !has_meta {
        match &ocr {
            OcrOutcome::Text(_) => {}
            OcrOutcome::Missing => return Err(format!(
                "ocr_missing: {name}: tesseract not installed, image NOT indexed \
                 (no placeholder). Install tesseract with eng+urd data, or use \
                 the bundled OCR pack; Foldmark never uploads images.")),
            OcrOutcome::NoText => return Err(format!(
                "no_ocr_text: {name}: OCR ran but found no usable text and the \
                 image has no embedded metadata; NOT indexed.")),
            OcrOutcome::Disabled => return Err(format!(
                "ocr_disabled: {name}: OCR disabled via FOLDMARK_OCR=0 and no \
                 embedded metadata; NOT indexed.")),
        }
    } else if !matches!(ocr, OcrOutcome::Text(_)) {
        warnings.push(format!(
            "{name}: indexed from embedded metadata only — {}",
            match ocr {
                OcrOutcome::Missing => "ocr_missing: tesseract not installed, image text NOT read",
                OcrOutcome::NoText => "OCR found no usable text",
                OcrOutcome::Disabled => "OCR disabled via FOLDMARK_OCR=0",
                OcrOutcome::Text(_) => unreachable!(),
            }));
    }
    let mut lines = vec![format!("# {name}")];
    if has_meta {
        lines.push("Text embedded in image metadata:".into());
        lines.push(meta);
    }
    if let OcrOutcome::Text(text) = ocr {
        lines.push("Text found in image (local OCR, tesseract):".into());
        lines.push(text);
    }
    Ok((lines.join("\n"), warnings))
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

/// Structural block labels that start a new chunk in study/technical
/// documents: an example, definition, theorem, table or equation
/// must not be glued to the previous block or split across chunks,
/// because retrieval citing half a definition is worse than a
/// slightly uneven chunk size.
const STRUCTURAL_LABELS: &[&str] = &[
    "Example", "Definition", "Theorem", "Lemma", "Corollary",
    "Proposition", "Proof", "Exercise", "Solution", "Remark",
    "Table", "Figure", "Fig.", "Equation", "Algorithm", "Case",
];

/// If `line` opens a structural block, return its heading label
/// (e.g. "Example 3.2", "Definition 1", "Proof"). A number or a
/// colon/dot after the label is required, so ordinary prose
/// ("Example sentences are...", "Table tennis...") does not match.
fn structural_label(line: &str) -> Option<String> {
    let t = line.trim().trim_start_matches('#').trim();
    for label in STRUCTURAL_LABELS {
        let Some(rest) = t.strip_prefix(label) else { continue };
        // label must be a whole word (or "Fig.")
        if !rest.is_empty()
            && !rest.starts_with([' ', '\t', ':', '.', '(', '-'])
        {
            continue;
        }
        let rest = rest.trim_start();
        // optional number: 3, 3.2, 3.2.1 (trailing dot is punctuation)
        let num_len = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(rest.len());
        let num = rest[..num_len].trim_end_matches('.');
        let after = rest[num_len..].trim_start_matches(['.', ':', ')', '-']).trim_start();
        let has_num = !num.is_empty() && num.chars().any(|c| c.is_ascii_digit());
        let punctuated = rest.starts_with([':', '.', '(', '-'])
            || rest[num_len..].starts_with([':', '.', ')']);
        if !has_num && !punctuated {
            continue;
        }
        // A long lowercase continuation is a sentence, not a block
        // opener, unless it was numbered ("Example 3.2 shows...").
        if !has_num && !rest.starts_with(':')
            && after.chars().next().map(|c| c.is_lowercase()).unwrap_or(false)
            && *label != "Proof"
        {
            continue;
        }
        let mut heading = label.to_string();
        if has_num {
            heading.push(' ');
            heading.push_str(num);
        }
        // Short capitalised title after the label joins the heading.
        if !after.is_empty()
            && after.len() <= 60
            && after.split_whitespace().count() <= 7
            && !after.ends_with('.')
            && after.chars().next().map(|c| c.is_uppercase() || c == '(').unwrap_or(false)
        {
            heading.push_str(": ");
            heading.push_str(after.trim_end_matches([':', '.']));
        }
        return Some(heading);
    }
    None
}

fn is_table_row(line: &str) -> bool {
    let t = line.trim();
    if t.matches('|').count() >= 2 {
        return true;
    }
    if t.matches('\t').count() >= 2 {
        return true;
    }
    false
}

fn is_table_separator(line: &str) -> bool {
    let t = line.trim();
    t.contains('-')
        && t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

/// A display-equation line: `$$...$$`, `\[...\]`, a line ending in
/// an equation number `(3.2)` with math content, or a line that is
/// mostly math symbols/operators. Equation lines are never split
/// and never glued across a chunk boundary mid-equation.
fn is_equation_line(line: &str) -> bool {
    let t = line.trim();
    if t.len() < 3 {
        return false;
    }
    if t.starts_with("$$") || t.starts_with("\\[") || t.starts_with("\\begin{") {
        return true;
    }
    let math_chars = t.chars().filter(|c| {
        matches!(c, '=' | '<' | '>' | '+' | '*' | '/' | '^' | '_' | '\\'
            | '∫' | '∑' | '∏' | '√' | '∂' | '∇' | '≤' | '≥' | '≠'
            | '→' | '∞' | '±' | '×' | '÷' | '∈' | 'α' | 'β' | 'γ'
            | 'θ' | 'λ' | 'μ' | 'π' | 'σ' | 'φ' | 'ω' | '{' | '}')
    }).count();
    // trailing equation number "(3.2)"
    if t.ends_with(')') && math_chars >= 2 {
        if let Some(open) = t.rfind('(') {
            let inner = &t[open + 1..t.len() - 1];
            if !inner.is_empty()
                && inner.chars().all(|c| c.is_ascii_digit() || c == '.')
            {
                return true;
            }
        }
    }
    let non_space = t.chars().filter(|c| !c.is_whitespace()).count().max(1);
    math_chars >= 3 && math_chars * 2 >= non_space
}

/// Split an over-long line at a space near `max`, never inside
/// `$$...$$` or inside a `\frac{...}{...}`-style brace group when a
/// clean cut exists. Returns (head, tail).
fn split_long_line(line: &str, max: usize) -> (&str, &str) {
    let mut limit = max.min(line.len());
    while limit > 0 && !line.is_char_boundary(limit) {
        limit -= 1;
    }
    // Candidate cuts: spaces at brace depth 0 and outside $$...$$.
    let mut depth = 0i32;
    let mut in_display = false;
    let mut best: Option<usize> = None;
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < limit {
        match bytes[i] {
            b'\\' => i += 1, // skip escaped char below via +1 more
            b'{' => depth += 1,
            b'}' => depth = (depth - 1).max(0),
            b'$' if bytes.get(i + 1) == Some(&b'$') => {
                in_display = !in_display;
                i += 1;
            }
            b' ' if depth == 0 && !in_display && i > max / 3 => {
                best = Some(i);
            }
            _ => {}
        }
        i += 1;
    }
    if let Some(cut) = best {
        return (&line[..cut], line[cut..].trim_start());
    }
    // No clean space: hard cut at the limit (character boundary).
    (&line[..limit], &line[limit..])
}

/// Chunk text on structural boundaries first (headings, examples,
/// definitions, theorems, proofs, tables, display equations), then
/// size. Invariants:
/// - no non-empty text is dropped: a tiny block merges into the
///   previous chunk only when it has no structural heading of its
///   own; a tiny definition/example stays its own chunk;
/// - a table's rows stay together (split only between rows, with
///   the header row repeated when a markdown table must split);
/// - a display equation is never split, even if it alone exceeds
///   the size cap;
/// - over-long prose lines split at spaces outside math braces.
pub fn chunk_text(text: &str, kind: &str) -> Vec<RawChunk> {
    let mut chunks: Vec<RawChunk> = Vec::new();
    let mut heading = String::new();
    let mut buf = String::new();
    let mut buf_line = 1usize;
    let mut buf_structural = false;
    let mut in_table = false;
    let mut table_header: Option<String> = None;

    fn flush(buf: &mut String, chunks: &mut Vec<RawChunk>, heading: &str,
             line: usize, structural: bool) {
        let t = buf.trim().to_string();
        buf.clear();
        if t.is_empty() {
            return;
        }
        if t.len() >= MIN_CHUNK_CHARS || structural || chunks.is_empty() {
            chunks.push(RawChunk {
                heading: heading.to_string(), text: t, start_line: line,
            });
        } else if let Some(last) = chunks.last_mut() {
            // Tiny unheaded fragment (page number, stray line):
            // keep the characters, merge for retrieval sanity.
            last.text.push('\n');
            last.text.push_str(&t);
        } else {
            chunks.push(RawChunk {
                heading: heading.to_string(), text: t, start_line: line,
            });
        }
    }

    for (idx, line) in text.lines().enumerate() {
        let lineno = idx + 1;
        let structural = if kind == "code" || kind == "diagram" {
            None
        } else {
            structural_label(line)
        };
        if let Some(h) = heading_of(line, kind).or(structural) {
            flush(&mut buf, &mut chunks, &heading, buf_line, buf_structural);
            heading = h;
            buf_line = lineno;
            buf_structural = structural_label(line).is_some()
                && kind != "code" && kind != "diagram";
            in_table = false;
            table_header = None;
            // Keep the opening line itself: for code it carries the
            // symbol, for structural blocks the label and any title
            // or first sentence on the same line (preservation).
            if kind == "code" || kind == "diagram" || buf_structural {
                buf.push_str(line.trim());
                buf.push('\n');
            }
            continue;
        }

        let table_row = kind != "code" && is_table_row(line);
        if table_row && !in_table {
            // Table starts: boundary before it if the buffer already
            // holds a substantial block, so rows are not glued to
            // unrelated prose; a short intro/caption stays with it.
            if buf.len() > MAX_CHUNK_CHARS / 2 {
                flush(&mut buf, &mut chunks, &heading, buf_line, buf_structural);
                buf_line = lineno;
                buf_structural = false;
            }
            in_table = true;
            table_header = Some(line.trim().to_string());
        } else if !table_row && !line.trim().is_empty() {
            in_table = false;
            table_header = None;
        }

        if buf.is_empty() {
            buf_line = lineno;
        }
        if line.trim().is_empty() && buf.len() > MAX_CHUNK_CHARS / 2 && !in_table {
            flush(&mut buf, &mut chunks, &heading, buf_line, buf_structural);
            buf_line = lineno + 1;
            buf_structural = false;
            continue;
        }

        let equation = kind != "code" && is_equation_line(line);
        if buf.len() + line.len() > MAX_CHUNK_CHARS && buf.len() > 200 {
            // Split before this line: for tables this is a row
            // boundary; for equations the equation starts the next
            // chunk whole.
            flush(&mut buf, &mut chunks, &heading, buf_line, buf_structural);
            buf_line = lineno;
            buf_structural = false;
            if table_row {
                if let Some(header) = &table_header {
                    if header.trim() != line.trim() && !is_table_separator(line) {
                        buf.push_str(header);
                        buf.push('\n');
                    }
                }
            }
        }
        if line.len() > MAX_CHUNK_CHARS && !equation && !table_row {
            let mut rest = line;
            while rest.len() > MAX_CHUNK_CHARS {
                let (head, tail) = split_long_line(rest, MAX_CHUNK_CHARS);
                if !buf.is_empty() && !buf.ends_with('\n') {
                    buf.push('\n');
                }
                buf.push_str(head);
                flush(&mut buf, &mut chunks, &heading, buf_line, buf_structural);
                buf_line = lineno;
                buf_structural = false;
                rest = tail;
            }
            buf.push_str(rest);
            buf.push('\n');
            continue;
        }
        buf.push_str(line);
        buf.push('\n');
    }
    flush(&mut buf, &mut chunks, &heading, buf_line, buf_structural);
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
/// The count is incremented at each actual replacement, never inferred
/// from marker text (pre-existing "[MASKED]" in the source, or a secret
/// value containing it, cannot distort the receipt).
pub fn mask_secrets_counted(text: &str) -> (String, usize) {
    mask_secrets_impl(text)
}

pub fn mask_secrets(text: &str) -> String {
    mask_secrets_impl(text).0
}

fn is_pem_private_begin(line: &str) -> bool {
    let up = line.to_ascii_uppercase();
    up.contains("-----BEGIN") && up.contains("PRIVATE KEY")
        || up.contains("-----BEGIN PGP PRIVATE")
}
fn is_pem_end(line: &str) -> bool {
    line.to_ascii_uppercase().contains("-----END")
}

fn mask_secrets_impl(text: &str) -> (String, usize) {
    // Fast path: most lines contain nothing maskable. PEM private-key
    // blocks are stateful across lines: header, EVERY base64 body line
    // and the END line are masked (line-oriented masking leaked the
    // body). An unterminated block masks to end of input.
    let mut out = String::with_capacity(text.len());
    let mut count = 0usize;
    let mut in_pem_private = false;
    for (i, line) in text.lines().enumerate() {
        if i > 0 { out.push('\n'); }
        if in_pem_private {
            out.push_str("[MASKED]");
            if is_pem_end(line) { in_pem_private = false; }
            continue;
        }
        if is_pem_private_begin(line) {
            // Keep only the label before the marker; mask the rest of
            // the line too (single-line/escaped PEM bodies).
            let pos = line.to_ascii_uppercase().find("-----BEGIN").unwrap_or(0);
            out.push_str(&line[..pos]);
            out.push_str("-----BEGIN PRIVATE KEY----- [MASKED]");
            count += 1;
            if !is_pem_end(line) { in_pem_private = true; }
            continue;
        }
        if line_needs_masking(line) {
            let (masked, n) = mask_line(line);
            out.push_str(&masked);
            count += n;
        } else {
            out.push_str(line);
        }
    }
    if text.ends_with('\n') { out.push('\n'); }
    (out, count)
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

fn mask_line(line: &str) -> (String, usize) {
    let lower = line.to_ascii_lowercase();
    // Find the EARLIEST valid keyword assignment on the line, not
    // the first key in list order. The old scan returned as soon as
    // any key matched and left everything before that value
    // unmasked: "mail a@b.com cnic 35202-... api_key = x" leaked the
    // email/CNIC/phone, and "password = x api_key = y" leaked the
    // password. Now the head is masked too (PII / token prefixes /
    // Bearer) and the tail recurses for further secrets.
    // A key must be a whole token: "secretary:" and "passwords" are
    // not secrets, and only the VALUE is masked.
    // (value_start, value_end) of the earliest assignment; ties go
    // to the longest key so client_secret wins over secret.
    let mut best: Option<(usize, usize, usize)> = None; // (key_pos, keep, vend_abs)
    for key in ["client_secret", "access_token", "auth_token", "private_key",
                "access_key", "authorization", "api_key", "api-key", "apikey",
                "password", "passwd", "secret"] {
        let mut from = 0usize;
        while let Some(rel) = lower[from..].find(key) {
            let pos = from + rel;
            if best.map(|(bp, _, _)| pos > bp).unwrap_or(false) { break; }
            let before_ok = pos == 0
                || !(lower.as_bytes()[pos - 1].is_ascii_alphanumeric()
                     || lower.as_bytes()[pos - 1] == b'_');
            let after_idx = pos + key.len();
            let after_ok = after_idx >= lower.len()
                || !(lower.as_bytes()[after_idx].is_ascii_alphanumeric()
                     || lower.as_bytes()[after_idx] == b'_');
            if before_ok && after_ok {
                let after = &line[after_idx..];
                if let Some(sep) = after.find([':', '=']) {
                    if sep <= 4 {
                        let vstart = after_idx + sep + 1;
                        let rest = &line[vstart..];
                        let lead = rest.len() - rest.trim_start().len();
                        let vrest = &rest[lead..];
                        // quoted value: mask inside the quotes
                        let (q, inner) = if vrest.starts_with('"') || vrest.starts_with('\'') {
                            (1usize, &vrest[1..])
                        } else { (0usize, vrest) };
                        let mut vend_rel = inner.find(|c: char|
                            c.is_whitespace() || matches!(c, ',' | ';' | '"' | '\''))
                            .unwrap_or(inner.len());
                        // "Authorization: Bearer <token>": the scheme
                        // word is not the secret; mask the token too.
                        let scheme = inner[..vend_rel].to_ascii_lowercase();
                        if scheme == "bearer" || scheme == "basic" {
                            let after_scheme = &inner[vend_rel..];
                            let lead2 = after_scheme.len() - after_scheme.trim_start().len();
                            let tok = &after_scheme[lead2..];
                            let tok_len = tok.find(|c: char|
                                c.is_whitespace() || matches!(c, ',' | ';' | '"' | '\''))
                                .unwrap_or(tok.len());
                            vend_rel += lead2 + tok_len;
                        }
                        if vend_rel >= 1 {
                            let keep = vstart + lead + q;
                            let cand = (pos, keep, keep + vend_rel);
                            if best.map(|(bp, bk, _)| pos < bp
                                || (pos == bp && keep > bk)).unwrap_or(true) {
                                best = Some(cand);
                            }
                            break; // earliest occurrence of this key
                        }
                    }
                }
            }
            from = pos + key.len();
        }
    }
    if let Some((_, keep, vend)) = best {
        let (head_masked, head_n) = mask_line_no_keyword(&line[..keep]);
        let tail = &line[vend..];
        let (tail_masked, tail_n) = if line_needs_masking(tail) {
            mask_line(tail)
        } else { (tail.to_string(), 0) };
        return (format!("{head_masked}[MASKED]{tail_masked}"),
                head_n + 1 + tail_n);
    }
    mask_line_no_keyword(line)
}

/// Mask a span with no keyword assignment: Bearer tokens, known
/// token prefixes, then PII. Head/tail around a Bearer token are
/// masked too (the old early return leaked PII beside it).
fn mask_line_no_keyword(line: &str) -> (String, usize) {
    let lower = line.to_ascii_lowercase();
    if let Some(pos) = lower.find("bearer ") {
        let vstart = pos + 7;
        let end = line[vstart..].find(char::is_whitespace)
            .map(|e| vstart + e).unwrap_or(line.len());
        if end - vstart >= 8 {
            let (head, head_n) = mask_prefixes_and_pii(&line[..vstart]);
            let tail = &line[end..];
            let (tail_masked, tail_n) = if line_needs_masking(tail) {
                mask_line(tail)
            } else { (tail.to_string(), 0) };
            return (format!("{head}[MASKED]{tail_masked}"),
                    head_n + 1 + tail_n);
        }
    }
    mask_prefixes_and_pii(line)
}

fn mask_prefixes_and_pii(line: &str) -> (String, usize) {
    let mut result = line.to_string();
    let mut count = 0usize;
    for prefix in ["sk-proj-", "sk_live_", "rk_live_", "github_pat_", "ghp_",
                   "gho_", "ghu_", "AKIA", "xoxb-", "xoxp-", "AIza",
                   "-----BEGIN", "glpat-", "hf_", "npm_", "pypi-",
                   "dop_v1_", "sk-"] {
        let mut search_from = 0;
        while let Some(rel) = result[search_from..].find(prefix) {
            let pos = search_from + rel;
            let end = result[pos..].find(|c: char| c.is_whitespace() || c == '"' || c == '\'')
                .map(|e| pos + e).unwrap_or(result.len());
            if end - pos >= prefix.len() + 6 {
                result.replace_range(pos..end, "[MASKED]");
                count += 1;
                search_from = pos + 8;
            } else {
                search_from = pos + prefix.len();
            }
        }
    }
    let (masked, n) = mask_pii(&result);
    (masked, count + n)
}

/// Mask emails, card-like numbers, CNIC-like IDs and long phone numbers.
/// Conservative on purpose: course codes and dates must survive.
fn mask_pii(line: &str) -> (String, usize) {
    // Multi-token shapes first (spaced IBAN / CNIC / phone), which a
    // per-token pass cannot see.
    let (line_owned, mut count) = mask_spaced_pii(line);
    // Emails as substrings, not whole whitespace tokens: the token
    // pass leaked "email":"a@b.com" (JSON), a@b.com,35202-... (CSV)
    // and a@b.com|... (tables) because the core token never equalled
    // the address. Expand around each '@' over address characters.
    let (line_owned, email_n) = mask_emails(&line_owned);
    count += email_n;
    let line = &line_owned;
    let mut out = String::with_capacity(line.len());
    for token in line.split_inclusive(char::is_whitespace) {
        let trimmed = token.trim();
        let core = trimmed.trim_matches(|c| matches!(c, '"' | '\'' | '(' | ')' | ',' | ';' | '<' | '>'));
        let masked = if is_card_like(core) || is_cnic_like(core) || is_cnic_plain(core)
            || is_iban_like(core) || is_phone_like(core) {
            "[MASKED]".to_string()
        } else {
            token.to_string()
        };
        if masked != token && !token.trim().is_empty() {
            count += 1;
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
    (out, count)
}

/// Replace every email-shaped substring with [EMAIL], wherever it
/// sits (JSON values, CSV cells, markdown links, mailto:).
fn mask_emails(line: &str) -> (String, usize) {
    if !line.contains('@') { return (line.to_string(), 0); }
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut count = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'@' {
            // expand left over user-part chars already copied to out
            let mut start = out.len();
            while start > 0 {
                let c = out.as_bytes()[start - 1];
                if c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'%' | b'+' | b'-') {
                    start -= 1;
                } else { break; }
            }
            // expand right over domain chars, then trim trailing
            // sentence punctuation ('.'/'-' are not domain-final)
            let mut end = i + 1;
            while end < bytes.len()
                && (bytes[end].is_ascii_alphanumeric()
                    || matches!(bytes[end], b'.' | b'-' | b'_')) {
                end += 1;
            }
            let mut dom_end = end;
            while dom_end > i + 1
                && matches!(bytes[dom_end - 1], b'.' | b'-' | b'_') {
                dom_end -= 1;
            }
            let candidate = format!("{}@{}", &out[start..], &line[i + 1..dom_end]);
            if start < out.len() && is_email(&candidate) {
                out.truncate(start);
                out.push_str("[EMAIL]");
                count += 1;
                i = dom_end;
                continue;
            }
        }
        let ch_len = line[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        out.push_str(&line[i..i + ch_len]);
        i += ch_len;
    }
    (out, count)
}

/// Scan a line for spaced/dashed PII shapes and replace each span with
/// [MASKED]: IBAN in groups of 4, CNIC 5-7-1 with '-' or ' ', Pakistani
/// mobile numbers (+92 / 0092 / 03xx with optional separators).
/// Validators (IBAN mod-97, exact digit counts) keep course codes,
/// dates and ordinary numbers intact.
fn mask_spaced_pii(line: &str) -> (String, usize) {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut count = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        // candidate starts at a word boundary
        let boundary = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'+');
        if boundary {
            if let Some(end) = match_iban_span(&line[i..]) {
                out.push_str("[MASKED]");
                count += 1;
                i += end;
                continue;
            }
            if let Some(end) = match_cnic_span(&line[i..]) {
                out.push_str("[MASKED]");
                count += 1;
                i += end;
                continue;
            }
            if let Some(end) = match_phone_span(&line[i..]) {
                out.push_str("[MASKED]");
                count += 1;
                i += end;
                continue;
            }
            if let Some(end) = match_card_span(&line[i..]) {
                out.push_str("[MASKED]");
                count += 1;
                i += end;
                continue;
            }
        }
        // copy one char (UTF-8 safe)
        let ch_len = line[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        out.push_str(&line[i..i + ch_len]);
        i += ch_len;
    }
    (out, count)
}

/// Spaced/dashed payment card: digit groups (single space or dash
/// separators), 13-19 digits total, Luhn-valid. Without this the
/// canonical "4242 4242 4242 4242" form leaked (per-token checks see
/// only 4-digit groups).
fn match_card_span(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if !b.first().map(|c| c.is_ascii_digit()).unwrap_or(false) { return None; }
    let mut digits = String::new();
    let mut i = 0usize;
    let mut groups = 0usize;
    let mut best: Option<usize> = None;
    while i < b.len() {
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() && i - start < 6 {
            digits.push(b[i] as char);
            i += 1;
        }
        if i == start { break; }
        groups += 1;
        if groups >= 3 && (13..=19).contains(&digits.len()) && luhn_ok(&digits)
            && !b.get(i).map(|c| c.is_ascii_digit()).unwrap_or(false) {
            best = Some(i);
        }
        // single separator followed by a digit continues the span
        if i < b.len() && (b[i] == b' ' || b[i] == b'-')
            && b.get(i + 1).map(|c| c.is_ascii_digit()).unwrap_or(false)
            && digits.len() < 19 {
            i += 1;
        } else { break; }
    }
    best
}

fn digit_run(s: &str, start: usize, count: usize) -> bool {
    s.as_bytes().get(start..start + count)
        .map(|b| b.iter().all(|c| c.is_ascii_digit()))
        .unwrap_or(false)
}

/// CNIC: 5 digits, sep, 7 digits, sep, 1 digit (sep '-', ' ' or '.', same both).
fn match_cnic_span(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if b.len() < 15 || !digit_run(s, 0, 5) {
        return None;
    }
    let sep = b[5];
    if sep != b'-' && sep != b' ' && sep != b'.' {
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

/// Pakistani phone: mobile (+92|0092|0) 3XX sep? XXXXXXX, plus
/// landline forms under +92/0092 (9-10 subscriber digits in groups)
/// and local 0-prefixed 11-digit numbers. Sep '-', ' ', '.' or none;
/// "(0300) 1234567" and "+92 (300) 1234567" included.
fn match_phone_span(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    // optional '(' before the trunk/country prefix: "(0300) ..."
    let base = if b.first() == Some(&b'(') { 1usize } else { 0 };
    let rest = &s[base..];
    let (mut i, intl) = if rest.starts_with("+92") {
        (base + 3, true)
    } else if rest.starts_with("0092") {
        (base + 4, true)
    } else if rest.starts_with('0') {
        (base + 1, false)
    } else {
        return None;
    };
    if matches!(b.get(i), Some(b' ') | Some(b'-') | Some(b'.')) {
        i += 1;
    }
    let paren = b.get(i) == Some(&b'(');
    if paren { i += 1; }
    // mobile: subscriber part starts with 3
    if b.get(i) == Some(&b'3') && digit_run(s, i, 3) {
        let mut j = i + 3;
        if (paren || base == 1) && b.get(j) == Some(&b')') { j += 1; }
        if matches!(b.get(j), Some(b' ') | Some(b'-') | Some(b'.')) {
            j += 1;
        }
        if digit_run(s, j, 7) {
            j += 7;
            if !b.get(j).map(|c| c.is_ascii_digit()).unwrap_or(false) {
                return Some(j);
            }
        }
    }
    if paren { return None; }
    // Fallback: digit groups (single separators) totalling the
    // subscriber length: 9-10 digits after +92/0092 (landlines),
    // 10 digits after the trunk 0 (11 total, second digit non-zero
    // so dates/references starting 00 are not swallowed).
    if !intl && b.get(i) == Some(&b'0') { return None; }
    let (min_digits, max_digits) = if intl { (9usize, 10usize) } else { (10, 10) };
    let mut j = i;
    let mut digits = 0usize;
    let mut best: Option<usize> = None;
    while j < b.len() && b[j].is_ascii_digit() && digits < max_digits {
        while j < b.len() && b[j].is_ascii_digit() && digits < max_digits {
            j += 1;
            digits += 1;
        }
        if digits >= min_digits
            && !b.get(j).map(|c| c.is_ascii_digit()).unwrap_or(false) {
            best = Some(j);
        }
        if digits < max_digits
            && matches!(b.get(j), Some(b' ') | Some(b'-') | Some(b'.'))
            && b.get(j + 1).map(|c| c.is_ascii_digit()).unwrap_or(false) {
            j += 1;
        } else if digits < max_digits && base == 1
            && b.get(j) == Some(&b')')
            && matches!(b.get(j + 1), Some(b' ') | Some(b'-'))
            && b.get(j + 2).map(|c| c.is_ascii_digit()).unwrap_or(false) {
            j += 2;
        } else { break; }
    }
    best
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
        assert!(!mask_secrets("card 4242 4242 4242 4242 ok").contains("4242"),
            "spaced card leaked: {}", mask_secrets("card 4242 4242 4242 4242 ok"));
        assert!(!mask_secrets("card 4242-4242-4242-4242 ok").contains("4242"));
        assert!(mask_secrets("card 4242424242424242 ok").contains("[MASKED]"));
        // PEM private-key body must not leak line by line
        let pem = "-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG9w0BAQEFAASC\nsecretbodyline1234567890abcdef\n-----END PRIVATE KEY-----\nafter";
        let masked = mask_secrets(pem);
        assert!(!masked.contains("MIIEvQIBADAN"), "{masked}");
        assert!(!masked.contains("secretbodyline"), "{masked}");
        assert!(masked.contains("after"));
        // unterminated PEM masks to EOF
        assert!(!mask_secrets("-----BEGIN RSA PRIVATE KEY-----\nabc123body")
            .contains("abc123body"));
        // keyword boundaries + rest of line survives, both secrets counted
        assert_eq!(mask_secrets("secretary: Alice, room 4"), "secretary: Alice, room 4");
        let (two, n2) = mask_secrets_counted("api_key = abc123xyz, password = hunter2value end");
        assert!(!two.contains("abc123xyz") && !two.contains("hunter2value"), "{two}");
        assert!(two.contains("end"), "{two}");
        assert_eq!(n2, 2, "{two}");
        // pre-existing marker text does not distort the count
        let (_, n3) = mask_secrets_counted("[MASKED] [EMAIL] api_key = abc123xyz");
        assert_eq!(n3, 1);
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
        let ghp = format!("ghp_{}", "a".repeat(24));
        assert!(!mask_secrets(&format!("token {ghp} here")).contains(&ghp));
        let tok = "b".repeat(24);
        assert!(!mask_secrets(&format!("Authorization: Bearer {tok}")).contains(&tok));
        assert!(!mask_secrets("PASSWORD=hunter2value").contains("hunter2value"));
    }

    #[test]
    fn zip_aggregate_decompression_budget() {
        // Two stored entries of 100 bytes each; a 150-byte aggregate
        // budget must refuse the second (per-entry cap alone would not).
        fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
            let mut out = Vec::new();
            for (name, data) in entries {
                out.extend_from_slice(b"PK\x03\x04");
                out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
                out.extend_from_slice(&[0, 0, 0, 0]); // crc (unchecked)
                out.extend_from_slice(&(data.len() as u32).to_le_bytes());
                out.extend_from_slice(&(data.len() as u32).to_le_bytes());
                out.extend_from_slice(&(name.len() as u16).to_le_bytes());
                out.extend_from_slice(&0u16.to_le_bytes());
                out.extend_from_slice(name.as_bytes());
                out.extend_from_slice(data);
            }
            out
        }
        let zip = stored_zip(&[("a.txt", &[b'a'; 100]), ("b.txt", &[b'b'; 100])]);
        let mut budget = DecompressBudget::with_cap(150);
        assert_eq!(zip_entry_budgeted(&zip, "a.txt", &mut budget).map(|v| v.len()), Some(100));
        assert!(zip_entry_budgeted(&zip, "b.txt", &mut budget).is_none(),
            "aggregate budget must refuse second entry");
        // fresh budget reads it fine
        assert!(zip_entry(&zip, "b.txt").is_some());
    }

    #[test]
    fn masking_pii_beside_secrets_and_in_data_formats() {
        // Regression (audit): convert masked api_key/password but
        // leaked email/CNIC/Pakistani phone on the same line, and
        // emails inside JSON/CSV. Every span must go, counted.
        let line = "Contact abdullah@example.com CNIC 35202-1234567-1 \
                    phone +923001234567 api_key = abc123xyz \
                    password = hunter2value end";
        let (masked, n) = mask_secrets_counted(line);
        for leak in ["abdullah@example.com", "35202", "1234567",
                     "abc123xyz", "hunter2value"] {
            assert!(!masked.contains(leak), "leaked {leak}: {masked}");
        }
        assert_eq!(n, 5, "{masked}");
        assert!(masked.contains("Contact") && masked.contains("end"));
        // reversed secret order: earlier password must not leak
        // just because api_key is checked first in key-list order
        let (masked, n) = mask_secrets_counted(
            "password = hunter2value api_key = abc123xyz");
        assert!(!masked.contains("hunter2value")
            && !masked.contains("abc123xyz"), "{masked}");
        assert_eq!(n, 2, "{masked}");
        // JSON / CSV / table shapes
        for src in [
            r#"{"email":"abdullah@example.com","cnic":"35202-1234567-1","phone":"+923001234567"}"#,
            "abdullah@example.com,35202-1234567-1,+923001234567",
            "| abdullah@example.com | 35202-1234567-1 | +92 300 1234567 |",
            "mail: abdullah@example.com, call (0300) 1234567 or +92-42-35771234",
        ] {
            let masked = mask_secrets(src);
            for leak in ["abdullah@example.com", "35202", "1234567", "35771234"] {
                assert!(!masked.contains(leak), "leaked {leak} in {src}: {masked}");
            }
        }
        // ordinary numbers/dates/course codes still survive
        assert_eq!(mask_secrets("MT1003 sessional on 2026-12-18, room 300"),
                   "MT1003 sessional on 2026-12-18, room 300");
    }

    #[test]
    fn pptx_natural_slide_order_and_zip_bomb_cap() {
        fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
            let mut out = Vec::new();
            for (name, data) in entries {
                out.extend_from_slice(b"PK\x03\x04");
                out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
                out.extend_from_slice(&[0, 0, 0, 0]);
                out.extend_from_slice(&(data.len() as u32).to_le_bytes());
                out.extend_from_slice(&(data.len() as u32).to_le_bytes());
                out.extend_from_slice(&(name.len() as u16).to_le_bytes());
                out.extend_from_slice(&0u16.to_le_bytes());
                out.extend_from_slice(name.as_bytes());
                out.extend_from_slice(data);
            }
            out
        }
        // slide10 must come after slide2 (lexical sort failed this)
        let slide = |n: usize| format!(
            "<p:sld><a:t>Slide number {n} content here</a:t></p:sld>");
        let entries: Vec<(String, Vec<u8>)> = [1usize, 2, 10].iter()
            .map(|n| (format!("ppt/slides/slide{n}.xml"),
                      slide(*n).into_bytes())).collect();
        let refs: Vec<(&str, &[u8])> = entries.iter()
            .map(|(n, d)| (n.as_str(), d.as_slice())).collect();
        let text = extract_slides(&stored_zip(&refs)).expect("slides extract");
        let p2 = text.find("Slide number 2").unwrap();
        let p10 = text.find("Slide number 10").unwrap();
        assert!(p2 < p10, "slide10 before slide2: {text}");
        assert!(text.contains("## Slide 10"), "{text}");

        // aggregate cap is a hard, loud refusal (not silent
        // truncation, not a 50 MB successful convert)
        assert!(MAX_AGGREGATE_DECOMPRESSED_BYTES <= 32 * 1024 * 1024);
        assert!(MAX_ZIP_ENTRY_BYTES <= MAX_AGGREGATE_DECOMPRESSED_BYTES);
        let zip = stored_zip(&[("word/document.xml", &[b'a'; 200][..])]);
        let mut budget = DecompressBudget::with_cap(100);
        assert!(zip_entry_budgeted(&zip, "word/document.xml", &mut budget).is_none());
        let err = budget.limit_error("document").expect("loud limit error");
        assert!(err.contains("decompression limit"), "{err}");
    }

    #[test]
    fn tokens_sane() {
        let t = estimate_tokens("The quick brown fox jumps over the lazy dog.");
        assert!((8..=20).contains(&t), "got {t}");
    }
    #[test]
    fn pdf_tounicode_math_preserved_no_garbage() {
        // Synthetic LaTeX-style PDF: Type1 math font whose glyph
        // codes are NOT Unicode (0x01=integral, 0x02=partial, ...),
        // a ToUnicode CMap, a font-program stream full of literal
        // strings that must never be parsed as text, and a content
        // stream. Regression for the 42-page calculus PDF that
        // converted to 829k chars of U+FFFD/controls at 28.8%
        // symbol preservation while claiming success.
        let cmap = "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n            1 begincodespacerange <00> <FF> endcodespacerange\n            8 beginbfchar\n<01> <222B>\n<02> <2202>\n<03> <221A>\n<04> <221E>\n            <05> <2264>\n<06> <2192>\n<07> <03B1>\n<08> <2207>\nendbfchar\n            1 beginbfrange <41> <5A> <0041> endbfrange\nendcmap\nend\nend";
        let content = "BT /F1 12 Tf (\\001\\002\\003\\004\\005\\006\\007\\010) Tj T*             (Gradient) Tj ET";
        let font_program = "(garbage\\001\\002 literal) Tj (more\\377\\376 junk) Tj";
        let pdf = format!(
            "%PDF-1.5\n             1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n             2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n             3 0 obj << /Type /Page /Parent 2 0 R /Contents 4 0 R                /Resources << /Font << /F1 5 0 R >> >> >> endobj\n             4 0 obj << /Length {} >> stream\n{content}\nendstream endobj\n             5 0 obj << /Type /Font /Subtype /Type1 /BaseFont /ABCDEE+CMSY10                /ToUnicode 6 0 R /FontDescriptor 7 0 R >> endobj\n             6 0 obj << /Length {} >> stream\n{cmap}\nendstream endobj\n             7 0 obj << /Type /FontDescriptor /FontName /ABCDEE+CMSY10                /FontFile 8 0 R >> endobj\n             8 0 obj << /Length {} >> stream\n{font_program}\nendstream endobj\n",
            content.len(), cmap.len(), font_program.len());
        let report = extract_pdf_report(pdf.as_bytes())
            .expect("synthetic math pdf must extract");
        for sym in ['∫', '∂', '√', '∞', '≤', '→', 'α', '∇'] {
            assert!(report.text.contains(sym),
                "lost {sym} in {:?}", report.text);
        }
        assert!(report.text.contains("Gradient"), "{:?}", report.text);
        assert!(!report.text.contains("garbage"), "font program leaked: {:?}", report.text);
        assert!(!report.text.contains('\u{FFFD}'));
        assert!(report.text.chars().all(|c| !c.is_control() || c == '\n'),
            "control chars in {:?}", report.text);
        assert_eq!(report.unmapped_glyphs, 0, "{report:?}");
        assert!(report.text.chars().count() < 200,
            "output inflated: {} chars", report.text.chars().count());
    }

    #[test]
    fn pdf_unmapped_glyphs_refused_loudly() {
        // Font with no ToUnicode and codes that map to nothing:
        // extraction must fail, not return garbage as success.
        std::env::set_var("FOLDMARK_OCR", "0");
        let content = "BT /F1 12 Tf (\\001\\002\\003\\004\\005\\006\\007\\010\\011\\012) Tj ET";
        let pdf = format!(
            "%PDF-1.5\n             2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n             3 0 obj << /Type /Page /Parent 2 0 R /Contents 4 0 R                /Resources << /Font << /F1 5 0 R >> >> >> endobj\n             4 0 obj << /Length {} >> stream\n{content}\nendstream endobj\n             5 0 obj << /Type /Font /Subtype /Type1 /BaseFont /ABCDEE+CMSY10 >> endobj\n",
            content.len());
        // CMSY fallback maps some codes; use a plain unknown font
        let pdf = pdf.replace("CMSY10", "UnknownMath");
        let err = extract_pdf_report(pdf.as_bytes())
            .expect_err("unmapped glyphs must be refused");
        assert!(err.contains("unreliable") || err.contains("no extractable"),
            "{err}");
    }

    #[test]
    fn sanitize_strips_fffd_controls_pua() {
        let (clean, removed) = sanitize_extracted_text(
            "a\u{FFFD}b\u{0001}c\u{E001}d  e\n\n\n\nf");
        assert_eq!(removed, 3);
        assert!(!clean.contains('\u{FFFD}'));
        assert!(clean.contains("abcd e"), "{clean:?}");
    }
    fn run(text: &str, x: f64, y: f64, size: f64) -> PositionedRun {
        PositionedRun { text: text.to_string(), x, y, size }
    }

    #[test]
    fn layout_scripts_reliable_and_grouped() {
        // x^2, a_i, x^{n+1} (grouped), integral limits
        let runs = vec![
            run("x", 100.0, 700.0, 10.9),
            run("2", 105.5, 704.0, 7.97),
            run(" + a", 112.0, 700.0, 10.9),
            run("i", 133.0, 696.8, 7.97),
            run(" + x", 140.0, 700.0, 10.9),
            run("n", 161.0, 704.0, 7.97),
            run("+1", 165.0, 704.0, 7.97),
        ];
        let out = layout_runs_to_text(&runs, &[]);
        assert!(out.text.contains("x^{2}"), "{:?}", out.text);
        assert!(out.text.contains("a_{i}"), "{:?}", out.text);
        assert!(out.text.contains("x^{n+1}"), "{:?}", out.text);
        assert_eq!(out.math_reliable, 3, "{out:?}");
        assert_eq!(out.math_uncertain, 0, "{out:?}");
    }

    #[test]
    fn layout_sup_sub_pair_is_not_a_fraction() {
        // x^2_i: raised then lowered but offset, not centred, no bar.
        let runs = vec![
            run("x", 100.0, 700.0, 10.9),
            run("2", 105.5, 704.0, 7.97),
            run("i", 110.0, 696.8, 7.97),
            run(" done", 116.0, 700.0, 10.9),
        ];
        let out = layout_runs_to_text(&runs, &[]);
        assert!(out.text.contains("x^{2}_{i}"), "{:?}", out.text);
        assert!(!out.text.contains("frac"), "{:?}", out.text);
    }

    #[test]
    fn layout_fraction_bar_reliable_no_bar_uncertain() {
        // "f(x) = (x+1)/(x-1)" with a drawn bar -> \frac
        let runs = vec![
            run("f(x) =", 100.0, 700.0, 10.9),
            run("x+1", 150.0, 707.4, 7.97),
            run("x-1", 150.0, 693.5, 7.97),
            run(" end", 175.0, 700.0, 10.9),
        ];
        let bars = vec![HorizontalBar { x1: 146.0, x2: 166.0, y: 702.5 }];
        let out = layout_runs_to_text(&runs, &bars);
        assert!(out.text.contains("\\frac{x+1}{x-1}"), "{:?}", out.text);
        assert_eq!(out.math_reliable, 1);
        assert_eq!(out.math_uncertain, 0);

        // Same geometry, no bar: centred pair -> plain + uncertain.
        let out = layout_runs_to_text(&runs, &[]);
        assert!(out.text.contains("(x+1)/(x-1)"), "{:?}", out.text);
        assert!(!out.text.contains("\\frac"), "{:?}", out.text);
        assert_eq!(out.math_uncertain, 1);
        assert_eq!(out.math_reliable, 0);
    }

    #[test]
    fn layout_uncertain_script_and_sqrt_and_lines() {
        // Offset without smaller font -> plain ^(..), uncertain.
        let runs = vec![
            run("E = mc", 100.0, 700.0, 10.9),
            run("2", 133.0, 703.5, 10.9),
        ];
        let out = layout_runs_to_text(&runs, &[]);
        assert!(out.text.contains("mc^(2)"), "{:?}", out.text);
        assert_eq!(out.math_uncertain, 1);

        // sqrt with overline -> \sqrt{...}; next line stays separate.
        let runs = vec![
            run("y = √", 100.0, 700.0, 10.9),
            run("x+1", 127.0, 700.0, 10.9),
            run("next line here", 100.0, 686.5, 10.9),
        ];
        let bars = vec![HorizontalBar { x1: 126.0, x2: 144.0, y: 709.0 }];
        let out = layout_runs_to_text(&runs, &bars);
        assert!(out.text.contains("\\sqrt{x+1}"), "{:?}", out.text);
        assert!(out.text.contains("\nnext line here"), "{:?}", out.text);
        assert_eq!(out.math_reliable, 1);
    }

    #[test]
    fn pdf_positional_math_end_to_end() {
        // LaTeX-style content stream: Td moves, Tf size changes for
        // scripts, m/l/S fraction bar. Baseline y=700 via first Td.
        let content = "\
BT /F1 10.9091 Tf 100 700 Td (f(x) = x) Tj /F1 7.9701 Tf 44 4 Td (2) Tj \
/F1 10.9091 Tf 6 -4 Td ( + ) Tj /F1 7.9701 Tf 0 7.4 Td (x+1) Tj \
0 -13.9 Td (x-1) Tj ET \
146 702.5 m 166 702.5 l S";
        let pdf = format!(
            "%PDF-1.5\n\
             2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n\
             3 0 obj << /Type /Page /Parent 2 0 R /Contents 4 0 R \
             /Resources << /Font << /F1 5 0 R >> >> >> endobj\n\
             4 0 obj << /Length {} >> stream\n{content}\nendstream endobj\n\
             5 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> endobj\n",
            content.len());
        let report = extract_pdf_report(pdf.as_bytes())
            .expect("positional math pdf must extract");
        assert!(report.text.contains("x^{2}"), "{:?}", report.text);
        assert!(report.text.contains("\\frac{x+1}{x-1}"), "{:?}", report.text);
        assert!(report.math_reliable >= 2, "{report:?}");
        assert_eq!(report.math_uncertain, 0, "{report:?}");
    }

    #[test]
    fn structural_chunk_boundaries() {
        let filler = "word ".repeat(40);
        let text = format!(
            "# Limits\n{filler}\n\
             Definition 2.1 Limit of a function\nA limit describes behaviour near a point. {filler}\n\
             Example 2.3\nCompute the limit step by step. {filler}\n\
             Theorem 2.4 Squeeze theorem\nIf g and h squeeze f then the limit follows. {filler}\n\
             Proof. By epsilon-delta arguments the result holds. {filler}\n");
        let chunks = chunk_text(&text, "markdown");
        let headings: Vec<&str> = chunks.iter().map(|c| c.heading.as_str()).collect();
        assert!(headings.iter().any(|h| h.starts_with("Definition 2.1")), "{headings:?}");
        assert!(headings.iter().any(|h| h.starts_with("Example 2.3")), "{headings:?}");
        assert!(headings.iter().any(|h| h.starts_with("Theorem 2.4")), "{headings:?}");
        assert!(headings.iter().any(|h| *h == "Proof"), "{headings:?}");
        // label lines preserved in chunk text, blocks not glued
        let def = chunks.iter().find(|c| c.heading.starts_with("Definition")).unwrap();
        assert!(def.text.contains("Definition 2.1"), "{:?}", def.text);
        assert!(!def.text.contains("Example 2.3"), "{:?}", def.text);
        // prose lookalikes are not structural
        assert!(structural_label("Example sentences are useful here").is_none());
        assert!(structural_label("Table tennis is a sport").is_none());
        assert!(structural_label("Definition: a limit is...").is_some());
    }

    #[test]
    fn chunking_never_drops_and_keeps_table_equation_whole() {
        // tiny definition between big blocks must survive as its own
        // chunk (previously <30-char headed fragments were dropped)
        let filler = "alpha ".repeat(50);
        let text = format!(
            "# A\n{filler}\nDefinition 1.1\nShort but vital.\n# B\n{filler}\n");
        let chunks = chunk_text(&text, "markdown");
        assert!(chunks.iter().any(|c| c.text.contains("Short but vital.")),
            "{:?}", chunks.iter().map(|c| &c.heading).collect::<Vec<_>>());

        // markdown table rows stay in one chunk; header repeats if split
        let mut table = String::from("Table 1 Values\n| x | f(x) |\n|---|---|\n");
        for i in 0..40 {
            table.push_str(&format!("| {i} | {} |\n", i * i));
        }
        let text = format!("# Data\n{}\n{table}\nAfter the table {filler}\n",
                           "intro ".repeat(30));
        let chunks = chunk_text(&text, "markdown");
        let table_chunks: Vec<_> = chunks.iter()
            .filter(|c| c.text.contains("| x | f(x) |")).collect();
        assert!(!table_chunks.is_empty(), "table header lost");
        let all: String = chunks.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join("\n");
        for i in 0..40 {
            assert!(all.contains(&format!("| {i} | {} |", i * i)), "row {i} lost");
        }

        // display equation never split even when long
        let eq = format!("$$ {} $$", "\\frac{a+b}{c+d} + ".repeat(80));
        let text = format!("# Eq\n{filler}\n{eq}\n{filler}\n");
        let chunks = chunk_text(&text, "markdown");
        assert!(chunks.iter().any(|c| c.text.contains(&eq)),
            "equation split across chunks");
        // long prose splits outside \frac{...} braces
        let line = format!("{} \\frac{{numerator here}}{{denominator here}} {}",
                           "word ".repeat(200), "tail ".repeat(200));
        let chunks = chunk_text(&line, "text");
        assert!(chunks.iter().any(|c| c.text.contains("\\frac{numerator here}{denominator here}")),
            "frac split: {:?}", chunks.iter().map(|c| c.text.len()).collect::<Vec<_>>());
    }

    #[test]
    fn mt1003_aggregate_regression() {
        // Aggregate-only regression on Abdullah's real calculus PDF
        // when present in the workspace; content is never printed
        // or asserted. Skips cleanly where the file is absent (CI).
        let path = concat!(env!("CARGO_MANIFEST_DIR"),
            "/../../../user/files/MT1003_MVC_Study_Material.pdf");
        let Ok(bytes) = std::fs::read(path) else {
            eprintln!("MT1003 pdf absent; aggregate regression skipped");
            return;
        };
        let report = extract_pdf_report(&bytes)
            .expect("MT1003 must extract");
        let chars = report.text.chars().count();
        let math_syms = report.text.chars()
            .filter(|c| "∫∂√∞≤≥→αβγθλμπΣ∏∇∈∉∀∃±×÷−–—".contains(*c)).count();
        let chunks = chunk_text(&report.text, "pdf");
        eprintln!(
            "MT1003 aggregate: pages={} chars={} glyphs={} unmapped={} \
             math_syms={} math_reliable={} math_uncertain={} chunks={} \
             frac={} sup={} sub={}",
            report.pages, chars, report.glyphs, report.unmapped_glyphs,
            math_syms, report.math_reliable, report.math_uncertain,
            chunks.len(), report.text.matches("\\frac{").count(),
            report.text.matches("^{").count(),
            report.text.matches("_{").count());
        eprintln!(
            "MT1003 uncertain patterns: sup_plain={} sub_plain={} frac_plain={}",
            report.text.matches("^(").count(),
            report.text.matches("_(").count(),
            report.text.matches(")/(").count());
        assert!(report.pages >= 40, "pages={}", report.pages);
        assert!(chars > 60_000, "chars={chars}");
        assert!(report.unmapped_ratio() < 0.02,
            "unmapped ratio {:.4}", report.unmapped_ratio());
        assert!(!report.text.contains('\u{FFFD}'));
        assert!(report.text.chars().all(|c| !c.is_control() || c == '\n'));
        assert!(math_syms > 1_000, "math_syms={math_syms}");
        // layout reconstruction must actually fire on real math
        assert!(report.math_reliable > 100,
            "math_reliable={}", report.math_reliable);
        assert!(!chunks.is_empty());
        // preservation: chunking keeps (nearly) every character
        let chunk_chars: usize = chunks.iter().map(|c| c.text.len()).sum();
        assert!(chunk_chars as f64 > 0.9 * report.text.len() as f64,
            "chunk_chars={chunk_chars} text_len={}", report.text.len());
    }

}
