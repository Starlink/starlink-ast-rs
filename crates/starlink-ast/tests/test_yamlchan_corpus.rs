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
//! A rejected row whose `.error` file names `AST__LYAML`, a failure inside
//! the YAML parser, is listed in `YAML_PARSER_MESSAGE_RELAXED` and compared
//! by its code alone: C's message there is its prefix naming libyaml, and
//! the port's names the parser it uses.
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

use super::common::{c_name, error_text, line_tokens_astequal, native_dump};

/// The rows the port cannot read yet, each with what it waits for.
///
/// Each row's read must still fail, with the error a transform the port
/// has no reader for gives.
const NOT_YET_PORTED: &[(&str, &str)] = &[
    (
        "fitswcs_imaging",
        "the fitswcs_imaging transform reader, which needs the Object's associated KeyMap",
    ),
    (
        "divide",
        "the divide transform reader, which needs the Object's associated KeyMap",
    ),
    (
        "corrupt-divide-no-forward",
        "the divide transform reader, which needs the Object's associated KeyMap",
    ),
    (
        "corrupt-divide-no-outputs",
        "the divide transform reader, which needs the Object's associated KeyMap",
    ),
    (
        "corrupt-fitswcs-projection-version",
        "the fitswcs_imaging transform reader, which needs the Object's associated KeyMap",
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

/// The rejected rows whose message is the YAML parser's own, compared by
/// code alone.
///
/// Each `.error` file names `AST__LYAML` with the message C gives before the
/// parser's text, `astRead(YamlChan): libyaml parse error:`; the port reads
/// with another parser, whose message names it. Every row whose `.error`
/// file names `AST__LYAML`, other than one in `YAML_EXCLUDED`, is listed.
const YAML_PARSER_MESSAGE_RELAXED: &[&str] = &["malformed-flow", "bad-indent"];

/// The C name of the code of a failure inside the YAML parser.
const PARSER_ERROR: &str = "AST__LYAML";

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
            Err(err) if relaxed(&row.name) => format!("{}\n", c_name(err.code())),
            Err(err) => error_text(&err),
        };
        let want = if relaxed(&row.name) {
            want.lines()
                .next()
                .map_or(String::new(), |l| format!("{l}\n"))
        } else {
            want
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

fn relaxed(name: &str) -> bool {
    YAML_PARSER_MESSAGE_RELAXED.contains(&name)
}

/// Compare every row of one kind that is neither listed nor excluded,
/// giving the number compared.
fn compare_rows(object: bool) -> usize {
    let mut failures = Vec::new();
    let mut compared = 0;
    for row in rows() {
        if row.object != object || listed(&row.name) || excluded(&row.name) {
            continue;
        }
        compared += 1;
        if let Err(why) = compare(&row) {
            failures.push(format!("{}: {why}", row.name));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    compared
}

#[test]
fn rows_read_as_their_expectations() {
    compare_rows(true);
}

/// Each rejected row fails with the code and message of its `.error` file,
/// a row of `YAML_PARSER_MESSAGE_RELAXED` with its code alone.
#[test]
fn rejected_rows_fail_as_c_does() {
    compare_rows(false);
}

/// The rows the two comparing tests compare, together with the listed and
/// excluded rows, are every row of the corpus, each once.
#[test]
fn every_row_is_compared_listed_or_excluded_once() {
    let rows = rows();
    let compared = compare_rows(true) + compare_rows(false);
    assert_eq!(
        compared + NOT_YET_PORTED.len() + YAML_EXCLUDED.len(),
        rows.len(),
        "every row is compared, listed or excluded, exactly once"
    );
    for name in YAML_PARSER_MESSAGE_RELAXED {
        let row = rows
            .iter()
            .find(|r| r.name == *name)
            .unwrap_or_else(|| panic!("{name} is not a row"));
        assert!(!row.object, "{name} is not a rejected row");
        assert!(
            !listed(name) && !excluded(name),
            "{name} is relaxed and also listed or excluded"
        );
    }
}

/// Every relaxed row's `.error` file names `AST__LYAML`, and no other
/// rejected row's does but one in `YAML_EXCLUDED`.
#[test]
fn relaxed_rows_are_parser_errors() {
    let mut wrong = Vec::new();
    for row in rows().iter().filter(|r| !r.object) {
        let want = fs::read_to_string(row.expectation()).expect("the expectation");
        let parser = want.lines().next() == Some(PARSER_ERROR);
        if relaxed(&row.name) && !parser {
            wrong.push(format!(
                "{} is relaxed but its .error is not {PARSER_ERROR}",
                row.name
            ));
        } else if !relaxed(&row.name) && parser && !excluded(&row.name) {
            wrong.push(format!(
                "{}: its .error is {PARSER_ERROR} but it is not relaxed",
                row.name
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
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
        // The reason names the class whose reader the read stopped at:
        // the quoted ASDF class without its schema and version, such as
        // `compose` for 'asdf/transform/compose-1.2.0', or `inverse`.
        let class = err
            .message()
            .split_once("ASDF '")
            .and_then(|(_, rest)| rest.split('\'').next())
            .and_then(|c| c.rsplit('/').next())
            .and_then(|c| c.split('-').next())
            .unwrap_or("");
        assert!(
            !class.is_empty(),
            "{}: no class found in {:?}",
            row.name,
            err.message()
        );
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
