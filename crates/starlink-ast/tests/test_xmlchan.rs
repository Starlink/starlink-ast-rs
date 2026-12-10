// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! XmlChan: its attributes, and its own Native dump and load against the
//! dumps the C library writes (`fixtures/xml/xmlchan.native` and
//! `fixtures/xml/xmlchan-default.native`).

use std::path::Path;

use starlink_ast::error::ErrorCode;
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
