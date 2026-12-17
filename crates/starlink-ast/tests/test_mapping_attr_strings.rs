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
use starlink_ast::error::{AstResult, ErrorCode};
use starlink_ast::frames::{FrameSet, SkyFrame, SkySystem};
use starlink_ast::mappings::{Mapping, UnitMap};
use starlink_ast::{AnyObject, from_native_string};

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
    let obj = from_native_string(case.object)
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

#[test]
fn mapping_attributes_by_name_match_c() {
    let mut failures = Vec::new();
    for case in CASES {
        let (got, dump) = run(case);
        for (i, ((op, expected), got)) in case.ops.iter().zip(&got).enumerate() {
            if !got.matches(expected) {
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
