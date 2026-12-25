// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! A PolyMap gives the same results however many points it transforms at once.
//!
//! Ancestor: `ast_tester/testpolymapblock.c`. Sixteen or more points are
//! transformed in blocks and fewer one at a time, and the two must agree bit
//! for bit. `common/blocks.rs` lists what the Rust test cannot check. The
//! cases of four inputs, of non-finite values and of an iterative inverse over
//! many points are not in the C test.
//!
//! The optional `simd-eval` kernels replace the default loops for 128 points or
//! more of a PolyMap with two inputs and two outputs. They use fused
//! multiply-adds and give an infinity for a bad coefficient, so the three tests
//! that would compare them with the default loops run only without that feature.

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::mappings::{ChebyMap, Mapping, PolyMap};

use crate::common::blocks::{Uniform, check_agree, terms};

/// Degree-2 two-dimensional PolyMap, 10 terms.
#[rustfmt::skip]
const POLY2: [f64; 40] = [
    0.11034133, 1., 1., 0.,
    -3.0e-8,    1., 2., 0.,
    3.4168e-4,  1., 0., 1.,
    -1.0e-8,    1., 0., 2.,
    1.4e-7,     1., 1., 1.,
    3.1436e-4,  2., 1., 0.,
    7.0e-8,     2., 2., 0.,
    0.10828278, 2., 0., 1.,
    2.1e-7,     2., 0., 2.,
    -2.0e-8,    2., 1., 1.,
];

/// Two outputs of two inputs: the first uses both inputs, the second only the
/// second input, so a bad first input leaves it good.
#[rustfmt::skip]
const DEP: [f64; 20] = [
    0.5,  1., 0., 0.,
    1.25, 1., 1., 0.,
    1.0,  1., 0., 1.,
    2.0,  2., 0., 1.,
    -0.5, 2., 0., 2.,
];

/// Two outputs of three inputs, with powers up to four and the third input
/// unused.
#[rustfmt::skip]
const THREE: [f64; 30] = [
    1.0,    1., 1., 0., 0.,
    2.0e-3, 1., 2., 1., 0.,
    -1.0e-9, 1., 4., 0., 0.,
    3.0,    2., 0., 1., 0.,
    5.0e-4, 2., 1., 2., 0.,
    7.0e-7, 2., 0., 3., 0.,
];

/// One output of four inputs, with terms that use from none to all four, and
/// coefficients for which the order of a term's products matters.
#[rustfmt::skip]
const FOUR: [f64; 36] = [
    0.25,  1., 0., 0., 0., 0.,
    1.5,   1., 1., 0., 0., 0.,
    -0.5,  1., 0., 2., 0., 1.,
    0.3,   1., 1., 1., 1., 0.,
    3.0,   1., 0., 0., 3., 0.,
    -0.75, 1., 1., 2., 1., 1.,
];

/// One output of one input, a cubic.
#[rustfmt::skip]
const CUBIC: [f64; 12] = [
    1.0,    1., 0.,
    0.5,    1., 1.,
    -0.01,  1., 2.,
    1.0e-4, 1., 3.,
];

/// A linear transformation and its exact inverse.
#[rustfmt::skip]
const LIN_F: [f64; 16] = [
    2.0, 1., 1., 0.,
    1.0, 1., 0., 1.,
    0.0, 2., 1., 0.,
    4.0, 2., 0., 1.,
];
#[rustfmt::skip]
const LIN_I: [f64; 16] = [
    0.5,    1., 1., 0.,
    -0.125, 1., 0., 1.,
    0.0,    2., 1., 0.,
    0.25,   2., 0., 1.,
];

/// A mild quadratic distortion of the identity, for the iterative inverse.
#[rustfmt::skip]
const QUAD: [f64; 24] = [
    1.0,     1., 1., 0.,
    1.0e-5,  1., 2., 0.,
    2.0e-5,  1., 1., 1.,
    1.0,     2., 0., 1.,
    -1.5e-5, 2., 0., 2.,
    1.0e-5,  2., 1., 1.,
];

fn polymap(nin: usize, nout: usize, table: &[f64]) -> PolyMap {
    PolyMap::new(nin, nout, &terms(nin, table), None).unwrap()
}

fn is_bad(v: f64) -> bool {
    v == BAD_VALUE
}

/// The degree-2 PolyMap over several blocks, then with bad inputs scattered
/// through the points and at the edges of the blocks of 256 points.
#[test]
fn poly2() {
    let mut u = Uniform::new();
    let np = 1030;
    let pm = polymap(2, 2, &POLY2);
    let mut axes = [u.fill(np, -2048.0, 2048.0), u.fill(np, -2048.0, 2048.0)];
    check_agree("poly2", &pm, &axes, true, 13);

    for i in 0..np {
        if i % 7 == 0 {
            axes[0][i] = BAD_VALUE;
        }
        if i % 11 == 0 {
            axes[1][i] = BAD_VALUE;
        }
    }
    axes[0][255] = BAD_VALUE;
    axes[1][256] = BAD_VALUE;
    axes[0][511] = BAD_VALUE;
    axes[0][np - 1] = BAD_VALUE;
    let out = check_agree("poly2 with bad inputs", &pm, &axes, true, 13);
    for i in 0..np {
        let bad = is_bad(axes[0][i]) || is_bad(axes[1][i]);
        assert_eq!(is_bad(out[0][i]), bad, "point {i}");
        assert_eq!(is_bad(out[1][i]), bad, "point {i}");
    }
}

/// Each output of the `DEP` PolyMap follows the inputs that it uses.
fn assert_dependence(axes: &[Vec<f64>], out: &[Vec<f64>]) {
    for i in 0..axes[0].len() {
        let (x, y) = (is_bad(axes[0][i]), is_bad(axes[1][i]));
        assert_eq!(is_bad(out[0][i]), x || y, "output 1 of point {i}");
        assert_eq!(is_bad(out[1][i]), y, "output 2 of point {i}");
    }
}

/// An output that uses no power of a bad input stays good.
#[test]
fn dependence() {
    let mut u = Uniform::new();
    let np = 600;
    let mut axes = [u.fill(np, -10.0, 10.0), u.fill(np, -10.0, 10.0)];
    for i in (0..np).step_by(5) {
        axes[0][i] = BAD_VALUE;
    }
    axes[1][300] = BAD_VALUE;
    let out = check_agree("dependence", &polymap(2, 2, &DEP), &axes, true, 7);
    assert_dependence(&axes, &out);
}

/// Blocks in which every point has a bad input: the first block of 256
/// points, the third, where it is the first input of one point and the second
/// input of the next, and the partial last block.
#[test]
fn bad_blocks() {
    let mut u = Uniform::new();
    let np = 1000;
    let mut axes = [u.fill(np, -10.0, 10.0), u.fill(np, -10.0, 10.0)];
    let [x, y] = &mut axes;
    for (i, (x, y)) in x.iter_mut().zip(y).enumerate() {
        match i / 256 {
            1 => {}
            2 if i % 2 == 1 => *y = BAD_VALUE,
            _ => *x = BAD_VALUE,
        }
    }
    let out = check_agree("bad blocks", &polymap(2, 2, &DEP), &axes, true, 7);
    assert_dependence(&axes, &out);
}

/// Three inputs, the third unused and full of bad values; four inputs; and
/// one input.
#[test]
fn shapes() {
    let mut u = Uniform::new();
    let np = 700;
    let x = u.fill(np, -100.0, 100.0);
    let y = u.fill(np, -100.0, 100.0);
    let z = (0..np)
        .map(|i| if i % 3 != 0 { BAD_VALUE } else { 1.0 })
        .collect();
    let mut axes = vec![x, y, z];
    let out = check_agree("three inputs", &polymap(3, 2, &THREE), &axes, true, 9);
    assert!(!out.iter().flatten().any(|&v| is_bad(v)));

    let four = [0, 1, 2, 3].map(|_| u.fill(np, -10.0, 10.0));
    let mut four = four.to_vec();
    four[3][99] = BAD_VALUE;
    let out = check_agree("four inputs", &polymap(4, 1, &FOUR), &four, true, 9);
    assert!(is_bad(out[0][99]) && !is_bad(out[0][100]));

    axes.truncate(1);
    axes[0][17] = BAD_VALUE;
    let out = check_agree("cubic", &polymap(1, 1, &CUBIC), &axes, true, 5);
    assert!(is_bad(out[0][17]) && !is_bad(out[0][18]));
}

/// A bad coefficient makes its output bad everywhere and only there.
#[test]
#[cfg_attr(
    feature = "simd-eval",
    ignore = "the simd-eval kernels do not give the same bits as the default loops"
)]
fn bad_coefficient() {
    let mut u = Uniform::new();
    let np = 300;
    let mut table = DEP;
    table[4 * 4] = BAD_VALUE;
    let axes = [u.fill(np, -10.0, 10.0), u.fill(np, -10.0, 10.0)];
    let out = check_agree("bad coefficient", &polymap(2, 2, &table), &axes, true, 11);
    assert!(out[1].iter().all(|&v| is_bad(v)));
    assert!(!out[0].iter().any(|&v| is_bad(v)));
}

/// An infinite input, and terms that overflow, whose sums may be NaN.
#[test]
fn not_finite() {
    let mut u = Uniform::new();
    let np = 300;
    let mut axes = [u.fill(np, -10.0, 10.0), u.fill(np, -10.0, 10.0)];
    axes[0][20] = f64::INFINITY;
    axes[1][21] = f64::NEG_INFINITY;
    axes[0][22] = 1.0e300;
    axes[1][22] = 1.0e300;
    axes[1][23] = f64::NAN;
    let out = check_agree("not finite", &polymap(2, 2, &POLY2), &axes, true, 7);
    assert!(is_bad(out[0][23]) && is_bad(out[1][23]));
}

/// The inverse coefficients, directly and through an inverted PolyMap, and
/// the iterative inverse.
#[test]
#[cfg_attr(
    feature = "simd-eval",
    ignore = "the simd-eval kernels do not give the same bits as the default loops"
)]
fn inverses() {
    let mut u = Uniform::new();
    let np = 600;
    let mut axes = [u.fill(np, -1000.0, 1000.0), u.fill(np, -1000.0, 1000.0)];
    axes[0][100] = BAD_VALUE;

    let mut pm = PolyMap::new(2, 2, &terms(2, &LIN_F), Some(&terms(2, &LIN_I))).unwrap();
    check_agree("inverse coefficients", &pm, &axes, false, 13);
    pm.invert();
    let out = check_agree("inverted PolyMap", &pm, &axes, true, 13);
    assert!((out[0][0] - (0.5 * axes[0][0] - 0.125 * axes[1][0])).abs() <= 1.0e-9);

    let pm = polymap(2, 2, &QUAD);
    assert!(pm.iter_inverse());
    let out = check_agree("iterative inverse", &pm, &axes, false, 13);
    assert!(is_bad(out[0][100]) && !is_bad(out[0][101]));
}

/// The iterative inverse over many points, of which some have no solution and
/// so use every iteration while their neighbors converge.
#[test]
#[cfg_attr(
    feature = "simd-eval",
    ignore = "the simd-eval kernels do not give the same bits as the default loops"
)]
fn iterative_inverse_of_many_points() {
    let mut u = Uniform::new();
    let np = 5000;
    let mut pm = polymap(2, 2, &QUAD);
    let mut axes = [u.fill(np, -1000.0, 1000.0), u.fill(np, -1000.0, 1000.0)];
    for i in (0..np).step_by(701) {
        axes[0][i] = -1.0e6;
    }
    axes[1][1024] = BAD_VALUE;
    for niter in [1, 4, 12] {
        pm.set_niter_inverse(niter);
        check_agree("iterative inverse of many points", &pm, &axes, false, 13);
        check_agree("iterative inverse of many points", &pm, &axes, false, 300);
    }
}

/// A ChebyMap forms its Chebyshev powers for a block through its own method;
/// the two paths must still agree.
#[test]
fn chebymap() {
    let mut u = Uniform::new();
    let np = 600;
    let (lbnd, ubnd) = ([-2048.0; 2], [2048.0; 2]);
    let cm = ChebyMap::new(2, 2, &terms(2, &POLY2), None, &lbnd, &ubnd, None, None).unwrap();
    let mut axes = [u.fill(np, -2048.0, 2048.0), u.fill(np, -2048.0, 2048.0)];
    axes[0][8] = BAD_VALUE;
    check_agree("ChebyMap", &cm, &axes, true, 13);
}

/// Either side of the threshold between the two loops.
#[test]
fn threshold() {
    let mut u = Uniform::new();
    let pm = polymap(2, 2, &POLY2);
    for np in [15, 16, 17] {
        let axes = [u.fill(np, -2048.0, 2048.0), u.fill(np, -2048.0, 2048.0)];
        check_agree(&format!("{np} points"), &pm, &axes, true, 1);
    }
}
