// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! A MatrixMap gives the same results however many points it transforms at
//! once.
//!
//! Ancestor: `ast_tester/testmatrixmapblock.c`. A full matrix is applied to
//! sixteen or more points in blocks and to fewer without, and the two must
//! agree bit for bit. `common/blocks.rs` lists what the Rust test cannot
//! check. An infinite input times a zero element gives a bad output, where
//! `astTranP` returns the NaN that C computes.

use ndarray::Array2;
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::mappings::{Mapping, MatrixMap};

use crate::common::blocks::{Uniform, check_agree};

/// A rotation by about 37 degrees, with no zero element.
const ROT: [f64; 4] = [0.8, -0.6, 0.6, 0.8];
/// The first output depends on both inputs, the second on the second only.
const ZEL: [f64; 4] = [2.0, 1.0, 0.0, 3.0];
/// The second row is zero.
const ZROW: [f64; 4] = [2.0, 1.0, 0.0, 0.0];
/// Negative and positive elements, for the sign of zero.
const SIGNS: [f64; 4] = [-2.0, 1.0, 0.5, 1.0];
/// A bad element in the second row.
const BADEL: [f64; 4] = [2.0, 1.0, BAD_VALUE, 3.0];

fn matrixmap(nout: usize, nin: usize, elems: &[f64]) -> MatrixMap {
    MatrixMap::new(Array2::from_shape_vec((nout, nin), elems.to_vec()).unwrap()).unwrap()
}

fn is_bad(v: f64) -> bool {
    v == BAD_VALUE
}

fn is_positive_zero(v: f64) -> bool {
    v.to_bits() == 0
}

/// The rotation over several blocks, then with bad inputs scattered through
/// the points and at the edges of the blocks of 256 points.
#[test]
fn rotation() {
    let mut u = Uniform::new();
    let np = 1030;
    let mm = matrixmap(2, 2, &ROT);
    let mut axes = [u.fill(np, -1000.0, 1000.0), u.fill(np, -1000.0, 1000.0)];
    check_agree("rotation", &mm, &axes, true, 13);

    for i in 0..np {
        if i % 7 == 0 {
            axes[0][i] = BAD_VALUE;
        }
        if i % 11 == 0 {
            axes[1][i] = BAD_VALUE;
        }
    }
    axes[1][0] = BAD_VALUE;
    axes[0][255] = BAD_VALUE;
    axes[1][256] = BAD_VALUE;
    axes[0][511] = BAD_VALUE;
    axes[0][np - 1] = BAD_VALUE;
    let out = check_agree("rotation with bad inputs", &mm, &axes, true, 13);
    for i in 0..np {
        let bad = is_bad(axes[0][i]) || is_bad(axes[1][i]);
        assert_eq!(is_bad(out[0][i]), bad, "point {i}");
        assert_eq!(is_bad(out[1][i]), bad, "point {i}");
    }
}

/// A bad value in one block only, which leaves the blocks around it with none.
#[test]
fn one_block_with_a_bad_input() {
    let mut u = Uniform::new();
    let np = 1030;
    let mm = matrixmap(2, 2, &ROT);
    let mut axes = [u.fill(np, -1000.0, 1000.0), u.fill(np, -1000.0, 1000.0)];
    axes[1][600] = BAD_VALUE;
    let out = check_agree("one bad input", &mm, &axes, true, 13);
    for i in 0..np {
        assert_eq!(is_bad(out[0][i]), i == 600, "point {i}");
        assert_eq!(is_bad(out[1][i]), i == 600, "point {i}");
    }
}

/// The matrix with a zero element: a bad first input leaves the second output
/// good. The expected values are checked at the first points of two blocks.
#[test]
fn zero_element() {
    let mut u = Uniform::new();
    let np = 600;
    let mut axes = [u.fill(np, -10.0, 10.0), u.fill(np, -10.0, 10.0)];
    let given = [[1.0, BAD_VALUE, 1.0, 3.0], [2.0, 2.0, BAD_VALUE, -1.0]];
    let want = [
        [4.0, BAD_VALUE, BAD_VALUE, 5.0],
        [6.0, 6.0, BAD_VALUE, -3.0],
    ];
    for (axis, given) in axes.iter_mut().zip(&given) {
        axis[..4].copy_from_slice(given);
        axis[300..304].copy_from_slice(given);
    }
    axes[0][100] = BAD_VALUE;
    let out = check_agree("zero element", &matrixmap(2, 2, &ZEL), &axes, true, 7);
    for (o, want) in out.iter().zip(&want) {
        assert_eq!(&o[..4], want);
        assert_eq!(&o[300..304], want);
    }
    assert!(is_bad(out[0][100]) && !is_bad(out[1][100]));
}

/// A zero row gives a positive zero at every point, and negative zero
/// products do not change the sign of a zero output.
#[test]
fn zero_signs() {
    let mut u = Uniform::new();
    let np = 300;
    let axes = [u.fill(np, -10.0, 10.0), u.fill(np, -10.0, 10.0)];
    let out = check_agree("zero row", &matrixmap(2, 2, &ZROW), &axes, true, 9);
    assert!(out[1].iter().all(|&v| is_positive_zero(v)));

    // Every product is a zero, and the first is a negative zero.
    let axes = [vec![0.0; np], vec![-0.0; np]];
    let mm = matrixmap(2, 2, &SIGNS);
    let out = check_agree("negative zero products", &mm, &axes, true, 9);
    assert!(out.iter().flatten().all(|&v| is_positive_zero(v)));
}

/// An infinite input times a zero element is NaN, and so bad.
#[test]
fn infinite() {
    let mut u = Uniform::new();
    let np = 400;
    let mut axes = [u.fill(np, -10.0, 10.0), u.fill(np, -10.0, 10.0)];
    axes[0][5] = f64::INFINITY;
    axes[0][300] = f64::NEG_INFINITY;
    let out = check_agree("infinite input", &matrixmap(2, 2, &ZEL), &axes, true, 7);
    for i in [5, 300] {
        assert!(out[0][i].is_infinite() && is_bad(out[1][i]), "point {i}");
    }
}

/// A bad matrix element makes its output bad at every point and leaves the
/// other output alone.
#[test]
fn bad_element() {
    let mut u = Uniform::new();
    let np = 500;
    let mut axes = [u.fill(np, -10.0, 10.0), u.fill(np, -10.0, 10.0)];
    axes[0][3] = BAD_VALUE;
    let out = check_agree("bad element", &matrixmap(2, 2, &BADEL), &axes, true, 7);
    for i in 0..np {
        assert!(is_bad(out[1][i]), "point {i}");
        assert_eq!(is_bad(out[0][i]), i == 3, "point {i}");
    }
}

/// Matrices of one to six inputs and outputs, with and without bad inputs.
#[test]
fn shapes() {
    let mut u = Uniform::new();
    let np = 530;
    for nin in 1..=6 {
        for nout in 1..=6 {
            if (nin, nout) == (1, 1) {
                continue;
            }
            let mut elems: Vec<f64> = (1..=nin * nout).map(|v| v as f64).collect();
            elems[nin * nout / 2] = 0.0;
            let mm = matrixmap(nout, nin, &elems);
            let what = format!("{nin} inputs, {nout} outputs");
            let mut axes: Vec<_> = (0..nin).map(|_| u.fill(np, -10.0, 10.0)).collect();
            check_agree(&what, &mm, &axes, true, 11);
            for i in (0..np).step_by(37) {
                axes[nin - 1][i] = BAD_VALUE;
            }
            for i in (5..np).step_by(41) {
                axes[0][i] = BAD_VALUE;
            }
            check_agree(&what, &mm, &axes, true, 11);
        }
    }
}

/// The inverse matrix, through the inverse transformation and through an
/// inverted MatrixMap.
#[test]
fn inverse() {
    let mut u = Uniform::new();
    let np = 700;
    let mut mm = matrixmap(2, 2, &ROT);
    let mut axes = [u.fill(np, -1000.0, 1000.0), u.fill(np, -1000.0, 1000.0)];
    axes[0][17] = BAD_VALUE;
    let fwd = check_agree("rotation forward", &mm, &axes, true, 13);
    let back = check_agree("rotation inverse", &mm, &fwd, false, 13);
    for i in 0..np {
        for (b, a) in back.iter().zip(&axes) {
            if i == 17 {
                assert!(is_bad(b[i]));
            } else {
                assert!((b[i] - a[i]).abs() <= 1.0e-9, "point {i}");
            }
        }
    }
    mm.invert();
    let inverted = check_agree("inverted rotation", &mm, &fwd, true, 13);
    assert_eq!(inverted, back);
}

/// Diagonal and unit matrices.
#[test]
fn diagonal_and_unit() {
    let mut u = Uniform::new();
    let np = 300;
    let mut axes = [u.fill(np, -10.0, 10.0), u.fill(np, -10.0, 10.0)];
    axes[0][2] = BAD_VALUE;
    let mm = MatrixMap::diagonal(2, 2, &[2.0, 0.5]).unwrap();
    let out = check_agree("diagonal", &mm, &axes, true, 7);
    assert!(is_bad(out[0][2]) && !is_bad(out[1][2]));
    assert_eq!(out[0][3], 2.0 * axes[0][3]);

    let mm = MatrixMap::diagonal(2, 2, &[1.0, 1.0]).unwrap();
    let out = check_agree("unit", &mm, &axes, true, 7);
    assert_eq!(out, axes);
}

/// A bad diagonal element makes its output bad at every point, and leaves the
/// other one alone.
#[test]
fn bad_diagonal() {
    let mut u = Uniform::new();
    let np = 300;
    let mut axes = [u.fill(np, -10.0, 10.0), u.fill(np, -10.0, 10.0)];
    axes[0][2] = BAD_VALUE;
    let mm = MatrixMap::diagonal(2, 2, &[2.0, BAD_VALUE]).unwrap();
    let out = check_agree("bad diagonal", &mm, &axes, true, 7);
    for i in 0..np {
        let want = if i == 2 { BAD_VALUE } else { 2.0 * axes[0][i] };
        assert_eq!((out[0][i], out[1][i]), (want, BAD_VALUE), "point {i}");
    }
}

/// Diagonal matrices that are not square. An input with no output is not
/// used, and an output with no input is zero, even where the inputs are bad.
#[test]
fn diagonal_shapes() {
    let mut u = Uniform::new();
    let np = 300;
    let mut axes = [
        u.fill(np, -10.0, 10.0),
        u.fill(np, -10.0, 10.0),
        u.fill(np, -10.0, 10.0),
    ];
    axes[0][2] = BAD_VALUE;
    axes[2][4] = BAD_VALUE;
    let first = |i: usize| if i == 2 { BAD_VALUE } else { 2.0 * axes[0][i] };

    let mm = MatrixMap::diagonal(2, 3, &[2.0, 0.5]).unwrap();
    let out = check_agree("diagonal, three outputs", &mm, &axes[..2], true, 7);
    for i in 0..np {
        assert_eq!(
            (out[0][i], out[1][i], out[2][i]),
            (first(i), 0.5 * axes[1][i], 0.0),
            "point {i}"
        );
    }

    let mm = MatrixMap::diagonal(3, 2, &[2.0, 0.5]).unwrap();
    let out = check_agree("diagonal, three inputs", &mm, &axes, true, 7);
    for i in 0..np {
        assert_eq!(
            (out[0][i], out[1][i]),
            (first(i), 0.5 * axes[1][i]),
            "point {i}"
        );
    }
}

/// Either side of the threshold between the two loops.
#[test]
fn threshold() {
    let mut u = Uniform::new();
    let mm = matrixmap(2, 2, &ROT);
    for np in [15, 16, 17] {
        let mut axes = [u.fill(np, -1000.0, 1000.0), u.fill(np, -1000.0, 1000.0)];
        axes[1][14] = BAD_VALUE;
        check_agree(&format!("{np} points"), &mm, &axes, true, 5);
    }
}
