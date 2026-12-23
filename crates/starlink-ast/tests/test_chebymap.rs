// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Tests for ChebyMap — Chebyshev polynomial transformation.
//!
//! Ported from C's testchebymap.c and the Step 6 design spec.

use crate::common::native_dump;
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::error::ErrorCode;
use starlink_ast::mappings::{ChebyMap, Mapping, PolyTerm, UnitMap};
use starlink_ast::{AnyObject, from_native_string};

// ---------------------------------------------------------------------------
// Construction and basic properties
// ---------------------------------------------------------------------------

#[test]
fn chebymap_dimensions() {
    // 1D ChebyMap: f(x) = 1.5 (constant via T_0)
    let terms = vec![PolyTerm {
        coeff: 1.5,
        powers: vec![0],
        out_axis: 1,
    }];
    let m = ChebyMap::new(1, 1, &terms, None, &[0.0], &[10.0], None, None).unwrap();
    assert_eq!(m.nin(), 1);
    assert_eq!(m.nout(), 1);
    assert!(!m.is_inverted());
}

#[test]
fn chebymap_nin_zero_rejected() {
    let result = ChebyMap::new(0, 1, &[], None, &[], &[], None, None);
    assert!(result.is_err());
}

#[test]
fn chebymap_nout_zero_rejected() {
    let result = ChebyMap::new(1, 0, &[], None, &[0.0], &[1.0], None, None);
    assert!(result.is_err());
}

#[test]
fn chebymap_bad_bounds_len_rejected() {
    let terms = vec![PolyTerm {
        coeff: 1.0,
        powers: vec![0],
        out_axis: 1,
    }];
    // lbnd_f has wrong length.
    let result = ChebyMap::new(1, 1, &terms, None, &[0.0, 1.0], &[10.0], None, None);
    assert!(result.is_err());
}

#[test]
fn chebymap_zero_width_bounds_rejected() {
    let terms = vec![PolyTerm {
        coeff: 1.0,
        powers: vec![0],
        out_axis: 1,
    }];
    // Only a box of zero width is an error (chebymap.c astInitChebyMap);
    // reversed bounds give a negative scale.
    let err = ChebyMap::new(1, 1, &terms, None, &[5.0], &[5.0], None, None).unwrap_err();
    assert_eq!(err.code(), starlink_ast::error::ErrorCode::Badbx);
    assert!(ChebyMap::new(1, 1, &terms, None, &[10.0], &[0.0], None, None).is_ok());
}

#[test]
fn chebymap_inverse_without_bounds_rejected() {
    // C's astInitChebyMap requires lbnd_i and ubnd_i whenever there are
    // inverse coefficients, reporting AST__NOBOX without them: there is no box
    // to scale the inverse's inputs into.
    let terms = vec![PolyTerm {
        coeff: 1.0,
        powers: vec![1],
        out_axis: 1,
    }];
    for (lbnd_i, ubnd_i) in [
        (None, None),
        (Some(&[0.0][..]), None),
        (None, Some(&[1.0][..])),
    ] {
        let err =
            ChebyMap::new(1, 1, &terms, Some(&terms), &[0.0], &[1.0], lbnd_i, ubnd_i).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Nobox);
    }
    // An empty inverse defines nothing, so it needs no box.
    assert!(ChebyMap::new(1, 1, &terms, Some(&[]), &[0.0], &[1.0], None, None).is_ok());
    assert!(
        ChebyMap::new(
            1,
            1,
            &terms,
            Some(&terms),
            &[0.0],
            &[1.0],
            Some(&[0.0]),
            Some(&[1.0])
        )
        .is_ok()
    );
}

// ---------------------------------------------------------------------------
// 1D constant: f(x) = 1.5 via T_0 for any x in [0, 10]
// ---------------------------------------------------------------------------

#[test]
fn chebymap_1d_constant() {
    let terms = vec![PolyTerm {
        coeff: 1.5,
        powers: vec![0],
        out_axis: 1,
    }];
    let m = ChebyMap::new(1, 1, &terms, None, &[0.0], &[10.0], None, None).unwrap();

    let pts = PointSet::from_rows(vec![vec![0.0], vec![5.0], vec![10.0]]);
    let out = m.transform(&pts, true).unwrap();
    for i in 0..3 {
        assert!(
            (out.point(i)[0] - 1.5).abs() < 1e-12,
            "point {}: expected 1.5, got {}",
            i,
            out.point(i)[0]
        );
    }
}

// ---------------------------------------------------------------------------
// 1D quadratic via Chebyshev:
// f(x_norm) = 2.5 * T_0(x_norm) - 2.0 * T_2(x_norm)
//           = 2.5 - 2 * (2*x_norm^2 - 1) = 4.5 - 4*x_norm^2
// Domain [0, 1]: x_norm = 2*x - 1, so x=0 -> x_norm=-1, x=1 -> x_norm=1
// ---------------------------------------------------------------------------

#[test]
fn chebymap_1d_quadratic() {
    let terms = vec![
        PolyTerm {
            coeff: 2.5,
            powers: vec![0],
            out_axis: 1,
        },
        PolyTerm {
            coeff: -2.0,
            powers: vec![2],
            out_axis: 1,
        },
    ];
    let m = ChebyMap::new(1, 1, &terms, None, &[0.0], &[1.0], None, None).unwrap();

    // At x=0: x_norm = -1, T_0(-1) = 1, T_2(-1) = 2*1-1 = 1
    // f = 2.5 - 2.0 = 0.5
    let pts0 = PointSet::from_rows(vec![vec![0.0]]);
    let out0 = m.transform(&pts0, true).unwrap();
    assert!(
        (out0.point(0)[0] - 0.5).abs() < 1e-12,
        "at x=0: expected 0.5, got {}",
        out0.point(0)[0]
    );

    // At x=0.5: x_norm = 0, T_0(0) = 1, T_2(0) = 2*0-1 = -1
    // f = 2.5 - 2.0*(-1) = 4.5
    let pts_mid = PointSet::from_rows(vec![vec![0.5]]);
    let out_mid = m.transform(&pts_mid, true).unwrap();
    assert!(
        (out_mid.point(0)[0] - 4.5).abs() < 1e-12,
        "at x=0.5: expected 4.5, got {}",
        out_mid.point(0)[0]
    );

    // At x=1: x_norm = 1, T_0(1) = 1, T_2(1) = 1
    // f = 2.5 - 2.0 = 0.5
    let pts1 = PointSet::from_rows(vec![vec![1.0]]);
    let out1 = m.transform(&pts1, true).unwrap();
    assert!(
        (out1.point(0)[0] - 0.5).abs() < 1e-12,
        "at x=1: expected 0.5, got {}",
        out1.point(0)[0]
    );

    // At x=0.25: x_norm = -0.5, T_2(-0.5) = 2*0.25-1 = -0.5
    // f = 2.5 - 2.0*(-0.5) = 3.5
    let pts_q = PointSet::from_rows(vec![vec![0.25]]);
    let out_q = m.transform(&pts_q, true).unwrap();
    assert!(
        (out_q.point(0)[0] - 3.5).abs() < 1e-12,
        "at x=0.25: expected 3.5, got {}",
        out_q.point(0)[0]
    );
}

// ---------------------------------------------------------------------------
// Out-of-bounds input produces BAD_VALUE
// ---------------------------------------------------------------------------

#[test]
fn chebymap_out_of_bounds() {
    let terms = vec![PolyTerm {
        coeff: 1.0,
        powers: vec![1],
        out_axis: 1,
    }];
    let m = ChebyMap::new(1, 1, &terms, None, &[0.0], &[10.0], None, None).unwrap();

    // Below lower bound.
    let pts = PointSet::from_rows(vec![vec![-0.1]]);
    let out = m.transform(&pts, true).unwrap();
    assert_eq!(
        out.point(0)[0],
        BAD_VALUE,
        "below lower bound should be BAD"
    );

    // Above upper bound.
    let pts2 = PointSet::from_rows(vec![vec![10.1]]);
    let out2 = m.transform(&pts2, true).unwrap();
    assert_eq!(
        out2.point(0)[0],
        BAD_VALUE,
        "above upper bound should be BAD"
    );

    // At boundary (should work).
    let pts3 = PointSet::from_rows(vec![vec![0.0], vec![10.0]]);
    let out3 = m.transform(&pts3, true).unwrap();
    assert_ne!(
        out3.point(0)[0],
        BAD_VALUE,
        "at lower bound should not be BAD"
    );
    assert_ne!(
        out3.point(1)[0],
        BAD_VALUE,
        "at upper bound should not be BAD"
    );
}

// ---------------------------------------------------------------------------
// BAD_VALUE input propagation
// ---------------------------------------------------------------------------

#[test]
fn chebymap_bad_value_propagation() {
    let terms = vec![
        PolyTerm {
            coeff: 1.0,
            powers: vec![1, 0],
            out_axis: 1,
        },
        PolyTerm {
            coeff: 1.0,
            powers: vec![0, 1],
            out_axis: 2,
        },
    ];
    let m = ChebyMap::new(
        2,
        2,
        &terms,
        None,
        &[-10.0, -10.0],
        &[10.0, 10.0],
        None,
        None,
    )
    .unwrap();

    // A BAD input spoils only the output whose terms use it (chebymap.c
    // PolyPowers): y2 = T1(x2) stays good.
    let pts = PointSet::from_rows(vec![vec![BAD_VALUE, 3.0]]);
    let out = m.transform(&pts, true).unwrap();
    assert_eq!(out.point(0)[0], BAD_VALUE);
    assert!((out.point(0)[1] - 0.3).abs() < 1e-15);

    // So does a NaN input.
    let pts2 = PointSet::from_rows(vec![vec![f64::NAN, 3.0]]);
    let out2 = m.transform(&pts2, true).unwrap();
    assert_eq!(out2.point(0)[0], BAD_VALUE);
    assert!((out2.point(0)[1] - 0.3).abs() < 1e-15);
}

// ---------------------------------------------------------------------------
// 2D ChebyMap with mixed Chebyshev powers
// f(x,y) = 3.0 * T_1(x_norm) * T_2(y_norm)
// ---------------------------------------------------------------------------

#[test]
fn chebymap_2d_mixed_powers() {
    let terms = vec![PolyTerm {
        coeff: 3.0,
        powers: vec![1, 2],
        out_axis: 1,
    }];
    let m = ChebyMap::new(2, 1, &terms, None, &[-1.0, -1.0], &[1.0, 1.0], None, None).unwrap();

    // With domain [-1,1]x[-1,1], normalization is identity: x_norm=x, y_norm=y
    // At (0.5, 0.5): T_1(0.5)=0.5, T_2(0.5)=2*0.25-1=-0.5
    // f = 3.0 * 0.5 * (-0.5) = -0.75
    let pts = PointSet::from_rows(vec![vec![0.5, 0.5]]);
    let out = m.transform(&pts, true).unwrap();
    assert!(
        (out.point(0)[0] - (-0.75)).abs() < 1e-12,
        "expected -0.75, got {}",
        out.point(0)[0]
    );

    // At (1.0, 0.0): T_1(1)=1, T_2(0)=2*0-1=-1
    // f = 3.0 * 1.0 * (-1.0) = -3.0
    let pts2 = PointSet::from_rows(vec![vec![1.0, 0.0]]);
    let out2 = m.transform(&pts2, true).unwrap();
    assert!(
        (out2.point(0)[0] - (-3.0)).abs() < 1e-12,
        "expected -3.0, got {}",
        out2.point(0)[0]
    );

    // At (0.0, 0.0): T_1(0)=0, so entire product is 0
    let pts3 = PointSet::from_rows(vec![vec![0.0, 0.0]]);
    let out3 = m.transform(&pts3, true).unwrap();
    assert!(
        out3.point(0)[0].abs() < 1e-12,
        "expected 0.0, got {}",
        out3.point(0)[0]
    );
}

// ---------------------------------------------------------------------------
// 2D ChebyMap with non-trivial domain
// ---------------------------------------------------------------------------

#[test]
fn chebymap_2d_nontrivial_domain() {
    // f(x,y) = T_1(x_norm), domain [0, 10] x [0, 20]
    // scale_x = 2/10 = 0.2, offset_x = -(10)/10 = -1
    // x_norm = 0.2*x - 1
    let terms = vec![PolyTerm {
        coeff: 1.0,
        powers: vec![1, 0],
        out_axis: 1,
    }];
    let m = ChebyMap::new(2, 1, &terms, None, &[0.0, 0.0], &[10.0, 20.0], None, None).unwrap();

    // At (5, 10): x_norm = 0.2*5 - 1 = 0.0, T_1(0) = 0
    let pts = PointSet::from_rows(vec![vec![5.0, 10.0]]);
    let out = m.transform(&pts, true).unwrap();
    assert!(
        out.point(0)[0].abs() < 1e-12,
        "expected 0.0, got {}",
        out.point(0)[0]
    );

    // At (10, 10): x_norm = 0.2*10 - 1 = 1.0, T_1(1) = 1
    let pts2 = PointSet::from_rows(vec![vec![10.0, 10.0]]);
    let out2 = m.transform(&pts2, true).unwrap();
    assert!(
        (out2.point(0)[0] - 1.0).abs() < 1e-12,
        "expected 1.0, got {}",
        out2.point(0)[0]
    );

    // At (0, 10): x_norm = -1.0, T_1(-1) = -1
    let pts3 = PointSet::from_rows(vec![vec![0.0, 10.0]]);
    let out3 = m.transform(&pts3, true).unwrap();
    assert!(
        (out3.point(0)[0] - (-1.0)).abs() < 1e-12,
        "expected -1.0, got {}",
        out3.point(0)[0]
    );
}

// ---------------------------------------------------------------------------
// Forward/inverse round-trip
// ---------------------------------------------------------------------------

#[test]
fn chebymap_forward_inverse_roundtrip() {
    // Forward: f(x) = T_1(x_norm) on domain [0, 10]
    // Inverse: g(y) = T_1(y_norm) on domain [-1, 1]
    // These are approximate inverses: forward maps [0,10] to [-1,1],
    // inverse maps [-1,1] back to [-1,1] (in normalized coords).

    // For a true inverse, we need: forward maps x -> y, inverse maps y -> x.
    // Forward: y = T_1(x_norm) = x_norm = (2x/10 - 1)  on [0,10] -> [-1,1]
    // Inverse: x = T_1(y_norm) on [-1,1], but we want to map y back to x.
    // If y = (x/5 - 1), then x = 5(y+1), i.e. x = 5*y + 5.
    // As Chebyshev: x = 5*T_0(y_norm) + 5*T_1(y_norm) on domain [-1,1]
    // (with identity normalization since domain is already [-1,1]).

    let fwd = vec![PolyTerm {
        coeff: 1.0,
        powers: vec![1],
        out_axis: 1,
    }];
    let inv = vec![
        PolyTerm {
            coeff: 5.0,
            powers: vec![0],
            out_axis: 1,
        },
        PolyTerm {
            coeff: 5.0,
            powers: vec![1],
            out_axis: 1,
        },
    ];
    let m = ChebyMap::new(
        1,
        1,
        &fwd,
        Some(&inv),
        &[0.0],
        &[10.0],
        Some(&[-1.0]),
        Some(&[1.0]),
    )
    .unwrap();

    // Forward: x=5 -> x_norm=0 -> T_1(0)=0 -> y=0
    let pts = PointSet::from_rows(vec![vec![5.0]]);
    let out = m.transform(&pts, true).unwrap();
    assert!(
        out.point(0)[0].abs() < 1e-12,
        "forward x=5: expected 0, got {}",
        out.point(0)[0]
    );

    // Inverse: y=0 -> y_norm=0 -> 5*T_0(0) + 5*T_1(0) = 5 + 0 = 5
    let inv_out = m.transform(&out, false).unwrap();
    assert!(
        (inv_out.point(0)[0] - 5.0).abs() < 1e-12,
        "inverse y=0: expected 5, got {}",
        inv_out.point(0)[0]
    );

    // Forward: x=0 -> x_norm=-1 -> T_1(-1)=-1 -> y=-1
    let pts2 = PointSet::from_rows(vec![vec![0.0]]);
    let out2 = m.transform(&pts2, true).unwrap();
    assert!(
        (out2.point(0)[0] - (-1.0)).abs() < 1e-12,
        "forward x=0: expected -1, got {}",
        out2.point(0)[0]
    );

    // Inverse: y=-1 -> 5*1 + 5*(-1) = 0
    let inv_out2 = m.transform(&out2, false).unwrap();
    assert!(
        inv_out2.point(0)[0].abs() < 1e-12,
        "inverse y=-1: expected 0, got {}",
        inv_out2.point(0)[0]
    );
}

// ---------------------------------------------------------------------------
// Invert flag
// ---------------------------------------------------------------------------

#[test]
fn chebymap_invert() {
    let fwd = vec![PolyTerm {
        coeff: 1.0,
        powers: vec![1],
        out_axis: 1,
    }];
    let inv = vec![
        PolyTerm {
            coeff: 5.0,
            powers: vec![0],
            out_axis: 1,
        },
        PolyTerm {
            coeff: 5.0,
            powers: vec![1],
            out_axis: 1,
        },
    ];
    let mut m = ChebyMap::new(
        1,
        1,
        &fwd,
        Some(&inv),
        &[0.0],
        &[10.0],
        Some(&[-1.0]),
        Some(&[1.0]),
    )
    .unwrap();

    // Before inversion: forward maps [0,10] -> [-1,1]
    let pts = PointSet::from_rows(vec![vec![5.0]]);
    let out = m.transform(&pts, true).unwrap();
    assert!(
        out.point(0)[0].abs() < 1e-12,
        "before invert: expected 0, got {}",
        out.point(0)[0]
    );

    // Invert: now "forward" uses the inverse transform.
    m.invert();
    assert!(m.is_inverted());

    // After inversion: forward call uses inverse polynomial
    // Input y=0 -> 5*T_0(0) + 5*T_1(0) = 5
    let pts2 = PointSet::from_rows(vec![vec![0.0]]);
    let out2 = m.transform(&pts2, true).unwrap();
    assert!(
        (out2.point(0)[0] - 5.0).abs() < 1e-12,
        "after invert: expected 5, got {}",
        out2.point(0)[0]
    );
}

// ---------------------------------------------------------------------------
// No inverse coefficients: a square ChebyMap iterates on its forward
// transformation (C Error 4); a rectangular one has no inverse at all.
// ---------------------------------------------------------------------------

#[test]
fn a_forward_only_square_chebymap_has_an_iterative_inverse() {
    let fwd = vec![PolyTerm {
        coeff: 1.0,
        powers: vec![1],
        out_axis: 1,
    }];
    let m = ChebyMap::new(1, 1, &fwd, None, &[0.0], &[10.0], None, None).unwrap();

    assert!(m.iter_inverse(), "Error 4");
    assert!(!m.test_iter_inverse());
    assert!(m.has_inverse());
    // T1(x') over [0, 10] is 0.2x - 1, so y = 0 comes from x = 5.
    let pts = PointSet::from_rows(vec![vec![0.0]]);
    let back = m.transform(&pts, false).unwrap();
    assert!(
        (back.point(0)[0] - 5.0).abs() < 1e-12,
        "{}",
        back.point(0)[0]
    );
}

#[test]
fn a_rectangular_chebymap_has_no_inverse() {
    let fwd = vec![PolyTerm {
        coeff: 1.0,
        powers: vec![1, 0],
        out_axis: 1,
    }];
    let m = ChebyMap::new(2, 1, &fwd, None, &[0.0, 0.0], &[10.0, 10.0], None, None).unwrap();

    // C's base Transform raises AST__TRNND for an undefined direction.
    assert!(!m.has_inverse());
    let pts = PointSet::from_rows(vec![vec![5.0]]);
    let err = m.transform(&pts, false).unwrap_err();
    assert_eq!(err.code(), ErrorCode::Trnnd);
}

// ---------------------------------------------------------------------------
// Domain accessor
// ---------------------------------------------------------------------------

#[test]
fn chebymap_domain_accessor() {
    let fwd = vec![PolyTerm {
        coeff: 1.0,
        powers: vec![1],
        out_axis: 1,
    }];
    let inv = vec![PolyTerm {
        coeff: 1.0,
        powers: vec![1],
        out_axis: 1,
    }];
    let m = ChebyMap::new(
        1,
        1,
        &fwd,
        Some(&inv),
        &[0.0],
        &[10.0],
        Some(&[-1.0]),
        Some(&[1.0]),
    )
    .unwrap();

    assert_eq!(m.forward_lbnd(), Some(&[0.0][..]));
    assert_eq!(m.forward_ubnd(), Some(&[10.0][..]));
    assert_eq!(m.inverse_lbnd(), Some(&[-1.0][..]));
    assert_eq!(m.inverse_ubnd(), Some(&[1.0][..]));

    // domain() accounts for inversion.
    let (lb, ub) = m.domain(true);
    assert_eq!(lb, [0.0]);
    assert_eq!(ub, [10.0]);

    let (lb_i, ub_i) = m.domain(false);
    assert_eq!(lb_i, [-1.0]);
    assert_eq!(ub_i, [1.0]);
}

/// A forward-only 2-D ChebyMap has no inverse box, so the inverse domain is
/// found by MapBox from the forward box. Inverting it swaps the two domains
/// (testchebymap.c errors 800-803). The values are from C's astChebyDomain.
#[test]
fn chebymap_domain_inverted_forward_only() {
    let terms = [
        PolyTerm {
            coeff: 1.0,
            powers: vec![1, 0],
            out_axis: 1,
        },
        PolyTerm {
            coeff: 1.0,
            powers: vec![0, 1],
            out_axis: 2,
        },
        PolyTerm {
            coeff: 0.25,
            powers: vec![1, 1],
            out_axis: 2,
        },
    ];
    let mut m = ChebyMap::new(2, 2, &terms, None, &[0.0, -1.0], &[1.0, 2.0], None, None).unwrap();
    let forward_box = (vec![0.0, -1.0000000000000002], vec![1.0, 2.0]);
    let inverse_box = (vec![-1.0, -1.25], vec![1.0, 1.25]);
    assert_eq!(m.domain(true), forward_box);
    assert_eq!(m.domain(false), inverse_box);
    m.invert();
    assert_eq!(m.domain(true), inverse_box);
    assert_eq!(m.domain(false), forward_box);
}

// ---------------------------------------------------------------------------
// Chebyshev T_n evaluation (indirect via transform)
// ---------------------------------------------------------------------------

#[test]
fn chebymap_higher_order_chebyshev() {
    // T_3(x) = 4x^3 - 3x
    // f(x) = T_3(x_norm) on domain [-1, 1] (identity normalization)
    let terms = vec![PolyTerm {
        coeff: 1.0,
        powers: vec![3],
        out_axis: 1,
    }];
    let m = ChebyMap::new(1, 1, &terms, None, &[-1.0], &[1.0], None, None).unwrap();

    // T_3(0.5) = 4*0.125 - 1.5 = 0.5 - 1.5 = -1.0
    let pts = PointSet::from_rows(vec![vec![0.5]]);
    let out = m.transform(&pts, true).unwrap();
    assert!(
        (out.point(0)[0] - (-1.0)).abs() < 1e-12,
        "T_3(0.5): expected -1.0, got {}",
        out.point(0)[0]
    );

    // T_3(1.0) = 4 - 3 = 1.0
    let pts2 = PointSet::from_rows(vec![vec![1.0]]);
    let out2 = m.transform(&pts2, true).unwrap();
    assert!(
        (out2.point(0)[0] - 1.0).abs() < 1e-12,
        "T_3(1.0): expected 1.0, got {}",
        out2.point(0)[0]
    );

    // T_3(0) = 0
    let pts3 = PointSet::from_rows(vec![vec![0.0]]);
    let out3 = m.transform(&pts3, true).unwrap();
    assert!(
        out3.point(0)[0].abs() < 1e-12,
        "T_3(0): expected 0.0, got {}",
        out3.point(0)[0]
    );
}

// ---------------------------------------------------------------------------
// Serialization round-trip
// ---------------------------------------------------------------------------

#[test]
fn chebymap_serialisation_roundtrip() {
    let fwd = vec![
        PolyTerm {
            coeff: 2.5,
            powers: vec![0],
            out_axis: 1,
        },
        PolyTerm {
            coeff: -2.0,
            powers: vec![2],
            out_axis: 1,
        },
    ];
    let inv = vec![
        PolyTerm {
            coeff: 5.0,
            powers: vec![0],
            out_axis: 1,
        },
        PolyTerm {
            coeff: 5.0,
            powers: vec![1],
            out_axis: 1,
        },
    ];
    let m = ChebyMap::new(
        1,
        1,
        &fwd,
        Some(&inv),
        &[0.0],
        &[1.0],
        Some(&[-1.0]),
        Some(&[1.0]),
    )
    .unwrap();

    let native = native_dump(&AnyObject::ChebyMap(m.clone())).unwrap();
    let obj = from_native_string(&native).unwrap();
    let m2 = match obj {
        AnyObject::ChebyMap(c) => c,
        other => panic!("expected ChebyMap, got {:?}", other),
    };

    // Verify forward transform produces the same results.
    let test_points = vec![vec![0.0], vec![0.25], vec![0.5], vec![0.75], vec![1.0]];
    let pts = PointSet::from_rows(test_points);
    let out1 = m.transform(&pts, true).unwrap();
    let out2 = m2.transform(&pts, true).unwrap();
    for i in 0..5 {
        assert!(
            (out1.point(i)[0] - out2.point(i)[0]).abs() < 1e-12,
            "fwd point {}: {} vs {}",
            i,
            out1.point(i)[0],
            out2.point(i)[0]
        );
    }

    // Verify inverse transform.
    let inv_pts = PointSet::from_rows(vec![vec![0.0], vec![0.5], vec![-0.5]]);
    let inv_out1 = m.transform(&inv_pts, false).unwrap();
    let inv_out2 = m2.transform(&inv_pts, false).unwrap();
    for i in 0..3 {
        assert!(
            (inv_out1.point(i)[0] - inv_out2.point(i)[0]).abs() < 1e-12,
            "inv point {}: {} vs {}",
            i,
            inv_out1.point(i)[0],
            inv_out2.point(i)[0]
        );
    }
}

#[test]
fn chebymap_serialisation_forward_only() {
    let fwd = vec![
        PolyTerm {
            coeff: 1.0,
            powers: vec![0],
            out_axis: 1,
        },
        PolyTerm {
            coeff: 3.0,
            powers: vec![1],
            out_axis: 1,
        },
    ];
    let m = ChebyMap::new(1, 1, &fwd, None, &[-5.0], &[5.0], None, None).unwrap();

    let native = native_dump(&AnyObject::ChebyMap(m.clone())).unwrap();
    let obj = from_native_string(&native).unwrap();
    let m2 = match obj {
        AnyObject::ChebyMap(c) => c,
        _ => panic!("expected ChebyMap"),
    };

    let pts = PointSet::from_rows(vec![vec![-5.0], vec![0.0], vec![5.0]]);
    let out1 = m.transform(&pts, true).unwrap();
    let out2 = m2.transform(&pts, true).unwrap();
    for i in 0..3 {
        assert!(
            (out1.point(i)[0] - out2.point(i)[0]).abs() < 1e-12,
            "point {}: {} vs {}",
            i,
            out1.point(i)[0],
            out2.point(i)[0]
        );
    }

    // Verify bounds survived the round-trip.
    assert_eq!(m2.forward_lbnd(), Some(&[-5.0][..]));
    assert_eq!(m2.forward_ubnd(), Some(&[5.0][..]));
}

// ---------------------------------------------------------------------------
// 2D serialization round-trip
// ---------------------------------------------------------------------------

#[test]
fn chebymap_2d_serialisation_roundtrip() {
    let fwd = vec![
        PolyTerm {
            coeff: 1.0,
            powers: vec![1, 0],
            out_axis: 1,
        },
        PolyTerm {
            coeff: 2.0,
            powers: vec![0, 1],
            out_axis: 2,
        },
        PolyTerm {
            coeff: 0.5,
            powers: vec![1, 1],
            out_axis: 2,
        },
    ];
    let m = ChebyMap::new(2, 2, &fwd, None, &[0.0, 0.0], &[10.0, 20.0], None, None).unwrap();

    let native = native_dump(&AnyObject::ChebyMap(m.clone())).unwrap();
    let obj = from_native_string(&native).unwrap();
    let m2 = match obj {
        AnyObject::ChebyMap(c) => c,
        other => panic!("expected ChebyMap, got {:?}", other),
    };

    let pts = PointSet::from_rows(vec![vec![5.0, 10.0], vec![2.5, 15.0]]);
    let out1 = m.transform(&pts, true).unwrap();
    let out2 = m2.transform(&pts, true).unwrap();
    for i in 0..2 {
        for j in 0..2 {
            assert!(
                (out1.point(i)[j] - out2.point(i)[j]).abs() < 1e-12,
                "point {} axis {}: {} vs {}",
                i,
                j,
                out1.point(i)[j],
                out2.point(i)[j]
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Serialization preserves the ChebyMap class name (not PolyMap)
// ---------------------------------------------------------------------------

#[test]
fn chebymap_serialisation_preserves_class() {
    let terms = vec![PolyTerm {
        coeff: 1.0,
        powers: vec![1],
        out_axis: 1,
    }];
    let m = ChebyMap::new(1, 1, &terms, None, &[0.0], &[10.0], None, None).unwrap();

    let native = native_dump(&AnyObject::ChebyMap(m)).unwrap();
    assert!(
        native.contains("ChebyMap"),
        "native string should contain ChebyMap class name"
    );
}

// ---------------------------------------------------------------------------
// Rate (numeric differentiation)
// ---------------------------------------------------------------------------

#[test]
fn chebymap_rate() {
    // f(x) = T_1(x_norm) on [-1, 1] => f(x) = x
    // df/dx = 1 everywhere in domain.
    let terms = vec![PolyTerm {
        coeff: 1.0,
        powers: vec![1],
        out_axis: 1,
    }];
    let m = ChebyMap::new(1, 1, &terms, None, &[-1.0], &[1.0], None, None).unwrap();

    // At x=0 the derivative of f(x)=x is 1.0. Upstream e782c220 seeds the
    // search interval with a small step (not 1.0) so the sample points
    // stay inside the ChebyMap domain [-1,1]; astRate now returns the true
    // gradient at x0=0 instead of BAD.
    let rate = m.rate(&[0.0], 1, 1).unwrap();
    assert!(
        (rate - 1.0).abs() < 1e-6,
        "expected rate ~1.0 at x=0, got {rate}"
    );

    // Inside the domain, away from zero, the numeric rate is accurate.
    let rate_mid = m.rate(&[0.5], 1, 1).unwrap();
    assert!(
        (rate_mid - 1.0).abs() < 1e-6,
        "expected rate ~1.0 at x=0.5, got {rate_mid}"
    );
}

// ---------------------------------------------------------------------------
// try_merge: inverse self-cancellation
// ---------------------------------------------------------------------------

#[test]
fn chebymap_cancels_with_inverse() {
    // A ChebyMap followed by its inverse should simplify to UnitMap.
    let fwd = vec![
        PolyTerm {
            coeff: 2.5,
            powers: vec![0],
            out_axis: 1,
        },
        PolyTerm {
            coeff: -2.0,
            powers: vec![2],
            out_axis: 1,
        },
    ];
    let inv = vec![
        PolyTerm {
            coeff: 5.0,
            powers: vec![0],
            out_axis: 1,
        },
        PolyTerm {
            coeff: 5.0,
            powers: vec![1],
            out_axis: 1,
        },
    ];
    let m = ChebyMap::new(
        1,
        1,
        &fwd,
        Some(&inv),
        &[0.0],
        &[1.0],
        Some(&[-1.0]),
        Some(&[1.0]),
    )
    .unwrap();

    // Same ChebyMap, self used forward, other used inverse -> cancels.
    let result = m.try_merge(&m, true, false, true);
    assert!(result.is_some(), "should cancel with its own inverse");
    let merged = result.unwrap();
    assert_eq!(merged.nin(), 1);
    assert_eq!(merged.nout(), 1);
    // Verify it behaves as identity.
    assert!(
        merged.as_any().downcast_ref::<UnitMap>().is_some(),
        "merged result should be a UnitMap"
    );
}

#[test]
fn chebymap_same_direction_does_not_cancel() {
    let fwd = vec![PolyTerm {
        coeff: 1.0,
        powers: vec![1],
        out_axis: 1,
    }];
    let m = ChebyMap::new(1, 1, &fwd, None, &[0.0], &[10.0], None, None).unwrap();

    // Same direction (both forward) should NOT cancel.
    let result = m.try_merge(&m, true, false, false);
    assert!(result.is_none(), "same direction should not cancel");
}

#[test]
fn chebymap_different_maps_do_not_cancel() {
    let fwd1 = vec![PolyTerm {
        coeff: 1.0,
        powers: vec![1],
        out_axis: 1,
    }];
    let m1 = ChebyMap::new(1, 1, &fwd1, None, &[0.0], &[10.0], None, None).unwrap();

    let fwd2 = vec![PolyTerm {
        coeff: 2.0,
        powers: vec![1],
        out_axis: 1,
    }];
    let m2 = ChebyMap::new(1, 1, &fwd2, None, &[0.0], &[10.0], None, None).unwrap();

    // Different ChebyMaps in opposite directions should NOT cancel.
    let result = m1.try_merge(&m2, true, false, true);
    assert!(result.is_none(), "different maps should not cancel");
}

#[test]
fn chebymap_different_bounds_do_not_cancel() {
    let fwd = vec![PolyTerm {
        coeff: 1.0,
        powers: vec![1],
        out_axis: 1,
    }];
    let m1 = ChebyMap::new(1, 1, &fwd, None, &[0.0], &[10.0], None, None).unwrap();
    let m2 = ChebyMap::new(1, 1, &fwd, None, &[0.0], &[20.0], None, None).unwrap();

    // Same coefficients but different domain bounds should NOT cancel.
    let result = m1.try_merge(&m2, true, false, true);
    assert!(result.is_none(), "different bounds should not cancel");
}

#[test]
fn chebymap_parallel_does_not_merge() {
    let fwd = vec![PolyTerm {
        coeff: 1.0,
        powers: vec![1],
        out_axis: 1,
    }];
    let m = ChebyMap::new(1, 1, &fwd, None, &[0.0], &[10.0], None, None).unwrap();

    // Parallel composition is not handled.
    let result = m.try_merge(&m, false, false, true);
    assert!(result.is_none(), "parallel should not merge");
}

#[test]
fn chebymap_2d_cancels_with_inverse() {
    let fwd = vec![
        PolyTerm {
            coeff: 1.0,
            powers: vec![1, 0],
            out_axis: 1,
        },
        PolyTerm {
            coeff: 2.0,
            powers: vec![0, 1],
            out_axis: 2,
        },
    ];
    let inv = vec![
        PolyTerm {
            coeff: 1.0,
            powers: vec![1, 0],
            out_axis: 1,
        },
        PolyTerm {
            coeff: 0.5,
            powers: vec![0, 1],
            out_axis: 2,
        },
    ];
    let m = ChebyMap::new(
        2,
        2,
        &fwd,
        Some(&inv),
        &[-1.0, -1.0],
        &[1.0, 1.0],
        Some(&[-1.0, -2.0]),
        Some(&[1.0, 2.0]),
    )
    .unwrap();

    // Forward then inverse -> UnitMap(2).
    let result = m.try_merge(&m, true, false, true);
    assert!(result.is_some(), "2D ChebyMap should cancel with inverse");
    let merged = result.unwrap();
    assert_eq!(merged.nin(), 2);
    assert_eq!(merged.nout(), 2);
    assert!(merged.as_any().downcast_ref::<UnitMap>().is_some());

    // Inverse then forward -> UnitMap(2).
    let result2 = m.try_merge(&m, true, true, false);
    assert!(
        result2.is_some(),
        "2D ChebyMap inverse then forward should cancel"
    );
    let merged2 = result2.unwrap();
    assert_eq!(merged2.nin(), 2);
    assert_eq!(merged2.nout(), 2);
}

#[test]
fn chebymap_does_not_cancel_when_the_inverse_shapes_differ() {
    use starlink_ast::mappings::{CmpMap, Composition};

    // Identical forward transformations and bounding boxes, inverse
    // transformations with different coefficient counts and maximum powers.
    // C compares the pair with astEqual, which reaches the comparison ChebyMap
    // inherits from PolyMap, and that half compares the inverse coefficient
    // counts and maximum powers (polymap.c:758-776), so the pair does not
    // cancel. Confirmed against the oracle.
    let fwd = vec![PolyTerm {
        coeff: 2.0,
        powers: vec![2],
        out_axis: 1,
    }];
    let inv_a = vec![PolyTerm {
        coeff: 0.5,
        powers: vec![1],
        out_axis: 1,
    }];
    let inv_b = vec![
        PolyTerm {
            coeff: 0.5,
            powers: vec![1],
            out_axis: 1,
        },
        PolyTerm {
            coeff: 0.3,
            powers: vec![2],
            out_axis: 1,
        },
    ];
    let a = ChebyMap::new(
        1,
        1,
        &fwd,
        Some(&inv_a),
        &[0.0],
        &[10.0],
        Some(&[-5.0]),
        Some(&[5.0]),
    )
    .unwrap();
    let mut b = ChebyMap::new(
        1,
        1,
        &fwd,
        Some(&inv_b),
        &[0.0],
        &[10.0],
        Some(&[-5.0]),
        Some(&[5.0]),
    )
    .unwrap();
    b.invert();

    let cm = CmpMap::new(Box::new(a), Box::new(b), Composition::Series).unwrap();
    let s = <dyn Mapping>::simplify(&cm).unwrap();
    assert!(
        !s.as_any().is::<UnitMap>(),
        "the inverse transformations have different shapes, so the pair stands"
    );
}

#[test]
fn chebymap_does_not_cancel_when_only_inverse_coefficient_values_differ() {
    use starlink_ast::mappings::{CmpMap, Composition};

    // Identical forward transformations and bounding boxes; inverse
    // transformations with the same coefficient counts and maximum powers but
    // different coefficient values. ChebyMap's comparison calls the PolyMap one
    // before it compares the two bounding boxes (chebymap.c:462-507), and that
    // compares the inverse transformation's own coefficients
    // (polymap.c:772-822), so the pair stands.
    let fwd = vec![PolyTerm {
        coeff: 2.0,
        powers: vec![2],
        out_axis: 1,
    }];
    let inv_a = vec![PolyTerm {
        coeff: 0.5,
        powers: vec![1],
        out_axis: 1,
    }];
    let inv_b = vec![PolyTerm {
        coeff: 0.7,
        powers: vec![1],
        out_axis: 1,
    }];
    let a = ChebyMap::new(
        1,
        1,
        &fwd,
        Some(&inv_a),
        &[0.0],
        &[10.0],
        Some(&[-5.0]),
        Some(&[5.0]),
    )
    .unwrap();
    let mut b = ChebyMap::new(
        1,
        1,
        &fwd,
        Some(&inv_b),
        &[0.0],
        &[10.0],
        Some(&[-5.0]),
        Some(&[5.0]),
    )
    .unwrap();
    b.invert();

    let cm = CmpMap::new(Box::new(a), Box::new(b), Composition::Series).unwrap();
    let s = <dyn Mapping>::simplify(&cm).unwrap();
    assert!(
        !s.as_any().is::<UnitMap>(),
        "the inverse coefficient values differ, so the opposed pair stands"
    );
}

/// A ChebyMap whose every term is linear in its Chebyshev basis reduces to a
/// `MatrixMap` and a `ShiftMap` under `simplify`. The coefficients apply to the
/// normalized input `z = scale*x + offset`, so the reduction has to fold that
/// normalization in: over `[0,10]` the map `2*T1(z)` is `0.4x - 2`, not `2x`.
/// The replacement must therefore agree with the ChebyMap in the forward
/// direction, and its inverse must recover the input.
///
/// Ancestor: `reference/starlink-ast/ast_tester/testchebymap.c`, the linear
/// reduction block following `stopit( 601 )`.
#[test]
fn a_linear_chebymap_reduces_with_its_normalisation_folded_in() {
    let terms = vec![PolyTerm {
        coeff: 2.0,
        powers: vec![1],
        out_axis: 1,
    }];
    let m = ChebyMap::new(1, 1, &terms, None, &[0.0], &[10.0], None, None).unwrap();
    let s = <dyn Mapping>::simplify(&m).unwrap();
    assert!(
        !s.as_any().is::<ChebyMap>(),
        "a linear ChebyMap must be replaced"
    );

    let x = vec![vec![0.0], vec![1.0], vec![10.0]];
    let pts = PointSet::from_rows(x.clone());
    let reference = m.transform(&pts, true).unwrap();
    let simplified = s.transform(&pts, true).unwrap();
    for i in 0..3 {
        assert!(
            (simplified.point(i)[0] - reference.point(i)[0]).abs() < 1.0e-10,
            "point {i}: the replacement gives {} where the ChebyMap gives {}",
            simplified.point(i)[0],
            reference.point(i)[0]
        );
    }

    // 2*T1(z) over [0,10] is 0.4x - 2.
    assert!((reference.point(0)[0] + 2.0).abs() < 1.0e-12);
    assert!((reference.point(2)[0] - 2.0).abs() < 1.0e-12);

    let back = s.transform(&reference, false).unwrap();
    for (i, input) in x.iter().enumerate() {
        assert!(
            (back.point(i)[0] - input[0]).abs() < 1.0e-10,
            "point {i}: the inverse gives {} where the input was {}",
            back.point(i)[0],
            input[0]
        );
    }
}

/// The same reduction with two inputs whose bounds differ and whose outputs each
/// combine a linear term and a constant term: `fx = 3*T1(x') + 0.5` and
/// `fy = -T1(y') + 2`. Each linear term's normalization offset adds to its
/// output's constant term, so both the matrix and the offset vector have to
/// accumulate rather than be assigned.
///
/// Ancestor: `reference/starlink-ast/ast_tester/testchebymap.c`, the same block.
#[test]
fn a_linear_chebymap_accumulates_each_outputs_constant_contributions() {
    let terms = vec![
        PolyTerm {
            coeff: 3.0,
            powers: vec![1, 0],
            out_axis: 1,
        },
        PolyTerm {
            coeff: 0.5,
            powers: vec![0, 0],
            out_axis: 1,
        },
        PolyTerm {
            coeff: -1.0,
            powers: vec![0, 1],
            out_axis: 2,
        },
        PolyTerm {
            coeff: 2.0,
            powers: vec![0, 0],
            out_axis: 2,
        },
    ];
    let m = ChebyMap::new(2, 2, &terms, None, &[0.0, -5.0], &[10.0, 5.0], None, None).unwrap();
    let s = <dyn Mapping>::simplify(&m).unwrap();
    assert!(
        !s.as_any().is::<ChebyMap>(),
        "a linear ChebyMap must be replaced"
    );

    let x = vec![
        vec![0.0, -5.0],
        vec![10.0, 5.0],
        vec![3.0, 1.0],
        vec![7.5, -2.0],
    ];
    let pts = PointSet::from_rows(x.clone());
    let reference = m.transform(&pts, true).unwrap();
    let simplified = s.transform(&pts, true).unwrap();
    for (i, _) in x.iter().enumerate() {
        for (axis, (got, want)) in simplified
            .point(i)
            .iter()
            .zip(reference.point(i))
            .enumerate()
        {
            assert!(
                (got - want).abs() < 1.0e-10,
                "point {i} axis {}: the replacement gives {got} where the ChebyMap gives {want}",
                axis + 1,
            );
        }
    }

    let back = s.transform(&reference, false).unwrap();
    for (i, input) in x.iter().enumerate() {
        for (axis, (got, want)) in back.point(i).iter().zip(input).enumerate() {
            assert!(
                (got - want).abs() < 1.0e-9,
                "point {i} axis {}: the inverse gives {got} where the input was {want}",
                axis + 1,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// testchebymap.c, in its order: evaluation of C's coefficient sets, PolyTran
// fits of the inverse with their coefficients and bounding boxes, and the
// domains of the fitted maps. Assertion messages carry C's error numbers.
// ---------------------------------------------------------------------------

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

/// C's `astPolyCoeffs` array for a list of terms.
fn c_cofs(terms: &[PolyTerm]) -> Vec<f64> {
    terms
        .iter()
        .flat_map(|t| {
            [t.coeff, t.out_axis as f64]
                .into_iter()
                .chain(t.powers.iter().map(|&p| p as f64))
        })
        .collect()
}

/// A forward-only ChebyMap whose inverse has the same bounding box, as
/// `testchebymap.c` builds them.
fn c_chebymap(nin: usize, cofs: &[f64], lbnd: &[f64], ubnd: &[f64]) -> ChebyMap {
    ChebyMap::new(
        nin,
        nin,
        &c_terms(nin, cofs),
        None,
        lbnd,
        ubnd,
        Some(lbnd),
        Some(ubnd),
    )
    .unwrap()
}

const C_COEFFS_1: [f64; 12] = [1.5, 1.0, 0.0, -1.0, 1.0, 2.0, 2.0, 1.0, 3.0, 1.3, 1.0, 4.0];
const C_COEFFS_2: [f64; 6] = [1.0, 1.0, 0.0, -2.0, 1.0, 1.0];
const C_COEFFS_3: [f64; 20] = [
    1.0, 1.0, 0.0, 0.0, -2.0, 1.0, 1.0, 2.0, 1.0, 1.0, 0.0, 1.0, 1.5, 2.0, 0.0, 0.0, -2.5, 2.0,
    1.0, 2.0,
];
const C_COEFFS_4: [f64; 16] = [
    1.0, 1.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0, 2.0, 1.0, 0.0, -1.0, 2.0, 0.0, 1.0,
];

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

#[test]
fn c_1d_evaluation() {
    let xin = [-1.0, -0.5, 0.0, 0.5, 1.0];
    let (l, u) = ([-1.0], [1.0]);
    let eval = |n: usize| tran1(&c_chebymap(1, &C_COEFFS_1[..3 * n], &l, &u), &xin, true);

    assert!(eval(1).iter().all(|&v| v == 1.5), "Error 0");
    for (x, v) in xin.iter().zip(eval(2)) {
        assert_eq!(v, 2.5 - 2.0 * x * x, "Error 1");
    }
    for (x, v) in xin.iter().zip(eval(3)) {
        assert_eq!(v, 2.5 - 6.0 * x - 2.0 * x * x + 8.0 * x * x * x, "Error 2");
    }
    for (&x, v) in xin.iter().zip(eval(4)) {
        let mut w = [1.0, x, 0.0, 0.0, 0.0];
        for j in 2..5 {
            w[j] = 2.0 * x * w[j - 1] - w[j - 2];
        }
        assert_eq!(
            v,
            1.5 * w[0] - 1.0 * w[2] + 2.0 * w[3] + 1.3 * w[4],
            "Error 3"
        );
    }
}

/// Fitting the inverse of 1 - 2x over [-1, 1]: the inverse box is the
/// range of the forward values, [-1, 3], over which the inverse is -T1.
#[test]
fn c_1d_poly_tran() {
    let (l, u) = ([-1.0], [1.0]);
    let cm = c_chebymap(1, &C_COEFFS_2, &l, &u);
    let cm2 = cm
        .poly_tran(false, 0.01, 0.01, 5, Some(&l), Some(&u))
        .unwrap()
        .expect("Error 5");
    let xin = [-1.0, -0.5, 0.0, 0.5, 1.0];
    let xout = tran1(&cm2, &xin, true);
    let xrec = tran1(&cm2, &xout, false);
    for (r, x) in xrec.iter().zip(&xin) {
        assert!((r - x).abs() <= 1.0e-3 * x.abs(), "Error 6: {r} vs {x}");
    }

    let (dl, du) = cm2.domain(false);
    assert_eq!(dl[0], -1.0, "Error 501");
    assert_eq!(du[0], 3.0, "Error 502");
    let cofs = c_cofs(cm2.inverse_terms().unwrap());
    assert_eq!(cofs.len() / 3, 1, "Error 503");
    assert!((cofs[0] + 1.0).abs() <= 1.0e-10, "Error 504");
    assert!((cofs[1] - 1.0).abs() <= 1.0e-10, "Error 505");
    assert!((cofs[2] - 1.0).abs() <= 1.0e-10, "Error 506");
}

/// Fitting the inverse of a quartic over part of a wider domain; the
/// fitted map dumps and reads back equal.
#[test]
fn c_1d_poly_tran_wide() {
    let (l, u) = ([-100.0], [100.0]);
    let cm = c_chebymap(1, &C_COEFFS_1, &l, &u);
    let cm2 = cm
        .poly_tran(false, 0.01, 0.01, 10, Some(&[-5.0]), Some(&[50.0]))
        .unwrap()
        .expect("Error 7");
    let xin = [0.0, 10.0, 20.0, 30.0, 40.0];
    let xrec = tran1(&cm2, &tran1(&cm2, &xin, true), false);
    for (r, x) in xrec.iter().zip(&xin) {
        assert!((r - x).abs() <= 0.01, "Error 8: {r} vs {x}");
    }

    let cm3 = cm2.clone();
    assert!(cm2.equal(&cm3), "Error 9");
    let back =
        from_native_string(&native_dump(&AnyObject::ChebyMap(cm2.clone())).unwrap()).unwrap();
    let AnyObject::ChebyMap(back) = back else {
        panic!("Error -2: not a ChebyMap");
    };
    assert!(back.equal(&cm2), "Error -3");
}

/// fx = T1(x') + T1(y'), fy = T1(x') - T1(y') over [-1, 1]: it cancels
/// with its inverse, and the fitted inverse recovers C's coefficients over
/// the box [-2, 2] the forward values span.
#[test]
fn c_2d_poly_tran_unit_domain() {
    let (l, u) = ([-1.0, -1.0], [1.0, 1.0]);
    let cm = c_chebymap(2, &C_COEFFS_4, &l, &u);
    let mut cm2 = cm.clone();
    cm2.invert();
    let cmp = starlink_ast::mappings::CmpMap::new(
        Box::new(cm.clone()),
        Box::new(cm2),
        starlink_ast::mappings::Composition::Series,
    )
    .unwrap();
    let simp = (&cmp as &dyn Mapping).simplify().unwrap();
    assert!(simp.as_ref().as_any().is::<UnitMap>(), "Error 1000");

    let xin = [0.5, 0.0, -0.5, 0.0];
    let yin = [0.0, 0.5, 0.0, -0.5];
    let (xout, yout) = tran2(&cm, &xin, &yin, true);
    for i in 0..4 {
        let (xv, yv) = (xin[i] + yin[i], xin[i] - yin[i]);
        assert!(
            (xout[i] - xv).abs() <= 1.0e-6 * xv.abs() && (yout[i] - yv).abs() <= 1.0e-6 * yv.abs(),
            "Error 101"
        );
    }

    let cm2 = cm
        .poly_tran(false, 0.01, 0.01, 10, Some(&l), Some(&u))
        .unwrap()
        .expect("Error 102");
    let (xrec, yrec) = tran2(&cm2, &xout, &yout, false);
    for i in 0..4 {
        assert!(
            (xrec[i] - xin[i]).abs() <= 0.01 && (yrec[i] - yin[i]).abs() <= 0.01,
            "Error 103"
        );
    }
    let cofs = c_cofs(cm2.inverse_terms().unwrap());
    assert_eq!(cofs.len() / 4, 4, "Error 104: {cofs:?}");
    for (c, want) in cofs.iter().zip(&C_COEFFS_4) {
        assert!((c - want).abs() <= 0.01, "Error 105: {cofs:?}");
    }
    let (dl, du) = cm2.domain(false);
    assert_eq!(dl, [-2.0, -2.0], "Error 106-107");
    assert_eq!(du, [2.0, 2.0], "Error 108-109");
}

/// A 2-D ChebyMap over [0, 10]: its values, a fit of its inverse over
/// [4, 6], the coefficients of both transformations of the fit, and the
/// domains of the original and the fit.
#[test]
// Errors 18 and 19 compare with C's literals, written to more digits than an
// f64 holds.
#[allow(clippy::excessive_precision)]
fn c_2d_poly_tran_nonunit_domain() {
    let (l, u) = ([0.0, 0.0], [10.0, 10.0]);
    let cm = c_chebymap(2, &C_COEFFS_3, &l, &u);
    let xin = [0.0, 2.0, 6.0, 10.0];
    let yin = [2.0, 5.0, 8.0, 0.0];
    let (xout, yout) = tran2(&cm, &xin, &yin, true);
    for i in 0..4 {
        let xi = 2.0 * (xin[i] - l[0]) / (u[0] - l[0]) - 1.0;
        let yi = 2.0 * (yin[i] - l[1]) / (u[1] - l[1]) - 1.0;
        let xv = 1.0 - 2.0 * xi * (2.0 * yi * yi - 1.0) + yi;
        let yv = 1.5 - 2.5 * xi * (2.0 * yi * yi - 1.0);
        assert!(
            (xout[i] - xv).abs() <= 1.0e-6 * xv.abs() && (yout[i] - yv).abs() <= 1.0e-6 * yv.abs(),
            "Error 10"
        );
    }

    let cm2 = cm
        .poly_tran(false, 0.01, 0.01, 10, Some(&[4.0, 4.0]), Some(&[6.0, 6.0]))
        .unwrap()
        .expect("Error 11");
    let xin = [4.0, 4.5, 5.0, 5.5];
    let yin = [6.0, 5.5, 5.0, 4.5];
    let (xout, yout) = tran2(&cm2, &xin, &yin, true);
    let (xrec, yrec) = tran2(&cm2, &xout, &yout, false);
    for i in 0..4 {
        assert!(
            (xrec[i] - xin[i]).abs() <= 0.01 && (yrec[i] - yin[i]).abs() <= 0.01,
            "Error 12"
        );
    }

    let fwd = c_cofs(cm2.forward_terms());
    assert_eq!(fwd.len() / 4, 5, "Error 13-14");
    assert_eq!(fwd, C_COEFFS_3, "Error 15");
    let inv = c_cofs(cm2.inverse_terms().unwrap());
    assert_eq!(inv.len() / 4, 9, "Error 16-17: {inv:?}");
    assert!(
        (inv[0] - 5.0000000000000018).abs() <= 1.0e-6,
        "Error 18: {inv:?}"
    );
    assert!(
        (inv[12] - 0.35096188953505458).abs() <= 1.0e-6,
        "Error 19: {inv:?}"
    );
    assert_eq!(inv[14], 2.0, "Error 20: {inv:?}");

    let (dl, du) = cm.domain(true);
    assert_eq!((dl, du), (l.to_vec(), u.to_vec()), "Error 21-24");
    let (dl, du) = cm.domain(false);
    assert_eq!((dl, du), (vec![-2.0, -1.0], vec![4.0, 4.0]), "Error 25-28");
    let (dl, du) = cm2.domain(true);
    assert_eq!((dl, du), (l.to_vec(), u.to_vec()), "Error 29-32");
    let (dl, du) = cm2.domain(false);
    for (got, want, err) in [
        (dl[0], 0.432, 33),
        (dl[1], 1.000816, 34),
        (du[0], 1.568, 35),
        (du[1], 1.9991836, 36),
    ] {
        assert!((got - want).abs() <= 1.0e-6, "Error {err}: {got}");
    }
}

/// `coeffs` gives the coefficients of the ChebyMap as it stands, so an
/// inverted ChebyMap's forward coefficients are those it was created with
/// for the inverse, as C's `astPolyCoeffs` gives them (C probe below).
#[test]
fn coeffs_follow_inversion_like_c() {
    let t = |coeff: f64, powers: Vec<usize>, out_axis: usize| PolyTerm {
        coeff,
        powers,
        out_axis,
    };
    let fwd = [t(1.5, vec![1, 0], 1), t(2.5, vec![0, 2], 1)];
    let inv = [t(3.0, vec![1], 1), t(4.0, vec![0], 2)];
    let mut map = ChebyMap::new(
        2,
        1,
        &fwd,
        Some(&inv),
        &[-1.0, -2.0],
        &[1.0, 2.0],
        Some(&[0.0]),
        Some(&[5.0]),
    )
    .unwrap();
    // C: astPolyCoeffs forward gives 1.5 1 1 0 / 2.5 1 0 2, inverse 3 1 1 / 4 2 0.
    assert_eq!(map.coeffs(true), fwd.to_vec());
    assert_eq!(map.coeffs(false), inv.to_vec());
    map.invert();
    assert_eq!(map.coeffs(true), inv.to_vec());
    assert_eq!(map.coeffs(false), fwd.to_vec());
}

// ---------------------------------------------------------------------------
// testchebymap.c additions for the iterative inverse: the bounding-box
// checks (610-622), `inverse_tests` (700-815) and `polytran_tests`
// (3001-3004). Assertion messages carry C's error numbers.
// ---------------------------------------------------------------------------

/// C's `inverse_near`: a bad or non-finite value, or one further than `tol`
/// from `want`, fails.
fn near(got: f64, want: f64, tol: f64, code: u32) {
    assert!(
        got != BAD_VALUE && got.is_finite() && (got - want).abs() <= tol,
        "Inverse test {code}: got {got:.17}, expected {want:.17}"
    );
}

fn tran3(
    m: &dyn Mapping,
    x: &[f64],
    y: &[f64],
    z: &[f64],
    forward: bool,
) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let out = m
        .transform(&PointSet::from_columns(&[x, y, z]).unwrap(), forward)
        .unwrap();
    (0..x.len()).fold(
        (Vec::new(), Vec::new(), Vec::new()),
        |(mut a, mut b, mut c), i| {
            let p = out.point(i);
            a.push(p[0]);
            b.push(p[1]);
            c.push(p[2]);
            (a, b, c)
        },
    )
}

/// A box is required for each direction that has coefficients and may be
/// left out for one that has none (C 610-613). The Rust signature always
/// carries the forward bounds, so only the inverse box can be omitted; a
/// forward box of the wrong length is a `Badin`, not C's `Nobox`.
#[test]
fn c_box_required_only_with_coefficients_610_613() {
    let box_coeffs = c_terms(1, &[1.0, 1.0, 1.0]);
    let err =
        ChebyMap::new(1, 1, &[], Some(&box_coeffs), &[], &[], None, Some(&[1.0])).unwrap_err();
    assert_eq!(err.code(), ErrorCode::Nobox, "Error 612");
    let cm = ChebyMap::new(1, 1, &box_coeffs, None, &[-1.0], &[1.0], None, None);
    assert!(cm.is_ok(), "Error 613");
}

/// The bounds `domain` reports evaluate without BAD, and `poly_tran` without
/// user bounds can sample at them: the box [0.1, 1.3] reconstructs an upper
/// bound one ulp outside the evaluator's range (C 620-622).
#[test]
fn c_domain_bounds_are_evaluable_620_622() {
    let lin = c_terms(1, &[1.0, 1.0, 1.0]);
    let (blo, bhi) = (0.1, 1.3);
    let cm = ChebyMap::new(1, 1, &lin, None, &[blo], &[bhi], None, None).unwrap();
    let (dlo, dhi) = cm.domain(true);
    let xout = tran1(&cm, &[dlo[0], dhi[0]], true);
    assert!(
        xout[0] != BAD_VALUE && xout[1] != BAD_VALUE,
        "Error 620: {xout:?}"
    );
    assert!(
        (dlo[0] - blo).abs() <= 1e-12 && (dhi[0] - bhi).abs() <= 1e-12,
        "Error 621: {dlo:?} {dhi:?}"
    );
    let fit = cm.poly_tran(false, 1e-8, 1e-6, 6, None, None).unwrap();
    assert!(fit.is_some(), "Error 622");
}

const LO: [f64; 3] = [0.0, -3.0, 10.0];
const HI: [f64; 3] = [10.0, 5.0, 12.0];
const LINEAR: [f64; 3] = [2.0, 1.0, 1.0];

/// A forward-only square ChebyMap has an iterative inverse by default, which
/// `IterInverse` turns off and clearing restores, and which inversion swaps
/// into the forward direction (C 700-706).
#[test]
fn c_iterative_inverse_is_the_default_700_706() {
    let mut cm = ChebyMap::new(
        1,
        1,
        &c_terms(1, &LINEAR),
        None,
        &LO[..1],
        &HI[..1],
        None,
        None,
    )
    .unwrap();
    assert!(
        cm.has_inverse() && cm.iter_inverse() && !cm.test_iter_inverse(),
        "Error 700"
    );
    let u = [-2.0, -1.6, 2.0];
    let xr = tran1(&cm, &u, false);
    near(xr[0], 0.0, 1e-12, 701);
    near(xr[1], 1.0, 1e-12, 702);
    near(xr[2], 10.0, 1e-12, 703);
    cm.set_iter_inverse(false).unwrap();
    assert!(!cm.has_inverse() && !cm.iter_inverse(), "Error 704");
    cm.clear_iter_inverse();
    assert!(cm.has_inverse() && !cm.test_iter_inverse(), "Error 705");
    cm.invert();
    let xr = tran1(&cm, &u, true);
    near(xr[1], 1.0, 1e-12, 706);
}

/// A quadratic's inverse against targets sampled independently of the
/// forward transformation; targets outside the range, bad, NaN and infinite
/// are bad; exhausting the iterations is bad too (C 710-714).
#[test]
fn c_quadratic_inverse_710_714() {
    let quad = c_terms(1, &[1.0, 1.0, 1.0, 0.125, 1.0, 2.0]);
    let mut cm = ChebyMap::new(1, 1, &quad, None, &LO[..1], &HI[..1], None, None).unwrap();
    cm.set_iter_inverse(true).unwrap();
    cm.set_niter_inverse(20);
    cm.set_tol_inverse(1e-12).unwrap();
    let u: Vec<f64> = (0..=100).map(|i| -0.875 + 2.0 * i as f64 / 100.0).collect();
    let x: Vec<f64> = u
        .iter()
        .map(|&u| 5.0 * (1.0 + 2.0 * (u + 0.125) / (1.0 + (1.0 + u + 0.125).sqrt())))
        .collect();
    let xr = tran1(&cm, &u, false);
    let v = tran1(&cm, &x, true);
    for i in 0..=100 {
        near(xr[i], x[i], 1e-10, 710);
        near(v[i], u[i], 1e-12, 711);
    }
    let u = [-1.0, 2.0, BAD_VALUE, f64::NAN, f64::INFINITY, -0.125];
    let xr = tran1(&cm, &u, false);
    for &v in &xr[..5] {
        assert_eq!(v, BAD_VALUE, "Error 712: {xr:?}");
    }
    near(xr[5], 5.0, 1e-10, 713);
    cm.set_niter_inverse(1);
    let xr = tran1(&cm, &[0.3], false);
    assert_eq!(xr[0], BAD_VALUE, "Error 714");
}

/// Two polynomial shears with a unique analytic inverse, as one ChebyMap
/// with a sixth-order term and a mixed `T1(z) T3(w)` term (C 720-724).
#[test]
fn c_two_shears_inverse_720_724() {
    let (a, b) = (0.125, 0.0625);
    #[rustfmt::skip]
    let coeffs = [
        1.0, 1.0, 1.0, 0.0,   a, 1.0, 0.0, 3.0,
        1.0, 2.0, 0.0, 1.0,   b, 2.0, 2.0, 0.0,   4.0 * a * b, 2.0, 1.0, 3.0,
        a * a * b, 2.0, 0.0, 6.0,   a * a * b, 2.0, 0.0, 0.0,
    ];
    let mut cm = ChebyMap::new(
        2,
        2,
        &c_terms(2, &coeffs),
        None,
        &LO[..2],
        &HI[..2],
        None,
        None,
    )
    .unwrap();
    cm.set_iter_inverse(true).unwrap();
    cm.set_niter_inverse(30);
    cm.set_tol_inverse(1e-12).unwrap();
    let (mut x, mut y, mut u, mut v) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for i in 0..=20 {
        for j in 0..=20 {
            let (z, w) = (-1.0 + i as f64 / 10.0, -1.0 + j as f64 / 10.0);
            x.push(5.0 * (z + 1.0));
            y.push(4.0 * (w + 1.0) - 3.0);
            let uu = z + a * (4.0 * w * w * w - 3.0 * w);
            u.push(uu);
            v.push(w + b * (2.0 * uu * uu - 1.0));
        }
    }
    let (xr, yr) = tran2(&cm, &x, &y, true);
    for i in 0..x.len() {
        near(xr[i], u[i], 1e-12, 720);
        near(yr[i], v[i], 1e-12, 721);
    }
    let (xr, yr) = tran2(&cm, &u, &v, false);
    for i in 0..x.len() {
        let w = v[i] - b * (2.0 * u[i] * u[i] - 1.0);
        let z = u[i] - a * (4.0 * w * w * w - 3.0 * w);
        near(xr[i], 5.0 * (z + 1.0), 1e-10, 722);
        near(yr[i], 4.0 * (w + 1.0) - 3.0, 1e-10, 723);
    }
    let (xr, yr) = tran2(&cm, &[4.0], &[2.0], false);
    assert!(xr[0] == BAD_VALUE && yr[0] == BAD_VALUE, "Error 724");
}

/// A monotonic cubic whose center linearization overshoots the box (C 730).
#[test]
fn c_monotonic_cubic_inverse_730() {
    let coeffs = c_terms(1, &[1.0, 1.0, 1.0, 0.25, 1.0, 3.0]);
    let mut cm = ChebyMap::new(1, 1, &coeffs, None, &LO[..1], &HI[..1], None, None).unwrap();
    cm.set_niter_inverse(30);
    cm.set_tol_inverse(1e-12).unwrap();
    let (mut u, mut x) = (Vec::new(), Vec::new());
    for i in 0..=100 {
        let z = -1.0 + i as f64 / 50.0;
        u.push(z * z * z + 0.25 * z);
        x.push(5.0 * (z + 1.0));
    }
    let xr = tran1(&cm, &u, false);
    for i in 0..=100 {
        near(xr[i], x[i], 1e-10, 730);
    }
}

/// A constant forward map accepts an exact solution and rejects any other
/// target (C 740-741).
#[test]
fn c_constant_forward_map_740_741() {
    let coeffs = c_terms(1, &[7.0, 1.0, 0.0]);
    let cm = ChebyMap::new(1, 1, &coeffs, None, &LO[..1], &HI[..1], None, None).unwrap();
    let xr = tran1(&cm, &[7.0, 8.0], false);
    near(xr[0], 5.0, 1e-12, 740);
    assert_eq!(xr[1], BAD_VALUE, "Error 741");
}

/// Explicit inverse coefficients are preferred until iteration is set
/// (C 750-753).
#[test]
fn c_explicit_inverse_preferred_750_753() {
    let inverse = c_terms(1, &[42.0, 1.0, 0.0]);
    let mut cm = ChebyMap::new(
        1,
        1,
        &c_terms(1, &LINEAR),
        Some(&inverse),
        &LO[..1],
        &HI[..1],
        Some(&LO[..1]),
        Some(&HI[..1]),
    )
    .unwrap();
    assert!(!cm.iter_inverse(), "Error 750");
    near(tran1(&cm, &[0.0], false)[0], 42.0, 0.0, 751);
    cm.set_iter_inverse(true).unwrap();
    near(tran1(&cm, &[0.0], false)[0], 5.0, 1e-12, 752);
    cm.clear_iter_inverse();
    near(tran1(&cm, &[0.0], false)[0], 42.0, 0.0, 753);
}

/// Three dimensions, one domain far from zero; dyadic samples keep the
/// reference coordinates representable on the translated axis (C 760-761).
#[test]
fn c_three_dimensions_with_a_far_domain_760_761() {
    let blo = [0.0, -3.0, 1e9];
    let bhi = [10.0, 5.0, 1e9 + 16.0];
    #[rustfmt::skip]
    let coeffs = [
        1.0, 1.0, 1.0, 0.0, 0.0,   0.125, 1.0, 0.0, 2.0, 0.0,
        1.0, 2.0, 0.0, 1.0, 0.0,   0.125, 2.0, 0.0, 0.0, 3.0,
        1.0, 3.0, 0.0, 0.0, 1.0,
    ];
    let mut cm = ChebyMap::new(3, 3, &c_terms(3, &coeffs), None, &blo, &bhi, None, None).unwrap();
    cm.set_niter_inverse(20);
    cm.set_tol_inverse(1e-12).unwrap();
    let mut input = [Vec::new(), Vec::new(), Vec::new()];
    let mut output = [Vec::new(), Vec::new(), Vec::new()];
    for i in 0..5 {
        for j in 0..5 {
            for k in 0..5 {
                let (z, w, t) = (
                    -1.0 + 0.5 * i as f64,
                    -1.0 + 0.5 * j as f64,
                    -1.0 + 0.5 * k as f64,
                );
                input[0].push(5.0 * (z + 1.0));
                input[1].push(4.0 * (w + 1.0) - 3.0);
                input[2].push(1e9 + 8.0 * (t + 1.0));
                output[0].push(z + 0.125 * (2.0 * w * w - 1.0));
                output[1].push(w + 0.125 * (4.0 * t * t * t - 3.0 * t));
                output[2].push(t);
            }
        }
    }
    let (rx, ry, rz) = tran3(&cm, &input[0], &input[1], &input[2], true);
    for (got, want) in [(&rx, &output[0]), (&ry, &output[1]), (&rz, &output[2])] {
        for i in 0..got.len() {
            near(got[i], want[i], 1e-12, 760);
        }
    }
    let (rx, ry, rz) = tran3(&cm, &output[0], &output[1], &output[2], false);
    for (got, want) in [(&rx, &input[0]), (&ry, &input[1]), (&rz, &input[2])] {
        for i in 0..got.len() {
            near(got[i], want[i], 1e-10, 761);
        }
    }
}

/// Branch selection is local; any root returned reproduces the target
/// (C 770-772).
#[test]
fn c_any_returned_root_reproduces_the_target_770_772() {
    let coeffs = c_terms(1, &[1.0, 1.0, 1.0, 1.0, 1.0, 2.0]);
    let mut cm = ChebyMap::new(1, 1, &coeffs, None, &LO[..1], &HI[..1], None, None).unwrap();
    cm.set_niter_inverse(30);
    cm.set_tol_inverse(1e-12).unwrap();
    let u = [-1.0, -0.875, -1.25];
    let xr = tran1(&cm, &u, false);
    let v = tran1(&cm, &xr[..2], true);
    near(v[0], u[0], 1e-11, 770);
    near(v[1], u[1], 1e-11, 771);
    assert_eq!(xr[2], BAD_VALUE, "Error 772");
}

/// Reconstructing an endpoint from the scale and offset can round just
/// outside the forward domain; the inverse finds the adjacent valid value
/// (C 775-776).
#[test]
fn c_endpoint_rounding_outside_the_domain_775_776() {
    let (blo, bhi) = (-45.701777348010886, -40.27813046921121);
    let mut cm =
        ChebyMap::new(1, 1, &c_terms(1, &LINEAR), None, &[blo], &[bhi], None, None).unwrap();
    cm.set_niter_inverse(20);
    cm.set_tol_inverse(1e-12).unwrap();
    let xr = tran1(&cm, &[-2.0, 2.0], false);
    near(xr[0], blo, 1e-11, 775);
    near(xr[1], bhi, 1e-11, 776);
}

/// The ends of the box are inside it, although rounding can put the
/// normalized coordinate of one just outside [-1, 1], as it does at the upper
/// end of [1, 6]; positions 1e-5 further out are not (the last block of the C
/// program, which reuses the codes 710 to 713).
#[test]
fn c_ends_of_the_box_are_inside_it_710_713() {
    // T1 returns the normalized coordinate.
    let terms = [PolyTerm {
        coeff: 1.0,
        powers: vec![1],
        out_axis: 1,
    }];
    for (code, lo, hi) in [
        (710, 0.0, 10.0),
        (711, 1.0, 6.0),
        (712, -6.0, -1.0),
        (713, 1.0e8, 1.0e8 + 9.0),
    ] {
        let m = ChebyMap::new(1, 1, &terms, None, &[lo], &[hi], None, None).unwrap();
        let out = tran1(&m, &[lo - 1.0e-5, lo, hi, hi + 1.0e-5], true);
        assert_eq!(out[0], BAD_VALUE, "error {code}: below {lo}");
        assert!(
            (-1.0..-0.99999999).contains(&out[1]),
            "error {code}: {lo} gives {}",
            out[1]
        );
        assert!(
            out[2] > 0.99999999 && out[2] <= 1.0,
            "error {code}: {hi} gives {}",
            out[2]
        );
        assert_eq!(out[3], BAD_VALUE, "error {code}: above {hi}");
    }
}

/// The allowance at the ends of the box is `2 * DBL_EPSILON * (1 + |offset|)`
/// in the normalized coordinate, as in the C library. A box from -1 to 1 has
/// an offset of zero and leaves the input as it is, so the second value above
/// 1 is the last taken as the end of the box. Both transformations have it.
#[test]
fn values_beyond_the_rounding_allowance_are_outside_the_box() {
    let terms = [PolyTerm {
        coeff: 1.0,
        powers: vec![1],
        out_axis: 1,
    }];
    let m = ChebyMap::new(
        1,
        1,
        &terms,
        Some(&terms),
        &[-1.0],
        &[1.0],
        Some(&[-1.0]),
        Some(&[1.0]),
    )
    .unwrap();
    let eps = f64::EPSILON;
    let x = [1.0 + eps, 1.0 + 2.0 * eps, 1.0 + 3.0 * eps, f64::INFINITY];
    let below = x.map(|v| -v);
    for forward in [true, false] {
        assert_eq!(
            tran1(&m, &x, forward),
            [1.0, 1.0, BAD_VALUE, BAD_VALUE],
            "forward {forward}"
        );
        assert_eq!(
            tran1(&m, &below, forward),
            [-1.0, -1.0, BAD_VALUE, BAD_VALUE],
            "forward {forward}"
        );
    }
}

/// A bounding box given in descending order keeps that order in the domain
/// reported for it, and the inverse is still found (C 800-803).
#[test]
fn c_descending_box_800_803() {
    let mut cm = ChebyMap::new(
        1,
        1,
        &c_terms(1, &LINEAR),
        None,
        &[10.0],
        &[0.0],
        None,
        None,
    )
    .unwrap();
    cm.set_tol_inverse(1e-12).unwrap();
    let (glo, ghi) = cm.domain(true);
    near(glo[0], 10.0, 1e-12, 800);
    near(ghi[0], 0.0, 1e-12, 801);
    let xr = tran1(&cm, &[2.0, -2.0], false);
    near(xr[0], 0.0, 1e-10, 802);
    near(xr[1], 10.0, 1e-10, 803);
}

/// The domain of an inverted ChebyMap with different numbers of inputs and
/// outputs: the original forward box has one bound per original input, and
/// the range of the original forward transformation one per original output
/// (C 810-815).
#[test]
fn c_domain_of_an_inverted_rectangular_chebymap_810_815() {
    let coeffs = c_terms(2, &[1.0, 1.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0]);
    let mut cm =
        ChebyMap::new(2, 1, &coeffs, None, &[-1.0, -1.0], &[1.0, 1.0], None, None).unwrap();
    cm.invert();
    let (glo, ghi) = cm.domain(false);
    near(glo[0], -1.0, 1e-12, 810);
    near(ghi[0], 1.0, 1e-12, 811);
    near(glo[1], -1.0, 1e-12, 812);
    near(ghi[1], 1.0, 1e-12, 813);
    let (glo, ghi) = cm.domain(true);
    near(glo[0], -2.0, 1e-8, 814);
    near(ghi[0], 2.0, 1e-8, 815);
}

/// Unsupported configurations never advertise an iterative inverse, and
/// asking for one is an error (C 780-783).
#[test]
fn c_unsupported_configurations_have_no_iterative_inverse_780_783() {
    let coeffs = c_terms(2, &[1.0, 1.0, 1.0, 0.0]);
    let mut cm = ChebyMap::new(2, 1, &coeffs, None, &LO[..2], &HI[..2], None, None).unwrap();
    assert!(!cm.iter_inverse() && !cm.has_inverse(), "Error 780");
    let err = cm.set_iter_inverse(true).unwrap_err();
    assert_eq!(err.code(), ErrorCode::Attin, "Error 781");

    let mut cm = ChebyMap::new(
        1,
        1,
        &[],
        Some(&c_terms(1, &LINEAR)),
        &[],
        &[],
        Some(&LO[..1]),
        Some(&HI[..1]),
    )
    .unwrap();
    assert!(!cm.iter_inverse() && !cm.has_forward(), "Error 782");
    let err = cm.set_iter_inverse(true).unwrap_err();
    assert_eq!(err.code(), ErrorCode::Attin, "Error 783");
}

/// A loaded normalization can describe a box narrower than the resolution
/// of its own center. Inverting such a ChebyMap gives bad values without an
/// error (C 796-798).
#[test]
fn c_degenerate_box_inverts_to_bad_without_error_796_798() {
    let degenerate = " Begin ChebyMap\n Nin = 1\n IsA Mapping\n MPF1 = 1\n NCF1 = 1\n CF1 = 1\n \
                      PF1 = 1\n IsA PolyMap\n FSCL1 = 1\n FOFF1 = 1e17\n End ChebyMap\n";
    let AnyObject::ChebyMap(cm) = from_native_string(degenerate).expect("Error 796") else {
        panic!("Error 796: not a ChebyMap");
    };
    let xr = cm
        .transform(&PointSet::from_rows(vec![vec![0.5]]), false)
        .expect("Error 797");
    assert_eq!(xr.point(0)[0], BAD_VALUE, "Error 798");
}

/// Refitting the forward transformation samples the iterative inverse, which
/// evaluates the forward transformation; the fit sees the supplied
/// transformation unchanged at every polynomial order even though it
/// normalizes its own coefficients differently (C 790-795).
#[test]
fn c_forward_refit_samples_the_supplied_transformation_790_795() {
    // f(x) = 500 T1(x/1000) + 100 T2(x/1000) = 0.5x + 2e-4 x^2 - 100, monotonic
    // on [-1000, 1000] with output range [-400, 600].
    let fwd = c_terms(1, &[500.0, 1.0, 1.0, 100.0, 1.0, 2.0]);
    let inv = c_terms(1, &[1.0, 1.0, 1.0]);
    let mut cm = ChebyMap::new(
        1,
        1,
        &fwd,
        Some(&inv),
        &[-1000.0],
        &[1000.0],
        Some(&[-400.0]),
        Some(&[600.0]),
    )
    .unwrap();
    cm.set_iter_inverse(true).unwrap();
    // The sampled sub-range of the output box covers inputs [-691, 186].
    let refit = cm
        .poly_tran(true, 1e-7, 1e-3, 8, Some(&[-350.0]), Some(&[0.0]))
        .unwrap()
        .expect("Error 790");
    for i in 0..5 {
        let xi = -600.0 + 150.0 * i as f64;
        let want = 0.5 * xi + 2.0e-4 * xi * xi - 100.0;
        let xr = tran1(&refit, &[xi], true);
        assert!(
            (xr[0] - want).abs() <= 1e-3,
            "Error {}: {} vs {want}",
            791 + i,
            xr[0]
        );
    }
}

/// Earlier versions allowed `IterInverse` to be set on an inverse-only
/// ChebyMap, so dumps recording that exist. They load, the recorded value
/// having no effect (C 784-788).
#[test]
fn c_legacy_inverse_only_dump_with_iter_inv_784_788() {
    let legacy = " Begin ChebyMap\n Nin = 1\n IsA Mapping\n MPI1 = 1\n NCI1 = 1\n CI1 = 1\n \
                  PI1 = 1\n IterInv = 1\n IsA PolyMap\n ISCL1 = 0.1\n IOFF1 = 0\n End ChebyMap\n";
    let AnyObject::ChebyMap(cm) = from_native_string(legacy).expect("Error 784") else {
        panic!("Error 784: not a ChebyMap");
    };
    assert!(!cm.has_forward(), "Error 785");
    assert!(!cm.iter_inverse(), "Error 786");
    assert!(cm.has_inverse(), "Error 787");
    let xr = tran1(&cm, &[5.0], false);
    assert!((xr[0] - 0.5).abs() <= 1e-12, "Error 788: {}", xr[0]);
}

/// `poly_tran` on a ChebyMap: more than two axes is refused with `Badni`
/// with or without a box, and a descending box is sampled in ascending
/// order (C 3001-3004).
#[test]
fn c_poly_tran_tests_3001_3004() {
    #[rustfmt::skip]
    let cofs3 = [
        1.0, 1.0, 1.0, 0.0, 0.0,
        1.0, 2.0, 0.0, 1.0, 0.0,
        1.0, 3.0, 0.0, 0.0, 1.0,
    ];
    let lb3 = [-1.0; 3];
    let ub3 = [1.0; 3];
    let cm = ChebyMap::new(3, 3, &c_terms(3, &cofs3), None, &lb3, &ub3, None, None).unwrap();
    let err = cm
        .poly_tran(false, 1.0e-8, 1.0e-6, 4, Some(&lb3), Some(&ub3))
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::Badni, "Error 3001");
    let err = cm
        .poly_tran(false, 1.0e-8, 1.0e-6, 4, None, None)
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::Badni, "Error 3002");

    // y = 2 T1(z) over [10, 0] is y = 2 - 0.4x, so its inverse maps y = 1 to
    // x = 2.5.
    let cm = ChebyMap::new(
        1,
        1,
        &c_terms(1, &LINEAR),
        None,
        &[10.0],
        &[0.0],
        None,
        None,
    )
    .unwrap();
    let pm = cm
        .poly_tran(false, 1.0e-8, 1.0e-6, 3, None, None)
        .expect("Error 3003")
        .expect("Error 3003");
    let xv = tran1(&pm, &[1.0], false);
    assert!((xv[0] - 2.5).abs() <= 1.0e-6, "Error 3004: {}", xv[0]);
}
