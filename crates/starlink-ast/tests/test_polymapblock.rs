// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! A PolyMap gives the same results however many points it transforms at once.
//!
//! Ancestor: `ast_tester/testpolymapblock.c`. Eight or more points are
//! transformed in blocks and fewer one at a time, and the two must agree bit
//! for bit. `common/blocks.rs` lists what the Rust test cannot check. The
//! cases of four inputs, of non-finite values and of an iterative inverse over
//! many points are not in the C test.

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::from_native_string;
use starlink_ast::mappings::{ChebyMap, Mapping, PolyMap, PolyTerm};

use crate::common::blocks::{Uniform, check_agree, check_inverse_after_use, terms, tran};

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
    check_agree("poly2", &pm, &axes, true, 7);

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
    let out = check_agree("poly2 with bad inputs", &pm, &axes, true, 7);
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
fn inverses() {
    let mut u = Uniform::new();
    let np = 600;
    let mut axes = [u.fill(np, -1000.0, 1000.0), u.fill(np, -1000.0, 1000.0)];
    axes[0][100] = BAD_VALUE;

    let mut pm = PolyMap::new(2, 2, &terms(2, &LIN_F), Some(&terms(2, &LIN_I))).unwrap();
    check_agree("inverse coefficients", &pm, &axes, false, 7);
    pm.invert();
    let out = check_agree("inverted PolyMap", &pm, &axes, true, 7);
    assert!((out[0][0] - (0.5 * axes[0][0] - 0.125 * axes[1][0])).abs() <= 1.0e-9);

    let pm = polymap(2, 2, &QUAD);
    assert!(pm.iter_inverse());
    axes[1][200] = f64::NAN;
    let out = check_agree("iterative inverse", &pm, &axes, false, 7);
    for axis in &out {
        assert!(is_bad(axis[100]) && !is_bad(axis[101]));
        assert!(is_bad(axis[200]) && !is_bad(axis[201]));
    }
}

/// The iterative inverse over many points, of which some have no solution and
/// so use every iteration while their neighbors converge.
#[test]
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
        check_agree("iterative inverse of many points", &pm, &axes, false, 7);
        check_agree("iterative inverse of many points", &pm, &axes, false, 300);
    }
}

/// Terms in which the last, the first or every input has a zero power, with
/// coefficients that are not exact, so that a factor for a zero power would
/// change the rounding of the sum.
#[test]
fn zero_powers() {
    #[rustfmt::skip]
    let table = [
        1.0 / 3.0, 1., 1., 0.,
        1.0 / 7.0, 1., 0., 1.,
        0.1,       1., 2., 0.,
        0.3,       1., 0., 0.,
        0.3,       2., 0., 0.,
        0.1,       2., 0., 1.,
        1.0 / 7.0, 2., 1., 0.,
        1.0 / 3.0, 2., 1., 1.,
    ];
    let mut u = Uniform::new();
    let axes = [u.fill(600, -10.0, 10.0), u.fill(600, -10.0, 10.0)];
    check_agree("zero powers", &polymap(2, 2, &table), &axes, true, 7);
}

/// Five inputs, and terms with one to five factors.
#[test]
fn five_inputs() {
    #[rustfmt::skip]
    let table = [
        1.0 / 3.0, 1., 1., 0., 0., 0., 0.,
        1.0 / 7.0, 1., 0., 1., 0., 2., 0.,
        0.1,       1., 1., 0., 1., 0., 1.,
        0.3,       1., 1., 2., 0., 1., 1.,
        0.7,       1., 1., 1., 1., 1., 0.,
        1.1,       1., 2., 1., 3., 1., 1.,
        0.9,       1., 0., 0., 0., 0., 0.,
    ];
    let mut u = Uniform::new();
    let mut axes: [Vec<f64>; 5] = std::array::from_fn(|_| u.fill(600, -2.0, 2.0));
    axes[4][50] = BAD_VALUE;
    let out = check_agree("five inputs", &polymap(5, 1, &table), &axes, true, 7);
    assert!(is_bad(out[0][50]) && !is_bad(out[0][51]));
}

/// The iterative inverse returns to the original position with one, two and
/// three axes. With the smallest outputs the determinant of the equations is
/// too small to be formed directly.
#[test]
fn round_trip() {
    let mut u = Uniform::new();
    let np = 600;
    let axes: [Vec<f64>; 3] = std::array::from_fn(|_| u.fill(np, -100.0, 100.0));
    for nax in 1..=3 {
        for unit in [1.0, 1.0e-120, 1.0e-250] {
            // Each output is a multiple of its own input, plus a little of
            // the next input (or of its own, with one axis) and of its own
            // square.
            let term = |coeff: f64, i: usize, input: usize, power: usize| {
                let mut powers = vec![0; nax];
                powers[input] = power;
                PolyTerm {
                    coeff: coeff * unit,
                    out_axis: i + 1,
                    powers,
                }
            };
            let terms: Vec<PolyTerm> = (0..nax)
                .flat_map(|i| {
                    [
                        term(1.5, i, i, 1),
                        term(0.25, i, (i + 1) % nax, 1),
                        term(1.0e-4, i, i, 2),
                    ]
                })
                .collect();
            let mut pm = PolyMap::new(nax, nax, &terms, None).unwrap();
            pm.set_niter_inverse(20);
            pm.set_tol_inverse(1.0e-10).unwrap();
            let back = tran(&pm, &tran(&pm, &axes[..nax], true, np), false, np);
            for (axis, (back, start)) in back.iter().zip(&axes).enumerate() {
                for (point, (b, s)) in back.iter().zip(start).enumerate() {
                    assert!(
                        (b - s).abs() <= 1.0e-9,
                        "{nax} axes, unit {unit:e}, axis {axis}, point {point}: {b} not {s}"
                    );
                }
            }
        }
    }
}

/// The iterative inverse gives the same bits after the PolyMap has been used,
/// copied, written and read back, and inverted twice.
#[test]
fn inverse_after_use() {
    let mut u = Uniform::new();
    let axes = [u.fill(600, -500.0, 500.0), u.fill(600, -500.0, 500.0)];
    let pm = polymap(2, 2, &QUAD);
    check_inverse_after_use(&pm, &pm.to_native_string().unwrap(), &axes);
}

/// Points that are bad, or have no solution, do not affect the others.
#[test]
fn inverse_failures() {
    let pm = polymap(2, 2, &QUAD);
    let np = 600;
    let all_bad = [vec![BAD_VALUE; np], vec![BAD_VALUE; np]];
    let out = check_agree("all bad", &pm, &all_bad, false, 1);
    assert!(out.iter().flatten().all(|&v| is_bad(v)));

    let mut u = Uniform::new();
    let mut axes = [u.fill(np, -500.0, 500.0), u.fill(np, -500.0, 500.0)];
    for i in (0..np).step_by(10) {
        axes[0][i] = -1.0e6;
    }
    // A PolyMap returns the last iterate where the iteration does not
    // converge, so nothing says that those points have failed.
    let out = check_agree("no solution", &pm, &axes, false, 1);
    for i in (0..np).filter(|i| i % 10 != 0) {
        assert!(!is_bad(out[0][i]) && !is_bad(out[1][i]), "point {i}");
    }
}

/// An iterative inverse is done in batches of 12000 points. The points either
/// side of the edges of a batch, the last few of an incomplete batch, and
/// those that share a batch with a point that is bad or has no solution, all
/// get the results that they get in small calls.
#[test]
fn inverse_batches() {
    let mut u = Uniform::new();
    let pm = polymap(2, 2, &QUAD);
    let (lbnd, ubnd) = ([-600.0; 2], [600.0; 2]);
    let mut cm = ChebyMap::new(2, 2, &terms(2, &QUAD), None, &lbnd, &ubnd, None, None).unwrap();
    cm.set_iter_inverse(true).unwrap();
    let maps: [(&dyn Mapping, f64); 2] = [(&pm, 500.0), (&cm, 0.9)];
    for (map, hi) in maps {
        let np = 24_011;
        let mut axes = [u.fill(np, -hi, hi), u.fill(np, -hi, hi)];
        axes[0][11_998] = BAD_VALUE;
        axes[1][12_001] = -1.0e6;
        axes[1][23_999] = BAD_VALUE;
        axes[0][24_009] = 1.0e6;
        for np in [11_999, 12_000, 12_001, 24_000, 24_011] {
            let axes = axes.each_ref().map(|axis| axis[..np].to_vec());
            let out = check_agree("inverse batches", map, &axes, false, 7);
            for i in (0..np).filter(|i| ![12_001, 24_009].contains(i)) {
                let bad = is_bad(out[0][i]) || is_bad(out[1][i]);
                assert_eq!(bad, i == 11_998 || i == 23_999, "point {i} of {np}");
            }
        }
    }
}

/// A PolyMap or ChebyMap read from a dump may have a forward transformation
/// with no terms, which is zero everywhere. No point has an inverse, other
/// than one that the initial guess already solves.
#[test]
fn no_terms() {
    let dumps = [
        " Begin PolyMap\n Nin = 1\n IsA Mapping\n MPF1 = 1\n NCF1 = 0\n IterInv = 1\n \
         End PolyMap\n",
        " Begin ChebyMap\n Nin = 1\n IsA Mapping\n MPF1 = 1\n NCF1 = 0\n IterInv = 1\n \
         IsA PolyMap\n FSCL1 = 1\n FOFF1 = 0\n End ChebyMap\n",
    ];
    for dump in dumps {
        let map = from_native_string(dump).unwrap();
        let map = map.as_mapping().unwrap();
        assert_eq!(tran(map, &[vec![0.25, 0.5]], true, 2), [[0.0, 0.0]]);
        assert_eq!(
            tran(map, &[vec![1.0, 1.0]], false, 2),
            [[BAD_VALUE, BAD_VALUE]]
        );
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
    check_agree("ChebyMap", &cm, &axes, true, 7);
}

/// Either side of the threshold between the two loops.
#[test]
fn threshold() {
    let mut u = Uniform::new();
    let pm = polymap(2, 2, &POLY2);
    for np in [7, 8, 9] {
        let axes = [u.fill(np, -2048.0, 2048.0), u.fill(np, -2048.0, 2048.0)];
        check_agree(&format!("{np} points"), &pm, &axes, true, 1);
    }
}
