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
//! - that each IVOA (STC-X) document gives the Object of its `.native` file
//!   and the warnings of its `.warnings` file, and then no Object, except for
//!   the rows of [`XML_IVOA_PENDING`] and [`XML_IVOA_EXCLUDED`];
//! - that the readers the IVOA documents reach and those they do not are
//!   listed, [`IVOA_READERS_GATED`] and [`IVOA_READERS_UNGATED`];
//! - that each wrapped document gives its `n` Objects in turn, each dumped
//!   as its `.<k>.native` file, and then no Object;
//! - that each object row's `.native` Object, written in each setting,
//!   gives its `.<setting>.xml` file byte for byte, except for the cases of
//!   [`XML_EXACT_EXCLUDED`], and that what the port writes reads back to the
//!   Object;
//! - that every Native fixture written through an XmlChan in the NATIVE
//!   format reads back to an Object with the same Native dump, as
//!   `ast_tester/testchanroundtrip.c` checks for C, except for the fixtures
//!   of [`XML_ROUND_TRIP_EXCLUDED`].
//!
//! C writes the unset `RefCnt` and `Nobj` of the Object part at Full 1, the
//! counts of the C process that wrote the file; the port never writes them,
//! so their lines are dropped from each `.full1.xml` file before it is
//! compared, as `test_fixture_full_dump_oracle.rs` drops them from C's Full 1
//! Native text.
//!
//! Off Linux, `assert_corpus_text` lets a number differ by libm rounding,
//! but it splits a line on spaces, and in XML text a number is inside a
//! token such as `value="0.5"/>`, which never parses as a number.
//! The `.xml` comparisons are therefore byte-exact on every platform.
//! That is right for this corpus: every Object written is parsed from
//! `.native` text and written with the port's own formatting of numbers, so
//! no libm call is on the path from the numbers in one file to those in the
//! other.
//!
//! C ancestor: `ast_tester/check_xml_corpus.c`, which checks the C library
//! against the same files.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use quick_xml::Reader;
use quick_xml::events::Event;
use starlink_ast::error::AstResult;
use starlink_ast::{AnyObject, Channel, Full, NativeChannel, XmlChan, XmlFormat};

use super::common::native_round_trip::round_trip_native_fixtures;
use super::common::{
    LIBM_RTOL, assert_corpus_text, corpus_line_within, corpus_text_eq, error_text, native_dump,
    test_intra_transforms,
};
use super::test_xmlchan::write_xml;

/// Corpus cases the port cannot write byte for byte, compared canonically
/// instead, each with the reason: `(name, setting, why)`.
pub const XML_EXACT_EXCLUDED: &[(&str, &str, &str)] = &[];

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

/// The rows of `corpus.txt` whose readers are not ported yet, with the reason;
/// `pending_ivoa_rows_still_fail` fails when one starts passing.
/// Every reader is ported, so it is empty.
pub const XML_IVOA_PENDING: &[(&str, &str)] = &[];

/// The `ivoa` and IVOA `rejected` rows the port reads, but not as C does,
/// each with the divergence: the first differing line, expected and
/// actual. `excluded_ivoa_rows_still_differ` fails when one starts
/// passing.
/// Every row reads as C does, so it is empty.
pub const XML_IVOA_EXCLUDED: &[(&str, &str)] = &[];

/// The lines of an `ivoa` dump whose values the port computes as C does
/// through a step that amplifies libm rounding, so that off Linux x86_64,
/// where the corpus was captured, they differ from the capture by more than
/// [`corpus_text_eq`] allows: `(name, lines, rtol)`, the lines 1-based.
/// Each listed line is held exactly on Linux x86_64 and within `rtol`
/// elsewhere, and every other line of the dump as usual.
/// `licensed_ivoa_lines_still_need_their_tolerance` holds the list to what
/// it says.
pub const XML_IVOA_CORNER_LICENSED: &[(&str, &[usize], f64)] = &[(
    "teststc-eg4",
    // The X5 and X6 corners of the three Boxes that the AstroCoords Size2,
    // Resolution2 and PixSize2 give, moved to the centre of the
    // AstroCoordArea. A Box corner is found by offsetting from the new
    // centre along each axis by the geodesic half-length (C's GeoCorner,
    // box.c:838; geo_corner in regions/box_region.rs), with the axis
    // direction taken from a probe point 1e-4 of the half-length away,
    // 1e-10 rad for these Boxes. The SkyFrame offset makes the probe a
    // rotation axis, the normalised cross product of the two unit vectors,
    // so the 1e-16 rounding of the vectors is a relative error of 1e-6 in
    // the direction, and the 1e-6 rad moved along it lands the corner about
    // 1e-12 rad from where another libm puts it; a macOS run showed 2e-13.
    // The port matches C bit for bit on Linux x86_64. 1e-11 keeps a margin
    // over that bound and stays far below the 1e-6 a missing or extra step
    // would show.
    &[264, 265, 299, 300, 334, 335],
    1.0e-11,
)];

/// The STC-X readers whose element some `ivoa` document names, each with
/// that element name: `(reader, element)`.
///
/// The 29 readers here are named by a corpus document's text, and 28 of
/// them are reached by a read of an `ivoa` row.
/// `CoordScalarIntervalReader` is not: its element appears only inside a
/// `PixelSpace` element (`teststc-eg5.xml` and `jniast-m81kpno.xml`), which
/// no reader reads, so it is listed here only because the documents name
/// it; `a_coord_scalar_interval_from_eg5` in the crate's
/// `channel/xmlchan/ivoa/regions.rs` holds it.
///
/// `RegionReader` has no element of its own: it reads the shape inside a
/// `Region` element, which `StcRegionReader` reads, so `Region` stands for
/// both. `AstronTimeReader` reads a `TimeInstant`, `StartTime` or
/// `StopTime`; `StcMetadataReader` an `STCResourceProfile`,
/// `SearchLocation`, `CatalogEntryLocation`, `ObservationLocation` or
/// `ObservatoryLocation`.
pub const IVOA_READERS_GATED: &[(&str, &str)] = &[
    ("AllSkyReader", "AllSky"),
    ("AstroCoordAreaReader", "AstroCoordArea"),
    ("AstroCoordsReader", "AstroCoords"),
    ("AstroCoordSystemReader", "AstroCoordSystem"),
    ("AstronTimeReader", "TimeInstant"),
    ("BoxReader", "Box"),
    ("CircleReader", "Circle"),
    ("Coord2VecIntervalReader", "Coord2VecInterval"),
    ("CoordScalarIntervalReader", "CoordScalarInterval"),
    ("ObsDataLocationReader", "ObsDataLocation"),
    ("ObservatoryLocationReader", "ObservatoryLocation"),
    ("PolygonReader", "Polygon"),
    ("Position2DReader", "Position2D"),
    ("PositionIntervalReader", "PositionInterval"),
    ("RedshiftFrameReader", "RedshiftFrame"),
    ("RedshiftIntervalReader", "RedshiftInterval"),
    ("RedshiftReader", "Redshift"),
    ("RegionReader", "Region"),
    ("SpaceFrameReader", "SpaceFrame"),
    ("SpectralFrameReader", "SpectralFrame"),
    ("SpectralIntervalReader", "SpectralInterval"),
    ("SpectralReader", "Spectral"),
    ("StcMetadataReader", "STCResourceProfile"),
    ("StcRegionReader", "Region"),
    ("TimeFrameReader", "TimeFrame"),
    ("TimeIntervalReader", "TimeInterval"),
    ("TimeReader", "Time"),
    ("TimeScaleReader", "TimeScale"),
    ("VertexReader", "Vertex"),
];

/// The STC-X readers no `ivoa` row reaches, each with the element name
/// that would reach it and the document that would expose it:
/// `(reader, element, document)`.
/// They are ported from C and reviewed against it, and are gated once a
/// corpus row holds such a document.
pub const IVOA_READERS_UNGATED: &[(&str, &str, &str)] = &[
    (
        "ConstraintReader",
        "Constraint",
        "a Region whose shape is a Convex of Constraint elements",
    ),
    ("ConvexReader", "Convex", "a Region whose shape is a Convex"),
    (
        "Coord3VecIntervalReader",
        "Coord3VecInterval",
        "a PositionInterval of a 3-D position, a Coord3VecInterval",
    ),
    (
        "EllipseReader",
        "Ellipse",
        "a Region whose shape is an Ellipse",
    ),
    (
        "Error2PAReader",
        "Error2PA",
        "a Position2D whose error, resolution, size or pixel size is an Error2PA, \
         Resolution2PA, Size2PA or PixSize2PA with a PosAngle",
    ),
    (
        "IntersectionReader",
        "Intersection",
        "a Region whose shape is an Intersection",
    ),
    (
        "NegationReader",
        "Negation",
        "a Region whose shape is a Negation",
    ),
    (
        "PosAngleReader",
        "PosAngle",
        "an Ellipse, or an Error2PA-style element, with a PosAngle",
    ),
    (
        "SphereReader",
        "Sphere",
        "an AstroCoordArea holding a Sphere",
    ),
    ("UnionReader", "Union", "a Region whose shape is a Union"),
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
        c.config_mut().set_full(Full::Standard);
    }),
    ("full1", |c| {
        c.config_mut().set_indent(1);
        c.config_mut().set_comment(true);
        c.config_mut().set_full(Full::Maximum);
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

/// The starts of the lines of the live process counts C writes at Full 1.
const LIVE_COUNTS: [&str; 2] = ["<_attribute name=\"RefCnt\" ", "<_attribute name=\"Nobj\" "];

/// What a row of `corpus.txt` is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Object,
    Rejected,
    Wrapped,
    Ivoa,
}

/// One row of `corpus.txt`.
#[derive(Debug)]
struct Row {
    name: String,
    kind: Kind,
    skip: bool,
    strict: bool,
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
                strict: false,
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
                            "ivoa" => Kind::Ivoa,
                            _ => panic!("{name}: kind {value:?}"),
                        })
                    }
                    "skip" => row.skip = value == "1",
                    "strict" => row.strict = value == "1",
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
    if row.strict {
        chan.config_mut().set_strict(true);
    }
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

/// The directory of the `ivoa` rows' files.
fn ivoa_dir() -> PathBuf {
    corpus_dir().join("ivoa")
}

/// The reason `name` is in [`XML_IVOA_PENDING`], if it is.
fn ivoa_pending(name: &str) -> Option<&'static str> {
    XML_IVOA_PENDING
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, why)| *why)
}

/// The warnings of `chan` as `astWarnings` gives them: the text of each in
/// turn, each followed by a newline.
fn warning_lines(chan: &XmlChan) -> String {
    let Some(map) = chan.warnings() else {
        return String::new();
    };
    (1..=map.map_size())
        .map(|i| {
            let key = format!("Warning_{i}");
            let text = map
                .get_0c(&key)
                .unwrap_or_else(|e| panic!("{key}: {e}"))
                .unwrap_or_else(|| panic!("{key}: no value"));
            format!("{text}\n")
        })
        .collect()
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
    let mut ivoa = BTreeSet::new();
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
            Kind::Ivoa => {
                for ext in ["xml", "native", "warnings"] {
                    ivoa.insert(format!("{name}.{ext}"));
                }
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
    assert_eq!(file_names(&dir.join("ivoa")), ivoa);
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
        if ivoa_pending(&row.name).is_some() || ivoa_excluded(&row.name).is_some() {
            continue;
        }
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

/// The Object of an object row's `.native` file.
fn native_object(name: &str) -> AnyObject {
    let file = format!("{name}.native");
    NativeChannel::from_string(&read_file(&corpus_dir().join(&file)))
        .read()
        .unwrap_or_else(|e| panic!("{file}: {e}"))
        .unwrap_or_else(|| panic!("{file}: no Object"))
}

/// Whether a line of a `.full1.xml` file is one of C's live process counts.
fn is_live_count(line: &str) -> bool {
    LIVE_COUNTS.iter().any(|s| line.trim_start().starts_with(s))
}

/// The text of `.<setting>.xml` the port's text is compared with: the file
/// itself, without the lines of the live counts for `full1`.
fn expected_xml(name: &str, setting: &str) -> String {
    let text = read_file(&corpus_dir().join(format!("{name}.{setting}.xml")));
    if setting != "full1" {
        return text;
    }
    text.split_inclusive('\n')
        .filter(|l| !is_live_count(l))
        .collect()
}

/// The XML events of `text`, its lines joined as a read joins them, with
/// whitespace-only text dropped.
fn canonical_events(text: &str) -> Vec<Event<'static>> {
    let joined: String = text.lines().collect();
    let mut reader = Reader::from_str(&joined);
    let mut events = Vec::new();
    loop {
        match reader
            .read_event()
            .unwrap_or_else(|e| panic!("{e}: {joined}"))
        {
            Event::Eof => return events,
            Event::Text(t) if t.iter().all(u8::is_ascii_whitespace) => {}
            event => events.push(event.into_owned()),
        }
    }
}

/// The reason `(name, setting)` is in [`XML_EXACT_EXCLUDED`], if it is.
fn exact_excluded(name: &str, setting: &str) -> Option<&'static str> {
    XML_EXACT_EXCLUDED
        .iter()
        .find(|(n, s, _)| *n == name && *s == setting)
        .map(|(_, _, why)| *why)
}

#[test]
fn every_object_writes_as_its_xml_files() {
    for row in rows_of(Kind::Object) {
        let obj = native_object(&row.name);
        for (setting, configure) in SETTINGS {
            let what = format!("{}.{setting}.xml", row.name);
            let got = write_xml(&obj, configure);
            let want = expected_xml(&row.name, setting);
            if exact_excluded(&row.name, setting).is_some() {
                assert_eq!(canonical_events(&got), canonical_events(&want), "{what}");
            } else {
                assert_corpus_text(&got, &want, &what);
            }
        }
    }
}

#[test]
fn full1_files_hold_the_live_counts_the_comparison_drops() {
    let dir = corpus_dir();
    for row in rows_of(Kind::Object) {
        for (setting, _) in SETTINGS {
            let file = format!("{}.{setting}.xml", row.name);
            let text = read_file(&dir.join(&file));
            for start in LIVE_COUNTS {
                let held = text.lines().any(|l| l.trim_start().starts_with(start));
                assert_eq!(held, setting == "full1", "{file}: {start}");
            }
        }
    }
}

#[test]
fn relaxed_cases_still_differ() {
    let objects: BTreeSet<String> = rows_of(Kind::Object).into_iter().map(|r| r.name).collect();
    for (name, setting, why) in XML_EXACT_EXCLUDED {
        assert!(objects.contains(*name), "{name} is not an object row");
        assert!(!why.is_empty(), "{name}.{setting}: no reason");
        let (_, configure) = SETTINGS
            .into_iter()
            .find(|(s, _)| s == setting)
            .unwrap_or_else(|| panic!("{name}: no setting {setting}"));
        let got = write_xml(&native_object(name), configure);
        assert_ne!(
            got,
            expected_xml(name, setting),
            "{name}.{setting} now matches C; remove it from XML_EXACT_EXCLUDED"
        );
    }
}

#[test]
fn every_written_xml_reads_back_to_the_object() {
    let dir = corpus_dir();
    for row in rows_of(Kind::Object) {
        let want = read_file(&dir.join(format!("{}.native", row.name)));
        let obj = native_object(&row.name);
        for (setting, configure) in SETTINGS {
            let what = format!("{}.{setting}: the port's text", row.name);
            let xml = write_xml(&obj, configure);
            let got = dump_read(XmlChan::from_string(&xml).read(), &what);
            assert_corpus_text(&got, &want, &what);
        }
    }
}

/// The Native fixtures found, the Objects read from them, and the files at
/// which the Native Channel stops with an error.
const ROUND_TRIP_FILES: usize = 1109;
const ROUND_TRIP_OBJECTS: usize = 1109;
const ROUND_TRIP_UNREAD: usize = 0;

/// Round trips through an XmlChan in the NATIVE format known to fail, as
/// `(fixture, reason)`, each reason naming the failure C's round-trip test
/// lists for the same fixture.
/// C's test lists none, so the list is empty and
/// `excluded_xml_round_trips_still_differ` has nothing to check.
const XML_ROUND_TRIP_EXCLUDED: &[(&str, &str)] = &[];

/// Write `obj` through an XmlChan in the NATIVE format and read it back
/// through another, as C's round-trip test does.
fn through_xml(obj: &AnyObject) -> AstResult<Option<AnyObject>> {
    let mut writer = XmlChan::with_string_sink();
    writer.set_xml_format(XmlFormat::Native);
    assert_eq!(writer.write(obj)?, 1);
    let mut reader = XmlChan::from_string(&writer.into_string());
    reader.set_xml_format(XmlFormat::Native);
    for t in test_intra_transforms() {
        reader.register_intra(t)?;
    }
    reader.read()
}

/// Every Object of the Native fixtures written through an XmlChan in the
/// NATIVE format reads back to an Object with the same Native dump, as in
/// `ast_tester/testchanroundtrip.c`.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn every_native_fixture_round_trips_through_xml() {
    let result = round_trip_native_fixtures(through_xml);
    let failures: Vec<String> = result
        .failures
        .iter()
        .filter(|(file, _, _)| !XML_ROUND_TRIP_EXCLUDED.iter().any(|(f, _)| f == file))
        .map(|(file, index, what)| format!("{file}: Object {index}:\n{what}"))
        .collect();
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
    let unread: Vec<String> = result
        .unread
        .iter()
        .map(|(file, err)| format!("{file}: {err}"))
        .collect();
    assert_eq!(
        (result.files, result.objects, result.unread.len()),
        (ROUND_TRIP_FILES, ROUND_TRIP_OBJECTS, ROUND_TRIP_UNREAD),
        "unread:\n{}",
        unread.join("\n")
    );
    assert_eq!(result.compared, ROUND_TRIP_OBJECTS);
}

/// Each round trip of [`XML_ROUND_TRIP_EXCLUDED`] still fails.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn excluded_xml_round_trips_still_differ() {
    if XML_ROUND_TRIP_EXCLUDED.is_empty() {
        return;
    }
    let result = round_trip_native_fixtures(through_xml);
    for (file, reason) in XML_ROUND_TRIP_EXCLUDED {
        assert!(
            result.failures.iter().any(|(f, _, _)| f == file),
            "{file} now round-trips; remove it from XML_ROUND_TRIP_EXCLUDED ({reason})"
        );
    }
}

/// A short account of how `got` differs from `want`: the numbers of the
/// lines that fail [`line_eq`], so a line differing only within libm
/// rounding off Linux x86_64, or within its licence, is passed over, with up
/// to three lines of each around the first, and the line counts.
fn short_diff(got: &str, want: &str, licensed: Option<(&[usize], f64)>) -> String {
    let (g, w): (Vec<&str>, Vec<&str>) = (got.split('\n').collect(), want.split('\n').collect());
    let failing: Vec<usize> = g
        .iter()
        .zip(&w)
        .enumerate()
        .filter(|(i, (a, b))| !line_eq(i + 1, a, b, licensed))
        .map(|(i, _)| i)
        .collect();
    let first = failing.first().copied().unwrap_or(g.len().min(w.len()));
    let around = |lines: &[&str]| -> String {
        let lo = first.saturating_sub(3);
        let hi = (first + 4).min(lines.len());
        (lo..hi)
            .map(|i| {
                let mark = if i == first { '>' } else { ' ' };
                format!("{mark}{:5}: {}\n", i + 1, lines[i])
            })
            .collect()
    };
    format!(
        "differences at lines {} ({} lines expected, {} got)\n--- expected\n{}--- got\n{}",
        if failing.is_empty() {
            "beyond the shorter text".to_string()
        } else {
            failing
                .iter()
                .map(|i| (i + 1).to_string())
                .collect::<Vec<_>>()
                .join(", ")
        },
        w.len(),
        g.len(),
        around(&w),
        around(&g)
    )
}

/// What reading an `ivoa` row gives, each check of it separately: the dump
/// of the first Object, and whether the warnings and the second read are
/// as its files say.
struct IvoaRead {
    /// The Native dump of the Object the first read gives.
    dump: String,
    /// The comparison of the warnings with the `.warnings` file.
    warnings: Result<(), String>,
    /// Whether the second read gives no Object.
    second_read: Result<(), String>,
}

/// Read an `ivoa` row: the first read, which must give an Object, its dump,
/// the comparison of the warnings with the `.warnings` file, and the
/// second read, which must give no Object.
/// Each message names the row and the check, with the expected and actual
/// texts.
fn read_ivoa_row(row: &Row) -> Result<IvoaRead, String> {
    let name = &row.name;
    let dir = ivoa_dir();
    let xml = read_file(&dir.join(format!("{name}.xml")));
    let mut chan = chan_for(row, &xml);
    let obj = chan
        .read()
        .map_err(|e| format!("{name}: first read: {e}"))?
        .ok_or_else(|| format!("{name}: first read: no Object"))?;
    let dump = native_dump(&obj).map_err(|e| format!("{name}: dump: {e}"))?;
    let got = warning_lines(&chan);
    let want = read_file(&dir.join(format!("{name}.warnings")));
    let warnings = if got == want {
        Ok(())
    } else {
        Err(format!(
            "{name}: the warnings differ from {name}.warnings\n--- expected\n{want}--- got\n{got}"
        ))
    };
    let second_read = match chan.read() {
        Ok(None) => Ok(()),
        Ok(Some(obj)) => Err(format!(
            "{name}: second read: an Object past the first: {obj:?}"
        )),
        Err(e) => Err(format!("{name}: second read: {e}")),
    };
    Ok(IvoaRead {
        dump,
        warnings,
        second_read,
    })
}

/// Check an `ivoa` row against its expectation files: the first read gives
/// an Object whose dump is the `.native` file, the warnings are the
/// `.warnings` file, and the second read gives no Object.
/// The error names the row and the first mismatch, with the expected and
/// actual texts.
fn check_ivoa_row(row: &Row) -> Result<(), String> {
    let name = &row.name;
    let read = read_ivoa_row(row)?;
    let want = read_file(&ivoa_dir().join(format!("{name}.native")));
    let licensed = ivoa_licensed(name);
    if !dump_eq(&read.dump, &want, licensed) {
        return Err(format!(
            "{name}: the dump differs from {name}.native: {}",
            short_diff(&read.dump, &want, licensed)
        ));
    }
    read.warnings?;
    read.second_read
}

/// The licensed lines of `name` and their tolerance, if it is in
/// [`XML_IVOA_CORNER_LICENSED`].
fn ivoa_licensed(name: &str) -> Option<(&'static [usize], f64)> {
    XML_IVOA_CORNER_LICENSED
        .iter()
        .find(|(n, _, _)| *n == name)
        .map(|(_, lines, rtol)| (*lines, *rtol))
}

/// Whether line `n`, 1-based, of a dump matches the `.native` text:
/// [`corpus_text_eq`], or [`corpus_line_within`] the tolerance `licensed`
/// gives when it names the line.
fn line_eq(n: usize, got: &str, want: &str, licensed: Option<(&[usize], f64)>) -> bool {
    corpus_text_eq(got, want)
        || licensed
            .is_some_and(|(lines, rtol)| lines.contains(&n) && corpus_line_within(got, want, rtol))
}

/// Whether a dump matches its `.native` text: the same number of lines,
/// each as [`line_eq`] says.
fn dump_eq(got: &str, want: &str, licensed: Option<(&[usize], f64)>) -> bool {
    let (g, w): (Vec<&str>, Vec<&str>) = (got.split('\n').collect(), want.split('\n').collect());
    g.len() == w.len()
        && g.iter()
            .zip(&w)
            .enumerate()
            .all(|(i, (a, b))| line_eq(i + 1, a, b, licensed))
}

/// Each licensed line is a PointSet value line of an `ivoa` row that is
/// held, its tolerance is wider than libm rounding's, and off Linux x86_64
/// at least one of the lines needs it, so a licence that is no longer needed
/// is noticed where it applies. On Linux x86_64 the lines are held exactly,
/// so there is nothing more to check there.
#[test]
fn licensed_ivoa_lines_still_need_their_tolerance() {
    let ivoa: BTreeSet<String> = rows_of(Kind::Ivoa).into_iter().map(|r| r.name).collect();
    for (name, lines, rtol) in XML_IVOA_CORNER_LICENSED {
        assert!(ivoa.contains(*name), "{name} is not an ivoa row");
        assert!(
            ivoa_pending(name).is_none() && ivoa_excluded(name).is_none(),
            "{name} is pending or excluded, so no line of it is held"
        );
        assert!(!lines.is_empty(), "{name}: no lines");
        assert!(
            *rtol > LIBM_RTOL,
            "{name}: the tolerance is not wider than libm rounding's"
        );
        let want = read_file(&ivoa_dir().join(format!("{name}.native")));
        let w: Vec<&str> = want.split('\n').collect();
        for &n in *lines {
            let line = w
                .get(n - 1)
                .unwrap_or_else(|| panic!("{name}: no line {n}"));
            assert!(
                point_key(line).is_some(),
                "{name}: line {n} is not a PointSet value line: {line}"
            );
        }
        if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            continue;
        }
        let row = rows().into_iter().find(|r| r.name == *name).unwrap();
        let read = read_ivoa_row(&row).unwrap_or_else(|e| panic!("{e}"));
        let g: Vec<&str> = read.dump.split('\n').collect();
        assert_eq!(
            g.len(),
            w.len(),
            "{name}: the dump has a different number of lines"
        );
        assert!(
            lines.iter().any(|&n| !corpus_text_eq(g[n - 1], w[n - 1])),
            "{name}: every licensed line is within libm rounding here; remove it from \
             XML_IVOA_CORNER_LICENSED"
        );
    }
}

/// Check an IVOA `rejected` row: the read fails with the code and message
/// of its `.error` file.
fn check_rejected_row(row: &Row) -> Result<(), String> {
    let name = &row.name;
    let dir = corpus_dir().join("rejected");
    let xml = read_file(&dir.join(format!("{name}.xml")));
    let want = read_file(&dir.join(format!("{name}.error")));
    let got = match chan_for(row, &xml).read() {
        Err(err) => error_text(&err),
        Ok(obj) => format!("an Object: {obj:?}\n"),
    };
    if got == want {
        Ok(())
    } else {
        Err(format!(
            "{name}: the read does not fail as {name}.error says\n--- expected\n{want}--- got\n{got}"
        ))
    }
}

/// The reason `name` is in [`XML_IVOA_EXCLUDED`], if it is.
fn ivoa_excluded(name: &str) -> Option<&'static str> {
    XML_IVOA_EXCLUDED
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, why)| *why)
}

#[test]
fn every_ivoa_document_reads_to_its_dump_and_warnings() {
    let failures: Vec<String> = rows_of(Kind::Ivoa)
        .iter()
        .filter(|row| ivoa_pending(&row.name).is_none() && ivoa_excluded(&row.name).is_none())
        .filter_map(|row| check_ivoa_row(row).err())
        .collect();
    assert!(
        failures.is_empty(),
        "{} ivoa rows fail:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn pending_ivoa_rows_still_fail() {
    let ivoa: BTreeSet<String> = rows_of(Kind::Ivoa).into_iter().map(|r| r.name).collect();
    let rejected: BTreeSet<String> = rows_of(Kind::Rejected)
        .into_iter()
        .map(|r| r.name)
        .collect();
    for (name, why) in XML_IVOA_PENDING {
        assert!(!why.is_empty(), "{name}: no reason");
        let row = rows().into_iter().find(|r| r.name == *name).unwrap();
        if ivoa.contains(*name) {
            assert!(
                check_ivoa_row(&row).is_err(),
                "{name} now reads; remove it from XML_IVOA_PENDING"
            );
        } else {
            assert!(rejected.contains(*name), "{name} is in no pending kind");
            let dir = corpus_dir().join("rejected");
            let xml = read_file(&dir.join(format!("{name}.xml")));
            let want = read_file(&dir.join(format!("{name}.error")));
            let got = match chan_for(&row, &xml).read() {
                Err(err) => error_text(&err),
                Ok(_) => String::new(),
            };
            assert_ne!(
                got, want,
                "{name} now fails as C does; remove it from XML_IVOA_PENDING"
            );
        }
    }
}

/// The lines of the `.native` dump of an excluded `ivoa` row that its
/// reason accounts for, 1-based, for the reasons that have them.
/// No reason has them while [`XML_IVOA_EXCLUDED`] is empty.
fn excused_lines(_why: &str) -> Option<&'static [usize]> {
    None
}

/// The key of a PointSet value line of a dump, `X<n>`, if the line is one.
fn point_key(line: &str) -> Option<&str> {
    let key = line.trim_start().split(' ').next()?;
    (key.starts_with('X') && key[1..].parse::<usize>().is_ok()).then_some(key)
}

/// Check that an excluded `ivoa` row still differs, and only as its reason
/// says: its warnings and second read are as its files say, and its dump
/// differs from the `.native` file on at least one line and only on the
/// PointSet value lines its reason names, each holding the same value key.
fn check_excluded_ivoa_row(row: &Row, why: &str) -> Result<(), String> {
    let name = &row.name;
    let excused =
        excused_lines(why).ok_or_else(|| format!("{name}: no excused lines for its reason"))?;
    let read = read_ivoa_row(row)?;
    read.warnings?;
    read.second_read?;
    let want = read_file(&ivoa_dir().join(format!("{name}.native")));
    let licensed = ivoa_licensed(name);
    if dump_eq(&read.dump, &want, licensed) {
        return Err(format!(
            "{name} now reads as C does; remove it from XML_IVOA_EXCLUDED"
        ));
    }
    let (g, w): (Vec<&str>, Vec<&str>) =
        (read.dump.split('\n').collect(), want.split('\n').collect());
    if g.len() != w.len() {
        return Err(format!(
            "{name}: dump: {} lines expected, {} got: {}",
            w.len(),
            g.len(),
            short_diff(&read.dump, &want, licensed)
        ));
    }
    for (i, (gl, wl)) in g.iter().zip(&w).enumerate() {
        if line_eq(i + 1, gl, wl, licensed) {
            continue;
        }
        let line = i + 1;
        let keyed = point_key(wl).is_some() && point_key(wl) == point_key(gl);
        if !excused.contains(&line) || !keyed {
            return Err(format!(
                "{name}: dump: line {line} differs, which the reason does not account for\n\
                 --- expected\n{wl}\n--- got\n{gl}"
            ));
        }
    }
    Ok(())
}

#[test]
fn excluded_ivoa_rows_still_differ() {
    let ivoa: BTreeSet<String> = rows_of(Kind::Ivoa).into_iter().map(|r| r.name).collect();
    let rejected: BTreeSet<String> = rows_of(Kind::Rejected)
        .into_iter()
        .map(|r| r.name)
        .collect();
    for (name, why) in XML_IVOA_EXCLUDED {
        assert!(!why.is_empty(), "{name}: no reason");
        let row = rows().into_iter().find(|r| r.name == *name).unwrap();
        if ivoa.contains(*name) {
            if let Err(e) = check_excluded_ivoa_row(&row, why) {
                panic!("{e}");
            }
        } else {
            assert!(rejected.contains(*name), "{name} is in no IVOA kind");
            assert!(
                check_rejected_row(&row).is_err(),
                "{name} now fails as C does; remove it from XML_IVOA_EXCLUDED"
            );
        }
    }
}

/// The local names of the elements of an XML document.
fn element_names(xml: &str) -> BTreeSet<String> {
    let mut reader = Reader::from_str(xml);
    let mut names = BTreeSet::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) => {
                names.insert(String::from_utf8(e.local_name().as_ref().to_vec()).unwrap());
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(e) => panic!("{e}"),
        }
    }
    names
}

/// A text-level proxy for which STC-X readers the `ivoa` rows reach: each
/// STC-X element name reaches one reader, so a reader is reached when its
/// element is named in some `ivoa/*.xml` document.
/// Every element of [`IVOA_READERS_UNGATED`] appears in none of them, and
/// every element of [`IVOA_READERS_GATED`] in at least one; the two lists
/// name C's 39 readers, each once.
#[test]
fn ungated_readers_have_no_document_and_gated_readers_have_one() {
    let dir = ivoa_dir();
    let mut named = BTreeSet::new();
    for row in rows_of(Kind::Ivoa) {
        named.extend(element_names(&read_file(
            &dir.join(format!("{}.xml", row.name)),
        )));
    }
    for (reader, element, document) in IVOA_READERS_UNGATED {
        assert!(!document.is_empty(), "{reader}: no document");
        assert!(
            !named.contains(*element),
            "{reader}: an ivoa row names <{element}>; move it to IVOA_READERS_GATED"
        );
    }
    for (reader, element) in IVOA_READERS_GATED {
        assert!(
            named.contains(*element),
            "{reader}: no ivoa row names <{element}>; move it to IVOA_READERS_UNGATED"
        );
    }
    let readers: Vec<&str> = IVOA_READERS_GATED
        .iter()
        .map(|(r, _)| *r)
        .chain(IVOA_READERS_UNGATED.iter().map(|(r, _, _)| *r))
        .collect();
    let unique: BTreeSet<&str> = readers.iter().copied().collect();
    assert_eq!(unique.len(), readers.len(), "a reader is named twice");
    assert_eq!(readers.len(), 39, "C has 39 readers");
}
