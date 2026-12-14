// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Writing ASDF through a YamlChan, against what the C library writes.
//!
//! The write oracle is `tests/yamlchan_write_oracle/`, indexed by its
//! `cases.txt`, whose layout the directory's `README.md` describes: each case
//! is an Object, the settings of the YamlChan that writes it, and what the C
//! library built with libyaml gave, a document, nothing, or an error.
//! A case whose root is a Mapping is written here through the public API and
//! must give C's outcome: the same document, compared byte for byte on macOS
//! aarch64, where the oracle was captured, and elsewhere line by line and
//! token by token with numbers within libm rounding; 0 with nothing written;
//! or C's error code and messages.
//! Each is written twice, and the second write must give the same document.
//!
//! A case whose writer the port does not have yet is listed in `PENDING`
//! with the missing piece, and a case whose outcome differs from C's for a
//! reason the port keeps in `WRITE_ORACLE_EXCLUDED`; a companion test fails
//! once a listed case gives C's outcome.
//! The cases whose root is a Frame or FrameSet wait for the writers of
//! Frames.
//!
//! C ancestor: none; the oracle is captured by
//! `tools/oracle_fixtures/yaml_write_probe.c`.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use starlink_ast::constants::{MAX_YAML_MAPPING_NESTING, MAX_YAML_WRITE_NESTING};
use starlink_ast::error::{AstError, AstResult, ErrorCode};
use starlink_ast::frames::{BasicFrameBuilder, FrameRef};
use starlink_ast::keymap::KeyMap;
use starlink_ast::mappings::{
    CmpMap, Composition, DynMapping, Mapping, MatrixMap, PermMap, ShiftMap, TranMap, WcsMap,
    WcsProjection, WinMap, ZoomMap,
};
use starlink_ast::{AnyObject, Channel, NativeChannel, YamlChan, YamlEncoding};

use super::common::{c_name, tokens_within_libm_rounding};

/// The matching of a sequence of Mappings as one affine transform.
const AFFINE: &str =
    "the matching of a MatrixMap and ShiftMap as one affine transform is not ported";
/// The matching of a sequence of Mappings as one rotate3d transform.
const ROTATE3D: &str =
    "the matching of a SphMap, MatrixMap and SphMap as one rotate3d transform is not ported";
/// The matching of a sequence of Mappings as one divide transform.
const DIVIDE: &str = "the matching of the Mappings a divide is read as is not ported";

/// The cases whose writer the port does not have yet, each with what is
/// missing.
const PENDING: &[(&str, &str)] = &[
    ("rotate3d", ROTATE3D),
    ("rotate3d-unit-matrix", ROTATE3D),
    ("rotate3d-in-chain", ROTATE3D),
    ("affine-bare", AFFINE),
    ("affine-inverted-matrix", AFFINE),
    ("affine-in-chain", AFFINE),
    ("affine-parallel", AFFINE),
    ("affine-two", AFFINE),
    ("divide-bare", DIVIDE),
    ("divide-2d", DIVIDE),
    ("divide-a-inverted", DIVIDE),
    ("divide-in-chain", DIVIDE),
    ("divide-hidden-a", DIVIDE),
    ("divide-hidden-b", DIVIDE),
    ("divide-hidden-ab", DIVIDE),
];

/// The cases whose outcome the port does not compare with C's, each with the
/// reason.
const WRITE_ORACLE_EXCLUDED: &[(&str, &str)] = &[];

/// The number of cases whose root is a Mapping that are compared with C's
/// outcome: those of `cases.txt`, less the pending and excluded ones.
const COMPARED: usize = 160;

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

/// The cases whose root is a Mapping.
fn mapping_cases() -> Vec<Case> {
    cases()
        .into_iter()
        .filter(|c| c.root == "mapping")
        .collect()
}

/// The Object of a case built in code, as the probe builds it.
fn built(name: &str) -> AnyObject {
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
    let (result, text) = write(case, &obj);
    let name = &case.name;
    match case.expect {
        Expect::Asdf => {
            let want = fs::read_to_string(oracle_dir().join(format!("{name}.asdf"))).unwrap();
            match result {
                Ok(1) if same_document(&text, &want) => {}
                Ok(1) => return Err(format!("{name}: differs\n--- port\n{text}--- C\n{want}")),
                other => return Err(format!("{name}: gave {other:?}, C a document")),
            }
            let (again, text2) = write(case, &obj);
            if !matches!(again, Ok(1)) || text2 != text {
                return Err(format!("{name}: a second write differs"));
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

/// Whether `name` is listed in `list`.
fn listed(list: &[(&str, &str)], name: &str) -> bool {
    list.iter().any(|(n, _)| *n == name)
}

/// Every case whose root is a Mapping, neither pending nor excluded, gives
/// what C gave.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn mapping_cases_match_c() {
    let mut failures = Vec::new();
    let mut compared = 0;
    for case in mapping_cases() {
        if listed(PENDING, &case.name) || listed(WRITE_ORACLE_EXCLUDED, &case.name) {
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

/// Every pending and excluded case still differs from C, so a list holds
/// only cases it has to.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn pending_and_excluded_cases_still_differ() {
    let cases = mapping_cases();
    for (name, _) in PENDING.iter().chain(WRITE_ORACLE_EXCLUDED) {
        let case = cases
            .iter()
            .find(|c| c.name == *name)
            .unwrap_or_else(|| panic!("{name} is not a case whose root is a Mapping"));
        assert!(
            compare(case).is_err(),
            "{name} gives what C gave; take it off its list"
        );
    }
}

/// Every case of `cases.txt` is named once, and each listed case is a case
/// whose root is a Mapping, listed once: so every case is compared, pending,
/// excluded, or waits for the writers of Frames.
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
    let mapping: BTreeSet<&str> = cases
        .iter()
        .filter(|c| c.root == "mapping")
        .map(|c| c.name.as_str())
        .collect();
    let mut listed = BTreeSet::new();
    for (name, reason) in PENDING.iter().chain(WRITE_ORACLE_EXCLUDED) {
        assert!(mapping.contains(name), "{name} is not a Mapping case");
        assert!(listed.insert(*name), "{name} is listed twice");
        assert!(!reason.is_empty(), "{name} has no reason");
    }
}

/// A YamlChan writes a Mapping that is not a Frame, and nothing for an
/// Object that is not a Mapping; a Frame, a FrameSet and the NATIVE
/// encoding are not written yet.
#[test]
fn what_is_written_and_what_is_not_yet() {
    let mut chan = YamlChan::with_string_sink();
    assert_eq!(
        chan.write(&AnyObject::KeyMap(Box::new(KeyMap::new())))
            .unwrap(),
        0
    );
    assert_eq!(chan.into_string(), "");

    let frame = AnyObject::BasicFrame(BasicFrameBuilder::new(2).build().unwrap());
    let mut chan = YamlChan::with_string_sink();
    let err = chan.write(&frame).unwrap_err();
    assert_eq!(err.code(), ErrorCode::Noyaml);
    assert_eq!(
        err.message(),
        "astWrite(YamlChan): Writing a Frame or FrameSet is not yet supported by this port."
    );
    assert_eq!(chan.into_string(), "");

    let zoom = AnyObject::ZoomMap(ZoomMap::new(1, 2.0).unwrap());
    let mut chan = YamlChan::with_string_sink();
    chan.set_yaml_encoding(YamlEncoding::Native);
    let err = chan.write(&zoom).unwrap_err();
    assert_eq!(err.code(), ErrorCode::Noyaml);
    assert_eq!(
        err.message(),
        "astWrite(YamlChan): Writing the NATIVE encoding is not yet supported by this port."
    );
    assert_eq!(chan.into_string(), "");

    let mut chan = YamlChan::with_string_sink();
    assert_eq!(chan.write(&zoom).unwrap(), 1);
    assert!(
        chan.into_string()
            .contains("transform: !transform/scale-1.2.0\n")
    );
}

/// An inverted MatrixMap whose inverse transformation is not defined, a
/// singular matrix, cannot be written, and nothing is written.
///
/// The C library writes an `affine` holding whatever memory it was given for
/// the inverse matrix (`docs/issues/c-library-quirks.md`).
#[test]
fn an_inverted_singular_matrixmap_is_not_written() {
    let mut matrix = MatrixMap::new(ndarray::array![[1.0, 2.0], [2.0, 4.0]]).unwrap();
    matrix.invert();
    let mut chan = YamlChan::with_string_sink();
    let err = chan.write(&AnyObject::MatrixMap(matrix)).unwrap_err();
    assert_eq!(err.code(), ErrorCode::Trnnd);
    assert_eq!(
        err.message(),
        "astWrite(YamlChan): The inverse transformation of the MatrixMap is not defined, so \
         the inverted MatrixMap cannot be written."
    );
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
const HEADER: &str = "#ASDF 1.0.0\n%YAML 1.1\n%TAG ! tag:stsci.edu:asdf/\n--- !core/asdf-1.1.0\n";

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

/// Inverted, the Mapping a `fitswcs_imaging` is read as is not written, as
/// the C library does not write it: its KeyMap describes its forward
/// transformation only, and the Mappings it holds cannot be written
/// inverted.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn an_inverted_fitswcs_imaging_is_not_written() {
    let mut map = corpus_mapping("fitswcs_imaging");
    map.invert();
    let obj = AnyObject::from_mapping(map.as_ref()).unwrap();
    let mut chan = YamlChan::with_string_sink();
    assert_eq!(chan.write(&obj).unwrap(), 0);
    assert_eq!(chan.into_string(), "");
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

/// How [`chain`] combines two Mappings.
#[derive(Clone, Copy, Debug)]
enum Combine {
    /// A CmpMap of the two combined as the Composition.
    CmpMap(Composition),
    /// A TranMap whose forward transformation is the first's and whose
    /// inverse is the second's.
    TranMap,
}

/// A chain of `depth` Mappings combined as `combine`, each holding the last
/// and a new Mapping `leaf` gives, around one more: nested `depth + 1` deep.
fn chain(depth: usize, combine: Combine, leaf: impl Fn(usize) -> DynMapping) -> DynMapping {
    let mut map = leaf(0);
    for i in 0..depth {
        let (a, b) = if i % 2 == 0 {
            (map, leaf(i))
        } else {
            (leaf(i), map)
        };
        map = match combine {
            Combine::CmpMap(composition) => Box::new(CmpMap::new(a, b, composition).unwrap()),
            Combine::TranMap => Box::new(TranMap::new(a, b).unwrap()),
        };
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
                let mut map = chain(depth, Combine::CmpMap(composition), shift_leaf);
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
    // A chain of an even number of TranMaps has the chain before it as the
    // inverse Mapping of the last; `chain(n)` nests n + 1 deep.
    for depth in [limit - 2, limit] {
        let map = chain(depth, Combine::TranMap, shift_leaf);
        assert_written_to(depth < limit, map);
    }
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
        let map = chain(depth, Combine::CmpMap(Composition::Series), wcsmap_leaf);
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
