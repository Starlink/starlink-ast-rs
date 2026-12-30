// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! XmlChan: its attributes, its own Native dump and load against the dumps
//! the C library writes (`fixtures/xml/xmlchan.native` and
//! `fixtures/xml/xmlchan-default.native`), and reading and writing Objects
//! as XML.
//!
//! C ancestor: `ast_tester/testxmlchan.c`, ported in the `testxmlchan`
//! module; its FrameSet is also read in `reading` from the one-line text the
//! C library writes for it.
//! The corpus tests (`test_xmlchan_corpus.rs`) cover the other documents.
//! The C test's sink drops empty lines and truncates each line at 499
//! characters; the port's string sink keeps every line whole, and no line
//! the test writes is empty or reaches that length.

use std::path::Path;

use starlink_ast::channel::xmlchan::XMLNS;
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::error::{AstResult, ErrorCode};
use starlink_ast::frames::{BasicFrameBuilder, FrameRef, FrameSet, SkyFrame};
use starlink_ast::mappings::{
    CmpMap, Composition, DynMapping, IntraMap, PolyMap, PolyTerm, UnitMap, ZoomMap,
};
use starlink_ast::{AnyObject, Channel, Full, NativeChannel, XmlChan, XmlFormat};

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

/// The text an XmlChan writes for `obj`, after `configure` has set its
/// attributes.
pub fn write_xml(obj: &AnyObject, configure: impl FnOnce(&mut XmlChan)) -> String {
    let mut chan = XmlChan::with_string_sink();
    configure(&mut chan);
    assert_eq!(chan.write(obj).expect("write"), 1);
    chan.into_string()
}

/// The Object of the Native text `tests/fixtures/xml/<name>.native`.
fn native_object(name: &str) -> AnyObject {
    NativeChannel::from_string(&read_fixture(&format!("{name}.native")))
        .read()
        .expect("read")
        .expect("an object")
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
            !chan.config().comment()
                && chan.config().full() == Full::Minimal
                && chan.config().indent() == 0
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

    /// The message names the class of the Channel reading.
    #[test]
    fn an_illegal_format_name_read_through_an_xmlchan_names_it() {
        let mut chan = XmlChan::new();
        chan.set_xml_format(XmlFormat::Quoted);
        let mut sink = XmlChan::with_string_sink();
        sink.write(&AnyObject::XmlChan(Box::new(chan)))
            .expect("write");
        let text = sink.into_string();
        let illegal = text.replace("value=\"QUOTED\"", "value=\"FOO\"");
        assert_ne!(illegal, text);
        let err = XmlChan::from_string(&illegal)
            .read()
            .expect_err("an illegal XmlFmt");
        assert_eq!(err.code(), ErrorCode::Rderr);
        assert_eq!(
            err.message(),
            "astRead(XmlChan): Illegal value 'FOO' supplied for the XmlChan component 'XmlFmt'."
        );
    }
}

mod reading {
    use super::*;

    /// An IntraMap written through an XmlChan reads back with its purpose,
    /// author and contact address consumed, so none is reported as an
    /// unrecognized tag. The registry is on the Channel in the port, where
    /// C's is process-wide.
    #[test]
    fn an_intramap_reads_back_through_an_xmlchan() {
        let transform = crate::common::test_intra_transforms()
            .into_iter()
            .next()
            .unwrap();
        let obj = AnyObject::IntraMap(IntraMap::new(transform.clone(), 1, 1).unwrap());
        let text = write_xml(&obj, |_| {});
        let mut chan = XmlChan::from_string(&text);
        chan.register_intra(transform).unwrap();
        let back = chan.read().expect("read").expect("an object");
        assert_eq!(dump(&back), dump(&obj));
    }

    /// A PolyMap whose IterInv is unset, written at Full 1, records IterInv
    /// as a default item; reading it leaves IterInv unset.
    #[test]
    fn a_default_iterinv_stays_unset_on_reading_a_full_dump() {
        let terms = [PolyTerm {
            coeff: 2.0,
            powers: vec![1],
            out_axis: 1,
        }];
        let obj = AnyObject::PolyMap(PolyMap::new(1, 1, &terms, None).unwrap());
        let text = write_xml(&obj, |c| c.config_mut().set_full(Full::Maximum));
        let back = read_xml(&text, false).expect("read").expect("an object");
        assert!(!dump(&back).contains("IterInv"), "{}", dump(&back));
    }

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

mod writing {
    use super::*;

    #[test]
    fn write_returns_one() {
        let mut chan = XmlChan::with_string_sink();
        assert_eq!(chan.write(&native_object("zoommap")).expect("write"), 1);
        assert!(chan.warning_texts().is_empty());
    }

    #[test]
    fn the_default_write_is_one_line_with_the_namespace() {
        let text = write_xml(&native_object("frameset"), |_| {});
        assert_eq!(text.lines().count(), 1, "{text}");
        assert!(
            text.starts_with(&format!("<FrameSet xmlns=\"{XMLNS}\">")),
            "{text}"
        );
    }

    #[test]
    fn a_title_with_spaces_survives_xml_length_splitting() {
        let title = "A new title with several words inside it";
        let frame = BasicFrameBuilder::new(2).title(title).build().unwrap();
        let obj = AnyObject::BasicFrame(frame);
        let text = write_xml(&obj, |c| c.set_xml_length(20));
        assert!(text.lines().count() > 1, "{text}");
        let long: Vec<&str> = text.lines().filter(|l| l.len() > 20).collect();
        assert!(
            long.len() <= 1 && long.iter().all(|l| !l.trim().contains(' ')),
            "{text}"
        );
        let back = read_xml(&text, false).expect("read").expect("an object");
        assert!(
            dump(&back).contains(&format!("Title = \"{title}\"")),
            "{}",
            dump(&back)
        );
        assert_eq!(dump(&back), dump(&obj));
    }

    #[test]
    fn a_short_xml_length_terminates_and_rejoins() {
        let obj = native_object("frameset");
        let text = write_xml(&obj, |c| c.set_xml_length(10));
        assert!(text.lines().all(|l| !l.is_empty()), "{text}");
        let back = read_xml(&text, false).expect("read").expect("an object");
        assert_eq!(dump(&back), read_fixture("frameset.native"));
    }

    #[test]
    fn a_run_with_no_space_or_quote_breaks_after_the_last_gt() {
        let obj = AnyObject::CmpMap(
            CmpMap::new(
                Box::new(UnitMap::new(1).unwrap()),
                Box::new(UnitMap::new(1).unwrap()),
                Composition::Series,
            )
            .unwrap(),
        );
        let text = write_xml(&obj, |c| c.set_xml_length(21));
        // Traced by hand through the C rule: a line is cut at the character
        // that makes its length mxlen - 2 = 19 (counting the line's first
        // character, which the scan skips, except on the first line).
        // There the cut falls after the last closing quote while a quote is
        // open and one has closed on the line; otherwise at the later of the last
        // space and the character after the last closing quote, then after
        // the last `>`, then at the current character.
        // A quote open at the space or the character the cut falls at is
        // open at the start of the next line.
        let expected = [
            "<CmpMap",              // in a quote with none closed: last space
            " xmlns=\"http://www.", // no space, quote end or `>`: here, in a quote
            "starlink.ac.uk/ast/",  // still in that quote: here, in it
            "xml/\"><_attribute",   // its quote closes on the line: last space
            " name=\"Nin\"",        // in a quote, one closed: after it
            " value=\"1\"/><_isa",  // last space after the last quote end
            " class=\"Mapping\"",   // after the last quote end
            "/><UnitMap",           // in a quote with none closed: last space
            " label=\"MapA\"",      // after the last quote end
            "><_attribute",         // last space
            " name=\"Nin\"",
            " value=\"1\"/><_isa",
            " class=\"Mapping\"",
            "/></UnitMap>", // no space or quote: after the last `>`
            "<UnitMap",     // last space
            " label=\"MapB\"",
            "><_attribute",
            " name=\"Nin\"",
            " value=\"1\"/><_isa",
            " class=\"Mapping\"",
            "/></UnitMap>", // no space or quote: after the last `>`
            "</CmpMap>",    // the rest, shorter than the limit
        ];
        assert_eq!(text.lines().collect::<Vec<_>>(), expected, "{text}");
    }

    #[test]
    fn a_quote_open_at_a_break_carries_to_the_next_piece() {
        let frame = BasicFrameBuilder::new(1)
            .title("A title of several words")
            .build()
            .unwrap();
        let text = write_xml(&AnyObject::BasicFrame(frame), |c| c.set_xml_length(30));
        // Traced by hand through the C rule, as in the test above with
        // mxlen - 2 = 28.
        // The fifth line is cut at the last space inside the Title value,
        // so the sixth starts inside that value; its `"` is a closing
        // quote, and when the sixth line reaches its limit inside the
        // opening quote of `name="Naxes"` it is cut after that closing
        // quote.
        let expected = [
            "<Frame",                            // in a quote with none closed: last space
            " xmlns=\"http://www.starlink.",     // no space, quote end or `>`: here, in a quote
            "ac.uk/ast/xml/\"><_attribute",      // its quote closes: the later last space
            " name=\"Title\"",                   // in a quote, one closed: after it
            " value=\"A title of several",       // in a quote with none closed: last space
            " words\"",                          // in a quote, one closed: after it
            "/><_attribute name=\"Naxes\"",      // last space after the last quote end
            " value=\"1\"/><Axis label=\"Ax1\"", // after the quote end at the limit
            "/></Frame>",                        // the rest
        ];
        assert_eq!(text.lines().collect::<Vec<_>>(), expected, "{text}");
        let back = read_xml(&text, false).expect("read").expect("an object");
        assert!(
            dump(&back).contains("Title = \"A title of several words\""),
            "{}",
            dump(&back)
        );
    }

    #[test]
    fn xml_prefix_names_every_element() {
        let obj = native_object("frameset");
        let text = write_xml(&obj, |c| {
            c.set_xml_prefix("ast");
            c.config_mut().set_indent(1);
        });
        assert_eq!(
            text.lines().next(),
            Some(format!("<ast:FrameSet xmlns:ast=\"{XMLNS}\">").as_str())
        );
        for line in text.lines() {
            let line = line.trim_start();
            assert!(
                line.starts_with("<ast:") || line.starts_with("</ast:"),
                "{line}"
            );
        }
        let back = read_xml(&text, false).expect("read").expect("an object");
        assert_eq!(dump(&back), read_fixture("frameset.native"));
    }

    #[test]
    fn the_five_special_characters_are_escaped() {
        let obj = native_object("frame-escapes");
        let text = write_xml(&obj, |_| {});
        for escape in ["&lt;", "&gt;", "&amp;", "&quot;", "&apos;"] {
            assert!(text.contains(escape), "{escape}: {text}");
        }
        let back = read_xml(&text, false).expect("read").expect("an object");
        assert_eq!(dump(&back), read_fixture("frame-escapes.native"));
    }

    #[test]
    fn white_space_in_a_value_is_written_as_it_is() {
        // C's `AddEscapes` (xml.c) replaces the five special characters
        // alone.
        let title = "a\tb\nc\rd";
        let frame = BasicFrameBuilder::new(1).title(title).build().unwrap();
        let text = write_xml(&AnyObject::BasicFrame(frame), |_| {});
        assert!(text.contains(&format!("value=\"{title}\"")), "{text:?}");
    }
}

mod testxmlchan {
    use super::*;

    #[test]
    fn native_and_quoted_xml_round_trip_through_a_channel() {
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
        let obj = AnyObject::FrameSet(fs);
        let first = dump(&obj);
        for format in [XmlFormat::Native, XmlFormat::Quoted] {
            let text = write_xml(&obj, |c| {
                c.config_mut().set_indent(1);
                c.config_mut().set_comment(true);
                c.set_xml_length(500);
                c.set_xml_format(format);
            });
            assert!(
                text.lines().all(|l| !l.is_empty() && l.len() < 499),
                "{format:?}: {text}"
            );
            let back = read_xml(&text, false)
                .unwrap_or_else(|e| panic!("{format:?}: {e}"))
                .unwrap_or_else(|| panic!("{format:?}: no Object"));
            let second = dump(&back);
            assert_eq!(
                second.lines().collect::<Vec<_>>(),
                first.lines().collect::<Vec<_>>(),
                "{format:?}"
            );
        }
    }

    /// `testxmllength`: a ZoomMap wrapped in six series CmpMaps, written
    /// through an XmlChan with no limit (one line) and with XmlLength 60.
    #[test]
    fn xml_length_sixty_splits_the_deep_cmpmap_and_reads_back() {
        let zoom = |k: f64| -> DynMapping { Box::new(ZoomMap::new(1, k).unwrap()) };
        let wrap =
            |k: f64, inner: DynMapping| CmpMap::new(zoom(k), inner, Composition::Series).unwrap();
        let mut inner = zoom(7.0);
        for k in (2..=6).rev() {
            inner = Box::new(wrap(f64::from(k), inner));
        }
        let obj = AnyObject::CmpMap(wrap(1.0, inner));
        let first = dump(&obj);

        let unlimited = write_xml(&obj, |_| {});
        assert_eq!(unlimited.lines().count(), 1, "{unlimited}");

        let split = write_xml(&obj, |c| c.set_xml_length(60));
        let lines: Vec<&str> = split.lines().collect();
        assert!(
            lines.iter().all(|l| !l.is_empty() && l.len() <= 60),
            "{split}"
        );
        assert_eq!(lines.concat(), unlimited.trim_end_matches('\n'));
        let back = read_xml(&split, false).expect("read").expect("an object");
        assert_eq!(dump(&back), first);
    }
}

/// Reading the IVOA (STC-X) format: which documents are read and which are
/// refused before any reader runs.
mod ivoa {
    use super::*;

    /// The default namespace of the teststc documents.
    const V1_20: &str = "xmlns=\"http://www.ivoa.net/xml/STC/stc-v1.20.xsd\"";

    /// The message of the refusal of an STC-X 1.30 document.
    const REFUSAL: &str = "astRead(XmlChan): The document's namespace \
        \"http://www.ivoa.net/xml/STC/stc-v1.30.xsd\" is STC-X 1.30; XmlChan reads only the \
        V1.20 draft of STC-X.";

    #[test]
    fn a_v1_30_document_is_refused_with_one_message_at_skip_0_and_1() {
        let eg4 = read_fixture("ivoa/teststc-eg4.xml");
        let v1_30 = eg4.replace(V1_20, "xmlns=\"http://www.ivoa.net/xml/STC/stc-v1.30.xsd\"");
        assert_ne!(v1_30, eg4);
        for skip in [false, true] {
            let err = read_xml(&v1_30, skip).expect_err("a 1.30 document");
            assert_eq!(err.code(), ErrorCode::Badin, "Skip {skip}");
            assert_eq!(err.message(), REFUSAL, "Skip {skip}");
        }
    }

    #[test]
    fn a_v1_20_root_with_a_v1_30_child_namespace_is_read_by_the_root_version() {
        let eg4 = read_fixture("ivoa/teststc-eg4.xml");
        let mixed = eg4.replace(
            "xmlns:reg=\"http://www.ivoa.net/xml/STC/STCregion/v1.20\"",
            "xmlns:reg=\"http://www.ivoa.net/xml/STC/stc-v1.30.xsd\"",
        );
        assert_ne!(mixed, eg4);
        // The usable element, the SearchLocation, is in the V1.20 default
        // namespace; the V1.30 namespace is only on the `reg:` elements
        // inside it. The root's version alone decides, so the document is
        // read, and as the namespace of a nested element plays no part in
        // reading it, it reads as eg4 does.
        let obj = read_xml(&mixed, false)
            .expect("a V1.20 root is read")
            .expect("an Stc");
        assert!(matches!(obj, AnyObject::StcSearchLocation(_)), "{obj:?}");
        let want = read_xml(&eg4, false).unwrap().unwrap();
        assert_eq!(dump(&obj), dump(&want));
    }

    #[test]
    fn a_second_read_on_the_channel_leaves_no_warnings() {
        let mut chan = XmlChan::from_string(&read_fixture("ivoa/teststc-eg1.xml"));
        let obj = chan.read().expect("read").expect("an Stc");
        assert!(matches!(obj, AnyObject::StcResourceProfile(_)), "{obj:?}");
        assert_eq!(chan.warnings().expect("warnings").map_size(), 5);
        assert!(chan.read().expect("second read").is_none());
        assert!(chan.warnings().is_none());
    }

    #[test]
    fn an_stc_resource_profile_without_an_astro_coord_system_fails_as_c_fails() {
        let eg1 = read_fixture("ivoa/teststc-eg1.xml");
        let start = eg1.find("\t<AstroCoordSystem").unwrap();
        let end = eg1.find("</AstroCoordSystem>\n").unwrap() + "</AstroCoordSystem>\n".len();
        let text = format!("{}{}", &eg1[..start], &eg1[end..]);
        let err = read_xml(&text, false).expect_err("no AstroCoordSystem");
        assert_eq!(err.code(), ErrorCode::Badin);
        // The message C gives for this document, its opening tag cut at
        // 197 bytes.
        assert_eq!(
            err.message(),
            "astRead(XmlChan): Failed to read <STCResourceProfile \
             xmlns=\"http://www.ivoa.net/xml/STC/stc-v1.20.xsd\" \
             xmlns:crd=\"http://www.ivoa.net/xml/STC/STCcoords/v1.20\" \
             xmlns:reg=\"http://www.ivoa.net/xml/STC/STCregion/v1.20\" xmlns:xsi=\"http... \
             element: does not contain a usable AstroCoordSystem"
        );
    }

    #[test]
    fn a_native_document_read_as_ivoa_is_still_an_internal_error() {
        let mut chan =
            XmlChan::from_string("<Frame><_attribute name=\"Naxes\" value=\"1\"/></Frame>");
        chan.set_xml_format(XmlFormat::Ivoa);
        let err = chan.read().expect_err("no IVOA reader for a Frame");
        assert_eq!(err.code(), ErrorCode::Inter);
        assert_eq!(
            err.message(),
            "astRead(XmlChan): MakeAstFromIVOA does not support IVOA class \"Frame\" \
             (internal AST programming error)."
        );
    }
}
