// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Objects in their JavaScript roles: FrameSet, Frame or Mapping; Native text;
//! the constructors; attribute values as text.

use std::path::Path;

use ast_js::objects::{self, AttrValue, Wrapped};
use ast_js::points::tran_point;
use ast_js::{Fault, Outcome};
use starlink_ast::attributes::Attributes;
use starlink_ast::classes::{frame_class_name, mapping_class_name};
use starlink_ast::error::ErrorCode;
use starlink_ast::frames::{BasicFrameBuilder, CmpFrame, Frame, SkyFrame, SkySystem};
use starlink_ast::keymap::KeyMap;
use starlink_ast::mappings::{Mapping, ZoomMap};
use starlink_ast::plot::Plot;
use starlink_ast::plot3d::Plot3D;
use starlink_ast::regions::CircleBuilder;
use starlink_ast::{AnyObject, Channel, NativeChannel};

fn lsst_text() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../starlink-ast/tests/fixtures/wcsconv/inputs/lsst.ast");
    std::fs::read_to_string(path).unwrap()
}

fn unsupported(result: Outcome<Wrapped>) -> String {
    match result {
        Err(Fault::Unsupported(message)) => message,
        other => panic!("expected an unsupported class, got {other:?}"),
    }
}

/// The point `mapping` takes `point` to.
fn apply(mapping: &dyn Mapping, point: &[f64], forward: bool) -> Vec<f64> {
    let n = if forward {
        mapping.nout()
    } else {
        mapping.nin()
    };
    let mut out = vec![0.0; n];
    tran_point(mapping, point, forward, &mut out).unwrap();
    out
}

fn ast_code<T: std::fmt::Debug>(result: Outcome<T>) -> ErrorCode {
    match result {
        Err(Fault::Ast(e)) => e.code(),
        other => panic!("expected the library's error, got {other:?}"),
    }
}

fn is_range<T: std::fmt::Debug>(result: Outcome<T>) -> bool {
    matches!(result, Err(Fault::Range(_)))
}

#[test]
fn each_object_takes_its_role() {
    let frameset = starlink_ast::from_native_string(&lsst_text()).unwrap();
    assert!(matches!(objects::wrap(frameset), Ok(Wrapped::FrameSet(_))));
    let sky = AnyObject::from_frame(&SkyFrame::new(SkySystem::Icrs)).unwrap();
    match objects::wrap(sky) {
        Ok(Wrapped::Frame(frame)) => assert_eq!(frame_class_name(frame.as_ref()), "SkyFrame"),
        other => panic!("expected a Frame, got {other:?}"),
    }
    // A CmpFrame is a Mapping too, and takes the Frame role.
    let cmp = CmpFrame::new(
        Box::new(SkyFrame::new(SkySystem::Icrs)),
        Box::new(BasicFrameBuilder::new(1).build().unwrap()),
    )
    .unwrap();
    match objects::wrap(AnyObject::from_frame(&cmp).unwrap()) {
        Ok(Wrapped::Frame(frame)) => assert_eq!(frame_class_name(frame.as_ref()), "CmpFrame"),
        other => panic!("expected a Frame, got {other:?}"),
    }
    let zoom = AnyObject::from_mapping(&ZoomMap::new(2, 2.5).unwrap()).unwrap();
    match objects::wrap(zoom) {
        Ok(Wrapped::Mapping(mapping)) => {
            assert_eq!(mapping_class_name(mapping.as_ref()), "ZoomMap")
        }
        other => panic!("expected a Mapping, got {other:?}"),
    }
}

#[test]
fn classes_without_a_wrapper_are_unsupported() {
    let circle = CircleBuilder::new(BasicFrameBuilder::new(2).build().unwrap(), vec![0.0, 0.0])
        .unwrap()
        .radius(5.0)
        .build()
        .unwrap();
    let message = unsupported(objects::wrap(AnyObject::from_frame(&circle).unwrap()));
    assert!(message.contains("Circle"), "{message}");
    let message = unsupported(objects::wrap(AnyObject::KeyMap(Box::new(KeyMap::new()))));
    assert!(message.contains("KeyMap"), "{message}");
}

/// A Plot and a Plot3D read from Native text keep their classes, and write
/// the text they were read from.
#[test]
fn wrap_returns_a_plot_and_a_plot3d() {
    let plot = Plot::new(
        &BasicFrameBuilder::new(2).build().unwrap(),
        [0.0, 0.0, 1.0, 1.0],
        [0.0, 0.0, 1.0, 1.0],
    )
    .unwrap();
    let text = objects::to_native(&AnyObject::from_frame(&plot).unwrap(), None, None).unwrap();
    match objects::from_native(&text).unwrap() {
        Wrapped::Plot(read) => {
            let again =
                objects::to_native(&AnyObject::from_frame(&*read).unwrap(), None, None).unwrap();
            assert_eq!(again, text);
        }
        _ => panic!("a Plot is read as a Plot"),
    }
    let plot3d = Plot3D::new(
        &BasicFrameBuilder::new(3).build().unwrap(),
        [0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        [0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
    )
    .unwrap();
    let text = objects::to_native(&AnyObject::from_frame(&plot3d).unwrap(), None, None).unwrap();
    match objects::from_native(&text).unwrap() {
        Wrapped::Plot3D(read) => {
            let again =
                objects::to_native(&AnyObject::from_frame(&*read).unwrap(), None, None).unwrap();
            assert_eq!(again, text);
        }
        _ => panic!("a Plot3D is read as a Plot3D"),
    }
}

#[test]
fn native_text_reads_and_writes_as_a_native_channel_does() {
    let text = lsst_text();
    let Wrapped::FrameSet(frameset) = objects::from_native(&text).unwrap() else {
        panic!("lsst.ast holds a FrameSet");
    };
    let object = objects::frame_to_any(&*frameset).unwrap();
    let settings = [
        (Some(true), Some(0)),
        (Some(false), Some(-1)),
        (Some(false), Some(1)),
        (None, None),
        (None, Some(1)),
        (Some(false), None),
    ];
    for (comment, full) in settings {
        let mut channel = NativeChannel::with_string_sink();
        if let Some(comment) = comment {
            channel.config_mut().set_comment(comment);
        }
        if let Some(full) = full {
            channel.config_mut().set_full(full.into());
        }
        channel.write(&object).unwrap();
        assert_eq!(
            objects::to_native(&object, comment, full).unwrap(),
            channel.into_string(),
            "Comment={comment:?} Full={full:?}"
        );
    }
}

#[test]
fn is_a_follows_the_class_tree() {
    assert!(objects::is_a("DSBSpecFrame", "SpecFrame").unwrap());
    assert!(!objects::is_a("SkyFrame", "Mapping").unwrap());
    assert!(objects::is_a("FrameSet", "Mapping").unwrap());
    assert!(is_range(objects::is_a("SkyFrame", "skyframe")));
}

#[test]
fn frame_constructors_apply_their_options() {
    let mut sky = objects::sky_frame("System=Galactic").unwrap();
    assert_eq!(sky.get_attribute("System").unwrap(), "GALACTIC");
    let mut sky = objects::sky_frame("").unwrap();
    assert!(!sky.test_attribute("System").unwrap());
    assert_eq!(sky.get_attribute("System").unwrap(), "ICRS");
    assert_eq!(ast_code(objects::sky_frame("Nonsense=1")), ErrorCode::Badat);
    let spec = objects::spec_frame("Unit=Angstrom").unwrap();
    assert_eq!(frame_class_name(spec.as_ref()), "SpecFrame");
    assert!(!spec.test_attribute("System").unwrap());
    let time = objects::time_frame("").unwrap();
    assert_eq!(frame_class_name(time.as_ref()), "TimeFrame");
    assert!(!time.test_attribute("System").unwrap());
    let mut basic = objects::new_frame(3.0, "Title=Pixels").unwrap();
    assert_eq!(basic.naxes(), 3);
    assert_eq!(basic.get_attribute("Title").unwrap(), "Pixels");
    let sky = objects::sky_frame("").unwrap();
    let mut both = objects::cmp_frame(sky.as_ref(), spec.as_ref(), "Domain=CUBE").unwrap();
    assert_eq!(frame_class_name(both.as_ref()), "CmpFrame");
    assert_eq!(both.naxes(), 3);
    assert_eq!(both.get_attribute("Domain").unwrap(), "CUBE");
    let dsb = objects::dsb_spec_frame("SideBand=LO").unwrap();
    assert_eq!(frame_class_name(dsb.as_ref()), "DSBSpecFrame");
}

#[test]
fn flux_constructors_build_their_classes_and_refuse_others() {
    let hertz = objects::spec_frame("System=FREQ,Unit=Hz").unwrap();
    let mut flux = objects::flux_frame(Some(6e14), Some(hertz.as_ref()), "System=FLXDNW").unwrap();
    assert_eq!(frame_class_name(flux.as_ref()), "FluxFrame");
    assert_eq!(flux.get_attribute("SpecVal").unwrap(), "600000000000000");
    assert_eq!(flux.get_attribute("System").unwrap(), "FLXDNW");
    for unknown in [None, Some(f64::NAN)] {
        let mut flux = objects::flux_frame(unknown, None, "").unwrap();
        assert_eq!(flux.get_attribute("SpecVal").unwrap(), "<bad>");
        assert!(!flux.test_attribute("System").unwrap());
    }

    let mut both =
        objects::spec_flux_frame(hertz.as_ref(), flux.as_ref(), "Domain=SPECTRUM").unwrap();
    assert_eq!(frame_class_name(both.as_ref()), "SpecFluxFrame");
    assert_eq!(both.get_attribute("Domain").unwrap(), "SPECTRUM");
    assert_eq!(both.get_attribute("System(2)").unwrap(), "FLXDNW");

    let dsb = objects::dsb_spec_frame("System=FREQ,SideBand=USB").unwrap();
    let mut flux_dsb = objects::flux_frame(Some(345.0), Some(dsb.as_ref()), "").unwrap();
    assert_eq!(
        flux_dsb.get_attribute("Title").unwrap(),
        "Flux density at = 345 GHz"
    );
    let mut both = objects::spec_flux_frame(dsb.as_ref(), flux.as_ref(), "").unwrap();
    assert_eq!(both.get_attribute("SideBand(1)").unwrap(), "USB");

    let refused = |result: Outcome<Box<dyn Frame>>, message: &str| match result {
        Err(Fault::Type(m)) => assert_eq!(m, message),
        other => panic!("expected a type fault, got {other:?}"),
    };
    refused(
        objects::flux_frame(None, Some(flux.as_ref()), ""),
        "specFrame must be a SpecFrame, not a FluxFrame",
    );
    refused(
        objects::spec_flux_frame(flux.as_ref(), hertz.as_ref(), ""),
        "spec must be a SpecFrame, not a FluxFrame",
    );
    refused(
        objects::spec_flux_frame(hertz.as_ref(), hertz.as_ref(), ""),
        "flux must be a FluxFrame, not a SpecFrame",
    );
}

#[test]
fn mapping_constructors_build_their_classes() {
    let unit = objects::unit_map(3.0).unwrap();
    assert_eq!((unit.nin(), unit.nout()), (3, 3));
    assert_eq!(
        apply(unit.as_ref(), &[1.0, 2.0, 3.0], true),
        [1.0, 2.0, 3.0]
    );
    let shift = objects::shift_map(&[1.0, -2.0]).unwrap();
    assert_eq!((shift.nin(), shift.nout()), (2, 2));
    assert_eq!(apply(shift.as_ref(), &[0.5, 0.5], true), [1.5, -1.5]);
    let zoom = objects::zoom_map(2.0, 2.5).unwrap();
    assert_eq!((zoom.nin(), zoom.nout()), (2, 2));
    assert_eq!(apply(zoom.as_ref(), &[1.0, 2.0], true), [2.5, 5.0]);
    let window = objects::win_map(&[0.0], &[10.0], &[100.0], &[200.0]).unwrap();
    assert_eq!((window.nin(), window.nout()), (1, 1));
    assert_eq!(apply(window.as_ref(), &[5.0], true), [150.0]);
    let matrix = objects::matrix_map(2.0, 3.0, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]).unwrap();
    assert_eq!((matrix.nin(), matrix.nout()), (2, 3));
    assert_eq!(apply(matrix.as_ref(), &[1.0, 1.0], true), [3.0, 7.0, 11.0]);
    assert!(is_range(objects::matrix_map(2.0, 3.0, &[1.0; 5])));
    let diagonal = objects::diagonal_map(&[2.0, 3.0]).unwrap();
    assert_eq!((diagonal.nin(), diagonal.nout()), (2, 2));
    assert_eq!(apply(diagonal.as_ref(), &[1.0, 1.0], true), [2.0, 3.0]);
    let perm = objects::perm_map(&[1.0, 2.0], &[1.0, 2.0, -1.0], &[7.5]).unwrap();
    assert_eq!((perm.nin(), perm.nout()), (2, 3));
    assert_eq!(apply(perm.as_ref(), &[1.0, 2.0], true), [1.0, 2.0, 7.5]);
    let lut = objects::lut_map(&[0.0, 10.0, 20.0], 1.0, 1.0).unwrap();
    assert_eq!((lut.nin(), lut.nout()), (1, 1));
    assert_eq!(apply(lut.as_ref(), &[2.5], true), [15.0]);
    assert_eq!(apply(lut.as_ref(), &[15.0], false), [2.5]);
    let series = objects::series(zoom.as_ref(), shift.as_ref()).unwrap();
    assert_eq!((series.nin(), series.nout()), (2, 2));
    assert_eq!(apply(series.as_ref(), &[1.0, 2.0], true), [3.5, 3.0]);
    let parallel = objects::parallel(zoom.as_ref(), window.as_ref()).unwrap();
    assert_eq!((parallel.nin(), parallel.nout()), (3, 3));
    assert_eq!(
        apply(parallel.as_ref(), &[1.0, 2.0, 5.0], true),
        [2.5, 5.0, 150.0]
    );
}

#[test]
fn a_mapping_combined_with_itself_is_unchanged() {
    let zoom = objects::zoom_map(2.0, 2.5).unwrap();
    let before =
        objects::to_native(&objects::mapping_to_any(zoom.as_ref()).unwrap(), None, None).unwrap();
    let squared = objects::series(zoom.as_ref(), zoom.as_ref()).unwrap();
    assert_eq!(apply(squared.as_ref(), &[1.0, 2.0], true), [6.25, 12.5]);
    let after =
        objects::to_native(&objects::mapping_to_any(zoom.as_ref()).unwrap(), None, None).unwrap();
    assert_eq!(before, after);
    assert_eq!(apply(zoom.as_ref(), &[1.0, 2.0], true), [2.5, 5.0]);
}

#[test]
fn split_and_pick_return_their_parts() {
    let zoom = objects::zoom_map(1.0, 2.5).unwrap();
    let shift = objects::shift_map(&[1.0]).unwrap();
    let parallel = objects::parallel(zoom.as_ref(), shift.as_ref()).unwrap();
    let (out_axes, part) = objects::map_split(parallel.as_ref(), &[2.0])
        .unwrap()
        .unwrap();
    assert_eq!(out_axes, [2]);
    assert_eq!(apply(part.as_ref(), &[4.0], true), [5.0]);
    let sky = objects::sky_frame("").unwrap();
    let (frame, map) = objects::pick_axes(sky.as_ref(), &[2.0]).unwrap();
    assert_eq!(frame.naxes(), 1);
    assert_eq!((map.nin(), map.nout()), (2, 1));
}

#[test]
fn attribute_values_are_written_as_javascript_prints_them() {
    use AttrValue::{Bool, Number, Text};
    // Each expected string is what node prints for the number.
    // The last four are exact ties between two shortest digit strings, where
    // JavaScript takes the one ending in an even digit.
    let cases: [(AttrValue<'_>, &str); 22] = [
        (Number(2020.5), "2020.5"),
        (Number(1e21), "1e+21"),
        (Number(1e20), "100000000000000000000"),
        (Number(123456789012345680000.0), "123456789012345680000"),
        (Number(1e-7), "1e-7"),
        (Number(1e-6), "0.000001"),
        (Number(0.000123), "0.000123"),
        (Number(1.5e300), "1.5e+300"),
        (Number(-2.5e-8), "-2.5e-8"),
        (Number(5e-324), "5e-324"),
        (Number(0.1 + 0.2), "0.30000000000000004"),
        (Number(-0.0), "0"),
        (Number(f64::NAN), "NaN"),
        (Number(f64::INFINITY), "Infinity"),
        (Number(f64::NEG_INFINITY), "-Infinity"),
        (Bool(true), "1"),
        (Bool(false), "0"),
        (Text("J2000"), "J2000"),
        (Number(2f64.powi(-25)), "2.9802322387695312e-8"),
        (
            Number(f64::from_bits(0x4317_9085_685d_83c9)),
            "1658206780088562.2",
        ),
        (
            Number(f64::from_bits(0x42ea_8090_bb0f_6d84)),
            "233115890514796.12",
        ),
        (
            Number(f64::from_bits(0xc30d_eb9e_e957_fc2a)),
            "-1052730259603333.2",
        ),
    ];
    for (value, expected) in cases {
        assert_eq!(objects::attr_text(value), expected);
    }
}

#[test]
fn a_mapping_attribute_is_set_and_read_by_name() {
    let mut zoom = objects::zoom_map(2.0, 2.5).unwrap();
    objects::set_attr(zoom.as_mut(), "Zoom", AttrValue::Number(4.0)).unwrap();
    assert_eq!(zoom.get_attribute("Zoom").unwrap(), "4");
    assert_eq!(apply(zoom.as_ref(), &[1.0, 2.0], true), [4.0, 8.0]);
}

#[test]
fn set_attr_is_one_assignment_whatever_the_text() {
    let mut frame = objects::new_frame(2.0, "").unwrap();
    objects::set_attr(frame.as_mut(), "Title", AttrValue::Text("Sky, Label(2)=y")).unwrap();
    assert_eq!(frame.get_attribute("Title").unwrap(), "Sky, Label(2)=y");
    assert!(!frame.test_attribute("Label(2)").unwrap());
    objects::set_attr(frame.as_mut(), "Title", AttrValue::Text("x, y=1")).unwrap();
    assert_eq!(frame.get_attribute("Title").unwrap(), "x, y=1");
}

/// Numbers that are not whole numbers of an unsigned integer type.
const NOT_COUNTS: [f64; 5] = [1.5, f64::NAN, -1.0, f64::INFINITY, 1e300];

/// Numbers that are not whole numbers of a signed integer type.
const NOT_WHOLE: [f64; 4] = [1.5, f64::NAN, f64::NEG_INFINITY, -1e300];

#[test]
fn a_frame_s_axis_count_is_a_whole_number() {
    for x in NOT_COUNTS {
        assert!(is_range(objects::new_frame(x, "")), "{x}");
    }
}

#[test]
fn a_mapping_s_coordinate_counts_are_whole_numbers() {
    for x in NOT_COUNTS {
        assert!(is_range(objects::unit_map(x)), "unit_map({x})");
        assert!(is_range(objects::zoom_map(x, 2.0)), "zoom_map({x})");
        assert!(is_range(objects::matrix_map(x, 1.0, &[1.0])), "nin {x}");
        assert!(is_range(objects::matrix_map(1.0, x, &[1.0])), "nout {x}");
    }
}

#[test]
fn permmap_entries_are_whole_numbers() {
    for x in NOT_WHOLE {
        assert!(is_range(objects::perm_map(&[x], &[1.0], &[])), "inperm {x}");
        assert!(
            is_range(objects::perm_map(&[1.0], &[x], &[])),
            "outperm {x}"
        );
    }
}

#[test]
fn split_and_pick_axes_are_whole_numbers() {
    let zoom = objects::zoom_map(2.0, 2.5).unwrap();
    let sky = objects::sky_frame("").unwrap();
    for x in NOT_COUNTS {
        assert!(
            is_range(objects::map_split(zoom.as_ref(), &[1.0, x])),
            "{x}"
        );
        assert!(is_range(objects::pick_axes(sky.as_ref(), &[x])), "{x}");
    }
    // An axis index of 0 asks for a default axis, as in the library.
    let (frame, _) = objects::pick_axes(sky.as_ref(), &[0.0, 1.0]).unwrap();
    assert_eq!(frame.naxes(), 2);
}

#[test]
fn an_i32_is_a_whole_number_in_range() {
    assert_eq!(ast_js::whole::to_i32(-1.0, "full").unwrap(), -1);
    assert_eq!(
        ast_js::whole::to_i32(2147483647.0, "full").unwrap(),
        i32::MAX
    );
    for x in [1.5, f64::NAN, 2147483648.0, -2147483649.0, f64::INFINITY] {
        assert!(is_range(ast_js::whole::to_i32(x, "full")), "{x}");
    }
}

#[test]
fn a_frameset_takes_its_options() {
    let frame = objects::new_frame(2.0, "").unwrap();
    let mut frameset = objects::frame_set(frame, "Title=Pixels").unwrap();
    assert_eq!(frameset.nframe(), 1);
    assert_eq!(frameset.get_attribute("Title").unwrap(), "Pixels");
    let frame = objects::new_frame(2.0, "").unwrap();
    assert_eq!(
        ast_code(objects::frame_set(frame, "Nonsense=1")),
        ErrorCode::Badat
    );
}
