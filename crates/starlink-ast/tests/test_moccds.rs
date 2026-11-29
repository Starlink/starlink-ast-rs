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
//!
//! Three ignored tests, `sweep_positions`, `sweep_circles` and
//! `sweep_polygons`, apply the same rules to many cases drawn from a
//! deterministic pseudo-random generator and to cases placed on cell
//! boundaries, at the poles and on the meridians at multiples of 90 degrees.
//! They are run in a release build with
//! `cargo test -p starlink-ast --release --test regions test_moccds::sweep_ -- --ignored --nocapture`.
//! The sweeps of Regions set aside, rather than compare, the cells whose
//! center is within 1E-6 degrees of an edge, and choose for each Region the
//! highest order up to the one drawn at which it covers no more than about
//! 100000 cells, so that testing every cell stays cheap.
//! `sweep_positions` fails on any disagreement.
//! The C library's Moc of a Region does not always hold every cell whose
//! center is inside, and the port gives the same Mocs, so the sweeps of
//! Regions classify each cell on which the port's Moc and the reference
//! differ:
//! - A cell the port includes whose center is outside the Region by more
//!   than 1E-6 degrees or 1E-6 of the Region's extent (a Circle's radius, a
//!   Polygon's largest vertex separation), whichever is larger, is an
//!   inclusion error.
//!   One nearer the edge is within the Region's default uncertainty and is
//!   counted.
//! - A cell the port leaves out whose center is inside is explained when the
//!   C search drops it: when none of the cell's four corners is inside the
//!   Region (the search, started one order lower, tests the cell's parent at
//!   nine points, which are the corners of its four children, and drops a
//!   child none of whose corners is inside without testing its center), or
//!   when the Region covers more than a hemisphere, the order is 2 or below,
//!   the Moc is empty and the search of the Region's complement drops every
//!   cell whose center is in the complement in the same way.
//!   `docs/issues/c-library-quirks.md` describes the two mechanisms, under
//!   the headings [`QUIRK_PARENT`] and [`QUIRK_NEGATION`].
//!   Any other miss is unexplained.
//!
//! Each sweep of Regions prints a summary, every explained case and every
//! failure, then fails if there was an inclusion error or an unexplained
//! miss.

use cdshealpix::nested;
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::frames::{SkyFrame, SkySystem};
use starlink_ast::mappings::Mapping;
use starlink_ast::regions::{CircleBuilder, CmpOperator, Moc, PolygonBuilder, Region};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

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

/// The most cells a sweep expects a Region's Moc to hold, which bounds the
/// order chosen for it.
const SWEEP_CELLS: f64 = 100_000.0;

/// A deterministic pseudo-random generator, splitmix64, so that a sweep
/// tests the same cases on every run.
struct Rng(u64);

impl Rng {
    fn new() -> Self {
        Rng(0x0005_EED0_FA57_C0DE)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A value uniform in `[0, 1)`.
    fn uniform(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    /// A value uniform in `[lo, hi)`.
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.uniform()
    }

    /// An integer uniform in `[0, n)`.
    fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }

    /// A position uniform on the sphere, as longitude and latitude in
    /// radians.
    fn sky(&mut self) -> (f64, f64) {
        (self.range(0.0, TAU), self.range(-1.0, 1.0).asin())
    }

    /// A unit vector uniform within `radius` (radians) of the unit vector
    /// `c`.
    fn in_cap(&mut self, c: [f64; 3], radius: f64) -> [f64; 3] {
        let ct = self.range(radius.cos(), 1.0);
        let st = (1.0 - ct * ct).max(0.0).sqrt();
        let phi = self.range(0.0, TAU);
        let (e1, e2) = tangent_basis(c);
        norm([
            ct * c[0] + st * (phi.cos() * e1[0] + phi.sin() * e2[0]),
            ct * c[1] + st * (phi.cos() * e1[1] + phi.sin() * e2[1]),
            ct * c[2] + st * (phi.cos() * e1[2] + phi.sin() * e2[2]),
        ])
    }
}

/// Two unit vectors that with `c` make an orthonormal basis.
fn tangent_basis(c: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let axis = if c[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let e1 = norm(cross(axis, c));
    (e1, cross(c, e1))
}

/// The heading of the quirks entry for a cell dropped because none of its
/// corners is inside the Region.
const QUIRK_PARENT: &str = "A Moc made with MinOrder equal to MaxOrder drops a cell whose \
                            center is inside a Region but whose corners are not";

/// The heading of the quirks entry for the empty Moc of a Region that covers
/// nearly the whole sky.
const QUIRK_NEGATION: &str =
    "A Moc of a Region covering nearly the whole sky is empty at low orders";

/// What a sweep found, printed by [`Tally::finish`].
struct Tally {
    name: &'static str,
    start: std::time::Instant,
    cases: usize,
    compared: usize,
    set_aside: usize,
    /// The failures: for positions every disagreement, and for Regions the
    /// cases with an inclusion error or an unexplained miss.
    disagreements: Vec<String>,
    /// The cases whose every difference is explained or within the
    /// Region's uncertainty, each with the quirks heading or the reason.
    explained: Vec<(&'static str, String)>,
    /// The cells missed and explained by each quirks heading.
    explained_cells: [usize; 2],
    /// The cells the port includes within the Region's uncertainty of it.
    within_uncertainty: usize,
}

impl Tally {
    fn new(name: &'static str) -> Self {
        Tally {
            name,
            start: std::time::Instant::now(),
            cases: 0,
            compared: 0,
            set_aside: 0,
            disagreements: Vec::new(),
            explained: Vec::new(),
            explained_cells: [0; 2],
            within_uncertainty: 0,
        }
    }

    /// Print the summary, every explained case and every disagreement, then
    /// assert that there was no disagreement.
    fn finish(self, items: &str) {
        let elapsed = self.start.elapsed().as_secs_f64();
        println!(
            "{}: {} cases, {} {items} compared, {} near-edge {items} set aside, \
             {} disagreements, {elapsed:.1} s",
            self.name,
            self.cases,
            self.compared,
            self.set_aside,
            self.disagreements.len()
        );
        if !self.explained.is_empty() || self.within_uncertainty > 0 {
            for (k, heading) in [QUIRK_PARENT, QUIRK_NEGATION].into_iter().enumerate() {
                let cases = self.explained.iter().filter(|e| e.0 == heading).count();
                println!(
                    "{}: {cases} cases ({} cells missed) explained by \"{heading}\"",
                    self.name, self.explained_cells[k]
                );
            }
            println!(
                "{}: {} cells included within the Region's uncertainty of its edge",
                self.name, self.within_uncertainty
            );
        }
        for (heading, what) in &self.explained {
            println!("EXPLAINED \"{heading}\": {what}");
        }
        for d in &self.disagreements {
            println!("DISAGREEMENT {d}");
        }
        assert!(
            self.disagreements.is_empty(),
            "{}: {} disagreements with the CDS library; the first:\n{}",
            self.name,
            self.disagreements.len(),
            self.disagreements
                .iter()
                .take(20)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}

/// Whether a Moc contains a position given in radians.
fn contains_rad(moc: &Moc, lon: f64, lat: f64) -> bool {
    let (xo, yo) = moc.tran2(&[lon], &[lat], true).unwrap();
    xo[0] != BAD_VALUE && yo[0] != BAD_VALUE
}

/// The cells at `order` a Moc holds, read from its string MOC.
fn moc_cells(moc: &Moc, order: u8) -> Vec<u64> {
    let text = moc.get_moc_string(false).unwrap();
    let mut cells = Vec::new();
    let mut shift = 0;
    for token in text.split_whitespace() {
        let range = match token.split_once('/') {
            Some((o, rest)) => {
                let o: u8 = o.parse().unwrap();
                shift = 2 * u32::from(order - o);
                rest
            }
            None => token,
        };
        if range.is_empty() {
            continue;
        }
        let (lo, hi) = match range.split_once('-') {
            Some((a, b)) => (a.parse::<u64>().unwrap(), b.parse::<u64>().unwrap()),
            None => {
                let a = range.parse::<u64>().unwrap();
                (a, a)
            }
        };
        cells.extend((lo << shift)..((hi + 1) << shift));
    }
    cells.sort_unstable();
    cells
}

/// The centers of every cell at each order up to 8, as unit vectors.
fn all_centers() -> Vec<Vec<[f64; 3]>> {
    (0..=8u8)
        .map(|order| {
            (0..nested::n_hash(order))
                .map(|c| center(order, c))
                .collect()
        })
        .collect()
}

/// The highest order up to `order` at which a Region covering `fraction`
/// of the sky holds no more than [`SWEEP_CELLS`] cells.
fn bounded_order(order: u8, fraction: f64) -> u8 {
    (0..=order)
        .rev()
        .find(|&o| fraction * nested::n_hash(o) as f64 <= SWEEP_CELLS)
        .unwrap_or(0)
}

/// Whether the C search, started one order below `order`, drops a cell at
/// `order` without testing its center, because none of its four corners
/// satisfies `inside`.
/// The search tests the cell's parent at nine points, its center, corners
/// and edge midpoints, which are the corners of its four children; it drops
/// the parent if none is inside, and otherwise takes a child to be outside
/// if none of the child's corners is.
/// At order 0 the search tests each cell at its center, so drops none.
fn dropped_by_corners(order: u8, cell: u64, inside: impl Fn([f64; 3]) -> bool) -> bool {
    order > 0
        && !nested::vertices(order, cell)
            .into_iter()
            .any(|(lon, lat)| inside(unit_rad(lon, lat)))
}

/// Compare the cells of a Region's Moc with the cells whose center the
/// reference puts inside, leaving out the cells the reference sets aside
/// as too near the edge, and classify any difference as described in the
/// module documentation.
///
/// `classify` gives, for a unit vector, whether it is inside and its
/// distance in radians from the nearest edge.
/// `extent` is the Region's size in radians, which scales its uncertainty,
/// and `beyond_hemisphere` whether it covers more than a hemisphere.
#[allow(clippy::too_many_arguments)]
fn compare_region(
    tally: &mut Tally,
    order: u8,
    region: &dyn Region,
    centers: &[[f64; 3]],
    classify: impl Fn([f64; 3]) -> (bool, f64),
    extent: f64,
    beyond_hemisphere: bool,
    what: &str,
) {
    tally.cases += 1;
    let mut near = Vec::new();
    let mut expected = Vec::new();
    for (cell, &c) in centers.iter().enumerate() {
        let (inside, distance) = classify(c);
        if distance < EDGE {
            near.push(cell as u64);
        } else if inside {
            expected.push(cell as u64);
        }
    }
    tally.set_aside += near.len();
    tally.compared += centers.len() - near.len();
    let moc = moc_of_region(order, region);
    let all_got = moc_cells(&moc, order);
    let got: Vec<u64> = all_got
        .iter()
        .copied()
        .filter(|c| near.binary_search(c).is_err())
        .collect();
    if got == expected {
        return;
    }
    let only_port: Vec<u64> = got
        .iter()
        .copied()
        .filter(|c| expected.binary_search(c).is_err())
        .collect();
    let only_reference: Vec<u64> = expected
        .iter()
        .copied()
        .filter(|c| got.binary_search(c).is_err())
        .collect();

    // A cell the port includes is an inclusion error unless its center is
    // within the Region's uncertainty of the edge.
    let tolerance = EDGE.max(1.0e-6 * extent);
    let (within, inclusion_errors): (Vec<u64>, Vec<u64>) = only_port
        .iter()
        .partition(|&&cell| classify(centers[cell as usize]).1 <= tolerance);

    // A Moc of a Region beyond a hemisphere is empty at a low order when
    // the search of its complement drops every cell whose center is in the
    // complement, and the negation of no cells is no cells.
    let inside = |p: [f64; 3]| classify(p).0;
    let empty_negation = beyond_hemisphere
        && order <= 2
        && all_got.is_empty()
        && (0..centers.len() as u64)
            .filter(|&cell| !inside(centers[cell as usize]))
            .all(|cell| dropped_by_corners(order, cell, |p| !inside(p)));
    let (explained, unexplained): (Vec<u64>, Vec<u64>) = if empty_negation {
        (only_reference.clone(), Vec::new())
    } else {
        only_reference
            .iter()
            .partition(|&&cell| dropped_by_corners(order, cell, inside))
    };

    if inclusion_errors.is_empty() && unexplained.is_empty() {
        tally.within_uncertainty += within.len();
        if !explained.is_empty() {
            let k = usize::from(empty_negation);
            tally.explained_cells[k] += explained.len();
            let heading = [QUIRK_PARENT, QUIRK_NEGATION][k];
            let list: Vec<String> = explained.iter().take(20).map(u64::to_string).collect();
            tally.explained.push((
                heading,
                format!(
                    "{what}, order {order}: {} of {} cells missed ({})",
                    explained.len(),
                    expected.len(),
                    list.join(" ")
                ),
            ));
        }
        return;
    }
    let describe = |cells: Vec<u64>| -> String {
        let list: Vec<String> = cells
            .iter()
            .take(50)
            .map(|&cell| {
                let (lon, lat) = nested::center(order, cell);
                let (_, distance) = classify(centers[cell as usize]);
                format!(
                    "{cell} (center ({:.9}, {:.9}), {:.3e} deg from the edge)",
                    lon / DD2R,
                    lat / DD2R,
                    distance / DD2R
                )
            })
            .collect();
        let more = if cells.len() > 50 {
            format!(" and {} more", cells.len() - 50)
        } else {
            String::new()
        };
        format!("{} cells: {}{more}", cells.len(), list.join(", "))
    };
    let mut text = moc.get_moc_string(false).unwrap();
    if text.len() > 200 {
        text.truncate(200);
        text.push_str("...");
    }
    tally.disagreements.push(format!(
        "{what}, order {order}: the port's Moc has {} cells and the reference {}; \
         the port's string MOC '{text}'; inclusion errors: {}; unexplained misses: {}; \
         within the uncertainty: {}; explained misses: {}",
        got.len(),
        expected.len(),
        describe(inclusion_errors),
        describe(unexplained),
        describe(within),
        describe(explained)
    ));
}

/// The cells `cdshealpix` admits for a position: those it gives for the
/// position and for eight positions displaced from it by a thousandth of a
/// cell, as in [`positions`].
/// `blon` is the longitude, in radians, that sets the local east.
fn admissible_cells(order: u8, lon: f64, lat: f64, blon: f64) -> Vec<u64> {
    let d = 1.0e-3 * 58.6323 * DD2R / f64::from(1u32 << order);
    let u = unit_rad(lon, lat);
    let east = [-blon.sin(), blon.cos(), 0.0];
    let north = [-lat.sin() * blon.cos(), -lat.sin() * blon.sin(), lat.cos()];
    let (plon, plat) = lonlat(u);
    let mut cells = vec![
        nested::hash(order, plon, plat),
        nested::hash(order, lon.rem_euclid(TAU), lat),
    ];
    for k in 0..8 {
        let a = f64::from(k) * PI / 4.0;
        let (ce, cn) = (a.cos(), a.sin());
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
    cells
}

/// Check one position, in radians, at `order` as [`positions`] does, and
/// record a disagreement.
fn check_position(tally: &mut Tally, order: u8, lon: f64, lat: f64, what: &str) {
    tally.compared += 1;
    // At a pole east is along longitude 0.
    let blon = if lat.abs() >= FRAC_PI_2 { 0.0 } else { lon };
    let cells = admissible_cells(order, lon, lat, blon);
    let text = cells_string(order, &cells);
    let inside = contains_rad(&moc_of_string(order, &text, false), lon, lat);
    let outside = contains_rad(&moc_of_string(order, &text, true), lon, lat);
    if !inside || outside {
        let (clon, clat) = (lon / DD2R, lat / DD2R);
        let port = if inside && outside {
            "in both Mocs"
        } else if inside {
            "in the Moc of the admissible cells only"
        } else if outside {
            "in the Moc of the other cells only"
        } else {
            "in neither Moc"
        };
        tally.disagreements.push(format!(
            "{what}, order {order}, position ({clon:.12}, {clat:.12}) deg \
             (radians {lon:e}, {lat:e}): admissible cells {text}; the port puts it {port}"
        ));
    }
}

/// Positions on and around cell boundaries, and random positions, are put
/// by the port in one of the cells `cdshealpix` admits for them.
#[test]
#[ignore = "a sweep of many cases against the CDS library; run with --release -- --ignored --nocapture"]
fn sweep_positions() {
    let mut tally = Tally::new("sweep_positions");
    let mut rng = Rng::new();
    for order in [0u8, 1, 2, 3, 5, 8, 13, 20, 27] {
        let cells: Vec<u64> = if order <= 5 {
            (0..nested::n_hash(order)).collect()
        } else {
            (0..20_000)
                .map(|_| rng.below(nested::n_hash(order)))
                .collect()
        };
        for cell in cells {
            tally.cases += 1;
            let (lon, lat) = nested::center(order, cell);
            check_position(
                &mut tally,
                order,
                lon,
                lat,
                &format!("center of cell {cell}"),
            );
            let vertices = nested::vertices(order, cell);
            for (k, &(lon, lat)) in vertices.iter().enumerate() {
                check_position(
                    &mut tally,
                    order,
                    lon,
                    lat,
                    &format!("vertex {k} of cell {cell}"),
                );
                let (nlon, nlat) = vertices[(k + 1) % 4];
                let a = unit_rad(lon, lat);
                let b = unit_rad(nlon, nlat);
                let (mlon, mlat) = lonlat(norm([a[0] + b[0], a[1] + b[1], a[2] + b[2]]));
                check_position(
                    &mut tally,
                    order,
                    mlon,
                    mlat,
                    &format!("midpoint of edge {k} of cell {cell}"),
                );
            }
        }
        for i in 0..100_000 {
            tally.cases += 1;
            let (lon, lat) = rng.sky();
            check_position(&mut tally, order, lon, lat, &format!("random position {i}"));
        }
    }
    tally.finish("positions");
}

/// The Moc of a Circle holds the cells whose center is inside it, over
/// random Circles and Circles centered on special positions.
#[test]
#[ignore = "a sweep of many cases against the CDS library; run with --release -- --ignored --nocapture"]
fn sweep_circles() {
    let mut tally = Tally::new("sweep_circles");
    let mut rng = Rng::new();
    let centers = all_centers();
    let (rmin, rmax) = (0.01f64.ln(), 179.0f64.ln());
    for i in 0..2200 {
        let (lon, lat, kind) = if i < 2000 {
            let (lon, lat) = rng.sky();
            (lon, lat, "random")
        } else {
            let lon = f64::from(rng.below(4) as u32) * FRAC_PI_2;
            match rng.below(3) {
                0 => (
                    lon,
                    if rng.below(2) == 0 {
                        FRAC_PI_2
                    } else {
                        -FRAC_PI_2
                    },
                    "pole",
                ),
                1 => (lon, rng.range(-1.0, 1.0).asin(), "meridian"),
                _ => (lon, 0.0, "equator"),
            }
        };
        let radius = rng.range(rmin, rmax).exp() * DD2R;
        let order = bounded_order(rng.below(9) as u8, (1.0 - radius.cos()) / 2.0);
        let c = unit_rad(lon, lat);
        let circle = CircleBuilder::new(SkyFrame::new(SkySystem::Icrs), vec![lon, lat])
            .unwrap()
            .radius(radius)
            .build()
            .unwrap();
        let what = format!(
            "Circle {i} ({kind}) of radius {:.12} deg at ({:.12}, {:.12}) deg",
            radius / DD2R,
            lon / DD2R,
            lat / DD2R
        );
        compare_region(
            &mut tally,
            order,
            &circle,
            &centers[usize::from(order)],
            |p| {
                let sep = separation(p, c);
                (sep <= radius, (sep - radius).abs())
            },
            radius,
            radius > FRAC_PI_2,
            &what,
        );
    }
    tally.finish("cells");
}

/// The area in steradians of a convex spherical polygon.
fn polygon_area(v: &[[f64; 3]]) -> f64 {
    (1..v.len() - 1)
        .map(|k| {
            let (a, b, c) = (v[0], v[k], v[k + 1]);
            let num = dot(a, cross(b, c)).abs();
            let den = 1.0 + dot(a, b) + dot(b, c) + dot(c, a);
            2.0 * num.atan2(den)
        })
        .sum()
}

/// The inward normals of the great circles through a polygon's edges if it
/// is convex, with its vertices in the order that makes the smaller part
/// the inside, or `None`.
fn convex_normals(v: &[[f64; 3]]) -> Option<Vec<[f64; 3]>> {
    let n = v.len();
    let sense = dot(v[2], cross(v[0], v[1])).signum();
    let normals: Vec<[f64; 3]> = (0..n)
        .map(|k| {
            let p = norm(cross(v[k], v[(k + 1) % n]));
            [sense * p[0], sense * p[1], sense * p[2]]
        })
        .collect();
    for (k, nk) in normals.iter().enumerate() {
        for (j, &vj) in v.iter().enumerate() {
            if j != k && j != (k + 1) % n && dot(vj, *nk) <= 0.0 {
                return None;
            }
        }
    }
    Some(normals)
}

/// The Moc of a convex Polygon holds the cells whose center is inside it,
/// over random triangles and quadrilaterals and ones with a vertex at a
/// pole or on a meridian at a multiple of 90 degrees.
#[test]
#[ignore = "a sweep of many cases against the CDS library; run with --release -- --ignored --nocapture"]
fn sweep_polygons() {
    let mut tally = Tally::new("sweep_polygons");
    let mut rng = Rng::new();
    let centers = all_centers();
    let mut rejected = 0usize;
    let mut i = 0;
    while i < 600 {
        let nv = 3 + rng.below(2) as usize;
        let cap = rng.range(1.0, 60.0) * DD2R;
        // The special vertex, if any, as longitude and latitude in radians.
        let (special, kind) = if i < 500 {
            (None, "random")
        } else {
            let lon = f64::from(rng.below(4) as u32) * FRAC_PI_2;
            if rng.below(2) == 0 {
                let lat = if rng.below(2) == 0 {
                    FRAC_PI_2
                } else {
                    -FRAC_PI_2
                };
                (Some((lon, lat)), "pole vertex")
            } else {
                (
                    Some((lon, rng.range(-80.0, 80.0) * DD2R)),
                    "meridian vertex",
                )
            }
        };
        let middle = match special {
            Some((lon, lat)) => unit_rad(lon, lat),
            None => {
                let (lon, lat) = rng.sky();
                unit_rad(lon, lat)
            }
        };
        let mut lonlats: Vec<(f64, f64)> = special.into_iter().collect();
        while lonlats.len() < nv {
            lonlats.push(lonlat(rng.in_cap(middle, cap)));
        }
        // Order the vertices by azimuth about their mean, anticlockwise as
        // seen from inside the sphere.
        let v: Vec<[f64; 3]> = lonlats.iter().map(|&(a, b)| unit_rad(a, b)).collect();
        let mean = norm(
            v.iter()
                .fold([0.0; 3], |s, p| [s[0] + p[0], s[1] + p[1], s[2] + p[2]]),
        );
        let (e1, e2) = tangent_basis(mean);
        let mut order_by: Vec<(f64, (f64, f64))> = lonlats
            .iter()
            .zip(&v)
            .map(|(&ll, &p)| (-dot(p, e2).atan2(dot(p, e1)), ll))
            .collect();
        order_by.sort_by(|a, b| a.0.total_cmp(&b.0));
        let lonlats: Vec<(f64, f64)> = order_by.into_iter().map(|(_, ll)| ll).collect();
        let v: Vec<[f64; 3]> = lonlats.iter().map(|&(a, b)| unit_rad(a, b)).collect();
        let Some(normals) = convex_normals(&v) else {
            rejected += 1;
            continue;
        };
        let area = polygon_area(&v);
        if dot(v[2], cross(v[0], v[1])) >= 0.0 || area >= TAU {
            rejected += 1;
            continue;
        }
        let order = bounded_order(3 + rng.below(6) as u8, area / (4.0 * PI)).max(3);
        let points: Vec<Vec<f64>> = lonlats.iter().map(|&(a, b)| vec![a, b]).collect();
        let polygon = PolygonBuilder::new(SkyFrame::new(SkySystem::Icrs), points)
            .unwrap()
            .build()
            .unwrap();
        let list: Vec<String> = lonlats
            .iter()
            .map(|&(a, b)| format!("({:.12}, {:.12})", a / DD2R, b / DD2R))
            .collect();
        let what = format!("Polygon {i} ({kind}) with vertices {} deg", list.join(" "));
        let extent = v
            .iter()
            .flat_map(|&a| v.iter().map(move |&b| separation(a, b)))
            .fold(0.0, f64::max);
        compare_region(
            &mut tally,
            order,
            &polygon,
            &centers[usize::from(order)],
            |p| {
                let inside = normals.iter().all(|&nk| dot(p, nk) > 0.0);
                let distance = normals
                    .iter()
                    .map(|&nk| dot(p, nk).abs().asin())
                    .fold(f64::INFINITY, f64::min);
                (inside, distance)
            },
            extent,
            false,
            &what,
        );
        i += 1;
    }
    println!("sweep_polygons: {rejected} candidate polygons rejected as not convex");
    tally.finish("cells");
}
