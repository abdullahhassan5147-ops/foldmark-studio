//! Windows version-resource embedding (zero external crates).
//!
//! On Windows targets this generates a `.rc` file with product name,
//! version and icon, compiles it with windres (GNU/MinGW) or rc.exe
//! (MSVC) when one is available, and links it into `foldmark.exe`.
//! The metadata matters for users (Explorer Properties) and for code
//! signing programmes such as SignPath Foundation, which require
//! product-name / product-version attributes on signed binaries.
//!
//! If no resource compiler is found the build still succeeds, just
//! without the resource; a cargo warning says so. Non-Windows targets
//! are untouched.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let mut parts: Vec<u64> = version
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect();
    parts.resize(4, 0);
    let (a, b, c, d) = (parts[0], parts[1], parts[2], parts[3]);

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon = manifest_dir.join("../../packaging/windows/foldmark.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let icon_line = if icon.exists() {
        // Forward slashes are accepted by both windres and rc.exe.
        let p = icon.to_string_lossy().replace('\\', "/");
        format!("1 ICON \"{p}\"\n")
    } else {
        String::new()
    };

    let rc = format!(
        r#"{icon_line}1 VERSIONINFO
FILEVERSION {a},{b},{c},{d}
PRODUCTVERSION {a},{b},{c},{d}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "CompanyName", "Foldmark Studio"
            VALUE "FileDescription", "Foldmark Studio - your files, ready for any AI, without leaving your computer"
            VALUE "FileVersion", "{version}"
            VALUE "InternalName", "foldmark"
            VALUE "LegalCopyright", "Copyright (c) 2026 Abdullah. MIT License."
            VALUE "OriginalFilename", "foldmark.exe"
            VALUE "ProductName", "Foldmark Studio"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#
    );

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let rc_path = out_dir.join("foldmark.rc");
    if fs::write(&rc_path, rc).is_err() {
        println!("cargo:warning=could not write Windows resource file; continuing without it");
        return;
    }

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let res_path = out_dir.join(if target_env == "msvc" {
        "foldmark.res"
    } else {
        "foldmark-res.o"
    });

    let compiled = if target_env == "msvc" {
        run("rc.exe", &[format!("/fo{}", res_path.display()), rc_path.display().to_string()])
            || run("rc", &[format!("/fo{}", res_path.display()), rc_path.display().to_string()])
    } else {
        let mut tools: Vec<String> = Vec::new();
        if let Ok(w) = env::var("WINDRES") {
            tools.push(w);
        }
        tools.push("x86_64-w64-mingw32-windres".into());
        tools.push("windres".into());
        tools.iter().any(|tool| {
            run(
                tool,
                &[
                    rc_path.display().to_string(),
                    "-O".into(),
                    "coff".into(),
                    "-o".into(),
                    res_path.display().to_string(),
                ],
            )
        })
    };

    if compiled && res_path.exists() {
        println!("cargo:rustc-link-arg-bin=foldmark={}", res_path.display());
    } else {
        println!(
            "cargo:warning=no Windows resource compiler (windres/rc.exe) found; \
             foldmark.exe will have no version metadata or icon"
        );
    }
}

fn run(tool: &str, args: &[String]) -> bool {
    Command::new(tool)
        .args(args)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[allow(dead_code)]
fn _unused(_: &Path) {}
