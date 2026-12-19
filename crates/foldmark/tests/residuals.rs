// Residual disposition red tests (2026-12-19 non-author residuals).
use std::process::Command;

fn bin() -> &'static str { env!("CARGO_BIN_EXE_foldmark") }
fn home(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!(
        "foldmark-residual-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn run(home: &std::path::Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(bin()).args(args)
        .env("FOLDMARK_HOME", home).env("FOLDMARK_OCR", "0")
        .output().unwrap();
    (out.status.code().unwrap_or(-1),
     String::from_utf8_lossy(&out.stdout).to_string(),
     String::from_utf8_lossy(&out.stderr).to_string())
}

#[test]
fn r1_short_pure_alpha_split_continuation_masked() {
    let h = home("r1");
    let f = h.join("doc.md");
    std::fs::write(&f, "api_key = FIRSTHALF12345\nabcdefg\nordinary prose line here\n").unwrap();
    let (rc, out, _) = run(&h, &["convert", f.to_str().unwrap(), "--json"]);
    assert_eq!(rc, 0, "{out}");
    assert!(!out.contains("abcdefg"), "7-char pure-alpha continuation leaked: {out}");
    assert!(out.contains("ordinary prose"), "prose must survive: {out}");
    // non-author adjacent residual: bare token / bearer_token split
    for key in ["token", "bearer_token"] {
        std::fs::write(&f, format!("{key} =\nqzxwv\nnormal prose here\n")).unwrap();
        let (rc, out, _) = run(&h, &["convert", f.to_str().unwrap(), "--json"]);
        assert_eq!(rc, 0, "{out}");
        assert!(!out.contains("qzxwv"), "{key} split continuation leaked: {out}");
    }
}

#[test]
fn r2_tokens_and_image_oversize_loud() {
    let h = home("r2");
    let f = h.join("big.txt");
    std::fs::write(&f, vec![b'a'; 68_000_000]).unwrap();
    for cmd in ["tokens", "image"] {
        let (rc, out, err) = run(&h, &[cmd, f.to_str().unwrap(), "--json"]);
        assert_ne!(rc, 0, "{cmd} oversize must fail");
        assert!(format!("{out}{err}").contains("input_too_large"),
            "{cmd}: {out} {err}");
    }
}

#[test]
fn r3_text_api_oversize_incomplete_not_processed() {
    use foldmark_core::modes::{convert_text, optimize_text, OptimizeOptions, MAX_INPUT_BYTES};
    use foldmark_core::tokens::ModelProfile;
    let big = "a".repeat(MAX_INPUT_BYTES + 1);
    let r = convert_text("big.txt", "text", &big, ModelProfile::Generic, true);
    assert!(!r.completeness.is_complete(), "convert_text oversize complete");
    assert!(r.warnings.iter().any(|w| w.contains("input_too_large")), "{:?}", r.warnings);
    assert!(r.markdown.len() < 4096, "oversize body emitted {} bytes", r.markdown.len());
    let o = optimize_text("big.txt", "text", &big,
        &OptimizeOptions::default());
    assert!(!o.completeness.is_complete(), "optimize_text oversize complete");
    assert!(o.warnings.iter().any(|w| w.contains("input_too_large")), "{:?}", o.warnings);
    assert!(o.output.len() < 4096, "oversize output {} bytes", o.output.len());
    assert!(o.preservation.preserved_pct.is_nan(),
        "oversize preservation must be unknown (NaN), got {}", o.preservation.preserved_pct);
}

#[test]
fn r4_goal_confidence_not_high_on_incomplete_corpus() {
    // Index a partial pptx (encrypted slide2) + clean doc matching goal.
    let h = home("r4");
    let docs = h.join("docs"); std::fs::create_dir_all(&docs).unwrap();
    std::fs::write(docs.join("clean.md"),
        "calculus derivatives integrals limits continuity theorems proofs examples\n").unwrap();
    // reuse council fixture shape via convert-verified partial: zip with
    // encrypted entry flag on slide2
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in data { crc ^= b as u32;
            for _ in 0..8 { crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 }; } }
        !crc
    }
    fn entry(name: &str, flags: u16, data: &[u8]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(b"PK\x03\x04");
        v.extend_from_slice(&20u16.to_le_bytes());
        v.extend_from_slice(&flags.to_le_bytes());
        v.extend_from_slice(&0u16.to_le_bytes());
        v.extend_from_slice(&[0u8; 4]);
        v.extend_from_slice(&crc32(data).to_le_bytes());
        v.extend_from_slice(&(data.len() as u32).to_le_bytes());
        v.extend_from_slice(&(data.len() as u32).to_le_bytes());
        v.extend_from_slice(&(name.len() as u16).to_le_bytes());
        v.extend_from_slice(&0u16.to_le_bytes());
        v.extend_from_slice(name.as_bytes());
        v.extend_from_slice(data);
        v
    }
    let s1 = b"<p:sld><a:t>calculus derivatives integrals limits</a:t></p:sld>";
    let s2 = b"<p:sld><a:t>hidden</a:t></p:sld>";
    let mut pptx = entry("ppt/slides/slide1.xml", 0, s1);
    pptx.extend(entry("ppt/slides/slide2.xml", 1, s2));
    std::fs::write(docs.join("partial.pptx"), pptx).unwrap();
    let (rc, out, err) = run(&h, &["index", docs.to_str().unwrap()]);
    assert_eq!(rc, 0, "{out} {err}");
    let (rc, out, err) = run(&h, &["goal",
        "calculus derivatives integrals limits continuity",
        "--budget", "8000", "--json"]);
    assert_eq!(rc, 0, "{out} {err}");
    // stdout must be pure JSON (notes on stderr)
    assert!(out.trim_start().starts_with('{'), "goal --json stdout not pure JSON: {}", &out[..200.min(out.len())]);
    assert!(out.contains("\"incomplete\""), "corpus incomplete expected: {out}");
    assert!(!out.contains("\"confidence_label\":\"high\"")
        && !out.contains("\"confidence_label\": \"high\""),
        "confidence high on incomplete corpus: {out}");
}

#[test]
fn r6_bearer_split_keyword_scope_chained_alpha() {
    let h = home("r6");
    let f = h.join("doc.md");
    // Bare scheme split across newline (Council residual), short+long,
    // Basic split, and short same-line Bearer.
    for (input, secret) in [
        ("Bearer\nqzxwv\nprose line here\n", "qzxwv"),
        ("Bearer\nAbC123xYz9QwErTyUiOpAsDfGhJk\nprose line here\n",
         "AbC123xYz9QwErTyUiOpAsDfGhJk"),
        ("bearer:\nZx9QwErTy1234567890AbCdEf\nprose line here\n",
         "Zx9QwErTy1234567890AbCdEf"),
        ("Basic\ndXNlcjpwYXNzd29yZA==\nprose line here\n",
         "dXNlcjpwYXNzd29yZA"),
        ("Bearer qzxwv tail\n", "qzxwv"),
    ] {
        std::fs::write(&f, input).unwrap();
        let (rc, out, _) = run(&h, &["convert", f.to_str().unwrap(), "--json"]);
        assert_eq!(rc, 0, "{out}");
        assert!(!out.contains(secret), "scheme secret leaked {input:?}: {out}");
    }
    // Keyword scope: explicit assignment forms mask; prose survives.
    std::fs::write(&f, concat!(
        "credential = credvalue12345xyz\n",
        "credentials: credvalue67890xyz\n",
        "session_id = sessvalue12345xyz\n",
        "sessionid: sessvalue67890xyz\n",
        "cookie = cookievalue12345\n",
        "session = sessionvalue12345\n",
        "auth = authvalue12345xyz\n",
        "Cookie: sessionid=cookiehdr12345xyz; Path=/\n",
        "Set-Cookie: session=setcookie12345xyz; Path=/\n",
        "token budget: 8000\n",
        "session notes: calculus review\n",
        "cookie recipe: flour sugar butter\n",
        "auth chapter: introduction to proofs\n",
        "credential policy: reviewed annually\n",
    )).unwrap();
    let (rc, out, _) = run(&h, &["convert", f.to_str().unwrap(), "--json"]);
    assert_eq!(rc, 0, "{out}");
    for secret in ["credvalue12345xyz", "credvalue67890xyz",
                   "sessvalue12345xyz", "sessvalue67890xyz",
                   "cookievalue12345", "sessionvalue12345",
                   "authvalue12345xyz", "cookiehdr12345xyz",
                   "setcookie12345xyz"] {
        assert!(!out.contains(secret), "{secret} leaked: {out}");
    }
    for prose in ["token budget: 8000", "session notes: calculus",
                  "cookie recipe: flour", "auth chapter: introduction",
                  "credential policy: reviewed"] {
        assert!(out.contains(prose), "prose eaten {prose:?}: {out}");
    }
    // Chained pure-alpha fragments: all masked, prose after survives.
    std::fs::write(&f,
        "api_key = FIRSTHALF12345\nabcdefg\nhijklmn\nopqrstu\nordinary prose line here\n")
        .unwrap();
    let (rc, out, _) = run(&h, &["convert", f.to_str().unwrap(), "--json"]);
    assert_eq!(rc, 0, "{out}");
    for frag in ["abcdefg", "hijklmn", "opqrstu"] {
        assert!(!out.contains(frag), "chained fragment {frag} leaked: {out}");
    }
    assert!(out.contains("ordinary prose"), "prose must survive: {out}");
}

#[test]
fn r7_skipped_doc_and_plain_zip_not_forgotten_by_goal() {
    let h = home("r7");
    let docs = h.join("docs"); std::fs::create_dir_all(&docs).unwrap();
    std::fs::write(docs.join("notes.md"),
        "calculus derivatives integrals limits continuity theorems proofs\n").unwrap();
    // Empty pptx: skipped entirely at index time.
    std::fs::write(docs.join("slides.pptx"), b"").unwrap();
    // Plain zip: unsupported container, must be named exclusion.
    std::fs::write(docs.join("archive.zip"), b"PK\x03\x04junkjunkjunk").unwrap();
    let (rc, out, err) = run(&h, &["index", docs.to_str().unwrap(), "--json"]);
    assert_eq!(rc, 0, "{out} {err}");
    assert!(out.contains("\"incomplete\""), "index must be incomplete: {out}");
    assert!(out.contains("archive.zip"), "zip must be named: {out}");
    let (rc, out, err) = run(&h, &["goal",
        "calculus derivatives integrals limits",
        "--budget", "8000", "--json"]);
    assert_eq!(rc, 0, "{out} {err}");
    assert!(out.contains("\"incomplete\""),
        "goal must not forget skipped files: {out}");
    assert!(!out.contains("\"confidence_label\":\"high\"")
        && !out.contains("\"confidence_label\": \"high\""),
        "confidence high on skipped-doc corpus: {out}");
    assert!(!out.contains("\"preserved_pct\":100")
        && !out.contains("\"preserved_pct\": 100"),
        "preserved 100 on skipped-doc corpus: {out}");
}

#[test]
fn r8_masking_fixed_point_and_compound_keywords() {
    let h = home("r8");
    let f = h.join("doc.md");
    std::fs::write(&f, concat!(
        "Bearer\nqzxwvuts12345\n",
        "session_id=sessvalue12345\n",
        "auth_token=authvalue12345\n",
        "secret_key=secretvalue12345\n",
    )).unwrap();
    let (rc, out, _) = run(&h, &["convert", f.to_str().unwrap(), "--json"]);
    assert_eq!(rc, 0, "{out}");
    assert!(out.contains("Bearer\\n[MASKED]\\n"), "bracket corruption: {out}");
    assert!(out.contains("session_id=[MASKED]"), "compound keyword mangled: {out}");
    assert!(out.contains("auth_token=[MASKED]"), "compound keyword mangled: {out}");
    assert!(out.contains("secret_key=[MASKED]"), "compound keyword mangled: {out}");
    assert!(out.contains("\"masked_count\":4"), "count inflated: {out}");
}
