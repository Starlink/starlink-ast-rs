// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The attributes of a Plot3D.
//!
//! A Plot3D handles its own names, `Norm(axis)` and `RootCorner`, and the
//! names with a plane suffix: a name such as `Grid_XY` or `Colour_YZ(Axes)`
//! is the name before the suffix, given to the inner Plot of that plane
//! alone. The suffix names its two axes in either order (`_XY` or `_YX`) and
//! any case. Any other name goes to the Plot3D as a Plot, whose attributes
//! the Plot3D passes on to its inner Plots as its typed setters do.
//!
//! A string of settings, or a list of names to clear, brings the inner
//! Plots up to date once, after the last of them, rather than after each.
//!
//! The attributes whose defaults a Plot works out by drawing a grid (Gap,
//! Grid, Labelling, Edge and the rest) cannot be got from a Plot3D, or from
//! one of its planes, while they are not set: drawing a Plot3D is not yet
//! ported, and a 2-D grid's value would be wrong.
// C: plot3d.c SetAttrib, GetAttrib, TestAttrib, ClearAttrib, VSet and Clear,
// whose parent is Plot.

use super::frameset::{frameset_clear_list, frameset_vset};
use super::plot::{plot_clear, plot_get_using, plot_set, plot_test};
use super::{fmt_double, scan_whole, string_value};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::fitschan::chr_match;
use crate::frames::Frame;
use crate::plot::UsedValues;
use crate::plot3d::{Plane, Plot3D, RootCorner};

/// The longest name before a plane suffix, and the longest name passed on,
/// that a get, test or clear reads: the buffers C reads them into hold 49
/// characters.
const NAME_MAX: usize = 49;

/// The plane a suffix names, by its two axes in either order.
fn plane_of(spec: &str) -> Option<Plane> {
    match spec {
        "xy" | "yx" => Some(Plane::Xy),
        "xz" | "zx" => Some(Plane::Xz),
        "yz" | "zy" => Some(Plane::Yz),
        _ => None,
    }
}

/// The number of bytes at the start of `text`, at most `max`, that `keep`
/// accepts.
fn run(text: &[u8], max: usize, keep: impl Fn(u8) -> bool) -> usize {
    text.iter().take(max).take_while(|&&b| keep(b)).count()
}

/// The suffix of a setting: a name of lower-case letters, `_`, and up to
/// nine of `x`, `y` and `z`, which is all a setting is scanned for.
// C: astSscanf( setting, "%*[a-z]_%9[xyz]%n", spec, &nc ) == 1.
fn setting_suffix(setting: &str) -> Option<&str> {
    let b = setting.as_bytes();
    let n = run(b, usize::MAX, |c| c.is_ascii_lowercase());
    if n == 0 || b.get(n) != Some(&b'_') {
        return None;
    }
    let m = run(&b[n + 1..], 9, |c| matches!(c, b'x' | b'y' | b'z'));
    (m > 0).then(|| &setting[n + 1..n + 1 + m])
}

/// The name before the suffix, the suffix, and the rest of an attribute
/// name, as a get, test or clear scans it: the name is at most 49
/// lower-case letters.
// C: astSscanf( attrib, "%49[a-z]_%9[xyz]%n", attname, spec, &nc ) == 2.
fn name_suffix(name: &str) -> Option<(&str, &str, &str)> {
    let b = name.as_bytes();
    let n = run(b, NAME_MAX, |c| c.is_ascii_lowercase());
    if n == 0 || b.get(n) != Some(&b'_') {
        return None;
    }
    let m = run(&b[n + 1..], 9, |c| matches!(c, b'x' | b'y' | b'z'));
    if m == 0 {
        return None;
    }
    Some((&name[..n], &name[n + 1..n + 1 + m], &name[n + 1 + m..]))
}

/// The name a get, test or clear passes to the inner Plot: the name before
/// the suffix and the rest, cut to 49 bytes as C's buffer cuts it, or before
/// the character the 49th byte is part of.
// C: snprintf( patt, sizeof( patt ), "%s%s", attname, attrib + nc ).
fn plane_name(attname: &str, rest: &str) -> String {
    let mut out = format!("{attname}{rest}");
    let mut end = out.len().min(NAME_MAX);
    while !out.is_char_boundary(end) {
        end -= 1;
    }
    out.truncate(end);
    out
}

/// A setting without its plane suffix: the last occurrence of `_` and the
/// suffix in the whole setting is removed, which is the suffix unless the
/// value holds the same text (`c-library-quirks.md`).
// C: astChrSub( setting, ".*(_<spec>).*", &null, 1 ), whose leading ".*" is
// greedy.
fn without_suffix(setting: &str, spec: &str) -> String {
    let pattern = format!("_{spec}");
    let at = setting.rfind(&pattern).expect("the suffix the scan found");
    format!("{}{}", &setting[..at], &setting[at + pattern.len()..])
}

/// The error for a get whose value, when not set, is the one a grid would
/// use, which needs a Plot3D to draw.
fn drawn_default_refused(attr: &str) -> AstError {
    AstError::new(
        ErrorCode::Badat,
        format!(
            "astGet(Plot3D): The {attr} attribute is not set, and its default is the value a \
             grid would use: Plot3D drawing is not yet ported."
        ),
    )
}

/// The refusal as the source of a grid's values.
fn refuse_used(attr: &str) -> AstResult<UsedValues> {
    Err(drawn_default_refused(attr))
}

/// Plot3D's `VSet`: the settings of one string, then the inner Plots
/// brought up to date once.
pub(crate) fn plot3d_vset(p3d: &mut Plot3D, assignments: &[String], text: &str) -> AstResult<()> {
    p3d.with_one_update(|p| frameset_vset(p, assignments, text))
}

/// Plot3D's `Clear`: the names of one list, then the inner Plots brought up
/// to date once.
pub(crate) fn plot3d_clear_list(p3d: &mut Plot3D, names: &str) -> AstResult<()> {
    p3d.with_one_update(|p| frameset_clear_list(p, names))
}

/// A 1-based Norm axis given in a string, checked as the Norm accessors
/// check it.
fn norm_index(op: &str, axis: i32) -> AstResult<usize> {
    Plot3D::norm_axis(op, i64::from(axis)).map(|i| i + 1)
}

/// Plot3D's `SetAttrib`.
pub(crate) fn plot3d_set(p3d: &mut Plot3D, setting: &str) -> AstResult<()> {
    if let Some(scan) = scan_whole(setting, "norm(%d)= %lg %n", 2) {
        let axis = norm_index("Set", scan.int(0))?;
        return p3d.set_norm(axis, scan.double(1));
    }
    if let Some(value) = string_value(setting, "rootcorner") {
        let corner = (0..8)
            .filter_map(RootCorner::from_bits)
            .find(|c| chr_match(value, c.letters()));
        // C prints the value from the byte before the setting, which is the
        // NUL that ended the setting before it or, for the first setting, the
        // 0 top byte of the memory header in front of the buffer, so the
        // value shows as empty in every position (c-library-quirks.md).
        return match corner {
            Some(corner) => p3d.set_root_corner(corner),
            None => Err(AstError::new(
                ErrorCode::Attin,
                "astSetAttrib(Plot3D): Unusable value \"\" given for attribute RootCorner.",
            )),
        };
    }
    if let Some(spec) = setting_suffix(setting)
        && let Some(plane) = plane_of(spec)
    {
        let psetting = without_suffix(setting, spec);
        return Frame::attr_set(p3d.plane_mut(plane), &psetting);
    }
    plot_set(p3d, setting)
}

/// Plot3D's `GetAttrib`.
pub(crate) fn plot3d_get(p3d: &Plot3D, name: &str) -> AstResult<String> {
    if let Some(scan) = scan_whole(name, "norm(%d)%n", 1) {
        let axis = norm_index("Get", scan.int(0))?;
        return Ok(fmt_double(p3d.norm(axis)?));
    }
    if name == "rootcorner" {
        return Ok(p3d.root_corner().letters().to_string());
    }
    if let Some((attname, spec, rest)) = name_suffix(name)
        && let Some(plane) = plane_of(spec)
    {
        // C's inner Plot works a default out by drawing through the
        // Plot3D's 3-D graphics, which the port cannot yet do.
        return plot_get_using(
            p3d.plane(plane),
            &plane_name(attname, rest),
            &mut refuse_used,
        );
    }
    plot_get_using(p3d, name, &mut refuse_used)
}

/// Plot3D's `TestAttrib`.
pub(crate) fn plot3d_test(p3d: &Plot3D, name: &str) -> AstResult<bool> {
    if name == "norm" {
        return Ok((1..=3).any(|axis| p3d.test_norm(axis).unwrap_or(false)));
    }
    if let Some(scan) = scan_whole(name, "norm(%d)%n", 1) {
        let axis = norm_index("Test", scan.int(0))?;
        return p3d.test_norm(axis);
    }
    if name == "rootcorner" {
        return Ok(p3d.test_root_corner());
    }
    if let Some((attname, spec, rest)) = name_suffix(name)
        && let Some(plane) = plane_of(spec)
    {
        return Frame::attr_test(p3d.plane(plane), &plane_name(attname, rest));
    }
    plot_test(p3d, name)
}

/// Plot3D's `ClearAttrib`.
pub(crate) fn plot3d_clear(p3d: &mut Plot3D, name: &str) -> AstResult<()> {
    if name == "norm" {
        for axis in 1..=3 {
            p3d.clear_norm(axis)?;
        }
        return Ok(());
    }
    if let Some(scan) = scan_whole(name, "norm(%d)%n", 1) {
        let axis = norm_index("Clear", scan.int(0))?;
        return p3d.clear_norm(axis);
    }
    if name == "rootcorner" {
        return p3d.clear_root_corner();
    }
    if let Some((attname, spec, rest)) = name_suffix(name)
        && let Some(plane) = plane_of(spec)
    {
        return Frame::attr_clear(p3d.plane_mut(plane), &plane_name(attname, rest));
    }
    plot_clear(p3d, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suffixes_are_scanned_as_c_scans_them() {
        assert_eq!(setting_suffix("grid_xy=1"), Some("xy"));
        assert_eq!(setting_suffix("colour_zy(axes)=2"), Some("zy"));
        assert_eq!(setting_suffix("grid_xyzxyzxyzx=1"), Some("xyzxyzxyz"));
        assert_eq!(setting_suffix("grid2_xy=1"), None);
        assert_eq!(setting_suffix("_xy=1"), None);
        assert_eq!(setting_suffix("grid_q=1"), None);
        assert_eq!(name_suffix("gap_xy(1)"), Some(("gap", "xy", "(1)")));
        let long = format!("{}_xy", "x".repeat(49));
        assert_eq!(name_suffix(&long), Some((&long[..49], "xy", "")));
        assert_eq!(name_suffix(&format!("{}_xy", "x".repeat(50))), None);
    }

    #[test]
    fn the_last_suffix_in_a_setting_is_removed() {
        assert_eq!(without_suffix("grid_xy=1", "xy"), "grid=1");
        assert_eq!(without_suffix("title_xy=a_xy", "xy"), "title_xy=a");
        assert_eq!(without_suffix("title_xy=a_XY", "xy"), "title=a_XY");
    }

    #[test]
    fn a_passed_name_is_cut_to_49_bytes() {
        let rest = format!("({})", "1".repeat(60));
        assert_eq!(plane_name("gap", &rest).len(), 49);
        assert_eq!(plane_name("gap", "(1)"), "gap(1)");
    }
}
