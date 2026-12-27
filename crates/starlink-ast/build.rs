// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let vendor_dir = manifest_dir.join("vendor");

    declare_dist_tier(&manifest_dir);
    declare_avx512();
    generate_error_codes(&vendor_dir);
    generate_wcsconv_tests(&manifest_dir);
    generate_guide(&manifest_dir);
}

/// Tell every target of the crate which distribution tier this tree is, as
/// `cfg(ast_dist_tier = "full")` or `cfg(ast_dist_tier = "cutdown")`.
///
/// The published archive carries the subset of `tests/fixtures/` that
/// `tests/fixtures/DIST_MANIFEST` names, as the C library's default
/// `make dist` does: enough to show that a build works, without the corpora
/// that exist to catch library defects. `cargo package` can leave a file out
/// but cannot write one, so the marker runs the other way from C's
/// `fixtures/DIST_TIER`, which the dist hook writes into the tarball:
/// `tests/DIST_TIER` is committed, says `full`, and is left out of the
/// archive, and its absence is what makes a tree cut down.
///
/// A test that reads a fixture the manifest does not ship, or that reads the
/// repository outside this crate, carries
/// `#[cfg_attr(ast_dist_tier = "cutdown", ignore = "...")]`, so a run from the
/// archive reports it as ignored, the way the C suite reports a test it did
/// not register, rather than failing on a file left out on purpose.
/// `tests/test_dist_manifest.rs` keeps the manifest and the `include` list in
/// `Cargo.toml` the same.
fn declare_dist_tier(manifest_dir: &Path) {
    println!("cargo::rustc-check-cfg=cfg(ast_dist_tier, values(\"full\", \"cutdown\"))");
    let marker = manifest_dir.join("tests/DIST_TIER");
    let tier = match fs::read_to_string(&marker) {
        Ok(text) => {
            // Watched only while it exists: cargo treats a watched file that
            // is missing as always changed, which would rerun this script,
            // and so run this script again, on every build of a cut-down
            // tree.
            println!("cargo::rerun-if-changed={}", marker.display());
            let tier = text.trim().to_string();
            assert_eq!(tier, "full", "{}: expected `full`", marker.display());
            tier
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // A cut-down tree without its manifest cannot tell a fixture left
            // out on purpose from one that went missing, so every omission
            // would look deliberate. Refuse, as the C CMake build does.
            let manifest = manifest_dir.join("tests/fixtures/DIST_MANIFEST");
            assert!(
                manifest.is_file(),
                "tests/DIST_TIER is absent, so this is a cut-down distribution, \
                 but {} is missing: the archive is malformed",
                manifest.display()
            );
            "cutdown".to_string()
        }
        Err(e) => panic!("{}: {e}", marker.display()),
    };
    println!("cargo::rustc-cfg=ast_dist_tier=\"{tier}\"");
}

/// Set `cfg(ast_avx512)` for an x86-64 target when the compiler can build
/// functions for AVX-512, which Rust has allowed since 1.89, later than the
/// crate's `rust-version`. An older compiler builds the crate without them.
fn declare_avx512() {
    println!("cargo::rustc-check-cfg=cfg(ast_avx512)");
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("x86_64") {
        return;
    }
    let output = std::process::Command::new(env::var("RUSTC").unwrap())
        .arg("--version")
        .output()
        .expect("run rustc --version");
    // "rustc 1.89.0 (29483883e 2025-08-04)"
    let text = String::from_utf8_lossy(&output.stdout);
    let mut numbers = text
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .split('.')
        .map_while(|n| n.parse::<u32>().ok());
    if (numbers.next(), numbers.next()) >= (Some(1), Some(89)) {
        println!("cargo::rustc-cfg=ast_avx512");
    }
}

/// Read `tests/fixtures/wcsconv/cases.txt` and emit one
/// `#[test]` function per case to `$OUT_DIR/wcsconv_generated.rs`.
/// `tests/test_wcsconv.rs` includes the generated file. This gives
/// per-fixture pass/fail visibility (`cargo test wcsconv::azel_fits_wcs`)
/// and lets `--nocapture` traces be filtered by test name.
fn generate_wcsconv_tests(manifest_dir: &Path) {
    let manifest_path = manifest_dir.join("tests/fixtures/wcsconv/cases.txt");
    println!("cargo::rerun-if-changed={}", manifest_path.display());

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let out_path = out_dir.join("wcsconv_generated.rs");

    let text = match fs::read_to_string(&manifest_path) {
        Ok(t) => t,
        Err(_) => {
            // Manifest absent — emit an empty file so include! still
            // compiles. CI will catch any missing-file regression
            // through the runtime test that scans the manifest.
            fs::File::create(&out_path).unwrap();
            return;
        }
    };

    let mut out = String::new();
    out.push_str("// Generated by build.rs from wcsconv/cases.txt — do not edit by hand.\n\n");
    out.push_str("#[allow(non_snake_case)]\nmod wcsconv_cases {\n");
    out.push_str("    use super::run_named_case;\n\n");

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("name") {
            continue;
        }
        // Manifest columns: name | input | expected | encoding | attrs | compare_mode
        let name = match line.split('|').next() {
            Some(n) => n.trim(),
            None => continue,
        };
        if name.is_empty() {
            continue;
        }
        let fn_name = sanitise_test_name(name);
        // The cases' expected outputs are not in the distributed fixture
        // subset (`declare_dist_tier`).
        out.push_str(&format!(
            "    #[test]\n    \
             #[cfg_attr(ast_dist_tier = \"cutdown\", ignore = \"fixture not distributed\")]\n    \
             fn {fn_name}() {{ run_named_case({name:?}); }}\n"
        ));
    }
    out.push_str("}\n");

    fs::write(&out_path, out).expect("write wcsconv_generated.rs");
}

/// Sanitize a fixture name into a Rust identifier: replace any
/// character that is not `[A-Za-z0-9_]` with `_`. Multiple replacements
/// in a row are kept as-is so the result remains 1:1 with the input
/// name (no collapsing).
fn sanitise_test_name(name: &str) -> String {
    let mut s = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            s.push(c);
        } else {
            s.push('_');
        }
    }
    s
}

fn generate_error_codes(vendor_dir: &Path) {
    let msg_path = vendor_dir.join("ast_err.msg");
    println!("cargo::rerun-if-changed={}", msg_path.display());

    let contents = fs::read_to_string(&msg_path)
        .unwrap_or_else(|e| panic!("Failed to read {}: {}", msg_path.display(), e));

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let out_path = out_dir.join("error_codes.rs");
    let mut out = fs::File::create(&out_path).unwrap();

    let mut facility_code: u64 = 0;
    let mut severity: u64 = 0;
    let mut message_number: u64 = 0;
    let mut prefix = String::new();

    // Collect all error codes first
    let mut variants: Vec<(String, u64, String)> = Vec::new(); // (name, value, description)
    let mut c_names: Vec<String> = Vec::new();

    for line in contents.lines() {
        let line = line.trim();

        if line.is_empty() || line.starts_with('!') {
            continue;
        }

        if let Some(rest) = line.strip_prefix(".FACILITY") {
            // Parse: AST,1521/PREFIX=AST__
            let rest = rest.trim();
            if let Some(comma_pos) = rest.find(',') {
                let after_comma = &rest[comma_pos + 1..];
                if let Some(slash_pos) = after_comma.find('/') {
                    facility_code = after_comma[..slash_pos].parse().unwrap();
                    if let Some(p) = after_comma[slash_pos..].strip_prefix("/PREFIX=") {
                        prefix = p.trim().to_string();
                    }
                }
            }
            continue;
        }

        if let Some(rest) = line.strip_prefix(".SEVERITY") {
            let sev_name = rest.trim();
            severity = match sev_name {
                "WARNING" => 0,
                "SUCCESS" => 1,
                "ERROR" => 2,
                "INFORMATIONAL" => 3,
                "SEVERE" => 4,
                _ => 0,
            };
            continue;
        }

        if let Some(rest) = line.strip_prefix(".BASE") {
            message_number = rest.trim().parse().unwrap();
            continue;
        }

        if line.starts_with(".TITLE") || line.starts_with(".END") {
            continue;
        }

        // Parse message definition: NAME <description>
        if let Some(angle_start) = line.find('<') {
            if let Some(angle_end) = line.find('>') {
                let name = line[..angle_start].trim();
                let description = &line[angle_start + 1..angle_end];

                // Starlink MESSGEN formula
                let errcode =
                    ((facility_code | 0x800) << 16) + ((message_number | 0x1000) << 3) + severity;

                // Convert name to PascalCase: "ATGER" -> "Atger", "3DFSET" -> "ThreeDfset"
                let variant_name = to_pascal_case(name);

                variants.push((variant_name, errcode, description.to_string()));
                c_names.push(format!("{prefix}{name}"));
                message_number += 1;
            }
        }
    }

    // Write the enum
    writeln!(out, "/// The conditions an [`AstError`] can report.").unwrap();
    writeln!(out, "///").unwrap();
    writeln!(
        out,
        "/// Each variant's documentation and [`Display`](fmt::Display) form is"
    )
    .unwrap();
    writeln!(
        out,
        "/// the condition's description, and its value ([`as_raw`](Self::as_raw))"
    )
    .unwrap();
    writeln!(
        out,
        "/// is the AST error code for it, built by the Starlink MESSGEN formula."
    )
    .unwrap();
    writeln!(out, "///").unwrap();
    writeln!(out, "/// # See also").unwrap();
    writeln!(out, "///").unwrap();
    writeln!(
        out,
        "/// - The `AST__` error constants of the C interface, which have the same"
    )
    .unwrap();
    writeln!(
        out,
        "///   values: `AST__OBJIN` is [`ErrorCode::Objin`], and so on."
    )
    .unwrap();
    writeln!(out, "#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]").unwrap();
    writeln!(out, "#[repr(u32)]").unwrap();
    writeln!(out, "#[non_exhaustive]").unwrap();
    writeln!(out, "pub enum ErrorCode {{").unwrap();
    for (name, value, desc) in &variants {
        writeln!(out, "    /// {desc}").unwrap();
        writeln!(out, "    {name} = {value},").unwrap();
    }
    writeln!(out, "}}").unwrap();
    writeln!(out).unwrap();

    // Write Display impl
    writeln!(out, "impl fmt::Display for ErrorCode {{").unwrap();
    writeln!(
        out,
        "    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {{"
    )
    .unwrap();
    writeln!(out, "        let desc = match self {{").unwrap();
    for (name, _, desc) in &variants {
        writeln!(out, "            ErrorCode::{name} => \"{desc}\",").unwrap();
    }
    writeln!(out, "        }};").unwrap();
    writeln!(out, "        write!(f, \"{{desc}}\")").unwrap();
    writeln!(out, "    }}").unwrap();
    writeln!(out, "}}").unwrap();
    writeln!(out).unwrap();

    // Write as_raw method
    writeln!(out, "impl ErrorCode {{").unwrap();
    writeln!(out, "    /// The numeric AST error code.").unwrap();
    writeln!(out, "    pub fn as_raw(self) -> u32 {{").unwrap();
    writeln!(out, "        self as u32").unwrap();
    writeln!(out, "    }}").unwrap();
    writeln!(out).unwrap();

    // Write from_raw method
    writeln!(
        out,
        "    /// The variant whose numeric code is `value`, if there is one."
    )
    .unwrap();
    writeln!(out, "    pub fn from_raw(value: u32) -> Option<Self> {{").unwrap();
    writeln!(out, "        match value {{").unwrap();
    for (name, value, _) in &variants {
        writeln!(out, "            {value} => Some(ErrorCode::{name}),").unwrap();
    }
    writeln!(out, "            _ => None,").unwrap();
    writeln!(out, "        }}").unwrap();
    writeln!(out, "    }}").unwrap();
    writeln!(out).unwrap();

    // Write c_name method: the message file's own names, with its prefix.
    writeln!(
        out,
        "    /// The name of the code's C constant, such as `\"AST__BADIN\"`."
    )
    .unwrap();
    writeln!(out, "    pub fn c_name(self) -> &'static str {{").unwrap();
    writeln!(out, "        match self {{").unwrap();
    for ((name, _, _), c_name) in variants.iter().zip(&c_names) {
        writeln!(out, "            ErrorCode::{name} => \"{c_name}\",").unwrap();
    }
    writeln!(out, "        }}").unwrap();
    writeln!(out, "    }}").unwrap();
    writeln!(out, "}}").unwrap();
}

/// Convert an AST error name to PascalCase.
///
/// Rules:
/// - All-uppercase names: capitalize first letter, lowercase rest ("ATGER" -> "Atger")
/// - Names starting with a digit: prefix with word ("3DFSET" -> "ThreeDfset")
fn to_pascal_case(name: &str) -> String {
    let name = if name.starts_with(|c: char| c.is_ascii_digit()) {
        let digit_word = match name.chars().next().unwrap() {
            '0' => "Zero",
            '1' => "One",
            '2' => "Two",
            '3' => "Three",
            '4' => "Four",
            '5' => "Five",
            '6' => "Six",
            '7' => "Seven",
            '8' => "Eight",
            '9' => "Nine",
            _ => unreachable!(),
        };
        format!("{}{}", digit_word, &name[1..])
    } else {
        name.to_string()
    };

    let mut result = String::new();
    let mut chars = name.chars();
    if let Some(first) = chars.next() {
        result.push(first.to_ascii_uppercase());
    }
    for c in chars {
        result.push(c.to_ascii_lowercase());
    }
    result
}

/// Copy each user-guide chapter in `src/guide/` to `$OUT_DIR/guide/`, with
/// every image link to `figures/<name>.svg` replaced by a `data:` URI holding
/// the SVG, so the rendered guide carries its figures without any file being
/// installed beside the docs. Each figure is its own image document, so the
/// ids inside one SVG cannot collide with another's.
fn generate_guide(manifest_dir: &Path) {
    let guide = manifest_dir.join("src/guide");
    println!("cargo::rerun-if-changed={}", guide.display());
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("guide");
    fs::create_dir_all(&out).unwrap();
    for entry in fs::read_dir(&guide).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        if !name.ends_with(".md") || name == "README.md" {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap();
        let mut rendered = String::with_capacity(text.len());
        let mut rest = text.as_str();
        while let Some(at) = rest.find("](figures/") {
            let (before, after) = rest.split_at(at + 2);
            let end = after.find(')').expect("unterminated figure link");
            let figure = &after[..end];
            let svg = guide.join(figure);
            println!("cargo::rerun-if-changed={}", svg.display());
            let bytes = fs::read(&svg).unwrap_or_else(|e| panic!("{}: {e}", svg.display()));
            rendered.push_str(before);
            rendered.push_str("data:image/svg+xml;base64,");
            rendered.push_str(&base64(&bytes));
            rest = &after[end..];
        }
        rendered.push_str(rest);
        fs::write(out.join(&name), rendered).unwrap();
    }
}

/// Standard base64 with padding.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}
