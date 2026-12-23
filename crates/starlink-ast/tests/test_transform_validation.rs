// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Every Mapping's transformation makes the checks C's base-class
//! `Transform` makes before any class transforms a point (mapping.c
//! `Transform`): an undefined direction is `AST__TRNND`, an input with the
//! wrong number of coordinates is `AST__NCPIN`, and an output with too few
//! points or coordinates is `AST__NOPTS` or `AST__NOCTS`.

use ndarray::Array2;
use starlink_ast::coords::PointSet;
use starlink_ast::error::ErrorCode;
use starlink_ast::frames::{BasicFrameBuilder, FrameSet};
use starlink_ast::frames::{SkyFrame, SkySystem};
use starlink_ast::mappings::{
    ChebyMap, CmpMap, Composition, GrismMap, Mapping, MatrixMap, NormMap, PcdMap, PermMap, PolyMap,
    PolyTerm, RateMap, ShiftMap, SphMap, TranMap, UnitMap, WcsMap, WcsProjection, WinMap, ZoomMap,
};
use starlink_ast::regions::CircleBuilder;

fn code<T>(r: starlink_ast::error::AstResult<T>) -> ErrorCode {
    match r {
        Ok(_) => panic!("expected an error"),
        Err(e) => e.code(),
    }
}

fn mappings() -> Vec<Box<dyn Mapping>> {
    vec![
        Box::new(UnitMap::new(2).unwrap()),
        Box::new(ZoomMap::new(2, 2.0).unwrap()),
        Box::new(WinMap::new(&[1.0, -2.0], &[2.0, 3.0]).unwrap()),
        Box::new(PermMap::new(&[2, 1], &[2, 1], &[]).unwrap()),
        Box::new(
            CmpMap::new(
                Box::new(ZoomMap::new(2, 2.0).unwrap()),
                Box::new(UnitMap::new(2).unwrap()),
                Composition::Series,
            )
            .unwrap(),
        ),
    ]
}

#[test]
fn a_wrong_number_of_input_coordinates_is_ncpin() {
    for map in mappings() {
        let pts = PointSet::from_rows([[1.0]]);
        assert_eq!(code(map.transform(&pts, true)), ErrorCode::Ncpin, "{map:?}");
        let pts = PointSet::from_rows([[1.0, 2.0, 3.0]]);
        assert_eq!(
            code(map.transform(&pts, false)),
            ErrorCode::Ncpin,
            "{map:?}"
        );
    }
}

#[test]
fn too_small_an_output_is_nopts_or_nocts() {
    for map in mappings() {
        let pts = PointSet::from_rows([[1.0, 2.0], [3.0, 4.0]]);
        let mut few_points = PointSet::zeros(1, 2);
        assert_eq!(
            code(map.transform_into(pts.as_points(), true, few_points.as_points_mut())),
            ErrorCode::Nopts,
            "{map:?}"
        );
        let mut few_coords = PointSet::zeros(2, 1);
        assert_eq!(
            code(map.transform_into(pts.as_points(), true, few_coords.as_points_mut())),
            ErrorCode::Nocts,
            "{map:?}"
        );
    }
}

/// One of each Mapping class that gives `transform_into_nan` a kernel of its
/// own.
fn nan_kernel_mappings() -> Vec<Box<dyn Mapping>> {
    let identity = [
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
    let line = [PolyTerm {
        coeff: 1.0,
        powers: vec![1],
        out_axis: 1,
    }];
    let matrix = Array2::from_shape_vec((2, 2), vec![1.5, 0.2, -0.3, 1.1]).unwrap();
    vec![
        Box::new(ZoomMap::new(2, 2.0).unwrap()),
        Box::new(ShiftMap::new(vec![1.0, 2.0]).unwrap()),
        Box::new(UnitMap::new(2).unwrap()),
        Box::new(WinMap::new(&[1.0, -2.0], &[2.0, 3.0]).unwrap()),
        Box::new(PermMap::new(&[2, 1], &[2, 1], &[]).unwrap()),
        Box::new(MatrixMap::new(matrix).unwrap()),
        Box::new(NormMap::new(Box::new(SkyFrame::new(SkySystem::Icrs)))),
        Box::new(GrismMap::new(1.0, 0.0, 5.0e-7, 0.0, 1.0e6, 1, 0.0, 0.0)),
        Box::new(PcdMap::new(1e-3, [0.0, 0.0])),
        Box::new(SphMap::new()),
        Box::new(WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap()),
        Box::new(PolyMap::new(2, 2, &identity, Some(&identity)).unwrap()),
        Box::new(ChebyMap::new(1, 1, &line, None, &[0.0], &[10.0], None, None).unwrap()),
        Box::new(
            CmpMap::new(
                Box::new(ZoomMap::new(2, 2.0).unwrap()),
                Box::new(UnitMap::new(2).unwrap()),
                Composition::Parallel,
            )
            .unwrap(),
        ),
        Box::new(
            TranMap::new(
                Box::new(ZoomMap::new(2, 2.0).unwrap()),
                Box::new(ZoomMap::new(2, 3.0).unwrap()),
            )
            .unwrap(),
        ),
        Box::new(FrameSet::new(Box::new(
            BasicFrameBuilder::new(2).build().unwrap(),
        ))),
    ]
}

#[test]
fn the_nan_entry_makes_the_same_checks() {
    let maps = nan_kernel_mappings();
    assert_eq!(maps.len(), 16);
    for map in maps {
        let (nin, nout) = (map.nin(), map.nout());
        let pts = PointSet::zeros(2, nin);
        let mut out = PointSet::zeros(2, nout);
        let extra_coord = PointSet::zeros(2, nin + 1);
        assert_eq!(
            code(map.transform_into_nan(extra_coord.as_points(), true, out.as_points_mut())),
            ErrorCode::Ncpin,
            "{map:?}"
        );
        let mut few_points = PointSet::zeros(1, nout);
        assert_eq!(
            code(map.transform_into_nan(pts.as_points(), true, few_points.as_points_mut())),
            ErrorCode::Nopts,
            "{map:?}"
        );
        let mut few_coords = PointSet::zeros(2, nout - 1);
        assert_eq!(
            code(map.transform_into_nan(pts.as_points(), true, few_coords.as_points_mut())),
            ErrorCode::Nocts,
            "{map:?}"
        );
    }
}

/// A Mapping with no inverse refuses an inverse transformation through the
/// NaN entry. The maps have two inputs and one output, so neither takes the
/// iterative inverse a square PolyMap without inverse coefficients has by
/// default.
#[test]
fn the_nan_entry_refuses_an_undefined_direction() {
    let plane = [PolyTerm {
        coeff: 2.0,
        powers: vec![1, 1],
        out_axis: 1,
    }];
    let maps: Vec<Box<dyn Mapping>> = vec![
        Box::new(PolyMap::new(2, 1, &plane, None).unwrap()),
        Box::new(
            ChebyMap::new(2, 1, &plane, None, &[0.0, 0.0], &[10.0, 10.0], None, None).unwrap(),
        ),
    ];
    for map in maps {
        assert!(!map.has_inverse(), "{map:?}");
        let pts = PointSet::zeros(2, 1);
        let mut out = PointSet::zeros(2, 2);
        assert_eq!(
            code(map.transform_into_nan(pts.as_points(), false, out.as_points_mut())),
            ErrorCode::Trnnd,
            "{map:?}"
        );
    }
}

#[test]
fn an_undefined_direction_is_trnnd() {
    let rate = RateMap::new(Box::new(ZoomMap::new(1, 3.0).unwrap()), 1, 1).unwrap();
    let rate: &dyn Mapping = &rate;
    let pts = PointSet::from_rows([[1.0]]);
    assert_eq!(code(rate.transform(&pts, false)), ErrorCode::Trnnd);
    assert_eq!(
        code(rate.transform_nan_protocol(&pts, false)),
        ErrorCode::Trnnd
    );
}

#[test]
fn a_region_and_a_frameset_check_too() {
    let frame = BasicFrameBuilder::new(2).build().unwrap();
    let circle = CircleBuilder::new(frame, vec![0.0, 0.0])
        .unwrap()
        .radius(5.0)
        .build()
        .unwrap();
    let pts = PointSet::from_rows([[1.0]]);
    assert_eq!(code(circle.transform(&pts, true)), ErrorCode::Ncpin);

    let frameset = FrameSet::new(Box::new(BasicFrameBuilder::new(2).build().unwrap()));
    assert_eq!(code(frameset.transform(&pts, true)), ErrorCode::Ncpin);
}

/// `astRate` checks both axis indices before any class finds a rate
/// (mapping.c `astRate_`), and the base class's numeric rate needs the
/// forward transformation (mapping.c `Rate`).
#[test]
fn rate_checks_its_axes() {
    for map in mappings() {
        let at = [1.0, 2.0];
        for (ax1, ax2) in [(0, 1), (3, 1), (1, 0), (1, 3)] {
            assert_eq!(
                code(map.rate(&at, ax1, ax2)),
                ErrorCode::Axiin,
                "{map:?} {ax1} {ax2}"
            );
        }
        assert!(map.rate(&at, 1, 1).is_ok(), "{map:?}");
        assert_eq!(code(map.rate(&[1.0], 1, 1)), ErrorCode::Ncpin, "{map:?}");
    }

    let mut rate = RateMap::new(Box::new(ZoomMap::new(1, 3.0).unwrap()), 1, 1).unwrap();
    rate.invert();
    assert_eq!(code(rate.rate(&[1.0], 1, 1)), ErrorCode::Nodef);
}

/// `astMapBox` takes a 1-based output index and refuses one outside the
/// outputs (AST__BADCI).
#[test]
fn map_box_takes_a_one_based_output() {
    let map = WinMap::new(&[1.0, -2.0], &[2.0, 3.0]).unwrap();
    let (lbnd, ubnd) = ([0.0, 0.0], [1.0, 1.0]);
    let first = map.map_box(&lbnd, &ubnd, true, 1).unwrap();
    assert!((first.lbnd_out - 1.0).abs() < 1e-9 && (first.ubnd_out - 3.0).abs() < 1e-9);
    let second = map.map_box(&lbnd, &ubnd, true, 2).unwrap();
    assert!((second.lbnd_out + 2.0).abs() < 1e-9 && (second.ubnd_out - 1.0).abs() < 1e-9);
    for bad in [0, 3] {
        assert_eq!(code(map.map_box(&lbnd, &ubnd, true, bad)), ErrorCode::Badci);
    }
}
