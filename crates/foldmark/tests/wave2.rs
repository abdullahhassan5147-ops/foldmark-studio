// Wave2 counterexample tests: invalid budgets, corrupt-index search
// JSON completeness, MCP protocol strictness. Binary-level so the
// exact exit codes / wire shapes users see are what is asserted.
use std::io::Write;
use std::process::{Command, Stdio};

fn bin() -> &'static str { env!("CARGO_BIN_EXE_foldmark") }

fn home(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!(
        "foldmark-wave2-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(home: &std::path::Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(bin()).args(args)
        .env("FOLDMARK_HOME", home)
        .env("FOLDMARK_OCR", "0")
        .output().unwrap();
    (out.status.code().unwrap_or(-1),
     String::from_utf8_lossy(&out.stdout).to_string(),
     String::from_utf8_lossy(&out.stderr).to_string())
}

fn mcp(home: &std::path::Path, lines: &[&str]) -> Vec<String> {
    let mut child = Command::new(bin()).arg("mcp")
        .env("FOLDMARK_HOME", home)
        .env("FOLDMARK_OCR", "0")
        .stdin(Stdio::piped()).stdout(Stdio::piped())
        .stderr(Stdio::null()).spawn().unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        for l in lines { writeln!(stdin, "{l}").unwrap(); }
    }
    let out = child.wait_with_output().unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines().map(|s| s.to_string()).collect()
}

#[test]
fn wave2_invalid_budget_cli_rc2() {
    let h = home("budget");
    let doc = h.join("doc.txt");
    std::fs::write(&doc, "alpha beta gamma delta epsilon zeta eta theta\n").unwrap();
    let doc = doc.to_str().unwrap().to_string();
    for args in [
        vec!["optimize", &doc, "--budget", "abc"],
        vec!["optimize", &doc, "--budget", "-5"],
        vec!["optimize", &doc, "--budget", "10.5"],
        vec!["optimize", &doc, "--budget", "99999999999999999999999"],
        vec!["optimize", &doc, "--budget=abc"],
        vec!["optimize", &doc, "--budget"],
        vec!["goal", "alpha", "--budget", "abc"],
        vec!["goal", "alpha", "--budget=-1"],
        vec!["search", "alpha", "--limit", "abc"],
        vec!["search", "alpha", "--limit", "-2"],
    ] {
        let (rc, _out, err) = run(&h, &args);
        assert_eq!(rc, 2, "args {args:?} rc={rc} err={err}");
        assert!(err.to_ascii_lowercase().contains("budget")
            || err.to_ascii_lowercase().contains("limit"),
            "args {args:?} err not loud: {err}");
    }
    // valid budget still works
    let (rc, _o, _e) = run(&h, &["optimize", &doc, "--budget", "100"]);
    assert_eq!(rc, 0);
}

#[test]
fn wave2_corrupt_index_search_json_incomplete() {
    let h = home("corrupt");
    std::fs::write(h.join("index.fm9"), b"garbage-not-an-index").unwrap();
    let (rc, out, _err) = run(&h, &["search", "alpha", "--json"]);
    assert!(out.contains("\"completeness\""), "no completeness: {out}");
    assert!(out.contains("\"status\":\"incomplete\"")
        || out.contains("incomplete"),
        "corrupt index search JSON claims complete: rc={rc} {out}");
    assert_ne!(rc, 0, "corrupt index search rc=0: {out}");
}

#[test]
fn wave2_mcp_protocol_strict() {
    let h = home("mcp");
    let out = mcp(&h, &[
        "not json at all",
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"foldmark_goal","arguments":{"goal":"alpha","budget":"50"}}}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"foldmark_goal","arguments":{"goal":"alpha","budget":-5}}}"#,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"foldmark_goal","arguments":{"goal":"alpha","budget":1e30}}}"#,
        r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"foldmark_search","arguments":{"query":"alpha","limit":"1"}}}"#,
        r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"foldmark_search","arguments":{"query":"alpha","limit":-3}}}"#,
        r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"foldmark_optimize","arguments":{"path":"/nonexistent.txt","budget":"50"}}}"#,
    ]);
    // invalid JSON -> -32700; notifications -> silence;
    // initialize + 6 tool calls -> 6 responses. Total 8 lines.
    assert_eq!(out.len(), 8, "responses: {out:?}");
    assert!(out[0].contains("-32700"), "parse error missing: {}", out[0]);
    for (i, line) in out.iter().enumerate().skip(2) {
        assert!(line.contains("isError\":true") || line.contains("\"error\""),
            "response {i} not an error: {line}");
    }
}

#[test]
fn wave2_mcp_sees_external_index() {
    let h = home("stale");
    let docs = h.join("docs");
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::write(docs.join("a.txt"),
        "photosynthesis converts sunlight into chemical energy in plants\n").unwrap();
    // Start MCP, search (empty), index externally via CLI while the
    // server runs, search again: second search must see the doc or
    // say stale loudly, never silent empty hits.
    let mut child = Command::new(bin()).arg("mcp")
        .env("FOLDMARK_HOME", &h).env("FOLDMARK_OCR", "0")
        .stdin(Stdio::piped()).stdout(Stdio::piped())
        .stderr(Stdio::null()).spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = std::io::BufReader::new(child.stdout.take().unwrap());
    use std::io::BufRead;
    let ask = |stdin: &mut std::process::ChildStdin,
                   stdout: &mut std::io::BufReader<std::process::ChildStdout>,
                   line: &str| -> String {
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
        let mut resp = String::new();
        stdout.read_line(&mut resp).unwrap();
        resp
    };
    let r1 = ask(&mut stdin, &mut stdout,
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"foldmark_search","arguments":{"query":"photosynthesis"}}}"#);
    assert!(!r1.contains("photosynthesis converts"), "pre-index hit? {r1}");
    let (rc, _o, e) = run(&h, &["index", docs.to_str().unwrap()]);
    assert_eq!(rc, 0, "index failed: {e}");
    let r2 = ask(&mut stdin, &mut stdout,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"foldmark_search","arguments":{"query":"photosynthesis"}}}"#);
    drop(stdin);
    let _ = child.wait();
    assert!(r2.contains("photosynthesis")
        && (r2.contains("a.txt") || r2.to_ascii_lowercase().contains("stale")),
        "MCP stale index silent: {r2}");
}
