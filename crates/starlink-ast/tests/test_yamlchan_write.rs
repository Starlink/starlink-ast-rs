// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Writing ASDF through a YamlChan, against what the C library writes.
//!
//! The write oracle is `tests/yamlchan_write_oracle/`, indexed by its
//! `cases.txt`, whose layout the directory's `README.md` describes: each case
//! is an Object, the settings of the YamlChan that writes it, and what the C
//! library built with libyaml gave, a document, nothing, or an error.
//! Each case, whose root is a Mapping, a Frame or a FrameSet, is written here
//! through the public API and must give C's outcome: the same document,
//! compared byte for byte on macOS aarch64, where the oracle was captured,
//! and elsewhere line by line and token by token with numbers within libm
//! rounding; 0 with nothing written; or C's error code and messages.
//! Each case's `root` must name the class of its Object, and each Object is
//! written twice, the second write giving the same outcome and text as the
//! first and the Object's Native dump the same after the writes as before.
//!
//! Each document of the oracle is read back by the port and compared with
//! what C reads back from it, a Native dump compared as the reader's tests
//! compare dumps, or C's error; and each FrameSet read back must transform
//! points as the FrameSet written does, forward and inverse.
//!
//! A case whose outcome differs from C's for a reason the port keeps is
//! listed in `WRITE_ORACLE_EXCLUDED`, a document the port reads back
//! differently from C in `WRITE_READ_BACK_EXCLUDED`, or with only its
//! `IsSimp` cards different in `READ_BACK_ISSIMP_LICENSED`, and a FrameSet whose
//! read-back transforms differently in `TRANSFORM_ROUND_TRIP_EXCLUDED` or,
//! within a wider tolerance, `TRANSFORM_INVERSE_RELAXED`; a companion test
//! checks that each listed case still differs.
//!
//! C ancestor of the oracle: none; it is captured by
//! `tools/oracle_fixtures/yaml_write_probe.c`.
//!
//! C ancestor of the tests after the oracle's: `ast_tester/testyamlchan.c`,
//! whose writing tests are each a test here of the C name without its
//! `test_` prefix: `imaging_wcs_roundtrip`, `tansip_wcs_roundtrip`,
//! `lsst_wcs_roundtrip`, `sphmap_roundtrip`, `divide_roundtrip`,
//! `affine_roundtrip`, `chebymap_roundtrips`, `constant_polynomial`,
//! `earthlocation`, `fitswcs_imaging_roundtrip`,
//! `fitswcs_imaging_handbuilt`, `write_unsupported_frame`,
//! `zenithal_perspective_roundtrip`, `number_text`,
//! `permmap_cycle_roundtrip` and every `write_*`.
//! `test_yamlchan` has the reading tests and the read halves.
//! They differ from C in these ways:
//!
//! - C writes to and reads from files through SinkFile and SourceFile; these
//!   write to and read from strings.
//! - C's `check_equal_transforms` applies the inverse of the first FrameSet
//!   to the outputs of both, and `check_equal_transforms` here does the
//!   same.
//! - `write_divide_hidden_inversion` reads its three FrameSets from the
//!   Native dumps the oracle's probe made by C's steps, since a CmpMap of
//!   the port owns its components and cannot have one inverted behind it;
//!   for the same reason `write_component_affine` leaves out C's write
//!   after the parallel CmpMap's own Invert attribute is changed back,
//!   which the oracle case `notasdf-component-affine-reset` holds.
//! - `write_repeated_mapping` holds two MatrixMaps where C's CmpMap holds
//!   one MatrixMap twice, since a CmpMap of the port owns each component.
//! - `write_keeps_invert` compares Native dumps only; C also asks whether
//!   each Invert attribute is set, which a write through `&AnyObject` cannot
//!   change.
//! - `write_long_document` checks that the port refuses to read back the
//!   document of its chain of 120 Mappings, nested more deeply than the
//!   port's reader admits, which C reads back.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::constants::{
    MAX_YAML_MAPPING_NESTING, MAX_YAML_WRITE_NESTING, MAX_YAML_WRITE_POLYNOMIAL_VALUES,
    MAX_YAML_WRITE_STEP_DEPTH,
};
use starlink_ast::coords::PointSet;
use starlink_ast::error::{AstError, AstResult, ErrorCode};
use starlink_ast::frames::{
    BasicFrame, BasicFrameBuilder, Frame, FrameRef, FrameSet, SkyFrame, SkySystem, SpecFrame,
    SpecSystem,
};
use starlink_ast::keymap::KeyMap;
use starlink_ast::mappings::{
    ChebyMap, CmpMap, Composition, DynMapping, LutMap, Mapping, MathMap, MatrixMap, PermMap,
    PolyMap, PolyTerm, ShiftMap, SphMap, TranMap, UnitMap, WcsMap, WcsProjection, WinMap, ZoomMap,
};
use starlink_ast::{AnyObject, Channel, NativeChannel, YamlChan, YamlEncoding};

use super::common::{c_name, tokens_within_libm_rounding};

/// The cases whose outcome the port does not compare with C's, each with the
/// reason.
const WRITE_ORACLE_EXCLUDED: &[(&str, &str)] = &[];

/// The number of cases that are compared with C's outcome: those of
/// `cases.txt`, less the excluded ones.
const COMPARED: usize = 650;

/// The directory of the write oracle.
fn oracle_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/yamlchan_write_oracle")
}

/// What C gave for a case.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Expect {
    /// A document.
    Asdf,
    /// 0, with nothing written.
    Nothing,
    /// An error.
    Error,
}

/// One row of `cases.txt`.
#[derive(Debug)]
struct Case {
    name: String,
    /// The Native file, relative to the oracle directory, or `None` for an
    /// Object built in code.
    native: Option<String>,
    root: String,
    indent: Option<i32>,
    preserve_name: bool,
    expect: Expect,
}

/// The rows of `cases.txt`.
fn cases() -> Vec<Case> {
    let text = fs::read_to_string(oracle_dir().join("cases.txt")).unwrap();
    let mut cases = Vec::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap().trim();
        if line.is_empty() {
            continue;
        }
        let mut fields = line.split_whitespace();
        let name = fields.next().unwrap().to_string();
        let mut case = Case {
            name,
            native: None,
            root: String::new(),
            indent: None,
            preserve_name: false,
            expect: Expect::Asdf,
        };
        for field in fields {
            let (key, value) = field
                .split_once('=')
                .unwrap_or_else(|| panic!("{}: bad field {field}", case.name));
            match key {
                "input" => {
                    case.native = match value {
                        "built" => None,
                        _ => Some(value.strip_prefix("native:").unwrap().to_string()),
                    }
                }
                "root" => case.root = value.to_string(),
                "indent" => case.indent = Some(value.parse().unwrap()),
                "preservename" => case.preserve_name = value == "1",
                "expect" => {
                    case.expect = match value {
                        "asdf" => Expect::Asdf,
                        "nothing" => Expect::Nothing,
                        "error" => Expect::Error,
                        _ => panic!("{}: bad expect {value}", case.name),
                    }
                }
                _ => panic!("{}: unknown field {key}", case.name),
            }
        }
        cases.push(case);
    }
    cases
}

/// A FrameSet of the Frames `f1` and `f2` joined by `map`, as the probe
/// builds one.
fn fs2(f1: BasicFrame, map: DynMapping, f2: BasicFrame) -> AnyObject {
    let mut fs = FrameSet::new(Box::new(f1));
    fs.add_frame(FrameRef::Base, map, Box::new(f2)).unwrap();
    AnyObject::FrameSet(fs)
}

/// A basic Frame of `naxes` axes in the Domain `domain`.
fn domain_frame(naxes: usize, domain: &str) -> BasicFrame {
    BasicFrameBuilder::new(naxes)
        .domain(domain)
        .build()
        .unwrap()
}

/// `map` between Frames of the Domains PIXEL and WORLD.
fn plain(map: DynMapping) -> AnyObject {
    let (nin, nout) = (map.nin(), map.nout());
    fs2(domain_frame(nin, "PIXEL"), map, domain_frame(nout, "WORLD"))
}

/// The value the probe names `name`.
fn value_of(name: &str) -> f64 {
    match name {
        "bad" => BAD_VALUE,
        "nan" => f64::NAN,
        "inf" => f64::INFINITY,
        "minus-inf" => f64::NEG_INFINITY,
        "minus-zero" => -0.0,
        _ => panic!("{name}: no value"),
    }
}

/// A PolyMap of one input and output with `n` terms, of powers 0 to n - 1,
/// whose coefficients are 1.5 times their power plus 0.25.
fn size_poly(n: usize) -> DynMapping {
    let terms: Vec<PolyTerm> = (0..n)
        .map(|i| PolyTerm {
            coeff: 1.5 * i as f64 + 0.25,
            powers: vec![i],
            out_axis: 1,
        })
        .collect();
    Box::new(PolyMap::new(1, 1, &terms, None).unwrap())
}

/// A series CmpMap of `n` ShiftMaps and ZoomMaps of one axis in turn, each
/// added after the CmpMap of the ones before.
fn size_chain(n: usize) -> DynMapping {
    let mut map: DynMapping = Box::new(ShiftMap::new([0.5]).unwrap());
    for i in 1..n {
        let next: DynMapping = if i % 2 == 1 {
            Box::new(ZoomMap::new(1, i as f64 + 2.0).unwrap())
        } else {
            Box::new(ShiftMap::new([i as f64 + 0.5]).unwrap())
        };
        map = Box::new(CmpMap::new(map, next, Composition::Series).unwrap());
    }
    map
}

/// The Object of a case built in code, as the probe builds it.
fn built(name: &str) -> AnyObject {
    if let Some(rest) = name.strip_prefix("value-") {
        if let Some(value) = rest.strip_suffix("-shift") {
            return plain(Box::new(ShiftMap::new([value_of(value)]).unwrap()));
        }
        if let Some(value) = rest.strip_suffix("-matrix") {
            let matrix = ndarray::array![[value_of(value), 1.0], [-1.0, 2.0]];
            return plain(Box::new(MatrixMap::new(matrix).unwrap()));
        }
    }
    if let Some(rest) = name.strip_prefix("size-poly-") {
        let (n, dom) = match rest.split_once("-dom") {
            Some((n, dom)) => (n, dom.parse().unwrap()),
            None => (rest, 0),
        };
        let base = domain_frame(1, &format!("PIXEL{}", "X".repeat(dom)));
        return fs2(
            base,
            size_poly(n.parse().unwrap()),
            domain_frame(1, "WORLD"),
        );
    }
    if let Some(n) = name.strip_prefix("size-chain-") {
        return plain(size_chain(n.parse().unwrap()));
    }
    match name {
        // A CmpMap the probe writes once while inverted, then inverts back.
        "notasdf-affine-after-inverted-write" => {
            let matrix = MatrixMap::new(ndarray::array![[0.6, -0.8], [0.8, 0.6]]).unwrap();
            let shift = ShiftMap::new([100.0, -50.0]).unwrap();
            let mut map =
                CmpMap::new(Box::new(matrix), Box::new(shift), Composition::Series).unwrap();
            map.invert();
            YamlChan::with_string_sink()
                .write(&AnyObject::CmpMap(map.clone()))
                .unwrap();
            map.invert();
            AnyObject::CmpMap(map)
        }
        // The affine of `notasdf-component-affine`, which the probe writes
        // inverted alone after the series CmpMap holding it.
        "notasdf-component-after-write" => {
            let shift = ShiftMap::new([1.0, 2.0]).unwrap();
            let matrix = MatrixMap::new(ndarray::array![[0.6, -0.8], [0.8, 0.6]]).unwrap();
            let g = CmpMap::new(Box::new(shift), Box::new(matrix), Composition::Series).unwrap();
            let mut c = CmpMap::new(
                Box::new(g.clone()),
                Box::new(UnitMap::new(1).unwrap()),
                Composition::Parallel,
            )
            .unwrap();
            c.invert();
            let p = CmpMap::new(
                Box::new(c),
                Box::new(ZoomMap::new(3, 2.0).unwrap()),
                Composition::Series,
            )
            .unwrap();
            YamlChan::with_string_sink()
                .write(&AnyObject::CmpMap(p))
                .unwrap();
            let mut g = g;
            g.invert();
            AnyObject::CmpMap(g)
        }
        // A CmpMap with an Ident holding an inverted affine, which the probe
        // writes, then writes another CmpMap holding the affine forward.
        "ident-affine-after-write" => {
            let shift = ShiftMap::new([1.0, 2.0]).unwrap();
            let matrix = MatrixMap::new(ndarray::array![[0.6, -0.8], [0.8, 0.6]]).unwrap();
            let g = CmpMap::new(Box::new(shift), Box::new(matrix), Composition::Series).unwrap();
            let mut inverse = g.clone();
            inverse.invert();
            let mut p = CmpMap::new(
                Box::new(inverse),
                Box::new(ZoomMap::new(2, 2.0).unwrap()),
                Composition::Series,
            )
            .unwrap();
            p.set_ident("keep");
            let q = CmpMap::new(
                Box::new(g),
                Box::new(ZoomMap::new(2, 3.0).unwrap()),
                Composition::Series,
            )
            .unwrap();
            let mut chan = YamlChan::with_string_sink();
            chan.write(&AnyObject::CmpMap(p.clone())).unwrap();
            chan.write(&AnyObject::CmpMap(q)).unwrap();
            AnyObject::CmpMap(p)
        }
        // One diagonal MatrixMap held twice, in its two directions, which the
        // probe's CmpMap holds as one Object.
        "repeated-matrixmap" => {
            let d = MatrixMap::diagonal(2, 2, &[2.0, 3.0]).unwrap();
            let mut dinv = d.clone();
            dinv.invert();
            let rotation = MatrixMap::new(ndarray::array![[0.6, -0.8], [0.8, 0.6]]).unwrap();
            let h1 = CmpMap::new(Box::new(dinv), Box::new(rotation), Composition::Series).unwrap();
            let h = CmpMap::new(
                Box::new(h1),
                Box::new(ShiftMap::new([1.0, 2.0]).unwrap()),
                Composition::Series,
            )
            .unwrap();
            AnyObject::CmpMap(CmpMap::new(Box::new(d), Box::new(h), Composition::Series).unwrap())
        }
        // The Mapping of the corpus fitswcs_imaging, as read, inverted.
        "fitswcs-imaging-inverted" => {
            let mut map = corpus_mapping("fitswcs_imaging");
            map.invert();
            AnyObject::from_mapping(map.as_ref()).unwrap()
        }
        _ => panic!("{name}: no builder"),
    }
}

/// The Object of `case`.
fn object(case: &Case) -> AnyObject {
    match &case.native {
        Some(file) => {
            let text = fs::read_to_string(oracle_dir().join(file)).unwrap();
            NativeChannel::from_string(&text)
                .read()
                .unwrap()
                .unwrap_or_else(|| panic!("{}: no Object", case.name))
        }
        None => built(&case.name),
    }
}

/// What a write of `obj` with the settings of `case` gives, and the text it
/// writes.
fn write(case: &Case, obj: &AnyObject) -> (AstResult<usize>, String) {
    let mut chan = YamlChan::with_string_sink();
    if let Some(indent) = case.indent {
        chan.set_indent(indent).unwrap();
    }
    if case.preserve_name {
        chan.set_preserve_name(true);
    }
    let result = chan.write(obj);
    (result, chan.into_string())
}

/// The code and messages of `err`, one to a line, as an `.error` file
/// holds them.
fn error_lines(err: &AstError) -> String {
    let mut text = format!("{}\n{}\n", c_name(err.code()), err.message());
    for ctx in err.context() {
        text.push_str(ctx);
        text.push('\n');
    }
    text
}

/// Whether the document `got` is the document `want` C wrote.
fn same_document(got: &str, want: &str) -> bool {
    got == want
        || (!cfg!(all(target_os = "macos", target_arch = "aarch64"))
            && tokens_within_libm_rounding(got, want))
}

/// `Ok` if a write of the Object of `case` gives what C gave, else what
/// differs.
fn compare(case: &Case) -> Result<(), String> {
    let obj = object(case);
    let name = &case.name;
    let class = match &obj {
        AnyObject::FrameSet(_) => "frameset",
        o if o.as_frame().is_some() => "frame",
        o if o.as_mapping().is_some() => "mapping",
        _ => "other",
    };
    if class != case.root {
        return Err(format!(
            "{name}: root={} but the Object is a {class}",
            case.root
        ));
    }
    let (result, text) = write(case, &obj);
    match case.expect {
        Expect::Asdf => {
            let want = fs::read_to_string(oracle_dir().join(format!("{name}.asdf"))).unwrap();
            match result {
                Ok(1) if same_document(&text, &want) => {}
                Ok(1) => return Err(format!("{name}: differs\n--- port\n{text}--- C\n{want}")),
                other => return Err(format!("{name}: gave {other:?}, C a document")),
            }
        }
        Expect::Nothing => match result {
            Ok(0) if text.is_empty() => {}
            other => return Err(format!("{name}: gave {other:?} and {text:?}, C 0")),
        },
        Expect::Error => {
            let want = fs::read_to_string(oracle_dir().join(format!("{name}.error"))).unwrap();
            match result {
                Err(err) if error_lines(&err) == want && text.is_empty() => {}
                Err(err) => {
                    return Err(format!(
                        "{name}: error\n{}and {text:?}, C\n{want}",
                        error_lines(&err)
                    ));
                }
                Ok(n) => return Err(format!("{name}: gave {n}, C an error")),
            }
        }
    }
    Ok(())
}

/// The result of a write as text, for comparing two writes.
fn outcome(result: &AstResult<usize>) -> String {
    match result {
        Ok(n) => n.to_string(),
        Err(err) => error_lines(err),
    }
}

/// Whether `name` is listed in `list`.
fn listed(list: &[(&str, &str)], name: &str) -> bool {
    list.iter().any(|(n, _)| *n == name)
}

/// Every case that is not excluded gives what C gave.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn cases_match_c() {
    let mut failures = Vec::new();
    let mut compared = 0;
    for case in cases() {
        if listed(WRITE_ORACLE_EXCLUDED, &case.name) {
            continue;
        }
        compared += 1;
        if let Err(diff) = compare(&case) {
            failures.push(diff);
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {compared} cases differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(
        compared, COMPARED,
        "the number of cases compared is not the number cases.txt holds"
    );
}

/// Each excluded case still differs from C, in the way its reason says.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn excluded_cases_still_differ() {
    let cases = cases();
    for (name, _) in WRITE_ORACLE_EXCLUDED {
        let case = cases
            .iter()
            .find(|c| c.name == *name)
            .unwrap_or_else(|| panic!("{name} is not a case"));
        assert!(
            compare(case).is_err(),
            "{name} gives what C gave; take it off its list"
        );
    }
}

/// Every case of `cases.txt` is named once, with a root the oracle knows,
/// and each excluded case is a case, listed once, with a reason.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn every_case_is_accounted_for() {
    let cases = cases();
    let mut names = BTreeSet::new();
    for case in &cases {
        assert!(names.insert(case.name.as_str()), "{} twice", case.name);
        assert!(
            ["mapping", "frame", "frameset"].contains(&case.root.as_str()),
            "{}: root {}",
            case.name,
            case.root
        );
    }
    let mut listed = BTreeSet::new();
    for (name, reason) in WRITE_ORACLE_EXCLUDED {
        assert!(names.contains(name), "{name} is not a case");
        assert!(listed.insert(*name), "{name} is listed twice");
        assert!(!reason.is_empty(), "{name} has no reason");
    }
    assert_eq!(cases.len(), COMPARED + WRITE_ORACLE_EXCLUDED.len());
}

/// Each case's Object has the same Native dump after it is written as
/// before, whatever the write gave, and a second write gives the outcome
/// and text of the first.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn written_objects_are_unchanged() {
    let mut failures = Vec::new();
    let mut checked = 0;
    for case in cases() {
        let obj = object(&case);
        let before = native_dump(&obj);
        let (result, text) = write(&case, &obj);
        let (again, text2) = write(&case, &obj);
        let after = native_dump(&obj);
        checked += 1;
        if after != before {
            failures.push(format!(
                "{}: the Object changed\n--- before\n{before}--- after\n{after}",
                case.name
            ));
        }
        if outcome(&again) != outcome(&result) || text2 != text {
            failures.push(format!("{}: a second write differs", case.name));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(checked, COMPARED + WRITE_ORACLE_EXCLUDED.len());
}

/// The Native dump of `obj`.
fn native_dump(obj: &AnyObject) -> String {
    let mut chan = NativeChannel::with_string_sink();
    chan.write(obj).unwrap();
    chan.into_string()
}

/// What the port reads from the document C wrote for `case`, with the
/// case's PreserveName: the Native dump of the Object read, or the error, in
/// the form of the case's `.readback.native` or `.readback.error` file, and
/// the Object.
fn read_back(case: &Case) -> (&'static str, String, Option<AnyObject>) {
    let text = fs::read_to_string(oracle_dir().join(format!("{}.asdf", case.name))).unwrap();
    let mut chan = YamlChan::from_string(&text);
    if case.preserve_name {
        chan.set_preserve_name(true);
    }
    match chan.read() {
        Ok(Some(obj)) => ("native", native_dump(&obj), Some(obj)),
        Ok(None) => ("error", "NULL\n".to_string(), None),
        Err(err) => ("error", error_lines(&err), None),
    }
}

/// `Ok` if what the port reads back from the document C wrote for `case` is
/// what C reads back from it, else what differs.
///
/// The dumps are compared as the reader's own tests compare Native dumps:
/// byte for byte on macOS aarch64, where the oracle was captured, and
/// elsewhere with numbers by `astEQUAL`.
fn compare_read_back(case: &Case) -> Result<Option<AnyObject>, String> {
    let name = &case.name;
    let (kind, got, obj) = read_back(case);
    let want = fs::read_to_string(oracle_dir().join(format!("{name}.readback.{kind}")));
    let (got, want) = match (want, licensed_issimp(name)) {
        (Ok(want), Some((port, c, _))) if kind == "native" => {
            let count = |text: &str| text.lines().filter(|l| is_issimp_line(l)).count();
            if (count(&got), count(&want)) != (port, c) {
                return Err(format!(
                    "{name}: {} IsSimp lines read back and {} in C's, licensed as {port} and {c}",
                    count(&got),
                    count(&want)
                ));
            }
            (strip_issimp(&got), Ok(strip_issimp(&want)))
        }
        (want, _) => (got, want),
    };
    let same = match &want {
        Ok(want) if kind == "native" => super::test_yamlchan::same_dump(&got, want),
        Ok(want) => &got == want,
        Err(_) => false,
    };
    if same {
        Ok(obj)
    } else {
        Err(format!(
            "{name}: read back --- port ({kind})\n{got}--- C\n{}",
            want.unwrap_or_else(|_| format!("no {name}.readback.{kind}\n"))
        ))
    }
}

/// Whether `line` of a Native dump is an `IsSimp` card.
fn is_issimp_line(line: &str) -> bool {
    line.trim_start().starts_with("IsSimp = ")
}

/// `text` without its `IsSimp` cards.
fn strip_issimp(text: &str) -> String {
    text.split_inclusive('\n')
        .filter(|l| !is_issimp_line(l))
        .collect()
}

/// The documents whose read-back is compared without its `IsSimp` cards,
/// whose numbers in the port's dump and C's are pinned instead.
///
/// Empty: every read-back gives C's `IsSimp` cards.
/// A document belongs here when its read-back differs from C's only in the
/// `IsSimp` records a simplification leaves, and the port's ownership model
/// is the reason, so the rest of the dump can still be compared exactly.
/// `excluded_read_backs_still_differ` fails when a listed case matches.
///
/// Fields: case, `IsSimp` cards in the port's dump, in C's, and the reason.
const READ_BACK_ISSIMP_LICENSED: &[(&str, usize, usize, &str)] = &[];

/// The pinned counts of `name` if it is in [`READ_BACK_ISSIMP_LICENSED`].
fn licensed_issimp(name: &str) -> Option<(usize, usize, &'static str)> {
    READ_BACK_ISSIMP_LICENSED
        .iter()
        .find(|(n, ..)| *n == name)
        .map(|&(_, port, c, reason)| (port, c, reason))
}

/// The documents the port reads back differently from C, each with the
/// reason and the first line of what the port reads back, which
/// `excluded_read_backs_still_differ` pins.
const WRITE_READ_BACK_EXCLUDED: &[(&str, &str, &str)] = &[(
    "size-chain-120",
    "the document nests its `compose`s 243 YAML levels deep, more deeply than the \
         port's reader admits (MAX_YAML_NESTING, 131 levels), so the port refuses it with \
         AST__YAML where C reads it to a FrameSet",
    "AST__YAML",
)];

/// The number of documents of the oracle, the cases of `expect=asdf`, each
/// of which is read back.
const READ_BACK: usize = 561;

/// The number of documents that read back to an Object: those whose root
/// is a `wcs`; C reads no other root.
const READ_BACK_OBJECTS: usize = 352;

/// Every document C wrote reads back, through the port, to the Object C
/// reads back from it, or fails as C's read fails.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn documents_read_back_as_c_reads_them() {
    let mut failures = Vec::new();
    let (mut compared, mut objects) = (0, 0);
    for case in cases() {
        if case.expect != Expect::Asdf
            || WRITE_READ_BACK_EXCLUDED
                .iter()
                .any(|(n, ..)| *n == case.name)
        {
            continue;
        }
        compared += 1;
        match compare_read_back(&case) {
            Ok(Some(_)) => objects += 1,
            Ok(None) => {}
            Err(diff) => failures.push(diff),
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {compared} documents read back differently:\n{}",
        failures.len(),
        failures.join("\n")
    );
    // Every excluded document is a `wcs`, which C reads to a FrameSet.
    assert_eq!(compared + WRITE_READ_BACK_EXCLUDED.len(), READ_BACK);
    assert_eq!(objects + WRITE_READ_BACK_EXCLUDED.len(), READ_BACK_OBJECTS);
}

/// Each document excluded from the read-back comparison is a document of
/// the oracle, listed once, and the port still reads it back differently
/// from C.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn excluded_read_backs_still_differ() {
    let cases = cases();
    let mut names = BTreeSet::new();
    for (name, reason, port_gives) in WRITE_READ_BACK_EXCLUDED {
        assert!(names.insert(*name), "{name} is listed twice");
        assert!(!reason.is_empty());
        let case = cases
            .iter()
            .find(|c| c.name == *name && c.expect == Expect::Asdf)
            .unwrap_or_else(|| panic!("{name} is not a document of the oracle"));
        assert!(
            compare_read_back(case).is_err(),
            "{name} now reads back as C reads it; take it off WRITE_READ_BACK_EXCLUDED"
        );
        let (_, got, _) = read_back(case);
        assert_eq!(
            got.lines().next(),
            Some(*port_gives),
            "{name} reads back differently from C in another way"
        );
    }
    for (name, _, _, reason) in READ_BACK_ISSIMP_LICENSED {
        assert!(names.insert(*name), "{name} is listed twice");
        assert!(!reason.is_empty());
        let case = cases
            .iter()
            .find(|c| c.name == *name && c.expect == Expect::Asdf)
            .unwrap_or_else(|| panic!("{name} is not a document of the oracle"));
        let (_, got, _) = read_back(case);
        let want =
            fs::read_to_string(oracle_dir().join(format!("{name}.readback.native"))).unwrap();
        assert!(
            !super::test_yamlchan::same_dump(&got, &want),
            "{name} now reads back as C reads it, IsSimp included; take it off \
             READ_BACK_ISSIMP_LICENSED"
        );
    }
}

/// The relative tolerance within which a FrameSet read back transforms
/// points as the FrameSet written does.
///
/// Every number is written with the digits that give it back exactly, so
/// the two differ only where the write merges or simplifies Mappings: a
/// scaling between degrees and radians merged into a matrix or a shift, or
/// a chain of Mappings applied as one. Each such step rounds once more than
/// the FrameSet written, a few units of the last place; a scaling merged
/// the wrong way gives a factor of 3283, and a lost Mapping a difference of
/// order one, so the tolerance tells rounding from a wrong document by many
/// orders of magnitude either way.
const ROUND_TRIP_RTOL: f64 = 1.0e-12;

/// Whether `got` is `want` within `rtol` of `1 + |want|`, a bad value and
/// NaN, which a Mapping takes as bad, counting as the same.
fn round_trip_close(got: f64, want: f64, rtol: f64) -> bool {
    let bad = |v: f64| v == BAD_VALUE || v.is_nan();
    if bad(got) || bad(want) {
        return bad(got) && bad(want);
    }
    got == want || (got - want).abs() <= rtol * (1.0 + want.abs())
}

/// Three points of `n` coordinates, each coordinate a value between 0.1 and
/// 1.2.
fn round_trip_points(n: usize) -> starlink_ast::coords::PointSet {
    let mut pts = starlink_ast::coords::PointSet::zeros(3, n);
    for i in 0..n {
        for (j, v) in pts.axis_mut(i).iter_mut().enumerate() {
            *v = 0.1 + 0.4 * j as f64 + 0.13 * i as f64;
        }
    }
    pts
}

/// `Ok` if `back` transforms the points of [`round_trip_points`] as `orig`
/// does, forward within [`ROUND_TRIP_RTOL`] and, where `orig` has an
/// inverse, backward from the points `orig` gives within `inverse_rtol`,
/// else what differs.
fn same_transformation(
    orig: &dyn Mapping,
    back: &dyn Mapping,
    inverse_rtol: f64,
) -> Result<(), String> {
    if orig.nin() != back.nin() || orig.nout() != back.nout() {
        return Err(format!(
            "{} inputs and {} outputs, written {} and {}",
            back.nin(),
            back.nout(),
            orig.nin(),
            orig.nout()
        ));
    }
    let pts = round_trip_points(orig.nin());
    let out = orig.transform(&pts, true).unwrap();
    let mut directions = vec![(true, pts, ROUND_TRIP_RTOL)];
    if orig.has_inverse() {
        directions.push((false, out, inverse_rtol));
    }
    for (forward, input, rtol) in &directions {
        let want = orig.transform(input, *forward).unwrap();
        let got = back
            .transform(input, *forward)
            .map_err(|e| format!("transforms with an error: {e}"))?;
        for axis in 0..want.ncoord() {
            for (i, (g, w)) in got.axis(axis).iter().zip(want.axis(axis)).enumerate() {
                if !round_trip_close(*g, *w, *rtol) {
                    return Err(format!(
                        "{} output {} of point {} is {g:e}, written {w:e}",
                        if *forward { "forward" } else { "inverse" },
                        axis + 1,
                        i + 1
                    ));
                }
            }
        }
    }
    Ok(())
}

/// The FrameSets whose transformation read back is not compared with the
/// one written, each with the reason.
const TRANSFORM_ROUND_TRIP_EXCLUDED: &[(&str, &str)] = &[(
    "size-chain-120",
    "the port does not read it back (WRITE_READ_BACK_EXCLUDED)",
)];

/// The FrameSets whose inverse transformation read back is compared within
/// a wider tolerance than [`ROUND_TRIP_RTOL`], each with the tolerance and
/// the reason.
///
/// Each is a FrameSet from pixel to sky coordinates of fine pixels. Both
/// inverses are applied to the same sky positions, but the Mapping read
/// back holds coefficients that differ from those written in the last bits,
/// and its inverse turns a difference in the last place of a sky coordinate,
/// some 2e-16 radians, into one of 2e-16 divided by the pixel scale; the
/// tolerance of each is that bound with a margin, and the
/// `excluded_round_trips_still_differ` test fails when a case needs it no
/// longer.
const TRANSFORM_INVERSE_RELAXED: &[(&str, f64, &str)] = &[
    (
        "corpus-imaging_wcs",
        5.0e-8,
        "1e-7 radians a pixel, 2e-9 pixel for the last place, and an inverse that undoes \
         the forward transformation only to 3.4e-9: the two inverses differ by up to 2.2e-8",
    ),
    (
        "settings-indent-1",
        5.0e-8,
        "corpus-imaging_wcs written with an Indent of 1",
    ),
    (
        "settings-indent-2",
        5.0e-8,
        "corpus-imaging_wcs written with an Indent of 2",
    ),
    (
        "settings-indent-4",
        5.0e-8,
        "corpus-imaging_wcs written with an Indent of 4",
    ),
    (
        "settings-indent-9",
        5.0e-8,
        "corpus-imaging_wcs written with an Indent of 9",
    ),
    (
        "settings-indent-10",
        5.0e-8,
        "corpus-imaging_wcs written with an Indent of 10",
    ),
    (
        "tyc-fitswcs-handbuilt",
        5.0e-9,
        "2.7e-7 radians a pixel, 8e-10 pixel for the last place: the two inverses differ by \
         up to 1.0e-9",
    ),
    (
        "settings-indent-1-fitswcs",
        5.0e-9,
        "tyc-fitswcs-handbuilt written with an Indent of 1",
    ),
    (
        "settings-indent-10-fitswcs",
        5.0e-9,
        "tyc-fitswcs-handbuilt written with an Indent of 10",
    ),
    (
        "tyc-tansip",
        1.0e-9,
        "a SIP distortion of 1e-6 radians a pixel, whose fitted inverse undoes the forward \
         transformation only to 1.6e-10: the two inverses differ by up to 3.6e-11",
    ),
    (
        "tyc-lsst",
        1.0e-9,
        "a distortion of 1e-6 radians a pixel, whose fitted inverse undoes the forward \
         transformation only to 1.5e-2: the two inverses differ by up to 1.9e-10",
    ),
];

/// The tolerance within which the inverse transformation of the FrameSet
/// read back for `name` is compared.
fn inverse_rtol(name: &str) -> f64 {
    TRANSFORM_INVERSE_RELAXED
        .iter()
        .find(|(n, _, _)| *n == name)
        .map_or(ROUND_TRIP_RTOL, |(_, rtol, _)| *rtol)
}

/// `Ok` if the FrameSet the port reads back from the document C wrote for
/// `case` transforms points as the Object written does, within the
/// tolerance of each direction, else what differs.
fn compare_round_trip(case: &Case, inverse_rtol: f64) -> Result<(), String> {
    let (_, _, back) = read_back(case);
    let Some(back) = back else {
        return Err(format!("{}: does not read back", case.name));
    };
    let obj = object(case);
    let (orig, back) = (obj.as_mapping().unwrap(), back.as_mapping().unwrap());
    same_transformation(orig, back, inverse_rtol).map_err(|diff| format!("{}: {diff}", case.name))
}

/// The cases of a FrameSet written as a document.
fn written_framesets() -> Vec<Case> {
    cases()
        .into_iter()
        .filter(|c| c.expect == Expect::Asdf && c.root == "frameset")
        .collect()
}

/// The number of FrameSets whose transformation is compared with that of
/// the FrameSet read back: every FrameSet written but the excluded ones.
const ROUND_TRIP: usize = 351;

/// Each FrameSet read back from the document C wrote for it transforms
/// points as the FrameSet written does, forward and, where it has one,
/// inverse.
///
/// This holds the values of the documents, where the byte comparison holds
/// only that they are C's: a scaling merged the wrong way, a Mapping
/// written in the wrong direction or a constant lost fails here.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn framesets_read_back_transform_points_as_written() {
    let mut failures = Vec::new();
    let mut compared = 0;
    for case in written_framesets() {
        if listed(TRANSFORM_ROUND_TRIP_EXCLUDED, &case.name) {
            continue;
        }
        compared += 1;
        if let Err(diff) = compare_round_trip(&case, inverse_rtol(&case.name)) {
            failures.push(diff);
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {compared} FrameSets read back transform differently:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(compared, ROUND_TRIP);
    assert_eq!(
        compared + TRANSFORM_ROUND_TRIP_EXCLUDED.len(),
        READ_BACK_OBJECTS
    );
}

/// Each FrameSet excluded from the comparison of transformations is a
/// FrameSet written, listed once, and still transforms differently read
/// back; each relaxed one is compared, and differs at [`ROUND_TRIP_RTOL`].
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn excluded_round_trips_still_differ() {
    let framesets = written_framesets();
    let find = |name: &str| {
        framesets
            .iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("{name} is not a FrameSet written"))
    };
    let mut names = BTreeSet::new();
    for (name, reason) in TRANSFORM_ROUND_TRIP_EXCLUDED {
        assert!(names.insert(*name), "{name} is listed twice");
        assert!(!reason.is_empty());
        assert!(
            compare_round_trip(find(name), ROUND_TRIP_RTOL).is_err(),
            "{name} now transforms as written; take it off TRANSFORM_ROUND_TRIP_EXCLUDED"
        );
    }
    for (name, rtol, reason) in TRANSFORM_INVERSE_RELAXED {
        assert!(names.insert(*name), "{name} is listed twice");
        assert!(!reason.is_empty() && *rtol > ROUND_TRIP_RTOL);
        assert!(
            compare_round_trip(find(name), ROUND_TRIP_RTOL).is_err(),
            "{name} now inverts within ROUND_TRIP_RTOL; take it off TRANSFORM_INVERSE_RELAXED"
        );
    }
}

/// A YamlChan writes a Mapping, a Frame and a FrameSet in the ASDF encoding,
/// and nothing for an Object that is not a Mapping; in the NATIVE encoding it
/// writes each, under its class name. `test_yamlchan_native` compares the
/// NATIVE documents with C's.
#[test]
fn the_encoding_decides_what_is_written() {
    let mut chan = YamlChan::with_string_sink();
    assert_eq!(
        chan.write(&AnyObject::KeyMap(Box::new(KeyMap::new())))
            .unwrap(),
        0
    );
    assert_eq!(chan.into_string(), "");

    let frame = BasicFrameBuilder::new(2).build().unwrap();
    let zoom = ZoomMap::new(1, 2.0).unwrap();
    let frameset = FrameSet::new(Box::new(frame.clone()));
    let objects = [
        (
            AnyObject::ZoomMap(zoom),
            "transform: !transform/scale-1.2.0\n",
        ),
        (
            AnyObject::BasicFrame(frame),
            "frame: !<tag:stsci.edu:gwcs/frame2d-1.0.0>\n",
        ),
        (
            AnyObject::FrameSet(frameset),
            "wcs: !<tag:stsci.edu:gwcs/wcs-1.0.0>\n",
        ),
    ];
    for (obj, root) in &objects {
        let mut chan = YamlChan::with_string_sink();
        chan.set_yaml_encoding(YamlEncoding::Native);
        assert_eq!(chan.write(obj).unwrap(), 1);
        let text = chan.into_string();
        let class = obj.class_name();
        assert!(
            text.starts_with(&format!(
                "%YAML 1.1\n%TAG ! tag:starlink.ac.uk:ast/\n---\n{class}: !{class}\n"
            )),
            "{text}"
        );

        for encoding in [None, Some(YamlEncoding::Asdf)] {
            let mut chan = YamlChan::with_string_sink();
            if let Some(encoding) = encoding {
                chan.set_yaml_encoding(encoding);
            }
            assert_eq!(chan.write(obj).unwrap(), 1);
            let text = chan.into_string();
            assert!(text.contains(root), "{text}");
        }
    }
}

/// An inverted MatrixMap whose inverse transformation is not defined, a
/// singular matrix, has no matrix to write: nothing is written, and the
/// write reports no error.
#[test]
fn an_inverted_singular_matrixmap_is_not_written() {
    let mut matrix = MatrixMap::new(ndarray::array![[1.0, 2.0], [2.0, 4.0]]).unwrap();
    matrix.invert();
    let mut chan = YamlChan::with_string_sink();
    assert_eq!(chan.write(&AnyObject::MatrixMap(matrix)).unwrap(), 0);
    assert_eq!(chan.into_string(), "");
}

/// The Mapping from the base to the current Frame of the FrameSet the
/// corpus document `tests/fixtures/yaml/<name>.asdf` is read as.
fn corpus_mapping(name: &str) -> DynMapping {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/yaml")
        .join(format!("{name}.asdf"));
    let text = fs::read_to_string(&path).unwrap();
    let obj = YamlChan::from_string(&text).read().unwrap().unwrap();
    let AnyObject::FrameSet(frameset) = obj else {
        panic!("{name} is not read as a FrameSet");
    };
    frameset.mapping(FrameRef::Base, FrameRef::Current).unwrap()
}

/// The header of a document C writes.
const HEADER: &str = "#ASDF 1.0.0\n#ASDF_STANDARD 1.5.0\n%YAML 1.1\n%TAG ! tag:stsci.edu:asdf/\n--- !core/asdf-1.1.0\n";

/// The transform C wrote for the first step of the FrameSet of the case
/// `case`: its tag, and the lines of its properties, each indented by
/// `indent` spaces.
fn first_step_transform(case: &str, indent: usize) -> (String, String) {
    let text = fs::read_to_string(oracle_dir().join(format!("{case}.asdf"))).unwrap();
    assert!(text.starts_with(HEADER));
    let mut lines = text
        .lines()
        .skip_while(|line| !line.starts_with("    transform: "));
    let tag = lines.next().unwrap()["    transform: ".len()..].to_string();
    let mut body = String::new();
    for line in lines.take_while(|line| line.starts_with("      ")) {
        body.push_str(&" ".repeat(indent));
        body.push_str(&line[6..]);
        body.push('\n');
    }
    (tag, body)
}

/// The Mappings a read leaves described by their associated KeyMaps, a
/// `divide` and a `fitswcs_imaging`, are written as the transforms they were
/// read from, as C writes them as the first step of the FrameSet read, and
/// as the C library writes the same Mappings alone.
///
/// The Mapping from the base to the current Frame of the FrameSet a
/// `fitswcs_imaging` is read as also converts its outputs from degrees to
/// radians, which the FrameSet's celestial Frame takes in C's step.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn a_mapping_described_by_its_associated_keymap_is_written_as_it_was_read() {
    let write = |name: &str| {
        let map = corpus_mapping(name);
        let obj = AnyObject::from_mapping(map.as_ref()).unwrap();
        let mut chan = YamlChan::with_string_sink();
        assert_eq!(chan.write(&obj).unwrap(), 1, "{name}");
        chan.into_string()
    };

    let (tag, body) = first_step_transform("corpus-divide", 2);
    assert_eq!(tag, "!transform/divide-1.2.0");
    assert_eq!(
        write("divide"),
        format!("{HEADER}transform: {tag}\n{body}...\n")
    );

    let (tag, body) = first_step_transform("corpus-fitswcs_imaging", 4);
    assert_eq!(tag, "!<tag:stsci.edu:gwcs/fitswcs_imaging-1.0.0>");
    let to_radians = "  - !transform/concatenate-1.2.0
    name: AST__DD2R
    forward:
    - !transform/scale-1.2.0
      name: AST__DD2R
      factor: 0.017453292519943295
    - !transform/scale-1.2.0
      name: AST__DD2R
      factor: 0.017453292519943295
";
    assert_eq!(
        write("fitswcs_imaging"),
        format!(
            "{HEADER}transform: !transform/compose-1.2.0\n  forward:\n  - {tag}\n{body}{to_radians}...\n"
        )
    );
}

/// A SinkFile that cannot be created fails the write on the document's
/// first line, with the error of opening it.
#[test]
fn a_sink_file_that_cannot_be_created_fails_the_write() {
    let zoom = AnyObject::ZoomMap(ZoomMap::new(1, 2.0).unwrap());
    let mut chan = YamlChan::with_string_sink();
    chan.set_sink_file("/nonexistent-directory/out.asdf");
    let err = chan.write(&zoom).unwrap_err();
    assert_eq!(err.code(), ErrorCode::Wrerr);
    assert!(
        err.message().starts_with(
            "astWrite(YamlChan): Failed to open output SinkFile \
             '/nonexistent-directory/out.asdf' - "
        ),
        "{}",
        err.message()
    );
    assert!(err.context().is_empty());
    assert_eq!(chan.into_string(), "");
}

/// A chain of `depth` CmpMaps combining their two Mappings as
/// `composition`, each holding the last and a new Mapping `leaf` gives,
/// around one more: nested `depth + 1` deep.
fn chain(depth: usize, composition: Composition, leaf: impl Fn(usize) -> DynMapping) -> DynMapping {
    let mut map = leaf(0);
    for i in 0..depth {
        let (a, b) = if i % 2 == 0 {
            (map, leaf(i))
        } else {
            (leaf(i), map)
        };
        map = Box::new(CmpMap::new(a, b, composition).unwrap());
    }
    map
}

/// A ShiftMap of one axis, written as a `shift`.
fn shift_leaf(i: usize) -> DynMapping {
    Box::new(ShiftMap::new([i as f64]).unwrap())
}

/// A WcsMap of three axes.
fn wcsmap_leaf(_: usize) -> DynMapping {
    Box::new(WcsMap::new(3, WcsProjection::Tan, 1, 2).unwrap())
}

/// The error of a write nested too deeply.
fn assert_nesting_error(result: AstResult<usize>, text: &str) {
    let err = result.unwrap_err();
    assert_eq!(err.code(), ErrorCode::Yaml);
    assert_eq!(
        err.message(),
        format!(
            "astWrite(YamlChan): Transforms nested more than {MAX_YAML_WRITE_NESTING} deep \
             cannot be written."
        )
    );
    assert_eq!(text, "");
}

/// Write `obj` on a thread of `stack` bytes, giving the result and the text.
fn write_on_stack(obj: AnyObject, stack: usize) -> (AstResult<usize>, String) {
    std::thread::Builder::new()
        .stack_size(stack)
        .spawn(move || {
            let mut chan = YamlChan::with_string_sink();
            let result = chan.write(&obj);
            (result, chan.into_string())
        })
        .unwrap()
        .join()
        .unwrap()
}

/// The stack the deepest Mappings a write admits are written within: half
/// of a 1 MiB thread stack, so that a write on such a thread has a margin of
/// a factor of two.
const SMALL_STACK: usize = 512 << 10;

/// Write `obj` on a thread of [`SMALL_STACK`] bytes, building its tree,
/// emitting it and dropping the tree and `obj`, and check that it is
/// written.
fn assert_written_on_a_small_stack(obj: AnyObject) {
    let (result, text) = write_on_stack(obj, SMALL_STACK);
    assert_eq!(result.unwrap(), 1);
    assert!(text.ends_with("...\n"), "{text}");
}

/// Write `obj` and check that it is refused as nested too deeply.
fn assert_refused(obj: AnyObject) {
    let (result, text) = write_on_stack(obj, SMALL_STACK);
    assert_nesting_error(result, &text);
}

/// A chain of CmpMaps nested as deeply as a write allows is written on a
/// [`SMALL_STACK`], and one nested a level more is refused with nothing
/// written: in series, in parallel, and inverted.
#[test]
fn a_mapping_nested_beyond_the_limit_is_refused() {
    let limit = MAX_YAML_WRITE_NESTING;
    // `chain(n)` nests n + 1 deep, and each CmpMap is a transform holding the
    // transforms of its two components.
    for depth in [limit - 1, limit] {
        for composition in [Composition::Series, Composition::Parallel] {
            for inverted in [false, true] {
                let mut map = chain(depth, composition, shift_leaf);
                if inverted {
                    map.invert();
                }
                assert_written_to(depth < limit, map);
            }
        }
    }
}

/// A chain of TranMaps, each the inverse Mapping of the next, is written as
/// transforms each the custom inverse of the last, so one nested as deeply
/// as a write allows is written on a [`SMALL_STACK`], and one nested a level
/// more is refused with nothing written.
#[test]
fn a_chain_of_custom_inverses_beyond_the_limit_is_refused() {
    let limit = MAX_YAML_WRITE_NESTING;
    // `depth` TranMaps around a ShiftMap nest `depth + 1` deep.
    for depth in [limit - 1, limit] {
        let mut map = shift_leaf(0);
        for i in 0..depth {
            map = Box::new(TranMap::new(shift_leaf(i + 1), map).unwrap());
        }
        assert_written_to(depth < limit, map);
    }
}

/// A PolyMap of two inputs and two outputs with an inverse: a `compose` of a
/// `remap_axes` and a `concatenate` of two `polynomial`s, with the same for
/// the inverse as its custom inverse.
fn polymap_leaf(_: usize) -> DynMapping {
    let term = |coeff, out_axis, powers: Vec<usize>| PolyTerm {
        coeff,
        powers,
        out_axis,
    };
    let forward = [term(2.0, 1, vec![1, 0]), term(4.0, 2, vec![0, 1])];
    let inverse = [term(0.5, 1, vec![1, 0]), term(0.25, 2, vec![0, 1])];
    Box::new(PolyMap::new(2, 2, &forward, Some(&inverse)).unwrap())
}

/// A SphMap, written as a `spherical_cartesian` and a scaling.
fn sphmap_leaf(_: usize) -> DynMapping {
    Box::new(SphMap::new())
}

/// A WcsMap of two axes, written as a projection between two scalings.
fn wcsmap2_leaf(_: usize) -> DynMapping {
    Box::new(WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap())
}

/// A chain of CmpMaps ending in Mappings that are written with transforms
/// below them is written as deeply as the levels of those transforms allow,
/// on a [`SMALL_STACK`], deeper than a read admits, and one nested a level
/// more is refused with nothing written: a PolyMap with an inverse a level
/// below, a SphMap and a WcsMap of two axes two levels below.
#[test]
fn a_chain_ending_in_mappings_written_with_levels_below_them_is_refused_beyond_the_limit() {
    let limit = MAX_YAML_WRITE_NESTING;
    let leaves = [
        (polymap_leaf as fn(usize) -> DynMapping, 1),
        (sphmap_leaf, 2),
        (wcsmap2_leaf, 2),
    ];
    for (leaf, below) in leaves {
        // `chain(depth)` nests `depth + 1` deep.
        let deepest = limit - 1 - below;
        assert!(deepest + 1 >= MAX_YAML_MAPPING_NESTING);
        for depth in [deepest, deepest + 1] {
            let map = chain(depth, Composition::Parallel, leaf);
            assert_written_to(depth == deepest, map);
        }
    }
}

/// A MatrixMap and a ShiftMap of two axes, which a CmpMap holding them in
/// series writes as an `affine`, in a chain of CmpMaps of `depth` levels in
/// series, holding a ShiftMap of two axes beside each, the pair first in the
/// order the Mappings apply if `first`, else last.
fn affine_chain(depth: usize, first: bool) -> DynMapping {
    let shift = |i: usize| -> DynMapping { Box::new(ShiftMap::new([i as f64, 1.0]).unwrap()) };
    let matrix = MatrixMap::new(ndarray::array![[0.6, -0.8], [0.8, 0.6]]).unwrap();
    let mut map: DynMapping =
        Box::new(CmpMap::new(Box::new(matrix), shift(0), Composition::Series).unwrap());
    for i in 1..depth {
        let (a, b) = if first {
            (map, shift(i))
        } else {
            (shift(i), map)
        };
        map = Box::new(CmpMap::new(a, b, Composition::Series).unwrap());
    }
    map
}

/// Write `map`, check that it is written on a [`SMALL_STACK`] and holds an
/// `affine`.
fn assert_written_with_an_affine(map: DynMapping) {
    let obj = AnyObject::from_mapping(map.as_ref()).unwrap();
    drop(map);
    let (result, text) = write_on_stack(obj, SMALL_STACK);
    assert_eq!(result.unwrap(), 1);
    assert_eq!(text.matches("!transform/affine-").count(), 1, "{text}");
}

/// A chain of CmpMaps holding a sequence written as one transform is written
/// as a chain of the Mappings it applies, each sequence replaced by its
/// transform, and so is written on a [`SMALL_STACK`] when nested as deeply as
/// a write allows, with the sequence at either end, and refused with nothing
/// written when nested a level more.
#[test]
fn a_chain_holding_a_sequence_beyond_the_limit_is_refused() {
    let limit = MAX_YAML_WRITE_NESTING;
    for first in [true, false] {
        // `affine_chain(depth)` nests `depth + 1` deep.
        assert_written_with_an_affine(affine_chain(limit - 1, first));
        assert_written_to(false, affine_chain(limit, first));
    }
}

/// A CmpMap of `nleaf` Mappings in series, split into two halves at each
/// level, whose first two are a MatrixMap and a ShiftMap that a CmpMap
/// writes as an `affine`, the rest ShiftMaps of two axes.
fn balanced_affine(nleaf: usize) -> DynMapping {
    fn build(leaves: &mut Vec<DynMapping>, n: usize) -> DynMapping {
        if n == 1 {
            return leaves.remove(0);
        }
        let first = build(leaves, n / 2);
        let second = build(leaves, n - n / 2);
        Box::new(CmpMap::new(first, second, Composition::Series).unwrap())
    }
    let mut leaves: Vec<DynMapping> = vec![Box::new(
        MatrixMap::new(ndarray::array![[0.6, -0.8], [0.8, 0.6]]).unwrap(),
    )];
    for i in 1..nleaf {
        leaves.push(Box::new(ShiftMap::new([i as f64, 1.0]).unwrap()));
    }
    build(&mut leaves, nleaf)
}

/// A CmpMap holding a sequence written as one transform, among more
/// Mappings than it nests levels, is written as a chain of the Mappings,
/// which nests a level for each: one of as many Mappings as a write allows
/// is written on a [`SMALL_STACK`], and one of a Mapping more is refused
/// with nothing written, though the CmpMap nests only nine levels.
#[test]
fn a_cmpmap_whose_chain_of_mappings_is_beyond_the_limit_is_refused() {
    let limit = MAX_YAML_WRITE_NESTING;
    // The affine replaces two Mappings, and the ShiftMap of two axes the
    // chain joins first is written as a `concatenate` of a level more.
    assert_written_with_an_affine(balanced_affine(limit));
    assert_written_to(false, balanced_affine(limit + 1));
}

/// A WcsMap of three axes is written with three levels of Mappings of its
/// own below it, so a chain of CmpMaps of them nested as deeply as a read
/// allows is written on a [`SMALL_STACK`], and one nested a level more is
/// refused with nothing written.
#[test]
fn a_chain_of_wcsmaps_beyond_the_limit_is_refused() {
    let read_limit = MAX_YAML_MAPPING_NESTING;
    assert_eq!(MAX_YAML_WRITE_NESTING, read_limit + 3);
    for depth in [read_limit - 1, read_limit] {
        let map = chain(depth, Composition::Series, wcsmap_leaf);
        assert_written_to(depth < read_limit, map);
    }
}

/// Write `map` on a [`SMALL_STACK`], and check that it is written if
/// `written` is true, and refused as nested too deeply otherwise.
fn assert_written_to(written: bool, map: DynMapping) {
    let obj = AnyObject::from_mapping(map.as_ref()).unwrap();
    drop(map);
    if written {
        assert_written_on_a_small_stack(obj);
    } else {
        assert_refused(obj);
    }
}

/// A ShiftMap and a ZoomMap are written as a `concatenate` of the first axis
/// and the rest, nesting a level for each axis, so one of as many axes as
/// the limit is written and one of more is refused.
#[test]
fn a_shiftmap_or_zoommap_of_too_many_axes_is_refused() {
    let limit = MAX_YAML_WRITE_NESTING;
    for naxes in [limit, limit + 1] {
        let shifts: Vec<f64> = (0..naxes).map(|i| i as f64).collect();
        let shift = AnyObject::ShiftMap(ShiftMap::new(shifts).unwrap());
        let zoom = AnyObject::ZoomMap(ZoomMap::new(naxes, 2.0).unwrap());
        for obj in [shift, zoom] {
            if naxes == limit {
                assert_written_on_a_small_stack(obj);
            } else {
                assert_refused(obj);
            }
        }
    }
}

/// A WinMap is written as a `concatenate` of its first two axes and the
/// rest, nesting a level for each two axes, so one of twice as many axes as
/// the limit is written, its last two an `affine`; one of an axis more is
/// refused, its last axis being a `compose` holding a `scale` and a `shift`.
#[test]
fn a_winmap_of_too_many_axes_is_refused() {
    let limit = MAX_YAML_WRITE_NESTING;
    for naxes in [2 * limit, 2 * limit + 1] {
        let ina: Vec<f64> = (0..naxes).map(|i| i as f64).collect();
        let inb: Vec<f64> = (0..naxes).map(|i| 2.0 * i as f64 + 1.0).collect();
        let outa: Vec<f64> = (0..naxes).map(|i| 3.0 * i as f64 - 1.0).collect();
        let outb: Vec<f64> = (0..naxes).map(|i| (i * i) as f64 + 4.0).collect();
        let obj = AnyObject::WinMap(WinMap::from_corners(&ina, &inb, &outa, &outb).unwrap());
        if naxes == 2 * limit {
            assert_written_on_a_small_stack(obj);
        } else {
            assert_refused(obj);
        }
    }
}

/// A PermMap whose outputs alternate between an input and a constant is
/// written as a chain of a `concatenate` for each, so one of as many outputs
/// as the limit, less one, is written and one of more is refused.
#[test]
fn a_permmap_of_too_many_runs_is_refused() {
    let limit = MAX_YAML_WRITE_NESTING;
    for nout in [limit - 1, limit] {
        let outperm: Vec<i64> = (0..nout as i64)
            .map(|i| if i % 2 == 0 { 1 } else { -1 })
            .collect();
        let obj = AnyObject::PermMap(PermMap::new(&[1], &outperm, &[5.0]).unwrap());
        if nout < limit {
            assert_written_on_a_small_stack(obj);
        } else {
            assert_refused(obj);
        }
    }
}

/// `map` as the Mapping of a FrameSet from a Frame of the Domain PIXEL, or
/// an ICRS SkyFrame if `sky`, to one of the Domain WORLD, or an ICRS
/// SkyFrame if `sky`.
fn in_frameset(map: DynMapping, sky: bool) -> AnyObject {
    let frame = |naxes: usize, domain: &str| -> Box<dyn starlink_ast::frames::Frame> {
        if sky {
            Box::new(SkyFrame::new(SkySystem::Icrs))
        } else {
            Box::new(domain_frame(naxes, domain))
        }
    };
    let mut fs = FrameSet::new(frame(map.nin(), "PIXEL"));
    let nout = map.nout();
    fs.add_frame(FrameRef::Base, map, frame(nout, "WORLD"))
        .unwrap();
    AnyObject::FrameSet(fs)
}

/// The Mapping of a FrameSet nested as deeply as a write allows is written
/// on a [`SMALL_STACK`], and one nested a level more is refused with nothing
/// written: a chain of CmpMaps, a chain ending in PolyMaps written with a
/// level below their own, and a chain of ZoomMaps of two axes, each written
/// a level below, between SkyFrames, whose step adds and then merges the
/// scalings between degrees and radians.
#[test]
fn a_frameset_whose_mapping_is_nested_beyond_the_limit_is_refused() {
    let limit = MAX_YAML_WRITE_NESTING;
    let zoom2 = |i: usize| -> DynMapping { Box::new(ZoomMap::new(2, i as f64 + 2.0).unwrap()) };
    // `chain(depth)` nests `depth + 1` deep.
    type Shape<'a> = (usize, Composition, &'a dyn Fn(usize) -> DynMapping, bool);
    let shapes: [Shape; 3] = [
        (limit - 1, Composition::Series, &shift_leaf, false),
        (limit - 2, Composition::Parallel, &polymap_leaf, false),
        (limit - 2, Composition::Series, &zoom2, true),
    ];
    for (deepest, composition, leaf, sky) in shapes {
        for depth in [deepest, deepest + 1] {
            let obj = in_frameset(chain(depth, composition, leaf), sky);
            if depth == deepest {
                assert_written_on_a_small_stack(obj);
            } else {
                assert_refused(obj);
            }
        }
    }
}

/// A CmpMap of `nleaf` ZoomMaps of two axes in series, split into two
/// halves at each level.
fn balanced_zooms(nleaf: usize) -> DynMapping {
    fn build(leaves: &mut Vec<DynMapping>, n: usize) -> DynMapping {
        if n == 1 {
            return leaves.remove(0);
        }
        let first = build(leaves, n / 2);
        let second = build(leaves, n - n / 2);
        Box::new(CmpMap::new(first, second, Composition::Series).unwrap())
    }
    let mut leaves: Vec<DynMapping> = (0..nleaf)
        .map(|i| -> DynMapping { Box::new(ZoomMap::new(2, i as f64 + 2.0).unwrap()) })
        .collect();
    build(&mut leaves, nleaf)
}

/// The step between two SkyFrames of a CmpMap of a few levels combining many
/// ZoomMaps merges its scalings between degrees and radians into the first
/// and last ZoomMaps, and is written as a chain of a `compose` for each
/// ZoomMap after the first, each ZoomMap a `concatenate` of two `scale`s:
/// one whose chain nests as deeply as a write allows is written on a
/// [`SMALL_STACK`], and one of a ZoomMap more is refused with nothing
/// written, though the CmpMap nests only nine levels.
#[test]
fn a_step_whose_simplified_transform_is_beyond_the_limit_is_refused() {
    let limit = MAX_YAML_WRITE_STEP_DEPTH;
    // A chain of n concatenates nests n + 1 deep.
    let deepest = limit - 1;
    let obj = in_frameset(balanced_zooms(deepest), true);
    let (result, text) = write_on_stack(obj, SMALL_STACK);
    assert_eq!(result.unwrap(), 1);
    assert!(
        !text.contains("AST__DR2D") && !text.contains("AST__DD2R"),
        "{text}"
    );

    let obj = in_frameset(balanced_zooms(deepest + 1), true);
    let (result, text) = write_on_stack(obj, SMALL_STACK);
    let err = result.unwrap_err();
    assert_eq!(err.code(), ErrorCode::Yaml);
    assert_eq!(
        err.message(),
        format!(
            "astWrite(YamlChan): A step whose transform nests more than {limit} deep when \
             simplified cannot be written."
        )
    );
    assert_eq!(text, "");
}

// The writing tests of `testyamlchan.c`, one Rust test for each C test
// function, of the same name.

/// Write `obj` as ASDF to a string, giving what the write returns and the
/// text, as C's `write_asdf_file` writes it to a file.
fn write_asdf(obj: &AnyObject) -> (AstResult<usize>, String) {
    let mut chan = YamlChan::with_string_sink();
    chan.set_yaml_encoding(YamlEncoding::Asdf);
    let result = chan.write(obj);
    (result, chan.into_string())
}

/// Write `obj`, which must give a document, and give its text.
fn written(obj: &AnyObject) -> String {
    let (result, text) = write_asdf(obj);
    assert_eq!(result.unwrap(), 1, "{text}");
    text
}

/// Check that a write of `obj` gives 0 with nothing written and no error.
fn assert_not_written(obj: &AnyObject, label: &str) {
    let (result, text) = write_asdf(obj);
    match result {
        Ok(0) if text.is_empty() => {}
        other => panic!("{label} gave {other:?} and {text:?}"),
    }
}

/// The FrameSet the document `text` reads back to.
fn read_back_frameset(text: &str) -> FrameSet {
    super::test_yamlchan::read_frameset(&mut YamlChan::from_string(text))
}

/// The Mapping from the base to the current Frame of `fs`.
fn base_to_current(fs: &FrameSet) -> DynMapping {
    fs.mapping(FrameRef::Base, FrameRef::Current).unwrap()
}

/// `map` between Frames of the Domains PIXEL and WORLD, as a FrameSet.
fn plain_fs(map: DynMapping) -> FrameSet {
    let AnyObject::FrameSet(fs) = plain(map) else {
        unreachable!("plain gives a FrameSet")
    };
    fs
}

/// Whether `a` and `b` are the same value: equal, or each bad or NaN, which
/// a Mapping takes to mean bad, as C's `same_value` has it.
fn same_value(a: f64, b: f64) -> bool {
    let bad = |v: f64| v == BAD_VALUE || v.is_nan();
    a == b || (bad(a) && bad(b))
}

/// The points `p` columns of `n` coordinates, the columns of `cols`.
fn columns(cols: &[&[f64]]) -> PointSet {
    PointSet::from_columns(cols).unwrap()
}

/// Check that the two-input Mappings `map` and `map2` give the same
/// outputs, within `tol`, for three points, forward and, if `inverse`,
/// inverse from the outputs of `map`, as C's `check_same_tran` does.
fn check_same_tran(map: &dyn Mapping, map2: &dyn Mapping, inverse: bool, tol: f64, label: &str) {
    let pts = columns(&[&[0.1, 1.0, 3.0], &[0.5, -0.2, 1.2]]);
    let out = map.transform(&pts, true).unwrap();
    let out2 = map2.transform(&pts, true).unwrap();
    for i in 0..out.ncoord() {
        for j in 0..3 {
            let (want, got) = (out.axis(i)[j], out2.axis(i)[j]);
            assert!(
                (want - got).abs() <= tol,
                "{label}: forward output {} of point {} is {got}, expected {want}",
                i + 1,
                j + 1
            );
        }
    }
    if !inverse {
        return;
    }
    let back = map.transform(&out, false).unwrap();
    let back2 = map2.transform(&out, false).unwrap();
    for i in 0..2 {
        for j in 0..3 {
            let (want, got) = (back.axis(i)[j], back2.axis(i)[j]);
            assert!(
                (want - got).abs() <= tol,
                "{label}: inverse output {} of point {} is {got}, expected {want}",
                i + 1,
                j + 1
            );
        }
    }
}

/// Write `fs`, read it back and check that the Mapping from its base Frame
/// to its current Frame transforms three points as that of `fs` does, in
/// each direction that `fs` defines, as C's `check_written_fs` does.
fn check_written_fs(fs: &FrameSet, label: &str) {
    let text = written(&AnyObject::FrameSet(fs.clone()));
    let back = read_back_frameset(&text);
    let map = base_to_current(fs);
    let map2 = base_to_current(&back);
    for forward in [true, false] {
        let defined = if forward {
            map.has_forward()
        } else {
            map.has_inverse()
        };
        if !defined {
            continue;
        }
        let nin = if forward { map.nin() } else { map.nout() };
        let mut pts = PointSet::zeros(3, nin);
        for i in 0..nin {
            for (j, v) in pts.axis_mut(i).iter_mut().enumerate() {
                *v = 0.1 + 0.4 * j as f64 + 0.13 * i as f64;
            }
        }
        let out = map.transform(&pts, forward).unwrap();
        let out2 = map2.transform(&pts, forward).unwrap();
        for i in 0..out.ncoord() {
            for j in 0..3 {
                let (want, got) = (out.axis(i)[j], out2.axis(i)[j]);
                let differs = if want == BAD_VALUE {
                    got != BAD_VALUE
                } else {
                    (want - got).abs() > 1.0e-9 * (1.0 + want.abs())
                };
                assert!(
                    !differs,
                    "{label}: {} output {} of point {} is {got:e}, expected {want:e}",
                    if forward { "forward" } else { "inverse" },
                    i + 1,
                    j + 1
                );
            }
        }
    }
}

/// Write a FrameSet whose base-to-current Mapping is `map`, between Frames
/// of `nin` axes, read it back, and compare the forward transformations on
/// a grid spanning the box `lbnd` to `ubnd` on each axis, as C's
/// `roundtrip_check` does; gives the document.
fn roundtrip_check(map: DynMapping, lbnd: &[f64], ubnd: &[f64]) -> String {
    let nin = lbnd.len();
    let fs = plain_fs(map);
    let mut cols: Vec<Vec<f64>> = vec![Vec::new(); nin];
    if nin == 1 {
        cols[0] = (0..5)
            .map(|i| lbnd[0] + (ubnd[0] - lbnd[0]) * i as f64 / 4.0)
            .collect();
    } else {
        for i in 0..5 {
            for j in 0..5 {
                cols[0].push(lbnd[0] + (ubnd[0] - lbnd[0]) * i as f64 / 4.0);
                cols[1].push(lbnd[1] + (ubnd[1] - lbnd[1]) * j as f64 / 4.0);
            }
        }
    }
    let refs: Vec<&[f64]> = cols.iter().map(Vec::as_slice).collect();
    let pts = columns(&refs);
    let text = written(&AnyObject::FrameSet(fs.clone()));
    let back = read_back_frameset(&text);
    let out1 = fs.transform(&pts, true).unwrap();
    let out2 = back.transform(&pts, true).unwrap();
    for ax in 0..nin {
        for (ip, (a, b)) in out1.axis(ax).iter().zip(out2.axis(ax)).enumerate() {
            assert!(
                *a != BAD_VALUE && *b != BAD_VALUE && (a - b).abs() <= 1.0e-10,
                "axis {} point {ip}: got {b:e}, expected {a:e}",
                ax + 1
            );
        }
    }
    text
}

/// `test_imaging_wcs_roundtrip`: `imaging_wcs.asdf`, written and read back,
/// gives the positions it gave, and the read leaves the YamlEncoding ASDF.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn imaging_wcs_roundtrip() {
    let fs = super::test_yamlchan::read_program_fixture("imaging_wcs.asdf");
    super::test_yamlchan::check_imaging_wcs(&fs);
    let text = written(&AnyObject::FrameSet(fs));
    let mut chan = YamlChan::from_string(&text);
    let back = super::test_yamlchan::read_frameset(&mut chan);
    assert_eq!(chan.yaml_encoding(), YamlEncoding::Asdf);
    super::test_yamlchan::check_imaging_wcs(&back);
}

/// The positions `tanSipWcs.txt` gives for six pixel positions, and the
/// pixel positions its inverse gives back, as C's `check_tansip_wcs`
/// checks them.
fn check_tansip_wcs(fs: &FrameSet) {
    let xin = [-25.0, -200.0, -100.0, 10.0, 150.0, 100.0];
    let yin = [0.0, 0.0, -250.0, -20.0, 250.0, 250.0];
    let xwant = [
        0.7408749950008373,
        0.7397105172925298,
        0.7404083214098485,
        0.7411104249728614,
        0.7420090246546116,
        0.741675898352057,
    ];
    let ywant = [
        0.7658201704375505,
        0.7658040776691578,
        0.7646142651379874,
        0.7657273765608887,
        0.7670347808637439,
        0.7670304352978341,
    ];
    let (x, y) = fs.tran2(&xin, &yin, true).unwrap();
    for i in 0..6 {
        assert!(
            (x[i] - xwant[i]).abs() <= 1.0e-12,
            "x[{i}]: {} {}",
            x[i],
            xwant[i]
        );
        assert!(
            (y[i] - ywant[i]).abs() <= 1.0e-12,
            "y[{i}]: {} {}",
            y[i],
            ywant[i]
        );
    }
    let (xr, yr) = fs.tran2(&x, &y, false).unwrap();
    for i in 0..6 {
        assert!((xr[i] - xin[i]).abs() <= 1.0e-8, "x back[{i}]: {}", xr[i]);
        assert!((yr[i] - yin[i]).abs() <= 1.0e-8, "y back[{i}]: {}", yr[i]);
    }
}

/// The FrameSet of the Native file `fixtures/programs/testyamlchan/<name>`.
fn native_program_fixture(name: &str) -> FrameSet {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/programs/testyamlchan")
        .join(name);
    let text = fs::read_to_string(path).unwrap();
    match NativeChannel::from_string(&text).read().unwrap() {
        Some(AnyObject::FrameSet(fs)) => fs,
        other => panic!("{name}: not a FrameSet: {other:?}"),
    }
}

/// Check that `fs2` transforms six points forward as `fs` does, within
/// 1e-12, and that the inverse of `fs` takes the outputs of each back to
/// the same points within 1e-8, as C's `check_equal_transforms` does (it
/// applies the inverse of the first FrameSet to both sets of outputs).
fn check_equal_transforms(fs: &FrameSet, fs2: &FrameSet) {
    let xin = [-25.0, -200.0, -100.0, 10.0, 150.0, 100.0];
    let yin = [0.0, 0.0, -250.0, -20.0, 250.0, 250.0];
    let (x, y) = fs.tran2(&xin, &yin, true).unwrap();
    let (x2, y2) = fs2.tran2(&xin, &yin, true).unwrap();
    for i in 0..6 {
        assert!(
            (x[i] - x2[i]).abs() <= 1.0e-12,
            "x[{i}]: {} {}",
            x[i],
            x2[i]
        );
        assert!(
            (y[i] - y2[i]).abs() <= 1.0e-12,
            "y[{i}]: {} {}",
            y[i],
            y2[i]
        );
    }
    let (xr, yr) = fs.tran2(&x, &y, false).unwrap();
    let (xr2, yr2) = fs.tran2(&x2, &y2, false).unwrap();
    for i in 0..6 {
        assert!(
            (xr[i] - xr2[i]).abs() <= 1.0e-8,
            "x back[{i}]: {} {}",
            xr[i],
            xr2[i]
        );
        assert!(
            (yr[i] - yr2[i]).abs() <= 1.0e-8,
            "y back[{i}]: {} {}",
            yr[i],
            yr2[i]
        );
    }
}

/// `test_tansip_wcs_roundtrip`: `tanSipWcs.txt`, written and read back,
/// gives the positions it gave.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn tansip_wcs_roundtrip() {
    let fs = native_program_fixture("tanSipWcs.txt");
    check_tansip_wcs(&fs);
    let back = read_back_frameset(&written(&AnyObject::FrameSet(fs)));
    check_tansip_wcs(&back);
}

/// `test_lsst_wcs_roundtrip`: `lsst_wcs.txt`, written and read back,
/// transforms points as it did.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn lsst_wcs_roundtrip() {
    let fs = native_program_fixture("lsst_wcs.txt");
    let back = read_back_frameset(&written(&AnyObject::FrameSet(fs.clone())));
    check_equal_transforms(&fs, &back);
}

/// Check that `map2` transforms three unit vectors as `map` does, within
/// 1e-10, as C's `check_sphmap_mappings` does.
fn check_sphmap_mappings(map: &dyn Mapping, map2: &dyn Mapping) {
    let s = 1.0 / 3.0_f64.sqrt();
    let pts = columns(&[&[1.0, 0.0, s], &[0.0, 1.0, s], &[0.0, 0.0, s]]);
    let out = map.transform(&pts, true).unwrap();
    let out2 = map2.transform(&pts, true).unwrap();
    for i in 0..2 {
        for j in 0..3 {
            assert!(
                (out.axis(i)[j] - out2.axis(i)[j]).abs() <= 1.0e-10,
                "output {i} of point {j}: {} {}",
                out.axis(i)[j],
                out2.axis(i)[j]
            );
        }
    }
}

/// `test_sphmap_roundtrip`: a FrameSet holding a SphMap, written and read
/// back, and the FrameSet read back written and read again, transforms
/// points as it did.
#[test]
fn sphmap_roundtrip() {
    let mut fs = FrameSet::new(Box::new(domain_frame(3, "CART3D")));
    fs.add_frame(
        FrameRef::Base,
        Box::new(SphMap::new()),
        Box::new(domain_frame(2, "SPH")),
    )
    .unwrap();
    let map = base_to_current(&fs);
    let fs2 = read_back_frameset(&written(&AnyObject::FrameSet(fs)));
    check_sphmap_mappings(map.as_ref(), base_to_current(&fs2).as_ref());
    let fs3 = read_back_frameset(&written(&AnyObject::FrameSet(fs2)));
    check_sphmap_mappings(map.as_ref(), base_to_current(&fs3).as_ref());
}

/// A MathMap of two inputs and one output dividing the first by the second,
/// with C's `SimpFI` and `SimpIF` off, as the C test makes for a divide.
fn divide_mathmap() -> DynMapping {
    let mut mm = MathMap::new(2, 1, &["q=p/r"], &["p", "r"]).unwrap();
    mm.set_simp_fi(false);
    mm.set_simp_if(false);
    Box::new(mm)
}

/// `test_divide_roundtrip`: the three-axis divide `(x, y, z) -> (x/x, y/x,
/// z/x)` built by hand, written and read back, and the FrameSet read back
/// written and read again, gives the outputs of the divide.
#[test]
fn divide_roundtrip() {
    let series = |a: DynMapping, b: DynMapping| -> DynMapping {
        Box::new(CmpMap::new(a, b, Composition::Series).unwrap())
    };
    let parallel = |a: DynMapping, b: DynMapping| -> DynMapping {
        Box::new(CmpMap::new(a, b, Composition::Parallel).unwrap())
    };
    let forkmap = PermMap::with_null_perms(3, None, 6, Some(&[1, 2, 3, 1, 2, 3]), &[]).unwrap();
    let mapa = PermMap::new(&[1, 2, 3], &[1, 2, 3], &[]).unwrap();
    let mapb = PermMap::new(&[1, 1, 1], &[1, 1, 1], &[]).unwrap();
    let abmap = parallel(Box::new(mapa), Box::new(mapb));
    let intrlvmap = PermMap::new(&[1, 3, 5, 2, 4, 6], &[1, 4, 2, 5, 3, 6], &[]).unwrap();
    let divmap = parallel(
        parallel(divide_mathmap(), divide_mathmap()),
        divide_mathmap(),
    );
    let map = series(
        series(series(Box::new(forkmap), abmap), Box::new(intrlvmap)),
        divmap,
    );
    let mut divfs = FrameSet::new(Box::new(domain_frame(3, "PIXEL")));
    divfs
        .add_frame(FrameRef::Base, map, Box::new(domain_frame(3, "PROJ")))
        .unwrap();
    super::test_yamlchan::check_divide_outputs(&divfs);

    let divfs2 = read_back_frameset(&written(&AnyObject::FrameSet(divfs)));
    super::test_yamlchan::check_divide_outputs(&divfs2);
    let divfs3 = read_back_frameset(&written(&AnyObject::FrameSet(divfs2)));
    super::test_yamlchan::check_divide_outputs(&divfs3);
}

/// A MatrixMap of the 2-by-2 matrix whose rows are `m[0..2]` and `m[2..4]`.
fn matrix2(m: [f64; 4]) -> DynMapping {
    Box::new(MatrixMap::new(ndarray::array![[m[0], m[1]], [m[2], m[3]]]).unwrap())
}

/// A ShiftMap of the offsets `s`.
fn shift(s: &[f64]) -> DynMapping {
    Box::new(ShiftMap::new(s.to_vec()).unwrap())
}

/// A ZoomMap of `n` axes and factor `f`.
fn zoom(n: usize, f: f64) -> DynMapping {
    Box::new(ZoomMap::new(n, f).unwrap())
}

/// `a` then `b`.
fn series(a: DynMapping, b: DynMapping) -> DynMapping {
    Box::new(CmpMap::new(a, b, Composition::Series).unwrap())
}

/// `a` beside `b`.
fn parallel(a: DynMapping, b: DynMapping) -> DynMapping {
    Box::new(CmpMap::new(a, b, Composition::Parallel).unwrap())
}

/// `map` inverted.
fn inverted(mut map: DynMapping) -> DynMapping {
    map.invert();
    map
}

/// `test_affine_roundtrip`: a MatrixMap then a ShiftMap, written as an
/// `affine` and read back, transforms points as it did.
#[test]
fn affine_roundtrip() {
    let fs = plain_fs(series(
        matrix2([0.6, -0.8, 0.8, 0.6]),
        shift(&[100.0, -50.0]),
    ));
    let back = read_back_frameset(&written(&AnyObject::FrameSet(fs.clone())));
    check_equal_transforms(&fs, &back);
}

/// A term of a polynomial.
fn term(coeff: f64, out_axis: usize, powers: &[usize]) -> PolyTerm {
    PolyTerm {
        coeff,
        powers: powers.to_vec(),
        out_axis,
    }
}

/// `test_chebymap_roundtrips`: a ChebyMap of one input over a descending
/// box, one of two inputs whose outputs each depend on one input, and one
/// with a cross term and a constant output, each written and read back,
/// transform points as they did.
#[test]
fn chebymap_roundtrips() {
    let c1 = [term(1.0, 1, &[1]), term(0.25, 1, &[3])];
    let cm = ChebyMap::new(1, 1, &c1, None, &[10.0], &[0.0], None, None).unwrap();
    roundtrip_check(Box::new(cm), &[10.0], &[0.0]);

    let c2 = [
        term(1.0, 1, &[1, 0]),
        term(0.25, 1, &[3, 0]),
        term(1.0, 2, &[0, 1]),
    ];
    let (lb, ub) = ([10.0, -1.0], [0.0, 1.0]);
    let cm = ChebyMap::new(2, 2, &c2, None, &lb, &ub, None, None).unwrap();
    roundtrip_check(Box::new(cm), &lb, &ub);

    let c3 = [
        term(1.0, 1, &[1, 0]),
        term(0.1, 1, &[1, 1]),
        term(7.0, 2, &[0, 0]),
    ];
    let (lb, ub) = ([-2.0, 3.0], [2.0, 5.0]);
    let cm = ChebyMap::new(2, 2, &c3, None, &lb, &ub, None, None).unwrap();
    roundtrip_check(Box::new(cm), &lb, &ub);
}

/// `test_constant_polynomial`: a PolyMap of one input with a single
/// coefficient, written and read back, gives the constant, and its
/// coefficients are written as a sequence of two values.
#[test]
fn constant_polynomial() {
    let pm = PolyMap::new(1, 1, &[term(7.0, 1, &[0])], None).unwrap();
    let text = roundtrip_check(Box::new(pm), &[0.0], &[4.0]);
    // The numbers after the `data` key, up to the next key, whatever the
    // layout of the sequence.
    let after = &text[text.find("data:").expect("a data key") + 5..];
    let mut values = Vec::new();
    for token in after.split(|c: char| c.is_whitespace() || "[],".contains(c)) {
        if token.is_empty() || token == "-" {
            continue;
        }
        match token.parse::<f64>() {
            Ok(v) => values.push(v),
            Err(_) => break,
        }
    }
    assert_eq!(values, [7.0, 0.0], "{text}");
}

/// `test_earthlocation`: an AZEL SkyFrame with an observer position,
/// written and read back, is an AZEL SkyFrame with its ObsLat and ObsLon
/// set.
#[test]
fn earthlocation() {
    let mut sky = SkyFrame::new(SkySystem::Azel);
    sky.set_obs_lat(19.8_f64.to_radians());
    sky.set_obs_lon((-155.5_f64).to_radians());
    sky.set_obs_alt(4200.0);
    sky.set_epoch_year(2020.5);
    let mut fs = FrameSet::new(Box::new(domain_frame(2, "PIXEL")));
    fs.add_frame(
        FrameRef::Base,
        Box::new(UnitMap::new(2).unwrap()),
        Box::new(sky),
    )
    .unwrap();
    let back = read_back_frameset(&written(&AnyObject::FrameSet(fs)));
    let sky2 = back
        .frame(FrameRef::Current)
        .unwrap()
        .as_any()
        .downcast_ref::<SkyFrame>()
        .expect("a SkyFrame");
    assert_eq!(sky2.system(), SkySystem::Azel);
    assert!(sky2.test_obs_lat() && sky2.test_obs_lon());
}

/// `test_fitswcs_imaging_roundtrip`: `fitswcs_imaging.asdf`, written, is a
/// `fitswcs_imaging` again, and read back gives the positions it gave; so
/// does the FrameSet read back, written and read again.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn fitswcs_imaging_roundtrip() {
    let mut fs = super::test_yamlchan::read_program_fixture("fitswcs_imaging.asdf");
    super::test_yamlchan::check_fitswcs_imaging(&fs);
    for _ in 0..2 {
        let text = written(&AnyObject::FrameSet(fs));
        assert!(text.contains("gwcs/fitswcs_imaging-"), "{text}");
        fs = read_back_frameset(&text);
        super::test_yamlchan::check_fitswcs_imaging(&fs);
    }
}

/// `test_fitswcs_imaging_handbuilt`: the chain of the form of a
/// `fitswcs_imaging` built by hand is not written as one, and read back
/// gives the positions it gave.
#[test]
fn fitswcs_imaging_handbuilt() {
    let fs = super::test_yamlchan::fitswcs_imaging_chain();
    super::test_yamlchan::check_fitswcs_imaging(&fs);
    let text = written(&AnyObject::FrameSet(fs));
    assert!(!text.contains("fitswcs_imaging"), "{text}");
    super::test_yamlchan::check_fitswcs_imaging(&read_back_frameset(&text));
}

/// `test_write_unsupported_frame`: a SpecFrame, which ASDF cannot describe,
/// writes nothing and gives 0 with no error.
#[test]
fn write_unsupported_frame() {
    let sf = SpecFrame::new(SpecSystem::Wavelen);
    assert_not_written(&AnyObject::SpecFrame(sf), "a SpecFrame");
}

/// A FrameSet from pixel to world coordinates through an inverted WcsMap
/// of `proj` with the parameters `pv` on its latitude axis.
fn wcsmap_fs(proj: WcsProjection, pv: &[(usize, f64)]) -> AnyObject {
    let mut map = WcsMap::new(2, proj, 1, 2).unwrap();
    for (m, value) in pv {
        map.set_pv(2, *m, *value).unwrap();
    }
    map.invert();
    plain(Box::new(map))
}

/// `test_zenithal_perspective_roundtrip`: an AZP WcsMap is written as a
/// `zenithal_perspective` with both its parameters and read back as the
/// AZP WcsMap, and an SZP WcsMap is written as a
/// `slant_zenithal_perspective`.
#[test]
fn zenithal_perspective_roundtrip() {
    let text = written(&wcsmap_fs(WcsProjection::Azp, &[(1, 2.0), (2, 30.0)]));
    assert!(
        text.contains("!transform/zenithal_perspective-1.3.0"),
        "{text}"
    );
    assert!(!text.contains("slant_zenithal_perspective"), "{text}");
    assert!(
        text.contains("mu: 2.0") && text.contains("gamma: 30.0"),
        "{text}"
    );
    let back = read_back_frameset(&text);
    let map = base_to_current(&back);
    let wcs = super::test_yamlchan::find_wcsmap(map.as_ref()).expect("a WcsMap");
    assert_eq!(wcs.projection(), WcsProjection::Azp);
    assert!((wcs.get_pv(2, 1).unwrap() - 2.0).abs() <= 1.0e-12);
    assert!((wcs.get_pv(2, 2).unwrap() - 30.0).abs() <= 1.0e-12);

    let text = written(&wcsmap_fs(
        WcsProjection::Szp,
        &[(1, 2.0), (2, 10.0), (3, 60.0)],
    ));
    assert!(
        text.contains("!transform/slant_zenithal_perspective-"),
        "{text}"
    );
}

/// Two ICRS SkyFrames.
fn icrs() -> Box<SkyFrame> {
    Box::new(SkyFrame::new(SkySystem::Icrs))
}

/// `test_write_identity_step`: an identity step between SkyFrames is
/// written as an `identity` and read back to an equivalent FrameSet.
#[test]
fn write_identity_step() {
    let mut fs = FrameSet::new(icrs());
    fs.add_frame(FrameRef::Base, Box::new(UnitMap::new(2).unwrap()), icrs())
        .unwrap();
    let text = written(&AnyObject::FrameSet(fs.clone()));
    assert!(text.contains("!transform/identity-"), "{text}");
    let back = read_back_frameset(&text);
    assert_eq!(back.nframe(), 2);
    check_same_tran(
        base_to_current(&fs).as_ref(),
        base_to_current(&back).as_ref(),
        true,
        1.0e-12,
        "identity step between SkyFrames",
    );
}

/// A MathMap of two inputs and outputs, which ASDF cannot describe.
fn unwritable_mathmap() -> DynMapping {
    Box::new(
        MathMap::new(
            2,
            2,
            &["y1 = x1 + x2", "y2 = x2"],
            &["x1 = y1 - y2", "x2 = y2"],
        )
        .unwrap(),
    )
}

/// `test_write_unwritable_sky_step`: a FrameSet whose MathMap joins a Frame
/// to a SkyFrame, or two SkyFrames, writes nothing and gives 0.
#[test]
fn write_unwritable_sky_step() {
    let mut fs = FrameSet::new(Box::new(BasicFrameBuilder::new(2).build().unwrap()));
    fs.add_frame(FrameRef::Base, unwritable_mathmap(), icrs())
        .unwrap();
    assert_not_written(
        &AnyObject::FrameSet(fs),
        "a MathMap from a Frame to a SkyFrame",
    );
    let mut fs = FrameSet::new(icrs());
    fs.add_frame(FrameRef::Base, unwritable_mathmap(), icrs())
        .unwrap();
    assert_not_written(&AnyObject::FrameSet(fs), "a MathMap between SkyFrames");
}

/// `test_write_unwritable_step`: a FrameSet whose MathMap joins two plain
/// Frames writes nothing and gives 0.
#[test]
fn write_unwritable_step() {
    assert_not_written(&plain(unwritable_mathmap()), "a MathMap between Frames");
}

/// `test_write_permmap_inverted`: an inverted PermMap is written with the
/// permutations of the direction it is used in, and read back transforms
/// points forward as before.
#[test]
fn write_permmap_inverted() {
    let mut pm = PermMap::new(&[2, 1, 2], &[2, 1], &[]).unwrap();
    pm.invert();
    let fs = plain_fs(Box::new(pm));
    let text = written(&AnyObject::FrameSet(fs.clone()));
    assert!(
        text.contains("      n_inputs: 2\n      mapping: [1, 0, 1]\n")
            && text.contains("        n_inputs: 3\n        mapping: [1, 0]\n"),
        "{text}"
    );
    let back = read_back_frameset(&text);
    check_same_tran(
        base_to_current(&fs).as_ref(),
        base_to_current(&back).as_ref(),
        false,
        0.0,
        "inverted PermMap",
    );
}

/// `test_write_permmap_bad_output`: a PermMap whose only output is bad is
/// written as a `constant`.
#[test]
fn write_permmap_bad_output() {
    let pm = PermMap::new(&[1, 0], &[-1], &[]).unwrap();
    let text = written(&plain(Box::new(pm)));
    assert!(
        text.contains("    transform: !transform/constant-"),
        "{text}"
    );
}

/// Whether `line` starts with a key of the root mapping.
fn root_key(line: &str) -> bool {
    let n = line
        .bytes()
        .take_while(|b| b.is_ascii_alphabetic() || *b == b'_')
        .count();
    n > 0 && line[n..].starts_with(':') && matches!(line.as_bytes().get(n + 1), None | Some(b' '))
}

/// `test_write_long_document`: documents longer than libyaml's 16 KB
/// output buffer, of PolyMaps of many coefficients and a chain of 120
/// Mappings, are written as whole lines and read back transforming points
/// as before.
///
/// The port's reader refuses the chain's document, which nests more deeply
/// than it admits (`WRITE_READ_BACK_EXCLUDED` has it as `size-chain-120`);
/// C reads it back.
#[test]
fn write_long_document() {
    for n in [1641, 1642, 5000, 0] {
        let map: DynMapping = if n > 0 {
            let terms: Vec<PolyTerm> = (0..n)
                .map(|i| term(1.5 * i as f64 + 0.25, 1, &[i]))
                .collect();
            Box::new(PolyMap::new(1, 1, &terms, None).unwrap())
        } else {
            let mut map = shift(&[0.5]);
            for i in 1..120 {
                map = if i % 2 == 1 {
                    series(map, zoom(1, i as f64 + 2.0))
                } else {
                    series(map, shift(&[i as f64 + 0.5]))
                };
            }
            map
        };
        let fs = plain_fs(map);
        let text = written(&AnyObject::FrameSet(fs.clone()));
        for (i, line) in text.lines().enumerate() {
            assert!(!line.is_empty(), "{n}: line {} is empty", i + 1);
            assert!(
                line.starts_with([' ', '#', '%'])
                    || line.starts_with("---")
                    || line == "..."
                    || root_key(line),
                "{n}: line {} is a fragment: {line}",
                i + 1
            );
        }
        let result = YamlChan::from_string(&text).read();
        if n == 0 {
            let err = result.unwrap_err();
            assert_eq!(err.code(), ErrorCode::Yaml, "{err}");
            continue;
        }
        let Ok(Some(AnyObject::FrameSet(back))) = result else {
            panic!("{n}: does not read back as a FrameSet");
        };
        let input = [-0.5, 0.25, 0.75];
        let out = fs.tran1(&input, true).unwrap();
        let out2 = back.tran1(&input, true).unwrap();
        for i in 0..3 {
            assert!(
                (out[i] - out2[i]).abs() <= 1.0e-12 * (out[i].abs() + 1.0),
                "{n}: read back gives {} at {}, expected {}",
                out2[i],
                input[i],
                out[i]
            );
        }
    }
}

/// The header of a document holding a `wcs` of two steps of the frames
/// `pixel` and `world`, the first step's transform the text `transform`.
fn shift_wcs(transform: &str, world: &str) -> String {
    format!(
        "#ASDF 1.0.0\n%YAML 1.1\n%TAG ! tag:stsci.edu:asdf/\n--- !core/asdf-1.1.0\n\
         wcs: !<tag:stsci.edu:gwcs/wcs-1.0.0>\n  name: ''\n  steps:\n\
         \x20 - !<tag:stsci.edu:gwcs/step-1.0.0>\n    frame: !<tag:stsci.edu:gwcs/frame-1.0.0>\n\
         \x20     name: pixel\n    transform: {transform}\n\
         \x20 - !<tag:stsci.edu:gwcs/step-1.0.0>\n    frame: !<tag:stsci.edu:gwcs/frame-1.0.0>\n\
         \x20     name: {world}\n...\n"
    )
}

/// `test_number_text`: values in a ShiftMap and a MatrixMap are written as
/// YAML 1.1 spells them, bad and NaN as `.nan`, the infinities as `.inf`
/// and `-.inf` (as bad in a MatrixMap), exponents with a decimal point and
/// -0.0 as 0.0, and read back to transform points as before; a document of
/// the spellings the Python asdf package writes, and each other spelling of
/// NaN and the infinities, reads.
#[test]
fn number_text() {
    let cases = [
        (BAD_VALUE, ".nan", ".nan"),
        (f64::NAN, ".nan", ".nan"),
        (f64::INFINITY, ".inf", ".nan"),
        (f64::NEG_INFINITY, "-.inf", ".nan"),
        (1.0e20, "1.0e+20", "1.0e+20"),
        (1.0e-20, "1.0e-20", "1.0e-20"),
        (1.5e20, "1.5e+20", "1.5e+20"),
        (-0.0, "0.0", "0.0"),
        (3.0, "3.0", "3.0"),
    ];
    for (value, shift_text, matrix_text) in cases {
        for matrixmap in [false, true] {
            let (map, want, pts): (DynMapping, String, PointSet) = if matrixmap {
                (
                    matrix2([value, 1.0, -1.0, 2.0]),
                    format!("- [{matrix_text}, 1.0]\n"),
                    columns(&[&[0.0, 1.0, -2.0], &[0.5, -0.5, 3.0]]),
                )
            } else {
                (
                    shift(&[value]),
                    format!("offset: {shift_text}\n"),
                    columns(&[&[0.0, 1.0, -2.0]]),
                )
            };
            let fs = plain_fs(map);
            let text = written(&AnyObject::FrameSet(fs.clone()));
            assert!(text.contains(&want), "{value}: no {want:?} in\n{text}");
            let back = read_back_frameset(&text);
            let out = fs.transform(&pts, true).unwrap();
            let out2 = back.transform(&pts, true).unwrap();
            for i in 0..out.ncoord() {
                for (a, b) in out.axis(i).iter().zip(out2.axis(i)) {
                    assert!(same_value(*a, *b), "{value}: {b} read back, {a} written");
                }
            }
        }
    }

    // The affine maps (0, 0) to the translation, (.nan, .inf), so to (bad,
    // inf), and (1, 0) to (bad, inf) too: C reads it as a WinMap whose
    // second axis has the scale 3 and the shift infinity.
    let (x, y) = asdf_spellings_affine();
    assert_eq!(x, [BAD_VALUE, BAD_VALUE]);
    assert_eq!(y, [f64::INFINITY, f64::INFINITY]);

    let spellings = [
        ".nan", ".NaN", ".NAN", ".inf", ".Inf", ".INF", "+.inf", "-.inf", "-.Inf", "-.INF",
        "1e+20", "2E-3",
    ];
    for (k, spelling) in spellings.iter().enumerate() {
        let doc = shift_wcs(
            &format!("!transform/shift-1.2.0\n      offset: {spelling}"),
            "world",
        );
        let out = read_back_frameset(&doc).tran1(&[0.0], true).unwrap()[0];
        let want = match k {
            0..3 => BAD_VALUE,
            3..7 => f64::INFINITY,
            7..10 => f64::NEG_INFINITY,
            10 => 1.0e20,
            _ => 2.0e-3,
        };
        assert_eq!(out, want, "{spelling}");
    }
}

/// The outputs, at (0, 0) and (1, 0), of the `affine` of the document of
/// the spellings the Python asdf package writes that `test_number_text`
/// reads.
fn asdf_spellings_affine() -> (Vec<f64>, Vec<f64>) {
    let doc = shift_wcs(
        "!transform/affine-1.2.0\n      matrix:\n      - [1.0e+20, 1.0e-20]\n      \
         - [-0.0, 3.0]\n      translation: [.nan, .inf]",
        "world",
    );
    read_back_frameset(&doc)
        .tran2(&[0.0, 1.0], &[0.0, 0.0], true)
        .unwrap()
}

/// `test_write_zoommap_inverted`: an inverted ZoomMap of factor 4 is
/// written with the factor 0.25 it applies, alone and in a FrameSet, and
/// in a FrameSet reads back transforming points as before both ways.
#[test]
fn write_zoommap_inverted() {
    for (k, nin) in [1, 3, 1, 2].into_iter().enumerate() {
        let zm = inverted(zoom(nin, 4.0));
        let obj = if k < 2 {
            AnyObject::from_mapping(zm.as_ref()).unwrap()
        } else {
            plain(zm.clone())
        };
        let text = written(&obj);
        assert!(
            text.contains("factor: 0.25\n") && !text.contains("factor: 4.0\n"),
            "{text}"
        );
        if k < 2 {
            continue;
        }
        let back = base_to_current(&read_back_frameset(&text));
        let input: Vec<&[f64]> = [[0.5], [-1.0], [3.0]][..nin]
            .iter()
            .map(|v| &v[..])
            .collect();
        let pts = columns(&input);
        for forward in [true, false] {
            let want = zm.transform(&pts, forward).unwrap();
            let got = back.transform(&pts, forward).unwrap();
            assert_eq!(got.view(), want.view(), "{nin} inputs, forward {forward}");
        }
    }
}

/// `test_write_zoommap_angle_name`: inverted ZoomMaps whose Zoom is within
/// the tolerances of the conversion from radians to degrees, and from
/// degrees to radians, are named as the reverse conversion.
#[test]
fn write_zoommap_angle_name() {
    let dr2d = 180.0 / std::f64::consts::PI;
    let dd2r = std::f64::consts::PI / 180.0;
    for (factor, want) in [
        (dr2d + 5.0e-9, "name: AST__DD2R\n"),
        (dd2r + 5.0e-13, "name: AST__DR2D\n"),
    ] {
        let zm = inverted(zoom(1, factor));
        let text = written(&AnyObject::from_mapping(zm.as_ref()).unwrap());
        assert!(text.contains(want), "{factor}: {text}");
    }
}

/// `test_write_remap_axes_one_output`: a PermMap of one output is written
/// as a `remap_axes` whose mapping is a sequence of one index.
#[test]
fn write_remap_axes_one_output() {
    let pm = PermMap::new(&[0, 1], &[2], &[]).unwrap();
    let text = written(&AnyObject::PermMap(pm));
    assert!(
        text.contains("mapping: [1]\n") && !text.contains("mapping: 1\n"),
        "{text}"
    );
}

/// `test_write_permmap_constants`: PermMaps giving some outputs constant
/// values, in each arrangement, are written as transforms of as many inputs
/// and outputs and read back transforming points as before both ways; a
/// PermMap of no inputs writes nothing and gives 0.
#[test]
fn write_permmap_constants() {
    let c = [7.5, -1.25];
    // (label, nin, inperm, nout, outperm, inperm given, inverted)
    #[allow(clippy::type_complexity)]
    let cases: [(&str, usize, &[i64], usize, &[i64], bool, bool); 13] = [
        ("one constant", 2, &[3, 1], 3, &[2, -1, 1], true, false),
        (
            "constants between inputs",
            2,
            &[2, 4],
            4,
            &[-2, 1, -1, 2],
            true,
            false,
        ),
        (
            "constants first",
            2,
            &[3, 4],
            4,
            &[-1, -2, 1, 2],
            true,
            false,
        ),
        (
            "constants last",
            2,
            &[1, 2],
            4,
            &[1, 2, -2, -1],
            true,
            false,
        ),
        ("no inperm", 2, &[], 3, &[2, 1, -1], false, false),
        (
            "more outputs than inputs",
            1,
            &[2],
            3,
            &[-1, 1, -2],
            true,
            false,
        ),
        (
            "fewer outputs than inputs",
            3,
            &[-2, 2, -1],
            2,
            &[-1, 2],
            true,
            false,
        ),
        ("all constant", 2, &[-1, -2], 2, &[-2, -1], true, false),
        (
            "an output beyond the inputs",
            1,
            &[1],
            2,
            &[1, 3],
            true,
            false,
        ),
        (
            "one constant of three inputs",
            3,
            &[-2, -2, -2],
            1,
            &[-1],
            true,
            false,
        ),
        ("bad inverse", 2, &[9, 1], 3, &[2, -1, 1], true, false),
        ("inverted", 2, &[2, 4], 4, &[-2, 1, -1, 2], true, true),
        (
            "inverted, fewer outputs",
            3,
            &[-2, 2, -1],
            2,
            &[-1, 2],
            true,
            true,
        ),
    ];
    let values: Vec<f64> = (0..12).map(|i| 0.5 * i as f64 - 1.75).collect();
    let points = |n: usize| -> PointSet {
        let cols: Vec<&[f64]> = (0..n).map(|j| &values[3 * j..3 * j + 3]).collect();
        columns(&cols)
    };
    for (label, nin, inperm, nout, outperm, useinperm, invert) in cases {
        let mut pm =
            PermMap::with_null_perms(nin, useinperm.then_some(inperm), nout, Some(outperm), &c)
                .unwrap();
        if invert {
            pm.invert();
        }
        let map: DynMapping = Box::new(pm);
        let fs = plain_fs(map.clone());
        let back = base_to_current(&read_back_frameset(&written(&AnyObject::FrameSet(fs))));
        assert_eq!(
            (back.nin(), back.nout()),
            (map.nin(), map.nout()),
            "{label}"
        );
        for (forward, n) in [(true, map.nin()), (false, map.nout())] {
            let pts = points(n);
            let want = map.transform(&pts, forward).unwrap();
            let got = back.transform(&pts, forward).unwrap();
            for i in 0..want.ncoord() {
                for (a, b) in want.axis(i).iter().zip(got.axis(i)) {
                    assert!(same_value(*a, *b), "{label}: {b} read back, {a} written");
                }
            }
        }
    }

    let pm = PermMap::with_null_perms(0, None, 2, Some(&[-2, -1]), &c).unwrap();
    assert_not_written(&AnyObject::PermMap(pm), "a PermMap with no inputs");
}

/// A two-axis divide of `a` by `b` in the form the writer recognises, as
/// C's `divide_of` makes with no hidden inversion.
fn divide_of(a: DynMapping, b: DynMapping) -> DynMapping {
    let fork = PermMap::with_null_perms(2, None, 4, Some(&[1, 2, 1, 2]), &[]).unwrap();
    let intrlv = PermMap::new(&[1, 3, 2, 4], &[1, 3, 2, 4], &[]).unwrap();
    series(
        series(series(Box::new(fork), parallel(a, b)), Box::new(intrlv)),
        parallel(divide_mathmap(), divide_mathmap()),
    )
}

/// Two LutMaps in parallel, a two-axis Mapping with no ASDF form.
fn lut_pair() -> DynMapping {
    let lut = || -> DynMapping { Box::new(LutMap::new(&[1.0, 2.0, 4.0], 1.0, 1.0).unwrap()) };
    parallel(lut(), lut())
}

/// `test_write_divide_unwritable_operand`: a divide whose numerator, or
/// denominator, has no ASDF form writes nothing and gives 0.
#[test]
fn write_divide_unwritable_operand() {
    let numerator = divide_of(lut_pair(), shift(&[3.0, 5.0]));
    assert_not_written(&plain(numerator), "an unwritable numerator");
    let denominator = divide_of(zoom(2, 2.0), lut_pair());
    assert_not_written(&plain(denominator), "an unwritable denominator");
}

/// `test_write_divide_unwritable_inverse`: a TranMap whose forward
/// transformation is a divide and whose inverse has no ASDF form writes
/// nothing and gives 0, alone and in a FrameSet.
#[test]
fn write_divide_unwritable_inverse() {
    let div = divide_of(zoom(2, 2.0), shift(&[3.0, 5.0]));
    let map: DynMapping = Box::new(TranMap::new(div, inverted(lut_pair())).unwrap());
    assert_not_written(&AnyObject::from_mapping(map.as_ref()).unwrap(), "alone");
    assert_not_written(&plain(map), "in a FrameSet");
}

/// `test_write_divide_hidden_inversion`: a divide with the numerator, the
/// denominator or the parallel CmpMap of both used in a direction its own
/// Invert attribute does not show reads back transforming points as
/// before.
///
/// A CmpMap of the port owns its components, so it cannot be given a
/// component and then have that component inverted behind it, as the C test
/// does; the three FrameSets are read from the Native dumps the write
/// oracle's probe made by C's steps, `inputs/plain-divide-hidden-*.native`.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn write_divide_hidden_inversion() {
    for what in ["a", "b", "ab"] {
        let text = fs::read_to_string(
            oracle_dir().join(format!("inputs/plain-divide-hidden-{what}.native")),
        )
        .unwrap();
        let Some(AnyObject::FrameSet(fs)) = NativeChannel::from_string(&text).read().unwrap()
        else {
            panic!("{what}: not a FrameSet");
        };
        let back = read_back_frameset(&written(&AnyObject::FrameSet(fs.clone())));
        check_same_tran(
            base_to_current(&fs).as_ref(),
            base_to_current(&back).as_ref(),
            false,
            1.0e-12,
            what,
        );
    }
}

/// `test_write_divide_inverted`: a divide read back, inverted, writes
/// nothing and gives 0, alone and in a FrameSet.
#[test]
fn write_divide_inverted() {
    let map = divide_of(zoom(2, 2.0), shift(&[3.0, 5.0]));
    let back = read_back_frameset(&written(&plain(map)));
    let map2 = inverted(base_to_current(&back));
    assert_not_written(&AnyObject::from_mapping(map2.as_ref()).unwrap(), "alone");
    let mut fs2 = FrameSet::new(Box::new(domain_frame(2, "WORLD")));
    fs2.add_frame(FrameRef::Base, map2, Box::new(domain_frame(2, "PIXEL")))
        .unwrap();
    assert_not_written(&AnyObject::FrameSet(fs2), "in a FrameSet");
}

/// `test_write_matrixmap_singular_inverted`: an inverted singular MatrixMap
/// writes nothing and gives 0 alone, in a FrameSet and as the matrix of an
/// `affine`; the same made from a regular matrix are written, and in a
/// FrameSet read back transforming points as before both ways.
#[test]
fn write_matrixmap_singular_inverted() {
    for singular in [true, false] {
        let m = if singular {
            [1.0, 2.0, 2.0, 4.0]
        } else {
            [1.0, 2.0, 3.0, 4.0]
        };
        for k in 0..3 {
            let mm = inverted(matrix2(m));
            let map = if k == 2 {
                series(mm, shift(&[3.0, 5.0]))
            } else {
                mm
            };
            let obj = if k == 0 {
                AnyObject::from_mapping(map.as_ref()).unwrap()
            } else {
                plain(map.clone())
            };
            if singular {
                assert_not_written(&obj, &format!("singular, shape {k}"));
                continue;
            }
            let text = written(&obj);
            if k > 0 {
                let back = read_back_frameset(&text);
                check_same_tran(
                    map.as_ref(),
                    base_to_current(&back).as_ref(),
                    true,
                    1.0e-12,
                    &format!("regular, shape {k}"),
                );
            }
        }
    }
}

/// `test_write_frame_many_axes`: Frames of 11 and 15 axes with a Symbol,
/// Unit and Label on every axis are written with every axis, alone and as
/// both Frames of a FrameSet, which reads back with every axis property and
/// the ShiftMap between the Frames.
#[test]
fn write_frame_many_axes() {
    for nax in [11, 15] {
        let mut frm1 = domain_frame(nax, "PIXEL");
        let mut frm2 = domain_frame(nax, "WORLD");
        for i in 1..=nax {
            for frm in [&mut frm1, &mut frm2] {
                frm.set_symbol(i, &format!("s{i}")).unwrap();
                frm.set_unit(i, "m").unwrap();
                frm.set_label(i, &format!("l{i}")).unwrap();
            }
        }
        let shifts: Vec<f64> = (1..=nax).map(|i| i as f64).collect();
        let mut fs = FrameSet::new(Box::new(frm1.clone()));
        fs.add_frame(FrameRef::Base, shift(&shifts), Box::new(frm2))
            .unwrap();
        let has_axes = |text: &str, copies: usize| {
            (1..=nax).all(|i| {
                let open = if i == 1 { '[' } else { ' ' };
                let close = if i < nax { ',' } else { ']' };
                text.matches(&format!("{open}s{i}{close}")).count() == copies
                    && text.matches(&format!("'l{i}'")).count() == copies
            }) && text.matches("!unit/unit-1.0.0 m").count() == nax * copies
        };
        let text = written(&AnyObject::BasicFrame(frm1));
        assert!(has_axes(&text, 1), "{nax} axes alone:\n{text}");
        let text = written(&AnyObject::FrameSet(fs));
        assert!(has_axes(&text, 2), "{nax} axes in a FrameSet:\n{text}");

        let mut back = read_back_frameset(&text);
        assert_eq!(back.nframe(), 2);
        assert_eq!((back.nin(), back.nout()), (nax, nax));
        for iframe in 1..=2 {
            back.set_current(FrameRef::Index(iframe)).unwrap();
            for i in 1..=nax {
                assert_eq!(back.symbol(i).unwrap(), format!("s{i}"));
                assert_eq!(back.label(i).unwrap(), format!("l{i}"));
                assert_eq!(back.unit(i).unwrap(), "m");
            }
        }
        let input: Vec<Vec<f64>> = (0..nax).map(|i| vec![0.5 * i as f64]).collect();
        let refs: Vec<&[f64]> = input.iter().map(Vec::as_slice).collect();
        let out = back.transform(&columns(&refs), false).unwrap();
        for i in 0..nax {
            let want = 0.5 * i as f64 - i as f64 - 1.0;
            assert!((out.axis(i)[0] - want).abs() < 1.0e-12, "axis {}", i + 1);
        }
    }
}

/// `test_write_cmpmap_pattern_error`: a parallel CmpMap of a MatrixMap of
/// two inputs and three outputs and a ShiftMap is not taken for an
/// `affine`, and as the MatrixMap cannot be written, writes nothing and
/// gives 0.
#[test]
fn write_cmpmap_pattern_error() {
    let m6 = MatrixMap::new(ndarray::array![[1.0, 2.0], [3.0, 4.0], [5.0, 6.0]]).unwrap();
    let map = parallel(Box::new(m6), shift(&[3.0, 5.0]));
    assert_not_written(
        &AnyObject::from_mapping(map.as_ref()).unwrap(),
        "a parallel 2-to-3 MatrixMap and ShiftMap",
    );
}

/// A FrameSet from an ICRS SkyFrame to a pixel Frame through `map`.
fn from_sky(map: DynMapping) -> FrameSet {
    let mut fs = FrameSet::new(icrs());
    fs.add_frame(FrameRef::Base, map, Box::new(domain_frame(2, "PIXEL")))
        .unwrap();
    fs
}

/// `test_write_merged_scaling`: steps from an ICRS SkyFrame whose
/// transforms take the conversion from degrees to radians before them
/// merged in, a ZoomMap, a TranMap of ZoomMaps, that TranMap of one axis
/// beside a ZoomMap and a TranMap of `affine`s, and one into whose custom
/// inverse, a `compose`, no conversion can be merged, read back
/// transforming points as before both ways.
#[test]
fn write_merged_scaling() {
    let tranmap =
        |n: usize| -> DynMapping { Box::new(TranMap::new(zoom(n, 3.0), zoom(n, 0.5)).unwrap()) };
    let affine = |m: [f64; 4]| series(matrix2(m), shift(&[1.0, -2.0]));
    let maps: [(&str, DynMapping); 5] = [
        ("A ZoomMap from a SkyFrame", zoom(2, 3.0)),
        ("A TranMap of ZoomMaps from a SkyFrame", tranmap(2)),
        (
            "A parallel TranMap and ZoomMap from a SkyFrame",
            parallel(tranmap(1), zoom(1, 4.0)),
        ),
        (
            "A TranMap of affine CmpMaps from a SkyFrame",
            Box::new(
                TranMap::new(affine([0.6, -0.8, 0.8, 0.6]), affine([2.0, 0.0, 0.0, 2.0])).unwrap(),
            ),
        ),
        (
            "A TranMap of a ZoomMap whose inverse is a compose from a SkyFrame",
            Box::new(
                TranMap::new(zoom(2, 3.0), series(zoom(2, 0.5), shift(&[1.0, -2.0]))).unwrap(),
            ),
        ),
    ];
    for (label, map) in maps {
        check_written_fs(&from_sky(map), label);
    }
}

/// `test_write_compose_one_left`: a CmpMap of a UnitMap and a ZoomMap, with
/// an Ident, is written with PreserveName as `scale`s named by the Ident,
/// and a TranMap of it and a ZoomMap that is not its inverse reads back
/// transforming points as before both ways.
#[test]
fn write_compose_one_left() {
    let mut fwd = CmpMap::new(
        Box::new(UnitMap::new(2).unwrap()),
        zoom(2, 3.0),
        Composition::Series,
    )
    .unwrap();
    fwd.set_ident("named");
    let fwd: DynMapping = Box::new(fwd);
    let mut chan = YamlChan::with_string_sink();
    chan.set_yaml_encoding(YamlEncoding::Asdf);
    chan.set_preserve_name(true);
    assert_eq!(chan.write(&plain(fwd.clone())).unwrap(), 1);
    let text = chan.into_string();
    assert_eq!(text.matches("name: named").count(), 1, "{text}");
    assert_eq!(text.matches("!transform/scale-").count(), 2, "{text}");

    let map: DynMapping = Box::new(TranMap::new(fwd, zoom(2, 0.25)).unwrap());
    check_written_fs(&plain_fs(map), "A TranMap of a compose of one transform");
}

/// `test_write_frameset_paths`: FrameSets whose paths from the base to the
/// current Frame use Mappings in different directions, up and down a tree
/// and along a link a merged FrameSet stores reversed, read back
/// transforming points as before both ways.
#[test]
fn write_frameset_paths() {
    for i in 0..3 {
        let fs = if i < 2 {
            let mut fs = FrameSet::new(Box::new(domain_frame(2, "ROOT")));
            fs.add_frame(
                FrameRef::Index(1),
                shift(&[1.0, 2.0]),
                Box::new(domain_frame(2, "LEFT")),
            )
            .unwrap();
            fs.add_frame(
                FrameRef::Index(1),
                zoom(2, 3.0),
                Box::new(domain_frame(2, "MIDDLE")),
            )
            .unwrap();
            fs.add_frame(
                FrameRef::Index(3),
                matrix2([0.6, -0.8, 0.8, 0.6]),
                Box::new(domain_frame(2, "RIGHT")),
            )
            .unwrap();
            fs.set_base(FrameRef::Index(if i == 1 { 4 } else { 2 }))
                .unwrap();
            fs.set_current(FrameRef::Index(if i == 1 { 2 } else { 4 }))
                .unwrap();
            fs
        } else {
            let mut other = FrameSet::new(Box::new(domain_frame(2, "B1")));
            other
                .add_frame(
                    FrameRef::Base,
                    zoom(2, 3.0),
                    Box::new(domain_frame(2, "B2")),
                )
                .unwrap();
            let mut fs = FrameSet::new(Box::new(domain_frame(2, "PIXEL")));
            fs.add_frame(FrameRef::Base, shift(&[1.0, 2.0]), Box::new(other))
                .unwrap();
            fs.set_base(FrameRef::Index(1)).unwrap();
            fs.set_current(FrameRef::Index(2)).unwrap();
            fs
        };
        check_written_fs(&fs, &format!("path {i}"));
    }
}

/// `test_write_divide_permuted`: chains of the form of a divide whose first
/// PermMap swaps the numerator's inputs, or whose second does not
/// interleave, are not written as a `divide`.
#[test]
fn write_divide_permuted() {
    for (fork, intrlv) in [([2, 1, 1, 2], [1, 3, 2, 4]), ([1, 2, 1, 2], [1, 2, 3, 4])] {
        let fork = PermMap::with_null_perms(2, None, 4, Some(&fork), &[]).unwrap();
        let intrlv = PermMap::new(&intrlv, &intrlv, &[]).unwrap();
        let map = series(
            series(
                series(Box::new(fork), parallel(zoom(2, 2.0), shift(&[3.0, 5.0]))),
                Box::new(intrlv),
            ),
            parallel(divide_mathmap(), divide_mathmap()),
        );
        let (result, text) = write_asdf(&AnyObject::from_mapping(map.as_ref()).unwrap());
        assert!(result.is_ok(), "{result:?}");
        assert!(!text.contains("transform/divide-"), "{text}");
    }
}

/// `test_write_skyframe_no_asdf`: SkyFrames of the HELIOECLIPTIC and
/// UNKNOWN Systems, alone and as the base or current Frame of a FrameSet,
/// write nothing and give 0.
#[test]
fn write_skyframe_no_asdf() {
    for system in [SkySystem::Helioecliptic, SkySystem::Unknown] {
        let sky = || Box::new(SkyFrame::new(system));
        let pixel = || Box::new(domain_frame(2, "PIXEL"));
        let unit = || -> DynMapping { Box::new(UnitMap::new(2).unwrap()) };
        assert_not_written(&AnyObject::SkyFrame(*sky()), "alone");
        let mut fs = FrameSet::new(sky());
        fs.add_frame(FrameRef::Base, unit(), pixel()).unwrap();
        assert_not_written(&AnyObject::FrameSet(fs), "as a base Frame");
        let mut fs = FrameSet::new(pixel());
        fs.add_frame(FrameRef::Base, unit(), sky()).unwrap();
        assert_not_written(&AnyObject::FrameSet(fs), "as a current Frame");
    }
}

/// `test_write_polymap_empty_output`: PolyMaps of two outputs, one of which
/// has no terms, write nothing and give 0.
#[test]
fn write_polymap_empty_output() {
    for out in [1, 2] {
        let terms = [term(1.0, out, &[1, 0]), term(2.0, out, &[0, 1])];
        let pm = PolyMap::new(2, 2, &terms, None).unwrap();
        assert_not_written(&AnyObject::PolyMap(pm), "a PolyMap with an empty output");
    }
}

/// `test_write_matrixmap_bad_element`: an inverted diagonal MatrixMap with
/// a zero on its diagonal, alone and followed by a ShiftMap, in a FrameSet,
/// writes nothing and gives 0.
#[test]
fn write_matrixmap_bad_element() {
    for with_shift in [false, true] {
        let mm = inverted(Box::new(MatrixMap::diagonal(2, 2, &[2.0, 0.0]).unwrap()));
        let map = if with_shift {
            series(mm, shift(&[1.0, 2.0]))
        } else {
            mm
        };
        assert_not_written(&plain(map), "an inverted MatrixMap with a bad element");
    }
}

/// A FrameSet from a pixel Frame to `sky` through an inverted WcsMap of
/// `proj`.
fn pix_to_sky(proj: WcsProjection, sky: SkyFrame) -> FrameSet {
    let mut map = WcsMap::new(2, proj, 1, 2).unwrap();
    map.invert();
    let mut fs = FrameSet::new(Box::new(domain_frame(2, "PIXEL")));
    fs.add_frame(FrameRef::Base, Box::new(map), Box::new(sky))
        .unwrap();
    fs
}

/// `test_write_skyframe_permuted`: an ICRS SkyFrame with its latitude axis
/// first reads back transforming points as before both ways.
#[test]
fn write_skyframe_permuted() {
    let mut sky = SkyFrame::new(SkySystem::Icrs);
    sky.perm_axes(&[2, 1]).unwrap();
    check_written_fs(
        &pix_to_sky(WcsProjection::Tan, sky),
        "A SkyFrame with permuted axes",
    );
}

/// `test_write_healpix`: HPX and XPH projections read back transforming
/// points as before both ways.
#[test]
fn write_healpix() {
    for proj in [WcsProjection::Hpx, WcsProjection::Xph] {
        check_written_fs(
            &pix_to_sky(proj, SkyFrame::new(SkySystem::Icrs)),
            &format!("{proj:?}"),
        );
    }
}

/// `test_write_ecliptic`: an ECLIPTIC SkyFrame of equinox J2010 reads back
/// transforming points as before both ways, as an ECLIPTIC SkyFrame of the
/// same equinox.
#[test]
fn write_ecliptic() {
    let mut sky = SkyFrame::new(SkySystem::Ecliptic);
    sky.set_equinox_year(2010.0);
    let fs = pix_to_sky(WcsProjection::Tan, sky);
    check_written_fs(&fs, "An ECLIPTIC SkyFrame");
    let back = read_back_frameset(&written(&AnyObject::FrameSet(fs)));
    let sky2 = back
        .frame(FrameRef::Current)
        .unwrap()
        .as_any()
        .downcast_ref::<SkyFrame>()
        .expect("a SkyFrame");
    assert_eq!(sky2.system(), SkySystem::Ecliptic);
    assert!((sky2.equinox_year() - 2010.0).abs() <= 1.0e-9);
}

/// `test_write_parallel_affine`: a MatrixMap and a ShiftMap in parallel,
/// alone and in a longer parallel CmpMap, read back transforming points as
/// before both ways.
#[test]
fn write_parallel_affine() {
    for longer in [false, true] {
        let mut map = parallel(matrix2([0.6, -0.8, 0.8, 0.6]), shift(&[1.0, -2.0]));
        if longer {
            map = parallel(parallel(map, zoom(1, 2.0)), shift(&[3.0]));
        }
        check_written_fs(&plain_fs(map), &format!("longer {longer}"));
    }
}

/// `test_write_affine_after_inverted_write`: a CmpMap of a MatrixMap and a
/// ShiftMap written while inverted is a `compose`, and inverted back and
/// written again is an `affine`.
#[test]
fn write_affine_after_inverted_write() {
    let mut map = series(matrix2([0.6, -0.8, 0.8, 0.6]), shift(&[100.0, -50.0]));
    map.invert();
    let text = written(&AnyObject::from_mapping(map.as_ref()).unwrap());
    assert!(text.contains("compose"), "{text}");
    map.invert();
    let text = written(&AnyObject::from_mapping(map.as_ref()).unwrap());
    assert!(
        text.contains("affine") && !text.contains("compose"),
        "{text}"
    );
}

/// A series CmpMap of a ShiftMap and a rotation MatrixMap, an `affine`, as
/// C's `shift_matrix` builds it.
fn shift_matrix() -> DynMapping {
    series(shift(&[1.0, 2.0]), matrix2([0.6, -0.8, 0.8, 0.6]))
}

/// A series CmpMap of a parallel CmpMap, of the inverse of `g` and a
/// UnitMap, and a ZoomMap, as C's `holding_affine` builds it without
/// changing the parallel CmpMap's Invert back.
fn holding_affine(g: DynMapping) -> DynMapping {
    let c = inverted(parallel(g, Box::new(UnitMap::new(1).unwrap())));
    series(c, zoom(3, 2.0))
}

/// `test_write_component_affine`: an `affine` held, through a parallel
/// CmpMap, in a series CmpMap that is no ASDF transform is written as an
/// `affine`, as built and read from a Native dump; and the `affine`'s
/// CmpMap, inverted, written alone after the series CmpMap is an `affine`.
///
/// C also writes the series CmpMap after changing back the parallel
/// CmpMap's own Invert attribute, which the public API of the port cannot
/// do to a component a CmpMap holds.
/// The series CmpMap so changed has a Native dump, which the write oracle's
/// case `notasdf-component-affine-reset` reads and writes.
#[test]
fn write_component_affine() {
    let p = holding_affine(shift_matrix());
    let built = AnyObject::from_mapping(p.as_ref()).unwrap();
    let dumped = NativeChannel::from_string(&native_dump(&built))
        .read()
        .unwrap()
        .unwrap();
    for (label, obj) in [("as built", built), ("read from a Native dump", dumped)] {
        let text = written(&obj);
        assert!(
            text.contains("affine") && !text.contains("shift-"),
            "An affine in a CmpMap {label} was not written as an affine:\n{text}"
        );
    }

    let g = shift_matrix();
    written(&AnyObject::from_mapping(holding_affine(g.clone()).as_ref()).unwrap());
    let text = written(&AnyObject::from_mapping(inverted(g).as_ref()).unwrap());
    assert!(
        text.contains("affine") && !text.contains("compose"),
        "{text}"
    );
}

/// `test_write_conversion_inverse`: steps whose transform has a custom
/// inverse that a simplification of the conversion or identity it is would
/// lose, a TranMap of a ZoomMap of factor `AST__DR2D` from an ICRS SkyFrame
/// and a ShiftMap and a TranMap of a UnitMap between plain Frames, read
/// back transforming points as before both ways.
#[test]
fn write_conversion_inverse() {
    let dr2d = 180.0 / std::f64::consts::PI;
    let mut fs = FrameSet::new(icrs());
    fs.add_frame(
        FrameRef::Base,
        Box::new(TranMap::new(zoom(2, dr2d), zoom(2, 0.5)).unwrap()),
        Box::new(domain_frame(2, "WORLD")),
    )
    .unwrap();
    check_written_fs(&fs, "A TranMap of an angle conversion from a SkyFrame");

    let map = series(
        shift(&[0.1, 0.2]),
        Box::new(TranMap::new(Box::new(UnitMap::new(2).unwrap()), zoom(2, 0.5)).unwrap()),
    );
    let mut fs = FrameSet::new(Box::new(domain_frame(2, "PIXEL")));
    fs.add_frame(FrameRef::Base, map, Box::new(domain_frame(2, "WORLD")))
        .unwrap();
    check_written_fs(&fs, "A ShiftMap and a TranMap of a UnitMap");
}

/// `test_write_frame_default_axes`: a Frame of three axes, only the second
/// with a Symbol and a Label set, reads back with each axis's own Symbol
/// and Label.
#[test]
fn write_frame_default_axes() {
    let mut frame = domain_frame(3, "PIX");
    frame.set_symbol(2, "b").unwrap();
    frame.set_label(2, "Bee").unwrap();
    let mut fs = FrameSet::new(Box::new(domain_frame(3, "GRID")));
    fs.add_frame(
        FrameRef::Base,
        Box::new(UnitMap::new(3).unwrap()),
        Box::new(frame.clone()),
    )
    .unwrap();
    let back = read_back_frameset(&written(&AnyObject::FrameSet(fs)));
    let frame2 = back.frame(FrameRef::Current).unwrap();
    for axis in 1..=3 {
        assert_eq!(frame2.symbol(axis).unwrap(), frame.symbol(axis).unwrap());
        assert_eq!(frame2.label(axis).unwrap(), frame.label(axis).unwrap());
    }
}

/// `test_write_one_element_sequences`: a FrameSet of one Frame of one axis,
/// with its Symbol, Unit and Label set, is written with its steps and the
/// axis properties as sequences of one element, and reads back with the
/// Frame and its axis.
#[test]
fn write_one_element_sequences() {
    let mut frame = domain_frame(1, "PIXEL");
    frame.set_symbol(1, "p").unwrap();
    frame.set_unit(1, "m").unwrap();
    frame.set_label(1, "Pee").unwrap();
    let text = written(&AnyObject::FrameSet(FrameSet::new(Box::new(frame))));
    for needle in [
        "  steps:\n  - !<tag:stsci.edu:gwcs/step-",
        "axes_names: [p]",
        "unit: [!unit/unit-1.0.0 m]",
        "axis_physical_types: ['Pee']",
    ] {
        assert!(text.contains(needle), "{needle} is not in\n{text}");
    }
    let back = read_back_frameset(&text);
    let frame = back.frame(FrameRef::Current).unwrap();
    assert_eq!(back.nframe(), 1);
    assert_eq!(frame.naxes(), 1);
    assert_eq!(frame.symbol(1).unwrap(), "p");
    assert_eq!(frame.unit(1).unwrap(), "m");
    assert_eq!(frame.label(1).unwrap(), "Pee");
}

/// `test_write_one_frame`: FrameSets of one Frame of two and of three axes
/// with no axis attributes set, and of two such Frames of three axes, read
/// back with the axes and Domain of their Frames.
#[test]
fn write_one_frame() {
    for i in 0..3 {
        let nax = if i == 0 { 2 } else { 3 };
        let mut fs = FrameSet::new(Box::new(domain_frame(nax, "PIXEL")));
        if i == 2 {
            fs.add_frame(
                FrameRef::Base,
                Box::new(UnitMap::new(3).unwrap()),
                Box::new(domain_frame(3, "CUBE")),
            )
            .unwrap();
        }
        let back = read_back_frameset(&written(&AnyObject::FrameSet(fs)));
        let frame = back.frame(FrameRef::Current).unwrap();
        assert_eq!(back.nframe(), if i == 2 { 2 } else { 1 });
        assert_eq!(frame.naxes(), nax);
        assert_eq!(frame.domain(), if i == 2 { "CUBE" } else { "PIXEL" });
    }
}

/// `test_permmap_cycle_roundtrip`: a PermMap that permutes three axes
/// cyclically, which is not its own inverse, reads back transforming points
/// as before both ways.
#[test]
fn permmap_cycle_roundtrip() {
    let map = PermMap::new(&[3, 1, 2], &[2, 3, 1], &[]).unwrap();
    check_written_fs(&plain_fs(Box::new(map)), "A cyclic PermMap");
}

/// `test_write_wcsmap_axes`: inverted TAN WcsMaps whose longitude axis is
/// not their first, of two axes with the latitude first to an ICRS
/// SkyFrame, and of three axes with the longitude and latitude the second
/// and third and the third and first, read back transforming points as
/// before both ways.
#[test]
fn write_wcsmap_axes() {
    for (nax, lon, lat) in [(2, 2, 1), (3, 2, 3), (3, 3, 1)] {
        let mut map = WcsMap::new(nax, WcsProjection::Tan, lon, lat).unwrap();
        map.invert();
        let current: Box<dyn Frame> = if nax == 2 {
            icrs()
        } else {
            Box::new(domain_frame(3, "WORLD"))
        };
        let mut fs = FrameSet::new(Box::new(domain_frame(nax, "PIXEL")));
        fs.add_frame(FrameRef::Base, Box::new(map), current)
            .unwrap();
        check_written_fs(&fs, &format!("A WcsMap of {nax} axes, longitude {lon}"));
    }
}

/// A rotation of the sphere: a SphMap inverted, a MatrixMap that rotates
/// about the third axis and a SphMap.
fn sky_rotation() -> CmpMap {
    let r = MatrixMap::new(ndarray::array![
        [0.0, 1.0, 0.0],
        [-1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0]
    ])
    .unwrap();
    let first = CmpMap::new(
        inverted(Box::new(SphMap::new())),
        Box::new(r),
        Composition::Series,
    )
    .unwrap();
    CmpMap::new(
        Box::new(first),
        Box::new(SphMap::new()),
        Composition::Series,
    )
    .unwrap()
}

/// `test_write_ident_cmpmap`: a rotation in a CmpMap with an Ident, or
/// whose own CmpMap has one, is written as a `rotate3d`, and a MatrixMap
/// and ShiftMap in a CmpMap with an Ident as one `affine`; and a CmpMap
/// with an Ident holding an inverted affine is written alike before and
/// after another CmpMap holding the affine forward is written.
#[test]
fn write_ident_cmpmap() {
    for own in [false, true] {
        let mut rot = sky_rotation();
        if own {
            rot.set_ident("rotation");
        }
        let mut map = CmpMap::new(Box::new(rot), zoom(2, 2.0), Composition::Series).unwrap();
        if !own {
            map.set_ident("outer");
        }
        let text = written(&AnyObject::CmpMap(map));
        assert!(text.contains("rotate3d"), "{text}");
    }

    let affine = series(matrix2([0.6, -0.8, 0.8, 0.6]), shift(&[1.0, 2.0]));
    let mut map = CmpMap::new(affine, zoom(2, 2.0), Composition::Series).unwrap();
    map.set_ident("outer");
    let text = written(&AnyObject::CmpMap(map));
    assert!(
        text.contains("affine") && !text.contains("shift-"),
        "{text}"
    );

    let g = shift_matrix();
    let mut p = CmpMap::new(inverted(g.clone()), zoom(2, 2.0), Composition::Series).unwrap();
    p.set_ident("keep");
    let q = AnyObject::CmpMap(CmpMap::new(g, zoom(2, 3.0), Composition::Series).unwrap());
    let p = AnyObject::CmpMap(p);
    let first = written(&p);
    written(&q);
    assert_eq!(written(&p), first);
}

/// `test_write_whole_cmpmap_name`: a CmpMap that is, as a whole, one affine
/// or one rotate3d is written with its Ident as the transform's name when
/// the YamlChan preserves names and with its ID otherwise; and a FrameSet
/// holding the affine with an Ident reads back holding a Mapping with that
/// Ident.
#[test]
fn write_whole_cmpmap_name() {
    fn affine() -> CmpMap {
        CmpMap::new(
            matrix2([0.6, -0.8, 0.8, 0.6]),
            shift(&[1.0, 2.0]),
            Composition::Series,
        )
        .unwrap()
    }
    for preserve in [false, true] {
        for (tag, mut map) in [
            ("!transform/affine-", affine()),
            ("!transform/rotate3d-", sky_rotation()),
        ] {
            if preserve {
                map.set_ident("whole");
            } else {
                map.set_id("whole");
            }
            let mut chan = YamlChan::with_string_sink();
            chan.set_yaml_encoding(YamlEncoding::Asdf);
            chan.set_preserve_name(preserve);
            assert_eq!(chan.write(&AnyObject::CmpMap(map)).unwrap(), 1);
            let text = chan.into_string();
            assert_eq!(text.matches(tag).count(), 1, "{text}");
            assert_eq!(text.matches("name: whole\n").count(), 1, "{text}");
        }
    }

    let mut map = affine();
    map.set_ident("whole");
    let fs = fs2(
        domain_frame(2, "PIXEL"),
        Box::new(map),
        domain_frame(2, "WORLD"),
    );
    let mut chan = YamlChan::with_string_sink();
    chan.set_yaml_encoding(YamlEncoding::Asdf);
    chan.set_preserve_name(true);
    assert_eq!(chan.write(&fs).unwrap(), 1);
    let mut chan = YamlChan::from_string(&chan.into_string());
    chan.set_preserve_name(true);
    let obj = chan.read().unwrap().expect("the document holds a FrameSet");
    let dump = native_dump(&obj);
    assert!(dump.contains("Ident = \"whole\""), "{dump}");
}

/// `test_write_repeated_mapping`: one diagonal MatrixMap held twice, in
/// its two directions, next to each other, then a MatrixMap and ShiftMap
/// that form an affine, is written once with each matrix.
#[test]
fn write_repeated_mapping() {
    let d: DynMapping = Box::new(MatrixMap::diagonal(2, 2, &[2.0, 3.0]).unwrap());
    let h = series(
        series(inverted(d.clone()), matrix2([0.6, -0.8, 0.8, 0.6])),
        shift(&[1.0, 2.0]),
    );
    let text = written(&AnyObject::from_mapping(series(d, h).as_ref()).unwrap());
    assert_eq!(text.matches("[2.0, 0.0]").count(), 1, "{text}");
    assert_eq!(text.matches("[0.5, 0.0]").count(), 1, "{text}");
}

/// `test_write_keeps_invert`: writing a CmpMap holding an affine, one
/// holding a TranMap and one holding a rotation leaves their Native dumps
/// as they were.
#[test]
fn write_keeps_invert() {
    let maps: [DynMapping; 3] = [
        series(shift_matrix(), zoom(2, 2.0)),
        series(
            Box::new(TranMap::new(zoom(2, 2.0), shift(&[1.0, 2.0])).unwrap()),
            matrix2([0.6, -0.8, 0.8, 0.6]),
        ),
        Box::new(sky_rotation()),
    ];
    for map in maps {
        let obj = AnyObject::from_mapping(map.as_ref()).unwrap();
        let before = native_dump(&obj);
        written(&obj);
        assert_eq!(native_dump(&obj), before);
    }
}

/// A PolyMap whose table of coefficients would hold more than
/// `MAX_YAML_WRITE_POLYNOMIAL_VALUES` fails to write with `ErrorCode::Yaml`
/// and nothing written, a limit of the port; one whose table holds as many
/// is written.
#[test]
fn a_polynomial_table_is_bounded() {
    let limit = MAX_YAML_WRITE_POLYNOMIAL_VALUES;
    let poly = |nin: usize, powers: &[usize]| {
        let map = PolyMap::new(nin, 1, &[term(1.0, 1, powers)], None).unwrap();
        AnyObject::PolyMap(map)
    };
    let refused = [
        (1, vec![limit]),
        (1, vec![usize::MAX]),
        (1, vec![1 << 40]),
        (2, vec![1 << 33, 1 << 33]),
        (2, vec![usize::MAX, usize::MAX]),
        (2, vec![999, 1000]),
        (2, vec![0, limit]),
    ];
    for (nin, powers) in refused {
        let (result, text) = write_asdf(&poly(nin, &powers));
        let err = result.expect_err(&format!("{powers:?} was written"));
        assert_eq!(err.code(), ErrorCode::Yaml, "{err}");
        assert!(
            err.to_string()
                .contains(&format!("more than {limit} values")),
            "{err}"
        );
        assert_eq!(text, "");
    }
    for (nin, powers) in [(1, vec![limit - 1]), (2, vec![999, 999])] {
        let text = written(&poly(nin, &powers));
        assert!(text.contains("polynomial"));
    }
}
