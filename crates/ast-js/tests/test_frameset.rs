// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The FrameSet helpers: frame and axis numbers, the Frame of an alternate
//! description, and reading and setting one Frame's attributes in place.

use std::path::Path;

use ast_js::frameset::{
    FrameSetOps, Which, add_frame, axis, find_ident, frame_attr, frame_is_a, frame_ref,
    set_frame_attributes, simplify,
};
use ast_js::objects;
use ast_js::{Fault, Outcome};
use starlink_ast::attributes::Attributes;
use starlink_ast::error::ErrorCode;
use starlink_ast::frames::{BasicFrameBuilder, Frame, FrameRef, FrameSet};
use starlink_ast::mappings::{UnitMap, ZoomMap};
use starlink_ast::plot::{Draw, Plot};
use starlink_ast::plot3d::Plot3D;
use starlink_ast::{AnyObject, Channel, FitsChan};

fn read_header(name: &str) -> FrameSet {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../starlink-ast/tests/fixtures/wcsconv/inputs")
        .join(name);
    let header = std::fs::read_to_string(path).unwrap();
    let mut fc = FitsChan::new().unwrap();
    for card in header.lines() {
        fc.put_fits(card, false).unwrap();
    }
    fc.clear_card().unwrap();
    match fc.read().unwrap() {
        Some(AnyObject::FrameSet(frameset)) => frameset,
        other => panic!("expected a FrameSet, read {other:?}"),
    }
}

/// Three Frames: GRID, the primary celestial description (the current
/// Frame) and alternate description A.
fn alternates() -> FrameSet {
    read_header("skyref-alt.head")
}

fn dump(frameset: &FrameSet) -> String {
    objects::to_native(&objects::frame_to_any(frameset).unwrap(), None, None).unwrap()
}

fn dump_frame(frame: &dyn Frame) -> String {
    objects::to_native(&objects::frame_to_any(frame).unwrap(), None, None).unwrap()
}

/// A Plot3D of the cube header: GRAPHICS, GRID and the sky-spectral Frame,
/// which is current.
fn cube_plot3d() -> Plot3D {
    Plot3D::new(
        &read_header("skyspec3d.head"),
        [-1.0, -1.0, -1.0, 1.0, 1.0, 1.0],
        [0.5, 0.5, 0.5, 100.5, 100.5, 100.5],
    )
    .unwrap()
}

/// A 2-D Plot of three Frames (GRAPHICS, the base Frame given, and a Frame
/// joined to it by a ZoomMap, current), clipped in Frame 3.
fn clipped_plot() -> Plot {
    let mut fs = FrameSet::new(Box::new(BasicFrameBuilder::new(2).build().unwrap()));
    fs.add_frame(
        FrameRef::Base,
        Box::new(ZoomMap::new(2, 2.0).unwrap()),
        Box::new(BasicFrameBuilder::new(2).build().unwrap()),
    )
    .unwrap();
    let mut plot = Plot::new(&fs, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 10.0, 10.0]).unwrap();
    plot.set_clip_region(FrameRef::Index(3), &[1.0, 1.0], &[9.0, 9.0])
        .unwrap();
    plot
}

fn is_range<T: std::fmt::Debug>(result: Outcome<T>) -> bool {
    matches!(result, Err(Fault::Range(_)))
}

#[test]
fn frame_ref_accepts_only_whole_in_range_numbers_and_the_two_names() {
    let fs = alternates();
    let n = fs.nframe();
    assert_eq!(n, 3);
    assert_eq!(
        frame_ref(&fs, Which::Number(1.0)).unwrap(),
        FrameRef::Index(1)
    );
    assert_eq!(
        frame_ref(&fs, Which::Number(n as f64)).unwrap(),
        FrameRef::Index(n)
    );
    assert_eq!(frame_ref(&fs, Which::Name("base")).unwrap(), FrameRef::Base);
    assert_eq!(
        frame_ref(&fs, Which::Name("current")).unwrap(),
        FrameRef::Current
    );
    for bad in [0.0, 1.5, n as f64 + 1.0, f64::NAN, -1.0, f64::INFINITY] {
        assert!(is_range(frame_ref(&fs, Which::Number(bad))), "{bad}");
    }
    for bad in ["Base", "", "CURRENT", "1"] {
        assert!(is_range(frame_ref(&fs, Which::Name(bad))), "{bad:?}");
    }
}

#[test]
fn axis_accepts_only_whole_in_range_numbers() {
    assert_eq!(axis(2, 1.0).unwrap(), 1);
    assert_eq!(axis(2, 2.0).unwrap(), 2);
    for bad in [0.0, 2.5, 3.0, f64::NAN, -1.0, f64::NEG_INFINITY] {
        assert!(is_range(axis(2, bad)), "{bad}");
    }
}

#[test]
fn find_ident_selects_the_alternate_description() {
    let fs = alternates();
    assert_eq!(find_ident(&fs, "A"), Some(3));
    assert_eq!(find_ident(&fs, " "), Some(2));
    assert_eq!(find_ident(&fs, "Q"), None);
}

#[test]
fn frame_attr_reads_in_place() {
    let fs = alternates();
    let before = dump(&fs);
    let current = fs.current_index();
    let mut read = Vec::new();
    for i in 1..=fs.nframe() {
        for name in ["Ident", "Domain", "System"] {
            read.push(frame_attr(&fs, FrameRef::Index(i), name).unwrap());
        }
    }
    assert_eq!(read[0..2], ["", "GRID"]);
    assert_eq!(read[3..6], [" ", "SKY_ORIGIN", "FK5"]);
    assert_eq!(read[6..9], ["A", "SKY_ORIGIN", "GALACTIC"]);
    assert_eq!(fs.current_index(), current);
    assert_eq!(dump(&fs), before);
}

#[test]
fn frame_attr_answers_for_the_frame_not_the_frameset() {
    let mut fs = alternates();
    assert_eq!(
        frame_attr(&fs, FrameRef::Current, "Class").unwrap(),
        "SkyFrame"
    );
    assert_eq!(fs.get_attribute("Class").unwrap(), "FrameSet");
}

#[test]
fn frame_is_a_follows_the_hierarchy() {
    let fs = alternates();
    assert!(frame_is_a(&fs, FrameRef::Index(1), "Frame").unwrap());
    assert!(!frame_is_a(&fs, FrameRef::Index(1), "SkyFrame").unwrap());
    assert!(frame_is_a(&fs, FrameRef::Index(3), "SkyFrame").unwrap());
    assert!(frame_is_a(&fs, FrameRef::Index(3), "Frame").unwrap());
    assert!(!frame_is_a(&fs, FrameRef::Index(3), "FrameSet").unwrap());
    assert!(is_range(frame_is_a(&fs, FrameRef::Index(3), "skyframe")));
}

#[test]
fn set_frame_attributes_equals_the_three_calls() {
    // Frame 3 is not the current Frame. Its System setting remaps it; its
    // Label does not.
    for settings in ["System=FK5", "Label(1)=x"] {
        let mut fs = alternates();
        let mut expected = fs.clone();
        let current = expected.current_index();
        expected.set_current(FrameRef::Index(3)).unwrap();
        expected.set_attributes(settings).unwrap();
        expected.set_current(FrameRef::Index(current)).unwrap();
        set_frame_attributes(&mut fs, FrameRef::Index(3), settings).unwrap();
        assert_eq!(dump(&fs), dump(&expected), "{settings}");
        assert_ne!(dump(&fs), dump(&alternates()), "{settings}");
    }
}

#[test]
fn set_frame_attributes_restores_current_on_failure() {
    let mut fs = alternates();
    let before = dump(&fs);
    let (current, set) = (fs.current_index(), fs.test_current());
    match set_frame_attributes(&mut fs, FrameRef::Index(3), "Nonsense=1") {
        Err(Fault::Ast(e)) => assert_eq!(e.code(), ErrorCode::Badat),
        other => panic!("expected the library's error, got {other:?}"),
    }
    assert_eq!((fs.current_index(), fs.test_current()), (current, set));
    assert_eq!(dump(&fs), before);
}

#[test]
fn set_frame_attributes_restores_an_unset_current() {
    let mut fs = alternates();
    fs.clear_current();
    let current = fs.current_index();
    assert!(!fs.test_current());
    set_frame_attributes(&mut fs, FrameRef::Index(1), "Label(1)=x").unwrap();
    assert!(!fs.test_current());
    assert_eq!(fs.current_index(), current);
    assert_eq!(
        frame_attr(&fs, FrameRef::Index(1), "Label(1)").unwrap(),
        "x"
    );
}

#[test]
fn add_frame_merges_a_frameset_as_c_does() {
    let mut fs = alternates();
    let other = read_header("tan-cdmatrix.head");
    let added = other.nframe();
    add_frame(
        &mut fs,
        FrameRef::Base,
        Box::new(UnitMap::new(2).unwrap()),
        Box::new(other),
    )
    .unwrap();
    assert_eq!(fs.nframe(), 3 + added);
    let sky = objects::sky_frame("").unwrap();
    add_frame(
        &mut fs,
        FrameRef::Current,
        Box::new(UnitMap::new(2).unwrap()),
        sky,
    )
    .unwrap();
    assert_eq!(fs.nframe(), 4 + added);
}

#[test]
fn a_simplified_frameset_is_a_frameset_with_simple_mappings() {
    let mut frameset = FrameSet::new(Box::new(BasicFrameBuilder::new(1).build().unwrap()));
    let twice = objects::series(
        objects::zoom_map(1.0, 2.0).unwrap().as_ref(),
        objects::zoom_map(1.0, 3.0).unwrap().as_ref(),
    )
    .unwrap();
    frameset
        .add_frame(
            FrameRef::Base,
            twice,
            Box::new(BasicFrameBuilder::new(1).build().unwrap()),
        )
        .unwrap();
    let simple = simplify(&frameset).unwrap();
    assert_eq!(simple.nframe(), 2);
    let map = simple.mapping(FrameRef::Base, FrameRef::Current).unwrap();
    assert_eq!(
        starlink_ast::classes::mapping_class_name(map.as_ref()),
        "ZoomMap"
    );
    assert_eq!(
        starlink_ast::classes::mapping_class_name(
            frameset
                .mapping(FrameRef::Base, FrameRef::Current)
                .unwrap()
                .as_ref()
        ),
        "CmpMap"
    );
}

/// Settings on a Frame of a Plot3D select it through the Plot3D's own
/// `set_current`, so its inner Plots follow the current Frame as they do
/// when the three calls are made by hand. Through the bare FrameSet the
/// Plots would be left showing the GRID Frame.
#[test]
fn set_frame_attributes_on_a_plot3d_goes_through_its_set_current() {
    let mut by_hand = cube_plot3d();
    let current = by_hand.frameset().current_index();
    assert_eq!(current, 3);
    by_hand.set_current(FrameRef::Index(2)).unwrap();
    by_hand.set_attributes("Label(1)=x").unwrap();
    by_hand.set_current(FrameRef::Index(current)).unwrap();

    let mut plot3d = cube_plot3d();
    set_frame_attributes(&mut plot3d, FrameRef::Index(2), "Label(1)=x").unwrap();
    assert_eq!(dump_frame(&plot3d), dump_frame(&by_hand));
    assert_eq!(
        frame_attr(&plot3d, FrameRef::Index(2), "Label(1)").unwrap(),
        "x"
    );
}

/// Removing a Frame through the helpers is the Plot's own removal, which
/// keeps its clipping region on the Frame it was set in.
#[test]
fn remove_frame_on_a_plot_keeps_its_clip_frame() {
    let mut plot = clipped_plot();
    assert!(
        dump_frame(&plot).contains("ClpFrm = 3"),
        "{}",
        dump_frame(&plot)
    );
    FrameSetOps::remove_frame(&mut plot, FrameRef::Index(2)).unwrap();
    let text = dump_frame(&plot);
    assert!(text.contains("ClpFrm = 2"), "{text}");
}

/// Reading a Frame's attribute in a Plot changes nothing.
#[test]
fn frame_attr_on_a_plot_reads_in_place() {
    let plot = clipped_plot();
    let before = dump_frame(&plot);
    let current = plot.frameset().current_index();
    assert_eq!(frame_attr(&plot, FrameRef::Index(2), "Domain").unwrap(), "");
    assert!(frame_is_a(&plot, FrameRef::Index(2), "Frame").unwrap());
    assert_eq!(plot.frameset().current_index(), current);
    assert_eq!(dump_frame(&plot), before);
}

/// A FrameSet merged into a Plot3D makes its current Frame current through
/// the Plot3D, which brings its inner Plots up to date.
#[test]
fn add_frame_merges_a_frameset_into_a_plot3d() {
    let mut other = FrameSet::new(Box::new(BasicFrameBuilder::new(3).build().unwrap()));
    other
        .add_frame(
            FrameRef::Base,
            Box::new(ZoomMap::new(3, 2.0).unwrap()),
            Box::new(BasicFrameBuilder::new(3).build().unwrap()),
        )
        .unwrap();
    let mut expected = cube_plot3d();
    expected
        .add_frameset(
            FrameRef::Index(2),
            Box::new(UnitMap::new(3).unwrap()),
            other.clone(),
        )
        .unwrap();
    let mut plot3d = cube_plot3d();
    add_frame(
        &mut plot3d,
        FrameRef::Index(2),
        Box::new(UnitMap::new(3).unwrap()),
        Box::new(other),
    )
    .unwrap();
    assert_eq!(plot3d.frameset().nframe(), 5);
    assert_eq!(dump_frame(&plot3d), dump_frame(&expected));
}
