// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Units on celestial axes.
//!
//! The CRVAL and CDELT values of a celestial axis are in the units given by
//! its CUNIT, which are degrees by default. The rest of this library needs
//! them in degrees, so [`celestial_units`] converts the values read from a
//! header, and [`card_factor`] gives the factor to a translation that needs a
//! value before then. The values written are always in degrees, and
//! [`degree_units`] makes any units the header already gives agree with them.

use super::card::{Consumption, FitsValue};
use super::card_list::CardList;
use super::card_value::{Got, Want, cnv_type};
use super::fits_match::match_keyword;
use super::fits_store::FitsStore;
use super::warning::{Warning, Warnings};
use super::wcs_keywords::key_for;
use crate::constants::BAD_VALUE;
use crate::coords::PointSet;
use crate::error::AstResult;

/// Which celestial co-ordinate an axis holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CelestialKind {
    Longitude,
    Latitude,
}

/// The co-ordinate and celestial system that `ctype` describes, or `None` if
/// it is not a celestial axis. The system is `EQU` for equatorial
/// co-ordinates, `AZL` for azimuth and elevation, and otherwise the
/// characters before `LON`, `LAT`, `LN` or `LT`. The part of a CTYPE before
/// any algorithm code may be given alone, as in `RA` or `GLON`.
// C: CelestialAxis (fitschan.c).
pub(crate) fn celestial_axis(ctype: &str) -> Option<(CelestialKind, &str)> {
    use CelestialKind::{Latitude, Longitude};
    // Equatorial and horizontal axes have their own names.
    for (name, padded, kind, system) in [
        ("RA", "RA--", Longitude, "EQU"),
        ("DEC", "DEC-", Latitude, "EQU"),
        ("AZ", "AZ--", Longitude, "AZL"),
        ("EL", "EL--", Latitude, "AZL"),
    ] {
        if ctype == name || ctype.starts_with(padded) {
            return Some((kind, system));
        }
    }
    // Other systems are identified by one or two characters ahead of the axis
    // name.
    for (nc, name, kind) in [
        (1, "LON", Longitude),
        (1, "LAT", Latitude),
        (2, "LN", Longitude),
        (2, "LT", Latitude),
    ] {
        if let Some((system, tail)) = ctype.split_at_checked(nc)
            && let Some(code) = tail.strip_prefix(name)
            && (code.is_empty() || code.starts_with('-'))
        {
            return Some((kind, system));
        }
    }
    None
}

/// Whether the CUNIT of an axis gives the units of its CRVAL and CDELT, which
/// it does for a celestial axis unless it uses the `-TAB` algorithm. The CUNIT
/// then describes the look-up table.
// C: UnitApplies (fitschan.c).
fn unit_applies(ctype: &str) -> bool {
    celestial_axis(ctype).is_some() && ctype.get(4..) != Some("-TAB")
}

/// The number of degrees in the unit `cunit`, which is 1 if it is blank, or
/// `None` if it is not a unit of angle.
// C: CelestialFactor (fitschan.c).
fn celestial_factor(cunit: &str) -> Option<f64> {
    if cunit.trim_end_matches(' ').is_empty() {
        return Some(1.0);
    }
    // A unit of angle is a simple multiple of a degree, so that zero maps to
    // zero and the Mapping is linear. This excludes values such as "log(deg)".
    let map = crate::units::unit_mapper(cunit, "deg").ok()??;
    let out = map
        .transform(&PointSet::from_rows([[0.0], [1.0], [2.0]]), true)
        .ok()?;
    let [zero, one, two] = [0, 1, 2].map(|i| out.point(i)[0]);
    (zero == 0.0
        && one != BAD_VALUE
        && two != BAD_VALUE
        && (two - 2.0 * one).abs() <= 1.0e-10 * two.abs())
    .then_some(one)
}

/// The factor that converts the CRVAL and CDELT cards of the (1-based) axis
/// `axis` of version `s` into degrees. It is 1 if there is no CUNIT card, it
/// does not apply to the axis, or it is not a unit of angle.
// C: CardFactor (fitschan.c).
pub(crate) fn card_factor(cards: &CardList, axis: usize, s: char) -> f64 {
    let text = |prefix| cards.get_string(&key_for(prefix, Some(axis), s));
    text("CTYPE")
        .filter(|ctype| unit_applies(ctype))
        .and_then(|_| text("CUNIT"))
        .and_then(|cunit| celestial_factor(&cunit))
        .unwrap_or(1.0)
}

/// The string values of the cards called `prefix` followed by an axis number,
/// for every version of the axis descriptions, as `(version, axis, value)`
/// with trailing spaces removed. The version is 0 for the primary axis
/// description, 1 for `A` and so on. The last card gives the value.
fn axis_strings(cards: &CardList, prefix: &str) -> Vec<(u8, usize, String)> {
    let mut found: Vec<(u8, usize, String)> = Vec::new();
    for card in cards.iter().filter(|card| !card.is_consumed()) {
        let axis_of = |pattern: &str| {
            let fields = match_keyword(&card.keyword, pattern, 1)?;
            usize::try_from(*fields.first()?).ok().filter(|&i| i > 0)
        };
        let (version, axis) = if let Some(axis) = axis_of(&format!("{prefix}%d")) {
            (0, axis)
        } else if let Some(axis) = axis_of(&format!("{prefix}%d%1c")) {
            match card.keyword.bytes().last() {
                Some(c) if c.is_ascii_alphabetic() => (c.to_ascii_uppercase() - b'A' + 1, axis),
                _ => continue,
            }
        } else {
            continue;
        };
        let Ok(Some(Got::Str(value))) = cnv_type(Some(&card.value), Want::String, 0, &card.keyword)
        else {
            continue;
        };
        let value = value.trim_end_matches(' ').to_string();
        match found
            .iter_mut()
            .find(|(v, i, _)| (*v, *i) == (version, axis))
        {
            Some((.., old)) => *old = value,
            None => found.push((version, axis, value)),
        }
    }
    found.sort_by_key(|&(version, axis, _)| (version, axis));
    found
}

/// Convert the CRVAL and CDELT values of the celestial axes in the stores of a
/// header into degrees. A default CDELT is one of the CUNIT units. The CUNIT
/// values in the stores are not changed.
///
/// `cards` is the header, with any translations. An axis whose CUNIT is not a
/// unit of angle has a warning added to `warnings`, whether or not its axis
/// description is one of those in the stores.
// C: CelestialUnits (fitschan.c).
pub(crate) fn celestial_units<'a>(
    cards: &CardList,
    stores: impl Iterator<Item = (char, &'a mut FitsStore)>,
    warnings: &mut Warnings,
) -> AstResult<()> {
    let mut stores: Vec<_> = stores.collect();
    let ctypes = axis_strings(cards, "CTYPE");
    for (version, axis, cunit) in axis_strings(cards, "CUNIT") {
        let applies = ctypes
            .iter()
            .any(|(v, i, ctype)| (*v, *i) == (version, axis) && unit_applies(ctype));
        if !applies {
            continue;
        }
        let s = match version {
            0 => ' ',
            v => (b'A' + v - 1) as char,
        };
        let Some(factor) = celestial_factor(&cunit) else {
            warnings.push(Warning::new(
                "badunit",
                format!(
                    "{}='{cunit}' is not an angle: degrees assumed",
                    key_for("CUNIT", Some(axis), s)
                ),
            ))?;
            continue;
        };
        if factor == 1.0 {
            continue;
        }
        if let Some((_, store)) = stores.iter_mut().find(|(v, _)| *v == s)
            && axis <= store.naxis
        {
            if let Some(crval) = &mut store.crval[axis - 1] {
                *crval *= factor;
            }
            let cdelt = store.cdelt[axis - 1].unwrap_or(1.0);
            store.cdelt[axis - 1] = Some(cdelt * factor);
        }
    }
    Ok(())
}

/// Change the units card called `keyword` of the (0-based) axis `axis` of
/// `store` to `deg`, if it is a celestial axis and the header has such a card,
/// with or without a value. The values written for a celestial axis are in
/// degrees. A card that has been read is no longer part of the header, and is
/// left alone. No card is added.
// C: DegreeUnits (fitschan.c).
pub(crate) fn degree_units(cards: &mut CardList, store: &FitsStore, axis: usize, keyword: &str) {
    let celestial = store
        .ctype
        .get(axis)
        .and_then(|ctype| ctype.as_deref())
        .is_some_and(|ctype| celestial_axis(ctype).is_some());
    if celestial
        && cards
            .replaced_by(keyword)
            .is_some_and(|card| card.flags.consumption != Consumption::Used)
    {
        cards.set_string(keyword, "deg", "Units for celestial axis");
    }
}

/// The integer value of the VELREF card, if there is one, which is marked as
/// used.
pub(crate) fn velref(cards: &CardList) -> Option<i32> {
    let card = cards.find("VELREF")?;
    if matches!(card.value, FitsValue::Undef) {
        return None;
    }
    match cnv_type(Some(&card.value), Want::Int, 0, "VELREF") {
        Ok(Some(Got::Int(value))) => {
            cards.record_consumed("VELREF");
            Some(value)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn celestial_axes_are_recognized_with_or_without_a_projection() {
        use CelestialKind::{Latitude, Longitude};
        for (ctype, expected) in [
            ("RA---TAN", Some((Longitude, "EQU"))),
            ("RA", Some((Longitude, "EQU"))),
            ("DEC--TAN", Some((Latitude, "EQU"))),
            ("AZ---SIN", Some((Longitude, "AZL"))),
            ("EL", Some((Latitude, "AZL"))),
            ("GLON-CAR", Some((Longitude, "G"))),
            ("HPLT-TAN", Some((Latitude, "HP"))),
            ("HPLN", Some((Longitude, "HP"))),
            ("RAD", None),
            ("ELEV", None),
            ("GLONG", None),
            ("FREQ", None),
            ("", None),
        ] {
            assert_eq!(celestial_axis(ctype), expected, "{ctype}");
        }
    }

    #[test]
    fn units_apply_unless_the_axis_uses_a_table() {
        assert!(unit_applies("RA---TAN"));
        assert!(unit_applies("GLAT"));
        assert!(!unit_applies("RA---TAB"));
        assert!(unit_applies("RA--"));
        assert!(!unit_applies("GLON-TAB"));
        assert!(!unit_applies("WAVE"));
    }

    #[test]
    fn only_units_of_angle_have_a_factor() {
        assert_eq!(celestial_factor(""), Some(1.0));
        assert_eq!(celestial_factor("  "), Some(1.0));
        assert_eq!(celestial_factor("deg"), Some(1.0));
        let arcsec = celestial_factor("arcsec").unwrap();
        assert!((arcsec * 3600.0 - 1.0).abs() < 1.0e-15);
        for bad in ["m", "log(deg)", "nonsense(", "Hz"] {
            assert_eq!(celestial_factor(bad), None, "{bad}");
        }
    }
}
