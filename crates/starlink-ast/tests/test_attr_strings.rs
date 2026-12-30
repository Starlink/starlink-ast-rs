// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Attributes set, read, tested and cleared by name from strings, against
//! the C library.
//!
//! There is no C ancestor in `ast_tester/`: the cases are those of
//! `tools/oracle_fixtures/attr_strings_probe.c`, which applies each string
//! to an object built by the C library and records what `astSet`, `astSetC`,
//! `astGetC`, `astTest` and `astClear` do with it: the value, or the error
//! status and every message, and the object's Native dump afterwards.
//! Each case starts from the Native text C wrote for the object, so both
//! libraries work on the same one.

use crate::common::native_dump;

#[rustfmt::skip]
#[path = "attr_strings_oracle/cases.rs"]
mod cases;

use cases::{CASES, Case, Op, Out};
use starlink_ast::attributes::Attributes;
use starlink_ast::error::{AstResult, ErrorCode};
use starlink_ast::frames::Frame;
use starlink_ast::{
    AnyObject, Channel, FitsChan, Full, PolyTan, ReportLevel, SipReplace, from_native_string,
};

/// Operations whose C outcome the Rust library cannot give, by case and
/// operation, each with its reason.
/// `cases_with_no_rust_value_still_differ` fails when one starts to match.
const NO_RUST_VALUE_EXCLUDED: &[(&str, Op, &str)] = &[
    (
        "frame2_no_rust_value",
        Op::Get("Nobject"),
        "the Rust library does not count the live objects of a class",
    ),
    (
        "frame2_no_rust_value",
        Op::Get("RefCount"),
        "an owned Rust value has no reference count",
    ),
    (
        "frame2_no_rust_value",
        Op::Set("Invert=1"),
        "a Frame that is not a FrameSet stores no Mapping flags",
    ),
    (
        "frame2_no_rust_value",
        Op::Clear("Invert"),
        "a Frame that is not a FrameSet stores no Mapping flags",
    ),
    (
        "frame2_no_rust_value",
        Op::Set("Report=1"),
        "a Frame that is not a FrameSet stores no Mapping flags",
    ),
    (
        "frame2_no_rust_value",
        Op::Clear("Report"),
        "a Frame that is not a FrameSet stores no Mapping flags",
    ),
];

/// Cases whose dump at the end the Rust library does not reproduce, each
/// with its reason; their operations are still compared.
/// `excluded_dumps_still_differ` fails when one starts to match.
const DUMP_EXCLUDED: &[(&str, &str)] = &[(
    "plot_gap0",
    "a get of a used value whose grid fails: C's grid returns before clearing the LogTicks and \
     LogLabel it set while it worked, so C's Plot keeps them; the port's grid puts them back",
)];

/// The case-name prefixes each test replays; `every_case_is_replayed`
/// checks that together they cover every case.
const OBJECT_AND_MAPPING: &[&str] = &["frame2_", "frame1_object"];
const FRAME: &[&str] = &["frame_"];
const SKY: &[&str] = &["sky_"];
const SPECTRAL: &[&str] = &["spec_", "dsb_"];
const FLUX: &[&str] = &["flux_", "specflux_"];
const TIME_AND_COMPOUND: &[&str] = &["time_", "cmp_"];
const FRAMESET: &[&str] = &["fs_"];
const PLOT: &[&str] = &["plot_"];
const FITSCHAN: &[&str] = &["fc_"];

/// What the Rust library did with an operation.
#[derive(Debug, Clone, PartialEq)]
enum Got {
    Done,
    Value(String),
    Flag(bool),
    Err(ErrorCode, Vec<String>),
}

impl Got {
    fn of<T>(result: AstResult<T>, ok: impl FnOnce(T) -> Got) -> Got {
        match result {
            Ok(v) => ok(v),
            // C reports its first message and then any others; the port
            // keeps the others as the error's context.
            Err(e) => {
                let mut messages = vec![e.message().to_string()];
                messages.extend(e.context().iter().cloned());
                Got::Err(e.code(), messages)
            }
        }
    }

    fn matches(&self, expected: &Out) -> bool {
        match (self, expected) {
            (Got::Done, Out::Done) => true,
            (Got::Value(a), Out::Value(b)) => a == b,
            (Got::Flag(a), Out::Flag(b)) => a == b,
            (Got::Err(code, messages), Out::Err(c_code, c_messages)) => {
                code == c_code
                    && messages
                        .iter()
                        .map(String::as_str)
                        .eq(c_messages.iter().copied())
            }
            _ => false,
        }
    }
}

/// The Frame an object is, for the classes the cases use.
fn frame_mut(obj: &mut AnyObject) -> &mut dyn Frame {
    match obj {
        AnyObject::BasicFrame(f) => f,
        AnyObject::SkyFrame(f) => f,
        AnyObject::SpecFrame(f) => f,
        AnyObject::DSBSpecFrame(f) => f,
        AnyObject::FluxFrame(f) => f,
        AnyObject::SpecFluxFrame(f) => f.as_mut(),
        AnyObject::TimeFrame(f) => f,
        AnyObject::CmpFrame(f) => f,
        AnyObject::FrameSet(f) => f,
        AnyObject::Plot(f) => f.as_mut(),
        other => panic!("no attribute strings for {other:?}"),
    }
}

fn apply(target: &mut dyn Frame, op: Op) -> Got {
    match op {
        Op::Set(settings) => Got::of(target.set_attributes(settings), |()| Got::Done),
        Op::SetC(name, value) => Got::of(target.set_attribute(name, value), |()| Got::Done),
        Op::Get(name) => Got::of(target.get_attribute(name), Got::Value),
        Op::Test(name) => Got::of(target.test_attribute(name), Got::Flag),
        Op::Clear(names) => Got::of(target.clear_attributes(names), |()| Got::Done),
    }
}

/// Run a FitsChan case: the FitsChan holds the header's cards, at the
/// first; a FitsChan has no dump to compare.
fn run_fitschan(case: &Case) -> (Vec<Got>, String) {
    let mut fc = FitsChan::new().unwrap();
    for card in case.object.lines() {
        fc.put_fits(card, false).unwrap();
    }
    fc.clear_card().unwrap();
    let got = case
        .ops
        .iter()
        .map(|(op, _)| match *op {
            Op::Set(settings) => Got::of(fc.set_attributes(settings), |()| Got::Done),
            Op::SetC(name, value) => Got::of(fc.set_attribute(name, value), |()| Got::Done),
            Op::Get(name) => Got::of(fc.get_attribute(name), Got::Value),
            Op::Test(name) => Got::of(fc.test_attribute(name), Got::Flag),
            Op::Clear(names) => Got::of(fc.clear_attributes(names), |()| Got::Done),
        })
        .collect();
    (got, String::new())
}

/// Run a case: what each operation gave, and the object's dump afterwards.
fn run(case: &Case) -> (Vec<Got>, String) {
    if case.fitschan {
        return run_fitschan(case);
    }
    let mut obj = from_native_string(case.object)
        .unwrap_or_else(|e| panic!("{}: cannot read the object: {e}", case.name));
    assert_eq!(
        native_dump(&obj).unwrap(),
        case.object,
        "{}: the object does not write as C wrote it",
        case.name
    );
    let got = case
        .ops
        .iter()
        .map(|(op, _)| apply(frame_mut(&mut obj), *op))
        .collect();
    (got, native_dump(&obj).unwrap())
}

fn excluded(case: &Case, op: Op) -> bool {
    NO_RUST_VALUE_EXCLUDED
        .iter()
        .any(|(name, x, _)| *name == case.name && *x == op)
}

/// Replay every case whose name starts with one of `prefixes`, and fail
/// with each difference from C.
fn replay(prefixes: &[&str]) {
    let mut failures = Vec::new();
    let mut ncase = 0;
    for case in CASES {
        if !prefixes.iter().any(|p| case.name.starts_with(p)) {
            continue;
        }
        ncase += 1;
        let (got, dump) = run(case);
        for (i, ((op, expected), got)) in case.ops.iter().zip(&got).enumerate() {
            if !excluded(case, *op) && !got.matches(expected) {
                failures.push(format!(
                    "{} op {i} {op:?}:\n      C: {expected:?}\n   Rust: {got:?}",
                    case.name
                ));
            }
        }
        if dump != case.dump && !DUMP_EXCLUDED.iter().any(|(n, _)| *n == case.name) {
            failures.push(format!(
                "{}: dump differs\n--- C\n{}--- Rust\n{dump}",
                case.name, case.dump
            ));
        }
    }
    assert!(ncase > 0, "no case starts with any of {prefixes:?}");
    assert!(
        failures.is_empty(),
        "{} differences from C:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn object_and_mapping_names_match_the_c_library() {
    replay(OBJECT_AND_MAPPING);
}

#[test]
fn frame_names_match_the_c_library() {
    replay(FRAME);
}

#[test]
fn skyframe_names_match_the_c_library() {
    replay(SKY);
}

#[test]
fn spectral_names_match_the_c_library() {
    replay(SPECTRAL);
}

#[test]
fn flux_names_match_the_c_library() {
    replay(FLUX);
}

#[test]
fn time_and_compound_names_match_the_c_library() {
    replay(TIME_AND_COMPOUND);
}

#[test]
fn frameset_names_match_the_c_library() {
    replay(FRAMESET);
}

#[test]
fn plot_names_match_the_c_library() {
    replay(PLOT);
}

#[test]
fn fitschan_names_match_the_c_library() {
    replay(FITSCHAN);
}

/// The integers of a settings string are the enums of the typed attributes,
/// also those that name no value of their own, as `PolyTan=5` does.
#[test]
fn integer_settings_are_the_typed_values() {
    use {Full as F, PolyTan as P, ReportLevel as R, SipReplace as S};
    let cases = [
        (-7, S::Iterate, P::Auto, F::Minimal, R::None),
        (-1, S::Iterate, P::Auto, F::Minimal, R::None),
        (0, S::No, P::No, F::Standard, R::None),
        (1, S::PolyFit, P::Yes, F::Maximum, R::Changes),
        (2, S::PolyFit, P::Yes, F::Maximum, R::Defaults),
        (3, S::PolyFit, P::Yes, F::Maximum, R::All),
        (5, S::PolyFit, P::Yes, F::Maximum, R::All),
    ];
    for (n, sip_replace, poly_tan, full, report_level) in cases {
        let mut fc = FitsChan::new().unwrap();
        fc.set_attributes(&format!(
            "SipReplace={n},PolyTan={n},Full={n},ReportLevel={n},ForceTab={n},SipOK={n},\
             IgnoreBadAlt={n}"
        ))
        .unwrap();
        assert_eq!(fc.sip_replace(), sip_replace, "SipReplace={n}");
        assert_eq!(fc.poly_tan(), poly_tan, "PolyTan={n}");
        assert_eq!(fc.force_tab(), n != 0, "ForceTab={n}");
        assert_eq!(fc.sip_ok(), n != 0, "SipOK={n}");
        assert_eq!(fc.ignore_bad_alt(), n != 0, "IgnoreBadAlt={n}");
        assert_eq!(fc.config().full(), full, "Full={n}");
        assert_eq!(fc.config().report_level(), report_level, "ReportLevel={n}");
    }
}

/// A typed value has the integer C gives it, by name and in a dump.
#[test]
fn typed_values_are_the_integers_of_c() {
    let mut fc = FitsChan::new().unwrap();
    for (sip_replace, text) in [
        (SipReplace::Iterate, "-1"),
        (SipReplace::No, "0"),
        (SipReplace::PolyFit, "1"),
    ] {
        fc.set_sip_replace(sip_replace);
        assert_eq!(fc.get_attribute("SipReplace").unwrap(), text);
    }
    for (poly_tan, text) in [
        (PolyTan::Auto, "-1"),
        (PolyTan::No, "0"),
        (PolyTan::Yes, "1"),
    ] {
        fc.set_poly_tan(poly_tan);
        assert_eq!(fc.get_attribute("PolyTan").unwrap(), text);
    }
    for (flag, text) in [(false, "0"), (true, "1")] {
        fc.set_force_tab(flag);
        fc.set_sip_ok(flag);
        fc.set_ignore_bad_alt(flag);
        for name in ["ForceTab", "SipOK", "IgnoreBadAlt"] {
            assert_eq!(fc.get_attribute(name).unwrap(), text, "{name}");
        }
    }
    for (full, text) in [
        (Full::Minimal, "-1"),
        (Full::Standard, "0"),
        (Full::Maximum, "1"),
    ] {
        fc.config_mut().set_full(full);
        assert_eq!(fc.get_attribute("Full").unwrap(), text);
    }
    for (level, text) in [
        (ReportLevel::None, "0"),
        (ReportLevel::Changes, "1"),
        (ReportLevel::Defaults, "2"),
        (ReportLevel::All, "3"),
    ] {
        fc.config_mut().set_report_level(level);
        assert_eq!(fc.get_attribute("ReportLevel").unwrap(), text);
    }
}

/// A dump keeps the integer an attribute was given where C's does.
#[test]
fn a_dump_keeps_the_integer_of_a_setting() {
    let mut fc = FitsChan::new().unwrap();
    fc.set_attributes("PolyTan=5,ForceTab=4,ReportLevel=7,SipOK=6,IgnoreBadAlt=3")
        .unwrap();
    let text = AnyObject::FitsChan(Box::new(fc))
        .to_native_string()
        .unwrap();
    let AnyObject::FitsChan(mut back) = from_native_string(&text).unwrap() else {
        panic!("expected a FitsChan");
    };
    assert_eq!(back.get_attribute("PolyTan").unwrap(), "5");
    assert_eq!(back.poly_tan(), PolyTan::Yes);
    assert_eq!(back.get_attribute("ForceTab").unwrap(), "4");
    assert!(back.force_tab());
    assert_eq!(back.get_attribute("SipOK").unwrap(), "6");
    assert!(back.sip_ok());
    assert_eq!(back.get_attribute("IgnoreBadAlt").unwrap(), "3");
    assert!(back.ignore_bad_alt());
    assert_eq!(back.get_attribute("ReportLevel").unwrap(), "7");
    assert_eq!(back.config().report_level(), ReportLevel::All);
}

/// C's attribute functions call each other without end for a Top, Bottom
/// or Direction given without an index and with a value that is not a
/// number, on a Frame class of one axis that takes those names without an
/// index (`c-library-quirks.md`), so there is no C outcome to compare with.
/// The port reports the Axis object's error, as it does for a plain Frame.
#[test]
fn an_unreadable_axis_value_without_an_index_is_an_error() {
    use starlink_ast::frames::{SpecFrame, SpecSystem};
    let mut spec = SpecFrame::new(SpecSystem::Freq);
    for setting in ["Top=high", "Bottom=low", "Direction=x"] {
        let err = spec.set_attributes(setting).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Badat, "{setting}");
        assert_eq!(
            err.message(),
            format!(
                "astSet: The attribute setting \"{}\" is invalid for a Axis.",
                setting.to_lowercase()
            )
        );
    }
    // A value that can be read still goes through.
    spec.set_attributes("Top=5").unwrap();
    assert_eq!(spec.get_attribute("Top").unwrap(), "5");
    // Through a CmpFrame, which hands the setting to the SpecFrame, the
    // error is the CmpFrame's own.
    let mut cmp = starlink_ast::frames::CmpFrame::new(
        Box::new(spec),
        Box::new(starlink_ast::frames::SkyFrame::new(
            starlink_ast::frames::SkySystem::Icrs,
        )),
    )
    .unwrap();
    let err = cmp.set_attributes("Top(1)=high").unwrap_err();
    assert_eq!(
        err.message(),
        "astSet: The attribute setting \"top(1)=high\" is invalid for the given CmpFrame."
    );
}

#[test]
fn cases_with_no_rust_value_still_differ() {
    for &(name, op, reason) in NO_RUST_VALUE_EXCLUDED {
        let case = CASES
            .iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("no case {name}"));
        let (got, _) = run(case);
        let i = case
            .ops
            .iter()
            .position(|(x, _)| *x == op)
            .unwrap_or_else(|| panic!("{name} has no operation {op:?}"));
        assert!(
            !got[i].matches(&case.ops[i].1),
            "{name} {op:?} now matches C; remove it from NO_RUST_VALUE_EXCLUDED ({reason})"
        );
    }
}

/// A used value got through a caller's backend is the one the default
/// backend gives, for a backend with the same page.
#[test]
fn used_values_can_be_got_through_a_given_backend() {
    let case = CASES.iter().find(|c| c.name == "plot_used").unwrap();
    let AnyObject::Plot(mut plot) = from_native_string(case.object).unwrap() else {
        panic!("plot_used is not a Plot");
    };
    for name in ["Gap(1)", " edge ( 2 ) ", "Labelling", "Title"] {
        let mut grf = starlink_ast::grf::LogGrf::new(std::io::sink());
        assert_eq!(
            plot.get_attribute_with_grf(name, &mut grf).unwrap(),
            plot.get_attribute(name).unwrap(),
            "{name}"
        );
    }
    let mut grf = starlink_ast::grf::LogGrf::new(std::io::sink());
    let err = plot.get_attribute_with_grf(" ", &mut grf).unwrap_err();
    assert_eq!(
        err.message(),
        "astGet(Plot): A blank attribute name was given."
    );
}

/// Text that is not ASCII, where a unit is read, gives an error or a value
/// rather than a panic. The C library reads such text byte by byte.
#[test]
fn units_that_are_not_ascii_do_not_panic() {
    use starlink_ast::frames::{DSBSpecFrame, SpecFrame, SpecSystem, TimeFrame};
    let mut spec = SpecFrame::new(SpecSystem::Freq);
    for setting in ["RestFreq=1 é", "SpecOrigin=1 é", "RestFreq=1 mé"] {
        assert!(spec.set_attributes(setting).is_err(), "{setting}");
    }
    let mut dsb = DSBSpecFrame::new(SpecSystem::Freq);
    assert!(dsb.set_attributes("IF=1 é").is_err());
    let mut time = TimeFrame::new(starlink_ast::frames::TimeSystem::Mjd);
    assert!(time.set_attributes("TimeOrigin=1 é").is_err());
    for frame in [
        &mut spec as &mut dyn Frame,
        &mut dsb as &mut dyn Frame,
        &mut time as &mut dyn Frame,
    ] {
        frame.set_attributes("Unit(1)=é").unwrap();
        assert_eq!(frame.get_attribute("Unit(1)").unwrap(), "é");
        frame.clear_attributes("Unit(1)").unwrap();
        // A change of Unit is applied to a Label that is set, which reads
        // the units.
        frame.set_attributes("Label(1)=é").unwrap();
        let err = frame.set_attributes("Unit(1)=é").unwrap_err();
        assert_eq!(err.message(), "Illegal character 'é' found.");
        for unit in [
            "éHz", "kmé/s", "é**2", "log(é)", "μm", "Å", "°", "é é", "(é)", "é^é", "sqrt(é)",
            "exp(é", "1éHz", "é*m", "m/é", "ÅÅ", "10**é",
        ] {
            let _ = frame.set_attributes(&format!("Unit(1)={unit}"));
            let _ = frame.get_attribute("Unit(1)");
            let _ = frame.get_attribute("NormUnit(1)");
            let _ = frame.get_attribute("Label(1)");
        }
    }
    let mut spec = SpecFrame::new(SpecSystem::Freq);
    for unit in ["μm", "Å", "kHé", "é**2", "log(é)", "é/é"] {
        let _ = spec.set_attributes(&format!("RestFreq=1 {unit}"));
        let _ = spec.set_attributes(&format!("SpecOrigin=1 {unit}"));
    }
}

/// A spectral axis in micrometres or Ångströms written as scientific plots
/// write them, with the micro sign or Greek mu and the Ångström sign,
/// converts as one in "um" or "Angstrom" does.
#[test]
fn unicode_units_convert() {
    use starlink_ast::coords::PointSet;
    use starlink_ast::frames::{FrameRef, FrameSearch, SpecFrame, SpecSystem};
    let mut micro = SpecFrame::new(SpecSystem::Wavelen);
    micro
        .set_attributes("Unit=\u{3bc}m,Label=\u{3bb} (\u{3bc}m)")
        .unwrap();
    assert_eq!(micro.get_attribute("Unit").unwrap(), "\u{3bc}m");
    for angstrom in ["\u{c5}", "\u{212b}"] {
        let mut ang = SpecFrame::new(SpecSystem::Wavelen);
        ang.set_attribute("Unit", angstrom).unwrap();
        let fs = micro
            .convert_to(&mut ang, &[])
            .unwrap()
            .expect("a conversion");
        let map = fs.mapping(FrameRef::Base, FrameRef::Current).unwrap();
        let out = map.transform(&PointSet::from_rows([[1.5]]), true).unwrap();
        assert!(
            (out.point(0)[0] - 15000.0).abs() < 1e-8,
            "{angstrom}: {:?}",
            out.point(0)
        );
    }
}

#[test]
fn excluded_dumps_still_differ() {
    for &(name, reason) in DUMP_EXCLUDED {
        let case = CASES
            .iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("no case {name}"));
        let (_, dump) = run(case);
        assert_ne!(
            dump, case.dump,
            "{name}'s dump now matches C; remove it from DUMP_EXCLUDED ({reason})"
        );
    }
}

#[test]
fn every_case_is_replayed() {
    let replayed = [
        OBJECT_AND_MAPPING,
        FRAME,
        SKY,
        SPECTRAL,
        FLUX,
        TIME_AND_COMPOUND,
        FRAMESET,
        PLOT,
        FITSCHAN,
    ];
    for case in CASES {
        assert!(
            replayed
                .iter()
                .any(|set| set.iter().any(|p| case.name.starts_with(p))),
            "no test replays the case {}",
            case.name
        );
    }
}

#[test]
fn has_attribute_is_true_where_get_succeeds() {
    use starlink_ast::frames::{BasicFrameBuilder, SkyFrame, SkySystem};
    let mut sky = SkyFrame::new(SkySystem::Icrs);
    assert!(sky.has_attribute("Equinox"));
    assert!(sky.has_attribute(" equinox "));
    assert!(sky.has_attribute("IsLatAxis(2)"));
    let mut basic = BasicFrameBuilder::new(2).build().unwrap();
    assert!(!basic.has_attribute("Equinox"));
    assert!(!basic.has_attribute("Eqinox"));
    assert!(!basic.has_attribute("IsLatAxis(1)"));
    assert!(!basic.has_attribute(""));
    assert!(!basic.has_attribute("   "));
    // A get of RefCount fails in the port, which counts no handles.
    assert!(!basic.has_attribute("RefCount"));
    let mut chan = FitsChan::new().unwrap();
    assert!(chan.has_attribute("Encoding"));
    assert!(!chan.has_attribute("Equinox"));
}
