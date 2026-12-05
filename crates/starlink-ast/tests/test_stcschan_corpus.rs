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
//! - that the object read with all three attributes set is written, at
//!   Indent 0 and StcsLength 70, Indent 1 and StcsLength 20 and, for a row
//!   with `indent`, Indent 1 and StcsLength 70, as the text in its `.out`,
//!   `.out-20` and `.out-indent` files, compared by `corpus_text_eq`, with
//!   the warnings in its `.write-warnings` file or, without one, none, and
//!   that each of those texts reads back to an object written as the `.out`
//!   text;
//! - for a document in `WRITES_NOTHING_EXCLUDED`, that the write still writes nothing,
//!   as C's does, and for one in `READ_BACK_EXCLUDED`, that its `.out` text
//!   still fails to read, as C's does;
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
//! - for a row with `stcs=yes` whose area is a Region the port makes a Moc
//!   of, that the Moc at the row's order, or at `REFUSAL_ORDER` for
//!   `moc=-`, has exactly the cells whose centers the center-rule oracle of
//!   `common::stcs_oracle` finds inside the document's shapes, and is not
//!   empty unless the row is in `EMPTY_AT_ORDER`; that a Region the port
//!   makes no Moc of is one the oracle refuses too; and, for a document in
//!   `CENTER_RULE_EXCLUDED`, that the port's Moc is still empty, as C's is;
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
use starlink_ast::error::{AstError, ErrorCode};
use starlink_ast::regions::{CmpOperator, Moc, Region};
use starlink_ast::{AnyObject, Channel, StcsChan};

use super::common::stcs_oracle::{OracleError, center_rule_cells, flat_cells};
use super::common::{native_dump, within_libm_rounding};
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

/// The documents whose Moc is not the center-rule oracle's cells, each with
/// a diagnosis.
///
/// The AllSky documents are those of `CDS_MOC_EXCLUDED`, whose Moc C makes
/// empty; the PointList is a Region with no area.
const CENTER_RULE_EXCLUDED: &[(&str, &str)] = &[
    (
        "allsky",
        "AllSky reads as a negated NullRegion, whose Moc C makes empty",
    ),
    (
        "allsky-fillfactor",
        "AllSky reads as a negated NullRegion, whose Moc C makes empty",
    ),
    (
        "union-allsky",
        "the Union simplifies to a negated NullRegion, whose Moc C makes empty",
    ),
    (
        "timeinterval-allsky",
        "the Interval's sky axes are unbounded, and C makes its Moc empty",
    ),
    (
        "position",
        "a PointList has no area; C makes its Moc empty where the overlap rule would give the containing cell",
    ),
];

/// The compared documents whose Moc at their order has no cells, each with
/// the reason; every other compared document must have cells, so that an
/// empty pair cannot pass by accident.
const EMPTY_AT_ORDER: &[(&str, &str)] = &[(
    "circle-arcsec",
    "a Circle of one arcsecond holds no cell center at order 8",
)];

/// The `delta_depth` the CDS MOC is made with: the shapes are rasterized
/// at two orders deeper than the MOC's order.
const CDS_DELTA_DEPTH: u8 = 2;

/// The order a `moc=-` document is offered to the CDS crate at, to check
/// that the crate refuses it; the crate refuses a document for what it
/// holds, at any order.
const REFUSAL_ORDER: u8 = 8;

/// One row of `corpus.txt`.
#[derive(Debug)]
struct Document {
    /// The name of the document, `<name>.stcs`.
    name: String,
    /// The order of the MOC compared with the CDS MOC, if one is.
    moc_order: Option<u8>,
    /// Whether the `stc-s` crate parses the document.
    stcs_crate: bool,
    /// Whether the document is also written with Indent set at the default
    /// StcsLength, as `<name>.out-indent`.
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
fn ast_moc(name: &str, region: &dyn Region, order: u8) -> (RangeMOC<u64, Hpx<u64>>, usize) {
    let moc =
        port_moc(region, order).unwrap_or_else(|e| panic!("{name}: the Region makes no Moc: {e}"));
    let n = moc.moc_length().expect("the Moc has a length");
    let cells = flat_cells(&moc, order);
    (
        RangeMOC::from_cells(order, cells.into_iter().map(|h| (order, h)), None),
        n,
    )
}

/// The port's Moc of `region` with MinOrder and MaxOrder both `order`, as
/// [`ast_moc`] makes it, or the error adding the Region gives.
fn port_moc(region: &dyn Region, order: u8) -> Result<Moc, AstError> {
    let mut moc = Moc::new();
    moc.set_max_order(i32::from(order))
        .expect("MaxOrder is valid");
    moc.set_min_order(i32::from(order));
    moc.add_region(CmpOperator::Or, region)?;
    Ok(moc)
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
    let (ast, ast_length) = ast_moc(name, area.as_region().expect("a Region"), order);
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
    // The trim removes the newline ending the file, which the crate's
    // grammar does not allow, not anything of the description.
    matches!(
        stc_s::Stc::parse::<nom::error::VerboseError<&str>>(text.trim()),
        Ok((rem, _)) if rem.is_empty()
    )
}

/// The text of a file, or a panic naming it.
fn read_file(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Whether the text `got` matches the expected text `want`.
///
/// The corpus was captured on Linux x86_64, where the text must be
/// identical.
/// On any other platform the two texts must have the same lines, and each
/// line the same tokens separated by single spaces, so that the white space,
/// trailing spaces included, is compared exactly; a token that parses as a
/// number may differ from the expected one within libm rounding
/// ([`within_libm_rounding`]), and every other token must be identical.
fn corpus_text_eq(got: &str, want: &str) -> bool {
    got == want
        || (!cfg!(all(target_os = "linux", target_arch = "x86_64"))
            && tokens_within_libm_rounding(got, want))
}

/// Whether `got` and `want` have the same lines and the same space-separated
/// tokens, numeric tokens agreeing within libm rounding and every other
/// token identical.
fn tokens_within_libm_rounding(got: &str, want: &str) -> bool {
    let (g, w): (Vec<&str>, Vec<&str>) = (got.split('\n').collect(), want.split('\n').collect());
    g.len() == w.len()
        && g.iter().zip(&w).all(|(gl, wl)| {
            let (gt, wt): (Vec<&str>, Vec<&str>) =
                (gl.split(' ').collect(), wl.split(' ').collect());
            gt.len() == wt.len()
                && gt.iter().zip(&wt).all(|(a, b)| {
                    a == b
                        || matches!(
                            (a.parse::<f64>(), b.parse::<f64>()),
                            (Ok(x), Ok(y)) if within_libm_rounding(x, y)
                        )
                })
        })
}

/// Assert [`corpus_text_eq`], reporting both texts and `what` on failure.
#[track_caller]
fn assert_corpus_text(got: &str, want: &str, what: &str) {
    assert!(
        corpus_text_eq(got, want),
        "{what}:\n--- got\n{got}\n--- expected\n{want}"
    );
}

/// One way of writing a document: the extension of its expectation file,
/// and the Indent and StcsLength it is written with.
struct WriteVariant {
    ext: &'static str,
    indent: i32,
    stcs_length: i32,
}

/// The variants every document that reads is written in.
///
/// StcsLength is ignored when Indent is zero, as in C, so the short-line
/// variant is written with Indent set.
const WRITE_VARIANTS: &[WriteVariant] = &[
    WriteVariant {
        ext: "out",
        indent: 0,
        stcs_length: 70,
    },
    WriteVariant {
        ext: "out-20",
        indent: 1,
        stcs_length: 20,
    },
];

/// The variant written for a row that says `indent`.
const INDENT_VARIANT: WriteVariant = WriteVariant {
    ext: "out-indent",
    indent: 1,
    stcs_length: 70,
};

/// The variants document `doc` is written in.
fn write_variants(doc: &Document) -> Vec<&'static WriteVariant> {
    let mut variants: Vec<&WriteVariant> = WRITE_VARIANTS.iter().collect();
    if doc.indent {
        variants.push(&INDENT_VARIANT);
    }
    variants
}

/// The object document `name` reads to with StcsArea, StcsCoords and
/// StcsProps all set.
fn read_all(name: &str, text: &str) -> AnyObject {
    match read_doc(text, true, true, true).0 {
        Ok(Some(obj)) => obj,
        other => panic!("{name}: reading the document gave {other:?}"),
    }
}

/// What writing an object through a StcsChan gave: the number of objects
/// written, the text and the warnings.
struct Written {
    count: usize,
    text: String,
    warnings: Vec<String>,
}

/// Write `obj` through a StcsChan with `variant`'s Indent and StcsLength, at
/// ReportLevel 3.
fn written(name: &str, obj: &AnyObject, variant: &WriteVariant) -> Written {
    let mut chan = StcsChan::with_string_sink();
    chan.config_mut().set_report_level(3);
    chan.config_mut().set_indent(variant.indent);
    chan.set_stcs_length(variant.stcs_length);
    let count = chan
        .write(obj)
        .unwrap_or_else(|e| panic!("{name}: writing {}: {e}", variant.ext));
    let warnings = chan.warning_texts().to_vec();
    Written {
        count,
        text: chan.into_string(),
        warnings,
    }
}

/// The documents that read but write nothing, as in C, each with a
/// diagnosis; their `.out` files are empty, and they are not read back.
const WRITES_NOTHING_EXCLUDED: &[(&str, &str)] = &[(
    "timeinterval-allsky",
    "AllSky after a time sub-phrase reads as an Interval whose sky axes are unbounded, \
     which C cannot write as a PositionInterval, so it writes nothing",
)];

/// The documents whose `.out` file the reader rejects, as C's does, each
/// with a diagnosis.
///
/// C writes the position of a Position sub-phrase twice, once for the shape
/// and once as the Position property (stcschan.c:2474 and stcschan.c:6388,
/// at 37f52a20),
/// and the reader takes the second as a word it does not know
/// (c-library-quirks.md, "An STC-S Position sub-phrase is written with its
/// position twice"); the port writes what C writes.
const READ_BACK_EXCLUDED: &[(&str, &str)] = &[(
    "position",
    "a Position sub-phrase is written with its position twice, which the reader rejects",
)];

/// Whether document `name` is in [`WRITES_NOTHING_EXCLUDED`].
fn writes_nothing(name: &str) -> bool {
    WRITES_NOTHING_EXCLUDED.iter().any(|(n, _)| *n == name)
}

/// The expectation extensions.
const EXTENSIONS: &[&str] = &[
    "error",
    "native",
    "props.native",
    "warnings",
    "moc",
    "out",
    "out-20",
    "out-indent",
    "write-warnings",
];

/// The warnings every write of document `name` gives: those in its
/// `.write-warnings` file, one per line, or none when it has no such file.
fn write_warnings(name: &str) -> String {
    let path = file(name, "write-warnings");
    if path.exists() {
        read_file(&path)
    } else {
        String::new()
    }
}

#[test]
fn the_comparison_off_linux_x86_64_keeps_white_space_exact() {
    let want = "Circle ICRS 10 20 0.1 \n X = 5.3329504944839485e-05\n";
    let next = f64::from_bits(5.3329504944839485e-05_f64.to_bits() + 1);
    assert!(tokens_within_libm_rounding(want, want));
    assert!(tokens_within_libm_rounding(
        &want.replace("5.3329504944839485e-05", &format!("{next:e}")),
        want
    ));
    for other in [
        "Circle ICRS 10 20 0.1\n X = 5.3329504944839485e-05\n",
        "Circle  ICRS 10 20 0.1 \n X = 5.3329504944839485e-05\n",
        "Circle ICRS 10 20 0.1 \n X = 5.3329504944839485e-05",
        "Circle FK5 10 20 0.1 \n X = 5.3329504944839485e-05\n",
        "Circle ICRS 10 20 0.11 \n X = 5.3329504944839485e-05\n",
    ] {
        assert!(!tokens_within_libm_rounding(other, want), "{other:?}");
    }
}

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
            for variant in write_variants(doc) {
                expected.insert(format!("{name}.{}", variant.ext));
            }
            if !write_warnings(name).is_empty() {
                expected.insert(format!("{name}.write-warnings"));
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
fn every_document_writes_as_its_out_files() {
    let mut written_count = 0;
    for doc in documents() {
        let name = &doc.name;
        if file(name, "error").exists() {
            continue;
        }
        let obj = read_all(name, &text_of(name));
        let want_count = usize::from(!writes_nothing(name));
        for variant in write_variants(&doc) {
            let w = written(name, &obj, variant);
            assert_eq!(
                w.count, want_count,
                "{name}: writing {} wrote {} objects",
                variant.ext, w.count
            );
            assert_eq!(
                warnings_text(&w.warnings),
                write_warnings(name),
                "{name}: writing {} gave other warnings than {name}.write-warnings",
                variant.ext
            );
            assert_corpus_text(
                &w.text,
                &read_file(&file(name, variant.ext)),
                &format!(
                    "{name}: the text written differs from {name}.{}",
                    variant.ext
                ),
            );
            written_count += 1;
        }
    }
    assert!(written_count > 0, "no document was written");
}

#[test]
fn documents_that_write_nothing_still_do() {
    let docs = documents();
    for (name, why) in WRITES_NOTHING_EXCLUDED {
        let doc = docs.iter().find(|d| d.name == *name).unwrap_or_else(|| {
            panic!("{name} is in WRITES_NOTHING_EXCLUDED but not in corpus.txt")
        });
        let obj = read_all(name, &text_of(name));
        for variant in write_variants(doc) {
            let w = written(name, &obj, variant);
            assert_eq!(
                w.count, 0,
                "{name} now writes; remove it from WRITES_NOTHING_EXCLUDED ({why})"
            );
            assert_eq!(w.text, "", "{name}: writing {} wrote text", variant.ext);
        }
    }
}

#[test]
fn every_written_document_reads_back_and_writes_the_same_text() {
    // The dump of what `.out` reads back to is not `.native`, in C as here:
    // the written text holds the words the writer supplies by default (such
    // as TOPOCENTER), which the properties KeyMap then records and which set
    // attributes that were defaulted (such as a TimeFrame's TimeScale).
    // So the check is that the written text is a fixed point: read back and
    // written again, it is the same text. The `.out-20` and `.out-indent`
    // texts, whose items break across lines, read back to an object written
    // as the same `.out` text.
    let mut read_back = 0;
    for doc in documents() {
        let name = &doc.name;
        if file(name, "error").exists()
            || writes_nothing(name)
            || READ_BACK_EXCLUDED.iter().any(|(n, _)| n == name)
        {
            continue;
        }
        let out = read_file(&file(name, "out"));
        for variant in write_variants(&doc) {
            let text = read_file(&file(name, variant.ext));
            let obj = read_all(&format!("{name}.{}", variant.ext), &text);
            let again = written(name, &obj, &WRITE_VARIANTS[0]);
            assert_eq!(
                again.count, 1,
                "{name}: {name}.{} read back writes nothing",
                variant.ext
            );
            assert_corpus_text(
                &again.text,
                &out,
                &format!(
                    "{name}: {name}.{} read back is written as other text than {name}.out",
                    variant.ext
                ),
            );
            read_back += 1;
        }
    }
    assert!(read_back > 0, "no document was read back");
}

#[test]
fn documents_whose_out_file_cannot_be_read_still_cannot() {
    for (name, why) in READ_BACK_EXCLUDED {
        let out = read_file(&file(name, "out"));
        match read_doc(&out, true, true, true).0 {
            Err(e) => assert_eq!(
                e.code(),
                ErrorCode::Badin,
                "{name}: {name}.out fails to read with another error: {e}"
            ),
            Ok(_) => panic!("{name}.out now reads; remove it from READ_BACK_EXCLUDED ({why})"),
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
            // The Box refusal is cds-moc-rust issue 19; once it is fixed, the
            // Box documents get a `moc=<order>` row and a `.moc` file.
            assert!(
                file(name, "error").exists()
                    || stcs2moc(REFUSAL_ORDER, Some(CDS_DELTA_DEPTH), &text).is_err(),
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

/// Up to ten cells of `cells` at `order`, each with its center in degrees.
fn cells_with_centers<'a>(cells: impl Iterator<Item = &'a u64>, order: u8) -> String {
    cells
        .take(10)
        .map(|&h| {
            let (lon, lat) = cdshealpix::nested::center(order, h);
            format!("{h} ({:.6}, {:.6})", lon.to_degrees(), lat.to_degrees())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The order a document's Moc is compared at: its `moc` order, or
/// `REFUSAL_ORDER` for a `moc=-` row.
fn center_rule_order(doc: &Document) -> u8 {
    doc.moc_order.unwrap_or(REFUSAL_ORDER)
}

/// What comparing a `stcs=yes` document with the center-rule oracle gives.
enum CenterRuleRow {
    /// The area is not a Region, or the document gives an error.
    NotARegion,
    /// AST cannot make a Moc of the Region, and the oracle refuses the
    /// document, with the oracle's reason: neither takes it for an area of
    /// the sky.
    AgreedNotASkyArea(OracleError),
    /// AST's cells and the oracle's.
    Cells {
        ast: BTreeSet<u64>,
        oracle: Result<BTreeSet<u64>, OracleError>,
    },
}

/// Read `doc`'s area and make AST's cells and the oracle's at its order.
///
/// A Region AST cannot make a Moc of must be one the oracle refuses; a
/// Region AST makes a Moc of but the oracle refuses fails the comparison
/// unless it is excluded, so the two agree on which documents are areas of
/// the sky.
fn center_rule_row(doc: &Document) -> CenterRuleRow {
    let name = &doc.name;
    let text = text_of(name);
    let order = center_rule_order(doc);
    let (result, _) = read_doc(&text, true, false, false);
    let area = match result {
        Ok(Some(obj)) if obj.as_region().is_some() => obj,
        _ => return CenterRuleRow::NotARegion,
    };
    let oracle = center_rule_cells(&text, order);
    match port_moc(area.as_region().expect("a Region"), order) {
        Err(ast_err) => match oracle {
            Err(e) => CenterRuleRow::AgreedNotASkyArea(e),
            Ok(cells) => panic!(
                "{name}: AST makes no Moc of the Region ({ast_err}) but the oracle gives {} cells",
                cells.len()
            ),
        },
        Ok(moc) => CenterRuleRow::Cells {
            ast: flat_cells(&moc, order),
            oracle,
        },
    }
}

#[test]
fn every_sky_region_matches_the_center_rule_oracle() {
    let mut compared = 0;
    let mut excluded = Vec::new();
    let mut not_sky = Vec::new();
    for doc in documents().iter().filter(|d| d.stcs_crate) {
        let name = &doc.name;
        let order = center_rule_order(doc);
        let (ast, oracle) = match center_rule_row(doc) {
            CenterRuleRow::NotARegion => continue,
            CenterRuleRow::AgreedNotASkyArea(e) => {
                not_sky.push(format!("{name}: {e}"));
                continue;
            }
            CenterRuleRow::Cells { ast, oracle } => (ast, oracle),
        };
        if CENTER_RULE_EXCLUDED.iter().any(|(n, _)| n == name) {
            excluded.push(name.clone());
            continue;
        }
        let oracle = oracle.unwrap_or_else(|e| {
            panic!("{name}: AST makes a Moc of the Region, but the oracle refuses it: {e}")
        });
        let ast_only: Vec<&u64> = ast.difference(&oracle).collect();
        let oracle_only: Vec<&u64> = oracle.difference(&ast).collect();
        assert!(
            ast_only.is_empty() && oracle_only.is_empty(),
            "{name} at order {order}: AST has {} cells, the oracle {}; {} only in AST's: [{}]; {} only in the oracle's: [{}]",
            ast.len(),
            oracle.len(),
            ast_only.len(),
            cells_with_centers(ast_only.iter().copied(), order),
            oracle_only.len(),
            cells_with_centers(oracle_only.iter().copied(), order),
        );
        if EMPTY_AT_ORDER.iter().any(|(n, _)| n == name) {
            assert!(
                ast.is_empty(),
                "{name}: the Moc at order {order} now has {} cells; remove it from EMPTY_AT_ORDER",
                ast.len()
            );
        } else {
            assert!(
                !ast.is_empty(),
                "{name}: the Moc at order {order} is empty, and the oracle agrees; an empty pair compares nothing"
            );
        }
        compared += 1;
    }
    // Every row is compared, excluded by name, or a Region that neither AST
    // nor the oracle takes for an area of the sky.
    for (name, why) in CENTER_RULE_EXCLUDED.iter().chain(EMPTY_AT_ORDER) {
        assert!(
            documents().iter().any(|d| d.name == *name && d.stcs_crate),
            "{name} is listed ({why}) but is not a stcs=yes row of corpus.txt"
        );
    }
    for (name, _) in CENTER_RULE_EXCLUDED {
        assert!(
            excluded.iter().any(|n| n == name),
            "{name} is in CENTER_RULE_EXCLUDED but AST makes no Moc of it"
        );
    }
    assert!(
        compared > 0,
        "no document was compared; not sky areas: {not_sky:?}"
    );
}

#[test]
fn every_center_rule_exclusion_still_differs() {
    let docs = documents();
    for (name, why) in CENTER_RULE_EXCLUDED {
        let doc = docs
            .iter()
            .find(|d| d.name == *name)
            .unwrap_or_else(|| panic!("{name} is excluded but is not in corpus.txt"));
        let CenterRuleRow::Cells { ast, oracle } = center_rule_row(doc) else {
            panic!("{name} is excluded but AST makes no Moc of it ({why})");
        };
        assert!(
            ast.is_empty(),
            "{name}: the port's Moc is no longer empty, as C's is ({why})"
        );
        match oracle {
            Ok(cells) => assert!(
                cells != ast,
                "{name} now matches the center-rule oracle; remove it from CENTER_RULE_EXCLUDED ({why})"
            ),
            // A PointList is the one area the oracle refuses for having
            // none.
            Err(OracleError::NoArea)
                if matches!(
                    read_doc(&text_of(name), true, false, false).0,
                    Ok(Some(AnyObject::PointList(_)))
                ) => {}
            Err(e) => panic!("{name}: the oracle refuses it: {e} ({why})"),
        }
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
                .and_then(|()| fs::write(file(name, "warnings"), warnings_text(&warnings)))
                .and_then(|()| {
                    let obj = read_all(name, &text);
                    let mut warnings = None;
                    write_variants(&doc)
                        .into_iter()
                        .try_for_each(|variant| {
                            let w = written(name, &obj, variant);
                            warnings.get_or_insert(warnings_text(&w.warnings));
                            fs::write(file(name, variant.ext), w.text)
                        })
                        .and_then(|()| match warnings {
                            Some(warnings) if !warnings.is_empty() => {
                                fs::write(file(name, "write-warnings"), warnings)
                            }
                            _ => Ok(()),
                        })
                }),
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
