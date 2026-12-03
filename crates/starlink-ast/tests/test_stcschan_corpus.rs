// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The STC-S corpus: each document read through a StcsChan and compared
//! with its expectation files, and checked against the CDS crates.
//!
//! The corpus is `tests/fixtures/stcs/`, indexed by its `corpus.txt`, whose
//! layout the directory's `README.md` describes.
//! For each document the tests check:
//! - that reading it gives the error in its `.error` file, or the object in
//!   its `.native` file (read with StcsArea, StcsCoords and StcsProps all
//!   set), the properties KeyMap in its `.props.native` file (read with
//!   StcsProps alone) and the warnings in its `.warnings` file; the dumps
//!   are compared by `corpus_text_eq`, exactly on Linux x86_64, where the
//!   corpus was captured, and elsewhere with numeric tokens within libm
//!   rounding, and the warnings exactly;
//! - for a row with `moc=<order>`, that the Moc of the Region it reads with
//!   StcsArea alone has the cells of the MOC the CDS `moc` crate makes from
//!   it, except within one cell of the CDS MOC's boundary, where the two
//!   libraries choose cells by different rules (a cell is in the Moc when
//!   its center is inside the Region, and in the CDS MOC when the Region
//!   overlaps it): the port's Moc is not empty, lies within the CDS MOC and
//!   holds every CDS cell away from the boundary, of which there is at least
//!   one; and that the CDS MOC is its `.moc` file;
//! - for a document in `CDS_MOC_EXCLUDED`, that the port's Moc is empty, as
//!   C's is, and still disagrees with the CDS MOC;
//! - for a row with `moc=-`, that the port cannot read the document or the
//!   CDS crate refuses it, so that every document both read is compared;
//! - that the `stc-s` crate parses it, by the IVOA grammar, exactly when its
//!   row says `stcs=yes`.
//!
//! The expectation files are written by the port and the CDS crates, by
//! `write_expectations`:
//!
//! ```text
//! STCS_CORPUS_WRITE=1 cargo test -p starlink-ast --test regions \
//!     test_stcschan_corpus::write_expectations -- --ignored
//! ```

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use moc::deser::stcs::stcs2moc;
use moc::moc::range::RangeMOC;
use moc::qty::Hpx;
use starlink_ast::AnyObject;
use starlink_ast::error::{AstError, ErrorCode};
use starlink_ast::regions::{CmpOperator, Moc, Region};

use super::common::{c_text_eq, native_dump};
use super::test_stcschan::read_doc;

/// The documents whose Moc disagrees with the CDS MOC away from the
/// boundary ring, each with a diagnosis.
///
/// Each is a Region covering the whole sky, whose Moc the C library makes
/// empty, as an oracle probe at 37f52a20 shows (c-library-quirks.md, "A Moc
/// of a Region covering the whole sky is empty"); the port's Moc is C's.
const CDS_MOC_EXCLUDED: &[(&str, &str)] = &[
    (
        "allsky",
        "AllSky reads as a negated NullRegion, whose Moc C makes empty where the CDS MOC is the whole sky",
    ),
    (
        "allsky-fillfactor",
        "AllSky reads as a negated NullRegion, whose Moc C makes empty where the CDS MOC is the whole sky",
    ),
    (
        "union-allsky",
        "the Union simplifies to a negated NullRegion, whose Moc C makes empty where the CDS MOC is the whole sky",
    ),
    (
        "timeinterval-allsky",
        "the Interval's sky axes are unbounded, and C makes its Moc empty where the CDS MOC is the whole sky",
    ),
];

/// The `delta_depth` the CDS MOC is made with: the shapes are rasterized
/// at two orders deeper than the MOC's order.
const CDS_DELTA_DEPTH: u8 = 2;

/// One row of `corpus.txt`.
#[derive(Debug)]
struct Document {
    /// The name of the document, `<name>.stcs`.
    name: String,
    /// The order of the MOC compared with the CDS MOC, if one is.
    moc_order: Option<u8>,
    /// Whether the `stc-s` crate parses the document.
    stcs_crate: bool,
    /// Whether the document is written with Indent set (the writing tests).
    #[allow(dead_code)]
    indent: bool,
}

/// The corpus directory.
fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stcs")
}

/// The file of document `name` with extension `ext`.
fn file(name: &str, ext: &str) -> PathBuf {
    corpus_dir().join(format!("{name}.{ext}"))
}

/// The text of document `name`.
fn text_of(name: &str) -> String {
    fs::read_to_string(file(name, "stcs")).unwrap_or_else(|e| panic!("{name}.stcs: {e}"))
}

/// The rows of `corpus.txt`.
fn documents() -> Vec<Document> {
    let index =
        fs::read_to_string(corpus_dir().join("corpus.txt")).expect("corpus.txt is readable");
    let mut docs = Vec::new();
    for (lineno, line) in index.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("");
        let mut words = line.split_whitespace();
        let Some(name) = words.next() else {
            continue;
        };
        let mut moc_order = None;
        let mut stcs_crate = None;
        let mut indent = false;
        let mut have_moc = false;
        for word in words {
            if let Some(v) = word.strip_prefix("moc=") {
                assert!(!have_moc, "corpus.txt:{}: moc given twice", lineno + 1);
                have_moc = true;
                if v != "-" {
                    moc_order = Some(v.parse::<u8>().unwrap_or_else(|_| {
                        panic!("corpus.txt:{}: bad moc order {v:?}", lineno + 1)
                    }));
                }
            } else if let Some(v) = word.strip_prefix("stcs=") {
                stcs_crate = Some(match v {
                    "yes" => true,
                    "no" => false,
                    _ => panic!("corpus.txt:{}: bad stcs value {v:?}", lineno + 1),
                });
            } else if word == "indent" {
                indent = true;
            } else {
                panic!("corpus.txt:{}: unknown field {word:?}", lineno + 1);
            }
        }
        assert!(have_moc, "corpus.txt:{}: no moc field", lineno + 1);
        docs.push(Document {
            name: name.to_string(),
            moc_order,
            stcs_crate: stcs_crate
                .unwrap_or_else(|| panic!("corpus.txt:{}: no stcs field", lineno + 1)),
            indent,
        });
    }
    docs
}

/// The C name of an error code the reader raises.
fn c_name(code: ErrorCode) -> &'static str {
    match code {
        ErrorCode::Badin => "AST__BADIN",
        ErrorCode::Bgwrd => "AST__BGWRD",
        ErrorCode::Mpker => "AST__MPKER",
        ErrorCode::Attin => "AST__ATTIN",
        ErrorCode::Inter => "AST__INTER",
        other => panic!("no C name recorded for {other:?}; add it to c_name"),
    }
}

/// The text of an `.error` file for `err`.
fn error_text(err: &AstError) -> String {
    format!("{}\n{}\n", c_name(err.code()), err.message())
}

/// The text of a `.warnings` file for `warnings`.
fn warnings_text(warnings: &[String]) -> String {
    warnings.iter().map(|w| format!("{w}\n")).collect()
}

/// What reading document `text` gives: the error, or the dump of the object
/// read with all three attributes set, the dump of the properties read alone
/// and the warnings of the first read.
enum Reading {
    Error(AstError),
    Read {
        native: String,
        props: String,
        warnings: Vec<String>,
    },
}

/// Read `text` as the expectation files record it.
fn reading(name: &str, text: &str) -> Reading {
    let (result, warnings) = read_doc(text, true, true, true);
    let obj = match result {
        Err(e) => return Reading::Error(e),
        Ok(Some(obj)) => obj,
        Ok(None) => panic!("{name}: no object read"),
    };
    let native = native_dump(&obj).unwrap_or_else(|e| panic!("{name}: dump: {e}"));
    let (props, _) = read_doc(text, false, false, true);
    let props = match props {
        Ok(Some(obj @ AnyObject::KeyMap(_))) => obj,
        other => panic!("{name}: reading the properties alone gave {other:?}"),
    };
    let props = native_dump(&props).unwrap_or_else(|e| panic!("{name}: dump: {e}"));
    Reading::Read {
        native,
        props,
        warnings,
    }
}

/// The Region document `name` reads with StcsArea alone.
fn area_of(name: &str, text: &str) -> AnyObject {
    let (result, _) = read_doc(text, true, false, false);
    match result {
        Ok(Some(obj)) if obj.as_region().is_some() => obj,
        other => panic!("{name}: reading the area gave {other:?}"),
    }
}

/// The Moc the port makes from `region` at `order`, as a CDS MOC, and the
/// port Moc's MocLength.
///
/// MinOrder is set to MaxOrder, so that every cell at `order` is tested and
/// a cell is in the Moc when its center is inside the Region.
/// With the default MinOrder the search starts at cells large enough to
/// miss a Region smaller than a cell (stcs-ex1's Circle of radius 0.5
/// degrees gives no cells at order 8, in C as here) or a corner that enters
/// a cell between the points tested in it (the PositionInterval documents
/// lose cells two and three cells inside their corners), so the comparison
/// would test the search rather than the Region.
fn ast_moc(region: &dyn Region, order: u8) -> (RangeMOC<u64, Hpx<u64>>, usize) {
    let mut moc = Moc::new();
    moc.set_max_order(i32::from(order))
        .expect("MaxOrder is valid");
    moc.set_min_order(i32::from(order));
    moc.add_region(CmpOperator::Or, region)
        .expect("the Region makes a Moc");
    let n = moc.moc_length().expect("the Moc has a length");
    let cells: Vec<(u8, u64)> = (0..n)
        .map(|i| {
            let (o, npix) = moc
                .get_cell(i32::try_from(i).expect("cell index fits"))
                .expect("cell exists");
            (
                u8::try_from(o).expect("order fits"),
                u64::try_from(npix).expect("npix is not negative"),
            )
        })
        .collect();
    (RangeMOC::from_cells(order, cells.into_iter(), None), n)
}

/// The CDS MOC of document `text` at `order`.
fn cds_moc(name: &str, text: &str, order: u8) -> RangeMOC<u64, Hpx<u64>> {
    stcs2moc(order, Some(CDS_DELTA_DEPTH), text)
        .unwrap_or_else(|e| panic!("{name}: the CDS crate makes no MOC: {e}"))
}

/// The port's Moc and the CDS MOC of a document at one order.
struct Comparison {
    /// The port's Moc.
    ast: RangeMOC<u64, Hpx<u64>>,
    /// The MocLength of the port's Moc.
    ast_length: usize,
    /// The CDS MOC.
    cds: RangeMOC<u64, Hpx<u64>>,
    /// The cells either side of the CDS MOC's boundary.
    ring: RangeMOC<u64, Hpx<u64>>,
}

impl Comparison {
    /// The CDS MOC's cells away from its boundary.
    fn interior(&self) -> RangeMOC<u64, Hpx<u64>> {
        self.cds.minus(&self.ring)
    }

    /// The number of cells away from the ring in which the two differ.
    fn away(&self) -> u64 {
        self.ast
            .xor(&self.cds)
            .minus(&self.ring)
            .n_depth_max_cells()
    }
}

/// The port's Moc and the CDS MOC of document `name` at `order`.
fn compare(name: &str, order: u8) -> Comparison {
    let text = text_of(name);
    let cds = cds_moc(name, &text, order);
    let area = area_of(name, &text);
    let (ast, ast_length) = ast_moc(area.as_region().expect("a Region"), order);
    let ring = cds.external_border().or(&cds.internal_border());
    Comparison {
        ast,
        ast_length,
        cds,
        ring,
    }
}

/// Whether the `stc-s` crate parses `text` wholly.
fn stc_s_parses(text: &str) -> bool {
    matches!(
        stc_s::Stc::parse::<nom::error::VerboseError<&str>>(text.trim()),
        Ok((rem, _)) if rem.is_empty()
    )
}

/// The text of a file, or a panic naming it.
fn read_file(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Whether the dump `got` matches the expected dump `want`.
///
/// The corpus was captured on Linux x86_64, where the text must be
/// identical.
/// On any other platform a numeric token may also differ within libm
/// rounding, every other token being compared exactly, as
/// [`c_text_eq`] compares off its own capture platform.
/// The project's other golden files are captured on macOS; recapturing this
/// corpus there would bring it to that convention.
fn corpus_text_eq(got: &str, want: &str) -> bool {
    got == want || (!cfg!(all(target_os = "linux", target_arch = "x86_64")) && c_text_eq(got, want))
}

/// Assert [`corpus_text_eq`], reporting both texts and `what` on failure.
#[track_caller]
fn assert_corpus_text(got: &str, want: &str, what: &str) {
    assert!(
        corpus_text_eq(got, want),
        "{what}:\n--- got\n{got}\n--- expected\n{want}"
    );
}

/// The expectation extensions.
const EXTENSIONS: &[&str] = &["error", "native", "props.native", "warnings", "moc"];

#[test]
fn every_document_is_indexed_and_every_row_has_a_document() {
    let docs = documents();
    let rows: Vec<&str> = docs.iter().map(|d| d.name.as_str()).collect();
    let indexed: BTreeSet<&str> = rows.iter().copied().collect();
    assert_eq!(
        indexed.len(),
        rows.len(),
        "corpus.txt names a document twice"
    );
    let mut on_disk = BTreeSet::new();
    let mut expectations = BTreeSet::new();
    for entry in fs::read_dir(corpus_dir()).expect("the corpus directory is readable") {
        let name = entry.expect("a directory entry").file_name();
        let name = name.to_str().expect("a UTF-8 name").to_string();
        if let Some(stem) = name.strip_suffix(".stcs") {
            on_disk.insert(stem.to_string());
        } else if name != "corpus.txt" && name != "README.md" {
            expectations.insert(name);
        }
    }
    let on_disk: BTreeSet<&str> = on_disk.iter().map(String::as_str).collect();
    assert_eq!(
        on_disk, indexed,
        "the documents on disk and corpus.txt differ"
    );

    // Each document has one set of expectation files, and no other file is
    // in the directory.
    let mut expected = BTreeSet::new();
    for doc in &docs {
        let name = &doc.name;
        if file(name, "error").exists() {
            expected.insert(format!("{name}.error"));
        } else {
            for ext in ["native", "props.native", "warnings"] {
                expected.insert(format!("{name}.{ext}"));
            }
        }
        if doc.moc_order.is_some() {
            expected.insert(format!("{name}.moc"));
        }
    }
    assert_eq!(
        expectations, expected,
        "the expectation files are not those corpus.txt and the .error files call for"
    );
}

#[test]
fn every_document_reads_as_its_expectation() {
    let docs = documents();
    assert!(!docs.is_empty());
    for doc in &docs {
        let name = &doc.name;
        let text = text_of(name);
        match reading(name, &text) {
            Reading::Error(err) => {
                let path = file(name, "error");
                assert!(
                    path.exists(),
                    "{name}: the read failed ({err}) but there is no .error file"
                );
                assert_eq!(
                    error_text(&err),
                    read_file(&path),
                    "{name}: the error differs"
                );
            }
            Reading::Read {
                native,
                props,
                warnings,
            } => {
                assert!(
                    !file(name, "error").exists(),
                    "{name}: the read succeeded but an .error file exists"
                );
                assert_corpus_text(
                    &native,
                    &read_file(&file(name, "native")),
                    &format!("{name}: the object read differs from {name}.native"),
                );
                assert_corpus_text(
                    &props,
                    &read_file(&file(name, "props.native")),
                    &format!("{name}: the properties differ from {name}.props.native"),
                );
                assert_eq!(
                    warnings_text(&warnings),
                    read_file(&file(name, "warnings")),
                    "{name}: the warnings differ"
                );
            }
        }
    }
}

#[test]
fn every_moc_document_agrees_with_cds_up_to_the_boundary_ring() {
    let mut compared = 0;
    for doc in documents() {
        let name = &doc.name;
        let text = text_of(name);
        let Some(order) = doc.moc_order else {
            // A document with no MOC is one the port cannot read or the CDS
            // crate refuses, so that every document both read is compared.
            assert!(
                file(name, "error").exists() || stcs2moc(8, Some(CDS_DELTA_DEPTH), &text).is_err(),
                "{name}: moc=- but the CDS crate makes a MOC of it"
            );
            continue;
        };
        let cds = cds_moc(name, &text, order);
        assert!(!cds.is_empty(), "{name}: the CDS MOC is empty");
        assert_eq!(
            cds.to_ascii().expect("the MOC writes").trim_end(),
            read_file(&file(name, "moc")).trim_end(),
            "{name}: the CDS MOC differs from {name}.moc"
        );
        if CDS_MOC_EXCLUDED.iter().any(|(n, _)| n == name) {
            continue;
        }
        let c = compare(name, order);
        // A cell is in the port's Moc when its center is in the Region, and
        // in the CDS MOC when the Region overlaps it, so the port's Moc lies
        // between the CDS MOC's interior and the CDS MOC itself.
        // The interior must not be empty, so that a shape no larger than the
        // ring is not compared vacuously.
        let interior = c.interior();
        assert!(c.ast_length > 0, "{name}: the port's Moc is empty");
        assert!(
            !interior.is_empty(),
            "{name}: the CDS MOC has no cells away from its boundary at order {order}"
        );
        let outside = c.ast.minus(&c.cds).n_depth_max_cells();
        assert_eq!(
            outside, 0,
            "{name}: {outside} cells of the port's Moc are not in the CDS MOC"
        );
        let missing = interior.minus(&c.ast).n_depth_max_cells();
        assert_eq!(
            missing, 0,
            "{name}: {missing} interior cells of the CDS MOC are not in the port's Moc"
        );
        let away = c.away();
        assert_eq!(
            away, 0,
            "{name}: {away} cells differ away from the boundary"
        );
        compared += 1;
    }
    assert!(compared > 0, "no document was compared");
}

#[test]
fn excluded_documents_still_disagree() {
    let docs = documents();
    for (name, why) in CDS_MOC_EXCLUDED {
        let order = docs
            .iter()
            .find(|d| d.name == *name)
            .and_then(|d| d.moc_order)
            .unwrap_or_else(|| panic!("{name} is excluded but has no moc order in corpus.txt"));
        let c = compare(name, order);
        assert_eq!(
            c.ast_length, 0,
            "{name}: the port's Moc is no longer empty, as C's is ({why})"
        );
        assert!(
            c.away() > 0,
            "{name} now agrees with the CDS MOC; remove it from CDS_MOC_EXCLUDED ({why})"
        );
    }
}

#[test]
fn every_grammar_document_parses_with_the_stc_s_crate() {
    for doc in documents() {
        let parses = stc_s_parses(&text_of(&doc.name));
        assert_eq!(
            parses,
            doc.stcs_crate,
            "{}: the stc-s crate {} it, but corpus.txt says stcs={}",
            doc.name,
            if parses { "parses" } else { "does not parse" },
            if doc.stcs_crate { "yes" } else { "no" }
        );
    }
}

/// Writes every expectation file from the port and the CDS crates.
#[test]
#[ignore = "writes the corpus expectations; run with STCS_CORPUS_WRITE=1"]
fn write_expectations() {
    if std::env::var("STCS_CORPUS_WRITE").as_deref() != Ok("1") {
        eprintln!("STCS_CORPUS_WRITE=1 is not set; nothing written");
        return;
    }
    for doc in documents() {
        let name = &doc.name;
        for ext in EXTENSIONS {
            let path = file(name, ext);
            if path.exists() {
                fs::remove_file(&path).expect("an old expectation is removable");
            }
        }
        let text = text_of(name);
        match reading(name, &text) {
            Reading::Error(err) => fs::write(file(name, "error"), error_text(&err)),
            Reading::Read {
                native,
                props,
                warnings,
            } => fs::write(file(name, "native"), native)
                .and_then(|()| fs::write(file(name, "props.native"), props))
                .and_then(|()| fs::write(file(name, "warnings"), warnings_text(&warnings))),
        }
        .expect("the expectation is writable");
        if let Some(order) = doc.moc_order {
            let ascii = cds_moc(name, &text, order)
                .to_ascii()
                .expect("the MOC writes");
            fs::write(file(name, "moc"), format!("{}\n", ascii.trim_end()))
                .expect("the MOC is writable");
        }
    }
}
