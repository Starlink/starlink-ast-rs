// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The Moc class: Mocs made from Circles, a pixel mask and cells, their
//! resolution, bounds, mesh, data and FITS header, overlap with Regions,
//! and the MOC string and JSON forms.
//!
//! C ancestor: `reference/starlink-ast/ast_tester/testmoc.c`, including the
//! `check*` functions added upstream on `u/timj/norm-unit`. Each `Error N`
//! of the C test is named in a comment beside its assertion.
//!
//! Divergences from C:
//! - `astOverlap` returns an integer; the port's [`Overlap`] is mapped to it
//!   so the expected values read as C's.
//! - `checkPinsMask` calls the protected `astRegPins`; the port's
//!   `Region::reg_pins_mask` is public.
//! - The MOC text is passed as a `&str`, so the C test's text lengths (100
//!   for a 5-character string in the `Error 42` loop) have no counterpart.

// testmoc.c centers its circles at 3.1415927, which is not quite pi.
#![allow(clippy::approx_constant)]

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::error::ErrorCode;
use starlink_ast::frames::{
    BasicFrameBuilder, Frame, FrameRef, FrameSearch, FrameSet, SkyFrame, SkySystem,
};
use starlink_ast::mappings::{Mapping, ZoomMap};
use starlink_ast::regions::{
    BoxRegionBuilder, CircleBuilder, CmpOperator, CmpRegionBuilder, Moc, MocData,
    NullRegionBuilder, Overlap, PixelOper, PolygonBuilder, Region, StcResourceProfileBuilder,
};
use starlink_ast::{AnyObject, Channel, FitsChan, StcsChan};
use std::f64::consts::{FRAC_PI_2, PI};

const DD2R: f64 = PI / 180.0;

fn icrs() -> SkyFrame {
    SkyFrame::new(SkySystem::Icrs)
}

fn circle(x: f64, y: f64, r: f64) -> Box<dyn Region> {
    Box::new(
        CircleBuilder::new(icrs(), vec![x, y])
            .unwrap()
            .radius(r)
            .build()
            .unwrap(),
    )
}

fn ordered(maxorder: i32, minorder: i32) -> Moc {
    let mut moc = Moc::new();
    moc.set_max_order(maxorder).unwrap();
    moc.set_min_order(minorder);
    moc
}

/// `astEqual`: moc.c `Equal`, which is the Mapping-level equality.
fn equal(a: &Moc, b: &Moc) -> bool {
    Mapping::equal(a, b)
}

/// testmoc.c `mocOfRegion`: the Moc of `region` at `maxorder`, with
/// MinOrder `minorder` or, for `None`, unset. MinOrder equal to MaxOrder
/// tests every cell of the bounding box at its center, and is the oracle
/// the other searches are compared with.
fn moc_of_region(region: &dyn Region, maxorder: i32, minorder: Option<i32>) -> Moc {
    let mut moc = Moc::new();
    moc.set_max_order(maxorder).unwrap();
    if let Some(minorder) = minorder {
        moc.set_min_order(minorder);
    }
    moc.add_region(CmpOperator::Or, region).unwrap();
    moc
}

/// testmoc.c `checkSameCells`: `a` and `b` hold the same cells. `a` must
/// not be empty, since the comparison would then prove nothing.
fn same_cells(a: &Moc, b: &Moc, what: &str) {
    assert_ne!(
        a.moc_length().unwrap(),
        0,
        "{what}: the first Moc is empty, so the comparison proves nothing"
    );
    let mut diff = a.clone();
    diff.add_region(CmpOperator::Xor, b).unwrap();
    assert_eq!(
        diff.moc_length().unwrap(),
        0,
        "{what}: the Mocs differ in {} normalised cells",
        diff.moc_length().unwrap()
    );
}

/// `astOverlap`'s integer for an [`Overlap`].
fn overlap(a: &dyn Region, b: &dyn Region) -> i32 {
    match a.overlap(b).unwrap() {
        Overlap::Incomparable => 0,
        Overlap::None => 1,
        Overlap::FirstInside => 2,
        Overlap::SecondInside => 3,
        Overlap::Partial => 4,
        Overlap::Same => 5,
        Overlap::Negation => 6,
    }
}

/// `datacheck`: the Moc's NUNIQ data read into a new Moc gives the same Moc.
fn datacheck(moc: &Moc, text: &str) {
    let mut moc2 = Moc::new();
    match moc.get_moc_data().unwrap() {
        MocData::Int32(d) => moc2.add_moc_data(CmpOperator::Or, false, -1, &d),
        MocData::Int64(d) => moc2.add_moc_data(CmpOperator::Or, false, -1, &d),
    }
    .unwrap();
    assert_eq!(overlap(moc, &moc2), 5, "{text} 1");
    assert!(equal(moc, &moc2), "{text} 2");
}

/// `makeimage`: a 100x100 image of the distance from its center, and a
/// FrameSet whose current Frame has a celestial and a velocity axis.
fn makeimage() -> (Vec<f32>, [usize; 2], FrameSet) {
    let (nx, ny) = (100_usize, 100_usize);
    let xc = (1.0 + nx as f64) / 2.0;
    let yc = (1.0 + ny as f64) / 2.0;
    let mut data = vec![0.0_f32; nx * ny];
    for j in 0..ny {
        for i in 0..nx {
            let dx = i as f64 + 1.0 - xc;
            let dy = j as f64 + 1.0 - yc;
            data[i + nx * j] = (dx * dx + dy * dy).sqrt() as f32;
        }
    }
    let mut fc = FitsChan::new().unwrap();
    fc.set_fits_f("CRVAL1", 35.0, " ", true).unwrap();
    fc.set_fits_f("CRVAL2", 55.0, " ", true).unwrap();
    fc.set_fits_f("CRPIX1", 50.5, " ", true).unwrap();
    fc.set_fits_f("CRPIX2", 50.5, " ", true).unwrap();
    fc.set_fits_f("CDELT1", -0.01, " ", true).unwrap();
    fc.set_fits_f("CDELT2", 0.01, " ", true).unwrap();
    fc.set_fits_s("CTYPE1", "RA---TAN", " ", true).unwrap();
    fc.set_fits_s("CTYPE2", "DEC--TAN", " ", true).unwrap();
    fc.set_fits_f("CRVAL3", -22.9, " ", true).unwrap();
    fc.set_fits_f("CRPIX3", 1.0, " ", true).unwrap();
    fc.set_fits_f("CDELT3", 1.27, " ", true).unwrap();
    fc.set_fits_s("CTYPE3", "VRAD    ", " ", true).unwrap();
    fc.set_fits_s("CUNIT3", "km/s    ", " ", true).unwrap();
    fc.clear_card().unwrap();
    let Some(AnyObject::FrameSet(fs)) = fc.read().unwrap() else {
        panic!("expected a FrameSet");
    };
    (data, [nx, ny], fs)
}

/// The boundary mesh of `moc` in its current Frame, as (RA, Dec) points.
fn mesh(moc: &Moc) -> Vec<[f64; 2]> {
    let m = moc.region_mesh().unwrap();
    (0..m.npoint())
        .map(|i| [m.point(i)[0], m.point(i)[1]])
        .collect()
}

#[test]
fn small_circle() {
    let moc = ordered(18, 11);
    // Errors 1-3.
    assert_eq!(moc.system_string().unwrap(), Some("ICRS"));

    let mut moc = moc;
    moc.add_region(CmpOperator::Or, circle(1.0, 1.0, 0.0002).as_ref())
        .unwrap();
    // Error 3b.
    assert!(
        (moc.moc_area() - 1.485).abs() <= 1.0e-3,
        "{}",
        moc.moc_area()
    );
    datacheck(&moc, "Error 3A");
}

#[test]
fn larger_circle() {
    let sf = icrs();
    let mxres1 = 824.5167;
    let mut moc = ordered(8, 4);
    let centre = [3.1415927, 0.75];
    let reg1 = circle(centre[0], centre[1], 0.5);
    moc.add_region(CmpOperator::Or, reg1.as_ref()).unwrap();

    // Error 4.
    assert!(
        (moc.max_res() - mxres1).abs() <= 1.0e-4,
        "{}",
        moc.max_res()
    );

    // Error 5.
    let (lbnd, ubnd) = moc.get_region_bounds().unwrap();
    assert!((lbnd[0] - 2.4235144).abs() <= 1.0e-6, "{lbnd:?}");
    assert!((ubnd[0] - 3.8596708).abs() <= 1.0e-6, "{ubnd:?}");
    assert!((lbnd[1] - 0.2499916).abs() <= 1.0e-6, "{lbnd:?}");
    assert!((ubnd[1] - 1.2504847).abs() <= 1.0e-6, "{ubnd:?}");

    // Errors 6-7.
    let m = mesh(&moc);
    assert_eq!(m.len(), 868);
    for p in &m {
        let d = sf.distance(&centre, p).unwrap();
        assert!((d - 0.5).abs() <= 0.7 * DD2R * mxres1 / 3600.0, "{p:?}");
    }

    // Errors 8-13.
    assert_eq!(moc.moc_type().unwrap(), 4);
    let ln = moc.moc_length().unwrap();
    assert_eq!(ln, 832);
    let mut fc = moc.get_moc_header().unwrap();
    assert_eq!(fc.get_fits_i(Some("NAXIS1")).unwrap(), Some(4));
    assert_eq!(fc.get_fits_i(Some("NAXIS2")).unwrap(), Some(ln as i32));
    assert_eq!(
        fc.get_fits_s(Some("TFORM1")).unwrap().as_deref(),
        Some("1J")
    );
    assert_eq!(fc.get_fits_i(Some("MOCORDER")).unwrap(), Some(8));

    datacheck(&moc, "Error 13A");

    // Error 14.
    let moc2 = moc.clone();
    assert!(equal(&moc, &moc2));

    // Errors 15-19.
    assert_eq!(overlap(&moc, reg1.as_ref()), 5);
    assert_eq!(overlap(&moc, circle(3.1415927, 0.5, 0.5).as_ref()), 4);
    assert_eq!(overlap(&moc, circle(3.1415927, -0.5, 0.5).as_ref()), 1);
    let reg1 = circle(3.1415927, 0.75, 0.3);
    assert_eq!(overlap(&moc, reg1.as_ref()), 3);
    assert_eq!(overlap(reg1.as_ref(), &moc), 2);
}

#[test]
fn annulus() {
    // Error 20: an annulus, as a Circle ANDed with a negated smaller one.
    let mut moc = ordered(8, 4);
    let reg1 = circle(0.0, 1.57, 0.3);
    moc.add_region(CmpOperator::Or, reg1.as_ref()).unwrap();
    let mut reg2 = circle(0.0, 1.57, 0.2);
    reg2.negate();
    moc.add_region(CmpOperator::And, reg2.as_ref()).unwrap();
    assert!(
        (moc.moc_area() - 1.826e6).abs() <= 0.001e6,
        "{}",
        moc.moc_area()
    );

    // Errors 21-22: the same by AddMocData.
    let mut moc2 = ordered(8, 4);
    moc2.add_region(CmpOperator::Or, reg1.as_ref()).unwrap();
    let mut moc3 = ordered(8, 4);
    moc3.add_region(CmpOperator::Or, reg2.as_ref()).unwrap();
    match moc3.get_moc_data().unwrap() {
        MocData::Int32(d) => moc2.add_moc_data(CmpOperator::And, false, -1, &d),
        MocData::Int64(d) => moc2.add_moc_data(CmpOperator::And, false, -1, &d),
    }
    .unwrap();
    assert_eq!(overlap(&moc, &moc2), 5);
    assert!(equal(&moc, &moc2));
}

#[test]
fn pixel_mask() {
    let sf = icrs();
    let (data, dims, iwcs) = makeimage();
    let mut moc = Moc::new();
    moc.add_pixel_mask(
        CmpOperator::Or,
        &iwcs,
        10.0_f32,
        PixelOper::Lt,
        None,
        &data,
        dims,
    )
    .unwrap();

    // Errors 23A, 23.
    assert_eq!(moc.system_string().unwrap(), Some("ICRS"));
    assert!(
        (moc.max_res() - 12.883).abs() <= 1.0e-3,
        "{}",
        moc.max_res()
    );

    // Errors 24-25.
    let m = mesh(&moc);
    assert_eq!(m.len(), 294);
    let centre = [35.0 * DD2R, 55.0 * DD2R];
    for p in &m {
        let d = sf.distance(&centre, p).unwrap();
        assert!((d - 1.745e-3).abs() <= DD2R * 0.01, "{p:?}");
    }
}

#[test]
fn mocs_of_mocs_and_cells() {
    let mut moc = ordered(8, 4);
    moc.add_region(CmpOperator::Or, circle(0.0, 1.57, 0.3).as_ref())
        .unwrap();

    // Errors 26-27.
    let mut moc2 = Moc::new();
    moc2.add_region(CmpOperator::Or, &moc).unwrap();
    assert!(equal(&moc, &moc2));
    assert_eq!(overlap(&moc, &moc2), 5);

    // Errors 28-29: AND with Mocs of other orders.
    let mut reg2 = circle(0.0, 1.57, 0.2);
    reg2.negate();
    let mut moc2 = ordered(9, 4);
    moc2.add_region(CmpOperator::Or, reg2.as_ref()).unwrap();
    moc.add_region(CmpOperator::And, &moc2).unwrap();
    assert!(
        (moc.moc_area() - 1.843466e6).abs() <= 1.0,
        "{}",
        moc.moc_area()
    );

    let mut moc2 = ordered(7, 4);
    moc2.add_region(CmpOperator::Or, reg2.as_ref()).unwrap();
    moc.add_region(CmpOperator::And, &moc2).unwrap();
    assert!(
        (moc.moc_area() - 1.803054e6).abs() <= 1.0,
        "{}",
        moc.moc_area()
    );

    // Errors 29B-31: the cells, tested and added to a new Moc.
    let mut moc3 = Moc::new();
    moc3.set_max_order(moc.max_order()).unwrap();
    for i in 0..moc.moc_length().unwrap() {
        let (order, npix) = moc.get_cell(i as i32).unwrap();
        assert!(moc.test_cell(order, npix, false).unwrap(), "cell {i}");
        moc3.add_cell(CmpOperator::Or, order, npix).unwrap();
    }
    assert!(equal(&moc, &moc3));
    assert_eq!(overlap(&moc, &moc3), 5);

    // Error 32.
    assert!(!moc.test_cell(8, 123456, false).unwrap());
}

#[test]
fn string_round_trip() {
    let mocstr1 = "1/1-2 4 2/12-14 21 23 25 8/";
    // The comma form is still read.
    let mocstr2 = " 1/1,2,4   2/12-14, 21,23,25 8/ ";
    let mut moc = Moc::new();
    moc.add_moc_string(CmpOperator::Or, false, -1, mocstr1)
        .unwrap();
    // Errors 33-35.
    let text = moc.get_moc_string(false).unwrap();
    assert_eq!(text.len(), 27);
    assert_eq!(text, mocstr1);

    // Errors 36-37.
    let mut moc2 = Moc::new();
    moc2.add_moc_string(CmpOperator::Or, false, -1, mocstr2)
        .unwrap();
    assert!(equal(&moc, &moc2));
    assert_eq!(moc.max_order(), 8);
}

#[test]
fn json_round_trip() {
    let mocjson1 = "{\"1\":[1,2,4], \"2\":[12,13,14,21,23,25],\"8\":[]}";
    let mocjson2 = "{\"1\":[1,2,4],\"2\":[12,13,14,21,23,25],\"8\":[]}";
    let mut moc = Moc::new();
    // Error 38.
    assert!(
        moc.add_moc_string(CmpOperator::Or, false, -1, mocjson1)
            .unwrap()
    );
    // Errors 39-41.
    let text = moc.get_moc_string(true).unwrap();
    assert_eq!(text.len(), 44);
    assert_eq!(text, mocjson2);
}

#[test]
fn normalisation_at_each_maxorder() {
    // Error 42.
    let expected = [
        "0/",
        "1/",
        "2/",
        "3/",
        "4/1",
        "4/1 5/1-2",
        "4/1 5/1-2 6/",
        "4/1 5/1-2 7/",
        "4/1 5/1-2 8/",
        "4/1 5/1-2 9/",
        "4/1 5/1-2 10/",
    ];
    for (i, want) in expected.iter().enumerate() {
        let mut moc = Moc::new();
        moc.add_moc_string(CmpOperator::Or, false, i as i32, "4/0-1")
            .unwrap();
        moc.add_moc_string(CmpOperator::And, true, -1, "5/0,3")
            .unwrap();
        assert_eq!(moc.get_moc_string(false).unwrap(), *want, "maxorder {i}");
    }
}

#[test]
fn check_empty_bounds() {
    let mut moc = Moc::new();
    let (lbnd, ubnd) = moc.get_region_bounds().unwrap();
    assert!(ubnd[0] < lbnd[0] && ubnd[1] < lbnd[1], "{lbnd:?} {ubnd:?}");
    for npix in 0..12 {
        moc.add_cell(CmpOperator::Or, 0, npix).unwrap();
    }
    let (lbnd, ubnd) = moc.get_region_bounds().unwrap();
    assert_eq!(lbnd[1], -FRAC_PI_2);
    assert_eq!(ubnd[1], FRAC_PI_2);
    assert_eq!(ubnd[0] - lbnd[0], 2.0 * PI);
}

#[test]
fn check_pins_mask() {
    let mut moc = Moc::new();
    moc.add_cell(CmpOperator::Or, 2, 37).unwrap();
    let m = mesh(&moc);
    // The mesh in reverse order, then one point far from the boundary.
    let mut rows: Vec<[f64; 2]> = m.iter().rev().copied().collect();
    rows.push([3.0, -1.4]);
    let pins = PointSet::from_rows(&rows);
    let (_, mask) = moc.reg_pins_mask(&pins, None).unwrap();
    assert!(!mask[m.len()], "the far point is flagged");
    assert!(mask[0], "the first mesh point is not flagged");
}

#[test]
fn check_mesh_tie_break() {
    let mut moc = Moc::new();
    for (cmode, order, npix) in [
        (CmpOperator::Or, 2, 37),
        (CmpOperator::Or, 1, 3),
        (CmpOperator::Or, 2, 100),
        (CmpOperator::Xor, 1, 25),
        (CmpOperator::Xor, 2, 101),
        (CmpOperator::And, 2, 13),
        (CmpOperator::Or, 0, 7),
        (CmpOperator::And, 2, 30),
    ] {
        moc.add_cell(cmode, order, npix).unwrap();
    }
    let m = mesh(&moc);
    assert!(
        !m.iter()
            .any(|p| (p[1] - 0.5236026246043699).abs() < 1.0e-14),
        "the mesh kept the higher of two tied corners"
    );
    assert!(
        m.iter()
            .any(|p| (p[1] - 0.5235949266007811).abs() < 1.0e-14),
        "expected mesh corner missing"
    );
}

#[test]
fn check_empty_transform() {
    let mut moc = Moc::new();
    let x = [1.0, 4.0];
    let y = [0.5, -0.5];
    let (xo, yo) = moc.tran2(&x, &y, true).unwrap();
    assert_eq!(xo[0], BAD_VALUE);
    assert_eq!(yo[1], BAD_VALUE);
    moc.negate();
    let (xo, yo) = moc.tran2(&x, &y, true).unwrap();
    assert_eq!(xo[0], x[0]);
    assert_eq!(yo[1], y[1]);
}

/// testmoc.c `checkOrderZero`: a MaxOrder of zero starts the search at order
/// zero, so each of the twelve cells is in the Moc if its center is in the
/// Region or on a selected pixel.
/// The center of cell zero is at RA 45 degrees, Dec arcsin(2/3).
#[test]
fn order_zero_is_accepted() {
    // A Circle that holds only the center of cell zero.
    let mut moc = Moc::new();
    moc.set_max_order(0).unwrap();
    moc.add_region(
        CmpOperator::Or,
        circle(45.0 * DD2R, (2.0_f64 / 3.0).asin(), 30.0 * DD2R).as_ref(),
    )
    .unwrap();
    check_cells(&moc, "0/0");

    // A Circle about the north pole that holds the centers of the four cells
    // around that pole and the four on the equator.
    let mut moc = Moc::new();
    moc.set_max_order(0).unwrap();
    moc.add_region(
        CmpOperator::Or,
        circle(0.0, 90.0 * DD2R, 100.0 * DD2R).as_ref(),
    )
    .unwrap();
    check_cells(&moc, "0/0-7");

    // An image two degrees across, centered on the center of cell zero, with
    // every pixel selected.
    let mut fc = FitsChan::new().unwrap();
    fc.set_fits_f("CRVAL1", 45.0, " ", true).unwrap();
    fc.set_fits_f("CRVAL2", (2.0_f64 / 3.0).asin() / DD2R, " ", true)
        .unwrap();
    fc.set_fits_f("CRPIX1", 10.5, " ", true).unwrap();
    fc.set_fits_f("CRPIX2", 10.5, " ", true).unwrap();
    fc.set_fits_f("CDELT1", -0.1, " ", true).unwrap();
    fc.set_fits_f("CDELT2", 0.1, " ", true).unwrap();
    fc.set_fits_s("CTYPE1", "RA---TAN", " ", true).unwrap();
    fc.set_fits_s("CTYPE2", "DEC--TAN", " ", true).unwrap();
    fc.clear_card().unwrap();
    let Some(AnyObject::FrameSet(iwcs)) = fc.read().unwrap() else {
        panic!("expected a FrameSet");
    };
    let data = vec![1.0_f32; 400];
    let mut moc = Moc::new();
    moc.set_max_order(0).unwrap();
    moc.add_pixel_mask(
        CmpOperator::Or,
        &iwcs,
        0.0_f32,
        PixelOper::Gt,
        None,
        &data,
        [20, 20],
    )
    .unwrap();
    check_cells(&moc, "0/0");
}

/// A Region that covers more than half the sky is the area outside its
/// boundary in every projection that could be used to look for its cells.
/// The expected cells of this Circle, of radius 150 degrees about the south
/// pole, are those with centers south of Dec +60.
#[test]
fn a_large_region_is_the_area_outside_its_boundary() {
    let mut moc = ordered(2, 2);
    moc.add_region(
        CmpOperator::Or,
        circle(0.0, -90.0 * DD2R, 150.0 * DD2R).as_ref(),
    )
    .unwrap();
    check_cells(&moc, "0/4-11 1/0-2 4-6 8-10 12-14 2/12 28 44 60");
}

/// The cells of a Region that is the area outside its boundary are found by
/// searching for the cells of its complement and negating them, so the
/// search covers only the box around the boundary, however large the Region
/// is and however fine the grid at MinOrder.
/// This Circle of radius 170 degrees has the same cells as the complement of
/// the Circle of radius 10 degrees about the opposite point, except where a
/// cell center is so close to the shared boundary that rounding puts it on
/// different sides in the two calculations.
/// In the dev profile this test takes about 16 seconds, nearly all in the
/// order-16 search of the 10 degree Circle, and under 3 seconds in release;
/// with `opt-level = 1` on the test profile the two large-Region tests of
/// this file together take under 5 seconds with debug assertions and
/// overflow checks still on, which is the lever if the cost becomes a problem.
#[test]
fn a_large_region_at_high_order_uses_the_complement() {
    let mut moc = Moc::new();
    moc.set_max_order(16).unwrap();
    moc.add_region(
        CmpOperator::Or,
        circle(20.0 * DD2R, 30.0 * DD2R, 170.0 * DD2R).as_ref(),
    )
    .unwrap();

    let mut moc2 = Moc::new();
    moc2.set_max_order(16).unwrap();
    moc2.add_moc_string(CmpOperator::Or, false, -1, "0/0-11")
        .unwrap();
    moc2.add_region(
        CmpOperator::Xor,
        circle(200.0 * DD2R, -30.0 * DD2R, 10.0 * DD2R).as_ref(),
    )
    .unwrap();

    // The area of the symmetric difference of the two Mocs, in cells at
    // order 16, must be no more than a handful of the cells along the
    // boundary.
    moc.add_region(CmpOperator::Xor, &moc2).unwrap();
    let r2d = 180.0 / PI;
    let cell = 4.0 * PI * r2d * r2d * 3600.0 * 3600.0 / (12.0 * 4.0_f64.powi(16));
    let area = moc.moc_area() / cell;
    assert!(area <= 100.0, "the Mocs differ by {area} cells");
}

/// With MinOrder unset, the search for the cells of a large Region starts at
/// a lower order than the default MinOrder when the box around the Region
/// would hold too many cells at the default, and the cells of the initial
/// grid are tested in chunks however many there are.
/// Neither changes the Moc of a Region without holes, so this Circle of
/// radius 80 degrees must give the same cells at MaxOrder 10 from the
/// default initial grid, from a grid at MinOrder 5 and from a grid at order
/// 9 of about a million cells, tested in many chunks.
/// The search along the boundary mesh tests the boundary cells at their
/// centers whatever the starting order, so the three Mocs hold exactly the
/// same cells.
/// MinOrder must report its default whatever order the search started at.
/// In the dev profile this test takes about 28 seconds, nearly all in the
/// MinOrder 9 search of about a million cells, which in release matches the
/// C library's own timing; with `opt-level = 1` on the test profile the two
/// large-Region tests of this file together take under 5 seconds with debug
/// assertions and overflow checks still on.
#[test]
fn the_default_initial_grid_is_bounded() {
    let circ = circle(20.0 * DD2R, 30.0 * DD2R, 80.0 * DD2R);

    let mut moc = Moc::new();
    moc.set_max_order(10).unwrap();
    moc.add_region(CmpOperator::Or, circ.as_ref()).unwrap();
    assert_eq!(moc.min_order(), 5, "the default MinOrder was changed");
    assert!(!moc.test_min_order(), "MinOrder was set");

    let mut moc2 = ordered(10, 5);
    moc2.add_region(CmpOperator::Or, circ.as_ref()).unwrap();

    let mut moc3 = ordered(10, 9);
    moc3.add_region(CmpOperator::Or, circ.as_ref()).unwrap();

    let mut diff = moc.clone();
    diff.add_region(CmpOperator::Xor, &moc2).unwrap();
    assert_eq!(
        diff.moc_length().unwrap(),
        0,
        "the default initial grid gives cells different from a grid at order 5"
    );

    let mut diff = moc.clone();
    diff.add_region(CmpOperator::Xor, &moc3).unwrap();
    assert_eq!(
        diff.moc_length().unwrap(),
        0,
        "a grid at order 9 gives cells different from the default initial grid"
    );

    assert!(
        moc.moc_length().unwrap() >= 1000,
        "the Moc is too small to be a test"
    );
}

/// The wall time of adding a Circle of radius 80 degrees to a Moc at
/// MaxOrder 14, 16 and 18 with MinOrder unset, which the bounded initial
/// grid keeps to seconds and the memory to hundreds of megabytes.
/// Run under `/usr/bin/time -v` to see the peak memory.
#[test]
#[ignore = "a timing, not a check; run with --release -- --ignored --nocapture"]
fn large_circle_timing() {
    let circ = circle(20.0 * DD2R, 30.0 * DD2R, 80.0 * DD2R);
    for maxorder in [14, 16, 18] {
        let mut moc = Moc::new();
        moc.set_max_order(maxorder).unwrap();
        let start = std::time::Instant::now();
        moc.add_region(CmpOperator::Or, circ.as_ref()).unwrap();
        let elapsed = start.elapsed();
        assert!(
            moc.moc_length().unwrap() > 0,
            "the Moc at MaxOrder {maxorder} is empty"
        );
        println!(
            "MaxOrder {maxorder}: {:.2} s, {} cells",
            elapsed.as_secs_f64(),
            moc.moc_length().unwrap()
        );
    }
}

#[test]
fn check_oversample_negate() {
    let mut reg = circle(1.2, 0.3, 0.2);
    reg.negate();
    let mut over = ordered(5, 6);
    over.add_region(CmpOperator::Or, reg.as_ref()).unwrap();
    let sky = 4.0 * PI * (180.0 * 60.0 / PI).powi(2);
    assert!(over.moc_area() <= sky, "{} > {sky}", over.moc_area());
}

/// testmoc.c `checkBruteForceCentre`: a MinOrder equal to MaxOrder tests
/// every cell of the bounding box at its center. A Circle of radius 2
/// arc-minutes about the middle of the bounding box of one cell at order 8
/// holds that cell's center and no other, so the Moc is that one cell. The
/// cell is a diamond in the equatorial zone, symmetric in RA and in
/// sin(Dec).
#[test]
fn check_brute_force_centre() {
    let npix = 340025;
    let mut one = Moc::new();
    one.set_max_order(8).unwrap();
    one.add_cell(CmpOperator::Or, 8, npix).unwrap();
    let (lbnd, ubnd) = one.get_region_bounds().unwrap();
    let centre = [0.5 * (lbnd[0] + ubnd[0]), 0.5 * (lbnd[1] + ubnd[1])];

    let radius = 2.0 * PI / (180.0 * 60.0);
    let circle = circle(centre[0], centre[1], radius);
    let moc = moc_of_region(circle.as_ref(), 8, Some(8));
    assert_eq!(
        moc.moc_length().unwrap(),
        1,
        "the Moc is not the one cell whose center is in the Circle"
    );
    assert!(
        moc.test_cell(8, npix, false).unwrap(),
        "the cell whose center is in the Circle is missing"
    );
}

/// testmoc.c `checkSmallCircleDefault`: a Circle of radius 0.3 degrees at
/// MaxOrder 8 starts the default search at order 3, whose cells are far
/// larger than the Circle; the default search finds the cells the oracle
/// does.
#[test]
fn check_small_circle_default() {
    let circle = circle(30.0 * DD2R, 20.0 * DD2R, 0.3 * DD2R);
    let moc = moc_of_region(circle.as_ref(), 8, None);
    let oracle = moc_of_region(circle.as_ref(), 8, Some(8));
    assert_ne!(
        moc.moc_length().unwrap(),
        0,
        "the default search gives an empty Moc"
    );
    same_cells(&moc, &oracle, "the default search differs from the oracle");
}

/// testmoc.c `checkUnknownSystemError`: a SkyFrame whose System is Unknown
/// has no conversion to ICRS, so neither a Region nor a pixel mask in such a
/// Frame can be added to a Moc. Both report AST__NOCNV and leave the Moc as
/// it was.
#[test]
fn check_unknown_system_error() {
    let sf = SkyFrame::new(SkySystem::Unknown);
    let circle = CircleBuilder::new(sf.clone(), vec![0.2, 0.3])
        .unwrap()
        .edge_point(vec![0.2, 0.32])
        .build()
        .unwrap();
    let mut moc = Moc::new();
    moc.set_max_order(8).unwrap();
    moc.add_cell(CmpOperator::Or, 2, 7).unwrap();
    let before = moc.clone();

    let err = moc.add_region(CmpOperator::Or, &circle).unwrap_err();
    assert_eq!(
        err.code(),
        ErrorCode::Nocnv,
        "add_region did not report AST__NOCNV: {err}"
    );
    assert!(
        err.message().contains("(System=Unknown) to ICRS."),
        "add_region reported an unexpected message: {err}"
    );
    assert!(equal(&moc, &before), "add_region changed the Moc");

    let grid = BasicFrameBuilder::new(2).domain("GRID").build().unwrap();
    let mut wcs = FrameSet::new(Box::new(grid));
    wcs.add_frame(
        FrameRef::Base,
        Box::new(ZoomMap::new(2, 0.001).unwrap()),
        Box::new(sf),
    )
    .unwrap();
    let data = [1.0_f32; 4];
    let err = moc
        .add_pixel_mask(
            CmpOperator::Or,
            &wcs,
            0.0_f32,
            PixelOper::Gt,
            None,
            &data,
            [2, 2],
        )
        .unwrap_err();
    assert_eq!(
        err.code(),
        ErrorCode::Nocnv,
        "add_pixel_mask did not report AST__NOCNV: {err}"
    );
    assert!(
        err.message().contains("(System=Unknown) to ICRS."),
        "add_pixel_mask reported an unexpected message: {err}"
    );
    assert!(equal(&moc, &before), "add_pixel_mask changed the Moc");
}

/// The CmpRegion combining `a` and `b` with `op`.
fn cmp(a: Box<dyn Region>, b: Box<dyn Region>, op: CmpOperator) -> Box<dyn Region> {
    Box::new(
        CmpRegionBuilder::from_dyn(a, b, op)
            .unwrap()
            .build()
            .unwrap(),
    )
}

/// The Box in an ICRS SkyFrame with center `centre` and corner `corner`.
fn sky_box(centre: [f64; 2], corner: [f64; 2]) -> Box<dyn Region> {
    Box::new(
        BoxRegionBuilder::new(icrs(), centre.to_vec(), corner.to_vec())
            .unwrap()
            .build()
            .unwrap(),
    )
}

/// testmoc.c `checkHoleAndIsland`: a hole and an island of radius 0.1
/// degrees, far smaller than the cells of the default starting grid at
/// MaxOrder 10, are found by the default search, which gives the oracle's
/// cells; the Moc, used as a Mapping, maps the hole's center to bad and the
/// island's center to a good position.
#[test]
fn check_hole_and_island() {
    let c1 = [100.0 * DD2R, -20.0 * DD2R];
    let c2 = [107.0 * DD2R, -20.0 * DD2R];
    let (rbig, rsmall) = (5.0 * DD2R, 0.1 * DD2R);
    let big = circle(c1[0], c1[1], rbig);
    let mut hole = circle(c1[0], c1[1], rsmall);
    hole.negate();
    let island = circle(c2[0], c2[1], rsmall);
    let cut = cmp(big, hole, CmpOperator::And);
    let shape = cmp(cut, island, CmpOperator::Or);

    let moc = moc_of_region(shape.as_ref(), 10, None);
    let oracle = moc_of_region(shape.as_ref(), 10, Some(10));
    same_cells(&moc, &oracle, "the default search differs from the oracle");

    let (xout, _) = Mapping::tran2(&moc, &[c1[0], c2[0]], &[c1[1], c2[1]], true).unwrap();
    assert_eq!(xout[0], BAD_VALUE, "the hole is filled in");
    assert_ne!(xout[1], BAD_VALUE, "the island is missing");
}

/// testmoc.c `checkThinPolygon`: a Polygon 2 degrees long and 0.04 degrees
/// wide, thinner than a cell at MaxOrder 10, is found cell by cell. The
/// vertices run so that the inside is the strip, which the first assertion
/// guards; the oracle is not empty and the default search gives its cells.
#[test]
fn check_thin_polygon() {
    let xs = [202.0, 200.0, 200.0, 202.0];
    let ys = [9.98, 9.98, 10.02, 10.02];
    let vertices = xs
        .iter()
        .zip(&ys)
        .map(|(&x, &y)| vec![x * DD2R, y * DD2R])
        .collect();
    let spike = PolygonBuilder::new(icrs(), vertices)
        .unwrap()
        .build()
        .unwrap();
    let (xout, _) = Mapping::tran2(&spike, &[201.0 * DD2R], &[10.0 * DD2R], true).unwrap();
    assert_ne!(xout[0], BAD_VALUE, "the Polygon's inside is not the strip");

    let moc = moc_of_region(&spike, 10, None);
    let oracle = moc_of_region(&spike, 10, Some(10));
    assert_ne!(oracle.moc_length().unwrap(), 0, "the oracle finds no cell");
    same_cells(&moc, &oracle, "the default search differs from the oracle");
}

/// testmoc.c `checkCircleOnSeam`: a Circle of radius 10 degrees centered on
/// RA 0, Dec 0, whose boundary mesh may touch a facet seam of the
/// projection chosen for the search, gives the oracle's cells at MaxOrder 9.
#[test]
fn check_circle_on_seam() {
    let circle = circle(0.0, 0.0, 10.0 * DD2R);
    let moc = moc_of_region(circle.as_ref(), 9, None);
    let oracle = moc_of_region(circle.as_ref(), 9, Some(9));
    same_cells(&moc, &oracle, "the default search differs from the oracle");
}

/// testmoc.c `checkNegatedDefault`: a negated Circle gives the oracle's
/// cells of its complement at MaxOrder 8, and keeps its Negated attribute.
#[test]
fn check_negated_default() {
    let mut circle = circle(250.0 * DD2R, -40.0 * DD2R, 10.0 * DD2R);
    circle.negate();
    let moc = moc_of_region(circle.as_ref(), 8, None);
    let oracle = moc_of_region(circle.as_ref(), 8, Some(8));
    same_cells(&moc, &oracle, "the default search differs from the oracle");
    assert!(
        circle.is_negated(),
        "the Region's Negated attribute was cleared"
    );
}

/// testmoc.c `checkCallerMeshSize`: a Circle with MeshSize 20 gives the
/// oracle's cells at MaxOrder 9, and the search leaves the caller's
/// MeshSize at 20.
#[test]
fn check_caller_mesh_size() {
    let mut circle = circle(300.0 * DD2R, 60.0 * DD2R, 4.0 * DD2R);
    circle.set_mesh_size(20);
    let moc = moc_of_region(circle.as_ref(), 9, None);
    let oracle = moc_of_region(circle.as_ref(), 9, Some(9));
    same_cells(&moc, &oracle, "the default search differs from the oracle");
    assert_eq!(circle.mesh_size(), 20, "the caller's MeshSize was changed");
}

/// testmoc.c `checkLowOrderDefault`: at MaxOrder 2 the default MinOrder is
/// 0, so the search starts from the twelve base cells, and a Circle of
/// radius 40 degrees gives the oracle's cells.
#[test]
fn check_low_order_default() {
    let circle = circle(80.0 * DD2R, 10.0 * DD2R, 40.0 * DD2R);
    let moc = moc_of_region(circle.as_ref(), 2, None);
    let oracle = moc_of_region(circle.as_ref(), 2, Some(2));
    same_cells(&moc, &oracle, "the default search differs from the oracle");
}

/// testmoc.c `checkNullRegionMoc`: a NullRegion has no usable boundary
/// mesh, so the search falls back to the nine-point classification and
/// gives an empty Moc at MaxOrder 6 without error.
#[test]
fn check_null_region_moc() {
    let null = NullRegionBuilder::new(icrs()).build().unwrap();
    let moc = moc_of_region(&null, 6, None);
    assert_eq!(
        moc.moc_length().unwrap(),
        0,
        "a NullRegion gives a non-empty Moc"
    );
}

/// testmoc.c `checkStcsFigure`: the STC-S document of figure 1 of the ADASS
/// 2010 paper on the Moc class, read from the corpus with StcsArea set and
/// StcsCoords and StcsProps clear: a union of Circles, an intersection with
/// a hole and a notch, and a Box. At MaxOrder 10 the oracle holds at least
/// 1000 cells and the default search gives them; at MaxOrder 12 the default
/// search gives the 37009 cells the C oracle gives.
#[test]
fn check_stcs_figure() {
    let text = crate::common::stcs_corpus::text_of("adass2010-figure1");
    let mut chan = StcsChan::from_string(&text);
    chan.set_stcs_area(true);
    chan.set_stcs_coords(false);
    chan.set_stcs_props(false);
    let figure = chan
        .read()
        .unwrap()
        .and_then(AnyObject::into_region)
        .expect("the STC-S document did not read as a Region");

    let moc = moc_of_region(figure.as_ref(), 10, None);
    let oracle = moc_of_region(figure.as_ref(), 10, Some(10));
    assert!(
        oracle.moc_length().unwrap() >= 1000,
        "the Moc is too small to be a test"
    );
    same_cells(
        &moc,
        &oracle,
        "the default search differs from the oracle at MaxOrder 10",
    );

    let moc = moc_of_region(figure.as_ref(), 12, None);
    assert_eq!(
        moc.moc_length().unwrap(),
        37009,
        "the default search at MaxOrder 12 does not give the pinned cell count"
    );
}

/// testmoc.c `checkCompoundKeepsSmallPiece`: a Box of 3 by 2 degrees
/// clipped by a Circle of radius 60 degrees keeps only a 2 degree arc of
/// the Circle's boundary, which must still be sampled at one point per cell
/// along that arc; the default search gives the oracle's cells.
#[test]
fn check_compound_keeps_small_piece() {
    let circle = circle(180.0 * DD2R, 0.0, 60.0 * DD2R);
    let b = sky_box([239.5 * DD2R, 0.0], [241.0 * DD2R, 1.0 * DD2R]);
    let piece = cmp(circle, b, CmpOperator::And);
    let moc = moc_of_region(piece.as_ref(), 10, None);
    let oracle = moc_of_region(piece.as_ref(), 10, Some(10));
    same_cells(&moc, &oracle, "the default search differs from the oracle");
}

/// testmoc.c `checkCompoundWithMoc`: a Moc of order 7 used as a component
/// of a CmpRegion, joined to a Circle, has a mesh of its boundary cell
/// corners at its own order whatever MeshSize says; the default search at
/// MaxOrder 10 gives the oracle's cells.
#[test]
fn check_compound_with_moc() {
    let c7 = circle(50.0 * DD2R, 40.0 * DD2R, 3.0 * DD2R);
    let part = moc_of_region(c7.as_ref(), 7, Some(7));
    let c10 = circle(54.0 * DD2R, 40.0 * DD2R, 2.0 * DD2R);
    let shape = cmp(Box::new(part), c10, CmpOperator::Or);
    let moc = moc_of_region(shape.as_ref(), 10, None);
    let oracle = moc_of_region(shape.as_ref(), 10, Some(10));
    same_cells(&moc, &oracle, "the default search differs from the oracle");
}

/// testmoc.c `checkStcCompound`: the clipped Circle of
/// `check_compound_keeps_small_piece` wrapped in an StcResourceProfile and
/// joined to a small Circle nearby is still found and sampled densely; the
/// default search gives the oracle's cells.
#[test]
fn check_stc_compound() {
    let circle1 = circle(180.0 * DD2R, 0.0, 60.0 * DD2R);
    let b = sky_box([239.5 * DD2R, 0.0], [241.0 * DD2R, 1.0 * DD2R]);
    let piece = cmp(circle1, b, CmpOperator::And);
    let stc = StcResourceProfileBuilder::from_dyn(piece).build().unwrap();
    let small = circle(240.0 * DD2R, 3.0 * DD2R, 0.5 * DD2R);
    let shape = cmp(Box::new(stc), small, CmpOperator::Or);
    let moc = moc_of_region(shape.as_ref(), 10, None);
    let oracle = moc_of_region(shape.as_ref(), 10, Some(10));
    same_cells(&moc, &oracle, "the default search differs from the oracle");
}

/// testmoc.c `checkMappedNestedCompound`: a CmpRegion built in FK5 and
/// mapped into Galactic coordinates, then joined to a Galactic Circle. The
/// leaves of the mapped CmpRegion are measured through its Mapping, so the
/// 0.1 degree hole is not filled in and the default search gives the
/// oracle's cells.
#[test]
fn check_mapped_nested_compound() {
    let mut fk5 = SkyFrame::new(SkySystem::Fk5);
    let mut gal = SkyFrame::new(SkySystem::Galactic);
    let c1 = [100.0 * DD2R, -20.0 * DD2R];
    let (r1, r2, r3) = (5.0 * DD2R, 0.1 * DD2R, 2.0 * DD2R);
    let fk5_circle = |r: f64| -> Box<dyn Region> {
        Box::new(
            CircleBuilder::new(fk5.clone(), c1.to_vec())
                .unwrap()
                .radius(r)
                .build()
                .unwrap(),
        )
    };
    let disc = fk5_circle(r1);
    let mut hole = fk5_circle(r2);
    hole.negate();
    let piece = cmp(disc, hole, CmpOperator::And);
    let fs = fk5
        .convert_to(&mut gal, &[])
        .unwrap()
        .expect("no conversion from FK5 to Galactic");
    let mapped = piece.map_region(&fs, &gal).unwrap();
    let (gx, gy) = Mapping::tran2(&fs, &[c1[0]], &[c1[1]], true).unwrap();
    let c3 = [gx[0] + 3.0 * DD2R, gy[0]];
    let other: Box<dyn Region> = Box::new(
        CircleBuilder::new(gal.clone(), c3.to_vec())
            .unwrap()
            .radius(r3)
            .build()
            .unwrap(),
    );
    let shape = cmp(mapped, other, CmpOperator::Or);
    let moc = moc_of_region(shape.as_ref(), 10, None);
    let oracle = moc_of_region(shape.as_ref(), 10, Some(10));
    same_cells(&moc, &oracle, "the default search differs from the oracle");
}

/// testmoc.c `checkCoarseMeshSizeBox`: a MeshSize of 5 set by the caller on
/// a Circle of radius 60 degrees does not shrink the bounding box of the
/// search, so the default and the exhaustive searches at MaxOrder 8 give
/// the cells the Circle gives with the default MeshSize, and the caller's
/// MeshSize stays 5.
#[test]
fn check_coarse_mesh_size_box() {
    let circle1 = circle(100.0 * DD2R, -20.0 * DD2R, 60.0 * DD2R);
    let mut coarse = circle(100.0 * DD2R, -20.0 * DD2R, 60.0 * DD2R);
    coarse.set_mesh_size(5);
    let plain = moc_of_region(circle1.as_ref(), 8, None);
    let moc = moc_of_region(coarse.as_ref(), 8, None);
    let oracle = moc_of_region(coarse.as_ref(), 8, Some(8));
    same_cells(
        &moc,
        &plain,
        "the default search with MeshSize 5 differs from the default MeshSize",
    );
    same_cells(
        &oracle,
        &plain,
        "the exhaustive search with MeshSize 5 differs from the default MeshSize",
    );
    assert_eq!(coarse.mesh_size(), 5, "the caller's MeshSize was changed");
}

#[test]
fn check_moc_string_errors() {
    for bad in [
        "5",
        "5 6",
        "3/10-5",
        "4294967301/1",
        "0/12",
        "{\"0\":[12]}",
        "3/18446744073709551621",
    ] {
        let err = Moc::new()
            .add_moc_string(CmpOperator::Or, false, -1, bad)
            .unwrap_err();
        assert_eq!(err.code(), ErrorCode::Inmoc, "{bad}");
    }
}

#[test]
fn check_empty_json() {
    assert_eq!(Moc::new().get_moc_string(true).unwrap(), "{}");
    let mut moc = Moc::new();
    moc.set_max_order(3).unwrap();
    assert!(
        moc.add_moc_string(CmpOperator::Or, false, -1, "{}")
            .unwrap()
    );
    assert_eq!(moc.moc_length().unwrap(), 0);
}

#[test]
fn check_parse_error_leaves_moc() {
    let mut moc = Moc::new();
    moc.set_max_order(3).unwrap();
    moc.add_cell(CmpOperator::Or, 2, 7).unwrap();
    let before = moc.clone();
    let err = moc
        .add_moc_string(CmpOperator::Or, false, -1, "{\"1\":[3]")
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::Inmoc);
    assert!(equal(&moc, &before));
}

#[test]
fn check_bad_nuniq() {
    let mut moc = Moc::new();
    moc.set_max_order(5).unwrap();
    let err = moc
        .add_moc_data(CmpOperator::Or, false, -1, &[20_i64, 0])
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::Inmoc);
    let err = moc
        .add_moc_data(CmpOperator::Or, false, -1, &[20_i32, -5])
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::Inmoc);
    assert_eq!(moc.moc_length().unwrap(), 0);
}

/// testmoc.c `checkCells`: `moc` holds the cells the string MOC `expected`
/// gives at its MaxOrder.
fn check_cells(moc: &Moc, expected: &str) {
    let mut want = Moc::new();
    want.set_max_order(moc.max_order()).unwrap();
    want.add_moc_string(CmpOperator::Or, false, -1, expected)
        .unwrap();
    assert!(equal(moc, &want), "the Moc is not {expected}");
}

/// testmoc.c `checkLargeRange`: a range in a string MOC is read as a range,
/// however many cells it holds; this one is the whole sky at the largest
/// order, 2^57 cells.
#[test]
fn a_large_range_is_read_as_a_range() {
    let mut moc = Moc::new();
    moc.add_moc_string(CmpOperator::Or, false, -1, "27/0-216172782113783807")
        .unwrap();
    check_cells(&moc, "0/0-11 27/");
}

/// A pin whose longitude is far out of range, or infinite, is judged in
/// bounded time: C removes whole turns from such a value before turning it
/// into range one turn at a time (moc.c `RegPins`, upstream `f38b4a9e`). An
/// infinite longitude is on no boundary; a finite one far out of range lands
/// wherever its whole turns leave it.
#[test]
fn a_pin_far_out_of_range_is_judged_in_bounded_time() {
    let mut moc = Moc::new();
    moc.add_cell(CmpOperator::Or, 2, 37).unwrap();
    let dec = mesh(&moc)[0][1];
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let pins = PointSet::from_rows([[1e300, dec], [f64::INFINITY, dec], [-1e300, dec]]);
        let _ = tx.send(moc.reg_pins_mask(&pins, None).map(|(_, mask)| mask));
    });
    let mask = rx
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("took more than 10 s")
        .unwrap();
    assert_eq!(mask.len(), 3);
    assert!(!mask[1], "an infinite longitude is on the boundary");
}

/// `checkEdgePositions`: positions at the poles and on the meridians that
/// divide the polar facets are inside a Moc of the whole sky.
#[test]
fn edge_positions_are_in_a_whole_sky_moc() {
    let lon = [90.0, 225.0, 0.0, 180.0, 270.0, 0.0];
    let lat = [60.0, 90.0, -75.0, 89.9999999, -60.0, -90.0];
    let x: Vec<f64> = lon.iter().map(|v| v * (PI / 180.0)).collect();
    let y: Vec<f64> = lat.iter().map(|v| v * (PI / 180.0)).collect();
    for order in [0, 3, 13, 27] {
        let mut moc = Moc::new();
        moc.set_max_order(order).unwrap();
        moc.add_moc_string(CmpOperator::Or, false, -1, "0/0-11")
            .unwrap();
        let (xo, yo) = moc.tran2(&x, &y, true).unwrap();
        for i in 0..6 {
            assert!(
                xo[i] != BAD_VALUE && yo[i] != BAD_VALUE,
                "order {order}: ({},{}) is outside a Moc of the whole sky",
                lon[i],
                lat[i]
            );
        }
    }
}
