// Council C1/C3/C4/C6 counterexample tests (2026-12-19 packet).
// Binary-level: exit codes and artifact bytes users see.
use std::process::Command;

fn bin() -> &'static str { env!("CARGO_BIN_EXE_foldmark") }

fn home(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!(
        "foldmark-council-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(home: &std::path::Path, args: &[&str]) -> (i32, String, String) {
    run_env(home, args, &[])
}

fn run_env(home: &std::path::Path, args: &[&str],
           env: &[(&str, &str)]) -> (i32, String, String) {
    let mut cmd = Command::new(bin());
    cmd.args(args).env("FOLDMARK_HOME", home).env("FOLDMARK_OCR", "0");
    for (k, v) in env { cmd.env(k, v); }
    let out = cmd.output().unwrap();
    (out.status.code().unwrap_or(-1),
     String::from_utf8_lossy(&out.stdout).to_string(),
     String::from_utf8_lossy(&out.stderr).to_string())
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 }
                  else { crc >> 1 };
        }
    }
    !crc
}

fn zip_entry(name: &str, flags: u16, data: &[u8]) -> Vec<u8> {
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

/// Partial pptx: slide1 readable, slide2 encrypted (lost).
fn partial_pptx() -> Vec<u8> {
    let mut pptx = zip_entry("ppt/slides/slide1.xml", 0,
        b"<p:sld><a:t>Slide one numbers 42 and 17 here about integrals</a:t></p:sld>");
    pptx.extend(zip_entry("ppt/slides/slide2.xml", 1, b"encrypted-slide"));
    pptx
}

#[test]
fn c1b_out_artifacts_carry_warning_and_completeness() {
    let h = home("c1b");
    let deck = h.join("deck.pptx");
    std::fs::write(&deck, partial_pptx()).unwrap();
    let deck = deck.to_str().unwrap().to_string();

    for (cmd, extra) in [("convert", vec![]),
                         ("optimize", vec!["--budget", "2000"])] {
        let out_path = h.join(format!("{cmd}-out.md"));
        let out_s = out_path.to_str().unwrap().to_string();
        let mut args = vec![cmd, deck.as_str(), "--out", out_s.as_str()];
        args.extend(extra);
        let (rc, _o, e) = run(&h, &args);
        assert_eq!(rc, 0, "{cmd} --out rc={rc} err={e}");
        let artifact = std::fs::read_to_string(&out_path).unwrap();
        assert!(artifact.contains("Slide one"), "{cmd} artifact lost body: {artifact}");
        assert!(artifact.contains("zip:partial-loss"),
            "{cmd} --out artifact silent partial:\n{artifact}");
        assert!(artifact.contains("completeness=incomplete"),
            "{cmd} --out artifact lacks completeness footer:\n{artifact}");
    }

    // Goal --out over an index containing the partial deck.
    let docs = h.join("docs");
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::write(docs.join("deck.pptx"), partial_pptx()).unwrap();
    let (rc, _o, e) = run(&h, &["index", docs.to_str().unwrap()]);
    assert_eq!(rc, 0, "index rc={rc} err={e}");
    let out_path = h.join("goal-out.md");
    let (rc, _o, e) = run(&h, &["goal",
        "convert everything verbatim preserve everything",
        "--budget", "8000", "--out", out_path.to_str().unwrap()]);
    assert_eq!(rc, 0, "goal --out rc={rc} err={e}");
    let artifact = std::fs::read_to_string(&out_path).unwrap();
    assert!(artifact.contains("zip:partial-loss"),
        "goal --out artifact silent partial:\n{artifact}");
    assert!(!artifact.contains("100.0% of corpus tokens preserved"),
        "goal --out false preservation claim:\n{artifact}");
}

#[test]
fn c4_oversize_convert_optimize_typed_cap() {
    // Council C4: 65 MiB convert/optimize unbounded, 68 MB out,
    // completeness complete. Cap must be typed and loud.
    let h = home("c4big");
    let big = h.join("big.txt");
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&big).unwrap();
        let chunk = vec![b'a'; 1024 * 1024];
        for _ in 0..65 { f.write_all(&chunk).unwrap(); }
        f.write_all(b"\n").unwrap();
    }
    let big = big.to_str().unwrap().to_string();
    for cmd in ["convert", "optimize"] {
        let (rc, out, err) = run(&h, &[cmd, &big, "--json"]);
        assert_ne!(rc, 0, "{cmd} oversize rc=0, out {} bytes", out.len());
        assert!(out.len() < 100_000,
            "{cmd} oversize emitted {} bytes unbounded", out.len());
        assert!(out.contains("input_too_large") || err.contains("input_too_large"),
            "{cmd} oversize not typed: out={} err={err}",
            &out[..out.len().min(300)]);
        assert!(!out.contains("\"status\":\"complete\""),
            "{cmd} oversize claimed complete: {}", &out[..out.len().min(300)]);
    }
}

#[test]
fn c4_save_failure_nonzero_rc_and_dirty_json() {
    // Council C4: save failure rc=0 with clean JSON (stderr only).
    let h = home("c4save");
    let docs = h.join("docs");
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::write(docs.join("a.md"),
        "# Limits\nCalculus limits and derivatives study content.\n").unwrap();
    // FOLDMARK_HOME is a regular file: index save must fail.
    let fake_home = h.join("not-a-dir");
    std::fs::write(&fake_home, b"x").unwrap();
    let out = Command::new(bin())
        .args(["index", docs.to_str().unwrap(), "--json"])
        .env("FOLDMARK_HOME", &fake_home)
        .env("FOLDMARK_OCR", "0")
        .output().unwrap();
    let rc = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert_ne!(rc, 0, "save failure rc=0: stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("save_failed") || stdout.contains("save_error"),
        "save failure not in JSON: {stdout}");
    assert!(stdout.contains("incomplete"),
        "save failure JSON still clean/complete: {stdout}");
}

#[cfg(unix)]
#[test]
fn c6_early_exit_tesseract_large_image_no_sigpipe_crash() {
    // Council C6: early-exit tesseract + >pipe-buffer image =
    // SIGPIPE rc141 silent crash on convert and index.
    use std::os::unix::fs::PermissionsExt;
    let h = home("c6sigpipe");
    let fake = h.join("fake-tesseract");
    std::fs::write(&fake, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&fake,
        std::fs::Permissions::from_mode(0o755)).unwrap();
    let docs = h.join("docs");
    std::fs::create_dir_all(&docs).unwrap();
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend(vec![b'x'; 300_000]);
    std::fs::write(docs.join("big.png"), &png).unwrap();
    for args in [
        vec!["convert", docs.join("big.png").to_str().unwrap(), "--json"],
        vec!["index", docs.to_str().unwrap(), "--json"],
    ] {
        // Reset SIGPIPE to default in the child: the test harness
        // ignores it, a user shell does not (reviewer rc141).
        use std::os::unix::process::CommandExt;
        let mut cmd = Command::new(bin());
        cmd.args(&args).env("FOLDMARK_HOME", &h)
            .env_remove("FOLDMARK_OCR")
            .env("FOLDMARK_TESSERACT", &fake);
        unsafe {
            cmd.pre_exec(|| {
                extern "C" { fn signal(sig: i32, handler: usize) -> usize; }
                signal(13, 0); // SIGPIPE -> SIG_DFL
                Ok(())
            });
        }
        let output = cmd.output().unwrap();
        let (rc, out, err) = (output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stdout).to_string(),
            String::from_utf8_lossy(&output.stderr).to_string());
        assert_ne!(rc, 141, "{args:?} SIGPIPE crash rc141 out={out} err={err}");
        assert_ne!(rc, -1, "{args:?} killed by signal out={out} err={err}");
        assert!(out.contains("ocr_") || err.contains("ocr_"),
            "{args:?} silent failure rc={rc} out={out} err={err}");
    }
}
