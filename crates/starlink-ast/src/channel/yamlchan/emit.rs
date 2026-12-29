// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The emission layer of a [`YamlChan`](super::YamlChan) write: a tree of
//! KeyMaps written out as an ASDF document, and the document, mappings and
//! scalars the NATIVE writer emits.
//!
//! Each KeyMap of the tree is a YAML mapping, or a YAML sequence if it holds
//! a [`YAMLSEQ`] entry, tagged with the tag its [`YAMLTAG`] entry holds, if
//! any.
//! Its other entries are written in the order of its [SortBy], so the
//! KeyMaps of a tree are made with [`SortBy::AgeDown`]: in a mapping each
//! entry is a `key: value` pair, and in a sequence each is an element, its
//! key unused.
//! An entry of one value is a scalar, or a nested mapping or sequence if it
//! holds a KeyMap; an entry of several values is a flow sequence of scalars,
//! or a block sequence with an element for each KeyMap.
//! A double is written as [`fmt_double`] spells it and an integer in decimal.
//! The strings of an entry `<key>` are single-quoted if an integer entry
//! `<key>_QUOTE` ([`QUOTE_SUFFIX`]) is non-zero, and tagged with the tag an
//! entry `<key>_TAG` ([`TAG_SUFFIX`]) holds, if any.
//! An entry `<key>` of one value is written as a sequence of one element,
//! not a scalar, if an entry `<key>_SEQ` ([`SEQ_SUFFIX`]) exists.
//! A key holding `_QUOTE`, `_TAG` or `_SEQ` anywhere, not only at its end, is
//! taken to be such an entry and is not written.
//!
//! The YAML emitter is a port of libyaml, with the C library's settings:
//! `\n` line breaks, the YamlChan's Indent as the indentation (libyaml uses 2
//! for an Indent outside 2 to 9), and libyaml's default width of 80 and
//! escaping of non-ASCII characters.
//! An ASDF document starts with the lines `#ASDF 1.0.0` and
//! `#ASDF_STANDARD 1.5.0`, a `%YAML 1.1` directive and a `%TAG` directive
//! giving `!` for `tag:stsci.edu:asdf/`; a NATIVE document has no header line, and its `%TAG` directive gives `!`
//! for `tag:starlink.ac.uk:ast/`.
//! Each ends with an explicit `...`.
//! The text the emitter writes is given to the channel's sink a whole line at
//! a time, without its newline, and any text after the last newline as a last
//! line.
//!
//! [SortBy]: crate::keymap::SortBy
//! [`SortBy::AgeDown`]: crate::keymap::SortBy::AgeDown

// C: yamlchan.c at 7e348462. `WriteValues` :19021, `WriteYamlObject` :19582,
// `WriteYamlEntry` :19721, `StartYamlDoc` :14209, `EndYamlDoc` :2684,
// `StartYamlMapping` :14297, `StartYamlSequence` :14376, `StoreYaml0C` :14528,
// `StoreYaml0D` :15097, `StoreYaml0I` :15168, `StoreYaml0K` :15235,
// `StoreYaml1C` :15302, `StoreYaml1D` :15396, `StoreYaml1I` :15471,
// `FmtDouble` :3808, `AstYamlWriter` :7196, `AstYamlEmitterError` :6998; the
// libyaml adapter is yaml_backend.h :190-419.
//
// `StartYamlDoc` and `StartYamlMapping` take the tag prefix from the
// YamlEncoding, which `write_document` and `start_yaml_mapping` take as an
// argument.
//
// C's `StoreYaml0K` (an `int64_t` scalar) has no caller among the ASDF
// writers, and `WriteYamlEntry` never calls it: an entry of any type but
// double, int, string and KeyMap is C's internal error, here as there.
// `WriteInt64` of the NATIVE encoding calls it.
//
// C's `astOK` checks become `?`: an error ends the write at once. C still
// ends the document after an error, but its sink sees nothing more, since
// `AstYamlWriter` and `EndYamlDoc` write only while the status is good.

use std::io;
use std::sync::LazyLock;

use libyaml_safer::{
    Break, Emitter, Encoding, Event, EventData, MappingStyle, Parser, ScalarStyle, SequenceStyle,
    TagDirective, VersionDirective,
};

use super::YamlEncoding;
use crate::channel::base::ChannelBase;
use crate::constants::BAD_VALUE;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::keymap::{AstType, KeyMap};
use crate::serial::native_write::format_double_g_signed;

/// The key of the entry holding the tag of a KeyMap's YAML mapping or
/// sequence.
pub(crate) const YAMLTAG: &str = "YAMLTAG";

/// The key of the entry that makes a KeyMap a YAML sequence rather than a
/// mapping; its value is not used.
pub(crate) const YAMLSEQ: &str = "YAMLSEQ";

/// Appended to a key to give the key of the entry that says whether the
/// strings of the entry are single-quoted.
pub(crate) const QUOTE_SUFFIX: &str = "_QUOTE";

/// Appended to a key to give the key of the entry holding the tag of the
/// strings of the entry.
pub(crate) const TAG_SUFFIX: &str = "_TAG";

/// Appended to a key to give the key of the entry that makes an entry of
/// one value a sequence rather than a scalar; its value is not used.
pub(crate) const SEQ_SUFFIX: &str = "_SEQ";

/// The class named in the messages of a write.
const CLASS: &str = "YamlChan";

/// The prefix of a tag that is not given in full.
// C: STSCI_TAG, yamlchan.c :603.
const STSCI_TAG: &str = "tag:stsci.edu:";

/// The prefix of a tag that is not given in full and starts with `astropy`.
// C: ASTROPY_TAG, yamlchan.c :634.
const ASTROPY_TAG: &str = "tag:astropy.org:";

/// The prefix of a tag of the NATIVE encoding that is not given in full.
// C: AST_TAG, yamlchan.c :612.
pub(super) const AST_TAG: &str = "tag:starlink.ac.uk:ast/";

/// The tag of the root mapping of the document.
// C: ROOT_TAG, yamlchan.c :637.
const ROOT_TAG: &str = "tag:stsci.edu:asdf/core/asdf-1.1.0";

/// The first line of an ASDF document.
// C: ASDF_HEADER, yamlchan.c :640.
const ASDF_HEADER: &str = "#ASDF 1.0.0";

/// The second line of an ASDF document, the version of the ASDF standard it
/// declares.
///
/// Without it a reader has to assume the oldest version, which does not
/// include the tags written here. The core, time and unit tags that are
/// written all belong to version 1.5.0, and are not all in later versions;
/// `gwcs/fitswcs_imaging-1.0.0` and `gwcs/spherical_cartesian-1.3.0` need
/// version 1.6.0, so the Python asdf package does not recognize those two.
// C: ASDF_STANDARD_HEADER, yamlchan.c :681.
const ASDF_STANDARD_HEADER: &str = "#ASDF_STANDARD 1.5.0";

/// The directives of an ASDF document: YAML 1.1, and `!` for the ASDF tags.
static ASDF_DIRECTIVES: LazyLock<Option<Directives>> =
    LazyLock::new(|| directives(b"%YAML 1.1\n%TAG ! tag:stsci.edu:asdf/\n--- ~\n"));

/// The directives of a NATIVE document: YAML 1.1, and `!` for the AST tags.
static NATIVE_DIRECTIVES: LazyLock<Option<Directives>> =
    LazyLock::new(|| directives(b"%YAML 1.1\n%TAG ! tag:starlink.ac.uk:ast/\n--- ~\n"));

/// The version and tag directives of a document.
type Directives = (VersionDirective, Vec<TagDirective>);

/// The directives of the document `text`.
///
/// The emitter's directive types can be made only by its parser, so they are
/// taken from the directives of a parsed document.
// C: `StartYamlDoc` gives `astYamlEmitDocumentStart( emitter, 1, 1, "!",
// tag_prefix )`, the prefix being ASDF_TAG or AST_TAG (yamlchan.c :609,
// :612), whose libyaml adapter (yaml_backend.h :321) makes a version
// directive of 1.1 and one tag directive.
fn directives(text: &[u8]) -> Option<Directives> {
    let mut input = text;
    let mut parser = Parser::new();
    parser.set_input_string(&mut input);
    parser.find_map(|event| match event.ok()?.data {
        EventData::DocumentStart {
            version_directive: Some(version),
            tag_directives,
            ..
        } => Some((version, tag_directives)),
        _ => None,
    })
}

/// `value` as text that a YAML 1.1 reader takes to be a floating-point
/// number.
///
/// A finite value is written with 17 significant digits, `-0` as `0`, and
/// always with a decimal point in the mantissa (`1.0e+20`, `3.0`).
/// Unless `exact` is `true`, it is written with 15 significant digits when
/// 17 would make it 10 or more characters longer, as an ASDF document has
/// it; the NATIVE encoding writes every value with `exact`, so that it is
/// read back unchanged.
/// [`BAD_VALUE`] and NaN are written `.nan`, and the infinities `.inf` and
/// `-.inf`.
// C: yamlchan.c `FmtDouble` (:3808), with the 100-character buffer of every
// caller (`StoreYaml0D`, `StoreYaml1D`), so `nc` is AST__DBL_DIG (17) and
// the short-buffer branch is never taken.
pub(crate) fn fmt_double(value: f64, exact: bool) -> String {
    const DBL_DIG: usize = 17;
    if value == BAD_VALUE || value.is_nan() {
        return ".nan".to_string();
    }
    if value.is_infinite() {
        return if value > 0.0 { ".inf" } else { "-.inf" }.to_string();
    }
    let mut text = format_double_g_signed(value, DBL_DIG - 2);
    if text == "-0" {
        text = "0".to_string();
    } else {
        let longer = format_double_g_signed(value, DBL_DIG);
        if exact || longer.len() <= text.len() + 9 {
            text = longer;
        }
    }
    if !text.contains('.') {
        match text.find('e') {
            Some(e) => text.insert_str(e, ".0"),
            None => text.push_str(".0"),
        }
    }
    text
}

/// Write the ASDF document holding `tree` under the root key `key`, from its
/// `#ASDF 1.0.0` line to its `...` line, to the sink of `base`.
///
/// `indent` is the YamlChan's Indent attribute.
///
/// # Errors
///
/// - [`ErrorCode::Inter`] for an entry of the tree that is not a double, an
///   integer, a string or a KeyMap, or a string entry of a sequence.
/// - [`ErrorCode::Lyaml`] if the emitter refuses an event, or if the sink
///   fails once the document has started, the sink's messages coming first.
/// - The sink's own error if it fails on the first line.
///
/// The lines sent before an error stay in the sink, so an Object that cannot
/// be written must be refused before this is called.
// C: yamlchan.c `WriteValues` (:19021), `StartYamlDoc` (:14209) and
// `EndYamlDoc` (:2684).
pub(crate) fn write_values(
    base: &mut ChannelBase,
    indent: i32,
    key: &str,
    tree: &KeyMap,
) -> AstResult<()> {
    write_document(base, indent, YamlEncoding::Asdf, |out| {
        out.emit(Event::mapping_start(
            None,
            Some(ROOT_TAG),
            false,
            MappingStyle::Block,
        ))?;
        write_yaml_object(out, Some(key), tree)?;
        out.emit(Event::mapping_end())
    })
}

/// Write a document of the encoding `encoding` to the sink of `base`, its
/// content the events `body` emits: the ASDF header line of an ASDF
/// document, the `%YAML 1.1` directive and the `%TAG` directive giving `!`
/// for the encoding's tags, the content, and an explicit `...`.
///
/// `indent` is the YamlChan's Indent attribute.
///
/// # Errors
///
/// - The error of `body`.
/// - [`ErrorCode::Lyaml`] if the emitter refuses an event, or if the sink
///   fails once the document has started, the sink's messages coming first.
/// - The sink's own error if it fails on the ASDF header line.
// C: yamlchan.c `StartYamlDoc` (:14209) and `EndYamlDoc` (:2684).
pub(super) fn write_document(
    base: &mut ChannelBase,
    indent: i32,
    encoding: YamlEncoding,
    body: impl FnOnce(&mut Out<'_>) -> AstResult<()>,
) -> AstResult<()> {
    let base: &ChannelBase = base;
    let directives = match encoding {
        YamlEncoding::Asdf => {
            // C writes the header through its sink function after the
            // STREAM-START event, which writes nothing for UTF-8 output.
            base.write_line(CLASS, ASDF_HEADER)?;
            base.write_line(CLASS, ASDF_STANDARD_HEADER)?;
            &*ASDF_DIRECTIVES
        }
        YamlEncoding::Native => &*NATIVE_DIRECTIVES,
    };
    let mut sink = LineSink {
        base,
        line: Vec::new(),
        error: None,
    };
    let result = emit_document(&mut sink, indent, directives.as_ref(), body);
    let LineSink { line, error, .. } = sink;
    finish(result, error)?;
    if !line.is_empty() {
        base.write_line(CLASS, &line_text(line)?)?;
    }
    Ok(())
}

/// The outcome of emitting a document, given the error of the sink if it
/// failed.
///
/// A failure of the sink makes the emitter fail, which is reported as
/// [`ErrorCode::Lyaml`] after the sink's own messages.
// C: `AstYamlWriter` returns 0 when the sink fails, libyaml's flush then
// fails with "write error", and `EMIT_CHECK` reports AST__LYAML on top of the
// sink's error, leaving the status AST__LYAML. The port's error has one code
// and an ordered list of messages, so the sink's message and context come
// first, then C's two messages, under AST__LYAML; the sink's own code is
// lost, as C's status is overwritten. The last message has libyaml's text
// ("write error"), not libyaml-safer's ("I/O error").
fn finish(result: AstResult<()>, sink_error: Option<AstError>) -> AstResult<()> {
    let Some(sink_error) = sink_error else {
        return result;
    };
    let mut err = AstError::new(ErrorCode::Lyaml, sink_error.message());
    for ctx in sink_error.context() {
        err = err.with_context(ctx.clone());
    }
    Err(err
        .with_context(format!("astWrite({CLASS}): Failed to emit YAML event."))
        .with_context("libyaml emitter: write error"))
}

/// Emit the events of the whole document into `sink`, with the directives
/// `directives` and the content `body` emits.
fn emit_document(
    sink: &mut LineSink<'_>,
    indent: i32,
    directives: Option<&Directives>,
    body: impl FnOnce(&mut Out<'_>) -> AstResult<()>,
) -> AstResult<()> {
    let Some((version, tags)) = directives else {
        return Err(internal("the YAML directives could not be made"));
    };
    let mut emitter = Emitter::new();
    emitter.set_break(Break::Ln);
    emitter.set_output(sink);
    emitter.set_indent(indent);
    let mut out = Out { emitter };
    out.emit(Event::stream_start(Encoding::Utf8))?;
    out.emit(Event::document_start(Some(*version), tags, false))?;
    body(&mut out)?;
    out.emit(Event::document_end(false))?;
    out.emit(Event::stream_end())
}

/// The emitter of a document.
pub(super) struct Out<'w> {
    emitter: Emitter<'w>,
}

impl Out<'_> {
    /// Emit `event`, reporting a refusal as [`ErrorCode::Lyaml`] with the
    /// emitter's description of the problem.
    // C: `EMIT_CHECK` (yamlchan.c :621) and `AstYamlEmitterError` (:6998).
    pub(super) fn emit(&mut self, event: Event) -> AstResult<()> {
        self.emitter.emit(event).map_err(|e| {
            AstError::new(
                ErrorCode::Lyaml,
                format!("astWrite({CLASS}): Failed to emit YAML event."),
            )
            .with_context(format!("libyaml emitter: {}", e.problem()))
        })
    }

    /// Emit a plain scalar holding the key of a mapping entry whose value is
    /// a number or a flow sequence.
    // C: the keys of `StoreYaml0D`, `StoreYaml0I`, `StoreYaml1C`,
    // `StoreYaml1D` and `StoreYaml1I`, plain and quoted implicit.
    fn key(&mut self, key: &str) -> AstResult<()> {
        self.emit(Event::scalar(
            None,
            None,
            key,
            true,
            true,
            ScalarStyle::Plain,
        ))
    }

    /// Emit the key of a mapping entry whose value is a mapping, a block
    /// sequence or a string scalar: plain implicit but not quoted implicit,
    /// so a key that cannot be plain is written with the `!` tag
    /// (`! 'a: b':`).
    // C: the keys of `StartYamlMapping` and `StartYamlSequence`, which pass
    // YAML_STR_TAG with plain_implicit 1 and quoted_implicit 0, and of
    // `StoreYaml0C`, which passes NULL with the same flags. libyaml does not
    // analyse the tag of a plain implicit scalar, so the two emit the same.
    fn node_key(&mut self, key: &str) -> AstResult<()> {
        self.emit(Event::scalar(
            None,
            None,
            key,
            true,
            false,
            ScalarStyle::Plain,
        ))
    }
}

/// A full tag: `tag` itself if it starts `tag:`, and otherwise `tag` after
/// the STScI prefix, or the astropy prefix if `astropy` is `true` and `tag`
/// starts `astropy`.
fn full_tag(tag: &str, astropy: bool) -> String {
    if tag.starts_with("tag:") {
        tag.to_string()
    } else if astropy && tag.starts_with("astropy") {
        format!("{ASTROPY_TAG}{tag}")
    } else {
        format!("{STSCI_TAG}{tag}")
    }
}

/// Start a block mapping, as the value of `key` if one is given and as a
/// sequence element otherwise, with the tag `tag`, which a document of the
/// encoding `encoding` gives in full after its own prefix unless it starts
/// `tag:`.
// C: yamlchan.c `StartYamlMapping` (:14297).
pub(super) fn start_yaml_mapping(
    out: &mut Out<'_>,
    encoding: YamlEncoding,
    key: Option<&str>,
    tag: Option<&str>,
) -> AstResult<()> {
    if let Some(key) = key {
        out.node_key(key)?;
    }
    let tag = tag.map(|t| match encoding {
        YamlEncoding::Asdf => full_tag(t, true),
        YamlEncoding::Native if t.starts_with("tag:") => t.to_string(),
        YamlEncoding::Native => format!("{AST_TAG}{t}"),
    });
    out.emit(Event::mapping_start(
        None,
        tag.as_deref(),
        tag.is_none(),
        MappingStyle::Block,
    ))
}

/// Start a block sequence, as the value of `key` if one is given and as a
/// sequence element otherwise, with the tag `tag`.
// C: yamlchan.c `StartYamlSequence` (:14376).
fn start_yaml_sequence(out: &mut Out<'_>, key: Option<&str>, tag: Option<&str>) -> AstResult<()> {
    if let Some(key) = key {
        out.node_key(key)?;
    }
    let tag = tag.map(|t| full_tag(t, false));
    out.emit(Event::sequence_start(
        None,
        tag.as_deref(),
        tag.is_none(),
        SequenceStyle::Block,
    ))
}

/// Write the KeyMap `obj` as a mapping or sequence, as the value of `key` if
/// one is given and as a sequence element otherwise.
///
/// This and [`write_yaml_entry`] recurse once for each level of the KeyMaps
/// written, so what they do at each level that does not recurse is done in
/// functions of its own, outside their stack frames.
// C: yamlchan.c `WriteYamlObject` (:19582).
fn write_yaml_object(out: &mut Out<'_>, key: Option<&str>, obj: &KeyMap) -> AstResult<()> {
    let (is_seq, entries) = start_yaml_object(out, key, obj)?;
    for entry in &entries {
        write_yaml_entry(out, obj, entry, (!is_seq).then_some(entry.as_str()))?;
    }
    end_yaml_node(out, is_seq)
}

/// Start the mapping or sequence of [`write_yaml_object`], and give whether
/// it is a sequence and the keys of the entries of `obj` to write in it.
#[inline(never)]
fn start_yaml_object(
    out: &mut Out<'_>,
    key: Option<&str>,
    obj: &KeyMap,
) -> AstResult<(bool, Vec<String>)> {
    let tag = obj.get_0c(YAMLTAG)?;
    let is_seq = obj.map_has_key(YAMLSEQ)?;
    if is_seq {
        start_yaml_sequence(out, key, tag.as_deref())?;
    } else {
        start_yaml_mapping(out, YamlEncoding::Asdf, key, tag.as_deref())?;
    }
    let entries = obj
        .sorted_keys()
        .into_iter()
        .filter(|entry| {
            entry != YAMLSEQ
                && entry != YAMLTAG
                && !entry.contains(QUOTE_SUFFIX)
                && !entry.contains(TAG_SUFFIX)
                && !entry.contains(SEQ_SUFFIX)
        })
        .collect();
    Ok((is_seq, entries))
}

/// End a sequence if `is_seq` is true, else a mapping.
#[inline(never)]
pub(super) fn end_yaml_node(out: &mut Out<'_>, is_seq: bool) -> AstResult<()> {
    if is_seq {
        out.emit(Event::sequence_end())
    } else {
        out.emit(Event::mapping_end())
    }
}

/// Write the entry `kmkey` of `km` as the value of `yaml_key` if one is
/// given, and as a sequence element otherwise.
// C: yamlchan.c `WriteYamlEntry` (:19721). Every caller passes `kmkey` as
// C's `base` too, so the two are one argument here.
fn write_yaml_entry(
    out: &mut Out<'_>,
    km: &KeyMap,
    kmkey: &str,
    yaml_key: Option<&str>,
) -> AstResult<()> {
    let Some((scalar, children)) = write_yaml_value_or_children(out, km, kmkey, yaml_key)? else {
        return Ok(());
    };
    if scalar {
        return write_yaml_object(out, yaml_key, children[0]);
    }
    start_yaml_sequence(out, yaml_key, None)?;
    for child in children {
        write_yaml_object(out, None, child)?;
    }
    end_yaml_node(out, true)
}

/// Write the entry `kmkey` of `km` as [`write_yaml_entry`] does if it is
/// not an Object, giving `None`; else give whether it is written as a
/// single value and the KeyMaps it holds.
#[inline(never)]
fn write_yaml_value_or_children<'a>(
    out: &mut Out<'_>,
    km: &'a KeyMap,
    kmkey: &str,
    yaml_key: Option<&str>,
) -> AstResult<Option<(bool, Vec<&'a KeyMap>)>> {
    let nel = km.map_length(kmkey)?;
    let ty = km.map_type(kmkey)?;
    let scalar = nel == 1 && !km.map_has_key(&format!("{kmkey}{SEQ_SUFFIX}"))?;
    if ty != AstType::Object {
        write_yaml_value(out, km, kmkey, yaml_key, ty, scalar)?;
        return Ok(None);
    }
    Ok(Some((scalar, key_maps(km, kmkey, nel)?)))
}

/// Write the entry `kmkey` of `km`, of the type `ty` other than an Object,
/// as [`write_yaml_entry`] does, a scalar if `scalar` is true.
// C: the arms of `WriteYamlEntry`'s switch other than AST__OBJECTTYPE.
fn write_yaml_value(
    out: &mut Out<'_>,
    km: &KeyMap,
    kmkey: &str,
    yaml_key: Option<&str>,
    ty: AstType,
    scalar: bool,
) -> AstResult<()> {
    let (quote, tag) = if ty == AstType::String {
        (
            km.get_0i(&format!("{kmkey}{QUOTE_SUFFIX}"))?.unwrap_or(0) != 0,
            km.get_0c(&format!("{kmkey}{TAG_SUFFIX}"))?,
        )
    } else {
        (false, None)
    };
    match ty {
        AstType::Double if scalar => {
            let value = km.get_0d(kmkey)?.ok_or_else(|| missing(kmkey))?;
            store_yaml_0d(out, yaml_key, value, false)
        }
        AstType::Int if scalar => {
            let value = km.get_0i(kmkey)?.ok_or_else(|| missing(kmkey))?;
            store_yaml_0i(out, yaml_key, value)
        }
        AstType::String if scalar => {
            let value = km.get_0c(kmkey)?.ok_or_else(|| missing(kmkey))?;
            store_yaml_0c(out, yaml_key, quote, &value, tag.as_deref())
        }
        AstType::Double => {
            let values = km.get_1d(kmkey)?.ok_or_else(|| missing(kmkey))?;
            store_yaml_1d(out, yaml_key, &values)
        }
        AstType::Int => {
            let values = km.get_1i(kmkey)?.ok_or_else(|| missing(kmkey))?;
            store_yaml_1i(out, yaml_key, &values)
        }
        AstType::String => {
            let values = km.get_1c(kmkey)?.ok_or_else(|| missing(kmkey))?;
            store_yaml_1c(out, yaml_key, quote, &values, tag.as_deref())
        }
        _ => Err(AstError::new(
            ErrorCode::Inter,
            format!(
                "astWrite({CLASS}): Unexpected keymap data type (internal AST programming error)."
            ),
        )),
    }
}

/// The `nel` KeyMaps of the entry `kmkey` of `km`.
///
/// Any other Object, or an entry with no Object, is an internal error.
// C casts every Object of the entry to a KeyMap without a check.
fn key_maps<'a>(km: &'a KeyMap, kmkey: &str, nel: usize) -> AstResult<Vec<&'a KeyMap>> {
    match km.entry_view(kmkey) {
        Some((_, maps)) if maps.len() == nel => Ok(maps),
        _ => Err(internal(&format!(
            "the entry '{kmkey}' holds an Object that is not a KeyMap"
        ))),
    }
}

/// The error for an entry whose value cannot be got as its own type.
fn missing(kmkey: &str) -> AstError {
    internal(&format!("the entry '{kmkey}' has no value"))
}

/// An internal error of a write.
fn internal(what: &str) -> AstError {
    AstError::new(
        ErrorCode::Inter,
        format!("astWrite({CLASS}): {what} (internal AST programming error)."),
    )
}

/// The key of a string entry, which is always emitted: a string entry has
/// no form as a sequence element.
// C: `StoreYaml0C` and `StoreYaml1C` call `strlen( key )` on the NULL key of
// a sequence element; no ASDF writer stores a string in a sequence.
fn string_key(yaml_key: Option<&str>) -> AstResult<&str> {
    yaml_key.ok_or_else(|| internal("a string cannot be written as a sequence element"))
}

/// Write a string scalar, single-quoted if `quote` is `true`, and tagged if
/// `tag` is given.
// C: yamlchan.c `StoreYaml0C` (:14528), with `set` non-zero.
pub(super) fn store_yaml_0c(
    out: &mut Out<'_>,
    yaml_key: Option<&str>,
    quote: bool,
    value: &str,
    tag: Option<&str>,
) -> AstResult<()> {
    let key = string_key(yaml_key)?;
    out.node_key(key)?;
    let full = tag.map(|t| full_tag(t, false));
    out.emit(Event::scalar(
        None,
        full.as_deref(),
        value,
        tag.is_none(),
        tag.is_none(),
        string_style(quote),
    ))
}

/// The style of a string scalar.
fn string_style(quote: bool) -> ScalarStyle {
    if quote {
        ScalarStyle::SingleQuoted
    } else {
        ScalarStyle::Plain
    }
}

/// Emit a plain scalar holding a number.
fn number(out: &mut Out<'_>, text: &str) -> AstResult<()> {
    out.emit(Event::scalar(
        None,
        None,
        text,
        true,
        true,
        ScalarStyle::Plain,
    ))
}

/// Write a double scalar, with all its digits if `exact` is `true` (see
/// [`fmt_double`]).
// C: yamlchan.c `StoreYaml0D` (:15097), with `set` non-zero.
pub(super) fn store_yaml_0d(
    out: &mut Out<'_>,
    yaml_key: Option<&str>,
    value: f64,
    exact: bool,
) -> AstResult<()> {
    if let Some(key) = yaml_key {
        out.key(key)?;
    }
    number(out, &fmt_double(value, exact))
}

/// Write an integer scalar.
// C: yamlchan.c `StoreYaml0I` (:15168), with `set` non-zero.
fn store_yaml_0i(out: &mut Out<'_>, yaml_key: Option<&str>, value: i32) -> AstResult<()> {
    if let Some(key) = yaml_key {
        out.key(key)?;
    }
    number(out, &value.to_string())
}

/// Write a 64-bit integer scalar.
// C: yamlchan.c `StoreYaml0K` (:15235), with `set` non-zero. `StoreYaml0I`
// writes an `int` the same way, so this serves both for the NATIVE
// encoding, whose integers are 64-bit here.
pub(super) fn store_yaml_0k(
    out: &mut Out<'_>,
    yaml_key: Option<&str>,
    value: i64,
) -> AstResult<()> {
    if let Some(key) = yaml_key {
        out.key(key)?;
    }
    number(out, &value.to_string())
}

/// Write strings as a flow sequence, each single-quoted if `quote` is `true`
/// and tagged if `tag` is given.
// C: yamlchan.c `StoreYaml1C` (:15302).
fn store_yaml_1c(
    out: &mut Out<'_>,
    yaml_key: Option<&str>,
    quote: bool,
    values: &[String],
    tag: Option<&str>,
) -> AstResult<()> {
    let key = string_key(yaml_key)?;
    out.key(key)?;
    out.emit(Event::sequence_start(None, None, true, SequenceStyle::Flow))?;
    let full = tag.map(|t| full_tag(t, false));
    for value in values {
        out.emit(Event::scalar(
            None,
            full.as_deref(),
            value,
            tag.is_none(),
            tag.is_none(),
            string_style(quote),
        ))?;
    }
    out.emit(Event::sequence_end())
}

/// Write doubles as a flow sequence.
// C: yamlchan.c `StoreYaml1D` (:15396).
fn store_yaml_1d(out: &mut Out<'_>, yaml_key: Option<&str>, values: &[f64]) -> AstResult<()> {
    if let Some(key) = yaml_key {
        out.key(key)?;
    }
    out.emit(Event::sequence_start(None, None, true, SequenceStyle::Flow))?;
    for &value in values {
        number(out, &fmt_double(value, false))?;
    }
    out.emit(Event::sequence_end())
}

/// Write integers as a flow sequence.
// C: yamlchan.c `StoreYaml1I` (:15471).
fn store_yaml_1i(out: &mut Out<'_>, yaml_key: Option<&str>, values: &[i32]) -> AstResult<()> {
    if let Some(key) = yaml_key {
        out.key(key)?;
    }
    out.emit(Event::sequence_start(None, None, true, SequenceStyle::Flow))?;
    for value in values {
        number(out, &value.to_string())?;
    }
    out.emit(Event::sequence_end())
}

/// The emitter's output, given to the channel's sink a whole line at a time.
///
/// The text after the last newline is held until a newline completes it;
/// the caller writes whatever is held when the document ends.
/// An error of the sink is kept, and ends the write.
// C: yamlchan.c `AstYamlWriter` (:7196), the YamlChan's `writebuf` being
// `line` here.
struct LineSink<'a> {
    base: &'a ChannelBase,
    line: Vec<u8>,
    error: Option<AstError>,
}

impl io::Write for LineSink<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.error.is_some() {
            return Err(io::Error::other("the sink failed"));
        }
        let mut rest = buf;
        while let Some(pos) = rest.iter().position(|&b| b == b'\n') {
            self.line.extend_from_slice(&rest[..pos]);
            rest = &rest[pos + 1..];
            let line = std::mem::take(&mut self.line);
            if let Err(e) = line_text(line).and_then(|text| self.base.write_line(CLASS, &text)) {
                self.error = Some(e);
                return Err(io::Error::other("the sink failed"));
            }
        }
        self.line.extend_from_slice(rest);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A line of the emitter's output as text.
///
/// The emitter writes UTF-8 and the line ends at a newline, so it is whole
/// characters.
fn line_text(line: Vec<u8>) -> AstResult<String> {
    String::from_utf8(line).map_err(|_| internal("the YAML emitter wrote text that is not UTF-8"))
}

// The numbers are written with C's 17 digits, as the documents hold them.
#[allow(clippy::excessive_precision)]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::SortBy;
    use crate::serial::AnyObject;
    use std::path::PathBuf;

    // The trees below are built as C's writers build them: each KeyMap
    // sorted by AgeDown, made by `StartAsdfKeyMap` with a full tag in
    // YAMLTAG and an integer YAMLSEQ for a sequence, the strings stored by
    // `Store0C` and `Store1C` with their `_QUOTE` and `_TAG` entries, and an
    // ndarray of `WriteAsdfNdArray` holding a sequence of rows `data_<n>`.

    const TRANSFORM: &str = "tag:stsci.edu:asdf/transform/";
    const GWCS: &str = "tag:stsci.edu:gwcs/";
    const UNIT: &str = "tag:stsci.edu:asdf/unit/unit-1.0.0";

    /// A KeyMap of the tree, a mapping tagged `tag` if one is given.
    fn node(tag: Option<&str>) -> KeyMap {
        let mut km = KeyMap::new();
        km.set_sort_by(SortBy::AgeDown);
        if let Some(tag) = tag {
            km.put_0c(YAMLTAG, tag, None).unwrap();
        }
        km
    }

    /// A KeyMap of the tree that is an untagged sequence.
    fn seq() -> KeyMap {
        let mut km = node(None);
        km.put_0i(YAMLSEQ, 1, None).unwrap();
        km
    }

    /// The mapping of the ASDF transform `name` (`scale-1.2.0`).
    fn transform(name: &str) -> KeyMap {
        node(Some(&format!("{TRANSFORM}{name}")))
    }

    fn obj(km: KeyMap) -> AnyObject {
        AnyObject::KeyMap(Box::new(km))
    }

    fn put_km(km: &mut KeyMap, key: &str, child: KeyMap) {
        km.put_0a(key, obj(child), None).unwrap();
    }

    fn put_kms(km: &mut KeyMap, key: &str, children: Vec<KeyMap>) {
        let values = children.into_iter().map(|c| Some(obj(c))).collect();
        km.put_1a(key, values, None).unwrap();
    }

    /// A string entry, with its quote and tag entries.
    // C: `Store0C`.
    fn put_str(km: &mut KeyMap, key: &str, value: &str, quote: bool, tag: Option<&str>) {
        km.put_0c(key, value, None).unwrap();
        if quote {
            km.put_0i(&format!("{key}{QUOTE_SUFFIX}"), 1, None).unwrap();
        }
        if let Some(tag) = tag {
            km.put_0c(&format!("{key}{TAG_SUFFIX}"), tag, None).unwrap();
        }
    }

    /// The entry marking the vector `key` of one value as a sequence.
    // C: `MarkSequence`.
    fn mark_sequence(km: &mut KeyMap, key: &str, nval: usize) {
        if nval == 1 {
            km.put_0i(&format!("{key}{SEQ_SUFFIX}"), 1, None).unwrap();
        }
    }

    /// A vector string entry, with its sequence, quote and tag entries.
    // C: `Store1C`.
    fn put_strs(km: &mut KeyMap, key: &str, values: &[&str], quote: bool, tag: Option<&str>) {
        km.put_1c(key, values, None).unwrap();
        mark_sequence(km, key, values.len());
        if quote {
            km.put_0i(&format!("{key}{QUOTE_SUFFIX}"), 1, None).unwrap();
        }
        if let Some(tag) = tag {
            km.put_0c(&format!("{key}{TAG_SUFFIX}"), tag, None).unwrap();
        }
    }

    /// A two-dimensional ndarray of `rows`.
    fn ndarray_2d(rows: &[&[f64]]) -> KeyMap {
        let mut nd = node(Some("tag:stsci.edu:asdf/core/ndarray-1.0.0"));
        let mut data = seq();
        for (i, row) in rows.iter().enumerate() {
            let key = format!("data_{i}");
            data.put_1d(&key, row, None).unwrap();
            mark_sequence(&mut data, &key, row.len());
        }
        put_km(&mut nd, "data", data);
        nd
    }

    /// A one-dimensional ndarray.
    fn ndarray_1d(values: &[f64]) -> KeyMap {
        let mut nd = node(Some("tag:stsci.edu:asdf/core/ndarray-1.0.0"));
        nd.put_1d("data", values, None).unwrap();
        mark_sequence(&mut nd, "data", values.len());
        nd
    }

    /// The compose or concatenate `kind` of `forward`.
    fn compound(kind: &str, forward: Vec<KeyMap>) -> KeyMap {
        let mut km = transform(&format!("{kind}-1.2.0"));
        put_kms(&mut km, "forward", forward);
        km
    }

    fn scale(factor: f64) -> KeyMap {
        let mut km = transform("scale-1.2.0");
        km.put_0d("factor", factor, None).unwrap();
        km
    }

    fn shift(offset: f64) -> KeyMap {
        let mut km = transform("shift-1.2.0");
        km.put_0d("offset", offset, None).unwrap();
        km
    }

    /// A `frame2d` of two axes, as GWCS frames are written.
    fn frame2d(name: &str, axes: [&str; 2], units: [&str; 2], types: [&str; 2]) -> KeyMap {
        let mut frame = node(Some(&format!("{GWCS}frame2d-1.0.0")));
        put_str(&mut frame, "name", name, false, None);
        put_strs(&mut frame, "axes_names", &axes, false, None);
        put_strs(&mut frame, "unit", &units, false, Some(UNIT));
        put_strs(&mut frame, "axis_physical_types", &types, true, None);
        frame
    }

    /// A GWCS step of `frame`, and `transform` if one is given.
    fn step(frame: KeyMap, transform: Option<KeyMap>) -> KeyMap {
        let mut step = node(Some(&format!("{GWCS}step-1.0.0")));
        put_km(&mut step, "frame", frame);
        if let Some(t) = transform {
            put_km(&mut step, "transform", t);
        }
        step
    }

    /// A GWCS `wcs` with an empty name, which C always quotes, of `steps`,
    /// a sequence however many there are.
    fn wcs(steps: Vec<KeyMap>) -> KeyMap {
        let mut wcs = node(Some(&format!("{GWCS}wcs-1.0.0")));
        put_str(&mut wcs, "name", "", true, None);
        let nstep = steps.len();
        put_kms(&mut wcs, "steps", steps);
        mark_sequence(&mut wcs, "steps", nstep);
        wcs
    }

    /// A basic GWCS `frame` named `name`.
    fn frame(name: &str) -> KeyMap {
        let mut frame = node(Some(&format!("{GWCS}frame-1.0.0")));
        put_str(&mut frame, "name", name, false, None);
        frame
    }

    /// A basic GWCS `frame` named `name` of one axis that lists no axis
    /// property, so gives its number of axes.
    fn frame_1d(name: &str) -> KeyMap {
        let mut frame = frame(name);
        frame.put_0i("naxes", 1, None).unwrap();
        frame
    }

    /// The document `write_values` writes for `tree`.
    fn written(indent: i32, key: &str, tree: &KeyMap) -> String {
        let mut base = ChannelBase::with_string_sink();
        write_values(&mut base, indent, key, tree).unwrap();
        base.into_string()
    }

    fn oracle(name: &str) -> String {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/yamlchan_write_oracle")
            .join(format!("{name}.asdf"));
        std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
    }

    /// Compare a written document with the oracle's, byte for byte.
    fn assert_matches(name: &str, text: &str) {
        let expected = oracle(name);
        if text != expected {
            let line = text
                .lines()
                .zip(expected.lines())
                .position(|(a, b)| a != b)
                .map_or(String::from("(a length)"), |i| format!("line {}", i + 1));
            panic!("{name}: differs at {line}\n--- port\n{text}\n--- C\n{expected}");
        }
    }

    /// C's text for each value of the `value-*` oracle cases.
    #[test]
    fn fmt_double_gives_c_text() {
        let cases: &[(f64, &str)] = &[
            (BAD_VALUE, ".nan"),
            (f64::NAN, ".nan"),
            (f64::INFINITY, ".inf"),
            (f64::NEG_INFINITY, "-.inf"),
            (-0.0, "0.0"),
            (0.0, "0.0"),
            (1e20, "1.0e+20"),
            (1e-20, "1.0e-20"),
            (1e15, "1.0e+15"),
            (1e16, "1.0e+16"),
            (1e300, "1.0e+300"),
            (1.5e20, "1.5e+20"),
            (4.9406564584124654e-324, "4.9406564584124654e-324"),
            (0.1, "0.1"),
            (1.2345678901234568e17, "1.2345678901234568e+17"),
            (3.0, "3.0"),
            (-3.0, "-3.0"),
            (100000.0, "100000.0"),
            (1.0 / 3.0, "0.33333333333333331"),
            (2.5, "2.5"),
            (0.017453292519943295, "0.017453292519943295"),
            (-2048.0, "-2048.0"),
            (-1e-300, "-1.0e-300"),
            // Ties and switch points of the two precisions, and subnormals;
            // the text is the C library's, from the platform's printf.
            (
                f64::from_bits(0x3e60_0000_0000_0000),
                "2.9802322387695312e-08",
            ),
            (100000000000000.5, "100000000000000.5"),
            (9.9999999999999995e-5, "0.0001"),
            (1e-5, "1.0e-05"),
            (1e17, "1.0e+17"),
            (f64::from_bits(1u64 << 14), "8.0947715414629834e-320"),
            (f64::from_bits(3u64 << 24), "2.4867138175374285e-316"),
            (2.2250738585072009e-308, "2.2250738585072009e-308"),
        ];
        for &(value, text) in cases {
            assert_eq!(fmt_double(value, false), text, "{value:e}");
        }
    }

    /// With `exact`, a value keeps its 17 digits where the ASDF text drops
    /// two; the special values and zeros are written as without it.
    #[test]
    fn fmt_double_exact_keeps_every_digit() {
        let cases: &[(f64, &str, &str)] = &[
            (0.1 + 0.2, "0.3", "0.30000000000000004"),
            (1.0 / 3.0, "0.33333333333333331", "0.33333333333333331"),
            (1e300, "1.0e+300", "1.0000000000000001e+300"),
            (-1e-300, "-1.0e-300", "-1.0e-300"),
            (-0.0, "0.0", "0.0"),
            (3.0, "3.0", "3.0"),
            (BAD_VALUE, ".nan", ".nan"),
            (f64::INFINITY, ".inf", ".inf"),
            (f64::NEG_INFINITY, "-.inf", "-.inf"),
        ];
        for &(value, asdf, native) in cases {
            assert_eq!(fmt_double(value, false), asdf, "{value:e}");
            assert_eq!(fmt_double(value, true), native, "{value:e}");
        }
    }

    /// The numbers of the `value-*` documents, shifts and matrices, are the
    /// text of `fmt_double`.
    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn fmt_double_matches_the_value_oracle() {
        let cases: &[(&str, f64)] = &[
            ("bad", BAD_VALUE),
            ("nan", f64::NAN),
            ("inf", f64::INFINITY),
            ("minus-inf", f64::NEG_INFINITY),
            ("minus-zero", -0.0),
            ("1e20", 1e20),
            ("1e-20", 1e-20),
            ("1e15", 1e15),
            ("1e16", 1e16),
            ("1e300", 1e300),
            ("denormal", 4.9406564584124654e-324),
            ("0.1", 0.1),
            ("integer", 3.0),
            ("large-integer", 1.2345678901234568e17),
            ("third", 1.0 / 3.0),
            ("negative", -2.5),
            ("hundred-thousand", 100000.0),
        ];
        for &(name, value) in cases {
            let doc = oracle(&format!("value-{name}-shift"));
            let line = format!("offset: {}", fmt_double(value, false));
            assert!(
                doc.lines().any(|l| l.trim_start() == line),
                "value-{name}-shift: no line '{line}' in\n{doc}"
            );
            // A MatrixMap holds NaN and the infinities as bad values.
            let in_matrix = if value.is_finite() { value } else { BAD_VALUE };
            let doc = oracle(&format!("value-{name}-matrix"));
            let text = fmt_double(in_matrix, false);
            assert!(
                doc.lines().any(|l| l.contains(&format!("[{text}, ")) || l.contains(&format!(", {text}]"))),
                "value-{name}-matrix: no element '{text}' in\n{doc}"
            );
        }
    }

    /// `zoommap-1`: a ZoomMap written alone, a tagged mapping of one double.
    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn scale_matches_the_oracle() {
        assert_matches("zoommap-1", &written(2, "transform", &scale(2.5)));
    }

    /// `zoommap-3`: sequences of tagged mappings nested in mappings in
    /// sequences.
    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn nested_concatenates_match_the_oracle() {
        let inner = compound("concatenate", vec![scale(2.5), scale(2.5)]);
        let outer = compound("concatenate", vec![scale(2.5), inner]);
        assert_matches("zoommap-3", &written(2, "transform", &outer));
    }

    /// The strings of the `string-*` oracle cases, by case.
    const STRINGS: &[(&str, &str)] = &[
        ("colon", "a:b"),
        ("colon-space", "a: b"),
        ("double-quote", "say \"hi\""),
        ("empty", " "),
        ("hash", "#a"),
        ("leading-spaces", "  lead"),
        (
            "long-word",
            "AVeryLongValueOfMoreThanEightyCharactersWrittenWithNoSpacesSoThatNoYAMLEmitterCanFoldIt",
        ),
        (
            "long-words",
            "a long value of more than eighty characters, written with spaces so that a YAML \
             emitter may fold it in two",
        ),
        ("non-ascii", "Ångström μm"),
        ("number", "12"),
        ("single-quote", "it's"),
        ("space-hash", "a #b"),
        ("trailing-spaces", "trail  "),
    ];

    /// The `name` of a scale written alone, for each `string-*-id` case:
    /// plain, quoted and double-quoted with escapes as libyaml chooses, and
    /// folded at the width.
    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn string_names_match_the_oracle() {
        for &(name, id) in STRINGS {
            let mut km = transform("scale-1.2.0");
            put_str(&mut km, "name", id, false, None);
            km.put_0d("factor", 2.0, None).unwrap();
            assert_matches(&format!("string-{name}-id"), &written(2, "transform", &km));
        }
    }

    /// The axis labels of a frame, quoted strings of a flow sequence, and
    /// its units, tagged strings of a flow sequence, for each
    /// `string-*-label` and `string-*-unit` case; a single step is a
    /// mapping, not a sequence.
    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn string_labels_and_units_match_the_oracle() {
        for &(name, text) in STRINGS {
            let doc = wcs(vec![step(
                frame2d("pixel", ["a", "b"], ["a", "b"], [text, "b"]),
                None,
            )]);
            assert_matches(&format!("string-{name}-label"), &written(2, "wcs", &doc));
            // A Frame's unit loses its trailing spaces.
            let unit = text.trim_end_matches(' ');
            let doc = wcs(vec![step(
                frame2d("pixel", ["a", "b"], [unit, "b"], ["a", "b"]),
                None,
            )]);
            assert_matches(&format!("string-{name}-unit"), &written(2, "wcs", &doc));
        }
    }

    /// The `imaging_wcs` corpus document: remap_axes integers, Chebyshev
    /// polynomials with ndarray rows and domains, affine, projection,
    /// rotation, a celestial frame with an empty `frame_attributes` mapping,
    /// tagged and quoted strings, at each Indent.
    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn imaging_wcs_matches_the_oracle_at_each_indent() {
        let tree = imaging_wcs();
        for indent in [1, 2, 4, 9, 10] {
            assert_matches(
                &format!("settings-indent-{indent}"),
                &written(indent, "wcs", &tree),
            );
        }
    }

    fn imaging_wcs() -> KeyMap {
        let chebyshev = |rows: &[&[f64]]| {
            let mut km = transform("ortho_polynomial-1.0.0");
            put_str(&mut km, "polynomial_type", "chebyshev", false, None);
            put_km(&mut km, "coefficients", ndarray_2d(rows));
            let mut domain = seq();
            domain.put_1d("DOMAIN_1", &[-2.0, 1.5], None).unwrap();
            domain.put_1d("DOMAIN_2", &[-2.5, 2.5], None).unwrap();
            put_km(&mut km, "domain", domain);
            km
        };
        let mut remap = transform("remap_axes-1.3.0");
        remap.put_0i("n_inputs", 2, None).unwrap();
        remap.put_1i("mapping", &[0, 1, 0, 1], None).unwrap();
        let distortion = compound(
            "compose",
            vec![
                remap,
                compound(
                    "concatenate",
                    vec![
                        chebyshev(&[&[-2.0, -0.2], &[0.11, 0.0], &[0.0, 0.001]]),
                        chebyshev(&[&[5.1, 0.13, 0.0], &[-0.55, 0.0, -0.002]]),
                    ],
                ),
            ],
        );

        let mut affine = transform("affine-1.3.0");
        put_km(
            &mut affine,
            "matrix",
            ndarray_2d(&[
                &[1.2905515697359999e-05, 5.9525007864732012e-06],
                &[5.0226382102764998e-06, -1.2644844123757001e-05],
            ]),
        );
        put_km(&mut affine, "translation", ndarray_1d(&[0.0, 0.0]));
        let mut gnomonic = transform("gnomonic-1.2.0");
        put_str(&mut gnomonic, "direction", "pix2sky", false, None);
        let mut rotate = transform("rotate3d-1.2.0");
        rotate.put_0d("phi", 107.74366031214785, None).unwrap();
        rotate.put_0d("theta", 161.21975751091983, None).unwrap();
        rotate.put_0d("psi", -73.146083865496408, None).unwrap();
        put_str(&mut rotate, "direction", "xzx", false, None);
        let sky = compound(
            "compose",
            vec![
                compound(
                    "compose",
                    vec![
                        compound(
                            "compose",
                            vec![
                                compound("concatenate", vec![shift(-2048.0), shift(-1024.0)]),
                                affine,
                            ],
                        ),
                        gnomonic,
                    ],
                ),
                rotate,
            ],
        );

        let mut icrs = node(Some(&format!("{GWCS}celestial_frame-1.0.0")));
        put_str(&mut icrs, "name", "icrs", false, None);
        put_strs(&mut icrs, "axes_names", &["lon", "lat"], false, None);
        let mut reference = node(Some(
            "tag:astropy.org:astropy/coordinates/frames/icrs-1.1.0",
        ));
        put_km(&mut reference, "frame_attributes", node(None));
        put_km(&mut icrs, "reference_frame", reference);
        put_strs(&mut icrs, "unit", &["deg", "deg"], false, Some(UNIT));
        put_strs(
            &mut icrs,
            "axis_physical_types",
            &["pos.eq.ra", "pos.eq.dec"],
            true,
            None,
        );

        wcs(vec![
            step(
                frame2d(
                    "detector",
                    ["x", "y"],
                    ["pixel", "pixel"],
                    ["custom:x", "custom:y"],
                ),
                Some(distortion),
            ),
            step(
                frame2d(
                    "undistorted_frame",
                    ["undist_x", "undist_y"],
                    ["pixel", "pixel"],
                    ["custom:undist_x", "custom:undist_y"],
                ),
                Some(sky),
            ),
            step(icrs, None),
        ])
    }

    /// A polynomial of `ncoeff` coefficients between frames `pixel` and
    /// `world`, the first name lengthened by `pad` characters: documents of
    /// about the size of libyaml's output buffer and larger, whose flow
    /// sequence of doubles is folded at the width.
    fn size_poly(ncoeff: usize, pad: usize) -> KeyMap {
        let coeffs: Vec<f64> = (0..ncoeff).map(|i| 0.25 + 1.5 * i as f64).collect();
        let mut poly = transform("polynomial-1.2.0");
        put_km(&mut poly, "coefficients", ndarray_1d(&coeffs));
        let first = format!("pixel{}", "x".repeat(pad));
        wcs(vec![
            step(frame_1d(&first), Some(poly)),
            step(frame_1d("world"), None),
        ])
    }

    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn documents_longer_than_the_buffer_match_the_oracle() {
        for (name, ncoeff, pad) in [
            ("size-poly-1639", 1639, 0),
            ("size-poly-1640", 1640, 0),
            ("size-poly-1641", 1641, 0),
            ("size-poly-1642", 1642, 0),
            ("size-poly-1700", 1700, 0),
            ("size-poly-1700-dom4", 1700, 4),
            ("size-poly-1650-dom7", 1650, 7),
            ("size-poly-5000", 5000, 0),
        ] {
            assert_matches(name, &written(2, "wcs", &size_poly(ncoeff, pad)));
        }
    }

    /// `size-chain-120`: 120 transforms composed one at a time, nested 119
    /// composes deep, 68706 bytes.
    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn a_deep_chain_matches_the_oracle() {
        let mut chain = shift(0.5);
        for j in 0..60 {
            let j = f64::from(j);
            if j > 0.0 {
                chain = compound("compose", vec![chain, shift(2.0 * j + 0.5)]);
            }
            chain = compound("compose", vec![chain, scale(2.0 * j + 3.0)]);
        }
        let doc = wcs(vec![
            step(frame_1d("pixel"), Some(chain)),
            step(frame_1d("world"), None),
        ]);
        assert_matches("size-chain-120", &written(2, "wcs", &doc));
    }

    /// An entry of a type the tree never holds is C's internal error.
    #[test]
    fn an_unexpected_entry_type_is_an_internal_error() {
        let mut km = transform("scale-1.2.0");
        km.put_0f("factor", 2.5, None).unwrap();
        let mut base = ChannelBase::with_string_sink();
        let err = write_values(&mut base, 2, "transform", &km).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Inter);
        assert_eq!(
            err.message(),
            "astWrite(YamlChan): Unexpected keymap data type (internal AST programming error)."
        );
    }

    /// A string has no form as a sequence element.
    #[test]
    fn a_string_in_a_sequence_is_an_internal_error() {
        let mut list = seq();
        list.put_0c("ITEM_1", "a", None).unwrap();
        let mut km = transform("scale-1.2.0");
        put_km(&mut km, "list", list);
        let mut base = ChannelBase::with_string_sink();
        let err = write_values(&mut base, 2, "transform", &km).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Inter);
    }

    /// Only an entry named exactly YAMLSEQ or YAMLTAG, or holding `_QUOTE`,
    /// `_TAG` or `_SEQ` anywhere in its key, is not written.
    #[test]
    fn metadata_keys_are_matched_as_c_matches_them() {
        let mut km = node(None);
        km.put_0i("a_TAGGED", 1, None).unwrap();
        km.put_0i("b_QUOTED", 1, None).unwrap();
        km.put_0i("YAMLSEQX", 1, None).unwrap();
        km.put_0i("c", 1, None).unwrap();
        km.put_0i("d_SEQUENCE", 1, None).unwrap();
        let text = written(2, "x", &km);
        assert!(
            text.contains("\nx:\n  YAMLSEQX: 1\n  c: 1\n...\n"),
            "{text}"
        );
    }

    /// `permmap-one-output`: a remap_axes whose `mapping` has one element,
    /// written as a sequence because of its `mapping_SEQ` entry, and a
    /// constant of a bad value.
    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn a_vector_of_one_element_matches_the_oracle() {
        let remap = |n_inputs: i32, mapping: &[i32]| {
            let mut km = transform("remap_axes-1.3.0");
            km.put_0i("n_inputs", n_inputs, None).unwrap();
            km.put_1i("mapping", mapping, None).unwrap();
            if mapping.len() == 1 {
                km.put_0i(&format!("mapping{SEQ_SUFFIX}"), 1, None).unwrap();
            }
            km
        };
        let mut constant = transform("constant-1.4.0");
        constant.put_0d("value", BAD_VALUE, None).unwrap();
        constant.put_0i("dimensions", 1, None).unwrap();
        let mut identity = transform("identity-1.2.0");
        identity.put_0i("n_dims", 1, None).unwrap();
        let mut tree = transform("remap_axes-1.3.0");
        put_km(
            &mut tree,
            "inverse",
            compound(
                "compose",
                vec![
                    remap(1, &[0, 0]),
                    compound("concatenate", vec![constant, identity]),
                ],
            ),
        );
        tree.put_0i("n_inputs", 2, None).unwrap();
        tree.put_1i("mapping", &[1], None).unwrap();
        tree.put_0i(&format!("mapping{SEQ_SUFFIX}"), 1, None)
            .unwrap();
        assert_matches("permmap-one-output", &written(2, "transform", &tree));

        // Without the `_SEQ` entry the one value is a scalar.
        tree.map_remove(&format!("mapping{SEQ_SUFFIX}")).unwrap();
        let text = written(2, "transform", &tree);
        assert!(text.contains("\n  mapping: 1\n"), "{text}");
    }

    /// `corpus-alias`: one-dimensional frames, whose axis name, tagged unit
    /// and quoted physical type are sequences of one string.
    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn one_string_sequences_match_the_oracle() {
        let frame1d = |name: &str, axis: &str| {
            let mut frame = frame(name);
            put_strs(&mut frame, "axes_names", &[axis], false, None);
            put_strs(&mut frame, "unit", &["pixel"], false, Some(UNIT));
            put_strs(
                &mut frame,
                "axis_physical_types",
                &[&format!("custom:{axis}")],
                true,
                None,
            );
            frame
        };
        let doc = wcs(vec![
            step(
                frame1d("pixel", "x"),
                Some(compound("compose", vec![shift(4.0), shift(4.0)])),
            ),
            step(frame1d("world", "y"), None),
        ]);
        assert_matches("corpus-alias", &written(2, "wcs", &doc));
    }

    /// Paths no oracle document reaches: keys that cannot be plain before a
    /// mapping (written with the `!` tag), tags given without their prefix,
    /// a tagged sequence, and numbers, a KeyMap, a one-element vector and a
    /// vector of KeyMaps as sequence elements.
    ///
    /// The expected text is what libyaml 0.2.7 writes for the same events.
    // The events were emitted with C and libyaml by a scratch program that
    // calls `yaml_emitter_emit` with the flags of `StartYamlMapping`,
    // `StartYamlSequence`, `StoreYaml0C`, `StoreYaml0D`, `StoreYaml0I` and
    // `StoreYaml1I` for this tree.
    #[test]
    fn sequences_short_tags_and_node_keys_match_libyaml() {
        let small = |n: i32| {
            let mut km = node(None);
            km.put_0i("n", n, None).unwrap();
            km
        };
        let mut x = node(Some("asdf/transform/a-1.0.0"));
        let mut astropy = node(Some("astropy/b-1.0"));
        astropy.put_0i("n", 1, None).unwrap();
        put_km(&mut x, "a: b", astropy);
        put_km(&mut x, "", node(None));
        put_str(&mut x, "s", "pixel", false, Some("asdf/unit/unit-1.0.0"));
        let mut list = seq();
        list.put_0c(YAMLTAG, "asdf/core/list-1.0.0", None).unwrap();
        list.put_0d("ITEM_1", 2.5, None).unwrap();
        list.put_0i("ITEM_2", 3, None).unwrap();
        put_km(&mut list, "ITEM_3", small(1));
        list.put_1i("ITEM_4", &[7], None).unwrap();
        list.put_0i(&format!("ITEM_4{SEQ_SUFFIX}"), 1, None)
            .unwrap();
        put_kms(&mut list, "ITEM_5", vec![small(1), small(2)]);
        put_km(&mut x, "list", list);
        let mut l2 = seq();
        l2.put_0c(YAMLTAG, "astropy/c", None).unwrap();
        l2.put_0d("ITEM_1", 1.0, None).unwrap();
        put_km(&mut x, "l2", l2);
        let expected = "\
#ASDF 1.0.0
#ASDF_STANDARD 1.5.0
%YAML 1.1
%TAG ! tag:stsci.edu:asdf/
--- !core/asdf-1.1.0
x: !transform/a-1.0.0
  ! 'a: b': !<tag:astropy.org:astropy/b-1.0>
    n: 1
  ! '': {}
  s: !unit/unit-1.0.0 pixel
  list: !core/list-1.0.0
  - 2.5
  - 3
  - n: 1
  - [7]
  - - n: 1
    - n: 2
  l2: !<tag:stsci.edu:astropy/c>
  - 1.0
...
";
        assert_eq!(written(2, "x", &x), expected);
    }

    /// An event the emitter refuses is reported as the C library reports
    /// it.
    #[test]
    fn a_refused_event_is_a_libyaml_error() {
        let mut buf = Vec::new();
        let mut emitter = Emitter::new();
        emitter.set_output(&mut buf);
        let mut out = Out { emitter };
        out.emit(Event::stream_start(Encoding::Utf8)).unwrap();
        let err = out
            .emit(Event::scalar(
                None,
                Some(""),
                "x",
                false,
                false,
                ScalarStyle::Plain,
            ))
            .unwrap_err();
        assert_eq!(err.code(), ErrorCode::Lyaml);
        assert_eq!(
            err.message(),
            "astWrite(YamlChan): Failed to emit YAML event."
        );
        assert_eq!(
            err.context(),
            ["libyaml emitter: tag value must not be empty"]
        );
    }

    /// A sink that fails on the first line gives its own error, and nothing
    /// more is written.
    #[test]
    fn a_sink_failing_on_the_header_gives_its_own_error() {
        let mut base = ChannelBase::default();
        base.set_sink_file("/nonexistent-directory/out.asdf");
        let err = write_values(&mut base, 2, "transform", &scale(2.5)).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Wrerr);
        assert!(
            err.message().starts_with(
                "astWrite(YamlChan): Failed to open output SinkFile \
                 '/nonexistent-directory/out.asdf' - "
            ),
            "{}",
            err.message()
        );
        assert!(err.context().is_empty(), "{:?}", err.context());
    }

    /// A sink that fails once the document has started makes the emitter
    /// fail, reported after the sink's own messages.
    #[test]
    fn a_sink_failing_part_way_is_a_libyaml_error_after_its_own() {
        let base = ChannelBase::with_string_sink();
        let mut sink = LineSink {
            base: &base,
            line: Vec::new(),
            error: Some(AstError::new(ErrorCode::Wrerr, "the sink failed").with_context("more")),
        };
        let tree = scale(2.5);
        let result = emit_document(&mut sink, 2, ASDF_DIRECTIVES.as_ref(), |out| {
            write_yaml_object(out, Some("transform"), &tree)
        });
        assert!(result.is_err());
        let err = finish(result, sink.error.take()).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Lyaml);
        assert_eq!(err.message(), "the sink failed");
        assert_eq!(
            err.context(),
            [
                "more",
                "astWrite(YamlChan): Failed to emit YAML event.",
                "libyaml emitter: write error",
            ]
        );
        assert_eq!(base.into_string(), "");
    }
}
