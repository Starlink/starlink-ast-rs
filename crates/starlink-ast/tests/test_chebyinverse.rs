// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The ChebyMap iterative inverse through the public API.
//!
//! Ported from C's `testchebyinverse.c`: the bounded solver, a large
//! constant term, inverses known in closed form, a singular seed, the
//! attribute defaults and the caches. The checks of the protected hooks
//! `astGetJacobian` and `astLinearGuess` are in-module tests in
//! `src/mappings/chebymap.rs`; the C check of `astGetObjSize` has no
//! counterpart, the port measuring no object size.

use crate::common::{from_native_string, native_dump};
use starlink_ast::AnyObject;
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::error::ErrorCode;
use starlink_ast::mappings::{ChebyMap, Mapping, PolyMap, PolyTerm};

/// Terms from a C coefficient array: each coefficient is followed by its
/// output axis and its `nin` powers.
fn c_terms(nin: usize, cofs: &[f64]) -> Vec<PolyTerm> {
    cofs.chunks(nin + 2)
        .map(|c| PolyTerm {
            coeff: c[0],
            out_axis: c[1] as usize,
            powers: c[2..].iter().map(|&p| p as usize).collect(),
        })
        .collect()
}

/// A forward-only ChebyMap from C's coefficient array.
fn cheby(nin: usize, cofs: &[f64], lbnd: &[f64], ubnd: &[f64]) -> ChebyMap {
    ChebyMap::new(nin, nin, &c_terms(nin, cofs), None, lbnd, ubnd, None, None).unwrap()
}

/// C's `near`: a bad or non-finite value, or one further from `want` than
/// `1e-11 (1 + |want|)`, fails.
fn near(got: f64, want: f64, message: &str) {
    assert!(
        got != BAD_VALUE && got.is_finite() && (got - want).abs() <= 1.0e-11 * (1.0 + want.abs()),
        "{message}: got {got:.17}, expected {want:.17}"
    );
}

fn tran1(m: &dyn Mapping, x: &[f64], forward: bool) -> Vec<f64> {
    let out = m
        .transform(&PointSet::from_columns(&[x]).unwrap(), forward)
        .unwrap();
    (0..x.len()).map(|i| out.point(i)[0]).collect()
}

fn tran2(m: &dyn Mapping, x: &[f64], y: &[f64], forward: bool) -> (Vec<f64>, Vec<f64>) {
    let out = m
        .transform(&PointSet::from_columns(&[x, y]).unwrap(), forward)
        .unwrap();
    (0..x.len())
        .map(|i| (out.point(i)[0], out.point(i)[1]))
        .unzip()
}

/// The bounded solver, driven through a ChebyMap on [-1, 1]. The monomial
/// `-0.125 + x + 0.25 x^2` is `0 T0 + 1 T1 + 0.125 T2`, since
/// `x^2 = (T0 + T2) / 2`.
#[test]
fn bounded_solver() {
    let mut cm = cheby(1, &[1.0, 1.0, 1.0, 0.125, 1.0, 2.0], &[-1.0], &[1.0]);
    cm.set_niter_inverse(20);
    cm.set_tol_inverse(1e-12).unwrap();
    let target = [
        -0.875,
        -0.125,
        0.0,
        0.3,
        1.125,
        -1.0,
        2.0,
        BAD_VALUE,
        f64::NAN,
        f64::INFINITY,
    ];
    let got = tran1(&cm, &target, false);
    for i in 0..5 {
        near(
            got[i],
            2.0 * (target[i] + 0.125) / (1.0 + (1.0 + target[i] + 0.125).sqrt()),
            "Bounded quadratic inverse",
        );
    }
    for &g in &got[5..] {
        assert_eq!(g, BAD_VALUE, "Unsolved bounded input must return BAD");
    }
    cm.set_niter_inverse(1);
    let got = tran1(&cm, &target[3..4], false);
    assert_eq!(
        got[0], BAD_VALUE,
        "Exhaustion must not return the last iterate"
    );

    // The same polynomial as an unbounded PolyMap keeps its last-iterate
    // behavior.
    let mono = c_terms(1, &[-0.125, 1.0, 0.0, 1.0, 1.0, 1.0, 0.25, 1.0, 2.0]);
    let mut pm = PolyMap::new(1, 1, &mono, None).unwrap();
    pm.set_niter_inverse(1);
    let got = tran1(&pm, &target[3..4], false);
    assert!(
        got[0] != BAD_VALUE && got[0].is_finite(),
        "Legacy PolyMap exhaustion"
    );
}

/// A constant term far larger than the variation of the output across the
/// box must not make a usable slope look singular: `C + 0.5 T1(z)` on
/// [0, 10] is exactly invertible, and the inverse of `C + 0.25` is 7.5 for
/// any `C`. The target is resolved only to the spacing of the doubles near
/// `C`, which bounds the residual the iteration can reach, so the tolerance
/// is relaxed as `C` grows.
#[test]
fn large_offset() {
    for (c, tol) in [(1e10, 1e-5), (1e12, 1e-3)] {
        let mut cm = cheby(1, &[c, 1.0, 0.0, 0.5, 1.0, 1.0], &[0.0], &[10.0]);
        cm.set_tol_inverse(tol).unwrap();
        assert!(cm.has_inverse(), "Offset series offers an inverse");
        let got = tran1(&cm, &[c + 0.25], false);
        assert!(
            got[0] != BAD_VALUE && (got[0] - 7.5).abs() < 10.0 * tol,
            "Large constant term does not make the slope singular: {}",
            got[0]
        );
    }
}

/// The bounded solver against inverses known in closed form. The cubic
/// `z^3` is `(3 T1(z) + T3(z)) / 4` and is inverted by the cube root; the
/// shear `u = T1(z) + T2(w) / 10, v = T1(w)` is inverted by `w = v,
/// z = u - (2 w^2 - 1) / 10`. At a tolerance of 1e-12 the answers are exact
/// to rounding. At the default tolerance the solver stops once the step is
/// below `TolInverse` and then applies the converged correction, so the
/// cubic is still recovered to about the square of the tolerance times the
/// half-width.
///
/// The cubic has zero slope at the midpoint of its box, where Newton's
/// method converges only linearly, so the grid of targets keeps away from
/// it; the midpoint itself is reached by the exact-residual test.
#[test]
fn analytic_inverses() {
    let mut cm = cheby(1, &[0.75, 1.0, 1.0, 0.25, 1.0, 3.0], &[-2.0], &[2.0]);
    let mut want: Vec<f64> = (0..20).map(|i| 2.0 * (-0.95 + 0.1 * i as f64)).collect();
    let mut target: Vec<f64> = (0..20)
        .map(|i| {
            let z = -0.95 + 0.1 * i as f64;
            z * z * z
        })
        .collect();
    want.push(0.0);
    target.push(0.0);
    let got = tran1(&cm, &target, false);
    for i in 0..21 {
        assert!(
            got[i] != BAD_VALUE && (got[i] - want[i]).abs() < 1e-9,
            "Cubic inverse at the default tolerance: {} vs {}",
            got[i],
            want[i]
        );
    }
    cm.set_tol_inverse(1e-12).unwrap();
    let got = tran1(&cm, &target, false);
    for i in 0..21 {
        near(got[i], want[i], "Cubic inverse");
    }

    // The box is [0, 10] by [-3, 5], so z = 0.2 x - 1 and w = 0.25 y - 0.25.
    let shear = [1.0, 1.0, 1.0, 0.0, 0.1, 1.0, 0.0, 2.0, 1.0, 2.0, 0.0, 1.0];
    let mut cm = cheby(2, &shear, &[0.0, -3.0], &[10.0, 5.0]);
    cm.set_tol_inverse(1e-12).unwrap();
    let (mut u, mut v, mut wx, mut wy) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for i in 0..5 {
        for j in 0..5 {
            let (z, w) = (-1.0 + 0.5 * i as f64, -1.0 + 0.5 * j as f64);
            wx.push(5.0 * (z + 1.0));
            wy.push(4.0 * w + 1.0);
            u.push(z + 0.1 * (2.0 * w * w - 1.0));
            v.push(w);
        }
    }
    let (gx, gy) = tran2(&cm, &u, &v, false);
    for i in 0..u.len() {
        near(gx[i], wx[i], "Quadratic shear inverse, axis 1");
        near(gy[i], wy[i], "Quadratic shear inverse, axis 2");
    }
}

/// A forward series with no linear term has a singular Jacobian at the
/// domain midpoint, which is where the fallback seed lands. The solver must
/// step off that point rather than report every target as unsolved.
#[test]
fn singular_seed() {
    let mut cm = cheby(1, &[1.0, 1.0, 2.0], &[0.0], &[10.0]);
    cm.set_tol_inverse(1e-12).unwrap();
    assert!(cm.has_inverse(), "Pure T2 offers an inverse");
    let target = [0.0, 0.5, -0.5, 0.9, -0.99];
    let got = tran1(&cm, &target, false);
    let back = tran1(&cm, &got, true);
    for i in 0..5 {
        assert!(got[i] != BAD_VALUE, "Pure T2 target solved");
        near(back[i], target[i], "Pure T2 round trip");
    }

    // The singular-seed path against a closed-form root. T2 + T4/8 is
    // z^4 + z^2 - 7/8, a quadratic in z^2 whose positive root is known in
    // closed form, and the nudge moves upward, so that is the root the
    // solver must find. On [0, 10] rounding leaves the midpoint a slope of
    // order 1e-17 rather than an exact zero, which must take the same path.
    let quart = [1.0, 1.0, 2.0, 0.125, 1.0, 4.0];
    let y = [-0.75, -0.5, 0.0, 0.5, 1.0];
    for (boxlo, boxhi) in [(-1.0, 1.0), (0.0, 10.0)] {
        let center = 0.5 * (boxlo + boxhi);
        let half = 0.5 * (boxhi - boxlo);
        let mut cm = cheby(1, &quart, &[boxlo], &[boxhi]);
        cm.set_niter_inverse(40);
        cm.set_tol_inverse(1e-12).unwrap();
        let got = tran1(&cm, &y, false);
        for i in 0..5 {
            let s = 0.5 * (-1.0 + (1.0 + 4.0 * (y[i] + 0.875)).sqrt());
            near(
                got[i],
                center + half * s.sqrt(),
                "Known positive root of an even quartic",
            );
        }
    }

    // On a symmetric box the midpoint slope is exactly zero, so the seed is
    // singular and gets nudged. With no updates allowed, the nudged position
    // has not been checked against the target and must not be returned.
    let mut cm = cheby(1, &[1.0, 1.0, 2.0], &[-1.0], &[1.0]);
    cm.set_niter_inverse(0);
    let got = tran1(&cm, &target[1..2], false);
    assert_eq!(
        got[0], BAD_VALUE,
        "Singular seed with no updates is unsolved"
    );

    let coeffs2 = [1.0, 1.0, 2.0, 0.0, 1.0, 2.0, 0.0, 1.0];
    let mut cm = cheby(2, &coeffs2, &[0.0, 0.0], &[10.0, 10.0]);
    cm.set_tol_inverse(1e-12).unwrap();
    let tx = [0.0, 0.5, -0.5];
    let ty = [0.2, -0.4, 0.9];
    let (gx, gy) = tran2(&cm, &tx, &ty, false);
    let (bx, by) = tran2(&cm, &gx, &gy, true);
    for i in 0..3 {
        assert!(
            gx[i] != BAD_VALUE && gy[i] != BAD_VALUE,
            "T2,T1 target solved"
        );
        near(bx[i], tx[i], "T2,T1 round trip x");
        near(by[i], ty[i], "T2,T1 round trip y");
    }
}

/// A two-dimensional map with every attribute left at its default uses
/// ChebyMap's default of ten Newton iterations, not PolyMap's four, and a
/// 30 by 30 grid spanning the box round trips with no BAD points.
#[test]
fn default_attributes() {
    #[rustfmt::skip]
    let coeffs = [
        1.0, 1.0, 1.0, 0.0,   0.2, 1.0, 2.0, 0.0,
        1.0, 2.0, 0.0, 1.0,   0.1, 2.0, 2.0, 1.0,
    ];
    let cm = cheby(2, &coeffs, &[0.0, 0.0], &[10.0, 10.0]);
    assert_eq!(cm.niter_inverse(), 10, "ChebyMap NiterInverse default");
    let (mut u, mut v) = (Vec::new(), Vec::new());
    for i in 0..30 {
        for j in 0..30 {
            u.push(10.0 * i as f64 / 29.0);
            v.push(10.0 * j as f64 / 29.0);
        }
    }
    let (x, y) = tran2(&cm, &u, &v, true);
    let (bu, bv) = tran2(&cm, &x, &y, false);
    let mut nbad = 0;
    for i in 0..u.len() {
        if bu[i] == BAD_VALUE || bv[i] == BAD_VALUE {
            nbad += 1;
        } else {
            assert!(
                (bu[i] - u[i]).abs() <= 1e-5 && (bv[i] - v[i]).abs() <= 1e-5,
                "Default-attribute round trip accuracy"
            );
        }
    }
    assert_eq!(nbad, 0, "Default-attribute round trip leaves no BAD points");
}

/// The caches a ChebyMap builds for its inverse follow it through a copy, a
/// dump and a refit, and a ChebyMap loaded without a normalization, or with
/// one that describes no usable box, inverts as C does.
#[test]
fn caches() {
    let forward = c_terms(1, &[2.0, 1.0, 1.0]);
    let inverse = c_terms(1, &[1.0, 1.0, 1.0]);
    let cm = ChebyMap::new(
        1,
        1,
        &forward,
        Some(&inverse),
        &[-1.0],
        &[1.0],
        Some(&[-3.0]),
        Some(&[3.0]),
    )
    .unwrap();

    // Zero iterations: only a seed that is already exact is accepted.
    let mut copy = cm.clone();
    copy.set_iter_inverse(true).unwrap();
    copy.set_niter_inverse(0);
    near(
        tran1(&copy, &[0.6], false)[0],
        0.3,
        "Copy retains original forward transformation",
    );
    let dump = native_dump(&AnyObject::ChebyMap(copy)).unwrap();
    let AnyObject::ChebyMap(loaded) = from_native_string(&dump).unwrap() else {
        panic!("not a ChebyMap");
    };
    near(
        tran1(&loaded, &[0.6], false)[0],
        0.3,
        "Reload reconstructs inverse caches",
    );

    // Fitting the forward transformation to the explicit inverse changes 2x
    // to 3x. Zero iterations expose any stale affine initial guess.
    let mut fitted = cm
        .poly_tran(true, 1e-12, 1e-12, 2, Some(&[-3.0]), Some(&[3.0]))
        .unwrap()
        .expect("Forward fit succeeded");
    fitted.set_iter_inverse(true).unwrap();
    fitted.set_niter_inverse(0);
    near(
        tran1(&fitted, &[0.6], false)[0],
        0.2,
        "Forward fit invalidates the copied seed",
    );

    // Legacy ChebyMap dumps can define ordinary polynomials by omitting the
    // normalization coefficients. Their inverse uses the parent algorithm.
    let legacy = " Begin ChebyMap\n Nin = 1\n IsA Mapping\n MPF1 = 1\n NCF1 = 1\n CF1 = 2\n \
                  PF1 = 1\n IsA PolyMap\n End ChebyMap\n";
    let AnyObject::ChebyMap(loaded) =
        from_native_string(legacy).expect("Load ordinary-polynomial ChebyMap")
    else {
        panic!("not a ChebyMap");
    };
    near(
        tran1(&loaded, &[4.0], false)[0],
        2.0,
        "Ordinary-polynomial fallback outside Chebyshev interval",
    );
    assert_eq!(
        loaded.niter_inverse(),
        4,
        "Ordinary-polynomial ChebyMap keeps the PolyMap iteration default"
    );

    // A normalization whose evaluable interval is narrower than the spacing
    // of the representable values around it has no usable domain: the
    // bounds recovered from it cannot be moved to positions the forward
    // evaluator accepts. The forward series can then be evaluated nowhere,
    // so no target has an inverse, and the unbounded algorithm is not used
    // in its place.
    let unresolvable = " Begin ChebyMap\n Nin = 1\n IsA Mapping\n MPF1 = 1\n NCF1 = 1\n CF1 = 2\n \
                        PF1 = 1\n IsA PolyMap\n FSCL1 = 368727204320.32996\n \
                        FOFF1 = -15386044096693470\n End ChebyMap\n";
    let AnyObject::ChebyMap(loaded) =
        from_native_string(unresolvable).expect("Load ChebyMap with an unresolvable box")
    else {
        panic!("not a ChebyMap");
    };
    let (dlo, dhi) = loaded.domain(true);
    assert!(
        dlo[0] == BAD_VALUE && dhi[0] == BAD_VALUE,
        "Unresolvable box has no evaluable domain"
    );
    let got = loaded
        .transform(&PointSet::from_rows(vec![vec![0.0]]), false)
        .expect("Unresolvable box gives a bad inverse without error");
    assert_eq!(
        got.point(0)[0],
        BAD_VALUE,
        "Unresolvable box gives a bad inverse without error"
    );

    // A zero scale describes no bounding box, so there is no finite domain
    // to restrict iteration to.
    let zero_scale = " Begin ChebyMap\n Nin = 1\n IsA Mapping\n MPF1 = 1\n NCF1 = 1\n CF1 = 2\n \
                      PF1 = 1\n IsA PolyMap\n FSCL1 = 0\n FOFF1 = 0\n End ChebyMap\n";
    let AnyObject::ChebyMap(loaded) =
        from_native_string(zero_scale).expect("Load ChebyMap with a zero scale")
    else {
        panic!("not a ChebyMap");
    };
    let (dlo, dhi) = loaded.domain(true);
    assert!(
        dlo[0] == BAD_VALUE && dhi[0] == BAD_VALUE,
        "Zero scale has no evaluable domain"
    );

    // With no usable box on either axis of a two-axis ChebyMap, fitting an
    // inverse reports the first axis.
    let two_axes = " Begin ChebyMap\n Nin = 2\n IsA Mapping\n MPF1 = 1\n MPF2 = 1\n NCF1 = 1\n \
                    NCF2 = 1\n CF1 = 2\n CF2 = 3\n PF1 = 1\n PF4 = 1\n IsA PolyMap\n FSCL1 = 0\n \
                    FSCL2 = 0\n FOFF1 = 0\n FOFF2 = 0\n End ChebyMap\n";
    let AnyObject::ChebyMap(loaded) =
        from_native_string(two_axes).expect("Load two-axis ChebyMap with zero scales")
    else {
        panic!("not a ChebyMap");
    };
    let err = loaded
        .poly_tran(false, 1e-8, 1e-8, 2, None, None)
        .unwrap_err();
    assert_eq!(
        err.code(),
        ErrorCode::Nobox,
        "Two axes with no box report AST__NOBOX"
    );
    assert!(
        err.to_string().contains("axis 1"),
        "the first axis is reported: {err}"
    );
}
