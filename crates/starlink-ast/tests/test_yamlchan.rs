// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! YamlChan: its attributes and its own Native dump and load.
//!
//! C ancestor: `ast_tester/testyamlchan.c`; the attribute text test
//! (`test_yamlencoding_attribute`) is `yaml_encoding_from_text` and the dump
//! test (`test_yamlchan_dump`) is `dump_matches_c`.
//! The expected dumps are the text the C library writes through a basic
//! Channel for a YamlChan in the same state.

use starlink_ast::error::ErrorCode;
use starlink_ast::{AnyObject, Channel, NativeChannel, YamlChan, YamlEncoding};

/// The Native dump of `obj`.
fn dump(obj: &AnyObject) -> String {
    let mut ch = NativeChannel::with_string_sink();
    ch.write(obj).expect("write");
    ch.into_string()
}

/// The YamlChan the Native dump `text` describes.
fn load(text: &str) -> YamlChan {
    match NativeChannel::from_string(text)
        .read()
        .expect("read")
        .expect("an object")
    {
        AnyObject::YamlChan(chan) => *chan,
        other => panic!("not a YamlChan: {other:?}"),
    }
}

fn all_set(encoding: YamlEncoding) -> YamlChan {
    let mut chan = YamlChan::new();
    chan.set_verbose_read(true);
    chan.set_preserve_name(true);
    chan.set_yaml_encoding(encoding);
    chan
}

#[test]
fn attribute_defaults() {
    let chan = YamlChan::new();
    assert!(!chan.test_yaml_encoding() && !chan.test_verbose_read() && !chan.test_preserve_name());
    assert_eq!(chan.yaml_encoding(), YamlEncoding::Asdf);
    assert!(!chan.verbose_read());
    assert!(!chan.preserve_name());
    assert_eq!(chan.config().indent(), 2);
}

#[test]
fn set_test_clear_cycle() {
    let mut chan = all_set(YamlEncoding::Native);
    assert!(chan.test_yaml_encoding() && chan.test_verbose_read() && chan.test_preserve_name());
    assert_eq!(chan.yaml_encoding(), YamlEncoding::Native);
    chan.clear_yaml_encoding();
    chan.clear_verbose_read();
    chan.clear_preserve_name();
    assert!(!chan.test_yaml_encoding() && !chan.test_verbose_read() && !chan.test_preserve_name());
    assert_eq!(chan.yaml_encoding(), YamlEncoding::Asdf);
}

#[test]
fn yaml_encoding_from_text() {
    assert_eq!("asdf".parse::<YamlEncoding>().unwrap(), YamlEncoding::Asdf);
    assert_eq!(
        "NATIVE".parse::<YamlEncoding>().unwrap(),
        YamlEncoding::Native
    );
    assert_eq!(
        "Native".parse::<YamlEncoding>().unwrap(),
        YamlEncoding::Native
    );
    let err = "fits".parse::<YamlEncoding>().unwrap_err();
    assert_eq!(err.code(), ErrorCode::Badat);
}

#[test]
fn indent_range() {
    let mut chan = YamlChan::new();
    for ok in [1, 10] {
        chan.set_indent(ok).expect("accepted");
        assert_eq!(chan.config().indent(), ok);
    }
    for bad in [0, 11] {
        let err = chan.set_indent(bad).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Atser);
        assert_eq!(
            err.message(),
            format!(
                "astSetIndent(YamlChan): Supplied Indent value ({bad}) is illegal for a YamlChan."
            )
        );
        assert_eq!(
            chan.config().indent(),
            10,
            "a refused value changes nothing"
        );
    }
    chan.config_mut().set_indent(0);
    assert_eq!(chan.config().indent(), 0, "the Channel setter is unchecked");
}

#[test]
fn other_channels_accept_any_indent() {
    let mut chan = NativeChannel::new();
    chan.config_mut().set_indent(0);
    chan.config_mut().set_indent(-5);
    assert_eq!(chan.config().indent(), -5);
}

#[test]
fn dump_matches_c() {
    let default = " Begin YamlChan \t# YAML I/O Channel
#   YamlEnc = \"ASDF\" \t# Encoding system
 End YamlChan
";
    let native = " Begin YamlChan \t# YAML I/O Channel
    VerboseRead = 1 \t# Echo YAML as it is read
    PreserveName = 1 \t# Store ASDF 'name' as AST 'Ident'
    YamlEnc = \"NATIVE\" \t# Encoding system
 End YamlChan
";
    let asdf = " Begin YamlChan \t# YAML I/O Channel
    VerboseRead = 1 \t# Echo YAML as it is read
    PreserveName = 1 \t# Store ASDF 'name' as AST 'Ident'
    YamlEnc = \"ASDF\" \t# Encoding system
 End YamlChan
";
    assert_eq!(dump(&AnyObject::YamlChan(Box::default())), default);
    let native_chan = all_set(YamlEncoding::Native);
    assert_eq!(dump(&AnyObject::YamlChan(Box::new(native_chan))), native);
    let asdf_chan = all_set(YamlEncoding::Asdf);
    assert_eq!(dump(&AnyObject::YamlChan(Box::new(asdf_chan))), asdf);
}

#[test]
fn dump_loads_back() {
    for encoding in [None, Some(YamlEncoding::Native), Some(YamlEncoding::Asdf)] {
        let mut chan = YamlChan::new();
        if let Some(encoding) = encoding {
            chan.set_yaml_encoding(encoding);
        }
        let back = load(&dump(&AnyObject::YamlChan(Box::new(chan.clone()))));
        assert_eq!(back.test_yaml_encoding(), chan.test_yaml_encoding());
        assert_eq!(back.yaml_encoding(), chan.yaml_encoding());
        assert!(!back.test_verbose_read() && !back.test_preserve_name());
    }
}

/// A basic Channel reads an item name of at most eight characters, so the
/// `VerboseRead` and `PreserveName` lines C writes cannot be read back by C
/// either; C reports exactly this message for them.
#[test]
fn items_with_names_over_eight_characters_do_not_read_back() {
    let mut chan = YamlChan::new();
    chan.set_verbose_read(true);
    let text = dump(&AnyObject::YamlChan(Box::new(chan)));
    let err = NativeChannel::from_string(&text).read().unwrap_err();
    assert_eq!(err.code(), ErrorCode::Badin);
    assert_eq!(
        err.message(),
        "astRead(Channel): Cannot interpret the input data: \"VerboseRead = 1\"."
    );
    assert_eq!(
        err.context(),
        ["Error while reading a YamlChan from a Channel."]
    );
}

#[test]
fn load_accepts_any_indent() {
    let mut original = YamlChan::new();
    original.config_mut().set_indent(0);
    let text = dump(&AnyObject::YamlChan(Box::new(original)));
    assert!(text.contains("Indnt = 0"), "{text}");
    let chan = load(&text);
    assert!(chan.config().test_indent());
    assert_eq!(chan.config().indent(), 0);
}

#[test]
fn unknown_encoding_in_a_dump_is_unset() {
    let text = " Begin YamlChan\n    YamlEnc = \"UNKNOWN\"\n End YamlChan\n";
    let chan = load(text);
    assert!(!chan.test_yaml_encoding());
    assert_eq!(chan.yaml_encoding(), YamlEncoding::Asdf);
}

#[test]
fn encoding_name_in_a_dump_is_matched_without_regard_to_case() {
    let text = " Begin YamlChan\n    YamlEnc = \"native\"\n End YamlChan\n";
    let chan = load(text);
    assert!(chan.test_yaml_encoding());
    assert_eq!(chan.yaml_encoding(), YamlEncoding::Native);
}

#[test]
fn lower_case_unknown_is_not_the_unset_marker() {
    let text = " Begin YamlChan\n    YamlEnc = \"unknown\"\n End YamlChan\n";
    let err = NativeChannel::from_string(text).read().unwrap_err();
    assert_eq!(err.code(), ErrorCode::Rderr);
}

#[test]
fn a_set_indent_survives_the_dump() {
    let mut chan = YamlChan::new();
    chan.config_mut().set_indent(5);
    let back = load(&dump(&AnyObject::YamlChan(Box::new(chan))));
    assert!(back.config().test_indent());
    assert_eq!(back.config().indent(), 5);
}

#[test]
fn an_illegal_encoding_name_fails_the_load() {
    let mut chan = YamlChan::new();
    chan.set_yaml_encoding(YamlEncoding::Asdf);
    let text = dump(&AnyObject::YamlChan(Box::new(chan))).replace("\"ASDF\"", "\"FITS\"");
    let err = NativeChannel::from_string(&text).read().unwrap_err();
    assert_eq!(err.code(), ErrorCode::Rderr);
}

#[test]
fn write_is_an_error() {
    let mut chan = YamlChan::with_string_sink();
    let err = chan
        .write(&AnyObject::YamlChan(Box::default()))
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::Noyaml);
    assert_eq!(
        err.message(),
        "astWrite(YamlChan): Writing is not yet supported by this port."
    );
}

#[test]
fn read_is_an_error_for_now() {
    let mut chan = YamlChan::from_string("a: b\n");
    let err = chan.read().unwrap_err();
    assert_eq!(err.code(), ErrorCode::Noyaml);
    assert_eq!(
        err.message(),
        "astRead(YamlChan): Reading is not yet supported by this port."
    );
}
