// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later
//! Tests of `Moc::cell_boundary` against the `cdshealpix` crate.
//!
//! See `docs/superpowers/specs/2026-12-03-stcs-moc-demo-design.md`.

use cdshealpix::compass_point::Cardinal;
use cdshealpix::nested;
use starlink_ast::error::ErrorCode;
use starlink_ast::regions::{CmpOperator, MOC_MAX_ORDER, Moc, Region};

/// The angular separation of two sky positions in radians.
fn separation(a: [f64; 2], b: (f64, f64)) -> f64 {
    let (dlon, dlat) = (b.0 - a[0], b.1 - a[1]);
    let h = (dlat / 2.0).sin().powi(2) + a[1].cos() * b.1.cos() * (dlon / 2.0).sin().powi(2);
    2.0 * h.sqrt().min(1.0).asin()
}

/// The corners of the boundary mesh and of `cell_boundary` sit HALF = 0.49999
/// of a cell from its center, a hundred-thousandth of a cell inside the true
/// corner, so they match the true corners to a tolerance that shrinks with
/// the cell: 1e-4 radian at order 0.
fn tolerance(order: i32) -> f64 {
    1.0e-4 / f64::from(1_i32 << order)
}

/// The first, last and two middle cells of each facet at `order`.
fn sample(order: i32) -> Vec<i64> {
    let n = 1_i64 << (2 * order);
    let mut cells: Vec<i64> = (0..12)
        .flat_map(|f| [f * n, f * n + n - 1, f * n + n / 2, f * n + n / 3])
        .collect();
    cells.sort_unstable();
    cells.dedup();
    cells
}

fn nearest(point: [f64; 2], oracle: &[(f64, f64)]) -> f64 {
    oracle
        .iter()
        .map(|&o| separation(point, o))
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn corners_match_cdshealpix_vertices() {
    let moc = Moc::new();
    for order in [0, 4, 8, 12] {
        for npix in sample(order) {
            let corners = moc.cell_boundary(order, npix, 1).unwrap();
            assert_eq!(corners.len(), 4);
            let oracle = nested::vertices(order as u8, npix as u64);
            for c in &corners {
                assert!(
                    c[0] >= 0.0 && c[0] < std::f64::consts::TAU,
                    "{order}/{npix}: ra {}",
                    c[0]
                );
                let d = nearest(*c, &oracle);
                assert!(
                    d <= tolerance(order),
                    "{order}/{npix}: corner {c:?} is {d} from every vertex"
                );
            }
        }
    }
}

#[test]
fn edge_points_match_cdshealpix_path() {
    let moc = Moc::new();
    for order in [0, 4, 8, 12] {
        for npix in sample(order) {
            let points = moc.cell_boundary(order, npix, 4).unwrap();
            assert_eq!(points.len(), 16);
            let oracle =
                nested::path_along_cell_edge(order as u8, npix as u64, &Cardinal::S, false, 4);
            assert_eq!(oracle.len(), 16);
            for p in &points {
                let d = nearest(*p, &oracle);
                assert!(
                    d <= tolerance(order),
                    "{order}/{npix}: point {p:?} is {d} from the path"
                );
            }
        }
    }
}

#[test]
fn corners_are_the_first_point_of_each_edge() {
    let moc = Moc::new();
    let corners = moc.cell_boundary(5, 1234, 1).unwrap();
    let fine = moc.cell_boundary(5, 1234, 3).unwrap();
    assert_eq!(fine.len(), 12);
    for k in 0..4 {
        assert_eq!(fine[3 * k], corners[k]);
    }
}

#[test]
fn a_one_cell_moc_mesh_is_the_four_corners() {
    // The mesh's RA is in [-PI, PI), so RA is compared modulo a turn.
    for (order, npix) in [(0, 0), (3, 500), (8, 700_000)] {
        let mut moc = Moc::new();
        moc.add_cell(CmpOperator::Or, order, npix).unwrap();
        let mesh = moc.region_mesh().unwrap();
        assert_eq!(mesh.npoint(), 4, "{order}/{npix}");
        let corners = moc.cell_boundary(order, npix, 1).unwrap();
        for c in &corners {
            let hit = (0..4).any(|i| {
                let p = mesh.point(i);
                let dra = (p[0] - c[0]).rem_euclid(std::f64::consts::TAU);
                let dra = dra.min(std::f64::consts::TAU - dra);
                dra < 1e-12 && (p[1] - c[1]).abs() < 1e-12
            });
            assert!(hit, "{order}/{npix}: {c:?} is not a mesh point");
        }
    }
}

#[test]
fn cell_boundary_rejects_bad_arguments() {
    let moc = Moc::new();
    for (order, npix, n) in [
        (-1, 0, 1),
        (MOC_MAX_ORDER + 1, 0, 1),
        (2, -1, 1),
        (2, 192, 1),
        (2, 0, 0),
    ] {
        let err = moc.cell_boundary(order, npix, n).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Invar, "{order}/{npix}/{n}: {err}");
    }
    assert!(moc.cell_boundary(2, 191, 1).is_ok());
}
