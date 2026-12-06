// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The C library's Mocs of the STC-S corpus held to the center-rule oracles, and the oracles tested against each other.
//!
//! The band oracle evaluates the center rule only on the cells the CDS bracket leaves undecided.
//! The CDS center mode is the cone center selection of `cdshealpix`.
//! Both must agree with the center rule evaluated at every cell.

use crate::common::stcs_corpus::{documents, text_of};
use crate::common::stcs_oracle::{
    OracleError, cds_center_cells, cells_with_centers, center_rule_band_cells, center_rule_cells,
};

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
