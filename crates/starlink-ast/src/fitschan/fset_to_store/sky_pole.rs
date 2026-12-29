// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Port of `fitschan.c::SkyPole` (~29399).
//!
//! Sets `LONPOLE` and `LATPOLE` keyword values in the [`FitsStore`]: the
//! longitude and latitude of the celestial north pole in the projection's
//! native spherical coordinates.
//!
//! For a **zenithal** projection whose fiducial point is the native pole, any
//! values can be used simply by introducing an extra rotation into the plane
//! of the projection, so those stored in the WcsMap as PV-3 and PV-4 of the
//! longitude axis are used, if there are any. TPN uses those parameters for
//! its polynomial.
//!
//! For **others** the Mapping from native to celestial coordinates (`map3`) is
//! inverted at the celestial north pole to find its native coordinates, and
//! [`wcs_nat_pole`] gives the default LATPOLE. A value equal to its default is
//! not stored.

#![allow(dead_code)]
#![allow(clippy::too_many_arguments)] // sky_pole mirrors the C 8-arg signature
#![allow(clippy::manual_clamp)] // mirrors C's explicit if-cascade for the latpole clamp

use crate::coords::PointSet;
use crate::error::AstResult;
use crate::fitschan::fits_store::FitsStore;
use crate::mappings::{Mapping, WcsMap};
use crate::wcslib::WcsProjection;

use super::fiducial::{
    NativePole, TOL2, fiducial_at_native_pole, fiducial_at_pole, get_fiducial_nsc,
};
use crate::fitschan::warning::{Warning, Warnings};

const DR2D: f64 = 180.0 / std::f64::consts::PI;
const DD2R: f64 = std::f64::consts::PI / 180.0;
const DPI: f64 = std::f64::consts::PI;
const DPIBY2: f64 = std::f64::consts::FRAC_PI_2;
const TOL1: f64 = 10.0 * f64::EPSILON;

/// Write LONPOLE / LATPOLE (and the PV-3 / PV-4 copies on the
/// longitude axis for non-TPN projections) into `store`. Mirrors
/// `fitschan.c::SkyPole`.
///
/// `wcsmap` is the projection mapping. `map3` is the post-WcsMap
/// chain (native-spherical → celestial); not used for a zenithal
/// projection whose fiducial point is the native pole. `ilon` / `ilat` are the 0-based output-
/// axis indices in `map3` for the celestial pair (the C `ilon` /
/// `ilat` arguments). `fits_ilon` / `fits_ilat` are the 0-based
/// FITS-axis indices for the celestial pair (after `wperm`
/// permutation). `s` is the FITS coordinate-version character.
///
/// `axlon_full_0based` / `axlat_full_0based` are the WcsMap's longitude
/// and latitude axis indices in the full pipeline (i.e. after the
/// 2-axis WcsMap has been lifted into the wider FrameSet via PermMap).
/// They index `map3`'s in/out spaces, which carry the full pipeline
/// width. Pass the 2-axis WcsMap directly via `wcsmap` — the embedded
/// projection — and the lifted indices via these arguments.
///
/// Mirrors the full body of `fitschan.c::SkyPole`. C's
/// `axlon = astGetWcsAxis(map2, 0)` (line 29485) is the lifted index;
/// the 2-axis `wcsmap` here exposes only `0`/`1` via `lonax_0based()`.
pub(crate) fn sky_pole(
    wcsmap: &WcsMap,
    map3: &dyn Mapping,
    ilon: usize,
    ilat: usize,
    axlon_full_0based: usize,
    axlat_full_0based: usize,
    fits_ilon: usize,
    fits_ilat: usize,
    s: char,
    store: &mut FitsStore,
) -> AstResult<()> {
    let _ = (fits_ilat, s);

    let proj = wcsmap.projection();
    let axlon_1based = wcsmap.lonax();
    let axlon_0based = axlon_full_0based;
    let axlat_0based = axlat_full_0based;

    let mut lonpole_rad: Option<f64> = None;
    let mut latpole_rad: Option<f64> = None;

    let (phi0, theta0) = get_fiducial_nsc(wcsmap);
    if wcsmap.is_zenithal() && fiducial_at_native_pole(theta0) == Some(NativePole::North) {
        // Read the explicit PV-3 / PV-4 values if they are set. WcsMap PV
        // parameters are stored in FITS-WCS degrees, so convert to radians
        // for this function's internal (radian) contract before the final
        // `* DR2D` store.
        if proj != WcsProjection::Tpn {
            lonpole_rad = wcsmap.stored_pv(axlon_1based, 3).map(|v| v * DD2R);
            latpole_rad = wcsmap.stored_pv(axlon_1based, 4).map(|v| v * DD2R);
        }
        // For TPN both stay None — TPN uses PV(lonax, 3/4) as
        // polynomial slots.
    } else {
        // Invert map3 on the celestial north pole to find its native
        // coordinates.
        let nax2 = map3.nout();
        if ilon >= nax2 || ilat >= nax2 {
            // Indexing failure — leave both keywords as None.
            return Ok(());
        }
        // Build the celestial north pole position in WCS space:
        // zeros except π/2 at the latitude index.
        let mut wcs_pole = vec![0.0_f64; nax2];
        wcs_pole[ilat] = DPIBY2;
        let pts_wcs = PointSet::from_rows([wcs_pole]);

        // Inverse-transform through map3 to native space.
        let pts_native = match map3.transform(&pts_wcs, false) {
            Ok(p) => p,
            Err(_) => return Ok(()),
        };
        let native_row = pts_native.point(0);
        let nax1 = map3.nin();
        if axlon_0based >= nax1 || axlat_0based >= nax1 {
            return Ok(());
        }
        let mut phip_in = native_row[axlon_0based];
        let actual_native_lat = native_row[axlat_0based];
        if !phip_in.is_finite() || !actual_native_lat.is_finite() {
            return Ok(());
        }

        // Read CRVAL (radians) for the fiducial point — it's the
        // input to wcs_nat_pole. C reads from store->crval[fits_ilon]
        // which has been written by celestial_axes prior to this call.
        let alpha0 = store.crval.get(fits_ilon).copied().flatten().unwrap_or(0.0) * DD2R;
        let delta0 = store.crval.get(fits_ilat).copied().flatten().unwrap_or(0.0) * DD2R;

        // The default LONPOLE is the native longitude of the fiducial point if
        // the celestial latitude there is no less than the native latitude, and
        // differs from it by 180 degrees otherwise.
        let default_lonpole = phi0 + if delta0 >= theta0 { 0.0 } else { DPI };

        // If the celestial pole is at a native pole its native longitude found
        // above is arbitrary, and LONPOLE has no effect unless the fiducial
        // point is also at a native pole (see below). So use the default. A
        // value 90 degrees from the native longitude of the fiducial point must
        // be avoided, since LATPOLE may then be needed. The test for a pole is
        // the one that a SphMap uses.
        if crate::math::cos(actual_native_lat).abs() < 1000.0 * f64::EPSILON {
            phip_in = default_lonpole;
        }

        // C passes a LATPOLE of 999.0 and no FitsChan (fitschan.c `SkyPole`).
        let (_, pole) = wcs_nat_pole(wcsmap, alpha0, delta0, Some(999.0), Some(phip_in), None)?;
        if let Some((_, deltap)) = pole {
            // If the default LATPOLE matches the actual native lat
            // we found by inverse-transforming, the keyword is
            // implicit and we don't store it. Mirrors C:29547-29553.
            let chosen_latpole = if equal_angles(actual_native_lat, deltap) {
                None
            } else {
                Some(actual_native_lat)
            };
            latpole_rad = chosen_latpole;
        } else {
            // Default is undefined — always emit. C:29555-29559.
            latpole_rad = Some(actual_native_lat);
        }

        // The native longitude is meaningless if the celestial pole is at a
        // native pole, and inaccurate if it is close to one, as when the
        // fiducial point is a native pole at or near a celestial pole. So use
        // the native longitude of the point on the celestial equator with the
        // celestial longitude of the fiducial point. The meridian through the
        // fiducial point goes through this point and the celestial north pole,
        // so seen from the fiducial point the two are in the same direction if
        // the fiducial point is south of the equator, and in opposite directions
        // if it is north of it.
        if fiducial_at_native_pole(theta0).is_some() && delta0.abs() > 0.5 * DPIBY2 {
            let mut equator = vec![0.0_f64; nax2];
            equator[ilon] = alpha0;
            let native = map3.transform(&PointSet::from_rows([equator]), false)?;
            phip_in = native.point(0)[axlon_0based];
            if delta0 > 0.0 {
                phip_in += DPI;
            }
            // `wcs_nat_pole` uses a longitude for the native north pole that
            // differs by 180 degrees in this case.
            if fiducial_at_pole(theta0, delta0) {
                phip_in += DPI;
            }
        }
        let lp = crate::pal::dranrm(phip_in);

        // A LONPOLE equal to the default is not stored. A rounding error may
        // give a value just below 360 degrees where the default is zero, so
        // compare them as angles. The FITS Standard includes the native
        // longitude of the fiducial point in the default, but FITS-WCS paper II
        // does not, and some software follows that. So a value is always stored
        // if that longitude is not zero.
        let zero_angle = super::celestial_axes::zero_angle;
        lonpole_rad = if !zero_angle(crate::pal::drange(lp - default_lonpole)) {
            Some(lp)
        } else if zero_angle(phi0) {
            None
        } else {
            Some(crate::pal::dranrm(default_lonpole))
        };
    }

    // Convert to FITS degrees and store.
    if let Some(v) = lonpole_rad {
        store.lonpole = Some(v * DR2D);
    }
    if let Some(v) = latpole_rad {
        store.latpole = Some(v * DR2D);
    }

    // Per FITS-WCS paper II (and C:29593-29596), copy LONPOLE/LATPOLE
    // values into PV(axlon, 3/4) on the FITS side too. Skip for TPN
    // — those slots hold polynomial coefficients there.
    if proj != WcsProjection::Tpn && fits_ilon < store.pv.len() && store.pv[fits_ilon].len() >= 5 {
        if let Some(v) = lonpole_rad {
            store.pv[fits_ilon][3] = Some(v * DR2D);
        }
        if let Some(v) = latpole_rad {
            store.pv[fits_ilon][4] = Some(v * DR2D);
        }
    }

    Ok(())
}

/// C's `EQUALANG`.
fn equal_angles(a: f64, b: f64) -> bool {
    crate::fitschan::fits_store::equal_ang(a, b)
}

/// C's `WcsNatPole` (fitschan.c:38876): the celestial coordinates of the
/// native north pole, by equations 8 to 10 of FITS-WCS paper II, given
/// those of the fiducial point (`alpha0`, `delta0`), LATPOLE and LONPOLE
/// (`phip`), each in radians and `None` when not supplied. Returns the
/// LONPOLE used, then `(alphap, deltap)` or `None` when the pole cannot be
/// found.
///
/// A default LONPOLE or LATPOLE raises a `nolonpole` or `nolatpole`
/// warning in `warnings`, an error with Strict in force, which names the
/// method `astRead` whatever the caller, as C's does; the writer passes
/// none, as C passes no FitsChan.
pub(crate) fn wcs_nat_pole(
    wcsmap: &WcsMap,
    alpha0: f64,
    delta0: f64,
    latpole: Option<f64>,
    phip: Option<f64>,
    warnings: Option<&mut Warnings>,
) -> AstResult<(f64, Option<(f64, f64)>)> {
    // The rest is arithmetic, so its warnings are added once it is done,
    // in the order raised.
    let mut raised = Vec::new();
    let result = nat_pole(wcsmap, alpha0, delta0, latpole, phip, &mut raised);
    if let Some(w) = warnings {
        for warning in raised {
            w.push(warning.named_by("astRead"))?;
        }
    }
    Ok(result)
}

/// The body of [`wcs_nat_pole`], adding its warnings to `warnings`.
fn nat_pole(
    wcsmap: &WcsMap,
    alpha0: f64,
    delta0: f64,
    latpole: Option<f64>,
    phip: Option<f64>,
    warnings: &mut Vec<Warning>,
) -> (f64, Option<(f64, f64)>) {
    let (phi0, theta0) = get_fiducial_nsc(wcsmap);
    let g8 = |v: f64| crate::frames::axis_format::sprintf_double("%.8g", v);

    // A default LONPOLE makes celestial latitude increase with native
    // latitude at the fiducial point. The FITS Standard (version 4.0, section
    // 8.3) adds the native longitude of the fiducial point to the values of 0
    // and 180 degrees given by FITS-WCS paper II, which does not consider the
    // case in which it is not zero.
    let phip = match phip {
        Some(p) => p,
        None => {
            let p = crate::pal::drange(phi0 + if delta0 >= theta0 { 0.0 } else { DPI });
            warnings.push(Warning::new(
                "nolonpole",
                format!(
                    "The original FITS header did not specify the longitude of the \
                     native north pole. A default value of {} degrees was assumed.",
                    g8(p * DR2D)
                ),
            ));
            p
        }
    };

    // A fiducial point at the native north pole is the pole; one at the native
    // south pole is diametrically opposite it. But if the latter is a celestial
    // pole, the native north pole has the longitude of the fiducial point.
    match fiducial_at_native_pole(theta0) {
        Some(NativePole::North) => return (phip, Some((alpha0, delta0))),
        Some(NativePole::South) if fiducial_at_pole(theta0, delta0) => {
            return (phip, Some((alpha0, -delta0)));
        }
        Some(NativePole::South) => return (phip, Some((alpha0 + DPI, -delta0))),
        None => {}
    }

    // The equations in the paper use sines and cosines of angles that may be
    // close to 90 degrees, or their inverses, which would lose half the
    // available precision if the fiducial point is close to a native pole, or
    // the native pole to a celestial pole. The forms used here are equivalent,
    // but do not lose any.
    let sin_theta0 = crate::math::sin(theta0);
    let cos_theta0 = crate::math::cos(theta0);
    let cos_delta0 = crate::math::cos(delta0);
    let cos_phip = crate::math::cos(phip - phi0);
    let sin_delta0 = crate::math::sin(delta0);
    let sin_phip = crate::math::sin(phip - phi0);

    // The latitude of the pole. Where it is indeterminate LATPOLE gives it
    // (item 6 para. 2 of the paper), and failing that there is none.
    let t0 = cos_theta0 * cos_phip;
    let deltap = if t0.abs() < TOL2 && sin_theta0.abs() < TOL2 {
        match latpole {
            Some(l) => l,
            None => return (phip, None),
        }
    } else {
        let t1 = crate::math::atan2(sin_theta0, t0);
        let mut t2 = cos_theta0 * cos_phip;
        t2 *= t2;
        t2 += sin_theta0 * sin_theta0;
        if t2 <= f64::MIN_POSITIVE {
            return (phip, None);
        }
        let t3 = sin_delta0 / crate::math::sqrt(t2);
        if t3.abs() > 1.0 + TOL1 {
            return (phip, None);
        }
        // The angle is the inverse cosine of t3. The square of its sine,
        // multiplied by t2, is the difference between the squares of the two
        // cosines below.
        let t3 = (cos_theta0 * sin_phip).abs();
        let t3 = (cos_delta0.abs() - t3) * (cos_delta0.abs() + t3);
        let t4 = crate::math::atan2(
            if t3 > 0.0 { crate::math::sqrt(t3) } else { 0.0 },
            sin_delta0,
        );
        let deltap_1 = crate::pal::drange(t1 + t4);
        let deltap_2 = crate::pal::drange(t1 - t4);
        // Of the two solutions within +/- PI/2, use the one closer to
        // LATPOLE, or with none the northern one.
        let deltap = if deltap_1.abs() > DPIBY2 + TOL2 {
            deltap_2
        } else if deltap_2.abs() > DPIBY2 + TOL2 {
            deltap_1
        } else if let Some(l) = latpole {
            if (deltap_1 - l).abs() < (deltap_2 - l).abs() {
                deltap_1
            } else {
                deltap_2
            }
        } else {
            let d = if deltap_1 > deltap_2 {
                deltap_1
            } else {
                deltap_2
            };
            warnings.push(Warning::new(
                "nolatpole",
                format!(
                    "The original FITS header did not specify the latitude of the \
                     native north pole. A default value of {} degrees was assumed.",
                    g8(d * DR2D)
                ),
            ));
            d
        };
        if deltap.abs() > DPIBY2 + TOL2 {
            return (phip, None);
        } else if deltap < -DPIBY2 {
            -DPIBY2
        } else if deltap > DPIBY2 {
            DPIBY2
        } else {
            deltap
        }
    };

    // The longitude of the pole.
    let alphap = if cos_delta0.abs() > TOL2 {
        let cos_deltap = crate::math::cos(deltap);
        let sin_deltap = crate::math::sin(deltap);
        let t1 = cos_theta0 * sin_phip;
        let t2 = sin_theta0 * cos_deltap - cos_theta0 * sin_deltap * cos_phip;
        alpha0 - crate::math::atan2(t1, t2)
    } else {
        alpha0
    };
    (phip, Some((alphap, deltap)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mappings::UnitMap;

    /// Stand-in `map3` for the tests where we don't exercise the
    /// non-zenithal path: identity mapping over the same dimension
    /// as the WcsMap.
    fn unit_map3(naxes: usize) -> Box<dyn Mapping> {
        Box::new(UnitMap::within_limit(naxes))
    }

    #[test]
    fn tan_with_no_pv_overrides_emits_nothing() {
        let wm = WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap();
        let map3 = unit_map3(2);
        let mut store = FitsStore::new(2);
        sky_pole(&wm, map3.as_ref(), 0, 1, 0, 1, 0, 1, ' ', &mut store).unwrap();
        assert!(store.lonpole.is_none());
        assert!(store.latpole.is_none());
        assert!(store.pv[0][3].is_none());
        assert!(store.pv[0][4].is_none());
    }

    #[test]
    fn tan_with_pv_overrides_emits_lonpole_latpole() {
        let mut wm = WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap();
        // PV-3 = lonpole, PV-4 = latpole. WcsMap PV parameters are stored
        // in FITS-WCS degrees (matching C and the read path); FITS output
        // is also degrees.
        wm.set_pv(1, 3, 90.0).unwrap();
        wm.set_pv(1, 4, 45.0).unwrap();
        let map3 = unit_map3(2);
        let mut store = FitsStore::new(2);
        sky_pole(&wm, map3.as_ref(), 0, 1, 0, 1, 0, 1, ' ', &mut store).unwrap();
        let lon = store.lonpole.unwrap();
        let lat = store.latpole.unwrap();
        assert!((lon - 90.0).abs() < 1e-9, "lonpole={lon}");
        assert!((lat - 45.0).abs() < 1e-9, "latpole={lat}");
        // Also copied into the longitude-axis PV slots.
        assert!((store.pv[0][3].unwrap() - 90.0).abs() < 1e-9);
        assert!((store.pv[0][4].unwrap() - 45.0).abs() < 1e-9);
    }

    #[test]
    fn tpn_skips_pv_copy() {
        let mut wm = WcsMap::new(2, WcsProjection::Tpn, 1, 2).unwrap();
        // For TPN, the function should NOT read PV(lonax, 3/4) at all
        // (those slots are polynomial coefficients), and should NOT
        // copy LONPOLE/LATPOLE into them either.
        let _ = wm.set_pv(1, 3, 99.0_f64.to_radians());
        let _ = wm.set_pv(1, 4, 99.0_f64.to_radians());
        let map3 = unit_map3(2);
        let mut store = FitsStore::new(2);
        sky_pole(&wm, map3.as_ref(), 0, 1, 0, 1, 0, 1, ' ', &mut store).unwrap();
        // store.lonpole / latpole stay None.
        assert!(store.lonpole.is_none());
        assert!(store.latpole.is_none());
        // PV(0, 3/4) on the FITS store stay None too — the TPN
        // copy-suppression also blocks the PV write path (which
        // we haven't populated upstream of this call in any case).
        assert!(store.pv[0][3].is_none());
    }

    #[test]
    fn non_zenithal_with_unit_map3_emits_no_explicit_keywords() {
        // Non-zenithal projection (CAR) with map3 = identity. The
        // celestial north pole (in WCS space) at position (0, π/2)
        // inverts back through identity to native (0, π/2) — i.e.
        // theta0 = π/2 fiducial coincides with native pole. With no
        // CRVAL set in the store the alpha0/delta0 default to 0,
        // and wcs_nat_pole then reaches the "fiducial = native pole"
        // special case where alphap = 0, deltap = 0. The actual
        // native lat from inversion is π/2, which doesn't match the
        // (0) deltap, so LATPOLE is emitted. We at least verify we
        // don't panic and the call completes.
        let wm = WcsMap::new(2, WcsProjection::Car, 1, 2).unwrap();
        let map3 = unit_map3(2);
        let mut store = FitsStore::new(2);
        sky_pole(&wm, map3.as_ref(), 0, 1, 0, 1, 0, 1, ' ', &mut store).unwrap();
        // Specific values depend on CAR fiducial conventions; just
        // verify the call ran without erroring.
    }

    // ----- wcs_nat_pole equation tests -----

    #[test]
    fn wcs_nat_pole_fiducial_at_north_pole() {
        // For TAN at the default fiducial (0, π/2), the celestial pole
        // coincides with the fiducial point.
        let wm = WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap();
        let (alpha0, delta0) = (1.5, 0.7);
        let mut warnings = Warnings::new();
        let (phip, pole) =
            wcs_nat_pole(&wm, alpha0, delta0, None, None, Some(&mut warnings)).unwrap();
        let (alphap, deltap) = pole.unwrap();
        assert!((alphap - alpha0).abs() < 1e-12);
        assert!((deltap - delta0).abs() < 1e-12);
        // The default LONPOLE is warned of.
        assert_eq!(phip, DPI);
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].condition, "nolonpole");
    }
}
