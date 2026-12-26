// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Every Mapping that gives `transform_into_nan` a body of its own writes its
//! kernel once.
//!
//! Its `transform_into` and `transform_into_nan` are each one call of the same
//! function, generic over the bad-value rule, with `Checked` and with
//! `Propagate`, so the arithmetic of the two paths is the same text and cannot
//! drift apart. That function checks its arguments with
//! `validate_transform_into`, so both entries refuse the same calls. A class
//! that does what an object it holds does, as a Plot3D does what its FrameSet
//! does, passes each entry on to the same entry of that object instead, and
//! the Region classes call the one kernel they share, `region_transform`.
//!
//! This is a check of the source. It cannot see a test of the input that a
//! kernel makes only under `Checked` but that decides more than whether the
//! arithmetic is poisoned; the tests that the two paths give the same bits do:
//! `a_point_with_one_coordinate_bad_gives_the_same_bits_on_both_entries` in
//! `test_nan_protocol`, and over the whole corpus `ast-bench`'s
//! `every_corpus_transform_agrees_on_the_two_paths`.
//!
//! A class without a body of its own would inherit the trait's, which converts
//! every value it writes. That is for Mappings defined outside the crate: no
//! class here does, and [`CONVERTS`] names the only places that convert.

use std::ops::Range;
use std::path::{Path, PathBuf};

/// The trait's own default, which runs `transform_into` and is not an
/// override.
const TRAIT_FILE: &str = "mappings/mod.rs";

/// The functions that turn a whole output's `BAD_VALUE`s into NaN, or its NaNs
/// into `BAD_VALUE`, or a whole input's.
const CONVERSIONS: [&str; 4] = [
    "bad_to_nan(",
    "nan_to_bad(",
    "substitute_bad_to_nan(",
    "substitute_nan_to_bad_in_place(",
];

/// Every file that calls one of [`CONVERSIONS`], with how many calls it makes
/// and what they are for. None is on the NaN path of a Mapping of this crate.
const CONVERTS: &[(&str, usize, &str)] = &[
    (
        "mappings/intramap.rs",
        2,
        "the provided `IntraTransform::transform_nan`, for a function that knows only \
         `BAD_VALUE`, and `transform_into`, for a function that gives NaN",
    ),
    (
        TRAIT_FILE,
        3,
        "the trait's `transform_into_nan`, for a Mapping defined outside the crate, and \
         `transform_nan_protocol`, whose points have `BAD_VALUE` on both sides",
    ),
    (
        "mappings/polymap.rs",
        2,
        "the iterative inverse of `transform_into`, as `astTransform` replaces NaN in C",
    ),
];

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

/// The kernel that classes of several files share, as a class calls it, the
/// file that holds it, and its signature.
const SHARED_KERNEL: (&str, &str, &str) = (
    "super::data::region_transform::<Propagate>(self,pts,forward,out)",
    "regions/data.rs",
    "fn region_transform<R: BadRule>(",
);

/// The byte range, braces included, of the block that opens at the first `{`
/// at or after `from`.
fn block(src: &str, from: usize) -> Range<usize> {
    let open = from + src[from..].find('{').unwrap();
    let mut depth = 0;
    for (i, c) in src[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return open..open + i + 1;
                }
            }
            _ => {}
        }
    }
    panic!("unbalanced braces after byte {from}");
}

/// The body, braces included, of every function in `src` whose signature
/// starts with `sig`.
fn bodies<'a>(src: &'a str, sig: &str) -> Vec<&'a str> {
    src.match_indices(sig)
        .map(|(at, _)| &src[block(src, at)])
        .collect()
}

/// `code` with its `//` comments and all its whitespace removed.
fn squeezed(code: &str) -> String {
    code.lines()
        .map(|l| l.find("//").map_or(l, |i| &l[..i]))
        .flat_map(str::chars)
        .filter(|c| !c.is_whitespace())
        .collect()
}

/// Every `impl Mapping for <Type>` block of `src`, generic ones included: the
/// type's name, without its parameters, and the block.
fn mapping_impls(src: &str) -> Vec<(String, &str)> {
    let head = "Mapping for ";
    src.match_indices(head)
        .filter(|(at, _)| {
            let line = &src[src[..*at].rfind('\n').map_or(0, |i| i + 1)..*at];
            line == "impl " || (line.starts_with("impl<") && line.ends_with("> "))
        })
        .map(|(at, _)| {
            let name = src[at + head.len()..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            (name, &src[block(src, at)])
        })
        .collect()
}

/// The kernel that `body` calls, if `body`, squeezed, is one call
/// `self.<kernel>::<Propagate>(<names>)` and nothing else.
fn kernel_call(body: &str) -> Option<String> {
    let call = body.strip_prefix("{self.")?.strip_suffix(")}")?;
    let (kernel, args) = call.split_once("::<Propagate>(")?;
    let name = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    };
    (name(kernel) && args.split(',').all(name)).then(|| kernel.to_string())
}

#[test]
fn each_nan_override_shares_its_kernel_with_transform_into() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    files.sort();
    let mut overrides = 0;
    let mut problems = Vec::new();
    let sources: Vec<(PathBuf, String)> = files
        .into_iter()
        .map(|f| (f.clone(), std::fs::read_to_string(&f).unwrap()))
        .collect();
    for (file, src) in &sources {
        if *file == root.join(TRAIT_FILE) {
            continue;
        }
        let name = file.strip_prefix(&root).unwrap().display();
        let mut in_impls = 0;
        for (ty, imp) in mapping_impls(src) {
            for nan in bodies(imp, "fn transform_into_nan(") {
                in_impls += 1;
                let nan = squeezed(nan);
                if let Some(call) = nan.strip_prefix("{Mapping::transform_into_nan(self.") {
                    let plain = format!("{{Mapping::transform_into(self.{call}");
                    if !bodies(imp, "fn transform_into(")
                        .iter()
                        .any(|b| squeezed(b) == plain)
                    {
                        problems.push(format!("{name}: {ty}'s transform_into is not {plain}"));
                    }
                    continue;
                }
                let shared = nan == format!("{{{}}}", SHARED_KERNEL.0);
                let kernel = kernel_call(&nan);
                if !shared && kernel.is_none() {
                    problems.push(format!(
                        "{name}: {ty}'s transform_into_nan must be one call \
                         `self.<kernel>::<Propagate>(<arguments>)` and nothing else: {nan}"
                    ));
                    continue;
                }
                let checked = nan.replace("::<Propagate>(", "::<Checked>(");
                if !bodies(imp, "fn transform_into(")
                    .iter()
                    .any(|b| squeezed(b) == checked)
                {
                    problems.push(format!("{name}: {ty}'s transform_into is not {checked}"));
                }
                let Some(kernel) = kernel else {
                    continue;
                };
                let sig = format!("fn {kernel}<R: BadRule>(");
                let own = format!("impl {ty} {{");
                // The type's own methods may be in another file than its trait
                // methods, as a Plot's are.
                let kernels: Vec<&str> = sources
                    .iter()
                    .flat_map(|(_, src)| src.match_indices(&own).map(move |(at, _)| (src, at)))
                    .flat_map(|(src, at)| bodies(&src[block(src, at)], &sig))
                    .collect();
                match kernels.as_slice() {
                    [k] if squeezed(k).contains("validate_transform_into(") => {}
                    [_] => problems.push(format!(
                        "{name}: {ty}::{kernel} does not check its arguments with \
                         validate_transform_into"
                    )),
                    _ => problems.push(format!("no single `{sig}` in the `impl {ty}` blocks")),
                }
            }
        }
        let all = bodies(src, "fn transform_into_nan(").len();
        if all != in_impls {
            problems.push(format!(
                "{name}: {} transform_into_nan bodies lie outside an `impl Mapping for` block",
                all - in_impls
            ));
        }
        overrides += all;
    }
    let (_, file, sig) = SHARED_KERNEL;
    let src = std::fs::read_to_string(root.join(file)).unwrap();
    assert!(
        matches!(bodies(&src, sig)[..], [k] if squeezed(k).contains("validate_transform_into(")),
        "{file}: `{sig}` must check its arguments with validate_transform_into"
    );
    assert!(problems.is_empty(), "{}", problems.join("\n\n"));
    assert!(overrides >= 42, "only {overrides} overrides found");
}

#[test]
fn no_class_inherits_the_converting_default() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    let mut inherits = Vec::new();
    for file in files {
        let src = std::fs::read_to_string(&file).unwrap();
        for (ty, imp) in mapping_impls(&src) {
            if bodies(imp, "fn transform_into_nan(").is_empty() {
                inherits.push(ty);
            }
        }
    }
    assert!(inherits.is_empty(), "{inherits:?}");
}

#[test]
fn only_the_listed_places_convert_between_the_two_bad_values() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    files.sort();
    let mut found = Vec::new();
    for file in files {
        let src = std::fs::read_to_string(&file).unwrap();
        let calls: usize = src
            .lines()
            .map(|l| l.find("//").map_or(l, |i| &l[..i]))
            .flat_map(|l| CONVERSIONS.iter().map(move |c| (l, c)))
            .map(|(l, c)| {
                l.match_indices(c)
                    .filter(|(at, _)| {
                        let before = &l[..*at];
                        !before.ends_with("fn ")
                            && !before.ends_with(|b: char| b.is_alphanumeric() || b == '_')
                    })
                    .count()
            })
            .sum();
        if calls > 0 {
            let name = file.strip_prefix(&root).unwrap().display().to_string();
            found.push((name, calls));
        }
    }
    let listed: Vec<(String, usize)> = CONVERTS
        .iter()
        .map(|&(file, calls, _)| (file.to_string(), calls))
        .collect();
    assert_eq!(found, listed);
}
