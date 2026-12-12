// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The YAML corpus: each ASDF document read through a YamlChan and compared
//! with its expectation file.
//!
//! C ancestor: `ast_tester/check_yaml_corpus.c`, which checks the same rows
//! against the C library.
//! The corpus is `tests/fixtures/yaml/`, indexed by its `corpus.txt`, whose
//! layout the directory's `README.md` describes.
//! Each document is given to the YamlChan as the C checker gives it: one
//! line at a time, split at each newline, with any carriage return before
//! the newline kept.
//! An object row must read to an Object whose Native dump is its `.native`
//! file, leaving YamlEncoding set to ASDF; a rejected row must fail with the
//! code and message of its `.error` file.
//! The corpus's `README.md` compares the numbers of a dump by AST's
//! `astEQUAL` tolerance on every platform, as the C checker does.
//! On macOS aarch64, where the dumps were captured, this test is stricter
//! and compares them byte for byte; elsewhere it uses the checker's rule.
//!
//! A row the port cannot read yet is listed in `NOT_YET_PORTED`, and one
//! whose result differs from C's for a reason the port keeps is listed in
//! `YAML_EXCLUDED` with the error code the port gives; companion tests fail
//! once a listed row starts to pass or an excluded one changes.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use starlink_ast::channel::Source;
use starlink_ast::error::{AstError, AstResult, ErrorCode};
use starlink_ast::{AnyObject, Channel, YamlChan, YamlEncoding};

use super::common::{error_text, line_tokens_astequal, native_dump};

/// The rows the port cannot read yet, each with what it waits for.
///
/// Each row's read must still fail, with the error a transform the port
/// has no reader for gives, or, for the two rows that wait for the
/// comparison of parser messages, with a YAML parser error.
const NOT_YET_PORTED: &[(&str, &str)] = &[
    (
        "fitswcs_imaging",
        "the fitswcs_imaging transform reader and the sky projection readers (gnomonic)",
    ),
    (
        "imaging_wcs",
        "the compose, concatenate, shift, affine, rotate3d, remap_axes, ortho_polynomial and sky projection (gnomonic) readers",
    ),
    (
        "quantity",
        "the compose, affine and rotate2d transform readers",
    ),
    (
        "rotate_seq3d_cartesian",
        "the rotate_sequence_3d transform reader",
    ),
    (
        "transforms_1d",
        "the compose, constant, linear1d and multiplyscale transform readers",
    ),
    (
        "transforms_2d",
        "the compose, fix_inputs, planar2d and rotate2d transform readers",
    ),
    (
        "zenithal-perspective-fixture",
        "the sky projection readers (zenithal_perspective)",
    ),
    ("scale", "the scale transform reader"),
    ("multiplyscale", "the multiplyscale transform reader"),
    ("remap-axes", "the remap_axes transform reader"),
    ("shift", "the shift transform reader"),
    ("compose", "the compose transform reader"),
    ("concatenate", "the concatenate transform reader"),
    ("constant", "the constant transform reader"),
    ("divide", "the divide transform reader"),
    ("fix-inputs", "the fix_inputs transform reader"),
    ("affine", "the affine transform reader"),
    ("rotate2d", "the rotate2d transform reader"),
    (
        "rotate-sequence-3d-spherical",
        "the rotate_sequence_3d transform reader",
    ),
    (
        "rotate-sequence-3d-cartesian",
        "the rotate_sequence_3d transform reader",
    ),
    ("rotate3d", "the rotate3d transform reader"),
    ("rotate3d-zxz", "the rotate3d transform reader"),
    ("linear1d", "the linear1d transform reader"),
    (
        "ortho-polynomial-1d",
        "the ortho_polynomial transform reader",
    ),
    (
        "ortho-polynomial-2d",
        "the ortho_polynomial transform reader",
    ),
    ("planar2d", "the planar2d transform reader"),
    ("polynomial-1d", "the polynomial transform reader"),
    ("polynomial-separable", "the polynomial transform reader"),
    ("polynomial-cross", "the polynomial transform reader"),
    ("polynomial-constant", "the polynomial transform reader"),
    (
        "spherical-cartesian",
        "the spherical_cartesian transform reader",
    ),
    (
        "proj-conic-equal-area",
        "the sky projection readers (conic_equal_area)",
    ),
    (
        "proj-conic-equidistant",
        "the sky projection readers (conic_equidistant)",
    ),
    (
        "proj-conic-orthomorphic",
        "the sky projection readers (conic_orthomorphic)",
    ),
    (
        "proj-conic-perspective",
        "the sky projection readers (conic_perspective)",
    ),
    (
        "proj-cylindrical-equal-area",
        "the sky projection readers (cylindrical_equal_area)",
    ),
    (
        "proj-cylindrical-perspective",
        "the sky projection readers (cylindrical_perspective)",
    ),
    ("proj-mercator", "the sky projection readers (mercator)"),
    (
        "proj-plate-carree",
        "the sky projection readers (plate_carree)",
    ),
    (
        "proj-bonne-equal-area",
        "the sky projection readers (bonne_equal_area)",
    ),
    ("proj-polyconic", "the sky projection readers (polyconic)"),
    (
        "proj-hammer-aitoff",
        "the sky projection readers (hammer_aitoff)",
    ),
    ("proj-molleweide", "the sky projection readers (molleweide)"),
    ("proj-parabolic", "the sky projection readers (parabolic)"),
    (
        "proj-sanson-flamsteed",
        "the sky projection readers (sanson_flamsteed)",
    ),
    (
        "proj-cobe-quad-spherical-cube",
        "the sky projection readers (cobe_quad_spherical_cube)",
    ),
    (
        "proj-quad-spherical-cube",
        "the sky projection readers (quad_spherical_cube)",
    ),
    (
        "proj-tangential-spherical-cube",
        "the sky projection readers (tangential_spherical_cube)",
    ),
    ("proj-airy", "the sky projection readers (airy)"),
    ("proj-gnomonic", "the sky projection readers (gnomonic)"),
    (
        "proj-slant-orthographic",
        "the sky projection readers (slant_orthographic)",
    ),
    (
        "proj-slant-zenithal-perspective",
        "the sky projection readers (slant_zenithal_perspective)",
    ),
    (
        "proj-stereographic",
        "the sky projection readers (stereographic)",
    ),
    (
        "proj-zenithal-equal-area",
        "the sky projection readers (zenithal_equal_area)",
    ),
    (
        "proj-zenithal-equidistant",
        "the sky projection readers (zenithal_equidistant)",
    ),
    (
        "proj-zenithal-perspective",
        "the sky projection readers (zenithal_perspective)",
    ),
    ("value-ndarray", "the affine transform reader"),
    ("value-sequence", "the affine transform reader"),
    ("value-quantity-scalar", "the shift transform reader"),
    ("value-quantity-vector", "the polynomial transform reader"),
    ("alias", "the compose and shift transform readers"),
    (
        "inverse-permmap",
        "the remap_axes transform reader and the reading of an explicit inverse",
    ),
    (
        "inverse-polymap",
        "the polynomial transform reader and the reading of an explicit inverse",
    ),
    (
        "inverse-tranmap",
        "the shift and scale transform readers and the reading of an explicit inverse",
    ),
    ("name-id", "the shift transform reader"),
    ("name-ident", "the shift transform reader"),
    ("binary-trailer", "the shift transform reader"),
    ("crlf", "the shift transform reader"),
    ("bom", "the shift transform reader"),
    ("multi-step", "the shift and scale transform readers"),
    ("missing-property", "the shift transform reader"),
    ("wrong-type", "the shift transform reader"),
    ("ndarray-wrong-shape", "the affine transform reader"),
    (
        "inverse-mismatch",
        "the shift transform reader and the reading of an explicit inverse",
    ),
    ("value-ndarray-nodata", "the polynomial transform reader"),
    ("spectral-frame", "the shift transform reader"),
    ("corrupt-rotate3d-no-phi", "the rotate3d transform reader"),
    (
        "malformed-flow",
        "the comparison of YAML parser messages: the C message names libyaml",
    ),
    (
        "bad-indent",
        "the comparison of YAML parser messages: the C message names libyaml",
    ),
];

/// The rows whose result the port does not compare with C's, each with the
/// reason and the error code the port's read gives.
const YAML_EXCLUDED: &[(&str, &str, ErrorCode)] = &[(
    "undefined-alias",
    "the YAML parser the port uses refuses an alias to an undefined anchor \
     itself (AST__LYAML), before the reader can report it as libyaml lets C \
     do (AST__BASDF)",
    ErrorCode::Lyaml,
)];

/// The rows waiting for the comparison of parser messages.
const PARSER_MESSAGE_ROWS: &[&str] = &["malformed-flow", "bad-indent"];

/// The start of the message of the error a transform the port has no
/// reader for gives.
const NOT_YET_PORTED_MESSAGE: &str = "astRead(YamlChan): This port cannot yet read";

/// A row of `corpus.txt`.
struct Row {
    name: String,
    object: bool,
    preserve_name: bool,
}

fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/yaml")
}

/// The rows of the corpus, in order.
fn rows() -> Vec<Row> {
    let text = fs::read_to_string(corpus_dir().join("corpus.txt")).expect("corpus.txt");
    let mut rows = Vec::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut fields = line.split_whitespace();
        let name = fields.next().expect("a name").to_string();
        let mut object = None;
        let mut preserve_name = false;
        for field in fields {
            match field.split_once('=') {
                Some(("kind", "object")) => object = Some(true),
                Some(("kind", "rejected")) => object = Some(false),
                Some(("preservename", v)) => preserve_name = v == "1",
                _ => panic!("{name}: unknown field {field}"),
            }
        }
        rows.push(Row {
            object: object.unwrap_or_else(|| panic!("{name}: no kind")),
            name,
            preserve_name,
        });
    }
    rows
}

impl Row {
    fn document(&self) -> PathBuf {
        if self.object {
            corpus_dir().join(format!("{}.asdf", self.name))
        } else {
            corpus_dir().join(format!("rejected/{}.asdf", self.name))
        }
    }

    fn expectation(&self) -> PathBuf {
        if self.object {
            corpus_dir().join(format!("{}.native", self.name))
        } else {
            corpus_dir().join(format!("rejected/{}.error", self.name))
        }
    }
}

/// The lines of a text as the C checker gives them: split at each newline,
/// any carriage return kept, the newline that ends the text starting no
/// further line.
struct LineSource {
    lines: std::vec::IntoIter<String>,
}

impl LineSource {
    fn new(bytes: &[u8]) -> Self {
        let text = String::from_utf8_lossy(bytes);
        let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
        if text.ends_with('\n') {
            lines.pop();
        }
        LineSource {
            lines: lines.into_iter(),
        }
    }
}

impl Source for LineSource {
    fn read_line(&mut self) -> Option<String> {
        self.lines.next()
    }
}

/// What reading the row's document gives, and the YamlChan after the read.
fn read_row(row: &Row) -> (AstResult<Option<AnyObject>>, YamlChan) {
    let bytes = fs::read(row.document()).expect("the document");
    let mut chan = YamlChan::new();
    chan.set_preserve_name(row.preserve_name);
    chan.set_source(Box::new(LineSource::new(&bytes)));
    let result = chan.read();
    (result, chan)
}

/// Whether the dump `got` is the expected dump `want`.
fn dumps_match(got: &str, want: &str) -> bool {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return got == want;
    }
    let got: Vec<&str> = got.split('\n').collect();
    let want: Vec<&str> = want.split('\n').collect();
    got.len() == want.len()
        && got
            .iter()
            .zip(&want)
            .all(|(g, w)| g == w || line_tokens_astequal(g, w))
}

/// Compare the read of `row` with its expectation, giving what differs.
fn compare(row: &Row) -> Result<(), String> {
    let want = fs::read_to_string(row.expectation()).expect("the expectation");
    let (result, chan) = read_row(row);
    if row.object {
        let obj = match result {
            Ok(Some(obj)) => obj,
            Ok(None) => return Err("no object".to_string()),
            Err(err) => return Err(format!("error: {}", error_text(&err))),
        };
        let got = native_dump(&obj).map_err(|e| format!("dump: {}", error_text(&e)))?;
        if !dumps_match(&got, &want) {
            return Err(format!("--- got\n{got}\n--- expected\n{want}"));
        }
        if !chan.test_yaml_encoding() || chan.yaml_encoding() != YamlEncoding::Asdf {
            return Err("YamlEncoding is not set to ASDF".to_string());
        }
        Ok(())
    } else {
        let got = match result {
            Ok(Some(_)) => "an object\n".to_string(),
            Ok(None) => "NULL\n".to_string(),
            Err(err) => error_text(&err),
        };
        if got == want {
            Ok(())
        } else {
            Err(format!("--- got\n{got}--- expected\n{want}"))
        }
    }
}

fn listed(name: &str) -> bool {
    NOT_YET_PORTED.iter().any(|(n, _)| *n == name)
}

fn excluded(name: &str) -> bool {
    YAML_EXCLUDED.iter().any(|(n, _, _)| *n == name)
}

#[test]
fn rows_read_as_their_expectations() {
    let mut failures = Vec::new();
    let mut compared = 0;
    for row in rows() {
        if listed(&row.name) || excluded(&row.name) {
            continue;
        }
        compared += 1;
        if let Err(why) = compare(&row) {
            failures.push(format!("{}: {why}", row.name));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    assert_eq!(
        compared + NOT_YET_PORTED.len() + YAML_EXCLUDED.len(),
        rows().len(),
        "every row is compared, listed or excluded, exactly once"
    );
}

#[test]
fn listed_rows_still_fail() {
    let mut passing = Vec::new();
    for row in rows() {
        if !listed(&row.name) {
            continue;
        }
        if compare(&row).is_ok() {
            passing.push(row.name.clone());
            continue;
        }
        let (result, _) = read_row(&row);
        let err: AstError = match result {
            Err(err) => err,
            Ok(_) => panic!("{}: read an object", row.name),
        };
        if PARSER_MESSAGE_ROWS.contains(&row.name.as_str()) {
            assert_eq!(err.code(), ErrorCode::Lyaml, "{}", row.name);
        } else {
            assert_eq!(
                err.code(),
                ErrorCode::Inter,
                "{}: {}",
                row.name,
                err.message()
            );
            assert!(
                err.message().starts_with(NOT_YET_PORTED_MESSAGE),
                "{}: {}",
                row.name,
                err.message()
            );
            // The reason names the class whose reader the read stopped at.
            let class = err
                .message()
                .rsplit('/')
                .next()
                .and_then(|c| c.split('-').next())
                .unwrap_or("")
                .trim_start_matches("'");
            let reason = NOT_YET_PORTED
                .iter()
                .find(|(n, _)| *n == row.name)
                .map_or("", |(_, r)| *r);
            assert!(
                reason.contains(class),
                "{}: the reason {reason:?} does not name {class:?}",
                row.name
            );
        }
    }
    assert!(
        passing.is_empty(),
        "rows in NOT_YET_PORTED now pass; remove them: {passing:?}"
    );
}

/// Each excluded row still fails its comparison, with the code the port is
/// recorded as giving.
#[test]
fn excluded_rows_still_differ() {
    let rows = rows();
    for (name, _, code) in YAML_EXCLUDED {
        let row = rows
            .iter()
            .find(|r| r.name == *name)
            .unwrap_or_else(|| panic!("{name} is not a row"));
        assert!(compare(row).is_err(), "{name} now compares; remove it");
        let (result, _) = read_row(row);
        assert_eq!(result.unwrap_err().code(), *code, "{name}");
    }
}

#[test]
fn every_row_has_its_files() {
    let rows = rows();
    let mut names = BTreeSet::new();
    let mut expected = BTreeSet::new();
    for row in &rows {
        assert!(
            names.insert(row.name.clone()),
            "{} is listed twice",
            row.name
        );
        for path in [row.document(), row.expectation()] {
            assert!(path.is_file(), "{} is missing", path.display());
            expected.insert(path);
        }
    }
    for dir in [corpus_dir(), corpus_dir().join("rejected")] {
        for entry in fs::read_dir(&dir).expect("the corpus directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                continue;
            }
            let file = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if dir == corpus_dir() && (file == "corpus.txt" || file == "README.md") {
                continue;
            }
            assert!(
                expected.contains(&path),
                "{} belongs to no row",
                path.display()
            );
        }
    }
    let mut listed_names = BTreeSet::new();
    let all = NOT_YET_PORTED
        .iter()
        .map(|(n, _)| *n)
        .chain(YAML_EXCLUDED.iter().map(|(n, _, _)| *n));
    for name in all {
        assert!(names.contains(name), "{name} is listed but not a row");
        assert!(
            listed_names.insert(name),
            "{name} is listed twice, or in both lists"
        );
    }
}
