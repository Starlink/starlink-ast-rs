// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Port of `fitschan.c::GetFiducialNSC`, `GetFiducialPPC` and
//! `GetFiducialWCS`.
//!
//! Computes the celestial coordinates of a WcsMap projection's
//! fiducial point — the structural input that lets `celestial_axes`
//! pick CRVAL = the projection's exact fiducial rather than
//! `world(g0)`. The "use the projection's own fiducial" rule is the
//! fix the spec calls out for the ~µpixel CRPIX residual.

// Wired in by celestial_axes (Task 5.3); until then nothing here is
// reachable from non-test code.
#![allow(dead_code)]

use std::f64::consts::{FRAC_PI_2, PI};

use crate::coords::PointSet;
use crate::error::AstResult;
use crate::fitschan::fits_store::equal_ang;
use crate::mappings::{Mapping, WcsMap};
use crate::wcslib::WcsProjection;

const DD2R: f64 = PI / 180.0;

/// A tolerance for equality between angular values in radians.
// C: TOL2 (fitschan.c).
pub(crate) const TOL2: f64 = 1.0e-10;

/// A pole of the native spherical coordinates of a projection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NativePole {
    North,
    South,
}

/// The native pole that a fiducial point of native latitude `theta0` (radians)
/// is at, if any.
///
/// The equations that give the position of the native pole on the sky are
/// indeterminate if the fiducial point is at a native pole, so this case needs
/// its own code, which is only correct at the pole itself. The tolerance only
/// allows for rounding errors, and corresponds to 2.0E-5 arc-seconds. The
/// cosine is tested because the sine of an angle changes too slowly near a
/// pole.
// C: FiducialAtNativePole (fitschan.c).
pub(crate) fn fiducial_at_native_pole(theta0: f64) -> Option<NativePole> {
    if crate::math::cos(theta0).abs() > TOL2 {
        None
    } else if crate::math::sin(theta0) > 0.0 {
        Some(NativePole::North)
    } else {
        Some(NativePole::South)
    }
}

/// Whether the fiducial point, of native latitude `theta0` and celestial
/// latitude `delta0` (radians), is the native south pole and is at a celestial
/// pole.
///
/// If the fiducial point is the native south pole, the native north pole is at
/// the opposite point on the sky, and so its celestial longitude differs from
/// that of the fiducial point by 180 degrees. But if both are also at celestial
/// poles their longitudes are arbitrary, and note 1 in section 2.4 of FITS-WCS
/// paper II gives the native north pole the longitude of the fiducial point.
// C: FiducialAtPole (fitschan.c).
pub(crate) fn fiducial_at_pole(theta0: f64, delta0: f64) -> bool {
    fiducial_at_native_pole(theta0) == Some(NativePole::South)
        && crate::math::cos(delta0).abs() <= TOL2
}

/// Whether projection parameters 1 and 2 of the longitude axis do not describe
/// the fiducial point.
///
/// - A TPN projection uses them to hold polynomial coefficients.
///
/// - If the reference point of the projection is the native north pole, a
///   latitude of zero is 90 degrees from it, where some projections, such as
///   TAN, are not defined. If parameter 0 is also zero, the pixel given by
///   CRPIX, and so usually the whole image, would be 90 degrees from the
///   position given by CRVAL. No useful header describes this, but headers in
///   which all projection parameters were given the value zero exist, as do
///   ones in which the parameters of a TAN projection are the coefficients of a
///   polynomial, for which 1 and 0 represent no distortion. If parameter 0 is
///   not zero the fiducial point is at the pixel given by CRPIX, and the
///   latitude is used.
// C: IgnoreFiducial (fitschan.c).
fn ignore_fiducial(wcsmap: &WcsMap) -> bool {
    if wcsmap.projection() == WcsProjection::Tpn {
        return true;
    }
    let axlon = wcsmap.lonax();
    equal_ang(wcsmap.nat_lat(), FRAC_PI_2)
        && wcsmap.stored_pv(axlon, 0).unwrap_or(0.0) == 0.0
        && wcsmap.stored_pv(axlon, 2) == Some(0.0)
}

/// Clear projection parameters 1 and 2 of the longitude axis of `wcsmap` if
/// they are to be ignored because they would put CRVAL 90 degrees from the
/// reference pixel (see [`ignore_fiducial`]). Returns whether they were
/// cleared.
// C: CheckFiducial (fitschan.c).
pub(crate) fn check_fiducial(wcsmap: &mut WcsMap) -> AstResult<bool> {
    if wcsmap.projection() == WcsProjection::Tpn || !ignore_fiducial(wcsmap) {
        return Ok(false);
    }
    let axlon = wcsmap.lonax();
    wcsmap.clear_pv(axlon, 1)?;
    wcsmap.clear_pv(axlon, 2)?;
    Ok(true)
}

/// Return the native spherical coordinates `(phi, theta)` at the
/// projection's fiducial point, in radians.
///
/// These are the values of projection parameters 1 and 2 of the longitude
/// axis, which default to the coordinates of the projection's reference point.
/// The reference point is also used if the parameters do not describe the
/// fiducial point (see [`ignore_fiducial`]).
///
/// Parameter 0 does not affect the native spherical coordinates of the
/// fiducial point. It says if the fiducial point, rather than the projection
/// reference point, is at the pixel given by CRPIX.
// C: GetFiducialNSC (fitschan.c).
pub(crate) fn get_fiducial_nsc(wcsmap: &WcsMap) -> (f64, f64) {
    let (nat_lon, nat_lat) = (wcsmap.nat_lon(), wcsmap.nat_lat());
    if ignore_fiducial(wcsmap) {
        return (nat_lon, nat_lat);
    }
    // The defaults go through degrees, as C's `astGetPV` gives them.
    let axlon = wcsmap.lonax();
    let phi = wcsmap
        .stored_pv(axlon, 1)
        .unwrap_or_else(|| nat_lon.to_degrees());
    let theta = wcsmap
        .stored_pv(axlon, 2)
        .unwrap_or_else(|| nat_lat.to_degrees());
    (DD2R * phi, DD2R * theta)
}

/// Return the projection plane coordinates `(x0, y0)` of the projection's
/// fiducial point, in radians, each `BAD_VALUE` if the projection does not
/// reach that point.
///
/// `wcsmap` is the inverted WcsMap of a pixel→WCS chain, whose inverse
/// transformation is the projection. Projection plane coordinates are the
/// intermediate world coordinates of a FITS header shifted by these values,
/// which are zero unless PV-parameter 0 of the longitude axis moves the
/// fiducial point away from the projection's reference point.
///
/// Mirrors `fitschan.c::GetFiducialPPC`.
pub(crate) fn get_fiducial_ppc(wcsmap: &WcsMap) -> AstResult<(f64, f64)> {
    let axlon = wcsmap.lonax_0based();
    let axlat = wcsmap.latax_0based();
    let (phi, theta) = get_fiducial_nsc(wcsmap);
    let mut native = vec![0.0_f64; wcsmap.nin()];
    native[axlon] = phi;
    native[axlat] = theta;
    let plane = wcsmap.transform(&PointSet::from_rows([native]), false)?;
    let plane = plane.point(0);
    Ok((plane[axlon], plane[axlat]))
}

/// Return the celestial WCS coordinates `(fidlon, fidlat)` at the
/// projection's fiducial point — i.e. transform the native spherical
/// fiducial through `map2` (native-spherical → WCS) and extract the
/// `colon` / `colat` outputs.
///
/// Returns `None` if either output is non-finite (the C `AST__BAD`
/// branch at line 12923).
///
/// Mirrors `fitschan.c::GetFiducialWCS`.
pub(crate) fn get_fiducial_wcs(
    wcsmap: &WcsMap,
    map2: &dyn Mapping,
    colon: usize,
    colat: usize,
) -> AstResult<Option<(f64, f64)>> {
    let naxin = map2.nin();
    if naxin == 0 {
        return Ok(None);
    }
    // 0-based axis indices for the native-spherical input slot.
    let axlon = wcsmap.lonax_0based();
    let axlat = wcsmap.latax_0based();
    if axlon >= naxin || axlat >= naxin {
        return Ok(None);
    }

    let (phi, theta) = get_fiducial_nsc(wcsmap);
    if !phi.is_finite() || !theta.is_finite() {
        return Ok(None);
    }

    // Native-spherical input: zeros except phi at axlon, theta at axlat.
    let mut input = vec![0.0_f64; naxin];
    input[axlon] = phi;
    input[axlat] = theta;
    let pts = PointSet::from_rows([input]);
    let out = map2.transform(&pts, true)?;
    let row = out.point(0);
    if colon >= row.len() || colat >= row.len() {
        return Ok(None);
    }
    let fidlon = row[colon];
    let fidlat = row[colat];
    if !fidlon.is_finite() || !fidlat.is_finite() {
        return Ok(None);
    }
    Ok(Some((fidlon, fidlat)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mappings::UnitMap;

    #[test]
    fn nsc_default_tan_is_zero_zero() {
        // Default TAN: native fiducial = (0, π/2) per WcsMap; but if
        // PV0 is unset, falls through to nat_lon / nat_lat. Verify
        // those defaults round-trip.
        let wm = WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap();
        let (phi, theta) = get_fiducial_nsc(&wm);
        // For TAN with no PV overrides, the projection reference point
        // is at native (0, π/2) (i.e. north pole — TAN projects from a
        // tangent at the pole).
        assert!((phi - wm.nat_lon()).abs() < 1e-12);
        assert!((theta - wm.nat_lat()).abs() < 1e-12);
    }

    #[test]
    fn nsc_pv_overrides_native_when_pv0_set() {
        // PV(lonax, 0) != 0 ⇒ use PV(lonax, 1) and PV(lonax, 2) in
        // degrees, converted to radians.
        let mut wm = WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap();
        wm.set_pv(1, 0, 1.0).unwrap(); // mark "use PV"
        wm.set_pv(1, 1, 30.0).unwrap(); // phi = 30°
        wm.set_pv(1, 2, 60.0).unwrap(); // theta = 60°
        let (phi, theta) = get_fiducial_nsc(&wm);
        assert!((phi - 30.0_f64.to_radians()).abs() < 1e-12);
        assert!((theta - 60.0_f64.to_radians()).abs() < 1e-12);
    }

    #[test]
    fn nsc_tpn_always_uses_native() {
        // TPN ignores PV(lonax, 0/1/2) — those slots hold polynomial
        // coefficients, not fiducial coords.
        let mut wm = WcsMap::new(2, WcsProjection::Tpn, 1, 2).unwrap();
        // Try to set PV that would override for non-TPN.
        let _ = wm.set_pv(1, 0, 1.0);
        let _ = wm.set_pv(1, 1, 30.0);
        let _ = wm.set_pv(1, 2, 60.0);
        let (phi, theta) = get_fiducial_nsc(&wm);
        // Should still be the native reference-point.
        assert!((phi - wm.nat_lon()).abs() < 1e-12);
        assert!((theta - wm.nat_lat()).abs() < 1e-12);
    }

    #[test]
    fn wcs_with_unit_map2_returns_native_fiducial() {
        // map2 = identity ⇒ celestial fiducial == native fiducial.
        let wm = WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap();
        let map2 = UnitMap::within_limit(2);
        let (phi, theta) = get_fiducial_nsc(&wm);
        let r = get_fiducial_wcs(&wm, &map2, 0, 1).unwrap().unwrap();
        assert!((r.0 - phi).abs() < 1e-12);
        assert!((r.1 - theta).abs() < 1e-12);
    }

    #[test]
    fn wcs_with_pv_overrides_passes_through_to_celestial() {
        let mut wm = WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap();
        wm.set_pv(1, 0, 1.0).unwrap();
        wm.set_pv(1, 1, 45.0).unwrap();
        wm.set_pv(1, 2, 30.0).unwrap();
        let map2 = UnitMap::within_limit(2);
        let r = get_fiducial_wcs(&wm, &map2, 0, 1).unwrap().unwrap();
        assert!((r.0 - 45.0_f64.to_radians()).abs() < 1e-12);
        assert!((r.1 - 30.0_f64.to_radians()).abs() < 1e-12);
    }

    #[test]
    fn invalid_axes_return_none() {
        let wm = WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap();
        let map2 = UnitMap::within_limit(2);
        assert!(get_fiducial_wcs(&wm, &map2, 5, 1).unwrap().is_none());
    }
}
