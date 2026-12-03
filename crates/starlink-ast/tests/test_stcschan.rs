// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! `StcsChan`: reading and writing STC-S descriptions.
//!
//! C ancestor: `reference/starlink-ast/ast_tester/teststcschan.c`.
//!
//! Divergences from the C test:
//! - Each document is read through its own channel, made by [`read_doc`],
//!   where C reuses one channel and its source callback.
//! - C compares the Native dump of the PROPS KeyMap of `doc3`, read with
//!   StcsArea, StcsCoords and StcsProps all set, with
//!   `stcschan-test1-doc3-props.ast` as text; the comparison here dumps the
//!   KeyMap read with StcsProps alone, which is the same KeyMap, and also
//!   checks the entries the C library was seen to return for `doc3`.
//! - Each write goes through its own channel too, made by [`write_obj`] with
//!   the Indent and StcsLength C's channel has at that point.
//! - C's sink strips trailing blanks from each line before comparing it, so
//!   [`write_obj`] does the same.

use starlink_ast::error::AstResult;
use starlink_ast::{AnyObject, Channel, StcsChan};

// The five demonstration programs, built here as modules so that `demos`
// can call their `run` functions; each is also an example program.
#[allow(dead_code)]
#[path = "../examples/stcschan_demo1.rs"]
mod stcschan_demo1;
#[allow(dead_code)]
#[path = "../examples/stcschan_demo2.rs"]
mod stcschan_demo2;
#[allow(dead_code)]
#[path = "../examples/stcschan_demo3.rs"]
mod stcschan_demo3;
#[allow(dead_code)]
#[path = "../examples/stcschan_demo4.rs"]
mod stcschan_demo4;
#[allow(dead_code)]
#[path = "../examples/stcschan_demo5.rs"]
mod stcschan_demo5;

/// Read `text` through a StcsChan with ReportLevel 3, as the C test makes its
/// channel, and the given StcsArea, StcsCoords and StcsProps, returning what
/// the read gave and the warnings it left.
pub(crate) fn read_doc(
    text: &str,
    area: bool,
    coords: bool,
    props: bool,
) -> (AstResult<Option<AnyObject>>, Vec<String>) {
    let mut chan = StcsChan::from_string(text);
    chan.config_mut().set_report_level(3);
    chan.set_stcs_area(area);
    chan.set_stcs_coords(coords);
    chan.set_stcs_props(props);
    let result = chan.read();
    let warnings = chan.warning_texts().to_vec();
    (result, warnings)
}

/// Write `obj` through a StcsChan with ReportLevel 3, as the C test makes
/// its channel, and the given Indent and StcsLength, returning what the write
/// gave, the lines written with trailing blanks removed, as the C test's sink
/// removes them, and the warnings the write left.
pub(crate) fn write_obj(
    obj: &AnyObject,
    indent: i32,
    stcs_length: Option<i32>,
) -> (AstResult<usize>, Vec<String>, Vec<String>) {
    let mut chan = StcsChan::with_string_sink();
    chan.config_mut().set_report_level(3);
    chan.config_mut().set_indent(indent);
    if let Some(len) = stcs_length {
        chan.set_stcs_length(len);
    }
    let result = chan.write(obj);
    let warnings = chan.warning_texts().to_vec();
    let lines = chan
        .into_string()
        .lines()
        .map(|line| line.trim_end_matches(' ').to_owned())
        .collect();
    (result, lines, warnings)
}

/// The C test's `assertd`: `val` and `sb` agree to a relative 0.5e-8.
fn assertd(name: &str, val: f64, sb: f64) {
    assert!(
        (val - sb).abs() <= (0.5e-8 * (val + sb)).abs(),
        "{name} ({val:.15e}) should be {sb:.15e}."
    );
}

/// The C test's `asserta`: `val` with trailing spaces removed is `sb`.
fn asserta(name: &str, val: &str, sb: &str) {
    assert_eq!(val.trim_end_matches(' '), sb, "{name} should be \"{sb}\".");
}

/// The path of a fixture under `tests/fixtures/programs/teststcschan/`.
fn fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/programs/teststcschan")
        .join(name)
}

/// The object in the fixture `name`.
fn read_fixture(name: &str) -> AnyObject {
    let text = std::fs::read_to_string(fixture(name)).expect("fixture is readable");
    super::common::from_native_string(&text).expect("fixture loads")
}

// The documents of the C test, one string per C array, its lines joined by
// newlines.

const DOC1: &str = "StartTime 1900-01-01 Circle ICRS 148.9 69.1 2.0 fred\n\
SpectralInterval 4000 7000 unit Angstrom";

const DOC2: &str = "StartTime 1900-01-01 Circle ICRS 148.9 69.1 2.0 \n\
SpeCtralInterval 4000 7000 unit Angstrom";

const DOC3: &str = "TimeInterVal TT GEoCENTER\n\
1996-01-01T00:00:00 1996-01-01T00:30:00\n\
Time MJD 50814.0 Error 1.2\n\
Resolution 0.8 PixSize 1024.0\n\
Circle ICRS GEOCENTER 179.0 -11.5 0.5\n\
Position 179.0 -11.5 Error 0.000889\n\
Resolution 0.001778 Size 0.000333 0.000278\n\
PixSIZE 0.000083 0.000083\n\
Spectral BARYCENTER 1420.4 unit MHz\n\
Resolution 10.0\n\
RedshiftInterval BARYCENTER VELOCITY OPTICAL\n\
200.0 2300.0 Redshift 300.0\n\
Resolution 0.7 PixSize 0.3";

const DOC4: &str = "TimeInterval TT GEOCENTER\n\
1996-01-01T00:00:00 1996-01-01T00:30:00\n\
Time mjd 50814.0 ERROR 1.2\n\
Resolution 0.8 PixSize 1024.0\n\
Spectral barycenter 1420.4 UNIT MHz\n\
Resolution 10.0";

const DOC5: &str = "tIMEiNTERVAL tt geocenter\n\
1996-01-01T00:00:00 1996-01-01T00:30:00\n\
Time MJD 50814.0 Error 1.2\n\
Resolution 0.8 PixSize 1024.0\n\
\x20\n\
Union ICRS GEOCENTER\n\
\x20     (Circle 180 10 20\n\
\x20      Circle 190 10 20\n\
\x20      Intersection (\n\
\x20         cIRCLE 120 -10 20 dIFFERENCE \n\
\x20         ( Circle 130 -10 20 \n\
\x20           Circle 115 -10 10 \n\
\x20         )\n\
\x20         Not (Circle 118 -8 3)\n\
\x20      )\n\
\x20     )\n\
Position 179.0 -11.5 Error 0.000889\n\
Resolution 0.001778 Size 0.000333 0.000278\n\
PixSize 0.000083 0.000083\n\
Spectral BARYCENTER 1420.4 unit MHz\n\
rESOLUTION 10.0\n\
rEDSHIFTiNTERVAL barycenter velocity optical\n\
200.0 2300.0 rEDSHIFT 300.0\n\
Resolution 0.7 PixSize 0.3";

const DOC6: &str = "Union ICRS TOPOCENTER (\n\
\x20  Circle 180 10 20\n\
\x20  Circle 190 10 20\n\
\x20  Intersection (\n\
\x20     Circle 120 -10 20\n\
\x20     Difference (\n\
\x20        Circle 130 -10 20\n\
\x20        Circle 125 -10 2\n\
\x20     )\n\
\x20     Not ( Circle 118 -8 3 )\n\
\x20  )\n\
\x20  Box 165 -30 30 60\n\
)";

const DOC8: &str = "PositionInterval ICRS 10 20 30 40";

const DOC9: &str = "PositionInterval fillfactor 0.5 ICRS GEOCENTER 10 20 30 40";

const DOC10: &str = "AllSky ICRS";

const DOC11: &str = "AllSky fillfactor 0.5 ICRS";

const DOC12: &str = "Union ICRS ( AllSky Circle 10 20 1 )";

const DOC13: &str = "Circle ICRS 10 20 1 unit m";

const DOC14: &str = "PositionInterval ICRS 10 20 30 40 unit m";

const DOC15: &str = "Circle ICRS 10 20 1 unit arcsec";

const DOC16: &str = "TimeInterval TT 1996-01-01T00:00:00 1996-01-01T00:30:00 AllSky ICRS";

/// One degree in radians, C's `AST__DD2R`.
const DD2R: f64 = 0.017453292519943295;

mod attributes {
    use starlink_ast::StcsChan;
    use starlink_ast::channel::Channel;

    #[test]
    fn defaults_match_the_c_class() {
        let chan = StcsChan::new();
        assert!(chan.stcs_area());
        assert!(!chan.stcs_coords());
        assert!(!chan.stcs_props());
        assert_eq!(chan.stcs_length(), 70);
        assert_eq!(chan.config().indent(), 0);
        assert!(
            !chan.test_stcs_area()
                && !chan.test_stcs_coords()
                && !chan.test_stcs_props()
                && !chan.test_stcs_length()
        );
        assert!(chan.warnings().is_none());
    }

    #[test]
    fn string_constructors_keep_the_default_indent() {
        assert_eq!(StcsChan::from_string("").config().indent(), 0);
        assert_eq!(StcsChan::with_string_sink().config().indent(), 0);
    }

    #[test]
    fn set_test_clear_cycle() {
        let mut chan = StcsChan::new();

        chan.set_stcs_area(false);
        assert!(chan.test_stcs_area());
        assert!(!chan.stcs_area());
        chan.clear_stcs_area();
        assert!(!chan.test_stcs_area());
        assert!(chan.stcs_area());

        chan.set_stcs_coords(true);
        assert!(chan.test_stcs_coords());
        assert!(chan.stcs_coords());
        chan.clear_stcs_coords();
        assert!(!chan.test_stcs_coords());
        assert!(!chan.stcs_coords());

        chan.set_stcs_props(true);
        assert!(chan.test_stcs_props());
        assert!(chan.stcs_props());
        chan.clear_stcs_props();
        assert!(!chan.test_stcs_props());
        assert!(!chan.stcs_props());

        chan.set_stcs_length(40);
        assert!(chan.test_stcs_length());
        assert_eq!(chan.stcs_length(), 40);
        chan.clear_stcs_length();
        assert!(!chan.test_stcs_length());
        assert_eq!(chan.stcs_length(), 70);
    }

    #[test]
    fn negative_length_is_stored_as_zero() {
        let mut chan = StcsChan::new();
        chan.set_stcs_length(-5);
        assert_eq!(chan.stcs_length(), 0);
        assert!(chan.test_stcs_length());
    }

    #[test]
    fn string_sink_round_trips_the_channel() {
        let chan = StcsChan::with_string_sink();
        assert_eq!(chan.into_string(), "");
    }
}

// C: teststcschan.c `test1`.
mod test1 {
    use super::{
        DOC1, DOC2, DOC3, DOC4, DOC5, DOC6, asserta, assertd, fixture, read_doc, read_fixture,
        write_obj,
    };
    use starlink_ast::AnyObject;
    use starlink_ast::constants::BAD_VALUE;
    use starlink_ast::error::ErrorCode;
    use starlink_ast::frames::Frame;
    use starlink_ast::regions::Region;

    #[test]
    fn doc1_fred_is_ast_badin() {
        let (result, _) = read_doc(DOC1, true, false, false);
        assert_eq!(result.unwrap_err().code(), ErrorCode::Badin);
    }

    #[test]
    fn doc2_misspelt_keyword_gives_four_warnings_and_a_four_axis_prism() {
        let (result, warnings) = read_doc(DOC2, true, false, false);
        assert_eq!(warnings.len(), 4, "{warnings:?}");
        let Some(AnyObject::Prism(mut obj)) = result.unwrap() else {
            panic!("doc2 does not read as a Prism");
        };
        assert_eq!(obj.naxes(), 4);
        asserta(
            "Label(1)",
            &obj.label(1).unwrap(),
            "Modified Julian Date offset from 1900-01-01",
        );
        asserta("Label(2)", &obj.label(2).unwrap(), "Right ascension");
        asserta("Label(3)", &obj.label(3).unwrap(), "Declination");
        asserta("Label(4)", &obj.label(4).unwrap(), "Wavelength");
        asserta("Unit(1)", &obj.unit(1).unwrap(), "d");
        asserta("Unit(4)", &obj.unit(4).unwrap(), "Angstrom");

        let (lbnd, ubnd) = obj.get_region_bounds().unwrap();
        obj.set_format_str(1, "iso.2").unwrap();
        assertd("Time upper bounds", ubnd[0], f64::MAX);
        assert_eq!(obj.format(1, lbnd[0]).unwrap(), "1900-01-01 00:00:00.00");
        assertd("RA lower bound", lbnd[1], 2.50080939227851);
        assertd("RA upper bound", ubnd[1], 2.6967811201606);
        assertd("Dec lower bound", lbnd[2], 1.171115928088195);
        assertd("Dec upper bound", ubnd[2], 1.24091013301998);
        assertd("Wavelength lower bound", lbnd[3], 4000.0);
        assertd("Wavelength upper bound", ubnd[3], 7000.0);
    }

    #[test]
    fn doc3_area_equals_the_c_fixture() {
        let (result, _) = read_doc(DOC3, true, false, false);
        let obj = result.unwrap().expect("doc3 reads an object");
        let sb = read_fixture("stcschan-test1-doc3.ast");
        assert!(
            obj.as_mapping().unwrap().equal(sb.as_mapping().unwrap()),
            "Object read from doc3 is not equal to the object read from \
             stcschan-test1-doc3.ast."
        );
    }

    #[test]
    fn doc3_props_keymap_is_the_keymap_c_reads() {
        let (result, _) = read_doc(DOC3, false, false, true);
        let Some(AnyObject::KeyMap(props)) = result.unwrap() else {
            panic!("doc3 PROPS is not a KeyMap");
        };
        // C's astEqual on a KeyMap compares the class alone, so the dump
        // text is compared, as C's test compares it.
        let dump = super::super::common::native_dump(&AnyObject::KeyMap(props.clone()))
            .expect("the KeyMap dumps");
        let want = std::fs::read_to_string(fixture("stcschan-test1-doc3-props.ast"))
            .expect("fixture is readable");
        assert_eq!(
            dump, want,
            "the dump of doc3's PROPS differs from stcschan-test1-doc3-props.ast"
        );

        // What the C library returns for doc3 (an oracle probe of
        // `astRead` with StcsProps alone set): the words as written, the
        // numeric `D*` and `MJD*` entries, and the KeyError the space
        // sub-phrase is left with.
        let sub = |key: &str| match props.get_0a(key).unwrap() {
            Some(Some(AnyObject::KeyMap(km))) => *km,
            _ => panic!("no {key} KeyMap"),
        };
        let time = sub("TIME_PROPS");
        assert_eq!(time.get_0c("ID").unwrap().as_deref(), Some("TimeInterVal"));
        assert_eq!(time.get_0c("REFPOS").unwrap().as_deref(), Some("GEoCENTER"));
        assert_eq!(time.get_0d("MJDSTART").unwrap(), Some(50083.0));
        assert_eq!(time.get_0d("MJDTIME").unwrap(), Some(50814.0));
        assert_eq!(time.get_1d("DERROR").unwrap(), Some(vec![1.2]));
        let space = sub("SPACE_PROPS");
        assert!(space.test_key_error() && !space.key_error());
        assert_eq!(space.get_1d("DPOSITION").unwrap(), Some(vec![179.0, -11.5]));
        assert_eq!(space.get_1d("DCENTRE").unwrap(), Some(vec![179.0, -11.5]));
        let spectral = sub("SPECTRAL_PROPS");
        assert!(!spectral.test_key_error());
        assert_eq!(spectral.get_1d("DRESOLUTION").unwrap(), Some(vec![10.0]));
        let redshift = sub("REDSHIFT_PROPS");
        assert_eq!(redshift.get_1d("DPIXSIZE").unwrap(), Some(vec![0.3]));
        assert_eq!(
            redshift.get_0c("ID").unwrap().as_deref(),
            Some("RedshiftInterval")
        );
    }

    #[test]
    fn doc3_all_three_gives_an_area_coords_props_keymap() {
        let (result, _) = read_doc(DOC3, true, true, true);
        let Some(AnyObject::KeyMap(km)) = result.unwrap() else {
            panic!("doc3 with all three does not read as a KeyMap");
        };
        assert!(km.map_has_key("PROPS").unwrap(), "Has PROPS entry");
        assert!(km.map_has_key("COORDS").unwrap(), "Has COORDS entry");
        let Some(Some(area)) = km.get_0a("AREA").unwrap() else {
            panic!("No AREA entry found");
        };
        assert!(matches!(area, AnyObject::Prism(_)));
        let sb = read_fixture("stcschan-test1-doc3.ast");
        assert!(
            area.as_mapping().unwrap().equal(sb.as_mapping().unwrap()),
            "AREA read from doc3 is not equal to the object read from \
             stcschan-test1-doc3.ast"
        );
        // The coordinates of the four sub-phrases are PointLists, whose Prism
        // is not simplified further, as C's is not.
        assert!(matches!(
            km.get_0a("COORDS").unwrap(),
            Some(Some(AnyObject::Prism(_)))
        ));
        assert!(matches!(
            km.get_0a("PROPS").unwrap(),
            Some(Some(AnyObject::KeyMap(_)))
        ));
    }

    #[test]
    fn doc4_time_and_spectral_only() {
        // C reads doc4 first and checks nothing but that the read leaves no
        // error, which the doc1 check that follows would report.
        let (result, _) = read_doc(DOC4, true, false, false);
        assert!(result.unwrap().is_some());
    }

    #[test]
    fn doc5_writes_back_as_the_eighteen_lines_at_indent_one() {
        // C reads doc5 with StcsArea, StcsCoords and StcsProps all set, and
        // writes the KeyMap it reads back with Indent 1.
        let (result, _) = read_doc(DOC5, true, true, true);
        let obj = result.unwrap().expect("doc5 reads an object");
        let (nobj, lines, _) = write_obj(&obj, 1, None);
        assert_eq!(nobj.unwrap(), 1, "N obj");
        assert_eq!(
            lines,
            [
                "TimeInterval TT geocenter 1996-01-01T00:00:00 1996-01-01T00:30:00",
                "   Time MJD 50814.0 Error 1.2 Resolution 0.8 PixSize 1024.0",
                "Union ICRS GEOCENTER (",
                "      Circle 180 10 20",
                "      Circle 190 10 20",
                "      Intersection (",
                "         Circle 120 -10 20",
                "         Difference (",
                "            Circle 130 -10 20",
                "            Circle 115 -10 10",
                "         )",
                "      )",
                "   )",
                "   Position 179.0 -11.5 Error 0.000889 0.000889 Resolution 0.001778",
                "   Size 0.000333 0.000278 PixSize 0.000083 0.000083",
                "Spectral BARYCENTER 1420.4 unit MHz Resolution 10.0",
                "RedshiftInterval BARYCENTER VELOCITY OPTICAL 200 2300 Redshift 300",
                "   Resolution 0.7 PixSize 0.3",
            ]
        );
    }

    #[test]
    fn doc6_union_bounds_and_inclusion() {
        let (result, _) = read_doc(DOC6, true, false, false);
        let obj = result.unwrap().expect("doc6 reads an object");
        let region = obj.as_region().expect("doc6 reads a Region");
        let (lbnd, ubnd) = region.get_region_bounds().unwrap();
        assertd("RA lower bound", lbnd[0], 1.91424188686355);
        assertd("RA upper bound", ubnd[0], 3.6708117195183);
        assertd("Dec lower bound", lbnd[1], -1.04715070055065);
        // The C test's value, which is pi/6 to the digits it gives.
        #[allow(clippy::approx_constant)]
        let dec_upper = 0.523598775598299;
        assertd("Dec upper bound", ubnd[1], dec_upper);

        let xin = [
            2.174188, 2.051477, 2.5302, 2.171585, 2.818546, 2.900912, 3.615757,
        ];
        let yin = [
            -0.1689054, -0.1311494, -0.2462959, 0.05485025, -0.9324675, 0.3367061, 0.1548211,
        ];
        let (xout, yout) = obj.as_mapping().unwrap().tran2(&xin, &yin, true).unwrap();
        for (i, x) in xout.iter().enumerate().take(3) {
            assert_eq!(*x, BAD_VALUE, "XOUT({}) not bad", i + 1);
        }
        for i in 3..7 {
            assert_eq!(
                (xout[i], yout[i]),
                (xin[i], yin[i]),
                "XOUT({}) is bad",
                i + 1
            );
        }
    }
}

// C: teststcschan.c `test2`.
mod test2 {
    use super::{DOC3, read_doc, write_obj};
    use starlink_ast::AnyObject;
    use starlink_ast::frames::{SkyFrame, SkySystem};
    use starlink_ast::regions::{CircleBuilder, EllipseBuilder};

    #[test]
    fn ellipse_splits_at_stcs_length_sixty() {
        let sf = SkyFrame::new(SkySystem::Icrs);
        let unc = CircleBuilder::new(sf.clone(), vec![0.0, 1.3])
            .unwrap()
            .radius(0.01)
            .build()
            .unwrap();
        let reg = EllipseBuilder::new(sf, vec![1.3, 0.5], [0.3, 0.1], 1.0)
            .unwrap()
            .uncertainty(Box::new(unc))
            .build()
            .unwrap();
        let (nobj, lines, _) = write_obj(&AnyObject::Ellipse(reg), 1, Some(60));
        assert_eq!(nobj.unwrap(), 1, "N obj");
        assert_eq!(
            lines,
            [
                "Ellipse ICRS TOPOCENTER 74.48451 28.64789 17.18873 5.729578",
                "   57.29578 Error 0.5729514 0.5726735",
            ]
        );
    }

    #[test]
    fn doc3_with_coords_and_props_writes_nine_lines() {
        let (result, _) = read_doc(DOC3, true, true, true);
        let obj = result.unwrap().expect("No object read from doc 3");
        let (nobj, lines, _) = write_obj(&obj, 1, Some(60));
        assert_eq!(nobj.unwrap(), 1, "N obj 2");
        assert_eq!(
            lines,
            [
                "TimeInterval TT GEoCENTER 1996-01-01T00:00:00",
                "   1996-01-01T00:30:00 Time MJD 50814.0 Error 1.2",
                "   Resolution 0.8 PixSize 1024.0",
                "Circle ICRS GEOCENTER 179.0 -11.5 0.5 Position 179.0 -11.5",
                "   Error 0.000889 0.000889 Resolution 0.001778 Size 0.000333",
                "   0.000278 PixSize 0.000083 0.000083",
                "Spectral BARYCENTER 1420.4 unit MHz Resolution 10.0",
                "RedshiftInterval BARYCENTER VELOCITY OPTICAL 200 2300",
                "   Redshift 300 Resolution 0.7 PixSize 0.3",
            ]
        );
    }
}

// C: teststcschan.c `test3`.
mod test3 {
    use super::{
        DD2R, DOC8, DOC9, DOC10, DOC11, DOC12, DOC13, DOC14, DOC15, DOC16, assertd, read_doc,
        write_obj,
    };
    use starlink_ast::AnyObject;
    use starlink_ast::constants::BAD_VALUE;
    use starlink_ast::error::ErrorCode;
    use starlink_ast::frames::{SkyFrame, SkySystem};
    use starlink_ast::regions::{
        BoxRegionBuilder, CircleBuilder, CmpOperator, CmpRegionBuilder, IntervalBuilder,
        NullRegionBuilder, Region,
    };

    fn icrs() -> SkyFrame {
        SkyFrame::new(SkySystem::Icrs)
    }

    /// A Circle of radius 1 degree centred on (10, 20) degrees.
    fn circle() -> starlink_ast::regions::Circle {
        CircleBuilder::new(icrs(), vec![10.0 * DD2R, 20.0 * DD2R])
            .unwrap()
            .radius(DD2R)
            .build()
            .unwrap()
    }

    fn negated_null_region() -> starlink_ast::regions::NullRegion {
        let mut nr = NullRegionBuilder::new(icrs()).build().unwrap();
        nr.set_negated(true);
        nr
    }

    /// The text the C test's `buff_to_doc` makes of the lines written.
    fn as_doc(lines: &[String]) -> String {
        lines.join("\n")
    }

    /// The C test's `read_doc`: the read must succeed and give an object.
    fn read_ok(text: &str, what: &str) -> AnyObject {
        match read_doc(text, true, false, false).0 {
            Ok(Some(obj)) => obj,
            Ok(None) => panic!("No object read from {what}"),
            Err(e) => panic!("Failed to read {what}: {e}"),
        }
    }

    fn assert_bounds(obj: &AnyObject, what: &str) {
        let (lbnd, ubnd) = obj.as_region().unwrap().get_region_bounds().unwrap();
        assertd(&format!("{what} lbnd[0]"), lbnd[0], 10.0 * DD2R);
        assertd(&format!("{what} lbnd[1]"), lbnd[1], 20.0 * DD2R);
        assertd(&format!("{what} ubnd[0]"), ubnd[0], 30.0 * DD2R);
        assertd(&format!("{what} ubnd[1]"), ubnd[1], 40.0 * DD2R);
    }

    /// The C test's `check_unit_error`.
    fn check_unit_error(text: &str, what: &str) {
        let (result, _) = read_doc(text, true, false, false);
        let err = match result {
            Ok(_) => panic!("No error for {what}"),
            Err(e) => e,
        };
        assert_eq!(
            err.code(),
            ErrorCode::Badin,
            "Unexpected error (not AST__BADIN) for {what}"
        );
        assert_eq!(
            err.message(),
            "astRead(StcsChan): Unsupported units (m) for a spherical co-ordinate system \
             within an STC-S description."
        );
        assert!(err.context().is_empty());
    }

    #[test]
    fn doc8_position_interval_reads_as_a_box_with_the_given_bounds() {
        let obj = read_ok(DOC8, "a PositionInterval");
        assert!(matches!(obj, AnyObject::BoxRegion(_)));
        assert_bounds(&obj, "PositionInterval");
    }

    #[test]
    fn doc9_position_interval_fillfactor_is_kept() {
        let obj = read_ok(DOC9, "a PositionInterval with a fill factor");
        assert!(matches!(obj, AnyObject::BoxRegion(_)));
        assertd(
            "PositionInterval FillFactor",
            obj.as_region().unwrap().fill_factor(),
            0.5,
        );
        assert_bounds(&obj, "PositionInterval fillfactor");
    }

    #[test]
    fn doc10_allsky_is_a_negated_null_region() {
        let obj = read_ok(DOC10, "AllSky");
        assert!(matches!(obj, AnyObject::NullRegion(_)));
        assert!(obj.as_region().unwrap().is_negated());
    }

    #[test]
    fn doc11_allsky_fillfactor_is_kept() {
        let obj = read_ok(DOC11, "AllSky with a fill factor");
        assertd(
            "AllSky FillFactor",
            obj.as_region().unwrap().fill_factor(),
            0.5,
        );
    }

    #[test]
    fn doc12_union_containing_allsky() {
        let obj = read_ok(DOC12, "a Union containing AllSky");
        assert!(matches!(obj, AnyObject::NullRegion(_)));
        assert!(obj.as_region().unwrap().is_negated());
    }

    #[test]
    fn doc13_and_doc14_metre_units_are_refused() {
        check_unit_error(DOC13, "a Circle in metres");
        check_unit_error(DOC14, "a PositionInterval in metres");
    }

    #[test]
    fn doc15_arcsec_radius() {
        let AnyObject::Circle(circle) = read_ok(DOC15, "a Circle in arcsec") else {
            panic!("doc15 does not read as a Circle");
        };
        let (_, radius, _) = circle.circle_pars().unwrap();
        assertd("arcsec radius", radius, DD2R / 3600.0);
    }

    #[test]
    fn doc16_timeinterval_then_allsky() {
        read_ok(DOC16, "a TimeInterval over the whole sky");
    }

    #[test]
    fn box_and_interval_write_as_position_interval() {
        let p1 = [10.0 * DD2R, 20.0 * DD2R];
        let p2 = [30.0 * DD2R, 40.0 * DD2R];
        let bx = BoxRegionBuilder::from_bounds(icrs(), &p1, &p2)
            .unwrap()
            .build()
            .unwrap();
        let interval = IntervalBuilder::new(icrs(), p1.to_vec(), p2.to_vec())
            .unwrap()
            .build()
            .unwrap();
        for (what, obj) in [
            ("Box", AnyObject::BoxRegion(bx)),
            ("Interval", AnyObject::Interval(interval)),
        ] {
            let (nobj, lines, _) = write_obj(&obj, 0, None);
            assert_eq!(nobj.unwrap(), 1, "{what} N obj");
            assert_eq!(
                lines,
                ["PositionInterval ICRS TOPOCENTER 10 20 30 40"],
                "{what} line 1"
            );
            let back = read_ok(&as_doc(&lines), &format!("the STC-S written for a {what}"));
            assert!(matches!(back, AnyObject::BoxRegion(_)), "{what}");
            assert_bounds(&back, &format!("{what} round trip"));
        }
    }

    #[test]
    fn negated_null_region_writes_as_allsky_without_warnings() {
        let obj = read_ok(DOC10, "AllSky");
        let (nobj, lines, warnings) = write_obj(&obj, 0, None);
        assert_eq!(nobj.unwrap(), 1, "AllSky N obj");
        assert_eq!(lines, ["AllSky ICRS TOPOCENTER"], "AllSky line 1");
        assert!(warnings.is_empty(), "AllSky write has no warnings");

        let obj = AnyObject::NullRegion(negated_null_region());
        let (nobj, lines, _) = write_obj(&obj, 0, None);
        assert_eq!(nobj.unwrap(), 1, "Negated NullRegion N obj");
        assert_eq!(
            lines,
            ["AllSky ICRS TOPOCENTER"],
            "Negated NullRegion line 1"
        );
    }

    #[test]
    fn allsky_fillfactor_is_written() {
        let obj = read_ok(DOC11, "AllSky with a fill factor");
        let (nobj, lines, _) = write_obj(&obj, 0, None);
        assert_eq!(nobj.unwrap(), 1, "AllSky fillfactor N obj");
        assert!(
            lines.join(" ").contains("AllSky fillfactor 0.5 ICRS"),
            "AllSky fillfactor written: {lines:?}"
        );
    }

    #[test]
    fn union_with_allsky_round_trips() {
        // astRead simplifies the Union of doc12 to the whole sky.
        let obj = read_ok(DOC12, "a Union containing AllSky");
        assert!(matches!(obj, AnyObject::NullRegion(_)));
        assert!(obj.as_region().unwrap().is_negated());

        // The writer does not simplify a Union built directly, so its
        // all-sky component is written inside it.
        let cmp = CmpRegionBuilder::new(negated_null_region(), circle(), CmpOperator::Or)
            .unwrap()
            .build()
            .unwrap();
        let (nobj, lines, _) = write_obj(&AnyObject::CmpRegion(cmp), 0, None);
        assert_eq!(nobj.unwrap(), 1, "Union AllSky N obj");
        let joined = lines.join(" ");
        assert!(lines[0].starts_with("Union "), "{lines:?}");
        assert!(joined.contains("AllSky"), "{lines:?}");
        assert!(joined.contains("Circle 10 20 1"), "{lines:?}");
    }

    #[test]
    fn negated_circle_writes_through_not() {
        let mut circle = circle();
        circle.set_negated(true);
        let (nobj, lines, _) = write_obj(&AnyObject::Circle(circle), 0, None);
        assert_eq!(nobj.unwrap(), 1, "Not Circle N obj");
        assert!(lines[0].starts_with("Not "), "{lines:?}");
        assert!(lines.join(" ").contains("Circle 10 20 1"), "{lines:?}");
    }

    #[test]
    fn plain_null_region_is_refused_with_the_c_warning() {
        let nr = NullRegionBuilder::new(icrs()).build().unwrap();
        let (nobj, lines, warnings) = write_obj(&AnyObject::NullRegion(nr), 0, None);
        assert_eq!(nobj.unwrap(), 0, "NullRegion N obj");
        assert!(lines.is_empty(), "{lines:?}");
        assert_eq!(
            warnings,
            [
                "The supplied NullRegion cannot be written out since STC-S does not support \
              NullRegion regions."
            ]
        );
    }

    #[test]
    fn undefined_first_axis_is_refused_naming_the_lower_limit() {
        let interval = IntervalBuilder::new(
            icrs(),
            vec![BAD_VALUE, 20.0 * DD2R],
            vec![30.0 * DD2R, 40.0 * DD2R],
        )
        .unwrap()
        .build()
        .unwrap();
        let (nobj, _, warnings) = write_obj(&AnyObject::Interval(interval), 0, None);
        assert_eq!(nobj.unwrap(), 0, "Undefined limit N obj");
        assert!(
            warnings.iter().any(|w| w.contains("undefined lower limit")),
            "Undefined limit warning: {warnings:?}"
        );

        let obj = read_ok(DOC16, "a TimeInterval over the whole sky");
        let (nobj, _, warnings) = write_obj(&obj, 0, None);
        assert_eq!(nobj.unwrap(), 0, "All-sky TimeInterval N obj");
        assert!(
            warnings.iter().any(|w| w.contains("undefined lower limit")),
            "All-sky TimeInterval warning: {warnings:?}"
        );
    }
}

// The rules of `astWrite` for what it accepts and what it leaves unchanged.
// C's `Write` adds a warning for an object it cannot write but still writes
// the properties it has, which are none, and returns 1, as an oracle probe of
// the C library confirms; only a Region it cannot describe gives 0.
mod writing {
    use super::{DD2R, write_obj};
    use starlink_ast::AnyObject;
    use starlink_ast::frames::{Frame, SkyFrame, SkySystem, TimeFrame, TimeScale, TimeSystem};
    use starlink_ast::keymap::KeyMap;
    use starlink_ast::regions::{CircleBuilder, EllipseBuilder, IntervalBuilder, Region};

    #[test]
    fn a_frame_is_refused_with_a_warning() {
        let obj = AnyObject::SkyFrame(SkyFrame::new(SkySystem::Icrs));
        let (nobj, lines, warnings) = write_obj(&obj, 0, None);
        assert_eq!(nobj.unwrap(), 1);
        assert!(lines.is_empty(), "{lines:?}");
        assert_eq!(
            warnings,
            [
                "Failed to write out a SkyFrame through a StcsChan. The StcsChan class cannot \
              be used to write out a SkyFrame."
            ]
        );
    }

    #[test]
    fn an_empty_keymap_is_refused_with_a_warning() {
        let obj = AnyObject::KeyMap(Box::new(KeyMap::new()));
        let (nobj, lines, warnings) = write_obj(&obj, 0, None);
        assert_eq!(nobj.unwrap(), 1);
        assert!(lines.is_empty(), "{lines:?}");
        assert_eq!(
            warnings,
            [
                "The supplied KeyMap does not contains anything that can be written out \
              through a StcsChan."
            ]
        );
    }

    #[test]
    fn a_keymap_entry_of_the_wrong_class_is_named_in_a_warning() {
        let mut km = KeyMap::new();
        km.put_0a(
            "AREA",
            AnyObject::SkyFrame(SkyFrame::new(SkySystem::Icrs)),
            None,
        )
        .unwrap();
        let (nobj, lines, warnings) = write_obj(&AnyObject::KeyMap(Box::new(km)), 0, None);
        assert_eq!(nobj.unwrap(), 1);
        assert!(lines.is_empty(), "{lines:?}");
        assert_eq!(
            warnings,
            [
                "The supplied KeyMap contains a SkyFrame called 'AREA'. But 'AREA' should be \
                 a Region (programming error).",
                "The supplied KeyMap does not contains anything that can be written out \
                 through a StcsChan.",
            ]
        );
    }

    #[test]
    fn a_huge_ellipse_angle_is_written_in_range() {
        let ellipse = EllipseBuilder::new(
            SkyFrame::new(SkySystem::Icrs),
            vec![1.3, 0.5],
            [0.3, 0.1],
            1.0e12 * DD2R,
        )
        .unwrap()
        .build()
        .unwrap();
        let (nobj, lines, _) = write_obj(&AnyObject::Ellipse(ellipse), 0, None);
        assert_eq!(nobj.unwrap(), 1);
        let words: Vec<&str> = lines[0].split_whitespace().collect();
        let angle: f64 = words[7].parse().unwrap();
        assert!((0.0..360.0).contains(&angle), "{lines:?}");
        // What the C library writes for the same Ellipse.
        assert_eq!(
            lines,
            ["Ellipse ICRS TOPOCENTER 74.48451 28.64789 17.18873 5.729578 279.9999"]
        );
    }

    /// A time Interval from 0.5 to 1 day after a TimeOrigin of MJD 50000,
    /// in a TimeFrame with the given Format.
    fn time_interval(format: Option<&str>) -> AnyObject {
        let mut tf = TimeFrame::new(TimeSystem::Mjd);
        tf.set_time_origin(50000.0);
        tf.set_timescale(TimeScale::Tt).unwrap();
        if let Some(format) = format {
            tf.set_format_str(1, format).unwrap();
        }
        AnyObject::Interval(
            IntervalBuilder::new(tf, vec![0.5], vec![1.0])
                .unwrap()
                .build()
                .unwrap(),
        )
    }

    #[test]
    fn a_time_interval_is_written_as_absolute_times() {
        // What the C library writes.
        let (nobj, lines, _) = write_obj(&time_interval(None), 0, None);
        assert_eq!(nobj.unwrap(), 1);
        assert_eq!(
            lines,
            ["TimeInterval TT TOPOCENTER 1995-10-10T12:00:32.2 1995-10-11T00:00:32.2"]
        );
    }

    #[test]
    fn a_time_with_a_format_is_written_as_an_absolute_time() {
        // The times C writes without the Format, to the second. C writes
        // "1858-11-17T12:00:00 1858-11-18T00:00:00", the offsets from the
        // TimeOrigin formatted as MJDs (docs/issues/c-library-quirks.md).
        let (nobj, lines, _) = write_obj(&time_interval(Some("iso.0T")), 0, None);
        assert_eq!(nobj.unwrap(), 1);
        assert_eq!(
            lines,
            ["TimeInterval TT TOPOCENTER 1995-10-10T12:00:32 1995-10-11T00:00:32"]
        );
    }

    // C and the port agree: C negates the copy its axis selection makes, not
    // the Region it is given.
    #[test]
    fn the_region_is_unchanged_after_writing() {
        let mut circle = CircleBuilder::new(SkyFrame::new(SkySystem::Icrs), vec![0.1, 0.2])
            .unwrap()
            .radius(0.01)
            .build()
            .unwrap();
        circle.set_negated(true);
        let obj = AnyObject::Circle(circle);
        let before = obj.to_native_string().unwrap();
        let (nobj, lines, _) = write_obj(&obj, 0, None);
        assert_eq!(nobj.unwrap(), 1);
        assert!(lines[0].starts_with("Not "), "{lines:?}");
        assert!(obj.as_region().unwrap().is_negated());
        assert_eq!(obj.to_native_string().unwrap(), before);
    }
}

// The rules of `astRead` for what it returns.
mod reading {
    use super::{DOC1, DOC4, read_doc};
    use starlink_ast::error::ErrorCode;

    #[test]
    fn attin_is_reported_after_the_document_is_read() {
        let (result, _) = read_doc(DOC1, false, false, false);
        assert_eq!(result.unwrap_err().code(), ErrorCode::Badin);
        let (result, _) = read_doc(DOC4, false, false, false);
        let err = result.unwrap_err();
        assert_eq!(err.code(), ErrorCode::Attin);
        assert_eq!(
            err.message(),
            "astRead(StcsChan): The StcsArea, StcsCoords and StcsProps attributes \
             indicate that nothing is to be returned (possible programming error)."
        );
    }

    #[test]
    fn exhausted_source_reads_none() {
        assert!(matches!(read_doc("", true, false, false).0, Ok(None)));
    }

    #[test]
    fn geocenter_warning_text() {
        let (result, warnings) = read_doc("Circle ICRS GEOCENTER 10 20 1", true, false, false);
        assert!(result.unwrap().is_some());
        assert_eq!(
            warnings,
            [
                "AST only supports topocentric sky frames, so 'TOPOCENTER' will be used in \
                 place of 'GEOCENTER'."
            ]
        );
    }
}

// Descriptions on which the C library crashes, where the port reports an
// error or goes on reading; they cannot be corpus documents while C crashes
// on them (docs/reports/2026-12-02-stcschan-c-defects.md).
mod c_crashes {
    use super::read_doc;
    use starlink_ast::AnyObject;
    use starlink_ast::error::ErrorCode;

    // C reads the word after `unit` as NULL, since a redshift sub-phrase
    // ends the text, and compares it with the units it supports, which
    // crashes; the port reports the NULL word as C's message would show it.
    #[test]
    fn a_redshift_unit_at_the_end_of_the_text_is_an_error() {
        let (result, _) = read_doc("RedshiftInterval 1 2 unit", true, false, false);
        let err = result.unwrap_err();
        assert_eq!(err.code(), ErrorCode::Badin);
        assert_eq!(
            err.message(),
            "astRead(StcsChan): Unsupported units ((null)) for the redshift sub-phrase \
             within an STC-S description: 'RedshiftInterval 1 2 unit'."
        );
    }

    // C reports the error, then crashes in Read on most runs, depending on
    // where the address space is laid out.
    #[test]
    fn a_three_dimensional_spherical_flavor_is_an_error() {
        for (text, flavor) in [
            ("Circle ICRS SPHER3 10 20 30 1", "SPHER3"),
            ("Circle ICRS UNITSPHER 10 20 1", "UNITSPHER"),
        ] {
            let (result, _) = read_doc(text, true, true, true);
            let err = result.unwrap_err();
            assert_eq!(err.code(), ErrorCode::Badin, "{text}");
            assert_eq!(
                err.message(),
                format!(
                    "astRead(StcsChan): Unsupported space 'Flavor' ({flavor}) found in STC-S \
                     description."
                ),
                "{text}"
            );
        }
    }

    // C reads the word after VELOCITY as NULL and matches it against
    // OPTICAL, which crashes; the port stores no Doppler definition and
    // reads on.
    #[test]
    fn a_redshift_type_at_the_end_of_the_text_reads_without_a_doppler_definition() {
        let (result, _) = read_doc("Redshift VELOCITY", false, false, true);
        let Ok(Some(AnyObject::KeyMap(km))) = result else {
            panic!("the properties are not a KeyMap: {result:?}");
        };
        let Some(Some(AnyObject::KeyMap(red))) = km.get_0a("REDSHIFT_PROPS").unwrap() else {
            panic!("no REDSHIFT_PROPS");
        };
        assert_eq!(red.get_0c("TYPE").unwrap().as_deref(), Some("VELOCITY"));
        assert!(!red.map_has_key("DOPPLERDEF").unwrap());
    }
}

// A redshift sub-phrase of type REDSHIFT, the type the reader defaults to,
// fails to write in C as here, with C's message: C's writer asks for a
// unit of km/s on its SpecFrame (docs/reports/2026-12-02-stcschan-c-defects.md).
mod redshift_writes {
    use super::{read_doc, write_obj};
    use starlink_ast::error::ErrorCode;

    #[test]
    fn a_redshift_of_type_redshift_cannot_be_written() {
        let obj = read_doc("Redshift TOPOCENTER 0.5", true, true, true)
            .0
            .unwrap()
            .unwrap();
        let (result, lines, _) = write_obj(&obj, 0, None);
        let err = result.unwrap_err();
        assert_eq!(err.code(), ErrorCode::Badun);
        assert_eq!(
            err.message(),
            "astMatch(SpecFrame): Inappropriate units (km/s) specified for a wavelength axis."
        );
        assert!(lines.is_empty(), "{lines:?}");
    }

    // With a Resolution the writer takes the missing Type to be VELOCITY,
    // where the reader took it to be REDSHIFT, and writes the redshift 0.5
    // as an optical velocity; the text is C's.
    #[test]
    fn a_redshift_with_a_resolution_is_written_as_a_velocity() {
        let obj = read_doc("Redshift TOPOCENTER 0.5 Resolution 0.1", true, true, true)
            .0
            .unwrap()
            .unwrap();
        let (result, lines, _) = write_obj(&obj, 0, None);
        assert_eq!(result.unwrap(), 1);
        assert_eq!(
            lines,
            ["Redshift TOPOCENTER VELOCITY OPTICAL -299787.45800039015 Resolution 0.1"]
        );
    }
}

// A JD or MJD time is written with as many decimal places as it was read
// with; one read without a decimal point is written with a "%d" format,
// for which the Axis formatter casts the value to an integer, in C as here.
// The corpus document `time-jd` has C's evidence for both.
mod jd_and_mjd_times {
    use super::{read_doc, write_obj};

    #[test]
    fn a_jd_or_mjd_time_is_written_with_its_decimal_places() {
        for text in [
            "Time TT TOPOCENTER JD 2450000",
            "Time TT TOPOCENTER MJD 50000",
            "Time TT TOPOCENTER JD 2450000.25",
            "Time TT TOPOCENTER MJD 50000.125",
        ] {
            let obj = read_doc(text, true, true, true).0.unwrap().unwrap();
            let (result, lines, _) = write_obj(&obj, 0, None);
            assert_eq!(result.unwrap(), 1, "{text}");
            assert_eq!(lines, [text], "{text}");
        }
    }
}

// Reads whose results were taken from the C library, by an oracle probe of
// `astRead` on the same text with the same attributes.
mod oracle {
    use super::read_doc;
    use starlink_ast::channel::Channel;
    use starlink_ast::error::ErrorCode;
    use starlink_ast::{AnyObject, StcsChan};

    const SKY_TOPO: &str = "AST only supports topocentric sky frames, so 'TOPOCENTER' will be \
                            used in place of 'UNKNOWNRefPos'.";

    #[test]
    fn strict_makes_the_first_warning_an_error() {
        let mut chan = StcsChan::from_string("Circle ICRS GEOCENTER 10 20 1");
        chan.config_mut().set_report_level(3);
        chan.config_mut().set_strict(true);
        let err = chan.read().unwrap_err();
        assert_eq!(err.code(), ErrorCode::Badin);
        assert_eq!(
            err.message(),
            "astRead(StcsChan): AST only supports topocentric sky frames, so 'TOPOCENTER' \
             will be used in place of 'GEOCENTER'."
        );
        assert!(chan.warning_texts().is_empty());
    }

    #[test]
    fn report_level_one_keeps_only_level_one_warnings() {
        let mut chan = StcsChan::from_string(
            "TimeInterval TEB 1996-01-01T00:00:00 1996-01-01T00:30:00 Circle 10 20 1 Spectral 4",
        );
        chan.config_mut().set_report_level(1);
        assert!(matches!(chan.read().unwrap(), Some(AnyObject::Prism(_))));
        assert_eq!(
            chan.warning_texts(),
            [
                "AST does not support the 'TEB' time scale. The 'TDB' timescale is being \
                 used instead.",
                "AST only supports topocentric time frames, so 'TOPOCENTER' will be used in \
                 place of 'UNKNOWNRefPos'.",
                "Space frame defaulting to 'UNKNOWNFrame' in an STC-S description.",
                SKY_TOPO,
            ]
        );
    }

    #[test]
    fn a_box_reads_as_a_polygon() {
        let (result, warnings) = read_doc("Box ICRS 10 20 4 6", true, false, false);
        assert!(matches!(result.unwrap(), Some(AnyObject::Polygon(_))));
        assert_eq!(warnings, [SKY_TOPO]);
        let (result, warnings) = read_doc("Box CART2 10 20 4 6 unit m km", true, false, false);
        assert!(matches!(result.unwrap(), Some(AnyObject::Polygon(_))));
        assert_eq!(
            warnings,
            ["Space frame defaulting to 'UNKNOWNFrame' in an STC-S description."]
        );
    }

    #[test]
    fn a_box_needs_two_space_axes() {
        let (result, _) = read_doc("Box CART1 10 4", true, false, false);
        assert_eq!(
            result.unwrap_err().message(),
            "astRead(StcsChan): Supplied space frame has 1 axes."
        );

        let (result, warnings) = read_doc("Box CART3 10 20 30 4 6 7", true, false, false);
        let err = result.unwrap_err();
        assert_eq!(err.code(), ErrorCode::Badin);
        assert_eq!(
            err.message(),
            "astRead(StcsChan): Supplied space frame has 3 axes."
        );
        assert_eq!(
            err.context(),
            ["astRead(StcsChan): Can only use STC Box regions with 2-dimensional space frames."]
        );
        assert_eq!(
            warnings,
            ["Space frame defaulting to 'UNKNOWNFrame' in an STC-S description."]
        );
    }

    #[test]
    fn shapes_read_as_their_regions() {
        for (text, is_class) in [
            (
                "Ellipse CART2 10 20 4 6 30",
                (|o| matches!(o, AnyObject::Ellipse(_))) as fn(&AnyObject) -> bool,
            ),
            ("Ellipse ICRS 10 20 4 6 30", |o| {
                matches!(o, AnyObject::Ellipse(_))
            }),
            ("Polygon ICRS 10 20 11 21 10 22", |o| {
                matches!(o, AnyObject::Polygon(_))
            }),
            ("Position ICRS 10 20", |o| {
                matches!(o, AnyObject::PointList(_))
            }),
            (
                "Intersection ICRS ( Circle 10 20 2 Not ( Circle 10 20 1 ) )",
                |o| matches!(o, AnyObject::CmpRegion(_)),
            ),
            ("Difference ICRS ( Circle 10 20 2 Circle 11 20 1 )", |o| {
                matches!(o, AnyObject::CmpRegion(_))
            }),
        ] {
            let obj = read_doc(text, true, false, false).0.unwrap().unwrap();
            assert!(is_class(&obj), "{text}");
        }
    }

    #[test]
    fn an_error_range_is_replaced_by_its_mid_value() {
        let (result, warnings) =
            read_doc("Circle ICRS 10 20 1 Error 0.1 0.2 0.3", true, false, false);
        assert!(matches!(result.unwrap(), Some(AnyObject::Circle(_))));
        assert_eq!(
            warnings,
            [
                SKY_TOPO,
                "An STC-S space sub-phrase contains an Error range. AST does not support \
                 error ranges so the mid value will be used as the error.",
            ]
        );
    }

    #[test]
    fn a_spectral_value_alone_has_no_area() {
        let (result, warnings) = read_doc("Spectral 4 unit nm Error 1 2", true, false, false);
        assert!(result.unwrap().is_none());
        assert_eq!(
            warnings,
            [
                "Spectral reference position defaulting to 'HELIOCENTER' in an STC-S \
                 description.",
                "An STC-S spectral sub-phrase contains an Error range. AST does not support \
                 error ranges so the mid value will be used as the error.",
            ]
        );
    }

    #[test]
    fn a_relativistic_redshift_is_read_as_optical() {
        let (result, warnings) = read_doc(
            "RedshiftInterval RELATIVISTIC 0.1 0.2 Redshift 0.15 Error 0.01",
            true,
            false,
            false,
        );
        assert!(matches!(result.unwrap(), Some(AnyObject::BoxRegion(_))));
        assert_eq!(
            warnings,
            [
                "Redshift reference position defaulting to 'HELIOCENTER' in an STC-S \
                 description.",
                "STC-S RELATIVISTIC redshift not supported. Assuming OPTICAL redshift instead.",
            ]
        );
    }

    #[test]
    fn the_coordinates_alone_are_none_without_a_position() {
        let (result, _) = read_doc("Circle ICRS 10 20 1", false, true, false);
        assert!(result.unwrap().is_none());
        let (result, _) = read_doc(
            "Circle ICRS 10 20 1 Position 10 20 Error 1",
            true,
            true,
            false,
        );
        let Some(AnyObject::KeyMap(km)) = result.unwrap() else {
            panic!("two selected do not read as a KeyMap");
        };
        assert!(km.map_has_key("AREA").unwrap() && km.map_has_key("COORDS").unwrap());
    }
}

// C: the demonstration programs `src/stcschan-demo1.c` to `-demo5.c`, whose
// output was captured by building each against `reference/starlink-ast/build`
// with
//
//     gcc src/stcschan-demo<n>.c -o stcschan-demo<n> -I "$R" -L "$R" \
//         -Wl,-rpath,"$R" -Wl,--disable-new-dtags -last -last_pal \
//         -last_cminpack -last_err -last_grf3d -last_grf_5.6 -last_grf_3.2 \
//         -last_grf_2.0 -lyaml -lm
//
// (`R` the build directory) and running it with `LD_LIBRARY_PATH` unset, in
// a directory holding `stcs-ex1.txt`, `stcs-ex2.txt`, `stcs-ex1-field.head`
// and `tan-pv0.head`.
// The C programs print the file names they are given, so each expectation
// has the path the test passes in place of the name C was given.
mod demos {
    use super::{stcschan_demo1, stcschan_demo2, stcschan_demo3, stcschan_demo4, stcschan_demo5};
    use crate::common::svg_elements::{self, Kind};

    /// The path of a file under `tests/fixtures/programs/stcschan-demos/`.
    fn demo_file(name: &str) -> String {
        format!(
            "{}/tests/fixtures/programs/stcschan-demos/{name}",
            env!("CARGO_MANIFEST_DIR")
        )
    }

    /// The FITS header the demos that read one are given.
    fn header() -> String {
        format!(
            "{}/tests/fixtures/wcsconv/inputs/tan-pv0.head",
            env!("CARGO_MANIFEST_DIR")
        )
    }

    /// A FITS header whose field, 0.3 degrees square at RA 179, Dec -11.5,
    /// lies inside the Circle of `stcs-ex1.txt`: `tan-pv0.head` moved there,
    /// without its PV1_0.
    fn field_header() -> String {
        demo_file("stcs-ex1-field.head")
    }

    /// Run demo 3 on `stcs-ex1.txt` and `head`, returning what it displays,
    /// its exit status and the elements of the SVG it draws.
    fn run_demo3(head: &str, svg_name: &str) -> (String, i32, Vec<svg_elements::Element>) {
        let svg_path = format!("{}/{svg_name}", env!("CARGO_TARGET_TMPDIR"));
        let (out, status) =
            stcschan_demo3::run(&args(&[&demo_file("stcs-ex1.txt"), head, &svg_path])).unwrap();
        let svg = std::fs::read_to_string(&svg_path).unwrap();
        (out, status, svg_elements::parse(&svg))
    }

    /// Whether `e` is a line in the style demo 3 draws the Region's outline
    /// in, Colour(border)=4 and Width(border)=8, as `SvgGrf` writes it:
    /// colour 4 of PLplot's map and a stroke width of 8.
    fn is_outline(e: &svg_elements::Element) -> bool {
        matches!(&e.kind, Kind::Polyline { stroke, width } if stroke == "#7fffd4" && width == "8")
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    /// The two warnings C gives reading `stcs-ex1.txt` or `stcs-ex2.txt`, here
    /// `file`, at ReportLevel 3, as the demos display them.
    fn ex1_warnings(file: &str) -> String {
        format!(
            "\nThe following warnings were issued reading file '{file}':\n\
             \n- AST only supports topocentric time frames, so 'TOPOCENTER' will be \
             used in place of 'GEOCENTER'.\n\
             \n- AST only supports topocentric sky frames, so 'TOPOCENTER' will be \
             used in place of 'GEOCENTER'.\n"
        )
    }

    // $ ./stcschan-demo1 stcs-ex1.txt 1996-01-01T00:00:15 11:56:00 -11:30:00 1420.4 1000
    #[test]
    fn demo1_reports_the_example_position_inside() {
        let ex1 = demo_file("stcs-ex1.txt");
        let (out, status) = stcschan_demo1::run(&args(&[
            &ex1,
            "1996-01-01T00:00:15",
            "11:56:00",
            "-11:30:00",
            "1420.4",
            "1000",
        ]))
        .unwrap();
        assert_eq!(status, 0);
        let want = format!(
            "0.000173611 3.12414 -0.200713 1420.4 1000 \n\
             \nThe position ( MJD=1996-01-01T00:00:15, RA=11:56:00, Dec=-11:30:00, \
             FREQ=1420.4, VOPT=1000 ) is INSIDE the region read from file '{ex1}'.\n\n\
             {}",
            ex1_warnings(&ex1)
        );
        assert_eq!(out, want);
    }

    // $ ./stcschan-demo1 stcs-ex1.txt 1996-01-01T00:00:15 2:00:00 40:00:00 1420.4 1000
    #[test]
    fn demo1_reports_a_far_position_outside() {
        let ex1 = demo_file("stcs-ex1.txt");
        let (out, status) = stcschan_demo1::run(&args(&[
            &ex1,
            "1996-01-01T00:00:15",
            "2:00:00",
            "40:00:00",
            "1420.4",
            "1000",
        ]))
        .unwrap();
        assert_eq!(status, 0);
        let want = format!(
            "0.000173611 0.523599 0.698132 1420.4 1000 \n\
             \nThe position ( MJD=1996-01-01T00:00:15, RA=2:00:00, Dec=40:00:00, \
             FREQ=1420.4, VOPT=1000 ) is OUTSIDE the region read from file '{ex1}'.\n\n\
             {}",
            ex1_warnings(&ex1)
        );
        assert_eq!(out, want);
    }

    // $ ./stcschan-demo1 stcs-ex1.txt
    #[test]
    fn demo1_lists_the_axes_when_no_position_is_given() {
        let ex1 = demo_file("stcs-ex1.txt");
        let (out, status) = stcschan_demo1::run(&args(&[&ex1])).unwrap();
        assert_eq!(status, 1);
        let want = format!(
            "The coordinate system read from file '{ex1}' has 5 axes, but 0 axis values \
             were supplied on the command line. Values are required for the following axes:\n\
             \x20  Axis 1: Modified Julian Date offset from 1996-01-01  (d)\n\
             \x20  Axis 2: Right ascension (hh:mm:ss.s)\n\
             \x20  Axis 3: Declination (ddd:mm:ss)\n\
             \x20  Axis 4: Frequency (MHz)\n\
             \x20  Axis 5: Optical velocity (km/s)\n"
        );
        assert_eq!(out, want);
    }

    // $ ./stcschan-demo2 tan-pv0.head
    #[test]
    fn demo2_writes_the_header_footprint() {
        let (out, status) = stcschan_demo2::run(&args(&[&header()])).unwrap();
        assert_eq!(status, 0);
        assert_eq!(
            out,
            "Polygon J2000 TOPOCENTER -179.7873 45.1498 -179.7884 44.84981 179.7884 \
             44.84981 179.7873 45.1498 \n"
        );
    }

    // $ ./stcschan-demo2 stcs-ex1-field.head
    #[test]
    fn demo2_writes_the_field_footprint() {
        let (out, status) = stcschan_demo2::run(&args(&[&field_header()])).unwrap();
        assert_eq!(status, 0);
        assert_eq!(
            out,
            "Polygon J2000 TOPOCENTER 179.153 -11.34996 179.1532 -11.64996 178.8468 \
             -11.64996 178.847 -11.34996 \n"
        );
    }

    // $ ./stcschan-demo3 stcs-ex1.txt stcs-ex1-field.head /null
    // with the PGPLOT calls answered by a stub whose `cpgbeg` opens no device,
    // so C prints its overlap verdict, draws nothing and exits 1, as it does
    // when no device opens; the port draws, and exits 0.
    #[test]
    fn demo3_outlines_the_region_around_a_field_it_contains() {
        let (out, status, elements) = run_demo3(&field_header(), "stcschan-demo3-field.svg");
        assert_eq!(status, 0);
        assert_eq!(
            out,
            "\nThe FITS grid is completely contained within the STC-S AstroCoordsArea\n\n"
        );
        let grid = elements
            .iter()
            .filter(|e| matches!(e.kind, Kind::Polyline { .. }) && !is_outline(e))
            .count();
        assert!(grid > 0, "the SVG has no grid lines");
        assert!(
            elements.iter().any(is_outline),
            "the SVG has no line in the outline's style"
        );
    }

    // $ ./stcschan-demo3 stcs-ex1.txt tan-pv0.head /null
    // with the stub `cpgbeg` as above.
    #[test]
    fn demo3_draws_no_outline_for_a_field_it_misses() {
        let (out, status, elements) = run_demo3(&header(), "stcschan-demo3-far.svg");
        assert_eq!(status, 0);
        assert_eq!(
            out,
            "\nThere is no overlap between the FITS grid and the STC-S AstroCoordsArea\n\n"
        );
        assert!(
            elements
                .iter()
                .any(|e| matches!(e.kind, Kind::Polyline { .. })),
            "the SVG has no grid lines"
        );
        assert!(
            !elements.iter().any(is_outline),
            "the SVG outlines a Region outside the plot"
        );
    }

    // $ ./stcschan-demo4-fixed stcs-ex1.txt stcs-ex2.txt
    // where stcschan-demo4-fixed is stcschan-demo4.c with the warnings test
    // at line 238 corrected from `!status` to `!*status`:
    //     if( warnings && !*status && astOK ) {
    #[test]
    fn demo4_reports_partial_overlap_of_ex1_and_ex2() {
        let ex1 = demo_file("stcs-ex1.txt");
        let ex2 = demo_file("stcs-ex2.txt");
        let (out, status) = stcschan_demo4::run(&args(&[&ex1, &ex2])).unwrap();
        assert_eq!(status, 0);
        let want = format!(
            "{}{}\n   There is partial overlap between the two Regions.\n\n",
            ex1_warnings(&ex1),
            ex1_warnings(&ex2)
        );
        assert_eq!(out, want);
    }

    // $ ./stcschan-demo5-fixed stcs-ex2.txt stcs-ex1.txt
    // where stcschan-demo5-fixed is stcschan-demo5.c with the warnings test
    // at line 270 corrected from `!status` to `!*status`:
    //     if( warnings && !*status && astOK ) {
    #[test]
    fn demo5_rewrites_ex2_in_ex1s_system() {
        let ex1 = demo_file("stcs-ex1.txt");
        let ex2 = demo_file("stcs-ex2.txt");
        let (out, status) = stcschan_demo5::run(&args(&[&ex2, &ex1])).unwrap();
        assert_eq!(status, 0);
        let want = format!(
            "{}{}TimeInterval TT TOPOCENTER 1996-01-01T00:00:00.0 1996-01-01T00:30:00.0 \
             Error 1.2 Circle ICRS TOPOCENTER 179.5 -11.5 0.5 Error 0.000889 0.0008890014 \
             Spectral BARYCENTER 1420.4 unit MHz RedshiftInterval BARYCENTER VELOCITY \
             OPTICAL 200 2300 \n",
            ex1_warnings(&ex2),
            ex1_warnings(&ex1)
        );
        assert_eq!(out, want);
    }

    // $ ./stcschan-demo4
    // $ ./stcschan-demo5
    // C prints its usage line, which names the program, and exits 1.
    #[test]
    fn demos_4_and_5_exit_1_without_two_files() {
        let (out, status) = stcschan_demo4::run(&args(&[])).unwrap();
        assert_eq!(status, 1);
        assert_eq!(out, "Usage: stcschan_demo4 <stcs-file1> <stcs-file2> \n");
        let (out, status) = stcschan_demo5::run(&args(&[])).unwrap();
        assert_eq!(status, 1);
        assert_eq!(out, "Usage: stcschan_demo5 <stcs-file1> <stcs-file2> \n");
    }
}
