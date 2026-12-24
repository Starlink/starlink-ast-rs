// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The Mapping that aligns the pixels of two images.
//!
//! The FITS-WCS headers of two images give the Mapping from the pixels of one
//! to the pixels of the other. The Mapping has to be accurate. It should also
//! be simple if the images have the same projection and reference point, since
//! it may be used to transform millions of positions, and a projection takes
//! far longer than a linear Mapping.
//!
//! C ancestor: `reference/starlink-ast/ast_tester/testalign.c`, whose
//! functions are the tests here. A Mapping is searched for a projection in its
//! Native dump, as in C.

use crate::common::native_dump;
use starlink_ast::AnyObject;
use starlink_ast::channel::Channel;
use starlink_ast::coords::PointSet;
use starlink_ast::fitschan::FitsChan;
use starlink_ast::frames::{FrameRef, FrameSearch, FrameSet};
use starlink_ast::mappings::{DynMapping, Mapping, UnitMap};

/// The number of milliarcseconds in a degree.
const MAS: f64 = 3.6e6;

/// A number with the given number of significant digits.
fn sig(value: f64, digits: usize) -> String {
    format!("{value:.*E}", digits - 1)
}

/// The header of an image with the given projection, reference point, pixel
/// size and orientation, all in degrees, with its numbers written with
/// `digits` significant digits.
fn header(proj: &str, ra: f64, dec: f64, pixel: f64, angle: f64, digits: usize) -> Vec<String> {
    let (sin, cos) = angle.to_radians().sin_cos();
    let (c, s) = (pixel * cos, pixel * sin);
    let sig = |v| sig(v, digits);
    vec![
        format!("CTYPE1  = 'RA---{proj}'"),
        format!("CTYPE2  = 'DEC--{proj}'"),
        format!("CRPIX1  = {}", sig(100.123_456_789_012_35)),
        format!("CRPIX2  = {}", sig(100.0)),
        format!("CRVAL1  = {}", sig(ra)),
        format!("CRVAL2  = {}", sig(dec)),
        format!("CD1_1   = {}", sig(-c)),
        format!("CD1_2   = {}", sig(s)),
        format!("CD2_1   = {}", sig(s)),
        format!("CD2_2   = {}", sig(c)),
        "RADESYS = 'ICRS'".into(),
    ]
}

/// Read a FrameSet from a list of cards.
fn read(cards: &[String]) -> FrameSet {
    let mut fc = FitsChan::new().unwrap();
    for card in cards {
        fc.put_fits(card, false).unwrap();
    }
    fc.clear_card().unwrap();
    match fc.read().unwrap() {
        Some(AnyObject::FrameSet(fs)) => fs,
        other => panic!("not a FrameSet: {other:?}"),
    }
}

/// The simplified Mapping from the pixels of one image to the pixels of
/// another.
fn align(test: &str, cards1: &[String], cards2: &[String]) -> DynMapping {
    let (mut fs1, mut fs2) = (read(cards1), read(cards2));
    fs1.invert();
    fs2.invert();
    let cvt = fs1
        .convert_to(&mut fs2, &[])
        .unwrap()
        .unwrap_or_else(|| panic!("{test}: the images cannot be aligned"));
    cvt.mapping(FrameRef::Base, FrameRef::Current)
        .unwrap()
        .simplify()
        .unwrap()
}

/// See if a Mapping includes a projection.
fn projects(map: DynMapping) -> bool {
    native_dump(&AnyObject::from_mapping(map.as_ref()).unwrap())
        .unwrap()
        .contains("Begin WcsMap")
}

/// One position through `map`.
fn tran(map: &dyn Mapping, x: f64, y: f64) -> (f64, f64) {
    let out = map.transform(&PointSet::from_rows([[x, y]]), true).unwrap();
    (out.point(0)[0], out.point(0)[1])
}

/// Two images that differ only in the position of the reference point. The
/// first is moved by a known distance along one axis, which may be many pixels
/// in an image made by very long baseline interferometry.
#[test]
fn a_small_shift_between_two_images_is_kept() {
    let (ra, dec) = (150.0_f64, 32.0_f64);
    for (pixel, shift) in [
        (200.0, 1.0),
        (200.0, 3.0),
        (200.0, 10.0),
        (14.0, 3.0),
        (0.1, 3.0),
        (0.1, 0.01),
        (1.0e-3, 1.0e-2),
        (1.0e-3, 1.0e-3),
    ] {
        for axis in ["RA", "Dec"] {
            let test = format!("shift of {shift} mas in {axis} with pixels of {pixel} mas");
            let (ra2, dec2, dx, dy) = if axis == "Dec" {
                (ra, dec + shift / MAS, 0.0, -shift / pixel)
            } else {
                let ra2 = ra + shift / MAS / dec.to_radians().cos();
                (ra2, dec, shift / pixel, 0.0)
            };
            let map = align(
                &test,
                &header("TAN", ra, dec, pixel / MAS, 0.0, 17),
                &header("TAN", ra2, dec2, pixel / MAS, 0.0, 17),
            );
            let (x, y) = tran(map.as_ref(), 90.0, 120.0);

            // The values in the header are accurate to about 1.0e-7
            // milliarcseconds.
            let tol = 1.0e-4 * shift / pixel + 1.0e-6 / pixel;
            assert!(
                (x - 90.0 - dx).abs() < tol && (y - 120.0 - dy).abs() < tol,
                "{test}: the shift is ({}, {}) pixels, not ({dx}, {dy})",
                x - 90.0,
                y - 120.0
            );
        }
    }
}

/// Two headers for the same image. The second has additional cards that do not
/// change the meaning of the header.
#[test]
fn two_headers_for_the_same_image_give_a_unitmap() {
    let images: [(&str, f64, &[&str]); 10] = [
        ("TAN", 2.0, &["LONPOLE = 180.0"]),
        ("TAN", 2.0, &["LONPOLE = 180.0", "LATPOLE = 2.0"]),
        ("TAN", -40.0, &["LONPOLE = 180.0", "LATPOLE = -40.0"]),
        ("SIN", 32.0, &["PV2_1   = 0.0", "PV2_2   = 0.0"]),
        (
            "SIN",
            32.0,
            &[
                "PV2_1   = 0.0",
                "PV2_2   = 0.0",
                "LONPOLE = 180.0",
                "LATPOLE = 32.0",
            ],
        ),
        (
            "ARC",
            32.0,
            &[
                "PV1_1   = 0.0",
                "PV1_2   = 90.0",
                "PV1_3   = 180.0",
                "PV1_4   = 32.0",
            ],
        ),
        ("CAR", 32.0, &["LONPOLE = 0.0", "LATPOLE = 58.0"]),
        ("AIT", -32.0, &["LONPOLE = 180.0", "LATPOLE = 58.0"]),
        (
            "HPX",
            32.0,
            &[
                "LONPOLE = 0.0",
                "LATPOLE = 58.0",
                "PV2_1   = 4.0",
                "PV2_2   = 3.0",
            ],
        ),
        ("TSC", 32.0, &["LONPOLE = 0.0", "LATPOLE = 58.0"]),
    ];
    for (proj, dec, extra) in images {
        let test = format!("{proj} image with {extra:?}");
        let cards1 = header(proj, 150.0, dec, 1.0e-4, 20.0, 17);
        let mut cards2 = cards1.clone();
        cards2.extend(extra.iter().map(|c| c.to_string()));
        let map = align(&test, &cards1, &cards2);
        assert!(
            map.as_any().is::<UnitMap>(),
            "{test}: the pixels are related by {map:?}"
        );
    }
}

/// Two headers for the same image, of which the second is like one written by
/// astropy: the values are rounded, and the LONPOLE and LATPOLE keywords are
/// included.
#[test]
fn a_header_with_rounded_values_gives_a_linear_mapping() {
    for i in 0..40 {
        let proj = if i % 2 == 1 { "SIN" } else { "TAN" };
        let ra = 359.876_543_210_987_65 - 9.123_456_789_012_345 * f64::from(i);
        let dec = -88.765_432_109_876_54 + 4.543_210_987_654_321 * f64::from(i);
        let pixel = 10.0_f64.powi(-2 - i % 5);
        let angle = 17.0 * f64::from(i);
        let test = format!("{proj} image {i} at Dec {dec} with rounded values");
        let cards1 = header(proj, ra, dec, pixel, angle, 17);
        let mut cards2 = header(proj, ra, dec, pixel, angle, 14);
        cards2.push("LONPOLE = 180.0".into());
        cards2.push(format!("LATPOLE = {}", sig(dec, 14)));
        let map = align(&test, &cards1, &cards2);
        let (x, y) = tran(map.as_ref(), 1000.0, -500.0);
        assert!(!projects(map), "{test}: the Mapping is not linear");
        let error = (x - 1000.0).hypot(y + 500.0);
        assert!(error < 1.0e-5, "{test}: wrong by {error} pixels");
    }
}

/// Images whose headers are the same apart from the projection or its
/// parameters.
#[test]
fn images_with_different_projections_do_not_give_a_linear_mapping() {
    for card in [None, Some("PV2_1   = 0.1"), Some("PV2_2   = 0.1")] {
        let test = card.unwrap_or("TAN and SIN images");
        let proj = if card.is_some() { "SIN" } else { "TAN" };
        let cards1 = header(proj, 150.0, 32.0, 1.0e-4, 20.0, 17);
        let mut cards2 = header("SIN", 150.0, 32.0, 1.0e-4, 20.0, 17);
        cards2.extend(card.map(String::from));
        assert!(
            projects(align(test, &cards1, &cards2)),
            "{test}: the difference between the projections has been lost"
        );
    }
}
