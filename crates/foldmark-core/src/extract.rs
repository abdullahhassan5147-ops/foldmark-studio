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
///
/// C3 masking boundary: EVERY warning and error leaving extraction
/// is masked here — ZIP entry names, source paths and labels inside
/// warning text are secret-bearing surfaces exactly like body text.
/// Masking only at emission missed persisted index warnings.
pub fn extract_text_with_warnings(kind: &str, path: &str, bytes: &[u8])
    -> Result<(String, Vec<String>), String>
{
    match extract_text_with_warnings_inner(kind, path, bytes) {
        Ok((text, warnings)) => {
            let mut warnings: Vec<String> = warnings.iter()
                .map(|w| mask_secrets(w)).collect();
            for w in mask_warnings(&text) {
                if !warnings.contains(&w) { warnings.push(w); }
            }
            Ok((text, warnings))
        }
        Err(e) => Err(mask_secrets(&e)),
    }
}

fn extract_text_with_warnings_inner(kind: &str, path: &str, bytes: &[u8])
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
    // B-1: ZIP kinds report partial loss as warnings here; the
    // warning-less extract_text() turns the same condition into an
    // Err, so no API returns silently-incomplete text as success.
    let (text, mut warnings) = match kind {
        "document" => extract_office_warn(bytes, &["word/document.xml", "content.xml"])?,
        "slides" => extract_slides_warn(bytes)?,
        "spreadsheet" => extract_spreadsheet_warn(bytes)?,
        "ebook" => extract_epub_warn(bytes)?,
        _ => (extract_text(kind, path, bytes)?, Vec::new()),
    };
    // B6 + residual scope: code/diagram/data/table/markdown/text
    // whitespace is semantics (Python indentation, YAML nesting, CSV
    // columns, markdown code fences, preformatted text). One garbage
    // char must not switch the whole file to whitespace-collapsing
    // sanitise. Extracted kinds (Office/PDF/HTML/email) keep the
    // collapsing normaliser: their extractors already normalised
    // layout, so there is no source whitespace left to preserve.
    let (cleaned, removed) = if matches!(kind,
        "code" | "diagram" | "data" | "table" | "markdown" | "text") {
        sanitize_preserving_whitespace(&text)
    } else {
        sanitize_extracted_text(&text)
    };
    if removed > 0 {
        warnings.push(format!(
            "removed {removed} replacement/control/private-use characters from extracted text"));
    }
    // only use the sanitised form when it actually removed garbage,
    // so code/data files keep their exact whitespace otherwise
    Ok((if removed > 0 { cleaned } else { text }, warnings))
}

pub fn extract_text(kind: &str, path: &str, bytes: &[u8]) -> Result<String, String> {
    // Warning-less API: ANY extraction warning (ZIP partial loss,
    // PDF fallback/unmapped glyphs/truncated OCR, image
    // metadata-only/ocr_timeout, removed garbage) becomes an Err.
    // Returning the text as plain success silently presented
    // incomplete extraction as complete on pdf/image kinds (B1-c);
    // callers that can surface warnings use
    // extract_text_with_warnings instead.
    match kind {
        "pdf" | "document" | "slides" | "spreadsheet" | "ebook" | "image" => {
            let (text, warnings) = extract_text_with_warnings(kind, path, bytes)?;
            if warnings.is_empty() {
                Ok(text)
            } else {
                Err(format!(
                    "extraction incomplete for {}: {}",
                    mask_secrets(path.rsplit(['/', '\\']).next().unwrap_or(path)),
                    warnings.join("; ")))
            }
        }
        "html" => Ok(strip_html(&lossy(bytes))),
        "email" => Ok(extract_email(&lossy(bytes))),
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

// NOTE: no warning-less extract_pdf(): it dropped report warnings
// silently. Callers use extract_pdf_report /
// extract_text_with_warnings so degradation is always named.

/// Error string that keeps loud warnings attached (B-3): an Err path
/// must not discard ocr:truncated-pages / ocr:timeout evidence.
fn join_warnings(base: String, warnings: &[String]) -> String {
    if warnings.is_empty() { base }
    else { format!("{base} [{}]", warnings.join("; ")) }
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

/// Name PDF content classes this extractor does not read, so a
/// form value / annotation / attachment / hidden layer is never
/// silently absent (or silently present) behind a Complete label.
/// Detection scans object dictionaries and decoded content
/// streams; content hidden inside compressed object streams can
/// evade it — that residual is stated in the ship notes.
fn pdf_scope_warnings(bytes: &[u8], objects: &HashMap<u32, PdfObject>) -> Vec<String> {
    let mut out = Vec::new();
    let dict_has = |needle: &str| objects.values().any(|o| o.dict.contains(needle));
    if contains_bytes(bytes, b"/Encrypt") {
        out.push("pdf: document is encrypted (/Encrypt); extracted text may be incomplete or unreadable".into());
    }
    if dict_has("/AcroForm") {
        out.push("pdf: AcroForm field values are NOT in the extracted text".into());
    }
    if dict_has("/Annots") {
        out.push("pdf: annotations/comments are NOT in the extracted text".into());
    }
    if dict_has("/EmbeddedFiles") || dict_has("/Type /EmbeddedFile") {
        out.push("pdf: embedded file attachments are NOT in the extracted text".into());
    }
    if dict_has("/Type /OCG") || dict_has("/OCProperties") {
        out.push("pdf: optional-content (layer) text may be hidden in the rendered document but is included above; visibility was not evaluated".into());
    }
    let mut white = false;
    let mut tiny = false;
    let mut filled_rect = false;
    for obj in objects.values() {
        let Some(stream) = &obj.stream else { continue };
        let text = String::from_utf8_lossy(stream);
        if text.contains("1 1 1 rg") && (text.contains(" Tj") || text.contains(" TJ")) {
            white = true;
        }
        if text.contains("0 0 0 rg") && text.contains(" re f") {
            filled_rect = true;
        }
        for part in text.split(" Tf") {
            if let Some(size) = part.split_whitespace().last()
                .and_then(|v| v.parse::<f64>().ok()) {
                if size > 0.0 && size <= 2.0 { tiny = true; }
            }
        }
    }
    if white {
        out.push("pdf: white-on-white (invisible) text is included above; it may not be visible in the rendered document".into());
    }
    if tiny {
        out.push("pdf: text set at <=2pt (effectively invisible) is included above".into());
    }
    if filled_rect {
        out.push("pdf: filled rectangle(s) may redact live text; extracted text may include content hidden under a redaction box".into());
    }
    out
}

/// Does this page draw an image XObject? (hybrid scanned page
/// detection: text-layer cover + scanned pages were silent.)
fn page_has_image(objects: &HashMap<u32, PdfObject>, page: &PdfObject)
    -> bool
{
    // refs named in the page dict (Resources/XObject inline) and
    // in a referenced Resources object
    let mut dicts: Vec<&str> = vec![page.dict.as_str()];
    if let Some(res_ref) = dict_ref(&page.dict, "/Resources") {
        if let Some(res) = objects.get(&res_ref) {
            dicts.push(res.dict.as_str());
        }
    }
    if let Some(parent_ref) = dict_ref(&page.dict, "/Parent") {
        if let Some(parent) = objects.get(&parent_ref) {
            dicts.push(parent.dict.as_str());
        }
    }
    for dict in dicts {
        if !dict.contains("/XObject") { continue; }
        // every "n g R" ref in the dict: image subtype wins
        let toks: Vec<&str> = dict.split_whitespace().collect();
        for w in toks.windows(3) {
            if w[2].starts_with('R') {
                if let Ok(num) = w[0].trim_start_matches(['<', '['])
                    .parse::<u32>() {
                    if let Some(obj) = objects.get(&num) {
                        if obj.dict.contains("/Subtype /Image")
                            || obj.dict.contains("/Subtype/Image") {
                            return true;
                        }
                    }
                }
            }
        }
    }
    // content stream paints an XObject (Do) and doc has images
    let paints = content_refs(&page.dict).iter()
        .filter_map(|r| objects.get(r))
        .filter_map(|o| o.stream.as_ref())
        .any(|s| contains_bytes(s, b" Do"));
    paints && objects.values().any(|o|
        o.dict.contains("/Subtype /Image")
        || o.dict.contains("/Subtype/Image"))
}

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
        let mut scanned_pages: Vec<usize> = Vec::new();
        for (page_idx, page) in ordered.iter().enumerate() {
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
            if text.trim().len() < 20 && page_has_image(&objects, page) {
                scanned_pages.push(page_idx + 1);
            }
            page_texts.push(text);
        }
        // Hybrid PDF (wave2): some pages scanned, some text. The
        // scanned pages were never OCR'd and never warned about.
        if !scanned_pages.is_empty()
            && page_texts.iter().any(|t| t.trim().len() >= 20) {
            let list = scanned_pages.iter().take(20)
                .map(|n| n.to_string()).collect::<Vec<_>>().join(", ");
            result.warnings.push(format!(
                "pdf: hybrid document: page(s) {list} of {} have no \
                 text layer but contain image(s) (scanned/image-only); \
                 that content was NOT OCR'd and is NOT in the \
                 extracted text",
                result.pages));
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
    result.warnings.extend(pdf_scope_warnings(bytes, &objects));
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
            let (ocr_text, ocr_warn) = ocr_scanned_pdf(bytes);
            if let Some(w) = ocr_warn { result.warnings.push(w); }
            if let Some(text) = ocr_text {
                result.text = sanitize_extracted_text(&text).0;
                result.warnings.push("pdf: text from local OCR (no text layer)".into());
                return Ok(result);
            }
        }
        // B-3: warnings (incl. ocr:truncated-pages / ocr:timeout)
        // must survive into the Err, not die with `result`.
        let base = if !ocr_enabled() {
            // Not "OCR found nothing": OCR never ran (residual
            // mislabel). Named ocr_disabled: so indexing treats it
            // as retryable, not permanently skipped.
            "ocr_disabled: scanned PDF NOT indexed — OCR disabled via FOLDMARK_OCR=0".to_string()
        } else if result.warnings.iter().any(|w| w.contains("ocr:timeout")
            || w.contains("ocr:deadline-exceeded")) {
            // Named ocr_timeout: so indexing retries after the
            // transient hang instead of remembering it as skipped.
            "ocr_timeout: scanned PDF NOT indexed — local OCR exceeded its time budget and was killed".to_string()
        } else if ocr_status() == "missing" {
            "ocr_missing: scanned PDF NOT indexed — tesseract not installed (also needs poppler-utils pdftoppm)".to_string()
        } else {
            "pdf: no extractable text (scanned PDF; local OCR found nothing usable)".to_string()
        };
        return Err(join_warnings(base, &result.warnings));
    }
    if result.unmapped_ratio() > 0.25 || (alnum as f64 / total as f64) < 0.25 {
        // Loud refusal: returning this as "converted" would poison
        // every downstream package with silent symbol loss.
        if ocr_enabled() {
            let (ocr_text, ocr_warn) = ocr_scanned_pdf(bytes);
            if let Some(w) = ocr_warn { result.warnings.push(w); }
            if let Some(text) = ocr_text {
                result.text = sanitize_extracted_text(&text).0;
                result.warnings.push(format!(
                    "pdf: text layer unreliable ({:.0}% glyphs unmapped); used local OCR instead",
                    result.unmapped_ratio() * 100.0));
                return Ok(result);
            }
        }
        return Err(join_warnings(format!(
            "pdf extraction unreliable: {:.0}% of glyphs have no Unicode mapping \
             ({} of {}); refusing to return garbage — install poppler-utils + \
             tesseract for local OCR, or convert with a tool that reads ToUnicode",
            result.unmapped_ratio() * 100.0,
            result.unmapped_glyphs, result.glyphs), &result.warnings));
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
                // bidi overrides/isolates (U+202A-202E, U+2066-2069)
                // reorder displayed text vs logical order: a dose
                // can read reversed. Strip + count like controls.
                c if ('\u{202a}'..='\u{202e}').contains(&c)
                    || ('\u{2066}'..='\u{2069}').contains(&c) => removed += 1,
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

/// Garbage-only sanitise: remove U+FFFD / control (except \n, \t, \r) /
/// private-use chars and change NOTHING else — whitespace, blank lines
/// and indentation are byte-preserved (B6 invariant for code/data).
pub fn sanitize_preserving_whitespace(text: &str) -> (String, usize) {
    let mut removed = 0usize;
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{FFFD}' => removed += 1,
            c if ('\u{202a}'..='\u{202e}').contains(&c)
                || ('\u{2066}'..='\u{2069}').contains(&c) => removed += 1,
            c if ('\u{E000}'..='\u{F8FF}').contains(&c) => removed += 1,
            c if c.is_control() && c != '\t' && c != '\n' && c != '\r' => removed += 1,
            c => out.push(c),
        }
    }
    (out, removed)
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


// Windows job-object tree kill (std-only FFI, no windows crate):
// assign the OCR child to a job with KILL_ON_JOB_CLOSE; children
// it spawns inherit job membership, so TerminateJobObject (or
// dropping the handle) kills the whole tree even after the leader
// exits — taskkill /T by dead PID cannot. Compile-checked for
// x86_64-pc-windows-gnu; NOT run on Windows in this environment
// (residual: Latitude verification owed).
#[cfg(windows)]
mod win_job {
    use std::os::windows::io::AsRawHandle;
    type Handle = isize;
    #[repr(C)]
    struct JobObjectBasicLimitInformation {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }
    #[repr(C)]
    struct IoCounters {
        read_operation_count: u64,
        write_operation_count: u64,
        other_operation_count: u64,
        read_transfer_count: u64,
        write_transfer_count: u64,
        other_transfer_count: u64,
    }
    #[repr(C)]
    struct JobObjectExtendedLimitInformation {
        basic: JobObjectBasicLimitInformation,
        io_info: IoCounters,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;
    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: i32 = 9;
    extern "system" {
        fn CreateJobObjectW(attrs: *const core::ffi::c_void,
                            name: *const u16) -> Handle;
        fn SetInformationJobObject(job: Handle, class: i32,
            info: *const core::ffi::c_void, len: u32) -> i32;
        fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
        fn TerminateJobObject(job: Handle, exit_code: u32) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
    }
    pub struct Job(Handle);
    impl Job {
        pub fn assign(child: &std::process::Child) -> Option<Job> {
            unsafe {
                let job = CreateJobObjectW(core::ptr::null(),
                                           core::ptr::null());
                if job == 0 { return None; }
                let mut info: JobObjectExtendedLimitInformation =
                    core::mem::zeroed();
                info.basic.limit_flags =
                    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok = SetInformationJobObject(
                    job, JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                    &info as *const _ as *const core::ffi::c_void,
                    core::mem::size_of::<JobObjectExtendedLimitInformation>()
                        as u32);
                let assigned = ok != 0 && AssignProcessToJobObject(
                    job, child.as_raw_handle() as Handle) != 0;
                if assigned {
                    Some(Job(job))
                } else {
                    CloseHandle(job);
                    None
                }
            }
        }
        pub fn terminate(&self) {
            unsafe { TerminateJobObject(self.0, 1); }
        }
    }
    impl Drop for Job {
        fn drop(&mut self) {
            // KILL_ON_JOB_CLOSE: closing reaps any survivors.
            unsafe { CloseHandle(self.0); }
        }
    }
}

/// Spawn an OCR subprocess in its own process group (Unix) so the
/// deadline can kill the whole TREE, not just the child: a wrapper
/// that backgrounds a grandchild holding stdout/CPU survived
/// child.kill() (caller was bounded, grandchild was not).
/// Windows tree kill is by PID (taskkill /T), no group needed.
#[cfg(windows)]
type OcrJob = win_job::Job;
#[cfg(not(windows))]
type OcrJob = ();

/// OCR subprocess + tree-kill handle. Spawn ONLY via spawn_ocr_child
/// so the deadline can kill the whole tree on every platform.
struct OcrChild {
    child: std::process::Child,
    own_group: bool,
    job: Option<OcrJob>,
}

fn spawn_ocr_child(cmd: &mut std::process::Command)
    -> std::io::Result<OcrChild>
{
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let child = cmd.spawn()?;
    #[cfg(windows)]
    let job = win_job::Job::assign(&child);
    #[cfg(not(windows))]
    let job: Option<OcrJob> = None;
    Ok(OcrChild { child, own_group: cfg!(unix), job })
}

/// Kill child + descendants. Unix: if the child leads its own
/// process group (spawn_ocr_child guarantees it; verified via
/// /proc where available so we can never signal our own group),
/// SIGKILL the group via the POSIX `kill` utility (the core crate
/// has zero dependencies; no libc). Fallback: enumerate descendants
/// from /proc (Linux) or pgrep -P (macOS), kill deepest-first,
/// then the child. Windows: taskkill /T /F by PID.
/// Residual: a grandchild that setsid()/double-forks into a new
/// group/session escapes the group kill; the caller deadline still
/// bounds waiting (no pipe block), it just cannot reap escapees.
/// Block SIGPIPE in the current thread (Unix). The binary resets
/// SIGPIPE to default so `foldmark ... | head` exits quietly, but
/// that made the OCR stdin writer thread kill the whole process
/// (rc141, silent) when tesseract exited early on a large image
/// (C6). With the signal blocked in the writer thread, write()
/// returns EPIPE and BrokenPipe is handled as a loud OCR failure.
#[cfg(unix)]
fn block_sigpipe_current_thread() {
    extern "C" {
        fn sigemptyset(set: *mut u8) -> i32;
        fn sigaddset(set: *mut u8, signum: i32) -> i32;
        fn pthread_sigmask(how: i32, set: *const u8,
                           oldset: *mut u8) -> i32;
    }
    const SIGPIPE: i32 = 13;
    const SIG_BLOCK: i32 = 0;
    let mut set = [0u8; 128]; // glibc/musl sigset_t
    unsafe {
        sigemptyset(set.as_mut_ptr());
        sigaddset(set.as_mut_ptr(), SIGPIPE);
        pthread_sigmask(SIG_BLOCK, set.as_ptr(), std::ptr::null_mut());
    }
}

/// PIDs holding the given pipe inode open (Linux /proc scan),
/// excluding this process. A setsid orphan holding OCR stdout
/// escapes group+ppid kills but cannot hide its pipe fd (C6).
#[cfg(unix)]
fn pipe_holder_pids(inode: u64) -> Vec<u32> {
    let want = format!("pipe:[{inode}]");
    let me = std::process::id();
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/proc") {
        for e in entries.flatten() {
            let Some(pid) = e.file_name().to_str()
                .and_then(|n| n.parse::<u32>().ok()) else { continue };
            if pid == me { continue; }
            if let Ok(fds) = std::fs::read_dir(e.path().join("fd")) {
                for fd in fds.flatten() {
                    if let Ok(target) = std::fs::read_link(fd.path()) {
                        if target.to_string_lossy() == want {
                            out.push(pid);
                            break;
                        }
                    }
                }
            }
        }
    }
    out
}

#[cfg(unix)]
fn proc_starttime(pid: u32) -> u64 {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()
        .and_then(|stat| stat.rsplit(')').next()
            .and_then(|r| r.split_whitespace().nth(19))
            .and_then(|v| v.parse::<u64>().ok()))
        .unwrap_or(0)
}

fn kill_process_tree(child: &mut std::process::Child, own_group: bool,
                     job: &Option<OcrJob>,
                     recorded: &[(u32, u64)],
                     stdout_pipe_inode: Option<u64>) {
    #[cfg(not(windows))]
    let _ = job;
    #[cfg(windows)]
    let _ = (own_group, recorded, stdout_pipe_inode);
    #[cfg(windows)]
    {
        if let Some(job) = job {
            job.terminate();
            let _ = child.kill();
            return;
        }
        let pid = child.id().to_string();
        if let Ok(mut tk) = std::process::Command::new("taskkill")
            .args(["/PID", &pid, "/T", "/F"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            // taskkill itself must not hang the deadline path.
            for _ in 0..50 {
                match tk.try_wait() {
                    Ok(Some(_)) | Err(_) => break,
                    Ok(None) => std::thread::sleep(
                        std::time::Duration::from_millis(20)),
                }
            }
            let _ = tk.kill();
            let _ = tk.wait();
        }
        let _ = child.kill();
    }
    #[cfg(unix)]
    {
        let pid = child.id();
        // Direct kill(2) FFI (std-only, no libc crate): shelling to
        // the `kill` utility with a negative pgid measured
        // unreliable in this environment (rc=0, grandchild lived).
        extern "C" { fn kill(pid: i32, sig: i32) -> i32; }
        const SIGKILL: i32 = 9;
        // Descendants first, while the leader may still be alive:
        // a setsid() grandchild escapes the process GROUP but is
        // still a ppid descendant until reparented, so enumerating
        // the tree before killing the leader catches it. After the
        // leader exits (drain path) ppid links are gone and only
        // the group kill remains — setsid+drain is the documented
        // residual; the caller deadline still bounds waiting.
        for desc in descendant_pids(pid) {
            unsafe { kill(desc as i32, SIGKILL); }
        }
        // Recorded descendants (seen while leader lived) and pipe
        // holders (setsid orphans holding stdout): kill both,
        // verifying starttime against PID reuse where available.
        for &(desc, start) in recorded {
            if start == 0 || proc_starttime(desc) == start {
                unsafe { kill(desc as i32, SIGKILL); }
            }
        }
        if let Some(inode) = stdout_pipe_inode {
            for holder in pipe_holder_pids(inode) {
                unsafe { kill(holder as i32, SIGKILL); }
            }
        }
        if own_group {
            // spawn_ocr_child set process_group(0): pid IS the pgid,
            // even if the leader already exited.
            unsafe { kill(-(pid as i32), SIGKILL); }
        }
        let _ = child.kill();
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (own_group, job, recorded, stdout_pipe_inode);
        let _ = child.kill();
    }
}

/// Descendant PIDs of `root`, deepest first (bounded: 256 pids,
/// depth 16). Linux via /proc ppid map; elsewhere via pgrep -P.
#[cfg(unix)]
fn descendant_pids(root: u32) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    let mut frontier = vec![root];
    for _ in 0..16 {
        let mut next = Vec::new();
        for parent in frontier {
            let kids: Vec<u32> = if std::path::Path::new("/proc").exists() {
                let mut v = Vec::new();
                if let Ok(entries) = std::fs::read_dir("/proc") {
                    for e in entries.flatten() {
                        let name = e.file_name();
                        let Some(pid) = name.to_str()
                            .and_then(|s| s.parse::<u32>().ok()) else {
                            continue;
                        };
                        if let Ok(stat) = std::fs::read_to_string(
                            e.path().join("stat")) {
                            let ppid = stat.rsplit(')').next()
                                .and_then(|r| r.split_whitespace().nth(1))
                                .and_then(|s| s.parse::<u32>().ok());
                            if ppid == Some(parent) { v.push(pid); }
                        }
                    }
                }
                v
            } else {
                std::process::Command::new("pgrep")
                    .args(["-P", &parent.to_string()])
                    .output().ok()
                    .map(|o| String::from_utf8_lossy(&o.stdout)
                        .split_whitespace()
                        .filter_map(|s| s.parse::<u32>().ok())
                        .collect())
                    .unwrap_or_default()
            };
            for k in kids {
                if out.len() < 256 && !out.contains(&k) {
                    out.push(k);
                    next.push(k);
                }
            }
        }
        if next.is_empty() { break; }
        frontier = next;
    }
    out.reverse();
    out
}

/// Hard timeout for OCR subprocesses (B7): a crafted image/PDF or a
/// tesseract pathology must not hang indexing forever. Stdin is
/// written and stdout drained on threads (write-then-wait deadlocks
/// when output fills the pipe); stdout is capped; on timeout the
/// child is killed and None returned (loud upstream, never partial).

/// OCR helpers have no legitimate need to spawn a new session.
/// A descendant that setsid()s has escaped the process group, so
/// the deadline group-kill would miss it (and it could act long
/// before the deadline). Reap such descendants on sight while the
/// leader is alive and they are still enumerable via /proc.
#[cfg(unix)]
fn reap_escaped_descendants(leader: u32) {
    fn session_of(pid: u32) -> Option<u32> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let rest = stat.rsplit(')').next()?;
        // fields after comm: state ppid pgrp session ...
        rest.split_whitespace().nth(3).and_then(|v| v.parse().ok())
    }
    let Some(leader_session) = session_of(leader) else { return };
    for pid in descendant_pids(leader) {
        let session = session_of(pid);
        if session.is_some() && session != Some(leader_session) {
            extern "C" { fn kill(pid: i32, sig: i32) -> i32; }
            unsafe { kill(pid as i32, 9); }
        }
    }
}

fn run_child_timeout(oc: OcrChild,
                     stdin_bytes: Option<Vec<u8>>,
                     timeout: std::time::Duration)
    -> Option<(std::process::ExitStatus, Vec<u8>)>
{
    use std::io::{Read, Write};
    let OcrChild { mut child, own_group, job } = oc;
    // Reader/writer report over channels so the caller can bound
    // waiting for them by the same deadline: joining them unbounded
    // let a grandchild inheriting stdout (child exits 0 at once,
    // `sleep 3600 &`) block the caller for the grandchild's whole
    // life, bypassing the deadline on the success path (B3-a).
    // On expiry the threads are detached; they end when the pipe
    // closes. The return is always deadline-bounded.
    // Stdout pipe inode (Linux): lets the kill path find setsid
    // orphans holding the pipe after the leader exits (C6).
    #[cfg(unix)]
    let stdout_pipe_inode: Option<u64> = {
        use std::os::unix::io::AsRawFd;
        child.stdout.as_ref().and_then(|out| {
            std::fs::read_link(format!("/proc/self/fd/{}", out.as_raw_fd()))
                .ok()
                .and_then(|t| t.to_string_lossy()
                    .strip_prefix("pipe:[")
                    .and_then(|r| r.strip_suffix(']'))
                    .and_then(|n| n.parse::<u64>().ok()))
        })
    };
    #[cfg(not(unix))]
    let stdout_pipe_inode: Option<u64> = None;
    let (writer_tx, writer_rx) = std::sync::mpsc::channel::<()>();
    let mut writer_tx = Some(writer_tx);
    let writer = stdin_bytes.map(|bytes| {
        let mut stdin = child.stdin.take();
        let writer_tx = writer_tx.take().unwrap();
        std::thread::spawn(move || {
            // C6: block SIGPIPE here so early child exit yields
            // EPIPE, not a process-killing signal (rc141).
            #[cfg(unix)]
            block_sigpipe_current_thread();
            if let Some(s) = stdin.as_mut() {
                for chunk in bytes.chunks(64 * 1024) {
                    match s.write_all(chunk) {
                        Ok(()) => {}
                        // Child exited early: loud upstream via its
                        // nonzero status, never a crash here.
                        Err(e) if e.kind()
                            == std::io::ErrorKind::BrokenPipe => break,
                        Err(_) => break,
                    }
                }
            }
            drop(stdin);
            let _ = writer_tx.send(());
        })
    });
    drop(writer_tx);
    let (reader_tx, reader_rx) = std::sync::mpsc::channel::<Vec<u8>>();
    let mut reader_tx = Some(reader_tx);
    let reader = child.stdout.take().map(|mut stdout| {
        let reader_tx = reader_tx.take().unwrap();
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                match stdout.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if buf.len() < 4 * 1024 * 1024 {
                            let take = n.min(4 * 1024 * 1024 - buf.len());
                            buf.extend_from_slice(&chunk[..take]);
                        }
                    }
                }
            }
            let _ = reader_tx.send(buf);
        })
    });
    drop(reader_tx);
    let deadline = std::time::Instant::now() + timeout;
    // Descendants recorded while the leader lives: after it exits
    // they reparent and ppid enumeration loses them (C6 orphan).
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut recorded: Vec<(u32, u64)> = Vec::new();
    let status = loop {
        #[cfg(unix)]
        {
            for pid in descendant_pids(child.id()) {
                if !recorded.iter().any(|&(p, _)| p == pid) {
                    recorded.push((pid, proc_starttime(pid)));
                }
            }
            reap_escaped_descendants(child.id());
        }
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    kill_process_tree(&mut child, own_group, &job,
                                      &recorded, stdout_pipe_inode);
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(_) => {
                kill_process_tree(&mut child, own_group, &job,
                                  &recorded, stdout_pipe_inode);
                break None;
            }
        }
    };
    // On timeout do NOT wait for reader/writer: a grandchild
    // inheriting the pipe (sh -> sleep) would block for its whole
    // life, defeating the deadline (B7). The same bound applies on
    // the SUCCESS path (B3-a): child exited 0 but a backgrounded
    // grandchild holds stdout open — waiting for EOF unbounded
    // measured 8.01 s against a claimed 5 s bound. Wait only until
    // the deadline; expiry is a timeout (None), never partial
    // output presented as complete.
    if status.is_none() { return None; } // tree already killed
    // 250 ms drain grace past the deadline so a child that exits
    // just inside it is not failed while its already-written output
    // is still being read; total bound is deadline + 250 ms.
    // Child has exited: its own output is already in the pipe.
    // Waiting until the full attempt deadline for EOF lets a
    // pipe-holding grandchild stretch a finished run to the whole
    // deadline (measured: 60 s attempt vs harness bound). 2 s
    // drain grace, then tree-kill + timeout label.
    let drain_deadline = deadline.min(
        std::time::Instant::now() + std::time::Duration::from_secs(2));
    if writer.is_some() {
        let remaining = drain_deadline
            .saturating_duration_since(std::time::Instant::now());
        match writer_rx.recv_timeout(remaining) {
            Ok(()) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                kill_process_tree(&mut child, own_group, &job,
                                  &recorded, stdout_pipe_inode);
                return None;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {}
        }
    }
    let out = if reader.is_some() {
        let remaining = drain_deadline
            .saturating_duration_since(std::time::Instant::now());
        match reader_rx.recv_timeout(remaining) {
            Ok(buf) => buf,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                // Grandchild holding stdout past the deadline:
                // kill the tree, label timeout, never partial.
                kill_process_tree(&mut child, own_group, &job,
                                  &recorded, stdout_pipe_inode);
                return None;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Vec::new(),
        }
    } else { Vec::new() };
    // Success: reap any descendant the OCR helper left behind
    // (it has no legitimate reason to daemonize); job drop on
    // Windows does the same via KILL_ON_JOB_CLOSE.
    kill_process_tree(&mut child, own_group, &job,
                                  &recorded, stdout_pipe_inode);
    status.map(|st| (st, out))
}

/// RAII private OCR temp dir: unpredictable name from the OS CSPRNG,
/// created exclusively (create_dir fails on a pre-planted path or
/// symlink instead of following it), owner-only on Unix, removed on
/// every exit path including early returns (B7).
struct OcrTempDir(std::path::PathBuf);
impl Drop for OcrTempDir {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}
fn ocr_temp_dir() -> Option<OcrTempDir> {
    for _ in 0..8 {
        let rand = crate::vault::random_bytes(12).ok()?;
        let suffix: String = rand.iter().map(|b| format!("{b:02x}")).collect();
        let dir = std::env::temp_dir().join(format!("foldmark-ocr-{suffix}"));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&dir) {
            Ok(()) => return Some(OcrTempDir(dir)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return None,
        }
    }
    None
}

/// Aggregate OCR bounds (B-3 residual): per-child timeouts alone
/// allowed ~62 min worst case (120 s pdftoppm + 20 pages x 3 language
/// attempts x 60 s). One deadline now covers the whole scanned PDF;
/// a timeout aborts OCR instead of retrying languages/pages.
const OCR_PDF_DEADLINE_SECS: u64 = 300;
const OCR_IMAGE_DEADLINE_SECS: u64 = 120;
const OCR_ATTEMPT_TIMEOUT_SECS: u64 = 20; // per attempt; aggregate image/PDF deadlines above still cap total. A hung/grandchild-spawning helper must be tree-killed at a stated bound, not 60s+ of pipe-holding.
const OCR_STATUS_TIMEOUT_SECS: u64 = 5;

/// Returns (text, warning). Every failure is loud: missing pdftoppm,
/// pdftoppm/tesseract timeout, aggregate deadline, and the 20-page
/// cap (exactly 20 rendered pages may mean page 21+ was NOT read)
/// all produce a named warning the caller must surface (in Ok
/// warnings or embedded in Err via join_warnings).
fn ocr_scanned_pdf(bytes: &[u8]) -> (Option<String>, Option<String>) {
    let deadline = std::time::Instant::now()
        + std::time::Duration::from_secs(OCR_PDF_DEADLINE_SECS);
    let Some(tmp) = ocr_temp_dir() else {
        return (None, Some("ocr:temp-dir: could not create private OCR temp dir; scanned PDF NOT read".into()));
    };
    let dir = &tmp.0;
    let pdf_path = dir.join("in.pdf");
    if std::fs::write(&pdf_path, bytes).is_err() {
        return (None, Some("ocr:temp-dir: could not stage scanned PDF for OCR; NOT read".into()));
    }
    let child = spawn_ocr_child(std::process::Command::new("pdftoppm")
        .arg("-png").arg("-r").arg("200")
        .arg("-f").arg("1").arg("-l").arg("20")
        .arg(&pdf_path).arg(dir.join("page"))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null()));
    let Ok(child) = child else {
        return (None, Some("ocr_missing: pdftoppm (poppler-utils) not installed; scanned PDF NOT read".into()));
    };
    let remaining = deadline.saturating_duration_since(std::time::Instant::now());
    match run_child_timeout(child, None,
        remaining.min(std::time::Duration::from_secs(120))) {
        Some((st, _)) if st.success() => {}
        Some(_) => return (None, Some(
            "ocr:pdftoppm-failed: rendering scanned PDF pages failed; NOT read".into())),
        None => return (None, Some(
            "ocr:timeout: pdftoppm exceeded its time budget and was killed; scanned PDF NOT read".into())),
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (None, Some("ocr:temp-dir: rendered OCR pages unreadable; scanned PDF NOT read".into()));
    };
    let mut pages: Vec<_> = entries.flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().map(|e| e == "png").unwrap_or(false))
        .collect();
    pages.sort();
    let mut warnings: Vec<String> = Vec::new();
    if pages.len() >= 20 {
        warnings.push("ocr:truncated-pages: read first 20 pages; scanned PDF may have more pages that were NOT read".into());
    }
    let mut out = String::new();
    for (i, page) in pages.iter().enumerate() {
        if std::time::Instant::now() >= deadline {
            warnings.push(format!(
                "ocr:deadline-exceeded: aggregate OCR budget of {OCR_PDF_DEADLINE_SECS}s exhausted after {} of {} rendered pages; remaining pages NOT read",
                i, pages.len()));
            break;
        }
        let Ok(png) = std::fs::read(page) else {
            warnings.push(format!("ocr:page-unreadable: rendered page {} could not be read", i + 1));
            continue;
        };
        match run_ocr_outcome_deadline(&png, deadline) {
            OcrOutcome::Text(text) =>
                out.push_str(&format!("\n[page {} OCR]\n{text}\n", i + 1)),
            OcrOutcome::Timeout => {
                warnings.push(format!(
                    "ocr:timeout: tesseract exceeded its time budget on page {} and was killed; that page and later pages NOT read", i + 1));
                break;
            }
            OcrOutcome::Missing => {
                warnings.push("ocr_missing: tesseract not installed; scanned PDF NOT read".into());
                break;
            }
            OcrOutcome::TextUnreliable(text) => {
                warnings.push(format!(
                    "ocr_unreliable: page {} OCR low-confidence; text kept but unreliable", i + 1));
                out.push_str(&format!("\n[page {} OCR UNRELIABLE]\n{text}\n", i + 1));
            }
            OcrOutcome::Failed => {
                warnings.push(format!(
                    "ocr_failed: tesseract failed (nonzero exit) on page {}; that page NOT read", i + 1));
            }
            OcrOutcome::NoText => {}
            OcrOutcome::Disabled => {
                warnings.push("ocr_disabled: OCR disabled via FOLDMARK_OCR=0; scanned PDF NOT read".into());
                break;
            }
        }
    }
    let warning = if warnings.is_empty() { None }
        else { Some(warnings.join("; ")) };
    if out.trim().len() >= 20 { (Some(out), warning) } else { (None, warning) }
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

/// CRC-32 (IEEE) for ZIP entry integrity verification. A stored/
/// deflated entry whose bytes still parse but whose CRC does not
/// match is silent corruption, not content (B1-d).
fn crc32(data: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0u32; 256];
        let mut i = 0usize;
        while i < 256 {
            let mut c = i as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
                k += 1;
            }
            table[i] = c;
            i += 1;
        }
        table
    };
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = TABLE[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    !crc
}

#[derive(Clone, Debug)]
struct ZipLocal {
    name: String, flags: u16, method: u16, crc: u32,
    comp: u32, uncomp: u32, offset: usize, data_start: usize,
    extra: Vec<u8>, descriptor_crc: Option<u32>, span: Option<usize>,
}
#[derive(Clone, Debug)]
struct ZipCentral {
    name: String, flags: u16, method: u16, crc: u32,
    comp: u32, uncomp: u32, local_off: usize, extra: Vec<u8>,
    /// External attributes: high 16 bits are the Unix mode when
    /// created on Unix (symlink = 0o120000 file type).
    ext_attr: u32,
}
/// One canonical archive entry: local header and/or central record
/// matched to each other. Enumeration is the UNION of both views —
/// a central-directory-only entry, a data-descriptor final entry,
/// a truncated entry and a duplicate name are all visible here,
/// where the old local-header-only scan silently dropped them
/// (B1-a).
#[derive(Clone, Debug)]
struct ZipCanon {
    name: String,
    local: Option<ZipLocal>,
    central: Option<ZipCentral>,
}
struct ZipScan {
    entries: Vec<ZipCanon>,
    /// Archive-level problems (entry-list truncation, malformed
    /// central directory) that make enumeration itself incomplete.
    issues: Vec<String>,
    /// Library ZIP reader (native only) over a copy of the archive,
    /// opened once per scan. None on wasm32, when there is no
    /// central directory, when the library refuses the archive, or
    /// when the archive is too large to copy — those paths use the
    /// hand reader and are labelled Incomplete where unverifiable.
    #[cfg(all(not(target_arch = "wasm32"), feature = "library-zip"))]
    archive: Option<std::sync::Mutex<
        zip::ZipArchive<std::io::Cursor<Vec<u8>>>>>,
}

const MAX_ZIP_ENTRIES: usize = 20_000;

fn zip_locals(bytes: &[u8]) -> (Vec<ZipLocal>, bool) {
    let mut out: Vec<ZipLocal> = Vec::new();
    let mut overflow = false;
    let mut i = 0usize;
    while i + 30 <= bytes.len() {
        // data descriptor between entries: skip it whole
        if &bytes[i..i + 4] == b"PK\x07\x08" {
            i += 16;
            continue;
        }
        if &bytes[i..i + 4] != b"PK\x03\x04" { i += 1; continue; }
        let flags = u16::from_le_bytes([bytes[i + 6], bytes[i + 7]]);
        let method = u16::from_le_bytes([bytes[i + 8], bytes[i + 9]]);
        let crc = u32::from_le_bytes([bytes[i + 14], bytes[i + 15], bytes[i + 16], bytes[i + 17]]);
        let comp = u32::from_le_bytes([bytes[i + 18], bytes[i + 19], bytes[i + 20], bytes[i + 21]]);
        let uncomp = u32::from_le_bytes([bytes[i + 22], bytes[i + 23], bytes[i + 24], bytes[i + 25]]);
        let name_len = u16::from_le_bytes([bytes[i + 26], bytes[i + 27]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[i + 28], bytes[i + 29]]) as usize;
        let name_start = i + 30;
        let Some(extra_start) = name_start.checked_add(name_len) else { i += 1; continue };
        let Some(data_start) = extra_start.checked_add(extra_len) else { i += 1; continue };
        if data_start > bytes.len()
            || !plausible_zip_name(&bytes[name_start..extra_start]) {
            i += 1;
            continue;
        }
        if out.len() >= MAX_ZIP_ENTRIES { overflow = true; break; }
        let name = String::from_utf8_lossy(&bytes[name_start..extra_start]).into_owned();
        let mut entry = ZipLocal {
            name, flags, method, crc, comp, uncomp, offset: i, data_start,
            extra: bytes[extra_start..data_start].to_vec(),
            descriptor_crc: None, span: None,
        };
        if comp > 0 {
            entry.span = Some(comp as usize);
            out.push(entry);
            match data_start.checked_add(comp as usize) {
                Some(end) if end <= bytes.len() => i = end,
                // truncated final entry: recorded above (loud at
                // read time), nothing reliable can follow it
                _ => break,
            }
        } else {
            // Sizes deferred to a data descriptor / central dir
            // (streaming ZIP), or a genuinely empty entry. The data
            // span ends at the next structural signature; a final
            // descriptor entry has no next local header, which is
            // exactly what the old scan dropped.
            let mut next: Option<(usize, &[u8; 4])> = None;
            for sig in [b"PK\x03\x04", b"PK\x01\x02", b"PK\x05\x06", b"PK\x07\x08"] {
                if let Some(rel) = find_bytes(&bytes[data_start..], sig) {
                    let pos = data_start + rel;
                    if next.map(|(p, _)| pos < p).unwrap_or(true) {
                        next = Some((pos, sig));
                    }
                }
            }
            match next {
                Some((pos, sig)) => {
                    entry.span = Some(pos - data_start);
                    if sig == b"PK\x07\x08" && pos + 8 <= bytes.len() {
                        entry.descriptor_crc = Some(u32::from_le_bytes(
                            [bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]));
                    }
                    out.push(entry);
                    i = if sig == b"PK\x07\x08" { pos + 16 } else { pos };
                }
                None => {
                    entry.span = Some(bytes.len() - data_start);
                    out.push(entry);
                    break;
                }
            }
        }
    }
    (out, overflow)
}

fn zip_centrals(bytes: &[u8]) -> (Vec<ZipCentral>, Option<String>, bool) {
    if bytes.len() < 22 { return (Vec::new(), None, false); }
    // End Of Central Directory: last record whose comment length
    // exactly reaches EOF (a bare signature in data/comment is not
    // an EOCD).
    let search_from = bytes.len().saturating_sub(65_557);
    let mut eocd = None;
    for j in (search_from..=bytes.len() - 22).rev() {
        if &bytes[j..j + 4] == b"PK\x05\x06" {
            let comment = u16::from_le_bytes([bytes[j + 20], bytes[j + 21]]) as usize;
            if j + 22 + comment == bytes.len() { eocd = Some(j); break; }
        }
    }
    let Some(eocd) = eocd else { return (Vec::new(), None, false) };
    let count = u16::from_le_bytes([bytes[eocd + 10], bytes[eocd + 11]]) as usize;
    let cd_size = u32::from_le_bytes([bytes[eocd + 12], bytes[eocd + 13], bytes[eocd + 14], bytes[eocd + 15]]) as usize;
    let cd_off = u32::from_le_bytes([bytes[eocd + 16], bytes[eocd + 17], bytes[eocd + 18], bytes[eocd + 19]]) as usize;
    if count == 0xFFFF || cd_off == 0xFFFF_FFFF || cd_size == 0xFFFF_FFFF {
        return (Vec::new(), None, true); // ZIP64: named by zip_diagnosis
    }
    let Some(cd_end) = cd_off.checked_add(cd_size) else {
        return (Vec::new(), Some("central directory offset/size overflow".into()), true);
    };
    if cd_end > eocd {
        return (Vec::new(), Some(format!(
            "central directory [{cd_off}..{cd_end}) overlaps end-of-central-directory at {eocd}; central directory NOT trusted")), true);
    }
    let mut out = Vec::new();
    let mut i = cd_off;
    while i + 46 <= cd_end && &bytes[i..i + 4] == b"PK\x01\x02" {
        if out.len() >= MAX_ZIP_ENTRIES {
            return (out, Some(format!(
                "central directory lists more than {MAX_ZIP_ENTRIES} entries; entry list truncated, further entries NOT examined")), true);
        }
        let flags = u16::from_le_bytes([bytes[i + 8], bytes[i + 9]]);
        let method = u16::from_le_bytes([bytes[i + 10], bytes[i + 11]]);
        let crc = u32::from_le_bytes([bytes[i + 16], bytes[i + 17], bytes[i + 18], bytes[i + 19]]);
        let comp = u32::from_le_bytes([bytes[i + 20], bytes[i + 21], bytes[i + 22], bytes[i + 23]]);
        let uncomp = u32::from_le_bytes([bytes[i + 24], bytes[i + 25], bytes[i + 26], bytes[i + 27]]);
        let name_len = u16::from_le_bytes([bytes[i + 28], bytes[i + 29]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[i + 30], bytes[i + 31]]) as usize;
        let comment_len = u16::from_le_bytes([bytes[i + 32], bytes[i + 33]]) as usize;
        let ext_attr = u32::from_le_bytes([bytes[i + 38], bytes[i + 39], bytes[i + 40], bytes[i + 41]]);
        let local_off = u32::from_le_bytes([bytes[i + 42], bytes[i + 43], bytes[i + 44], bytes[i + 45]]) as usize;
        let name_start = i + 46;
        let Some(extra_start) = name_start.checked_add(name_len) else { break };
        let Some(next) = extra_start.checked_add(extra_len + comment_len) else { break };
        if next > cd_end { break; }
        if plausible_zip_name(&bytes[name_start..extra_start]) {
            out.push(ZipCentral {
                name: String::from_utf8_lossy(&bytes[name_start..extra_start]).into_owned(),
                flags, method, crc, comp, uncomp, local_off, ext_attr,
                extra: bytes[extra_start..extra_start + extra_len].to_vec(),
            });
        }
        i = next;
    }
    let malformed = if out.len() != count {
        Some(format!(
            "central directory declares {count} entries but {} could be parsed; enumeration may be incomplete",
            out.len()))
    } else { None };
    (out, malformed, true)
}

fn zip_scan(bytes: &[u8]) -> ZipScan {
    let (locals, overflow) = zip_locals(bytes);
    let (centrals, malformed, has_eocd) = zip_centrals(bytes);
    let has_central = has_eocd && malformed.is_none();
    let mut issues = Vec::new();
    if overflow {
        issues.push(format!(
            "archive entry list truncated at {MAX_ZIP_ENTRIES} local entries; further entries were NOT examined"));
    }
    if let Some(m) = malformed { issues.push(m); }
    // Reconciliation: local-only beside a central directory, and
    // no central directory at all, are unverifiable enumeration.
    // Both were silent Complete before (DESIGN-LOSS-LEDGER-A §0.4):
    // a truncated/streaming-unfinished archive read as success.
    if !locals.is_empty() && !has_eocd {
        issues.push(format!(
            "zip:no-central-directory: archive has no central directory (truncated or unfinished streaming ZIP); {} local entr{} read unverified and enumeration is INCOMPLETE",
            locals.len(), if locals.len() == 1 { "y" } else { "ies" }));
    }
    let mut used = vec![false; locals.len()];
    let mut entries: Vec<ZipCanon> = Vec::new();
    for c in centrals {
        // Match the central record to its local header: by offset
        // first, then by name+size/crc for writers that record a
        // bogus offset. Unmatched locals remain as their own
        // entries, which is how duplicates become visible.
        let by_offset = locals.iter().enumerate()
            .find(|(idx, l)| !used[*idx] && l.offset == c.local_off)
            .map(|(idx, _)| idx);
        let matched = by_offset.or_else(|| locals.iter().enumerate()
            .find(|(idx, l)| !used[*idx] && l.name == c.name
                && (l.comp == c.comp || l.crc == c.crc || l.comp == 0))
            .map(|(idx, _)| idx));
        let local = matched.map(|idx| { used[idx] = true; locals[idx].clone() });
        entries.push(ZipCanon { name: c.name.clone(), local, central: Some(c) });
    }
    let mut local_only: Vec<String> = Vec::new();
    for (idx, l) in locals.into_iter().enumerate() {
        if !used[idx] {
            if has_central { local_only.push(l.name.clone()); }
            entries.push(ZipCanon { name: l.name.clone(), local: Some(l), central: None });
        }
    }
    for name in local_only.iter().take(20) {
        issues.push(format!(
            "zip:local-only: entry {name} has a local header but no central-directory record; read unverified, enumeration INCOMPLETE"));
    }
    if local_only.len() > 20 {
        issues.push(format!(
            "zip:local-only: (+{} more local-only entries; {} total)",
            local_only.len() - 20, local_only.len()));
    }
    // Library data path: open once per scan (native only, bounded
    // copy). Failure to open a central-directory archive is itself
    // named: hand recovery may still extract, never as Complete.
    #[cfg(all(not(target_arch = "wasm32"), feature = "library-zip"))]
    let archive = if has_central && bytes.len() <= 64 * 1024 * 1024 {
        match zip::ZipArchive::new(std::io::Cursor::new(bytes.to_vec())) {
            Ok(a) => Some(std::sync::Mutex::new(a)),
            Err(e) => {
                issues.push(format!(
                    "zip:library-open-failed: maintained ZIP reader refused the central directory ({e}); entries read by fallback scan unverified, enumeration INCOMPLETE"));
                None
            }
        }
    } else { None };
    ZipScan {
        entries, issues,
        #[cfg(all(not(target_arch = "wasm32"), feature = "library-zip"))]
        archive,
    }
}

/// List (name, method, data start, compressed size, declared
/// uncompressed size) for entries with a local header. Sizes come
/// from the central directory when the local header defers to a
/// data descriptor. Canonical enumeration for content decisions is
/// `zip_scan` (union of local + central); this list alone must not
/// be used to decide what an archive contains.
pub fn zip_entries(bytes: &[u8]) -> Vec<(String, u16, usize, usize, usize)> {
    zip_scan(bytes).entries.into_iter().filter_map(|e| {
        let l = e.local?;
        let size = e.central.as_ref().map(|c| c.comp as usize)
            .filter(|&n| n > 0 || l.comp == 0)
            .unwrap_or_else(|| if l.comp > 0 { l.comp as usize } else { l.span.unwrap_or(0) });
        let uncomp = e.central.as_ref().map(|c| c.uncomp as usize)
            .unwrap_or(l.uncomp as usize);
        Some((e.name, l.method, l.data_start, size, uncomp))
    }).collect()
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

/// One header's refusal reason, if any (shared by whole-archive and
/// per-entry diagnosis so they can never disagree).
fn zip_header_diagnosis(name: &str, flags: u16, method: u16,
                        comp: u32, uncomp: u32, extra: &[u8])
    -> Option<String>
{
    if flags & 0x0001 != 0 {
        return Some(format!("zip:encrypted: entry {name} is encrypted; Foldmark cannot read encrypted Office/ZIP entries"));
    }
    if comp == 0xFFFF_FFFF || uncomp == 0xFFFF_FFFF {
        return Some(format!("zip:zip64-unsupported: entry {name} uses ZIP64 sizes; re-save without ZIP64 or extract with a ZIP64 tool"));
    }
    let mut e = 0usize;
    while e + 4 <= extra.len() {
        let id = u16::from_le_bytes([extra[e], extra[e + 1]]);
        let len = u16::from_le_bytes([extra[e + 2], extra[e + 3]]) as usize;
        if id == 0x0001 {
            return Some(format!("zip:zip64-unsupported: entry {name} carries a ZIP64 extra field; re-save without ZIP64 or extract with a ZIP64 tool"));
        }
        e += 4 + len;
    }
    if method != 0 && method != 8 {
        return Some(format!("zip:unsupported-method-{method}: entry {name} uses compression method {method} (only stored/deflate are supported); re-save with standard compression"));
    }
    None
}

/// Plausible entry name: bounds zip_diagnosis false positives from
/// PK signatures embedded in stored entry data (the following bytes
/// are then data, not a header). A crafted stored payload mimicking
/// a full plausible header can still false-positive; that residual
/// is why partial-loss warnings are scoped to expected content
/// entries (below), never to arbitrary archive members.
fn plausible_zip_name(name: &[u8]) -> bool {
    !name.is_empty() && name.len() <= 1024
        && name.iter().all(|&b| (0x20..=0x7e).contains(&b) || b >= 0x80)
}

/// Validated ZIP64 end-of-central-directory: a locator (PK0607)
/// whose offset actually points at a ZIP64 EOCD record (PK0606), or
/// a PK0606 with a sane size field. Bare signatures inside stored
/// data or an archive comment do not count (false-positive bound).
fn zip64_eocd_present(bytes: &[u8]) -> bool {
    let tail_start = bytes.len().saturating_sub(65_557 + 56);
    let tail = &bytes[tail_start..];
    let mut from = 0usize;
    while let Some(rel) = find_bytes(&tail[from..], b"PK\x06\x07") {
        let i = tail_start + from + rel;
        if i + 20 <= bytes.len() {
            let off = u64::from_le_bytes(
                bytes[i + 8..i + 16].try_into().unwrap()) as usize;
            if off.checked_add(4).map(|e| e <= bytes.len()).unwrap_or(false)
                && &bytes[off..off + 4] == b"PK\x06\x06" {
                return true;
            }
        }
        from += rel + 4;
    }
    let mut from = 0usize;
    while let Some(rel) = find_bytes(&tail[from..], b"PK\x06\x06") {
        let i = tail_start + from + rel;
        if i + 12 <= bytes.len() {
            let size = u64::from_le_bytes(
                bytes[i + 4..i + 12].try_into().unwrap());
            // size counts bytes after the size field; record is at
            // least 44 and must fit before the archive tail ends.
            if (44..=1_000_000).contains(&size)
                && i + 12 + size as usize <= bytes.len() {
                return true;
            }
        }
        from += rel + 4;
    }
    false
}

/// Named diagnosis for ZIP features this extractor refuses (B4 loud
/// failure): ZIP64, encrypted entries, unsupported compression
/// methods. Returns None when no such feature is present, so callers
/// keep their ordinary "no extractable text" error. Full ZIP64
/// parsing is deliberately NOT done here — a named refusal beats a
/// misread sentinel size (0xFFFFFFFF) silently truncating content.
pub fn zip_diagnosis(bytes: &[u8]) -> Option<String> {
    if zip64_eocd_present(bytes) {
        return Some("zip:zip64-unsupported: ZIP64 archive (end-of-central-directory64 present); re-save without ZIP64 or extract with a ZIP64 tool".into());
    }
    let mut i = 0usize;
    while i + 30 <= bytes.len() {
        if &bytes[i..i + 4] != b"PK\x03\x04" { i += 1; continue; }
        let flags = u16::from_le_bytes([bytes[i + 6], bytes[i + 7]]);
        let method = u16::from_le_bytes([bytes[i + 8], bytes[i + 9]]);
        let comp = u32::from_le_bytes([bytes[i + 18], bytes[i + 19], bytes[i + 20], bytes[i + 21]]);
        let uncomp = u32::from_le_bytes([bytes[i + 22], bytes[i + 23], bytes[i + 24], bytes[i + 25]]);
        let name_len = u16::from_le_bytes([bytes[i + 26], bytes[i + 27]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[i + 28], bytes[i + 29]]) as usize;
        let name_start = i + 30;
        let Some(extra_start) = name_start.checked_add(name_len) else { i += 1; continue };
        let Some(data_start) = extra_start.checked_add(extra_len) else { i += 1; continue };
        if data_start > bytes.len()
            || !plausible_zip_name(&bytes[name_start..extra_start]) {
            i += 1; continue;
        }
        let name = String::from_utf8_lossy(&bytes[name_start..extra_start]).into_owned();
        if let Some(d) = zip_header_diagnosis(&name, flags, method, comp, uncomp,
                                              &bytes[extra_start..data_start]) {
            return Some(d);
        }
        // Advance past this entry when its span is known; otherwise
        // step one byte (diagnosis only — never trusts sizes to read).
        if comp > 0 && data_start + (comp as usize) <= bytes.len() {
            i = data_start + comp as usize;
        } else {
            i += 1;
        }
    }
    // Central-directory-only entries are invisible to the local
    // scan above; a refused feature recorded only there must still
    // be named, not collapse into "no extractable text" (B1-a).
    for c in zip_centrals(bytes).0 {
        if let Some(d) = zip_header_diagnosis(&c.name, c.flags, c.method,
                                              c.comp, c.uncomp, &c.extra) {
            return Some(d);
        }
    }
    None
}

/// Refusal reason for one canonical entry, checking BOTH headers.
/// The old code returned the local header's verdict and never
/// consulted the central directory when a local header existed, so
/// central=encrypted/method-12 + local=stored was read and emitted
/// silently (B1-d). Any disagreement between the two headers is a
/// refusal: which one lies is unknowable, so neither is trusted.
fn zip_canon_diagnosis(bytes: &[u8], e: &ZipCanon) -> Option<String> {
    if let Some(l) = &e.local {
        if let Some(d) = zip_header_diagnosis(&e.name, l.flags, l.method,
                                              l.comp, l.uncomp, &l.extra) {
            return Some(d);
        }
        if l.comp > 0
            && l.data_start.checked_add(l.comp as usize)
                .map(|end| end > bytes.len()).unwrap_or(true) {
            return Some(format!(
                "zip:truncated: entry {} declares {} compressed bytes at offset {} but the archive ends at {}; entry is truncated and was NOT read",
                e.name, l.comp, l.data_start, bytes.len()));
        }
    }
    if let Some(c) = &e.central {
        if let Some(d) = zip_header_diagnosis(&e.name, c.flags, c.method,
                                              c.comp, c.uncomp, &c.extra) {
            return Some(d);
        }
    }
    match (&e.local, &e.central) {
        (Some(l), Some(c)) => {
            let descriptor = l.flags & 0x0008 != 0;
            let mismatch = if l.name != c.name {
                Some(format!("local name {:?} vs central name {:?}", l.name, c.name))
            } else if l.method != c.method {
                Some(format!("local method {} vs central method {}", l.method, c.method))
            } else if (l.flags & 1) != (c.flags & 1) {
                Some("local/central encryption flag disagreement".into())
            } else if l.comp > 0 && l.comp != c.comp {
                Some(format!("local compressed size {} vs central {}", l.comp, c.comp))
            } else if l.uncomp > 0 && l.uncomp != c.uncomp {
                Some(format!("local uncompressed size {} vs central {}", l.uncomp, c.uncomp))
            } else if !(descriptor && l.crc == 0) && l.crc != c.crc {
                Some(format!("local CRC {:08X} vs central CRC {:08X}", l.crc, c.crc))
            } else { None };
            mismatch.map(|m| format!(
                "zip:header-mismatch: entry {} has inconsistent headers ({m}); refusing to trust either header, entry was NOT read",
                e.name))
        }
        (None, Some(c)) => Some(format!(
            "zip:central-only: entry {} is listed in the central directory but has no readable local header at offset {}; entry was NOT read",
            e.name, c.local_off)),
        _ => None,
    }
}


fn zip_entry_present(scan: &ZipScan, wanted: &str) -> bool {
    scan.entries.iter().any(|e| e.name == wanted)
}

/// B-1 partial-loss warning: some expected content entries could not
/// be read while others could. Scoped to expected entries only —
/// an encrypted thumbnail/embedded object does not brand the main
/// text incomplete (documented bound, not silent main-text loss).
fn partial_loss_warning(label: &str, missing: &[String], total: usize)
    -> Vec<String>
{
    if missing.is_empty() { return Vec::new(); }
    vec![format!(
        "zip:partial-loss: {label}: {} of {total} content entries could NOT be read ({}); extracted text is INCOMPLETE",
        missing.len(), missing.join(", "))]
}

/// Content-loss warning + archive-level scan issues as separate
/// warnings: scan issues (no central directory, local-only,
/// library-open failure) make the result Incomplete but are not
/// content entries, so they must not inflate lost/total counts
/// (included + excluded_named + failed_named = total).
fn zip_warnings(label: &str, missing: &[String], total: usize,
                scan_issues: &[String]) -> Vec<String> {
    let mut w = partial_loss_warning(label, missing, total);
    w.extend(scan_issues.iter().cloned());
    w
}


/// Warning-less API adapter (B-1): partial loss is an Err here, so
/// extract_text() can never return incomplete text as plain success.
#[cfg(test)]
fn loud_zip(r: Result<(String, Vec<String>), String>) -> Result<String, String> {
    match r {
        Ok((text, warnings)) if warnings.is_empty() => Ok(text),
        Ok((_, warnings)) => Err(warnings.join("; ")),
        Err(e) => Err(e),
    }
}

// NOTE: no warning-less zip_entry(): it dropped the refusal
// reason. Internal callers use zip_read_named (named reason) or
// zip_entry_budgeted in tests.

/// Read one canonical entry, or the exact reason it cannot be
/// read. CRC and declared uncompressed size are verified against
/// the decompressed bytes: corrupted content that still parses is
/// refused loudly, never emitted (B1-d).
fn zip_read_canon(bytes: &[u8], scan: &ZipScan, e: &ZipCanon,
                  budget: &mut DecompressBudget) -> Result<Vec<u8>, String> {
    if let Some(d) = zip_canon_diagnosis(bytes, e) { return Err(d); }
    // Traversal/symlink entries are never read (named in scope
    // issues); refuse here too so no caller can follow them.
    if e.name.starts_with('/') || e.name.split('/').any(|p| p == "..")
        || e.central.as_ref()
            .map(|c| (c.ext_attr >> 16) & 0o170000 == 0o120000)
            .unwrap_or(false) {
        return Err(format!(
            "zip:unsafe-entry: entry {} is a traversal/symlink entry; NOT read",
            mask_secrets(&e.name)));
    }
    let Some(l) = &e.local else {
        return Err(format!("entry {} has no readable local header", e.name));
    };
    let method = e.central.as_ref().map(|c| c.method).unwrap_or(l.method);
    let size = match &e.central {
        Some(c) => c.comp as usize,
        None if l.comp > 0 => l.comp as usize,
        None => l.span.unwrap_or(0),
    };
    let declared_uncomp = e.central.as_ref().map(|c| c.uncomp as usize)
        .unwrap_or(l.uncomp as usize);
    if l.data_start.checked_add(size).map(|end| end > bytes.len()).unwrap_or(true) {
        return Err(format!(
            "zip:truncated: entry {} declares {size} compressed bytes at offset {} but the archive ends at {}; entry is truncated and was NOT read",
            e.name, l.data_start, bytes.len()));
    }
    // Library data path (native, central directory present): the
    // maintained zip crate inflates and CRC-checks; our union scan
    // above owns accounting (duplicates/central-only/local-only/
    // gaps), which the library alone cannot see (its name index
    // collapses duplicates). Match by name+CRC+size so a duplicate
    // second copy is never silently substituted. Library refusal
    // is a named error, not a silent hand-reader success.
    #[cfg(all(not(target_arch = "wasm32"), feature = "library-zip"))]
    if e.central.is_some() {
        if let Some(archive) = &scan.archive {
            use std::io::Read;
            let cap = budget.cap();
            if declared_uncomp > cap {
                budget.exceeded = Some(format!(
                    "entry declares {declared_uncomp} decompressed bytes, beyond the remaining decompression budget of {cap} bytes"));
                return Err("present but unreadable/corrupt".into());
            }
            let mut guard = archive.lock()
                .map_err(|_| "zip:library-read-failed: reader lock poisoned".to_string())?;
            let mut found: Option<Vec<u8>> = None;
            let mut lib_err: Option<String> = None;
            for idx in 0..guard.len() {
                let mut file = match guard.by_index(idx) {
                    Ok(f) => f,
                    Err(err) => { lib_err = Some(err.to_string()); continue; }
                };
                if !matches!(file.name(), Ok(n) if n == e.name.as_str())
                    || file.crc32() != e.central.as_ref().unwrap().crc
                    || file.size() != declared_uncomp as u64 {
                    continue;
                }
                let mut buf = Vec::new();
                match file.by_ref().take(cap as u64 + 1).read_to_end(&mut buf) {
                    Ok(_) => { found = Some(buf); }
                    Err(err) => { lib_err = Some(err.to_string()); }
                }
                break;
            }
            let out = match found {
                Some(out) => out,
                None => return Err(format!(
                    "zip:library-read-failed: entry {} could not be read by the maintained ZIP reader{}; entry was NOT read",
                    mask_secrets(&e.name),
                    lib_err.map(|e| format!(" ({e})")).unwrap_or_default())),
            };
            if out.len() > cap {
                budget.exceeded = Some(format!(
                    "entry decompresses beyond the remaining decompression budget of {cap} bytes"));
                return Err("present but unreadable/corrupt".into());
            }
            if declared_uncomp > 0 && out.len() != declared_uncomp {
                return Err(format!(
                    "zip:size-mismatch: entry {} decompressed to {} bytes but headers declare {declared_uncomp}; entry was NOT read",
                    e.name, out.len()));
            }
            let declared_crc = e.central.as_ref().unwrap().crc;
            let computed = crc32(&out);
            if computed != declared_crc {
                return Err(format!(
                    "zip:crc-mismatch: entry {} CRC mismatch (declared {declared_crc:08X}, computed {computed:08X}); entry is corrupt and was NOT read",
                    e.name));
            }
            if !budget.charge(out.len()) {
                return Err("present but unreadable/corrupt".into());
            }
            return Ok(out);
        }
    }
    // Hand path: wasm32, no central directory, local-only entry, or
    // library-open failure (already named in scan issues, so this
    // extraction is Incomplete, never Complete). CRC + declared
    // size verified identically.
    let out = zip_read(bytes, method, l.data_start, size, declared_uncomp, budget)
        .ok_or_else(|| "present but unreadable/corrupt".to_string())?;
    if declared_uncomp > 0 && out.len() != declared_uncomp {
        return Err(format!(
            "zip:size-mismatch: entry {} decompressed to {} bytes but headers declare {declared_uncomp}; entry was NOT read",
            e.name, out.len()));
    }
    let declared_crc = e.central.as_ref().map(|c| c.crc)
        .or(l.descriptor_crc).unwrap_or(l.crc);
    let computed = crc32(&out);
    if computed != declared_crc {
        return Err(format!(
            "zip:crc-mismatch: entry {} CRC mismatch (declared {declared_crc:08X}, computed {computed:08X}); entry is corrupt and was NOT read",
            e.name));
    }
    Ok(out)
}

/// Ok(Some) read, Ok(None) absent from the archive entirely,
/// Err(reason) present but unreadable. The absent/unreadable
/// distinction is what lets callers warn on partial loss without
/// branding every optional entry as missing.
fn zip_read_named(bytes: &[u8], scan: &ZipScan, wanted: &str,
                  budget: &mut DecompressBudget)
    -> Result<Option<Vec<u8>>, String>
{
    let copies: Vec<&ZipCanon> = scan.entries.iter()
        .filter(|e| e.name == wanted).collect();
    if copies.is_empty() { return Ok(None); }
    // Duplicate entries: newest readable copy wins (the duplicate
    // itself is named incomplete by callers). Reading only the
    // first canon record failed when scan merged first-local with
    // last-central (CRC mismatch) and the whole file errored.
    let mut last_err = String::new();
    for e in copies.iter().rev() {
        match zip_read_canon(bytes, scan, e, budget) {
            Ok(data) => return Ok(Some(data)),
            Err(reason) => last_err = reason,
        }
        if budget.limit_error("zip").is_some() { break; }
    }
    Err(last_err)
}

#[cfg(test)]
fn zip_entry_budgeted(bytes: &[u8], wanted: &str,
                      budget: &mut DecompressBudget) -> Option<Vec<u8>> {
    // Refused features are refused at READ time, not only diagnosed
    // after total failure: an encrypted stored entry otherwise
    // "reads" as ciphertext and vanishes silently (B-1).
    let scan = zip_scan(bytes);
    zip_read_named(bytes, &scan, wanted, budget).ok().flatten()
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


/// Canonical content enumeration: unique sorted names matching
/// `filter`, duplicate-entry issues, and the expected entry count
/// (unique + duplicate extra copies). Scan-level issues are the
/// caller's to add once.
fn zip_content_names(scan: &ZipScan, filter: impl Fn(&str) -> bool)
    -> (Vec<String>, Vec<String>, usize)
{
    let mut counts: Vec<(String, usize)> = Vec::new();
    for e in &scan.entries {
        if !filter(&e.name) { continue; }
        match counts.iter_mut().find(|(n, _)| *n == e.name) {
            Some((_, n)) => *n += 1,
            None => counts.push((e.name.clone(), 1)),
        }
    }
    let mut issues = Vec::new();
    let mut expected = 0usize;
    for (name, n) in &counts {
        expected += n;
        if *n > 1 {
            issues.push(format!(
                "{name} [duplicate entry: {n} copies in archive; only the newest readable copy was read, the rest were NOT extracted]"));
        }
    }
    let mut names: Vec<String> = counts.into_iter().map(|(n, _)| n).collect();
    names.sort_by(|a, b| natural_cmp(a, b));
    (names, issues, expected)
}

/// Numbering-gap issues for canonical numbered entries
/// (slide1+slide3 with no slide2): enumeration of present entries
/// alone can never see an absent expected entry (B1-a).
fn numbered_gap_issues(names: &[String], prefix: &str, suffix: &str)
    -> (Vec<String>, usize)
{
    let mut nums: Vec<usize> = names.iter().filter_map(|n| {
        n.strip_prefix(prefix)?.strip_suffix(suffix)?.parse().ok()
    }).collect();
    if nums.is_empty() { return (Vec::new(), 0); }
    nums.sort_unstable();
    nums.dedup();
    let max = *nums.last().unwrap();
    if max > 100_000 {
        return (vec![format!(
            "{prefix}*{suffix} [numbering reaches {max} with {} entries present; absent entries in the sequence were NOT extracted]",
            nums.len())], max - nums.len());
    }
    let present: std::collections::HashSet<usize> = nums.iter().copied().collect();
    let missing: Vec<usize> = (1..=max).filter(|n| !present.contains(n)).collect();
    let count = missing.len();
    let mut issues: Vec<String> = missing.iter().take(50).map(|n| format!(
        "{prefix}{n}{suffix} [absent from archive: numbering gap, entry was NOT extracted]"))
        .collect();
    if count > 50 {
        issues.push(format!(
            "(+{} more absent {prefix}*{suffix} entries; {count} total in numbering gaps)",
            count - 50));
    }
    (issues, count)
}

/// Attribute value from a raw XML tag body (single/double quotes).
fn xml_attr(tag: &str, name: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let pat = format!("{name}={quote}");
        if let Some(pos) = tag.find(&pat) {
            // attribute name must start at a boundary
            if pos > 0 && !matches!(tag.as_bytes()[pos - 1],
                b' ' | b'\t' | b'\n' | b'\r') {
                continue;
            }
            let rest = &tag[pos + pat.len()..];
            if let Some(end) = rest.find(quote) {
                return Some(decode_entities(&rest[..end]));
            }
        }
    }
    None
}

/// Parse a .rels part into Id -> Target.
fn parse_rels(xml: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for part in xml.split("<Relationship ").skip(1) {
        let tag = part.split('>').next().unwrap_or("");
        if let (Some(id), Some(target)) =
            (xml_attr(tag, "Id"), xml_attr(tag, "Target")) {
            map.insert(id, target);
        }
    }
    map
}

/// Extract visible text from Office/OpenDocument XML: text nodes
/// joined, paragraph/row breaks preserved. Wave2 honesty:
/// tracked deletions are labelled (never live text), hyperlink
/// targets and image alt text are emitted, CDATA is literal, and
/// mc:Fallback duplicates of mc:Choice textboxes are dropped.
pub fn xml_text(xml: &str) -> String {
    xml_text_with_rels(xml, &std::collections::HashMap::new())
}

fn xml_text_with_rels(xml: &str,
                      rels: &std::collections::HashMap<String, String>)
    -> String
{
    let mut out = String::with_capacity(xml.len() / 2);
    let mut rest = xml;
    // AlternateContent state: choice_seen per nesting level
    let mut alt_stack: Vec<bool> = Vec::new();
    let mut fallback_skip = 0usize;
    let mut del_depth = 0usize;
    let mut link_stack: Vec<Option<String>> = Vec::new();
    loop {
        let Some(lt) = rest.find('<') else {
            if fallback_skip == 0 && del_depth == 0 {
                out.push_str(&decode_entities(rest));
            }
            break;
        };
        if fallback_skip == 0 && del_depth == 0 {
            out.push_str(&decode_entities(&rest[..lt]));
        }
        let after = &rest[lt..];
        // CDATA: literal content, no entity decoding
        if let Some(cdata) = after.strip_prefix("<![CDATA[") {
            match cdata.find("]]>") {
                Some(end) => {
                    if fallback_skip == 0 && del_depth == 0 {
                        out.push_str(&cdata[..end]);
                    }
                    rest = &cdata[end + 3..];
                }
                None => break,
            }
            continue;
        }
        // comments / processing instructions / doctype
        if after.starts_with("<!--") {
            match after.find("-->") {
                Some(end) => { rest = &after[end + 3..]; continue; }
                None => break,
            }
        }
        let Some(gt_rel) = after.find('>') else { break };
        let tag = &after[1..gt_rel];
        rest = &after[gt_rel + 1..];
        if tag.starts_with('?') || tag.starts_with('!') { continue; }
        let closing = tag.starts_with('/');
        let self_closing = tag.trim_end().ends_with('/');
        let name = tag.trim_start_matches('/')
            .split([' ', '/', '\t', '\n']).next().unwrap_or("");
        let local = name.rsplit(':').next().unwrap_or(name);
        if fallback_skip > 0 {
            if local == "Fallback" {
                if closing { fallback_skip -= 1; }
                else if !self_closing { fallback_skip += 1; }
            }
            continue;
        }
        match local {
            "AlternateContent" => {
                if closing { alt_stack.pop(); }
                else if !self_closing { alt_stack.push(false); }
            }
            "Choice" => {
                if !closing {
                    if let Some(top) = alt_stack.last_mut() { *top = true; }
                }
            }
            "Fallback" => {
                if !closing && !self_closing
                    && alt_stack.last().copied().unwrap_or(false) {
                    fallback_skip = 1;
                }
            }
            "del" | "moveFrom" if name.contains(':') || local == "del" => {
                // Deleted text is NOT live content: omit it (a
                // labelled 500 mg still reaches the AI package).
                // Callers name the omission as incomplete.
                if closing {
                    if del_depth > 0 {
                        del_depth -= 1;
                        if del_depth == 0 {
                            out.push_str(" [tracked deletion omitted] ");
                        }
                    }
                } else if !self_closing {
                    del_depth += 1;
                }
            }
            "hyperlink" | "hlinkClick" => {
                if closing {
                    if let Some(Some(target)) = link_stack.pop() {
                        if !target.is_empty() {
                            out.push_str(&format!(" ({target})"));
                        }
                    }
                } else if !self_closing {
                    let target = xml_attr(tag, "r:id")
                        .and_then(|id| rels.get(&id).cloned())
                        .or_else(|| xml_attr(tag, "w:anchor")
                            .map(|a| format!("#{a}")));
                    link_stack.push(target);
                } else if let Some(target) = xml_attr(tag, "r:id")
                    .and_then(|id| rels.get(&id).cloned()) {
                    out.push_str(&format!(" ({target})"));
                }
            }
            "docPr" | "cNvPr" => {
                if !closing {
                    let alt = xml_attr(tag, "descr")
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| xml_attr(tag, "title")
                            .filter(|s| !s.trim().is_empty()));
                    if let Some(alt) = alt {
                        out.push_str(&format!(" [image: {}] ", alt.trim()));
                    }
                }
            }
            _ => {}
        }
        if closing {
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

/// Content-bearing entries this extractor does not read (headers,
/// footers, footnotes, comments, slide notes). Their absence was
/// silent, so "complete" implied whole-package completeness
/// (review residual 1): count them as partial loss, named.
fn unextracted_scope_issues(scan: &ZipScan, kind: &str) -> Vec<String> {
    // Content-bearing parts this extractor does not read, plus
    // entries that must never be followed: traversal names and
    // symlink entries (ARC01/02) and embedded/chart/diagram/
    // custom/external parts (OFF01/02/04/07-09/13, ARC04/13).
    // Named as partial loss, never silent absence. Entry names are
    // masked: a secret in an entry name must not leak via warnings.
    let is_scope = |n: &str| match kind {
        "document" => (n.starts_with("word/header") && n.ends_with(".xml"))
            || (n.starts_with("word/footer") && n.ends_with(".xml"))
            || matches!(n, "word/footnotes.xml" | "word/endnotes.xml"
                           | "word/comments.xml" | "docProps/custom.xml")
            || n.starts_with("word/charts/") || n.starts_with("word/diagrams/")
            || n.starts_with("word/embeddings/") || n.starts_with("word/afchunk")
            || n.starts_with("customXml/"),
        "slides" => (n.starts_with("ppt/notesSlides/") && n.ends_with(".xml"))
            || (n.starts_with("ppt/comments/") && n.ends_with(".xml"))
            || n.starts_with("ppt/charts/") || n.starts_with("ppt/diagrams/")
            || n.starts_with("ppt/embeddings/"),
        "spreadsheet" => (n.starts_with("xl/comments") && n.ends_with(".xml"))
            || (n.starts_with("xl/threadedComments/") && n.ends_with(".xml"))
            || n.starts_with("xl/externalLinks/") || n.starts_with("xl/charts/")
            || n.starts_with("xl/diagrams/") || n.starts_with("xl/embeddings/")
            || n == "docProps/custom.xml",
        _ => false,
    };
    let mut issues = Vec::new();
    for e in &scan.entries {
        let n = &e.name;
        let traversal = n.starts_with('/') || n.starts_with("\\")
            || n.split('/').any(|part| part == "..")
            || (n.len() > 2 && n.as_bytes()[1] == b':'
                && n.as_bytes()[0].is_ascii_alphabetic());
        let symlink = e.central.as_ref()
            .map(|c| (c.ext_attr >> 16) & 0o170000 == 0o120000)
            .unwrap_or(false);
        if traversal {
            issues.push(format!(
                "{} [zip:traversal-entry: path-traversal entry name; entry was NOT extracted and nothing was written outside]",
                mask_secrets(n)));
        } else if symlink {
            issues.push(format!(
                "{} [zip:symlink-entry: symbolic-link entry; target was NOT read or followed]",
                mask_secrets(n)));
        } else if is_scope(n) {
            issues.push(format!(
                "{} [present but NOT extracted: headers/footers/footnotes/comments/slide-notes/charts/diagrams/embedded/custom/external parts are outside the extracted scope]",
                mask_secrets(n)));
        } else if (n.ends_with(".zip") || n.ends_with(".xlsx")
            || n.ends_with(".docx") || n.ends_with(".pptx"))
            && kind != "ebook" {
            issues.push(format!(
                "{} [nested archive part present but NOT extracted]",
                mask_secrets(n)));
        }
    }
    issues
}

#[cfg(test)]
fn extract_office(bytes: &[u8], candidates: &[&str]) -> Result<String, String> {
    loud_zip(extract_office_warn(bytes, candidates))
}

fn extract_office_warn(bytes: &[u8], candidates: &[&str])
    -> Result<(String, Vec<String>), String>
{
    let scan = zip_scan(bytes);
    let mut budget = DecompressBudget::new();
    // Archive-level enumeration problems are partial loss too: the
    // main entry may read while further content was never examined.
    let scan_issues = scan.issues.clone();
    let mut missing: Vec<String> = Vec::new();
    missing.extend(unextracted_scope_issues(&scan, "document"));
    for (idx, cand) in candidates.iter().enumerate() {
        let copies = scan.entries.iter().filter(|e| e.name == *cand).count();
        if copies > 1 {
            missing.push(format!(
                "{cand} [duplicate entry: {copies} copies in archive; only the newest readable copy was read, the rest were NOT extracted]"));
        }
        match zip_read_named(bytes, &scan, cand, &mut budget) {
            Ok(Some(data)) => {
                let xml = lossy(&data);
                // Hyperlink targets live in the rels part; without
                // it link URLs vanish silently (wave2).
                let rels = if *cand == "word/document.xml" {
                    match zip_read_named(bytes, &scan,
                        "word/_rels/document.xml.rels", &mut budget) {
                        Ok(Some(r)) => parse_rels(&lossy(&r)),
                        Ok(None) => {
                            if xml.contains("hyperlink")
                                && xml.contains("r:id") {
                                missing.push("word/_rels/document.xml.rels [absent; hyperlink target URLs are NOT in the extracted text]".into());
                            }
                            Default::default()
                        }
                        Err(reason) => {
                            missing.push(format!(
                                "word/_rels/document.xml.rels [{reason}; hyperlink target URLs are NOT in the extracted text]"));
                            Default::default()
                        }
                    }
                } else { Default::default() };
                if xml.contains(":del>") || xml.contains(":del ")
                    || xml.contains("delText") {
                    missing.push(format!(
                        "{cand} [tracked deletions present; deleted text was omitted from the extracted text]"));
                }
                let text = xml_text_with_rels(&xml, &rels);
                if text.trim().len() >= 20 {
                    let total = missing.len() + 1;
                    return Ok((text, zip_warnings(
                        "document", &missing, total, &scan_issues)));
                }
                if idx + 1 < candidates.len() {
                    // Short-main fallback (B1-d): readable main entry
                    // set aside for a fallback must be named, or the
                    // fallback text silently replaces the document.
                    missing.push(format!(
                        "{cand} [readable but only {} chars of text; set aside for fallback entry, its content is NOT in the extracted text]",
                        text.trim().len()));
                }
            }
            Ok(None) => {}
            Err(reason) => {
                // B-1: expected main entry present but unreadable;
                // a fallback success must not hide that loss.
                missing.push(format!("{cand} [{reason}]"));
            }
        }
        if let Some(e) = budget.limit_error("document") { return Err(e); }
    }
    Err(zip_diagnosis(bytes).unwrap_or_else(|| {
        if missing.is_empty() {
            "document: no extractable text".into()
        } else {
            format!("document: no extractable text; unreadable entries: {}",
                    missing.join(", "))
        }
    }))
}


fn extract_slides_warn(bytes: &[u8]) -> Result<(String, Vec<String>), String> {
    let scan = zip_scan(bytes);
    let (mut names, dup_issues, mut expected) = zip_content_names(&scan, |n|
        (n.starts_with("ppt/slides/slide") && n.ends_with(".xml")) || n == "content.xml");
    let mut presentation_order = false;
    let scan_issues = scan.issues.clone();
    let mut missing: Vec<String> = Vec::new();
    missing.extend(dup_issues);
    let (gap_issues, gap_count) =
        numbered_gap_issues(&names, "ppt/slides/slide", ".xml");
    expected += gap_count;
    missing.extend(gap_issues);
    let scope = unextracted_scope_issues(&scan, "slides");
    expected += scope.len();
    missing.extend(scope);
    let mut budget = DecompressBudget::new();
    // Manifest check: presentation.xml lists the deck's slides; a
    // count above the slide entries present means absent slides
    // that neither enumeration nor numbering gaps can see (e.g.
    // slide1+slide2 present, slide3 deleted and renumbered away).
    if zip_entry_present(&scan, "ppt/presentation.xml") {
        match zip_read_named(bytes, &scan, "ppt/presentation.xml", &mut budget) {
            Ok(Some(data)) => {
                let xml = lossy(&data);
                let listed = xml.matches("<p:sldId ").count()
                    + xml.matches("<p:sldId>").count();
                let present = names.iter()
                    .filter(|n| n.starts_with("ppt/slides/slide")).count();
                if listed > present + gap_count {
                    missing.push(format!(
                        "ppt/presentation.xml [lists {listed} slides but only {present} slide entries are in the archive; absent slides were NOT extracted]"));
                    expected = expected.max(listed);
                }
                // Presentation order (wave2): sldIdLst r:id order
                // via presentation rels is the deck order; entry
                // filename order silently reordered decks.
                if let Ok(Some(r)) = zip_read_named(bytes, &scan,
                    "ppt/_rels/presentation.xml.rels", &mut budget) {
                    let rels = parse_rels(&lossy(&r));
                    let mut ordered: Vec<String> = Vec::new();
                    for part in xml.split("<p:sldId ").skip(1) {
                        let tag = part.split('>').next().unwrap_or("");
                        if let Some(rid) = xml_attr(tag, "r:id") {
                            if let Some(target) = rels.get(&rid) {
                                let path = if target.starts_with('/') {
                                    target.trim_start_matches('/')
                                        .to_string()
                                } else if target.starts_with("ppt/") {
                                    target.clone()
                                } else {
                                    format!("ppt/{target}")
                                };
                                // normalise ppt/slides/../slides
                                let mut parts: Vec<&str> = Vec::new();
                                for seg in path.split('/') {
                                    match seg {
                                        "" | "." => {}
                                        ".." => { parts.pop(); }
                                        _ => parts.push(seg),
                                    }
                                }
                                let path = parts.join("/");
                                if names.contains(&path)
                                    && !ordered.contains(&path) {
                                    ordered.push(path);
                                }
                            }
                        }
                    }
                    if !ordered.is_empty() {
                        presentation_order = true;
                        for name in &names {
                            if !ordered.contains(name) {
                                missing.push(format!(
                                    "{name} [slide not listed in presentation.xml; extracted after listed slides, deck order may differ]"));
                                ordered.push(name.clone());
                            }
                        }
                        names = ordered;
                    }
                }
            }
            Ok(None) => {}
            Err(reason) => missing.push(format!(
                "ppt/presentation.xml [{reason}; slide manifest could not be checked for absent slides]")),
        }
        if let Some(e) = budget.limit_error("slides") { return Err(e); }
    }
    let mut out = String::new();
    for (idx, name) in names.iter().enumerate() {
        match zip_read_named(bytes, &scan, name, &mut budget) {
            Ok(Some(data)) => {
                let raw_xml = lossy(&data);
                let hidden_slide = raw_xml.contains("show=\"0\"")
                    || raw_xml.contains("show='0'");
                let rels = if raw_xml.contains("hlinkClick") {
                    let rel_name = name.replacen("ppt/slides/",
                        "ppt/slides/_rels/", 1) + ".rels";
                    match zip_read_named(bytes, &scan, &rel_name,
                                         &mut budget) {
                        Ok(Some(r)) => parse_rels(&lossy(&r)),
                        _ => Default::default(),
                    }
                } else { Default::default() };
                let text = xml_text_with_rels(&raw_xml, &rels);
                if text.trim().is_empty() {
                    missing.push(format!(
                        "{name} [no extractable text on this slide; image/shape-only content is NOT in the extracted text]"));
                    continue;
                }
                if out.len() + text.len() > MAX_AGGREGATE_DECOMPRESSED_BYTES {
                    return Err(format!(
                        "slides: extracted text exceeds the {} MiB aggregate cap; \
                         refusing possible zip-bomb instead of truncating silently",
                        MAX_AGGREGATE_DECOMPRESSED_BYTES / (1024 * 1024)));
                }
                // label with the slide's own number when the entry
                // name carries one (slide10.xml -> Slide 10), so a
                // missing slide never renumbers the rest
                let num: usize = if presentation_order {
                    idx + 1
                } else {
                    name.trim_end_matches(".xml")
                        .chars().rev().take_while(|c| c.is_ascii_digit())
                        .collect::<String>().chars().rev().collect::<String>()
                        .parse().unwrap_or(idx + 1)
                };
                if hidden_slide {
                    out.push_str(&format!("\n## Slide {} (hidden slide)\n", num));
                } else {
                    out.push_str(&format!("\n## Slide {}\n", num));
                }
                out.push_str(text.trim());
                out.push('\n');
            }
            Ok(None) => missing.push(format!(
                "{name} [absent from archive; entry was NOT extracted]")),
            Err(reason) => missing.push(format!("{name} [{reason}]")),
        }
        if let Some(e) = budget.limit_error("slides") { return Err(e); }
    }
    if out.trim().len() < 20 {
        return Err(zip_diagnosis(bytes).unwrap_or_else(|| {
            if missing.is_empty() { "slides: no extractable text".into() }
            else { format!("slides: no extractable text; unreadable entries: {}",
                           missing.join(", ")) }
        }));
    }
    Ok((out, zip_warnings("slides", &missing, expected.max(names.len()), &scan_issues)))
}


fn extract_spreadsheet_warn(bytes: &[u8]) -> Result<(String, Vec<String>), String> {
    let scan = zip_scan(bytes);
    let scan_issues = scan.issues.clone();
    let mut missing: Vec<String> = Vec::new();
    missing.extend(unextracted_scope_issues(&scan, "spreadsheet"));
    let mut budget = DecompressBudget::new();
    // xlsx: shared strings + sheet cells; ods: content.xml tables
    match zip_read_named(bytes, &scan, "content.xml", &mut budget) {
        Ok(Some(content)) => {
            let text = xml_text(&lossy(&content));
            if text.trim().len() >= 20 {
                let total = missing.len() + 1;
                return Ok((text, zip_warnings(
                    "spreadsheet", &missing, total, &scan_issues)));
            }
            missing.push(format!(
                "content.xml [readable but only {} chars of text; set aside for sheet entries, its content is NOT in the extracted text]",
                text.trim().len()));
        }
        Ok(None) => {}
        Err(reason) => missing.push(format!("content.xml [{reason}]")),
    }
    if let Some(e) = budget.limit_error("spreadsheet") { return Err(e); }
    let shared_entry = match zip_read_named(
        bytes, &scan, "xl/sharedStrings.xml", &mut budget) {
        Ok(v) => v,
        Err(reason) => {
            missing.push(format!("xl/sharedStrings.xml [{reason}]"));
            None
        }
    };
    let shared: Vec<String> = shared_entry
        .map(|d| {
            let xml = lossy(&d);
            // each <si> is one string, possibly several <t> runs
            xml.split("<si>").skip(1).map(|part| {
                let end = part.find("</si>").unwrap_or(part.len());
                xml_text(&part[..end]).replace('\n', " ").trim().to_string()
            }).collect()
        }).unwrap_or_default();
    if let Some(e) = budget.limit_error("spreadsheet") { return Err(e); }

    let (sheet_names, dup_issues, mut expected) = zip_content_names(&scan, |n|
        n.starts_with("xl/worksheets/sheet") && n.ends_with(".xml"));
    missing.extend(dup_issues);
    let (gap_issues, gap_count) =
        numbered_gap_issues(&sheet_names, "xl/worksheets/sheet", ".xml");
    expected += gap_count;
    missing.extend(gap_issues);
    // Date styles (wave2): serial 45292 rendered raw with no
    // warning. styles.xml cellXfs + workbook date1904 decide.
    let date_styles: Vec<bool> = match zip_read_named(
        bytes, &scan, "xl/styles.xml", &mut budget) {
        Ok(Some(d)) => xlsx_date_styles(&lossy(&d)),
        Ok(None) => Vec::new(),
        Err(reason) => {
            missing.push(format!(
                "xl/styles.xml [{reason}; date-formatted cells may show raw serial numbers]"));
            Vec::new()
        }
    };
    let mut date1904 = false;
    // Manifest check: workbook.xml lists the sheets.
    if zip_entry_present(&scan, "xl/workbook.xml") {
        match zip_read_named(bytes, &scan, "xl/workbook.xml", &mut budget) {
            Ok(Some(data)) => {
                let xml = lossy(&data);
                date1904 = xml.contains("date1904=\"1\"")
                    || xml.contains("date1904=\"true\"");
                let listed = xml.matches("<sheet ").count();
                if listed > sheet_names.len() + gap_count {
                    missing.push(format!(
                        "xl/workbook.xml [lists {listed} sheets but only {} sheet entries are in the archive; absent sheets were NOT extracted]",
                        sheet_names.len()));
                    expected = expected.max(listed);
                }
            }
            Ok(None) => {}
            Err(reason) => missing.push(format!(
                "xl/workbook.xml [{reason}; sheet manifest could not be checked for absent sheets]")),
        }
        if let Some(e) = budget.limit_error("spreadsheet") { return Err(e); }
    }

    let mut out = String::new();
    let mut shared_oob = 0usize;
    for (idx, name) in sheet_names.iter().enumerate() {
        let data = match zip_read_named(bytes, &scan, name, &mut budget) {
            Ok(Some(d)) => d,
            Ok(None) => {
                missing.push(format!(
                    "{name} [absent from archive; entry was NOT extracted]"));
                continue;
            }
            Err(reason) => {
                if let Some(e) = budget.limit_error("spreadsheet") { return Err(e); }
                missing.push(format!("{name} [{reason}]"));
                continue;
            }
        };
        let xml = lossy(&data);
        let num: usize = name.trim_end_matches(".xml")
            .chars().rev().take_while(|c| c.is_ascii_digit())
            .collect::<String>().chars().rev().collect::<String>()
            .parse().unwrap_or(idx + 1);
        out.push_str(&format!("\n## Sheet {}\n", num));
        for row in xml.split("<row").skip(1) {
            let row_end = row.find("</row>")
                .unwrap_or_else(|| floor_boundary(row, 4000));
            let row = &row[..row_end];
            let mut cells: Vec<String> = Vec::new();
            for cell in row.split("<c ").skip(1) {
                let attrs = cell.split('>').next().unwrap_or("");
                let is_shared = attrs.contains("t=\"s\"");
                let is_inline = attrs.contains("t=\"inlineStr\"")
                    || attrs.contains("t=\"str\"");
                let style_idx: Option<usize> = xml_attr(attrs, "s")
                    .and_then(|v| v.parse().ok());
                let is_date = style_idx
                    .and_then(|i| date_styles.get(i).copied())
                    .unwrap_or(false);
                if let Some(v) = between(cell, "<v>", "</v>") {
                    if is_shared {
                        if let Ok(i) = v.trim().parse::<usize>() {
                            match shared.get(i) {
                                Some(text) => cells.push(text.clone()),
                                None => {
                                    // Out-of-range shared-string
                                    // index rendered an empty cell
                                    // silently (B1-d): count it.
                                    shared_oob += 1;
                                    cells.push(String::new());
                                }
                            }
                            continue;
                        }
                    }
                    let raw = v.trim();
                    if is_date {
                        match raw.parse::<f64>().ok()
                            .and_then(|n| excel_serial_to_iso(n, date1904)) {
                            Some(iso) => cells.push(iso),
                            None => cells.push(raw.to_string()),
                        }
                    } else {
                        cells.push(raw.to_string());
                    }
                } else if is_inline {
                    // rich inlineStr: ALL <t> runs, not just first
                    let t = xml_all_t(cell);
                    if !t.is_empty() { cells.push(t); }
                }
            }
            if cells.iter().any(|c| !c.trim().is_empty()) {
                out.push_str(&cells.join("\t"));
                out.push('\n');
            }
        }
    }
    if shared_oob > 0 {
        missing.push(format!(
            "xl/sharedStrings.xml [shared-string index out of range in {shared_oob} cell(s); those cells are EMPTY in the extracted text]"));
    }
    let total = expected.max(sheet_names.len())
        + missing.iter().filter(|m| !m.starts_with("xl/worksheets/")
            && !m.starts_with("xl/workbook.xml")).count();
    if out.trim().len() < 20 {
        // Shared strings alone are searchable but are NOT the sheet:
        // loud partial loss, never plain success (B-1).
        if !shared.is_empty() {
            if missing.is_empty() {
                missing.push("sheet cells [no readable sheet entries]".into());
            }
            return Ok((shared.join("\n"),
                zip_warnings("spreadsheet", &missing, total.max(1), &scan_issues)));
        }
        return Err(zip_diagnosis(bytes).unwrap_or_else(|| {
            if missing.is_empty() { "spreadsheet: no extractable cells".into() }
            else { format!("spreadsheet: no extractable cells; unreadable entries: {}",
                           missing.join(", ")) }
        }));
    }
    Ok((out, zip_warnings("spreadsheet", &missing, total, &scan_issues)))
}


/// All <t> runs in a cell/shared-string fragment (inlineStr rich
/// text has several; reading only the first dropped the rest).
fn xml_all_t(fragment: &str) -> String {
    let mut out = String::new();
    let mut rest = fragment;
    loop {
        let Some(pos) = rest.find("<t") else { break };
        let after = &rest[pos..];
        // <t> or <t ...> but not <tab/> etc: next char > or space
        let ok = matches!(after.as_bytes().get(2), Some(b'>' | b' '));
        if !ok {
            rest = &after[2..];
            continue;
        }
        let Some(gt) = after.find('>') else { break };
        if after[..gt].trim_end().ends_with('/') {
            rest = &after[gt + 1..];
            continue;
        }
        let inner = &after[gt + 1..];
        let Some(end) = inner.find("</t>") else { break };
        out.push_str(&decode_entities(&inner[..end]));
        rest = &inner[end + 4..];
    }
    out
}

fn is_date_format(num_fmt_id: u32, format_code: Option<&str>) -> bool {
    if matches!(num_fmt_id, 14..=22 | 27..=36 | 45..=47 | 50 | 57) {
        return true;
    }
    let Some(code) = format_code else { return false };
    // strip quoted literals and [bracketed] sections
    let mut cleaned = String::new();
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => { for c in chars.by_ref() { if c == '"' { break; } } }
            '[' => { for c in chars.by_ref() { if c == ']' { break; } } }
            '\\' => { let _ = chars.next(); }
            c => cleaned.push(c.to_ascii_lowercase()),
        }
    }
    cleaned.contains('y')
        || (cleaned.contains('d') && cleaned.contains('m'))
        || (cleaned.contains('h')
            && (cleaned.contains('m') || cleaned.contains('s')))
}

/// Excel serial -> ISO date/datetime. 1900 system includes the
/// fictitious 1900-02-29 (serial 60); 1904 system is Mac epoch.
fn excel_serial_to_iso(serial: f64, date1904: bool) -> Option<String> {
    if !serial.is_finite() || serial < 0.0 || serial > 2_958_465.0 {
        return None;
    }
    let days = serial.floor() as i64;
    let frac = serial - days as f64;
    if !date1904 && days == 60 {
        return Some("1900-02-29".to_string());
    }
    // days since civil 1970-01-01
    let epoch_days = if date1904 {
        days - 24_107 // 1904-01-01
    } else if days > 60 {
        days - 25_569 // 1899-12-31 + leap-bug correction
    } else {
        days - 25_568
    };
    // civil-from-days (Hinnant)
    let z = epoch_days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    if frac < 0.5 / 86_400.0 {
        Some(format!("{y:04}-{m:02}-{d:02}"))
    } else {
        let secs = (frac * 86_400.0).round() as i64;
        let (hh, mm, ss) = (secs / 3600, (secs % 3600) / 60, secs % 60);
        Some(format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}"))
    }
}

/// Parse xl/styles.xml: cellXfs index -> is-date-format.
fn xlsx_date_styles(xml: &str) -> Vec<bool> {
    let mut custom: std::collections::HashMap<u32, String> =
        std::collections::HashMap::new();
    for part in xml.split("<numFmt ").skip(1) {
        let tag = part.split('>').next().unwrap_or("");
        if let (Some(id), Some(code)) = (
            xml_attr(tag, "numFmtId").and_then(|v| v.parse().ok()),
            xml_attr(tag, "formatCode")) {
            custom.insert(id, code);
        }
    }
    let Some(xfs_start) = xml.find("<cellXfs") else { return Vec::new() };
    let xfs = &xml[xfs_start..];
    let xfs = match xfs.find("</cellXfs>") {
        Some(end) => &xfs[..end],
        None => xfs,
    };
    xfs.split("<xf ").skip(1).map(|part| {
        let tag = part.split('>').next().unwrap_or("");
        let id: u32 = xml_attr(tag, "numFmtId")
            .and_then(|v| v.parse().ok()).unwrap_or(0);
        is_date_format(id, custom.get(&id).map(|s| s.as_str()))
    }).collect()
}

fn between<'a>(s: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = s.find(open)? + open.len();
    let end = s[start..].find(close)? + start;
    Some(&s[start..end])
}

/// EPUB manifest check: container.xml names the OPF, whose manifest
/// lists every content document. A listed chapter absent from the
/// archive is invisible to entry enumeration (B1-a).
fn epub_manifest_issues(bytes: &[u8], scan: &ZipScan,
                        budget: &mut DecompressBudget)
    -> Result<(Vec<String>, usize, Vec<String>), String>
{
    // Returns (issues, absent_count, spine_order). Spine order is
    // the reading order (wave2: filename sort + lowercase-only
    // extension dropped/reordered real chapters silently).
    let mut issues = Vec::new();
    let mut absent = 0usize;
    let container = match zip_read_named(
        bytes, scan, "META-INF/container.xml", budget) {
        Ok(Some(d)) => lossy(&d),
        Ok(None) => {
            // No container: fall back to a lone .opf entry rather
            // than filename order (spine still governs).
            let opfs: Vec<&str> = scan.entries.iter()
                .map(|e| e.name.as_str())
                .filter(|n| n.to_ascii_lowercase().ends_with(".opf"))
                .collect();
            if opfs.len() == 1 {
                format!("<container><rootfile full-path=\"{}\"/></container>",
                        opfs[0])
            } else {
                return Ok((issues, 0, Vec::new()));
            }
        }
        Err(reason) => {
            issues.push(format!(
                "META-INF/container.xml [{reason}; EPUB manifest could not be checked for absent chapters]"));
            return Ok((issues, 0, Vec::new()));
        }
    };
    let Some(opf_path) = between(&container, "full-path=\"", "\"")
        .map(|s| s.to_string()) else {
        issues.push("META-INF/container.xml [no rootfile full-path; EPUB manifest could not be checked for absent chapters]".into());
        return Ok((issues, 0, Vec::new()));
    };
    let opf = match zip_read_named(bytes, scan, &opf_path, budget) {
        Ok(Some(d)) => lossy(&d),
        Ok(None) => {
            issues.push(format!(
                "{opf_path} [listed in META-INF/container.xml but absent from archive; chapter manifest could not be checked]"));
            return Ok((issues, 1, Vec::new()));
        }
        Err(reason) => {
            issues.push(format!(
                "{opf_path} [{reason}; EPUB manifest could not be checked for absent chapters]"));
            return Ok((issues, 0, Vec::new()));
        }
    };
    let opf_dir = opf_path.rsplit_once('/')
        .map(|(dir, _)| format!("{dir}/")).unwrap_or_default();
    let resolve = |href: &str| -> String {
        let href = href.split('#').next().unwrap_or(href)
            .replace("%20", " ");
        let joined = if href.starts_with('/') {
            href.trim_start_matches('/').to_string()
        } else {
            format!("{opf_dir}{href}")
        };
        let mut parts: Vec<&str> = Vec::new();
        for part in joined.split('/') {
            match part {
                "" | "." => {}
                ".." => { parts.pop(); }
                _ => parts.push(part),
            }
        }
        parts.join("/")
    };
    let is_chapter = |href: &str| {
        let l = href.to_ascii_lowercase();
        l.ends_with(".xhtml") || l.ends_with(".html") || l.ends_with(".htm")
    };
    let mut by_id: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    for item in opf.split("<item ").skip(1) {
        let tag = item.split('>').next().unwrap_or("");
        let Some(href) = xml_attr(tag, "href") else { continue };
        if !is_chapter(&href) { continue; }
        let resolved = resolve(&href);
        if let Some(id) = xml_attr(tag, "id") {
            by_id.insert(id, resolved.clone());
        }
        if !zip_entry_present(scan, &resolved)
            && !zip_entry_present(scan, &href) {
            absent += 1;
            if issues.len() < 50 {
                issues.push(format!(
                    "{resolved} [listed in EPUB manifest ({opf_path}) but absent from archive; chapter was NOT extracted]"));
            }
        }
    }
    let mut spine: Vec<String> = Vec::new();
    if let Some(spine_start) = opf.find("<spine") {
        let spine_xml = &opf[spine_start..];
        let spine_xml = match spine_xml.find("</spine>") {
            Some(end) => &spine_xml[..end],
            None => spine_xml,
        };
        for part in spine_xml.split("<itemref ").skip(1) {
            let tag = part.split('>').next().unwrap_or("");
            if let Some(idref) = xml_attr(tag, "idref") {
                if let Some(path) = by_id.get(&idref) {
                    if !spine.contains(path) {
                        spine.push(path.clone());
                    }
                }
            }
        }
    }
    if absent > 50 {
        issues.push(format!(
            "(+{} more manifest-listed chapters absent from archive; {absent} total)",
            absent - 50));
    }
    Ok((issues, absent, spine))
}


fn extract_epub_warn(bytes: &[u8]) -> Result<(String, Vec<String>), String> {
    let scan = zip_scan(bytes);
    let (mut names, dup_issues, mut expected) = zip_content_names(&scan, |n| {
        let l = n.to_ascii_lowercase();
        l.ends_with(".xhtml") || l.ends_with(".html") || l.ends_with(".htm")
    });
    let scan_issues = scan.issues.clone();
    let mut missing: Vec<String> = Vec::new();
    missing.extend(dup_issues);
    missing.extend(unextracted_scope_issues(&scan, "ebook"));
    let mut budget = DecompressBudget::new();
    let (manifest_issues, absent, spine) =
        epub_manifest_issues(bytes, &scan, &mut budget)?;
    expected += absent;
    missing.extend(manifest_issues);
    if let Some(e) = budget.limit_error("ebook") { return Err(e); }
    if !spine.is_empty() {
        // Spine (reading) order first; chapters outside the spine
        // are extracted after, named — never silently reordered.
        let mut ordered: Vec<String> = Vec::new();
        for path in &spine {
            if names.contains(path) && !ordered.contains(path) {
                ordered.push(path.clone());
            }
        }
        for name in &names {
            if !ordered.contains(name) {
                missing.push(format!(
                    "{name} [chapter not in EPUB spine; extracted after spine chapters, reading order may differ]"));
                ordered.push(name.clone());
            }
        }
        names = ordered;
    }
    let mut out = String::new();
    for name in &names {
        match zip_read_named(bytes, &scan, name, &mut budget) {
            Ok(Some(data)) => {
                let text = strip_html(&lossy(&data));
                if text.trim().is_empty() {
                    missing.push(format!(
                        "{name} [no extractable text in this chapter; image-only content is NOT in the extracted text]"));
                    continue;
                }
                if out.len() + text.len() > MAX_AGGREGATE_DECOMPRESSED_BYTES {
                    return Err(format!(
                        "ebook: extracted text exceeds the {} MiB aggregate cap; \
                         refusing possible zip-bomb instead of truncating silently",
                        MAX_AGGREGATE_DECOMPRESSED_BYTES / (1024 * 1024)));
                }
                out.push_str(&text);
                out.push('\n');
            }
            Ok(None) => missing.push(format!(
                "{name} [absent from archive; entry was NOT extracted]")),
            Err(reason) => missing.push(format!("{name} [{reason}]")),
        }
        if let Some(e) = budget.limit_error("ebook") { return Err(e); }
    }
    if out.trim().len() < 20 {
        return Err(zip_diagnosis(bytes).unwrap_or_else(|| {
            if missing.is_empty() { "ebook: no extractable text".into() }
            else { format!("ebook: no extractable text; unreadable entries: {}",
                           missing.join(", ")) }
        }));
    }
    Ok((out, zip_warnings("ebook", &missing, expected.max(names.len()), &scan_issues)))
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
    /// Killed at its time budget (B-3): loud and distinct from
    /// NoText — a hang must never read as "OCR found nothing".
    Timeout,
    /// Tesseract ran and exited nonzero (O6): loud failure, never
    /// conflated with NoText; partial stdout is NOT trusted.
    Failed,
    /// Text read but low-confidence/gibberish-shaped (O2 rotated):
    /// caller must warn unreliable, never present as clean OCR.
    TextUnreliable(String),
}

/// Tesseract discovery, in order: $FOLDMARK_TESSERACT, hash-verified
/// bundled pack beside the executable (`ocr/tesseract[.exe]` +
/// `ocr/tessdata/{eng,urd}.traineddata` + `ocr/ocr-pack.json` pinning
/// the SHA-256 of the binary AND both tessdata files — see
/// documentation/ocr-pack.md), then PATH. A bundled pack with any
/// hash mismatch is refused, never executed.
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

/// One `"key": "<64 hex>"` pin from ocr-pack.json. The binary pin
/// key is plain `sha256` and is written first by
/// tools/build-ocr-pack-windows.sh; tessdata pins are `eng_sha256` /
/// `urd_sha256`, so the quoted-key split can never confuse them.
fn manifest_pin<'a>(manifest: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let pinned = manifest.split(&needle).nth(1)?
        .split('"').nth(1)?;
    (pinned.len() == 64 && pinned.bytes().all(|b| b.is_ascii_hexdigit()))
        .then_some(pinned)
}

fn pin_matches(manifest: &str, key: &str, path: &std::path::Path) -> bool {
    let Some(pinned) = manifest_pin(manifest, key) else { return false };
    match std::fs::read(path) {
        Ok(bytes) => crate::sha256::sha256_hex(&bytes).eq_ignore_ascii_case(pinned),
        Err(_) => false,
    }
}

/// The whole pack is hash-verified, not just the binary: a swapped
/// or truncated eng/urd traineddata must refuse the pack exactly
/// like a swapped binary (fail closed, fall through to PATH).
fn bundled_ocr_hash_ok(ocr_dir: &std::path::Path, bin: &std::path::Path) -> bool {
    let Ok(manifest) = std::fs::read_to_string(ocr_dir.join("ocr-pack.json")) else {
        return false; // unpinned bundled binary: refuse
    };
    pin_matches(&manifest, "sha256", bin)
        && pin_matches(&manifest, "eng_sha256",
                       &ocr_dir.join("tessdata/eng.traineddata"))
        && pin_matches(&manifest, "urd_sha256",
                       &ocr_dir.join("tessdata/urd.traineddata"))
}

/// "available" | "missing" | "disabled" | "timeout" — BOUNDED
/// (B-3): a hung tesseract (or a crafted $FOLDMARK_TESSERACT) must
/// not hang every caller forever. Only "available" is cached for
/// the process life; "timeout"/"missing" expire after 30 s so a
/// transient hang (or installing tesseract) does not brand OCR
/// broken until restart while extraction keeps attempting runs
/// (B3-b status-cache inconsistency).
pub fn ocr_status() -> &'static str {
    static STATUS: std::sync::Mutex<Option<(&'static str, std::time::Instant)>> =
        std::sync::Mutex::new(None);
    if !ocr_enabled() { return "disabled"; }
    if let Ok(guard) = STATUS.lock() {
        if let Some((status, at)) = *guard {
            if status == "available"
                || at.elapsed() < std::time::Duration::from_secs(30) {
                return status;
            }
        }
    }
    let (prog, _) = tesseract_program();
    let child = spawn_ocr_child(std::process::Command::new(&prog)
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null()));
    let status = match child {
        Ok(child) => match run_child_timeout(child, None,
            std::time::Duration::from_secs(OCR_STATUS_TIMEOUT_SECS)) {
            Some((st, _)) if st.success() => "available",
            Some(_) => "missing",
            None => "timeout",
        },
        Err(_) => "missing",
    };
    if let Ok(mut guard) = STATUS.lock() {
        *guard = Some((status, std::time::Instant::now()));
    }
    status
}

pub fn run_ocr_outcome(bytes: &[u8]) -> OcrOutcome {
    run_ocr_outcome_deadline(bytes, std::time::Instant::now()
        + std::time::Duration::from_secs(OCR_IMAGE_DEADLINE_SECS))
}

fn run_ocr_outcome_deadline(bytes: &[u8], deadline: std::time::Instant)
    -> OcrOutcome
{
    if !ocr_enabled() { return OcrOutcome::Disabled; }
    if std::time::Instant::now() >= deadline { return OcrOutcome::Timeout; }
    let (prog, tessdata) = tesseract_program();
    // O6: collect eng+urd AND eng candidates and score them; the
    // old first->=20-chars-wins let eng+urd garbage silently beat
    // correct eng. O2: TSV confidence + gibberish shape marks
    // rotated/low-quality reads unreliable instead of clean.
    let mut candidates: Vec<(f64, String, bool)> = Vec::new();
    let mut saw_nonzero = false;
    for lang in [Some("eng+urd"), Some("eng"), None] {
        if lang.is_none() && !candidates.is_empty() { break; }
        let mut cmd = std::process::Command::new(&prog);
        // Tesseract's OpenMP build spin-waits catastrophically on
        // contended/low-core machines (measured: >5 min vs 0.5 s CPU
        // for one page in the build VM). One thread is the honest
        // speed on a Latitude-class laptop; the bundled pack is
        // built without OpenMP at all. Respect an explicit user set.
        if std::env::var_os("OMP_THREAD_LIMIT").is_none() {
            cmd.env("OMP_THREAD_LIMIT", "1");
        }
        cmd.arg("stdin").arg("stdout").arg("--psm").arg("6").arg("tsv");
        if let Some(l) = lang { cmd.arg("-l").arg(l); }
        if let Some(td) = &tessdata { cmd.arg("--tessdata-dir").arg(td); }
        let Ok(child) = spawn_ocr_child(cmd
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null()))
        else {
            return OcrOutcome::Missing;
        };
        // B7+B-3: per-attempt timeout capped by the aggregate
        // deadline, concurrent stdin/stdout, capped output. A
        // timeout returns immediately — retrying other languages
        // against a hung binary only multiplies the hang.
        let remaining = deadline.saturating_duration_since(
            std::time::Instant::now());
        if remaining.is_zero() { return OcrOutcome::Timeout; }
        match run_child_timeout(child, Some(bytes.to_vec()),
            remaining.min(std::time::Duration::from_secs(
                OCR_ATTEMPT_TIMEOUT_SECS)))
        {
            Some((status, stdout)) => {
                if status.success() {
                    let raw = String::from_utf8_lossy(&stdout).to_string();
                    let (text, conf) = parse_ocr_tsv(&raw);
                    if text.len() >= 8 {
                        candidates.push((ocr_candidate_score(&text, conf),
                                         text, conf.map_or(false, |c| c < 60.0)));
                    }
                } else {
                    saw_nonzero = true;
                }
            }
            None => return OcrOutcome::Timeout,
        }
    }
    if let Some((score, text, low_conf)) = candidates.into_iter()
        .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(
            std::cmp::Ordering::Equal))
    {
        if low_conf || score < 35.0 {
            return OcrOutcome::TextUnreliable(text);
        }
        return OcrOutcome::Text(text);
    }
    if saw_nonzero { return OcrOutcome::Failed; }
    OcrOutcome::NoText
}

/// Parse tesseract TSV (level/page/block/par/line/word/conf/text);
/// plain-text stdout (fake/old tesseract) passes through, conf None.
fn parse_ocr_tsv(raw: &str) -> (String, Option<f64>) {
    if !raw.starts_with("level\t") {
        return (raw.trim().to_string(), None);
    }
    let mut words: Vec<String> = Vec::new();
    let (mut conf_sum, mut conf_n) = (0.0f64, 0usize);
    for line in raw.lines().skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() >= 12 && cols[0] == "5" && !cols[11].trim().is_empty() {
            words.push(cols[11].trim().to_string());
            if let Ok(c) = cols[10].parse::<f64>() {
                if c >= 0.0 { conf_sum += c; conf_n += 1; }
            }
        }
    }
    (words.join(" "),
     if conf_n > 0 { Some(conf_sum / conf_n as f64) } else { None })
}

/// Candidate score: TSV confidence (default 50 plain) + common-word
/// hits - gibberish-token penalty (mixed alnum/case, vowel-less).
fn ocr_candidate_score(text: &str, conf: Option<f64>) -> f64 {
    const COMMON: &[&str] = &["the","and","of","to","in","is","for",
        "text","page","real","english","with","from","that","this"];
    let mut score = conf.unwrap_or(50.0);
    for tok in text.split_whitespace() {
        let clean: String = tok.chars().filter(|c| c.is_alphabetic())
            .collect::<String>().to_lowercase();
        if COMMON.contains(&clean.as_str()) { score += 4.0; }
        let has_digit = tok.chars().any(|c| c.is_ascii_digit());
        let has_alpha = tok.chars().any(|c| c.is_alphabetic());
        let mixed_case = tok.chars().any(|c| c.is_lowercase())
            && tok.chars().skip(1).any(|c| c.is_uppercase());
        let vowelless = clean.len() >= 5
            && !clean.chars().any(|c| "aeiou".contains(c));
        if (has_digit && has_alpha) || mixed_case || vowelless {
            score -= 8.0;
        }
    }
    score
}

fn run_ocr(bytes: &[u8]) -> Option<String> {
    match run_ocr_outcome(bytes) {
        OcrOutcome::Text(t) | OcrOutcome::TextUnreliable(t) => Some(t),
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
    // Filename goes into the extracted heading, warnings and error
    // strings — all AI-facing. Mask it like a title (B2-a); the
    // real path remains the caller's local identity only.
    let name = mask_secrets(path.rsplit(['/', '\\']).next().unwrap_or(path));
    let name = name.as_str();
    let meta = image_metadata_text(bytes);
    let has_meta = meta.trim().len() >= 20;
    let mut warnings = Vec::new();
    let ocr = run_ocr_outcome(bytes);
    if !has_meta {
        match &ocr {
            OcrOutcome::Text(_) | OcrOutcome::TextUnreliable(_) => {}
            OcrOutcome::Failed => return Err(format!(
                "ocr_failed: {name}: tesseract failed (nonzero exit); image \
                 NOT indexed. Partial OCR output is not trusted.")),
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
            OcrOutcome::Timeout => return Err(format!(
                "ocr_timeout: {name}: tesseract exceeded its time budget and \
                 was killed; image NOT indexed.")),
        }
    } else if !matches!(ocr, OcrOutcome::Text(_) | OcrOutcome::TextUnreliable(_)) {
        warnings.push(format!(
            "{name}: indexed from embedded metadata only — {}",
            match ocr {
                OcrOutcome::Missing => "ocr_missing: tesseract not installed, image text NOT read",
                OcrOutcome::NoText => "OCR found no usable text",
                OcrOutcome::Disabled => "OCR disabled via FOLDMARK_OCR=0",
                OcrOutcome::Timeout => "ocr_timeout: tesseract exceeded its time budget and was killed, image text NOT read",
                OcrOutcome::Failed => "ocr_failed: tesseract failed (nonzero exit), image text NOT read",
                OcrOutcome::Text(_) | OcrOutcome::TextUnreliable(_) => unreachable!(),
            }));
    }
    let mut lines = vec![format!("# {name}")];
    if has_meta {
        lines.push("Text embedded in image metadata:".into());
        lines.push(meta);
    }
    match ocr {
        OcrOutcome::Text(text) => {
            lines.push("Text found in image (local OCR, tesseract):".into());
            lines.push(text);
        }
        OcrOutcome::TextUnreliable(text) => {
            warnings.push(format!(
                "ocr_unreliable: {name}: OCR text is low-confidence \
                 (rotated/blurry page?); treat as unreliable, NOT clean text"));
            lines.push("Text found in image (local OCR, UNRELIABLE):".into());
            lines.push(text);
        }
        _ => {}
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
    let raw_name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let lower = raw_name.to_ascii_lowercase();
    // Heading is package content: mask filename secrets (B2-a).
    let name = mask_secrets(raw_name);
    let text = lossy(bytes);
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
            // Keep the opening line itself in chunk text (B5 character
            // conservation): code symbol, structural label, markdown /
            // numbered / ALL-CAPS heading, table header row misread as
            // heading. Heading metadata alone is not preservation —
            // budget trimming or citation rendering may separate them.
            buf.push_str(line.trim());
            buf.push('\n');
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

/// Fold Arabic presentation forms (initial/medial/final/isolated
/// glyphs, common in Urdu PDFs) to standard letters so search
/// terms match regardless of the form the source used.
fn fold_presentation_form(c: char) -> char {
    let cp = c as u32;
    if !(0xFB50..=0xFEFF).contains(&cp) { return c; }
    let mapped = match cp { 0xFB50=>0x671, 0xFB51=>0x671, 0xFB52=>0x67B, 0xFB53=>0x67B, 0xFB54=>0x67B, 0xFB55=>0x67B, 0xFB56=>0x67E, 0xFB57=>0x67E, 0xFB58=>0x67E, 0xFB59=>0x67E, 0xFB5A=>0x680, 0xFB5B=>0x680, 0xFB5C=>0x680, 0xFB5D=>0x680, 0xFB5E=>0x67A, 0xFB5F=>0x67A, 0xFB60=>0x67A, 0xFB61=>0x67A, 0xFB62=>0x67F, 0xFB63=>0x67F, 0xFB64=>0x67F, 0xFB65=>0x67F, 0xFB66=>0x679, 0xFB67=>0x679, 0xFB68=>0x679, 0xFB69=>0x679, 0xFB6A=>0x6A4, 0xFB6B=>0x6A4, 0xFB6C=>0x6A4, 0xFB6D=>0x6A4, 0xFB6E=>0x6A6, 0xFB6F=>0x6A6, 0xFB70=>0x6A6, 0xFB71=>0x6A6, 0xFB72=>0x684, 0xFB73=>0x684, 0xFB74=>0x684, 0xFB75=>0x684, 0xFB76=>0x683, 0xFB77=>0x683, 0xFB78=>0x683, 0xFB79=>0x683, 0xFB7A=>0x686, 0xFB7B=>0x686, 0xFB7C=>0x686, 0xFB7D=>0x686, 0xFB7E=>0x687, 0xFB7F=>0x687, 0xFB80=>0x687, 0xFB81=>0x687, 0xFB82=>0x68D, 0xFB83=>0x68D, 0xFB84=>0x68C, 0xFB85=>0x68C, 0xFB86=>0x68E, 0xFB87=>0x68E, 0xFB88=>0x688, 0xFB89=>0x688, 0xFB8A=>0x698, 0xFB8B=>0x698, 0xFB8C=>0x691, 0xFB8D=>0x691, 0xFB8E=>0x6A9, 0xFB8F=>0x6A9, 0xFB90=>0x6A9, 0xFB91=>0x6A9, 0xFB92=>0x6AF, 0xFB93=>0x6AF, 0xFB94=>0x6AF, 0xFB95=>0x6AF, 0xFB96=>0x6B3, 0xFB97=>0x6B3, 0xFB98=>0x6B3, 0xFB99=>0x6B3, 0xFB9A=>0x6B1, 0xFB9B=>0x6B1, 0xFB9C=>0x6B1, 0xFB9D=>0x6B1, 0xFB9E=>0x6BA, 0xFB9F=>0x6BA, 0xFBA0=>0x6BB, 0xFBA1=>0x6BB, 0xFBA2=>0x6BB, 0xFBA3=>0x6BB, 0xFBA4=>0x6C0, 0xFBA5=>0x6C0, 0xFBA6=>0x6C1, 0xFBA7=>0x6C1, 0xFBA8=>0x6C1, 0xFBA9=>0x6C1, 0xFBAA=>0x6BE, 0xFBAB=>0x6BE, 0xFBAC=>0x6BE, 0xFBAD=>0x6BE, 0xFBAE=>0x6D2, 0xFBAF=>0x6D2, 0xFBB0=>0x6D3, 0xFBB1=>0x6D3, 0xFBD3=>0x6AD, 0xFBD4=>0x6AD, 0xFBD5=>0x6AD, 0xFBD6=>0x6AD, 0xFBD7=>0x6C7, 0xFBD8=>0x6C7, 0xFBD9=>0x6C6, 0xFBDA=>0x6C6, 0xFBDB=>0x6C8, 0xFBDC=>0x6C8, 0xFBDE=>0x6CB, 0xFBDF=>0x6CB, 0xFBE0=>0x6C5, 0xFBE1=>0x6C5, 0xFBE2=>0x6C9, 0xFBE3=>0x6C9, 0xFBE4=>0x6D0, 0xFBE5=>0x6D0, 0xFBE6=>0x6D0, 0xFBE7=>0x6D0, 0xFBE8=>0x649, 0xFBE9=>0x649, 0xFBFC=>0x6CC, 0xFBFD=>0x6CC, 0xFBFE=>0x6CC, 0xFBFF=>0x6CC, 0xFE80=>0x621, 0xFE81=>0x622, 0xFE82=>0x622, 0xFE83=>0x623, 0xFE84=>0x623, 0xFE85=>0x624, 0xFE86=>0x624, 0xFE87=>0x625, 0xFE88=>0x625, 0xFE89=>0x626, 0xFE8A=>0x626, 0xFE8B=>0x626, 0xFE8C=>0x626, 0xFE8D=>0x627, 0xFE8E=>0x627, 0xFE8F=>0x628, 0xFE90=>0x628, 0xFE91=>0x628, 0xFE92=>0x628, 0xFE93=>0x629, 0xFE94=>0x629, 0xFE95=>0x62A, 0xFE96=>0x62A, 0xFE97=>0x62A, 0xFE98=>0x62A, 0xFE99=>0x62B, 0xFE9A=>0x62B, 0xFE9B=>0x62B, 0xFE9C=>0x62B, 0xFE9D=>0x62C, 0xFE9E=>0x62C, 0xFE9F=>0x62C, 0xFEA0=>0x62C, 0xFEA1=>0x62D, 0xFEA2=>0x62D, 0xFEA3=>0x62D, 0xFEA4=>0x62D, 0xFEA5=>0x62E, 0xFEA6=>0x62E, 0xFEA7=>0x62E, 0xFEA8=>0x62E, 0xFEA9=>0x62F, 0xFEAA=>0x62F, 0xFEAB=>0x630, 0xFEAC=>0x630, 0xFEAD=>0x631, 0xFEAE=>0x631, 0xFEAF=>0x632, 0xFEB0=>0x632, 0xFEB1=>0x633, 0xFEB2=>0x633, 0xFEB3=>0x633, 0xFEB4=>0x633, 0xFEB5=>0x634, 0xFEB6=>0x634, 0xFEB7=>0x634, 0xFEB8=>0x634, 0xFEB9=>0x635, 0xFEBA=>0x635, 0xFEBB=>0x635, 0xFEBC=>0x635, 0xFEBD=>0x636, 0xFEBE=>0x636, 0xFEBF=>0x636, 0xFEC0=>0x636, 0xFEC1=>0x637, 0xFEC2=>0x637, 0xFEC3=>0x637, 0xFEC4=>0x637, 0xFEC5=>0x638, 0xFEC6=>0x638, 0xFEC7=>0x638, 0xFEC8=>0x638, 0xFEC9=>0x639, 0xFECA=>0x639, 0xFECB=>0x639, 0xFECC=>0x639, 0xFECD=>0x63A, 0xFECE=>0x63A, 0xFECF=>0x63A, 0xFED0=>0x63A, 0xFED1=>0x641, 0xFED2=>0x641, 0xFED3=>0x641, 0xFED4=>0x641, 0xFED5=>0x642, 0xFED6=>0x642, 0xFED7=>0x642, 0xFED8=>0x642, 0xFED9=>0x643, 0xFEDA=>0x643, 0xFEDB=>0x643, 0xFEDC=>0x643, 0xFEDD=>0x644, 0xFEDE=>0x644, 0xFEDF=>0x644, 0xFEE0=>0x644, 0xFEE1=>0x645, 0xFEE2=>0x645, 0xFEE3=>0x645, 0xFEE4=>0x645, 0xFEE5=>0x646, 0xFEE6=>0x646, 0xFEE7=>0x646, 0xFEE8=>0x646, 0xFEE9=>0x647, 0xFEEA=>0x647, 0xFEEB=>0x647, 0xFEEC=>0x647, 0xFEED=>0x648, 0xFEEE=>0x648, 0xFEEF=>0x649, 0xFEF0=>0x649, 0xFEF1=>0x64A, 0xFEF2=>0x64A, 0xFEF3=>0x64A, 0xFEF4=>0x64A, _ => return c };
    char::from_u32(mapped).unwrap_or(c)
}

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
            let c = fold_presentation_form(c);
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
///
/// BEST-EFFORT, pattern-based — not a guarantee. Covered: keyword
/// assignments (key=value, key: value, filename space/dash/underscore
/// separators, separator words, :=/=>), known token prefixes, PEM
/// blocks, conservative PII, and encoded/markup-split/split-secret
/// variants of those shapes within bounded spans (mask_obfuscated).
/// Not covered: homoglyph keywords, bare encoded secrets with no
/// keyword/known prefix, short all-letter values after a space,
/// unquoted ordinary-word passphrases, novel token formats.
/// Fixed-point: mask(mask(x)) == mask(x) and a second counted pass
/// reports 0, so re-masking at emission surfaces is safe.
pub fn mask_secrets_counted(text: &str) -> (String, usize) {
    mask_secrets_impl(text)
}

pub fn mask_secrets(text: &str) -> String {
    mask_secrets_impl(text).0
}

/// Loud masking-state warnings (C3): an unterminated PEM private-key
/// block is incomplete input — its body is masked, but preservation
/// vs the original is unknown and surfaces must say so instead of
/// reporting complete. Terminated blocks warn nothing.
pub fn mask_warnings(text: &str) -> Vec<String> {
    let mut warnings = Vec::new();
    let mut in_pem = false;
    for line in text.lines() {
        if in_pem {
            if is_pem_end(line) { in_pem = false; }
            continue;
        }
        if is_pem_private_begin(line) && !is_pem_end(line) {
            in_pem = true;
        }
    }
    if in_pem {
        warnings.push(
            "pem:unterminated-private-key: BEGIN PRIVATE KEY block has \
             no END line; body masked, preservation vs original \
             unknown (incomplete)".into());
    }
    warnings
}

fn is_pem_private_begin(line: &str) -> bool {
    let up = line.to_ascii_uppercase();
    up.contains("-----BEGIN") && up.contains("PRIVATE KEY")
        || up.contains("-----BEGIN PGP PRIVATE")
}
fn is_pem_end(line: &str) -> bool {
    line.to_ascii_uppercase().contains("-----END")
}

/// Decode standard base64 (bounded, padding optional). None on
/// any invalid character/length — never guess.
fn decode_base64_blob(s: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4 + 3);
    let mut acc: u32 = 0;
    let mut nbits = 0u32;
    for &c in bytes {
        if c == b'=' { break; }
        acc = (acc << 6) | val(c)?;
        nbits += 6;
        if nbits >= 8 {
            nbits -= 8;
            out.push((acc >> nbits) as u8);
        }
        if out.len() > 8192 { return None; }
    }
    Some(out)
}

/// Mask base64 blobs whose DECODED text contains a maskable
/// secret (data URIs, bare blobs >= 24 chars). A blob that decodes
/// to ordinary text survives; a bare encoded secret with no
/// keyword/prefix inside remains a documented residual.
fn mask_base64_blobs(text: &str) -> (String, usize) {
    if text.len() < 24 { return (text.to_string(), 0); }
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut count = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i];
        if c.is_ascii_alphanumeric() || c == b'+' || c == b'/' {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric()
                    || matches!(bytes[i], b'+' | b'/' | b'=')) {
                i += 1;
            }
            let blob = &text[start..i];
            let core = blob.trim_end_matches('=');
            let mut masked = false;
            if core.len() >= 24 && core.len() % 4 != 1 {
                if let Some(decoded) = decode_base64_blob(blob) {
                    if let Ok(s) = std::str::from_utf8(&decoded) {
                        let lower = s.to_ascii_lowercase();
                        let suspicious = MASK_KEYWORDS_ASSIGN.iter()
                            .any(|k| lower.contains(k))
                            || MASK_PREFIXES.iter().any(|p| s.contains(p))
                            || lower.contains("private key");
                        if suspicious
                            && mask_secrets_lines(s).1 > 0 {
                            masked = true;
                        }
                    }
                }
            }
            if masked {
                out.push_str("[MASKED]");
                count += 1;
            } else {
                out.push_str(blob);
            }
            continue;
        }
        let ch_len = text[i..].chars().next()
            .map(|c| c.len_utf8()).unwrap_or(1);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    (out, count)
}

fn mask_secrets_impl(text: &str) -> (String, usize) {
    // Iterate obfuscated-shape pass + line pass to a fixed point
    // (bounded): masking one span can join a keyword to a following
    // token, and emission surfaces re-mask already-masked text.
    let mut cur = text.to_string();
    let mut total = 0usize;
    for _ in 0..4 {
        let (next, n0) = mask_base64_blobs(&cur);
        let (next, n1) = mask_obfuscated(&next);
        // spaced PII across line breaks (card split by newline)
        let (next, n15) = mask_spaced_pii(&next);
        let (next, n2) = mask_secrets_lines(&next);
        total += n0 + n1 + n15 + n2;
        if next == cur { break; }
        cur = next;
    }
    (cur, total)
}

fn mask_secrets_lines(text: &str) -> (String, usize) {
    // Fast path: most lines contain nothing maskable. PEM private-key
    // blocks are stateful across lines: header, EVERY base64 body line
    // and the END line are masked (line-oriented masking leaked the
    // body). An unterminated block masks to end of input.
    let mut out = String::with_capacity(text.len());
    let mut count = 0usize;
    let mut in_pem_private = false;
    // C3 newline-split secret: a masked value at end of line may
    // continue as a bare token on the next line (second half).
    let mut prev_masked_secret_end = false;
    // R1: first bare continuation always masked; chained bare
    // lines must look secret-like or ordinary one-word lines
    // ("normal") after a split secret get eaten forever.
    let mut continuation_depth = 0usize;
    // Chained pure-alpha fragments: a pure-alpha continuation
    // followed by another pure-alpha bare line is a split secret
    // signature (abcdefg/hijklmn/opqrstu), distinct from a
    // secret-like fragment followed by prose ("normal" survives).
    // Bounded: at most 4 continuation lines total; a 5th pure-alpha
    // fragment can leak (declared bounded-pattern limit).
    let mut prev_continuation_pure_alpha = false;
    for (i, line) in text.lines().enumerate() {
        if i > 0 { out.push('\n'); }
        if prev_masked_secret_end && !in_pem_private {
            let t = line.trim();
            let bare_token = t.len() >= 4
                && t.bytes().all(|b| b.is_ascii_alphanumeric()
                    || matches!(b, b'_' | b'-' | b'+' | b'/' | b'=' | b'.'))
                // Residual R1: context is the signal — previous line
                // ended in a masked secret, this line is one bare
                // token. A short pure-alpha fragment (abcdefg) is
                // still a continuation; requiring digit/mixed-case
                // leaked it. Overmasking one bare word after a
                // secret line is the safe side of the boundary.
;
            let secret_like = t.bytes().any(|b| b.is_ascii_digit())
                || (t.bytes().any(|b| b.is_ascii_uppercase())
                    && t.bytes().any(|b| b.is_ascii_lowercase()))
                || t.len() >= 16;
            let pure_alpha = t.bytes().all(|b| b.is_ascii_alphabetic());
            if bare_token && t != "[MASKED]"
                && (continuation_depth == 0 || secret_like
                    || (prev_continuation_pure_alpha && pure_alpha
                        && continuation_depth < 4)) {
                out.push_str("[MASKED]");
                count += 1;
                continuation_depth += 1;
                prev_continuation_pure_alpha = pure_alpha;
                continue;
            }
            prev_masked_secret_end = false;
            continuation_depth = 0;
            prev_continuation_pure_alpha = false;
        }
        if in_pem_private {
            // Unterminated PEM in a tutorial must not swallow the
            // document: only base64-shaped lines are body; the
            // first prose line ends the block (wave2 M11). No line
            // cap (C3): a 500-line cap leaked body lines 502+ of a
            // long key verbatim. Body-shaped lines after a BEGIN
            // PRIVATE KEY header are masked however many there are;
            // mask_warnings() reports the unterminated block.
            let t = line.trim();
            let body_like = t == "[MASKED]"
                || (!t.is_empty() && t.len() >= 4
                    && t.bytes().all(|b| b.is_ascii_alphanumeric()
                        || matches!(b, b'+' | b'/' | b'=' | b'-' | b'_')))
                || t.starts_with("Proc-Type:")
                || t.starts_with("DEK-Info:");
            if is_pem_end(line) {
                out.push_str("-----END PRIVATE KEY-----");
                in_pem_private = false;
                continue;
            }
            if body_like {
                out.push_str("[MASKED]");
                continue;
            }
            in_pem_private = false;
            // fall through: process this line normally
        }
        if is_pem_private_begin(line) {
            // Keep only the label before the marker; mask the rest of
            // the line too (single-line/escaped PEM bodies).
            let pos = line.to_ascii_uppercase().find("-----BEGIN").unwrap_or(0);
            out.push_str(&line[..pos]);
            out.push_str("-----BEGIN PRIVATE KEY----- [MASKED]");
            if !line[pos..].trim_end()
                .eq_ignore_ascii_case("-----BEGIN PRIVATE KEY----- [MASKED]") {
                count += 1;
            }
            if !is_pem_end(line) { in_pem_private = true; }
            continue;
        }
        if line_needs_masking(line) {
            let (masked, n) = mask_line(line);
            // n may be 0 when an earlier pass already masked the
            // value; the [MASKED] tail is the signal either way.
            continuation_depth = 0;
            prev_continuation_pure_alpha = false;
            prev_masked_secret_end = masked.trim() != "[MASKED]"
                && masked.trim_end()
                    .trim_end_matches(['"', '\'', ';', ',', ')'])
                    .ends_with("[MASKED]");
            out.push_str(&masked);
            count += n;
        } else {
            prev_masked_secret_end = false;
            out.push_str(line);
        }
    }
    if text.ends_with('\n') { out.push('\n'); }
    (out, count)
}

// ---------- masking: obfuscated / split shapes (coder B) ----------
//
// Best-effort boundary, stated plainly: masking is pattern-based.
// This pass adds a detection-normalized view so separator/encoding
// shapes a plain line scan cannot see are still caught:
//   HTML entities (api_key&#61;v, api&#95;key=v), percent-encoding
//   (api_key%3Dv), JSON escapes (api_key\u003dv), zero-width/BOM/
//   soft-hyphen inside the keyword, fullwidth ASCII, markup
//   interleaved with the keyword (api**_key**, <b>api_key</b>=v),
//   separator words (password is v), := / => separators, keyword
//   and value split by a newline, quoted multi-word passphrases,
//   and split secrets whose halves are separated by citation
//   boilerplate or plain spaces (bounded span, see below).
// Normalization is for DETECTION only: the original span is
// replaced, surrounding bytes and line count are preserved.
// NOT covered (documented residuals): homoglyph keywords, encoded
// secrets with no keyword/known prefix (bare base64/hex), short
// all-letter values after a space separator, unquoted multi-word
// passphrases of ordinary words, split secrets separated by more
// than the bounded boilerplate span, novel token formats. Masking
// is a safety net, never a guarantee that nothing can leak.

/// One normalized char and the original byte span it came from.
struct NormChar { ch: char, start: usize, end: usize }

fn entity_char(name: &str) -> Option<char> {
    // Numeric entities, decimal or hex, ASCII range only.
    if let Some(num) = name.strip_prefix('#') {
        let v = if let Some(hex) = num.strip_prefix(['x', 'X']) {
            u32::from_str_radix(hex, 16).ok()?
        } else {
            num.parse::<u32>().ok()?
        };
        return char::from_u32(v).filter(|c| c.is_ascii() && !c.is_ascii_control()
            || *c == '\t' || *c == '\n');
    }
    Some(match name {
        "equals" => '=', "colon" => ':', "quot" => '"', "apos" => '\'',
        "amp" => '&', "lt" => '<', "gt" => '>', "sol" => '/',
        "bsol" => '\\', "lowbar" => '_', "hyphen" | "dash" => '-',
        "period" => '.', "num" => '#', "dollar" => '$',
        "percnt" => '%', "plus" => '+', "semi" => ';', "comma" => ',',
        "lpar" => '(', "rpar" => ')', "lsqb" => '[', "rsqb" => ']',
        "lcub" => '{', "rcub" => '}', "ast" => '*', "grave" => '`',
        "excl" => '!', "quest" => '?', "commat" => '@', "Hat" => '^',
        "verbar" => '|', "tilde" => '~', "nbsp" => ' ',
        _ => return None,
    })
}

/// Largest char boundary <= n (floor_char_boundary, stable-safe).
/// Fixed-byte slices into user text MUST go through this: byte 40
/// inside a multibyte char panicked on the Latitude (wave2).
fn floor_boundary(s: &str, n: usize) -> usize {
    let mut n = n.min(s.len());
    while n > 0 && !s.is_char_boundary(n) { n -= 1; }
    n
}

/// Build the detection-normalized view of `text`.
fn normalize_for_masking(text: &str) -> Vec<NormChar> {
    let bytes = text.as_bytes();
    let mut out: Vec<NormChar> = Vec::with_capacity(text.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let rest = &text[i..];
        let b = bytes[i];
        // HTML entity &...; (bounded)
        if b == b'&' {
            if let Some(semi) = rest[..floor_boundary(rest, 12)].find(';') {
                if let Some(ch) = entity_char(&rest[1..semi]) {
                    out.push(NormChar { ch, start: i, end: i + semi + 1 });
                    i += semi + 1;
                    continue;
                }
            }
        }
        // Percent-encoding %XX -> ASCII
        if b == b'%' && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_hexdigit()
            && bytes[i + 2].is_ascii_hexdigit() {
            if let Ok(v) = u8::from_str_radix(&rest[1..3], 16) {
                if v.is_ascii() && !(v as char).is_ascii_control() {
                    out.push(NormChar { ch: v as char, start: i, end: i + 3 });
                    i += 3;
                    continue;
                }
            }
        }
        // JSON escapes: \uXXXX, \", \\, \/, \n, \t
        if b == b'\\' && i + 1 < bytes.len() {
            let n = bytes[i + 1];
            if n == b'u' && i + 6 <= bytes.len()
                && bytes[i + 2..i + 6].iter().all(|c| c.is_ascii_hexdigit()) {
                if let Ok(v) = u32::from_str_radix(&rest[2..6], 16) {
                    if let Some(ch) = char::from_u32(v)
                        .filter(|c| c.is_ascii()) {
                        out.push(NormChar { ch, start: i, end: i + 6 });
                        i += 6;
                        continue;
                    }
                }
            }
            let esc = match n {
                b'"' => Some('"'), b'\\' => Some('\\'), b'/' => Some('/'),
                b'n' => Some('\n'), b't' => Some('\t'), b'r' => Some('\n'),
                _ => None,
            };
            if let Some(ch) = esc {
                out.push(NormChar { ch, start: i, end: i + 2 });
                i += 2;
                continue;
            }
        }
        // Markup tags <b> </b> <span ...>: dropped for detection.
        if b == b'<' {
            let head = &rest[..floor_boundary(rest, 40)];
            if let Some(gt) = head.find('>') {
                let inner = &head[1..gt];
                let inner = inner.strip_prefix('/').unwrap_or(inner);
                if !inner.is_empty()
                    && inner.bytes().next().map(|c| c.is_ascii_alphabetic())
                        .unwrap_or(false)
                    && inner.bytes().all(|c| c.is_ascii_alphanumeric()
                        || matches!(c, b' ' | b'=' | b'"' | b'\'' | b'-'
                                       | b'_' | b'/' | b'.' | b':' | b'#')) {
                    i += gt + 1;
                    continue;
                }
            }
        }
        let ch = rest.chars().next().unwrap();
        let clen = ch.len_utf8();
        match ch {
            // zero-width / BOM / soft hyphen / word joiner: dropped
            '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{feff}'
            | '\u{00ad}' | '\u{2060}' => {}
            // markdown emphasis/code/strikethrough markers: dropped
            // so api**_key** reads as api_key. Detection-only; a
            // document ABOUT masking may overmask a following value.
            '*' | '`' | '~' => {}
            // fullwidth ASCII -> ASCII, ideographic space -> space
            '\u{ff01}'..='\u{ff5e}' => out.push(NormChar {
                ch: char::from_u32(ch as u32 - 0xfee0).unwrap(),
                start: i, end: i + clen }),
            '\u{3000}' | '\u{00a0}' => out.push(NormChar {
                ch: ' ', start: i, end: i + clen }),
            _ => out.push(NormChar { ch, start: i, end: i + clen }),
        }
        i += clen;
    }
    out
}

const MASK_KEYWORDS_ASSIGN: &[&str] = &[
    "client_secret", "client secret", "access_token", "access token",
    "auth_token", "auth token", "private_key", "private key",
    "access_key", "access key", "secret_key", "secret key",
    "authorization", "api_key", "api-key", "api key", "apikey",
    "passphrase", "pass_phrase", "pass phrase", "password",
    "passwd", "pwd", "secret",
    // Council keyword scope: explicit assignment forms only mask
    // any value; prose ("session notes: ...", "cookie recipe: ...")
    // has no assign separator at the value and stays unmasked
    // unless the following word is itself secret-like.
    "credential", "credentials", "session_id", "session-id",
    "sessionid", "set-cookie", "cookie", "session", "auth",
];

fn norm_token_end(norm: &[NormChar], from: usize) -> usize {
    let mut j = from;
    while j < norm.len() {
        let c = norm[j].ch;
        if c.is_whitespace()
            || matches!(c, ',' | ';' | '"' | '\'' | '<' | '>' | ')'
                           | ']' | '}' | '|') {
            break;
        }
        j += 1;
    }
    j
}

fn norm_span_text(norm: &[NormChar], a: usize, b: usize) -> String {
    norm[a..b].iter().map(|n| n.ch).collect()
}

/// Continuation fragment after a masked value: a secret-like token
/// (digit+alpha, >=6) or a long alnum token, never an ordinary word.
fn continuation_like(tok: &str) -> bool {
    tok.len() >= 6
        && tok.bytes().all(|b| b.is_ascii_alphanumeric()
                               || matches!(b, b'-' | b'_' | b'.' | b'+' | b'/'))
        && ((tok.bytes().any(|b| b.is_ascii_digit())
             && tok.bytes().any(|b| b.is_ascii_alphabetic()))
            || tok.len() >= 14)
}

/// After value end `vend` (norm index), find split-secret
/// continuation spans: up to 3 fragments separated by plain spaces
/// or by bounded citation boilerplate ([...] / (...) <= 160 chars,
/// optionally across newlines). Returns norm-index spans.
fn continuation_spans(norm: &[NormChar], mut pos: usize)
    -> Vec<(usize, usize)>
{
    let mut spans = Vec::new();
    for _ in 0..3 {
        let mut j = pos;
        // skip spaces/tabs (not newlines yet)
        while j < norm.len() && matches!(norm[j].ch, ' ' | '\t') { j += 1; }
        // optional boilerplate bracket, possibly on its own line(s)
        let mut k = j;
        let mut newlines = 0;
        while k < norm.len() && norm[k].ch.is_whitespace() {
            if norm[k].ch == '\n' { newlines += 1; }
            k += 1;
        }
        if k < norm.len() && matches!(norm[k].ch, '[' | '(') && newlines <= 2 {
            let close = if norm[k].ch == '[' { ']' } else { ')' };
            let mut m = k + 1;
            while m < norm.len() && m - k <= 160 && norm[m].ch != close {
                m += 1;
            }
            if m < norm.len() && norm[m].ch == close {
                // boilerplate must look like citation/source matter,
                // not arbitrary bracketed prose
                let inner = norm_span_text(norm, k, m).to_ascii_lowercase();
                if ["source", "citation", "line", "chunk", "evidence",
                    "foldmark", "receipt", "omitted", "section"]
                    .iter().any(|w| inner.contains(w)) {
                    let mut n = m + 1;
                    let mut nl = 0;
                    while n < norm.len() && norm[n].ch.is_whitespace() {
                        if norm[n].ch == '\n' { nl += 1; }
                        n += 1;
                    }
                    if nl <= 2 { j = n; }
                }
            }
        }
        if j >= norm.len() { break; }
        let end = norm_token_end(norm, j);
        if end == j { break; }
        let tok = norm_span_text(norm, j, end);
        // keep a file extension out of the fragment test
        let core = tok.rsplit_once('.')
            .filter(|(stem, ext)| stem.len() >= 6
                    && (2..=5).contains(&ext.len())
                    && ext.bytes().all(|b| b.is_ascii_alphabetic()))
            .map(|(stem, _)| stem).unwrap_or(&tok);
        if !continuation_like(core) { break; }
        spans.push((j, j + core.chars().count()));
        pos = end;
    }
    spans
}

/// Mask obfuscated/split shapes. Returns (text, spans_masked).
/// Spans already exactly [MASKED] are not recounted.
fn mask_obfuscated(text: &str) -> (String, usize) {
    // Cheap gate: nothing to normalize and no keyword/prefix/newline
    // shape -> the plain line pass owns it.
    let lower_probe = text.to_ascii_lowercase();
    let trigger = text.bytes().any(|b| matches!(b, b'&' | b'%' | b'\\'
        | b'<' | b'*' | b'`' | b'~') || b >= 0x80)
        || MASK_KEYWORDS_ASSIGN.iter().any(|k| lower_probe.contains(k))
        || lower_probe.contains("token")
        || lower_probe.contains("bearer")
        || lower_probe.contains("basic")
        || MASK_PREFIXES.iter().any(|p| text.contains(p));
    if !trigger { return (text.to_string(), 0); }

    let norm = normalize_for_masking(text);
    let norm_str: String = norm.iter().map(|n| n.ch).collect();
    let lower = norm_str.to_ascii_lowercase();
    // norm byte offset -> norm index (chars may be multi-byte)
    let mut byte_to_idx = vec![usize::MAX; norm_str.len() + 1];
    {
        let mut off = 0usize;
        for (idx, n) in norm.iter().enumerate() {
            byte_to_idx[off] = idx;
            off += n.ch.len_utf8();
        }
        byte_to_idx[norm_str.len()] = norm.len();
    }
    let mut spans: Vec<(usize, usize)> = Vec::new(); // orig byte spans
    let push_span = |spans: &mut Vec<(usize, usize)>,
                         a: usize, b: usize| {
        let b = b.min(norm.len());
        if a < b && a < norm.len() {
            spans.push((norm[a].start, norm[b - 1].end));
        }
    };

    // Auth scheme split: "Bearer\n<token>" / "Basic\n<base64>"
    // (Council residual: line pass needs scheme+token on one line,
    // keyword pass needs an assignment; bare scheme fell between).
    // Bearer is credential syntax, mask token >=4 after bounded
    // whitespace incl. newlines. Basic is an ordinary word, so its
    // token must look encoded (digit/mixed-case/colon/base64 char,
    // >=8): "Basic calculus" survives, pure-lowercase base64 after
    // Basic remains a declared bounded-pattern limit.
    for scheme in ["bearer", "basic"] {
        let mut from = 0usize;
        while let Some(rel) = lower[from..].find(scheme) {
            let pos = from + rel;
            from = pos + scheme.len();
            let before_ok = pos == 0
                || !lower.as_bytes()[pos - 1].is_ascii_alphanumeric();
            if !before_ok { continue; }
            let Some(&sidx) = byte_to_idx.get(pos) else { continue };
            if sidx == usize::MAX { continue; }
            let mut j = sidx + scheme.len();
            // optional colon: "Bearer:\n<token>"
            if j < norm.len() && norm[j].ch == ':' { j += 1; }
            let mut ws = 0usize;
            let mut newlines = 0usize;
            while j < norm.len() && norm[j].ch.is_whitespace()
                && ws <= 16 && newlines <= 2 {
                if norm[j].ch == '\n' { newlines += 1; }
                j += 1; ws += 1;
            }
            if ws == 0 || j >= norm.len() { continue; }
            let vend = norm_token_end(&norm, j);
            if vend == j { continue; }
            let value = norm_span_text(&norm, j, vend);
            if value.starts_with("[MASKED") { continue; }
            let mask_it = if scheme == "bearer" {
                value.len() >= 4
            } else {
                value.len() >= 8
                    && (value.bytes().any(|b| b.is_ascii_digit())
                        || (value.bytes().any(|b| b.is_ascii_uppercase())
                            && value.bytes().any(|b| b.is_ascii_lowercase()))
                        || value.contains(':')
                        || value.bytes().any(|b| matches!(b, b'+' | b'/' | b'=')))
            };
            if mask_it {
                push_span(&mut spans, j, vend);
                for (a, b) in continuation_spans(&norm, vend) {
                    push_span(&mut spans, a, b);
                }
            }
        }
    }
    // Keyword assignments in the normalized view.
    for (key, allow_assign) in MASK_KEYWORDS_ASSIGN.iter()
        // bare "token"/"bearer_token": explicit =/: assignment
        // masks any value (split continuation leaked otherwise);
        // space-separated prose ("token budget: 8000") has no
        // assign separator at the value and stays unmasked.
        .map(|k| (*k, true)).chain([("token", true)]) {
        let mut from = 0usize;
        while let Some(rel) = lower[from..].find(key) {
            let pos = from + rel;
            from = pos + key.len();
            // longer known keyword at same pos owns this match
            // (session inside session_id must not mask "id=<v>")
            if MASK_KEYWORDS_ASSIGN.iter().chain(["token"].iter())
                .any(|k| k.len() > key.len()
                    && lower[pos..].starts_with(k)) { continue; }
            // env-style suffix component (OPENAI_API_KEY,
            // my_password) is a boundary; alphanumerics are not
            let before_ok = pos == 0
                || !lower.as_bytes()[pos - 1].is_ascii_alphanumeric();
            let after_idx = pos + key.len();
            let after_ok = after_idx >= lower.len()
                || !lower.as_bytes()[after_idx].is_ascii_alphanumeric();
            if !before_ok || !after_ok { continue; }
            let Some(&kidx) = byte_to_idx.get(after_idx) else { continue };
            if kidx == usize::MAX { continue; }
            // Parse separator run in norm chars: spaces/newlines,
            // :=, =>, =, :, |, brackets/quotes, or word is/equals.
            let mut j = kidx;
            let mut has_assign = false;
            let mut sep_chars = 0usize;
            loop {
                if j >= norm.len() || sep_chars > 14 { break; }
                let c = norm[j].ch;
                if matches!(c, ' ' | '\t' | '\n' | '\r') { j += 1; sep_chars += 1; continue; }
                if matches!(c, '=' | ':') { has_assign = true; j += 1; sep_chars += 1; continue; }
                if matches!(c, '>' | '|' | '(' | '{') { j += 1; sep_chars += 1; continue; }
                if c == '[' {
                    // [MASKED]/[EMAIL] is a value, not a separator:
                    // consuming its bracket re-masked the marker
                    // every iteration (count inflation, [[MASKED]]).
                    let ahead = norm_span_text(&norm, j,
                        (j + 8).min(norm.len()));
                    if ahead.starts_with("[MASKED]")
                        || ahead.starts_with("[EMAIL]") { break; }
                    j += 1; sep_chars += 1; continue;
                }
                // closing quote of a JSON key: "api_key": "v"
                if matches!(c, '"' | '\'') {
                    let mut m = j + 1;
                    while m < norm.len() && matches!(norm[m].ch, ' ' | '\t') { m += 1; }
                    if m < norm.len() && matches!(norm[m].ch, ':' | '=') {
                        j += 1; sep_chars += 1; continue;
                    }
                    break;
                }
                // word separators: "password is v", "api_key equals v"
                let word: String = norm[j..].iter().take(6)
                    .map(|n| n.ch.to_ascii_lowercase()).collect();
                if word.starts_with("is")
                    && norm.get(j + 2).map(|n| n.ch.is_whitespace())
                        .unwrap_or(false) {
                    j += 2; sep_chars += 2; continue;
                }
                if word.starts_with("equals")
                    && norm.get(j + 6).map(|n| n.ch.is_whitespace())
                        .unwrap_or(false) {
                    has_assign = true; j += 6; sep_chars += 6; continue;
                }
                break;
            }
            // filename separators directly attached: key-value,
            // key_value (only when no assign separator found)
            if !has_assign && j == kidx {
                let mut m = j;
                while m < norm.len()
                    && matches!(norm[m].ch, '-' | '_') && m - j < 4 {
                    m += 1;
                }
                if m > j { j = m; }
            }
            if j == kidx { continue; } // no separator at all
            if j >= norm.len() { continue; }
            // already masked: fixed point, never recount/respan
            if norm_span_text(&norm, j, (j + 8).min(norm.len()))
                    .starts_with("[MASKED]")
                || norm_span_text(&norm, j, (j + 7).min(norm.len()))
                    .starts_with("[EMAIL]") {
                continue;
            }
            // Quoted value: mask inside quotes, spaces included.
            if matches!(norm[j].ch, '"' | '\'') {
                let q = norm[j].ch;
                let mut m = j + 1;
                while m < norm.len() && m - j <= 256 && norm[m].ch != q
                    && norm[m].ch != '\n' {
                    m += 1;
                }
                if m > j + 1 && (has_assign || allow_assign) {
                    push_span(&mut spans, j + 1, m);
                    for (a, b) in continuation_spans(&norm, m + 1) {
                        push_span(&mut spans, a, b);
                    }
                }
                continue;
            }
            let vend = norm_token_end(&norm, j);
            if vend == j { continue; }
            let value = norm_span_text(&norm, j, vend);
            // Bearer/Basic scheme: mask scheme+token together
            let vend = if value.eq_ignore_ascii_case("bearer")
                || value.eq_ignore_ascii_case("basic") {
                let mut m = vend;
                while m < norm.len()
                    && matches!(norm[m].ch, ' ' | '\t') { m += 1; }
                norm_token_end(&norm, m).max(vend)
            } else { vend };
            let value = norm_span_text(&norm, j, vend);
            let core = value.rsplit_once('.')
                .filter(|(stem, ext)| !has_assign && stem.len() >= 8
                        && (2..=5).contains(&ext.len())
                        && ext.bytes().all(|b| b.is_ascii_alphabetic()))
                .map(|(stem, _)| stem.len()).unwrap_or(value.len());
            let mask_it = if has_assign && allow_assign {
                core >= 1
            } else {
                secret_like_value(&value[..core])
            };
            if mask_it {
                push_span(&mut spans, j,
                    j + value[..core].chars().count());
                for (a, b) in continuation_spans(&norm, vend) {
                    push_span(&mut spans, a, b);
                }
            }
        }
    }
    // Known token prefixes in the normalized view (+ split halves).
    for prefix in MASK_PREFIXES {
        if *prefix == "-----BEGIN" { continue; } // PEM: line pass owns
        // case-insensitive: SK-/Ghp_ leaked with exact-case match
        let prefix_lower = prefix.to_ascii_lowercase();
        let mut from = 0usize;
        while let Some(rel) = lower[from..].find(&prefix_lower) {
            let pos = from + rel;
            from = pos + prefix.len();
            let Some(&pidx) = byte_to_idx.get(pos) else { continue };
            if pidx == usize::MAX { continue; }
            let vend = norm_token_end(&norm, pidx);
            if vend - pidx >= prefix.len() + 6 {
                push_span(&mut spans, pidx, vend);
                for (a, b) in continuation_spans(&norm, vend) {
                    push_span(&mut spans, a, b);
                }
            }
        }
    }
    if spans.is_empty() { return (text.to_string(), 0); }
    spans.sort();
    // merge overlaps: partial overlap appended span tail verbatim
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(spans.len());
    for (a, b) in spans {
        if let Some(last) = merged.last_mut() {
            if a < last.1 { last.1 = last.1.max(b); continue; }
        }
        merged.push((a, b));
    }
    let spans = merged;
    let mut out = String::with_capacity(text.len());
    let mut count = 0usize;
    let mut cursor = 0usize;
    for (a, b) in spans {
        if a < cursor { continue; } // overlap: already masked
        out.push_str(&text[cursor..a]);
        if &text[a..b] == "[MASKED]" || &text[a..b] == "[EMAIL]" {
            out.push_str(&text[a..b]);
        } else {
            out.push_str("[MASKED]");
            count += 1;
        }
        cursor = b;
    }
    out.push_str(&text[cursor..]);
    (out, count)
}

const MASK_KEYWORDS: &[&str] = &[
    "api_key", "apikey", "api-key", "api key", "secret", "password",
    "passwd", "pwd", "passphrase", "pass_phrase", "pass phrase",
    "access_token", "access token", "auth_token",
    "auth token", "private_key", "private key", "access_key",
    "access key", "client_secret", "client secret", "secret_key",
    "secret key", "authorization", "bearer", "basic", "token", "eyJ",
    "credential", "session", "cookie", "auth",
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
        if matches!(lower, b'a' | b'b' | b'c' | b'd' | b'e' | b'g' | b'h' | b'n' | b'p' | b's' | b't' | b'x' | b'-') {
            let rest = &line[i..];
            for kw in MASK_KEYWORDS {
                if rest.len() >= kw.len()
                    && rest.as_bytes()[..kw.len()].eq_ignore_ascii_case(kw.as_bytes()) {
                    return true;
                }
            }
            for pre in MASK_PREFIXES {
                if rest.len() >= pre.len()
                    && rest.as_bytes()[..pre.len()]
                        .eq_ignore_ascii_case(pre.as_bytes()) {
                    return true;
                }
            }
            if rest.starts_with("eyJ") { return true; }
        }
    }
    false
}

/// Does this token look like a secret value rather than an ordinary
/// word? Used only for filename-style separators (space/dash/
/// underscore after a keyword), where masking every following word
/// would eat prose: "secret recipe" / "password policy" survive,
/// "secret_filenameSecret123" / "password hunter2value" do not.
/// Bound: a short all-letter value after a space separator is NOT
/// caught by this shape (documented residual); `key=value` /
/// `key: value` masking has no such requirement.
fn secret_like_value(v: &str) -> bool {
    let has_digit = v.bytes().any(|b| b.is_ascii_digit());
    let has_alpha = v.bytes().any(|b| b.is_ascii_alphabetic());
    let has_upper = v.bytes().any(|b| b.is_ascii_uppercase());
    let has_lower = v.bytes().any(|b| b.is_ascii_lowercase());
    (v.len() >= 8 && has_digit && has_alpha)
        || (v.len() >= 16 && has_upper && has_lower)
        || (v.len() >= 10 && v.bytes().all(|b| b.is_ascii_digit()))
}

fn mask_line(line: &str) -> (String, usize) {
    // Iterative, single candidate collection (wave2): the old
    // tail-recursion rescanned + lowercased the whole remaining
    // line per secret (quadratic) and overflowed the stack at
    // ~2,000 secrets on one line (20k = abort, a DoS). Now every
    // keyword occurrence is collected once, sorted, and applied
    // left-to-right; head segments get PII/prefix/Bearer masking.
    // A key must be a whole token OR an env-style suffix component
    // (OPENAI_API_KEY, my_password, db_password): preceded by
    // '_'/ '-' is a component boundary, preceded by alphanumerics
    // is not ("secretary:", "passwords" stay unmasked).
    let lower = line.to_ascii_lowercase();
    // (key_pos, value_start, value_end, is_password_family)
    let mut cands: Vec<(usize, usize, usize, bool)> = Vec::new();
    // (key, allow `key=value`/`key: value` assignment masking).
    // Bare "token" is filename-shape only: "token budget: 8000" is
    // ordinary prose in this app's own packages.
    for (key, allow_assign) in [
                ("client_secret", true), ("client secret", true),
                ("access_token", true), ("access token", true),
                ("auth_token", true), ("auth token", true),
                ("private_key", true), ("private key", true),
                ("access_key", true), ("access key", true),
                ("secret_key", true), ("secret key", true),
                ("authorization", true), ("api_key", true),
                ("api-key", true), ("api key", true), ("apikey", true),
                ("passphrase", true), ("pass_phrase", true),
                ("pass phrase", true), ("password", true),
                ("passwd", true), ("pwd", true), ("secret", true),
                ("credential", true), ("credentials", true),
                ("session_id", true), ("session-id", true),
                ("sessionid", true), ("set-cookie", true),
                ("cookie", true), ("session", true), ("auth", true),
                ("token", false)] {
        let pw_family = matches!(key, "password" | "passwd" | "pwd"
            | "passphrase" | "pass_phrase" | "pass phrase");
        let mut from = 0usize;
        while let Some(rel) = lower[from..].find(key) {
            let pos = from + rel;
            from = pos + key.len();
            if ["client_secret","access_token","auth_token",
                "private_key","access_key","secret_key","api_key",
                "session_id","session-id","sessionid","set-cookie",
                "credentials","bearer_token"]
                .iter().any(|k| k.len() > key.len()
                    && lower[pos..].starts_with(k)) { continue; }
            let before_ok = pos == 0
                || !lower.as_bytes()[pos - 1].is_ascii_alphanumeric();
            let after_idx = pos + key.len();
            let after_ok = after_idx >= lower.len()
                || !lower.as_bytes()[after_idx].is_ascii_alphanumeric();
            if !before_ok || !after_ok { continue; }
            let after = &line[after_idx..];
            let mut found_here = false;
            if allow_assign {
                if let Some(sep) = after.find([':', '=']) {
                    if sep <= 4 {
                        let vstart = after_idx + sep + 1;
                        let rest = &line[vstart..];
                        let lead = rest.len() - rest.trim_start().len();
                        let vrest = &rest[lead..];
                        let (q, inner) = if vrest.starts_with('"')
                            || vrest.starts_with('\'') {
                            (1usize, &vrest[1..])
                        } else { (0usize, vrest) };
                        let mut vend_rel = inner.find(|c: char|
                            c.is_whitespace()
                            || matches!(c, ',' | ';' | '"' | '\''))
                            .unwrap_or(inner.len());
                        // "Authorization: Bearer <token>": scheme word
                        // is not the secret; mask the token too.
                        let scheme = inner[..vend_rel].to_ascii_lowercase();
                        if scheme == "bearer" || scheme == "basic" {
                            let after_scheme = &inner[vend_rel..];
                            let lead2 = after_scheme.len()
                                - after_scheme.trim_start().len();
                            let tok = &after_scheme[lead2..];
                            let tok_len = tok.find(|c: char|
                                c.is_whitespace()
                                || matches!(c, ',' | ';' | '"' | '\''))
                                .unwrap_or(tok.len());
                            vend_rel += lead2 + tok_len;
                        }
                        if vend_rel >= 1 {
                            let keep = vstart + lead + q;
                            let mut vend = keep + vend_rel;
                            vend = extend_value_tail(line, vend, pw_family);
                            cands.push((pos, keep, vend, pw_family));
                            found_here = true;
                        }
                    }
                }
            }
            if !found_here {
                // Filename shape: `api_key filenameSecret123.md`,
                // `secret_filenameSecret123` — separator run of
                // space/dash/underscore, then a secret-LIKE value.
                let sep_len = after.bytes()
                    .take_while(|b| matches!(b, b' ' | b'\t' | b'-' | b'_'))
                    .count();
                if (1..=4).contains(&sep_len) {
                    let vstart = after_idx + sep_len;
                    let vrest = &line[vstart..];
                    let mut vend_rel = vrest.find(|c: char|
                        c.is_whitespace()
                        || matches!(c, ',' | ';' | '"' | '\'' | '<' | '>'
                                       | ')' | ']' | '}' | '|'))
                        .unwrap_or(vrest.len());
                    if let Some(dot) = vrest[..vend_rel].rfind('.') {
                        let ext = &vrest[dot + 1..vend_rel];
                        if dot >= 8 && (2..=5).contains(&ext.len())
                            && ext.bytes().all(|b| b.is_ascii_alphabetic()) {
                            vend_rel = dot;
                        }
                    }
                    if secret_like_value(&vrest[..vend_rel]) {
                        cands.push((pos, vstart, vstart + vend_rel,
                                    pw_family));
                    }
                }
            }
        }
    }
    if cands.is_empty() { return mask_line_no_keyword(line); }
    cands.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    let mut out = String::with_capacity(line.len());
    let mut count = 0usize;
    let mut cursor = 0usize;
    for (pos, keep, vend, _) in cands {
        if pos < cursor || keep < cursor { continue; }
        let (head, head_n) = mask_line_no_keyword(&line[cursor..keep]);
        out.push_str(&head);
        count += head_n;
        if matches!(&line[keep..vend], "[MASKED]" | "[EMAIL]") {
            out.push_str(&line[keep..vend]);
        } else {
            // Already-masked first word + passphrase tail: the
            // span contains "[MASKED] word word" — replace whole.
            out.push_str("[MASKED]");
            count += 1;
        }
        cursor = vend;
    }
    let (tail, tail_n) = mask_line_no_keyword(&line[cursor..]);
    out.push_str(&tail);
    (out, count + tail_n)
}

/// Extend a masked value span over continuations that are part of
/// the same secret: comma-attached fragments (`secret = abc123,
/// def456` without space) and, for password-family keys, an
/// unquoted passphrase tail of >=2 ordinary words (up to 7 more
/// words; a single following word is prose, e.g. "... end").
fn extend_value_tail(line: &str, mut vend: usize, pw_family: bool) -> usize {
    // comma-attached secret-like fragments
    loop {
        let rest = &line[vend..];
        if !rest.starts_with(',') { break; }
        let tok = &rest[1..];
        let tok_len = tok.find(|c: char| c.is_whitespace()
            || matches!(c, ',' | ';' | '"' | '\'')).unwrap_or(tok.len());
        let frag = &tok[..tok_len];
        if frag.len() >= 4
            && frag.bytes().any(|b| b.is_ascii_digit())
            && frag.bytes().any(|b| b.is_ascii_alphabetic())
            && frag.bytes().all(|b| b.is_ascii_alphanumeric()
                || matches!(b, b'-' | b'_' | b'.' | b'+' | b'/')) {
            vend += 1 + tok_len;
        } else { break; }
    }
    if !pw_family { return vend; }
    // passphrase tail: scan ordinary words after single spaces
    let mut words: Vec<usize> = Vec::new(); // end offsets
    let mut i = vend;
    while words.len() < 7 {
        let rest = &line[i..];
        if !rest.starts_with(' ') || rest.starts_with("  ") { break; }
        let word = &rest[1..];
        let wlen = word.find(|c: char| !(c.is_ascii_alphabetic()
            || c == '\'' || c == '-')).unwrap_or(word.len());
        let w = &word[..wlen];
        // ordinary word, not a keyword assignment start
        if wlen < 2 || !w.bytes().next().unwrap().is_ascii_alphabetic()
            || word[wlen..].starts_with(['=', ':']) {
            break;
        }
        i += 1 + wlen;
        words.push(i);
    }
    if words.len() >= 2 { *words.last().unwrap() } else { vend }
}

/// Mask a span with no keyword assignment: Bearer <token> (any
/// case, any whitespace run), known token prefixes (any case),
/// JWTs, then PII. Iterative: recursion per Bearer token was part
/// of the 20k-secrets stack overflow.
fn mask_line_no_keyword(line: &str) -> (String, usize) {
    let lower = line.to_ascii_lowercase();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut from = 0usize;
    while let Some(rel) = lower[from..].find("bearer") {
        let pos = from + rel;
        from = pos + 6;
        let before_ok = pos == 0
            || !lower.as_bytes()[pos - 1].is_ascii_alphanumeric();
        if !before_ok { continue; }
        let rest = &line[pos + 6..];
        let ws = rest.len() - rest.trim_start().len();
        if ws == 0 { continue; }
        let vstart = pos + 6 + ws;
        let end = line[vstart..].find(char::is_whitespace)
            .map(|e| vstart + e).unwrap_or(line.len());
        if end - vstart >= 8 && &line[vstart..end] != "[MASKED]" {
            spans.push((vstart, end));
            from = end;
        }
    }
    if spans.is_empty() { return mask_prefixes_and_pii(line); }
    let mut out = String::with_capacity(line.len());
    let mut count = 0usize;
    let mut cursor = 0usize;
    for (a, b) in spans {
        if a < cursor { continue; }
        let (head, n) = mask_prefixes_and_pii(&line[cursor..a]);
        out.push_str(&head);
        count += n;
        out.push_str("[MASKED]");
        count += 1;
        cursor = b;
    }
    let (tail, n) = mask_prefixes_and_pii(&line[cursor..]);
    out.push_str(&tail);
    (out, count + n)
}

fn mask_prefixes_and_pii(line: &str) -> (String, usize) {
    // Single span collection + one rebuild (wave2): replace_range
    // per secret was O(n^2) memmove on a 20k-secret line. Prefix
    // match is case-insensitive: SK-/Ghp_ leaked before.
    let lower = line.to_ascii_lowercase();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for prefix in ["sk-proj-", "sk_live_", "rk_live_", "github_pat_",
                   "ghp_", "gho_", "ghu_", "akia", "xoxb-", "xoxp-",
                   "aiza", "-----begin", "glpat-", "hf_", "npm_",
                   "pypi-", "dop_v1_", "sk-"] {
        let mut from = 0usize;
        while let Some(rel) = lower[from..].find(prefix) {
            let pos = from + rel;
            from = pos + prefix.len();
            let end = line[pos..].find(|c: char| c.is_whitespace()
                || c == '"' || c == '\'')
                .map(|e| pos + e).unwrap_or(line.len());
            if end - pos >= prefix.len() + 6 {
                spans.push((pos, end));
                from = end;
            }
        }
    }
    // Bare JWT: eyJ<header>.<payload>.<signature>, base64url.
    let mut from = 0usize;
    while let Some(rel) = line[from..].find("eyJ") {
        let pos = from + rel;
        from = pos + 3;
        let end = line[pos..].find(|c: char|
            !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')))
            .map(|e| pos + e).unwrap_or(line.len());
        let tok = &line[pos..end];
        let parts: Vec<&str> = tok.split('.').collect();
        if parts.len() == 3 && parts.iter().all(|p| p.len() >= 8) {
            spans.push((pos, end));
            from = end;
        }
    }
    let (mut result, mut count) = if spans.is_empty() {
        (line.to_string(), 0)
    } else {
        spans.sort();
        let mut out = String::with_capacity(line.len());
        let mut n = 0usize;
        let mut cursor = 0usize;
        for (a, b) in spans {
            if a < cursor { continue; }
            out.push_str(&line[cursor..a]);
            out.push_str("[MASKED]");
            n += 1;
            cursor = b;
        }
        out.push_str(&line[cursor..]);
        (out, n)
    };
    let (masked, n) = mask_pii(&result);
    result = masked;
    count += n;
    (result, count)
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

/// Byte length of a PII group separator at `i` (0 = none). The set
/// is shared by phone/CNIC/card matching and MUST stay a subset of
/// the separators the large-input prescreen in modes.rs keeps its
/// digit count across, or large inputs leak (the +92 (300) bug).
/// Includes NBSP / narrow NBSP (copy-pasted numbers).
fn pii_sep_len(b: &[u8], i: usize, dot_underscore: bool) -> usize {
    // Separator RUN up to 2 chars (wave2): "4242  4242" double
    // space and "35202  1234567  1" leaked with single-sep matching.
    if b[i..].starts_with("\u{a0}".as_bytes()) { return 2; }
    if b[i..].starts_with("\u{202f}".as_bytes()) { return 3; }
    let is_sep = |c: u8| matches!(c, b' ' | b'\t' | b'\n' | b'\r' | b'-' | b'/' | b'\\')
        || (dot_underscore && matches!(c, b'.' | b'_'));
    let mut n = 0;
    while n < 2 && b.get(i + n).map(|c| is_sep(*c)).unwrap_or(false) {
        n += 1;
    }
    n
}

/// Spaced/dashed payment card: digit groups (single space, dash,
/// slash or backslash separators), 13-19 digits total, Luhn-valid. Without this the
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
        let sep = pii_sep_len(b, i, true);
        if sep > 0
            && b.get(i + sep).map(|c| c.is_ascii_digit()).unwrap_or(false)
            && digits.len() < 19 {
            i += sep;
        } else { break; }
    }
    best
}

fn digit_run(s: &str, start: usize, count: usize) -> bool {
    s.as_bytes().get(start..start + count)
        .map(|b| b.iter().all(|c| c.is_ascii_digit()))
        .unwrap_or(false)
}

/// CNIC: 5 digits, sep, 7 digits, sep, 1 digit. Sep is any
/// pii_sep_len separator ('-', ' ', '.', '/', '\\', '_', tab, NBSP);
/// the two separators need not match ("35202-1234567/1").
fn match_cnic_span(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if !digit_run(s, 0, 5) {
        return None;
    }
    let sep1 = pii_sep_len(b, 5, true);
    if sep1 == 0 || !digit_run(s, 5 + sep1, 7) {
        return None;
    }
    let mid = 5 + sep1 + 7;
    let sep2 = pii_sep_len(b, mid, true);
    if sep2 == 0 || !digit_run(s, mid + sep2, 1) {
        return None;
    }
    let end = mid + sep2 + 1;
    // not part of a longer digit run
    if b.get(end).map(|c| c.is_ascii_digit()).unwrap_or(false) {
        return None;
    }
    Some(end)
}

/// Pakistani phone: (+92|0092|0) plus 9-10 subscriber digits
/// (10 after the trunk 0; second digit non-zero so dates/references
/// starting 00 are not swallowed), in digit groups separated by
/// any pii_sep_len separator and/or brackets: "(0300) 1234567",
/// "+92 (300) 1234567", "(+92) 300 1234567", "+92/300/1234567",
/// "0300/1234567", "+92 (300) 123-4567" all match. Grouping is
/// free-form; only the digit sequence and total length validate,
/// so a following ordinary number is not swallowed (the longest
/// valid group-end wins) and an over-long digit run does not match
/// at a shorter group boundary inside the same group.
fn match_phone_span(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = 0usize;
    if matches!(b.first(), Some(b'(') | Some(b'[')) {
        i = 1;
    }
    let plus = b.get(i) == Some(&b'+');
    if plus {
        i += 1;
    }
    // Collect digit groups: (end position, cumulative digits).
    let mut digits = String::new();
    let mut ends: Vec<(usize, usize, usize)> = Vec::new(); // end, digits, groups
    loop {
        if matches!(b.get(i), Some(b'(') | Some(b'[')) {
            i += 1;
        }
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() && digits.len() < 16 {
            digits.push(b[i] as char);
            i += 1;
        }
        if i == start {
            break;
        }
        // A group cut short by the 14-digit cap is one over-long
        // run: it records no end (so it cannot match at a shorter
        // boundary inside itself), but earlier complete groups
        // still can ("+92 300 1234567 2026" masks the phone).
        if b.get(i).map(|c| c.is_ascii_digit()).unwrap_or(false) {
            break;
        }
        ends.push((i, digits.len(), ends.len() + 1));
        if digits.len() >= 16 {
            break;
        }
        // Transition to the next group: closing bracket and/or a
        // separator, in either order ("(300) 123", "300 ) 123").
        let mut j = i;
        let mut moved = false;
        if matches!(b.get(j), Some(b')') | Some(b']')) {
            j += 1;
            moved = true;
        }
        let sep = pii_sep_len(b, j, true);
        if sep > 0 {
            j += sep;
            moved = true;
            if matches!(b.get(j), Some(b')') | Some(b']')) {
                j += 1;
            }
        }
        let next_digit = b.get(j).map(|c| c.is_ascii_digit()).unwrap_or(false)
            || (matches!(b.get(j), Some(b'(') | Some(b'['))
                && b.get(j + 1).map(|c| c.is_ascii_digit()).unwrap_or(false));
        if moved && next_digit {
            i = j;
        } else {
            break;
        }
    }
    // PK shapes as before, plus generic international (+44...,
    // +1...) and grouped US numbers (415-555-0132): wave2 leak.
    // Grouped-only for bare 10/11-digit so plain references and
    // dates survive; '+' numbers are phone-shaped by construction.
    let valid = |n: usize, groups: usize| -> bool {
        let d = &digits[..n];
        if plus {
            !d.starts_with('0') && (10..=15).contains(&n)
        } else if d.starts_with("0092") {
            (13..=14).contains(&n)
        } else if d.starts_with('0') {
            !d[1..].starts_with('0') && n == 11
        } else if n == 10 {
            matches!(d.as_bytes()[0], b'2'..=b'9') && groups >= 3
        } else if n == 11 {
            d.starts_with('1') && groups >= 3
        } else {
            false
        }
    };
    ends.iter().rev()
        .find(|(_, n, g)| valid(*n, *g))
        .map(|(end, _, _)| *end)
}

/// IBAN: 2 letters, 2 digits, then alnum groups (space/dash/slash
/// separators between groups of 4 allowed),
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
        } else if matches!(b[i], b' ' | b'\t' | b'-' | b'/' | b'\\')
            && compact.len() >= 4 && compact.len() % 4 == 0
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
        && s.chars().all(|c| c.is_ascii_digit()
            || matches!(c, '-' | ' ' | '.' | '_'))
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
    fn c3_newline_split_secret_second_half_masked() {
        // Council C3: value split by newline — first half masked,
        // bare-token continuation line leaked verbatim.
        for (src, leak) in [
            ("api_key = firsthalf123\nsecondhalf456789\nnormal text\n",
             "secondhalf456789"),
            ("token sk-proj-abcdefghijklmnop\nqrstuvwxyz1234567890\nnormal\n",
             "qrstuvwxyz1234567890"),
            ("api_key = abcdefghij\nklmnopqrst123456\nnormal\n",
             "klmnopqrst123456"),
            ("password = firsthalf123\nsecondhalf456789\nnormal\n",
             "secondhalf456789"),
        ] {
            let masked = mask_secrets(src);
            assert!(!masked.contains(leak),
                "newline-split second half leaked: {masked:?}");
            assert!(masked.contains("normal"), "prose eaten: {masked:?}");
        }
        // Ordinary prose after a masked assignment survives.
        let ok = mask_secrets(
            "api_key = abc123xyz\nThe next paragraph explains limits.\n");
        assert!(ok.contains("The next paragraph explains limits."), "{ok}");
    }

    #[test]
    fn c3_unterminated_pem_over_501_lines_no_leak_warns() {
        // Council C3: 600 body lines, no END: cap leaked ~98 lines,
        // no warning, completeness complete.
        let mut src = String::from("-----BEGIN PRIVATE KEY-----\n");
        for i in 0..600 {
            src.push_str(&format!(
                "QUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVphYmNkZWZnaGlqa2xtbm9wcXJzdHV2d3h5ejAxMjM0NTY3ODkw{i:04}\n"));
        }
        let masked = mask_secrets(&src);
        assert!(!masked.contains("QUJDREVG"),
            "unterminated PEM body leaked past cap");
        let warnings = mask_warnings(&src);
        assert!(warnings.iter().any(|w| w.contains("unterminated")
                && w.contains("incomplete")),
            "unterminated PEM must warn incomplete: {warnings:?}");
        assert!(!crate::loss::Completeness::from_warnings(&warnings)
            .is_complete());
        // Terminated long PEM: fully masked, no warning.
        let terminated = format!("{src}-----END PRIVATE KEY-----\nafter\n");
        let masked = mask_secrets(&terminated);
        assert!(!masked.contains("QUJDREVG"), "terminated PEM leaked");
        assert!(masked.contains("after"));
        assert!(mask_warnings(&terminated).is_empty(),
            "terminated PEM warned: {:?}", mask_warnings(&terminated));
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
        // separator variants: brackets, slash, backslash, underscore,
        // tab, NBSP, split subscriber group — none may leak
        for src in ["call +92 (300) 1234567 today", "call (0300) 1234567 today",
                    "call (+92) 300 1234567 today", "call +92/300/1234567 today",
                    "call 0300/1234567 today", "call +92 (300) 123-4567 today",
                    "call 0300\\1234567 today", "call 0300_1234567 today",
                    "call +92\t300\t1234567 today",
                    "call +92\u{a0}300\u{a0}1234567 today",
                    "cnic 35202/1234567/1 here", "cnic 35202-1234567/1 here",
                    "card 4242/4242/4242/4242 ok"] {
            let masked = mask_secrets(src);
            for leak in ["1234567", "35202", "4242"] {
                assert!(!masked.contains(leak), "leaked {leak} in {src:?}: {masked}");
            }
        }
        // slash dates / fractions are not phones
        assert_eq!(mask_secrets("sessional on 2026/12/18, ratio 3/4"),
                   "sessional on 2026/12/18, ratio 3/4");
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
                out.extend_from_slice(&crc32(data).to_le_bytes());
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
        assert!(zip_entry_budgeted(&zip, "b.txt", &mut DecompressBudget::new()).is_some());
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
                out.extend_from_slice(&crc32(data).to_le_bytes());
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
        let (text, warnings) = extract_slides_warn(&stored_zip(&refs))
            .expect("slides extract");
        assert!(warnings.join("; ").contains("slide3"),
            "numbering gap must be loud: {warnings:?}");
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
        // Labelled refusal: unmapped glyphs + OCR disabled named,
        // never garbage-as-success and never "found nothing".
        assert!(err.contains("ocr_disabled")
            && err.contains("no Unicode mapping"), "{err}");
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
    fn bundled_ocr_pack_requires_all_three_hash_pins() {
        // Pack discovery must refuse a pack whose binary, eng or urd
        // hash is missing/mismatched — never execute or trust it.
        let dir = std::env::temp_dir().join(format!(
            "foldmark-ocr-pack-test-{}", std::process::id()));
        let ocr = dir.join("ocr");
        std::fs::create_dir_all(ocr.join("tessdata")).unwrap();
        let bin = ocr.join("tesseract");
        std::fs::write(&bin, b"fake-tesseract").unwrap();
        std::fs::write(ocr.join("tessdata/eng.traineddata"), b"eng-data").unwrap();
        std::fs::write(ocr.join("tessdata/urd.traineddata"), b"urd-data").unwrap();
        let h = |b: &[u8]| crate::sha256::sha256_hex(b);
        let manifest = format!(
            "{{\"sha256\":\"{}\",\"eng_sha256\":\"{}\",\"urd_sha256\":\"{}\"}}",
            h(b"fake-tesseract"), h(b"eng-data"), h(b"urd-data"));
        std::fs::write(ocr.join("ocr-pack.json"), &manifest).unwrap();
        assert!(bundled_ocr_hash_ok(&ocr, &bin), "valid pack refused");
        // Tampered tessdata: refused even though the binary pin matches.
        std::fs::write(ocr.join("tessdata/urd.traineddata"), b"swapped").unwrap();
        assert!(!bundled_ocr_hash_ok(&ocr, &bin), "tampered urd accepted");
        std::fs::write(ocr.join("tessdata/urd.traineddata"), b"urd-data").unwrap();
        // Missing urd pin: refused (fail closed, no eng-only degrade).
        std::fs::write(ocr.join("ocr-pack.json"), format!(
            "{{\"sha256\":\"{}\",\"eng_sha256\":\"{}\"}}",
            h(b"fake-tesseract"), h(b"eng-data"))).unwrap();
        assert!(!bundled_ocr_hash_ok(&ocr, &bin), "unpinned urd accepted");
        // No manifest at all: refused.
        std::fs::remove_file(ocr.join("ocr-pack.json")).unwrap();
        assert!(!bundled_ocr_hash_ok(&ocr, &bin), "unpinned pack accepted");
        let _ = std::fs::remove_dir_all(&dir);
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

    #[test]
    fn heading_line_preserved_in_chunk_text_b5() {
        // B5 negative test: heading characters must survive in chunk
        // TEXT, not only metadata; ALL-CAPS table header likewise.
        let body = "limits and continuity explained in detail here. ".repeat(10);
        let text = format!("# Token Budgeting\n{body}\n3.2 Retrieval Bounds\n{body}\n| NAME | VALUE |\n|---|---|\n| alpha | 42 |\n{body}");
        let chunks = chunk_text(&text, "markdown");
        let joined: String = chunks.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join("\n");
        assert!(joined.contains("# Token Budgeting"), "{joined}");
        assert!(joined.contains("3.2 Retrieval Bounds"), "{joined}");
        assert!(joined.contains("| NAME | VALUE |"), "{joined}");
    }

    #[test]
    fn code_sanitise_preserves_whitespace_b6() {
        // B6 negative test: one garbage char in Python must not
        // collapse indentation anywhere in the file.
        let src = "def f():\n    if True:\n        return 1\u{FFFD}\n\n\n    x  =  2\n";
        let (clean, removed) = sanitize_preserving_whitespace(src);
        assert_eq!(removed, 1);
        assert_eq!(clean, "def f():\n    if True:\n        return 1\n\n\n    x  =  2\n");
        let (text, warnings) = extract_text_with_warnings("code", "f.py", src.as_bytes()).unwrap();
        assert!(text.contains("        return 1"), "{text:?}");
        assert!(text.contains("    x  =  2"), "{text:?}");
        assert!(!warnings.is_empty());
    }

    #[test]
    fn zip_diagnosis_names_refused_features_b4() {
        fn local_header(flags: u16, method: u16, comp: u32, uncomp: u32) -> Vec<u8> {
            let mut v = Vec::new();
            v.extend_from_slice(b"PK\x03\x04");
            v.extend_from_slice(&20u16.to_le_bytes()); // version
            v.extend_from_slice(&flags.to_le_bytes());
            v.extend_from_slice(&method.to_le_bytes());
            v.extend_from_slice(&[0u8; 4]); // time/date
            v.extend_from_slice(&[0u8; 4]); // crc
            v.extend_from_slice(&comp.to_le_bytes());
            v.extend_from_slice(&uncomp.to_le_bytes());
            v.extend_from_slice(&13u16.to_le_bytes()); // name len
            v.extend_from_slice(&0u16.to_le_bytes()); // extra len
            v.extend_from_slice(b"word/document");
            v
        }
        let z64 = local_header(0, 8, 0xFFFF_FFFF, 0xFFFF_FFFF);
        assert!(zip_diagnosis(&z64).unwrap().contains("zip:zip64-unsupported"));
        let enc = local_header(1, 8, 10, 10);
        assert!(zip_diagnosis(&enc).unwrap().contains("zip:encrypted"));
        let bz2 = local_header(0, 12, 10, 10);
        assert!(zip_diagnosis(&bz2).unwrap().contains("zip:unsupported-method-12"));
        let ok = local_header(0, 8, 10, 10);
        assert!(zip_diagnosis(&ok).is_none());
        // End-to-end: named error, not "no extractable text".
        let err = extract_office(&z64, &["word/document.xml"]).unwrap_err();
        assert!(err.contains("zip:zip64-unsupported"), "{err}");
    }


    #[test]
    fn zip_partial_loss_is_loud_on_success_path_b1() {
        // B-1 negative test: one good entry + refused/corrupt
        // entries used to return plain Ok with content silently
        // missing. Now: warning via extract_text_with_warnings,
        // Err via warning-less extract_text, for every ZIP kind.
        fn zip(entries: &[(&str, u16, u16, &[u8])]) -> Vec<u8> {
            let mut out = Vec::new();
            for (name, flags, method, data) in entries {
                out.extend_from_slice(b"PK\x03\x04");
                out.extend_from_slice(&20u16.to_le_bytes());
                out.extend_from_slice(&flags.to_le_bytes());
                out.extend_from_slice(&method.to_le_bytes());
                out.extend_from_slice(&[0u8; 4]); // time/date
                out.extend_from_slice(&crc32(data).to_le_bytes());
                out.extend_from_slice(&(data.len() as u32).to_le_bytes());
                out.extend_from_slice(&(data.len() as u32).to_le_bytes());
                out.extend_from_slice(&(name.len() as u16).to_le_bytes());
                out.extend_from_slice(&0u16.to_le_bytes());
                out.extend_from_slice(name.as_bytes());
                out.extend_from_slice(data);
            }
            out
        }
        let slide = b"<p:sld><a:t>Slide one content here</a:t></p:sld>".as_slice();
        let pptx = zip(&[
            ("ppt/slides/slide1.xml", 0, 0, slide),
            ("ppt/slides/slide2.xml", 0, 12, b"bzip2data".as_slice()),
            ("ppt/slides/slide3.xml", 1, 0, b"encrypted".as_slice()),
            ("ppt/slides/slide4.xml", 0, 8, b"not-deflate!!".as_slice()),
        ]);
        let (text, warnings) =
            extract_text_with_warnings("slides", "d.pptx", &pptx).unwrap();
        assert!(text.contains("Slide one"), "{text}");
        let w = warnings.join("; ");
        assert!(w.contains("zip:partial-loss") && w.contains("3 of 4"), "{w}");
        assert!(w.contains("slide2.xml") && w.contains("unsupported-method-12"), "{w}");
        assert!(w.contains("slide3.xml") && w.contains("zip:encrypted"), "{w}");
        assert!(w.contains("slide4.xml") && w.contains("unreadable/corrupt"), "{w}");
        let err = extract_text("slides", "d.pptx", &pptx).unwrap_err();
        assert!(err.contains("zip:partial-loss"), "{err}");

        let epub = zip(&[
            ("ch1.xhtml", 0, 0, b"<html><body><p>Chapter one content here ok</p></body></html>".as_slice()),
            ("ch2.xhtml", 0, 12, b"bzip2".as_slice()),
        ]);
        let (_, warnings) =
            extract_text_with_warnings("ebook", "b.epub", &epub).unwrap();
        assert!(warnings.join("; ").contains("zip:partial-loss"), "{warnings:?}");
        assert!(extract_text("ebook", "b.epub", &epub).is_err());

        let sheet = b"<worksheet><sheetData><row r=\"1\"><c t=\"inlineStr\"><is><t>Sheet cell content here</t></is></c></row></sheetData></worksheet>".as_slice();
        let xlsx = zip(&[
            ("xl/worksheets/sheet1.xml", 0, 0, sheet),
            ("xl/worksheets/sheet2.xml", 0, 12, b"bzip2".as_slice()),
        ]);
        let (text, warnings) =
            extract_text_with_warnings("spreadsheet", "s.xlsx", &xlsx).unwrap();
        assert!(text.contains("Sheet cell"), "{text}");
        assert!(warnings.join("; ").contains("sheet2.xml"), "{warnings:?}");
        assert!(extract_text("spreadsheet", "s.xlsx", &xlsx).is_err());
        // shared-strings-only fallback is partial, never plain Ok
        let shared_only = zip(&[
            ("xl/sharedStrings.xml", 0, 0,
             b"<sst><si><t>Shared string content here</t></si></sst>".as_slice()),
            ("xl/worksheets/sheet1.xml", 0, 12, b"bzip2".as_slice()),
        ]);
        let (_, warnings) = extract_text_with_warnings(
            "spreadsheet", "s.xlsx", &shared_only).unwrap();
        assert!(warnings.join("; ").contains("zip:partial-loss"), "{warnings:?}");

        // office: main entry encrypted, fallback readable -> loud
        let docx = zip(&[
            ("word/document.xml", 1, 0, b"encrypted".as_slice()),
            ("content.xml", 0, 0,
             b"<office><p>Fallback document content here</p></office>".as_slice()),
        ]);
        let (text, warnings) =
            extract_text_with_warnings("document", "d.docx", &docx).unwrap();
        assert!(text.contains("Fallback"), "{text}");
        assert!(warnings.join("; ").contains("word/document.xml"), "{warnings:?}");
        assert!(extract_text("document", "d.docx", &docx).is_err());
        // bound: unrelated encrypted member does not brand main text
        let thumb = zip(&[
            ("word/document.xml", 0, 0,
             b"<w:document><w:p>Main document content here</w:p></w:document>".as_slice()),
            ("docProps/thumbnail.jpeg", 1, 0, b"encrypted".as_slice()),
        ]);
        let (_, warnings) =
            extract_text_with_warnings("document", "d.docx", &thumb).unwrap();
        // Unrelated encrypted thumbnail does not brand main text;
        // only the no-central-directory incompleteness is named.
        assert!(!warnings.join("; ").contains("thumbnail"), "{warnings:?}");
        assert!(warnings.join("; ").contains("zip:no-central-directory"),
            "{warnings:?}");
    }

    #[test]
    fn zip_diagnosis_ignores_signatures_inside_stored_data() {
        // Residual bound: bare PK signatures inside stored entry
        // data (implausible header / unvalidated ZIP64 records)
        // must not refuse a readable document.
        let mut data = b"<w:document><w:p>Main document content here PK".to_vec();
        data.extend_from_slice(b"\x03\x04");
        data.extend_from_slice(&[0xFFu8; 40]);
        data.extend_from_slice(b"PK\x06\x06");
        data.extend_from_slice(&[0xFFu8; 40]);
        data.extend_from_slice(b"PK\x06\x07");
        data.extend_from_slice(&[0xFFu8; 20]);
        data.extend_from_slice(b"</w:p></w:document>");
        let mut z = Vec::new();
        let name = b"word/document.xml";
        z.extend_from_slice(b"PK\x03\x04");
        z.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        z.extend_from_slice(&crc32(&data).to_le_bytes());
        z.extend_from_slice(&(data.len() as u32).to_le_bytes());
        z.extend_from_slice(&(data.len() as u32).to_le_bytes());
        z.extend_from_slice(&(name.len() as u16).to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());
        z.extend_from_slice(name);
        z.extend_from_slice(&data);
        assert!(zip_diagnosis(&z).is_none(), "{:?}", zip_diagnosis(&z));
        // Loud adapter: no central directory = Incomplete = Err here,
        // with the reason named (not a diagnosis refusal).
        let err = extract_office(&z, &["word/document.xml"]).unwrap_err();
        assert!(err.contains("zip:no-central-directory"), "{err}");
    }

    #[test]
    fn markdown_text_sanitise_preserves_whitespace() {
        // Residual scope: markdown code fences / preformatted text
        // must not collapse when one garbage char is present.
        let src = "# Notes\n\n```python\n    indented = 1\u{FFFD}\n        deeper = 2\n```\n\n\n    preformatted  spacing\n";
        for kind in ["markdown", "text"] {
            let (text, warnings) = extract_text_with_warnings(
                kind, "n.md", src.as_bytes()).unwrap();
            assert!(text.contains("    indented = 1"), "{kind}: {text:?}");
            assert!(text.contains("        deeper = 2"), "{kind}: {text:?}");
            assert!(text.contains("    preformatted  spacing"), "{kind}: {text:?}");
            assert!(!warnings.is_empty());
        }
    }

    #[test]
    fn ocr_timeout_is_loud_and_aggregate_bounded_b3() {
        // B-3: deadline expiry is a distinct loud outcome, not
        // NoText; aggregate bounds replace the ~62 min worst case;
        // warnings survive into Err strings.
        assert_eq!(
            run_ocr_outcome_deadline(b"png",
                std::time::Instant::now() - std::time::Duration::from_secs(1)),
            OcrOutcome::Timeout);
        assert!(OCR_PDF_DEADLINE_SECS <= 300);
        assert!(OCR_IMAGE_DEADLINE_SECS <= 120);
        assert!(OCR_ATTEMPT_TIMEOUT_SECS <= 60);
        assert!(OCR_STATUS_TIMEOUT_SECS <= 10);
        let err = join_warnings("pdf: no extractable text".into(),
            &["ocr:truncated-pages: read first 20 pages".into(),
              "ocr:timeout: tesseract killed".into()]);
        assert!(err.contains("ocr:truncated-pages"), "{err}");
        assert!(err.contains("ocr:timeout"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn ocr_child_timeout_kills_hung_process_b7() {
        // B7 negative test: hung subprocess is killed at the deadline.
        let child = spawn_ocr_child(std::process::Command::new("sh")
            .arg("-c").arg("sleep 30")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())).unwrap();
        let t0 = std::time::Instant::now();
        let out = run_child_timeout(child, Some(vec![b'x'; 100_000]),
            std::time::Duration::from_millis(300));
        assert!(out.is_none());
        assert!(t0.elapsed() < std::time::Duration::from_secs(5),
            "timeout took {:?}", t0.elapsed());
        // Private temp dir: unpredictable, exists, cleaned on drop.
        let path = { let d = ocr_temp_dir().unwrap();
                     assert!(d.0.exists()); d.0.clone() };
        assert!(!path.exists(), "temp dir must be removed on drop");
        assert!(!path.to_string_lossy().contains(&std::process::id().to_string())
            || path.file_name().unwrap().to_string_lossy().len() > 20);
    }
    // ---- 10.3 counterexample negative tests (REVIEW-10.3-B1B3) ----
    fn crc32_test(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }
    fn zip_local(name: &str, flags: u16, method: u16, crc: u32,
                 comp: u32, uncomp: u32, data: &[u8]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(b"PK\x03\x04");
        v.extend_from_slice(&20u16.to_le_bytes());
        v.extend_from_slice(&flags.to_le_bytes());
        v.extend_from_slice(&method.to_le_bytes());
        v.extend_from_slice(&[0u8; 4]);
        v.extend_from_slice(&crc.to_le_bytes());
        v.extend_from_slice(&comp.to_le_bytes());
        v.extend_from_slice(&uncomp.to_le_bytes());
        v.extend_from_slice(&(name.len() as u16).to_le_bytes());
        v.extend_from_slice(&0u16.to_le_bytes());
        v.extend_from_slice(name.as_bytes());
        v.extend_from_slice(data);
        v
    }
    fn zip_stored(name: &str, data: &[u8]) -> Vec<u8> {
        zip_local(name, 0, 0, crc32_test(data),
                  data.len() as u32, data.len() as u32, data)
    }
    fn zip_central(name: &str, flags: u16, method: u16, crc: u32,
                   comp: u32, uncomp: u32, local_off: u32) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(b"PK\x01\x02");
        v.extend_from_slice(&20u16.to_le_bytes()); // version made by
        v.extend_from_slice(&20u16.to_le_bytes()); // version needed
        v.extend_from_slice(&flags.to_le_bytes());
        v.extend_from_slice(&method.to_le_bytes());
        v.extend_from_slice(&[0u8; 4]);
        v.extend_from_slice(&crc.to_le_bytes());
        v.extend_from_slice(&comp.to_le_bytes());
        v.extend_from_slice(&uncomp.to_le_bytes());
        v.extend_from_slice(&(name.len() as u16).to_le_bytes());
        v.extend_from_slice(&0u16.to_le_bytes()); // extra
        v.extend_from_slice(&0u16.to_le_bytes()); // comment
        v.extend_from_slice(&0u16.to_le_bytes()); // disk
        v.extend_from_slice(&0u16.to_le_bytes()); // int attrs
        v.extend_from_slice(&0u32.to_le_bytes()); // ext attrs
        v.extend_from_slice(&local_off.to_le_bytes());
        v.extend_from_slice(name.as_bytes());
        v
    }
    fn zip_eocd(count: u16, cd_off: u32, cd_size: u32) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(b"PK\x05\x06");
        v.extend_from_slice(&0u16.to_le_bytes());
        v.extend_from_slice(&0u16.to_le_bytes());
        v.extend_from_slice(&count.to_le_bytes());
        v.extend_from_slice(&count.to_le_bytes());
        v.extend_from_slice(&cd_size.to_le_bytes());
        v.extend_from_slice(&cd_off.to_le_bytes());
        v.extend_from_slice(&0u16.to_le_bytes());
        v
    }
    fn slide_xml(text: &str) -> Vec<u8> {
        format!("<p:sld><a:t>{text}</a:t></p:sld>").into_bytes()
    }

    #[test]
    fn zip_entries_vanish_counterexamples_are_loud() {
        let s1 = slide_xml("Slide one content here for testing");
        let s2 = slide_xml("Slide two content here for testing");
        // (a) central-directory-only slide2 (encrypted+bzip2 there)
        let mut z = zip_stored("ppt/slides/slide1.xml", &s1);
        let cd_off = z.len() as u32;
        let mut cd = zip_central("ppt/slides/slide1.xml", 0, 0,
            crc32_test(&s1), s1.len() as u32, s1.len() as u32, 0);
        cd.extend(zip_central("ppt/slides/slide2.xml", 1, 12,
            0, 10, 10, 9999));
        z.extend(&cd);
        z.extend(zip_eocd(2, cd_off, cd.len() as u32));
        let (text, w) = extract_text_with_warnings("slides", "d.pptx", &z).unwrap();
        assert!(text.contains("Slide one"), "{text}");
        assert!(w.join("; ").contains("slide2.xml"),
            "central-only slide2 vanished silently: {w:?}");
        assert!(extract_text("slides", "d.pptx", &z).is_err());

        // (b) data-descriptor final entry (streaming ZIP shape):
        // readable via central directory, must be READ not dropped.
        let mut z = zip_stored("ppt/slides/slide1.xml", &s1);
        let s2_off = z.len() as u32;
        z.extend(zip_local("ppt/slides/slide2.xml", 0x08, 0, 0, 0, 0, &s2));
        z.extend_from_slice(b"PK\x07\x08");
        z.extend_from_slice(&crc32_test(&s2).to_le_bytes());
        z.extend_from_slice(&(s2.len() as u32).to_le_bytes());
        z.extend_from_slice(&(s2.len() as u32).to_le_bytes());
        let cd_off = z.len() as u32;
        let mut cd = zip_central("ppt/slides/slide1.xml", 0, 0,
            crc32_test(&s1), s1.len() as u32, s1.len() as u32, 0);
        cd.extend(zip_central("ppt/slides/slide2.xml", 0x08, 0,
            crc32_test(&s2), s2.len() as u32, s2.len() as u32, s2_off));
        z.extend(&cd);
        z.extend(zip_eocd(2, cd_off, cd.len() as u32));
        let (text, w) = extract_text_with_warnings("slides", "d.pptx", &z).unwrap();
        assert!(text.contains("Slide two"),
            "descriptor final slide2 dropped: {text} warnings={w:?}");

        // (b2) descriptor final epub chapter
        let ch1 = b"<html><body><p>Chapter one content here ok</p></body></html>".as_slice();
        let ch2 = b"<html><body><p>Chapter two content here ok</p></body></html>".as_slice();
        let mut z = zip_stored("ch1.xhtml", ch1);
        let ch2_off = z.len() as u32;
        z.extend(zip_local("ch2.xhtml", 0x08, 0, 0, 0, 0, ch2));
        z.extend_from_slice(b"PK\x07\x08");
        z.extend_from_slice(&crc32_test(ch2).to_le_bytes());
        z.extend_from_slice(&(ch2.len() as u32).to_le_bytes());
        z.extend_from_slice(&(ch2.len() as u32).to_le_bytes());
        let cd_off = z.len() as u32;
        let mut cd = zip_central("ch1.xhtml", 0, 0, crc32_test(ch1),
            ch1.len() as u32, ch1.len() as u32, 0);
        cd.extend(zip_central("ch2.xhtml", 0x08, 0, crc32_test(ch2),
            ch2.len() as u32, ch2.len() as u32, ch2_off));
        z.extend(&cd);
        z.extend(zip_eocd(2, cd_off, cd.len() as u32));
        let (text, w) = extract_text_with_warnings("ebook", "b.epub", &z).unwrap();
        assert!(text.contains("Chapter two"),
            "descriptor final ch2 dropped: {text} warnings={w:?}");

        // (c) truncated last slide (declared size beyond EOF)
        let mut z = zip_stored("ppt/slides/slide1.xml", &s1);
        z.extend(zip_local("ppt/slides/slide2.xml", 0, 0,
            crc32_test(&s2), 5000, 5000, &s2));
        let (_, w) = extract_text_with_warnings("slides", "d.pptx", &z).unwrap();
        assert!(w.join("; ").contains("slide2.xml"),
            "truncated slide2 vanished silently: {w:?}");

        // (d) numbering gap slide1+slide3
        let s3 = slide_xml("Slide three content here for testing");
        let mut z = zip_stored("ppt/slides/slide1.xml", &s1);
        z.extend(zip_stored("ppt/slides/slide3.xml", &s3));
        let (_, w) = extract_text_with_warnings("slides", "d.pptx", &z).unwrap();
        assert!(w.join("; ").contains("slide2"),
            "numbering gap silent: {w:?}");

        // (e) duplicate entry names: second copy counted/loud
        let s1b = slide_xml("Duplicate slide content here too");
        let mut z = zip_stored("ppt/slides/slide1.xml", &s1);
        z.extend(zip_stored("ppt/slides/slide1.xml", &s1b));
        let (text, w) = extract_text_with_warnings("slides", "d.pptx", &z).unwrap();
        assert!(w.join("; ").to_ascii_lowercase().contains("duplicate"),
            "duplicate slide1 silent: text={text} warnings={w:?}");
    }

    #[test]
    fn zip_manifest_absent_entries_are_loud() {
        // Manifest-listed but absent content is invisible to entry
        // enumeration and numbering gaps alike (B1-a).
        let s1 = slide_xml("Slide one content here for testing");
        let s2 = slide_xml("Slide two content here for testing");
        // presentation.xml lists 3 slides, archive holds slide1+2
        let pres = b"<p:presentation><p:sldIdLst><p:sldId id=\"1\"/><p:sldId id=\"2\"/><p:sldId id=\"3\"/></p:sldIdLst></p:presentation>".as_slice();
        let mut z = zip_stored("ppt/presentation.xml", pres);
        z.extend(zip_stored("ppt/slides/slide1.xml", &s1));
        z.extend(zip_stored("ppt/slides/slide2.xml", &s2));
        let (_, w) = extract_text_with_warnings("slides", "d.pptx", &z).unwrap();
        assert!(w.join("; ").contains("lists 3 slides"),
            "manifest-absent slide silent: {w:?}");
        assert!(extract_text("slides", "d.pptx", &z).is_err());

        // workbook.xml lists 2 sheets, archive holds sheet1 only
        let wb = b"<workbook><sheets><sheet name=\"A\" sheetId=\"1\"/><sheet name=\"B\" sheetId=\"2\"/></sheets></workbook>".as_slice();
        let sheet = b"<worksheet><sheetData><row r=\"1\"><c t=\"inlineStr\"><is><t>Visible cell content here</t></is></c></row></sheetData></worksheet>".as_slice();
        let mut z = zip_stored("xl/workbook.xml", wb);
        z.extend(zip_stored("xl/worksheets/sheet1.xml", sheet));
        let (_, w) = extract_text_with_warnings("spreadsheet", "s.xlsx", &z).unwrap();
        assert!(w.join("; ").contains("lists 2 sheets"),
            "manifest-absent sheet silent: {w:?}");

        // EPUB OPF lists ch2, archive holds ch1 only
        let container = b"<container><rootfiles><rootfile full-path=\"OEBPS/content.opf\"/></rootfiles></container>".as_slice();
        let opf = b"<package><manifest><item id=\"c1\" href=\"ch1.xhtml\"/><item id=\"c2\" href=\"ch2.xhtml\"/></manifest></package>".as_slice();
        let ch1 = b"<html><body><p>Chapter one content here ok</p></body></html>".as_slice();
        let mut z = zip_stored("META-INF/container.xml", container);
        z.extend(zip_stored("OEBPS/content.opf", opf));
        z.extend(zip_stored("OEBPS/ch1.xhtml", ch1));
        let (text, w) = extract_text_with_warnings("ebook", "b.epub", &z).unwrap();
        assert!(text.contains("Chapter one"), "{text}");
        assert!(w.join("; ").contains("ch2.xhtml"),
            "manifest-absent chapter silent: {w:?}");
        assert!(extract_text("ebook", "b.epub", &z).is_err());

        // duplicate office main entry: second copy loud, not deduped
        let doc = b"<w:document><w:p>Main document content here ok</w:p></w:document>".as_slice();
        let mut z = zip_stored("word/document.xml", doc);
        z.extend(zip_stored("word/document.xml", doc));
        let (_, w) = extract_text_with_warnings("document", "d.docx", &z).unwrap();
        assert!(w.join("; ").to_ascii_lowercase().contains("duplicate"),
            "duplicate main entry silent: {w:?}");
    }

    #[test]
    fn zip_integrity_counterexamples_are_loud() {
        let s1 = slide_xml("Slide one content here for testing");
        let s2 = slide_xml("Slide two content here for testing");
        // central says encrypted+method12, local says stored
        let mut z = zip_stored("ppt/slides/slide1.xml", &s1);
        let s2_off = z.len() as u32;
        z.extend(zip_stored("ppt/slides/slide2.xml", &s2));
        let cd_off = z.len() as u32;
        let mut cd = zip_central("ppt/slides/slide1.xml", 0, 0,
            crc32_test(&s1), s1.len() as u32, s1.len() as u32, 0);
        cd.extend(zip_central("ppt/slides/slide2.xml", 1, 12,
            crc32_test(&s2), s2.len() as u32, s2.len() as u32, s2_off));
        z.extend(&cd);
        z.extend(zip_eocd(2, cd_off, cd.len() as u32));
        let (text, w) = extract_text_with_warnings("slides", "d.pptx", &z).unwrap();
        assert!(!text.contains("Slide two"),
            "central/local mismatch entry emitted: {text}");
        assert!(w.join("; ").contains("slide2.xml"),
            "central/local mismatch silent: {w:?}");

        // CRC never verified: 0xDEADBEEF accepted before
        let mut z = zip_stored("ppt/slides/slide1.xml", &s1);
        z.extend(zip_local("ppt/slides/slide2.xml", 0, 0, 0xDEAD_BEEF,
            s2.len() as u32, s2.len() as u32, &s2));
        let (text, w) = extract_text_with_warnings("slides", "d.pptx", &z).unwrap();
        assert!(!text.contains("Slide two"), "bad-CRC slide emitted: {text}");
        assert!(w.join("; ").to_ascii_lowercase().contains("crc"),
            "CRC mismatch silent: {w:?}");

        // office short-main fallback must warn main was set aside
        let mut z = zip_stored("word/document.xml",
            b"<w:document><w:p>tiny</w:p></w:document>");
        z.extend(zip_stored("content.xml",
            b"<office><p>Fallback document content here ok</p></office>"));
        let (text, w) = extract_text_with_warnings("document", "d.docx", &z).unwrap();
        assert!(text.contains("Fallback"), "{text}");
        assert!(w.join("; ").contains("word/document.xml"),
            "short-main fallback silent: {w:?}");

        // spreadsheet shared-string index out of range
        let shared = b"<sst><si><t>Only shared string</t></si></sst>".as_slice();
        let sheet = b"<worksheet><sheetData><row r=\"1\"><c t=\"s\"><v>99</v></c><c t=\"inlineStr\"><is><t>Visible cell content here</t></is></c></row></sheetData></worksheet>".as_slice();
        let mut z = zip_stored("xl/sharedStrings.xml", shared);
        z.extend(zip_stored("xl/worksheets/sheet1.xml", sheet));
        let (text, w) = extract_text_with_warnings("spreadsheet", "s.xlsx", &z).unwrap();
        assert!(text.contains("Visible cell"), "{text}");
        assert!(w.join("; ").contains("shared"),
            "shared-string OOB silent: {w:?}");
    }

    #[test]
    fn filename_secret_shapes_masked() {
        for name in [
            "api_key filenameSecret123.md",
            "api_key-filenameSecret123.md",
            "password filenameSecret123.md",
            "secret_filenameSecret123.md",
            "api_key=filenameSecret123.md",
        ] {
            let masked = mask_secrets(name);
            assert!(!masked.contains("filenameSecret123"),
                "filename shape leaked: {name} -> {masked}");
        }
        // ordinary prose with those words survives
        assert_eq!(mask_secrets("secret recipe for pancakes.md"),
                   "secret recipe for pancakes.md");
        assert_eq!(mask_secrets("password policy document.md"),
                   "password policy document.md");
        // more filename shapes: spaced key, bare token, secret_key
        for name in [
            "api key filenameSecret123.md",
            "access token filenameSecret123.md",
            "token filenameSecret123.md",
            "secret_key=filenameSecret123.md",
            "password-hunter2value-notes.md",
        ] {
            let masked = mask_secrets(name);
            assert!(!masked.contains("filenameSecret123")
                && !masked.contains("hunter2value"),
                "filename shape leaked: {name} -> {masked}");
        }
        // token-budget prose is not a secret assignment
        assert_eq!(mask_secrets("token budget: 8000 tokens"),
                   "token budget: 8000 tokens");
    }

    #[test]
    fn extract_text_drops_no_warnings_pdf_image() {
        // PDF content-stream fallback carries a warning; the
        // warning-less API must Err, not return success.
        let content = "BT (Hello fallback content stream text here) Tj ET";
        let pdf = format!(
            "%PDF-1.5\n4 0 obj << /Length {} >> stream\n{content}\nendstream endobj\n",
            content.len());
        let (text, w) = extract_text_with_warnings("pdf", "x.pdf", pdf.as_bytes())
            .unwrap();
        assert!(text.contains("Hello fallback"), "{text}");
        assert!(!w.is_empty(), "fixture must warn");
        assert!(extract_text("pdf", "x.pdf", pdf.as_bytes()).is_err(),
            "pdf warnings dropped on success path");
        // Image metadata-only: OCR outcome warning must not drop.
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        let chunk = |out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]| {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend_from_slice(kind);
            out.extend_from_slice(data);
            out.extend_from_slice(&[0, 0, 0, 0]);
        };
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&1u32.to_be_bytes());
        ihdr.extend_from_slice(&1u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
        chunk(&mut png, b"IHDR", &ihdr);
        let mut txt = b"Description".to_vec();
        txt.push(0);
        txt.extend_from_slice(b"Embedded metadata text that is long enough");
        chunk(&mut png, b"tEXt", &txt);
        chunk(&mut png, b"IEND", &[]);
        let (_, w) = extract_text_with_warnings("image", "x.png", &png).unwrap();
        if !w.is_empty() {
            assert!(extract_text("image", "x.png", &png).is_err(),
                "image warnings dropped on success path: {w:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn c6_setsid_orphan_holding_stdout_killed() {
        // Council C6: orphan grandchild not group-killed. A setsid
        // grandchild escapes the process group; holding stdout it
        // must still be killed at drain expiry (pipe-holder scan),
        // not left to write its marker.
        let marker = std::env::temp_dir().join(format!(
            "foldmark-ocr-setsid-{}", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        let script = format!(
            "setsid sh -c 'sleep 1; touch {}' & echo hello-ocr; exit 0",
            marker.to_string_lossy());
        let child = spawn_ocr_child(std::process::Command::new("sh")
            .arg("-c").arg(&script)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())).unwrap();
        let out = run_child_timeout(child, None,
            std::time::Duration::from_millis(300));
        assert!(out.is_none(), "drain expiry must label timeout");
        std::thread::sleep(std::time::Duration::from_millis(1400));
        assert!(!marker.exists(),
            "setsid orphan survived and wrote marker");
        let _ = std::fs::remove_file(&marker);
    }

    #[cfg(unix)]
    #[test]
    fn ocr_grandchild_holding_stdout_bounded_by_deadline() {
        // Child exits 0 at once; grandchild inherits stdout and
        // sleeps. Joining the reader unbounded blocked 8.01s vs a
        // claimed 5s bound (reviewer probe). Deadline must bound
        // the whole call, success path included.
        let child = spawn_ocr_child(std::process::Command::new("sh")
            .arg("-c").arg("sleep 3 & echo hello-ocr-output; exit 0")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())).unwrap();
        let t0 = std::time::Instant::now();
        let _ = run_child_timeout(child, None,
            std::time::Duration::from_millis(500));
        assert!(t0.elapsed() < std::time::Duration::from_secs(2),
            "grandchild bypassed deadline: {:?}", t0.elapsed());
    }

    #[test]
    fn office_scope_entries_counted_not_silent() {
        // Headers/footnotes/slide-notes were never extracted NOR
        // counted: absence silent, "complete" overclaimed.
        let mut z = zip_stored("word/document.xml",
            b"<w:document><w:p>Main document content here ok</w:p></w:document>");
        z.extend(zip_stored("word/header1.xml",
            b"<w:hdr><w:p>Header text</w:p></w:hdr>"));
        z.extend(zip_stored("word/footnotes.xml",
            b"<w:footnotes><w:p>Footnote text</w:p></w:footnotes>"));
        let (_, w) = extract_text_with_warnings("document", "d.docx", &z).unwrap();
        let w = w.join("; ");
        assert!(w.contains("word/header1.xml") && w.contains("NOT extracted"),
            "header scope silent: {w}");
        assert!(w.contains("word/footnotes.xml"), "footnote scope silent: {w}");
        let s1 = slide_xml("Slide one content here for testing");
        let mut z = zip_stored("ppt/slides/slide1.xml", &s1);
        z.extend(zip_stored("ppt/notesSlides/notesSlide1.xml",
            b"<p:notes><a:t>Speaker notes</a:t></p:notes>"));
        let (_, w) = extract_text_with_warnings("slides", "d.pptx", &z).unwrap();
        assert!(w.join("; ").contains("notesSlide1.xml"),
            "slide-notes scope silent: {w:?}");
    }

    #[test]
    fn masking_separator_and_encoding_shapes_b() {
        // Coder B counterexamples: separator/encoding/markup shapes
        // a denylist line masker cannot see. Secret must be absent
        // from the masked output in every shape.
        let s = "s3cr3tValue987";
        for input in [
            format!("api_key&#61;{s}"),
            format!("api&#95;key={s}"),
            format!("api_key&equals;{s}"),
            format!("api_key%3D{s}"),
            format!("api%5Fkey={s}"),
            format!("api_key\\u003d{s}"),
            format!("api\\u005fkey={s}"),
            format!("api_key\u{200b}={s}"),
            format!("api\u{200b}_key={s}"),
            format!("api_key\u{feff}={s}"),
            format!("api_key\u{ff1d}{s}"),
            format!("\u{ff41}\u{ff50}\u{ff49}\u{ff3f}\u{ff4b}\u{ff45}\u{ff59}={s}"),
            format!("api**_key** = {s}"),
            format!("<b>api_key</b>={s}"),
            format!("`api_key` = **{s}**"),
            format!("password is {s}"),
            format!("api_key := {s}"),
            format!("api_key => {s}"),
            format!("api_key =\n{s} trailing"),
            format!("api_key\n{s} trailing"),
            format!("ghp&#95;{s}"),
        ] {
            let masked = mask_secrets(&input);
            assert!(!masked.contains(s),
                "shape leaked: {input:?} -> {masked:?}");
        }
        // Quoted multi-word passphrase: whole quoted value masked.
        let masked = mask_secrets("password = \"correct horse battery staple\" end");
        for w in ["correct", "horse", "battery", "staple"] {
            assert!(!masked.contains(w), "quoted passphrase leaked {w}: {masked}");
        }
        assert!(masked.contains("end"), "{masked}");
        // Ordinary prose survives the wider shapes.
        assert_eq!(mask_secrets("the password is documented in chapter notes"),
                   "the password is documented in chapter notes");
        assert_eq!(mask_secrets("api keys are discussed in the manual"),
                   "api keys are discussed in the manual");
    }

    #[test]
    fn masking_split_secret_boilerplate_b() {
        // Secret halves separated by citation boilerplate (the shape
        // a package itself inserts) or plain spaces: BOTH halves go.
        let (a, b) = ("abc123XYZ9", "def456UVW8");
        for input in [
            format!("api_key = {a} [Source: notes.md, lines 4-5] {b} end"),
            format!("api_key = {a}\n[Source: notes.md, lines 4-5]\n{b}\nend"),
            format!("api_key = {a} {b} end"),
            format!("token ghp_{a} [Source: x.md] {b} end"),
        ] {
            let masked = mask_secrets(&input);
            assert!(!masked.contains(a) && !masked.contains(b),
                "split secret leaked: {input:?} -> {masked:?}");
        }
        // Continuation guard: ordinary words after a masked value
        // are prose, not secret fragments.
        let masked = mask_secrets(&format!(
            "api_key = {a} documented in the manual for students"));
        assert!(masked.contains("documented in the manual"),
            "prose eaten as continuation: {masked}");
    }

    #[test]
    fn masking_fixed_point_and_count_b() {
        // mask(mask(x)) == mask(x), and the second counted pass is
        // 0: receipts must not recount [MASKED]/PEM headers.
        for input in [
            "api_key = s3cr3tValue987 end",
            "api_key&#61;s3cr3tValue987",
            "api_key = abc123XYZ9 [Source: n.md] def456UVW8",
            "-----BEGIN PRIVATE KEY-----\nabc123body\n-----END PRIVATE KEY-----",
            "mail abdullah@example.com and password = hunter2value",
            "[MASKED] [EMAIL] plain text",
            "password = \"correct horse battery staple\"",
        ] {
            let (once, _) = mask_secrets_counted(input);
            let (twice, n2) = mask_secrets_counted(&once);
            assert_eq!(once, twice, "not fixed-point for {input:?}");
            assert_eq!(n2, 0, "second pass recounted for {input:?}: {once:?}");
        }
    }

    #[test]
    fn zip_reconciliation_and_library_counterexamples() {
        let s1 = slide_xml("Slide one content here for testing");
        // No central directory: partial text, named Incomplete,
        // never silent Complete.
        let z = zip_stored("ppt/slides/slide1.xml", &s1);
        let (text, w) = extract_text_with_warnings("slides", "d.pptx", &z).unwrap();
        assert!(text.contains("Slide one"), "{text}");
        assert!(w.join("; ").contains("zip:no-central-directory"),
            "no-central archive read as Complete: {w:?}");
        // Well-formed central-directory archive: Complete (no
        // false incomplete), read through the library data path.
        let mut z = zip_stored("ppt/slides/slide1.xml", &s1);
        let cd_off = z.len() as u32;
        let cd = zip_central("ppt/slides/slide1.xml", 0, 0,
            crc32_test(&s1), s1.len() as u32, s1.len() as u32, 0);
        z.extend(&cd);
        z.extend(zip_eocd(1, cd_off, cd.len() as u32));
        let (text, w) = extract_text_with_warnings("slides", "d.pptx", &z).unwrap();
        assert!(text.contains("Slide one"), "{text}");
        assert!(w.is_empty(), "well-formed archive branded incomplete: {w:?}");
        // CRC lie in both headers: named, entry not read as content.
        let mut z = zip_local("ppt/slides/slide1.xml", 0, 0,
            0xDEADBEEF, s1.len() as u32, s1.len() as u32, &s1);
        let s2 = slide_xml("Slide two content here for testing");
        let s2_off = z.len() as u32;
        z.extend(zip_stored("ppt/slides/slide2.xml", &s2));
        let cd_off = z.len() as u32;
        let mut cd = zip_central("ppt/slides/slide1.xml", 0, 0,
            0xDEADBEEF, s1.len() as u32, s1.len() as u32, 0);
        cd.extend(zip_central("ppt/slides/slide2.xml", 0, 0,
            crc32_test(&s2), s2.len() as u32, s2.len() as u32, s2_off));
        z.extend(&cd);
        z.extend(zip_eocd(2, cd_off, cd.len() as u32));
        let (text, w) = extract_text_with_warnings("slides", "d.pptx", &z).unwrap();
        assert!(text.contains("Slide two"), "{text}");
        assert!(!text.contains("Slide one"), "CRC-lie content emitted: {text}");
        assert!(w.join("; ").to_ascii_lowercase().contains("crc")
            || w.join("; ").contains("library-read-failed"),
            "CRC lie silent: {w:?}");
        // Traversal + chart part in a docx: named, main text kept.
        let main = b"<w:document><w:body><w:p><w:r><w:t>Main document content here ok</w:t></w:r></w:p></w:body></w:document>".as_slice();
        let chart = b"<c:chart><c:v>CHARTMARKER</c:v></c:chart>".as_slice();
        let evil = b"<x>EVILMARKER</x>".as_slice();
        let mut z = zip_stored("word/document.xml", main);
        let chart_off = z.len() as u32;
        z.extend(zip_stored("word/charts/chart1.xml", chart));
        let evil_off = z.len() as u32;
        z.extend(zip_stored("../EVILMARKER.xml", evil));
        let cd_off = z.len() as u32;
        let mut cd = zip_central("word/document.xml", 0, 0,
            crc32_test(main), main.len() as u32, main.len() as u32, 0);
        cd.extend(zip_central("word/charts/chart1.xml", 0, 0,
            crc32_test(chart), chart.len() as u32, chart.len() as u32, chart_off));
        cd.extend(zip_central("../EVILMARKER.xml", 0, 0,
            crc32_test(evil), evil.len() as u32, evil.len() as u32, evil_off));
        z.extend(&cd);
        z.extend(zip_eocd(3, cd_off, cd.len() as u32));
        let (text, w) = extract_text_with_warnings("document", "d.docx", &z).unwrap();
        assert!(text.contains("Main document"), "{text}");
        let joined = w.join("; ");
        assert!(joined.contains("chart1.xml"), "chart silent: {w:?}");
        assert!(joined.contains("traversal"), "traversal silent: {w:?}");
        // Base64 data-URI secret (SEC09) + bidi override (ENC07).
        let blob = "data:text/plain;base64,YXBpX2tleT1zay1saXZlLUVYVFJFTUVTRUNSRVQwMTIzNDU2Nzg5YWJjZGVm";
        let (masked, n) = mask_secrets_counted(blob);
        assert!(!masked.contains("YXBpX2tle"), "base64 secret leaked: {masked}");
        assert!(n >= 1);
        let (clean, removed) = sanitize_preserving_whitespace(
            "dose \u{202e}500 mg\u{202c} here");
        assert!(!clean.contains('\u{202e}') && removed >= 1, "{clean:?}");
        // Ordinary base64-ish words survive.
        assert_eq!(mask_secrets("reference ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 end"),
                   "reference ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 end");
    }

    #[cfg(unix)]
    #[test]
    fn ocr_kills_process_tree_not_just_child_b() {
        // Deadline must kill the TREE: a grandchild that would
        // write a marker after the deadline must be dead, on both
        // the timeout path and the success-path drain expiry
        // (child exits 0, grandchild holds stdout).
        for (label, script) in [
            ("timeout", "(sleep 1; touch MARKER) & sleep 30"),
            ("drain", "(sleep 1; touch MARKER) & echo hello-ocr; exit 0"),
        ] {
            let marker = std::env::temp_dir().join(format!(
                "foldmark-ocr-tree-{}-{label}", std::process::id()));
            let _ = std::fs::remove_file(&marker);
            let script = script.replace("MARKER", &marker.to_string_lossy());
            let child = spawn_ocr_child(std::process::Command::new("sh")
                .arg("-c").arg(&script)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())).unwrap();
            let t0 = std::time::Instant::now();
            let out = run_child_timeout(child, None,
                std::time::Duration::from_millis(300));
            assert!(out.is_none(), "{label}: must be labelled timeout");
            assert!(t0.elapsed() < std::time::Duration::from_secs(2),
                "{label}: caller blocked {:?}", t0.elapsed());
            std::thread::sleep(std::time::Duration::from_millis(1400));
            assert!(!marker.exists(),
                "{label}: grandchild survived deadline (tree not killed)");
            let _ = std::fs::remove_file(&marker);
        }
    }

    // ---- wave2 red tests (blind review + Latitude panic) ----
    #[test]
    fn wave2_masking_no_panic_multibyte_offsets() {
        // Latitude FAIL: extract.rs:5378 byte 40 inside multibyte.
        for k in 0..60usize {
            for src in [
                format!("<{}é rest of the line here", "a".repeat(k)),
                format!("&{}é; rest", "a".repeat(k)),
                format!("%{}é rest", "a".repeat(k % 3)),
                format!("\\u{}é rest", "a".repeat(k % 5)),
                format!("api_key = {}é{}", "x".repeat(k), "é".repeat(5)),
                format!("{}é api_key = abc123xyz", "a".repeat(k)),
            ] {
                let _ = mask_secrets(&src); // must not panic
            }
        }
        // loss ledger counted-warning parser must not panic either
        let _ = crate::loss::Completeness::from_warnings(&[
            "zip:partial-loss: ééé 1 of 2 entries".to_string()]);
    }

    #[test]
    fn wave2_masking_env_prefix_and_shapes() {
        for (src, leak) in [
            ("OPENAI_API_KEY=valx1y2z3w4q5r6", "valx1y2z3"),
            ("AWS_SECRET_ACCESS_KEY=valx1y2z3w4q5r6", "valx1y2z3"),
            ("aws_secret_access_key = valx1y2z3w4q5r6", "valx1y2z3"),
            ("my_password=valx1y2z3w4", "valx1y2z3"),
            ("db_password: valx1y2z3w4", "valx1y2z3"),
            ("pwd=valx1y2z3w4", "valx1y2z3"),
            ("passphrase = correct horse battery staple", "battery"),
            ("password = correct horse battery staple", "battery"),
            ("password: correct horse battery staple", "battery"),
            ("secret = abc123,def456ghi789", "def456"),
            ("Bearer  valx1y2z3w4q5r6t7y8u9i0o1p2a3s4 tail", "valx1y2z3"),
            ("BEARER\tvalx1y2z3w4q5r6t7y8u9i0o1p2a3s4 tail", "valx1y2z3"),
            ("eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJVadQssw5c tail", "SflKxwRJ"),
            ("SK-valx1y2z3w4q5r6t7y8u9i0o1p2 tail", "valx1y2z3"),
            ("Ghp_valx1y2z3w4q5r6t7y8u9i0o1p2 tail", "valx1y2z3"),
            ("card 4242.4242.4242.4242 end", "4242.4242"),
            ("card 4242  4242  4242  4242 end", "4242  4242"),
            ("phone +44 20 7946 0958 end", "7946"),
            ("phone +1 (415) 555-0132 end", "555-0132"),
            ("phone 415-555-0132 end", "555-0132"),
            ("cnic 35202  1234567  1 end", "1234567"),
        ] {
            let masked = mask_secrets(src);
            assert!(!masked.contains(leak), "leaked {leak} in {src:?}: {masked}");
        }
        // ordinary prose still survives
        assert_eq!(mask_secrets("the password policy is strict"),
                   "the password policy is strict");
        assert_eq!(mask_secrets("sessional on 2026-12-18, room 300"),
                   "sessional on 2026-12-18, room 300");
    }

    #[test]
    fn wave2_masking_20k_secrets_bounded() {
        let line = (0..20_000)
            .map(|i| format!("api_key=val{i}x9y8z7"))
            .collect::<Vec<_>>().join(" ");
        let t0 = std::time::Instant::now();
        let (masked, n) = mask_secrets_counted(&line);
        assert!(t0.elapsed() < std::time::Duration::from_secs(10),
            "20k secrets took {:?}", t0.elapsed());
        assert!(!masked.contains("val19999x"), "last secret leaked");
        assert!(n >= 20_000, "count {n}");
    }

    #[test]
    fn wave2_docx_tracked_hyperlink_alt_cdata_textbox() {
        let doc = concat!(
            "<w:document><w:body>",
            "<w:p><w:r><w:t>Live dose 5 mg here. </w:t></w:r>",
            "<w:del><w:r><w:delText>DELETEDMARKER 500 mg</w:delText></w:r></w:del>",
            "<w:ins><w:r><w:t>inserted text ok</w:t></w:r></w:ins></w:p>",
            "<w:p><w:hyperlink r:id=\"rId5\"><w:r><w:t>click here link</w:t></w:r></w:hyperlink></w:p>",
            "<w:p><wp:inline><wp:docPr id=\"1\" name=\"Pic\" descr=\"ALTMARKER diagram\"/></wp:inline></w:p>",
            "<w:p><w:r><w:t><![CDATA[CDATAMARKER <raw> text]]></w:t></w:r></w:p>",
            "<w:p><mc:AlternateContent><mc:Choice><w:txbxContent><w:p><w:r><w:t>TEXTBOXMARKER once</w:t></w:r></w:p></w:txbxContent></mc:Choice>",
            "<mc:Fallback><w:txbxContent><w:p><w:r><w:t>TEXTBOXMARKER once</w:t></w:r></w:p></w:txbxContent></mc:Fallback></mc:AlternateContent></w:p>",
            "</w:body></w:document>");
        let rels = "<Relationships><Relationship Id=\"rId5\" Type=\"hyperlink\" Target=\"https://example.com/LINKMARKER\" TargetMode=\"External\"/></Relationships>";
        let mut z = zip_stored("word/document.xml", doc.as_bytes());
        z.extend(zip_stored("word/_rels/document.xml.rels", rels.as_bytes()));
        let (text, w) = extract_text_with_warnings("document", "d.docx", &z).unwrap();
        assert!(text.contains("Live dose 5 mg"), "{text}");
        // tracked deletion: labelled or named incomplete, never live
        assert!(!text.contains("DELETEDMARKER 500 mg")
            || text.to_ascii_lowercase().contains("delet"),
            "tracked deletion presented as live: {text}");
        assert!(text.contains("LINKMARKER") || !w.is_empty(),
            "hyperlink target dropped silently: {text} {w:?}");
        assert!(text.contains("ALTMARKER") || !w.is_empty(),
            "alt text dropped silently: {text} {w:?}");
        assert!(text.contains("CDATAMARKER"), "CDATA lost: {text}");
        assert!(!text.contains("]]>"), "CDATA residue: {text}");
        assert_eq!(text.matches("TEXTBOXMARKER").count(), 1,
            "textbox duplicated: {text}");
    }

    #[test]
    fn wave2_xlsx_inline_rich_and_date_serial() {
        let sheet = concat!(
            "<worksheet><sheetData>",
            "<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><r><t>INLINEONE </t></r><r><t>INLINETWO</t></r></is></c>",
            "<c r=\"B1\" s=\"1\"><v>45292</v></c></row>",
            "<row r=\"2\"><c r=\"A2\" t=\"inlineStr\"><is><t>second row content</t></is></c>",
            "<c r=\"B2\"><v>42</v></c></row>",
            "</sheetData></worksheet>");
        let styles = concat!(
            "<styleSheet><numFmts count=\"1\"><numFmt numFmtId=\"164\" formatCode=\"yyyy-mm-dd\"/></numFmts>",
            "<cellXfs count=\"2\"><xf numFmtId=\"0\"/><xf numFmtId=\"164\" applyNumberFormat=\"1\"/></cellXfs></styleSheet>");
        let mut z = zip_stored("xl/worksheets/sheet1.xml", sheet.as_bytes());
        z.extend(zip_stored("xl/styles.xml", styles.as_bytes()));
        let (text, w) = extract_text_with_warnings("spreadsheet", "s.xlsx", &z).unwrap();
        assert!(text.contains("INLINEONE") && text.contains("INLINETWO"),
            "inlineStr rich run dropped: {text}");
        assert!(text.contains("2024-01-01") || !w.is_empty(),
            "date serial raw/silent: {text} {w:?}");
        assert!(!text.contains("45292"), "raw serial presented: {text}");
        assert!(text.contains("42"), "{text}");
    }

    #[test]
    fn wave2_epub_spine_order_and_uppercase_xhtml() {
        let container = "<container><rootfiles><rootfile full-path=\"OEBPS/content.opf\"/></rootfiles></container>";
        let opf = concat!(
            "<package><manifest>",
            "<item id=\"c1\" href=\"aaa.XHTML\" media-type=\"application/xhtml+xml\"/>",
            "<item id=\"c2\" href=\"zzz.xhtml\" media-type=\"application/xhtml+xml\"/>",
            "</manifest><spine><itemref idref=\"c2\"/><itemref idref=\"c1\"/></spine></package>");
        let ch_a = "<html><body><p>ALPHACHAPTER content here ok</p></body></html>";
        let ch_z = "<html><body><p>ZULUCHAPTER content here ok</p></body></html>";
        let mut z = zip_stored("META-INF/container.xml", container.as_bytes());
        z.extend(zip_stored("OEBPS/content.opf", opf.as_bytes()));
        z.extend(zip_stored("OEBPS/aaa.XHTML", ch_a.as_bytes()));
        z.extend(zip_stored("OEBPS/zzz.xhtml", ch_z.as_bytes()));
        let (text, w) = extract_text_with_warnings("ebook", "b.epub", &z).unwrap();
        assert!(text.contains("ALPHACHAPTER"),
            "uppercase .XHTML dropped: {text} {w:?}");
        assert!(text.contains("ZULUCHAPTER"), "{text}");
        assert!(text.find("ZULUCHAPTER") < text.find("ALPHACHAPTER"),
            "spine order ignored: {text}");
    }

    #[test]
    fn wave2_pptx_presentation_order() {
        let pres = concat!(
            "<p:presentation><p:sldIdLst>",
            "<p:sldId id=\"256\" r:id=\"rId2\"/><p:sldId id=\"257\" r:id=\"rId1\"/>",
            "</p:sldIdLst></p:presentation>");
        let rels = concat!(
            "<Relationships>",
            "<Relationship Id=\"rId1\" Type=\"slide\" Target=\"slides/slide1.xml\"/>",
            "<Relationship Id=\"rId2\" Type=\"slide\" Target=\"slides/slide2.xml\"/>",
            "</Relationships>");
        let mut z = zip_stored("ppt/presentation.xml", pres.as_bytes());
        z.extend(zip_stored("ppt/_rels/presentation.xml.rels", rels.as_bytes()));
        z.extend(zip_stored("ppt/slides/slide1.xml",
            &slide_xml("FIRSTFILE slide content here")));
        z.extend(zip_stored("ppt/slides/slide2.xml",
            &slide_xml("SECONDFILE slide content here")));
        let (text, _w) = extract_text_with_warnings("slides", "d.pptx", &z).unwrap();
        assert!(text.find("SECONDFILE") < text.find("FIRSTFILE"),
            "presentation order ignored: {text}");
    }

    #[test]
    fn wave2_hybrid_pdf_scanned_page_warned() {
        // Page 1 text layer, page 2 image-only: scanned page must
        // be named incomplete, never silent rc=0 Complete.
        let pdf = concat!(
            "%PDF-1.4\n",
            "1 0 obj<</Type /Catalog /Pages 2 0 R>>endobj\n",
            "2 0 obj<</Type /Pages /Kids [3 0 R 4 0 R] /Count 2>>endobj\n",
            "3 0 obj<</Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 5 0 R /Resources<</Font<</F1 7 0 R>>>>>>endobj\n",
            "4 0 obj<</Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 6 0 R /Resources<</XObject<</Im1 8 0 R>>>>>>endobj\n",
            "5 0 obj<</Length 60>>stream\nBT /F1 12 Tf 72 720 Td (Cover page text layer here ok) Tj ET\nendstream endobj\n",
            "6 0 obj<</Length 30>>stream\nq 612 0 0 792 0 0 cm /Im1 Do Q\nendstream endobj\n",
            "7 0 obj<</Type /Font /Subtype /Type1 /BaseFont /Helvetica>>endobj\n",
            "8 0 obj<</Type /XObject /Subtype /Image /Width 100 /Height 100 /ColorSpace /DeviceGray /BitsPerComponent 1 /Length 4>>stream\nxxxx\nendstream endobj\n",
            "trailer<</Root 1 0 R>>\n%%EOF\n");
        let report = extract_pdf_report(pdf.as_bytes()).unwrap();
        assert!(report.text.contains("Cover page"), "{}", report.text);
        assert!(report.warnings.iter().any(|w| {
            let l = w.to_ascii_lowercase();
            l.contains("scanned") || l.contains("hybrid") || l.contains("image-only")
        }), "hybrid scanned page silent: {:?}", report.warnings);
    }

}
