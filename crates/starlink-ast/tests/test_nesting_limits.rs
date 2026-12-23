// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Input nested beyond a reader's limit is refused with an error rather than
//! overflowing the stack.
//!
//! The C library's recursive readers have no such limits; a dump, an
//! expression, a unit string, an STC-S description or an XML document
//! nested deep enough crashes it. Each test runs
//! on a thread with a 2 MiB stack, the default for a spawned thread, so that
//! a reader that recursed without a limit would crash the test program, and
//! each checks that input nested exactly to the limit still reads there.

use starlink_ast::AnyObject;
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::constants::{
    MAX_EXPRESSION_NESTING, MAX_NATIVE_NESTING, MAX_STCS_NESTING, MAX_UNIT_NESTING,
    MAX_XML_NESTING, MAX_YAML_MAPPING_NESTING, MAX_YAML_MAPPINGS, MAX_YAML_NESTING,
    MAX_YAML_SIMPLIFIED_VALUES,
};
use starlink_ast::error::{AstResult, ErrorCode};
use starlink_ast::frames::{BasicFrameBuilder, CmpFrame, FluxFrame, Frame, FrameRef};
use starlink_ast::from_native_string;
use starlink_ast::keymap::KeyMap;
use starlink_ast::mappings::{CmpMap, Composition, Mapping, MathMap, TranMap, UnitMap};
use starlink_ast::regions::{CircleBuilder, CmpOperator, CmpRegionBuilder};
use starlink_ast::{Channel, Encoding, FitsChan, StcsChan, XmlChan, YamlChan, YamlEncoding};

/// Far deeper than any reader's limit.
const DEEP: usize = 100_000;

/// Run `f` on a thread with a 2 MiB stack and return what it returns.
fn on_small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap()
}

/// A Native dump of CmpMaps nested `depth` deep, each with a UnitMap as its
/// second Mapping.
fn nested_cmpmaps(depth: usize) -> String {
    let mut dump = String::new();
    for _ in 1..depth {
        dump.push_str(" Begin CmpMap\n Nin = 1\n IsA Mapping\n MapA =\n");
    }
    dump.push_str(" Begin UnitMap\n Nin = 1\n IsA Mapping\n End UnitMap\n");
    for _ in 1..depth {
        dump.push_str(
            " MapB =\n Begin UnitMap\n Nin = 1\n IsA Mapping\n End UnitMap\n End CmpMap\n",
        );
    }
    dump
}

/// `inner` in `depth` pairs of parentheses.
fn parenthesised(inner: &str, depth: usize) -> String {
    format!("{}{inner}{}", "(".repeat(depth), ")".repeat(depth))
}

/// `operand` joined by `operator` to make `count` operands.
fn chain(operand: &str, operator: &str, count: usize) -> String {
    vec![operand; count].join(operator)
}

fn mathmap(fwd: &str, inv: &str) -> AstResult<MathMap> {
    MathMap::new(1, 1, &[&format!("y = {fwd}")], &[&format!("x = {inv}")])
}

/// A MathMap whose expressions are nested `depth` deep in parentheses.
fn parenthesised_mathmap(depth: usize) -> AstResult<MathMap> {
    mathmap(&parenthesised("x", depth), &parenthesised("y", depth))
}

/// A MathMap whose expressions raise to a power `depth` times; `**` takes
/// its right operand first, so each nests the rest.
fn power_mathmap(depth: usize) -> AstResult<MathMap> {
    mathmap(&chain("x", "**", depth + 1), &chain("y", "**", depth + 1))
}

fn flux_unit(unit: &str) -> AstResult<()> {
    let mut frame = FluxFrame::with_spec_val(BAD_VALUE, None);
    frame.set_unit(1, unit)
}

/// A unit nested `depth` deep in parentheses.
fn parenthesised_unit(depth: usize) -> AstResult<()> {
    flux_unit(&parenthesised("Jy", depth))
}

/// A unit that multiplies `depth` times; each product nests those before it.
fn product_unit(depth: usize) -> AstResult<()> {
    flux_unit(&chain("Jy", "*", depth + 1))
}

#[test]
fn a_dump_nested_beyond_the_limit_is_refused() {
    let err = on_small_stack(|| from_native_string(&nested_cmpmaps(DEEP)).unwrap_err());
    assert_refused(&err, ErrorCode::Lderr, MAX_NATIVE_NESTING);
}

#[test]
fn a_dump_nested_to_the_limit_loads() {
    on_small_stack(|| from_native_string(&nested_cmpmaps(MAX_NATIVE_NESTING)).unwrap());
}

fn assert_refused(err: &starlink_ast::error::AstError, code: ErrorCode, limit: usize) {
    assert_eq!(err.code(), code, "{err}");
    assert!(err.to_string().contains(&limit.to_string()), "{err}");
}

#[test]
fn an_expression_nested_beyond_the_limit_is_refused() {
    let err = on_small_stack(|| parenthesised_mathmap(DEEP).unwrap_err());
    assert_refused(&err, ErrorCode::Miopa, MAX_EXPRESSION_NESTING);
    let err = on_small_stack(|| power_mathmap(DEEP).unwrap_err());
    assert_refused(&err, ErrorCode::Miopa, MAX_EXPRESSION_NESTING);
}

#[test]
fn an_expression_nested_to_the_limit_compiles() {
    on_small_stack(|| parenthesised_mathmap(MAX_EXPRESSION_NESTING).unwrap());
    on_small_stack(|| power_mathmap(MAX_EXPRESSION_NESTING).unwrap());
}

#[test]
fn a_unit_nested_beyond_the_limit_is_refused() {
    let err = on_small_stack(|| parenthesised_unit(DEEP).unwrap_err());
    assert_refused(&err, ErrorCode::Badun, MAX_UNIT_NESTING);
    let err = on_small_stack(|| product_unit(DEEP).unwrap_err());
    assert_refused(&err, ErrorCode::Badun, MAX_UNIT_NESTING);
}

#[test]
fn a_unit_nested_to_the_limit_is_used() {
    on_small_stack(|| parenthesised_unit(MAX_UNIT_NESTING).unwrap());
    on_small_stack(|| product_unit(MAX_UNIT_NESTING).unwrap());
}

/// Build an Object of class `kind` holding `depth` levels of its class, on a
/// large stack, and dump it.
fn built_dump(kind: &'static str, depth: usize) -> String {
    std::thread::Builder::new()
        .stack_size(1 << 28)
        .spawn(move || {
            let frame = |n| BasicFrameBuilder::new(n).build().unwrap();
            let circle = || {
                CircleBuilder::new(frame(2), vec![0.0, 0.0])
                    .unwrap()
                    .radius(1.0)
                    .build()
                    .unwrap()
            };
            match kind {
                "cmpframe" => {
                    let mut f = CmpFrame::new(Box::new(frame(1)), Box::new(frame(1))).unwrap();
                    for _ in 2..depth {
                        f = CmpFrame::new(Box::new(f), Box::new(frame(1))).unwrap();
                    }
                    f.to_native_string().unwrap()
                }
                "cmpregion" => {
                    let mut r = CmpRegionBuilder::new(circle(), circle(), CmpOperator::And)
                        .unwrap()
                        .build()
                        .unwrap();
                    for _ in 2..depth {
                        r = CmpRegionBuilder::new(r, circle(), CmpOperator::And)
                            .unwrap()
                            .build()
                            .unwrap();
                    }
                    r.to_native_string().unwrap()
                }
                "keymap" => {
                    let mut k = KeyMap::new();
                    for _ in 1..depth {
                        let mut outer = KeyMap::new();
                        outer
                            .put_0a("k", AnyObject::KeyMap(Box::new(k)), None)
                            .unwrap();
                        k = outer;
                    }
                    k.to_native_string().unwrap()
                }
                "unc" => {
                    let mut r = circle();
                    for _ in 1..depth {
                        r = CircleBuilder::new(frame(2), vec![0.0, 0.0])
                            .unwrap()
                            .radius(1.0)
                            .uncertainty(Box::new(r))
                            .build()
                            .unwrap();
                    }
                    r.to_native_string().unwrap()
                }
                "tranmap" => {
                    let unit = || Box::new(UnitMap::new(1).unwrap());
                    let mut m = TranMap::new(unit(), unit()).unwrap();
                    for _ in 2..depth {
                        m = TranMap::new(Box::new(m), unit()).unwrap();
                    }
                    m.to_native_string().unwrap()
                }
                _ => panic!(),
            }
        })
        .unwrap()
        .join()
        .unwrap()
}

/// How deep the Objects in a Native dump nest.
fn dump_depth(dump: &str) -> usize {
    let (mut depth, mut deepest) = (0usize, 0usize);
    for line in dump.lines() {
        let word = line.split_whitespace().next();
        if word == Some("Begin") {
            depth += 1;
            deepest = deepest.max(depth);
        } else if word == Some("End") {
            depth -= 1;
        }
    }
    deepest
}

/// Each class that holds other Objects, in a dump nested to the limit,
/// loads: the Mapping, Frame, Region and KeyMap loaders each recurse in
/// their own way, and a Region also recurses through its uncertainty.
#[test]
fn each_container_class_nested_to_the_limit_loads() {
    for kind in ["cmpframe", "cmpregion", "keymap", "tranmap", "unc"] {
        // The Objects inside the innermost level, such as a Frame's Axes,
        // nest further.
        let mut levels = MAX_NATIVE_NESTING - (dump_depth(&built_dump(kind, 2)) - 2);
        let mut dump = built_dump(kind, levels);
        while dump_depth(&dump) > MAX_NATIVE_NESTING {
            levels -= 1;
            dump = built_dump(kind, levels);
        }
        assert_eq!(dump_depth(&dump), MAX_NATIVE_NESTING, "{kind}");
        on_small_stack(move || drop(from_native_string(&dump).unwrap()));
    }
}

/// A FITS header in the Native encoding describing CmpMaps nested `depth`
/// deep, written on a large stack.
fn nested_cmpmap_header(depth: usize) -> String {
    std::thread::Builder::new()
        .stack_size(1 << 28)
        .spawn(move || {
            let unit = || Box::new(UnitMap::new(1).unwrap());
            let mut m = CmpMap::new(unit(), unit(), Composition::Series).unwrap();
            for _ in 2..depth {
                m = CmpMap::new(Box::new(m), unit(), Composition::Series).unwrap();
            }
            let mut fc = FitsChan::new().unwrap();
            fc.set_encoding(Encoding::Native);
            assert_eq!(fc.write(&AnyObject::CmpMap(m)).unwrap(), 1);
            fc.to_header().unwrap()
        })
        .unwrap()
        .join()
        .unwrap()
}

/// Read the first Object from a FITS header on a 2 MiB stack.
fn read_header(header: String) -> AstResult<Option<AnyObject>> {
    on_small_stack(move || {
        let mut fc = FitsChan::from_header(&header)?;
        fc.read()
    })
}

#[test]
fn a_native_fits_header_nested_beyond_the_limit_is_refused() {
    let err = read_header(nested_cmpmap_header(3000)).unwrap_err();
    assert_refused(&err, ErrorCode::Lderr, MAX_NATIVE_NESTING);
}

#[test]
fn a_native_fits_header_nested_to_the_limit_loads() {
    let header = nested_cmpmap_header(MAX_NATIVE_NESTING);
    assert!(matches!(
        read_header(header),
        Ok(Some(AnyObject::CmpMap(_)))
    ));
}

/// An STC-S description whose Circle is the argument of `depth` nested
/// regions of kind `compound`; a Union, an Intersection or a Difference has
/// a second Circle as its second argument at each level.
fn nested_stcs(compound: &str, depth: usize) -> String {
    let circle = "Circle 10 20 1";
    let close = if compound == "Not" {
        " )".to_string()
    } else {
        format!(" {circle} )")
    };
    format!(
        "{compound} ICRS ( {}{circle}{}",
        format!("{compound} ( ").repeat(depth - 1),
        close.repeat(depth)
    )
}

/// Read an STC-S description on a 2 MiB stack.
fn read_stcs(text: String) -> AstResult<Option<AnyObject>> {
    on_small_stack(move || StcsChan::from_string(&text).read())
}

#[test]
fn an_stcs_description_nested_beyond_the_limit_is_refused() {
    for compound in ["Not", "Union", "Intersection", "Difference"] {
        let err = read_stcs(nested_stcs(compound, DEEP)).unwrap_err();
        assert_refused(&err, ErrorCode::Badin, MAX_STCS_NESTING);
        let err = read_stcs(nested_stcs(compound, MAX_STCS_NESTING + 1)).unwrap_err();
        assert_refused(&err, ErrorCode::Badin, MAX_STCS_NESTING);
    }
}

/// A Difference is not read nested to the limit: each level holds three
/// copies of the Regions inside it, in C as in the port, so the time and
/// memory grow threefold for each level (c-library-quirks.md, "Nested
/// Differences in an STC-S description grow threefold per level").
#[test]
fn an_stcs_description_nested_to_the_limit_reads() {
    for compound in ["Not", "Union", "Intersection"] {
        let obj = read_stcs(nested_stcs(compound, MAX_STCS_NESTING));
        assert!(
            matches!(obj, Ok(Some(ref o)) if o.as_region().is_some()),
            "{compound}: {obj:?}"
        );
    }
}

/// An XML description of CmpMaps nested `depth` deep, written on a large
/// stack.
fn nested_cmpmap_xml(depth: usize) -> String {
    std::thread::Builder::new()
        .stack_size(1 << 28)
        .spawn(move || {
            let unit = || Box::new(UnitMap::new(1).unwrap());
            let mut m = CmpMap::new(unit(), unit(), Composition::Series).unwrap();
            for _ in 2..depth {
                m = CmpMap::new(Box::new(m), unit(), Composition::Series).unwrap();
            }
            let mut chan = XmlChan::with_string_sink();
            assert_eq!(chan.write(&AnyObject::CmpMap(m)).unwrap(), 1);
            chan.into_string()
        })
        .unwrap()
        .join()
        .unwrap()
}

/// Read the first Object from an XML document on a 2 MiB stack, with Skip
/// as `skip` says.
fn read_xml(text: String, skip: bool) -> AstResult<Option<AnyObject>> {
    on_small_stack(move || {
        let mut chan = XmlChan::from_string(&text);
        chan.config_mut().set_skip(skip);
        chan.read()
    })
}

#[test]
fn an_xml_document_nested_beyond_the_limit_is_refused() {
    // Elements no Object is made from, inside an Object's element.
    let text = format!(
        "<Frame xmlns=\"http://www.starlink.ac.uk/ast/xml/\">\
         <_attribute name=\"Naxes\" value=\"1\"/>{}{}</Frame>",
        "<Foo label=\"x\">".repeat(DEEP),
        "</Foo>".repeat(DEEP)
    );
    let err = read_xml(text, false).unwrap_err();
    assert_refused(&err, ErrorCode::Lderr, MAX_XML_NESTING);
    // Wrappers searched for an Object with Skip set.
    let text = format!("{}{}", "<w>".repeat(DEEP), "</w>".repeat(DEEP));
    let err = read_xml(text, true).unwrap_err();
    assert_refused(&err, ErrorCode::Lderr, MAX_XML_NESTING);
    // Objects one level beyond those a Native dump may hold.
    let err = read_xml(nested_cmpmap_xml(MAX_NATIVE_NESTING + 1), false).unwrap_err();
    assert_refused(&err, ErrorCode::Lderr, MAX_XML_NESTING);
}

/// Objects nested as deep as a Native dump may hold them read through XML,
/// which recurses once a level in turning the elements into a description
/// as well as in the loaders.
#[test]
fn an_xml_document_nested_to_the_limit_reads() {
    let text = nested_cmpmap_xml(MAX_NATIVE_NESTING);
    assert!(matches!(
        read_xml(text, false),
        Ok(Some(AnyObject::CmpMap(_)))
    ));
}

/// An ASDF document whose mappings, the top-level one included, nest
/// `depth` deep; its tagged mapping makes it ASDF.
fn nested_yaml(depth: usize) -> String {
    format!(
        "%YAML 1.1\n---\nb: !<tag:stsci.edu:asdf/core/software-1.0.0> {{name: x}}\na: {}1{}\n...\n",
        "{a: ".repeat(depth - 1),
        "}".repeat(depth - 1)
    )
}

/// What a YamlChan reading `text` gives, read on a small stack.
fn read_yaml(text: String) -> AstResult<Option<AnyObject>> {
    on_small_stack(move || YamlChan::from_string(&text).read())
}

#[test]
fn a_yaml_document_nested_beyond_the_limit_is_refused() {
    let err = read_yaml(nested_yaml(MAX_YAML_NESTING + 1)).unwrap_err();
    assert_refused(&err, ErrorCode::Yaml, MAX_YAML_NESTING);
    let err = read_yaml(nested_yaml(DEEP)).unwrap_err();
    assert_refused(&err, ErrorCode::Yaml, MAX_YAML_NESTING);
}

/// A document nested to the limit is read; it holds no `wcs`, so the read
/// finds no Object.
#[test]
fn a_yaml_document_nested_to_the_limit_reads() {
    let err = read_yaml(nested_yaml(MAX_YAML_NESTING)).unwrap_err();
    assert_eq!(err.code(), ErrorCode::Notmp, "{err}");
}

/// CmpMaps nested `depth` deep, as in [`nested_cmpmap_xml`], and the text a
/// YamlChan writes for them in the NATIVE encoding, both made on a large
/// stack.
fn nested_cmpmap_native_yaml(depth: usize) -> (AnyObject, String) {
    std::thread::Builder::new()
        .stack_size(1 << 28)
        .spawn(move || {
            let unit = || Box::new(UnitMap::new(1).unwrap());
            let mut m = CmpMap::new(unit(), unit(), Composition::Series).unwrap();
            for _ in 2..depth {
                m = CmpMap::new(Box::new(m), unit(), Composition::Series).unwrap();
            }
            let obj = AnyObject::CmpMap(m);
            let mut chan = YamlChan::with_string_sink();
            chan.set_yaml_encoding(YamlEncoding::Native);
            assert_eq!(chan.write(&obj).unwrap(), 1);
            (obj, chan.into_string())
        })
        .unwrap()
        .join()
        .unwrap()
}

/// Objects nested as deep as a Native dump may hold them,
/// [`MAX_NATIVE_NESTING`], written in the NATIVE encoding, read back on a
/// small stack to the Objects written.
/// The document nests one mapping deeper than its Objects, for the top-level
/// mapping that holds the outermost Object, so it is exactly as deep as
/// [`MAX_YAML_NESTING`] allows.
/// Both limits are the port's own; the C library has none, and reads any
/// depth until its stack runs out.
#[test]
fn a_native_yaml_document_nested_to_the_limit_reads_back() {
    let (obj, text) = nested_cmpmap_native_yaml(MAX_NATIVE_NESTING);
    let dump = obj.to_native_string().unwrap();
    let back = on_small_stack(move || {
        let back = YamlChan::from_string(&text).read().unwrap().unwrap();
        back.to_native_string().unwrap()
    });
    assert!(back == dump, "the Objects read back differ");
}

/// Objects one level deeper than a Native dump may hold them are written in
/// the NATIVE encoding, as the NATIVE writer has no limit of its own, and
/// the read refuses them.
/// The YAML limit trips first: the tree of the document is built before the
/// Native reader sees an Object, and it is one level deeper than its
/// Objects, so a document whose Objects exceed [`MAX_NATIVE_NESTING`]
/// exceeds [`MAX_YAML_NESTING`].
/// The Native reader's own limit cannot be reached through a YamlChan.
#[test]
fn a_native_yaml_document_nested_beyond_the_limit_is_refused() {
    let (_, text) = nested_cmpmap_native_yaml(MAX_NATIVE_NESTING + 1);
    let err = read_yaml(text).unwrap_err();
    assert_refused(&err, ErrorCode::Yaml, MAX_YAML_NESTING);
    let text = format!(
        "%YAML 1.1\n%TAG ! tag:starlink.ac.uk:ast/\n---\nCmpMap: {}!UnitMap {{Nin: 1, IsA: Mapping}}{}\n...\n",
        "!CmpMap {Nin: 1, IsA: Mapping, MapA: ".repeat(DEEP),
        "}".repeat(DEEP)
    );
    let err = read_yaml(text).unwrap_err();
    assert_refused(&err, ErrorCode::Yaml, MAX_YAML_NESTING);
}

/// An ASDF `wcs` of two one-axis frames whose transform is `count` composes
/// nested one inside the other around an identity.
fn nested_compose(count: usize) -> String {
    let mut transform = "!transform/identity-1.2.0 {n_dims: 1}".to_string();
    for _ in 0..count {
        transform = format!("!transform/compose-1.2.0 {{forward: [{transform}]}}");
    }
    format!(
        "#ASDF 1.0.0
%YAML 1.1
%TAG ! tag:stsci.edu:asdf/
--- !core/asdf-1.1.0
wcs: !<tag:stsci.edu:gwcs/wcs-1.0.0>
  name: ''
  steps:
  - !<tag:stsci.edu:gwcs/step-1.0.0>
    frame: !<tag:stsci.edu:gwcs/frame-1.0.0> {{axes_names: [x], name: pixel}}
    transform: {transform}
  - !<tag:stsci.edu:gwcs/step-1.0.0>
    frame: !<tag:stsci.edu:gwcs/frame-1.0.0> {{axes_names: [y], name: world}}
...
"
    )
}

/// The most composes a document can nest: the top-level mapping, the `wcs`,
/// its `steps` and the step are four levels, each compose two more (itself
/// and its `forward`), and the identity inside the last one more.
const DEEPEST_COMPOSE: usize = (MAX_YAML_NESTING - 5) / 2;

#[test]
fn a_compose_nested_beyond_the_limit_is_refused() {
    let text = nested_compose(DEEPEST_COMPOSE + 1);
    let err = on_small_stack(move || YamlChan::from_string(&text).read()).unwrap_err();
    assert_refused(&err, ErrorCode::Yaml, MAX_YAML_NESTING);
}

/// Read `text` with a YamlChan on a thread with a stack of `stack` bytes.
fn read_yaml_on_stack(text: String, stack: usize) -> AstResult<Option<AnyObject>> {
    std::thread::Builder::new()
        .stack_size(stack)
        .spawn(move || YamlChan::from_string(&text).read())
        .unwrap()
        .join()
        .unwrap()
}

/// The deepest nesting of composes the YAML limit allows is read within a
/// 1 MiB thread stack, and within 768 KiB, which a read costing twice the
/// stack per compose would overflow. Each compose holds one transform, so
/// the read recurses through the transform readers once per compose and
/// builds one UnitMap.
#[test]
fn the_deepest_compose_reads_on_a_small_stack() {
    for stack in [1 << 20, 768 << 10] {
        let obj = read_yaml_on_stack(nested_compose(DEEPEST_COMPOSE), stack).unwrap();
        let Some(AnyObject::FrameSet(fs)) = obj else {
            panic!("not a FrameSet: {obj:?}");
        };
        assert_eq!(fs.tran1(&[3.0], true).unwrap(), [3.0]);
    }
}

/// A frame of one axis.
const PIXEL: &str = "!<tag:stsci.edu:gwcs/frame-1.0.0> {axes_names: [x], name: pixel}";

/// A frame of two axes.
const DETECTOR: &str = "!<tag:stsci.edu:gwcs/frame2d-1.2.0> {axes_names: [x, y], name: detector}";

/// A celestial frame in degrees, which the read scales to radians with a
/// Mapping of its own.
const SKY: &str = "!<tag:stsci.edu:gwcs/celestial_frame-1.2.0> {axis_physical_types: \
    [pos.eq.ra, pos.eq.dec], reference_frame: \
    !<tag:astropy.org:astropy/coordinates/frames/icrs-1.1.0> {frame_attributes: {}}, \
    unit: [deg, deg]}";

/// An ASDF `wcs` whose steps have the frames and transforms `steps`.
fn wcs(steps: &[(&str, &str)]) -> String {
    let mut text = "#ASDF 1.0.0\n%YAML 1.1\n%TAG ! tag:stsci.edu:asdf/\n--- !core/asdf-1.1.0\n\
        wcs: !<tag:stsci.edu:gwcs/wcs-1.0.0>\n  name: ''\n  steps:\n"
        .to_string();
    for (frame, transform) in steps {
        text.push_str(&format!(
            "  - !<tag:stsci.edu:gwcs/step-1.0.0>\n    frame: {frame}\n    transform: {transform}\n"
        ));
    }
    text.push_str("...\n");
    text
}

/// A `compose` or `concatenate` (`class`) of the transforms `items`, with the
/// extra properties `extra`.
fn list(class: &str, items: &[String], extra: &str) -> String {
    format!(
        "!transform/{class}-1.2.0 {{forward: [{}]{extra}}}",
        items.join(", ")
    )
}

/// A one-axis shift.
const SHIFT: &str = "!transform/shift-1.2.0 {offset: 1.0}";

/// A swap of two axes.
const SWAP: &str = "!transform/remap_axes-1.3.0 {mapping: [1, 0]}";

/// The transforms of a `bushy` form hold at most this many each.
const BUSH: usize = 13;

/// A `compose` or `concatenate` (`class`) that combines `count` copies of
/// `item`, with the extra properties `extra`.
///
/// The plain form lists them all, which builds a CmpMap nested `count` deep.
/// The bushy form lists composes of at most [`BUSH`] of them, which nests
/// them far less deep.
fn build(class: &str, item: &str, count: usize, bushy: bool, extra: &str) -> String {
    if bushy {
        let groups: Vec<String> = (0..count)
            .step_by(BUSH)
            .map(|start| {
                list(
                    "compose",
                    &vec![item.to_string(); BUSH.min(count - start)],
                    "",
                )
            })
            .collect();
        list(class, &groups, extra)
    } else {
        list(class, &vec![item.to_string(); count], extra)
    }
}

/// Each way a read puts one Mapping in another, the documents building a
/// Mapping that combines `count + 1` Mappings, nested as deep (plain) or far
/// less deep (bushy).
fn wrappings(count: usize, bushy: bool) -> Vec<(&'static str, String)> {
    let swaps = build("compose", SWAP, count, bushy, "");
    vec![
        // A compose or concatenate one transform wider.
        (
            "compose",
            wcs(&[
                (PIXEL, &build("compose", SHIFT, count + 1, bushy, "")),
                (PIXEL, "null"),
            ]),
        ),
        (
            "concatenate",
            wcs(&[
                (PIXEL, &build("concatenate", SHIFT, count + 1, bushy, "")),
                (PIXEL, "null"),
            ]),
        ),
        // A fix_inputs: a PermMap before its transform.
        (
            "fix_inputs",
            wcs(&[
                (
                    PIXEL,
                    &format!(
                        "!transform/fix_inputs-1.2.0 {{forward: [{swaps}, {{keys: [0], values: \
                         [1.0]}}]}}"
                    ),
                ),
                (DETECTOR, "null"),
            ]),
        ),
        // An inverse that makes a TranMap.
        (
            "inverse",
            wcs(&[
                (
                    PIXEL,
                    &build(
                        "compose",
                        SHIFT,
                        count,
                        bushy,
                        ", inverse: !transform/shift-1.2.0 {offset: -1.0}",
                    ),
                ),
                (PIXEL, "null"),
            ]),
        ),
        // A step with a celestial frame before the last: the inverse of the
        // frame's scaling before its transform.
        (
            "step",
            wcs(&[
                (DETECTOR, "!transform/identity-1.2.0 {n_dims: 2}"),
                (SKY, &swaps),
                (DETECTOR, "null"),
            ]),
        ),
        // A step before a celestial frame: its transform before the frame's
        // scaling.
        ("frame", wcs(&[(DETECTOR, &swaps), (SKY, "null")])),
    ]
}

/// A read that would build a Mapping nesting Mappings deeper than the limit,
/// or combining more than the limit, by any of the ways a read puts one
/// Mapping in another, is refused, and one at the limits is read.
#[test]
fn mappings_beyond_the_limits_are_refused() {
    assert_eq!(MAX_YAML_MAPPINGS, MAX_YAML_MAPPING_NESTING);
    for (bushy, limit, words) in [
        (false, MAX_YAML_MAPPING_NESTING, "Mappings nested"),
        (true, MAX_YAML_MAPPINGS, "combining more than"),
    ] {
        for (how, text) in wrappings(limit, bushy) {
            let err = read_yaml_on_stack(text, 2 << 20).unwrap_err();
            assert_refused(&err, ErrorCode::Yaml, limit);
            assert!(err.to_string().contains(words), "{how}: {err}");
        }
        for (how, text) in wrappings(limit - 1, bushy) {
            match read_yaml_on_stack(text, 2 << 20) {
                Ok(Some(AnyObject::FrameSet(_))) => {}
                // No frame has as many axes as that concatenate has outputs,
                // which the read finds after the transform.
                Err(err) if how == "concatenate" => {
                    assert_eq!(err.code(), ErrorCode::Basdf, "{err}");
                }
                other => panic!("{how}: {other:?}"),
            }
        }
    }
}

/// A `divide` of `a` by `b`.
fn divide(a: &str, b: &str) -> String {
    format!("!transform/divide-1.2.0 {{forward: [{a}, {b}]}}")
}

/// A `divide` keeps copies of the transforms it divides in its associated
/// KeyMap, so each Mapping in them counts twice: a divide of a compose of `n`
/// shifts by a shift combines the fork, interleaving and division, the
/// `n + 1` shifts, and their copies. One within the limit is read, and one
/// beyond it refused.
#[test]
fn a_divide_counts_the_copies_it_keeps() {
    let doc = |n: usize| {
        wcs(&[
            (PIXEL, &divide(&build("compose", SHIFT, n, true, ""), SHIFT)),
            (PIXEL, "null"),
        ])
    };
    let largest = (MAX_YAML_MAPPINGS - 5) / 2;
    assert!(matches!(
        read_yaml_on_stack(doc(largest), 2 << 20),
        Ok(Some(AnyObject::FrameSet(_)))
    ));
    let err = read_yaml_on_stack(doc(largest + 1), 2 << 20).unwrap_err();
    assert_refused(&err, ErrorCode::Yaml, MAX_YAML_MAPPINGS);
    assert!(err.to_string().contains("combining more than"), "{err}");
}

/// Divides nested in one another, each dividing the last by a shift, more
/// than double the Mappings at each level, as each keeps a copy of the
/// divide it holds. The read refuses the first level beyond the limit,
/// rather than building Mappings that grow exponentially with the nesting;
/// what it reads within the limit nests within a Native dump.
#[test]
fn divides_nested_in_divides_are_refused_within_the_limit() {
    let doc = |levels: usize| {
        let mut transform = SHIFT.to_string();
        for _ in 0..levels {
            transform = divide(&transform, SHIFT);
        }
        wcs(&[(PIXEL, &transform), (PIXEL, "null")])
    };
    // A divide of Mappings combining `a` and 1 combines 3 + 2 * (a + 1).
    let mut count = 1;
    let mut levels = 0;
    while 2 * count + 5 <= MAX_YAML_MAPPINGS {
        count = 2 * count + 5;
        levels += 1;
    }
    let obj = read_yaml_on_stack(doc(levels), 2 << 20).unwrap().unwrap();
    assert!(dump_depth(&obj.to_native_string().unwrap()) <= MAX_NATIVE_NESTING);
    for beyond in [levels + 1, 50] {
        let err = read_yaml_on_stack(doc(beyond), 2 << 20).unwrap_err();
        assert_refused(&err, ErrorCode::Yaml, MAX_YAML_MAPPINGS);
        assert!(err.to_string().contains("combining more than"), "{err}");
    }
}

/// A polynomial of two inputs and outputs, written as a `compose` of a
/// `remap_axes` and a `concatenate` of two polynomials, with the
/// coefficients `a` and `b`.
fn polynomial2(a: &str, b: &str) -> String {
    let poly = |d: &str| {
        format!(
            "!transform/polynomial-1.2.0 {{coefficients: !core/ndarray-1.0.0 {{data: {d}, \
             datatype: float64, shape: [2, 2]}}}}"
        )
    };
    list(
        "compose",
        &[
            "!transform/remap_axes-1.3.0 {mapping: [0, 1, 0, 1]}".to_string(),
            list("concatenate", &[poly(a), poly(b)], ""),
        ],
        "",
    )
}

/// A one-input polynomial that is not linear.
const CURVE: &str = "!transform/polynomial-1.2.0 {coefficients: !core/ndarray-1.0.0 {data: \
    [0.0, 1.0, 1.0], datatype: float64, shape: [3]}}";

/// The documents the limits were set against: the largest Mappings within
/// them, built through each way a read puts one Mapping in another, and in
/// the shapes that a simplification flattens or adds to.
fn largest_within_the_limits() -> Vec<(&'static str, String)> {
    let mut docs = wrappings(MAX_YAML_MAPPINGS - 1, false);
    docs.retain(|(how, _)| *how != "concatenate");
    // Each linear polynomial of two inputs becomes a MatrixMap and a
    // ShiftMap when the Mapping is simplified, so the 129 Mappings this
    // combines become 193.
    let linear = polynomial2("[[1.0, 2.0], [1.0, 0.0]]", "[[0.5, 1.0], [3.0, 0.0]]");
    let curved = polynomial2("[[0.0, 1.0], [1.0, 1.0]]", "[[0.0, 1.0], [2.0, 1.0]]");
    let alternate: Vec<String> = (0..MAX_YAML_MAPPINGS)
        .map(|i| {
            if i % 2 == 0 {
                curved.clone()
            } else {
                linear.clone()
            }
        })
        .collect();
    docs.push((
        "growing",
        wcs(&[
            (DETECTOR, &list("compose", &alternate, "")),
            (DETECTOR, "null"),
        ]),
    ));
    // Two TranMaps in parallel, each holding a chain of 63.
    let half = list(
        "compose",
        &vec![CURVE.to_string(); 63],
        ", inverse: !transform/shift-1.2.0 {offset: -1.0}",
    );
    docs.push((
        "parallel",
        wcs(&[
            (DETECTOR, &list("concatenate", &[half.clone(), half], "")),
            (DETECTOR, "null"),
        ]),
    ));
    docs.extend(reviewed(11, 8, 11));
    docs.extend(nested_through_yaml());
    // A divide of the most shifts, with the copies it keeps, and divides
    // nested as deep as the limit allows.
    let n = (MAX_YAML_MAPPINGS - 5) / 2;
    docs.push((
        "divide",
        wcs(&[
            (
                PIXEL,
                &divide(&build("compose", SHIFT, n, false, ""), SHIFT),
            ),
            (PIXEL, "null"),
        ]),
    ));
    let mut nested = SHIFT.to_string();
    for _ in 0..4 {
        nested = divide(&nested, SHIFT);
    }
    docs.push(("nested divides", wcs(&[(PIXEL, &nested), (PIXEL, "null")])));
    docs
}

/// A one-input polynomial that is linear.
const LINE: &str = "!transform/polynomial-1.2.0 {coefficients: !core/ndarray-1.0.0 {data: \
    [1.0, 2.0], datatype: float64, shape: [2]}}";

/// `doc(levels)` for the most `levels` that a read does not refuse for
/// nesting YAML more than [`MAX_YAML_NESTING`] deep, or for simplifications
/// counting more than [`MAX_YAML_SIMPLIFIED_VALUES`], starting from
/// [`MAX_YAML_NESTING`] levels.
fn deepest(doc: impl Fn(usize) -> String) -> String {
    let refusals = [
        format!("YAML nested more than {MAX_YAML_NESTING} deep"),
        format!("count more than {MAX_YAML_SIMPLIFIED_VALUES} values"),
        // The parser refuses flow collections nested more than 255 deep
        // before the read sees them.
        "recursion limit exceeded".to_string(),
    ];
    let mut levels = MAX_YAML_NESTING;
    loop {
        let text = doc(levels);
        match read_yaml_on_stack(text.clone(), 2 << 20) {
            Err(err) if refusals.iter().any(|r| err.to_string().contains(r)) => {
                levels -= 1;
            }
            _ => return text,
        }
    }
}

/// Documents whose transforms recurse through the readers as deep as the
/// YAML nesting and the count of what the read simplifies allow around a
/// chain of as many Mappings as the limits allow: explicit inverses, each
/// equal to its transform inverted, nested in one another around a chain of
/// shifts and scales; and `concatenate`s of one
/// transform nested in one another around chains of shifts and curved
/// polynomials, of linear polynomials, and of curved and linear polynomials
/// of two inputs, each `concatenate` simplifying the chain again.
fn nested_through_yaml() -> Vec<(&'static str, String)> {
    let count = MAX_YAML_MAPPINGS - 1;
    let forward: Vec<String> = (0..count)
        .map(|i| {
            if i % 2 == 0 {
                format!("!transform/shift-1.2.0 {{offset: {}.0}}", i + 1)
            } else {
                "!transform/scale-1.2.0 {factor: 2.0}".to_string()
            }
        })
        .collect();
    let backward: Vec<String> = forward
        .iter()
        .rev()
        .map(|t| {
            if t.contains("shift") {
                t.replace("offset: ", "offset: -")
            } else {
                "!transform/scale-1.2.0 {factor: 0.5}".to_string()
            }
        })
        .collect();
    let inverses = deepest(|levels| {
        let chain = |forwards: bool| if forwards { &forward } else { &backward };
        let mut transform = list("compose", chain(levels % 2 == 0), "");
        for level in 1..=levels {
            transform = list(
                "compose",
                chain((levels - level) % 2 == 0),
                &format!(", inverse: {transform}"),
            );
        }
        wcs(&[(PIXEL, &transform), (PIXEL, "null")])
    });

    let concatenated = |frame: &'static str, chain: Vec<String>| {
        deepest(move |levels| {
            let mut transform = list("compose", &chain, "");
            for _ in 0..levels {
                transform = list("concatenate", &[transform], "");
            }
            wcs(&[(frame, &transform), (frame, "null")])
        })
    };
    let shift_curve: Vec<String> = (0..count)
        .map(|i| if i % 2 == 0 { SHIFT } else { CURVE }.to_string())
        .collect();
    let linear = polynomial2("[[1.0, 2.0], [1.0, 0.0]]", "[[0.5, 1.0], [3.0, 0.0]]");
    let curved = polynomial2("[[0.0, 1.0], [1.0, 1.0]]", "[[0.0, 1.0], [2.0, 1.0]]");
    let polynomials: Vec<String> = (0..count)
        .map(|i| if i % 2 == 0 { &curved } else { &linear }.clone())
        .collect();
    vec![
        ("nested inverses", inverses),
        (
            "nested concatenates of shifts and curves",
            concatenated(PIXEL, shift_curve),
        ),
        (
            "nested concatenates of lines",
            concatenated(PIXEL, vec![LINE.to_string(); MAX_YAML_MAPPINGS]),
        ),
        (
            "nested concatenates of polynomials",
            concatenated(DETECTOR, polynomials),
        ),
    ]
}

/// Documents whose transforms are trees of composes, which a simplification
/// flattens to their leaves: a `concatenate` of a TranMap of a compose of
/// `concat` composes of `concat` polynomials, a compose of `sky` composes of
/// `sky` pairs of polynomials before a celestial frame, and a compose of
/// `tree` composes of `tree` polynomials, two of the innermost replaced by
/// shifts that merge.
fn reviewed(concat: usize, sky: usize, tree: usize) -> Vec<(&'static str, String)> {
    let leaves = |k: usize| {
        let mut items = vec![CURVE.to_string(); k];
        items[k - 1] = SHIFT.to_string();
        items[k - 2] = SHIFT.to_string();
        list("compose", &items, "")
    };
    let tran = list(
        "compose",
        &vec![leaves(concat); concat],
        ", inverse: !transform/shift-1.2.0 {offset: -1.0}",
    );
    let pair = list("concatenate", &[CURVE.to_string(), CURVE.to_string()], "");
    let mut inner = vec![pair; sky];
    inner[sky - 1] = "!transform/rotate2d-1.2.0 {angle: 10.0}".to_string();
    let skytree = list("compose", &vec![list("compose", &inner, ""); sky], "");
    vec![
        (
            "concatenate-tranmap",
            wcs(&[(PIXEL, &list("concatenate", &[tran], "")), (PIXEL, "null")]),
        ),
        ("sky-tree", wcs(&[(DETECTOR, &skytree), (SKY, "null")])),
        (
            "tree",
            wcs(&[
                (PIXEL, &list("compose", &vec![leaves(tree); tree], "")),
                (PIXEL, "null"),
            ]),
        ),
    ]
}

/// Documents a simplification inside the read once rebuilt thousands deep
/// are refused, as each combines more Mappings than the limit.
#[test]
fn trees_that_flatten_beyond_the_limit_are_refused() {
    for (how, text) in reviewed(64, 64, 65) {
        let err = read_yaml_on_stack(text, 2 << 20).unwrap_err();
        assert_refused(&err, ErrorCode::Yaml, MAX_YAML_MAPPINGS);
        assert!(
            err.to_string().contains("combining more than"),
            "{how}: {err}"
        );
    }
}

/// The largest Mappings within the limits are read, simplified by the
/// caller, copied, dropped and written to a Native dump within a 1 MiB thread
/// stack in an unoptimized build, and the dump is read back on the 2 MiB the
/// Native reader needs at its own limit.
#[test]
fn the_largest_mappings_within_the_limits_are_used_on_a_one_mebibyte_stack() {
    for (how, text) in largest_within_the_limits() {
        let dump = std::thread::Builder::new()
            .stack_size(1 << 20)
            .spawn(move || {
                let obj = YamlChan::from_string(&text).read().unwrap();
                let Some(AnyObject::FrameSet(fs)) = obj else {
                    panic!("not a FrameSet: {obj:?}");
                };
                let map = fs.mapping(FrameRef::Base, FrameRef::Current).unwrap();
                let copy = map.clone();
                let simplified = map.simplify().unwrap();
                drop((map, copy, simplified));
                AnyObject::FrameSet(fs).to_native_string().unwrap()
            })
            .unwrap()
            .join()
            .unwrap_or_else(|_| panic!("{how}"));
        assert!(dump_depth(&dump) <= MAX_NATIVE_NESTING, "{how}");
        on_small_stack(move || drop(from_native_string(&dump).unwrap()));
    }
}

/// The FrameSet read from Mappings nested to the limit nests its Objects as
/// deep as a Native dump may, and is written and read back.
#[test]
fn mappings_nested_to_the_limit_round_trip_through_a_native_dump() {
    let text = wcs(&[
        (
            PIXEL,
            &build("compose", SHIFT, MAX_YAML_MAPPING_NESTING, false, ""),
        ),
        (PIXEL, "null"),
    ]);
    on_small_stack(move || {
        let obj = YamlChan::from_string(&text).read().unwrap().unwrap();
        let dump = obj.to_native_string().unwrap();
        assert_eq!(dump_depth(&dump), MAX_NATIVE_NESTING);
        from_native_string(&dump).unwrap();
    });
}
