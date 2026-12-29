// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! FITS-AIPS and FITS-AIPS++ encoding reader/writer.
//!
//! AIPS-style WCS headers use CROTA (rotation angle in degrees) instead of
//! a PC/CD matrix, and EPOCH instead of EQUINOX. They also use a distinctive
//! spectral CTYPE convention: "VELO-LSR", "FREQ-HEL", "FELO-GEO", etc.
//!
//! FITS-AIPS++ is an extension that allows CDi_j matrix, PV parameters,
//! LONPOLE/LATPOLE, and uses EQUINOX instead of EPOCH.
//!
//! This module provides:
//! - [`write_to_cards`]: write a FitsStore as plain AIPS keywords into a CardList
//! - [`write_to_cards_pp`]: write a FitsStore as AIPS++ keywords into a CardList

use ndarray::Array2;

use super::card_list::CardList;
use super::celestial_units::degree_units;
use super::fits_store::FitsStore;
use crate::error::AstResult;

/// Whether `store` can be written with FITS-AIPS (`pp` false) or
/// FITS-AIPS++ (`pp` true): the checks C's `AIPSFromStore` and
/// `AIPSPPFromStore` make before writing, and the CRPIX, CRVAL and CTYPE
/// values they need while writing.
///
/// `None` if it cannot, and otherwise whether the projection is to be written
/// with the code `-GLS`, which implies the native coordinates of its fiducial
/// point (see [`FitsStore::is_gls`]).
fn aips_store_ok(store: &FitsStore, pp: bool) -> AstResult<Option<bool>> {
    use super::wcs_celestial::wcs_prj_type;
    use crate::wcslib::WcsProjection as P;

    let mut ok = true;
    let mut gls = false;
    let naxis = store.max_crpix_axis().map_or(0, |m| m + 1);
    let (axlon, axlat, axspec) = store.lon_lat_spec_axes();
    if let (Some(axlon), Some(axlat)) = (axlon, axlat) {
        let latval = store.crval.get(axlat).copied().flatten();
        let lonval = store.crval.get(axlon).copied().flatten();
        if !pp && (latval.is_none() || lonval.is_none()) {
            ok = false;
        }
        let lontype = store.ctype[axlon].as_deref();
        let lattype = store.ctype[axlat].as_deref();
        if lontype.is_none() {
            ok = false;
        }
        let prj = match lattype {
            None => {
                ok = false;
                None
            }
            Some(c) => c.get(4..).and_then(wcs_prj_type),
        };
        if pp {
            if matches!(prj, None | Some(P::Tpn)) {
                ok = false;
            }
            // Parameters of the longitude axis are ignored, so a projection
            // in which they shift the fiducial point cannot be described. The
            // exception is an SFL projection that is the same as the AIPS GLS
            // projection, since the GLS code implies the shift.
            if ok && store.is_shifted(axlon, axlat)? {
                gls = prj == Some(P::Sfl) && store.is_gls(axlon, axlat);
                ok = gls;
            }
            // Only the latitude axis may have projection parameters, and
            // only the first 10.
            if let Some(maxm) = store.max_pv_m() {
                'axes: for i in 0..naxis {
                    if !ok {
                        break;
                    }
                    if i == axlon {
                        continue;
                    }
                    for m in 0..=maxm {
                        let set = store.pv.get(i).and_then(|a| a.get(m)).copied().flatten();
                        if set.is_some() && (i != axlat || m >= 10) {
                            ok = false;
                            break 'axes;
                        }
                    }
                }
            }
        } else {
            match prj {
                None => ok = false,
                // AIPS uses the older code GLS for the SFL projection, but the
                // graticule is never rotated.
                Some(P::Sfl) => {
                    gls = store.is_gls(axlon, axlat);
                    if !gls {
                        ok = false;
                    }
                }
                Some(P::Sin) => {
                    // SIN, with parameters both zero or making it NCP, and a
                    // fiducial point that is not shifted.
                    let pv = |m: usize| {
                        store
                            .pv
                            .get(axlat)
                            .and_then(|a| a.get(m))
                            .copied()
                            .flatten()
                            .unwrap_or(0.0)
                    };
                    let (p1, p2) = (pv(1), pv(2));
                    let latval = latval.unwrap_or(crate::constants::BAD_VALUE);
                    ok = p1 == 0.0
                        && !store.is_shifted(axlon, axlat)?
                        && (p2 == 0.0
                            || (p2.abs() >= 1.0e14 && latval == 0.0)
                            || (p2 * crate::math::tan(latval.to_radians()) - 1.0).abs() < 0.01);
                }
                Some(p) => {
                    if store.max_pv_m().is_some()
                        || p == P::Tpn
                        || (matches!(p, P::Mer | P::Ait)
                            && (latval != Some(0.0) || lonval != Some(0.0)))
                    {
                        ok = false;
                    }
                }
            }
        }
        // Only RA, galactic and ecliptic longitude.
        if ok
            && !lontype.is_some_and(|t| {
                t.starts_with("RA--") || t.starts_with("GLON") || t.starts_with("ELON")
            })
        {
            ok = false;
        }
        // The GLS code implies the value of LONPOLE.
        if !pp && !gls && (store.latpole.is_some() || store.lonpole.is_some()) {
            ok = false;
        }
    }
    if let Some(axspec) = axspec
        && (pp || ok)
    {
        if aips_spectral(store, axspec).is_none() {
            ok = false;
        }
        match store.cunit[axspec].as_deref() {
            None => ok = false,
            Some(c) if ok => {
                if !["Hz", "kHz", "MHz", "GHz", "m/s", "km/s"].contains(&c) {
                    ok = false;
                }
            }
            Some(_) => {}
        }
    }
    // These encodings have no WCSAXES, so there must be a WCS axis for each
    // pixel axis. The store has a WCSAXES value when there are more.
    if naxis != store.naxis || store.wcsaxes.is_some() {
        ok = false;
    }

    // Rotation only in the celestial plane, or that of the first two
    // non-spectral axes when there are no celestial axes.
    let (axrot1, axrot2) = if axlat.is_none() && axlon.is_none() {
        match axspec {
            Some(axspec) if naxis > 2 => {
                let axrot2 = if axspec == 0 { 1 } else { 0 };
                let mut axrot1 = axrot2 + 1;
                if axrot1 == axspec {
                    axrot1 += 1;
                }
                (Some(axrot1), Some(axrot2))
            }
            _ if naxis > 1 => (Some(1), Some(0)),
            _ => (None, None),
        }
    } else {
        (axlon, axlat)
    };
    let mut cdelt = vec![0.0; naxis];
    let (mut cdlat_lon, mut cdlon_lat) = (0.0, 0.0);
    'rows: for (i, cdelt_i) in cdelt.iter_mut().enumerate() {
        if !ok {
            break;
        }
        for j in 0..naxis {
            let val = store.cd_element(i, j);
            if i == j {
                *cdelt_i = val;
            } else if Some(i) == axrot2 && Some(j) == axrot1 {
                cdlat_lon = val;
            } else if Some(i) == axrot1 && Some(j) == axrot2 {
                cdlon_lat = val;
            } else if val != 0.0 {
                ok = false;
                break 'rows;
            }
        }
    }
    // FITS-AIPS can only describe a rotation both estimates of CROTA
    // agree on; FITS-AIPS++ writes a CD matrix instead.
    if !pp
        && ok
        && let (Some(axrot1), Some(axrot2)) = (axrot1, axrot2)
    {
        let rho_a = if cdlat_lon > 0.0 {
            crate::math::atan2(cdlat_lon, cdelt[axrot1])
        } else if cdlat_lon == 0.0 {
            0.0
        } else {
            crate::math::atan2(-cdlat_lon, -cdelt[axrot1])
        };
        let rho_b = if cdlon_lat > 0.0 {
            crate::math::atan2(cdlon_lat, -cdelt[axrot2])
        } else if cdlon_lat == 0.0 {
            0.0
        } else {
            crate::math::atan2(-cdlon_lat, cdelt[axrot2])
        };
        if crate::pal::drange(rho_a - rho_b).abs() >= 1.0e-2 {
            ok = false;
        }
    }

    // RADESYS other than ICRS, with an equinox the IAU 1984 rule allows.
    if let Some(sys) = store.radesys.as_deref() {
        match (sys, store.equinox) {
            ("FK4", Some(e)) if e >= 1984.0 => ok = false,
            ("FK5", Some(e)) if e < 1984.0 => ok = false,
            ("FK4" | "FK5", _) => {}
            _ => ok = false,
        }
    }

    // The values written for every axis.
    let ok = ok
        && (0..naxis).all(|j| store.crpix[j].is_some())
        && (0..naxis).all(|i| store.crval[i].is_some())
        && (0..naxis)
            .filter(|&i| Some(i) != axlat && Some(i) != axlon && Some(i) != axspec)
            .all(|i| {
                store.ctype[i]
                    .as_deref()
                    .is_some_and(|c| c.len() < 5 || c.get(4..) != Some("-TAB"))
            });
    Ok(ok.then_some(gls))
}

/// Write a [`FitsStore`] as plain AIPS-style WCS keywords into a [`CardList`].
///
/// The plain AIPS encoding writes:
/// - CRPIX, CRVAL, CDELT per axis
/// - CTYPE with AIPS spectral convention (e.g. "VELO-LSR")
/// - CROTA2 derived from the PC matrix rotation angle
/// - EPOCH (not EQUINOX)
/// - RESTFREQ if a rest frequency is present
///
/// `s` is the coordinate-version letter; `is_last` gates the
/// observation-global keyword emission. See `enc_pc::write_to_cards`
/// for the contract.
pub(crate) fn write_to_cards(
    store: &FitsStore,
    cards: &mut CardList,
    s: char,
    is_last: bool,
) -> AstResult<bool> {
    let Some(gls) = aips_store_ok(store, false)? else {
        return Ok(false);
    };
    use super::wcs_keywords::key_for;
    let naxis = store.naxis;

    // CRPIXi
    #[allow(clippy::needless_range_loop)]
    for i in 0..naxis {
        if let Some(val) = store.crpix[i] {
            let key = key_for("CRPIX", Some(i + 1), s);
            cards.set_float(&key, val, &format!("Reference pixel on axis {}", i + 1));
        }
    }

    // Determine the spectral axis and its unit-canonicalization factor.
    // Mirrors fitschan.c:3423-3449 (factor & canonical unit) +
    // :3526 (CRVAL *= specfactor) + :3560 (CDELT *= specfactor) +
    // :3570 (CUNIT replaced with canonical "HZ"/"m/s").
    let axspec = store.spectral_axis();
    let spec_remap = axspec
        .and_then(|i| store.cunit[i].as_deref())
        .and_then(aips_spectral_unit);
    let spectral = axspec.and_then(|i| aips_spectral(store, i));

    // CRVALi
    #[allow(clippy::needless_range_loop)]
    for i in 0..naxis {
        if let Some(mut val) = store.crval[i] {
            if let (Some(ax), Some((_, factor))) = (axspec, spec_remap)
                && i == ax
            {
                val *= factor;
            }
            let key = key_for("CRVAL", Some(i + 1), s);
            cards.set_float(&key, val, &format!("Value at ref. pixel on axis {}", i + 1));
        }
    }

    // CTYPEi — convert standard types back to AIPS spectral format using SPECSYS.
    // Also fold SIN-with-NCP-PV back to the legacy `-NCP` projection
    // suffix (mirrors fitschan.c:3343-3366).
    let ncp_axes = super::wcs_keywords::sin_should_emit_as_ncp(store);
    for i in 0..naxis {
        if let Some(ref ctype) = store.ctype[i] {
            let mut aips_ctype = match &spectral {
                Some((name, _)) if Some(i) == axspec => name.clone(),
                _ => ctype.clone(),
            };
            if ncp_axes && aips_ctype.len() >= 8 && aips_ctype[5..8].eq_ignore_ascii_case("SIN") {
                aips_ctype.replace_range(5.., "NCP");
            }
            if gls && aips_ctype.len() >= 8 && aips_ctype[5..8].eq_ignore_ascii_case("SFL") {
                aips_ctype.replace_range(5.., "GLS");
            }
            let key = key_for("CTYPE", Some(i + 1), s);
            let comment = store.ctype_com[i]
                .clone()
                .unwrap_or_else(|| format!("Type of co-ordinate on axis {}", i + 1));
            cards.set_string(&key, &aips_ctype, &comment);
        }
    }

    // Plain AIPS does not store a matrix; it uses CDELT and a single
    // CROTAk. Build a CD matrix from the store, derive CROTA via the
    // C library's two-rho-average (fitschan.c:3488-3540), and start
    // CDELT from CD's diagonal — for a rotated celestial frame
    //   CD[i][i] = cdelt_orig · cos(CROTA),
    // so dividing by cos(CROTA) recovers the original CDELT.
    let mut cdelt_vals = build_cdelt_diag(store);
    let cd = build_cd_matrix(store);
    let crota_deg = compute_crota_and_adjust_cdelt(&mut cdelt_vals, &cd, store);

    // CDELTi — always emitted (one per axis).
    if let (Some(ax), Some((_, factor))) = (axspec, spec_remap) {
        cdelt_vals[ax] *= factor;
    }
    for (i, &cdelt_val) in cdelt_vals.iter().enumerate() {
        let key = key_for("CDELT", Some(i + 1), s);
        cards.set_float(&key, cdelt_val, "Pixel size");
    }

    // CUNITi
    #[allow(clippy::needless_range_loop)]
    for i in 0..naxis {
        if let Some(ref val) = store.cunit[i] {
            let key = key_for("CUNIT", Some(i + 1), s);
            let emitted = if let (Some(ax), Some((canon, _))) = (axspec, spec_remap)
                && i == ax
            {
                canon.to_string()
            } else {
                val.clone()
            };
            cards.set_string(&key, &emitted, &format!("Units for axis {}", i + 1));
        } else {
            degree_units(cards, store, i, &key_for("CUNIT", Some(i + 1), s));
        }
    }

    // CROTAk — paired with the latitude axis for celestial frames or with
    // axis 1 for purely linear frames (mirrors fitschan.c:3651-3657).
    if let Some(crota) = crota_deg
        && naxis >= 2
    {
        let k = crota_axis(store);
        let key = if s == ' ' {
            format!("CROTA{k}")
        } else {
            format!("CROTA{k}{s}")
        };
        cards.set_float(&key, crota, "Axis rotation");
    }

    // EPOCH (not EQUINOX for plain AIPS). Per-version-letter.
    if let Some(equinox) = store.equinox {
        let key = key_for("EPOCH", None, s);
        cards.set_float(&key, equinox, "Epoch of reference equinox");
    }

    if is_last {
        // DATE-OBS computed from MJD-OBS (mirrors AIPSFromStore at
        // fitschan.c:3663-3687). The pre-formatted string in store.dateobs
        // was derived from MJD-OBS upstream.
        if let Some(ref dateobs) = store.dateobs {
            cards.set_string("DATE-OBS", dateobs, "Date of observation");
        }
        // A read leaves any MJD-OBS card in the header, since other
        // software may use it; update it so that it agrees with DATE-OBS.
        if cards.find("MJD-OBS").is_some()
            && let Some(mjdobs) = store.mjdobs
        {
            cards.set_float("MJD-OBS", mjdobs, "Modified Julian Date of observation");
        }

        // RESTFREQ (AIPS uses RESTFREQ, not RESTFRQ). Mirrors fitschan.c:3695.
        if let Some(restfrq) = store.restfrq {
            cards.set_float("RESTFREQ", restfrq, "[Hz] Rest frequency");
        }
        // The standard of rest, and the definition of velocity.
        if let Some((_, velref)) = &spectral {
            cards.set_int(
                "VELREF",
                *velref,
                "1 LSRK, 2 HEL, 4 LSRD, 5 GEO, +256 radio",
            );
        }
    }

    Ok(true)
}

/// The CD matrix as `AIPSFromStore` (fitschan.c) forms it from CDELT and PC.
fn build_cd_matrix(store: &FitsStore) -> Array2<f64> {
    let naxis = store.naxis;
    Array2::from_shape_fn((naxis, naxis), |(i, j)| store.cd_element(i, j))
}

/// Initial CDELT for the AIPS encoder: the diagonal of the CD matrix.
/// Mirrors fitschan.c:3495 `cdelt[i] = val` (overwrites with `pc[i][i] *
/// store->cdelt[i]`, which equals CD[i][i]).
fn build_cdelt_diag(store: &FitsStore) -> Vec<f64> {
    let cd = build_cd_matrix(store);
    (0..store.naxis).map(|i| cd[[i, i]]).collect()
}

/// Choose the rotation-axis pair `(axrot1, axrot2)` for the AIPS
/// CROTA decomposition. Mirrors fitschan.c:3470-3485:
/// - Celestial pair present: axrot1=lon, axrot2=lat.
/// - No celestial pair, naxis>2 with a spectral axis: skip the spec
///   axis and pick the first two remaining axes.
/// - No celestial pair, naxis>1: axrot2=0, axrot1=1.
/// - Otherwise: no rotation possible.
fn aips_rotation_axes(store: &FitsStore) -> Option<(usize, usize)> {
    if let Some((lon, lat)) = store.celestial_axes() {
        return Some((lon, lat));
    }
    let naxis = store.naxis;
    let axspec = store.spectral_axis().map(|i| i as isize).unwrap_or(-1);
    if axspec >= 0 && naxis > 2 {
        let axspec = axspec as usize;
        let axrot2 = if axspec == 0 { 1 } else { 0 };
        let mut axrot1 = axrot2 + 1;
        if axrot1 == axspec {
            axrot1 += 1;
        }
        if axrot1 < naxis {
            return Some((axrot1, axrot2));
        }
    }
    if axspec < 0 && naxis > 1 {
        return Some((1, 0));
    }
    None
}

/// Compute CROTA in degrees from the CD matrix and adjust the CDELT
/// values so that the implicit rotation cancels out. Mirrors the C
/// library `AIPSFromStore` block at fitschan.c:3488-3540.
///
/// CROTA is the average of two estimates — rho_a from `CD[axrot2,
/// axrot1]` and rho_b from `CD[axrot1, axrot2]` — after which
/// `CDELT[axrot1]` and `CDELT[axrot2]` are divided by cos(CROTA) (or
/// recomputed from sin(CROTA) when |sin| > |cos|). For non-celestial
/// frames the rotation pair is the first two non-spectral axes
/// (fitschan.c:3470-3485), so a rotated PIXEL grid encodes as
/// CDELT + CROTA1 just like a celestial frame.
///
/// Returns `None` when:
/// - the two CROTA estimates disagree by ≥ 1e-2 rad (rotation not
///   expressible as a single CROTA), or
/// - any non-(axrot1,axrot2) off-diagonal is non-zero (rotation
///   spreads beyond the chosen plane). Both cases force the AIPS++
///   writer to fall back to a CDi_j matrix.
///
/// Returns `Some(0.0)` when no rotation pair exists (1-D or all-degenerate).
fn compute_crota_and_adjust_cdelt(
    cdelt: &mut [f64],
    cd: &Array2<f64>,
    store: &FitsStore,
) -> Option<f64> {
    let naxis = cdelt.len();
    let (axrot1, axrot2) = match aips_rotation_axes(store) {
        Some(pair) => pair,
        None => return Some(0.0),
    };

    // Validate that all off-diagonal CD entries outside the chosen
    // (axrot1, axrot2) pair are zero — anything else is not encodable
    // as a single CROTA. Mirrors fitschan.c:3497-3502.
    for i in 0..naxis {
        for j in 0..naxis {
            if i == j {
                continue;
            }
            let on_pair = (i == axrot2 && j == axrot1) || (i == axrot1 && j == axrot2);
            if !on_pair && cd[[i, j]] != 0.0 {
                return None;
            }
        }
    }

    let cdlat_lon = cd[[axrot2, axrot1]];
    let cdlon_lat = cd[[axrot1, axrot2]];

    let rho_a = if cdlat_lon > 0.0 {
        crate::math::atan2(cdlat_lon, cdelt[axrot1])
    } else if cdlat_lon == 0.0 {
        0.0
    } else {
        crate::math::atan2(-cdlat_lon, -cdelt[axrot1])
    };
    let rho_b = if cdlon_lat > 0.0 {
        crate::math::atan2(cdlon_lat, -cdelt[axrot2])
    } else if cdlon_lat == 0.0 {
        0.0
    } else {
        crate::math::atan2(-cdlon_lat, cdelt[axrot2])
    };

    if crate::pal::drange(rho_a - rho_b).abs() >= 1.0e-2 {
        return None;
    }
    let crota = 0.5 * (crate::pal::dranrm(rho_a) + crate::pal::dranrm(rho_b));
    let coscro = crate::math::cos(crota);
    let sincro = crate::math::sin(crota);
    if coscro.abs() > sincro.abs() {
        cdelt[axrot2] /= coscro;
        cdelt[axrot1] /= coscro;
    } else {
        cdelt[axrot2] = -cdlon_lat / sincro;
        cdelt[axrot1] = cdlat_lon / sincro;
    }
    Some(crota.to_degrees())
}

/// Choose the axis index `k` for CROTAk emission.
///
/// Returns the 1-based latitude axis when the store contains a celestial
/// CTYPE pair (`DEC--`, `GLAT-`, `ELAT-`, `SLAT-`, `EL---`); otherwise
/// returns 1. Matches the C library convention: CROTA is paired with the
/// Canonical AIPS spectral unit + scale factor.
///
/// Mirrors fitschan.c:3423-3449 / 3854-3880. The AIPS encoder normalizes
/// the spectral axis CUNIT to either "HZ" or "m/s", scaling CRVAL and
/// CDELT by the matching factor. Returns `None` if the unit is not one
/// of the recognized AIPS spectral units (which makes the encoding
/// invalid; the caller leaves the unit unchanged).
fn aips_spectral_unit(unit: &str) -> Option<(&'static str, f64)> {
    match unit {
        "Hz" => Some(("HZ", 1.0)),
        "kHz" => Some(("HZ", 1.0e3)),
        "MHz" => Some(("HZ", 1.0e6)),
        "GHz" => Some(("HZ", 1.0e9)),
        "m/s" => Some(("m/s", 1.0)),
        "km/s" => Some(("m/s", 1.0e3)),
        _ => None,
    }
}

/// 1-based axis index `k` for CROTAk emission.
///
/// Mirrors fitschan.c:3650-3657: when a rotation pair exists,
/// CROTA is paired with `axrot2 + 1` — the latitude axis for
/// celestial frames, axis 1 for pure-linear N-D frames (axrot2=0),
/// or the first non-spectral axis when a spectral axis is present.
/// Falls back to 1 when no rotation pair was selected.
fn crota_axis(store: &FitsStore) -> usize {
    aips_rotation_axes(store)
        .map(|(_, axrot2)| axrot2 + 1)
        .unwrap_or(1)
}

/// Write a [`FitsStore`] as AIPS++ style WCS keywords into a [`CardList`].
///
/// The AIPS++ encoding writes:
/// - CRPIX, CRVAL per axis
/// - CTYPE with AIPS spectral convention
/// - CDi_j matrix (if store has CD use it directly, else compute PC x CDELT)
/// - EQUINOX (not EPOCH)
/// - LONPOLE, LATPOLE if present
/// - PV parameters
/// - RESTFREQ, SPECSYS
pub(crate) fn write_to_cards_pp(
    store: &FitsStore,
    cards: &mut CardList,
    s: char,
    is_last: bool,
) -> AstResult<bool> {
    let Some(gls) = aips_store_ok(store, true)? else {
        return Ok(false);
    };
    use super::wcs_keywords::{key_for, key_for_2};
    let naxis = store.naxis;

    // Compute CROTA via the two-rho-average. If consistent (Some), the
    // adjusted CDELT absorbs the cosine factor and we emit CDELT + CROTA.
    // Otherwise (None: rotation isn't expressible as a single CROTA),
    // fall back to the CDi_j matrix. Mirrors fitschan.c:4030-4051,
    // 4081-4106.
    let mut cdelt_vals = build_cdelt_diag(store);
    let cd = build_cd_matrix(store);
    let crota_deg = compute_crota_and_adjust_cdelt(&mut cdelt_vals, &cd, store);
    // The AIPS convention has no CDi_j keywords, and `spec_trans` takes GLS to
    // be another name for SFL in a header that has them.
    if gls && crota_deg.is_none() {
        return Ok(false);
    }

    // CRPIXi.
    #[allow(clippy::needless_range_loop)]
    for i in 0..naxis {
        if let Some(val) = store.crpix[i] {
            let key = key_for("CRPIX", Some(i + 1), s);
            cards.set_float(&key, val, &format!("Reference pixel on axis {}", i + 1));
        }
    }

    // Spectral-axis unit canonicalization (see write_to_cards above).
    let axspec = store.spectral_axis();
    let spec_remap = axspec
        .and_then(|i| store.cunit[i].as_deref())
        .and_then(aips_spectral_unit);
    let spectral = axspec.and_then(|i| aips_spectral(store, i));

    // CRVALi.
    #[allow(clippy::needless_range_loop)]
    for i in 0..naxis {
        if let Some(mut val) = store.crval[i] {
            if let (Some(ax), Some((_, factor))) = (axspec, spec_remap)
                && i == ax
            {
                val *= factor;
            }
            let key = key_for("CRVAL", Some(i + 1), s);
            cards.set_float(&key, val, &format!("Value at ref. pixel on axis {}", i + 1));
        }
    }

    // CTYPEi — AIPS spectral convention. Use ctype_com when set.
    for i in 0..naxis {
        if let Some(ref ctype) = store.ctype[i] {
            let mut aips_ctype = match &spectral {
                Some((name, _)) if Some(i) == axspec => name.clone(),
                _ => ctype.clone(),
            };
            if gls && aips_ctype.len() >= 8 && aips_ctype[5..8].eq_ignore_ascii_case("SFL") {
                aips_ctype.replace_range(5.., "GLS");
            }
            let key = key_for("CTYPE", Some(i + 1), s);
            let comment = store.ctype_com[i]
                .clone()
                .unwrap_or_else(|| format!("Type of co-ordinate on axis {}", i + 1));
            cards.set_string(&key, &aips_ctype, &comment);
        }
    }

    // CDELTi — always emitted.
    if let (Some(ax), Some((_, factor))) = (axspec, spec_remap) {
        cdelt_vals[ax] *= factor;
    }
    for (i, &cdelt_val) in cdelt_vals.iter().enumerate() {
        let key = key_for("CDELT", Some(i + 1), s);
        cards.set_float(&key, cdelt_val, "Pixel size");
    }

    // CUNITi.
    #[allow(clippy::needless_range_loop)]
    for i in 0..naxis {
        if let Some(ref val) = store.cunit[i] {
            let key = key_for("CUNIT", Some(i + 1), s);
            let emitted = if let (Some(ax), Some((canon, _))) = (axspec, spec_remap)
                && i == ax
            {
                canon.to_string()
            } else {
                val.clone()
            };
            cards.set_string(&key, &emitted, &format!("Units for axis {}", i + 1));
        } else {
            degree_units(cards, store, i, &key_for("CUNIT", Some(i + 1), s));
        }
    }

    // CD matrix or CROTA.
    match crota_deg {
        None => {
            // Rotation inconsistent — emit CDi_j (mirrors fitschan.c:4162-4175).
            for i in 0..naxis {
                for j in 0..naxis {
                    let val = cd[[i, j]];
                    if val != 0.0 {
                        let key = key_for_2("CD", i + 1, j + 1, s);
                        cards.set_float(&key, val, "Transformation matrix element");
                    }
                }
            }
        }
        Some(crota) if crota != 0.0 && naxis >= 2 => {
            let k = crota_axis(store);
            let key = if s == ' ' {
                format!("CROTA{k}")
            } else {
                format!("CROTA{k}{s}")
            };
            cards.set_float(&key, crota, "Axis rotation");
        }
        _ => {}
    }

    // EPOCH (NOT EQUINOX — AIPS++ uses EPOCH per fitschan.c:4189).
    if let Some(equinox) = store.equinox {
        let key = key_for("EPOCH", None, s);
        cards.set_float(&key, equinox, "Epoch of reference equinox");
    }

    // LATPOLE and LONPOLE, if set.
    if let Some(latpole) = store.latpole {
        let key = key_for("LATPOLE", None, s);
        cards.set_float(&key, latpole, "Latitude of native north pole");
    }
    if let Some(lonpole) = store.lonpole {
        let key = key_for("LONPOLE", None, s);
        cards.set_float(&key, lonpole, "Longitude of native north pole");
    }

    if is_last {
        // DATE-OBS — AIPS++ emits only DATE-OBS, not MJD-OBS (fitschan.c:4202).
        if let Some(ref dateobs) = store.dateobs {
            cards.set_string("DATE-OBS", dateobs, "Date of observation");
        }
        // A read leaves any MJD-OBS card in the header, since other
        // software may use it; update it so that it agrees with DATE-OBS.
        if cards.find("MJD-OBS").is_some()
            && let Some(mjdobs) = store.mjdobs
        {
            cards.set_float("MJD-OBS", mjdobs, "Modified Julian Date of observation");
        }
    }

    // Projection parameters: PROJP{m} for celestial latitude axis only
    // (fitschan.c:4228-4235).
    if let Some((_, lat_axis)) = store.celestial_axes() {
        for (m, pv_val) in store.pv[lat_axis].iter().enumerate() {
            if let Some(val) = pv_val {
                let key = if s == ' ' {
                    format!("PROJP{m}")
                } else {
                    format!("PROJP{m}{s}")
                };
                cards.set_float(&key, *val, "Projection parameter");
            }
        }
    }

    if is_last {
        // RESTFREQ for spectral axis.
        if let Some(restfrq) = store.restfrq {
            cards.set_float("RESTFREQ", restfrq, "[Hz] Rest frequency");
        }
        // The standard of rest, and the definition of velocity.
        if let Some((_, velref)) = &spectral {
            cards.set_int(
                "VELREF",
                *velref,
                "1 LSRK, 2 HEL, 4 LSRD, 5 GEO, +256 radio",
            );
        }
    }

    Ok(true)
}

// ---------------------------------------------------------------------------
// Private helpers
// ---------------------------------------------------------------------------

/// The AIPS CTYPE of the (0-based) spectral axis `axspec`, which includes the
/// standard of rest, and the VELREF value that goes with it. `None` if the axis
/// cannot be described using the AIPS conventions.
///
/// A velocity that is linearly sampled is called `VELO`, and VELREF says which
/// definition of velocity it uses. `FELO` is an optical velocity that is
/// linearly sampled in frequency.
// C: AIPSSpectral (fitschan.c).
fn aips_spectral(store: &FitsStore, axspec: usize) -> Option<(String, i64)> {
    let trimmed = |text: &Option<String>| text.as_deref().map(|t| t.trim_end_matches(' ').len());
    let ctype = store.ctype.get(axspec)?;
    let (name, definition) = match ctype.as_deref()?.get(..trimmed(ctype)?)? {
        "FREQ" => ("FREQ", 0),
        "VRAD" => ("VELO", 256),
        "VOPT" => ("VELO", 0),
        "VOPT-F2W" => ("FELO", 0),
        _ => return None,
    };
    let (rest, frame) = match store.specsys.as_deref()?.get(..trimmed(&store.specsys)?)? {
        "LSRK" => ("LSR", 1),
        "BARYCENT" => ("HEL", 2),
        "LSRD" => ("LSD", 4),
        "GEOCENTR" => ("GEO", 5),
        _ => return None,
    };
    Some((format!("{name}-{rest}"), definition + frame))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// The store C's read makes of an AIPS header: `SpecTrans`, then
    /// `WcsToStore`.
    fn read_from_cards(cards: &CardList) -> AstResult<FitsStore> {
        let trans = crate::fitschan::spec_trans::spec_trans(
            cards,
            crate::fitschan::Encoding::FitsAips,
            crate::fitschan::spec_trans::TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
            &crate::fitschan::warning::Warnings::new(),
        )
        .unwrap();
        Ok(
            super::super::wcs_keywords::extract_wcs_keywords_with_alts(&trans)?
                .primary
                .expect("a primary axis description"),
        )
    }

    #[test]
    fn read_aips_crota() {
        let header = "\
NAXIS   =                    2 / Number of axes
CRPIX1  =              512.0   / Reference pixel
CRPIX2  =              512.0   / Reference pixel
CRVAL1  =          180.000000  / Reference value
CRVAL2  =          -45.000000  / Reference value
CDELT1  =        -0.0002778    / Pixel scale
CDELT2  =         0.0002778    / Pixel scale
CTYPE1  = 'RA---TAN'           / Axis type
CTYPE2  = 'DEC--TAN'           / Axis type
CROTA2  =               30.0   / Rotation angle
EPOCH   =             2000.0   / Epoch
END";
        // The AIPS read path runs SpecTrans first (mirroring C WcsFcRead),
        // which converts CROTA2 into PC keywords on the celestial axes and
        // deletes the CROTA cards. `read_from_cards` then consumes the PC
        // cards — it never interprets CROTA itself.
        let cards = CardList::from_header(header).unwrap();
        let store = read_from_cards(&cards).unwrap();

        assert_eq!(store.naxis, 2);

        // CROTA2=30 degrees, with CDELT1=-CDELT2 (|lambda|=1), yields a PC
        // matrix carrying cos(30)/sin(30). SpecTrans stores off-diagonals as
        // PC2_1 = sin/lambda and PC1_2 = -sin*lambda with lambda=CDELT2/CDELT1.
        let cos30 = crate::math::cos(30.0_f64.to_radians());
        let sin30 = crate::math::sin(30.0_f64.to_radians());
        let lambda = 0.0002778 / -0.0002778; // CDELT2 / CDELT1 = -1

        let pc00 = store.pc[0][0].unwrap();
        let pc01 = store.pc[0][1].unwrap();
        let pc10 = store.pc[1][0].unwrap();
        let pc11 = store.pc[1][1].unwrap();

        assert!((pc00 - cos30).abs() < 1e-10, "PC[0][0] = cos(30)");
        assert!(
            (pc01 - (-sin30 * lambda)).abs() < 1e-10,
            "PC[0][1] = -sin(30)*lambda"
        );
        assert!(
            (pc10 - sin30 / lambda).abs() < 1e-10,
            "PC[1][0] = sin(30)/lambda"
        );
        assert!((pc11 - cos30).abs() < 1e-10, "PC[1][1] = cos(30)");
    }

    /// The FrameSet a read of `header` with encoding `enc` gives.
    fn read_frameset(
        header: &str,
        enc: crate::fitschan::Encoding,
    ) -> AstResult<crate::frames::FrameSet> {
        use crate::channel::Channel;
        let mut fc = crate::fitschan::FitsChan::new()?;
        fc.set_encoding(enc);
        for line in header.lines().filter(|l| *l != "END") {
            fc.put_fits(line, false)?;
        }
        fc.clear_card()?;
        match fc.read()? {
            Some(crate::AnyObject::FrameSet(fs)) => Ok(fs),
            _ => panic!("the read gave no FrameSet"),
        }
    }

    /// The celestial system and equinox (Julian or Besselian year) of `fs`.
    fn sky_system(fs: &crate::frames::FrameSet) -> (crate::frames::SkySystem, f64) {
        let (frame, _) = fs.current().primary_frame(0);
        let sky = frame
            .as_any()
            .downcast_ref::<crate::frames::SkyFrame>()
            .expect("a SkyFrame");
        (sky.system(), sky.equinox_year())
    }

    /// Headers with an AIPS EPOCH: C's `SpecTrans` takes EPOCH as the
    /// equinox, 0 meaning 1950, and the celestial system is FK4 before 1984
    /// and FK5 after. C gives FK5 (J2000), FK4 (B1950) and FK4 (B1950).
    #[test]
    fn read_aips_epoch() {
        use crate::frames::SkySystem;
        for (epoch, system, equinox) in [
            ("2000.0", SkySystem::Fk5, 2000.0),
            ("1950.0", SkySystem::Fk4, 1950.0),
            ("0.0", SkySystem::Fk4, 1950.0),
        ] {
            let header = format!(
                "NAXIS   =                    2
CRPIX1  =              512.0
CRPIX2  =              512.0
CRVAL1  =          180.000000
CRVAL2  =          -45.000000
CDELT1  =        -0.0002778
CDELT2  =         0.0002778
CTYPE1  = 'RA---TAN'
CTYPE2  = 'DEC--TAN'
EPOCH   = {epoch:>18}"
            );
            let fs = read_frameset(&header, crate::fitschan::Encoding::FitsAips).unwrap();
            assert_eq!(sky_system(&fs), (system, equinox), "EPOCH {epoch}");
        }
    }

    /// FELO-GEO is optical velocity in the geocentric frame, as C reads it.
    #[test]
    fn read_aips_spectral_felo_geo() {
        let header = "\
NAXIS   =                    1
CRPIX1  =                1.0
CRVAL1  =            5000.0
CDELT1  =              500.0
CTYPE1  = 'FELO-GEO'";
        let fs = read_frameset(header, crate::fitschan::Encoding::FitsAips).unwrap();
        let (frame, _) = fs.current().primary_frame(0);
        let spec = frame
            .as_any()
            .downcast_ref::<crate::frames::SpecFrame>()
            .expect("a SpecFrame");
        assert_eq!(spec.system(), crate::frames::SpecSystem::Voptical);
        assert_eq!(spec.std_of_rest(), crate::frames::StdOfRest::Geocentric);
    }

    /// A latitude axis without a longitude axis cannot be read; C reports an
    /// error for this header too.
    #[test]
    fn read_aipspp_latitude_without_longitude_fails() {
        let header = "\
NAXIS   =                    2
CRPIX1  =              256.0
CRPIX2  =              256.0
CRVAL1  =          180.000000
CRVAL2  =          -30.000000
CTYPE1  = 'VELO-LSR'
CTYPE2  = 'DEC--TAN'
CD1_1   =           1000.0
CD2_2   =            0.001
EQUINOX =             2000.0
LONPOLE =              180.0";
        assert!(read_frameset(header, crate::fitschan::Encoding::FitsAipsPP).is_err());
    }

    #[test]
    fn read_aips_spectral_velo_lsr() {
        let header = "\
NAXIS   =                    1 / Number of axes
CRPIX1  =                1.0   / Reference pixel
CRVAL1  =            10000.0   / Reference value
CDELT1  =             1000.0   / Channel width
CTYPE1  = 'VELO-LSR'           / Axis type
END";
        let cards = CardList::from_header(header).unwrap();
        let store = read_from_cards(&cards).unwrap();

        // VELO-LSR -> VRAD + LSRK
        assert_eq!(store.ctype[0], Some("VRAD".to_string()));
        assert_eq!(store.specsys, Some("LSRK".to_string()));
    }

    #[test]
    fn read_aips_spectral_freq_hel() {
        let header = "\
NAXIS   =                    1 / Number of axes
CRPIX1  =                1.0   / Reference pixel
CRVAL1  =         1.4e9        / Reference value
CDELT1  =         1.0e6        / Channel width
CTYPE1  = 'FREQ-HEL'           / Axis type
END";
        let cards = CardList::from_header(header).unwrap();
        let store = read_from_cards(&cards).unwrap();

        // FREQ-HEL -> FREQ + BARYCENT
        assert_eq!(store.ctype[0], Some("FREQ".to_string()));
        assert_eq!(store.specsys, Some("BARYCENT".to_string()));
    }

    #[test]
    fn read_aips_explicit_radesys_overrides() {
        let header = "\
NAXIS   =                    2 / Number of axes
CRPIX1  =              512.0   / Reference pixel
CRPIX2  =              512.0   / Reference pixel
CRVAL1  =          180.000000  / Reference value
CRVAL2  =          -45.000000  / Reference value
CDELT1  =        -0.0002778    / Pixel scale
CDELT2  =         0.0002778    / Pixel scale
CTYPE1  = 'RA---TAN'           / Axis type
CTYPE2  = 'DEC--TAN'           / Axis type
EPOCH   =             2000.0   / Epoch
RADESYS = 'ICRS'               / Reference frame
END";
        let cards = CardList::from_header(header).unwrap();
        let store = read_from_cards(&cards).unwrap();

        // Explicit RADESYS overrides the IAU 1984 rule
        assert_eq!(store.equinox, Some(2000.0));
        assert_eq!(store.radesys, Some("ICRS".to_string()));
    }

    #[test]
    fn write_aips_crota() {
        // Both CDELTs positive so the C library's two-rho-average lands
        // on +30° rather than the equivalent (CROTA=150°, CDELT signs
        // flipped) representation.
        let mut store = FitsStore::new(2);
        store.crpix[0] = Some(512.0);
        store.crpix[1] = Some(512.0);
        store.crval[0] = Some(180.0);
        store.crval[1] = Some(-45.0);
        store.cdelt[0] = Some(0.0002778);
        store.cdelt[1] = Some(0.0002778);
        store.ctype[0] = Some("RA---TAN".to_string());
        store.ctype[1] = Some("DEC--TAN".to_string());
        let angle = 30.0_f64.to_radians();
        store.pc[0][0] = Some(crate::math::cos(angle));
        store.pc[0][1] = Some(-crate::math::sin(angle));
        store.pc[1][0] = Some(crate::math::sin(angle));
        store.pc[1][1] = Some(crate::math::cos(angle));
        store.equinox = Some(2000.0);

        let mut cards = CardList::new();
        write_to_cards(&store, &mut cards, ' ', true).unwrap();

        let crota2 = cards.get_float("CROTA2").unwrap();
        assert!(
            (crota2 - 30.0).abs() < 1e-10,
            "CROTA2 should be ~30, got {crota2}"
        );

        // Should NOT have PC or CD keywords.
        assert!(cards.get_float("PC1_1").is_none());
        assert!(cards.get_float("CD1_1").is_none());
    }

    #[test]
    fn write_aips_epoch() {
        let mut store = FitsStore::new(2);
        store.crpix[0] = Some(100.0);
        store.crpix[1] = Some(100.0);
        store.crval[0] = Some(45.0);
        store.crval[1] = Some(60.0);
        store.cdelt[0] = Some(-0.001);
        store.cdelt[1] = Some(0.001);
        store.ctype[0] = Some("RA---TAN".to_string());
        store.ctype[1] = Some("DEC--TAN".to_string());
        store.equinox = Some(2000.0);

        let mut cards = CardList::new();
        write_to_cards(&store, &mut cards, ' ', true).unwrap();

        // Should write EPOCH (not EQUINOX)
        assert_eq!(cards.get_float("EPOCH"), Some(2000.0));
        assert!(cards.get_float("EQUINOX").is_none());
    }

    #[test]
    fn write_aips_spectral() {
        let mut store = FitsStore::new(1);
        store.crpix[0] = Some(1.0);
        store.crval[0] = Some(10000.0);
        store.cdelt[0] = Some(1000.0);
        store.ctype[0] = Some("VRAD".to_string());
        store.cunit[0] = Some("m/s".to_string());
        store.specsys = Some("LSRK".to_string());

        let mut cards = CardList::new();
        assert!(write_to_cards(&store, &mut cards, ' ', true).unwrap());

        // VRAD + LSRK -> VELO-LSR
        assert_eq!(cards.get_string("CTYPE1"), Some("VELO-LSR".to_string()));
    }

    #[test]
    fn write_aips_spectral_freq_barycent() {
        let mut store = FitsStore::new(1);
        store.crpix[0] = Some(1.0);
        store.crval[0] = Some(1.4e9);
        store.cdelt[0] = Some(1.0e6);
        store.ctype[0] = Some("FREQ".to_string());
        store.cunit[0] = Some("Hz".to_string());
        store.specsys = Some("BARYCENT".to_string());

        let mut cards = CardList::new();
        assert!(write_to_cards(&store, &mut cards, ' ', true).unwrap());

        // FREQ + BARYCENT -> FREQ-HEL
        assert_eq!(cards.get_string("CTYPE1"), Some("FREQ-HEL".to_string()));
    }

    #[test]
    fn write_aipspp_cdelt_for_diagonal_cd() {
        // Pure diagonal CD with no rotation: AIPSPPFromStore (C library
        // line 3633+) emits CDELT and EPOCH (not CDi_j and EQUINOX).
        let mut store = FitsStore::new(2);
        store.crpix[0] = Some(256.0);
        store.crpix[1] = Some(256.0);
        store.crval[0] = Some(180.0);
        store.crval[1] = Some(-30.0);
        store.ctype[0] = Some("RA---TAN".to_string());
        store.ctype[1] = Some("DEC--TAN".to_string());
        store.cdelt[0] = Some(-0.0005);
        store.cdelt[1] = Some(0.0005);
        store.equinox = Some(2000.0);
        store.radesys = Some("FK5".to_string());

        let mut cards = CardList::new();
        write_to_cards_pp(&store, &mut cards, ' ', true).unwrap();

        // No rotation → CROTA suppressed (= 0). CDELT emitted from CD diagonal.
        assert_eq!(cards.get_float("CDELT1"), Some(-0.0005));
        assert_eq!(cards.get_float("CDELT2"), Some(0.0005));
        assert!(cards.get_float("CROTA2").is_none());
        assert!(cards.get_float("CD1_1").is_none());
        // EPOCH (AIPS++ uses EPOCH, not EQUINOX).
        assert_eq!(cards.get_float("EPOCH"), Some(2000.0));
        assert!(cards.get_float("EQUINOX").is_none());
        // No RADESYS field for AIPS++ (mirrors fitschan.c:3706+).
        assert!(cards.get_string("RADESYS").is_none());
    }

    #[test]
    fn write_aipspp_emits_crota_when_rotation_consistent() {
        // PC rotation that is expressible as a single CROTA — the
        // two-rho-average lands on a real angle and AIPSPPFromStore
        // emits CDELT + CROTA, no CDi_j (mirrors fitschan.c:4177-4186).
        let mut store = FitsStore::new(2);
        store.crpix[0] = Some(100.0);
        store.crpix[1] = Some(100.0);
        store.crval[0] = Some(45.0);
        store.crval[1] = Some(60.0);
        store.ctype[0] = Some("RA---TAN".to_string());
        store.ctype[1] = Some("DEC--TAN".to_string());
        let angle = 30.0_f64.to_radians();
        store.pc[0][0] = Some(crate::math::cos(angle));
        store.pc[0][1] = Some(-crate::math::sin(angle));
        store.pc[1][0] = Some(crate::math::sin(angle));
        store.pc[1][1] = Some(crate::math::cos(angle));
        // Both CDELTs positive so the two-rho average lands on +30°
        // rather than the equivalent (CROTA=150°, CDELTs flipped) form.
        store.cdelt[0] = Some(0.001);
        store.cdelt[1] = Some(0.001);
        store.equinox = Some(2000.0);

        let mut cards = CardList::new();
        write_to_cards_pp(&store, &mut cards, ' ', true).unwrap();

        let crota2 = cards.get_float("CROTA2").unwrap();
        assert!(
            (crota2 - 30.0).abs() < 1e-10,
            "CROTA2 should be ~30, got {crota2}"
        );
        // CD matrix not emitted when CROTA captures the rotation.
        assert!(cards.get_float("CD1_1").is_none());
        // EPOCH (not EQUINOX).
        assert_eq!(cards.get_float("EPOCH"), Some(2000.0));
        assert!(cards.get_float("EQUINOX").is_none());
    }

    #[test]
    fn write_aipspp_with_lonpole_latpole() {
        let mut store = FitsStore::new(2);
        store.crpix[0] = Some(256.0);
        store.crpix[1] = Some(256.0);
        store.crval[0] = Some(180.0);
        store.crval[1] = Some(-30.0);
        store.ctype[0] = Some("RA---TAN".to_string());
        store.ctype[1] = Some("DEC--TAN".to_string());
        store.cdelt[0] = Some(-0.001);
        store.cdelt[1] = Some(0.001);
        store.lonpole = Some(180.0);
        store.latpole = Some(-30.0);

        let mut cards = CardList::new();
        write_to_cards_pp(&store, &mut cards, ' ', true).unwrap();

        // Both are written, whether or not they have their default values.
        assert_eq!(cards.get_float("LONPOLE"), Some(180.0));
        assert_eq!(cards.get_float("LATPOLE"), Some(-30.0));
    }

    #[test]
    fn write_aipspp_non_default_lonpole_emitted() {
        // A non-180 LONPOLE is genuinely non-default and must be emitted.
        let mut store = FitsStore::new(2);
        store.crpix[0] = Some(256.0);
        store.crpix[1] = Some(256.0);
        store.crval[0] = Some(180.0);
        store.crval[1] = Some(-30.0);
        store.ctype[0] = Some("RA---TAN".to_string());
        store.ctype[1] = Some("DEC--TAN".to_string());
        store.cdelt[0] = Some(-0.001);
        store.cdelt[1] = Some(0.001);
        store.lonpole = Some(45.0);

        let mut cards = CardList::new();
        write_to_cards_pp(&store, &mut cards, ' ', true).unwrap();

        assert_eq!(cards.get_float("LONPOLE"), Some(45.0));
    }

    #[test]
    fn write_aipspp_spectral_with_specsys() {
        let mut store = FitsStore::new(3);
        store.crpix[0] = Some(512.0);
        store.crpix[1] = Some(512.0);
        store.crpix[2] = Some(1.0);
        store.crval[0] = Some(180.0);
        store.crval[1] = Some(-30.0);
        store.crval[2] = Some(10000.0);
        store.ctype[0] = Some("RA---TAN".to_string());
        store.ctype[1] = Some("DEC--TAN".to_string());
        store.ctype[2] = Some("VRAD".to_string());
        store.cunit[2] = Some("m/s".to_string());
        store.cdelt[0] = Some(-0.001);
        store.cdelt[1] = Some(0.001);
        store.cdelt[2] = Some(1000.0);
        store.specsys = Some("LSRK".to_string());

        let mut cards = CardList::new();
        assert!(write_to_cards_pp(&store, &mut cards, ' ', true).unwrap());

        // Spectral axis should be written in AIPS format. AIPSPPFromStore
        // bakes the SPECSYS into the CTYPE (e.g. "VELO-LSR") and doesn't
        // emit a separate SPECSYS card (mirrors fitschan.c:4228-4244).
        assert_eq!(cards.get_string("CTYPE3"), Some("VELO-LSR".to_string()));
        assert!(cards.get_string("SPECSYS").is_none());
    }

    #[test]
    fn read_aips_crota1_fallback() {
        let header = "\
NAXIS   =                    2 / Number of axes
CRPIX1  =              512.0   / Reference pixel
CRPIX2  =              512.0   / Reference pixel
CRVAL1  =          180.000000  / Reference value
CRVAL2  =          -45.000000  / Reference value
CDELT1  =        -0.0002778    / Pixel scale
CDELT2  =         0.0002778    / Pixel scale
CTYPE1  = 'RA---TAN'           / Axis type
CTYPE2  = 'DEC--TAN'           / Axis type
CROTA1  =               45.0   / Rotation angle
EPOCH   =             2000.0   / Epoch
END";
        // As with CROTA2, SpecTrans normalizes CROTA1 into PC keywords before
        // the AIPS reader runs. C reads CROTA on the latitude axis first, then
        // the longitude axis, so CROTA1 (on the longitude axis) is used when
        // CROTA2 is absent.
        let cards = CardList::from_header(header).unwrap();
        let store = read_from_cards(&cards).unwrap();

        // CROTA1=45 fallback when CROTA2 is absent
        let cos45 = crate::math::cos(45.0_f64.to_radians());
        let sin45 = crate::math::sin(45.0_f64.to_radians());
        let lambda = 0.0002778 / -0.0002778; // CDELT2 / CDELT1 = -1

        let pc00 = store.pc[0][0].unwrap();
        let pc01 = store.pc[0][1].unwrap();
        let pc10 = store.pc[1][0].unwrap();
        let pc11 = store.pc[1][1].unwrap();

        assert!((pc00 - cos45).abs() < 1e-10);
        assert!((pc01 - (-sin45 * lambda)).abs() < 1e-10);
        assert!((pc10 - sin45 / lambda).abs() < 1e-10);
        assert!((pc11 - cos45).abs() < 1e-10);
    }
}
