// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! A Moc made from a Region honours the Closed attribute of the Region when
//! the center of a cell lies on the boundary of the Region.
//!
//! A Moc made from a Region holds the cells at its maximum order whose
//! center is inside the Region. A closed Region contains the points on its
//! boundary and an open Region does not, whether or not the Region is
//! negated, so a point on the boundary of a closed Region is inside both the
//! Region and its negation. `Moc::add_region` finds the cells of a Region
//! that covers most of the sky by finding the cells of the rest of the sky,
//! so the test uses Regions whose boundaries pass through the centers of
//! cells and covers both of the cases in which it does that:
//!
//! - a negated Polygon, and a Polygon whose vertices are in clockwise order
//!   (stored as a negated Polygon covering the area outside the vertices);
//! - a CmpRegion holding the sky outside two Polygons, which is not negated
//!   but covers most of the sky.
//!
//! A fourth Region, a Polygon ringing the north pole, has no cell center on
//! its boundary but is searched in an XPH projection, whose gore boundaries
//! pass through the pole and cut the cells they cross in half. Searching for
//! the cells outside it tests points in the unused halves of those cells,
//! which are not on the sky and must not be collected.
//!
//! Each Region is used with Closed true and false, both negated and not
//! negated, at HEALPix order 5 with MinOrder equal to MaxOrder and with the
//! default MinOrder. For every cell center on the sky, the Moc must contain
//! the center if and only if `transform` says that the Region does, and
//! `add_region` must leave the Closed and Negated attributes of the Region
//! unchanged.
//!
//! Each Region is also used with MinOrder two orders above MaxOrder, when
//! `add_region` tests the centers of the cells at MinOrder and coarsens the
//! result to MaxOrder. The cells at MinOrder with a center inside the
//! Region, and those with a center inside its negation, are found from Mocs
//! at the finer order, whose cells are decided from their centers. The Moc
//! at MaxOrder must hold every cell all of whose cells at MinOrder have
//! their center inside the Region and no cell none of which does, and
//! likewise for the negated Region. Whether it holds a cell with some
//! centers inside depends on how `add_region` searched the Region and is
//! not checked (see `docs/issues/c-library-quirks.md`).
//!
//! The cell centers are found from the HEALPix ring formulae (Gorski et al.
//! 2005, ApJ 622, 759). In the equatorial zone, ring i for
//! NSIDE <= i <= 3*NSIDE is at z = 4/3 - 2i/(3*NSIDE) and holds the centers
//! at longitudes (j + s/2)*PI/(2*NSIDE) for j = 0 to 4*NSIDE - 1, where s is
//! 1 if i - NSIDE is even and 0 otherwise. In the north polar cap, ring i
//! for 1 <= i < NSIDE is at z = 1 - i*i/(3*NSIDE*NSIDE) and holds 4i centers
//! at longitudes (j + 1/2)*PI/(2i); the south polar cap is its mirror image.
//! The first Polygon has an edge along the equator and edges along two
//! meridians that hold cell centers, so the centers of 11 cells lie on its
//! boundary. A point within 1.0E-10 radians of an edge of a Polygon in a
//! SkyFrame is on the boundary, so the centers need not be exact.
//! The nested index of a cell at order N is the nested index of its parent
//! at order N-1 shifted left by two bits, so the parent at MaxOrder of a
//! cell that `get_cell` returns at a higher order is its index shifted right
//! by twice the difference in order, and a cell returned at MaxOrder or
//! below covers every cell at MaxOrder whose index it shifts left on to.
//!
//! C ancestor: `reference/starlink-ast/ast_tester/testmocboundary.c`
//! (Starlink/ast pull request 127). Divergences from C: one test per Region
//! shape and one for the boundary count, and each check is an assertion
//! carrying the C's label rather than a counted failure.

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::frames::{SkyFrame, SkySystem};
use starlink_ast::mappings::Mapping;
use starlink_ast::regions::{CmpOperator, CmpRegionBuilder, Moc, Polygon, PolygonBuilder, Region};
use std::f64::consts::PI;
use std::sync::LazyLock;

const ORDER: i32 = 5;
const NSIDE: i64 = 1 << ORDER;
const NCELL: usize = (12 * NSIDE * NSIDE) as usize;
const OVERSAMPLE: i32 = 2;
const D2R: f64 = 0.017453292519943295;

/// The longitude and latitude ranges, in degrees, of the two Polygons. The
/// first has its corners at cell centers.
const BOX1: [f64; 4] = [7.03125, 18.28125, 0.0, 8.0];
const BOX2: [f64; 4] = [200.0, 210.0, -30.0, -20.0];

/// The latitude, in degrees, of the vertices of the Polygon ringing the
/// north pole, and their number.
const RINGLAT: f64 = 80.0;
const NRING: usize = 8;

/// The Regions used.
#[derive(Clone, Copy)]
enum Shape {
    Polygon,
    Clockwise,
    CmpRegion,
    Polar,
}

impl Shape {
    fn name(self) -> &'static str {
        match self {
            Shape::Polygon => "Polygon",
            Shape::Clockwise => "clockwise Polygon",
            Shape::CmpRegion => "sky outside two Polygons",
            Shape::Polar => "Polygon round the north pole",
        }
    }
}

/// The centers of the cells at order `ORDER`, in radians, as longitude and
/// latitude columns.
static CENTRES: LazyLock<(Vec<f64>, Vec<f64>)> = LazyLock::new(find_centres);

fn find_centres() -> (Vec<f64>, Vec<f64>) {
    let nside = NSIDE as f64;
    let mut lon = Vec::with_capacity(NCELL);
    let mut lat = Vec::with_capacity(NCELL);

    // The north polar cap, then the equatorial zone, then the south polar
    // cap.
    for i in 1..NSIDE {
        let z = 1.0 - (i * i) as f64 / (3.0 * nside * nside);
        for j in 0..4 * i {
            lon.push((j as f64 + 0.5) * PI / (2 * i) as f64);
            lat.push(z.asin());
        }
    }
    for i in NSIDE..=3 * NSIDE {
        let z = 4.0 / 3.0 - 2.0 * i as f64 / (3.0 * nside);
        let s = if (i - NSIDE) % 2 == 0 { 1.0 } else { 0.0 };
        for j in 0..4 * NSIDE {
            lon.push((j as f64 + 0.5 * s) * PI / (2.0 * nside));
            lat.push(z.asin());
        }
    }
    for i in (1..NSIDE).rev() {
        let z = 1.0 - (i * i) as f64 / (3.0 * nside * nside);
        for j in 0..4 * i {
            lon.push((j as f64 + 0.5) * PI / (2 * i) as f64);
            lat.push(-z.asin());
        }
    }
    assert_eq!(
        lon.len(),
        NCELL,
        "Found {} cell centres, expected {NCELL}",
        lon.len()
    );
    (lon, lat)
}

fn centres() -> PointSet {
    PointSet::from_columns(&[&CENTRES.0, &CENTRES.1]).unwrap()
}

fn icrs() -> SkyFrame {
    SkyFrame::new(SkySystem::Icrs)
}

/// A Polygon spanning the given ranges of longitude and latitude. Its
/// vertices are anti-clockwise, so that it covers the area inside them,
/// unless `clockwise`.
fn polygon(bx: &[f64; 4], clockwise: bool, closed: bool) -> Polygon {
    let lon = [bx[0], bx[1], bx[1], bx[0]];
    let lat = [bx[3], bx[3], bx[2], bx[2]];
    let vertices = (0..4)
        .map(|i| {
            let j = if clockwise { 3 - i } else { i };
            vec![lon[j] * D2R, lat[j] * D2R]
        })
        .collect();
    let mut poly = PolygonBuilder::new(icrs(), vertices)
        .unwrap()
        .build()
        .unwrap();
    poly.set_closed(closed);
    poly
}

/// A Polygon whose vertices ring the north pole at latitude `RINGLAT`, in
/// order of decreasing longitude so that it covers the polar cap.
fn ring(closed: bool) -> Polygon {
    let vertices = (0..NRING)
        .map(|i| {
            vec![
                (360.0 - 360.0 * i as f64 / NRING as f64) * D2R,
                RINGLAT * D2R,
            ]
        })
        .collect();
    let mut poly = PolygonBuilder::new(icrs(), vertices)
        .unwrap()
        .build()
        .unwrap();
    poly.set_closed(closed);
    poly
}

fn make_region(shape: Shape, closed: bool) -> Box<dyn Region> {
    match shape {
        Shape::CmpRegion => {
            let mut result = polygon(&BOX1, false, closed);
            result.negate();
            let mut hole = polygon(&BOX2, false, closed);
            hole.negate();
            Box::new(
                CmpRegionBuilder::new(result, hole, CmpOperator::And)
                    .unwrap()
                    .build()
                    .unwrap(),
            )
        }
        Shape::Polar => Box::new(ring(closed)),
        Shape::Polygon | Shape::Clockwise => {
            Box::new(polygon(&BOX1, matches!(shape, Shape::Clockwise), closed))
        }
    }
}

/// Whether `transform` through `map` leaves each position good.
fn inside(map: &dyn Mapping, pts: &PointSet) -> Vec<bool> {
    let out = map.transform(pts, true).unwrap();
    (0..out.npoint())
        .map(|i| out.point(i)[0] != BAD_VALUE)
        .collect()
}

/// The test has cell centers on the boundary of the first Polygon: inside it
/// when it is closed and outside it when it is open. The Polygon round the
/// pole covers the pole.
#[test]
fn cell_centres_lie_on_the_polygon_boundary() {
    let pts = centres();
    let closed = inside(&polygon(&BOX1, false, true), &pts);
    let open = inside(&polygon(&BOX1, false, false), &pts);
    let nbound = closed.iter().zip(&open).filter(|&(&c, &o)| c && !o).count();
    assert_eq!(
        nbound, 11,
        "Expected 11 cell centres on the boundary of the Polygon, found {nbound}"
    );

    let pole = PointSet::from_rows([[0.0, 90.0 * D2R]]);
    assert!(
        inside(&ring(true), &pole)[0],
        "The Polygon round the north pole does not contain the pole"
    );
}

/// The Moc of the Region at `ORDER`, with MinOrder equal to MaxOrder if
/// `minorder` and otherwise at its default, must agree with the Region at
/// every cell center, and leave Closed and Negated unchanged.
fn check(shape: Shape, closed: bool, negated: bool, minorder: bool) {
    let mut reg = make_region(shape, closed);
    if negated {
        reg.negate();
    }
    let closed0 = reg.is_closed();
    let negated0 = reg.is_negated();
    let which = if minorder { "MaxOrder as" } else { "default" };
    let label = format!(
        "{}, Closed={}, Negated={}, {which} MinOrder",
        shape.name(),
        i32::from(closed),
        i32::from(negated)
    );

    let mut moc = Moc::new();
    moc.set_max_order(ORDER).unwrap();
    if minorder {
        moc.set_min_order(ORDER);
    }
    moc.add_region(CmpOperator::Or, reg.as_ref()).unwrap();

    let pts = centres();
    let in_region = inside(reg.as_ref(), &pts);
    let in_moc = inside(&moc, &pts);
    let nin = in_region.iter().filter(|&&r| r).count();
    let nwrong = in_region
        .iter()
        .zip(&in_moc)
        .filter(|&(&r, &m)| r != m)
        .count();
    assert_eq!(
        nwrong, 0,
        "{label}: the Moc disagrees with the Region at {nwrong} of the {NCELL} cell centres \
         ({nin} inside the Region)"
    );
    assert!(
        reg.is_closed() == closed0 && reg.is_negated() == negated0,
        "{label}: add_region changed Closed or Negated"
    );
}

/// Flag the cells at `ORDER` that hold any, and all, of the cells of a Moc
/// at a higher order. A cell that `get_cell` returns at `ORDER` or below
/// covers all its descendants at `ORDER`.
fn parents(fine: &Moc) -> (Vec<bool>, Vec<bool>) {
    let mut any = vec![false; NCELL];
    let mut all = vec![false; NCELL];
    let ncell = fine.moc_length().unwrap();
    for icell in 0..ncell {
        let (order, npix) = fine.get_cell(icell as i32).unwrap();
        if order <= ORDER {
            let shift = 2 * (ORDER - order);
            for k in (npix << shift)..((npix + 1) << shift) {
                any[k as usize] = true;
                all[k as usize] = true;
            }
        } else {
            any[(npix >> (2 * (order - ORDER))) as usize] = true;
        }
    }
    (any, all)
}

/// A Moc made with MinOrder above MaxOrder, checked against the cells at
/// MinOrder whose centers are inside the Region, found from a Moc at
/// MinOrder: it must hold every cell at MaxOrder all of whose cells at
/// MinOrder are inside and no cell none of whose cells are inside.
fn check_coarse(label: &str, reg: &dyn Region) {
    let mut fine = Moc::new();
    fine.set_max_order(ORDER + OVERSAMPLE).unwrap();
    fine.set_min_order(ORDER + OVERSAMPLE);
    fine.add_region(CmpOperator::Or, reg).unwrap();
    let mut coarse = Moc::new();
    coarse.set_max_order(ORDER).unwrap();
    coarse.set_min_order(ORDER + OVERSAMPLE);
    coarse.add_region(CmpOperator::Or, reg).unwrap();

    let (any, all) = parents(&fine);
    let mut nmiss = 0;
    let mut nspurious = 0;
    for k in 0..NCELL {
        let incoarse = coarse.test_cell(ORDER, k as i64, true).unwrap();
        if all[k] && !incoarse {
            nmiss += 1;
        }
        if !any[k] && incoarse {
            nspurious += 1;
        }
    }
    assert!(
        nmiss == 0 && nspurious == 0,
        "{label}, MinOrder {OVERSAMPLE} above MaxOrder: the Moc omits {nmiss} cells with every \
         cell centre at MinOrder inside the Region and holds {nspurious} cells with none"
    );
}

/// The Mocs made with MinOrder above MaxOrder for a Region and for its
/// negation.
fn check_oversampled(shape: Shape, closed: bool, negated: bool) {
    let mut reg = make_region(shape, closed);
    if negated {
        reg.negate();
    }
    let label = format!(
        "{}, Closed={}, Negated={}",
        shape.name(),
        i32::from(closed),
        i32::from(negated)
    );
    check_coarse(&label, reg.as_ref());

    reg.negate();
    check_coarse(&format!("{label}, negated again"), reg.as_ref());
}

fn run(shape: Shape) {
    for closed in [true, false] {
        for negated in [false, true] {
            for minorder in [true, false] {
                check(shape, closed, negated, minorder);
            }
            check_oversampled(shape, closed, negated);
        }
    }
}

#[test]
fn polygon_with_cell_centres_on_its_boundary() {
    run(Shape::Polygon);
}

#[test]
fn clockwise_polygon() {
    run(Shape::Clockwise);
}

#[test]
fn sky_outside_two_polygons() {
    run(Shape::CmpRegion);
}

#[test]
fn polygon_round_the_north_pole() {
    run(Shape::Polar);
}
