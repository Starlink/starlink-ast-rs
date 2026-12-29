// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Writing an STC-S description.
//!
//! A write turns the Regions it is given into a KeyMap of STC-S properties,
//! one sub-phrase KeyMap each for the time, space, spectral and redshift
//! axes, in the form a read returns them, and writes the KeyMap as text.
//! Properties the Regions do not give, such as a resolution, come from a
//! properties KeyMap given with them, and the values already in it set the
//! units and the number of digits the new values are written with.
//!
//! Text is gathered into a line and written to the sink when it fills.
//! When `Indent` is zero the whole description is one line whatever its
//! length.
//! Otherwise a line holds at most `StcsLength` characters, a continuation
//! line starts with three spaces, each sub-phrase starts a new line, and the
//! argument Regions of a compound Region are written one to a line, indented
//! by their depth.
//! Each word written is followed by a space while the line has room for it,
//! so a line usually ends with a space.

// C: stcschan.c `Write`, `WriteRegion`, `GetRegionProps`, `StoreTimeProp`,
// `MapPut0C`, `MapPut0D`, `AddItem`, `FormatValue`, `GetFmt`,
// `PutRegionProps` and `WriteProps`. The `nc` argument C passes alongside
// the line buffer is the length of `line` here, and C's `prop` and `nc`
// pair, which builds a property value with astAppendString, is a `String`,
// emptied where C sets `nc` to zero.
//
// C stores the properties it finds in the caller's properties KeyMap; the
// port works on a copy, so the KeyMap given to a write is unchanged
// (docs/issues/c-library-quirks.md).

use super::super::{Channel, Full};
use super::StcsChan;
use super::read::{SpaceId, space_id};
use super::words::is_space;
use crate::attributes::fmt_decimal_yr;
use crate::constants::BAD_VALUE;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::fitschan::chr_match;
use crate::frames::axis_format::sprintf_double;
use crate::frames::{
    Frame, FrameRef, FrameSearch, SkyFrame, SkySystem, SpecFrame, SpecSystem, StdOfRest, TimeFrame,
    TimeScale, TimeSystem,
};
use crate::keymap::KeyMap;
use crate::mappings::{Mapping, UnitMap};
use crate::regions::{
    BoxRegion, Circle, CmpOperator, CmpRegion, DynRegion, Ellipse, Interval, NullRegion,
    PickedAxes, PointList, Polygon, Region, pick_axes_region,
};
use crate::serial::native_write::DBL_DIG;
use crate::serial::{AnyObject, frame_class_name, mapping_class_name};

/// Degrees in a radian.
// C: AST__DR2D (wcsmap.h).
const AST__DR2D: f64 = 57.295779513082320876798154814105170332405472466564;

/// The size of the buffer C formats a property value into.
// C: `sizeof( buf )` for GetRegionProps' and WriteRegion's `char buf[ 100 ]`.
const FORMAT_BUFLEN: usize = 100;

/// The largest number of digits [`get_fmt`] asks for.
// C: GetFmt `MAXDIGS`.
const MAXDIGS: i32 = 99999;

/// `value` formatted with the format `fmt` into a buffer of `len` bytes,
/// including room for a terminating null.
///
/// When the result does not fit, which happens when `fmt` asks for a great
/// many digits or formats a large value without an exponent, the value is
/// formatted instead with the number of significant digits a double holds,
/// cut to fit the buffer.
// C: stcschan.c `FormatValue`. `snprintf` returns the length the whole
// result needs, so it fits only when that is less than `len`, and writes
// at most `len - 1` characters.
pub(super) fn format_value(fmt: &str, value: f64, len: usize) -> String {
    let formatted = sprintf_double(fmt, value);
    if formatted.len() < len {
        return formatted;
    }
    let mut formatted = sprintf_double(&format!("%.{DBL_DIG}g"), value);
    formatted.truncate(len.saturating_sub(1));
    formatted
}

/// The printf format for the `i`th (0-based) word of the property `key` in
/// `props`: `%.<n>g`, `n` being the number of digits in the word, when the
/// word has an exponent, and `%.<n>f`, `n` being the digits after the
/// decimal point, when it does not.
///
/// When `i` is the last word or past it, the format is that of the first
/// word.
/// When `props` has no `key`, the format is `%.<defdigs>g`.
///
/// # Errors
///
/// Those of reading `key` from `props`.
// C: stcschan.c `GetFmt`. The word loop goes back to the first word's
// counts whenever the word just counted is the last one, which includes a
// word `i` that is the last; see docs/issues/c-library-quirks.md.
pub(super) fn get_fmt(key: &str, props: &KeyMap, i: usize, defdigs: i32) -> AstResult<String> {
    let mut exp = true;
    let mut before = defdigs;
    let mut after = 0;
    let mut exp0 = false;
    let mut before0 = 0;
    let mut after0 = 0;

    if let Some(word) = props.get_0c(key)? {
        let bytes = word.as_bytes();
        let mut p = 0;
        for j in 0..=i {
            exp = false;
            before = 0;
            after = 0;
            let mut dot = false;
            while p < bytes.len() && bytes[p] != b' ' {
                let c = bytes[p];
                if !exp {
                    if c.is_ascii_digit() {
                        if dot {
                            after += 1;
                        } else {
                            before += 1;
                        }
                    } else if c == b'.' {
                        dot = true;
                    } else if c == b'e' || c == b'E' {
                        exp = true;
                    }
                }
                p += 1;
            }
            if j == 0 {
                exp0 = exp;
                before0 = before;
                after0 = after;
            }
            while p < bytes.len() && bytes[p] == b' ' {
                p += 1;
            }
            if p == bytes.len() {
                exp = exp0;
                before = before0;
                after = after0;
                break;
            }
        }
    }

    if before > MAXDIGS {
        before = MAXDIGS;
    }
    if after > MAXDIGS - before {
        after = MAXDIGS - before;
    }
    Ok(if exp {
        format!("%.{}g", before + after)
    } else {
        format!("%.{after}f")
    })
}

/// Whether `line` has a character that is printable and not white space.
// C: `astChrLen( line )` is nonzero.
fn has_text(line: &str) -> bool {
    line.bytes().any(|b| b.is_ascii_graphic())
}

/// Writes `line` to the sink and starts a new, empty, line.
// C: `astPutNextText( this, result ); *nc = 0;`.
fn put_line(chan: &StcsChan, line: &mut String) -> AstResult<()> {
    chan.base.write_line("StcsChan", line)?;
    line.clear();
    Ok(())
}

/// Appends the property `key` of `km`, if it has one, to `line`, preceded by
/// `prefix`, one word at a time, writing the line to the sink and starting a
/// new one when a word does not fit.
///
/// `crem` is the room left in the line and `linelen` the longest line, or
/// zero for no limit, in which case nothing starts a new line.
/// A continuation line starts with three spaces.
/// A prefix or word of `linelen` or more characters is appended to the line
/// whatever room is left.
/// Each word is followed by a space while the line has room for one.
///
/// # Errors
///
/// Those of reading `key` from `km` and of writing to the sink.
// C: stcschan.c `AddItem`.
pub(super) fn add_item(
    chan: &mut StcsChan,
    km: &KeyMap,
    key: &str,
    prefix: Option<&str>,
    line: &mut String,
    crem: &mut i32,
    linelen: i32,
) -> AstResult<()> {
    let Some(text) = km.get_0c(key)? else {
        return Ok(());
    };

    if let Some(prefix) = prefix {
        let len = prefix.len() as i32;
        if len > *crem && len < linelen {
            put_line(chan, line)?;
            line.push_str("   ");
            *crem = linelen - 3;
        }
        line.push_str(prefix);
        *crem -= len;
    }

    // C: astChrSplit, which splits on `isspace`.
    let words = text
        .split(|c: char| c.is_ascii() && is_space(c as u8))
        .filter(|w| !w.is_empty());
    for word in words {
        if linelen != 0 {
            let len = word.len() as i32;
            if len > *crem && len < linelen {
                put_line(chan, line)?;
                line.push_str("   ");
                *crem = linelen - 3;
            }
            *crem -= len;
        }
        line.push_str(word);
        if linelen == 0 || *crem > 0 {
            line.push(' ');
            *crem -= 1;
        }
    }
    Ok(())
}

/// The KeyMap stored under `key` in `km`, or `None` if `km` has no `key`.
///
/// # Errors
///
/// [`ErrorCode::Inter`] if `key` holds something other than a KeyMap, and
/// those of reading `key` from `km`.
fn get_key_map(km: &KeyMap, key: &str) -> AstResult<Option<KeyMap>> {
    match km.get_0a(key)? {
        None => Ok(None),
        Some(Some(AnyObject::KeyMap(sub))) => Ok(Some(*sub)),
        Some(_) => Err(AstError::new(
            ErrorCode::Inter,
            format!(
                "astWrite(StcsChan): The '{key}' property is not a KeyMap \
                 (internal AST programming error)."
            ),
        )),
    }
}

/// Appends the shape properties of the space sub-phrase `km`, whose
/// identifier `id` is already on `line`, in the order STC-S gives them.
///
/// The argument Regions of a compound Region are written in parentheses.
/// When `indent` is negative they all go on the current line.
/// Otherwise each goes on a line of its own, indented by six spaces at the
/// first level and three more at each level below, and the closing
/// parenthesis is indented three spaces less than the arguments; `indent`
/// is 0 at the top level.
/// `line`, `crem` and `linelen` are as for [`add_item`].
///
/// Every property read must be present: [KeyError](KeyMap::key_error) is
/// set in `km`, and each KeyMap in it, for the call, and cleared when it
/// succeeds.
///
/// # Errors
///
/// - [`ErrorCode::Inter`] for a Convex or an identifier that names no
///   shape.
/// - [`ErrorCode::Mpker`] for a property the shape needs that `km` does not
///   have.
/// - Those of writing to the sink.
// C: stcschan.c `PutRegionProps`. C sets KeyError on `km` for the call, so
// a missing property is an error, and clears it on return; after an error,
// including the two internal errors below, C's astSetKeyError does nothing
// as the status is set, so KeyError is left set on every error return here
// too.
pub(super) fn put_region_props(
    chan: &mut StcsChan,
    km: &mut KeyMap,
    id: &str,
    mut indent: i32,
    line: &mut String,
    crem: &mut i32,
    linelen: i32,
) -> AstResult<()> {
    km.set_key_error(true);

    match space_id(id) {
        None => {
            return Err(AstError::new(
                ErrorCode::Inter,
                "astWrite(StcsChan): Illegal 'spaceid' value in function \
                 PutRegionProps (internal AST programming error).",
            ));
        }
        Some(SpaceId::PositionInterval) => {
            add_item(chan, km, "LOLIMIT", None, line, crem, linelen)?;
            add_item(chan, km, "HILIMIT", None, line, crem, linelen)?;
        }
        Some(SpaceId::AllSky) => {}
        Some(SpaceId::Circle) => {
            add_item(chan, km, "CENTRE", None, line, crem, linelen)?;
            add_item(chan, km, "RADIUS", None, line, crem, linelen)?;
        }
        Some(SpaceId::Ellipse) => {
            add_item(chan, km, "CENTRE", None, line, crem, linelen)?;
            add_item(chan, km, "RADIUS1", None, line, crem, linelen)?;
            add_item(chan, km, "RADIUS2", None, line, crem, linelen)?;
            add_item(chan, km, "POSANGLE", None, line, crem, linelen)?;
        }
        Some(SpaceId::Box) => {
            add_item(chan, km, "CENTRE", None, line, crem, linelen)?;
            add_item(chan, km, "BSIZE", None, line, crem, linelen)?;
        }
        Some(SpaceId::Polygon) => {
            add_item(chan, km, "VERTICES", None, line, crem, linelen)?;
        }
        Some(SpaceId::Convex) => {
            return Err(AstError::new(
                ErrorCode::Inter,
                "astWrite(StcsChan): No Convex support yet (internal AST \
                 programming error).",
            ));
        }
        Some(SpaceId::Position) => {
            add_item(chan, km, "POSITION", None, line, crem, linelen)?;
        }
        Some(SpaceId::Union | SpaceId::Intersection | SpaceId::Difference | SpaceId::Not) => {
            line.push_str("( ");
            if indent >= 0 {
                put_line(chan, line)?;
                *crem = linelen;
            }

            if indent == 0 {
                indent = 6;
            } else if indent > 0 {
                indent += 3;
            }

            let nreg = km.get_0i("NREG")?.unwrap_or(0);
            for ireg in 1..=nreg {
                let key = format!("REGION{ireg}");
                // KeyError is set, so a missing REGION<n> is an error in
                // `get_key_map` and the `else` is not reached.
                let Some(mut reg_props) = get_key_map(km, &key)? else {
                    return Err(AstError::new(
                        ErrorCode::Inter,
                        format!(
                            "astWrite(StcsChan): No '{key}' property was found \
                             (internal AST programming error)."
                        ),
                    ));
                };

                if indent > 0 {
                    line.extend(std::iter::repeat_n(' ', indent as usize));
                    *crem -= indent;
                }

                // KeyError, which `KeyMap::set_key_error` sets in the nested
                // KeyMaps too, as C's astSetKeyError does, makes an argument
                // Region without an ID an error here, so the identifier C
                // passes on is always the argument's own.
                add_item(chan, &reg_props, "ID", None, line, crem, linelen)?;
                let reg_id = reg_props.get_0c("ID")?.unwrap_or_default();
                put_region_props(chan, &mut reg_props, &reg_id, indent, line, crem, linelen)?;

                if indent > 0 {
                    put_line(chan, line)?;
                    *crem = linelen;
                }
            }

            if indent > 2 {
                indent -= 3;
                line.extend(std::iter::repeat_n(' ', indent as usize));
            }
            line.push_str(") ");

            if indent > 0 && indent < 6 {
                put_line(chan, line)?;
                line.extend(std::iter::repeat_n(' ', indent as usize));
                *crem = linelen - indent;
            }
        }
    }

    km.set_key_error(false);
    Ok(())
}

/// The prefix for the coordinate property `key` of a sub-phrase whose
/// identifier is `id`: `key` and a space, or none when `id` is `key`,
/// compared without regard to case.
fn coord_prefix<'a>(id: &str, key: &'a str) -> Option<&'a str> {
    if chr_match(id, key.trim_end()) {
        None
    } else {
        Some(key)
    }
}

/// Writes the STC-S description held in the properties KeyMap `props` to
/// the sink of `chan`: its time, space, spectral and redshift sub-phrases,
/// in that order, each with its properties in the order STC-S gives them.
///
/// When `Indent` is not zero each sub-phrase starts a new line and a line
/// holds at most `StcsLength` characters; otherwise the description is one
/// line.
///
/// # Errors
///
/// Those of [`put_region_props`] and of writing to the sink.
// C: stcschan.c `WriteProps`. C's `id` keeps its value from one sub-phrase
// to the next when a sub-phrase has no `ID`.
pub(super) fn write_props(chan: &mut StcsChan, props: &KeyMap) -> AstResult<()> {
    let pretty = chan.config().indent() != 0;
    let linelen = if pretty { chan.stcs_length() } else { 0 };
    let mut crem = linelen;
    let mut line = String::new();
    let mut id = String::new();

    if let Some(spprops) = get_key_map(props, "TIME_PROPS")? {
        let (l, c) = (&mut line, &mut crem);
        add_item(chan, &spprops, "ID", None, l, c, linelen)?;
        if let Some(sub_id) = spprops.get_0c("ID")? {
            id = sub_id;
        }
        add_item(
            chan,
            &spprops,
            "FILLFACTOR",
            Some("fillfactor "),
            l,
            c,
            linelen,
        )?;
        add_item(chan, &spprops, "TIMESCALE", None, l, c, linelen)?;
        add_item(chan, &spprops, "REFPOS", None, l, c, linelen)?;
        add_item(chan, &spprops, "START", None, l, c, linelen)?;
        add_item(chan, &spprops, "STOP", None, l, c, linelen)?;
        let prefix = coord_prefix(&id, "Time ");
        add_item(chan, &spprops, "TIME", prefix, l, c, linelen)?;
        add_item(chan, &spprops, "UNIT", Some("unit "), l, c, linelen)?;
        add_item(chan, &spprops, "ERROR", Some("Error "), l, c, linelen)?;
        add_item(
            chan,
            &spprops,
            "RESOLUTION",
            Some("Resolution "),
            l,
            c,
            linelen,
        )?;
        add_item(chan, &spprops, "PIXSIZE", Some("PixSize "), l, c, linelen)?;
        if pretty && has_text(l) {
            put_line(chan, l)?;
            *c = linelen;
        }
    }

    if let Some(mut spprops) = get_key_map(props, "SPACE_PROPS")? {
        let (l, c) = (&mut line, &mut crem);
        add_item(chan, &spprops, "ID", None, l, c, linelen)?;
        if let Some(sub_id) = spprops.get_0c("ID")? {
            id = sub_id;
        }
        add_item(
            chan,
            &spprops,
            "FILLFACTOR",
            Some("fillfactor "),
            l,
            c,
            linelen,
        )?;
        add_item(chan, &spprops, "FRAME", None, l, c, linelen)?;
        add_item(chan, &spprops, "REFPOS", None, l, c, linelen)?;
        add_item(chan, &spprops, "FLAVOUR", None, l, c, linelen)?;
        let indent = if pretty { 0 } else { -1 };
        put_region_props(chan, &mut spprops, &id, indent, l, c, linelen)?;
        let prefix = coord_prefix(&id, "Position ");
        add_item(chan, &spprops, "POSITION", prefix, l, c, linelen)?;
        add_item(chan, &spprops, "UNIT", Some("unit "), l, c, linelen)?;
        add_item(chan, &spprops, "ERROR", Some("Error "), l, c, linelen)?;
        add_item(
            chan,
            &spprops,
            "RESOLUTION",
            Some("Resolution "),
            l,
            c,
            linelen,
        )?;
        add_item(chan, &spprops, "SIZE", Some("Size "), l, c, linelen)?;
        add_item(chan, &spprops, "PIXSIZE", Some("PixSize "), l, c, linelen)?;
        if pretty && has_text(l) {
            put_line(chan, l)?;
            *c = linelen;
        }
    }

    if let Some(spprops) = get_key_map(props, "SPECTRAL_PROPS")? {
        let (l, c) = (&mut line, &mut crem);
        add_item(chan, &spprops, "ID", None, l, c, linelen)?;
        if let Some(sub_id) = spprops.get_0c("ID")? {
            id = sub_id;
        }
        add_item(
            chan,
            &spprops,
            "FILLFACTOR",
            Some("fillfactor "),
            l,
            c,
            linelen,
        )?;
        add_item(chan, &spprops, "REFPOS", None, l, c, linelen)?;
        add_item(chan, &spprops, "LOLIMIT", None, l, c, linelen)?;
        add_item(chan, &spprops, "HILIMIT", None, l, c, linelen)?;
        let prefix = coord_prefix(&id, "Spectral ");
        add_item(chan, &spprops, "SPECTRAL", prefix, l, c, linelen)?;
        add_item(chan, &spprops, "UNIT", Some("unit "), l, c, linelen)?;
        add_item(chan, &spprops, "ERROR", Some("Error "), l, c, linelen)?;
        add_item(
            chan,
            &spprops,
            "RESOLUTION",
            Some("Resolution "),
            l,
            c,
            linelen,
        )?;
        add_item(chan, &spprops, "PIXSIZE", Some("PixSize "), l, c, linelen)?;
        if pretty && has_text(l) {
            put_line(chan, l)?;
            *c = linelen;
        }
    }

    if let Some(spprops) = get_key_map(props, "REDSHIFT_PROPS")? {
        let (l, c) = (&mut line, &mut crem);
        add_item(chan, &spprops, "ID", None, l, c, linelen)?;
        if let Some(sub_id) = spprops.get_0c("ID")? {
            id = sub_id;
        }
        add_item(
            chan,
            &spprops,
            "FILLFACTOR",
            Some("fillfactor "),
            l,
            c,
            linelen,
        )?;
        add_item(chan, &spprops, "REFPOS", None, l, c, linelen)?;
        add_item(chan, &spprops, "TYPE", None, l, c, linelen)?;
        add_item(chan, &spprops, "DOPPLERDEF", None, l, c, linelen)?;
        add_item(chan, &spprops, "LOLIMIT", None, l, c, linelen)?;
        add_item(chan, &spprops, "HILIMIT", None, l, c, linelen)?;
        let prefix = coord_prefix(&id, "Redshift ");
        add_item(chan, &spprops, "REDSHIFT", prefix, l, c, linelen)?;
        add_item(chan, &spprops, "UNIT", Some("unit "), l, c, linelen)?;
        add_item(chan, &spprops, "ERROR", Some("Error "), l, c, linelen)?;
        add_item(
            chan,
            &spprops,
            "RESOLUTION",
            Some("Resolution "),
            l,
            c,
            linelen,
        )?;
        add_item(chan, &spprops, "PIXSIZE", Some("PixSize "), l, c, linelen)?;
        if pretty && has_text(l) {
            put_line(chan, l)?;
            *c = linelen;
        }
    }

    if !line.is_empty() && has_text(&line) {
        chan.base.write_line("StcsChan", &line)?;
    }
    Ok(())
}

/// Stores the string `value` under `key` in `km`, unless it is `def`,
/// compared without regard to case, and `defs` is false, in which case `key`
/// is removed from `km`.
// C: stcschan.c `MapPut0C`.
fn map_put0c(km: &mut KeyMap, key: &str, value: &str, def: &str, defs: bool) -> AstResult<()> {
    if chr_match(value, def) && !defs {
        km.map_remove(key)
    } else {
        km.put_0c(key, value, None)
    }
}

/// Stores the number `value` under `key` in `km`, unless it is `def` and
/// `defs` is false, in which case `key` is removed from `km`; a
/// [`BAD_VALUE`] is not stored.
// C: stcschan.c `MapPut0D`.
fn map_put0d(km: &mut KeyMap, key: &str, value: f64, def: f64, defs: bool) -> AstResult<()> {
    if value == BAD_VALUE {
        return Ok(());
    }
    if value == def && !defs {
        km.map_remove(key)
    } else {
        km.put_0d(key, value, None)
    }
}

/// The sub-phrase KeyMap stored under `key` in `props`, or a new, empty, one
/// if there is none.
// C: `astMapGet0A` of the key, or `astKeyMap` stored under the key. C
// changes the stored KeyMap through the pointer it gets; the port changes
// the copy and stores it back.
fn sub_phrase(props: &KeyMap, key: &str) -> AstResult<KeyMap> {
    Ok(get_key_map(props, key)?.unwrap_or_default())
}

/// Whether `props` has a property that is given in the units of the
/// sub-phrase but that a write does not set, so that the units it gives must
/// be kept.
// C: WriteRegion's `retain_units`.
fn retains_units(props: &KeyMap) -> AstResult<bool> {
    Ok(props.map_has_key("RESOLUTION")?
        || props.map_has_key("PIXSIZE")?
        || props.map_has_key("SIZE")?)
}

/// `region` simplified, as a Region.
fn simplify_region(region: &dyn Region) -> AstResult<DynRegion> {
    let simplified = <dyn Mapping>::simplify(region)?;
    AnyObject::from_mapping(simplified.as_ref())
        .and_then(AnyObject::into_region)
        .ok_or_else(|| {
            AstError::new(
                ErrorCode::Inter,
                "astWrite(StcsChan): Simplifying a Region did not give a Region \
                 (internal AST programming error).",
            )
        })
}

/// Whether the simplified Mapping from the Frame `region` was defined in to
/// the Frame it represents is a UnitMap.
// C: `astIsAUnitMap( astRegMapping( region ) )`.
fn has_unit_reg_mapping(region: &dyn Region) -> AstResult<bool> {
    let map = region
        .get_region_frameset()
        .mapping(FrameRef::Base, FrameRef::Current)?;
    Ok(<dyn Mapping>::simplify(map.as_ref())?
        .as_any()
        .is::<UnitMap>())
}

/// The [`AST__INTER`](ErrorCode::Inter) error for a sub-phrase Frame that is
/// not of the class its axis was found in.
fn wrong_frame(what: &str, class: &str) -> AstError {
    AstError::new(
        ErrorCode::Inter,
        format!(
            "astWrite(StcsChan): The {what} axis is not described by a {class} \
             (internal AST programming error)."
        ),
    )
}

/// The System of the TimeFrame `region` represents, or `None` if it does not
/// represent a TimeFrame.
fn time_system(region: &dyn Region) -> Option<TimeSystem> {
    region
        .get_region_frame()
        .as_any()
        .downcast_ref::<TimeFrame>()
        .map(TimeFrame::system)
}

/// The System of the SkyFrame `region` represents, or `None` if it does not
/// represent a SkyFrame.
fn sky_system(region: &dyn Region) -> Option<SkySystem> {
    region
        .get_region_frame()
        .as_any()
        .downcast_ref::<SkyFrame>()
        .map(SkyFrame::system)
}

/// The System of the SpecFrame `region` represents, or `None` if it does not
/// represent a SpecFrame.
fn spec_system(region: &dyn Region) -> Option<SpecSystem> {
    region
        .get_region_frame()
        .as_any()
        .downcast_ref::<SpecFrame>()
        .map(SpecFrame::system)
}

/// Sets the System of the SpecFrame `region` represents to `sys`, remapping
/// `region` into the new system.
fn set_spec_system(region: &mut dyn Region, sys: SpecSystem, what: &str) -> AstResult<()> {
    region.remap_frame(&|f| match f.as_any_mut().downcast_mut::<SpecFrame>() {
        Some(spec) => spec.set_system(sys),
        None => Err(wrong_frame(what, "SpecFrame")),
    })
}

/// Sets the Unit of axis `axis` (1-based) of the Frame `region` represents
/// to `unit`, remapping `region` into the new units.
fn set_region_unit(region: &mut dyn Region, axis: usize, unit: &str) -> AstResult<()> {
    region.remap_frame(&|f| f.set_unit(axis, unit))
}

/// The Equinox of `sky` as a decimal year, as a get of its value as a number
/// gives it: rounded to the digits the text of the value has.
// C: astGetD( frm, "Equinox" ), which reads back the text skyframe.c
// `GetAttrib` makes with astFmtDecimalYr.
fn sky_equinox(sky: &SkyFrame) -> AstResult<f64> {
    let text = fmt_decimal_yr(sky.equinox_year(), DBL_DIG);
    text.parse().map_err(|_| {
        AstError::new(
            ErrorCode::Inter,
            format!(
                "astWrite(StcsChan): Cannot read the Equinox \"{text}\" as a number \
                 (internal AST programming error)."
            ),
        )
    })
}

/// The STC-S name of the standard of rest `sor`, or `UNKNOWNRefPos` for one
/// STC-S does not name.
// C: WriteRegion's spectral and redshift `tsor`.
fn refpos_name(sor: StdOfRest) -> &'static str {
    match sor {
        StdOfRest::Geocentric => "GEOCENTER",
        StdOfRest::Barycentric => "BARYCENTER",
        StdOfRest::Heliocentric => "HELIOCENTER",
        StdOfRest::Topocentric => "TOPOCENTER",
        StdOfRest::Lsrk => "LSRK",
        StdOfRest::Lsrd => "LSRD",
        StdOfRest::Galactic => "GALACTIC_CENTER",
        StdOfRest::LocalGroup | StdOfRest::Source => "UNKNOWNRefPos",
    }
}

/// Formats the time `value`, in the system of the TimeFrame `frm`, as an
/// absolute time and stores it under `key` in `props`.
///
/// When `frm` has a Format the value is formatted with it.
/// Otherwise the value is written as the value already stored under `key`
/// is, with as many decimal places: a Julian date when it starts with `JD`,
/// a Modified Julian date when it starts with `MJD`, and otherwise an ISO
/// date and time; without a stored value it is an ISO date and time with one
/// decimal place in the seconds.
///
/// # Errors
///
/// Those of reading `key` from `props`, of converting the value to the
/// system it is written in, and of formatting it.
// C: stcschan.c `StoreTimeProp`. When `frm` has a Format, C formats with
// `frm` itself and clears its TimeOrigin, so the value is converted by a
// UnitMap and not made absolute; the port formats with a copy whose
// TimeOrigin is cleared (docs/issues/c-library-quirks.md).
fn store_time_prop(props: &mut KeyMap, frm: &TimeFrame, key: &str, value: f64) -> AstResult<()> {
    let mut fmtfrm = frm.clone();
    if !frm.test_format_str(1)? {
        if let Some(oldval) = props.get_0c(key)? {
            // The digits after the decimal point.
            let ndp = oldval.find('.').map_or(0, |dot| {
                oldval[dot + 1..]
                    .bytes()
                    .take_while(u8::is_ascii_digit)
                    .count()
            });

            // For the "%d" formats the Axis formatter casts the value to an
            // integer, as C's AxisFormat does.
            if oldval.starts_with("JD") {
                fmtfrm.set_system(TimeSystem::Jd)?;
                if ndp > 0 {
                    fmtfrm.set_format_str(1, &format!("JD %.{ndp}f"))?;
                } else {
                    fmtfrm.set_format_str(1, "JD %d")?;
                }
            } else if oldval.starts_with("MJD") {
                fmtfrm.set_system(TimeSystem::Mjd)?;
                if ndp > 0 {
                    fmtfrm.set_format_str(1, &format!("MJD %.{ndp}f"))?;
                } else {
                    fmtfrm.set_format_str(1, "MJD %d")?;
                }
            } else {
                fmtfrm.set_format_str(1, &format!("iso.{ndp}T"))?;
            }
        } else {
            fmtfrm.set_format_str(1, "iso.1T")?;
        }
    }

    // The value is written as an absolute time.
    fmtfrm.clear_time_origin();

    let mut from = frm.clone();
    let fs = from.convert_to(&mut fmtfrm, &[""])?.ok_or_else(|| {
        AstError::new(
            ErrorCode::Inter,
            "astWrite(StcsChan): Cannot convert a time to the system it is \
             written in (internal AST programming error).",
        )
    })?;
    let fmtval = fs.tran1(&[value], true)?[0];
    let fmttxt = Frame::format(&fmtfrm, 1, fmtval)?;
    props.put_0c(key, &fmttxt, None)
}

/// Appends `value`, formatted with the format `fmt`, and a space to `prop`.
// C: `FormatValue( buf, sizeof( buf ), ... )` and two `astAppendString`.
fn append_value(prop: &mut String, fmt: &str, value: f64) {
    prop.push_str(&format_value(fmt, value, FORMAT_BUFLEN));
    prop.push(' ');
}

/// Stores `prop` under `key` in `km` without its trailing space, if it has
/// anything.
// C: `if( prop && nc > 0 ) { prop[ nc - 1 ] = 0; astMapPut0C( ... ); }`.
fn store_list(km: &mut KeyMap, key: &str, prop: &mut String) -> AstResult<()> {
    if !prop.is_empty() {
        prop.pop();
        km.put_0c(key, prop, None)?;
    }
    Ok(())
}

/// Stores in `spprops` the STC-S properties that describe the shape of the
/// space Region `spreg`, of `nspace` axes, returning the kind of shape, or
/// `None` if STC-S cannot describe it, in which case a warning says why.
///
/// Each value is multiplied by `scale` and formatted as the value already
/// stored for the property is, or with `defdigs` significant digits if
/// there is none.
/// `issky` says whether the axes are those of a SkyFrame, which gives the
/// position angle of an Ellipse from north through east.
/// A negated Region is written as a `Not` of the Region, and a compound
/// Region as the Regions it combines, each in a KeyMap of its own; a
/// negated NullRegion is the whole sky.
///
/// # Errors
///
/// [`ErrorCode::Badin`] for a warning when Strict is set, and the errors of
/// finding the shape of `spreg` and of storing the properties.
// C: stcschan.c `GetRegionProps`. To write a negated Region C negates
// `spreg` and negates it back; `spreg` is the copy `astPickAxes` made, so the
// port writes a negated copy of its own.
fn get_region_props(
    chan: &mut StcsChan,
    spreg: &dyn Region,
    spprops: &mut KeyMap,
    nspace: usize,
    defdigs: i32,
    scale: f64,
    issky: bool,
) -> AstResult<Option<SpaceId>> {
    let mut ok = true;
    let mut prop = String::new();
    let spaceid: Option<SpaceId>;
    let any = spreg.as_any();

    // A negated NullRegion covers the whole sky, so it is tested for before
    // the general test for a negated Region below, which would write it as
    // a "Not" around a NullRegion that STC-S cannot describe.
    if any.is::<NullRegion>() && spreg.is_negated() {
        spaceid = Some(SpaceId::AllSky);
        spprops.put_0c("ID", "AllSky", None)?;
    } else if spreg.is_negated() {
        spaceid = Some(SpaceId::Not);
        let unnegated = spreg.negated_copy();
        let mut new_props = KeyMap::new();
        if get_region_props(
            chan,
            unnegated.as_ref(),
            &mut new_props,
            nspace,
            defdigs,
            scale,
            issky,
        )?
        .is_none()
        {
            ok = false;
        }
        spprops.put_0c("ID", "Not", None)?;
        spprops.put_0a("REGION1", AnyObject::KeyMap(Box::new(new_props)), None)?;
        spprops.put_0i("NREG", 1, None)?;
    } else if let Some(circle) = any.downcast_ref::<Circle>() {
        spaceid = Some(SpaceId::Circle);
        spprops.put_0c("ID", "Circle", None)?;

        let (centre, a, _) = circle.circle_pars()?;
        for (i, &c) in centre.iter().enumerate().take(nspace) {
            if c != BAD_VALUE {
                let fmt = get_fmt("CENTRE", spprops, i, defdigs)?;
                append_value(&mut prop, &fmt, scale * c);
            } else {
                ok = false;
                chan.add_warning(
                    1,
                    "The supplied Circle contains one or more bad centre axis values.",
                    "astWrite",
                )?;
                break;
            }
        }
        store_list(spprops, "CENTRE", &mut prop)?;

        if a != BAD_VALUE {
            let fmt = get_fmt("RADIUS", spprops, 0, defdigs)?;
            spprops.put_0c(
                "RADIUS",
                &format_value(&fmt, scale * a, FORMAT_BUFLEN),
                None,
            )?;
        } else {
            ok = false;
            chan.add_warning(
                1,
                "The supplied Circle has an undefined radius.",
                "astWrite",
            )?;
        }
    } else if any.is::<Interval>() || any.is::<BoxRegion>() {
        spaceid = Some(SpaceId::PositionInterval);
        spprops.put_0c("ID", "PositionInterval", None)?;

        let (lbnd, ubnd) = spreg.get_region_bounds()?;
        let undefined = |v: f64| v == BAD_VALUE || v == f64::MAX || v == -f64::MAX;

        for (i, &lo) in lbnd.iter().enumerate().take(nspace) {
            if undefined(lo) {
                chan.add_warning(
                    1,
                    &format!("Spatial axis {} has an undefined lower limit.", i + 1),
                    "astWrite",
                )?;
                ok = false;
                break;
            }
            let fmt = get_fmt("LOLIMIT", spprops, i, defdigs)?;
            append_value(&mut prop, &fmt, scale * lo);
        }
        store_list(spprops, "LOLIMIT", &mut prop)?;

        prop.clear();
        for (i, &hi) in ubnd.iter().enumerate().take(nspace) {
            if undefined(hi) {
                chan.add_warning(
                    1,
                    &format!("Spatial axis {} has an undefined upper limit.", i + 1),
                    "astWrite",
                )?;
                ok = false;
                break;
            }
            let fmt = get_fmt("HILIMIT", spprops, i, defdigs)?;
            append_value(&mut prop, &fmt, scale * hi);
        }
        store_list(spprops, "HILIMIT", &mut prop)?;
    } else if let Some(ellipse) = any.downcast_ref::<Ellipse>() {
        spaceid = Some(SpaceId::Ellipse);
        spprops.put_0c("ID", "Ellipse", None)?;

        let pars = ellipse.ellipse_pars()?;
        for (i, &c) in pars.centre.iter().enumerate().take(nspace) {
            if c != BAD_VALUE {
                let fmt = get_fmt("CENTRE", spprops, i, defdigs)?;
                append_value(&mut prop, &fmt, scale * c);
            } else {
                ok = false;
                chan.add_warning(
                    1,
                    "The supplied Ellipse contains one or more bad centre axis values.",
                    "astWrite",
                )?;
                break;
            }
        }
        store_list(spprops, "CENTRE", &mut prop)?;

        let (a, b, mut angle) = (pars.a, pars.b, pars.angle);
        if a != BAD_VALUE && b != BAD_VALUE && angle != BAD_VALUE {
            let fmt = get_fmt("RADIUS1", spprops, 0, defdigs)?;
            spprops.put_0c(
                "RADIUS1",
                &format_value(&fmt, scale * a, FORMAT_BUFLEN),
                None,
            )?;

            let fmt = get_fmt("RADIUS2", spprops, 0, defdigs)?;
            spprops.put_0c(
                "RADIUS2",
                &format_value(&fmt, scale * b, FORMAT_BUFLEN),
                None,
            )?;

            // The angle in degrees, in the direction STC-S uses.
            angle *= AST__DR2D;
            if !issky {
                angle = 90.0 - angle;
            }

            // Whole turns are removed first from a value far out of range,
            // since the loops below remove one turn at a time and would
            // never end for a value too large to be changed by one turn.
            if angle.abs() > 1.0e8 {
                angle %= 360.0;
            }
            while angle < 0.0 {
                angle += 360.0;
            }
            while angle >= 360.0 {
                angle -= 360.0;
            }

            let fmt = get_fmt("POSANGLE", spprops, 0, defdigs)?;
            spprops.put_0c("POSANGLE", &format_value(&fmt, angle, FORMAT_BUFLEN), None)?;
        } else {
            // C's spelling.
            chan.add_warning(
                1,
                "The gemeotric parameters of the supplied Ellipse are undefined.",
                "astWrite",
            )?;
            ok = false;
        }
    } else if any.is::<Polygon>() {
        spaceid = Some(SpaceId::Polygon);
        spprops.put_0c("ID", "Polygon", None)?;

        let points = spreg.region_points()?;
        let fmt = get_fmt("VERTICES", spprops, 0, defdigs)?;
        for j in 0..points.npoint() {
            // C's `break` leaves the axis loop only, so each vertex with a
            // bad value adds the warning.
            for i in 0..nspace {
                let v = points.axis(i)[j];
                if v != BAD_VALUE {
                    append_value(&mut prop, &fmt, scale * v);
                } else {
                    chan.add_warning(
                        1,
                        "The supplied Polygon contains one or more bad axis values.",
                        "astWrite",
                    )?;
                    ok = false;
                    break;
                }
            }
        }
        store_list(spprops, "VERTICES", &mut prop)?;
    } else if any.is::<PointList>() {
        spaceid = Some(SpaceId::Position);
        spprops.put_0c("ID", "Position", None)?;

        let points = spreg.region_points()?;
        if points.npoint() > 1 {
            chan.add_warning(
                1,
                "The supplied PointList contains more than one position.",
                "astWrite",
            )?;
            ok = false;
        } else {
            for i in 0..nspace {
                let v = points.axis(i)[0];
                if v != BAD_VALUE {
                    let fmt = get_fmt("POSITION", spprops, i, defdigs)?;
                    append_value(&mut prop, &fmt, scale * v);
                } else {
                    chan.add_warning(
                        1,
                        "The supplied PointList contains one or more bad axis values.",
                        "astWrite",
                    )?;
                    ok = false;
                    break;
                }
            }
            store_list(spprops, "POSITION", &mut prop)?;
        }
    } else {
        // A Region that is not a CmpRegion, such as a Prism, may simplify to
        // one.
        let simplified;
        let sreg: &dyn Region = if any.is::<CmpRegion>() {
            spreg
        } else {
            simplified = simplify_region(spreg)?;
            simplified.as_ref()
        };

        if let Some(cmp) = sreg.as_any().downcast_ref::<CmpRegion>() {
            let (oper, reg_list) = cmp.reg_cmp_region_list();
            let (id, name) = match oper {
                CmpOperator::And => (SpaceId::Intersection, "Intersection"),
                CmpOperator::Or => (SpaceId::Union, "Union"),
                CmpOperator::Xor => (SpaceId::Difference, "Difference"),
            };
            spaceid = Some(id);
            spprops.put_0c("ID", name, None)?;

            for (i, reg) in reg_list.iter().enumerate() {
                if ok {
                    let mut new_props = KeyMap::new();
                    if get_region_props(
                        chan,
                        reg.as_ref(),
                        &mut new_props,
                        nspace,
                        defdigs,
                        scale,
                        issky,
                    )?
                    .is_none()
                    {
                        ok = false;
                    }
                    spprops.put_0a(
                        &format!("REGION{}", i + 1),
                        AnyObject::KeyMap(Box::new(new_props)),
                        None,
                    )?;
                }
            }
            spprops.put_0i("NREG", reg_list.len() as i32, None)?;
        } else {
            let class = mapping_class_name(spreg);
            chan.add_warning(
                1,
                &format!(
                    "The supplied {class} cannot be written out since STC-S does not \
                     support {class} regions."
                ),
                "astWrite",
            )?;
            ok = false;
            spaceid = None;
        }
    }

    Ok(if ok { spaceid } else { None })
}

/// Adds to `props` the STC-S properties that describe the Region `reg`, one
/// sub-phrase KeyMap for each of its time, space, spectral and redshift
/// axes, replacing any values `props` already has for them, and returns
/// whether `reg` could be described.
///
/// A property that a write does not set, such as a resolution, is kept,
/// and so are the units it is given in; a value is formatted with as many
/// digits as the value already stored for its property has.
/// A Region that cannot be described in STC-S, and an axis that is not
/// used, adds a warning that says why.
///
/// # Errors
///
/// [`ErrorCode::Badin`] for a warning when Strict is set, and the errors of
/// finding the properties of `reg` and of storing them.
// C: stcschan.c `WriteRegion`.
pub(super) fn write_region(
    chan: &mut StcsChan,
    reg: &dyn Region,
    props: &mut KeyMap,
) -> AstResult<bool> {
    let mut ok = true;
    let defs = chan.config().full() == Full::Maximum;

    // STC-S requires that the shape refers to the coordinate system the
    // description gives, while an AST Region's class gives its shape in the
    // Frame it was defined in. So the Region can be written only if the
    // simplified Mapping between the two Frames is a UnitMap, which it may
    // become if the Region is simplified.
    let simplified;
    let sreg: &dyn Region = if has_unit_reg_mapping(reg)? {
        reg
    } else {
        simplified = simplify_region(reg)?;
        if !has_unit_reg_mapping(simplified.as_ref())? {
            chan.add_warning(
                1,
                "The supplied Region does not have a supported shape within its \
                 current coordinate system.",
                "astWrite",
            )?;
            ok = false;
        }
        simplified.as_ref()
    };

    // A value safe to test unbounded axes with.
    let lim = crate::math::sqrt(f64::MAX);

    // The time, space, spectral and redshift axes of the Region.
    let mut timeax = None;
    let mut spaceax: Vec<usize> = Vec::with_capacity(3);
    let mut issky = false;
    let mut specax = None;
    let mut redax = None;

    let efrm = sreg.get_region_frame();
    for i in 0..sreg.naxes() {
        let (pfrm, _) = efrm.primary_frame(i);
        let class = frame_class_name(pfrm.as_any());
        let dom = pfrm.domain();
        let nspace = spaceax.len();

        if class == "TimeFrame" {
            if timeax.is_none() {
                timeax = Some(i);
            } else {
                chan.add_warning(
                    1,
                    &format!(
                        "More than one time axis found. Extra axis (axis {}) will be ignored.",
                        i + 1
                    ),
                    "astWrite",
                )?;
            }
        } else if class == "SkyFrame" {
            if issky || nspace == 0 {
                if nspace < 2 {
                    spaceax.push(i);
                    issky = true;
                } else {
                    chan.add_warning(
                        1,
                        &format!(
                            "More than two sky frame axes found. Extra axis (axis {}) will be \
                             ignored.",
                            i + 1
                        ),
                        "astWrite",
                    )?;
                }
            } else {
                chan.add_warning(
                    1,
                    &format!(
                        "Mixture of basic and sky frame axes found. Sky frame axis {} will be \
                         ignored.",
                        i + 1
                    ),
                    "astWrite",
                )?;
            }
        } else if class == "Frame" {
            if !issky {
                if nspace < 3 {
                    spaceax.push(i);
                } else {
                    chan.add_warning(
                        1,
                        &format!(
                            "More than three basic space frame axes found. Extra axis (axis {}) \
                             will be ignored.",
                            i + 1
                        ),
                        "astWrite",
                    )?;
                }
            } else {
                chan.add_warning(
                    1,
                    &format!(
                        "Mixture of basic and sky frame axes found. Basic frame axis {} will be \
                         ignored.",
                        i + 1
                    ),
                    "astWrite",
                )?;
            }
        } else if class == "SpecFrame" && dom == "SPECTRUM" {
            if specax.is_none() {
                specax = Some(i);
            } else {
                chan.add_warning(
                    1,
                    &format!(
                        "More than one spectral axis found. Extra axis (axis {}) will be ignored.",
                        i + 1
                    ),
                    "astWrite",
                )?;
            }
        } else if class == "SpecFrame" && dom == "REDSHIFT" {
            if redax.is_none() {
                redax = Some(i);
            } else {
                chan.add_warning(
                    1,
                    &format!(
                        "More than one redshift axis found. Extra axis (axis {}) will be ignored.",
                        i + 1
                    ),
                    "astWrite",
                )?;
            }
        } else {
            chan.add_warning(
                1,
                &format!(
                    "Could not classify axis {} (class={class} domain={dom}). It will be ignored.",
                    i + 1
                ),
                "astWrite",
            )?;
        }
    }
    let nspace = spaceax.len();

    // Whether there is anything to write.
    ok = ok && (timeax.is_some() || nspace > 0 || specax.is_some() || redax.is_some());

    // The time sub-phrase.
    if let Some(timeax) = timeax {
        match pick_axes_region(sreg, &[timeax])? {
            PickedAxes::Frame(_) => {
                chan.add_warning(
                    1,
                    "Cannot determine the region covered by the time axis.",
                    "astWrite",
                )?;
                ok = false;
            }
            PickedAxes::Region(mut spreg) => {
                let mut spprops = sub_phrase(props, "TIME_PROPS")?;
                let mut fill = spreg.fill_factor();

                // The bounds are wanted as MJDs.
                if time_system(spreg.as_ref()) != Some(TimeSystem::Mjd) {
                    spreg.set_adaptive(true);
                    spreg.remap_frame(&|f| match f.as_any_mut().downcast_mut::<TimeFrame>() {
                        Some(time) => time.set_system(TimeSystem::Mjd),
                        None => Err(wrong_frame("time", "TimeFrame")),
                    })?;
                }

                let (lbnd, ubnd) = spreg.get_region_bounds()?;
                let spfrm = spreg.get_region_frame();
                let Some(timefrm) = spfrm.as_any().downcast_ref::<TimeFrame>() else {
                    chan.add_warning(
                        1,
                        "The time sub-phrase in the supplied KeyMap is not described using \
                         an AST TimeFrame.",
                        "astWrite",
                    )?;
                    // C goes on to ask the Frame for its TimeScale, which is
                    // an error for a Frame that is not a TimeFrame.
                    return Err(wrong_frame("time", "TimeFrame"));
                };

                if lbnd[0] == ubnd[0] {
                    spprops.put_0c("ID", "Time", None)?;
                    store_time_prop(&mut spprops, timefrm, "TIME", lbnd[0])?;
                    fill = BAD_VALUE;
                } else if lbnd[0] > -lim && ubnd[0] < lim {
                    spprops.put_0c("ID", "TimeInterval", None)?;
                    store_time_prop(&mut spprops, timefrm, "START", lbnd[0])?;
                    store_time_prop(&mut spprops, timefrm, "STOP", ubnd[0])?;
                } else if lbnd[0] > -lim {
                    spprops.put_0c("ID", "StartTime", None)?;
                    store_time_prop(&mut spprops, timefrm, "START", lbnd[0])?;
                } else {
                    spprops.put_0c("ID", "StopTime", None)?;
                    store_time_prop(&mut spprops, timefrm, "STOP", ubnd[0])?;
                }

                map_put0d(&mut spprops, "FILLFACTOR", fill, 1.0, defs)?;

                let ts = timefrm.timescale();
                let tts = match ts {
                    TimeScale::Tt => "TT",
                    TimeScale::Tai => "TAI",
                    TimeScale::Utc => "UTC",
                    TimeScale::Tdb => "TDB",
                    TimeScale::Tcg => "TCG",
                    TimeScale::Tcb => "TCB",
                    TimeScale::Lmst => "LST",
                    _ => {
                        chan.add_warning(
                            1,
                            &format!("Timescale '{}' is unsupported by STC-S.", ts.as_str()),
                            "astWrite",
                        )?;
                        ok = false;
                        "nil"
                    }
                };
                map_put0c(&mut spprops, "TIMESCALE", tts, "nil", defs)?;

                // A TimeFrame has no reference position, so any already in
                // the KeyMap is kept.
                if !spprops.map_has_key("REFPOS")? {
                    spprops.put_0c("REFPOS", "TOPOCENTER", None)?;
                }

                // An explicit uncertainty gives the Error.
                if let Some(unc) = spreg.get_unc(false)? {
                    let unit = if retains_units(&spprops)? {
                        spprops.get_0c("UNIT")?.unwrap_or_else(|| "s".to_owned())
                    } else {
                        "s".to_owned()
                    };
                    map_put0c(&mut spprops, "UNIT", &unit, "s", defs)?;

                    // C clears Adaptive on the copy before setting its Unit,
                    // but its Unit setter remaps the Region whatever Adaptive
                    // is.
                    let mut unca = unc;
                    if unit != unca.unit(1)? {
                        unca.set_adaptive(false);
                        set_region_unit(unca.as_mut(), 1, &unit)?;
                    }

                    let (lbnd, ubnd) = unca.get_region_bounds()?;
                    let error = 0.5 * (ubnd[0] - lbnd[0]);
                    let defdigs = unca.digits();
                    let fmt = get_fmt("ERROR", &spprops, 0, defdigs)?;
                    spprops.put_0c("ERROR", &format_value(&fmt, error, FORMAT_BUFLEN), None)?;
                    spprops.put_1d("DERROR", &[error], None)?;
                }

                props.put_0a("TIME_PROPS", AnyObject::KeyMap(Box::new(spprops)), None)?;
            }
        }
    }

    // The space sub-phrase.
    if nspace > 0 && ok {
        match pick_axes_region(sreg, &spaceax)? {
            PickedAxes::Frame(_) => {
                chan.add_warning(
                    1,
                    "Cannot determine the region covered by the space axes.",
                    "astWrite",
                )?;
                ok = false;
            }
            PickedAxes::Region(mut spreg) => {
                let mut spprops = sub_phrase(props, "SPACE_PROPS")?;

                // A SkyFrame must be in a system STC-S supports.
                if issky {
                    let sys = sky_system(spreg.as_ref());
                    if !matches!(
                        sys,
                        Some(
                            SkySystem::Fk4
                                | SkySystem::Fk5
                                | SkySystem::Icrs
                                | SkySystem::Ecliptic
                                | SkySystem::Galactic
                                | SkySystem::Supergalactic
                                | SkySystem::Unknown
                        )
                    ) {
                        spreg.set_adaptive(true);
                        spreg.remap_frame(
                            &|f| match f.as_any_mut().downcast_mut::<SkyFrame>() {
                                Some(sky) => {
                                    sky.set_system(SkySystem::Icrs);
                                    Ok(())
                                }
                                None => Err(wrong_frame("space", "SkyFrame")),
                            },
                        )?;
                    }
                }

                let spfrm = spreg.get_region_frame();
                let mut prop = String::new();

                // The units of the radius, error and so on: for a SkyFrame
                // those the KeyMap gives, or degrees, and otherwise those of
                // the Region.
                let scale;
                if issky {
                    let (unit, s) = match spprops.get_0c("UNIT")?.as_deref() {
                        Some("arcmin") => ("arcmin", AST__DR2D * 60.0),
                        Some("arcsec") => ("arcsec", AST__DR2D * 3600.0),
                        _ => ("deg", AST__DR2D),
                    };
                    scale = s;
                    map_put0c(&mut spprops, "UNIT", unit, "deg", defs)?;
                } else {
                    scale = 1.0;

                    if retains_units(&spprops)? {
                        // The Region is converted to the units the KeyMap
                        // gives, one word for each axis, the last word
                        // serving for any axes after it. C passes the rest of
                        // the property from the word on as the unit.
                        let unit_prop = spprops.get_0c("UNIT")?.unwrap_or_else(|| "deg".to_owned());
                        let mut unit = unit_prop.as_str();
                        for i in 0..nspace {
                            set_region_unit(spreg.as_mut(), i + 1, unit)?;
                            let rest = unit
                                .trim_start_matches(|c: char| !(c.is_ascii() && is_space(c as u8)));
                            let rest = rest
                                .trim_start_matches(|c: char| c.is_ascii() && is_space(c as u8));
                            if !rest.is_empty() {
                                unit = rest;
                            }
                        }
                    } else {
                        // The units of the Region are kept, and must be ones
                        // STC-S supports.
                        let mut allthesame = true;
                        let mut unit1: Option<String> = None;
                        for i in 0..nspace {
                            let unit = spreg.unit(i + 1)?;
                            match &unit1 {
                                None => unit1 = Some(unit.clone()),
                                Some(u1) => {
                                    if unit != *u1 {
                                        allthesame = false;
                                    }
                                }
                            }
                            if !matches!(
                                unit.as_str(),
                                "deg"
                                    | "arcmin"
                                    | "arcsec"
                                    | "m"
                                    | "mm"
                                    | "km"
                                    | "AU"
                                    | "pc"
                                    | "kpc"
                                    | "Mpc"
                            ) {
                                chan.add_warning(
                                    1,
                                    &format!("Cannot use spatial units '{unit}'."),
                                    "astWrite",
                                )?;
                                ok = false;
                                break;
                            }
                            prop.push_str(&unit);
                            prop.push(' ');
                        }

                        if !allthesame {
                            store_list(&mut spprops, "UNIT", &mut prop)?;
                        } else if let Some(unit1) = unit1 {
                            spprops.put_0c("UNIT", &unit1, None)?;
                        }
                    }
                }

                let fill = spreg.fill_factor();

                // The digits for a property the KeyMap has no value for.
                let defdigs = spfrm.digits();

                let spaceid = get_region_props(
                    chan,
                    spreg.as_ref(),
                    &mut spprops,
                    nspace,
                    defdigs,
                    scale,
                    issky,
                )?;
                if spaceid.is_none() {
                    ok = false;
                }

                if ok {
                    if spaceid != Some(SpaceId::Position) {
                        map_put0d(&mut spprops, "FILLFACTOR", fill, 1.0, defs)?;
                    }

                    // The coordinate frame.
                    let mut tfrm: Option<String> = None;
                    if issky {
                        let sky = spfrm
                            .as_any()
                            .downcast_ref::<SkyFrame>()
                            .ok_or_else(|| wrong_frame("space", "SkyFrame"))?;
                        let (name, equinox) = match sky.system() {
                            SkySystem::Fk4 => (Some("B1950"), Some(1950.0)),
                            SkySystem::Fk5 => (Some("J2000"), Some(2000.0)),
                            SkySystem::Icrs => (Some("ICRS"), None),
                            SkySystem::Ecliptic => (Some("ECLIPTIC"), Some(2000.0)),
                            SkySystem::Galactic => (Some("GALACTIC"), None),
                            SkySystem::Supergalactic => (Some("SUPER_GALACTIC"), None),
                            SkySystem::Unknown => (None, None),
                            other => {
                                chan.add_warning(
                                    1,
                                    &format!(
                                        "Sky system '{}' is unsupported by STC-S.",
                                        other.as_str()
                                    ),
                                    "astWrite",
                                )?;
                                ok = false;
                                (None, None)
                            }
                        };
                        tfrm = name.map(str::to_owned);

                        if let (Some(name), Some(equinox)) = (name, equinox) {
                            // C: astGetD( spfrm, "Equinox" ), the decimal
                            // year the Equinox is formatted as, read back.
                            let got = sky_equinox(sky)?;
                            if got != equinox {
                                chan.add_warning(
                                    1,
                                    &format!(
                                        "STC-S requires an equinox of {} for the {name} frame, \
                                         but the supplied SkyFrame equinox is {}.",
                                        sprintf_double("%g", equinox),
                                        sprintf_double("%g", got)
                                    ),
                                    "astWrite",
                                )?;
                                ok = false;
                                tfrm = None;
                            }
                        }
                    }

                    // Otherwise the Domain, if it is set and names a frame
                    // STC-S knows.
                    if tfrm.is_none() && spfrm.test_domain() {
                        let dom = spfrm.domain();
                        if matches!(
                            dom,
                            "ICRS"
                                | "FK5"
                                | "FK4"
                                | "J2000"
                                | "B1950"
                                | "ECLIPTIC"
                                | "GALACTIC"
                                | "GALACTIC_II"
                                | "SUPER_GALACTIC"
                                | "GEO_C"
                                | "GEO_D"
                        ) {
                            tfrm = Some(dom.to_owned());
                        } else {
                            chan.add_warning(
                                1,
                                &format!(
                                    "'UNKNOWNFrame' being used in place of unsupported frame \
                                     '{dom}'."
                                ),
                                "astWrite",
                            )?;
                        }
                    }
                    spprops.put_0c("FRAME", tfrm.as_deref().unwrap_or("UNKNOWNFrame"), None)?;

                    // A SkyFrame or Frame has no reference position, so any
                    // already in the KeyMap is kept.
                    if !spprops.map_has_key("REFPOS")? {
                        spprops.put_0c("REFPOS", "TOPOCENTER", None)?;
                    }

                    let flavour = if issky {
                        "SPHER2"
                    } else if nspace == 1 {
                        "CART1"
                    } else if nspace == 2 {
                        "CART2"
                    } else {
                        "CART3"
                    };
                    map_put0c(&mut spprops, "FLAVOUR", flavour, "SPHER2", defs)?;

                    // An explicit uncertainty gives the Error: the half-width
                    // of its bounding box on each axis, as an arc-distance on
                    // the sky.
                    if let Some(unc) = spreg.get_unc(false)? {
                        let (lbnd, ubnd) = unc.get_region_bounds()?;
                        let pcen = if issky {
                            Some(unc.reg_centre_query(FrameRef::Current)?.ok_or_else(|| {
                                AstError::new(
                                    ErrorCode::Inter,
                                    "astWrite(StcsChan): The uncertainty Region has no \
                                     centre (internal AST programming error).",
                                )
                            })?)
                        } else {
                            None
                        };

                        prop.clear();
                        let defdigs = unc.digits();
                        for i in 0..nspace {
                            if ubnd[i] != BAD_VALUE && lbnd[i] != BAD_VALUE {
                                let error = match &pcen {
                                    None => 0.5 * (ubnd[i] - lbnd[i]),
                                    Some(pcen) => {
                                        let p1 = if i == 0 {
                                            [ubnd[0], pcen[1]]
                                        } else {
                                            [pcen[0], ubnd[1]]
                                        };
                                        spfrm.distance(pcen, &p1)?
                                    }
                                };
                                let fmt = get_fmt("ERROR", &spprops, i, defdigs)?;
                                append_value(&mut prop, &fmt, scale * error);
                            } else {
                                prop.clear();
                                break;
                            }
                        }
                        store_list(&mut spprops, "ERROR", &mut prop)?;
                    }
                }

                props.put_0a("SPACE_PROPS", AnyObject::KeyMap(Box::new(spprops)), None)?;
            }
        }
    }

    // The spectral sub-phrase.
    if let Some(specax) = specax {
        match pick_axes_region(sreg, &[specax])? {
            PickedAxes::Frame(_) => {
                chan.add_warning(
                    1,
                    "Cannot determine the region covered by the spectral axis.",
                    "astWrite",
                )?;
                ok = false;
            }
            PickedAxes::Region(mut spreg) => {
                let mut spprops = sub_phrase(props, "SPECTRAL_PROPS")?;

                // The units the KeyMap gives are kept if it has a property
                // in them that a write does not set, and the Region is
                // converted to them and their system. Otherwise the Region's
                // system and units are used, or related ones STC-S supports.
                let mut sys: Option<SpecSystem>;
                let unit: String;
                if retains_units(&spprops)? {
                    unit = spprops.get_0c("UNIT")?.unwrap_or_else(|| "Hz".to_owned());
                    sys = match unit.as_str() {
                        "Hz" | "MHz" | "GHz" => Some(SpecSystem::Freq),
                        "m" | "mm" | "um" | "nm" | "Angstrom" => Some(SpecSystem::Wavelen),
                        "eV" | "keV" | "MeV" => Some(SpecSystem::Energy),
                        _ => {
                            chan.add_warning(
                                1,
                                &format!("Illegal STC-S units '{unit}' found in supplied KeyMap"),
                                "astWrite",
                            )?;
                            ok = false;
                            None
                        }
                    };
                } else {
                    sys = spec_system(spreg.as_ref());
                    let region_unit = spreg.unit(1)?;
                    unit = match sys {
                        Some(SpecSystem::Energy) => {
                            if matches!(region_unit.as_str(), "eV" | "keV" | "MeV") {
                                region_unit
                            } else {
                                "eV".to_owned()
                            }
                        }
                        Some(
                            SpecSystem::Wavelen
                            | SpecSystem::Airwave
                            | SpecSystem::Voptical
                            | SpecSystem::Redshift,
                        ) => {
                            sys = Some(SpecSystem::Wavelen);
                            if matches!(region_unit.as_str(), "m" | "mm" | "um" | "nm" | "Angstrom")
                            {
                                region_unit
                            } else {
                                "m".to_owned()
                            }
                        }
                        _ => {
                            sys = Some(SpecSystem::Freq);
                            if matches!(region_unit.as_str(), "Hz" | "MHz" | "GHz") {
                                region_unit
                            } else {
                                "Hz".to_owned()
                            }
                        }
                    };
                }

                map_put0c(&mut spprops, "UNIT", &unit, "Hz", defs)?;

                if sys != spec_system(spreg.as_ref()) || unit != spreg.unit(1)? {
                    let sys = sys.ok_or_else(|| no_system("spectral", &unit))?;
                    spreg.set_adaptive(true);
                    set_spec_system(spreg.as_mut(), sys, "spectral")?;
                    set_region_unit(spreg.as_mut(), 1, &unit)?;
                }

                let mut fill = spreg.fill_factor();
                let (lbnd, ubnd) = spreg.get_region_bounds()?;
                let spfrm = spreg.get_region_frame();
                let Some(specfrm) = spfrm.as_any().downcast_ref::<SpecFrame>() else {
                    chan.add_warning(
                        1,
                        "The spectral sub-phrase in the supplied KeyMap is not described \
                         using an AST SpecFrame.",
                        "astWrite",
                    )?;
                    // C goes on to ask the Frame for its StdOfRest, which is
                    // an error for a Frame that is not a SpecFrame.
                    return Err(wrong_frame("spectral", "SpecFrame"));
                };

                if lbnd[0] == ubnd[0] {
                    spprops.put_0c("ID", "Spectral", None)?;
                    spprops.put_0d("SPECTRAL", lbnd[0], None)?;
                    fill = BAD_VALUE;
                } else if lbnd[0] > -lim && ubnd[0] < lim {
                    spprops.put_0c("ID", "SpectralInterval", None)?;
                    spprops.put_0d("LOLIMIT", lbnd[0], None)?;
                    spprops.put_0d("HILIMIT", ubnd[0], None)?;
                } else {
                    ok = false;
                    chan.add_warning(
                        1,
                        "Cannot write out an unbounded spectral interval.",
                        "astWrite",
                    )?;
                }

                map_put0d(&mut spprops, "FILLFACTOR", fill, 1.0, defs)?;
                let tsor = refpos_name(specfrm.std_of_rest());
                map_put0c(&mut spprops, "REFPOS", tsor, "UNKNOWNRefPos", defs)?;
                map_put0c(&mut spprops, "UNIT", &unit, "Hz", defs)?;

                // An explicit uncertainty gives the Error.
                if let Some(unc) = spreg.get_unc(false)? {
                    let (lbnd, ubnd) = unc.get_region_bounds()?;
                    let error = 0.5 * (ubnd[0] - lbnd[0]);
                    let defdigs = spfrm.digits();
                    let fmt = get_fmt("ERROR", &spprops, 0, defdigs)?;
                    spprops.put_0c("ERROR", &format_value(&fmt, error, FORMAT_BUFLEN), None)?;
                    spprops.put_1d("DERROR", &[error], None)?;
                }

                props.put_0a("SPECTRAL_PROPS", AnyObject::KeyMap(Box::new(spprops)), None)?;
            }
        }
    }

    // The redshift sub-phrase.
    if let Some(redax) = redax {
        match pick_axes_region(sreg, &[redax])? {
            PickedAxes::Frame(_) => {
                chan.add_warning(
                    1,
                    "Cannot determine the region covered by the redshift axis.",
                    "astWrite",
                )?;
                ok = false;
            }
            PickedAxes::Region(mut spreg) => {
                let mut spprops = sub_phrase(props, "REDSHIFT_PROPS")?;

                // The system the KeyMap gives is kept if it has a property in
                // it that a write does not set, and the Region is converted
                // to it. Otherwise the Region's system is used.
                let sys: Option<SpecSystem>;
                if retains_units(&spprops)? {
                    let dopdef = spprops
                        .get_0c("DOPPLERDEF")?
                        .unwrap_or_else(|| "OPTICAL".to_owned());
                    let typ = spprops
                        .get_0c("TYPE")?
                        .unwrap_or_else(|| "VELOCITY".to_owned());

                    if chr_match(&typ, "VELOCITY") {
                        if chr_match(&dopdef, "OPTICAL") {
                            sys = Some(SpecSystem::Voptical);
                        } else if chr_match(&dopdef, "RADIO") {
                            sys = Some(SpecSystem::Vradio);
                        } else if chr_match(&dopdef, "RELATIVISTIC") {
                            sys = Some(SpecSystem::Vrel);
                        } else {
                            chan.add_warning(
                                1,
                                &format!(
                                    "Illegal STC-S DopplerDef '{dopdef}' found in supplied \
                                     KeyMap"
                                ),
                                "astWrite",
                            )?;
                            ok = false;
                            sys = None;
                        }
                    } else if chr_match(&typ, "REDSHIFT") {
                        if chr_match(&dopdef, "OPTICAL") {
                            sys = Some(SpecSystem::Redshift);
                        } else {
                            chan.add_warning(
                                1,
                                &format!(
                                    "Unsupported combination of DopplerDef='{dopdef}' and \
                                     Type='{typ}' found in supplied KeyMap"
                                ),
                                "astWrite",
                            )?;
                            ok = false;
                            sys = None;
                        }
                    } else {
                        chan.add_warning(
                            1,
                            &format!(
                                "Illegal STC-S Redshift Type '{typ}' found in supplied KeyMap"
                            ),
                            "astWrite",
                        )?;
                        ok = false;
                        sys = None;
                    }
                } else {
                    sys = spec_system(spreg.as_ref());
                }

                let unit = if sys == Some(SpecSystem::Redshift) {
                    ""
                } else {
                    "km/s"
                };
                map_put0c(&mut spprops, "UNIT", unit, unit, defs)?;

                if sys != spec_system(spreg.as_ref()) || unit != spreg.unit(1)? {
                    let sys = sys.ok_or_else(|| no_system("redshift", unit))?;
                    spreg.set_adaptive(true);
                    set_spec_system(spreg.as_mut(), sys, "redshift")?;
                    set_region_unit(spreg.as_mut(), 1, unit)?;
                }

                let mut fill = spreg.fill_factor();
                let (lbnd, ubnd) = spreg.get_region_bounds()?;
                let spfrm = spreg.get_region_frame();
                let Some(specfrm) = spfrm.as_any().downcast_ref::<SpecFrame>() else {
                    chan.add_warning(
                        1,
                        "The redshift sub-phrase in the supplied KeyMap is not described \
                         using an AST SpecFrame.",
                        "astWrite",
                    )?;
                    // C goes on to ask the Frame for its StdOfRest, which is
                    // an error for a Frame that is not a SpecFrame.
                    return Err(wrong_frame("redshift", "SpecFrame"));
                };

                if lbnd[0] == ubnd[0] {
                    spprops.put_0c("ID", "Redshift", None)?;
                    spprops.put_0d("REDSHIFT", lbnd[0], None)?;
                    fill = BAD_VALUE;
                } else if lbnd[0] > -lim && ubnd[0] < lim {
                    spprops.put_0c("ID", "RedshiftInterval", None)?;
                    spprops.put_0d("LOLIMIT", lbnd[0], None)?;
                    spprops.put_0d("HILIMIT", ubnd[0], None)?;
                } else {
                    ok = false;
                    chan.add_warning(
                        1,
                        "Cannot write out an unbounded redshift interval.",
                        "astWrite",
                    )?;
                }

                map_put0d(&mut spprops, "FILLFACTOR", fill, 1.0, defs)?;
                let tsor = refpos_name(specfrm.std_of_rest());
                map_put0c(&mut spprops, "REFPOS", tsor, "UNKNOWNRefPos", defs)?;

                let (typ, dopdef) = match sys {
                    Some(SpecSystem::Voptical) => ("VELOCITY", "OPTICAL"),
                    Some(SpecSystem::Vradio) => ("VELOCITY", "RADIO"),
                    Some(SpecSystem::Vrel) => ("VELOCITY", "RELATIVISTIC"),
                    _ => ("REDSHIFT", "OPTICAL"),
                };
                spprops.put_0c("DOPPLERDEF", dopdef, None)?;
                map_put0c(&mut spprops, "TYPE", typ, "REDSHIFT", defs)?;
                map_put0c(&mut spprops, "UNIT", unit, unit, defs)?;

                // An explicit uncertainty gives the Error.
                if let Some(unc) = spreg.get_unc(false)? {
                    let (lbnd, ubnd) = unc.get_region_bounds()?;
                    let error = 0.5 * (ubnd[0] - lbnd[0]);
                    let defdigs = spfrm.digits();
                    let fmt = get_fmt("ERROR", &spprops, 0, defdigs)?;
                    spprops.put_0c("ERROR", &format_value(&fmt, error, FORMAT_BUFLEN), None)?;
                    spprops.put_1d("DERROR", &[error], None)?;
                }

                props.put_0a("REDSHIFT_PROPS", AnyObject::KeyMap(Box::new(spprops)), None)?;
            }
        }
    }

    Ok(ok)
}

/// The [`AST__INTER`](ErrorCode::Inter) error for a spectral or redshift
/// Region whose system must be changed when the units the KeyMap gives name
/// none.
// C uses the `sys` of the sub-phrase written before, or AST__BADSYSTEM, in
// this case (docs/issues/c-library-quirks.md).
fn no_system(what: &str, unit: &str) -> AstError {
    AstError::new(
        ErrorCode::Inter,
        format!(
            "astWrite(StcsChan): No {what} system to convert the Region to for the \
             STC-S properties in the supplied KeyMap (units '{unit}') (internal AST \
             programming error)."
        ),
    )
}

/// Writes `object` to the sink of `chan` as an STC-S description, returning
/// the number of objects written.
///
/// `object` is a Region, whose properties are written, or a KeyMap that
/// holds a Region under `AREA`, whose properties are written, a Region
/// under `COORDS`, usually a PointList, whose positions are written, and a
/// KeyMap of properties under `PROPS`, which supplies those a Region does
/// not give, such as the resolution.
/// A KeyMap with sub-phrase KeyMaps of its own, such as `SPACE_PROPS`, is
/// itself the properties.
/// The `COORDS` Region is converted into the coordinate system of the
/// `AREA` Region.
///
/// An object that is neither, or a KeyMap with nothing to write, adds a
/// warning and writes nothing, but is counted as written.
/// A Region STC-S cannot describe adds a warning that says why, and is not
/// written.
///
/// # Errors
///
/// [`ErrorCode::Badin`] for a warning when Strict is set, and the errors of
/// finding the properties of the Regions and of writing to the sink.
// C: stcschan.c `Write`. C stores the properties it finds in the caller's
// properties KeyMap; the port works on a copy
// (docs/issues/c-library-quirks.md).
pub(super) fn write(chan: &mut StcsChan, object: &AnyObject) -> AstResult<usize> {
    // C flushes the output to any SinkFile whether or not the write failed.
    let result = write_object(chan, object);
    chan.base.flush();
    result
}

/// The body of [`write`], before the output is flushed.
fn write_object(chan: &mut StcsChan, object: &AnyObject) -> AstResult<usize> {
    let method = "astWrite";
    let class = "StcsChan";

    let mut area: Option<DynRegion> = None;
    let mut coords: Option<DynRegion> = None;
    let mut props: Option<KeyMap> = None;

    if let Some(region) = object.as_region() {
        area = Some(region.clone_region());
    } else if let AnyObject::KeyMap(km) = object {
        let mut errname = None;
        let mut wantclass = "";
        let mut errclass = "";

        if let Some(obj) = km.get_0a("AREA")? {
            match region_or_class(stored_object(obj, "AREA")?) {
                Ok(region) => area = Some(region),
                Err(cls) => {
                    wantclass = "Region";
                    errclass = cls;
                    errname = Some("AREA");
                }
            }
        }

        if let Some(obj) = km.get_0a("COORDS")? {
            match region_or_class(stored_object(obj, "COORDS")?) {
                Ok(region) => coords = Some(region),
                Err(cls) => {
                    wantclass = "Region";
                    errclass = cls;
                    errname = Some("COORDS");
                }
            }
        }

        if let Some(obj) = km.get_0a("PROPS")? {
            match stored_object(obj, "PROPS")? {
                AnyObject::KeyMap(p) => props = Some(*p),
                other => {
                    wantclass = "KeyMap";
                    errclass = other.class_name();
                    errname = Some("PROPS");
                }
            }
        }

        // A KeyMap with sub-phrase KeyMaps is the properties themselves.
        if km.get_0a("TIME_PROPS")?.is_some()
            || km.get_0a("SPACE_PROPS")?.is_some()
            || km.get_0a("SPECTRAL_PROPS")?.is_some()
            || km.get_0a("REDSHIFT_PROPS")?.is_some()
        {
            props = Some((**km).clone());
        }

        if let Some(errname) = errname {
            chan.add_warning(
                1,
                &format!(
                    "The supplied KeyMap contains a {errclass} called '{errname}'. But \
                     '{errname}' should be a {wantclass} (programming error)."
                ),
                method,
            )?;
        }

        if area.is_none() && coords.is_none() && props.is_none() {
            chan.add_warning(
                1,
                &format!(
                    "The supplied KeyMap does not contains anything that can be written out \
                     through a {class}."
                ),
                method,
            )?;
        }

        // The COORDS Region is mapped into the Frame of the AREA Region.
        if let (Some(area), Some(old)) = (area.as_mut(), coords.as_mut()) {
            if let Some(fs) = old.convert_to(area.as_mut(), &[" "])? {
                let map = fs.mapping(FrameRef::Base, FrameRef::Current)?;
                let new_coords = old.map_region(map.as_ref(), fs.current())?;
                *old = new_coords;
            } else {
                chan.add_warning(
                    1,
                    "Cannot convert between the co-ordinate frame of the COORDS Region and \
                     the co-ordinate frame of the AREA Region.",
                    method,
                )?;
            }
        }
    } else {
        let objclass = object.class_name();
        chan.add_warning(
            1,
            &format!(
                "Failed to write out a {objclass} through a {class}. The {class} class \
                 cannot be used to write out a {objclass}."
            ),
            method,
        )?;
    }

    let mut props = props.unwrap_or_default();

    // The COORDS properties are found first, so that the sub-phrase
    // identifiers the AREA gives replace those the COORDS give.
    let mut ret = match &coords {
        Some(coords) => write_region(chan, coords.as_ref(), &mut props)?,
        None => true,
    };
    if let Some(area) = &area
        && ret
    {
        ret = write_region(chan, area.as_ref(), &mut props)?;
    }
    if ret {
        write_props(chan, &props)?;
    }
    Ok(usize::from(ret))
}

/// The object stored in a KeyMap entry `key` that holds an Object slot.
///
/// # Errors
///
/// [`ErrorCode::Inter`] for an empty slot, which C would pass on as a null
/// pointer.
fn stored_object(obj: Option<AnyObject>, key: &str) -> AstResult<AnyObject> {
    obj.ok_or_else(|| {
        AstError::new(
            ErrorCode::Inter,
            format!(
                "astWrite(StcsChan): The '{key}' entry in the supplied KeyMap holds no \
                 Object (internal AST programming error)."
            ),
        )
    })
}

/// `obj` as a Region, or its class name if it is not one.
fn region_or_class(obj: AnyObject) -> Result<DynRegion, &'static str> {
    let class = obj.class_name();
    obj.into_region().ok_or(class)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text `write_props` writes for `props` through a StcsChan with the
    /// given StcsLength and Indent, split into lines.
    fn written(props: &KeyMap, stcs_length: i32, indent: i32) -> Vec<String> {
        let mut chan = StcsChan::with_string_sink();
        chan.set_stcs_length(stcs_length);
        chan.config_mut().set_indent(indent);
        write_props(&mut chan, props).unwrap();
        chan.into_string().lines().map(str::to_owned).collect()
    }

    fn key_map(entries: &[(&str, &str)]) -> KeyMap {
        let mut km = KeyMap::new();
        for (key, value) in entries {
            km.put_0c(key, value, None).unwrap();
        }
        km
    }

    fn with_space(space: KeyMap) -> KeyMap {
        let mut props = KeyMap::new();
        props
            .put_0a("SPACE_PROPS", AnyObject::KeyMap(Box::new(space)), None)
            .unwrap();
        props
    }

    fn circle(refpos: &str) -> KeyMap {
        key_map(&[
            ("ID", "Circle"),
            ("FRAME", "ICRS"),
            ("REFPOS", refpos),
            ("CENTRE", "10 20"),
            ("RADIUS", "1"),
        ])
    }

    #[test]
    fn circle_props_are_one_line_at_indent_zero() {
        let lines = written(&with_space(circle("TOPOCENTER")), 70, 0);
        assert_eq!(lines, ["Circle ICRS TOPOCENTER 10 20 1 "]);
    }

    #[test]
    fn stcs_length_is_ignored_at_indent_zero() {
        let lines = written(&with_space(circle("TOPOCENTER")), 10, 0);
        assert_eq!(lines, ["Circle ICRS TOPOCENTER 10 20 1 "]);
    }

    #[test]
    fn a_line_exactly_stcs_length_long_is_not_split() {
        let lines = written(&with_space(circle("TOPOCENTER")), 31, 1);
        assert_eq!(lines, ["Circle ICRS TOPOCENTER 10 20 1 "]);
        assert_eq!(lines[0].len(), 31);
    }

    #[test]
    fn the_trailing_space_is_dropped_when_no_room_is_left() {
        let lines = written(&with_space(circle("TOPOCENTER")), 30, 1);
        assert_eq!(lines, ["Circle ICRS TOPOCENTER 10 20 1"]);
    }

    #[test]
    fn a_word_of_stcs_length_or_more_is_appended_without_a_new_line() {
        let lines = written(&with_space(circle("ABCDEFGHIJKLMNOPQRST")), 10, 1);
        assert_eq!(
            lines,
            ["Circle ", "   ICRS ABCDEFGHIJKLMNOPQRST", "   10 20 1"]
        );
    }

    #[test]
    fn short_lines_split_like_c() {
        let lines = written(&with_space(circle("TOPOCENTER")), 20, 1);
        assert_eq!(lines, ["Circle ICRS ", "   TOPOCENTER 10 20 ", "   1 "]);
    }

    #[test]
    fn sub_phrases_are_separate_lines_only_when_pretty() {
        let mut props = with_space(circle("TOPOCENTER"));
        let time = key_map(&[
            ("ID", "TimeInterval"),
            ("TIMESCALE", "TT"),
            ("START", "1996-01-01T00:00:00"),
            ("STOP", "1996-01-01T00:30:00"),
        ]);
        props
            .put_0a("TIME_PROPS", AnyObject::KeyMap(Box::new(time)), None)
            .unwrap();
        assert_eq!(
            written(&props, 70, 1),
            [
                "TimeInterval TT 1996-01-01T00:00:00 1996-01-01T00:30:00 ",
                "Circle ICRS TOPOCENTER 10 20 1 ",
            ]
        );
        assert_eq!(
            written(&props, 70, 0),
            ["TimeInterval TT 1996-01-01T00:00:00 1996-01-01T00:30:00 \
                 Circle ICRS TOPOCENTER 10 20 1 "]
        );
    }

    #[test]
    fn a_compound_region_is_laid_out_like_c() {
        let mut union = key_map(&[("ID", "Union"), ("FRAME", "ICRS")]);
        union.put_0i("NREG", 2, None).unwrap();
        let region1 = key_map(&[("ID", "Circle"), ("CENTRE", "1 2"), ("RADIUS", "3")]);
        let region2 = key_map(&[("ID", "Box"), ("CENTRE", "4 5"), ("BSIZE", "6 7")]);
        union
            .put_0a("REGION1", AnyObject::KeyMap(Box::new(region1)), None)
            .unwrap();
        union
            .put_0a("REGION2", AnyObject::KeyMap(Box::new(region2)), None)
            .unwrap();
        let props = with_space(union);
        assert_eq!(
            written(&props, 70, 1),
            [
                "Union ICRS ( ",
                "      Circle 1 2 3 ",
                "      Box 4 5 6 7 ",
                "   ) "
            ]
        );
        assert_eq!(
            written(&props, 70, 0),
            ["Union ICRS ( Circle 1 2 3 Box 4 5 6 7 ) "]
        );
    }

    #[test]
    fn convex_and_unknown_identifiers_are_internal_errors() {
        for (id, text) in [
            ("Convex", "astWrite(StcsChan): No Convex support yet"),
            ("Blob", "astWrite(StcsChan): Illegal 'spaceid' value"),
        ] {
            let mut chan = StcsChan::with_string_sink();
            let props = with_space(key_map(&[("ID", id)]));
            let err = write_props(&mut chan, &props).unwrap_err();
            assert_eq!(err.code(), ErrorCode::Inter);
            assert!(err.to_string().contains(text), "{err}");
        }
    }

    #[test]
    fn a_missing_shape_property_is_an_error() {
        let mut chan = StcsChan::with_string_sink();
        let props = with_space(key_map(&[("ID", "Circle"), ("CENTRE", "1 2")]));
        let err = write_props(&mut chan, &props).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Mpker);
    }

    #[test]
    fn format_value_falls_back_to_dbl_dig_digits() {
        assert_eq!(format_value("%.3g", 1234.5, 100), "1.23e+03");
        assert_eq!(format_value("%.300g", 1.0 / 3.0, 50), "0.33333333333333331");
        assert_eq!(format_value("%.0f", 1e100, 50), "1e+100");
    }

    #[test]
    fn get_fmt_follows_the_word_and_the_last_word_takes_the_first_format() {
        let props = key_map(&[("CENTRE", "10.25 -3e2 7.125")]);
        assert_eq!(get_fmt("CENTRE", &props, 0, 7).unwrap(), "%.2f");
        assert_eq!(get_fmt("CENTRE", &props, 1, 7).unwrap(), "%.1g");
        assert_eq!(get_fmt("CENTRE", &props, 2, 7).unwrap(), "%.2f");
        let props = key_map(&[("CENTRE", "10.25 -3e2")]);
        assert_eq!(get_fmt("CENTRE", &props, 1, 7).unwrap(), "%.2f");
        assert_eq!(get_fmt("RADIUS", &props, 0, 7).unwrap(), "%.7g");
    }
}
