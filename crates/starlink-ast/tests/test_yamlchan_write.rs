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
//! first.
//!
//! A case whose outcome differs from C's for a reason the port keeps is
//! listed in `WRITE_ORACLE_EXCLUDED`; a companion test checks that it still
//! differs, and how.
//!
//! C ancestor: none; the oracle is captured by
//! `tools/oracle_fixtures/yaml_write_probe.c`.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::constants::{
    MAX_YAML_MAPPING_NESTING, MAX_YAML_WRITE_NESTING, MAX_YAML_WRITE_STEP_DEPTH,
};
use starlink_ast::error::{AstError, AstResult, ErrorCode};
use starlink_ast::frames::{
    BasicFrame, BasicFrameBuilder, FrameRef, FrameSet, SkyFrame, SkySystem,
};
use starlink_ast::keymap::KeyMap;
use starlink_ast::mappings::{
    CmpMap, Composition, DynMapping, Mapping, MatrixMap, PermMap, PolyMap, PolyTerm, ShiftMap,
    SphMap, TranMap, WcsMap, WcsProjection, WinMap, ZoomMap,
};
use starlink_ast::{AnyObject, Channel, NativeChannel, YamlChan, YamlEncoding};

use super::common::{c_name, tokens_within_libm_rounding};

/// The cases whose outcome the port does not compare with C's, each with the
/// reason.
const WRITE_ORACLE_EXCLUDED: &[(&str, &str)] = &[(
    "notasdf-affine-after-inverted-write",
    "C's failed match of the CmpMap in an earlier write marks it as matching nothing, and the \
     mark lasts, so C writes it as a compose; a write in the port changes nothing in the Object, \
     so it writes the affine",
)];

/// The number of cases that are compared with C's outcome: those of
/// `cases.txt`, less the excluded ones.
const COMPARED: usize = 617;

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
    // A write changes nothing in the Object, so a second write gives the
    // same outcome and text, whatever the first gave.
    let (again, text2) = write(case, &obj);
    if outcome(&again) != outcome(&result) || text2 != text {
        return Err(format!("{name}: a second write differs"));
    }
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
    // C writes the CmpMap as a compose, the port as the affine it matches.
    let case = cases
        .iter()
        .find(|c| c.name == "notasdf-affine-after-inverted-write")
        .unwrap();
    let want = fs::read_to_string(oracle_dir().join(format!("{}.asdf", case.name))).unwrap();
    assert!(want.contains("transform: !transform/compose-"), "{want}");
    let (result, text) = write(case, &object(case));
    assert_eq!(result.unwrap(), 1);
    assert!(text.contains("transform: !transform/affine-"), "{text}");
    assert!(!text.contains("compose"), "{text}");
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

/// A YamlChan writes a Mapping, a Frame and a FrameSet, and nothing for an
/// Object that is not a Mapping; the NATIVE encoding alone is not written.
#[test]
fn the_native_encoding_alone_is_refused() {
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
        let err = chan.write(obj).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Noyaml);
        assert_eq!(
            err.message(),
            "astWrite(YamlChan): Writing the NATIVE encoding is not yet supported by this port."
        );
        assert_eq!(chan.into_string(), "");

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
    let shapes: [(usize, Composition, &dyn Fn(usize) -> DynMapping, bool); 3] = [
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
