// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! `StcsChan`: reading and writing STC-S descriptions.
//!
//! C ancestor: `reference/starlink-ast/ast_tester/teststcschan.c`.
//!
//! Divergences from the C test:
//! - Each document is read through its own channel, made by [`read_doc`],
//!   where C reuses one channel and its source callback.
//! - C compares the PROPS KeyMap of `doc3` with
//!   `stcschan-test1-doc3-props.ast` through `astEqual`, which a KeyMap does
//!   not override, so C compares only the class: the fixture does not hold
//!   the KeyMap C reads (it has no `D*` or `MJD*` entries, and its `ID` and
//!   `REFPOS` words are normalized).
//!   The comparison here is the same class check, together with the entries
//!   the C library was seen to return for `doc3`.
//! - The writing halves of `test1` and `test3` are not here yet.

use starlink_ast::error::AstResult;
use starlink_ast::{AnyObject, Channel, StcsChan};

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

// C reads doc5 only to write it back, which these tests do not do yet.
#[allow(dead_code)]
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

// C: teststcschan.c `test1`, its reading.
mod test1 {
    use super::{DOC1, DOC2, DOC3, DOC4, DOC6, asserta, assertd, read_doc, read_fixture};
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
        // C's astEqual on a KeyMap compares the class alone.
        assert!(matches!(
            read_fixture("stcschan-test1-doc3-props.ast"),
            AnyObject::KeyMap(_)
        ));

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

// C: teststcschan.c `test3`, its reading.
mod test3 {
    use super::{
        DD2R, DOC8, DOC9, DOC10, DOC11, DOC12, DOC13, DOC14, DOC15, DOC16, assertd, read_doc,
    };
    use starlink_ast::AnyObject;
    use starlink_ast::error::ErrorCode;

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
