// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The 3-D graphics backend `LogGrf3d`, checked against the expectations of
//! the C library's `ast_tester/testgrf3dlog.c`.
//!
//! The text boxes, attributes, capabilities, character heights and call log
//! are ported from its `test_txext`, `test_attr_cap_qch` and
//! `test_line_mark_text`, each box value compared within 1e-6 as C's
//! `expect_near` compares it and each log line compared exactly.
//!
//! Three further C checks are not ported, because the typed interface cannot
//! carry what they check: C's unknown attribute code (`astG3DAttr( 99, ... )`
//! has no counterpart, since `GrfAttr` has no such value); C's `NULL` text in
//! `astG3DTxExt` (a `&str` is never null); and C's check that the 2-D and 3-D
//! attribute tables stay separate (`astGAttr` untouched by `astG3DAttr`),
//! since the port's 2-D and 3-D backends are separate values.
//!
//! One more part of the C test is not expressed: C's `NULL`, empty and
//! one-character justification strings (logged as `??` and `B?`, measured as
//! `C`) cannot reach a backend through the typed `Justification`, so
//! `test_short_just` is not ported. `VJust::Bottom` is logged as `M` and
//! measured as `C`, which is what C does with `M`. C's SVG tests wait for the
//! SVG backend.

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::error::ErrorCode;
use starlink_ast::grf::{
    Grf3d, GrfAttr, GrfCap, GrfPrimitive, HJust, Justification, LogGrf3d, TextBox3d, VJust,
};

const UP: [f32; 3] = [0.0, 1.0, 0.0];
const NORM: [f32; 3] = [0.0, 0.0, 1.0];
const ORIGIN: [f32; 3] = [0.0, 0.0, 0.0];

const BL_BOX: [[f32; 3]; 5] = [
    [0.0, -0.004, 0.0],
    [0.028, -0.004, 0.0],
    [0.028, 0.020, 0.0],
    [0.0, 0.020, 0.0],
    [0.0, 0.0, 0.0],
];

fn just(v: VJust, h: HJust) -> Justification {
    Justification::new(v, h)
}

fn near(got: f32, want: f32, what: &str) {
    assert!(
        (f64::from(got) - f64::from(want)).abs() <= 1e-6,
        "{what}: got {got}, want {want}"
    );
}

/// Compare the four corners, then the left end of the baseline.
fn box_near(got: &TextBox3d, want: [[f32; 3]; 5], what: &str) {
    for (i, w) in want.iter().take(4).enumerate() {
        near(got.x[i], w[0], &format!("{what} corner {i} x"));
        near(got.y[i], w[1], &format!("{what} corner {i} y"));
        near(got.z[i], w[2], &format!("{what} corner {i} z"));
    }
    near(got.baseline[0], want[4][0], &format!("{what} bl x"));
    near(got.baseline[1], want[4][1], &format!("{what} bl y"));
    near(got.baseline[2], want[4][2], &format!("{what} bl z"));
}

fn extent(
    grf: &mut LogGrf3d<Vec<u8>>,
    reference: [f32; 3],
    j: Justification,
    up: [f32; 3],
    norm: [f32; 3],
) -> TextBox3d {
    grf.text_extent("ab", reference, j, up, norm).unwrap()
}

fn log_of(grf: LogGrf3d<Vec<u8>>) -> String {
    String::from_utf8(grf.finish().unwrap()).unwrap()
}

#[test]
fn text_box_bl_puts_the_reference_at_the_left_end_of_the_baseline() {
    let mut grf = LogGrf3d::new(Vec::new());
    let bx = extent(
        &mut grf,
        ORIGIN,
        just(VJust::Baseline, HJust::Left),
        UP,
        NORM,
    );
    box_near(&bx, BL_BOX, "BL");
}

#[test]
fn text_box_cc_and_mc_center_the_box() {
    let want = [
        [-0.014, -0.014, 0.0],
        [0.014, -0.014, 0.0],
        [0.014, 0.010, 0.0],
        [-0.014, 0.010, 0.0],
        [-0.014, -0.010, 0.0],
    ];
    let mut grf = LogGrf3d::new(Vec::new());
    let cc = extent(
        &mut grf,
        ORIGIN,
        just(VJust::Centre, HJust::Centre),
        UP,
        NORM,
    );
    box_near(&cc, want, "CC");
    let mc = extent(
        &mut grf,
        ORIGIN,
        just(VJust::Bottom, HJust::Centre),
        UP,
        NORM,
    );
    box_near(&mc, want, "MC");
}

#[test]
fn text_box_tr_tl_br_put_the_reference_at_a_corner() {
    let mut grf = LogGrf3d::new(Vec::new());
    let tr = extent(&mut grf, ORIGIN, just(VJust::Top, HJust::Right), UP, NORM);
    box_near(
        &tr,
        [
            [-0.028, -0.024, 0.0],
            [0.0, -0.024, 0.0],
            [0.0, 0.0, 0.0],
            [-0.028, 0.0, 0.0],
            [-0.028, -0.020, 0.0],
        ],
        "TR",
    );
    let tl = extent(&mut grf, ORIGIN, just(VJust::Top, HJust::Left), UP, NORM);
    box_near(
        &tl,
        [
            [0.0, -0.024, 0.0],
            [0.028, -0.024, 0.0],
            [0.028, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.0, -0.020, 0.0],
        ],
        "TL",
    );
    let br = extent(
        &mut grf,
        ORIGIN,
        just(VJust::Baseline, HJust::Right),
        UP,
        NORM,
    );
    box_near(
        &br,
        [
            [-0.028, -0.004, 0.0],
            [0.0, -0.004, 0.0],
            [0.0, 0.020, 0.0],
            [-0.028, 0.020, 0.0],
            [-0.028, 0.0, 0.0],
        ],
        "BR",
    );
}

#[test]
fn text_box_follows_the_reference_point_and_the_text_plane() {
    let bl = just(VJust::Baseline, HJust::Left);
    let mut grf = LogGrf3d::new(Vec::new());

    let offset = extent(&mut grf, [1.0, 2.0, 3.0], bl, UP, NORM);
    box_near(
        &offset,
        [
            [1.0, 1.996, 3.0],
            [1.028, 1.996, 3.0],
            [1.028, 2.020, 3.0],
            [1.0, 2.020, 3.0],
            [1.0, 2.0, 3.0],
        ],
        "offset reference",
    );

    // An up vector out of the text plane is projected onto it.
    let tilted = extent(&mut grf, ORIGIN, bl, [0.0, 1.0, 1.0], NORM);
    box_near(&tilted, BL_BOX, "tilted up");

    // Seen from the other side, the text runs the other way.
    let reversed = extent(&mut grf, ORIGIN, bl, UP, [0.0, 0.0, -1.0]);
    box_near(
        &reversed,
        [
            [0.0, -0.004, 0.0],
            [-0.028, -0.004, 0.0],
            [-0.028, 0.020, 0.0],
            [0.0, 0.020, 0.0],
            [0.0, 0.0, 0.0],
        ],
        "reversed normal",
    );

    // Neither vector need be a unit vector.
    let side = extent(&mut grf, ORIGIN, bl, [0.0, 0.0, 2.0], [5.0, 0.0, 0.0]);
    box_near(
        &side,
        [
            [0.0, 0.0, -0.004],
            [0.0, 0.028, -0.004],
            [0.0, 0.028, 0.020],
            [0.0, 0.0, 0.020],
            [0.0, 0.0, 0.0],
        ],
        "x normal, z up",
    );
}

#[test]
fn text_size_scales_the_box_and_the_character_height() {
    let mut grf = LogGrf3d::new(Vec::new());
    let old = grf
        .attr(GrfAttr::Size, Some(2.0), GrfPrimitive::Text)
        .unwrap();
    assert_eq!(old, 1.0);
    let bx = extent(
        &mut grf,
        ORIGIN,
        just(VJust::Baseline, HJust::Left),
        UP,
        NORM,
    );
    box_near(
        &bx,
        [
            [0.0, -0.008, 0.0],
            [0.056, -0.008, 0.0],
            [0.056, 0.040, 0.0],
            [0.0, 0.040, 0.0],
            [0.0, 0.0, 0.0],
        ],
        "size 2",
    );
    near(grf.char_height().unwrap(), 0.04, "size 2 height");

    // A size of zero or less counts as 1.
    grf.attr(GrfAttr::Size, Some(0.0), GrfPrimitive::Text)
        .unwrap();
    near(grf.char_height().unwrap(), 0.02, "size 0 height");
    grf.attr(GrfAttr::Size, Some(-1.0), GrfPrimitive::Text)
        .unwrap();
    near(grf.char_height().unwrap(), 0.02, "size -1 height");
}

#[test]
fn scale_sets_the_world_units_per_millimeter() {
    let mut grf = LogGrf3d::new(Vec::new());
    near(grf.char_height().unwrap(), 0.02, "default scale");
    grf.set_scale(100.0);
    near(grf.char_height().unwrap(), 0.04, "scale 100");
    assert_eq!(grf.scale(), 100.0);
}

#[test]
fn text_extent_refuses_a_zero_normal_and_a_parallel_up() {
    let bl = just(VJust::Baseline, HJust::Left);
    let mut grf = LogGrf3d::new(Vec::new());

    let err = grf
        .text_extent("ab", ORIGIN, bl, UP, [0.0, 0.0, 0.0])
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::Grfer);
    assert_eq!(
        err.message(),
        "astG3DTxExt: Zero length normal vector supplied."
    );

    let err = grf.text_extent("ab", ORIGIN, bl, NORM, NORM).unwrap_err();
    assert_eq!(err.code(), ErrorCode::Grfer);
    assert_eq!(
        err.message(),
        "astG3DTxExt: Zero length up-vector supplied (or the up-vector is parallel \
         to the normal vector)."
    );
}

#[test]
fn empty_text_has_an_all_zero_box() {
    let mut grf = LogGrf3d::new(Vec::new());
    let bx = grf
        .text_extent("", ORIGIN, just(VJust::Baseline, HJust::Left), UP, NORM)
        .unwrap();
    assert_eq!(
        bx,
        TextBox3d {
            x: [0.0; 4],
            y: [0.0; 4],
            z: [0.0; 4],
            baseline: [0.0; 3],
        }
    );
}

#[test]
fn attr_keeps_c_s_contract() {
    let mut grf = LogGrf3d::new(Vec::new());
    assert_eq!(
        grf.attr(GrfAttr::Colour, Some(3.0), GrfPrimitive::Line)
            .unwrap(),
        1.0
    );
    assert_eq!(
        grf.attr(GrfAttr::Colour, None, GrfPrimitive::Line).unwrap(),
        3.0
    );
    assert_eq!(
        grf.attr(GrfAttr::Width, Some(BAD_VALUE), GrfPrimitive::Mark)
            .unwrap(),
        1.0
    );
    assert_eq!(
        grf.attr(GrfAttr::Width, None, GrfPrimitive::Mark).unwrap(),
        1.0
    );
    for cap in [
        GrfCap::Escapes,
        GrfCap::MJust,
        GrfCap::Scales,
        GrfCap::Unicode,
    ] {
        assert!(!grf.cap(cap, 1), "{cap:?}");
    }
}

#[test]
fn log_lines_match_testgrf3dlog() {
    // test_attr_cap_qch.
    let mut grf = LogGrf3d::new(Vec::new());
    grf.attr(GrfAttr::Colour, Some(3.0), GrfPrimitive::Line)
        .unwrap();
    grf.attr(GrfAttr::Colour, None, GrfPrimitive::Line).unwrap();
    grf.attr(GrfAttr::Size, Some(2.0), GrfPrimitive::Text)
        .unwrap();
    grf.char_height().unwrap();
    grf.set_scale(100.0);
    grf.char_height().unwrap();
    grf.set_scale(200.0);
    for cap in [GrfCap::Escapes, GrfCap::MJust, GrfCap::Scales] {
        grf.cap(cap, 1);
    }
    grf.flush().unwrap();
    let mut log = log_of(grf);

    // test_line_mark_text and the BL case of test_txext, on a backend at
    // its defaults as C's re-initialized module is.
    let mut grf = LogGrf3d::new(Vec::new());
    let x = [0.0, 1.0, 0.5];
    let y = [0.0, 0.5, 0.5];
    let z = [0.0, 0.25, 0.125];
    grf.line(&x, &y, &z).unwrap();
    grf.mark(&x[..2], &y[..2], &z[..2], 2, NORM).unwrap();
    grf.text(
        "hi",
        [0.1, 0.2, 0.3],
        just(VJust::Centre, HJust::Centre),
        UP,
        NORM,
    )
    .unwrap();
    let bl = just(VJust::Baseline, HJust::Left);
    grf.text_extent("ab", ORIGIN, bl, UP, NORM).unwrap();
    grf.text_extent("", ORIGIN, bl, UP, NORM).unwrap();
    log.push_str(&log_of(grf));

    let want = [
        "G3DAttr COLOUR=3.0000 prim=LINE",
        "G3DAttr SIZE=2.0000 prim=TEXT",
        "G3DQch ch=0.040000",
        "G3DQch ch=0.080000",
        "G3DFlush",
        "G3DLine n=3 (0.000,0.000,0.000) (1.000,0.500,0.250) (0.500,0.500,0.125)",
        "G3DMark type=2 norm=(0.000,0.000,1.000) n=2 (0.000,0.000,0.000) (1.000,0.500,0.250)",
        "G3DText \"hi\" ref=(0.100,0.200,0.300) just=CC up=(0.000,1.000,0.000) \
         norm=(0.000,0.000,1.000)",
        "G3DTxExt \"ab\" ref=(0.000,0.000,0.000) just=BL \
         box=(0.000,-0.004,0.000)-(0.028,-0.004,0.000)-(0.028,0.020,0.000)-\
         (0.000,0.020,0.000) bl=(0.000,0.000,0.000)",
        "G3DTxExt \"\" ref=(0.000,0.000,0.000) just=BL \
         box=(0.000,0.000,0.000)-(0.000,0.000,0.000)-(0.000,0.000,0.000)-\
         (0.000,0.000,0.000) bl=(0.000,0.000,0.000)",
    ];
    let got: Vec<&str> = log.lines().collect();
    for (i, (g, w)) in got.iter().zip(want.iter()).enumerate() {
        assert_eq!(g, w, "log line {}", i + 1);
    }
    assert_eq!(got.len(), want.len(), "log line count");
    assert!(log.ends_with('\n'), "the log ends with a newline");
}

#[test]
fn a_failed_text_extent_logs_nothing() {
    let mut grf = LogGrf3d::new(Vec::new());
    grf.text_extent(
        "ab",
        ORIGIN,
        just(VJust::Baseline, HJust::Left),
        UP,
        [0.0, 0.0, 0.0],
    )
    .unwrap_err();
    assert_eq!(log_of(grf), "");
}
