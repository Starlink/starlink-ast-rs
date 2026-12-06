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

use crate::common::stcs_corpus::{documents, text_of};
use crate::common::stcs_oracle::{
    OracleError, cds_center_cells, cells_with_centers, center_rule_band_cells, center_rule_cells,
};
// Generated; formatted by its generator rather than rustfmt.
#[rustfmt::skip]
#[allow(clippy::excessive_precision)]
#[allow(dead_code, clippy::redundant_static_lifetimes)]
#[path = "stcs_moc_oracle/cases.rs"]
mod cases;

use starlink_ast::regions::Moc;
use starlink_ast::{AnyObject, Channel, MocChan};

/// C's string MOC read back through the port, its MocLength checked.
fn c_moc(case: &cases::Case) -> Moc {
    let (name, order, _, length, text) = *case;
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
    moc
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
fn the_band_oracle_agrees_with_every_center_at_order_8() {
    let mut compared = 0;
    for doc in documents() {
        let text = text_of(&doc.name);
        let Ok(band) = center_rule_band_cells(&text, 8) else {
            continue;
        };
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
    assert_eq!(
        center_rule_band_cells(&text_of("allsky"), 10)
            .unwrap()
            .len(),
        12 << 20
    );
}
