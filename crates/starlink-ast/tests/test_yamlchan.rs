// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! YamlChan: its attributes, its own Native dump and load, and what it reads.
//!
//! C ancestor: `ast_tester/testyamlchan.c`, whose `main` calls 78 test
//! functions.
//! Those that only read, or whose read half is here, and their
//! counterparts:
//!
//! - `test_yamlencoding_attribute` is `attribute_defaults`,
//!   `set_test_clear_cycle` and `yaml_encoding_from_text`.
//! - `test_yamlchan_dump` is `dump_matches_c`.
//! - `test_parser_error` is `parser_error`.
//! - `test_corrupt_asdf` is `corrupt_rotate3d_without_phi`,
//!   `corrupt_steps_that_are_not_objects` and `corrupt_numerical_equinox`.
//! - `test_zenithal_perspective_fixture` is `zenithal_perspective_fixture`.
//! - `test_read_class_names` is `read_class_names`, and
//!   `test_read_constant_dimensions` is `read_constant_dimensions`.
//! - `test_asdf_header`, `test_ndarray_without_data`, `test_time_equinox`,
//!   `test_quantity`, `test_transforms_1d`, `test_transforms_2d`,
//!   `test_hex_number`, `test_quoted_special` and `test_copy_yamlchan` are
//!   `asdf_header`, `ndarray_without_data`, `time_equinox`, `quantity`,
//!   `transforms_1d`, `transforms_2d`, `hex_number`, `quoted_special` and
//!   `copy_yamlchan`; those that read a fixture and write it back check the
//!   first read only, as `test_yamlchan_write` checks writing.
//! - `test_rotate_sequence_3d_roundtrip` is `rotate_sequence_3d_roundtrip`.
//! - `test_imaging_wcs_roundtrip`, `test_divide_roundtrip`,
//!   `test_fitswcs_imaging_roundtrip` and `test_fitswcs_imaging_handbuilt`
//!   write what they read or build; `test_yamlchan_write` has each whole,
//!   under the same name, and here `imaging_wcs`, `divide`,
//!   `divide_written_by_c`, `fitswcs_imaging` and `fitswcs_imaging_handbuilt`
//!   check their reads: `divide_written_by_c` and `fitswcs_imaging_handbuilt`
//!   read the documents the C library writes for the hand-built divide and
//!   chain (`yamlchan_read_oracle/c_written/`) and compare what they read
//!   with what C reads, and `divide` reads a document of the same transforms
//!   written by hand.
//! - The other writing tests are in `test_yamlchan_write`, by C name.
//! - `test_native_encoding_roundtrip` is `native_encoding_roundtrip`.
//! - `test_native_item_after_isa`, `test_native_quoted_text`,
//!   `test_native_double_digits`, `test_load_long_item_name`,
//!   `test_native_untagged_object`, `test_native_large_integer`,
//!   `test_native_isa_end_object` and `test_source_text_key` are
//!   `native_item_after_isa`, `native_quoted_text`, `native_double_digits`,
//!   `load_long_item_name`, `native_untagged_object`, `native_large_integer`,
//!   `native_isa_end_object` and `source_text_key`; C's `native_roundtrip`
//!   and documents go through files, here through strings.
//!
//! C reads and writes files through SourceFile and SinkFile; these tests
//! read from strings but for `copy_yamlchan` and `native_encoding_roundtrip`,
//! which use files as C does.
//!
//! The expected dumps are the text the C library writes through a basic
//! Channel for a YamlChan in the same state.

use std::path::Path;

use starlink_ast::constants::{MAX_YAML_FRAME_AXES, MAX_YAML_SIMPLIFIED_VALUES};
use starlink_ast::error::ErrorCode;
use starlink_ast::frames::{BasicFrameBuilder, Frame, FrameRef, FrameSet, SpecFrame, StdOfRest};
use starlink_ast::keymap::KeyMap;
use starlink_ast::mappings::{Mapping, ZoomMap};
use starlink_ast::{AnyObject, Channel, FileSource, NativeChannel, YamlChan, YamlEncoding};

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

/// A YamlChan writes Mappings, Frames and FrameSets in the ASDF encoding,
/// where an Object that is not a Mapping is not written, and any Object in
/// the NATIVE encoding. `test_yamlchan_write` and `test_yamlchan_native`
/// compare what it writes with C.
#[test]
fn the_encoding_decides_which_objects_are_written() {
    let mut chan = YamlChan::with_string_sink();
    assert_eq!(chan.write(&AnyObject::YamlChan(Box::default())).unwrap(), 0);
    let frame = AnyObject::BasicFrame(BasicFrameBuilder::new(2).build().unwrap());
    assert_eq!(chan.write(&frame).unwrap(), 1);
    assert!(
        chan.into_string()
            .contains("frame: !<tag:stsci.edu:gwcs/frame2d-1.0.0>")
    );

    for (obj, class) in [
        (frame, "Frame"),
        (AnyObject::YamlChan(Box::default()), "YamlChan"),
    ] {
        let mut chan = YamlChan::with_string_sink();
        chan.set_yaml_encoding(YamlEncoding::Native);
        assert_eq!(chan.write(&obj).unwrap(), 1);
        let text = chan.into_string();
        assert!(
            text.starts_with(&format!(
                "%YAML 1.1\n%TAG ! tag:starlink.ac.uk:ast/\n---\n{class}: !{class}"
            )),
            "{text}"
        );
        assert!(text.ends_with("\n...\n"), "{text}");
    }
}

/// The start of an ASDF document, its directives and the top-level mapping.
const HEADER: &str = "%YAML 1.1\n%TAG ! tag:stsci.edu:asdf/\n--- !core/asdf-1.1.0\n";

/// A `wcs` of two steps named `name`: a 2-D pixel frame with the transform
/// `transform`, and an ICRS celestial frame with the units `units`.
fn sky_wcs(name: &str, transform: &str, units: &str) -> String {
    format!(
        "{HEADER}wcs: !<tag:stsci.edu:gwcs/wcs-1.4.0>
  name: {name}
  steps:
  - !<tag:stsci.edu:gwcs/step-1.3.0>
    frame: !<tag:stsci.edu:gwcs/frame2d-1.2.0>
      axes_names: [x, y]
      name: detector
    transform: {transform}
  - !<tag:stsci.edu:gwcs/step-1.3.0>
    frame: !<tag:stsci.edu:gwcs/celestial_frame-1.2.0>
      axis_physical_types: [pos.eq.ra, pos.eq.dec]
      reference_frame: !<tag:astropy.org:astropy/coordinates/frames/icrs-1.1.0>
        frame_attributes: {{}}
      unit: [{units}]
    transform: null
...
"
    )
}

/// The identity transform of two axes named `ident`.
const IDENTITY: &str = "!transform/identity-1.2.0 {n_dims: 2, name: ident}";

/// The FrameSet a YamlChan reads from `text`.
pub(super) fn read_frameset(chan: &mut YamlChan) -> starlink_ast::frames::FrameSet {
    match chan.read().expect("read").expect("an object") {
        AnyObject::FrameSet(fs) => fs,
        other => panic!("not a FrameSet: {other:?}"),
    }
}

/// The two scale factors of the Mapping from the base Frame to the current
/// one, found by transforming the unit vectors.
fn axis_scales(fs: &starlink_ast::frames::FrameSet) -> [f64; 2] {
    let (x, y) = fs.tran2(&[1.0, 0.0], &[0.0, 1.0], true).expect("transform");
    assert_eq!((x[1], y[0]), (0.0, 0.0));
    [x[0], y[1]]
}

#[test]
fn a_read_sets_an_unset_encoding() {
    let mut chan = YamlChan::from_string(&sky_wcs("''", IDENTITY, "deg, deg"));
    assert!(!chan.test_yaml_encoding());
    read_frameset(&mut chan);
    assert!(chan.test_yaml_encoding());
    assert_eq!(chan.yaml_encoding(), YamlEncoding::Asdf);
}

#[test]
fn preserve_name_selects_ident() {
    let text = sky_wcs("my wcs", IDENTITY, "deg, deg");
    let mut chan = YamlChan::from_string(&text);
    let fs = read_frameset(&mut chan);
    assert_eq!((Mapping::id(&fs), Mapping::ident(&fs)), ("my wcs", ""));

    let mut chan = YamlChan::from_string(&text);
    chan.set_preserve_name(true);
    let fs = read_frameset(&mut chan);
    assert_eq!((Mapping::id(&fs), Mapping::ident(&fs)), ("", "my wcs"));
}

/// An empty name sets the ID to a single space, as the C library's
/// attribute setting `ID=` does.
#[test]
fn an_empty_name_is_a_space() {
    let mut chan = YamlChan::from_string(&sky_wcs("''", IDENTITY, "deg, deg"));
    let fs = read_frameset(&mut chan);
    assert_eq!(Mapping::id(&fs), " ");
}

#[test]
fn a_document_with_no_known_tag_has_no_encoding() {
    let mut chan = YamlChan::from_string("a: b\n");
    let err = chan.read().unwrap_err();
    assert_eq!(err.code(), ErrorCode::Badat);
    assert_eq!(
        err.message(),
        "astSetYamlEncoding: Unknown YAML formatting system -1 supplied."
    );
    assert!(!chan.test_yaml_encoding());
}

#[test]
fn a_set_encoding_is_used_for_a_document_with_no_known_tag() {
    let mut chan = YamlChan::from_string("a: b\n");
    chan.set_yaml_encoding(YamlEncoding::Asdf);
    let err = chan.read().unwrap_err();
    assert_eq!(err.code(), ErrorCode::Notmp);
}

#[test]
fn a_native_read_passes_over_untagged_mappings() {
    let mut chan = YamlChan::from_string("a: {b: 1}\n");
    chan.set_yaml_encoding(YamlEncoding::Native);
    let err = chan.read().unwrap_err();
    assert_eq!(err.code(), ErrorCode::Notmp);
    assert_eq!(
        err.message(),
        "astRead(YamlChan): No suitable object was found in the supplied YAML text"
    );
}

#[test]
fn a_nested_wcs_is_not_found() {
    let text = format!(
        "{HEADER}outer:\n  inner:\n    wcs: !<tag:stsci.edu:gwcs/wcs-1.4.0>\n      name: x\n      steps: []\n"
    );
    let err = YamlChan::from_string(&text).read().unwrap_err();
    assert_eq!(err.code(), ErrorCode::Notmp);
}

#[test]
fn a_wcs_in_a_top_level_sequence_is_found() {
    let text = sky_wcs("''", IDENTITY, "deg, deg").replacen(
        "wcs: !<tag:stsci.edu:gwcs/wcs-1.4.0>\n  name",
        "wcs:\n- !<tag:stsci.edu:gwcs/wcs-1.4.0>\n  name",
        1,
    );
    let mut chan = YamlChan::from_string(&text);
    let fs = read_frameset(&mut chan);
    assert_eq!(fs.nframe(), 2);
}

/// Read `text`, which ends with the `wcs` of [`sky_wcs`], and check that the
/// read finds the `wcs` within `limit`.
fn reads_within(text: &str, limit: std::time::Duration) {
    let start = std::time::Instant::now();
    let fs = read_frameset(&mut YamlChan::from_string(text));
    let elapsed = start.elapsed();
    assert_eq!(fs.nframe(), 2);
    assert!(
        elapsed < limit,
        "the read took {elapsed:?}, more than {limit:?}"
    );
}

/// The time the reads of large documents are given, many times what an
/// unoptimized build needs for a read whose work grows linearly with the
/// document, and far less than one whose work grows as its square needs.
const LARGE_READ_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

/// A document with 20,000 top-level keys before its `wcs` reads in time
/// proportional to its length.
#[test]
fn many_top_level_keys_read_quickly() {
    let wcs = sky_wcs("''", IDENTITY, "deg, deg");
    let body = wcs.strip_prefix(HEADER).expect("the header");
    let keys: String = (0..20_000).map(|i| format!("k{i}: {i}\n")).collect();
    reads_within(&format!("{HEADER}{keys}{body}"), LARGE_READ_LIMIT);
}

/// A document with 20,000 anchors, each on a top-level key before its
/// `wcs`, reads in time proportional to its length.
#[test]
fn many_anchors_read_quickly() {
    let wcs = sky_wcs("''", IDENTITY, "deg, deg");
    let body = wcs.strip_prefix(HEADER).expect("the header");
    let keys: String = (0..20_000).map(|i| format!("k{i}: &a{i} {i}\n")).collect();
    reads_within(&format!("{HEADER}{keys}{body}"), LARGE_READ_LIMIT);
}

/// The text of [`sky_wcs`] with its directives `HEADER` replaced by
/// `header`.
fn with_header(header: &str) -> String {
    let wcs = sky_wcs("''", IDENTITY, "deg, deg");
    format!("{header}{}", wcs.strip_prefix(HEADER).expect("the header"))
}

/// The error code the read of `text` gives, or `None` if it reads a
/// FrameSet.
fn read_code(text: &str) -> Option<ErrorCode> {
    match YamlChan::from_string(text).read() {
        Ok(Some(AnyObject::FrameSet(_))) => None,
        Ok(other) => panic!("not a FrameSet: {other:?}"),
        Err(err) => Some(err.code()),
    }
}

/// The YAML parser the port uses accepts some text that libyaml, which the C
/// library uses, refuses, and refuses some that libyaml accepts; each case
/// here holds the port's side, with C's result in a comment (PLAN.md
/// section 6).
#[test]
fn parser_acceptance_differs_from_c() {
    // An unknown directive: C refuses each with AST__LYAML.
    assert_eq!(
        read_code(&with_header(&format!("%YML 1.1\n{HEADER}"))),
        None
    );
    assert_eq!(
        read_code(&with_header(&format!("%TTAG ! tag:x:\n{HEADER}"))),
        None
    );
    // A YAML version of 0.0: C refuses it with AST__LYAML.
    assert_eq!(
        read_code(&with_header(&HEADER.replace("%YAML 1.1", "%YAML 0.0"))),
        None
    );
    // `>` as an element of a flow sequence: C refuses it with AST__LYAML.
    let text = sky_wcs("''", IDENTITY, "deg, deg").replacen(
        "axes_names: [x, y]",
        "axes_names: [x, y]\n      extra: [a, >, b]",
        1,
    );
    assert_eq!(read_code(&text), None);
    // An anchor followed directly by a colon on a value: C refuses it with
    // AST__LYAML.
    let text = sky_wcs("''", IDENTITY, "deg, deg").replacen("wcs: !<", "k: &a1: 5\nwcs: !<", 1);
    assert_eq!(read_code(&text), None);
    // The same on a top-level key: C reads the document, and the port's
    // parser does not find the top-level mapping.
    let text = sky_wcs("''", IDENTITY, "deg, deg").replacen("wcs: !<", "&a1: 5\nwcs: !<", 1);
    let err = YamlChan::from_string(&text).read().unwrap_err();
    assert_eq!(err.code(), ErrorCode::Yaml);
    assert_eq!(
        err.message(),
        "astRead(YamlChan): Cannot interpret the supplied YAML text: expected a \
         mapping-start event."
    );
    // A mapping before the directives: C reads it as a document of its own
    // and refuses what follows with AST__YAML ("expected a stream-end
    // event"); the port's parser refuses the directive that follows it with
    // AST__LYAML.
    assert_eq!(
        read_code(&with_header(&format!("a: [1, 2]\n{HEADER}"))),
        Some(ErrorCode::Lyaml)
    );
}

/// The document of the corpus row `binary-trailer`, read through a file,
/// whose reader stops at the line ending the YAML, gives what the same
/// lines read from memory give.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn binary_trailer_through_a_file_source() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/yaml/binary-trailer.asdf");
    let mut chan = YamlChan::new();
    chan.set_source(Box::new(FileSource::open(&path).expect("the fixture")));
    let from_file = chan.read();

    let bytes = std::fs::read(&path).expect("the fixture");
    let yaml_end = bytes
        .windows(5)
        .position(|w| w == b"\n...\n")
        .expect("the end of the YAML")
        + 5;
    let text = String::from_utf8(bytes[..yaml_end].to_vec()).expect("YAML text");
    let from_memory = YamlChan::from_string(&text).read();

    match (from_file, from_memory) {
        (Ok(Some(a)), Ok(Some(b))) => assert_eq!(dump(&a), dump(&b)),
        (Err(a), Err(b)) => {
            assert_eq!((a.code(), a.message()), (b.code(), b.message()));
        }
        (a, b) => panic!("from a file: {a:?}\nfrom memory: {b:?}"),
    }
}

/// A file whose YAML holds a byte that is not UTF-8 is read with U+FFFD in
/// place of the byte, as a [`FileSource`] gives the line: where the result
/// is still YAML it reads, the value holding the replacement, and where it is
/// not it is refused with `AST__LYAML`.
///
/// The C library refuses both files with `AST__LYAML`, its YAML parser
/// reporting "invalid leading UTF-8 octet"; the port's source cannot tell
/// its reader that bytes were replaced (PLAN.md section 6).
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn a_byte_that_is_not_utf8_in_the_yaml_of_a_file_is_replaced() {
    let doc = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/yaml/concatenate.asdf"),
    )
    .expect("the fixture");
    let line = b"      axis_physical_types: ['custom:u', 'custom:v']";
    let at = doc
        .windows(line.len())
        .position(|w| w == line)
        .expect("the physical types of the last frame")
        + line.len();
    let read = |name: &str, offset: usize| {
        let mut bad = doc.clone();
        // 0x82 cannot start a UTF-8 sequence.
        bad[at - offset] = 0x82;
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        std::fs::write(&path, &bad).expect("the file");
        YamlChan::from_file(&path).expect("the file").read()
    };

    // The `u` of `custom:v`, in a quoted scalar: the label holds U+FFFD.
    let obj = read("not-utf8-scalar.asdf", 9)
        .expect("read")
        .expect("an object");
    assert!(dump(&obj).contains("\"c\u{fffd}stom:v\""), "{}", dump(&obj));

    // The quote closing `'custom:v'`: the scalar runs on, and the YAML ends
    // inside it.
    let err = read("not-utf8-syntax.asdf", 2).unwrap_err();
    assert_eq!(err.code(), ErrorCode::Lyaml, "{}", err.message());
}

/// An axis in arc-seconds is scaled as one in arc-minutes, as in the C
/// library.
#[test]
fn arcsec_is_scaled_as_arcmin() {
    let mut chan = YamlChan::from_string(&sky_wcs("''", IDENTITY, "arcsec, arcmin"));
    let fs = read_frameset(&mut chan);
    let [a, b] = axis_scales(&fs);
    let arcmin = std::f64::consts::PI / 180.0 / 60.0;
    assert_eq!(a, arcmin);
    assert_eq!(b, arcmin);
}

#[test]
fn degrees_are_scaled_to_radians() {
    let mut chan = YamlChan::from_string(&sky_wcs("''", IDENTITY, "deg, deg"));
    let fs = read_frameset(&mut chan);
    let deg = std::f64::consts::PI / 180.0;
    assert_eq!(axis_scales(&fs), [deg, deg]);
}

#[test]
fn radians_on_both_axes_need_no_scaling() {
    let mut chan = YamlChan::from_string(&sky_wcs("''", IDENTITY, "rad, rad"));
    let fs = read_frameset(&mut chan);
    assert_eq!(axis_scales(&fs), [1.0, 1.0]);
}

/// The C library scales a radian axis beside a scaled one by a factor it
/// never sets; the port refuses the document.
#[test]
fn radians_beside_a_scaled_unit_are_refused() {
    for (units, axis) in [("rad, deg", 1), ("deg, rad", 2)] {
        let err = YamlChan::from_string(&sky_wcs("''", IDENTITY, units))
            .read()
            .unwrap_err();
        assert_eq!(err.code(), ErrorCode::Basdf, "{units}");
        assert_eq!(
            err.message(),
            format!(
                "astRead(YamlChan): The supplied ASDF celestial_frame uses unit 'rad' on axis \
                 {axis} and a scaled unit on the other, which this port does not read."
            )
        );
    }
}

#[test]
fn an_unknown_unit_is_refused() {
    let err = YamlChan::from_string(&sky_wcs("''", IDENTITY, "deg, mas"))
        .read()
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::Basdf);
    assert_eq!(
        err.message(),
        "astRead(YamlChan): The supplied ASDF celestial_frame uses unsupported unit 'mas' on \
         axis 2."
    );
    assert_eq!(
        err.context(),
        [
            "Error occurred when reading an ASDF 'celestial_frame' object.",
            "Error occurred when reading an ASDF 'frame' object.",
            "Error occurred when reading an ASDF 'step' object.",
            "Error occurred when reading an ASDF 'wcs' object.",
        ]
    );
}

#[test]
fn swapped_axis_types_permute_the_axes() {
    let text = sky_wcs("''", IDENTITY, "deg, deg")
        .replace("[pos.eq.ra, pos.eq.dec]", "[pos.eq.dec, pos.eq.ra]");
    let mut chan = YamlChan::from_string(&text);
    let fs = read_frameset(&mut chan);
    assert_eq!(fs.label(1).unwrap(), "Declination");
}

#[test]
fn a_final_step_with_a_transform_is_refused() {
    let text = sky_wcs("last", IDENTITY, "deg, deg")
        .replace("transform: null", &format!("transform: {IDENTITY}"));
    let err = YamlChan::from_string(&text).read().unwrap_err();
    assert_eq!(err.code(), ErrorCode::Basdf);
    assert_eq!(
        err.message(),
        "astRead(YamlChan): The final step in ASDF 'wcs' object named 'last' contained an \
         unrequired mapping."
    );
}

/// A name is kept whole, commas and `=` included, as the ID or, with
/// PreserveName set, the Ident.
#[test]
fn a_name_with_commas_and_equals_signs_is_kept_whole() {
    for name in ["a=b,Title=t", "a, b c", "a=b c", " x,y "] {
        let text = sky_wcs(&format!("'{name}'"), IDENTITY, "deg, deg");
        let fs = read_frameset(&mut YamlChan::from_string(&text));
        assert_eq!(
            (Mapping::id(&fs), Mapping::ident(&fs)),
            (name, ""),
            "{name}"
        );
        let mut chan = YamlChan::from_string(&text);
        chan.set_preserve_name(true);
        let fs = read_frameset(&mut chan);
        assert_eq!(
            (Mapping::id(&fs), Mapping::ident(&fs)),
            ("", name),
            "{name}"
        );
    }
}

/// A name changes as an attribute setting changes its value: a double quote
/// that is its first character other than white space is dropped, with
/// white space and one double quote at its end, and a carriage return
/// becomes a comma, as in the C library.
/// A comma, unlike a carriage return, ends the leading white space, so a
/// double quote after it is kept.
#[test]
fn a_name_is_read_as_an_attribute_setting_reads_it() {
    for (yaml, id) in [
        (r#"'  "q"  '"#, "  q"),
        (r#""a\rb""#, "a,b"),
        (r#"',"x"'"#, r#","x""#),
        (r#"'"x",'"#, r#"x","#),
        (r#"'a,"b"'"#, r#"a,"b""#),
        (r#"'a, "b" '"#, r#"a, "b" "#),
        (r#""\"x\"\r""#, r#"x","#),
        (r#""\",x\"""#, ",x"),
    ] {
        let text = sky_wcs(yaml, IDENTITY, "deg, deg");
        let fs = read_frameset(&mut YamlChan::from_string(&text));
        assert_eq!(Mapping::id(&fs), id, "{yaml}");
    }
}

/// A newline in a name ends the setting of the ID; the C library applies
/// the text after it as another attribute setting, which the port refuses.
#[test]
fn a_name_with_a_newline_starting_another_setting_is_refused() {
    let err = YamlChan::from_string(&sky_wcs(r#""a\nTitle=t""#, IDENTITY, "deg, deg"))
        .read()
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::Inter);
    assert_eq!(
        err.message(),
        "astRead(YamlChan): The name 'a\nTitle=t' of an ASDF 'wcs' object gives the attribute \
         setting 'title=t', which this port does not apply."
    );
}

/// A time whose class test fails is reported, as in the C library, with
/// that failure's message under `AST__BYAML`, followed by the time reader's
/// own error naming the class as a null string.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn a_time_of_an_unsupported_version_ends_as_a_time_error() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/yaml/frame-fk4.asdf");
    let text = std::fs::read_to_string(path)
        .expect("the fixture")
        .replace("equinox: !time/time-1.1.0", "equinox: !time/time-2.0.0");
    let err = YamlChan::from_string(&text).read().unwrap_err();
    assert_eq!(err.code(), ErrorCode::Byaml);
    assert_eq!(
        err.message(),
        "astRead(YamlChan): ASDF class (asdf/time/time-2.0.0) unsupported major version number \
         2 (should be 1)."
    );
    assert_eq!(
        err.context(),
        [
            "astRead(YamlChan): Expected KeyMap to hold a time but got a (null)",
            "Error occurred when reading an ASDF 'base_frame' object.",
            "Error occurred when reading an ASDF 'celestial_frame' object.",
            "Error occurred when reading an ASDF 'frame' object.",
            "Error occurred when reading an ASDF 'step' object.",
            "Error occurred when reading an ASDF 'wcs' object.",
        ]
    );
}

/// The directory of the ASDF documents the C library has read, each beside
/// what it gave; its `README.md` describes them.
fn read_oracle_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/yamlchan_read_oracle")
}

/// The dump of the FrameSet a YamlChan reads from the document
/// `yamlchan_read_oracle/step_shape/<name>.asdf`, and the C library's dump
/// of it, `<name>.native`, captured on macOS aarch64 from the reference
/// build.
///
/// Each document has a celestial frame on a step that is not the last, so
/// the step's Mapping joins the inverse of the frame's unit scaling to the
/// step's transform, the shape C builds with a shared, re-inverted Mapping.
fn step_shape(name: &str) -> (String, String) {
    let dir = read_oracle_dir().join("step_shape");
    let text = std::fs::read_to_string(dir.join(format!("{name}.asdf"))).expect("the document");
    let want = std::fs::read_to_string(dir.join(format!("{name}.native"))).expect("the dump");
    let fs = read_frameset(&mut YamlChan::from_string(&text));
    (dump(&AnyObject::FrameSet(fs)), want)
}

/// Whether dumps are compared byte for byte: on macOS aarch64, where the C
/// dumps were captured.
const BYTE_EXACT: bool = cfg!(all(target_os = "macos", target_arch = "aarch64"));

/// Whether the dump `got` is the C dump `want`: byte for byte on macOS
/// aarch64, where it was captured, and elsewhere with numbers by `astEQUAL`.
pub(super) fn same_dump(got: &str, want: &str) -> bool {
    if BYTE_EXACT {
        return got == want;
    }
    let got: Vec<&str> = got.split('\n').collect();
    let want: Vec<&str> = want.split('\n').collect();
    got.len() == want.len()
        && got
            .iter()
            .zip(&want)
            .all(|(g, w)| g == w || super::common::line_tokens_astequal(g, w))
}

#[test]
fn a_celestial_frame_before_an_identity_step_matches_c() {
    let (got, want) = step_shape("mid-celestial-identity");
    assert!(
        same_dump(&got, &want),
        "--- got\n{got}\n--- expected\n{want}"
    );
}

#[test]
fn a_celestial_frame_before_concatenated_shifts_matches_c() {
    let (got, want) = step_shape("mid-celestial-shift2");
    assert!(
        same_dump(&got, &want),
        "--- got\n{got}\n--- expected\n{want}"
    );
}

#[test]
fn a_celestial_frame_before_concatenated_polynomials_matches_c() {
    let (got, want) = step_shape("mid-celestial-poly2");
    assert!(
        same_dump(&got, &want),
        "--- got\n{got}\n--- expected\n{want}"
    );
}

#[test]
fn a_celestial_frame_before_a_remap_matches_c() {
    let (got, want) = step_shape("mid-celestial-remap");
    assert!(
        same_dump(&got, &want),
        "--- got\n{got}\n--- expected\n{want}"
    );
}

/// `test_read_constant_dimensions`: a constant's `dimensions`, the number
/// of inputs of the PermMap it is read as, is read when it is 1 and refused
/// when it is 0, negative, one more than a Mapping may have or a thousand
/// million.
#[test]
fn read_constant_dimensions() {
    for dims in ["1", "0", "-1", "65537", "1000000000"] {
        let text = format!(
            "{HEADER}wcs: !<tag:stsci.edu:gwcs/wcs-1.4.0>
  name: ''
  steps:
  - !<tag:stsci.edu:gwcs/step-1.3.0>
    frame: !<tag:stsci.edu:gwcs/frame-1.2.0>
      axes_names: [x]
      name: pixel
    transform: !transform/constant-1.4.0
      dimensions: {dims}
      value: 2.5
  - !<tag:stsci.edu:gwcs/step-1.3.0>
    frame: !<tag:stsci.edu:gwcs/frame-1.2.0>
      axes_names: [y]
      name: world
    transform: null
...
"
        );
        let result = YamlChan::from_string(&text).read();
        if dims == "1" {
            let obj = result.unwrap().expect("the document holds a wcs");
            assert!(matches!(obj, AnyObject::FrameSet(_)));
            continue;
        }
        let err = result.unwrap_err();
        assert_eq!(err.code(), ErrorCode::Byaml, "{dims}: {err}");
        assert_eq!(
            err.message(),
            format!(
                "astRead(YamlChan): Property 'dimensions' in a \
                 'asdf/transform/constant-1.4.0' holds {dims}, which is not a number of \
                 inputs from 1 to 65536."
            )
        );
    }
}

/// The directory of the documents that reach the branches of the transform
/// readers the YAML corpus does not, each beside what the C library gives
/// for it: `<name>.native`, the dump of the Object read, or `<name>.error`,
/// the C name of the error code and then each message, one to a line.
fn reader_branches_dir() -> std::path::PathBuf {
    read_oracle_dir().join("reader_branches")
}

/// What the port gives for `doc`, in the form of its expectation file.
fn reader_branch_result(doc: &Path) -> (String, String) {
    let text = std::fs::read_to_string(doc).expect("the document");
    match YamlChan::from_string(&text).read() {
        Ok(Some(obj)) => ("native".to_string(), dump(&obj)),
        Ok(None) => ("error".to_string(), "NULL\n".to_string()),
        Err(err) => {
            let mut got = format!("{}\n{}\n", super::common::c_name(err.code()), err.message());
            for line in err.context() {
                got.push_str(line);
                got.push('\n');
            }
            ("error".to_string(), got)
        }
    }
}

/// The reader-branch documents whose result differs from C's in the last
/// bit, each with the PLAN.md row that records the difference.
///
/// They are excluded only on macOS aarch64, where dumps are compared byte
/// for byte; elsewhere `astEQUAL` admits the difference.
const READER_BRANCHES_EXCLUDED: &[(&str, &str)] = &[(
    "rotate3d-phi-zero",
    "PLAN.md §2, the rotation MatrixMap a FitsChan reads for CRVAL1 = 0, CRVAL2 = -72.05 and \
     LONPOLE = 180 has an inverse that differs from C's in the last bit",
)];

/// The documents of the reader-branch directory, in order.
fn reader_branch_docs() -> Vec<std::path::PathBuf> {
    let mut docs: Vec<_> = std::fs::read_dir(reader_branches_dir())
        .expect("the fixture directory")
        .map(|e| e.expect("an entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "asdf"))
        .collect();
    docs.sort();
    assert!(!docs.is_empty());
    docs
}

/// Compare what the port reads from `doc` with its expectation, giving
/// what differs.
fn compare_reader_branch(doc: &Path) -> Result<(), String> {
    let (kind, got) = reader_branch_result(doc);
    let name = doc.file_stem().unwrap().to_string_lossy();
    let want = std::fs::read_to_string(doc.with_extension(&kind));
    let same = match &want {
        Ok(want) if kind == "native" => same_dump(&got, want),
        Ok(want) => &got == want,
        Err(_) => false,
    };
    if same {
        Ok(())
    } else {
        Err(format!(
            "{name}: --- got ({kind})\n{got}--- expected\n{}",
            want.unwrap_or_else(|_| format!("no {name}.{kind}\n"))
        ))
    }
}

fn reader_branch_excluded(doc: &Path) -> bool {
    if !BYTE_EXACT {
        return false;
    }
    let name = doc.file_stem().unwrap().to_string_lossy();
    READER_BRANCHES_EXCLUDED.iter().any(|(n, _)| *n == name)
}

#[test]
fn reader_branches_match_c() {
    let failures: Vec<String> = reader_branch_docs()
        .iter()
        .filter(|doc| !reader_branch_excluded(doc))
        .filter_map(|doc| compare_reader_branch(doc).err())
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Each document of the reader-branch directory has exactly one
/// expectation, and each expectation a document; nothing else is there.
#[test]
fn reader_branches_have_their_files() {
    let mut problems = Vec::new();
    for entry in std::fs::read_dir(reader_branches_dir()).expect("the fixture directory") {
        let path = entry.expect("an entry").path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        match path.extension().and_then(|e| e.to_str()) {
            Some("asdf") => {
                let native = path.with_extension("native").exists();
                let error = path.with_extension("error").exists();
                if native == error {
                    problems.push(format!("{name}: needs exactly one of .native and .error"));
                }
            }
            Some("native" | "error") => {
                if !path.with_extension("asdf").exists() {
                    problems.push(format!("{name}: no document"));
                }
            }
            _ => problems.push(format!("{name}: not a document or an expectation")),
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Each excluded document is in the directory and, where dumps are
/// compared byte for byte, still differs from C.
#[test]
fn excluded_reader_branches_still_differ() {
    for (name, reason) in READER_BRANCHES_EXCLUDED {
        let doc = reader_branches_dir().join(format!("{name}.asdf"));
        assert!(doc.exists(), "{name}: no document");
        assert!(
            !BYTE_EXACT || compare_reader_branch(&doc).is_err(),
            "{name} now matches C; remove it from READER_BRANCHES_EXCLUDED ({reason})"
        );
    }
}

/// The FrameSet a YamlChan reads from `fixtures/programs/testyamlchan/<name>`.
pub(super) fn read_program_fixture(name: &str) -> starlink_ast::frames::FrameSet {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/programs/testyamlchan")
        .join(name);
    let text = std::fs::read_to_string(path).expect("the fixture");
    read_frameset(&mut YamlChan::from_string(&text))
}

/// `test_jyear_equinox`: an equinox given as the number 2000.0 with the format
/// `jyear` is J2000.0.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn jyear_equinox() {
    let fs = read_program_fixture("fk5_jyear_equinox.asdf");
    let current = fs.frame(FrameRef::Current).expect("the current Frame");
    let sky = current
        .as_any()
        .downcast_ref::<starlink_ast::frames::SkyFrame>()
        .expect("a SkyFrame");
    assert!(
        (sky.equinox_mjd() - 51544.5).abs() <= 4.0e-4,
        "{}",
        sky.equinox_mjd()
    );
}

/// `test_ortho_polynomial_basis`: an `ortho_polynomial` of the Chebyshev
/// basis is read, and one of another basis refused. The fixtures differ only
/// in `polynomial_type`; at 0.3 the value is 9.18 for `chebyshev`, and would
/// be 9.635 for `legendre`.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn ortho_polynomial_basis() {
    let fs = read_program_fixture("ortho_chebyshev.asdf");
    let pts = starlink_ast::coords::PointSet::from_columns(&[&[0.3], &[0.0]]).expect("points");
    let got = fs.transform(&pts, true).expect("transform").axis(0)[0];
    assert!((got - 9.18).abs() <= 1.0e-10, "{got}");

    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/programs/testyamlchan/ortho_legendre.asdf");
    let text = std::fs::read_to_string(path).expect("the fixture");
    let err = YamlChan::from_string(&text).read().expect_err("a refusal");
    assert_eq!(err.code(), ErrorCode::Byaml);
    assert!(
        err.message().contains("The 'legendre' polynomial_type"),
        "{}",
        err.message()
    );
}

/// `test_ndarray_1_2`: an inline `core/ndarray-1.2.0` is read.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn ndarray_1_2() {
    let fs = read_program_fixture("ndarray_1_2.asdf");
    let (x, y) = fs.tran2(&[1.0, 1.0], &[1.0, 2.0], true).expect("transform");
    for (got, want) in x.iter().chain(&y).zip([7.0, 7.0, 10.0, 13.0]) {
        assert!((got - want).abs() <= 1.0e-10, "{x:?} {y:?}");
    }
}

/// A Cartesian `rotate_sequence_3d` of 90 degrees about x.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn rotate_sequence_3d_roundtrip() {
    let fs = read_program_fixture("rotate_seq3d_cartesian.asdf");
    let pts = starlink_ast::coords::PointSet::from_columns(&[
        &[1.0, 0.0, 0.0],
        &[0.0, 1.0, 0.0],
        &[0.0, 0.0, 1.0],
    ])
    .expect("points");
    let out = fs.transform(&pts, true).expect("transform");
    let expected = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]];
    for (axis, want) in expected.iter().enumerate() {
        for (got, want) in out.axis(axis).iter().zip(want) {
            assert!((got - want).abs() <= 1.0e-10, "axis {axis}: {got} {want}");
        }
    }
}

/// An equinox given as a time with the value J2010.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn time_equinox() {
    let fs = read_program_fixture("time_equinox.asdf");
    let sky = fs
        .current()
        .as_any()
        .downcast_ref::<starlink_ast::frames::SkyFrame>()
        .expect("a SkyFrame");
    assert_eq!(sky.system(), starlink_ast::frames::SkySystem::Fk5);
    let equinox = sky.equinox_year();
    assert!((equinox - 2010.0).abs() <= 0.01, "{equinox}");
}

/// An affine whose matrix and translation are quantities, then a rotate2d
/// of 90 degrees whose angle is a quantity.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn quantity() {
    let fs = read_program_fixture("quantity.asdf");
    let (x, y) = fs.tran2(&[1.0], &[0.0], true).expect("transform");
    assert!((x[0] - 49.2).abs() <= 1.0e-9, "{}", x[0]);
    assert!((y[0] - 100.6).abs() <= 1.0e-9, "{}", y[0]);
}

/// A constant of 2.5, then `2x + 1`, then a factor of 3.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn transforms_1d() {
    let fs = read_program_fixture("transforms_1d.asdf");
    let out = fs.tran1(&[7.0], true).expect("transform");
    assert!((out[0] - 18.0).abs() <= 1.0e-9, "{}", out[0]);
}

/// A rotation of 30 degrees with its first input fixed at 1.5, then
/// `a + 2b + 3`.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn transforms_2d() {
    let (s, c) = 30.0_f64.to_radians().sin_cos();
    let a = 1.5 * c - s;
    let b = 1.5 * s + c;
    let expected = a + 2.0 * b + 3.0;
    let fs = read_program_fixture("transforms_2d.asdf");
    let out = fs.tran1(&[1.0], true).expect("transform");
    assert!((out[0] - expected).abs() <= 1.0e-8, "{} {expected}", out[0]);
}

/// The positions `imaging_wcs.asdf` gives for six pixel positions, as
/// `check_imaging_wcs` in the C test checks them.
pub(super) fn check_imaging_wcs(fs: &starlink_ast::frames::FrameSet) {
    let xin = [-0.25, -2.0, -1.0, 0.1, 1.5, 1.0];
    let yin = [0.0, 0.0, -2.5, -0.2, 2.5, 2.5];
    let xwant = [
        0.0964300052,
        0.0964301088,
        0.0964301532,
        0.0964299927,
        0.0964297983,
        0.0964298276,
    ];
    let ywant = [
        -1.2575438634,
        -1.25754399404,
        -1.25754387354,
        -1.25754383357,
        -1.25754377796,
        -1.25754381562,
    ];
    let (x, y) = fs.tran2(&xin, &yin, true).expect("transform");
    for i in 0..6 {
        assert!(
            (x[i] - xwant[i]).abs() <= 1.0e-10,
            "x[{i}]: {} {}",
            x[i],
            xwant[i]
        );
        assert!(
            (y[i] - ywant[i]).abs() <= 1.0e-10,
            "y[{i}]: {} {}",
            y[i],
            ywant[i]
        );
    }
}

/// A gwcs imaging WCS: a pixel shift, an affine with an explicit inverse,
/// a gnomonic projection and a rotate3d, with the inverse given as its own
/// compose.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn imaging_wcs() {
    check_imaging_wcs(&read_program_fixture("imaging_wcs.asdf"));
}

/// The document the C test writes its ASDF header from reads.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn asdf_header() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/programs/testyamlchan/imaging_wcs.asdf");
    let text = std::fs::read_to_string(path).expect("the fixture");
    assert!(YamlChan::from_string(&text).read().expect("read").is_some());
}

/// A document the YAML parser refuses fails with `AST__LYAML` and a message
/// that starts with the line naming the parser, followed by the parser's
/// own text.
///
/// C reads the document from a file through SourceFile and compares the
/// whole message, whose second line is libyaml's; the port reads it from
/// memory and checks the code and the first line, its parser being another.
#[test]
fn parser_error() {
    let err = YamlChan::from_string("%YAML 1.1\n---\nkey: [unclosed bracket\n")
        .read()
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::Lyaml, "{}", err.message());
    assert!(
        err.message()
            .starts_with("astRead(YamlChan): saphyr parse error:\n"),
        "{}",
        err.message()
    );
}

/// An ndarray with no `data` entry is reported as missing its data, not as
/// an ndarray of the wrong type.
#[test]
fn ndarray_without_data() {
    let text = "#ASDF 1.0.0
%YAML 1.1
%TAG ! tag:stsci.edu:asdf/
--- !core/asdf-1.1.0
wcs: !<tag:stsci.edu:gwcs/wcs-1.0.0>
  name: ''
  steps:
  - !<tag:stsci.edu:gwcs/step-1.0.0>
    frame: !<tag:stsci.edu:gwcs/frame-1.0.0>
      name: pixel
    transform: !transform/ortho_polynomial-1.0.0
      polynomial_type: chebyshev
      coefficients: !core/ndarray-1.0.0
        datatype: float64
        shape: [4]
      domain:
      - [0.0, 10.0]
  - !<tag:stsci.edu:gwcs/step-1.0.0>
    frame: !<tag:stsci.edu:gwcs/frame-1.0.0>
      name: world
...
";
    let err = YamlChan::from_string(text).read().unwrap_err();
    let mut messages = vec![err.message().to_string()];
    messages.extend(err.context().iter().map(|m| m.to_string()));
    let all = messages.join("\n");
    assert!(all.contains("has no 'data' entry"), "{all}");
    assert!(!all.contains("Expected type"), "{all}");
}

/// The positions `fitswcs_imaging.asdf` gives for six pixel positions, as
/// `check_fitswcs_imaging` in the C test checks them, in radians, the
/// longitude compared modulo a full turn.
pub(super) fn check_fitswcs_imaging(fs: &starlink_ast::frames::FrameSet) {
    let xin = [0.0, 100.0, 2499.5, 1234.5, 4000.0, 4999.0];
    let yin = [0.0, 4000.0, 2499.5, 678.25, 1000.0, 4999.0];
    let lon = [
        4.704472459148153,
        4.704519279767015,
        4.706098502804541,
        4.705277294315075,
        4.707086403913128,
        4.707729398611457,
    ];
    let lat = [
        1.1511598141523738,
        1.1522259402330988,
        1.1518302230206918,
        1.151342819228696,
        1.1514327418783765,
        1.1524996269399377,
    ];
    let ang_diff = |a: f64, b: f64| {
        let twopi = 2.0 * std::f64::consts::PI;
        let mut d = a - b;
        while d > twopi / 2.0 {
            d -= twopi;
        }
        while d <= -twopi / 2.0 {
            d += twopi;
        }
        d
    };
    let (x, y) = fs.tran2(&xin, &yin, true).expect("transform");
    for i in 0..6 {
        assert!(
            ang_diff(x[i], lon[i]).abs() <= 1.0e-9,
            "lon[{i}]: {} {}",
            x[i],
            lon[i]
        );
        assert!(
            (y[i] - lat[i]).abs() <= 1.0e-9,
            "lat[{i}]: {} {}",
            y[i],
            lat[i]
        );
    }
}

/// A gwcs `fitswcs_imaging` transform.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn fitswcs_imaging() {
    check_fitswcs_imaging(&read_program_fixture("fitswcs_imaging.asdf"));
}

/// What a YamlChan reads from the document
/// `yamlchan_read_oracle/c_written/<name>.asdf`, which the C library wrote
/// for a FrameSet the C test builds by hand.
struct CWritten {
    /// The document.
    text: String,
    /// The FrameSet read.
    fs: starlink_ast::frames::FrameSet,
    /// Its Native dump.
    got: String,
    /// The C library's dump of what it reads from the document,
    /// `<name>.native`.
    want: String,
}

fn c_written(name: &str) -> CWritten {
    let dir = read_oracle_dir().join("c_written");
    let text = std::fs::read_to_string(dir.join(format!("{name}.asdf"))).expect("the document");
    let want = std::fs::read_to_string(dir.join(format!("{name}.native"))).expect("the dump");
    let obj = AnyObject::FrameSet(read_frameset(&mut YamlChan::from_string(&text)));
    // Dumped before the FrameSet is taken out, since a copy has no ID.
    let got = dump(&obj);
    let AnyObject::FrameSet(fs) = obj else {
        unreachable!("read as a FrameSet")
    };
    CWritten {
        text,
        fs,
        got,
        want,
    }
}

/// The chain of Mappings of the same form as a `fitswcs_imaging` (shift by
/// -crpix, the pc matrix, the cdelt scale, a TAN projection and the native
/// to celestial rotation) that the C test builds by hand with the
/// parameters of `fitswcs_imaging.asdf`, in a FrameSet from pixel to ICRS
/// coordinates.
pub(super) fn fitswcs_imaging_chain() -> starlink_ast::frames::FrameSet {
    use ndarray::Array2;
    use starlink_ast::frames::{BasicFrameBuilder, FrameSet, SkyFrame, SkySystem};
    use starlink_ast::mappings::{
        CmpMap, Composition, DynMapping, MatrixMap, ShiftMap, SphMap, WcsMap, WcsProjection,
        ZoomMap,
    };
    let dd2r = std::f64::consts::PI / 180.0;
    let cdelt = [1.5277777777777777e-05, 1.5277777777777777e-05];
    let crval = [270.0_f64, 64.6023730065];
    let negcrpix = vec![-12099.5, 88700.5];
    let pc = [1.0, 0.0, -0.0, 1.0];

    // The native to celestial rotation for a native longitude of the
    // celestial pole of 180 degrees is Rz(crval[0]) * Ry(90 - crval[1]),
    // acting on unit Cartesian vectors.
    let (sa, ca) = (crval[0] * dd2r).sin_cos();
    let (sd, cd) = (crval[1] * dd2r).sin_cos();
    let rot = [ca * sd, -sa, ca * cd, sa * sd, ca, sa * cd, -cd, 0.0, sd];

    let mut tan = WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap();
    tan.invert();
    let mut sphinv = SphMap::new();
    sphinv.invert();
    let parts: Vec<DynMapping> = vec![
        Box::new(ShiftMap::new(negcrpix).unwrap()),
        Box::new(MatrixMap::new(Array2::from_shape_vec((2, 2), pc.to_vec()).unwrap()).unwrap()),
        Box::new(MatrixMap::diagonal(2, 2, &cdelt).unwrap()),
        Box::new(ZoomMap::new(2, dd2r).unwrap()),
        Box::new(tan),
        Box::new(sphinv),
        Box::new(MatrixMap::new(Array2::from_shape_vec((3, 3), rot.to_vec()).unwrap()).unwrap()),
        Box::new(SphMap::new()),
    ];
    let map = parts
        .into_iter()
        .reduce(|a, b| Box::new(CmpMap::new(a, b, Composition::Series).unwrap()))
        .unwrap();

    let pix = BasicFrameBuilder::new(2).domain("PIXEL").build().unwrap();
    let mut fs = FrameSet::new(Box::new(pix));
    fs.add_frame(
        starlink_ast::frames::FrameRef::Base,
        map,
        Box::new(SkyFrame::new(SkySystem::Icrs)),
    )
    .unwrap();
    fs
}

/// The hand-built chain gives the positions `fitswcs_imaging.asdf` gives;
/// the ASDF document the C library writes for it is not a
/// `fitswcs_imaging`, and reads back to what C reads from it, giving the
/// same positions.
#[test]
fn fitswcs_imaging_handbuilt() {
    check_fitswcs_imaging(&fitswcs_imaging_chain());

    let read = c_written("fitswcs-handbuilt");
    assert!(!read.text.contains("fitswcs_imaging"), "{}", read.text);
    assert!(
        same_dump(&read.got, &read.want),
        "--- got\n{}\n--- expected\n{}",
        read.got,
        read.want
    );
    check_fitswcs_imaging(&read.fs);
}

/// The divide the C test builds by hand, A / B with A the identity on
/// (x, y, z) and B (x, y, z) -> (x, x, x), as an ASDF document.
const DIVIDE_DOC: &str = "\
#ASDF 1.0.0
#ASDF_STANDARD 1.6.0
%YAML 1.1
%TAG ! tag:stsci.edu:asdf/
--- !core/asdf-1.1.0
wcs: !<tag:stsci.edu:gwcs/wcs-1.4.0>
  name: ''
  steps:
  - !<tag:stsci.edu:gwcs/step-1.3.0>
    frame: !<tag:stsci.edu:gwcs/frame-1.2.0>
      axes_names: [x, y, z]
      axes_order: [0, 1, 2]
      name: pixel
    transform: !transform/divide-1.2.0
      forward:
      - !transform/remap_axes-1.3.0
        mapping: [0, 1, 2]
      - !transform/remap_axes-1.3.0
        mapping: [0, 0, 0]
        n_inputs: 3
  - !<tag:stsci.edu:gwcs/step-1.3.0>
    frame: !<tag:stsci.edu:gwcs/frame-1.2.0>
      axes_names: [a, b, c]
      axes_order: [0, 1, 2]
      name: proj
    transform: null
...
";

/// A `divide` gives each output of its first transform divided by the
/// matching output of its second, as `check_divide_outputs` in the C test
/// checks it.
#[test]
fn divide() {
    check_divide_outputs(&read_frameset(&mut YamlChan::from_string(DIVIDE_DOC)));
}

/// The ASDF document the C library writes for the divide it builds by hand
/// reads back to what C reads from it, with the outputs of the divide.
#[test]
fn divide_written_by_c() {
    let read = c_written("divide-handbuilt");
    assert!(
        same_dump(&read.got, &read.want),
        "--- got\n{}\n--- expected\n{}",
        read.got,
        read.want
    );
    check_divide_outputs(&read.fs);
}

/// The documents of `yamlchan_read_oracle/c_written/`, each with its
/// expectation, are those the tests above read.
#[test]
fn c_written_documents_are_read() {
    let mut files: Vec<String> = std::fs::read_dir(read_oracle_dir().join("c_written"))
        .expect("the directory")
        .map(|e| {
            e.expect("an entry")
                .file_name()
                .into_string()
                .expect("UTF-8")
        })
        .collect();
    files.sort();
    assert_eq!(
        files,
        [
            "divide-handbuilt.asdf",
            "divide-handbuilt.native",
            "fitswcs-handbuilt.asdf",
            "fitswcs-handbuilt.native",
        ]
    );
}

/// The outputs of the divide the C test builds by hand, A / B with A the
/// identity on (x, y, z) and B (x, y, z) -> (x, x, x), at four positions,
/// as `check_divide_outputs` in the C test checks them.
pub(super) fn check_divide_outputs(fs: &starlink_ast::frames::FrameSet) {
    let pts = starlink_ast::coords::PointSet::from_columns(&[
        &[1.0, 2.0, 4.0, 8.0],
        &[3.0, 6.0, 5.0, 4.0],
        &[2.0, 8.0, 1.0, 4.0],
    ])
    .expect("points");
    let expected = [
        [1.0, 1.0, 1.0, 1.0],
        [3.0, 3.0, 1.25, 0.5],
        [2.0, 4.0, 0.25, 0.5],
    ];
    let out = fs.transform(&pts, true).expect("transform");
    for (axis, want) in expected.iter().enumerate() {
        for (i, (got, want)) in out.axis(axis).iter().zip(want).enumerate() {
            assert!(
                (got - want).abs() <= 1.0e-10,
                "output[{axis}][{i}]: {got} {want}"
            );
        }
    }
}

/// Every message of `err`, its text and its context, one to a line.
fn all_messages(err: &starlink_ast::error::AstError) -> String {
    let mut messages = vec![err.message().to_string()];
    messages.extend(err.context().iter().map(|m| m.to_string()));
    messages.join("\n")
}

/// Read the program fixture `name`, which must fail with a message
/// containing `expect`.
fn read_corrupt_fixture(name: &str, expect: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/programs/testyamlchan")
        .join(name);
    let text = std::fs::read_to_string(path).expect("the fixture");
    let err = YamlChan::from_string(&text).read().unwrap_err();
    let all = all_messages(&err);
    assert!(all.contains(expect), "{name}: {all}");
}

/// A `rotate3d` with no `phi`.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn corrupt_rotate3d_without_phi() {
    read_corrupt_fixture(
        "corrupt_rotate3d_no_phi.asdf",
        "Failed to find property 'phi'",
    );
}

/// A `wcs` whose steps are not objects.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn corrupt_steps_that_are_not_objects() {
    read_corrupt_fixture("corrupt_wcs_step_not_object.asdf", "KeyMap key \"steps\"");
}

/// A celestial frame whose equinox is a plain number rather than a time.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn corrupt_numerical_equinox() {
    read_corrupt_fixture(
        "corrupt_time_as_number.asdf",
        "The format of the Time object 'equinox' is not supported",
    );
}

/// `test_read_class_names`: documents of the YAML corpus whose transform or
/// reference frame has a tag whose name is cut short, or lengthened, from
/// the name of a class the reader reads are each refused for its class.
#[test]
fn read_class_names() {
    for name in [
        "class-truncated-transform",
        "class-truncated-reference-frame",
        "class-longer-transform",
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/yaml/rejected")
            .join(format!("{name}.asdf"));
        let text = std::fs::read_to_string(path).expect("the fixture");
        let err = YamlChan::from_string(&text).read().unwrap_err();
        let all = all_messages(&err);
        assert!(
            all.contains("which is not of the required class"),
            "{name} was not refused for its class: {all}"
        );
    }
}

/// The first WcsMap found by descending through the CmpMaps that make up
/// `map`.
pub(super) fn find_wcsmap(map: &dyn Mapping) -> Option<&starlink_ast::mappings::WcsMap> {
    if let Some(wcs) = map
        .as_any()
        .downcast_ref::<starlink_ast::mappings::WcsMap>()
    {
        return Some(wcs);
    }
    let cmp = map
        .as_any()
        .downcast_ref::<starlink_ast::mappings::CmpMap>()?;
    let parts = cmp.decompose().0;
    find_wcsmap(parts.map1).or_else(|| find_wcsmap(parts.map2))
}

/// A `zenithal_perspective` transform with mu = 2 and gamma = 30 degrees is
/// an AZP projection with those two parameters.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn zenithal_perspective_fixture() {
    use starlink_ast::frames::FrameRef;
    use starlink_ast::mappings::WcsProjection;
    let fs = read_program_fixture("zenithal_perspective.asdf");
    let map = fs
        .mapping(FrameRef::Base, FrameRef::Current)
        .expect("the mapping");
    let wcs = find_wcsmap(map.as_ref()).expect("a WcsMap");
    assert_eq!(wcs.projection(), WcsProjection::Azp);
    assert!((wcs.get_pv(2, 1).unwrap() - 2.0).abs() <= 1.0e-12);
    assert!((wcs.get_pv(2, 2).unwrap() - 30.0).abs() <= 1.0e-12);
}

/// A `wcs` of two one-axis frames, the first step's transform a shift and
/// the step padded with a property of `padding` values that the reader
/// ignores.
fn padded_shift_wcs(padding: usize) -> String {
    let values = vec!["0"; padding].join(", ");
    format!(
        "{HEADER}wcs: !<tag:stsci.edu:gwcs/wcs-1.0.0>
  name: ''
  steps:
  - !<tag:stsci.edu:gwcs/step-1.0.0>
    frame: !<tag:stsci.edu:gwcs/frame-1.0.0> {{name: a}}
    transform: !transform/shift-1.2.0 {{offset: 1.0}}
    padding: [{values}]
  - !<tag:stsci.edu:gwcs/step-1.0.0>
    frame: !<tag:stsci.edu:gwcs/frame-1.0.0> {{name: b}}
    transform: null
...
"
    )
}

/// The padding that makes the one simplification of [`padded_shift_wcs`]
/// count exactly the limit: besides the padding, the step holds seven values
/// (its tag, its frame and transform, and the two values of each of those),
/// and the ShiftMap has an input and an output.
const PADDING_AT_THE_LIMIT: usize = MAX_YAML_SIMPLIFIED_VALUES - 9;

/// Check that `err` is the refusal of a read whose simplifications count
/// more than the limit.
fn assert_simplification_refused(err: &starlink_ast::error::AstError) {
    assert_eq!(err.code(), ErrorCode::Yaml, "{err}");
    assert_eq!(
        err.message(),
        format!(
            "astRead(YamlChan): Transforms whose simplifications count more than \
             {MAX_YAML_SIMPLIFIED_VALUES} values cannot be read."
        )
    );
}

#[test]
fn simplifications_counting_the_limit_are_read() {
    let text = padded_shift_wcs(PADDING_AT_THE_LIMIT);
    let fs = read_frameset(&mut YamlChan::from_string(&text));
    assert_eq!(fs.nframe(), 2);
}

#[test]
fn simplifications_counting_more_than_the_limit_are_refused() {
    let text = padded_shift_wcs(PADDING_AT_THE_LIMIT + 1);
    let err = YamlChan::from_string(&text).read().unwrap_err();
    assert_simplification_refused(&err);
}

/// `concatenate`s of one transform nested `levels` deep around a `compose` of
/// `units` pairs of two-axis shifts and two-axis curved polynomials, named by
/// an anchor in the first of `nsteps` steps and by an alias in the others:
/// each step simplifies the chain once for each level.
fn aliased_concatenates(units: usize, levels: usize, nsteps: usize) -> String {
    let poly = "!transform/polynomial-1.2.0 {coefficients: !core/ndarray-1.0.0 \
                {data: [0.0, 1.0, 1.0], datatype: float64, shape: [3]}}";
    let shift = "!transform/shift-1.2.0 {offset: 1.0}";
    let unit = format!(
        "!transform/concatenate-1.2.0 {{forward: [{shift}, {shift}]}}, \
         !transform/concatenate-1.2.0 {{forward: [{poly}, {poly}]}}"
    );
    let mut transform = format!(
        "!transform/compose-1.2.0 {{forward: [{}]}}",
        vec![unit; units].join(", ")
    );
    for _ in 0..levels {
        transform = format!("!transform/concatenate-1.2.0 {{forward: [{transform}]}}");
    }
    let frame = "!<tag:stsci.edu:gwcs/frame-1.0.0> {axes_names: [a0, a1], name: f}";
    let mut text = format!("{HEADER}wcs: !<tag:stsci.edu:gwcs/wcs-1.0.0>\n  name: ''\n  steps:\n");
    for i in 0..nsteps {
        let value = if i == 0 {
            format!("&T {transform}")
        } else {
            "*T".to_string()
        };
        text.push_str(&format!(
            "  - !<tag:stsci.edu:gwcs/step-1.0.0>\n    frame: {frame}\n    transform: {value}\n"
        ));
    }
    text.push_str(&format!(
        "  - !<tag:stsci.edu:gwcs/step-1.0.0>\n    frame: {frame}\n    transform: null\n...\n"
    ));
    text
}

/// A 17 KB document whose read would simplify a chain of 96 Mappings 61
/// times in each of 10 steps is refused, and so is the same document of one
/// step; a chain of 24 Mappings simplified 16 times is read.
#[test]
fn repeated_simplifications_of_aliased_concatenates_are_refused() {
    for (units, levels, nsteps) in [(32, 60, 10), (32, 60, 1)] {
        let text = aliased_concatenates(units, levels, nsteps);
        let err = YamlChan::from_string(&text).read().unwrap_err();
        assert_simplification_refused(&err);
    }
    let text = aliased_concatenates(8, 15, 1);
    let fs = read_frameset(&mut YamlChan::from_string(&text));
    assert_eq!(fs.nframe(), 2);
}

/// A `wcs` of `nsteps` steps, each an `identity` of `ndim` axes between
/// frames that list no axis properties, and so take their axes from it.
fn identity_steps(ndim: usize, nsteps: usize) -> String {
    let frame = "!<tag:stsci.edu:gwcs/frame-1.0.0> {name: f}";
    let mut text = format!("{HEADER}wcs: !<tag:stsci.edu:gwcs/wcs-1.0.0>\n  name: ''\n  steps:\n");
    for _ in 0..nsteps {
        text.push_str(&format!(
            "  - !<tag:stsci.edu:gwcs/step-1.0.0>\n    frame: {frame}\n    \
             transform: !transform/identity-1.2.0 {{n_dims: {ndim}}}\n"
        ));
    }
    text.push_str(&format!(
        "  - !<tag:stsci.edu:gwcs/step-1.0.0>\n    frame: {frame}\n    transform: null\n...\n"
    ));
    text
}

/// A frame taking more than ten axes from its transform is read, as a
/// FrameSet of such Frames is written.
#[test]
fn a_frame_taking_many_axes_from_its_transform_is_read() {
    let text = identity_steps(15, 3);
    let fs = read_frameset(&mut YamlChan::from_string(&text));
    assert_eq!(fs.nframe(), 4);
    assert_eq!(Frame::naxes(&fs), 15);
}

/// A frame that would take more axes from its transform is refused, before
/// it is made: the 6 KB document of 41 steps of 65536 axes would otherwise
/// make 42 Frames of 65536 axes each.
#[test]
fn a_frame_taking_more_axes_from_its_transform_is_refused() {
    for (ndim, nsteps) in [(MAX_YAML_FRAME_AXES + 1, 3), (65536, 41)] {
        let text = identity_steps(ndim, nsteps);
        let err = YamlChan::from_string(&text).read().unwrap_err();
        assert_eq!(err.code(), ErrorCode::Yaml, "{err}");
        assert_eq!(
            err.message(),
            format!(
                "astRead(YamlChan): A frame with more than {MAX_YAML_FRAME_AXES} axes cannot be \
                 read."
            )
        );
    }
}

/// A frame that lists no axis properties has the number of axes its `naxes`
/// gives, up to the same limit as one taken from its transform.
#[test]
fn a_frame_taking_its_axes_from_naxes_is_bounded() {
    let doc = |naxes: usize| {
        format!(
            "{HEADER}wcs: !<tag:stsci.edu:gwcs/wcs-1.0.0>
  name: ''
  steps:
  - !<tag:stsci.edu:gwcs/step-1.0.0>
    frame: !<tag:stsci.edu:gwcs/frame-1.0.0>
      naxes: {naxes}
      name: pixel
...
"
        )
    };
    let fs = read_frameset(&mut YamlChan::from_string(&doc(3)));
    assert_eq!(Frame::naxes(&fs), 3);
    let err = YamlChan::from_string(&doc(MAX_YAML_FRAME_AXES + 1))
        .read()
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::Yaml, "{err}");
    assert_eq!(
        err.message(),
        format!(
            "astRead(YamlChan): A frame with more than {MAX_YAML_FRAME_AXES} axes cannot be read."
        )
    );
}

/// A `wcs` of two steps between the frames `pixel` and `world`, the first
/// step's transform a `shift` of `offset`.
fn shift_doc(offset: &str, world: &str) -> String {
    format!(
        "{HEADER}wcs: !<tag:stsci.edu:gwcs/wcs-1.0.0>
  name: ''
  steps:
  - !<tag:stsci.edu:gwcs/step-1.0.0>
    frame: !<tag:stsci.edu:gwcs/frame-1.0.0>
      name: pixel
    transform: !transform/shift-1.2.0
      offset: {offset}
  - !<tag:stsci.edu:gwcs/step-1.0.0>
    frame: !<tag:stsci.edu:gwcs/frame-1.0.0>
      name: {world}
...
"
    )
}

/// A hexadecimal offset with a fraction is a floating point value, and one
/// without is an integer, even when one of its digits is an `e`.
#[test]
fn hex_number() {
    for (text, want) in [
        ("0x1.8p0", 1.5),
        ("0x1.8", 1.5),
        ("0x10", 16.0),
        ("0x1e", 30.0),
    ] {
        let fs = read_frameset(&mut YamlChan::from_string(&shift_doc(text, "world")));
        assert_eq!(fs.tran1(&[0.0], true).expect("transform"), [want], "{text}");
    }
}

/// A world frame named by a quoted YAML spelling of NaN or of infinity is
/// named by that string.
#[test]
fn quoted_special() {
    for (text, want) in [
        ("'.nan'", ".NAN"),
        ("\".inf\"", ".INF"),
        ("'-.Inf'", "-.INF"),
    ] {
        let fs = read_frameset(&mut YamlChan::from_string(&shift_doc("1.0", text)));
        let frame = fs
            .frame(starlink_ast::frames::FrameRef::Current)
            .expect("the current Frame");
        assert_eq!(frame.domain(), want, "{text}");
    }
}

/// A YamlChan whose copy was dropped after a read reads again.
///
/// C deletes a copy of a YamlChan that shares the buffers of the original;
/// a copy of the port's YamlChan owns its own, so this holds that a clone
/// leaves the original able to read.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn copy_yamlchan() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/programs/testyamlchan/imaging_wcs.asdf");
    let mut chan = YamlChan::new();
    for _ in 0..2 {
        chan.set_source_file(path.to_str().expect("a UTF-8 path"));
        assert!(chan.read().expect("read").is_some());
        drop(chan.clone());
    }
}

/// A file in the temporary directory, named for this process, removed when
/// the value is dropped, so that a test that panics leaves no file behind.
struct TempFile(std::path::PathBuf);

impl TempFile {
    fn new(name: &str) -> Self {
        TempFile(std::env::temp_dir().join(format!("ast_yamlchan_{}_{name}", std::process::id())))
    }

    fn path(&self) -> &str {
        self.0.to_str().expect("a UTF-8 path")
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// `test_native_encoding_roundtrip`: the FrameSet of `lsst_wcs.txt`, written
/// in the NATIVE encoding and read back by the same YamlChan with
/// YamlEncoding cleared, is equal to the FrameSet written, and the read
/// sets YamlEncoding to NATIVE from the document's tags.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn native_encoding_roundtrip() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/programs/testyamlchan/lsst_wcs.txt");
    let text = std::fs::read_to_string(&fixture).expect("the fixture");
    let Some(AnyObject::FrameSet(fs)) = NativeChannel::from_string(&text).read().expect("read")
    else {
        panic!("lsst_wcs.txt holds a FrameSet");
    };

    let mut chan = YamlChan::new();
    chan.set_yaml_encoding(YamlEncoding::Native);
    assert_eq!(chan.yaml_encoding(), YamlEncoding::Native);
    assert!(chan.test_yaml_encoding());

    let temp = TempFile::new("nativetest.yaml");
    let file = temp.path();
    chan.set_sink_file(file);
    assert_eq!(
        chan.write(&AnyObject::FrameSet(fs.clone())).expect("write"),
        1
    );

    chan.clear_yaml_encoding();
    chan.clear_sink_file();
    chan.set_source_file(file);
    let back = chan.read();
    chan.clear_source_file();
    let Some(AnyObject::FrameSet(back)) = back.expect("read back") else {
        panic!("the document holds a FrameSet");
    };

    assert!(Mapping::equal(&back, &fs));
    assert!(chan.test_yaml_encoding());
    assert_eq!(chan.yaml_encoding(), YamlEncoding::Native);
}

/// What a YamlChan in the NATIVE encoding reads back from what another
/// writes for `obj`, as C's `native_roundtrip` does through a file.
fn native_roundtrip(obj: &AnyObject) -> Option<AnyObject> {
    let mut chan = YamlChan::with_string_sink();
    chan.set_yaml_encoding(YamlEncoding::Native);
    if chan.write(obj).expect("write") != 1 {
        return None;
    }
    let mut chan = YamlChan::from_string(&chan.into_string());
    chan.set_yaml_encoding(YamlEncoding::Native);
    chan.read().expect("read back")
}

/// The error of reading the NATIVE document `text` with YamlEncoding unset.
fn native_read_error(text: &str) -> starlink_ast::error::AstError {
    match YamlChan::from_string(text).read() {
        Ok(obj) => panic!("read {obj:?} from\n{text}"),
        Err(err) => err,
    }
}

/// `test_native_item_after_isa`: a SpecFrame with an Ident and a standard
/// of rest reads back from the NATIVE encoding with both; its SoR item
/// follows the second IsA and has a name as long as IsA's.
#[test]
fn native_item_after_isa() {
    let mut spec = SpecFrame::unset_system();
    spec.set_ident("spec");
    spec.set_std_of_rest(StdOfRest::Barycentric).unwrap();
    spec.set_rest_freq(1.4204e9);
    let Some(AnyObject::SpecFrame(back)) = native_roundtrip(&AnyObject::SpecFrame(spec.clone()))
    else {
        panic!("not a SpecFrame");
    };
    assert!(
        back.test_std_of_rest(),
        "the SoR item after the second IsA was lost"
    );
    assert_eq!(back.std_of_rest(), StdOfRest::Barycentric);
    assert_eq!(back.ident(), "spec");
    assert_eq!(back.rest_freq(), spec.rest_freq());
}

/// A NATIVE ZoomMap document whose items are `items`.
fn zoommap_document(items: &str) -> String {
    format!("%YAML 1.1\n%TAG ! tag:starlink.ac.uk:ast/\n---\nZoomMap: !ZoomMap\n{items}...\n")
}

/// `test_native_quoted_text`: strings that look like numbers keep their text
/// through the NATIVE encoding, which quotes them; a document quoting
/// numeric items is read, as the reader accepts it; and an item repeated in
/// a mapping is read from its first value, plain here, not from the quoted
/// text of a later one.
#[test]
fn native_quoted_text() {
    let frame = BasicFrameBuilder::new(2)
        .title("2300.0")
        .label(1, "1.0")
        .label(2, "1e3")
        .build()
        .unwrap();
    let Some(AnyObject::BasicFrame(back)) = native_roundtrip(&AnyObject::BasicFrame(frame)) else {
        panic!("not a Frame");
    };
    assert_eq!(back.title(), "2300.0");
    assert_eq!(Frame::label(&back, 1).unwrap(), "1.0");
    assert_eq!(Frame::label(&back, 2).unwrap(), "1e3");

    let quoted = zoommap_document("  Nin: '2'\n  IsA: Mapping\n  Zoom: '3.0'\n");
    let Some(AnyObject::ZoomMap(zoom)) = YamlChan::from_string(&quoted).read().unwrap() else {
        panic!("not a ZoomMap");
    };
    assert_eq!((zoom.nin(), zoom.zoom()), (2, 3.0));

    let repeated = zoommap_document("  Nin: 2\n  IsA: Mapping\n  Zoom: 3.0\n  Zoom: '4.0'\n");
    let Some(AnyObject::ZoomMap(zoom)) = YamlChan::from_string(&repeated).read().unwrap() else {
        panic!("not a ZoomMap");
    };
    assert_eq!(
        zoom.zoom(),
        3.0,
        "a repeated item was not read from its first value"
    );
}

/// `test_native_double_digits`: doubles that need all their significant
/// digits read back exactly from the NATIVE encoding, and an ASDF document
/// drops the last two digits of one as rounding error.
#[test]
fn native_double_digits() {
    let values = [
        0.5f64.next_up(),
        0.17f64.next_down(),
        20.0f64.next_up(),
        1.0e-26f64.next_up(),
        -(50.0f64.next_down()),
    ];
    for value in values {
        let map = ZoomMap::new(2, value).unwrap();
        let Some(AnyObject::ZoomMap(back)) = native_roundtrip(&AnyObject::ZoomMap(map)) else {
            panic!("not a ZoomMap");
        };
        assert_eq!(
            back.zoom(),
            value,
            "Zoom {value:e} read back as {:e}",
            back.zoom()
        );
    }

    let mut fs = FrameSet::new(Box::new(
        BasicFrameBuilder::new(1).domain("A").build().unwrap(),
    ));
    fs.add_frame(
        FrameRef::Base,
        Box::new(ZoomMap::new(1, values[0]).unwrap()),
        Box::new(BasicFrameBuilder::new(1).domain("B").build().unwrap()),
    )
    .unwrap();
    let mut chan = YamlChan::with_string_sink();
    chan.set_yaml_encoding(YamlEncoding::Asdf);
    assert_eq!(chan.write(&AnyObject::FrameSet(fs)).unwrap(), 1);
    let text = chan.into_string();
    assert!(
        text.contains("factor: 0.5\n") && !text.contains("0.50000000000000011"),
        "the ASDF document did not drop the last two digits of 0.50000000000000011:\n{text}"
    );
}

/// `test_load_long_item_name`: a YamlChan dump holding an item whose name is
/// too long for a Channel (PreserveName) is refused with an error naming it,
/// also when the dump holds an item of the Channel class (Indent) and the
/// YamlChan's YamlEnc.
#[test]
fn load_long_item_name() {
    let mut chan = YamlChan::new();
    chan.set_indent(3).unwrap();
    chan.set_preserve_name(true);
    chan.set_yaml_encoding(YamlEncoding::Native);
    let text = dump(&AnyObject::YamlChan(Box::new(chan)));
    let err = NativeChannel::from_string(&text).read().unwrap_err();
    assert!(err.to_string().contains("PreserveName = 1"), "{err}");
}

/// `test_native_untagged_object`: an item of a NATIVE Object whose value is
/// a YAML mapping with no AST class tag, whether the item is a scalar or an
/// Object, is refused with an error.
#[test]
fn native_untagged_object() {
    let documents = [
        zoommap_document("  Nin: 1\n  IsA: Mapping\n  Zoom:\n    value: 2.5\n"),
        "%YAML 1.1\n%TAG ! tag:starlink.ac.uk:ast/\n---\nCmpMap: !CmpMap\n  Nin: 1\n  \
         IsA: Mapping\n  MapA: !<tag:stsci.edu:asdf/transform/shift-1.2.0>\n    \
         offset: 4.0\n  MapB: !ZoomMap\n    Nin: 1\n    IsA: Mapping\n    Zoom: 2.0\n...\n"
            .to_string(),
    ];
    for document in documents {
        let err = native_read_error(&document);
        assert!(
            err.to_string()
                .contains("is a YAML mapping or sequence that is not tagged as an AST Object"),
            "{err}"
        );
    }
}

/// `test_native_large_integer`: 64-bit integers that a double cannot hold,
/// or that are beyond an `int`, read back exactly from the NATIVE encoding.
#[test]
fn native_large_integer() {
    let entries = [
        ("Above2To53", 9_007_199_254_740_993_i64),
        ("Max", i64::MAX),
        ("Min", i64::MIN),
        ("AboveInt", 3_000_000_000),
    ];
    let mut km = KeyMap::new();
    for (key, value) in entries {
        km.put_0k(key, value, None).unwrap();
    }
    let Some(AnyObject::KeyMap(back)) = native_roundtrip(&AnyObject::KeyMap(Box::new(km))) else {
        panic!("not a KeyMap");
    };
    for (key, value) in entries {
        assert_eq!(back.get_0k(key).unwrap(), Some(value), "{key}");
    }
}

/// `test_native_isa_end_object`: an item of a NATIVE Object named IsA or End
/// whose value is an Object is read as any other Object item, so a CmpMap
/// with such an item in place of its MapA cannot be loaded.
#[test]
fn native_isa_end_object() {
    let documents = [
        "%YAML 1.1\n%TAG ! tag:starlink.ac.uk:ast/\n---\nCmpMap: !CmpMap\n  Nin: 1\n  \
         IsA: !ZoomMap\n    Nin: 1\n    IsA: Mapping\n    Zoom: 2.0\n...\n",
        "%YAML 1.1\n%TAG ! tag:starlink.ac.uk:ast/\n---\nCmpMap: !CmpMap\n  Nin: 1\n  \
         IsA: Mapping\n  End: !ZoomMap\n    Nin: 1\n    IsA: Mapping\n    Zoom: 2.0\n...\n",
    ];
    for document in documents {
        let err = native_read_error(document);
        assert_eq!(err.code(), ErrorCode::Lderr, "{err}");
        assert!(
            err.to_string()
                .contains("The first component Mapping is missing"),
            "{err}"
        );
    }
}

/// `test_source_text_key`: a document whose mapping has an item of its own
/// named SOURCE_TEXT, the key under which the reader keeps the texts of a
/// mapping's quoted scalars, is read, ASDF or NATIVE. No texts are kept for
/// that mapping, so its NATIVE items are read from their values.
#[test]
fn source_text_key() {
    let asdf = "#ASDF 1.0.0\n%YAML 1.1\n%TAG ! tag:stsci.edu:asdf/\n--- !core/asdf-1.1.0\n\
                wcs: !<tag:stsci.edu:gwcs/wcs-1.0.0>\n  name: ''\n  steps:\n  \
                - !<tag:stsci.edu:gwcs/step-1.0.0>\n    \
                frame: !<tag:stsci.edu:gwcs/frame-1.0.0>\n      SOURCE_TEXT: 5\n      \
                name: 'pixel'\n    transform: !transform/shift-1.2.0\n      offset: 4.0\n  \
                - !<tag:stsci.edu:gwcs/step-1.0.0>\n    \
                frame: !<tag:stsci.edu:gwcs/frame-1.0.0>\n      name: world\n...\n";
    let fs = read_frameset(&mut YamlChan::from_string(asdf));
    let base = fs.frame(FrameRef::Base).expect("the base Frame");
    assert_eq!(base.domain(), "PIXEL");

    let native = zoommap_document(
        "  SOURCE_TEXT: 5\n  Ident: '1.0'\n  IsA: Object\n  Nin: 1\n  IsA: Mapping\n  \
         Zoom: '2.5'\n",
    );
    let Some(AnyObject::ZoomMap(zoom)) = YamlChan::from_string(&native).read().expect("a read")
    else {
        panic!("not a ZoomMap");
    };
    assert_eq!(zoom.zoom(), 2.5);
    assert_eq!(zoom.ident(), "1");
}
