// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Formatting STC-S property values and laying out the written text.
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

// C: stcschan.c `AddItem`, `FormatValue`, `GetFmt`, `PutRegionProps` and
// `WriteProps`. The `nc` argument C passes alongside the line buffer is the
// length of `line` here.

use super::super::Channel;
use super::StcsChan;
use super::read::{SpaceId, space_id};
use super::words::is_space;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::fitschan::chr_match;
use crate::frames::axis_format::sprintf_double;
use crate::keymap::KeyMap;
use crate::serial::AnyObject;
use crate::serial::native_write::DBL_DIG;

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
/// Every property read must be present: `km`, and each KeyMap in it, is
/// left with [KeyError](KeyMap::key_error) cleared.
///
/// # Errors
///
/// - [`ErrorCode::Inter`] for a Convex or an identifier that names no
///   shape.
/// - [`ErrorCode::Mpker`] for a property the shape needs that `km` does not
///   have.
/// - Those of writing to the sink.
// C: stcschan.c `PutRegionProps`. C sets KeyError on `km` for the call, so
// a missing property is an error, and clears it on return.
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

            // C passes `id` on to the argument Regions and overwrites it
            // with each one's identifier, so an argument without one takes
            // the identifier last read.
            let mut id = id.to_owned();
            let nreg = km.get_0i("NREG")?.unwrap_or(0);
            for ireg in 1..=nreg {
                let key = format!("REGION{ireg}");
                // With KeyError set a missing REGION<n> is an error, so the
                // `None` arm is not reached.
                let Some(mut reg_props) = get_key_map(km, &key)? else {
                    continue;
                };

                if indent > 0 {
                    line.extend(std::iter::repeat_n(' ', indent as usize));
                    *crem -= indent;
                }

                add_item(chan, &reg_props, "ID", None, line, crem, linelen)?;
                if let Some(reg_id) = reg_props.get_0c("ID")? {
                    id = reg_id;
                }
                put_region_props(chan, &mut reg_props, &id, indent, line, crem, linelen)?;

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
