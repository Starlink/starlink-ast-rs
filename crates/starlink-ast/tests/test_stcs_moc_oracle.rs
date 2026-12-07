// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The C library's Mocs of the STC-S corpus held to the center-rule oracles, and the oracles tested against each other.
//!
//! The band oracle evaluates the center rule only on the cells the CDS bracket leaves undecided.
//! The CDS center mode is the cone center selection of `cdshealpix`.
//! Both must agree with the center rule evaluated at every cell.
//!
//! The C library's Mocs come from `tools/oracle_fixtures/stcs_moc_probe.c`, run against the library named by `cases::HEAD`.
//! Each is the string MOC `astAddRegion` makes of a corpus document at MaxOrder 8, 10 and 12, and is read back through the port's `MocChan`.
//! The port's Mocs of the same documents are held to C's exactly, at the default MinOrder and with MinOrder equal to MaxOrder, and the port refuses the documents C refuses with the same error.

use std::collections::BTreeSet;

use moc::moc::range::RangeMOC;
use starlink_ast::error::{AstResult, ErrorCode};
use starlink_ast::regions::{CmpOperator, Moc};
use starlink_ast::{AnyObject, Channel, MocChan};

use crate::common::stcs_corpus::{
    CENTER_RULE_EXCLUDED, NOT_A_REGION, NOT_A_SKY_AREA, documents, sky_region, text_of,
};
use crate::common::stcs_oracle::{
    HpxMoc, OracleError, cds_center_cells, cells_with_centers, center_rule_band_cells,
    center_rule_cells, moc_ranges, range_cells,
};
// Generated; formatted by its generator rather than rustfmt.
#[rustfmt::skip]
#[allow(clippy::redundant_static_lifetimes)]
#[path = "stcs_moc_oracle/cases.rs"]
mod cases;

/// The documents whose band oracle is refused at orders 10 and 12 because
/// the CDS crates make no bracket of them, each with the reason, so that at
/// those orders C's agreement with its own exhaustive search is their only
/// test.
const NO_BRACKET: &[(&str, &str)] = &[
    (
        "compound-union",
        "a Union holding a Box; the moc crate refuses every Box (cds-moc-rust issue 19)",
    ),
    (
        "adass2010-figure1",
        "a Union holding a Box; the moc crate refuses every Box (cds-moc-rust issue 19)",
    ),
    (
        "nested-intersection-difference",
        "an Intersection holding a Difference with a Box; the moc crate refuses every Box (cds-moc-rust issue 19)",
    ),
];

/// The documents and orders at which C's Moc and the oracle's set are both
/// empty, so that the comparison compares nothing, each with the reason.
const EMPTY_AT_ORDER: &[(&str, i32, &str)] = &[
    (
        "circle-arcsec",
        8,
        "a Circle of radius 1 arcsecond holds no cell center at order 8",
    ),
    (
        "circle-arcsec",
        10,
        "a Circle of radius 1 arcsecond holds no cell center at order 10",
    ),
    (
        "circle-arcsec",
        12,
        "a Circle of radius 1 arcsecond holds no cell center at order 12",
    ),
];

/// The documents and orders at which C disagrees with the oracle or crashes,
/// each naming its finding in
/// `docs/reports/2026-12-06-moc-boundary-descent-validation.md`.
/// Empty since the pin moved to `2cdc7ceb`, which fixed Finding 1.
const C_FINDINGS: &[(&str, i32, &str)] = &[];

/// The documents whose sky coordinates C cannot convert to ICRS, so that
/// `astAddRegion` fails with AST__NOCNV rather than AST__NOSKY, with the reason.
const NO_CONVERSION_TO_ICRS: &[(&str, &str)] = &[(
    "geo-c",
    "a Circle in a GEO_C frame, which an StcsChan reads to a SkyFrame whose System is Unknown",
)];

/// The documents the CDS center mode covers: Circles and AllSky alone, and
/// under Not, Union, Intersection and Difference.
const CDS_CENTER_DOCUMENTS: &[&str] = &[
    "misspelt-keyword",
    "stcs-ex1",
    "compound-with-time",
    "allsky",
    "allsky-fillfactor",
    "union-allsky",
    "circle-arcsec",
    "timeinterval-allsky",
    "adass2010-figure1-nobox",
    "not",
    "velocity-interval",
    "circle-error-range",
    "circle-position-error",
    "teb-timescale",
    "intersection-not",
    "difference",
];

/// Whether `name` is listed in `list`.
fn listed(list: &[(&str, &str)], name: &str) -> bool {
    list.iter().any(|r| r.0 == name)
}

/// Whether `name` at `order` is listed in `list`.
fn listed_at(list: &[(&str, i32, &str)], name: &str, order: i32) -> bool {
    list.iter().any(|r| r.0 == name && r.1 == order)
}

/// C's string MOC read back through the port, its MocLength, MaxOrder and
/// MinOrder checked.
fn c_moc(case: &cases::Case) -> Moc {
    let (name, order, min_order, length, text) = *case;
    let mut ch = MocChan::from_string(text);
    let moc = match ch.read() {
        Ok(Some(AnyObject::Moc(moc))) => moc,
        other => panic!("{name} at order {order}: the string MOC does not read: {other:?}"),
    };
    assert_eq!(
        i64::try_from(moc.moc_length().unwrap()).unwrap(),
        i64::from(length),
        "{name} at order {order}: MocLength"
    );
    assert_eq!(moc.max_order(), order, "{name} at order {order}: MaxOrder");
    assert_eq!(
        moc.min_order(),
        min_order,
        "{name} at order {order}: MinOrder"
    );
    moc
}

/// C's Moc of `case` as a range MOC at the row's order.
fn c_ranges(case: &cases::Case) -> HpxMoc {
    moc_ranges(&c_moc(case), u8::try_from(case.1).unwrap())
}

/// C's Moc of an order-8 `case` as cells at order 8.
fn c_cells(case: &cases::Case) -> BTreeSet<u64> {
    assert_eq!(case.1, 8, "{}: flattened at order 8 only", case.0);
    range_cells(&c_ranges(case), 8).into_iter().collect()
}

/// The center-rule oracle's set of document `name` at `order`: every center
/// at order 8, and the band oracle at orders 10 and 12.
fn oracle_ranges(name: &str, order: i32) -> Result<HpxMoc, OracleError> {
    let text = text_of(name);
    if order == 8 {
        let every = center_rule_cells(&text, 8)?;
        Ok(RangeMOC::from_fixed_depth_cells(8, every.into_iter(), None))
    } else {
        center_rule_band_cells(&text, u8::try_from(order).unwrap())
    }
}

/// Up to ten cells of `moc`, flattened lazily, with their centers.
fn first_cells(moc: &HpxMoc, order: u8) -> String {
    let cells: Vec<u64> = moc.flatten_to_fixed_depth_cells().take(10).collect();
    cells_with_centers(cells.iter(), order)
}

/// The number of cells at `order` in which `a` and `b` differ, and up to ten
/// of the cells only `a` holds and of those only `b` holds, with their
/// centers.
fn differing(a: &HpxMoc, b: &HpxMoc, order: u8) -> (usize, String, String) {
    let n = usize::try_from(a.xor(b).n_depth_max_cells()).unwrap();
    (
        n,
        first_cells(&a.minus(b), order),
        first_cells(&b.minus(a), order),
    )
}

/// The port's Moc of document `name` at MaxOrder `order`, with MinOrder
/// `min_order` or, for `None`, MinOrder left at its default, as C's are made.
fn port_moc(name: &str, order: i32, min_order: Option<i32>) -> AstResult<Moc> {
    let region = sky_region(name);
    let mut moc = Moc::new();
    moc.set_max_order(order)?;
    if let Some(min_order) = min_order {
        moc.set_min_order(min_order);
    }
    moc.add_region(CmpOperator::Or, region.as_ref())?;
    Ok(moc)
}

/// The cells at `order` in which Moc `a` and Moc `b` differ, as for
/// [`differing`].
fn moc_differences(a: &Moc, b: &Moc, order: i32) -> (usize, String, String) {
    let order = u8::try_from(order).unwrap();
    differing(&moc_ranges(a, order), &moc_ranges(b, order), order)
}

/// Assert that `port` and `c` have no cell in which they differ: the
/// MocLength of their XOR is 0.
fn assert_same_cells(port: &Moc, c: &Moc, name: &str, order: i32, what: &str) {
    let mut xor = port.clone();
    xor.add_region(CmpOperator::Xor, c)
        .unwrap_or_else(|e| panic!("{name} at order {order} {what}: the XOR fails: {e}"));
    let n = xor.moc_length().unwrap();
    if n != 0 {
        let (cells, port_only, c_only) = moc_differences(port, c, order);
        panic!(
            "{name} at order {order} {what}: the port's Moc and C's differ (XOR MocLength {n}, {cells} cells); only in the port's: [{port_only}]; only in C's: [{c_only}]"
        );
    }
}

/// The `CASES` rows of document `name`.
fn rows_of(name: &str) -> impl Iterator<Item = &'static cases::Case> + '_ {
    cases::CASES.iter().filter(move |c| c.0 == name)
}

#[test]
fn every_c_moc_reads_back_with_its_length() {
    assert!(!cases::CASES.is_empty());
    assert_ne!(cases::HEAD, "unknown", "the capture must name the C commit");
    for case in cases::CASES {
        c_moc(case);
    }
}

#[test]
fn c_agrees_with_its_own_exhaustive_search() {
    for &(name, order, xor) in cases::XORS {
        assert_eq!(
            xor, 0,
            "{name} at order {order}: the default and exhaustive Mocs differ in {xor} cells"
        );
        assert!(
            rows_of(name).any(|c| c.1 == order),
            "{name} at order {order}: an XOR row with no CASES row"
        );
    }
    for &(name, order, ..) in cases::CASES.iter().filter(|c| c.1 <= 10) {
        assert!(
            cases::XORS.iter().any(|x| x.0 == name && x.1 == order),
            "{name} at order {order} has no XOR row"
        );
    }
}

#[test]
fn every_c_moc_matches_the_center_rule() {
    let mut compared = 0;
    for case in cases::CASES {
        let (name, order, ..) = *case;
        if listed(CENTER_RULE_EXCLUDED, name) || listed_at(C_FINDINGS, name, order) {
            continue;
        }
        if order != 8 && listed(NO_BRACKET, name) {
            continue;
        }
        let order_u8 = u8::try_from(order).unwrap();
        let c = c_ranges(case);
        let oracle = oracle_ranges(name, order).unwrap_or_else(|e| {
            panic!("{name} at order {order}: the oracle refuses it: {e}; add it to NO_BRACKET if the bracket is missing")
        });
        let (n, c_only, oracle_only) = differing(&c, &oracle, order_u8);
        assert!(
            n == 0,
            "{name} at order {order}: C and the oracle differ in {n} cells; only in C: [{c_only}]; only in the oracle: [{oracle_only}]"
        );
        if listed_at(EMPTY_AT_ORDER, name, order) {
            assert!(
                c.is_empty(),
                "{name} at order {order}: now has cells; remove it from EMPTY_AT_ORDER"
            );
        } else {
            assert!(
                !c.is_empty(),
                "{name} at order {order}: both empty, so nothing is compared; list it in EMPTY_AT_ORDER"
            );
        }
        compared += 1;
    }
    // A floor against a list that swallows the corpus.
    assert!(compared >= 50, "only {compared} rows compared");
}

#[test]
fn every_c_moc_matches_the_cds_center_mode() {
    let mut compared = 0;
    for case in cases::CASES {
        let (name, order, ..) = *case;
        let order_u8 = u8::try_from(order).unwrap();
        let covered = CDS_CENTER_DOCUMENTS.contains(&name);
        match cds_center_cells(&text_of(name), order_u8) {
            Err(e) => assert!(
                !covered,
                "{name} at order {order}: in CDS_CENTER_DOCUMENTS but the CDS center mode refuses it: {e}"
            ),
            Ok(cds) => {
                assert!(
                    covered,
                    "{name}: the CDS center mode covers it; add it to CDS_CENTER_DOCUMENTS"
                );
                if listed(CENTER_RULE_EXCLUDED, name) || listed_at(C_FINDINGS, name, order) {
                    continue;
                }
                let (n, c_only, cds_only) = differing(&c_ranges(case), &cds, order_u8);
                assert!(
                    n == 0,
                    "{name} at order {order}: C and the CDS center mode differ in {n} cells; only in C: [{c_only}]; only in CDS: [{cds_only}]"
                );
                compared += 1;
            }
        }
    }
    let expected = CDS_CENTER_DOCUMENTS
        .iter()
        .filter(|&&n| !listed(CENTER_RULE_EXCLUDED, n))
        .count();
    assert_eq!(
        compared,
        3 * expected,
        "every CDS center document not excluded is compared at three orders"
    );
}

#[test]
fn no_moc_rows_are_the_documents_that_are_not_sky_areas() {
    let no_moc: BTreeSet<&str> = cases::NO_MOC.iter().map(|r| r.0).collect();
    let not_sky: BTreeSet<&str> = NOT_A_SKY_AREA.iter().map(|r| r.0).collect();
    assert_eq!(no_moc, not_sky);
    assert_eq!(
        no_moc.len(),
        cases::NO_MOC.len(),
        "a document twice in NO_MOC"
    );
    for &(name, status, message) in cases::NO_MOC {
        if status >= 0 {
            let (code, wording) = if listed(NO_CONVERSION_TO_ICRS, name) {
                (ErrorCode::Nocnv, "to ICRS")
            } else {
                (
                    ErrorCode::Nosky,
                    "does not contain a pair of celestial coordinate axes",
                )
            };
            assert_eq!(
                u32::try_from(status).unwrap(),
                code.as_raw(),
                "{name}: status {status} is not {code:?} ({message})"
            );
            assert!(
                message.contains(wording),
                "{name}: status {status}, an unexpected message: {message}"
            );
        } else {
            assert!(
                C_FINDINGS.iter().any(|f| f.0 == name),
                "{name}: C crashes ({message}) and no finding records it; add it to C_FINDINGS"
            );
        }
        assert!(
            matches!(
                center_rule_cells(&text_of(name), 8),
                Err(OracleError::NoSpace | OracleError::Frame(_))
            ),
            "{name}: the oracle does not refuse it as C does"
        );
    }
}

#[test]
fn every_corpus_row_is_accounted_for() {
    let docs = documents();
    let names: BTreeSet<&str> = docs.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names.len(), docs.len(), "a document twice in corpus.txt");
    for doc in &docs {
        let name = doc.name.as_str();
        let orders: Vec<i32> = rows_of(name).map(|c| c.1).collect();
        let categories = [
            ("NOT_A_REGION", listed(NOT_A_REGION, name)),
            ("stcs=no", doc.stcs_crate == Some(false)),
            ("NO_MOC", cases::NO_MOC.iter().any(|r| r.0 == name)),
            ("CASES", !orders.is_empty()),
        ];
        let held: Vec<&str> = categories.iter().filter(|c| c.1).map(|c| c.0).collect();
        assert_eq!(
            held.len(),
            1,
            "{name}: in {held:?}, not exactly one category"
        );
        if !orders.is_empty() {
            assert_eq!(orders, [8, 10, 12], "{name}: CASES orders");
        }
    }
    let unknown: Vec<&str> = cases::CASES
        .iter()
        .map(|c| c.0)
        .chain(cases::XORS.iter().map(|x| x.0))
        .chain(cases::NO_MOC.iter().map(|r| r.0))
        .filter(|n| !names.contains(n))
        .collect();
    assert!(unknown.is_empty(), "not corpus rows: {unknown:?}");
}

#[test]
fn every_exclusion_still_holds() {
    let docs: BTreeSet<String> = documents().into_iter().map(|d| d.name).collect();
    let names = CENTER_RULE_EXCLUDED
        .iter()
        .map(|r| r.0)
        .chain(NO_BRACKET.iter().map(|r| r.0))
        .chain(EMPTY_AT_ORDER.iter().map(|r| r.0))
        .chain(C_FINDINGS.iter().map(|r| r.0))
        .chain(CDS_CENTER_DOCUMENTS.iter().copied());
    for name in names {
        assert!(docs.contains(name), "{name}: listed but not a corpus row");
    }

    for &(name, why) in CENTER_RULE_EXCLUDED {
        let rows: Vec<_> = rows_of(name).collect();
        assert_eq!(rows.len(), 3, "{name}: CASES rows");
        for case in rows {
            assert!(
                c_ranges(case).is_empty(),
                "{name} at order {}: C's Moc now has cells, so \"{why}\" no longer holds",
                case.1
            );
        }
        match center_rule_cells(&text_of(name), 8) {
            Ok(every) => assert!(!every.is_empty(), "{name}: the oracle's set is empty"),
            Err(e) => assert_eq!(e, OracleError::NoArea, "{name}: the oracle refuses it"),
        }
    }

    for &(name, why) in NO_BRACKET {
        assert!(
            !listed(CENTER_RULE_EXCLUDED, name),
            "{name}: in NO_BRACKET and CENTER_RULE_EXCLUDED"
        );
        assert!(
            center_rule_band_cells(&text_of(name), 10).is_err(),
            "{name}: the band oracle now takes it at order 10, so \"{why}\" no longer holds"
        );
    }

    for &(name, order, why) in EMPTY_AT_ORDER {
        let case = rows_of(name)
            .find(|c| c.1 == order)
            .unwrap_or_else(|| panic!("{name} at order {order}: no CASES row"));
        let c_empty = if order == 8 {
            c_cells(case).is_empty()
        } else {
            c_ranges(case).is_empty()
        };
        let oracle = oracle_ranges(name, order)
            .unwrap_or_else(|e| panic!("{name} at order {order}: the oracle refuses it: {e}"));
        assert!(
            c_empty && oracle.is_empty(),
            "{name} at order {order}: not both empty, so \"{why}\" no longer holds"
        );
    }

    for &(name, why) in NO_CONVERSION_TO_ICRS {
        assert!(
            cases::NO_MOC.iter().any(|r| r.0 == name),
            "{name}: in NO_CONVERSION_TO_ICRS ({why}) but C makes a Moc of it; remove it"
        );
    }
    for &(name, order, finding) in C_FINDINGS {
        if let Some(&(_, status, message)) = cases::NO_MOC.iter().find(|r| r.0 == name) {
            assert!(
                status < 0,
                "{name}: C no longer crashes (status {status}: {message}); remove \"{finding}\" from C_FINDINGS"
            );
            assert!(
                rows_of(name).next().is_none(),
                "{name}: C now makes a Moc; remove \"{finding}\" from C_FINDINGS"
            );
            continue;
        }
        let case = rows_of(name)
            .find(|c| c.1 == order)
            .unwrap_or_else(|| panic!("{name} at order {order}: no CASES or NO_MOC row"));
        let oracle = oracle_ranges(name, order)
            .unwrap_or_else(|e| panic!("{name} at order {order}: the oracle refuses it: {e}"));
        let (n, ..) = differing(&c_ranges(case), &oracle, u8::try_from(order).unwrap());
        assert!(
            n > 0,
            "{name} at order {order}: C now agrees with the oracle; remove \"{finding}\" from C_FINDINGS"
        );
    }
}

#[test]
fn the_band_oracle_agrees_with_every_center_at_order_8() {
    let mut compared = 0;
    for doc in documents() {
        let text = text_of(&doc.name);
        let Ok(band) = center_rule_band_cells(&text, 8) else {
            continue;
        };
        let band: BTreeSet<u64> = range_cells(&band, 8).into_iter().collect();
        let every = center_rule_cells(&text, 8).expect("a bracketed document has a predicate");
        assert_eq!(
            band,
            every,
            "{}: the band oracle differs from every center; band only: [{}], every only: [{}]",
            doc.name,
            cells_with_centers(band.difference(&every), 8),
            cells_with_centers(every.difference(&band), 8)
        );
        compared += 1;
    }
    assert!(compared >= 15, "only {compared} documents have a bracket");
}

#[test]
fn the_cds_center_mode_agrees_with_every_center_at_order_8() {
    let mut compared = 0;
    for doc in documents() {
        let text = text_of(&doc.name);
        let Ok(cds) = cds_center_cells(&text, 8) else {
            continue;
        };
        let cds: BTreeSet<u64> = range_cells(&cds, 8).into_iter().collect();
        let every = center_rule_cells(&text, 8).expect("a Circle document has a predicate");
        assert_eq!(
            cds,
            every,
            "{}: the CDS center mode differs from every center; CDS only: [{}], every only: [{}]",
            doc.name,
            cells_with_centers(cds.difference(&every), 8),
            cells_with_centers(every.difference(&cds), 8)
        );
        compared += 1;
    }
    assert!(compared >= 5, "only {compared} documents are Circles alone");
}

#[test]
fn the_cds_center_mode_covers_cones_only() {
    assert!(matches!(
        cds_center_cells(&text_of("polygon"), 8),
        Err(OracleError::Unsupported(_))
    ));
    assert!(cds_center_cells(&text_of("adass2010-figure1-nobox"), 8).is_ok());
}

#[test]
fn the_band_oracle_refuses_what_the_moc_crate_refuses() {
    assert!(matches!(
        center_rule_band_cells(&text_of("adass2010-figure1"), 10),
        Err(OracleError::Unsupported(_))
    ));
}

#[test]
fn the_band_oracle_covers_the_sky_for_allsky() {
    let band = center_rule_band_cells(&text_of("allsky"), 10).unwrap();
    let (n, band_only, sky_only) = differing(&band, &RangeMOC::new_full_domain(10), 10);
    assert!(
        n == 0,
        "the band oracle of allsky differs from the sky in {n} cells; band only: [{band_only}], sky only: [{sky_only}]"
    );
}

#[test]
fn the_port_matches_c_at_the_default_min_order() {
    assert!(!cases::CASES.is_empty(), "the CASES table is empty");
    for case in cases::CASES {
        let (name, order, min_order, length, _) = *case;
        let port = port_moc(name, order, None)
            .unwrap_or_else(|e| panic!("{name} at order {order}: the port makes no Moc: {e}"));
        let c = c_moc(case);
        assert_same_cells(&port, &c, name, order, "at the default MinOrder");
        assert_eq!(
            port.min_order(),
            min_order,
            "{name} at order {order}: the port's MinOrder after the add"
        );
        assert_eq!(
            i64::try_from(port.moc_length().unwrap()).unwrap(),
            i64::from(length),
            "{name} at order {order}: the port's MocLength"
        );
    }
}

#[test]
fn the_port_matches_c_with_min_order_equal_to_max_order() {
    let mut compared = 0;
    for &(name, order, _) in cases::XORS.iter().filter(|x| x.1 == 8) {
        let case = rows_of(name)
            .find(|c| c.1 == order)
            .unwrap_or_else(|| panic!("{name} at order {order}: an XOR row with no CASES row"));
        let port = port_moc(name, order, Some(order))
            .unwrap_or_else(|e| panic!("{name} at order {order}: the port makes no Moc: {e}"));
        assert_same_cells(
            &port,
            &c_moc(case),
            name,
            order,
            "with MinOrder equal to MaxOrder",
        );
        compared += 1;
    }
    assert!(compared > 0, "no XOR row at order 8 was compared");
    assert_eq!(
        compared,
        cases::CASES.iter().filter(|c| c.1 == 8).count(),
        "every order-8 CASES row has an XOR row"
    );
}

#[test]
fn the_port_refuses_every_no_moc_row_as_c_does() {
    assert!(!cases::NO_MOC.is_empty());
    for &(name, status, message) in cases::NO_MOC {
        let code = if listed(NO_CONVERSION_TO_ICRS, name) {
            ErrorCode::Nocnv
        } else {
            ErrorCode::Nosky
        };
        assert!(
            status >= 0,
            "{name}: C crashes ({message}), so there is no error to match"
        );
        assert_eq!(
            u32::try_from(status).unwrap(),
            code.as_raw(),
            "{name}: C's status {status} ({message}) is not {code:?}"
        );
        match port_moc(name, 8, None) {
            Ok(moc) => panic!(
                "{name} at order 8: C refuses it ({message}) but the port makes a Moc of MocLength {}",
                moc.moc_length().unwrap()
            ),
            Err(e) => {
                assert_eq!(
                    e.code(),
                    code,
                    "{name} at order 8: C fails with {code:?} ({message}) but the port with: {e}"
                );
                assert_eq!(
                    e.message(),
                    message,
                    "{name} at order 8: the port's message differs from C's"
                );
            }
        }
    }
}
