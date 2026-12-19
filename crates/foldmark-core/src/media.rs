//! Image & diagram representation planning (10.0).
//!
//! For an image, Foldmark answers three questions with labelled
//! estimates: what would sending it to a vision model cost (per
//! model family, formula shown), what does its text cost instead
//! (OCR / diagram text / embedded metadata), and what resize keeps
//! it readable at the lowest cost. Advice only — nothing is
//! rewritten unless the user explicitly asks for a resized copy.

use crate::extract::{image_dimensions_pub, image_metadata_text, mask_secrets, ocr_status, run_ocr_outcome, vision_token_estimate, OcrOutcome};

/// Single recommended long side everywhere (extract tip, resize
/// plan, UI): 1568 keeps diagram text readable (Claude cap) and
/// cuts GPT tiling. Previously extract said 1568 while the plan
/// recommended 1024 — inconsistent advice for the same image.
pub const RECOMMENDED_LONG_SIDE: u32 = 1568; // readability/Claude cap; GPT tiling may not drop
use crate::tokens::{count_tokens, ModelProfile};

#[derive(Clone, Debug)]
pub struct VisionEstimate {
    pub family: &'static str,
    pub tokens: usize,
    pub formula: &'static str,
    pub exact: bool,
}

#[derive(Clone, Debug)]
pub struct ResizeOption {
    pub width: u32,
    pub height: u32,
    pub gpt_tokens: usize,
}

#[derive(Clone, Debug)]
pub struct ImagePlan {
    pub name: String,
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
    pub estimates: Vec<VisionEstimate>,
    pub resize_options: Vec<ResizeOption>,
    pub recommended: Option<ResizeOption>,
    pub metadata_text: String,
    pub ocr_text: Option<String>,
    /// "available" | "missing" | "disabled" | "no_text" | "timeout" | "not_run"
    pub ocr_status: &'static str,
    /// Token cost of the text representation, when text exists.
    pub text_tokens: Option<usize>,
    pub advice: Vec<String>,
}

/// Per-family vision-token estimates. GPT uses the published tiling
/// model; Claude/Gemini are labelled approximations (providers do
/// not publish exact formulas) — never presented as exact.
pub fn vision_estimates(w: u32, h: u32) -> Vec<VisionEstimate> {
    if w == 0 || h == 0 { return Vec::new(); }
    let gpt = vision_token_estimate(w, h);
    // Claude approx: (w*h)/750 after long-side cap 1568 (public guidance).
    let scale = (1568.0 / w.max(h) as f64).min(1.0);
    let (cw, ch) = (w as f64 * scale, h as f64 * scale);
    let claude = ((cw * ch) / 750.0).ceil() as usize;
    // Gemini approx: 258 tokens per 768x768 tile (public guidance).
    let tiles = (w as f64 / 768.0).ceil() * (h as f64 / 768.0).ceil();
    let gemini = 258 * tiles as usize;
    vec![
        VisionEstimate { family: "gpt", tokens: gpt, exact: false,
            formula: "85 + 170/tile, fit 2048, short side 768, 512px tiles (published tiling model)" },
        VisionEstimate { family: "claude", tokens: claude, exact: false,
            formula: "approx (w*h)/750 after 1568 long-side cap — estimate, not published exact" },
        VisionEstimate { family: "gemini", tokens: gemini, exact: false,
            formula: "approx 258 per 768x768 tile — estimate, not published exact" },
    ]
}

pub fn resize_options(w: u32, h: u32) -> Vec<ResizeOption> {
    if w == 0 || h == 0 { return Vec::new(); }
    let long = w.max(h);
    [2048u32, 1568, 1024, 768].iter()
        .filter(|&&target| target < long)
        .map(|&target| {
            let s = target as f64 / long as f64;
            let (nw, nh) = ((w as f64 * s).round() as u32, (h as f64 * s).round() as u32);
            ResizeOption { width: nw, height: nh, gpt_tokens: vision_token_estimate(nw, nh) }
        })
        .collect()
}

pub fn plan_image(name: &str, bytes: &[u8], profile: ModelProfile, run_ocr: bool) -> ImagePlan {
    let ocr = if run_ocr { Some(run_ocr_outcome(bytes)) } else { None };
    plan_image_with_ocr(name, bytes, profile, ocr)
}

/// Plan with a precomputed OCR outcome (None = status probe only).
/// Split out so timeout advice is testable without a hung tesseract.
pub fn plan_image_with_ocr(name: &str, bytes: &[u8], profile: ModelProfile,
                           ocr: Option<OcrOutcome>) -> ImagePlan {
    let (w, h, fmt) = image_dimensions_pub(bytes).unwrap_or((0, 0, "unknown"));
    let estimates = vision_estimates(w, h);
    let options = resize_options(w, h);
    // Recommend the smallest option whose long side stays >=1024
    // (diagram text readable); fall back to the largest option.
    // No recommendation at/below the cap: resizing a 1500px image
    // to 1024 is not "for the 1568 cap", it is just smaller.
    let recommended = if w.max(h) > RECOMMENDED_LONG_SIDE {
        options.iter()
            .find(|o| o.width.max(o.height) == RECOMMENDED_LONG_SIDE).cloned()
    } else { None };
    // B2-a: plan name/metadata/OCR text are emitted to CLI/MCP JSON;
    // mask filename and embedded secrets like every other surface.
    let metadata_text = mask_secrets(&image_metadata_text(bytes));
    let (ocr_text, ocr_status) = if let Some(outcome) = ocr {
        match outcome {
            OcrOutcome::Text(t) => (Some(mask_secrets(&t)), "available"),
            OcrOutcome::Missing => (None, "missing"),
            OcrOutcome::NoText => (None, "no_text"),
            OcrOutcome::Disabled => (None, "disabled"),
            OcrOutcome::Timeout => (None, "timeout"),
            OcrOutcome::Failed => (None, "failed"),
            OcrOutcome::TextUnreliable(t) =>
                (Some(mask_secrets(&t)), "available_unreliable"),
        }
    } else { (None, ocr_status()) };
    let text_repr = [metadata_text.as_str(), ocr_text.as_deref().unwrap_or("")].join("\n");
    let text_tokens = if text_repr.trim().len() >= 20 {
        Some(count_tokens(text_repr.trim(), profile).tokens)
    } else { None };
    let mut advice = Vec::new();
    if let (Some(tt), Some(gpt)) = (text_tokens, estimates.first()) {
        if tt * 3 < gpt.tokens {
            advice.push(format!(
                "Text representation (~{tt} tokens) is far cheaper than vision (~{} tokens): send the text, keep the image for reference.",
                gpt.tokens));
        }
    }
    if let Some(r) = &recommended {
        if let Some(gpt) = estimates.first() {
            if r.gpt_tokens < gpt.tokens {
                advice.push(format!(
                    "Resize to {}x{} before sending: ~{} → ~{} GPT vision tokens, diagram text stays readable.",
                    r.width, r.height, gpt.tokens, r.gpt_tokens));
            } else {
                // GPT tiling can make 1568 cost the same as the
                // original; never claim a saving that isn't there.
                advice.push(format!(
                    "Resize to {}x{} for the 1568 long-side cap (Claude/readability); GPT tiling estimate is unchanged (~{} tokens).",
                    r.width, r.height, gpt.tokens));
            }
        }
    }
    if ocr_status == "missing" {
        advice.push("WARNING ocr_missing: tesseract not installed — image text was NOT read and this image will NOT be indexed (no placeholder). Install tesseract (eng+urd) or the bundled OCR pack.".into());
    } else if ocr_status == "timeout" {
        // B3-b: timeout was invisible in advice (CLI prints advice
        // only) and misread as "no text found".
        advice.push("WARNING ocr_timeout: tesseract exceeded its time budget and was killed — image text was NOT read. Retry, or check the OCR installation; this is not 'no text found'.".into());
    } else if ocr_status == "disabled" {
        advice.push("WARNING ocr_disabled: OCR disabled via FOLDMARK_OCR=0 — image text was NOT read.".into());
    } else if ocr_text.is_none() && metadata_text.trim().is_empty() {
        advice.push("No embedded/OCR text found. Send the resized image to a vision model instead.".into());
    }
    advice.push("Estimates are labelled per family; only the text token count uses your selected profile.".into());
    ImagePlan {
        name: mask_secrets(name), format: fmt.to_string(), width: w, height: h,
        bytes: bytes.len(), estimates, resize_options: options, recommended,
        metadata_text, ocr_text, ocr_status, text_tokens, advice,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn png(w: u32, h: u32, text_chunk: Option<(&str, &str)>) -> Vec<u8> {
        // Minimal PNG: signature + IHDR + optional tEXt + IEND.
        // CRCs are zero — our parser reads structure, not CRC (and
        // says so); real files carry real CRCs.
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&w.to_be_bytes());
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
        let chunk = |out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]| {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend_from_slice(kind);
            out.extend_from_slice(data);
            out.extend_from_slice(&[0, 0, 0, 0]);
        };
        chunk(&mut out, b"IHDR", &ihdr);
        if let Some((k, v)) = text_chunk {
            let mut d = k.as_bytes().to_vec();
            d.push(0);
            d.extend_from_slice(v.as_bytes());
            chunk(&mut out, b"tEXt", &d);
        }
        chunk(&mut out, b"IEND", &[]);
        out
    }
    #[test]
    fn plan_estimates_and_resize() {
        let bytes = png(2400, 1600, Some(("Description",
            "Architecture diagram: client to API gateway to database, queue between gateway and workers")));
        let plan = plan_image("diagram.png", &bytes, ModelProfile::Generic, false);
        assert_eq!((plan.width, plan.height), (2400, 1600));
        assert_eq!(plan.estimates.len(), 3);
        assert!(plan.estimates.iter().all(|e| !e.exact));
        assert!(plan.text_tokens.unwrap() < 60);
        let rec = plan.recommended.unwrap();
        assert_eq!(rec.width.max(rec.height), RECOMMENDED_LONG_SIDE);
        assert!(rec.gpt_tokens <= plan.estimates[0].tokens);
        assert!(!plan.advice.iter().any(|a| a.contains("→") && rec.gpt_tokens >= plan.estimates[0].tokens), "{:?}", plan.advice);
        assert!(plan.advice.iter().any(|a| a.contains("far cheaper")));
    }
    #[test]
    fn small_image_no_resize() {
        let plan = plan_image("x.png", &png(400, 300, None), ModelProfile::Generic, false);
        assert!(plan.resize_options.is_empty());
        assert!(plan.recommended.is_none());
    }
    #[test]
    fn plan_timeout_advice_and_name_masked() {
        // B3-b: timeout advice was absent (misread as no text);
        // B2-a: plan name leaked filename secret.
        let bytes = png(800, 600, Some(("Description",
            "Architecture diagram with gateway and database queue workers")));
        for meta in [Some(bytes.clone()), None] {
            let b = meta.unwrap_or_else(|| png(800, 600, None));
            let plan = plan_image_with_ocr(
                "api_key=filenameSecret123.png", &b,
                ModelProfile::Generic, Some(OcrOutcome::Timeout));
            assert_eq!(plan.ocr_status, "timeout");
            assert!(plan.advice.iter().any(|a| a.contains("ocr_timeout")),
                "timeout advice missing: {:?}", plan.advice);
            assert!(!plan.advice.iter().any(|a|
                a.contains("No embedded/OCR text found")),
                "timeout mislabelled as no-text: {:?}", plan.advice);
            assert!(!plan.name.contains("filenameSecret123"),
                "plan name leaked: {}", plan.name);
        }
    }

}
