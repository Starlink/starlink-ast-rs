// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The names and shapes a JavaScript graphics backend sees: attributes,
//! primitives, capabilities and justifications as strings, and the values it
//! returns checked and converted.

use ast_js::Fault;
use ast_js::grf::{attr_name, cap_name, just_code, pair, prim_name, text_box, text_box3d};
use starlink_ast::grf::{GrfAttr, GrfCap, GrfPrimitive, Justification};

#[test]
fn names_are_the_interfaces() {
    let attrs = [
        (GrfAttr::Style, "style"),
        (GrfAttr::Width, "width"),
        (GrfAttr::Size, "size"),
        (GrfAttr::Font, "font"),
        (GrfAttr::Colour, "colour"),
    ];
    for (attr, name) in attrs {
        assert_eq!(attr_name(attr), name);
    }
    let prims = [
        (GrfPrimitive::Text, "text"),
        (GrfPrimitive::Line, "line"),
        (GrfPrimitive::Mark, "mark"),
    ];
    for (prim, name) in prims {
        assert_eq!(prim_name(prim), name);
    }
    let caps = [
        (GrfCap::Escapes, "escapes"),
        (GrfCap::MJust, "mjust"),
        (GrfCap::Scales, "scales"),
        (GrfCap::Unicode, "unicode"),
    ];
    for (cap, name) in caps {
        assert_eq!(cap_name(cap), name);
    }
}

#[test]
fn just_code_round_trips() {
    for v in ["M", "B", "C", "T"] {
        for h in ["L", "C", "R"] {
            let code = format!("{v}{h}");
            assert_eq!(just_code(Justification::from_code(&code).unwrap()), code);
        }
    }
}

#[test]
fn text_box_needs_four_corners() {
    let corners = text_box(&[0.0, 1.0, 1.0, 0.0], &[0.0, 0.0, 2.0, 2.0]).unwrap();
    assert_eq!(corners.x, [0.0, 1.0, 1.0, 0.0]);
    assert_eq!(corners.y, [0.0, 0.0, 2.0, 2.0]);
    // A value need not be finite: the library treats the box as given.
    let corners = text_box(&[f64::NAN, 1.0, 1.0, 0.0], &[0.0; 4]).unwrap();
    assert!(corners.x[0].is_nan());
    for (x, y) in [
        (&[0.0, 1.0, 1.0][..], &[0.0; 4][..]),
        (&[0.0; 4][..], &[0.0; 5][..]),
    ] {
        match text_box(x, y) {
            Err(Fault::Type(message)) => assert!(message.contains("textExtent"), "{message}"),
            other => panic!("expected a TypeError, got {other:?}"),
        }
    }
}

#[test]
fn pair_needs_two_numbers() {
    assert_eq!(pair(&[0.5, 2.0], "charHeight").unwrap(), [0.5, 2.0]);
    for values in [&[1.0][..], &[1.0, 2.0, 3.0][..]] {
        match pair(values, "charHeight") {
            Err(Fault::Type(message)) => assert!(message.contains("charHeight"), "{message}"),
            other => panic!("expected a TypeError, got {other:?}"),
        }
    }
}

#[test]
fn text_box3d_needs_four_corners_and_a_baseline() {
    let corners = text_box3d(
        &[0.0, 1.0, 1.0, 0.0],
        &[0.0; 4],
        &[0.0, 0.0, 2.0, 2.0],
        &[0.0, 0.5, 0.0],
    )
    .unwrap();
    assert_eq!(corners.x, [0.0, 1.0, 1.0, 0.0]);
    assert_eq!(corners.z, [0.0, 0.0, 2.0, 2.0]);
    assert_eq!(corners.baseline, [0.0, 0.5, 0.0]);
    for (x, y, z, baseline) in [
        (&[0.0; 3][..], &[0.0; 4][..], &[0.0; 4][..], &[0.0; 3][..]),
        (&[0.0; 4][..], &[0.0; 4][..], &[0.0; 5][..], &[0.0; 3][..]),
        (&[0.0; 4][..], &[0.0; 4][..], &[0.0; 4][..], &[0.0; 2][..]),
    ] {
        match text_box3d(x, y, z, baseline) {
            Err(Fault::Type(message)) => assert!(message.contains("textExtent"), "{message}"),
            other => panic!("expected a TypeError, got {other:?}"),
        }
    }
}
