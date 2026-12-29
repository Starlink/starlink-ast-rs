// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! A SplineMap gives the same results however many points it transforms at
//! once.
//!
//! Ancestor: `ast_tester/testsplinemapblock.c`. Each case transforms the same
//! positions in one call and in calls of seven points and of one, and requires
//! the same bits from all. `common/blocks.rs` lists what the Rust test cannot
//! check. A NaN position is bad here, as it is to every Mapping of this
//! library, where C takes it to be outside the area that the splines cover.
//!
//! The splines are close to a unit Mapping, so that they have an inverse.

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::mappings::{Mapping, SplineMap};

use crate::common::blocks::{self, Uniform, tran};

const NPOINT: usize = 1030;

/// The splines cover this range on each axis, in either direction from zero.
const HALF: f64 = 2048.0;

fn is_bad(v: f64) -> bool {
    v == BAD_VALUE
}

/// The `n + k` knots of a spline of order `k` that covers (-HALF:HALF), and
/// the coefficients that reproduce the position. The knots are evenly spaced
/// over that range. At each end the others coincide with its limit, or are
/// spaced out beyond it if `wide` is true.
fn make_axis(k: usize, n: usize, wide: bool) -> (Vec<f64>, Vec<f64>) {
    let last = (n - k + 1) as i64;
    let step = 2.0 * HALF / last as f64;
    let t: Vec<f64> = (0..n + k)
        .map(|i| {
            let j = i as i64 - k as i64 + 1;
            let j = if wide { j } else { j.clamp(0, last) };
            if j == last {
                HALF
            } else {
                -HALF + j as f64 * step
            }
        })
        .collect();
    let g = (0..n)
        .map(|i| match k {
            1 => 0.5 * (t[i] + t[i + 1]),
            _ => t[i + 1..i + k].iter().map(|t| t / (k - 1) as f64).sum(),
        })
        .collect();
    (t, g)
}

/// A SplineMap that differs from a unit Mapping by about 5.
fn make_spline([kx, ky]: [usize; 2], [nx, ny]: [usize; 2], wide: bool) -> SplineMap {
    let (tx, gx) = make_axis(kx, nx, wide);
    let (ty, gy) = make_axis(ky, ny, wide);
    let mut cu = Vec::new();
    let mut cv = Vec::new();
    for gx in &gx {
        for gy in &gy {
            let (a, b) = (gx / HALF, gy / HALF);
            cu.push(gx + 5.0 * (2.0 * a + 1.5 * b).sin());
            cv.push(gy + 5.0 * (1.2 * a - 2.2 * b).cos());
        }
    }
    SplineMap::from_scipy(kx, ky, nx, ny, tx, ty, &cu, &cv).unwrap()
}

fn cubic() -> SplineMap {
    make_spline([4, 4], [30, 30], false)
}

/// `blocks::check_agree` with calls of seven points and of one.
fn check_agree(what: &str, map: &SplineMap, axes: &[Vec<f64>], forward: bool) -> Vec<Vec<f64>> {
    blocks::check_agree(what, map, axes, forward, 7);
    blocks::check_agree(what, map, axes, forward, 1)
}

/// Splines of many orders.
#[test]
fn orders() {
    let mut u = Uniform::new();
    let axes = [u.fill(NPOINT, -HALF, HALF), u.fill(NPOINT, -HALF, HALF)];
    for [kx, ky] in [
        [4, 4],
        [1, 1],
        [1, 4],
        [4, 1],
        [2, 3],
        [3, 2],
        [5, 6],
        [6, 6],
    ] {
        let ny = if kx == 4 && ky == 4 { 30 } else { 17 };
        let map = make_spline([kx, ky], [30, ny], false);
        let what = format!("orders {kx} and {ky}");
        let fwd = check_agree(&what, &map, &axes, true);

        // The inverse finds the positions again, for a spline with
        // derivatives.
        if kx > 1 && ky > 1 {
            let back = check_agree(&what, &map, &fwd, false);
            for (back, start) in back.iter().zip(&axes) {
                for (b, s) in back.iter().zip(start) {
                    assert!((b - s).abs() < 0.01, "{what}: {b} not {s}");
                }
            }
        }
    }
}

/// Positions without a value, in among others.
#[test]
fn mixed() {
    let mut u = Uniform::new();
    let mut map = cubic();
    let [mut x, mut y] = [u.fill(NPOINT, -HALF, HALF), u.fill(NPOINT, -HALF, HALF)];
    for i in 0..NPOINT {
        if i % 13 == 5 {
            x[i] = if i % 2 == 1 { 2100.0 } else { -5000.0 };
        }
        if i % 7 == 3 {
            x[i] = BAD_VALUE;
        }
        if i % 11 == 6 {
            y[i] = BAD_VALUE;
        }
    }
    (x[100], y[100]) = (f64::NAN, 1.0);
    (x[103], y[103]) = (f64::INFINITY, 1.0);
    (x[107], y[107]) = (1.0, f64::NEG_INFINITY);
    let axes = [x, y];
    for outunit in [false, true] {
        map.set_out_unit(outunit);
        let what = format!("mixed positions, OutUnit {outunit}");
        let out = check_agree(&what, &map, &axes, true);
        for i in 0..NPOINT {
            let ([x, y], [u, v]) = ([axes[0][i], axes[1][i]], [out[0][i], out[1][i]]);
            let bad = [x, y].iter().any(|&v| is_bad(v) || v.is_nan());
            let inside = x.abs() <= HALF && y.abs() <= HALF;
            let ok = if bad || (!inside && !outunit) {
                is_bad(u) && is_bad(v)
            } else if !inside {
                u == x && v == y
            } else {
                (u - x).abs() < 10.0 && (v - y).abs() < 10.0
            };
            assert!(ok, "{what}: ({x},{y}) gave ({u},{v})");
        }
        check_agree(&what, &map, &axes, false);
    }
}

/// Calls in which no position is good.
#[test]
fn hopeless() {
    let map = cubic();
    for (what, value) in [("all bad", BAD_VALUE), ("all outside", 1.0e4)] {
        let axes = [vec![value; 300], vec![value; 300]];
        let out = check_agree(what, &map, &axes, true);
        assert!(out.iter().flatten().all(|&v| is_bad(v)), "{what}");
        check_agree(what, &map, &axes, false);
    }
}

/// Knots beyond the area that the spline covers.
#[test]
fn wide_knots() {
    let mut u = Uniform::new();
    let mut map = make_spline([4, 4], [30, 30], true);
    let mut axis = || u.fill(NPOINT, -1.3 * HALF, 1.3 * HALF);
    let axes = [axis(), axis()];
    for outunit in [false, true] {
        map.set_out_unit(outunit);
        for forward in [true, false] {
            check_agree(&format!("OutUnit {outunit}"), &map, &axes, forward);
        }
    }
}

/// Targets whose inverse is just beyond the edge of the area covered, with
/// other points between that take more iterations.
#[test]
fn edge() {
    let mut map = cubic();
    map.set_inv_tol(1.0e-3);
    let np = 300;
    let axes = [
        vec![HALF; np],
        (0..np).map(|i| -HALF + 13.0 * i as f64).collect(),
    ];
    let mut target = tran(&map, &axes, true, np);
    for (i, u) in target[0].iter_mut().enumerate() {
        *u += if i % 2 == 1 {
            0.01 * (i % 50) as f64
        } else {
            -500.0
        };
    }
    let out = check_agree("edge", &map, &target, false);
    for (&u, &v) in out[0].iter().zip(&out[1]) {
        assert!(
            is_bad(u) || (u.abs() <= HALF && v.abs() <= HALF),
            "({u},{v}) is outside the area covered"
        );
    }
}

/// The attributes that limit the inverse, and points that have none.
#[test]
fn limits() {
    let mut u = Uniform::new();
    let mut map = cubic();
    let np = 300;
    let mut axis = || u.fill(np, -0.9 * HALF, 0.9 * HALF);
    let mut axes = [axis(), axis()];
    map.set_inv_tol(0.0);
    for niter in 0..2 {
        map.set_inv_niter(niter);
        let out = check_agree("limits", &map, &axes, false);
        assert!(
            out.iter().flatten().all(|&v| is_bad(v)),
            "{niter} iterations"
        );
    }
    map.clear_inv_niter();
    map.clear_inv_tol();
    axes[0][150] = 1.0e6;
    let out = check_agree("one hopeless point", &map, &axes, false);
    for (i, &u) in out[0].iter().enumerate() {
        assert_eq!(is_bad(u), i == 150, "point {i}");
    }

    // Values that are far too large, or infinite, have no position. The
    // squares of some of these overflow.
    let far = [
        1.0e6,
        1.0e153,
        1.0e155,
        -1.0e200,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ];
    for outunit in [false, true] {
        map.set_out_unit(outunit);
        let mut axes = [axis(), axis()];
        for (i, &far) in far.iter().enumerate() {
            axes[0][20 + 40 * i] = far;
            axes[1][40 + 40 * i] = far;
        }
        let out = check_agree("far values", &map, &axes, false);
        for i in 0..np {
            let is_far = (20..=240).contains(&i) && i % 20 == 0;
            assert_eq!([is_bad(out[0][i]), is_bad(out[1][i])], [is_far; 2], "{i}");
        }
    }
}

/// The rates of change do not depend on what has been transformed, and agree
/// with finite differences.
#[test]
fn rate() {
    let mut u = Uniform::new();
    let map = cubic();
    let np = 300;
    let mut axis = || u.fill(np, -0.99 * HALF, 0.99 * HALF);
    let axes = [axis(), axis()];
    let rates = || -> Vec<f64> {
        (0..np)
            .flat_map(|i| {
                let at = [axes[0][i], axes[1][i]];
                [(1, 1), (1, 2), (2, 1), (2, 2)].map(|(out, on)| map.rate(&at, out, on).unwrap())
            })
            .collect()
    };
    let before = rates();
    for i in 0..np {
        for j in 0..4 {
            let mut ends = [[axes[0][i]; 2], [axes[1][i]; 2]];
            ends[j % 2][0] -= 0.05;
            ends[j % 2][1] += 0.05;
            let (u, v) = map.tran2(&ends[0], &ends[1], true).unwrap();
            let out = if j < 2 { u } else { v };
            let diff = (out[1] - out[0]) / (ends[j % 2][1] - ends[j % 2][0]);
            let rate = before[4 * i + j];
            assert!((rate - diff).abs() < 1.0e-6, "point {i}: {rate} not {diff}");
        }
    }
    let [x, y] = axes.clone();
    tran(&map, &[y, x], true, np);
    assert_eq!(rates(), before);

    // If the knots of an axis all coincide, there is no value or derivative
    // anywhere.
    let knots = (0..6).map(f64::from).collect();
    let zero = [0.0; 25];
    let map = SplineMap::from_scipy(1, 1, 5, 5, vec![1.0; 6], knots, &zero, &zero).unwrap();
    assert_eq!(map.rate(&[1.0, 1.0], 1, 1).unwrap(), BAD_VALUE);
}
