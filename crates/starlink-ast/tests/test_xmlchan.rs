// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! XmlChan: its attributes, its own Native dump and load against the dumps
//! the C library writes (`fixtures/xml/xmlchan.native` and
//! `fixtures/xml/xmlchan-default.native`), and reading Objects from XML.
//!
//! C ancestor: `ast_tester/testxmlchan.c`, whose FrameSet is read here from
//! the one-line text the C library writes for it; the corpus tests
//! (`test_xmlchan_corpus.rs`) cover the other documents.

use std::path::Path;

use starlink_ast::channel::xmlchan::XMLNS;
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::error::{AstResult, ErrorCode};
use starlink_ast::frames::{BasicFrameBuilder, FrameRef, FrameSet, SkyFrame};
use starlink_ast::mappings::UnitMap;
use starlink_ast::{AnyObject, Channel, NativeChannel, XmlChan, XmlFormat};

/// The Native dump of `obj`.
fn dump(obj: &AnyObject) -> String {
    let mut ch = NativeChannel::with_string_sink();
    ch.write(obj).expect("write");
    ch.into_string()
}

/// The text of `tests/fixtures/xml/<name>`.
fn read_fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/xml")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// One read of `text` through an XmlChan with Skip set to `skip`.
fn read_xml(text: &str, skip: bool) -> AstResult<Option<AnyObject>> {
    let mut chan = XmlChan::from_string(text);
    chan.config_mut().set_skip(skip);
    chan.read()
}

mod attributes {
    use super::*;

    #[test]
    fn defaults_match_the_c_class() {
        let chan = XmlChan::new();
        assert_eq!(chan.xml_format(), XmlFormat::Native);
        assert_eq!(chan.xml_length(), 0);
        assert_eq!(chan.xml_prefix(), "");
        assert!(
            !chan.config().comment() && chan.config().full() == -1 && chan.config().indent() == 0
        );
        assert!(!chan.test_xml_format() && !chan.test_xml_length() && !chan.test_xml_prefix());
        assert!(chan.warnings().is_none());
    }

    #[test]
    fn set_test_clear_cycle() {
        let mut chan = XmlChan::new();

        chan.set_xml_format(XmlFormat::Quoted);
        assert!(chan.test_xml_format());
        assert_eq!(chan.xml_format(), XmlFormat::Quoted);
        chan.clear_xml_format();
        assert!(!chan.test_xml_format());
        assert_eq!(chan.xml_format(), XmlFormat::Native);

        chan.set_xml_length(72);
        assert!(chan.test_xml_length());
        assert_eq!(chan.xml_length(), 72);
        chan.clear_xml_length();
        assert!(!chan.test_xml_length());
        assert_eq!(chan.xml_length(), 0);

        chan.set_xml_prefix("ast");
        assert!(chan.test_xml_prefix());
        assert_eq!(chan.xml_prefix(), "ast");
        chan.clear_xml_prefix();
        assert!(!chan.test_xml_prefix());
        assert_eq!(chan.xml_prefix(), "");
    }

    #[test]
    fn negative_length_is_stored_as_zero() {
        let mut chan = XmlChan::new();
        chan.set_xml_length(-5);
        assert_eq!(chan.xml_length(), 0);
        assert!(chan.test_xml_length());
    }

    #[test]
    fn dumps_as_the_c_corpus_inputs() {
        assert_eq!(
            dump(&AnyObject::XmlChan(Box::new(XmlChan::new()))),
            read_fixture("xmlchan-default.native")
        );
        let mut chan = XmlChan::new();
        chan.set_xml_length(60);
        chan.set_xml_format(XmlFormat::Quoted);
        chan.set_xml_prefix("ast");
        assert_eq!(
            dump(&AnyObject::XmlChan(Box::new(chan))),
            read_fixture("xmlchan.native")
        );
    }

    #[test]
    fn loads_the_dump_back_and_unknown_leaves_the_format_unset() {
        let text = read_fixture("xmlchan.native");
        let obj = NativeChannel::from_string(&text)
            .read()
            .expect("read")
            .expect("an object");
        let AnyObject::XmlChan(chan) = obj else {
            panic!("not an XmlChan: {obj:?}");
        };
        assert!(chan.test_xml_length() && chan.test_xml_format() && chan.test_xml_prefix());
        assert_eq!(chan.xml_length(), 60);
        assert_eq!(chan.xml_format(), XmlFormat::Quoted);
        assert_eq!(chan.xml_prefix(), "ast");

        let unknown = text.replace("XmlFmt = \"QUOTED\"", "XmlFmt = \"UNKNOWN\"");
        assert_ne!(unknown, text);
        let obj = NativeChannel::from_string(&unknown)
            .read()
            .expect("read")
            .expect("an object");
        let AnyObject::XmlChan(chan) = obj else {
            panic!("not an XmlChan: {obj:?}");
        };
        assert!(!chan.test_xml_format());
        assert_eq!(chan.xml_format(), XmlFormat::Native);
        assert_eq!(chan.xml_length(), 60);
        assert_eq!(chan.xml_prefix(), "ast");
    }

    #[test]
    fn a_lowercase_format_name_loads() {
        let text = read_fixture("xmlchan.native");
        let lower = text.replace("XmlFmt = \"QUOTED\"", "XmlFmt = \"quoted\"");
        assert_ne!(lower, text);
        let obj = NativeChannel::from_string(&lower)
            .read()
            .expect("read")
            .expect("an object");
        let AnyObject::XmlChan(chan) = obj else {
            panic!("not an XmlChan: {obj:?}");
        };
        assert!(chan.test_xml_format());
        assert_eq!(chan.xml_format(), XmlFormat::Quoted);
    }

    #[test]
    fn an_illegal_format_name_fails_the_read() {
        let text = read_fixture("xmlchan.native");
        let illegal = text.replace("XmlFmt = \"QUOTED\"", "XmlFmt = \"FOO\"");
        assert_ne!(illegal, text);
        let err = NativeChannel::from_string(&illegal)
            .read()
            .expect_err("an illegal XmlFmt");
        assert_eq!(err.code(), ErrorCode::Rderr);
        assert_eq!(
            err.message(),
            "astRead(Channel): Illegal value 'FOO' supplied for the XmlChan component 'XmlFmt'."
        );
    }
}

mod reading {
    use super::*;

    /// The one-line text the C library writes for the FrameSet of
    /// `testxmlchan.c`.
    const FRAMESET: &str = "<FrameSet xmlns=\"http://www.starlink.ac.uk/ast/xml/\">\
        <_attribute name=\"Nframe\" value=\"2\"/><_attribute name=\"Currnt\" value=\"2\"/>\
        <_attribute name=\"Lnk2\" value=\"1\"/><Frame label=\"Frm1\">\
        <_attribute name=\"Title\" value=\"A new title\"/><_attribute name=\"Naxes\" value=\"2\"/>\
        <Axis label=\"Ax1\"/><Axis label=\"Ax2\"/></Frame><SkyFrame label=\"Frm2\">\
        <_attribute name=\"Naxes\" value=\"2\"/><SkyAxis label=\"Ax1\"/><SkyAxis label=\"Ax2\"/>\
        <_isa class=\"Frame\"/></SkyFrame><UnitMap label=\"Map2\">\
        <_attribute name=\"Nin\" value=\"2\"/><_isa class=\"Mapping\"/></UnitMap></FrameSet>";

    /// A ZoomMap of two axes and zoom `zoom`, in the AST namespace.
    fn zoommap(zoom: &str) -> String {
        format!(
            "<ZoomMap xmlns=\"{}\"><_attribute name=\"Nin\" value=\"2\"/>\
             <_isa class=\"Mapping\"/><_attribute name=\"Zoom\" value=\"{zoom}\"/></ZoomMap>",
            XMLNS
        )
    }

    /// A UnitMap of two axes, in the AST namespace.
    fn unitmap() -> String {
        format!(
            "<UnitMap xmlns=\"{}\"><_attribute name=\"Nin\" value=\"2\"/>\
             <_isa class=\"Mapping\"/></UnitMap>",
            XMLNS
        )
    }

    /// The zoom factor of `obj`, which must be a ZoomMap.
    fn zoom_of(obj: &AnyObject) -> f64 {
        let AnyObject::ZoomMap(zm) = obj else {
            panic!("not a ZoomMap: {obj:?}");
        };
        zm.zoom()
    }

    #[test]
    fn the_c_one_line_frameset_reads_to_the_frameset() {
        let mut chan = XmlChan::from_string(FRAMESET);
        let obj = chan.read().expect("read").expect("an object");
        assert!(chan.warning_texts().is_empty());

        let frame = BasicFrameBuilder::new(2)
            .title("A new title")
            .build()
            .unwrap();
        let mut fs = FrameSet::new(Box::new(frame));
        fs.add_frame(
            FrameRef::Base,
            Box::new(UnitMap::new(2).unwrap()),
            Box::new(SkyFrame::unset_system()),
        )
        .unwrap();
        assert_eq!(dump(&obj), dump(&AnyObject::FrameSet(fs)));
    }

    #[test]
    fn the_second_object_starts_mid_line() {
        let text = format!("{}{}", zoommap("1.5"), unitmap());
        let mut chan = XmlChan::from_string(&text);
        let first = chan.read().expect("read").expect("an object");
        assert_eq!(zoom_of(&first), 1.5);
        let second = chan.read().expect("read").expect("an object");
        assert!(matches!(second, AnyObject::UnitMap(_)), "{second:?}");
        assert!(chan.read().expect("read").is_none());
    }

    #[test]
    fn a_clone_starts_on_a_fresh_line_outside_the_wrapper() {
        let text = format!(
            "<doc>\n{}\n{}\n</doc>\n",
            zoommap("1.5").replace(&format!(" xmlns=\"{}\"", XMLNS), ""),
            unitmap().replace(&format!(" xmlns=\"{}\"", XMLNS), "")
        );
        let mut chan = XmlChan::from_string(&text);
        chan.config_mut().set_skip(true);
        let first = chan.read().expect("read").expect("an object");
        assert_eq!(zoom_of(&first), 1.5);
        let mut copy = chan.clone();
        let second = copy.read().expect("read").expect("an object");
        assert!(matches!(second, AnyObject::UnitMap(_)), "{second:?}");
        let err = copy
            .read()
            .expect_err("the wrapper's end tag with nothing open");
        assert_eq!(err.code(), ErrorCode::Xmlwf);
    }

    #[test]
    fn skip_one_passes_a_foreign_first_element() {
        let text = format!("<foo/>{}", zoommap("2"));
        let obj = read_xml(&text, true).expect("read").expect("an object");
        assert_eq!(zoom_of(&obj), 2.0);
        assert_eq!(
            read_xml(&text, false).expect_err("Skip 0").code(),
            ErrorCode::Badin
        );
    }

    #[test]
    fn format_default_follows_the_document() {
        let mut chan = XmlChan::from_string(&zoommap("1.5"));
        chan.read().expect("read").expect("an object");
        assert_eq!(chan.xml_format(), XmlFormat::Native);

        let quoted = FRAMESET.replace(
            "name=\"Title\" value",
            "name=\"Title\" quoted=\"true\" value",
        );
        assert_ne!(quoted, FRAMESET);
        let mut chan = XmlChan::from_string(&quoted);
        chan.read().expect("read").expect("an object");
        assert_eq!(chan.xml_format(), XmlFormat::Quoted);

        let ivoa = read_fixture("rejected/ivoa-sibling-skip1.xml");
        let mut chan = XmlChan::from_string(&ivoa);
        chan.config_mut().set_skip(true);
        chan.set_xml_format(XmlFormat::Native);
        chan.read().expect("read").expect("an object");
        chan.clear_xml_format();
        assert_eq!(chan.xml_format(), XmlFormat::Ivoa);

        let err = read_xml(&ivoa, true).expect_err("read as IVOA");
        assert_eq!(err.code(), ErrorCode::Inter);
    }

    #[test]
    fn a_failed_read_restores_the_format_default() {
        let quoted = FRAMESET.replace(
            "name=\"Title\" value",
            "name=\"Title\" quoted=\"true\" value",
        );
        let text = format!("{quoted}\n<Frame><_attribute name=\"Naxes\"/></Frame>\n");
        let mut chan = XmlChan::from_string(&text);
        chan.read().expect("read").expect("an object");
        assert_eq!(chan.xml_format(), XmlFormat::Quoted);
        assert_eq!(chan.read().expect_err("no value").code(), ErrorCode::Badin);
        assert_eq!(chan.xml_format(), XmlFormat::Quoted);
    }

    #[test]
    fn attribute_names_match_case_insensitively() {
        let text = zoommap("3").replace("name=\"Zoom\"", "name=\"ZOOM\"");
        assert_ne!(text, zoommap("3"));
        let obj = read_xml(&text, false).expect("read").expect("an object");
        assert_eq!(zoom_of(&obj), 3.0);
    }

    #[test]
    fn a_default_attribute_is_never_decoded() {
        let text = zoommap("abc").replace("value=\"abc\"", "value=\"abc\" default=\"true\"");
        assert_ne!(text, zoommap("abc"));
        let obj = read_xml(&text, false).expect("read").expect("an object");
        assert_eq!(zoom_of(&obj), 1.0);
    }

    #[test]
    fn a_quoted_number_still_reads_as_a_number() {
        let text = zoommap("2.5").replace("name=\"Zoom\"", "name=\"Zoom\" quoted=\"true\"");
        assert_ne!(text, zoommap("2.5"));
        let obj = read_xml(&text, false).expect("read").expect("an object");
        assert_eq!(zoom_of(&obj), 2.5);
    }

    #[test]
    fn bad_is_escaped_in_the_xml_and_reads_as_bad_value() {
        let text = format!(
            "<KeyMap xmlns=\"{}\"><_attribute name=\"Key1\" value=\"D\"/>\
             <_attribute name=\"Typ1\" value=\"2\"/>\
             <_attribute name=\"Val1\" value=\"&lt;bad&gt;\"/></KeyMap>",
            XMLNS
        );
        let obj = read_xml(&text, false).expect("read").expect("an object");
        let AnyObject::KeyMap(km) = obj else {
            panic!("not a KeyMap: {obj:?}");
        };
        assert_eq!(km.get_0d("D").unwrap(), Some(BAD_VALUE));

        let full1 = read_fixture("interval-bad.full1.xml");
        assert!(
            full1
                .lines()
                .any(|l| l.contains("value=\"&lt;bad&gt;\"") && l.contains("default=\"true\"")),
            "{full1}"
        );
    }

    #[test]
    fn the_five_escapes_decode() {
        let text = FRAMESET.replace(
            "A new title",
            "Flux &lt; 1 &amp; &quot;Q&quot; &gt; &apos;U&apos;",
        );
        let obj = read_xml(&text, false).expect("read").expect("an object");
        assert!(
            dump(&obj).contains("Title = \"Flux < 1 & \"\"Q\"\" > 'U'\""),
            "{}",
            dump(&obj)
        );
    }

    #[test]
    fn a_top_level_axis_is_refused_as_the_native_reader_refuses_it() {
        let err = read_xml("<Axis/>", false).expect_err("a top-level Axis");
        assert_eq!(err.code(), ErrorCode::Lderr);
    }

    #[test]
    fn from_file_reads_a_corpus_document() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/xml/frameset.plain.xml");
        let mut chan = XmlChan::from_file(&path).expect("open");
        let obj = chan.read().expect("read").expect("an object");
        assert_eq!(dump(&obj), read_fixture("frameset.native"));
    }
}
