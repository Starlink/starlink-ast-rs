// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! `mask` treats the boundary of a Region as its Closed attribute requires.
//!
//! The Closed attribute says whether the points on the boundary of a Region
//! are inside it, so masking the inside of a Region must set exactly the
//! pixel centers the Region's own transformation reports as inside, and
//! masking the outside exactly the rest: the two masks are complements of
//! each other, and `mask` leaves Closed and Negated as it found them.
//!
//! C ancestor: `reference/starlink-ast/ast_tester/testmaskboundary.c`
//! (Starlink/ast pull request 126).
//! Each Region is defined in a 2-dimensional Frame used directly as the
//! grid coordinate system and placed so that its boundary passes through
//! several pixel centers; every combination of Closed and Negated is tested,
//! except for a PointList (Closed has no effect on one) and a CmpRegion
//! whose components differ in Closed (setting Closed on it sets both), for
//! which only Negated is varied.
//! At unit scale each Region is masked on a grid just larger than it and on
//! a much larger one; scaled by 10 its bounding box holds more than 1024
//! pixels, so `resample` simplifies the Region before using it; scaled by
//! 180 the Box and the Circle have bounding boxes of more than 500000
//! pixels, which `mask` classifies in three chunks of about 240 rows, two
//! of which end part way through the Region.
//! The inside mask is compared with the membership `transform` gives, for a
//! Polygon only within its bounding box (its transformation can misreport
//! the points beyond a vertex on the line from its interior reference point
//! through the vertex; see `docs/issues/c-library-quirks.md`), and not for
//! the Ellipse at scale 10, whose simplification rounds its parameters so
//! that a pixel center on its boundary can fall on either side of the
//! simplified boundary.
//! The case of Starlink/ast issue 125 is also tested: a Polygon in a
//! SkyFrame masked through a TAN Mapping with 0.1 arcsecond pixels, whose
//! edges pass 1.0E-4 pixels, about 4.8E-11 radians, outside 40 pixel
//! centers, within the 1.0E-10 radians a SkyFrame treats as on the edge.
//!
//! Divergences from C: each `checkShapes` scale, `checkChunks` and `checkSky`
//! is one test, and each check is an assertion carrying the C's label
//! rather than a counted failure.

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::frames::{BasicFrame, BasicFrameBuilder, FrameRef, SkyFrame};
use starlink_ast::mappings::Mapping;
use starlink_ast::regions::{
    BoxRegionBuilder, CircleBuilder, CmpOperator, CmpRegionBuilder, EllipseBuilder,
    IntervalBuilder, PointListBuilder, Polygon, PolygonBuilder, Region, mask,
};
use starlink_ast::{AnyObject, Channel, FitsChan};

/// The pixel index bounds of a grid.
type Grid = ([i64; 2], [i64; 2]);

fn grid_frame() -> BasicFrame {
    BasicFrameBuilder::new(2).domain("GRID").build().unwrap()
}

/// Grids for the Regions at unit scale: one just larger than the Regions,
/// and one much larger.
const GRIDS_1: [Grid; 2] = [([-1, -1], [7, 7]), ([-20, -20], [30, 30])];

/// A grid for the Regions scaled up by a factor of 10, whose bounding boxes
/// then hold more than 1024 pixels.
const GRIDS_10: [Grid; 1] = [([-10, -10], [70, 70])];

/// A grid for the Box and Circle scaled up by a factor of 180, whose
/// bounding boxes then hold more than 500000 pixels and are masked in
/// several chunks.
const GRID_180: Grid = ([-5, -5], [905, 905]);

#[test]
fn shapes_at_unit_scale() {
    check_shapes(1.0, false, &GRIDS_1);
}

#[test]
fn shapes_at_scale_10() {
    check_shapes(10.0, true, &GRIDS_10);
}

#[test]
fn box_and_circle_in_chunks_at_scale_180() {
    check_chunks(180.0, GRID_180);
}

#[test]
fn sky_polygon_through_a_tan_mapping() {
    check_sky();
}

/// Check the masks of each kind of Region, with every coordinate that
/// defines it multiplied by `s`, on each of the grids. `simplified` is true
/// if the bounding boxes of the Regions hold more than 1024 pixels at this
/// scale, so that `mask` uses simplified Regions; the inside mask of the
/// Ellipse is then not compared with `transform`. The pixel centers named
/// below are those at unit scale.
fn check_shapes(s: f64, simplified: bool, grids: &[Grid]) {
    let frm = grid_frame();

    // Corners of a box whose edges run through the pixel centers at x=1,
    // x=5, y=1 and y=5.
    let c1 = [1.0 * s, 1.0 * s];
    let c2 = [5.0 * s, 5.0 * s];

    // A circle of radius 2 centered on pixel (3,3), which passes through the
    // pixel centers (1,3), (5,3), (3,1) and (3,5).
    let centre = vec![3.0 * s, 3.0 * s];
    let radius = 2.0 * s;

    // An ellipse centered on (3,3) with semi-axes of 2 along x and 1.5 along
    // y, which passes through the pixel centers (1,3) and (5,3), and through
    // 12 pixel centers when scaled by 10.
    let axis1 = vec![5.0 * s, 3.0 * s];
    let axis2 = vec![3.0 * s, 4.5 * s];

    // Polygon vertices: a square with the same edges as the box, and a
    // triangle whose sloping edge (x+y=6) passes through the pixel centers
    // (1,5), (2,4), (3,3), (4,2) and (5,1). The vertices of both lie at the
    // corners of their bounding boxes, so the points beyond a vertex on a
    // line from the Polygon's interior reference point, along which the
    // Polygon's transformation may count the boundary crossings wrongly,
    // all lie outside the box.
    let sq = vec![
        vec![1.0 * s, 1.0 * s],
        vec![5.0 * s, 1.0 * s],
        vec![5.0 * s, 5.0 * s],
        vec![1.0 * s, 5.0 * s],
    ];
    let tri = vec![
        vec![0.75 * s, 0.45 * s],
        vec![5.55 * s, 0.45 * s],
        vec![0.75 * s, 5.25 * s],
    ];

    // Two points that coincide with the pixel centers (1,3) and (4,3).
    let pts = vec![vec![1.0 * s, 3.0 * s], vec![4.0 * s, 3.0 * s]];

    let box_region = BoxRegionBuilder::from_bounds(frm.clone(), &c1, &c2)
        .unwrap()
        .build()
        .unwrap();
    let interval = IntervalBuilder::new(frm.clone(), c1.to_vec(), c2.to_vec())
        .unwrap()
        .build()
        .unwrap();
    let circle = CircleBuilder::new(frm.clone(), centre.clone())
        .unwrap()
        .radius(radius)
        .build()
        .unwrap();
    let ellipse = EllipseBuilder::from_points(frm.clone(), centre, axis1, axis2)
        .unwrap()
        .build()
        .unwrap();
    let square = PolygonBuilder::new(frm.clone(), sq)
        .unwrap()
        .build()
        .unwrap();
    let triangle = PolygonBuilder::new(frm.clone(), tri)
        .unwrap()
        .build()
        .unwrap();
    let pointlist = PointListBuilder::new(frm, pts).unwrap().build().unwrap();

    check_region("Box", s, &box_region, None, true, true, grids);
    check_region("Interval", s, &interval, None, true, true, grids);
    check_region("Circle", s, &circle, None, true, true, grids);
    check_region("Ellipse", s, &ellipse, None, true, !simplified, grids);
    check_region("Polygon (square)", s, &square, None, true, true, grids);
    check_region("Polygon (triangle)", s, &triangle, None, true, true, grids);

    // Closed has no effect on a PointList, so only Negated is varied.
    check_region("PointList", s, &pointlist, None, false, true, grids);

    // A CmpRegion combining a closed Box with an open Circle.
    let mut closed_box = box_region.clone();
    closed_box.set_closed(true);
    let mut open_circle = circle.clone();
    open_circle.set_closed(false);
    let and = CmpRegionBuilder::new(closed_box.clone(), open_circle.clone(), CmpOperator::And)
        .unwrap()
        .build()
        .unwrap();
    check_region(
        "CmpRegion (closed Box AND open Circle)",
        s,
        &and,
        None,
        false,
        true,
        grids,
    );
    let or = CmpRegionBuilder::new(closed_box, open_circle, CmpOperator::Or)
        .unwrap()
        .build()
        .unwrap();
    check_region(
        "CmpRegion (closed Box OR open Circle)",
        s,
        &or,
        None,
        false,
        true,
        grids,
    );
}

/// Check the masks of the Box and the Circle, with every coordinate that
/// defines them multiplied by `s`, on the single grid. At a large enough
/// scale `mask` classifies the pixels in the bounding box of each Region in
/// several chunks.
fn check_chunks(s: f64, grid: Grid) {
    let frm = grid_frame();
    let c1 = [1.0 * s, 1.0 * s];
    let c2 = [5.0 * s, 5.0 * s];
    let centre = vec![3.0 * s, 3.0 * s];
    let radius = 2.0 * s;

    let box_region = BoxRegionBuilder::from_bounds(frm.clone(), &c1, &c2)
        .unwrap()
        .build()
        .unwrap();
    let circle = CircleBuilder::new(frm, centre)
        .unwrap()
        .radius(radius)
        .build()
        .unwrap();

    check_region("Box", s, &box_region, None, true, true, &[grid]);
    check_region("Circle", s, &circle, None, true, true, &[grid]);
}

/// Check the masks of a Polygon in a SkyFrame through the Mapping of a TAN
/// projection with 0.1 arcsecond pixels, on a 20 by 20 pixel grid. The
/// Polygon is a square whose edges lie `eps` pixels outside the pixel
/// centers at x and y of 5 and 15, with `eps` small enough that those
/// centers are within the 1.0E-10 radian tolerance inside which a SkyFrame
/// treats a point as on an edge.
fn check_sky() {
    // The TAN projection: the tangent point is at the center of the grid.
    let mut fc = FitsChan::new().unwrap();
    for card in [
        "CTYPE1  = 'RA---TAN'",
        "CTYPE2  = 'DEC--TAN'",
        "CRPIX1  = 10.5",
        "CRPIX2  = 10.5",
        "CRVAL1  = 180.0",
        "CRVAL2  = 30.0",
        "CDELT1  = -2.7777777777778E-5",
        "CDELT2  = 2.7777777777778E-5",
    ] {
        fc.put_fits(card, false).unwrap();
    }
    fc.clear_card().unwrap();
    let Some(AnyObject::FrameSet(fs)) = fc.read().unwrap() else {
        panic!("expected a FrameSet");
    };
    let sky = fs
        .current()
        .as_any()
        .downcast_ref::<SkyFrame>()
        .expect("a SkyFrame")
        .clone();
    let sky2grid = fs.mapping(FrameRef::Current, FrameRef::Base).unwrap();

    // The vertices of the square, transformed from grid coordinates on to
    // the sky. The interior of a Polygon in a SkyFrame is the smaller of the
    // two areas its edges enclose, whatever the order of its vertices.
    let eps = 1.0e-4;
    let corners = PointSet::from_rows([
        [5.0 - eps, 5.0 - eps],
        [15.0 + eps, 5.0 - eps],
        [15.0 + eps, 15.0 + eps],
        [5.0 - eps, 15.0 + eps],
    ]);
    let on_sky = sky2grid.transform(&corners, false).unwrap();
    let vertices: Vec<Vec<f64>> = (0..4).map(|i| on_sky.point(i).to_vec()).collect();
    let poly = PolygonBuilder::new(sky, vertices).unwrap().build().unwrap();

    // Confirm that the pixel center (5,10) is on an edge: inside the Polygon
    // if it is closed, and outside if it is open.
    let centre = sky2grid
        .transform(&PointSet::from_rows([[5.0, 10.0]]), false)
        .unwrap();
    for closed in [false, true] {
        let mut copy = poly.clone();
        copy.set_closed(closed);
        let t = copy.transform(&centre, true).unwrap();
        let inside = t.point(0)[0] != BAD_VALUE;
        assert_eq!(
            inside,
            closed,
            "Polygon in a SkyFrame, Closed={}: pixel centre (5,10) is {} the Polygon, so is not on \
             its edge",
            i32::from(closed),
            if inside { "inside" } else { "outside" }
        );
    }

    check_region(
        "Polygon in a SkyFrame through a TAN Mapping",
        1.0,
        &poly,
        Some(sky2grid.as_ref()),
        true,
        true,
        &[([1, 1], [20, 20])],
    );
}

/// Check the masks of a Region and its negation, with Closed set to false
/// and to true if `setclosed`, or left as supplied otherwise, on each of the
/// grids. `map` is the Mapping from the Frame of the Region to grid
/// coordinates, or `None` if the Region is defined in grid coordinates.
fn check_region(
    name: &str,
    s: f64,
    reg: &dyn Region,
    map: Option<&dyn Mapping>,
    setclosed: bool,
    usetran: bool,
    grids: &[Grid],
) {
    let nclosed = if setclosed { 2 } else { 1 };
    for closed in 0..nclosed {
        for negated in 0..2 {
            let mut copy = reg.clone_region();
            let label = if setclosed {
                copy.set_closed(closed == 1);
                format!("{name}, scale {s}, Closed={closed}, Negated={negated}")
            } else {
                format!("{name}, scale {s}, Negated={negated}")
            };
            if negated == 1 {
                copy.negate();
            }
            for &grid in grids {
                check_grid(&label, copy.as_ref(), map, usetran, grid);
            }
        }
    }
}

/// Check that the inside and outside masks of a Region over the grid are
/// complements of each other, and, if `usetran`, that the inside mask holds
/// exactly the pixel centers that `transform` reports as inside the Region.
/// For a Polygon only the pixel centers within its bounding box are compared
/// with `transform` (see the module documentation). `map` is the Mapping
/// from the Frame of the Region to grid coordinates, or `None` if the Region
/// is defined in grid coordinates.
fn check_grid(
    label: &str,
    reg: &dyn Region,
    map: Option<&dyn Mapping>,
    usetran: bool,
    (lbnd, ubnd): Grid,
) {
    let nx = (ubnd[0] - lbnd[0] + 1) as usize;
    let ny = (ubnd[1] - lbnd[1] + 1) as usize;
    let npix = nx * ny;

    // The first grid axis varies fastest, as `mask` expects.
    let mut x = Vec::with_capacity(npix);
    let mut y = Vec::with_capacity(npix);
    for iy in lbnd[1]..=ubnd[1] {
        for ix in lbnd[0]..=ubnd[0] {
            x.push(ix as f64);
            y.push(iy as f64);
        }
    }
    let grid = PointSet::from_columns(&[&x, &y]).unwrap();

    // The Region's transformation defines membership: it leaves points
    // inside the Region unchanged and sets points outside it to bad. If the
    // Region is not defined in grid coordinates, the pixel centers are first
    // transformed into its Frame through the inverse of the Mapping.
    let in_region_frame = match map {
        Some(m) => m.transform(&grid, false).unwrap(),
        None => grid,
    };
    let tran = usetran.then(|| reg.transform(&in_region_frame, true).unwrap());

    // For a Polygon, compare only the pixel centers within its bounding box,
    // where its transformation is reliable. The bounds are those of the
    // un-negated Region whatever its Negated attribute. The tolerance admits
    // a pixel center on the edge of the box and excludes the next pixel
    // center beyond it, whether the box is in grid coordinates or in radians
    // on the sky. Distances along each axis are measured by the Region's
    // Frame, so that a longitude near 180 degrees compares correctly
    // whichever side of it the Mapping places a value.
    let ispoly = reg.as_any().is::<Polygon>();
    let poly_box = (usetran && ispoly).then(|| {
        let (rlbnd, rubnd) = reg.get_region_bounds().unwrap();
        let frm = reg.get_region_frame();
        let tol = if map.is_some() { 1.0e-9 } else { 1.0e-6 };
        (rlbnd, rubnd, frm, tol)
    });

    let closed_set_before = reg.test_closed();
    let closed_before = reg.is_closed();
    let negated_before = reg.is_negated();

    let mut min = vec![0i32; npix];
    let mut mout = vec![0i32; npix];
    let nin = mask(reg, map, true, &lbnd, &ubnd, &mut min, 1).unwrap();
    let nout = mask(reg, map, false, &lbnd, &ubnd, &mut mout, 1).unwrap();

    let mut nset = 0;
    let mut nsetout = 0;
    let mut nboth = 0;
    let mut nneither = 0;
    let mut ncompared = 0;
    let mut ntrue = 0;
    let mut wrong = 0;
    let mut wrongpix = Vec::new();
    for i in 0..npix {
        if min[i] != 0 {
            nset += 1;
        }
        if mout[i] != 0 {
            nsetout += 1;
        }
        if min[i] != 0 && mout[i] != 0 {
            nboth += 1;
        }
        if min[i] == 0 && mout[i] == 0 {
            nneither += 1;
        }
        let Some(tran) = &tran else {
            continue;
        };
        let mut compare = true;
        if let Some((rlbnd, rubnd, frm, tol)) = &poly_box {
            let p = in_region_frame.point(i);
            let (px, py) = (p[0], p[1]);
            if frm.ax_distance(1, rlbnd[0], px).unwrap() < -tol
                || frm.ax_distance(1, px, rubnd[0]).unwrap() < -tol
                || frm.ax_distance(2, rlbnd[1], py).unwrap() < -tol
                || frm.ax_distance(2, py, rubnd[1]).unwrap() < -tol
            {
                compare = false;
            }
        }
        if compare {
            ncompared += 1;
            let inside = tran.point(i)[0] != BAD_VALUE;
            if inside {
                ntrue += 1;
            }
            if (min[i] != 0) != inside {
                if wrongpix.len() < 5 {
                    wrongpix.push(i);
                }
                wrong += 1;
            }
        }
    }

    assert!(
        nboth == 0 && nneither == 0,
        "{label}, {npix} pixels: {nboth} pixels in both masks, {nneither} in neither"
    );
    let first: String = wrongpix
        .iter()
        .map(|&i| format!(" ({},{})", x[i], y[i]))
        .collect();
    assert_eq!(
        wrong, 0,
        "{label}, {npix} pixels ({ncompared} compared): {ntrue} inside; inside mask wrong at \
         {wrong}, the first at{first}"
    );
    assert!(
        nin == nset && nout == nsetout,
        "{label}, {npix} pixels: mask returned {nin} and {nout}, expected {nset} and {nsetout}"
    );
    assert!(
        reg.test_closed() == closed_set_before
            && reg.is_closed() == closed_before
            && reg.is_negated() == negated_before,
        "{label}: mask changed the Closed or Negated attribute"
    );
}
