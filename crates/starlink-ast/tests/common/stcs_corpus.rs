// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The rows of `corpus.txt` and the lists of documents the comparisons name,
//! shared by the corpus test and the C Moc oracle test.

use std::fs;
use std::path::{Path, PathBuf};

use starlink_ast::regions::Region;
use starlink_ast::{Channel, StcsChan};

/// The `stcs=yes` documents whose area does not read to a Region, each with
/// the reason; every other `stcs=yes` document must read to one, so that no
/// row leaves the center-rule comparison unnoticed.
pub const NOT_A_REGION: &[(&str, &str)] = &[
    (
        "circle-unit-m",
        "the reader rejects a spherical frame in metres",
    ),
    (
        "position-interval-unit-m",
        "the reader rejects a spherical frame in metres",
    ),
    ("convex", "the reader does not support a Convex"),
    ("box-cart1", "the reader rejects a space frame of one axis"),
    (
        "box-cart3",
        "the reader rejects a space frame of three axes",
    ),
    (
        "box-missing-bsize",
        "the reader rejects a Box with one size",
    ),
    (
        "polygon-odd-vertex",
        "the reader rejects a Polygon with an odd number of values",
    ),
    (
        "ellipse-missing-angle",
        "the reader rejects an Ellipse with no position angle",
    ),
    (
        "intersection-one-region",
        "the reader rejects an Intersection of one region",
    ),
    (
        "time-identifier",
        "a time position alone; with StcsArea alone the read gives no object",
    ),
    (
        "time-error-range",
        "a time position alone; with StcsArea alone the read gives no object",
    ),
    (
        "spectral-moon",
        "a spectral position alone; with StcsArea alone the read gives no object",
    ),
    (
        "redshift-error-range",
        "a redshift position alone; with StcsArea alone the read gives no object",
    ),
    (
        "spectral-error-range",
        "a spectral position alone; with StcsArea alone the read gives no object",
    ),
];

/// The `stcs=yes` documents whose area reads to a Region that neither AST nor
/// the oracle takes for an area of the sky, each with the reason; any other
/// document AST makes no Moc of fails the comparison.
pub const NOT_A_SKY_AREA: &[(&str, &str)] = &[
    (
        "time-spectral",
        "a time interval with spectral coordinates and no space sub-phrase",
    ),
    (
        "spectral-interval",
        "a spectral interval and no space sub-phrase",
    ),
    (
        "redshift-interval",
        "an optical velocity interval and no space sub-phrase",
    ),
    (
        "time-jd",
        "a time interval in Julian dates and no space sub-phrase",
    ),
    (
        "geo-c",
        "the space sub-phrase is in the GEO_C frame, which the oracle does not model",
    ),
    (
        "redshift-radio",
        "a radio redshift interval and no space sub-phrase",
    ),
    (
        "redshift-relativistic",
        "a relativistic redshift interval and no space sub-phrase",
    ),
    (
        "box-cart2-units",
        "a Box in the CART2 frame, which the oracle does not model as a sky frame",
    ),
    (
        "ellipse-cart2",
        "an Ellipse in the CART2 frame, which the oracle does not model as a sky frame",
    ),
];

/// The documents whose Moc is not the center-rule oracle's cells, each with
/// a diagnosis.
///
/// The AllSky documents are those of `CDS_MOC_EXCLUDED`, whose Moc C makes
/// empty; the PointList is a Region with no area.
pub const CENTER_RULE_EXCLUDED: &[(&str, &str)] = &[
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

/// One row of `corpus.txt`.
#[derive(Debug)]
pub struct Document {
    /// The name of the document, `<name>.stcs`.
    pub name: String,
    /// The order of the MOC compared with the CDS MOC, if one is.
    pub moc_order: Option<u8>,
    /// Whether the `stc-s` crate parses the document, or `None` for a row
    /// with `stcs=-`, which the crate has not checked yet.
    pub stcs_crate: Option<bool>,
    /// Whether the document is also written with Indent set at the default
    /// StcsLength, as `<name>.out-indent`.
    pub indent: bool,
}

/// The corpus directory.
pub fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stcs")
}

/// The file of document `name` with extension `ext`.
pub fn file(name: &str, ext: &str) -> PathBuf {
    corpus_dir().join(format!("{name}.{ext}"))
}

/// The text of document `name`.
pub fn text_of(name: &str) -> String {
    fs::read_to_string(file(name, "stcs")).unwrap_or_else(|e| panic!("{name}.stcs: {e}"))
}

/// The Region document `name` reads to with StcsArea set and StcsCoords
/// and StcsProps clear.
///
/// # Panics
///
/// If the read fails or gives no Region, naming the document.
pub fn sky_region(name: &str) -> Box<dyn Region> {
    let mut chan = StcsChan::from_string(&text_of(name));
    chan.set_stcs_area(true);
    chan.set_stcs_coords(false);
    chan.set_stcs_props(false);
    match chan.read() {
        Ok(Some(obj)) if obj.as_region().is_some() => obj.into_region().expect("a Region"),
        Ok(Some(obj)) => {
            let what = format!("{obj:?}");
            let variant = what.split(['(', ' ', '{']).next().unwrap_or("");
            panic!("{name}: the read gives a {variant}, not a Region")
        }
        Ok(None) => panic!("{name}: the read gives no object"),
        Err(e) => panic!("{name}: the read fails: {e}"),
    }
}

/// The rows of `corpus.txt`.
pub fn documents() -> Vec<Document> {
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
                    "yes" => Some(true),
                    "no" => Some(false),
                    "-" => None,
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
