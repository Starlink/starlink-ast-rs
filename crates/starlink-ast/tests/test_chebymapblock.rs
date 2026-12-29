// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! A ChebyMap gives the same results however many points it transforms at
//! once.
//!
//! Ancestor: `ast_tester/testchebymapblock.c`. Eight or more points are
//! transformed in blocks, whose Chebyshev polynomials are formed together,
//! and fewer one at a time. The two must agree bit for bit.
//! `common/blocks.rs` lists what the Rust test cannot check. The cases of a
//! box whose edges are rounded, and of an iterative inverse with points that
//! have no solution, are not in the C test.

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::mappings::{ChebyMap, Mapping, PolyMap};
use starlink_ast::{AnyObject, from_native_string};

use crate::common::blocks::{Uniform, check_agree, check_inverse_after_use, terms, tran};

/// The half-width of the box of the degree-3 ChebyMap.
const BOX: f64 = 2048.0;

/// Degree-3 two-dimensional ChebyMap, 12 terms: a slightly distorted rotation
/// of a 4096-pixel square.
#[rustfmt::skip]
const CHEBY3: [f64; 48] = [
    -1024.0, 1., 1., 0.,
    -1773.6, 1., 0., 1.,
    0.9,     1., 2., 0.,
    -0.4,    1., 1., 1.,
    0.3,     1., 0., 2.,
    0.05,    1., 3., 0.,
    -1773.6, 2., 1., 0.,
    1024.0,  2., 0., 1.,
    -0.7,    2., 2., 0.,
    0.2,     2., 1., 1.,
    0.6,     2., 0., 2.,
    -0.04,   2., 0., 3.,
];

/// Two outputs of two inputs, the first using only the first input and the
/// second only the second.
#[rustfmt::skip]
const SPLIT: [f64; 8] = [
    1.0, 1., 1., 0.,
    1.0, 2., 0., 1.,
];

/// Two outputs of three inputs, with the third input unused.
#[rustfmt::skip]
const DEP3: [f64; 20] = [
    1.0,  1., 1., 0., 0.,
    0.5,  1., 2., 0., 0.,
    1.0,  2., 0., 1., 0.,
    0.25, 2., 0., 2., 0.,
];

/// One output of two inputs.
#[rustfmt::skip]
const TWO_ONE: [f64; 12] = [
    1.0, 1., 1., 0.,
    0.5, 1., 0., 1.,
    0.1, 1., 1., 1.,
];

/// One output of one input, a cubic.
#[rustfmt::skip]
const ONE_ONE: [f64; 6] = [
    1.0, 1., 1.,
    0.3, 1., 3.,
];

/// A ChebyMap with no inverse coefficients, whose box is `half` either side
/// of zero on every axis.
fn chebymap(nin: usize, nout: usize, table: &[f64], half: f64) -> ChebyMap {
    let (lbnd, ubnd) = (vec![-half; nin], vec![half; nin]);
    ChebyMap::new(
        nin,
        nout,
        &terms(nin, table),
        None,
        &lbnd,
        &ubnd,
        None,
        None,
    )
    .unwrap()
}

fn cheby3() -> ChebyMap {
    chebymap(2, 2, &CHEBY3, BOX)
}

fn is_bad(v: f64) -> bool {
    v == BAD_VALUE
}

/// The degree-3 ChebyMap over several blocks, then with bad inputs at the
/// first and last point, and either side of a boundary between calls of 7
/// points and of one between blocks of 256.
#[test]
fn degree_3() {
    let mut u = Uniform::new();
    let np = 600;
    let cm = cheby3();
    let mut axes = [u.fill(np, -BOX, BOX), u.fill(np, -BOX, BOX)];
    check_agree("cheby3", &cm, &axes, true, 7);

    for i in [0, 6, 7, np - 1] {
        axes[0][i] = BAD_VALUE;
    }
    axes[1][255] = BAD_VALUE;
    axes[1][256] = BAD_VALUE;
    let out = check_agree("cheby3 with bad inputs", &cm, &axes, true, 7);
    for i in 0..np {
        let bad = is_bad(axes[0][i]) || is_bad(axes[1][i]);
        assert_eq!(is_bad(out[0][i]), bad, "point {i}");
        assert_eq!(is_bad(out[1][i]), bad, "point {i}");
    }
}

/// Points outside the box, on its edge, and not a number.
#[test]
fn outside_the_box() {
    let mut u = Uniform::new();
    let np = 600;
    let mut axes = [u.fill(np, -BOX, BOX), u.fill(np, -BOX, BOX)];
    axes[0][0] = -3000.0;
    axes[1][12] = 2049.0;
    axes[0][256] = 5000.0;
    axes[1][256] = -5000.0;
    axes[0][511] = -BOX;
    axes[1][511] = BOX;
    axes[0][300] = f64::NAN;
    let out = check_agree("outside the box", &cheby3(), &axes, true, 7);
    for o in &out {
        assert!(!is_bad(o[511]), "a point on the edge of the box is bad");
        for i in [0, 12, 256] {
            assert!(is_bad(o[i]), "point {i}, outside the box, is not bad");
        }
        assert!(is_bad(o[300]), "a NaN input did not give a bad output");
        assert!(!is_bad(o[1]), "a point inside the box is bad");
    }

    // An output that uses no power of an input that is outside the box stays
    // good, as it does for a bad input.
    let mut axes = [u.fill(np, -BOX, BOX), u.fill(np, -BOX, BOX)];
    axes[0][5] = 9999.0;
    let cm = chebymap(2, 2, &SPLIT, BOX);
    let out = check_agree("one input outside the box", &cm, &axes, true, 7);
    assert!(is_bad(out[0][5]));
    assert!(!is_bad(out[1][5]));
}

/// The ends of boxes whose scale and offset are rounded, which may normalize
/// to just outside [-1, 1] and are still inside the box.
#[test]
fn rounded_edges() {
    let np = 32;
    for (lbnd, ubnd) in [(0.1, 0.7), (1.0e6, 1.0e6 + 0.3), (-3.3, 1000.1)] {
        let cm = ChebyMap::new(
            1,
            1,
            &terms(1, &ONE_ONE),
            None,
            &[lbnd],
            &[ubnd],
            None,
            None,
        )
        .unwrap();
        let axis = (0..np).map(|i| if i % 2 == 0 { lbnd } else { ubnd });
        let out = check_agree("rounded edges", &cm, &[axis.collect()], true, 7);
        assert!(!out[0].iter().any(|&v| is_bad(v)), "[{lbnd}, {ubnd}]");
    }
}

/// Blocks in which every point is outside the box or has a bad input: the
/// first block of 256 points, where the first input is outside the box, and
/// the partial last block, where the first input of one point is bad and the
/// second input of the next is outside the box.
#[test]
fn flagged_blocks() {
    let mut u = Uniform::new();
    let np = 600;
    let mut axes = [u.fill(np, -BOX, BOX), u.fill(np, -BOX, BOX)];
    axes[0][..256].fill(2.0 * BOX);
    for i in 512..np {
        if i % 2 == 1 {
            axes[1][i] = -2.0 * BOX;
        } else {
            axes[0][i] = BAD_VALUE;
        }
    }
    let cm = chebymap(2, 2, &SPLIT, BOX);
    let out = check_agree("flagged blocks", &cm, &axes, true, 7);
    for i in 0..np {
        let x_bad = i < 256 || (i >= 512 && i % 2 == 0);
        let y_bad = i >= 512 && i % 2 == 1;
        assert_eq!(is_bad(out[0][i]), x_bad, "output 1 of point {i}");
        assert_eq!(is_bad(out[1][i]), y_bad, "output 2 of point {i}");
    }
}

/// Three inputs, the third unused and holding bad and out-of-box values.
#[test]
fn unused_input() {
    let mut u = Uniform::new();
    let np = 300;
    let mut axes = [0, 1, 2].map(|_| u.fill(np, -8.0, 8.0));
    for i in (0..np).step_by(3) {
        axes[2][i] = BAD_VALUE;
    }
    axes[2][7] = 100.0;
    axes[2][100] = f64::NAN;
    let cm = chebymap(3, 2, &DEP3, 8.0);
    let out = check_agree("unused input", &cm, &axes, true, 7);
    assert!(!out.iter().flatten().any(|&v| is_bad(v)));
}

/// Two inputs and one output; one input and one output.
#[test]
fn shapes() {
    let mut u = Uniform::new();
    let np = 300;
    let mut axes = [u.fill(np, -8.0, 8.0), u.fill(np, -8.0, 8.0)];
    axes[0][20] = BAD_VALUE;
    axes[1][40] = 9.0;
    let cm = chebymap(2, 1, &TWO_ONE, 8.0);
    let out = check_agree("two inputs, one output", &cm, &axes, true, 7);
    assert!(is_bad(out[0][20]) && is_bad(out[0][40]) && !is_bad(out[0][41]));

    let mut axis = u.fill(np, -4.0, 4.0);
    axis[17] = BAD_VALUE;
    axis[40] = 5.0;
    let cm = chebymap(1, 1, &ONE_ONE, 4.0);
    let out = check_agree("one input, one output", &cm, &[axis], true, 7);
    assert!(is_bad(out[0][17]) && is_bad(out[0][40]) && !is_bad(out[0][18]));
}

/// A ChebyMap read from a dump that lacks its scales and offsets, as dumps
/// written before they were recorded do, evaluates plain powers: bit for bit,
/// it is the PolyMap with the same coefficients.
#[test]
fn legacy() {
    let dump = cheby3().to_native_string().unwrap();
    let kept: Vec<&str> = dump
        .lines()
        .filter(|line| {
            let line = line.to_uppercase();
            !line.contains("FSCL") && !line.contains("FOFF")
        })
        .collect();
    assert!(kept.len() < dump.lines().count(), "no scale was removed");
    let AnyObject::ChebyMap(legacy) = from_native_string(&kept.join("\n")).unwrap() else {
        panic!("not a ChebyMap");
    };
    assert!(legacy.has_forward());

    let mut u = Uniform::new();
    let np = 600;
    let mut axes = [u.fill(np, -1.0, 1.0), u.fill(np, -1.0, 1.0)];
    axes[0][30] = BAD_VALUE;
    let out = check_agree("legacy", &legacy, &axes, true, 7);
    assert!(is_bad(out[0][30]) && !is_bad(out[0][31]));

    let pm = PolyMap::new(2, 2, &terms(2, &CHEBY3), None).unwrap();
    assert_eq!(out, tran(&pm, &axes, true, np));
}

/// The inverse coefficients, directly and through an inverted ChebyMap.
#[test]
fn inverse_coefficients() {
    let mut u = Uniform::new();
    let np = 600;
    let table = terms(2, &CHEBY3);
    let mut cm = ChebyMap::new(
        2,
        2,
        &table,
        Some(&table),
        &[-BOX; 2],
        &[BOX; 2],
        Some(&[-1024.0; 2]),
        Some(&[1024.0; 2]),
    )
    .unwrap();
    let mut axes = [u.fill(np, -1024.0, 1024.0), u.fill(np, -1024.0, 1024.0)];
    axes[0][100] = BAD_VALUE;
    axes[1][200] = 1500.0;
    let out = check_agree("inverse coefficients", &cm, &axes, false, 7);
    assert!(is_bad(out[0][100]) && is_bad(out[0][200]) && !is_bad(out[0][201]));
    cm.invert();
    let inverted = check_agree("inverted ChebyMap", &cm, &axes, true, 7);
    assert_eq!(inverted, out);
}

/// The iterative inverse, fed with the forward transformation of points
/// inside the box so that it has a solution to find at every point.
#[test]
fn iterative_inverse() {
    let mut u = Uniform::new();
    let np = 5000;
    let cm = cheby3();
    assert!(cm.iter_inverse());
    let axes = [u.fill(np, -BOX, BOX), u.fill(np, -BOX, BOX)];
    let fwd = tran(&cm, &axes, true, np);
    let out = check_agree("iterative inverse", &cm, &fwd, false, 7);
    check_agree("iterative inverse", &cm, &fwd, false, 300);
    for i in 0..np {
        for (o, a) in out.iter().zip(&axes) {
            assert!(!is_bad(o[i]) && (o[i] - a[i]).abs() <= 1.0e-2, "point {i}");
        }
    }
}

/// The iterative inverse where some points have no solution, are bad, or
/// start where the Jacobian is singular, among others that converge.
#[test]
fn iterative_inverse_with_unsolved_points() {
    let mut u = Uniform::new();
    let np = 3000;
    let cm = cheby3();
    let axes = [u.fill(np, -BOX, BOX), u.fill(np, -BOX, BOX)];
    let mut fwd = tran(&cm, &axes, true, np);
    for i in (0..np).step_by(97) {
        fwd[0][i] = 1.0e5;
    }
    fwd[1][1024] = BAD_VALUE;
    fwd[1][1025] = f64::INFINITY;
    let out = check_agree("unsolved points", &cm, &fwd, false, 7);
    assert!(is_bad(out[0][97]) && is_bad(out[0][1024]) && is_bad(out[0][1025]));
    assert!(!is_bad(out[0][98]));

    // T2 alone, whose slope is zero at the center of the box, where the
    // iteration starts.
    let even = chebymap(1, 1, &[1.0, 1., 2.], 4.0);
    let axis = u.fill(np, -1.2, 1.0);
    let out = check_agree("singular start", &even, &[axis], false, 7);
    assert!(out[0].iter().any(|&v| is_bad(v)) && !out[0].iter().all(|&v| is_bad(v)));
}

/// Positions on the edges of boxes whose scales and offsets are not exact,
/// and the doubles just inside them, are good, and so are the inverses of
/// their images.
#[test]
fn edges() {
    #[rustfmt::skip]
    let table = [
        1.0,  1., 1., 0.,
        0.05, 1., 2., 0.,
        1.0,  2., 0., 1.,
        0.1,  2., 1., 0.,
        0.02, 2., 0., 3.,
    ];
    let boxes = [(0.1, 0.3), (-3.0, 13.0), (1.0e6, 1.0e6 + 0.7)];
    // Every combination of the four positions on each axis.
    let positions = |(lo, hi): (f64, f64), stride: usize| -> Vec<f64> {
        let edges = [lo, hi, lo.next_up(), hi.next_down()];
        (0..600).map(|i| edges[i / stride % 4]).collect()
    };
    for bx in boxes {
        for by in boxes {
            let (lbnd, ubnd) = ([bx.0, by.0], [bx.1, by.1]);
            let what = format!("box {lbnd:?} to {ubnd:?}");
            let cm =
                ChebyMap::new(2, 2, &terms(2, &table), None, &lbnd, &ubnd, None, None).unwrap();
            let axes = [positions(bx, 1), positions(by, 4)];
            let fwd = check_agree(&what, &cm, &axes, true, 1);
            assert!(!fwd.iter().flatten().any(|&v| is_bad(v)), "{what}");
            let back = check_agree(&what, &cm, &fwd, false, 1);
            for (axis, (back, start)) in back.iter().zip(&axes).enumerate() {
                for (b, s) in back.iter().zip(start) {
                    let tol = 0.5e-6 * (ubnd[axis] - lbnd[axis]);
                    assert!((b - s).abs() <= tol, "{what}: {b} not {s}");
                }
            }
        }
    }
}

/// The iterative inverse gives the same bits after the ChebyMap has been used,
/// copied, written and read back, and inverted twice.
#[test]
fn inverse_after_use() {
    let mut u = Uniform::new();
    let axes = [u.fill(600, -500.0, 500.0), u.fill(600, -500.0, 500.0)];
    let cm = cheby3();
    check_inverse_after_use(&cm, &cm.to_native_string().unwrap(), &axes);
}

/// Points that are bad, or have no solution, do not affect the others.
#[test]
fn inverse_failures() {
    let cm = cheby3();
    let np = 600;
    let all_bad = [vec![BAD_VALUE; np], vec![BAD_VALUE; np]];
    let out = check_agree("all bad", &cm, &all_bad, false, 1);
    assert!(out.iter().flatten().all(|&v| is_bad(v)));

    let mut u = Uniform::new();
    let mut axes = [u.fill(np, -500.0, 500.0), u.fill(np, -500.0, 500.0)];
    for i in (0..np).step_by(10) {
        axes[0][i] = 1.0e6;
    }
    let out = check_agree("no solution", &cm, &axes, false, 1);
    for i in 0..np {
        let bad = i % 10 == 0;
        assert!(
            is_bad(out[0][i]) == bad && is_bad(out[1][i]) == bad,
            "point {i}"
        );
    }
}

/// Either side of the threshold between the two loops.
#[test]
fn threshold() {
    let mut u = Uniform::new();
    for np in [7, 8, 9] {
        let axes = [u.fill(np, -BOX, BOX), u.fill(np, -BOX, BOX)];
        check_agree(&format!("{np} points"), &cheby3(), &axes, true, 1);
    }
}
