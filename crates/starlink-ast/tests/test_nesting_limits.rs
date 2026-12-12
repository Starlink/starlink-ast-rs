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
    MAX_XML_NESTING, MAX_YAML_NESTING,
};
use starlink_ast::error::{AstResult, ErrorCode};
use starlink_ast::frames::{BasicFrameBuilder, CmpFrame, FluxFrame, Frame};
use starlink_ast::from_native_string;
use starlink_ast::keymap::KeyMap;
use starlink_ast::mappings::{CmpMap, Composition, Mapping, MathMap, TranMap, UnitMap};
use starlink_ast::regions::{CircleBuilder, CmpOperator, CmpRegionBuilder};
use starlink_ast::{Channel, Encoding, FitsChan, StcsChan, XmlChan, YamlChan};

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
