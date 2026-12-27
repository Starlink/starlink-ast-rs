// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Transforming points: one array per axis in, one per axis out, and a bad
//! value NaN in both directions.

use std::path::Path;

use ast_js::Fault;
use ast_js::points::{
    check_point, format_point, nan_for_bad, nans_for_bad, tran, tran_counts, tran_point,
};
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::error::ErrorCode;
use starlink_ast::mappings::{
    Mapping, PermMap, PolyMap, PolyTerm, ShiftMap, WcsMap, WcsProjection, ZoomMap,
};
use starlink_ast::{AnyObject, Channel, FitsChan};

/// `tran` into new arrays as long as the first input.
fn run(map: &dyn Mapping, inputs: &[&[f64]], forward: bool) -> Result<Vec<Vec<f64>>, Fault> {
    let npoint = inputs.first().map_or(0, |a| a.len());
    let (_, nout) = tran_counts(map, forward);
    let mut out = vec![vec![0.0; npoint]; nout];
    let mut views: Vec<&mut [f64]> = out.iter_mut().map(Vec::as_mut_slice).collect();
    tran(map, inputs, forward, &mut views)?;
    Ok(out)
}

fn range_message<T: std::fmt::Debug>(result: Result<T, Fault>) -> String {
    match result {
        Err(Fault::Range(message)) => message,
        other => panic!("expected a range fault, got {other:?}"),
    }
}

fn bits(values: &[f64]) -> Vec<u64> {
    values.iter().map(|v| v.to_bits()).collect()
}

/// The FrameSet of a plain TAN image, pixels to sky.
fn tan_image() -> Box<dyn Mapping> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../starlink-ast/tests/fixtures/wcsconv/inputs/tan-cdmatrix.head");
    let header = std::fs::read_to_string(path).unwrap();
    let mut fc = FitsChan::new().unwrap();
    for card in header.lines() {
        fc.put_fits(card, false).unwrap();
    }
    fc.clear_card().unwrap();
    match fc.read().unwrap() {
        Some(AnyObject::FrameSet(frameset)) => Box::new(frameset),
        other => panic!("expected a FrameSet, read {other:?}"),
    }
}

#[test]
fn bad_values_are_nan_both_ways() {
    let zoom = ZoomMap::new(2, 2.5).unwrap();
    for forward in [true, false] {
        let out = run(&zoom, &[&[1.0, f64::NAN], &[f64::NAN, 2.0]], forward).unwrap();
        let scale = if forward { 2.5 } else { 0.4 };
        assert_eq!(out[0][0], scale);
        assert!(out[0][1].is_nan());
        assert!(out[1][0].is_nan());
        assert_eq!(out[1][1], 2.0 * scale);
    }
    // Native spherical coordinates in radians: a latitude of 0.5 is in front
    // of the TAN projection's plane and one of -0.5 behind it.
    let tan = WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap();
    let out = run(&tan, &[&[0.0, 0.0], &[0.5, -0.5]], true).unwrap();
    assert!(out[0][0].is_finite() && out[1][0].is_finite(), "{out:?}");
    assert!(out[0][1].is_nan() && out[1][1].is_nan(), "{out:?}");
}

#[test]
fn bad_value_never_escapes() {
    // Sky to pixels over the whole sphere: the far half is off the
    // projection, and every tenth point is NaN.
    let image = tan_image();
    let n = 1000;
    let lon: Vec<f64> = (0..n)
        .map(|i| {
            if i % 10 == 3 {
                f64::NAN
            } else {
                i as f64 * 0.0628
            }
        })
        .collect();
    let lat: Vec<f64> = (0..n)
        .map(|i| (i as f64 / (n - 1) as f64 - 0.5) * std::f64::consts::PI)
        .collect();
    let out = run(image.as_ref(), &[&lon, &lat], false).unwrap();
    let values: Vec<f64> = out.concat();
    assert!(values.iter().all(|&v| v != BAD_VALUE));
    assert!(values.iter().any(|v| v.is_nan()));
    assert!(values.iter().any(|v| v.is_finite()));
}

#[test]
fn no_other_value_changes() {
    let shift = ShiftMap::new(vec![1.5, -2.25]).unwrap();
    let x = [0.0, -0.0, 1e-310, 1e300, -3.75, 0.1];
    let y = [7.0, 1e-5, -1e300, 2.5e-308, 0.3, -0.0];
    for forward in [true, false] {
        let out = run(&shift, &[&x, &y], forward).unwrap();
        let expected = shift
            .transform(&PointSet::from_columns(&[&x, &y]).unwrap(), forward)
            .unwrap();
        for (axis, values) in out.iter().enumerate() {
            assert_eq!(bits(values), bits(expected.axis(axis)), "axis {axis}");
        }
    }
}

#[test]
fn unequal_counts_follow_the_direction() {
    let perm = PermMap::new(&[1, 2], &[1, 2, -1], &[7.5]).unwrap();
    assert_eq!(tran_counts(&perm, true), (2, 3));
    assert_eq!(tran_counts(&perm, false), (3, 2));
    let out = run(&perm, &[&[1.0, 2.0], &[3.0, 4.0]], true).unwrap();
    assert_eq!(out, vec![vec![1.0, 2.0], vec![3.0, 4.0], vec![7.5, 7.5]]);
    let out = run(&perm, &[&[1.0, 2.0], &[3.0, 4.0], &[5.0, 6.0]], false).unwrap();
    assert_eq!(out, vec![vec![1.0, 2.0], vec![3.0, 4.0]]);
}

#[test]
fn wrong_count_is_a_range_fault() {
    let zoom = ZoomMap::new(2, 2.5).unwrap();
    let message = range_message(run(&zoom, &[&[1.0], &[2.0], &[3.0]], true));
    assert!(message.contains('3') && message.contains('2'), "{message}");
    let message = range_message(tran_point(&zoom, &[1.0, 2.0, 3.0], true, &mut [0.0; 2]));
    assert!(message.contains('3') && message.contains('2'), "{message}");
    let message = range_message(tran_point(&zoom, &[1.0, 2.0], true, &mut [0.0; 3]));
    assert!(message.contains('3') && message.contains('2'), "{message}");
}

#[test]
fn ragged_lengths_are_a_range_fault() {
    let zoom = ZoomMap::new(2, 2.5).unwrap();
    let message = range_message(run(&zoom, &[&[1.0, 2.0, 3.0], &[1.0, 2.0]], true));
    assert!(message.contains('3') && message.contains('2'), "{message}");
}

#[test]
fn wrong_output_shape_is_a_range_fault() {
    let zoom = ZoomMap::new(2, 2.5).unwrap();
    let x = [1.0, 2.0, 3.0];
    let mut one = [0.0; 3];
    let message = range_message(tran(&zoom, &[&x, &x], true, &mut [&mut one]));
    assert!(message.contains('1') && message.contains('2'), "{message}");
    let (mut a, mut b) = ([0.0; 2], [0.0; 2]);
    let message = range_message(tran(&zoom, &[&x, &x], true, &mut [&mut a, &mut b]));
    assert!(message.contains('2') && message.contains('3'), "{message}");
}

#[test]
fn zero_points_transform_to_zero_points() {
    let perm = PermMap::new(&[1, 2], &[1, 2, -1], &[7.5]).unwrap();
    let out = run(&perm, &[&[], &[]], true).unwrap();
    assert_eq!(out, vec![Vec::<f64>::new(); 3]);
    // No arrays at all is not zero points: the Mapping takes two inputs.
    let message = range_message(run(&perm, &[], true));
    assert!(message.contains("0 input arrays given"), "{message}");
}

#[test]
fn missing_direction_is_an_ast_fault() {
    // Two inputs and one output: a square PolyMap without inverse
    // coefficients would take an iterative inverse instead.
    let plane = [PolyTerm {
        coeff: 2.0,
        powers: vec![1, 1],
        out_axis: 1,
    }];
    let poly = PolyMap::new(2, 1, &plane, None).unwrap();
    match run(&poly, &[&[1.0]], false) {
        Err(Fault::Ast(e)) => assert_eq!(e.code(), ErrorCode::Trnnd),
        other => panic!("expected the library's error, got {other:?}"),
    }
}

#[test]
fn tran_point_matches_tran() {
    let perm = PermMap::new(&[1, 2], &[1, 2, -1], &[7.5]).unwrap();
    let tan = WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap();
    let wide = ZoomMap::new(10, 2.0).unwrap();
    let wide_point: Vec<f64> = (0..10).map(|i| i as f64 * 0.7).collect();
    let cases: [(&dyn Mapping, &[f64], bool); 6] = [
        (&perm, &[1.0, 2.0], true),
        (&perm, &[1.0, f64::NAN, 3.0], false),
        (&tan, &[0.2, 0.5], true),
        (&tan, &[0.2, -0.5], true),
        (&wide, &wide_point, true),
        (&wide, &wide_point, false),
    ];
    for (map, point, forward) in cases {
        let (_, nout) = tran_counts(map, forward);
        let mut out = vec![0.0; nout];
        tran_point(map, point, forward, &mut out).unwrap();
        let arrays: Vec<&[f64]> = point.chunks(1).collect();
        let expected: Vec<f64> = run(map, &arrays, forward).unwrap().concat();
        assert_eq!(bits(&out), bits(&expected), "{map:?} {point:?}");
    }
}

#[test]
fn a_point_has_one_coordinate_per_axis() {
    assert!(check_point(&[1.0, 2.0], 2, "a").is_ok());
    for point in [&[1.0][..], &[1.0, 2.0, 3.0][..], &[][..]] {
        let message = range_message(check_point(point, 2, "a"));
        assert!(message.starts_with("a has "), "{message}");
    }
}

#[test]
fn a_bad_result_becomes_nan_and_nothing_else_changes() {
    assert!(nan_for_bad(BAD_VALUE).is_nan());
    for x in [
        1.5,
        -f64::MIN_POSITIVE,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX,
    ] {
        assert_eq!(nan_for_bad(x).to_bits(), x.to_bits(), "{x}");
    }
    let mut values = [0.25, BAD_VALUE, -3.0];
    nans_for_bad(&mut values);
    assert_eq!(values[0], 0.25);
    assert!(values[1].is_nan());
    assert_eq!(values[2], -3.0);
}

#[test]
fn format_point_formats_every_axis_as_format_does() {
    let sky = ast_js::objects::sky_frame("").unwrap();
    let sky = sky.as_ref();
    let point = [1.25, -0.5];
    assert_eq!(
        format_point(sky, &point).unwrap(),
        vec![sky.format(1, 1.25).unwrap(), sky.format(2, -0.5).unwrap()]
    );
    let bad = format_point(sky, &[f64::NAN, BAD_VALUE]).unwrap();
    assert_eq!(bad, vec![sky.format(1, BAD_VALUE).unwrap(); 2]);
    let message = range_message(format_point(sky, &[1.0]));
    assert!(
        message.starts_with("the point has 1 coordinate"),
        "{message}"
    );
}
