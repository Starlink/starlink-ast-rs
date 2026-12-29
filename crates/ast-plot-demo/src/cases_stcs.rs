// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The STC-S case group: the documents of the STC-S corpus, read to their sky Regions.
//!
//! The corpus (`corpus.txt` and its documents under `tests/fixtures/stcs`) is the list.
//! No document is typed in by hand here, so the demo and the C-verified fixtures cannot drift apart.

use starlink_ast::error::AstResult;
use starlink_ast::frames::{SkyFrame, SkySystem};
use starlink_ast::regions::{DynRegion, PickedAxes, pick_axes_region};
use starlink_ast::{Channel, ReportLevel, StcsChan};

/// The corpus listing, one row per document.
const CORPUS: &str = include_str!("../../starlink-ast/tests/fixtures/stcs/corpus.txt");

/// The STC-S documents, by corpus name.
pub(crate) const DOCUMENTS: [(&str, &str); 54] = [
    (
        "adass2010-figure1-nobox",
        include_str!("../../starlink-ast/tests/fixtures/stcs/adass2010-figure1-nobox.stcs"),
    ),
    (
        "adass2010-figure1",
        include_str!("../../starlink-ast/tests/fixtures/stcs/adass2010-figure1.stcs"),
    ),
    (
        "allsky-fillfactor",
        include_str!("../../starlink-ast/tests/fixtures/stcs/allsky-fillfactor.stcs"),
    ),
    (
        "allsky",
        include_str!("../../starlink-ast/tests/fixtures/stcs/allsky.stcs"),
    ),
    (
        "box-cart1",
        include_str!("../../starlink-ast/tests/fixtures/stcs/box-cart1.stcs"),
    ),
    (
        "box-cart2-units",
        include_str!("../../starlink-ast/tests/fixtures/stcs/box-cart2-units.stcs"),
    ),
    (
        "box-cart3",
        include_str!("../../starlink-ast/tests/fixtures/stcs/box-cart3.stcs"),
    ),
    (
        "box-missing-bsize",
        include_str!("../../starlink-ast/tests/fixtures/stcs/box-missing-bsize.stcs"),
    ),
    (
        "circle-arcsec",
        include_str!("../../starlink-ast/tests/fixtures/stcs/circle-arcsec.stcs"),
    ),
    (
        "circle-error-range",
        include_str!("../../starlink-ast/tests/fixtures/stcs/circle-error-range.stcs"),
    ),
    (
        "circle-position-error",
        include_str!("../../starlink-ast/tests/fixtures/stcs/circle-position-error.stcs"),
    ),
    (
        "circle-unit-m",
        include_str!("../../starlink-ast/tests/fixtures/stcs/circle-unit-m.stcs"),
    ),
    (
        "compound-union",
        include_str!("../../starlink-ast/tests/fixtures/stcs/compound-union.stcs"),
    ),
    (
        "compound-with-time",
        include_str!("../../starlink-ast/tests/fixtures/stcs/compound-with-time.stcs"),
    ),
    (
        "convex",
        include_str!("../../starlink-ast/tests/fixtures/stcs/convex.stcs"),
    ),
    (
        "difference",
        include_str!("../../starlink-ast/tests/fixtures/stcs/difference.stcs"),
    ),
    (
        "ellipse-cart2",
        include_str!("../../starlink-ast/tests/fixtures/stcs/ellipse-cart2.stcs"),
    ),
    (
        "ellipse-missing-angle",
        include_str!("../../starlink-ast/tests/fixtures/stcs/ellipse-missing-angle.stcs"),
    ),
    (
        "ellipse",
        include_str!("../../starlink-ast/tests/fixtures/stcs/ellipse.stcs"),
    ),
    (
        "fred-unknown-word",
        include_str!("../../starlink-ast/tests/fixtures/stcs/fred-unknown-word.stcs"),
    ),
    (
        "geo-c",
        include_str!("../../starlink-ast/tests/fixtures/stcs/geo-c.stcs"),
    ),
    (
        "intersection-not",
        include_str!("../../starlink-ast/tests/fixtures/stcs/intersection-not.stcs"),
    ),
    (
        "intersection-one-region",
        include_str!("../../starlink-ast/tests/fixtures/stcs/intersection-one-region.stcs"),
    ),
    (
        "misspelt-keyword",
        include_str!("../../starlink-ast/tests/fixtures/stcs/misspelt-keyword.stcs"),
    ),
    (
        "nested-intersection-difference",
        include_str!("../../starlink-ast/tests/fixtures/stcs/nested-intersection-difference.stcs"),
    ),
    (
        "not",
        include_str!("../../starlink-ast/tests/fixtures/stcs/not.stcs"),
    ),
    (
        "not-two-regions",
        include_str!("../../starlink-ast/tests/fixtures/stcs/not-two-regions.stcs"),
    ),
    (
        "polygon-odd-vertex",
        include_str!("../../starlink-ast/tests/fixtures/stcs/polygon-odd-vertex.stcs"),
    ),
    (
        "polygon",
        include_str!("../../starlink-ast/tests/fixtures/stcs/polygon.stcs"),
    ),
    (
        "position-interval-fillfactor",
        include_str!("../../starlink-ast/tests/fixtures/stcs/position-interval-fillfactor.stcs"),
    ),
    (
        "position-interval",
        include_str!("../../starlink-ast/tests/fixtures/stcs/position-interval.stcs"),
    ),
    (
        "position-interval-unit-m",
        include_str!("../../starlink-ast/tests/fixtures/stcs/position-interval-unit-m.stcs"),
    ),
    (
        "position",
        include_str!("../../starlink-ast/tests/fixtures/stcs/position.stcs"),
    ),
    (
        "redshift-error-range",
        include_str!("../../starlink-ast/tests/fixtures/stcs/redshift-error-range.stcs"),
    ),
    (
        "redshift-interval",
        include_str!("../../starlink-ast/tests/fixtures/stcs/redshift-interval.stcs"),
    ),
    (
        "redshift-radio",
        include_str!("../../starlink-ast/tests/fixtures/stcs/redshift-radio.stcs"),
    ),
    (
        "redshift-relativistic",
        include_str!("../../starlink-ast/tests/fixtures/stcs/redshift-relativistic.stcs"),
    ),
    (
        "redshift-unit-hz",
        include_str!("../../starlink-ast/tests/fixtures/stcs/redshift-unit-hz.stcs"),
    ),
    (
        "spectral-error-range",
        include_str!("../../starlink-ast/tests/fixtures/stcs/spectral-error-range.stcs"),
    ),
    (
        "spectral-interval",
        include_str!("../../starlink-ast/tests/fixtures/stcs/spectral-interval.stcs"),
    ),
    (
        "spectral-moon",
        include_str!("../../starlink-ast/tests/fixtures/stcs/spectral-moon.stcs"),
    ),
    (
        "stcs-ex1",
        include_str!("../../starlink-ast/tests/fixtures/stcs/stcs-ex1.stcs"),
    ),
    (
        "teb-timescale",
        include_str!("../../starlink-ast/tests/fixtures/stcs/teb-timescale.stcs"),
    ),
    (
        "time-error-range",
        include_str!("../../starlink-ast/tests/fixtures/stcs/time-error-range.stcs"),
    ),
    (
        "time-identifier",
        include_str!("../../starlink-ast/tests/fixtures/stcs/time-identifier.stcs"),
    ),
    (
        "timeinterval-allsky",
        include_str!("../../starlink-ast/tests/fixtures/stcs/timeinterval-allsky.stcs"),
    ),
    (
        "timeinterval-unit-m",
        include_str!("../../starlink-ast/tests/fixtures/stcs/timeinterval-unit-m.stcs"),
    ),
    (
        "time-jd",
        include_str!("../../starlink-ast/tests/fixtures/stcs/time-jd.stcs"),
    ),
    (
        "time-spectral",
        include_str!("../../starlink-ast/tests/fixtures/stcs/time-spectral.stcs"),
    ),
    (
        "two-axis-box",
        include_str!("../../starlink-ast/tests/fixtures/stcs/two-axis-box.stcs"),
    ),
    (
        "union-allsky",
        include_str!("../../starlink-ast/tests/fixtures/stcs/union-allsky.stcs"),
    ),
    (
        "union-no-opening",
        include_str!("../../starlink-ast/tests/fixtures/stcs/union-no-opening.stcs"),
    ),
    (
        "union-not-a-region",
        include_str!("../../starlink-ast/tests/fixtures/stcs/union-not-a-region.stcs"),
    ),
    (
        "velocity-interval",
        include_str!("../../starlink-ast/tests/fixtures/stcs/velocity-interval.stcs"),
    ),
];

/// The CDS overlap MOC texts, by corpus name: the cells the region touches.
const MOCS: [(&str, &str); 20] = [
    (
        "adass2010-figure1-nobox",
        include_str!("../../starlink-ast/tests/fixtures/stcs/adass2010-figure1-nobox.moc"),
    ),
    (
        "allsky-fillfactor",
        include_str!("../../starlink-ast/tests/fixtures/stcs/allsky-fillfactor.moc"),
    ),
    (
        "allsky",
        include_str!("../../starlink-ast/tests/fixtures/stcs/allsky.moc"),
    ),
    (
        "circle-error-range",
        include_str!("../../starlink-ast/tests/fixtures/stcs/circle-error-range.moc"),
    ),
    (
        "circle-position-error",
        include_str!("../../starlink-ast/tests/fixtures/stcs/circle-position-error.moc"),
    ),
    (
        "compound-with-time",
        include_str!("../../starlink-ast/tests/fixtures/stcs/compound-with-time.moc"),
    ),
    (
        "difference",
        include_str!("../../starlink-ast/tests/fixtures/stcs/difference.moc"),
    ),
    (
        "ellipse",
        include_str!("../../starlink-ast/tests/fixtures/stcs/ellipse.moc"),
    ),
    (
        "intersection-not",
        include_str!("../../starlink-ast/tests/fixtures/stcs/intersection-not.moc"),
    ),
    (
        "misspelt-keyword",
        include_str!("../../starlink-ast/tests/fixtures/stcs/misspelt-keyword.moc"),
    ),
    (
        "not",
        include_str!("../../starlink-ast/tests/fixtures/stcs/not.moc"),
    ),
    (
        "polygon",
        include_str!("../../starlink-ast/tests/fixtures/stcs/polygon.moc"),
    ),
    (
        "position-interval-fillfactor",
        include_str!("../../starlink-ast/tests/fixtures/stcs/position-interval-fillfactor.moc"),
    ),
    (
        "position-interval",
        include_str!("../../starlink-ast/tests/fixtures/stcs/position-interval.moc"),
    ),
    (
        "stcs-ex1",
        include_str!("../../starlink-ast/tests/fixtures/stcs/stcs-ex1.moc"),
    ),
    (
        "teb-timescale",
        include_str!("../../starlink-ast/tests/fixtures/stcs/teb-timescale.moc"),
    ),
    (
        "timeinterval-allsky",
        include_str!("../../starlink-ast/tests/fixtures/stcs/timeinterval-allsky.moc"),
    ),
    (
        "two-axis-box",
        include_str!("../../starlink-ast/tests/fixtures/stcs/two-axis-box.moc"),
    ),
    (
        "union-allsky",
        include_str!("../../starlink-ast/tests/fixtures/stcs/union-allsky.moc"),
    ),
    (
        "velocity-interval",
        include_str!("../../starlink-ast/tests/fixtures/stcs/velocity-interval.moc"),
    ),
];

/// The CDS full-in MOC texts, by corpus name: the cells wholly inside the region.
const FULLIN_MOCS: [(&str, &str); 20] = [
    (
        "adass2010-figure1-nobox",
        include_str!("../../starlink-ast/tests/fixtures/stcs/adass2010-figure1-nobox.fullin.moc"),
    ),
    (
        "allsky-fillfactor",
        include_str!("../../starlink-ast/tests/fixtures/stcs/allsky-fillfactor.fullin.moc"),
    ),
    (
        "allsky",
        include_str!("../../starlink-ast/tests/fixtures/stcs/allsky.fullin.moc"),
    ),
    (
        "circle-error-range",
        include_str!("../../starlink-ast/tests/fixtures/stcs/circle-error-range.fullin.moc"),
    ),
    (
        "circle-position-error",
        include_str!("../../starlink-ast/tests/fixtures/stcs/circle-position-error.fullin.moc"),
    ),
    (
        "compound-with-time",
        include_str!("../../starlink-ast/tests/fixtures/stcs/compound-with-time.fullin.moc"),
    ),
    (
        "difference",
        include_str!("../../starlink-ast/tests/fixtures/stcs/difference.fullin.moc"),
    ),
    (
        "ellipse",
        include_str!("../../starlink-ast/tests/fixtures/stcs/ellipse.fullin.moc"),
    ),
    (
        "intersection-not",
        include_str!("../../starlink-ast/tests/fixtures/stcs/intersection-not.fullin.moc"),
    ),
    (
        "misspelt-keyword",
        include_str!("../../starlink-ast/tests/fixtures/stcs/misspelt-keyword.fullin.moc"),
    ),
    (
        "not",
        include_str!("../../starlink-ast/tests/fixtures/stcs/not.fullin.moc"),
    ),
    (
        "polygon",
        include_str!("../../starlink-ast/tests/fixtures/stcs/polygon.fullin.moc"),
    ),
    (
        "position-interval-fillfactor",
        include_str!(
            "../../starlink-ast/tests/fixtures/stcs/position-interval-fillfactor.fullin.moc"
        ),
    ),
    (
        "position-interval",
        include_str!("../../starlink-ast/tests/fixtures/stcs/position-interval.fullin.moc"),
    ),
    (
        "stcs-ex1",
        include_str!("../../starlink-ast/tests/fixtures/stcs/stcs-ex1.fullin.moc"),
    ),
    (
        "teb-timescale",
        include_str!("../../starlink-ast/tests/fixtures/stcs/teb-timescale.fullin.moc"),
    ),
    (
        "timeinterval-allsky",
        include_str!("../../starlink-ast/tests/fixtures/stcs/timeinterval-allsky.fullin.moc"),
    ),
    (
        "two-axis-box",
        include_str!("../../starlink-ast/tests/fixtures/stcs/two-axis-box.fullin.moc"),
    ),
    (
        "union-allsky",
        include_str!("../../starlink-ast/tests/fixtures/stcs/union-allsky.fullin.moc"),
    ),
    (
        "velocity-interval",
        include_str!("../../starlink-ast/tests/fixtures/stcs/velocity-interval.fullin.moc"),
    ),
];

/// A corpus document that reads to a Region on the sky.
#[derive(Debug, Clone, Copy)]
pub struct StcsCase {
    /// The corpus name, for example `polygon`.
    pub name: &'static str,
    /// The STC-S document.
    pub text: &'static str,
    /// The order of the row's `moc=<order>`, or `None` for `moc=-`.
    pub moc_order: Option<i32>,
    /// The CDS overlap MOC text of the document (every cell the region touches) when `moc_order` is `Some`.
    pub cds_overlap: Option<&'static str>,
    /// The CDS full-in MOC text of the document (every cell wholly inside the region) when `moc_order` is `Some`.
    pub cds_fullin: Option<&'static str>,
}

/// What a document reads to: its sky Region and the reader's warnings.
#[derive(Debug)]
pub struct SkyDocument {
    /// The class of the object read, for example `Prism`.
    pub class: &'static str,
    /// The Region on the sky axes, two-dimensional, picked out of a compound.
    pub region: DynRegion,
    /// The warnings the reader reported.
    pub warnings: Vec<String>,
}

/// Reads an STC-S document and returns its Region on the sky axes.
///
/// Returns `Ok(None)` when the document reads to nothing, to something that is not a Region,
/// to a Region with no sky axes, or to one whose sky axes have an unknown system.
/// Returns `Err` when the reader fails.
pub fn read_sky_document(text: &str) -> AstResult<Option<SkyDocument>> {
    let mut chan = StcsChan::from_string(text);
    chan.set_stcs_area(true);
    chan.config_mut().set_report_level(ReportLevel::All);
    let Some(obj) = chan.read()? else {
        return Ok(None);
    };
    let warnings = chan.warning_texts().to_vec();
    let Some(region) = obj.as_region() else {
        return Ok(None);
    };
    let frame = region.get_region_frame();
    let mut sky_axes = Vec::new();
    for axis in 0..frame.naxes() {
        let (primary, _) = frame.primary_frame(axis);
        if let Some(sky) = primary.as_any().downcast_ref::<SkyFrame>() {
            if sky.system() == SkySystem::Unknown {
                return Ok(None);
            }
            sky_axes.push(axis);
        }
    }
    if sky_axes.is_empty() {
        return Ok(None);
    }
    match pick_axes_region(region, &sky_axes)? {
        PickedAxes::Region(region) => Ok(Some(SkyDocument {
            class: obj.class_name(),
            region,
            warnings,
        })),
        PickedAxes::Frame(_) => Ok(None),
    }
}

/// Looks a corpus name up in a name-and-text table.
fn lookup(table: &[(&'static str, &'static str)], name: &str) -> Option<&'static str> {
    table.iter().find(|(n, _)| *n == name).map(|(_, t)| *t)
}

/// The corpus documents that read to a Region on the sky, in corpus order.
///
/// A document whose read fails is not listed.
pub fn stcs_cases() -> Vec<StcsCase> {
    let mut cases = Vec::new();
    for line in CORPUS.lines() {
        let mut fields = line.split('#').next().unwrap_or("").split_whitespace();
        let Some(name) = fields.next() else { continue };
        let moc_order = fields
            .find_map(|f| f.strip_prefix("moc="))
            .and_then(|o| o.parse::<i32>().ok());
        let Some(&(name, text)) = DOCUMENTS.iter().find(|(n, _)| *n == name) else {
            continue;
        };
        if !matches!(read_sky_document(text), Ok(Some(_))) {
            continue;
        }
        let cds_overlap = moc_order.and_then(|_| lookup(&MOCS, name));
        let cds_fullin = moc_order.and_then(|_| lookup(&FULLIN_MOCS, name));
        cases.push(StcsCase {
            name,
            text,
            moc_order,
            cds_overlap,
            cds_fullin,
        });
    }
    cases
}

/// The listed case with the given corpus name.
pub fn stcs_case(name: &str) -> Option<StcsCase> {
    stcs_cases().into_iter().find(|c| c.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_corpus_document_is_built_in() {
        let rows: Vec<&str> = CORPUS
            .lines()
            .filter_map(|l| l.split('#').next()?.split_whitespace().next())
            .collect();
        assert_eq!(rows.len(), 54);
        for name in &rows {
            assert!(
                DOCUMENTS.iter().any(|(n, _)| n == name),
                "{name}.stcs is not built in"
            );
        }
        for (name, _) in DOCUMENTS {
            assert!(
                rows.contains(&name),
                "{name} is built in but not a corpus row"
            );
        }
        let with_moc: Vec<&str> = CORPUS
            .lines()
            .filter(|l| l.split('#').next().unwrap_or("").contains("moc=8"))
            .filter_map(|l| l.split_whitespace().next())
            .collect();
        assert_eq!(with_moc.len(), 20);
        for name in &with_moc {
            assert!(
                MOCS.iter().any(|(n, _)| n == name),
                "{name}.moc is not built in"
            );
            assert!(
                FULLIN_MOCS.iter().any(|(n, _)| n == name),
                "{name}.fullin.moc is not built in"
            );
        }
    }

    const LISTED: [&str; 25] = [
        "misspelt-keyword",
        "stcs-ex1",
        "compound-with-time",
        "compound-union",
        "two-axis-box",
        "position-interval",
        "position-interval-fillfactor",
        "allsky",
        "allsky-fillfactor",
        "union-allsky",
        "circle-arcsec",
        "timeinterval-allsky",
        "adass2010-figure1",
        "adass2010-figure1-nobox",
        "ellipse",
        "polygon",
        "position",
        "not",
        "nested-intersection-difference",
        "velocity-interval",
        "circle-error-range",
        "circle-position-error",
        "teb-timescale",
        "intersection-not",
        "difference",
    ];

    #[test]
    fn the_group_lists_the_sky_documents_in_corpus_order() {
        let names: Vec<&str> = stcs_cases().iter().map(|c| c.name).collect();
        assert_eq!(names, LISTED);
        let with_moc = stcs_cases()
            .iter()
            .filter(|c| c.moc_order == Some(8) && c.cds_overlap.is_some() && c.cds_fullin.is_some())
            .count();
        assert_eq!(with_moc, 20);
    }

    #[test]
    fn geo_c_is_the_one_sky_axis_document_left_out() {
        let text = DOCUMENTS.iter().find(|(n, _)| *n == "geo-c").unwrap().1;
        // It reads to a Circle on a SkyFrame, so it is left out by its Unknown system, not by a failure.
        let mut chan = StcsChan::from_string(text);
        chan.set_stcs_area(true);
        assert_eq!(chan.read().unwrap().unwrap().class_name(), "Circle");
        assert!(read_sky_document(text).unwrap().is_none());
    }

    #[test]
    fn a_document_without_a_space_sub_phrase_is_not_listed() {
        let text = DOCUMENTS
            .iter()
            .find(|(n, _)| *n == "time-spectral")
            .unwrap()
            .1;
        assert!(read_sky_document(text).unwrap().is_none());
    }

    #[test]
    fn a_compound_document_yields_its_sky_region() {
        let doc = read_sky_document(stcs_case("compound-with-time").unwrap().text)
            .unwrap()
            .unwrap();
        assert_eq!(doc.class, "Prism");
        assert_eq!(doc.region.naxes(), 2);
        let doc = read_sky_document(stcs_case("misspelt-keyword").unwrap().text)
            .unwrap()
            .unwrap();
        assert_eq!(doc.warnings.len(), 4);
    }
}
