// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Attributes set, read, tested and cleared by name on a Mapping that is not
//! a Frame, held as a `dyn Mapping`, against the C library.
//!
//! There is no C ancestor in `ast_tester/`: the cases are those of
//! `tools/oracle_fixtures/mapping_attr_strings_probe.c`, which applies each
//! string to a Mapping built by the C library and records what `astSet`,
//! `astGetC`, `astTest` and `astClear` do with it, and the Mapping's Native
//! dump afterwards. Each case starts from the Native text C wrote for the
//! Mapping, so both libraries work on the same one.

use crate::common::native_dump;
// Generated; formatted by its generator rather than rustfmt.
#[rustfmt::skip]
#[path = "mapping_attr_strings_oracle/cases.rs"]
mod cases;

use cases::{CASES, Case, Op, Out};
use starlink_ast::attributes::Attributes;
use starlink_ast::classes::{class_is_a, class_parents};
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::{Points, PointsMut};
use starlink_ast::error::{AstResult, ErrorCode};
use starlink_ast::frames::{
    BasicFrameBuilder, CmpFrame, FrameSet, SkyFrame, SkySystem, SpecFrame, SpecSystem,
};
use starlink_ast::mappings::{
    IntraFlags, IntraMap, IntraRegistry, IntraTransform, Mapping, UnitMap,
};
use starlink_ast::regions::CircleBuilder;
use starlink_ast::{AnyObject, from_native_string_with};
use std::sync::Arc;

/// The transformation the probe registers for its IntraMap: forward y = 2x,
/// inverse x = y/2.
struct Double;

impl IntraTransform for Double {
    fn name(&self) -> &str {
        "double"
    }
    fn nin(&self) -> Option<usize> {
        Some(1)
    }
    fn nout(&self) -> Option<usize> {
        Some(1)
    }
    fn flags(&self) -> IntraFlags {
        IntraFlags {
            simp_fi: true,
            simp_if: true,
            ..IntraFlags::default()
        }
    }
    fn purpose(&self) -> &str {
        "Double the value"
    }
    fn author(&self) -> &str {
        "AST test suite"
    }
    fn contact(&self) -> &str {
        "starlink-ast"
    }
    fn transform(
        &self,
        _map: &IntraMap,
        input: &Points<'_>,
        forward: bool,
        out: &mut PointsMut<'_>,
    ) -> AstResult<()> {
        for ip in 0..input.npoint() {
            let x = input.point(ip)[0];
            out.point_mut(ip)[0] = match (x == BAD_VALUE, forward) {
                (true, _) => BAD_VALUE,
                (false, true) => 2.0 * x,
                (false, false) => 0.5 * x,
            };
        }
        Ok(())
    }
}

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

fn apply(target: &mut dyn Mapping, op: Op) -> Got {
    match op {
        Op::Set(settings) => Got::of(target.set_attributes(settings), |()| Got::Done),
        Op::SetC(name, value) => Got::of(target.set_attribute(name, value), |()| Got::Done),
        Op::Get(name) => Got::of(target.get_attribute(name), Got::Value),
        Op::Test(name) => Got::of(target.test_attribute(name), Got::Flag),
        Op::Clear(names) => Got::of(target.clear_attributes(names), |()| Got::Done),
    }
}

/// Run a case on the Mapping held as a `dyn Mapping`: what each operation
/// gave, and the Mapping's dump afterwards.
fn run(case: &Case) -> (Vec<Got>, String) {
    let mut registry = IntraRegistry::new();
    registry.register(Arc::new(Double)).unwrap();
    let obj = from_native_string_with(case.object, &registry)
        .unwrap_or_else(|e| panic!("{}: cannot read the object: {e}", case.name));
    assert_eq!(
        native_dump(&obj).unwrap(),
        case.object,
        "{}: the object does not write as C wrote it",
        case.name
    );
    let mut mapping: Box<dyn Mapping> = obj
        .into_mapping()
        .unwrap_or_else(|| panic!("{}: not a Mapping", case.name));
    let got = case
        .ops
        .iter()
        .map(|(op, _)| apply(mapping.as_mut(), *op))
        .collect();
    let back = AnyObject::from_mapping(mapping.as_ref()).unwrap();
    (got, native_dump(&back).unwrap())
}

/// Operations whose C outcome the port cannot give, each with its reason;
/// each is still run, and `cases_with_no_rust_value_still_differ` fails
/// when one starts to match.
const NO_RUST_VALUE_EXCLUDED: &[(&str, Op, &str)] = &[
    (
        "zoommap",
        Op::Set("UseDefs=0"),
        "a Mapping that is not a Frame or a Region stores no UseDefs",
    ),
    (
        "zoommap",
        Op::Get("UseDefs"),
        "a Mapping that is not a Frame or a Region stores no UseDefs, so it reads as 1",
    ),
    (
        "zoommap",
        Op::Test("UseDefs"),
        "a Mapping that is not a Frame or a Region stores no UseDefs, so it is never set",
    ),
    (
        "zoommap",
        Op::Clear("UseDefs"),
        "a Mapping that is not a Frame or a Region stores no UseDefs",
    ),
];

/// Whether operation `i` of `case` is excluded: the first occurrence of an
/// excluded operation after the case's first `UseDefs` setting.
fn excluded(case: &Case, i: usize) -> bool {
    let op = case.ops[i].0;
    NO_RUST_VALUE_EXCLUDED
        .iter()
        .any(|(name, x, _)| *name == case.name && *x == op)
        && Some(i) == excluded_position(case, op)
}

/// The position of the excluded operation `op` in `case`: its first
/// occurrence from the first set of `UseDefs` on, which is where C holds a
/// value the port does not.
fn excluded_position(case: &Case, op: Op) -> Option<usize> {
    let start = case
        .ops
        .iter()
        .position(|(x, _)| *x == Op::Set("UseDefs=0"))?;
    case.ops[start..]
        .iter()
        .position(|(x, _)| *x == op)
        .map(|i| start + i)
}

#[test]
fn mapping_attributes_by_name_match_c() {
    let mut failures = Vec::new();
    for case in CASES {
        let (got, dump) = run(case);
        for (i, ((op, expected), got)) in case.ops.iter().zip(&got).enumerate() {
            if !got.matches(expected) && !excluded(case, i) {
                failures.push(format!(
                    "{} op {i} {op:?}:\n      C: {expected:?}\n   Rust: {got:?}",
                    case.name
                ));
            }
        }
        if dump != case.dump {
            failures.push(format!(
                "{}: dump differs\n--- C\n{}--- Rust\n{dump}",
                case.name, case.dump
            ));
        }
    }
    assert!(CASES.len() >= 6, "only {} cases", CASES.len());
    assert!(
        failures.is_empty(),
        "{} differences from C:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Each operation of [`NO_RUST_VALUE_EXCLUDED`] still differs from C, so
/// the list cannot outlive the difference it records.
#[test]
fn cases_with_no_rust_value_still_differ() {
    for &(name, op, reason) in NO_RUST_VALUE_EXCLUDED {
        let case = CASES
            .iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("no case {name}"));
        let (got, _) = run(case);
        let i =
            excluded_position(case, op).unwrap_or_else(|| panic!("{name} has no operation {op:?}"));
        assert!(
            !got[i].matches(&case.ops[i].1),
            "{name} {op:?} now matches C; remove it from NO_RUST_VALUE_EXCLUDED ({reason})"
        );
    }
}

/// A Region held as a Mapping is refused by name, for a set, a get, a test
/// and a clear alike, rather than answered by the Mapping attributes alone,
/// since a Region's attribute strings are not yet ported.
#[test]
fn a_region_as_a_mapping_is_refused_by_name() {
    let circle = CircleBuilder::new(BasicFrameBuilder::new(2).build().unwrap(), vec![0.0, 0.0])
        .unwrap()
        .radius(1.0)
        .build()
        .unwrap();
    let mut map: Box<dyn Mapping> = Box::new(circle);
    let refused = |method: &str| {
        (
            ErrorCode::Badat,
            format!("{method}: Attribute strings are not yet supported for a Circle."),
        )
    };
    let err = map.set_attributes("Invert=1").unwrap_err();
    assert_eq!((err.code(), err.message().to_string()), refused("astSet"));
    let err = map.get_attribute("Nin").unwrap_err();
    assert_eq!((err.code(), err.message().to_string()), refused("astGet"));
    let err = map.test_attribute("Invert").unwrap_err();
    assert_eq!((err.code(), err.message().to_string()), refused("astTest"));
    let err = map.clear_attributes("Invert").unwrap_err();
    assert_eq!((err.code(), err.message().to_string()), refused("astClear"));
    assert!(!map.has_attribute("Nin"));
}

/// A CmpFrame held as a Mapping answers by name as it does held as a Frame,
/// its Frame attributes included.
#[test]
fn a_cmpframe_as_a_mapping_keeps_its_frame_chain() {
    let cmp = CmpFrame::new(
        Box::new(SkyFrame::new(SkySystem::Icrs)),
        Box::new(SpecFrame::new(SpecSystem::Freq)),
    )
    .unwrap();
    let mut frame = cmp.clone();
    let mut map: Box<dyn Mapping> = Box::new(cmp);
    for name in ["Class", "System", "Label(1)", "Label(3)", "Naxes", "Nin"] {
        assert_eq!(
            map.get_attribute(name).unwrap(),
            frame.get_attribute(name).unwrap(),
            "{name}"
        );
    }
    map.set_attributes("Label(3)=Frequency axis").unwrap();
    assert_eq!(map.get_attribute("Label(3)").unwrap(), "Frequency axis");
    assert!(map.test_attribute("Label(3)").unwrap());
    map.clear_attributes("Label(3)").unwrap();
    assert!(!map.test_attribute("Label(3)").unwrap());
    assert!(map.has_attribute("System"));
}

#[test]
fn a_frameset_as_a_mapping_keeps_its_frame_chain() {
    let mut fs: Box<dyn Mapping> =
        Box::new(FrameSet::new(Box::new(SkyFrame::new(SkySystem::Icrs))));
    fs.set_attributes("System=Galactic").unwrap();
    assert_eq!(fs.get_attribute("System").unwrap(), "GALACTIC");
    assert_eq!(fs.get_attribute("Class").unwrap(), "FrameSet");
    assert_eq!(fs.get_attribute("Nframe").unwrap(), "1");
    assert!(fs.test_attribute("System").unwrap());
    fs.clear_attributes("System").unwrap();
    assert_eq!(fs.get_attribute("System").unwrap(), "ICRS");
}

#[test]
fn use_defs_on_a_mapping_reads_as_default_and_is_not_stored() {
    let mut m: Box<dyn Mapping> = Box::new(UnitMap::new(1).unwrap());
    assert_eq!(m.get_attribute("UseDefs").unwrap(), "1");
    assert!(!m.test_attribute("UseDefs").unwrap());
    let err = m.set_attributes("UseDefs=0").unwrap_err();
    assert_eq!(err.code(), ErrorCode::Badat);
    assert!(m.clear_attributes("UseDefs").is_err());
    assert_eq!(m.get_attribute("UseDefs").unwrap(), "1");
}

#[test]
fn has_attribute_on_a_mapping() {
    let mut m: Box<dyn Mapping> = Box::new(UnitMap::new(2).unwrap());
    assert!(m.has_attribute("Nin"));
    assert!(m.has_attribute(" invert "));
    assert!(!m.has_attribute("Zoom"));
    assert!(!m.has_attribute("System"));
}

/// The attributes each Mapping class that is not a Frame adds to the
/// Mapping class's, as its C attribute functions name them: one row per
/// class, an empty list for a class whose C functions, if it has any, pass
/// every name to its parent.
const OWN_ATTRIBUTES: &[(&str, &[&str])] = &[
    ("ChebyMap", &["IterInverse", "NiterInverse", "TolInverse"]),
    ("CmpMap", &[]),
    ("DssMap", &[]),
    (
        "GrismMap",
        &[
            "GrismNR",
            "GrismNRP",
            "GrismWaveR",
            "GrismAlpha",
            "GrismG",
            "GrismM",
            "GrismEps",
            "GrismTheta",
        ],
    ),
    ("IntraMap", &["IntraFlag"]),
    ("LutMap", &["LutInterp", "LutEpsilon"]),
    ("MathMap", &["Seed", "SimpFI", "SimpIF"]),
    ("MatrixMap", &[]),
    ("NormMap", &[]),
    ("PcdMap", &["Disco", "PcdCen"]),
    ("PermMap", &[]),
    ("PolyMap", &["IterInverse", "NiterInverse", "TolInverse"]),
    ("RateMap", &[]),
    ("SelectorMap", &[]),
    ("ShiftMap", &[]),
    ("SlaMap", &[]),
    ("SpecMap", &[]),
    ("SphMap", &["UnitRadius", "PolarLong"]),
    (
        "SplineMap",
        &[
            "InvNiter", "InvTol", "OutUnit", "SplineKx", "SplineKy", "SplineNx", "SplineNy",
        ],
    ),
    ("SwitchMap", &[]),
    ("TimeMap", &[]),
    ("TranMap", &[]),
    ("UnitMap", &[]),
    ("UnitNormMap", &[]),
    (
        "WcsMap",
        &[
            "PV", "ProjP", "WcsType", "NatLat", "NatLon", "WcsAxis", "PVMax",
        ],
    ),
    ("WinMap", &[]),
    ("XphMap", &[]),
    ("ZoomMap", &["Zoom"]),
];

/// Every Mapping class that is not a Frame has a row in [`OWN_ATTRIBUTES`],
/// and every attribute a row names is set, read, tested or cleared by name in
/// a case of that class held to the C library, so a class or an attribute
/// cannot be left out of the attribute strings without this failing.
#[test]
fn every_mapping_class_has_its_attributes_held_to_c() {
    let mappings: Vec<&str> = class_parents()
        .map(|(class, _)| class)
        .filter(|class| {
            *class != "Mapping"
                && class_is_a(class, "Mapping") == Some(true)
                && class_is_a(class, "Frame") == Some(false)
        })
        .collect();
    let listed: Vec<&str> = OWN_ATTRIBUTES.iter().map(|(class, _)| *class).collect();
    let mut sorted = mappings.clone();
    sorted.sort_unstable();
    assert_eq!(
        listed, sorted,
        "OWN_ATTRIBUTES has one row per Mapping class, in order"
    );

    for (class, names) in OWN_ATTRIBUTES {
        let ops: Vec<String> = CASES
            .iter()
            .filter(|case| case.object.starts_with(&format!(" Begin {class} ")))
            .flat_map(|case| case.ops.iter())
            .map(|(op, _)| match op {
                Op::Set(text) | Op::Get(text) | Op::Test(text) | Op::Clear(text) => {
                    text.trim().to_lowercase()
                }
                Op::SetC(name, _) => name.trim().to_lowercase(),
            })
            .collect();
        for name in *names {
            let name = name.to_lowercase();
            assert!(
                ops.iter().any(|op| op.starts_with(&name)),
                "{class}: no case of mapping_attr_strings_probe.c uses its attribute {name}"
            );
        }
    }
}
