// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! A Plot made from the boxes JavaScript gives, and the arguments of its
//! drawing methods checked and converted.

use ast_js::plot::{justification, new_plot, new_plot3d, positions, svg_options, up_vector};
use ast_js::{Fault, Outcome};
use starlink_ast::attributes::Attributes;
use starlink_ast::error::ErrorCode;
use starlink_ast::frames::BasicFrameBuilder;
use starlink_ast::grf::{HJust, VJust};

fn is_range<T: std::fmt::Debug>(result: Outcome<T>) -> bool {
    matches!(result, Err(Fault::Range(_)))
}

#[test]
fn a_plot_takes_two_boxes_of_four_and_its_options() {
    let frame = BasicFrameBuilder::new(2).build().unwrap();
    let mut plot = new_plot(
        &frame,
        &[0.1, 0.1, 0.9, 0.9],
        &[0.0, 0.0, 10.0, 10.0],
        "Title=A grid",
    )
    .unwrap();
    assert_eq!(plot.get_attribute("Title").unwrap(), "A grid");
    assert_eq!(plot.frameset().nframe(), 2);
    assert!(is_range(new_plot(
        &frame,
        &[0.1, 0.1, 0.9],
        &[0.0, 0.0, 10.0, 10.0],
        ""
    )));
    assert!(is_range(new_plot(
        &frame,
        &[0.1, 0.1, 0.9, 0.9],
        &[0.0, 0.0, 10.0, 10.0, 1.0],
        ""
    )));
}

#[test]
fn a_plot3d_takes_two_boxes_of_six_and_its_options() {
    let frame = BasicFrameBuilder::new(3).build().unwrap();
    let graphbox = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    let basebox = [0.5, 0.5, 0.5, 10.5, 10.5, 10.5];
    let mut plot = new_plot3d(&frame, &graphbox, &basebox, "Title=A cube").unwrap();
    assert_eq!(plot.get_attribute("Title").unwrap(), "A cube");
    assert!(is_range(new_plot3d(&frame, &graphbox[..5], &basebox, "")));
    assert!(is_range(new_plot3d(&frame, &graphbox, &basebox[..4], "")));
}

#[test]
fn positions_are_one_array_per_axis_of_one_length() {
    let set = positions(&[&[1.0, 2.0][..], &[3.0, 4.0][..]], 2, "points").unwrap();
    assert_eq!(set.npoint(), 2);
    assert_eq!(set.point(1).to_vec(), vec![2.0, 4.0]);
    assert!(is_range(positions(&[&[1.0][..]], 2, "points")));
    assert!(is_range(positions(
        &[&[1.0, 2.0][..], &[3.0][..]],
        2,
        "points"
    )));
}

#[test]
fn text_takes_an_up_vector_and_a_justification_code() {
    assert_eq!(up_vector(&[0.0, 1.0]).unwrap(), [0.0, 1.0]);
    assert!(is_range(up_vector::<2>(&[0.0, 1.0, 0.0])));
    assert_eq!(up_vector(&[0.0, 0.0, 1.0]).unwrap(), [0.0, 0.0, 1.0]);
    assert!(is_range(up_vector::<3>(&[0.0, 1.0])));
    let just = justification("TR").unwrap();
    assert_eq!((just.vertical, just.horizontal), (VJust::Top, HJust::Right));
    match justification("XX") {
        Err(Fault::Ast(e)) => assert_eq!(e.code(), ErrorCode::Grfer),
        other => panic!("expected the library's error, got {other:?}"),
    }
}

#[test]
fn svg_options_default_and_check_the_size() {
    let options = svg_options(None, None, None, None, None).unwrap();
    assert_eq!((options.width, options.height), (720, 540));
    assert!(options.erase_under_text);
    let options = svg_options(
        Some(600.0),
        Some(400.0),
        Some(false),
        Some(true),
        Some(true),
    )
    .unwrap();
    assert_eq!((options.width, options.height), (600, 400));
    assert!(!options.erase_under_text && options.equal_aspect && options.unicode);
    for bad in [0.0, 1.5, -1.0, f64::NAN, 5e9] {
        assert!(
            is_range(svg_options(Some(bad), None, None, None, None)),
            "{bad}"
        );
    }
}
