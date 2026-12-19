// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Every Mapping that gives `transform_into_nan` a body of its own writes its
//! kernel once.
//!
//! Its `transform_into` and `transform_into_nan` each call one function
//! generic over the bad-value rule, with `Checked` and with `Propagate`, so
//! the arithmetic of the two paths is the same text and cannot drift apart.
//! This is a check of the source; that the two paths give the same bits over
//! the whole corpus is `ast-bench`'s test
//! `every_corpus_transform_agrees_on_the_two_paths`.

use std::path::{Path, PathBuf};

/// The trait's own default, which runs `transform_into` and is not an
/// override.
const TRAIT_FILE: &str = "mod.rs";

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The body, braces included, of every `fn <name>(` in `src`.
fn bodies(src: &str, name: &str) -> Vec<String> {
    let sig = format!("fn {name}(");
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = src[from..].find(&sig) {
        let start = from + at;
        let open = start + src[start..].find('{').unwrap();
        let mut depth = 0;
        let mut end = open;
        for (i, c) in src[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = open + i + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        out.push(src[open..end].to_string());
        from = end;
    }
    out
}

/// The names of the functions `body` calls as `name::<rule>(`.
fn calls_under(body: &str, rule: &str) -> Vec<String> {
    let turbofish = format!("::<{rule}>(");
    body.match_indices(&turbofish)
        .map(|(at, _)| {
            let before = &body[..at];
            let start = before
                .rfind(|c: char| !(c.is_alphanumeric() || c == '_'))
                .map_or(0, |i| i + 1);
            before[start..].to_string()
        })
        .collect()
}

#[test]
fn each_nan_override_shares_its_kernel_with_transform_into() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/mappings");
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    files.sort();
    let mut overrides = 0;
    let mut problems = Vec::new();
    for file in files {
        if file.parent() == Some(root.as_path()) && file.ends_with(TRAIT_FILE) {
            continue;
        }
        let src = std::fs::read_to_string(&file).unwrap();
        let plain = bodies(&src, "transform_into");
        let name = file.strip_prefix(&root).unwrap().display();
        for nan in bodies(&src, "transform_into_nan") {
            overrides += 1;
            let kernels = calls_under(&nan, "Propagate");
            if kernels.len() != 1 || nan.contains("for ") {
                problems.push(format!(
                    "{name}: transform_into_nan must be one call of a kernel under Propagate, \
                     with no loop of its own:\n{nan}"
                ));
                continue;
            }
            let kernel = &kernels[0];
            if !plain
                .iter()
                .any(|p| calls_under(p, "Checked").contains(kernel))
            {
                problems.push(format!(
                    "{name}: transform_into does not call {kernel} under Checked"
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n\n"));
    assert!(overrides >= 15, "only {overrides} overrides found");
}
