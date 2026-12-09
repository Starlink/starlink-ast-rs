// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! A PolyMap offers an iterative inverse only when it can evaluate one.
//!
//! Ancestor: `ast_tester/testpolymapinv.c`. The iterative inverse applies
//! the forward transformation repeatedly, so it needs a forward
//! transformation and equal numbers of inputs and outputs.
//!
//! Divergences from the C test:
//! - C asks for an iterative inverse through the constructor's options
//!   string (`"IterInverse=1"`); the Rust constructor takes no options, so
//!   that case calls `set_iter_inverse` on the new PolyMap.
//! - The errors' messages are checked as well as their codes, against the C
//!   library at the pinned commit.
//!
//! A dump written by an earlier version of AST that records an iterative
//! inverse the PolyMap cannot provide, or iteration controls the setters now
//! refuse, still loads with those values unset.

use starlink_ast::AnyObject;
use starlink_ast::error::ErrorCode;
use starlink_ast::mappings::{Mapping, PolyMap, PolyTerm};

/// The polynomial 1 + 2x.
fn line() -> Vec<PolyTerm> {
    vec![
        PolyTerm {
            coeff: 1.0,
            powers: vec![0],
            out_axis: 1,
        },
        PolyTerm {
            coeff: 2.0,
            powers: vec![1],
            out_axis: 1,
        },
    ]
}

const NO_FORWARD: &str = "astSetIterInverse(PolyMap): Cannot use an iterative inverse because \
                          the PolyMap was created without a forward transformation.";

fn assert_refused(pm: &mut PolyMap, message: &str) {
    let err = pm.set_iter_inverse(true).unwrap_err();
    assert_eq!(err.code(), ErrorCode::Attin);
    assert_eq!(err.message(), message);
    assert!(!pm.iter_inverse());
}

#[test]
fn empty_polymap_has_no_iterative_inverse() {
    let mut pm = PolyMap::new(1, 1, &[], None).unwrap();
    assert!(!pm.has_forward());
    assert!(!pm.iter_inverse());
    assert!(!pm.has_inverse());
    assert_eq!(
        pm.tran1(&[0.5], false).unwrap_err().code(),
        ErrorCode::Trnnd
    );

    pm.invert();
    assert!(!pm.has_forward());
    assert_eq!(pm.tran1(&[0.5], true).unwrap_err().code(), ErrorCode::Trnnd);
    assert_refused(&mut pm, NO_FORWARD);
}

#[test]
fn inverse_only_polymap_uses_its_inverse_coefficients() {
    let mut pm = PolyMap::new(1, 1, &[], Some(&line())).unwrap();
    assert!(!pm.has_forward());
    assert!(!pm.iter_inverse());
    assert!(pm.has_inverse());
    assert!((pm.tran1(&[0.5], false).unwrap()[0] - 2.0).abs() <= 1.0e-9);

    assert_refused(&mut pm, NO_FORWARD);
    assert!((pm.tran1(&[0.5], false).unwrap()[0] - 2.0).abs() <= 1.0e-9);
}

#[test]
fn new_inverse_only_polymap_refuses_an_iterative_inverse() {
    // C: astPolyMap( 1, 1, 0, NULL, 2, coeff, "IterInverse=1" ).
    let mut pm = PolyMap::new(1, 1, &[], Some(&line())).unwrap();
    assert_refused(&mut pm, NO_FORWARD);
}

#[test]
fn forward_only_polymap_has_an_iterative_inverse() {
    let pm = PolyMap::new(1, 1, &line(), None).unwrap();
    assert!(pm.iter_inverse());
    assert!(pm.has_inverse());
    assert!((pm.tran1(&[0.5], true).unwrap()[0] - 2.0).abs() <= 1.0e-9);
    assert!((pm.tran1(&[2.0], false).unwrap()[0] - 0.5).abs() <= 1.0e-9);
}

#[test]
fn polymap_with_unequal_axes_has_no_iterative_inverse() {
    let terms = [
        PolyTerm {
            coeff: 2.0,
            powers: vec![1, 0],
            out_axis: 1,
        },
        PolyTerm {
            coeff: 3.0,
            powers: vec![0, 1],
            out_axis: 1,
        },
    ];
    let mut pm = PolyMap::new(2, 1, &terms, None).unwrap();
    assert!(!pm.iter_inverse());
    assert!(!pm.has_inverse());
    assert_refused(
        &mut pm,
        "astSetIterInverse(PolyMap): Cannot use an iterative inverse because the PolyMap \
         has unequal numbers of inputs and outputs.",
    );
    pm.set_iter_inverse(false).unwrap();
}

#[test]
fn loaded_empty_polymap_has_no_inverse() {
    let obj =
        starlink_ast::from_native_string(" Begin PolyMap\n Nin = 1\n IsA Mapping\n End PolyMap\n")
            .unwrap()
            .into_mapping()
            .unwrap();
    assert!(!obj.has_inverse());
}

/// Earlier versions of AST let `IterInverse` be set without a forward
/// transformation, and wrote the value to dumps. Such a dump still loads, with
/// the recorded value treated as unset, so the PolyMap uses its inverse
/// coefficients and reports no iterative inverse.
#[test]
fn a_dump_recording_an_unusable_iter_inverse_loads_with_it_unset() {
    let AnyObject::PolyMap(pm) = starlink_ast::from_native_string(
        " Begin PolyMap\n Nin = 1\n IsA Mapping\n MPI1 = 1\n NCI1 = 2\n CI1 = 1\n PI1 = 0\n \
         CI2 = 2\n PI2 = 1\n IterInv = 1\n End PolyMap\n",
    )
    .unwrap() else {
        panic!("a PolyMap with an unusable IterInverse value failed to load");
    };
    assert!(
        !pm.test_iter_inverse(),
        "a loaded unusable IterInverse value is set"
    );
    assert!(!pm.iter_inverse());
    let out = pm.tran1(&[0.5], false).unwrap();
    assert!((out[0] - 2.0).abs() <= 1.0e-9, "{out:?}");
}

/// Earlier versions of AST accepted any `TolInverse` and `NiterInverse`
/// value, so a dump may record values the setters now refuse. Such a dump
/// still loads, with the unusable values treated as unset, so the defaults
/// apply and the iterative inverse still works.
#[test]
fn a_dump_with_unusable_iteration_controls_loads_with_defaults() {
    let AnyObject::PolyMap(pm) = starlink_ast::from_native_string(
        " Begin PolyMap\n Nin = 1\n IsA Mapping\n MPF1 = 1\n NCF1 = 2\n CF1 = 1\n PF1 = 0\n \
         CF2 = 2\n PF2 = 1\n NiterInv = -1\n TolInv = 0\n End PolyMap\n",
    )
    .unwrap() else {
        panic!("a PolyMap with unusable NiterInverse and TolInverse values failed to load");
    };
    assert!(
        !pm.test_niter_inverse() && !pm.test_tol_inverse(),
        "a loaded unusable NiterInverse or TolInverse value is set"
    );
    assert_eq!(pm.niter_inverse(), 4);
    assert_eq!(pm.tol_inverse(), 1.0e-6);
    let out = pm.tran1(&[2.0], false).unwrap();
    assert!((out[0] - 0.5).abs() <= 1.0e-9, "{out:?}");
}
