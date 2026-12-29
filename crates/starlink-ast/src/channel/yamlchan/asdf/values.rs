// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The values of an ASDF document that are more than a number or a string:
//! arrays (an ndarray, or a sequence of sequences), quantities with units,
//! times and positions on the Earth.

// C: yamlchan.c `ReadNDArray` (:9503), `ReadSequence` (:10762),
// `GetQuantity` (:5215), `GetQuantityV` (:5322), `GetTime` (:5695) and
// `ReadEarthLocation` (:8717). C passes the YamlChan to the array readers but
// none of them uses it, so the port does not.

use crate::constants::BAD_VALUE;
use crate::erfa::{Ellipsoid, gc2gd};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::frames::{Frame, SkyFrame, TimeFrame, TimeScale, TimeSystem};
use crate::keymap::{AstType, KeyMap, SortBy};
use crate::units::unit_mapper;

use super::super::tree::SEQ_TYPE;
use super::class::{
    NULL_TEXT, error_naming_class, get0_a, get0_c, get0_d, get1_d, is_a, map_get0a, scan_int,
    starts_like,
};
use super::{MXDIM, c_int, expect_class, read_error, report_after};

/// An array of numbers: its values, the first axis varying fastest, and the
/// length of each axis.
///
/// A scalar has no axes.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct NdArray {
    pub(super) values: Vec<f64>,
    pub(super) dims: Vec<usize>,
}

/// The number held as the property `name` of `km`, a quantity, converted to
/// `unit` if one is given; `def` if the property is absent and `usedef` is
/// true.
///
/// # Errors
///
/// - [`ErrorCode::Byaml`] if the property is absent and `usedef` is false,
///   if the quantity has no value or unit, or if its unit cannot be
///   converted to `unit`.
/// - The KeyMap's error if the property is not a mapping.
// C: GetQuantity (:5215).
pub(super) fn get_quantity(
    km: &KeyMap,
    name: &str,
    unit: Option<&str>,
    usedef: bool,
    def: f64,
) -> AstResult<f64> {
    let Some(quantity) = map_get0a(km, name)? else {
        return if usedef {
            Ok(def)
        } else {
            Err(super::class::error_naming_class(
                km,
                ErrorCode::Byaml,
                |class| format!("Failed to find property '{name}' in a '{class}'."),
            ))
        };
    };
    let mut result = get0_d(quantity, "value", false, 0.0)?;
    if let Some(unit) = unit {
        let qunit = quantity_unit(quantity)?;
        let Some(map) = unit_mapper(&qunit, unit)? else {
            return Err(unconvertible(name, &qunit, unit));
        };
        // A unit Mapping has one input and one output.
        result = map
            .tran1(&[result], true)?
            .first()
            .copied()
            .unwrap_or(BAD_VALUE);
    }
    Ok(result)
}

/// The unit of the quantity `quantity`.
fn quantity_unit(quantity: &KeyMap) -> AstResult<String> {
    get0_c(quantity, "unit", false, None).map(Option::unwrap_or_default)
}

/// The error for a quantity `name` whose unit `qunit` cannot be converted to
/// `unit`.
fn unconvertible(name: &str, qunit: &str, unit: &str) -> AstError {
    read_error(
        ErrorCode::Byaml,
        &format!("Failed to convert Quantity '{name}' from '{qunit}' to '{unit}'."),
    )
}

/// The numbers held as the property `name` of `km`, a quantity whose value
/// is a number or an ndarray of at most `mxdim` axes, converted to `unit` if
/// one is given.
///
/// `None` if the property is absent and `usedef` is true, and if the value
/// is the bad value.
///
/// # Errors
///
/// As for [`get_quantity`], and those of [`read_ndarray`].
// C: GetQuantityV (:5322). C converts the units of a bad scalar value with
// an element count it never set; the port converts nothing for it.
pub(super) fn get_quantity_v(
    km: &KeyMap,
    name: &str,
    unit: Option<&str>,
    usedef: bool,
    mxdim: usize,
) -> AstResult<Option<NdArray>> {
    let Some(quantity) = map_get0a(km, name)? else {
        return if usedef {
            Ok(None)
        } else {
            Err(super::class::error_naming_class(
                km,
                ErrorCode::Byaml,
                |class| format!("Failed to find property '{name}' in a '{class}'."),
            ))
        };
    };
    let mut result = if quantity.map_type("value")? == AstType::Object {
        let sub = get0_a(quantity, "value", false, Some("ndarray"))?;
        match sub {
            Some(sub) => Some(read_ndarray(sub, mxdim)?),
            None => None,
        }
    } else {
        let value = get0_d(quantity, "value", false, BAD_VALUE)?;
        (value != BAD_VALUE).then(|| NdArray {
            values: vec![value],
            dims: Vec::new(),
        })
    };
    if let Some(unit) = unit {
        let qunit = quantity_unit(quantity)?;
        let Some(map) = unit_mapper(&qunit, unit)? else {
            return Err(unconvertible(name, &qunit, unit));
        };
        if let Some(array) = result.as_mut() {
            array.values = map.tran1(&array.values, true)?;
        }
    }
    Ok(result)
}

/// The array held by the ndarray `km`, which must hold its values inline
/// under `data`, as a sequence of at most `mxdim` axes or as a flat sequence
/// of one axis.
///
/// # Errors
///
/// - [`ErrorCode::Byaml`] if `km` is not an ndarray, if its values are not
///   inline, and for the errors of [`read_sequence`].
/// - The KeyMap's error if a value is not a number.
// C: ReadNDArray (:9503).
pub(super) fn read_ndarray(km: &KeyMap, mxdim: usize) -> AstResult<NdArray> {
    read_ndarray_inner(km, mxdim)
        .map_err(|e| e.with_context("Error occurred when reading an ASDF 'ndarray' object."))
}

/// The text of the error for an ndarray without inline values.
const NO_DATA: &str = "ndarray has no 'data' entry - AST can only handle ndarrays that are \
    defined inline.";

// C carries on after a class test that passes with an error (an ndarray of a
// version it refuses): its tests for `source` and `data` then find neither,
// as KeyMap lookups report no key once the status is set, and it reports the
// missing `data` after the class test's error.
fn read_ndarray_inner(km: &KeyMap, mxdim: usize) -> AstResult<NdArray> {
    match is_a(km, "ndarray") {
        Ok(true) => {}
        Ok(false) => {
            return Err(error_naming_class(km, ErrorCode::Byaml, |class| {
                format!("Expected KeyMap to hold an ASDF ndarray but got a {class}")
            }));
        }
        Err(e) if e.passed => {
            return Err(report_after(
                e.err,
                ErrorCode::Byaml,
                &format!("astRead(YamlChan): {NO_DATA}"),
            ));
        }
        Err(e) => {
            return Err(report_after(
                e.err,
                ErrorCode::Byaml,
                &format!(
                    "astRead(YamlChan): Expected KeyMap to hold an ASDF ndarray but got a \
                     {NULL_TEXT}"
                ),
            ));
        }
    }
    if km.map_has_key("source")? {
        return Err(read_error(
            ErrorCode::Byaml,
            "ndarray is not defined inline - AST can only handle ndarrays that are defined \
             inline.",
        ));
    }
    if !km.map_has_key("data")? {
        return Err(read_error(ErrorCode::Byaml, NO_DATA));
    }
    if km.map_type("data")? == AstType::Object {
        match get0_a(km, "data", true, None)? {
            Some(sub) => read_sequence(sub, "data", mxdim),
            None => Ok(NdArray {
                values: Vec::new(),
                dims: Vec::new(),
            }),
        }
    } else {
        // A flat sequence of numbers is an array of one axis.
        let n = km.map_length("data")?;
        let n = i32::try_from(n).unwrap_or(i32::MAX);
        let values = get1_d(km, "data", false, n)?.unwrap_or_default();
        Ok(NdArray {
            dims: vec![values.len()],
            values,
        })
    }
}

/// The array held by the sequence of sequences `km`, the item `name` of a
/// mapping: each innermost sequence is held under a key `<name>_<i>_<j>...`
/// giving its indices on the outer axes.
///
/// # Errors
///
/// [`ErrorCode::Byaml`], following any error that is its cause, if `km` is
/// not a sequence, if its keys do not describe a whole array of at most
/// `mxdim` (and at most 10) axes, or a value is not a number.
// C: ReadSequence (:10762). C sorts the keys by setting SortBy on the KeyMap
// itself, which the read never looks at again; the port sorts the keys
// without changing the KeyMap. The sorted keys are only checked; the values
// are copied afterwards, row by row in the order of their indices, since
// alphabetical order puts `data_10` before `data_2`.
pub(super) fn read_sequence(km: &KeyMap, name: &str, mxdim: usize) -> AstResult<NdArray> {
    read_sequence_inner(km, name, mxdim).map_err(|e| {
        report_after(
            e,
            ErrorCode::Byaml,
            "astRead(YamlChan): Failed to read a sequence.",
        )
    })
}

fn read_sequence_inner(km: &KeyMap, name: &str, mxdim: usize) -> AstResult<NdArray> {
    if mxdim > MXDIM {
        return Err(read_error(
            ErrorCode::Inter,
            &format!(
                "mxdim value ({mxdim}) passed to ReadSequence is too large - (internal AST \
                 programming error)."
            ),
        ));
    }
    if let Some(class) = get0_c(km, "ASDFclass", false, None)?
        && class != SEQ_TYPE
    {
        return Err(read_error(
            ErrorCode::Byaml,
            &format!("Expected type '{SEQ_TYPE}' - got type '{class}'."),
        ));
    }

    // C's index and length variables are `int`, and it counts the elements
    // in a `size_t`; the port keeps those types, wrapping where C's
    // arithmetic does, so that a document claiming more elements than fit
    // reports the count C reports rather than overflowing.
    let nc = name.len();
    let mut odims = [0_i32; MXDIM];
    let mut ndim = 0_usize;
    let mut nel = 0_u64;
    for key in km.keys_sorted_by(SortBy::KeyUp) {
        if !key.as_bytes().starts_with(name.as_bytes()) {
            continue;
        }

        // The indices on each axis but the last, each after an underscore.
        // `key` starts with `name`, so it has at least `nc` bytes.
        let mut pkey = &key.as_bytes()[nc..];
        let mut idim = 0;
        while idim < MXDIM {
            let Some(rest) = pkey.strip_prefix(b"_") else {
                break;
            };
            let Some((dim, used)) = scan_int(rest) else {
                break;
            };
            odims[idim] = odims[idim].max(dim);
            pkey = &rest[used..];
            idim += 1;
        }
        if idim >= MXDIM {
            return Err(read_error(
                ErrorCode::Byaml,
                &format!("Key '{key}' looks wrong: too many dimensions."),
            ));
        }

        let len = c_int(km.map_length(&key)?);
        if ndim == 0 {
            ndim = idim;
            odims[idim] = len;
        } else if ndim != idim {
            return Err(read_error(
                ErrorCode::Byaml,
                &format!("Key '{key}' looks wrong: expected {ndim} dimensions but found {idim}."),
            ));
        }

        if len != odims[idim] {
            return Err(read_error(
                ErrorCode::Byaml,
                &format!(
                    "Key '{key}' has wrong length: expected {} but found {len}.",
                    odims[idim]
                ),
            ));
        }
        nel = nel.wrapping_add(i64::from(len) as u64);
    }

    ndim += 1;
    if ndim > mxdim {
        return Err(read_error(
            ErrorCode::Byaml,
            &format!("The array has {ndim} axes - no more than {mxdim} are allowed."),
        ));
    }
    // `ndim` is from 1 to `mxdim`, at most MXDIM, so `ndim - 1` and
    // `ndim - idim - 1` below index `odims`.
    for odim in odims.iter_mut().take(ndim - 1) {
        *odim = odim.wrapping_add(1);
    }
    // C converts each `int` length to `size_t` as it multiplies.
    let dims: Vec<u64> = (0..ndim)
        .map(|idim| i64::from(odims[ndim - idim - 1]) as u64)
        .collect();
    let nel_exp = dims.iter().fold(1_u64, |n, &d| n.wrapping_mul(d));
    if nel_exp != nel {
        return Err(read_error(
            ErrorCode::Byaml,
            &format!(
                "The number of elements in the array should be {nel_exp}, but {nel} were found."
            ),
        ));
    }

    // Every row is now known to be present, each under the key made of the
    // name and its index on each axis but the last. Copy the rows in the
    // order of their indices, the last index changing fastest, which is the
    // order they had in the YAML sequence.
    let mut values = Vec::new();
    if nel > 0 {
        let rowlen = usize::try_from(odims[ndim - 1]).unwrap_or(0);
        let nrow = odims[..ndim - 1].iter().fold(1_usize, |n, &d| {
            n.wrapping_mul(usize::try_from(d).unwrap_or(0))
        });
        let mut index = [0_i32; MXDIM];
        for _ in 0..nrow {
            let mut rowkey = name.to_string();
            for i in &index[..ndim - 1] {
                rowkey.push_str(&format!("_{i}"));
            }
            match km.get_1d_max(&rowkey, rowlen)? {
                Some(row) => values.extend(row),
                None => {
                    return Err(read_error(
                        ErrorCode::Inter,
                        &format!(
                            "Row '{rowkey}' of the array is missing (internal AST \
                             programming error)."
                        ),
                    ));
                }
            }
            // Move on to the index of the next row.
            for idim in (0..ndim - 1).rev() {
                index[idim] += 1;
                if index[idim] < odims[idim] {
                    break;
                }
                index[idim] = 0;
            }
        }
    }
    // The product is C's wrapped count, so dimensions that overflow it can
    // still match the number of values; each reader of `dims` checks them
    // against `values` before it relies on them.
    let dims = dims
        .into_iter()
        .map(|d| usize::try_from(d).unwrap_or(usize::MAX))
        .collect();
    Ok(NdArray { values, dims })
}

/// The array of numbers held as the property `name` of `km`: a sequence of
/// sequences of at most `mxdim` axes, read by [`read_sequence`], or a flat
/// sequence of numbers, an array of one axis (or, for an `mxdim` of zero, a
/// scalar).
///
/// `None` if the property is absent, or holds no values, and `usedef` is
/// true.
///
/// # Errors
///
/// [`ErrorCode::Byaml`], following any error that is its cause, if the
/// property is absent or empty and `usedef` is false, if a scalar is asked
/// for and a vector found, and for the errors of [`read_sequence`] and of
/// reading the numbers.
// C: GetSequence (:5488). C allocates the flat sequence's values by its
// length, so a sequence of no values gives no array, as an absent one does.
pub(super) fn get_sequence(
    km: &KeyMap,
    name: &str,
    usedef: bool,
    mxdim: usize,
) -> AstResult<Option<NdArray>> {
    get_sequence_inner(km, name, usedef, mxdim).map_err(|e| {
        // C asks for the class after the error, and so finds none.
        report_after(
            e,
            ErrorCode::Byaml,
            &format!(
                "astRead(YamlChan): Failed to get a sequence from property '{name}' in a \
                 '{NULL_TEXT}'."
            ),
        )
    })
}

fn get_sequence_inner(
    km: &KeyMap,
    name: &str,
    usedef: bool,
    mxdim: usize,
) -> AstResult<Option<NdArray>> {
    if mxdim > MXDIM {
        return Err(read_error(
            ErrorCode::Inter,
            &format!(
                "mxdim value ({mxdim}) passed to GetSequence is too large - (internal AST \
                 programming error)."
            ),
        ));
    }
    if km.map_type(name)? == AstType::Object {
        let Some(sub) = map_get0a(km, name)? else {
            return Ok(None);
        };
        return read_sequence(sub, name, mxdim).map(Some);
    }
    let len = if km.map_has_key(name)? {
        km.map_length(name)?
    } else {
        0
    };
    let values = if len > 0 {
        km.get_1d_max(name, len)?
    } else {
        None
    };
    match values {
        Some(values) if !values.is_empty() => {
            if mxdim == 0 {
                if values.len() > 1 {
                    return Err(read_error(
                        ErrorCode::Byaml,
                        &format!(
                            "Expected a scalar - found a vector of length {}.",
                            c_int(values.len())
                        ),
                    ));
                }
                Ok(Some(NdArray {
                    values,
                    dims: Vec::new(),
                }))
            } else {
                Ok(Some(NdArray {
                    dims: vec![values.len()],
                    values,
                }))
            }
        }
        _ if !usedef => Err(read_error(
            ErrorCode::Byaml,
            &format!("Failed to find property '{name}'."),
        )),
        _ => Ok(None),
    }
}

/// `text` without its leading white space.
// C: as `astFandl` finds it.
fn skip_blanks(text: &str) -> &str {
    text.trim_start_matches(|c: char| c.is_ascii() && crate::attributes::is_space(c as u8))
}

/// The time held as the property `name` of `km`, as a TDB MJD: a string, or
/// an ASDF time with a value, an optional format and a time scale; the
/// observer's position is that of `frm`.
///
/// The value is read as a TimeFrame reads a time, after the prefix that a
/// TimeFrame needs for the format (`B`, `J`, `JD` or `MJD`), which is added if
/// the value does not have it.
///
/// # Errors
///
/// - [`ErrorCode::Byaml`] if the property is neither a string nor a time,
///   the format is not one of `iso`, `byear`, `byear_str`, `jyear`,
///   `jyear_str`, `jd` and `mjd`, or the value cannot be read as a time.
/// - [`ErrorCode::Attin`] for a time scale the TimeFrame does not know.
// C: GetTime (:5755).
pub(super) fn get_time(km: &KeyMap, name: &str, frm: &dyn Frame) -> AstResult<f64> {
    let (value, format, scale) = match km.map_type(name)? {
        AstType::String => (get0_c(km, name, true, Some(" "))?, None, None),
        AstType::Object => {
            // C reports its class error after a failed Get0A too, the
            // class of the missing KeyMap printing as a null string.
            let time_error =
                |class: &str| format!("Expected KeyMap to hold a time but got a {class}");
            let sub = match get0_a(km, name, false, Some("time")) {
                Ok(Some(sub)) => sub,
                // A required property is never absent without an error.
                Ok(None) => {
                    return Err(read_error(
                        ErrorCode::Inter,
                        "No time (internal AST programming error).",
                    ));
                }
                Err(err) => {
                    return Err(report_after(
                        err,
                        ErrorCode::Byaml,
                        &format!("astRead(YamlChan): {}", time_error(NULL_TEXT)),
                    ));
                }
            };
            expect_class(sub, "time", time_error)?;
            let value = get0_c(sub, "value", false, None)?;
            let format = get0_c(sub, "format", true, None)?;
            let scale = get0_c(sub, "scale", false, None)?;
            let value = value.map(|v| skip_blanks(&v).to_string());
            let format = format.map(|v| skip_blanks(&v).to_string());
            let scale = scale.map(|v| skip_blanks(&v).to_string());
            if let Some(format) = format.as_deref()
                && ![
                    "iso",
                    "byear",
                    "byear_str",
                    "jyear",
                    "jyear_str",
                    "jd",
                    "mjd",
                ]
                .contains(&format)
            {
                return Err(read_error(
                    ErrorCode::Byaml,
                    &format!("Supplied ASDF Time uses unsupported format '{format}'."),
                ));
            }
            (value, format, scale)
        }
        _ => {
            return Err(read_error(
                ErrorCode::Byaml,
                &format!("The format of the Time object '{name}' is not supported by AST."),
            ));
        }
    };

    let mut tfrm = TimeFrame::new(TimeSystem::Mjd);
    let scale = scale.as_deref().unwrap_or("UTC");
    tfrm.set_timescale(time_scale(scale)?)?;
    Frame::set_obs_lat(&mut tfrm, frm.obs_lat())?;
    Frame::set_obs_lon(&mut tfrm, frm.obs_lon())?;
    Frame::set_obs_alt(&mut tfrm, frm.obs_alt())?;

    let mut value = value.unwrap_or_default();
    if let Some(format) = format.as_deref() {
        let (start, prefix) = match format {
            "byear" | "byear_str" => ("B", "B"),
            "jyear" | "jyear_str" => ("J", "J"),
            "jd" => ("JD", "JD "),
            "mjd" => ("MJD", "MJD "),
            _ => ("", ""),
        };
        if !starts_like(value.as_bytes(), start.as_bytes(), start.len()) {
            value = format!("{prefix}{value}");
        }
    }

    let (result, nc) = tfrm.unformat(1, &value)?;
    if nc != value.len() {
        return Err(read_error(
            ErrorCode::Byaml,
            &format!("The format of the Time object '{name}' ('{value}') is not supported by AST."),
        ));
    }
    tfrm.set_time_origin(result);
    tfrm.set_timescale(TimeScale::Tdb)?;
    Ok(tfrm.time_origin())
}

/// The time scale `text` names, as setting a TimeFrame's TimeScale attribute
/// from text reads it.
// C: `astSetC( tfrm, "TimeScale", ... )`, which timeframe.c `SetAttrib`
// matches with "timescale=%n%*s %n": a value of one word, after which
// `TimeScaleCode` names the scale or the setting is refused.
fn time_scale(text: &str) -> AstResult<TimeScale> {
    TimeScale::parse(text).ok_or_else(|| {
        AstError::new(
            ErrorCode::Attin,
            format!("astSetAttrib(TimeFrame): Invalid time scale description \"{text}\"."),
        )
    })
}

/// Set the observer's position in `frm` from the earth location `km`,
/// given as geocentric Cartesian coordinates on the WGS84 ellipsoid.
///
/// # Errors
///
/// [`ErrorCode::Byaml`] if `km` is not an earth location, names another
/// ellipsoid, or lacks a coordinate in units of length.
// C: ReadEarthLocation (:8717). ERFA's eraGc2gd gives -1e9 for each value on
// failure, which C stores; the port does the same.
pub(super) fn read_earth_location(km: &KeyMap, frm: &mut SkyFrame) -> AstResult<()> {
    read_earth_location_inner(km, frm)
        .map_err(|e| e.with_context("Error occurred when reading an ASDF 'earth_location' object."))
}

fn read_earth_location_inner(km: &KeyMap, frm: &mut SkyFrame) -> AstResult<()> {
    expect_class(km, "earthlocation", |class| {
        format!("Expected KeyMap to hold an earthlocation but got a {class}")
    })?;
    let ellipsoid = get0_c(km, "ellipsoid", true, Some("WGS84"))?.unwrap_or_default();
    if ellipsoid != "WGS84" {
        return Err(read_error(
            ErrorCode::Byaml,
            &format!(
                "Earth locations with respect to the {ellipsoid} ellipsoid are not supported \
                 by AST."
            ),
        ));
    }
    let obsgeo = [
        get_quantity(km, "x", Some("m"), false, 0.0)?,
        get_quantity(km, "y", Some("m"), false, 0.0)?,
        get_quantity(km, "z", Some("m"), false, 0.0)?,
    ];
    let (geolon, geolat, h) = gc2gd(Ellipsoid::Wgs84, &obsgeo).unwrap_or((-1e9, -1e9, -1e9));
    Frame::set_obs_lat(frm, geolat)?;
    Frame::set_obs_lon(frm, geolon)?;
    Frame::set_obs_alt(frm, h)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{sub, tree};
    use super::*;
    use crate::frames::SkySystem;

    #[test]
    fn a_nested_ndarray_varies_its_first_axis_fastest() {
        let km = tree("a: !s!asdf/core/ndarray-1.0.0 {data: [[1, 2, 3], [4, 5, 6]]}");
        let array = read_ndarray(sub(&km, "a"), 2).unwrap();
        assert_eq!(array.values, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        assert_eq!(array.dims, [3, 2]);
    }

    #[test]
    fn a_flat_ndarray_has_one_axis() {
        let km = tree("a: !s!asdf/core/ndarray-1.0.0 {data: [1, 2, 3]}");
        let array = read_ndarray(sub(&km, "a"), 2).unwrap();
        assert_eq!(array.values, [1.0, 2.0, 3.0]);
        assert_eq!(array.dims, [3]);
    }

    #[test]
    fn an_ndarray_of_too_many_axes_is_refused() {
        let km = tree("a: !s!asdf/core/ndarray-1.0.0 {data: [[[1, 2], [3, 4]], [[5, 6], [7, 8]]]}");
        let err = read_ndarray(sub(&km, "a"), 2).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Byaml);
        assert_eq!(
            err.message(),
            "astRead(YamlChan): The array has 3 axes - no more than 2 are allowed."
        );
        assert_eq!(
            err.context(),
            [
                "astRead(YamlChan): Failed to read a sequence.",
                "Error occurred when reading an ASDF 'ndarray' object.",
            ]
        );
    }

    /// Indices whose array would hold more elements than a 64-bit count
    /// can are reported with the count C's `size_t` arithmetic wraps to.
    #[test]
    fn indices_too_large_to_count_are_refused_as_c_counts_them() {
        let mut km = KeyMap::new();
        km.put_0c("ASDFclass", SEQ_TYPE, None).unwrap();
        km.put_1d("data_2000000000_2000000000_2000000000", &[1.0], None)
            .unwrap();
        let err = read_sequence(&km, "data", 4).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Byaml);
        assert_eq!(
            err.message(),
            "astRead(YamlChan): The number of elements in the array should be \
             11893041607572765697, but 1 were found."
        );
    }

    #[test]
    fn a_ragged_ndarray_is_refused() {
        let km = tree("a: !s!asdf/core/ndarray-1.0.0 {data: [[1, 2], [3]]}");
        let err = read_ndarray(sub(&km, "a"), 2).unwrap_err();
        assert_eq!(
            err.message(),
            "astRead(YamlChan): Key 'data_1' has wrong length: expected 2 but found 1."
        );
    }

    #[test]
    fn an_ndarray_must_be_inline() {
        let km = tree(
            "a: !s!asdf/core/ndarray-1.0.0 {source: 0}\nb: !s!asdf/core/ndarray-1.0.0 {shape: [2]}",
        );
        let err = read_ndarray(sub(&km, "a"), 2).unwrap_err();
        assert_eq!(
            err.message(),
            "astRead(YamlChan): ndarray is not defined inline - AST can only handle ndarrays \
             that are defined inline."
        );
        let err = read_ndarray(sub(&km, "b"), 2).unwrap_err();
        assert_eq!(
            err.message(),
            "astRead(YamlChan): ndarray has no 'data' entry - AST can only handle ndarrays \
             that are defined inline."
        );
    }

    #[test]
    fn a_quantity_is_converted_to_the_unit_asked_for() {
        let km = tree(
            "x: !s!asdf/unit/quantity-1.1.0 {value: 2.0, unit: km}\n\
             v: !s!asdf/unit/quantity-1.1.0 {value: !s!asdf/core/ndarray-1.0.0 {data: [1, 2]}, \
             unit: km}",
        );
        assert_eq!(
            get_quantity(&km, "x", Some("m"), false, 0.0).unwrap(),
            2000.0
        );
        assert_eq!(get_quantity(&km, "x", None, false, 0.0).unwrap(), 2.0);
        assert_eq!(get_quantity(&km, "z", Some("m"), true, 5.0).unwrap(), 5.0);
        let err = get_quantity(&km, "x", Some("s"), false, 0.0).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Byaml);
        assert_eq!(
            err.message(),
            "astRead(YamlChan): Failed to convert Quantity 'x' from 'km' to 's'."
        );

        let v = get_quantity_v(&km, "v", Some("m"), false, 1)
            .unwrap()
            .unwrap();
        assert_eq!(v.values, [1000.0, 2000.0]);
        let x = get_quantity_v(&km, "x", None, false, 1).unwrap().unwrap();
        assert_eq!(x.values, [2.0]);
        assert!(x.dims.is_empty());
        assert!(get_quantity_v(&km, "z", None, true, 1).unwrap().is_none());
    }

    /// The TDB MJD of the time `text` of the YAML.
    fn time(text: &str) -> AstResult<f64> {
        let km = tree(&format!("t: {text}"));
        get_time(&km, "t", &SkyFrame::new(SkySystem::Icrs))
    }

    #[test]
    fn times_are_read_as_a_time_frame_reads_them() {
        let iso =
            time("!s!asdf/time/time-1.1.0 {value: '2000-01-01T12:00:00', scale: tdb}").unwrap();
        assert!((iso - 51544.5).abs() < 1e-9, "{iso}");
        let plain = time("'2000-01-01T12:00:00'").unwrap();
        assert!((plain - 51544.5).abs() < 0.001, "{plain}");
        let byear = time("!s!asdf/time/time-1.1.0 {value: B1950.0, scale: tdb}").unwrap();
        assert!((byear - 33281.923).abs() < 0.001, "{byear}");
    }

    #[test]
    fn a_format_gives_the_value_the_prefix_it_lacks() {
        for (format, value, mjd) in [
            ("jyear", "2000.0", 51544.5),
            ("jyear", "J2000.0", 51544.5),
            ("jyear_str", "j2000.0", 51544.5),
            ("jyear_str", "2000.0", 51544.5),
            ("byear", "1950.0", 33281.923),
            ("byear", "B1950.0", 33281.923),
            ("byear_str", "B1950.0", 33281.923),
            ("byear_str", "1950.0", 33281.923),
            ("jd", "2451545.0", 51544.5),
            ("jd", "JD 2451545.0", 51544.5),
            ("mjd", "51544.5", 51544.5),
            ("mjd", "MJD 51544.5", 51544.5),
        ] {
            let text = format!(
                "!s!asdf/time/time-1.1.0 {{value: '{value}', format: {format}, scale: tdb}}"
            );
            let got = time(&text).unwrap();
            assert!((got - mjd).abs() < 0.001, "{format} {value}: {got}");
        }
    }

    #[test]
    fn time_errors_have_c_messages() {
        let err =
            time("!s!asdf/time/time-1.1.0 {value: '1.0', format: unix, scale: tdb}").unwrap_err();
        assert_eq!(
            err.message(),
            "astRead(YamlChan): Supplied ASDF Time uses unsupported format 'unix'."
        );
        let err = time("!s!asdf/time/time-1.1.0 {value: B1950.0, scale: bogus}").unwrap_err();
        assert_eq!(err.code(), ErrorCode::Attin);
        assert_eq!(
            err.message(),
            "astSetAttrib(TimeFrame): Invalid time scale description \"bogus\"."
        );
        let err = time("!s!asdf/time/time-1.1.0 {value: 'B1950.0 x', scale: tdb}").unwrap_err();
        assert_eq!(
            err.message(),
            "astRead(YamlChan): The format of the Time object 't' ('B1950.0 x') is not \
             supported by AST."
        );
        let err = time("[1, 2]").unwrap_err();
        assert_eq!(err.code(), ErrorCode::Byaml);
    }

    #[test]
    fn an_earth_location_sets_the_observer() {
        let km = tree(
            "l: !a!astropy/coordinates/earthlocation-1.0.0 {\
             x: !s!asdf/unit/quantity-1.1.0 {value: 6378137.0, unit: m}, \
             y: !s!asdf/unit/quantity-1.1.0 {value: 0.0, unit: m}, \
             z: !s!asdf/unit/quantity-1.1.0 {value: 0.0, unit: km}}",
        );
        let mut frm = SkyFrame::new(SkySystem::Icrs);
        read_earth_location(sub(&km, "l"), &mut frm).unwrap();
        assert!(frm.obs_lat().abs() < 1e-12);
        assert!(frm.obs_lon().abs() < 1e-12);
        assert!(frm.obs_alt().abs() < 1e-6);
    }

    #[test]
    fn another_ellipsoid_is_refused() {
        let km = tree("l: !a!astropy/coordinates/earthlocation-1.0.0 {ellipsoid: GRS80}");
        let mut frm = SkyFrame::new(SkySystem::Icrs);
        let err = read_earth_location(sub(&km, "l"), &mut frm).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Byaml);
        assert_eq!(
            err.message(),
            "astRead(YamlChan): Earth locations with respect to the GRS80 ellipsoid are not \
             supported by AST."
        );
    }
}
