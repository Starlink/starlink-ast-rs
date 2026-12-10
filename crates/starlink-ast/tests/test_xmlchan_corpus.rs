// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The XML corpus: each document read through an XmlChan and compared with
//! its expectation files.
//!
//! The corpus is `tests/fixtures/xml/`, indexed by its `corpus.txt`, whose
//! layout the directory's `README.md` describes.
//! The tests check:
//! - that every row has its files and every file its row;
//! - that each `.xml` file of an object row, read through a default XmlChan,
//!   gives an Object whose Native dump is the row's `.native` file, compared
//!   by `assert_corpus_text`;
//! - that each rejected document fails as its `.error` file says, the code
//!   and the message compared exactly, except for the rows of
//!   [`XML_MESSAGE_EXCLUDED`], whose code alone is compared;
//! - that each wrapped document gives its `n` Objects in turn, each dumped
//!   as its `.<k>.native` file, and then no Object.
//!
//! C ancestor: `ast_tester/check_xml_corpus.c`, which checks the C library
//! against the same files.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use starlink_ast::error::AstResult;
use starlink_ast::{AnyObject, Channel, XmlChan, XmlFormat};

use super::common::{assert_corpus_text, error_text, native_dump};

/// Rejected documents whose message is quick-xml's, not C's: XML that is
/// not well formed, where C's own parser words the error.
/// Compared by code alone.
pub const XML_MESSAGE_EXCLUDED: &[(&str, &str)] = &[
    (
        "unclosed-tag",
        "C: astRead(XmlChan): End of XML input text reached whilst reading the \
         content of element <Frame xmlns=\"http://www.starlink.ac.uk/ast/xml/\">.",
    ),
    (
        "unterminated-quote",
        "C: astRead(XmlChan): Illegal XML tag  \"<_attribute name=\"Naxes value=\"1\"/>...\" \
         encountered within element <Frame xmlns=\"http://www.starlink.ac.uk/ast/xml/\">.",
    ),
];

/// A setting an Object is written in: the name its `.xml` file carries,
/// and what it sets on the XmlChan.
type Setting = (&'static str, fn(&mut XmlChan));

/// The settings each Object is written in.
const SETTINGS: [Setting; 8] = [
    ("plain", |_| {}),
    ("indent", |c| {
        c.config_mut().set_indent(1);
        c.config_mut().set_comment(true);
    }),
    ("quoted", |c| {
        c.set_xml_format(XmlFormat::Quoted);
        c.config_mut().set_indent(1);
        c.config_mut().set_comment(true);
    }),
    ("full0", |c| {
        c.config_mut().set_indent(1);
        c.config_mut().set_comment(true);
        c.config_mut().set_full(0);
    }),
    ("full1", |c| {
        c.config_mut().set_indent(1);
        c.config_mut().set_comment(true);
        c.config_mut().set_full(1);
    }),
    ("len60", |c| c.set_xml_length(60)),
    ("len60-indent", |c| {
        c.config_mut().set_indent(1);
        c.set_xml_length(60);
    }),
    ("prefix", |c| {
        c.set_xml_prefix("ast");
        c.config_mut().set_indent(1);
    }),
];

/// What a row of `corpus.txt` is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Object,
    Rejected,
    Wrapped,
}

/// One row of `corpus.txt`.
#[derive(Debug)]
struct Row {
    name: String,
    kind: Kind,
    skip: bool,
    format: Option<XmlFormat>,
    n: usize,
}

/// The corpus directory.
fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/xml")
}

/// The text of a file, or a panic naming it.
fn read_file(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The rows of `corpus.txt`.
fn rows() -> Vec<Row> {
    read_file(&corpus_dir().join("corpus.txt"))
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split('#').next().unwrap().split_whitespace().collect();
            let (name, settings) = fields.split_first()?;
            let mut row = Row {
                name: name.to_string(),
                kind: Kind::Object,
                skip: false,
                format: None,
                n: 0,
            };
            let mut kind = None;
            for field in settings {
                let (key, value) = field
                    .split_once('=')
                    .unwrap_or_else(|| panic!("{name}: field {field:?}"));
                match key {
                    "kind" => {
                        kind = Some(match value {
                            "object" => Kind::Object,
                            "rejected" => Kind::Rejected,
                            "wrapped" => Kind::Wrapped,
                            _ => panic!("{name}: kind {value:?}"),
                        })
                    }
                    "skip" => row.skip = value == "1",
                    "format" => {
                        row.format = Some(match value {
                            "native" => XmlFormat::Native,
                            "quoted" => XmlFormat::Quoted,
                            "ivoa" => XmlFormat::Ivoa,
                            _ => panic!("{name}: format {value:?}"),
                        })
                    }
                    "n" => row.n = value.parse().unwrap(),
                    _ => panic!("{name}: field {field:?}"),
                }
            }
            row.kind = kind.unwrap_or_else(|| panic!("{name}: no kind"));
            Some(row)
        })
        .collect()
}

/// The rows of one kind.
fn rows_of(kind: Kind) -> Vec<Row> {
    let rows: Vec<Row> = rows().into_iter().filter(|r| r.kind == kind).collect();
    assert!(!rows.is_empty(), "no {kind:?} rows");
    rows
}

/// An XmlChan reading `text` with the Skip and XmlFormat of `row`.
fn chan_for(row: &Row, text: &str) -> XmlChan {
    let mut chan = XmlChan::from_string(text);
    chan.config_mut().set_skip(row.skip);
    if let Some(format) = row.format {
        chan.set_xml_format(format);
    }
    chan
}

/// The Native dump of an Object read, or a panic naming `what`.
fn dump_read(result: AstResult<Option<AnyObject>>, what: &str) -> String {
    let obj = result
        .unwrap_or_else(|e| panic!("{what}: {e}"))
        .unwrap_or_else(|| panic!("{what}: no Object"));
    native_dump(&obj).unwrap_or_else(|e| panic!("{what}: dump: {e}"))
}

/// The names of the files in `dir`, other than directories.
fn file_names(dir: &Path) -> BTreeSet<String> {
    fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap())
        .filter(|e| e.file_type().unwrap().is_file())
        .map(|e| e.file_name().into_string().unwrap())
        .collect()
}

#[test]
fn every_row_has_its_files_and_every_file_its_row() {
    let dir = corpus_dir();
    let mut top = BTreeSet::from(["corpus.txt".to_string(), "README.md".to_string()]);
    let mut rejected = BTreeSet::new();
    let mut wrapped = BTreeSet::new();
    let rows = rows();
    let names: BTreeSet<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names.len(), rows.len(), "row names are not unique");
    for row in &rows {
        let name = &row.name;
        match row.kind {
            Kind::Object => {
                top.insert(format!("{name}.native"));
                for (setting, _) in SETTINGS {
                    top.insert(format!("{name}.{setting}.xml"));
                }
            }
            Kind::Rejected => {
                rejected.insert(format!("{name}.xml"));
                rejected.insert(format!("{name}.error"));
            }
            Kind::Wrapped => {
                assert!(row.n > 0, "{name}: no n");
                wrapped.insert(format!("{name}.xml"));
                for k in 1..=row.n {
                    wrapped.insert(format!("{name}.{k}.native"));
                }
            }
        }
    }
    assert_eq!(file_names(&dir), top);
    assert_eq!(file_names(&dir.join("rejected")), rejected);
    assert_eq!(file_names(&dir.join("wrapped")), wrapped);
}

#[test]
fn every_xml_file_reads_back_to_its_native_dump() {
    let dir = corpus_dir();
    for row in rows_of(Kind::Object) {
        let want = read_file(&dir.join(format!("{}.native", row.name)));
        for (setting, _) in SETTINGS {
            let file = format!("{}.{setting}.xml", row.name);
            let xml = read_file(&dir.join(&file));
            let got = dump_read(XmlChan::from_string(&xml).read(), &file);
            assert_corpus_text(&got, &want, &file);
        }
    }
}

#[test]
fn every_rejected_document_fails_as_c_fails() {
    let dir = corpus_dir().join("rejected");
    for row in rows_of(Kind::Rejected) {
        let xml = read_file(&dir.join(format!("{}.xml", row.name)));
        let want = read_file(&dir.join(format!("{}.error", row.name)));
        let err = match chan_for(&row, &xml).read() {
            Err(err) => err,
            Ok(obj) => panic!("{}: read gave {obj:?}, expected\n{want}", row.name),
        };
        let got = error_text(&err);
        if XML_MESSAGE_EXCLUDED.iter().any(|(n, _)| *n == row.name) {
            assert_eq!(
                got.lines().next(),
                want.lines().next(),
                "{}: code; message {:?}",
                row.name,
                err.message()
            );
        } else {
            assert_eq!(got, want, "{}", row.name);
        }
    }
}

#[test]
fn relaxed_messages_still_differ() {
    let dir = corpus_dir().join("rejected");
    let rejected: BTreeSet<String> = rows_of(Kind::Rejected)
        .into_iter()
        .map(|r| r.name)
        .collect();
    for (name, c_message) in XML_MESSAGE_EXCLUDED {
        assert!(rejected.contains(*name), "{name} is not a rejected row");
        let row = rows().into_iter().find(|r| r.name == *name).unwrap();
        let want = read_file(&dir.join(format!("{name}.error")));
        let want_message = want.lines().nth(1).unwrap();
        assert_eq!(
            c_message.strip_prefix("C: "),
            Some(want_message),
            "{name}: the reason must quote C's message"
        );
        let xml = read_file(&dir.join(format!("{name}.xml")));
        let err = chan_for(&row, &xml)
            .read()
            .expect_err("an excluded row still fails");
        assert_ne!(
            err.message(),
            want_message,
            "{name} now matches C; remove it from XML_MESSAGE_EXCLUDED"
        );
    }
}

#[test]
fn every_wrapped_document_reads_in_turn() {
    let dir = corpus_dir().join("wrapped");
    for row in rows_of(Kind::Wrapped) {
        let xml = read_file(&dir.join(format!("{}.xml", row.name)));
        let mut chan = chan_for(&row, &xml);
        for k in 1..=row.n {
            let file = format!("{}.{k}.native", row.name);
            let got = dump_read(chan.read(), &file);
            assert_corpus_text(&got, &read_file(&dir.join(&file)), &file);
        }
        let last = chan.read().unwrap_or_else(|e| panic!("{}: {e}", row.name));
        assert!(last.is_none(), "{}: an Object past the last", row.name);
    }
}
