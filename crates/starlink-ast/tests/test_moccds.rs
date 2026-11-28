// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The Moc class checked against the CDS HEALPix library.
//!
//! C ancestor: `reference/starlink-ast/ast_tester/testmoccds.c`.
//! The C test holds tables of what the CDS libraries give for its cases;
//! this test computes the same values at run time with the Rust crate
//! `cdshealpix` 0.10.2, over the C test's cases (its 20 positions at six
//! orders, 65 Circles, 12 Polygons and the string and JSON MOCs written by
//! cds-moc), so no expected cell is copied from C.
//!
//! The rules the expectations follow:
//! - A position on the boundary of a cell is in more than one cell, and a
//!   library may put it in any of them.
//!   The admissible cells of a position are those `cdshealpix` gives for it
//!   and for the eight positions displaced from it by a thousandth of a cell
//!   to the east, north, west, south and along the four diagonals.
//!   A Moc of the admissible cells must contain the position, and a Moc of
//!   all the other cells must not.
//! - A Moc made from a Region with MinOrder equal to MaxOrder holds the cells
//!   at that order whose center is inside the Region.
//!   The expected cells of a Circle are those whose center, as `cdshealpix`
//!   gives it, is closer to the Circle's center than its radius; those of a
//!   Polygon are those whose center is on the inner side of the great circle
//!   through each edge.
//! - Each case is asserted to be well posed: no cell center is within
//!   1E-6 degrees of a Circle's edge or of the great circle through a
//!   Polygon's edge, so no expectation depends on rounding.
//!   The Mocs themselves are compared exactly.
//! - Each Polygon is asserted to be convex; the vertices are in the order that
//!   makes the smaller area the inside.
//! - The cells found from the centers are checked against the crate's own
//!   coverage functions: they are exactly `cone_coverage_centers` for a
//!   Circle smaller than a hemisphere, and for a Polygon they are among the
//!   cells `polygon_coverage` returns and include every cell it returns as
//!   fully inside.
//!   For two Polygons `polygon_coverage` fails one of the crate's debug
//!   assertions, so that cross-check runs for them only in a build without
//!   debug assertions; `POLYGON_COVERAGE_EXCLUDED` names them and why.

use cdshealpix::nested;
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::frames::{SkyFrame, SkySystem};
use starlink_ast::mappings::Mapping;
use starlink_ast::regions::{CircleBuilder, CmpOperator, Moc, PolygonBuilder, Region};
use std::f64::consts::{PI, TAU};

const DD2R: f64 = PI / 180.0;

/// The closest a cell center may be to the edge of a Region, in radians.
const EDGE: f64 = 1.0e-6 * DD2R;

/// The C test's sky positions, in degrees, at the orders it uses.
const POSITIONS: [(u8, f64, f64); 120] = [
    (0, 0.0, 0.0),
    (0, 90.0, 60.0),
    (0, 180.0, -75.0),
    (0, 270.0, 41.810314895778596),
    (0, 45.0, 90.0),
    (0, 225.0, -90.0),
    (0, 0.0, 41.810314895778596),
    (0, 90.0, 89.9999999),
    (0, 359.9999999, 5.0),
    (0, 135.0, -60.0),
    (0, 0.0, -30.0),
    (0, 180.0, 0.0),
    (0, 270.0, -41.810314895778596),
    (0, 315.0, 90.0),
    (0, 90.0, 0.0),
    (0, 0.0, 60.0),
    (0, 22.5, 19.47122063449069),
    (0, 123.456, -54.321),
    (0, 301.2, 77.7),
    (0, 67.5, -19.47122063449069),
    (1, 0.0, 0.0),
    (1, 90.0, 60.0),
    (1, 180.0, -75.0),
    (1, 270.0, 41.810314895778596),
    (1, 45.0, 90.0),
    (1, 225.0, -90.0),
    (1, 0.0, 41.810314895778596),
    (1, 90.0, 89.9999999),
    (1, 359.9999999, 5.0),
    (1, 135.0, -60.0),
    (1, 0.0, -30.0),
    (1, 180.0, 0.0),
    (1, 270.0, -41.810314895778596),
    (1, 315.0, 90.0),
    (1, 90.0, 0.0),
    (1, 0.0, 60.0),
    (1, 22.5, 19.47122063449069),
    (1, 123.456, -54.321),
    (1, 301.2, 77.7),
    (1, 67.5, -19.47122063449069),
    (3, 0.0, 0.0),
    (3, 90.0, 60.0),
    (3, 180.0, -75.0),
    (3, 270.0, 41.810314895778596),
    (3, 45.0, 90.0),
    (3, 225.0, -90.0),
    (3, 0.0, 41.810314895778596),
    (3, 90.0, 89.9999999),
    (3, 359.9999999, 5.0),
    (3, 135.0, -60.0),
    (3, 0.0, -30.0),
    (3, 180.0, 0.0),
    (3, 270.0, -41.810314895778596),
    (3, 315.0, 90.0),
    (3, 90.0, 0.0),
    (3, 0.0, 60.0),
    (3, 22.5, 19.47122063449069),
    (3, 123.456, -54.321),
    (3, 301.2, 77.7),
    (3, 67.5, -19.47122063449069),
    (8, 0.0, 0.0),
    (8, 90.0, 60.0),
    (8, 180.0, -75.0),
    (8, 270.0, 41.810314895778596),
    (8, 45.0, 90.0),
    (8, 225.0, -90.0),
    (8, 0.0, 41.810314895778596),
    (8, 90.0, 89.9999999),
    (8, 359.9999999, 5.0),
    (8, 135.0, -60.0),
    (8, 0.0, -30.0),
    (8, 180.0, 0.0),
    (8, 270.0, -41.810314895778596),
    (8, 315.0, 90.0),
    (8, 90.0, 0.0),
    (8, 0.0, 60.0),
    (8, 22.5, 19.47122063449069),
    (8, 123.456, -54.321),
    (8, 301.2, 77.7),
    (8, 67.5, -19.47122063449069),
    (14, 0.0, 0.0),
    (14, 90.0, 60.0),
    (14, 180.0, -75.0),
    (14, 270.0, 41.810314895778596),
    (14, 45.0, 90.0),
    (14, 225.0, -90.0),
    (14, 0.0, 41.810314895778596),
    (14, 90.0, 89.9999999),
    (14, 359.9999999, 5.0),
    (14, 135.0, -60.0),
    (14, 0.0, -30.0),
    (14, 180.0, 0.0),
    (14, 270.0, -41.810314895778596),
    (14, 315.0, 90.0),
    (14, 90.0, 0.0),
    (14, 0.0, 60.0),
    (14, 22.5, 19.47122063449069),
    (14, 123.456, -54.321),
    (14, 301.2, 77.7),
    (14, 67.5, -19.47122063449069),
    (27, 0.0, 0.0),
    (27, 90.0, 60.0),
    (27, 180.0, -75.0),
    (27, 270.0, 41.810314895778596),
    (27, 45.0, 90.0),
    (27, 225.0, -90.0),
    (27, 0.0, 41.810314895778596),
    (27, 90.0, 89.9999999),
    (27, 359.9999999, 5.0),
    (27, 135.0, -60.0),
    (27, 0.0, -30.0),
    (27, 180.0, 0.0),
    (27, 270.0, -41.810314895778596),
    (27, 315.0, 90.0),
    (27, 90.0, 0.0),
    (27, 0.0, 60.0),
    (27, 22.5, 19.47122063449069),
    (27, 123.456, -54.321),
    (27, 301.2, 77.7),
    (27, 67.5, -19.47122063449069),
];

/// The C test's Circles: order, center longitude and latitude, and radius,
/// in degrees.
const CONES: [(u8, f64, f64, f64); 65] = [
    (0, 0.0, 0.0, 40.0),
    (0, 0.0, 0.0, 100.0),
    (1, 0.0, 0.0, 40.0),
    (2, 0.0, 0.0, 40.0),
    (3, 0.0, 0.0, 40.0),
    (4, 0.0, 0.0, 12.0),
    (5, 0.0, 0.0, 3.0),
    (2, 0.0, 0.0, 100.0),
    (2, 0.0, 0.0, 89.9),
    (1, 0.0, 0.0, 120.0),
    (0, 0.0, 90.0, 100.0),
    (1, 0.0, 90.0, 40.0),
    (2, 0.0, 90.0, 40.0),
    (3, 0.0, 90.0, 40.0),
    (4, 0.0, 90.0, 12.0),
    (5, 0.0, 90.0, 3.0),
    (2, 0.0, 90.0, 100.0),
    (2, 0.0, 90.0, 150.0),
    (2, 0.0, 90.0, 89.9),
    (1, 0.0, 90.0, 120.0),
    (0, 0.0, -90.0, 100.0),
    (1, 0.0, -90.0, 40.0),
    (2, 0.0, -90.0, 40.0),
    (3, 0.0, -90.0, 40.0),
    (4, 0.0, -90.0, 12.0),
    (5, 0.0, -90.0, 3.0),
    (2, 0.0, -90.0, 100.0),
    (2, 0.0, -90.0, 150.0),
    (2, 0.0, -90.0, 89.9),
    (1, 0.0, -90.0, 120.0),
    (0, 90.0, 89.0, 100.0),
    (1, 90.0, 89.0, 40.0),
    (2, 90.0, 89.0, 40.0),
    (3, 90.0, 89.0, 40.0),
    (4, 90.0, 89.0, 12.0),
    (5, 90.0, 89.0, 3.0),
    (2, 90.0, 89.0, 100.0),
    (2, 90.0, 89.0, 150.0),
    (2, 90.0, 89.0, 89.9),
    (1, 90.0, 89.0, 120.0),
    (0, 270.0, -89.0, 100.0),
    (1, 270.0, -89.0, 40.0),
    (2, 270.0, -89.0, 40.0),
    (3, 270.0, -89.0, 40.0),
    (4, 270.0, -89.0, 12.0),
    (5, 270.0, -89.0, 3.0),
    (2, 270.0, -89.0, 100.0),
    (2, 270.0, -89.0, 150.0),
    (2, 270.0, -89.0, 89.9),
    (1, 270.0, -89.0, 120.0),
    (0, 180.0, 0.0, 40.0),
    (0, 90.0, 60.0, 40.0),
    (0, 45.0, 41.810314895778596, 40.0),
    (2, 45.0, 41.810314895778596, 150.0),
    (0, 0.0, 30.0, 40.0),
    (1, 42.883, 0.288, 150.0),
    (4, 279.566, -1.042, 170.0),
    (1, 211.148, -31.341, 150.0),
    (1, 289.849, 87.875, 150.0),
    (4, 312.201, -8.576, 170.0),
    (4, 143.333, 2.826, 170.0),
    (1, 184.662, 37.615, 150.0),
    (4, 51.269, 50.229, 170.0),
    (1, 242.749, 25.407, 150.0),
    (4, 174.805, 1.291, 170.0),
];

/// The C test's Polygons: order, and vertices as longitude and latitude in
/// degrees.
const POLYS: [(u8, &[(f64, f64)]); 12] = [
    (3, &[(356.7, 17.2), (18.7, 22.9), (25.3, 3.1), (0.0, 0.0)]),
    (4, &[(356.7, 17.2), (18.7, 22.9), (25.3, 3.1), (0.0, 0.0)]),
    (3, &[(200.7, 55.1), (100.5, 50.2), (0.0, 90.0)]),
    (3, &[(190.2, -48.8), (300.1, -40.3), (90.0, -89.0)]),
    (4, &[(180.0, 0.0), (201.3, -14.2), (170.9, -25.6)]),
    (
        4,
        &[(350.0, 10.0), (10.0, 10.0), (10.0, -10.0), (350.0, -10.0)],
    ),
    (
        3,
        &[
            (297.267, 60.0),
            (207.267, 60.0),
            (117.267, 60.0),
            (27.267, 60.0),
        ],
    ),
    (3, &[(140.508, -60.0), (260.508, -60.0), (20.508, -60.0)]),
    (3, &[(119.168, -7.346), (67.857, -20.774), (81.401, 28.852)]),
    (
        3,
        &[
            (279.103, 15.996),
            (243.624, 23.955),
            (225.007, 55.249),
            (299.56, 71.453),
            (309.149, 37.631),
        ],
    ),
    (
        3,
        &[(109.978, -64.186), (319.575, -62.602), (34.585, -36.609)],
    ),
    (
        3,
        &[
            (167.87, 24.255),
            (196.987, 49.904),
            (231.74, 28.12),
            (218.74, -3.689),
            (184.501, -5.84),
        ],
    ),
];

/// The indices in [`POLYS`] of the Polygons for which `polygon_coverage`
/// fails a debug assertion in the crate, so that with debug assertions on
/// (the dev profile) it panics on these valid inputs.
/// - Polygon 2 has a vertex at the north pole; `coo3d::lonlat_of` asserts
///   that a latitude is less than pi/2.
/// - Polygon 3 has a vertex at longitude 90 degrees, on the boundary of a
///   quarter of the sky; `special_points_finder::arc_special_point_in_pc`
///   asserts that the point where an edge crosses that boundary has a
///   longitude less than the vertex's.
///
/// The expected cells do not depend on `polygon_coverage`; only the
/// cross-check against it is lost, and it runs in a build without debug
/// assertions.
const POLYGON_COVERAGE_EXCLUDED: &[usize] = &[2, 3];

/// The string MOC cds-moc writes for the cells at order 3 whose center is
/// within 25 degrees of (123.4, -56.7).
const CDS_ASCII: &str = "2/145-147 152-153 3/516-517 528-529 577-579 592 594-595 600-602 \
                         616-618 620 624";

/// The JSON MOC cds-moc writes for the same cells.
const CDS_JSON: &str = "{ \"2\": [145, 146, 147, 152, 153], \"3\": [516, 517, 528, 529, 577, \
                        578, 579, 592, 594, 595, 600, 601, 602, 616, 617, 618, 620, 624] }";

/// The unit vector of a sky position given in degrees.
fn unit(lon_deg: f64, lat_deg: f64) -> [f64; 3] {
    unit_rad(lon_deg * DD2R, lat_deg * DD2R)
}

/// The unit vector of a sky position given in radians.
fn unit_rad(lon: f64, lat: f64) -> [f64; 3] {
    [lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin()]
}

/// The longitude in `[0, 2pi)` and latitude, in radians, of a vector.
fn lonlat(v: [f64; 3]) -> (f64, f64) {
    let lon = v[1].atan2(v[0]).rem_euclid(TAU);
    let lat = v[2].atan2(v[0].hypot(v[1]));
    (if lon == TAU { 0.0 } else { lon }, lat)
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: [f64; 3]) -> [f64; 3] {
    let n = dot(a, a).sqrt();
    [a[0] / n, a[1] / n, a[2] / n]
}

/// The angular separation of two unit vectors, in radians.
fn separation(a: [f64; 3], b: [f64; 3]) -> f64 {
    dot(a, b).clamp(-1.0, 1.0).acos()
}

/// The center of a cell as a unit vector.
fn center(order: u8, cell: u64) -> [f64; 3] {
    let (lon, lat) = nested::center(order, cell);
    unit_rad(lon, lat)
}

/// A Moc with MaxOrder `order` made from a string MOC, or from the cells
/// the string MOC does not hold if `negate` is true.
fn moc_of_string(order: u8, text: &str, negate: bool) -> Moc {
    let mut moc = Moc::new();
    moc.set_max_order(i32::from(order)).unwrap();
    moc.add_moc_string(CmpOperator::Or, negate, i32::from(order), text)
        .unwrap();
    moc
}

/// The string MOC of cells at one order.
fn cells_string(order: u8, cells: &[u64]) -> String {
    let list: Vec<String> = cells.iter().map(u64::to_string).collect();
    format!("{order}/{}", list.join(" "))
}

/// A Moc of the given cells at `order`, made through a string MOC.
fn moc_of_cells(order: u8, cells: &[u64]) -> Moc {
    moc_of_string(order, &cells_string(order, cells), false)
}

/// The Moc of a Region, with MaxOrder and MinOrder both `order`.
fn moc_of_region(order: u8, region: &dyn Region) -> Moc {
    let mut moc = Moc::new();
    moc.set_max_order(i32::from(order)).unwrap();
    moc.set_min_order(i32::from(order));
    moc.add_region(CmpOperator::Or, region).unwrap();
    moc
}

/// `astEqual` for Mocs.
fn equal(a: &Moc, b: &Moc) -> bool {
    Mapping::equal(a, b)
}

/// Whether a Moc contains a position given in degrees.
fn contains(moc: &Moc, lon_deg: f64, lat_deg: f64) -> bool {
    let (xo, yo) = moc
        .tran2(&[lon_deg * DD2R], &[lat_deg * DD2R], true)
        .unwrap();
    xo[0] != BAD_VALUE && yo[0] != BAD_VALUE
}

/// Assert that the Moc of a Region holds exactly the expected cells.
fn check_region(order: u8, region: &dyn Region, expected: &[u64], what: &str) {
    let got = moc_of_region(order, region);
    let want = moc_of_cells(order, expected);
    assert!(
        equal(&got, &want),
        "{what}: wrong cells\n   got     : {}\n   expected: {}",
        got.get_moc_string(false).unwrap(),
        want.get_moc_string(false).unwrap()
    );
}

/// The cells whose center is within `radius` (radians) of `c`, asserting
/// that no center among `candidates` is within [`EDGE`] of the radius.
fn cells_in_cone(
    order: u8,
    c: [f64; 3],
    radius: f64,
    candidates: impl Iterator<Item = u64>,
    what: &str,
) -> Vec<u64> {
    let mut cells = Vec::new();
    for cell in candidates {
        let sep = separation(center(order, cell), c);
        assert!(
            (sep - radius).abs() >= EDGE,
            "{what}: the center of cell {cell} is within 1E-6 degrees of the edge"
        );
        if sep < radius {
            cells.push(cell);
        }
    }
    cells.sort_unstable();
    cells
}

/// C `check_positions`: AST puts each position in one of the cells that
/// `cdshealpix` puts it in.
#[test]
fn positions() {
    assert_eq!(POSITIONS.len(), 120);
    let dirs: Vec<(f64, f64)> = (0..8)
        .map(|k| {
            let a = f64::from(k) * PI / 4.0;
            (a.cos(), a.sin())
        })
        .collect();
    for &(order, lon, lat) in &POSITIONS {
        let d = 1.0e-3 * 58.6323 * DD2R / f64::from(1u32 << order);
        let u = unit(lon, lat);
        // The local east and north; at a pole east is along longitude 0.
        let blon = if lat.abs() == 90.0 { 0.0 } else { lon * DD2R };
        let blat = lat * DD2R;
        let east = [-blon.sin(), blon.cos(), 0.0];
        let north = [
            -blat.sin() * blon.cos(),
            -blat.sin() * blon.sin(),
            blat.cos(),
        ];
        let (plon, plat) = lonlat(u);
        let mut cells = vec![nested::hash(order, plon, plat)];
        for &(ce, cn) in &dirs {
            let v = norm([
                u[0] + d * (ce * east[0] + cn * north[0]),
                u[1] + d * (ce * east[1] + cn * north[1]),
                u[2] + d * (ce * east[2] + cn * north[2]),
            ]);
            let (vlon, vlat) = lonlat(v);
            cells.push(nested::hash(order, vlon, vlat));
        }
        cells.sort_unstable();
        cells.dedup();

        let text = cells_string(order, &cells);
        let inside = moc_of_string(order, &text, false);
        let outside = moc_of_string(order, &text, true);
        assert!(
            contains(&inside, lon, lat),
            "order {order}: ({lon}, {lat}) is not in a Moc of the cells that hold it ({text})"
        );
        assert!(
            !contains(&outside, lon, lat),
            "order {order}: ({lon}, {lat}) is in a Moc of the cells that do not hold it \
             (all but {text})"
        );
    }
}

/// C `check_cones`: the Moc of each Circle holds the cells whose center is
/// inside it.
#[test]
fn cones() {
    assert_eq!(CONES.len(), 65);
    for &(order, lon, lat, radius) in &CONES {
        let what = format!("order {order} Circle of radius {radius} at ({lon}, {lat})");
        let (clon, clat, r) = (lon * DD2R, lat * DD2R, radius * DD2R);
        let c = unit(lon, lat);
        let expected = if 12u64 << (2 * u32::from(order)) <= 1 << 20 {
            cells_in_cone(order, c, r, 0..nested::n_hash(order), &what)
        } else {
            // Serves a widened sweep at higher orders; every case in the C
            // tests is at order 5 or below.
            assert!(radius < 90.0, "{what}: too many cells to test them all");
            let approx = nested::cone_coverage_approx(order, clon, clat, r);
            cells_in_cone(order, c, r, approx.flat_iter(), &what)
        };
        if radius < 90.0 {
            let mut centers: Vec<u64> = nested::cone_coverage_centers(order, clon, clat, r)
                .flat_iter()
                .collect();
            centers.sort_unstable();
            assert_eq!(
                expected, centers,
                "{what}: the cells whose center is inside are not cone_coverage_centers"
            );
        }
        let circle = CircleBuilder::new(SkyFrame::new(SkySystem::Icrs), vec![clon, clat])
            .unwrap()
            .radius(r)
            .build()
            .unwrap();
        check_region(order, &circle, &expected, &what);
    }
}

/// C `check_polys`: the Moc of each Polygon holds the cells whose center
/// is inside it.
#[test]
fn polygons() {
    assert_eq!(POLYS.len(), 12);
    for (i, &(order, vertices)) in POLYS.iter().enumerate() {
        let what = format!(
            "order {order} Polygon {i} starting at ({}, {})",
            vertices[0].0, vertices[0].1
        );
        let n = vertices.len();
        let v: Vec<[f64; 3]> = vertices.iter().map(|&(a, b)| unit(a, b)).collect();
        let sense = dot(v[2], cross(v[0], v[1])).signum();
        let normals: Vec<[f64; 3]> = (0..n)
            .map(|k| {
                let p = norm(cross(v[k], v[(k + 1) % n]));
                [sense * p[0], sense * p[1], sense * p[2]]
            })
            .collect();
        for (k, nk) in normals.iter().enumerate() {
            for (j, &vj) in v.iter().enumerate() {
                if j != k && j != (k + 1) % n {
                    assert!(
                        dot(vj, *nk) > 0.0,
                        "{what}: not convex at vertex {j} and edge {k}"
                    );
                }
            }
        }

        let radians: Vec<(f64, f64)> = vertices
            .iter()
            .map(|&(a, b)| (a * DD2R, b * DD2R))
            .collect();
        // The cells whose center is inside, from every cell where there are
        // few enough to test them all and otherwise from the crate's
        // coverage.
        let inside = |cell: u64| -> bool {
            let c = center(order, cell);
            for (k, nk) in normals.iter().enumerate() {
                assert!(
                    dot(c, *nk).abs().asin() >= EDGE,
                    "{what}: the center of cell {cell} is within 1E-6 degrees of edge {k}"
                );
            }
            normals.iter().all(|&nk| dot(c, nk) > 0.0)
        };
        let coverage = || nested::polygon_coverage(order, &radians, true);
        let expected: Vec<u64> = if 12u64 << (2 * u32::from(order)) <= 1 << 20 {
            (0..nested::n_hash(order)).filter(|&c| inside(c)).collect()
        } else {
            coverage().flat_iter().filter(|&c| inside(c)).collect()
        };

        // Every expected cell is among those polygon_coverage returns, and
        // every cell it returns as fully inside is expected.
        let coverage = if POLYGON_COVERAGE_EXCLUDED.contains(&i) {
            // The exclusion holds only while the crate's debug assertion
            // fires; in a build without debug assertions the check runs.
            let result = std::panic::catch_unwind(coverage);
            assert_eq!(
                result.is_err(),
                cfg!(debug_assertions),
                "{what}: polygon_coverage no longer panics with debug assertions; \
                 remove the polygon from POLYGON_COVERAGE_EXCLUDED"
            );
            result.ok()
        } else {
            Some(coverage())
        };
        if let Some(coverage) = coverage {
            let cells: Vec<_> = coverage.flat_iter_cell().collect();
            for cell in &cells {
                assert_eq!(cell.depth, order);
                assert!(
                    !cell.is_full || expected.binary_search(&cell.hash).is_ok(),
                    "{what}: polygon_coverage returns cell {} as fully inside but its \
                     center is outside",
                    cell.hash
                );
            }
            let covered: Vec<u64> = cells.iter().map(|cell| cell.hash).collect();
            for cell in &expected {
                assert!(
                    covered.contains(cell),
                    "{what}: polygon_coverage does not return cell {cell}, whose center is inside"
                );
            }
        }

        let points: Vec<Vec<f64>> = radians.iter().map(|&(a, b)| vec![a, b]).collect();
        let polygon = PolygonBuilder::new(SkyFrame::new(SkySystem::Icrs), points)
            .unwrap()
            .build()
            .unwrap();
        check_region(order, &polygon, &expected, &what);
    }
}

/// C `check_text`: the string and JSON MOCs cds-moc writes for a Circle are
/// read as the Moc of that Circle, and the string MOC the port writes
/// separates its cells with spaces and reads back as the same Moc.
#[test]
fn text() {
    let (lon, lat, radius) = (123.4, -56.7, 25.0);
    let circle = CircleBuilder::new(SkyFrame::new(SkySystem::Icrs), vec![lon * DD2R, lat * DD2R])
        .unwrap()
        .radius(radius * DD2R)
        .build()
        .unwrap();
    let moc = moc_of_region(3, &circle);

    // The literals are the cells whose center is inside the Circle.
    let what = "order 3 Circle of radius 25 at (123.4, -56.7)";
    let cells = cells_in_cone(3, unit(lon, lat), radius * DD2R, 0..nested::n_hash(3), what);
    assert!(equal(&moc, &moc_of_cells(3, &cells)), "{what}: wrong cells");

    let mut from_ascii = Moc::new();
    let json = from_ascii
        .add_moc_string(CmpOperator::Or, false, -1, CDS_ASCII)
        .unwrap();
    assert!(!json, "the string MOC written by cds-moc was read as JSON");
    assert!(
        equal(&moc, &from_ascii),
        "the string MOC written by cds-moc was misread as {}",
        from_ascii.get_moc_string(false).unwrap()
    );

    let mut from_json = Moc::new();
    let json = from_json
        .add_moc_string(CmpOperator::Or, false, -1, CDS_JSON)
        .unwrap();
    assert!(json, "the JSON MOC written by cds-moc was not read as JSON");
    assert!(
        equal(&moc, &from_json),
        "the JSON MOC written by cds-moc was misread as {}",
        from_json.get_moc_string(false).unwrap()
    );

    let written = moc.get_moc_string(false).unwrap();
    assert!(
        !written.contains(','),
        "the port wrote the string MOC '{written}'"
    );
    let mut back = Moc::new();
    back.add_moc_string(CmpOperator::Or, false, -1, &written)
        .unwrap();
    assert!(
        equal(&moc, &back),
        "the string MOC '{written}' was not read back as written"
    );
}
