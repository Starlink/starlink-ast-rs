// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The tree of KeyMaps that a [`YamlChan`](super::YamlChan) read builds from
//! the YAML events.
//!
//! The top-level YAML mapping becomes a KeyMap, and so does each mapping in
//! it, held by its parent under the mapping's key.
//! Every such KeyMap is sorted by [`SortBy::KeyAgeDown`], so its keys come
//! back in document order, and holds the mapping's tag under
//! [`ASDF_CLASS_KEY`], or [`ANON_TYPE`] if it has none.
//! A scalar is stored as a double, an integer, a byte (`True` and `False`) or
//! a string.
//! A number is a double if it has a decimal point or an exponent, or is too
//! large for an integer, and an integer otherwise; an `e` in a hexadecimal
//! number is a digit, not an exponent.
//! YAML 1.1, and so PyYAML, takes a number with an exponent but no decimal
//! point, such as `1e+20`, to be a string; reading it as a double is AST's
//! extension, as YAML 1.2's core schema reads it.
//! The YAML 1.1 spellings of NaN (`.nan`, `.NaN`, `.NAN`) in a plain scalar
//! are a double that is bad, and those of the infinities (`.inf`, `.Inf`,
//! `.INF`, signed or not) are infinite doubles; quoted, they are strings, and
//! `nan` and `inf` are strings, as YAML takes them to be.
//! A quoted number is read as a number, although YAML takes it to be a string.
//! The text of a quoted scalar that is the first value of an entry of a
//! mapping's KeyMap is also kept, in a KeyMap under [`SOURCE_TEXT`] in the
//! mapping's KeyMap, keyed by the entry, so that a NATIVE Object can be read
//! from the text written rather than from the value read; so is the text of
//! a plain decimal integer too large for an integer, which is stored as a
//! double, so that a NATIVE 64-bit integer keeps all its digits.
//! A sequence of numbers or of strings becomes a vector entry, a sequence of
//! mappings a vector of KeyMaps, and any other sequence a KeyMap of its own.
//! An anchor keeps a copy of the entry it names, under the anchor's name, and
//! an alias stores a copy of that copy.
//!
//! Reading stops when a mapping tagged as a GWCS `wcs` object ends: no further
//! event is asked for, so whatever follows it in the source, such as the
//! binary blocks of an ASDF file, is never read, and the mappings that enclose
//! it are returned as far as they have been read.
//!
//! The YAML may nest mappings and sequences at most [`MAX_YAML_NESTING`]
//! deep, and its anchors and aliases may copy at most [`MAX_YAML_COPIED_VALUES`]
//! values in all; both limits are the port's own.
//! The texts kept for quoted scalars count towards neither.

// C: yamlchan.c ReadValues (:12151), ReadYAMLMapping (:12843), ReadYAMLItem
// (:12776), ReadYAMLEvent (:12597), ReadYAMLSequence (:12948), ReadYAMLAlias
// (:12472), StoreAnchor (:14698) and PutIntoKeyMap (:7524), one function each.
// The work the recursive ones do around their recursive calls is in functions
// of its own, kept out of line, so that the frames held across the recursion
// stay small enough for YAML nested `MAX_YAML_NESTING` deep to be read on a
// small stack in an unoptimized build.
//
// C's `astOK` loop conditions become `?`: an error ends the read at once, where
// C lets each loop see the bad status and fall out, returning what it has
// built, which its caller then discards.
//
// C copies too: `astMapCopyEntry` copies an entry's Objects with `astCopy`
// (keymap.c `CopyMapEntry`, :2575 and :2584), so anchors that each alias the one
// before several times grow exponentially in C as in the port.
// `MAX_YAML_COPIED_VALUES` bounds what the port copies.

use super::events::{EventReader, YamlEvent};
use super::{YamlEncoding, read_error};
use crate::constants::{BAD_VALUE, MAX_YAML_COPIED_VALUES, MAX_YAML_NESTING};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::fitschan::chr_match;
use crate::keymap::{AstType, KeyMap, SortBy};
use crate::serial::AnyObject;
use crate::text::chr2double;

/// The key under which the KeyMap of a YAML mapping holds the mapping's tag.
pub(super) const ASDF_CLASS_KEY: &str = "ASDFclass";

/// The value of [`ASDF_CLASS_KEY`] for a mapping with no tag.
// C: ANON_TYPE.
pub(super) const ANON_TYPE: &str = "<anonymous>";

/// The value of [`ASDF_CLASS_KEY`] for a KeyMap that holds a sequence.
// C: SEQ_TYPE.
pub(super) const SEQ_TYPE: &str = "<sequence>";

/// The key under which a KeyMap being filled records the key last stored by
/// [`put_into_key_map`].
const PREVIOUS_KEY: &str = "PREVIOUS_KEY";

/// The key under which the KeyMap of a YAML mapping holds the text of each of
/// its quoted scalars, keyed by the entry holding the value read from it.
// C: SOURCE_TEXT.
pub(super) const SOURCE_TEXT: &str = "SOURCE_TEXT";

/// The text of a bad value.
// C: AST__BAD_STRING (keymap.h).
const BAD_STRING: &str = "<bad>";

// C: STARLINK_TAG, ASTROPY_TAG, STSCI_TAG and GWCS_TAG"wcs-".
const STARLINK_TAG: &str = "tag:starlink.ac.uk:";
pub(super) const ASTROPY_TAG: &str = "tag:astropy.org:";
pub(super) const STSCI_TAG: &str = "tag:stsci.edu:";
const GWCS_WCS_TAG: &str = "tag:stsci.edu:gwcs/wcs-";

/// The state of one read.
// C: the YamlChan fields `anchors`, `gotwcs` and `defenc`, which `Read`
// (:1715) resets at the start of every read; `depth` and `copied_values` count
// towards the port's own limits.
#[derive(Debug)]
pub(super) struct ReadState {
    /// A copy of the entry each anchor names, keyed by the anchor's name.
    pub(super) anchors: KeyMap,
    /// Whether a mapping tagged as a GWCS `wcs` object has ended.
    pub(super) got_wcs: bool,
    /// The encoding the tags read so far indicate.
    pub(super) default_encoding: Option<YamlEncoding>,
    /// The number of mappings and sequences being read.
    depth: usize,
    /// The number of values anchors and aliases have copied.
    copied_values: usize,
}

impl ReadState {
    /// The state at the start of a read.
    pub(super) fn new() -> Self {
        ReadState {
            anchors: KeyMap::new(),
            got_wcs: false,
            default_encoding: None,
            depth: 0,
            copied_values: 0,
        }
    }
}

/// A value for [`put_into_key_map`] to store.
// C passes a type code and a pointer; these are the types its callers pass.
enum Value {
    Object(Box<KeyMap>),
    Int(i32),
    Double(f64),
    String(String),
    Byte(u8),
}

/// The KeyMap tree of the YAML document `events` delivers, built until the end
/// of the document or of its first GWCS `wcs` object.
///
/// # Errors
///
/// - [`ErrorCode::Yaml`] if the events are not those of a single document
///   whose top level is a mapping, or a limit is exceeded.
/// - [`ErrorCode::Lyaml`] if the YAML parser fails.
/// - [`ErrorCode::Basdf`] for an alias to an anchor that names no entry.
// C: ReadValues (:12151).
pub(super) fn read_values(
    events: &mut EventReader<'_>,
    state: &mut ReadState,
) -> AstResult<KeyMap> {
    let mut result = None;

    // What is looked for next: 0 the stream start, 1 the document start, 2
    // the top-level mapping, 3 the document end and 4 the stream end.
    let mut stage = 0;
    while !state.got_wcs {
        let event = events.next()?;
        match stage {
            0 => {
                if event != YamlEvent::StreamStart {
                    return Err(read_error(
                        ErrorCode::Yaml,
                        "Cannot interpret the supplied YAML text: expected a \
                         stream-start event.",
                    ));
                }
                stage = 1;
            }
            1 => {
                if event != YamlEvent::DocumentStart {
                    return Err(read_error(
                        ErrorCode::Yaml,
                        "Cannot interpret the supplied YAML text: expected a \
                         document-start event.",
                    ));
                }
                stage = 2;
            }
            2 => {
                if !matches!(event, YamlEvent::MappingStart { .. }) {
                    return Err(read_error(
                        ErrorCode::Yaml,
                        "Cannot interpret the supplied YAML text: expected a \
                         mapping-start event.",
                    ));
                }
                result = Some(read_yaml_mapping(events, state)?);
                stage = 3;
            }
            3 => {
                if event != YamlEvent::DocumentEnd {
                    return Err(read_error(
                        ErrorCode::Yaml,
                        "Cannot interpret the supplied YAML text: expected a \
                         document-end event.",
                    ));
                }
                stage = 4;
            }
            4 => {
                if event != YamlEvent::StreamEnd {
                    return Err(read_error(
                        ErrorCode::Yaml,
                        "Cannot interpret the supplied YAML text: expected a \
                         stream-end event.",
                    ));
                }
                stage = 5;
                break;
            }
            _ => {
                return Err(read_error(
                    ErrorCode::Inter,
                    &format!(
                        "Illegal state {stage} in ReadValues (internal AST programming error)."
                    ),
                ));
            }
        }
    }

    if !state.got_wcs && stage != 5 {
        return Err(read_error(
            ErrorCode::Inter,
            &format!("Illegal final state {stage} in ReadValues (internal AST programming error)."),
        ));
    }

    // C returns NULL here only when `gotwcs` was already set on entry, which a
    // read's fresh state never has.
    match result {
        Some(km) => Ok(*km),
        None => Err(read_error(
            ErrorCode::Inter,
            "No YAML mapping was read in ReadValues (internal AST programming error).",
        )),
    }
}

/// Count one more mapping or sequence being read, failing if that nests it
/// deeper than [`MAX_YAML_NESTING`].
// Port-only. The count is not restored after an error, which ends the read.
fn enter(state: &mut ReadState) -> AstResult<()> {
    if state.depth >= MAX_YAML_NESTING {
        return Err(nested_too_deep());
    }
    state.depth += 1;
    Ok(())
}

/// The error for YAML nested deeper than [`MAX_YAML_NESTING`].
fn nested_too_deep() -> AstError {
    read_error(
        ErrorCode::Yaml,
        &format!("YAML nested more than {MAX_YAML_NESTING} deep cannot be read."),
    )
}

/// The KeyMap holding the YAML mapping whose start event has just been read,
/// reading up to and including its end event.
// C: ReadYAMLMapping (:12843). C's test for a key with no text cannot fail
// here, as a scalar event always has a value.
fn read_yaml_mapping(
    events: &mut EventReader<'_>,
    state: &mut ReadState,
) -> AstResult<Box<KeyMap>> {
    enter(state)?;
    let mut result = sorted_key_map();
    while !state.got_wcs {
        match next_key(events)? {
            Some(id) => read_yaml_item(events, state, &mut result, &id)?,
            None => break,
        }
    }
    finish_mapping(state, result)
}

/// The key of the next item of a mapping, or `None` at the mapping's end.
#[inline(never)]
fn next_key(events: &mut EventReader<'_>) -> AstResult<Option<String>> {
    match events.next()? {
        YamlEvent::Scalar { value, .. } => Ok(Some(value)),
        YamlEvent::MappingEnd => Ok(None),
        _ => Err(read_error(
            ErrorCode::Yaml,
            "Cannot interpret the supplied YAML text:  unexpected event encountered.",
        )),
    }
}

/// `km`, the KeyMap of a mapping that has been read, made ready to store.
#[inline(never)]
fn finish_mapping(state: &mut ReadState, mut km: Box<KeyMap>) -> AstResult<Box<KeyMap>> {
    km.map_remove(PREVIOUS_KEY)?;
    state.depth -= 1;
    Ok(km)
}

/// An empty KeyMap sorted by [`SortBy::KeyAgeDown`].
fn sorted_key_map() -> Box<KeyMap> {
    let mut km = Box::new(KeyMap::new());
    km.set_sort_by(SortBy::KeyAgeDown);
    km
}

/// Read the value of the item `id` of a YAML mapping, whose key has just been
/// read, into `km`.
// C: ReadYAMLItem (:12776).
fn read_yaml_item(
    events: &mut EventReader<'_>,
    state: &mut ReadState,
    km: &mut KeyMap,
    id: &str,
) -> AstResult<()> {
    let event = events.next()?;
    let scalar = keepable_text(&event);
    read_yaml_event(events, state, event, km, id)?;
    match scalar {
        Some((text, quoted)) => store_source_text(km, &text, quoted),
        None => Ok(()),
    }
}

/// The text of `event` and whether it is quoted, if it is a scalar whose text
/// [`store_source_text`] may keep: a quoted one or a plain decimal integer.
#[inline(never)]
fn keepable_text(event: &YamlEvent) -> Option<(String, bool)> {
    match event {
        YamlEvent::Scalar { value, quoted, .. } if *quoted || is_decimal_integer(value) => {
            Some((value.clone(), *quoted))
        }
        _ => None,
    }
}

/// Whether `text` is a plain decimal integer: an optional sign and one or
/// more digits.
fn is_decimal_integer(text: &str) -> bool {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Keep `text`, the text of the scalar whose value has just been stored in
/// `km`, in the KeyMap under [`SOURCE_TEXT`] in `km`, under the key of the
/// entry the value was stored in, if the value is the entry's first and the
/// scalar is quoted, or is a plain decimal integer stored as a double for
/// being too large for an integer. A mapping with an entry of its own
/// named [`SOURCE_TEXT`] that is not a KeyMap keeps no texts.
// C: StoreSourceText (:14579).
#[inline(never)]
fn store_source_text(km: &mut KeyMap, text: &str, quoted: bool) -> AstResult<()> {
    let integer = !quoted && is_decimal_integer(text);
    if !quoted && !integer {
        return Ok(());
    }
    let Some(key) = km.get_0c(PREVIOUS_KEY)? else {
        return Ok(());
    };
    if integer && km.map_type(&key)? != AstType::Double {
        return Ok(());
    }
    if km.map_length(&key)? != 1 {
        return Ok(());
    }
    if !km.map_has_key(SOURCE_TEXT)? {
        km.put_0a(
            SOURCE_TEXT,
            AnyObject::KeyMap(Box::new(KeyMap::new())),
            None,
        )?;
    }
    if let Some(AnyObject::KeyMap(texts)) = km.object_mut(SOURCE_TEXT) {
        if !texts.map_has_key(&key)? {
            texts.put_0c(&key, text, None)?;
        }
    }
    Ok(())
}

/// Store under `id` in `km` the value that `event` starts, reading the rest of
/// it, and record it under the event's anchor if it has one.
// C: ReadYAMLEvent (:12597).
fn read_yaml_event(
    events: &mut EventReader<'_>,
    state: &mut ReadState,
    event: YamlEvent,
    km: &mut KeyMap,
    id: &str,
) -> AstResult<()> {
    let anchor = match start_value(state, event, km, id)? {
        Start::Stored(anchor) => anchor,
        Start::Mapping { anchor, tag } => {
            let kmval = read_yaml_mapping(events, state)?;
            store_mapping(state, km, id, kmval, tag)?;
            anchor
        }
        Start::Sequence(anchor) => {
            read_yaml_sequence(events, state, km, id)?;
            anchor
        }
    };
    store_anchor(state, anchor.as_deref(), km, id)
}

/// What [`start_value`] did with the event that starts a value.
enum Start {
    /// The value is stored; it has this anchor, if any.
    Stored(Option<String>),
    /// The value is a mapping with this anchor and tag, still to be read.
    Mapping {
        anchor: Option<String>,
        tag: Option<String>,
    },
    /// The value is a sequence with this anchor, still to be read.
    Sequence(Option<String>),
}

/// Store under `id` in `km` the value `event` starts if it is a scalar or an
/// alias, and say what remains to be read.
// Part of C's ReadYAMLEvent.
#[inline(never)]
fn start_value(
    state: &mut ReadState,
    event: YamlEvent,
    km: &mut KeyMap,
    id: &str,
) -> AstResult<Start> {
    match event {
        YamlEvent::MappingStart { anchor, tag } => {
            note_encoding(state, tag.as_deref());
            Ok(Start::Mapping { anchor, tag })
        }
        YamlEvent::Scalar {
            anchor,
            value,
            quoted,
            ..
        } => {
            store_scalar(km, id, value, quoted)?;
            Ok(Start::Stored(anchor))
        }
        YamlEvent::SequenceStart { anchor, .. } => Ok(Start::Sequence(anchor)),
        YamlEvent::Alias { anchor } => {
            read_yaml_alias(state, km, id, &anchor)?;
            Ok(Start::Stored(None))
        }
        other => Err(read_error(
            ErrorCode::Yaml,
            &format!(
                "Cannot interpret the supplied YAML text: Unexpected item of type '{}'.",
                other.c_name()
            ),
        )),
    }
}

/// Record the encoding the tag `class` of a mapping indicates, if any.
// Part of C's ReadYAMLEvent.
fn note_encoding(state: &mut ReadState, class: Option<&str>) {
    if let Some(class) = class {
        if class.contains(STARLINK_TAG) {
            state.default_encoding = Some(YamlEncoding::Native);
        } else if class.contains(ASTROPY_TAG) || class.contains(STSCI_TAG) {
            state.default_encoding = Some(YamlEncoding::Asdf);
        }
    }
}

/// Store under `id` in `km` the KeyMap `kmval` of a mapping whose tag is
/// `class`, noting the end of a WCS.
// Part of C's ReadYAMLEvent, after the mapping is read.
#[inline(never)]
fn store_mapping(
    state: &mut ReadState,
    km: &mut KeyMap,
    id: &str,
    mut kmval: Box<KeyMap>,
    class: Option<String>,
) -> AstResult<()> {
    kmval.put_0c(ASDF_CLASS_KEY, class.as_deref().unwrap_or(ANON_TYPE), None)?;
    put_into_key_map(km, id, Value::Object(kmval))?;
    if class.is_some_and(|class| class.starts_with(GWCS_WCS_TAG)) {
        state.got_wcs = true;
    }
    Ok(())
}

/// The value of `text` if it is a YAML 1.1 spelling of NaN, which is
/// [`BAD_VALUE`], or of an infinity.
// C: ReadSpecialDouble.
fn read_special_double(text: &str) -> Option<f64> {
    if matches!(text, ".nan" | ".NaN" | ".NAN") {
        return Some(BAD_VALUE);
    }
    let (sign, rest) = match text.as_bytes().first() {
        Some(b'-') => (-1.0, &text[1..]),
        Some(b'+') => (1.0, &text[1..]),
        _ => (1.0, text),
    };
    matches!(rest, ".inf" | ".Inf" | ".INF").then_some(sign * f64::INFINITY)
}

/// Store under `id` in `km` the scalar `text`, typed as described in the
/// module documentation; `quoted` says whether the scalar was quoted.
// Part of C's ReadYAMLEvent.
fn store_scalar(km: &mut KeyMap, id: &str, text: String, quoted: bool) -> AstResult<()> {
    let dval = chr2double(&text);
    let special = if quoted {
        None
    } else {
        read_special_double(&text)
    };
    let value = if let Some(special) = special {
        Value::Double(special)
    } else if dval != BAD_VALUE && dval.is_finite() {
        // `chr2double` reads hexadecimal, whose digits may include `e`.
        if text.contains('.')
            || (text.contains(['e', 'E']) && !text.contains(['x', 'X']))
            || dval < f64::from(i32::MIN)
            || dval > f64::from(i32::MAX)
        {
            Value::Double(dval)
        } else {
            Value::Int(dval as i32)
        }
    } else if chr_match(&text, BAD_STRING) {
        Value::Double(BAD_VALUE)
    } else if chr_match(&text, "False") {
        Value::Byte(0)
    } else if chr_match(&text, "True") {
        Value::Byte(1)
    } else {
        Value::String(text)
    };
    put_into_key_map(km, id, value)
}

/// Store under `id` in `km` the YAML sequence whose start event has just been
/// read, reading up to and including its end event.
///
/// A sequence of single numbers or of single strings becomes a vector entry,
/// and a sequence of KeyMaps a vector of KeyMaps.
/// A sequence of two or more sequences that are each stored as a KeyMap
/// becomes one KeyMap holding the entries of them all.
/// Any other sequence is stored as a KeyMap with an entry `<id>_<i>` for each
/// element `i`, counted from zero, and [`ASDF_CLASS_KEY`] set to `<sequence>`.
/// If `km` already holds `id`, the sequence is an element of an enclosing one,
/// and is appended to it as such a KeyMap.
// C: ReadYAMLSequence (:12948).
fn read_yaml_sequence(
    events: &mut EventReader<'_>,
    state: &mut ReadState,
    km: &mut KeyMap,
    id: &str,
) -> AstResult<()> {
    enter(state)?;
    let mut seq = SequenceStage::new();
    while let Some(event) = next_element(events)? {
        let key = seq.next_key(id);
        read_yaml_event(events, state, event, &mut seq.stage, &key)?;
        seq.classify(&key)?;
    }
    store_sequence(km, id, seq)?;
    state.depth -= 1;
    Ok(())
}

/// The event that starts the next element of a sequence, or `None` at the
/// sequence's end.
#[inline(never)]
fn next_element(events: &mut EventReader<'_>) -> AstResult<Option<YamlEvent>> {
    Ok(match events.next()? {
        YamlEvent::SequenceEnd => None,
        event => Some(event),
    })
}

/// The elements of a YAML sequence being read, and what they have in common.
// Part of C's ReadYAMLSequence: its staging KeyMap and its flags.
struct SequenceStage {
    /// The elements, each under its own key.
    stage: Box<KeyMap>,
    nval: usize,
    alltext: bool,
    allnum: bool,
    allobj: bool,
    allseq: bool,
}

impl SequenceStage {
    fn new() -> Self {
        SequenceStage {
            stage: sorted_key_map(),
            nval: 0,
            alltext: true,
            allnum: true,
            allobj: true,
            allseq: true,
        }
    }

    /// The key of the next element of the sequence of the item `id`.
    fn next_key(&mut self, id: &str) -> String {
        let key = format!("{id}_{}", self.nval);
        self.nval += 1;
        key
    }

    /// Clear the flags the element just stored under `key` does not share.
    #[inline(never)]
    fn classify(&mut self, key: &str) -> AstResult<()> {
        if self.stage.map_length(key)? == 1 {
            match self.stage.map_type(key)? {
                AstType::Double | AstType::Float | AstType::Int | AstType::SInt | AstType::Byte => {
                    self.alltext = false;
                    self.allobj = false;
                    self.allseq = false;
                }
                AstType::String => {
                    self.allnum = false;
                    self.allobj = false;
                    self.allseq = false;
                }
                AstType::Object => {
                    self.allnum = false;
                    self.alltext = false;
                    let subclass = match first_key_map(&self.stage, key) {
                        Some(subkm) => subkm.get_0c(ASDF_CLASS_KEY)?,
                        None => None,
                    };
                    match subclass {
                        None => {
                            return Err(read_error(
                                ErrorCode::Inter,
                                "No ASDFclass found in KeyMap (internal AST programming error)",
                            ));
                        }
                        Some(class) if class != SEQ_TYPE => self.allseq = false,
                        Some(_) => {}
                    }
                }
                _ => {
                    self.allnum = false;
                    self.alltext = false;
                    self.allobj = false;
                    self.allseq = false;
                }
            }
        } else {
            self.allnum = false;
            self.alltext = false;
            self.allobj = false;
        }
        Ok(())
    }
}

/// Store the sequence `seq` read for the item `id` in `km`.
// Part of C's ReadYAMLSequence, after the sequence is read.
#[inline(never)]
fn store_sequence(km: &mut KeyMap, id: &str, seq: SequenceStage) -> AstResult<()> {
    let SequenceStage {
        mut stage,
        nval,
        alltext,
        allnum,
        allobj,
        allseq,
    } = seq;
    let ty = km.map_type(id)?;
    if ty != AstType::BadType {
        if ty != AstType::Object {
            return Err(read_error(
                ErrorCode::Inter,
                &format!(
                    "The container for the nested YAML sequence named '{id}' should be a \
                     KeyMap but has type {} (internal AST programming error).",
                    ty.code()
                ),
            ));
        }
        km.put_elem_a(id, usize::MAX, Some(AnyObject::KeyMap(stage)))?;
    } else if allnum {
        for ival in 0..nval {
            let key = format!("{id}_{ival}");
            let dval = stage.get_0d(&key)?.ok_or_else(|| missing_element(&key))?;
            km.put_elem_d(id, usize::MAX, dval)?;
        }
    } else if alltext {
        for ival in 0..nval {
            let key = format!("{id}_{ival}");
            let cval = stage.get_0c(&key)?.ok_or_else(|| missing_element(&key))?;
            km.put_elem_c(id, usize::MAX, &cval)?;
        }
    } else if allobj {
        if allseq && nval > 1 {
            // C creates this KeyMap with no SortBy.
            let mut newkm = KeyMap::new();
            for ival in 0..nval {
                let key = format!("{id}_{ival}");
                let subkm = first_key_map(&stage, &key).ok_or_else(|| missing_element(&key))?;
                newkm.map_copy(subkm)?;
            }
            km.put_0a(id, AnyObject::KeyMap(Box::new(newkm)), None)?;
        } else {
            for ival in 0..nval {
                let key = format!("{id}_{ival}");
                // C stores the very Object the staging KeyMap holds, which is
                // then discarded, so the Object is moved rather than copied.
                let subkm = stage
                    .object_mut(&key)
                    .map(|obj| std::mem::replace(obj, AnyObject::KeyMap(Box::default())))
                    .ok_or_else(|| missing_element(&key))?;
                km.put_elem_a(id, usize::MAX, Some(subkm))?;
            }
        }
    } else {
        stage.put_0c(ASDF_CLASS_KEY, SEQ_TYPE, None)?;
        km.put_0a(id, AnyObject::KeyMap(stage), None)?;
    }
    Ok(())
}

/// The first KeyMap held under `key` in `km`, if any.
fn first_key_map<'a>(km: &'a KeyMap, key: &str) -> Option<&'a KeyMap> {
    km.entry_view(key)
        .and_then(|(_, key_maps)| key_maps.into_iter().next())
}

/// The error for a staging entry that is not there.
// Port-only: every element's entry has been checked to hold one value.
fn missing_element(key: &str) -> AstError {
    read_error(
        ErrorCode::Inter,
        &format!("No value found for '{key}' (internal AST programming error)."),
    )
}

/// Store under `id` in `km` a copy of the entry `anchor` names.
// C: ReadYAMLAlias (:12472). The copy is checked against the port's limits
// before it is made.
fn read_yaml_alias(
    state: &mut ReadState,
    km: &mut KeyMap,
    id: &str,
    anchor: &str,
) -> AstResult<()> {
    if state.anchors.map_has_key(anchor)? {
        let depth = count_copy(&mut state.copied_values, &state.anchors, anchor)?;
        if state.depth + depth > MAX_YAML_NESTING {
            return Err(nested_too_deep());
        }
        km.map_copy_entry(anchor, &state.anchors, false)?;
        km.map_rename(anchor, id)?;
        Ok(())
    } else {
        Err(read_error(
            ErrorCode::Basdf,
            &format!("No definition found for YAML anchor '{anchor}'."),
        ))
    }
}

/// Record a copy of the entry `id` of `km` as the value of `anchor`, replacing
/// any value it had; nothing is done if `anchor` is `None`.
// C: StoreAnchor (:14698). The copy is checked against the port's limit
// before it is made.
fn store_anchor(
    state: &mut ReadState,
    anchor: Option<&str>,
    km: &KeyMap,
    id: &str,
) -> AstResult<()> {
    let Some(anchor) = anchor else {
        return Ok(());
    };
    count_copy(&mut state.copied_values, km, id)?;
    state.anchors.map_copy_entry(id, km, false)?;
    state.anchors.map_rename(id, anchor)
}

/// Add the values of the entry `key` of `km` to those copied so far, failing
/// if that exceeds [`MAX_YAML_COPIED_VALUES`], and give the depth of the deepest
/// KeyMap the entry holds.
// Port-only. `copied` is `ReadState::copied_values`, passed alone so that `km`
// may be the anchors KeyMap.
fn count_copy(copied: &mut usize, km: &KeyMap, key: &str) -> AstResult<usize> {
    // `copied` only grows by counts within the budget, so it never exceeds
    // MAX_YAML_COPIED_VALUES.
    let budget = MAX_YAML_COPIED_VALUES - *copied;
    let extent = entry_extent(km, key, budget);
    if extent.values > budget {
        return Err(read_error(
            ErrorCode::Yaml,
            &format!(
                "YAML anchors and aliases that copy more than {MAX_YAML_COPIED_VALUES} values \
                 cannot be read."
            ),
        ));
    }
    *copied += extent.values;
    Ok(extent.depth)
}

/// Store `value` under `id` in `km`.
///
/// If `id` is the key last stored, or the last key stored was made from a key
/// as below, the value is appended to that entry, which becomes a vector.
/// Otherwise it is stored as a new entry, under `id` if that is free and else
/// under the first free key of `id%1%`, `id%2%`, ….
// C: PutIntoKeyMap (:7524). As in C, the last key stored counts as made from
// `id` if it is at least three bytes longer than `id`, starts with `id`, has a
// `%` at the length of `id` and ends with `%`. Finding a free key tries
// each candidate in turn, so storing a key repeated n times is quadratic in n,
// as in C.
fn put_into_key_map(km: &mut KeyMap, id: &str, value: Value) -> AstResult<()> {
    let pkey = km.get_0c(PREVIOUS_KEY)?;
    let keydiff = match &pkey {
        Some(pkey) => {
            let (p, i) = (pkey.as_bytes(), id.as_bytes());
            // The length test comes first, so both indices are in range.
            pkey != id
                && !(p.len() > i.len() + 2
                    && p.starts_with(i)
                    && p[i.len()] == b'%'
                    && p[p.len() - 1] == b'%')
        }
        None => true,
    };

    match pkey {
        Some(pkey) if !keydiff => match value {
            Value::Object(v) => km.put_elem_a(&pkey, usize::MAX, Some(AnyObject::KeyMap(v))),
            Value::Int(v) => km.put_elem_i(&pkey, usize::MAX, v),
            Value::Double(v) => km.put_elem_d(&pkey, usize::MAX, v),
            Value::String(v) => km.put_elem_c(&pkey, usize::MAX, &v),
            Value::Byte(v) => km.put_elem_b(&pkey, usize::MAX, v),
        },
        _ => {
            let mut key = id.to_string();
            let mut index = 1;
            while km.map_has_key(&key)? {
                key = format!("{id}%{index}%");
                index += 1;
            }
            match value {
                Value::Object(v) => km.put_0a(&key, AnyObject::KeyMap(v), None)?,
                Value::Int(v) => km.put_0i(&key, v, None)?,
                Value::Double(v) => km.put_0d(&key, v, None)?,
                Value::String(v) => km.put_0c(&key, &v, None)?,
                Value::Byte(v) => km.put_0b(&key, v, None)?,
            }
            km.put_0c(PREVIOUS_KEY, &key, None)
        }
    }
}

/// The values `km` holds, as the limit on the values anchors and aliases copy
/// counts them: each value of each entry, and those of every KeyMap among
/// them, however deeply held.
/// The count stops once it exceeds `limit`.
pub(super) fn key_map_values(km: &KeyMap, limit: usize) -> usize {
    key_map_extent(km, limit).values
}

/// The size of part of a KeyMap tree: the number of values it holds and how
/// deeply its KeyMaps nest.
struct Extent {
    values: usize,
    depth: usize,
}

/// The [`Extent`] of the entry `key` of `km`: its values, the values of every
/// KeyMap among them, however deeply held, and the depth of the deepest of
/// those KeyMaps.
/// The count stops once it exceeds `limit`.
// Port-only, for the limits on what anchors and aliases copy.
fn entry_extent(km: &KeyMap, key: &str, limit: usize) -> Extent {
    match km.entry_view(key) {
        Some((nvalue, key_maps)) => values_extent(nvalue, &key_maps, limit),
        None => Extent {
            values: 0,
            depth: 0,
        },
    }
}

/// The [`Extent`] of an entry holding `nvalue` values, among them `key_maps`.
fn values_extent(nvalue: usize, key_maps: &[&KeyMap], limit: usize) -> Extent {
    let mut extent = Extent {
        values: nvalue,
        depth: 0,
    };
    // The test before each subtraction keeps it from going below zero.
    for km in key_maps {
        if extent.values > limit {
            break;
        }
        let inner = key_map_extent(km, limit - extent.values);
        extent.values += inner.values;
        extent.depth = extent.depth.max(inner.depth);
    }
    extent
}

/// The [`Extent`] of every entry of `km`, its depth counting `km` itself.
/// The texts [`store_source_text`] keeps in `km` are not counted, so that
/// they change neither which documents the limits admit nor what they
/// measure.
fn key_map_extent(km: &KeyMap, limit: usize) -> Extent {
    let mut extent = Extent {
        values: 0,
        depth: 0,
    };
    let texts = source_texts(km);
    for (nvalue, key_maps) in km.entry_views() {
        if extent.values > limit {
            break;
        }
        if let (Some(texts), 1, [held]) = (texts, nvalue, key_maps.as_slice())
            && std::ptr::eq(texts, *held)
        {
            continue;
        }
        let inner = values_extent(nvalue, &key_maps, limit - extent.values);
        extent.values += inner.values;
        extent.depth = extent.depth.max(inner.depth);
    }
    extent.depth += 1;
    extent
}

/// The KeyMap of texts [`store_source_text`] keeps in `km`: the entry
/// [`SOURCE_TEXT`] of `km`, if it is one KeyMap each of whose entries is one
/// string under a key of `km`.
/// A KeyMap a document gives under that key of its own is one only if it has
/// that form, so it holds no more values than `km` has entries.
fn source_texts(km: &KeyMap) -> Option<&KeyMap> {
    let Some(AnyObject::KeyMap(texts)) = km.object(SOURCE_TEXT) else {
        return None;
    };
    if km.entry_view(SOURCE_TEXT)?.0 != 1 {
        return None;
    }
    let is_text = |key: &str| -> AstResult<bool> {
        Ok(texts.map_type(key)? == AstType::String
            && texts.map_length(key)? == 1
            && km.map_has_key(key)?)
    };
    texts
        .unordered_keys()
        .all(|key| is_text(key).unwrap_or(false))
        .then_some(texts.as_ref())
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::channel::Source;
    use crate::channel::source_sink::{FileSource, StringSource};

    /// The tree of `text` and the state the read left.
    fn tree_of(text: &str) -> AstResult<(KeyMap, ReadState)> {
        let mut source = StringSource::new(text);
        read_from(&mut source)
    }

    fn read_from(
        source: &mut dyn crate::channel::yamlchan::events::LineSource,
    ) -> AstResult<(KeyMap, ReadState)> {
        let mut events = EventReader::new(source, false);
        let mut state = ReadState::new();
        let km = read_values(&mut events, &mut state)?;
        Ok((km, state))
    }

    /// The KeyMap held under `key`, borrowed, as a copy of a deeply nested
    /// one would take more stack than a test thread has in an unoptimized
    /// build.
    fn sub<'a>(km: &'a KeyMap, key: &str) -> &'a KeyMap {
        first_key_map(km, key).unwrap_or_else(|| panic!("{key} holds no KeyMap"))
    }

    /// The keys of `km` in its read-out order.
    fn keys(km: &KeyMap) -> Vec<String> {
        (0..km.map_size()).map(|i| km.map_key(i).unwrap()).collect()
    }

    /// A source of the given lines that counts how many have been read.
    struct CountingSource {
        lines: Vec<String>,
        pos: usize,
    }

    impl Source for CountingSource {
        fn read_line(&mut self) -> Option<String> {
            let line = self.lines.get(self.pos)?.clone();
            self.pos += 1;
            Some(line)
        }
    }

    #[test]
    fn scalar_typing() {
        let (km, _) =
            tree_of("a: 1.5\nb: 3\nc: 1e3\nd: True\ne: false\nf: <bad>\ng: abc\nh: 2.\ni: ''\n")
                .unwrap();
        assert_eq!(km.map_type("a").unwrap(), AstType::Double);
        assert_eq!(km.get_0d("a").unwrap(), Some(1.5));
        assert_eq!(km.map_type("b").unwrap(), AstType::Int);
        assert_eq!(km.get_0i("b").unwrap(), Some(3));
        assert_eq!(km.map_type("c").unwrap(), AstType::Double);
        assert_eq!(km.get_0d("c").unwrap(), Some(1000.0));
        assert_eq!(km.map_type("d").unwrap(), AstType::Byte);
        assert_eq!(km.get_0b("d").unwrap(), Some(1));
        assert_eq!(km.map_type("e").unwrap(), AstType::Byte);
        assert_eq!(km.get_0b("e").unwrap(), Some(0));
        assert_eq!(km.map_type("f").unwrap(), AstType::Double);
        assert_eq!(km.get_0d("f").unwrap(), Some(BAD_VALUE));
        assert_eq!(km.map_type("g").unwrap(), AstType::String);
        assert_eq!(km.get_0c("g").unwrap().as_deref(), Some("abc"));
        assert_eq!(km.map_type("h").unwrap(), AstType::Double);
        assert_eq!(km.get_0d("h").unwrap(), Some(2.0));
        assert_eq!(km.map_type("i").unwrap(), AstType::String);
        assert_eq!(km.get_0c("i").unwrap().as_deref(), Some(""));
    }

    #[test]
    fn scalar_number_spellings() {
        let (km, _) = tree_of(
            "a: .nan\nb: .NaN\nc: .NAN\nd: .inf\ne: +.Inf\nf: -.INF\n\
             g: 1.0e+20\nh: 1e+20\ni: 2E-3\nj: nan\nk: inf\nl: 3000000000\n\
             m: 0x1e\nn: .Nan\n",
        )
        .unwrap();
        for key in ["a", "b", "c"] {
            assert_eq!(km.get_0d(key).unwrap(), Some(BAD_VALUE), "{key}");
        }
        assert_eq!(km.get_0d("d").unwrap(), Some(f64::INFINITY));
        assert_eq!(km.get_0d("e").unwrap(), Some(f64::INFINITY));
        assert_eq!(km.get_0d("f").unwrap(), Some(f64::NEG_INFINITY));
        for (key, value) in [("g", 1e20), ("h", 1e20), ("i", 2e-3), ("l", 3e9)] {
            assert_eq!(km.map_type(key).unwrap(), AstType::Double, "{key}");
            assert_eq!(km.get_0d(key).unwrap(), Some(value), "{key}");
        }
        for key in ["j", "k", "n"] {
            assert_eq!(km.map_type(key).unwrap(), AstType::String, "{key}");
        }
        assert_eq!(km.map_type("m").unwrap(), AstType::Int);
        assert_eq!(km.get_0i("m").unwrap(), Some(30));
    }

    #[test]
    fn hexadecimal_numbers() {
        // A fraction makes a hexadecimal number a double; without one it is
        // an integer, although `e` is one of its digits.
        let (km, _) = tree_of(
            "a: 0x1.8p0
b: 0x1.8
c: 0x10
d: 0x1e
",
        )
        .unwrap();
        for (key, value) in [("a", 1.5), ("b", 1.5)] {
            assert_eq!(km.map_type(key).unwrap(), AstType::Double, "{key}");
            assert_eq!(km.get_0d(key).unwrap(), Some(value), "{key}");
        }
        for (key, value) in [("c", 16), ("d", 30)] {
            assert_eq!(km.map_type(key).unwrap(), AstType::Int, "{key}");
            assert_eq!(km.get_0i(key).unwrap(), Some(value), "{key}");
        }
    }

    #[test]
    fn quoted_scalars() {
        // A quoted spelling of NaN or infinity is a string; a quoted number
        // is a number, as in C, although YAML takes it to be a string.
        let (km, _) = tree_of(
            "a: '.nan'
b: \".inf\"
c: '-.Inf'
d: '2.5'
e: \"-3\"
f: .nan
",
        )
        .unwrap();
        for (key, text) in [("a", ".nan"), ("b", ".inf"), ("c", "-.Inf")] {
            assert_eq!(km.map_type(key).unwrap(), AstType::String, "{key}");
            assert_eq!(km.get_0c(key).unwrap().as_deref(), Some(text), "{key}");
        }
        assert_eq!(km.get_0d("d").unwrap(), Some(2.5));
        assert_eq!(km.map_type("e").unwrap(), AstType::Int);
        assert_eq!(km.get_0i("e").unwrap(), Some(-3));
        assert_eq!(km.get_0d("f").unwrap(), Some(BAD_VALUE));
    }

    #[test]
    fn quoted_scalars_keep_their_text() {
        // The text of each quoted scalar is kept beside the value read from
        // it, keyed by the entry the value is in; a plain scalar's is not,
        // and of an entry that becomes a vector only the first value's is.
        let (km, _) = tree_of(
            "a: '1.0'
b: 1.0
c: \"2300.0\"
d: 'text'
c: '7'
e: '3'
e: '4'
f: 5
f: '6'
",
        )
        .unwrap();
        assert_eq!(km.get_0d("a").unwrap(), Some(1.0));
        let texts = sub(&km, SOURCE_TEXT);
        assert_eq!(keys(texts).len(), 5);
        for (key, text) in [
            ("a", "1.0"),
            ("c", "2300.0"),
            ("d", "text"),
            ("c%1%", "7"),
            ("e", "3"),
        ] {
            assert_eq!(texts.get_0c(key).unwrap().as_deref(), Some(text), "{key}");
        }
        assert!(!texts.map_has_key("b").unwrap());
        assert!(!texts.map_has_key("f").unwrap());
        assert_eq!(km.get_1i("e").unwrap(), Some(vec![3, 4]));
    }

    #[test]
    fn plain_integers_too_large_for_an_int_keep_their_text() {
        // A plain decimal integer stored as a double keeps its text; one
        // stored as an integer, and any other plain number, does not.
        let (km, _) = tree_of(
            "a: 9007199254740993
b: 12
c: -9223372036854775808
d: +2147483648
e: 2147483647.0
f: 1e10
",
        )
        .unwrap();
        assert_eq!(km.map_type("a").unwrap(), AstType::Double);
        let texts = sub(&km, SOURCE_TEXT);
        assert_eq!(keys(texts).len(), 3);
        for (key, text) in [
            ("a", "9007199254740993"),
            ("c", "-9223372036854775808"),
            ("d", "+2147483648"),
        ] {
            assert_eq!(texts.get_0c(key).unwrap().as_deref(), Some(text), "{key}");
        }
    }

    #[test]
    fn a_key_continues_only_its_own_renamed_entry() {
        // `IsA%1%` is the second `IsA`; `SoR`, as long as `IsA`, is a new
        // entry, not the next element of `IsA%1%`.
        let (km, _) = tree_of("IsA: Object\nNaxes: 1\nIsA: Frame\nSoR: Bary\n").unwrap();
        assert_eq!(keys(&km), ["IsA", "Naxes", "IsA%1%", "SoR"]);
        assert_eq!(km.get_0c("IsA%1%").unwrap().as_deref(), Some("Frame"));
        assert_eq!(km.map_length("IsA%1%").unwrap(), 1);
        assert_eq!(km.get_0c("SoR").unwrap().as_deref(), Some("Bary"));
    }

    #[test]
    fn mapping_keeps_tag_and_order() {
        let (km, _) = tree_of(
            "%YAML 1.1\n\
             --- !<tag:example.org:top-1.0>\n\
             zeta: 1\n\
             alpha: {b: 2, a: 1}\n\
             mid: !<tag:example.org:thing-1.0>\n  y: 1\n  x: 2\n\
             ...\n",
        )
        .unwrap();
        // The top-level mapping's tag is not stored.
        assert_eq!(keys(&km), ["zeta", "alpha", "mid"]);
        assert_eq!(km.sort_by(), SortBy::KeyAgeDown);

        let alpha = sub(&km, "alpha");
        assert_eq!(alpha.sort_by(), SortBy::KeyAgeDown);
        assert_eq!(keys(alpha), ["b", "a", ASDF_CLASS_KEY]);
        assert_eq!(
            alpha.get_0c(ASDF_CLASS_KEY).unwrap().as_deref(),
            Some(ANON_TYPE)
        );

        let mid = sub(&km, "mid");
        assert_eq!(keys(mid), ["y", "x", ASDF_CLASS_KEY]);
        assert_eq!(
            mid.get_0c(ASDF_CLASS_KEY).unwrap().as_deref(),
            Some("tag:example.org:thing-1.0")
        );
    }

    #[test]
    fn sequence_becomes_a_vector() {
        let (km, _) = tree_of(
            "nums: [1, 2.5, 3]\n\
             strs: [a, b]\n\
             maps: [{x: 1}, {y: 2}]\n\
             mixed: [1, a]\n\
             matrix: [[1, 2], [3, 4]]\n\
             cube: [[[1, 2], [3, 4]], [[5, 6], [7, 8]]]\n\
             empty: []\n",
        )
        .unwrap();
        assert_eq!(km.map_type("nums").unwrap(), AstType::Double);
        assert_eq!(km.get_1d("nums").unwrap(), Some(vec![1.0, 2.5, 3.0]));
        assert_eq!(km.map_type("strs").unwrap(), AstType::String);
        assert_eq!(
            km.get_1c("strs").unwrap(),
            Some(vec!["a".to_string(), "b".to_string()])
        );

        assert_eq!(km.map_type("maps").unwrap(), AstType::Object);
        assert_eq!(km.map_length("maps").unwrap(), 2);
        let maps = km.get_1a("maps").unwrap().unwrap();
        let Some(AnyObject::KeyMap(second)) = &maps[1] else {
            panic!("{maps:?}");
        };
        assert_eq!(second.get_0i("y").unwrap(), Some(2));
        assert_eq!(
            second.get_0c(ASDF_CLASS_KEY).unwrap().as_deref(),
            Some(ANON_TYPE)
        );

        let mixed = sub(&km, "mixed");
        assert_eq!(
            keys(mixed),
            ["mixed_0", PREVIOUS_KEY, "mixed_1", ASDF_CLASS_KEY]
        );
        assert_eq!(mixed.get_0i("mixed_0").unwrap(), Some(1));
        assert_eq!(mixed.get_0c("mixed_1").unwrap().as_deref(), Some("a"));
        assert_eq!(
            mixed.get_0c(ASDF_CLASS_KEY).unwrap().as_deref(),
            Some(SEQ_TYPE)
        );

        let matrix = sub(&km, "matrix");
        assert_eq!(matrix.get_1d("matrix_0").unwrap(), Some(vec![1.0, 2.0]));
        assert_eq!(matrix.get_1d("matrix_1").unwrap(), Some(vec![3.0, 4.0]));
        assert_eq!(
            matrix.get_0c(ASDF_CLASS_KEY).unwrap().as_deref(),
            Some(SEQ_TYPE)
        );

        // The rows of each plane are gathered into one KeyMap, which has no
        // SortBy.
        let cube = sub(&km, "cube");
        assert_eq!(cube.sort_by(), SortBy::None);
        assert_eq!(cube.get_1d("cube_0_0").unwrap(), Some(vec![1.0, 2.0]));
        assert_eq!(cube.get_1d("cube_0_1").unwrap(), Some(vec![3.0, 4.0]));
        assert_eq!(cube.get_1d("cube_1_0").unwrap(), Some(vec![5.0, 6.0]));
        assert_eq!(cube.get_1d("cube_1_1").unwrap(), Some(vec![7.0, 8.0]));
        assert_eq!(
            cube.get_0c(ASDF_CLASS_KEY).unwrap().as_deref(),
            Some(SEQ_TYPE)
        );

        // An empty sequence stores nothing.
        assert!(!km.map_has_key("empty").unwrap());
        assert!(!km.map_has_key(PREVIOUS_KEY).unwrap());
    }

    #[test]
    fn repeated_key_extends_the_vector() {
        let (km, _) = tree_of("a: 1\na: 2\nb: x\na: 3\na: 4\n").unwrap();
        assert_eq!(keys(&km), ["a", "b", "a%1%"]);
        assert_eq!(km.get_1i("a").unwrap(), Some(vec![1, 2]));
        assert_eq!(km.get_0c("b").unwrap().as_deref(), Some("x"));
        assert_eq!(km.get_1i("a%1%").unwrap(), Some(vec![3, 4]));
    }

    #[test]
    fn alias_copies_the_anchored_entry() {
        let (km, state) = tree_of(
            "s: &s1 hello\n\
             q: &q1 [1, 2]\n\
             m: &m1 {k: v}\n\
             s2: *s1\n\
             q2: *q1\n\
             m2: *m1\n",
        )
        .unwrap();
        assert_eq!(keys(&km), ["s", "q", "m", "s2", "q2", "m2"]);
        assert_eq!(km.get_0c("s2").unwrap().as_deref(), Some("hello"));
        assert_eq!(km.get_1d("q2").unwrap(), Some(vec![1.0, 2.0]));
        let m2 = sub(&km, "m2");
        assert_eq!(m2.get_0c("k").unwrap().as_deref(), Some("v"));
        assert_eq!(
            m2.get_0c(ASDF_CLASS_KEY).unwrap().as_deref(),
            Some(ANON_TYPE)
        );
        assert_eq!(state.anchors.map_size(), 3);
        // Each anchor copies its entry, and each alias the anchor's copy: the
        // value of `s`, the two values of `q`, and the entry for `m` with its
        // two entries.
        assert_eq!(state.copied_values, 2 * (1 + 2 + 1 + 2));
    }

    #[test]
    fn scalars_that_are_not_integers() {
        // A NaN or an infinity not spelt as YAML spells it is a string, and a
        // number out of the range of an integer is a double.
        let (km, _) = tree_of(
            "a: inf
b: infinity
c: nan
d: -inf
e: NaN
f: 1e10
g: -1e10
h: 3000000000
",
        )
        .unwrap();
        for key in ["a", "b", "c", "d", "e"] {
            assert_eq!(km.map_type(key).unwrap(), AstType::String, "{key}");
        }
        for (key, value) in [("f", 1e10), ("g", -1e10), ("h", 3e9)] {
            assert_eq!(km.map_type(key).unwrap(), AstType::Double, "{key}");
            assert_eq!(km.get_0d(key).unwrap(), Some(value), "{key}");
        }
    }

    #[test]
    fn anchor_names_are_distinct_from_keys() {
        // Anchors are kept under their own names, apart from the keys of the
        // document, so an anchor and a key may share a name or a number.
        let (km, state) = tree_of(
            "x: &a foo
1: &b bar
y: *a
",
        )
        .unwrap();
        assert_eq!(keys(&km), ["x", "1", "y"]);
        assert_eq!(km.get_0c("x").unwrap().as_deref(), Some("foo"));
        assert_eq!(km.get_0c("1").unwrap().as_deref(), Some("bar"));
        assert_eq!(km.get_0c("y").unwrap().as_deref(), Some("foo"));
        assert_eq!(keys(&state.anchors), ["a", "b"]);

        let (km, state) = tree_of(
            "1: a
x: &q b
y: *q
",
        )
        .unwrap();
        assert_eq!(keys(&km), ["1", "x", "y"]);
        assert_eq!(km.get_0c("1").unwrap().as_deref(), Some("a"));
        assert_eq!(km.get_0c("x").unwrap().as_deref(), Some("b"));
        assert_eq!(km.get_0c("y").unwrap().as_deref(), Some("b"));
        assert_eq!(keys(&state.anchors), ["q"]);
    }

    #[test]
    fn an_anchor_named_as_a_key_collides_as_in_c() {
        // The copy of an anchored entry is made under the entry's key and then
        // renamed, so a key of the same name as the anchor is overwritten by
        // the copy and then renamed with it.
        let (km, state) = tree_of(
            "q: 1
x: &q b
y: *q
",
        )
        .unwrap();
        assert_eq!(keys(&km), ["x", "y"]);
        assert_eq!(km.get_0c("x").unwrap().as_deref(), Some("b"));
        assert_eq!(km.get_0c("y").unwrap().as_deref(), Some("b"));
        assert_eq!(keys(&state.anchors), ["q"]);

        // Likewise an anchored entry whose key names an earlier anchor
        // replaces that anchor, under the new anchor's name.
        let e = tree_of(
            "x: &k foo
k: &m bar
y: *k
",
        )
        .unwrap_err();
        assert_eq!(e.code(), ErrorCode::Basdf);
        assert_eq!(
            e.message(),
            "astRead(YamlChan): No definition found for YAML anchor 'k'."
        );
    }

    #[test]
    fn a_redefined_anchor_replaces_the_earlier_one() {
        let (km, _) = tree_of(
            "a: &s1 x
b: *s1
c: &s1 y
d: *s1
",
        )
        .unwrap();
        assert_eq!(km.get_0c("b").unwrap().as_deref(), Some("x"));
        assert_eq!(km.get_0c("d").unwrap().as_deref(), Some("y"));
    }

    #[test]
    fn alias_to_an_empty_sequence_has_no_definition() {
        let e = tree_of("e: &e1 []\nf: *e1\n").unwrap_err();
        assert_eq!(e.code(), ErrorCode::Basdf);
        assert_eq!(
            e.message(),
            "astRead(YamlChan): No definition found for YAML anchor 'e1'."
        );
    }

    /// The lines of a document whose `wcs` object is followed by a key and by
    /// text that is not YAML.
    const WCS_THEN_GARBAGE: [&str; 11] = [
        "#ASDF 1.0.0",
        "%YAML 1.1",
        "%TAG ! tag:stsci.edu:asdf/",
        "--- !core/asdf-1.1.0",
        "before: 1",
        "wcs: !<tag:stsci.edu:gwcs/wcs-1.2.0>",
        "  name: ''",
        "  steps: [1, 2]",
        "after: 2",
        "]]] : [ not YAML {",
        "\u{1}\u{2}\u{3}",
    ];

    #[test]
    fn stops_at_the_wcs() {
        let mut source = CountingSource {
            lines: WCS_THEN_GARBAGE.iter().map(|l| (*l).to_string()).collect(),
            pos: 0,
        };
        let (km, state) = read_from(&mut source).unwrap();
        assert!(state.got_wcs);
        assert_eq!(keys(&km), ["before", "wcs"]);
        let wcs = sub(&km, "wcs");
        assert_eq!(
            wcs.get_0c(ASDF_CLASS_KEY).unwrap().as_deref(),
            Some("tag:stsci.edu:gwcs/wcs-1.2.0")
        );
        assert_eq!(wcs.get_1i("steps").unwrap(), Some(vec![1, 2]));
        // The parser learns that the `wcs` mapping has ended from the key on
        // the next line, and reads the line after that to see whether the
        // key's value continues onto it; the text that is not YAML is taken
        // from the source but never parsed, and nothing after it is read.
        assert_eq!(source.pos, 10);
    }

    #[test]
    fn default_encoding_follows_tags() {
        let (_, state) = tree_of("a: {b: 1}\nc: !<tag:starlink.ac.uk:x> 1\n").unwrap();
        assert_eq!(state.default_encoding, None);
        assert!(!state.got_wcs);

        let (_, state) = tree_of("a: !<tag:astropy.org:astropy/x-1.0> {b: 1}\n").unwrap();
        assert_eq!(state.default_encoding, Some(YamlEncoding::Asdf));

        let (_, state) = tree_of(
            "a: !<tag:stsci.edu:asdf/x-1.0> {b: 1}\n\
             c: !<tag:starlink.ac.uk:ast/x-1.0> {d: 1}\n",
        )
        .unwrap();
        assert_eq!(state.default_encoding, Some(YamlEncoding::Native));

        // A tag that only contains a prefix counts too.
        let (_, state) = tree_of("a: !<x-tag:stsci.edu:y> {b: 1}\n").unwrap();
        assert_eq!(state.default_encoding, Some(YamlEncoding::Asdf));
    }

    fn yaml_error(text: &str) -> String {
        let e = tree_of(text).unwrap_err();
        assert_eq!(e.code(), ErrorCode::Yaml, "{}", e.message());
        e.message().to_string()
    }

    #[test]
    fn state_errors() {
        let mapping_start = "astRead(YamlChan): Cannot interpret the supplied YAML text: \
                             expected a mapping-start event.";
        assert_eq!(
            yaml_error("%YAML 1.1\n--- a plain scalar\n...\n"),
            mapping_start
        );
        assert_eq!(
            yaml_error("%YAML 1.1\n---\n- one\n- two\n...\n"),
            mapping_start
        );
        assert_eq!(
            yaml_error("# only a comment\n"),
            "astRead(YamlChan): Cannot interpret the supplied YAML text: \
             expected a document-start event."
        );
        assert_eq!(
            yaml_error("a: 1\n---\nb: 2\n"),
            "astRead(YamlChan): Cannot interpret the supplied YAML text: \
             expected a stream-end event."
        );
        assert_eq!(
            yaml_error("? [a]\n: 1\n"),
            "astRead(YamlChan): Cannot interpret the supplied YAML text:  \
             unexpected event encountered."
        );
    }

    /// Ten anchors, the first a sequence of ten strings and each other a
    /// collection of ten aliases to the one before, made by `collection` from
    /// the anchor's number and the aliases.
    fn alias_chain(collection: impl Fn(usize, &[String]) -> String) -> String {
        let mut text = String::from("a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n");
        for level in 1..10 {
            let aliases = vec![format!("*a{}", level - 1); 10];
            text.push_str(&format!(
                "a{level}: &a{level} {}\n",
                collection(level, &aliases)
            ));
        }
        text
    }

    #[test]
    fn sequences_of_aliased_sequences_merge() {
        // Each sequence of sequences is merged into one KeyMap whose keys
        // are the element keys of the sequences, which every copy shares, so
        // the chain does not grow.
        let text = alias_chain(|_, aliases| format!("[{}]", aliases.join(", ")));
        let (km, state) = tree_of(&text).unwrap();
        let a9 = sub(&km, "a9");
        assert_eq!(
            a9.get_0c(ASDF_CLASS_KEY).unwrap().as_deref(),
            Some(SEQ_TYPE)
        );
        assert_eq!(a9.get_1c("a1_9").unwrap().map(|v| v.len()), Some(10));
        assert!(state.copied_values < 10_000, "{}", state.copied_values);
    }

    #[test]
    fn alias_bomb_is_refused() {
        let text = alias_chain(|level, aliases| {
            let items: Vec<String> = aliases
                .iter()
                .enumerate()
                .map(|(i, alias)| format!("k{level}_{i}: {alias}"))
                .collect();
            format!("{{{}}}", items.join(", "))
        });
        let start = Instant::now();
        let message = yaml_error(&text);
        let elapsed = start.elapsed();
        assert_eq!(message, too_many_copies());
        assert!(elapsed < Duration::from_secs(1), "took {elapsed:?}");
    }

    fn too_many_copies() -> String {
        format!(
            "astRead(YamlChan): YAML anchors and aliases that copy more than \
             {MAX_YAML_COPIED_VALUES} values cannot be read."
        )
    }

    #[test]
    fn nested_anchors_count_towards_the_copy_limit() {
        // Each anchor copies everything within it, so anchors nested this
        // deep around 2000 values copy more than the limit with no alias.
        let depth = MAX_YAML_COPIED_VALUES / 2000 + 1;
        let mut text = String::new();
        for level in 0..depth {
            text.push_str(&format!("{}a: &a{level}\n", "  ".repeat(level)));
        }
        let values = vec!["1"; 2000].join(", ");
        text.push_str(&format!("{}v: [{values}]\n", "  ".repeat(depth)));
        assert!(depth < MAX_YAML_NESTING);
        assert_eq!(yaml_error(&text), too_many_copies());

        // A few levels fewer copy less than the limit.
        let mut text = String::new();
        for level in 0..depth - 5 {
            text.push_str(&format!("{}a: &a{level}\n", "  ".repeat(level)));
        }
        text.push_str(&format!("{}v: [{values}]\n", "  ".repeat(depth - 5)));
        let (_, state) = tree_of(&text).unwrap();
        assert!(state.copied_values <= MAX_YAML_COPIED_VALUES);
    }

    /// A document of mappings nested `depth` deep, counting the top level.
    fn nested(depth: usize) -> String {
        let mut text = String::new();
        for level in 0..depth - 1 {
            text.push_str(&format!("{}a:\n", "  ".repeat(level)));
        }
        text.push_str(&format!("{}a: 1\n", "  ".repeat(depth - 1)));
        text
    }

    #[test]
    fn nesting_at_the_limit_reads() {
        let (top, _) = tree_of(&nested(MAX_YAML_NESTING)).unwrap();
        let mut km = &top;
        for _ in 1..MAX_YAML_NESTING {
            km = sub(km, "a");
        }
        assert_eq!(km.get_0i("a").unwrap(), Some(1));
    }

    #[test]
    fn nesting_beyond_the_limit_is_refused() {
        assert_eq!(
            yaml_error(&nested(MAX_YAML_NESTING + 1)),
            format!(
                "astRead(YamlChan): YAML nested more than {MAX_YAML_NESTING} deep cannot be read."
            )
        );
        // A sequence counts as a level.
        let mut text = nested(MAX_YAML_NESTING);
        text.truncate(text.len() - "1\n".len());
        text.push_str("[1]\n");
        assert!(yaml_error(&text).contains("nested more than"));
    }

    /// The depth of the mappings that [`aliased_at`] anchors, the most an
    /// alias at the top level may copy.
    const ANCHORED_DEPTH: usize = MAX_YAML_NESTING - 1;

    /// A document whose key `x` holds mappings nested [`ANCHORED_DEPTH`]
    /// deep, anchored, and whose alias to them is the value of a key in a
    /// mapping `depth` deep.
    fn aliased_at(depth: usize) -> String {
        let mut text = String::from("x: &x1\n");
        for line in nested(ANCHORED_DEPTH).lines() {
            text.push_str(&format!("  {line}\n"));
        }
        for level in 0..depth - 1 {
            text.push_str(&format!("{}b:\n", "  ".repeat(level)));
        }
        text.push_str(&format!("{}c: *x1\n", "  ".repeat(depth - 1)));
        text
    }

    #[test]
    fn alias_copies_count_towards_the_nesting_limit() {
        // The copy's deepest mapping is ANCHORED_DEPTH below the mapping that
        // holds the alias, deeper than the text itself nests.
        assert!(tree_of(&aliased_at(1)).is_ok());
        assert_eq!(
            yaml_error(&aliased_at(2)),
            format!(
                "astRead(YamlChan): YAML nested more than {MAX_YAML_NESTING} deep cannot be read."
            )
        );
    }

    #[test]
    fn kept_texts_count_towards_no_limit() {
        // The texts kept for quoted scalars add neither a level nor values
        // to what an alias copies, so quoting a value changes neither which
        // documents are read nor what they count.
        let quoted = aliased_at(1).replace("a: 1\n", "a: '1'\n");
        assert_ne!(quoted, aliased_at(1));
        let (km, quoted_state) = tree_of(&quoted).unwrap();
        let mut deepest = sub(&km, "c");
        for _ in 1..ANCHORED_DEPTH {
            deepest = sub(deepest, "a");
        }
        assert!(deepest.map_has_key(SOURCE_TEXT).unwrap());
        let (_, state) = tree_of(&aliased_at(1)).unwrap();
        assert_eq!(quoted_state.copied_values, state.copied_values);

        let values = |entries: &str| {
            let text = format!("a: &a\n{entries}b: *a\n");
            tree_of(&text).unwrap().1.copied_values
        };
        assert_eq!(
            values("  x: '1'\n  y: 'two'\n  z: 3\n"),
            values("  x: 1\n  y: two\n  z: 3\n")
        );
    }

    #[test]
    fn an_item_of_a_documents_own_named_source_text_counts() {
        // A mapping a document gives under SOURCE_TEXT holds no kept texts
        // unless it has their form, so its values are counted.
        let values = |entries: &str| {
            let text = format!("a: &a\n{entries}b: *a\n");
            tree_of(&text).unwrap().1.copied_values
        };
        let plain = values("  x: 1\n  SOURCE_TEXT: 1\n");
        assert!(values("  x: 1\n  SOURCE_TEXT:\n    y: '1'\n") > plain);
        assert!(values("  x: 1\n  SOURCE_TEXT:\n    x: [1, 2]\n") > plain);
        assert!(values("  x: 1\n  SOURCE_TEXT:\n    x: [a]\n    y: b\n") > plain);
    }

    #[test]
    fn the_deepest_tree_fits_half_a_mebibyte_of_stack() {
        // A tree nested as deeply as a read allows, anchored and aliased, is
        // read, copied and dropped within half of a 1 MiB thread stack.
        let text = aliased_at(1);
        std::thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(move || {
                let (km, state) = tree_of(&text).unwrap();
                let mut deepest = sub(&km, "c");
                for _ in 1..ANCHORED_DEPTH {
                    deepest = sub(deepest, "a");
                }
                assert_eq!(deepest.get_0i("a").unwrap(), Some(1));
                let copy = km.clone();
                drop(km);
                drop(state);
                drop(copy);
            })
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn binary_trailer_through_a_file_source() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/yaml/binary-trailer.asdf");
        let mut source = FileSource::open(&path).unwrap();
        let (km, state) = read_from(&mut source).unwrap();
        assert!(state.got_wcs);
        assert_eq!(state.default_encoding, Some(YamlEncoding::Asdf));
        assert!(km.map_has_key("wcs").unwrap());
    }
}
