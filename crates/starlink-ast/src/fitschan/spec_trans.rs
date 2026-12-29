// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Port of fitschan.c::SpecTrans (line 30828-32545).
//!
//! Translates non-standard FITS-WCS keywords into their standard
//! equivalents. The caller is the FitsChan reader: invoke
//! [`spec_trans`] once, before any FitsStore extraction, so that
//! downstream encoders see only canonical keyword names.
//!
//! Mirrors C `SpecTrans` except that translations write into the
//! supplied `CardList` directly rather than allocating a separate
//! return FitsChan. Original non-standard cards are removed once
//! translated; this is equivalent to C's "mark as used" mechanism
//! since the read pipeline is one-shot.

// `spec_trans` is wired into each FITS reader at the end of this
// port (Tasks 26-29). Until then the function is unreachable from
// outside this module; allow dead_code module-wide.
#![allow(dead_code)]

use super::Encoding;
use super::card_list::CardList;
use super::celestial_units::card_factor;
use super::fits_match::match_keyword;
use super::fset_to_store::fiducial::{NativePole, fiducial_at_native_pole, fiducial_at_pole};
use super::warning::{Warning, Warnings};
use crate::constants::BAD_VALUE;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::mappings::mtr_solve::mtr_solve_vec;

/// Degrees to radians.
const DD2R: f64 = std::f64::consts::PI / 180.0;
/// Radians to degrees.
const DR2D: f64 = 180.0 / std::f64::consts::PI;

/// The FitsChan attributes the translations depend on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TransAttrs {
    /// CarLin: a `-CAR` projection is linear, so its CRPIX is not wrapped.
    pub car_lin: bool,
    /// PolyTan: whether a `-TAN` projection with PV distortion terms is
    /// read as `-TPN`; negative to decide from the PV cards present.
    pub poly_tan: i32,
}

impl Default for TransAttrs {
    fn default() -> Self {
        TransAttrs {
            car_lin: false,
            poly_tan: -1,
        }
    }
}

/// The warnings `SpecTrans` raises, by where C's cursor is when it raises
/// them. Those raised before the scan for `QV` cards in the primary axis
/// description (`ClassTrans` and `SAOTrans`) are written in front of the
/// card the read started at, since C's `Read` does not move the cursor
/// first; that scan leaves the cursor at end-of-file, where the rest go.
#[derive(Debug, Default)]
pub(crate) struct TransWarnings {
    /// Warnings written in front of the card the read started at.
    pub entry: Vec<Warning>,
    /// Warnings written at end-of-file.
    pub end: Vec<Warning>,
}

/// Build the temporary "translations" CardList for `cards`, mirroring
/// C `SpecTrans` (fitschan.c:30957).
///
/// C creates a separate FitsChan `ret` and writes standard equivalents
/// of any non-standard keywords found in the input `this` into `ret`.
/// `WcsToStore` then reads keyword values preferring `ret` over `this`,
/// so the original input layout is preserved untouched.
///
/// We mirror that exactly: clone `cards` into the returned CardList and
/// apply the in-place translation rewrites there. Callers then read
/// keyword values from the returned list, which contains both the
/// originals and the translated overrides. The list records the keywords
/// the translations write ([`CardList::take_written_names`]), which are
/// those C's `ret` holds.
///
/// `encoding` selects which translations apply: a few are gated to
/// specific encodings (e.g. `Cnxxx` → `*A` is FITS-PC / FITS-IRAF
/// only; AIPS spectral CTYPE rewrites are AIPS-only). Translations
/// not gated by encoding apply to all FITS encodings uniformly.
///
/// `warnings` collects the text of any `ASTWARN` block a translation raises.
/// C's `Warn` calls inside `SpecTrans` all target the *source* chan `this`
/// rather than the translation chan `ret` (e.g. `GetUsedPolyTan`,
/// fitschan.c:14128, :14073), so the caller pushes these onto the original
/// card list rather than onto the returned one.
///
/// With Strict in force (`policy`), the first warning raised whose condition
/// is reported is returned as the error C's `Warn` reports. The
/// translations change only their own copy of the cards, so checking the
/// warnings once they are done, in the order C raises them (those written
/// at the entry card first), ends the read at the same point as C.
pub(crate) fn spec_trans(
    cards: &CardList,
    encoding: Encoding,
    attrs: TransAttrs,
    warnings: &mut TransWarnings,
    policy: &Warnings,
) -> AstResult<CardList> {
    let mut trans = cards.clone();
    trans.record_writes();
    spec_trans_inplace(&mut trans, encoding, attrs, warnings)?;
    for w in warnings.entry.iter().chain(warnings.end.iter()) {
        policy.check(w)?;
    }
    Ok(trans)
}

/// In-place translation worker shared between [`spec_trans`] and the
/// module's tests. Most consumers should call [`spec_trans`] which
/// preserves the input list.
pub(crate) fn spec_trans_inplace(
    cards: &mut CardList,
    encoding: Encoding,
    attrs: TransAttrs,
    warnings: &mut TransWarnings,
) -> AstResult<()> {
    // C `SpecTrans` never writes to the source chan `this` — every `SetValue`
    // and `DeleteCard` in its body targets the return chan `ret`. Translations
    // here rewrite `cards` in place instead, so a translation that must consult
    // the *untranslated* header (C's `GetValue( this, … )` rather than
    // `GetValue2( ret, this, … )`) needs this snapshot to read.
    let src = cards.clone();

    // Translations 1 and 2 (fitschan.c:35036-35053): RADECSYS → RADESYS and
    // LONGPOLE → LONPOLE. Only FITS-PC and FITS-IRAF take the values, but the
    // cards are used up by a read with any encoding, as are those of the
    // CmVALi family below.
    let pc_names = matches!(encoding, Encoding::FitsPc | Encoding::FitsIraf);
    rename_keyword(cards, "RADECSYS", "RADESYS", true, pc_names);
    rename_keyword(cards, "LONGPOLE", "LONPOLE", false, pc_names);

    // Zero CDELT (fitschan.c:32363-32405): replace any zero CDELT with a
    // non-zero value so the pixel→IWC matrix stays invertible (a zero on the
    // diagonal makes the Mapping non-simplifiable and unusable by a Plot).
    // Zero CDELTs typically mark "redundant" degenerate axes (e.g. a single
    // wavelength plane of a 3D cube). Runs once per version character; no
    // encoding gate. C sits this inside the per-version loop at 31038.
    translate_zero_cdelt(cards);

    // Translations 3-4 (fitschan.c:31392-31574): the whole family of
    // PC-producing conversions — CDjjjiii, CDj_i, PCjjjiii and CROTAi —
    // under C's single `gotpcij` gate. Run once per coordinate version;
    // no encoding gate (the CDjjjiii branch alone is FITS-IRAF only).
    for s in std::iter::once(' ').chain('A'..='Z') {
        translate_pc_family(cards, s, encoding)?;
    }

    // Translation 5 (fitschan.c:31578-31631): PROJPi → PV<axlat>_i.
    // Primary plane only. C guards the disagreement heuristic on
    // `axlat != -1` (fitschan.c:31583) but not on encoding — the PV
    // write itself is what's gated to FITS-PC / FITS-IRAF
    // (fitschan.c:31624-31625), so run this unconditionally and let
    // the function apply that gate internally.
    translate_projp(cards, encoding);

    // Translation 6 (fitschan.c:35344-35478): C{m}{VAL/PIX/YPE/NIT/ELT}{i}
    // → CRVAL{i}{S} / CRPIX{i}{S} / CTYPE{i}{S} / CUNIT{i}{S} /
    // CDELT{i}{S}. FITS-PC / FITS-IRAF only, except for CmELTi.
    translate_cnxxx(cards, pc_names)?;

    // Translations 7, 8, 10 (fitschan.c:31709-31762): EPOCH /
    // EQUINOX normalization. Primary plane only; no encoding gate.
    translate_epoch_equinox(cards);

    // Translation 9 (fitschan.c:31763-31784): DATE-OBS → MJD-OBS
    // when MJD-OBS is absent. Primary plane only; no encoding gate.
    translate_date_obs(cards);

    // Translation 23: things specific to the CLASS encoding. Primary plane
    // only. An axis that has no projection code is given the GLS projection,
    // which translation 11 then translates if both axes now have it.
    let mut primary_prj = projection_code(cards, ' ');
    if encoding == Encoding::FitsClass {
        translate_class(cards, &mut warnings.entry)?;
        if let Some((axlon, axlat)) = celestial_axes(cards, ' ') {
            let code = |ax: usize| {
                cards
                    .get_string(&format!("CTYPE{ax}"))
                    .and_then(|c| c.get(4..8).map(str::to_string))
            };
            if code(axlon) == code(axlat) {
                primary_prj = projection_code(cards, ' ');
            }
        }
    }

    // Translation 11: AIPS NCP/GLS projections. Per-version letter; no
    // encoding gate.
    translate_ncp_gls(cards, &src, primary_prj)?;

    // Translation 12 (fitschan.c:31211-31261): early paper-III
    // spectral CTYPE algorithm codes. Per-version letter, no
    // encoding gate. CTYPE values like "WAVE-FRQ" become
    // "WAVE-F2W" (the modern -X2P form).
    translate_early_paper_iii_spectral(cards);

    // Translation 13 (fitschan.c:32180-32196): SAO COi_j → PVi_m
    // distortion + CTYPE TAN→TPN, for a primary `-TAN` projection.
    if let Some((axlon, axlat)) = celestial_axes(cards, ' ')
        && cards
            .get_string(&format!("CTYPE{axlon}"))
            .and_then(|c| c.get(4..).map(str::to_string))
            .is_some_and(|prj| prj.eq_ignore_ascii_case("-TAN"))
        && translate_sao_co(cards, &mut warnings.entry)
    {
        for ax in [axlon, axlat] {
            replace_projection_suffix(cards, &format!("CTYPE{ax}"), "TPN");
        }
    }

    // Translation 14 (fitschan.c:31845-31863): CLASS "ATF" projection
    // → AIT. Per-version letter, no encoding gate.
    translate_atf_to_ait(cards);

    // Translation 15 (fitschan.c:31903-31549): QV<i>_<m> → PV<i>_<m>.
    // If any QV is found and the projection is TAN, rename TAN to
    // TPN as well. Per-version letter, no encoding gate.
    translate_qv_to_pv(cards);

    // Translation 16 (fitschan.c:31554-31576): TPV → TPN; TAN with
    // PolyTan attribute non-zero → TPN. Per-version letter, no
    // encoding gate. (PolyTan is an AST attribute, defaulting to
    // false; we mirror by treating it as off.)
    translate_tpv_and_polytan_to_tpn(cards, &src, attrs.poly_tan, &mut warnings.end);

    // Translation 17 (fitschan.c:31573-31667): IRAF ZPX projection.
    // Replace -ZPX with -ZPN-ZPX (ZPN with ZPX distortion code) and
    // parse PROJP coefficients out of the WAT strings on the
    // celestial axes. Per-version letter, no encoding gate.
    translate_iraf_zpx(cards);

    // Translation 18 (fitschan.c:31617-31699): IRAF TNX projection.
    // Replace -TNX with -TPN and parse polynomial coefficients out
    // of the WAT strings; if not exactly representable in FITS-WCS
    // an `ASTWARN` warning is issued. Per-version letter, no
    // encoding gate.
    translate_iraf_tnx(cards, &mut warnings.end);

    // Translation 19: a CAR projection whose reference point is so far
    // outside the image that the image is outside the range of native
    // longitude for which the projection is defined. Suppressed when CarLin
    // is set, because a linear CAR reading has no such range.
    // Primary plane only, no encoding gate.
    if !attrs.car_lin {
        shift_car(cards)?;
    }

    // Translation 20 (fitschan.c:31702-31743): RESTFREQ → RESTFRQ
    // with MHz/GHz unit detection from the comment. Per-version
    // letter, no encoding gate.
    translate_restfreq(cards);

    // Translation 21 (fitschan.c:31745-31776): AIPS spectral CTYPE
    // (e.g. VELO-LSR → VRAD with SPECSYS=LSRK) and
    // LAMBDA → WAVE. Per-version letter, no encoding gate.
    translate_aips_spectral_ctype(cards);

    // Translation 22 (fitschan.c:31778-31810): CUNIT case-insensitive
    // canonicalization: "Hz", "Angstrom", "km/s", "m/s" → canonical
    // case. Per-version letter, no encoding gate.
    translate_cunit_case(cards);

    // Translation 24 (fitschan.c:31815-31839): IRAF mini-WCS
    // keyword strip (WAT*, MWCS*, WSV*, LTM*, LTV*). Outside the
    // per-version loop in C; runs once. No encoding gate.
    translate_iraf_mini_wcs_strip(cards);
    Ok(())
}

/// Zero-CDELT helper: replace any zero `CDELT{i}{S}` with a millionth of the
/// `CRVAL{i}{S}` of the same axis and version, or 1.0 if that is zero.
/// A CRVAL that is absent or not a finite number counts as zero.
/// A CDELT that is absent or not a number is left alone, since it then has
/// its default value of 1.0.
///
/// A zero on the CDELT diagonal would make the pixel→IWC matrix singular, so
/// the resulting Mapping could not be simplified or used by a Plot. Zero
/// CDELTs conventionally mark "redundant" degenerate axes (a single-pixel
/// plane), so the exact replacement value does not matter.
// C: SpecTrans, "Zero CDELT values" (fitschan.c:32363-32405), run once per
// coordinate version.
fn translate_zero_cdelt(cards: &mut CardList) {
    // Primary (' ') plus alternate versions 'A'..='Z' (C: s = 'A'-1 .. 'Z',
    // with 'A'-1 mapped to ' ').
    for s in std::iter::once(' ').chain('A'..='Z') {
        let suffix = if s == ' ' {
            String::new()
        } else {
            s.to_string()
        };
        // C uses astKeyFields to find the highest CDELT index for this
        // version; pass on if there are none.
        let mut naxis = 0;
        for j in 1..=9 {
            if cards.find(&format!("CDELT{j}{suffix}")).is_some() {
                naxis = j;
            }
        }
        if naxis == 0 {
            continue;
        }
        for j in 1..=naxis {
            let key = format!("CDELT{j}{suffix}");
            let Some(cdeltj) = cards.get_float(&key) else {
                continue;
            };
            if cdeltj == 0.0 {
                let crval = cards
                    .get_float(&format!("CRVAL{j}{suffix}"))
                    .filter(|v| v.is_finite() && *v != BAD_VALUE)
                    .unwrap_or(0.0);
                let mut cdelt = 1.0e-6 * crval;
                if cdelt == 0.0 {
                    cdelt = 1.0;
                }
                cards.set_float(&key, cdelt, "");
            }
        }
    }
}

/// Test whether a CTYPE prefix denotes a celestial axis (longitude
/// or latitude) per the FITS-WCS conventions C `SpecTrans` walks
/// (fitschan.c:31169-31189). Returns `Some((true, _))` for
/// longitude axes, `Some((false, _))` for latitude, or `None`.
fn classify_celestial(ctype: &str) -> Option<bool> {
    let nc = ctype.len();
    if nc < 4 {
        return None;
    }
    if ctype.get(..4) == Some("RA--") || ctype.get(..4) == Some("AZ--") {
        return Some(true);
    }
    if ctype.get(..4) == Some("DEC-") || ctype.get(..4) == Some("EL--") {
        return Some(false);
    }
    if nc > 1 && ctype.get(1..(1 + 3).min(nc)) == Some("LON") {
        return Some(true);
    }
    if nc > 1 && ctype.get(1..(1 + 3).min(nc)) == Some("LAT") {
        return Some(false);
    }
    if nc > 2 && ctype.get(2..(2 + 2).min(nc)) == Some("LN") {
        return Some(true);
    }
    if nc > 2 && ctype.get(2..(2 + 2).min(nc)) == Some("LT") {
        return Some(false);
    }
    None
}

/// Locate the (longitude, latitude) celestial axis pair (1-based)
/// within version letter `s`. Returns `None` when one or both are
/// absent.
fn celestial_axes(cards: &CardList, s: char) -> Option<(usize, usize)> {
    let (axlon, axlat) = lon_lat_axes(cards, s);
    axlon.zip(axlat)
}

/// The projection code of version `s`, characters 5 to 8 of the CTYPE value of
/// whichever celestial axis comes last, in upper case. `None` unless there are
/// both a longitude axis and a latitude axis.
fn projection_code(cards: &CardList, s: char) -> Option<String> {
    let (axlon, axlat) = celestial_axes(cards, s)?;
    let ctype = cards.get_string(&versioned(&format!("CTYPE{}", axlon.max(axlat)), s))?;
    ctype.get(4..8).map(str::to_ascii_uppercase)
}

/// The error for a header that has no value for a keyword it needs.
fn no_value(key: &str) -> AstError {
    AstError::new(
        ErrorCode::Bdfts,
        format!("astRead(FitsChan): Unable to find a value for FITS keyword \"{key}\"."),
    )
}

/// The longitude axis and the latitude axis (1-based) of version `s`, each of
/// which may be absent. The last axis of each kind is the one given.
// C: the celestial-axis identification at the top of `SpecTrans`'s
// per-version loop.
fn lon_lat_axes(cards: &CardList, s: char) -> (Option<usize>, Option<usize>) {
    let mut axlon = None;
    let mut axlat = None;
    for j in 1..=9 {
        let key = if s == ' ' {
            format!("CTYPE{j}")
        } else {
            format!("CTYPE{j}{s}")
        };
        let Some(ctype) = cards.get_string(&key) else {
            continue;
        };
        match classify_celestial(ctype.trim()) {
            Some(true) => axlon = Some(j),
            Some(false) => axlat = Some(j),
            None => {}
        }
    }
    (axlon, axlat)
}

// =============================================================
// Translations 12-24: stubs (each ported in its own commit
// following this one). The stubs are no-ops so the entry-point
// `spec_trans` compiles while the per-translation work proceeds.
// Each stub is replaced by the real port before this file is
// considered complete.
// =============================================================

/// Translation #12 helper: early paper-III spectral CTYPE codes.
///
/// Maps the obsolete algorithm codes `-WAV`, `-FRQ`, `-VEL` to the
/// modern `-X2P` form. The "X" character comes from the algorithm
/// code (W/F/V), and the "P" character from the system prefix:
/// FREQ/ENER/WAVN/VRAD → P=F; WAVE/VOPT/ZOPT → P=W; AWAV → P=A;
/// VELO/BETA → P=V.
///
/// When X equals P (e.g. WAVE-WAV would yield WAVE-W2W), C replaces
/// the algorithm code with blanks (or `----` for 12-char CTYPE) to
/// avoid the redundant code.
///
/// Mirrors fitschan.c:31211-31261. Per-version letter, no encoding gate.
fn translate_early_paper_iii_spectral(cards: &mut CardList) {
    for s in std::iter::once(' ').chain('A'..='Z') {
        for j in 1..=9 {
            let key = if s == ' ' {
                format!("CTYPE{j}")
            } else {
                format!("CTYPE{j}{s}")
            };
            let Some(ctype) = cards.get_string(&key) else {
                continue;
            };
            // Skip celestial axes — the per-version loop in C does
            // this implicitly because axlon/axlat consume those CTYPEs
            // earlier.
            if classify_celestial(ctype.trim()).is_some() {
                continue;
            }
            if ctype.len() < 8 {
                continue;
            }
            let x_char = match ctype.get(4..8).unwrap_or_default() {
                "-WAV" => 'W',
                "-FRQ" => 'F',
                "-VEL" => 'V',
                _ => continue,
            };
            let prefix = ctype.get(..4).unwrap_or_default();
            let p_char = match prefix {
                "FREQ" | "ENER" | "WAVN" | "VRAD" => 'F',
                "WAVE" | "VOPT" | "ZOPT" => 'W',
                "AWAV" => 'A',
                "VELO" | "BETA" => 'V',
                _ => continue,
            };
            let mut new_ctype = String::with_capacity(8);
            new_ctype.push_str(prefix);
            if x_char == p_char {
                // C blanks the algorithm code when X == P (or fills
                // with '-' for 12-char CTYPEs, which is uncommon).
                if ctype.len() > 8 {
                    new_ctype.push_str("----");
                } else {
                    new_ctype.push_str("    ");
                }
            } else {
                new_ctype.push('-');
                new_ctype.push(x_char);
                new_ctype.push('2');
                new_ctype.push(p_char);
            }
            let comment = cards
                .find(&key)
                .and_then(|c| c.comment.clone())
                .unwrap_or_default();
            cards.set_string(&key, &new_ctype, &comment);
        }
    }
}
/// C's `SAOTrans` (fitschan.c:27006): translate the 13 polynomial
/// coefficients per axis (`CO1_1`..`CO2_13`) by which SAO's platepos.c
/// describes a distorted TAN projection into `PVi_m` values, and replace the
/// CD, PC, CDELT and CROTA values, which the polynomial includes, by unit
/// values. Returns whether the header was such a one, which needs exactly
/// two CTYPE keywords and the first three coefficients on each axis; one
/// with every coefficient but the constant zero on an axis is warned of and
/// not translated. The coefficients read are consumed either way.
fn translate_sao_co(cards: &mut CardList, warnings: &mut Vec<Warning>) -> bool {
    const NC: usize = 13;
    if cards.key_fields("CTYPE%d", 0).0 != 2 {
        return false;
    }
    let mut co = [[0.0_f64; NC]; 2];
    let mut ok = true;
    let mut is_sao = true;
    for (i, row) in co.iter_mut().enumerate() {
        if !(ok && is_sao) {
            break;
        }
        ok = false;
        for (m, slot) in row.iter_mut().enumerate() {
            match cards.get_float_marked(&format!("CO{}_{}", i + 1, m + 1)) {
                Some(v) => {
                    *slot = v;
                    if v != 0.0 && m > 0 {
                        ok = true;
                    }
                }
                None => {
                    if m < 3 {
                        is_sao = false;
                    }
                    break;
                }
            }
        }
    }
    if !is_sao {
        return false;
    }
    if !ok {
        warnings.push(Warning::new(
            "badpv",
            "This FITS header describes an SAO encoded distorted TAN projection, but all \
             the distortion coefficients for at least one axis are zero.",
        ));
        return false;
    }

    // Each PV value is a sum of the coefficients listed, as (axis, index),
    // 0-based (fitschan.c:27116-27221).
    let pv_axis1: &[(&str, &[(usize, usize)])] = &[
        ("PV1_0", &[(0, 0)]),
        ("PV1_1", &[(0, 1)]),
        ("PV1_2", &[(0, 2)]),
        ("PV1_4", &[(0, 3), (0, 10)]),
        ("PV1_5", &[(0, 5)]),
        ("PV1_6", &[(0, 4), (0, 10)]),
        ("PV1_7", &[(0, 6), (0, 11)]),
        ("PV1_8", &[(0, 8), (0, 12)]),
        ("PV1_9", &[(0, 9), (0, 11)]),
        ("PV1_10", &[(0, 7), (0, 12)]),
    ];
    let pv_axis2: &[(&str, &[(usize, usize)])] = &[
        ("PV2_0", &[(1, 0)]),
        ("PV2_1", &[(1, 2)]),
        ("PV2_2", &[(1, 1)]),
        ("PV2_4", &[(1, 4), (1, 10)]),
        ("PV2_5", &[(1, 5)]),
        ("PV2_6", &[(1, 3), (1, 10)]),
        ("PV2_7", &[(1, 7), (1, 12)]),
        ("PV2_8", &[(1, 9), (1, 11)]),
        ("PV2_9", &[(1, 8), (1, 12)]),
        ("PV2_10", &[(1, 6), (1, 11)]),
    ];
    for (key, indices) in pv_axis1.iter().chain(pv_axis2.iter()) {
        let pv: f64 = indices.iter().map(|(a, m)| co[*a][*m]).sum();
        cards.set_float(key, pv, "Projection parameter");
    }

    // The SAO polynomial subsumes the CD/PC/CDELT/CROTA scaling, so
    // C marks all of them as used and replaces with identity values
    // (mirrors C:26845-26880).
    for key in [
        "CD1_1", "CD1_2", "CD2_1", "CD2_2", "PC1_1", "PC1_2", "PC2_1", "PC2_2", "CDELT1", "CDELT2",
        "CROTA1", "CROTA2",
    ] {
        cards.delete_consumed(key);
    }
    cards.set_float("PC1_1", 1.0, "PC matrix element");
    cards.set_float("PC2_2", 1.0, "PC matrix element");
    cards.set_float("PC1_2", 0.0, "PC matrix element");
    cards.set_float("PC2_1", 0.0, "PC matrix element");
    cards.set_float("CDELT1", 1.0, "Pixel scale");
    cards.set_float("CDELT2", 1.0, "Pixel scale");

    true
}
/// Translation #14 helper: CLASS "ATF" projection → AIT.
///
/// Mirrors fitschan.c:31845-31863. Per-version letter; no encoding gate.
fn translate_atf_to_ait(cards: &mut CardList) {
    for s in std::iter::once(' ').chain('A'..='Z') {
        let Some((axlon, axlat)) = celestial_axes(cards, s) else {
            continue;
        };
        let key = |prefix: &str, n: usize| {
            if s == ' ' {
                format!("{prefix}{n}")
            } else {
                format!("{prefix}{n}{s}")
            }
        };
        let Some(ctype) = cards.get_string(&key("CTYPE", axlon)) else {
            continue;
        };
        if projection_suffix(ctype.trim()).is_some_and(|p| p.eq_ignore_ascii_case("ATF")) {
            replace_projection_suffix(cards, &key("CTYPE", axlon), "AIT");
            replace_projection_suffix(cards, &key("CTYPE", axlat), "AIT");
        }
    }
}

/// Translation #15 helper: QV<i>_<m> → PV<i>_<m>. If any QV card is
/// found while the projection is `-TAN`, the projection is also
/// rewritten to `-TPN` (mirrors fitschan.c:31903-31549).
///
/// Per-version letter; no encoding gate.
fn translate_qv_to_pv(cards: &mut CardList) {
    for s in std::iter::once(' ').chain('A'..='Z') {
        // Collect (key_from, key_to) pairs first since modifying the
        // CardList during iteration is awkward.
        let mut pairs: Vec<(String, String)> = Vec::new();
        for c in cards.iter() {
            let kw = &c.keyword;
            // Match QV{i}_{m}{s} where s == version letter.
            if !kw.starts_with("QV") {
                continue;
            }
            let body = &kw[2..];
            // Split off the version letter (last char) when s != ' '.
            let (numeric, suffix) = if s == ' ' {
                (body, "")
            } else if let Some(stripped) = body.strip_suffix(s) {
                (stripped, &kw[kw.len() - 1..])
            } else {
                continue;
            };
            // numeric should look like "<i>_<m>".
            if !numeric.contains('_') {
                continue;
            }
            let pv_key = format!("PV{}{}", numeric, suffix);
            pairs.push((kw.clone(), pv_key));
        }
        if pairs.is_empty() {
            continue;
        }
        let any_qv = true;
        for (from, to) in pairs {
            // Don't overwrite an existing PV card.
            if cards.find(&to).is_some() {
                cards.delete_consumed(&from);
                continue;
            }
            if let Some(value) = cards.get_float(&from) {
                let comment = cards
                    .find(&from)
                    .and_then(|c| c.comment.clone())
                    .unwrap_or_default();
                cards.delete_consumed(&from);
                cards.set_float(&to, value, &comment);
            }
        }
        // If QV was found and the projection is TAN, rewrite to TPN.
        if any_qv && let Some((axlon, axlat)) = celestial_axes(cards, s) {
            let key = |prefix: &str, n: usize| {
                if s == ' ' {
                    format!("{prefix}{n}")
                } else {
                    format!("{prefix}{n}{s}")
                }
            };
            let Some(ctype) = cards.get_string(&key("CTYPE", axlon)) else {
                continue;
            };
            if projection_suffix(ctype.trim()).is_some_and(|p| p.eq_ignore_ascii_case("TAN")) {
                replace_projection_suffix(cards, &key("CTYPE", axlon), "TPN");
                replace_projection_suffix(cards, &key("CTYPE", axlat), "TPN");
            }
        }
    }
}

/// Resolve the auto (`PolyTan = -1`) decision from the PV cards, mirroring
/// C `GetUsedPolyTan` (fitschan.c:13986-14169).
///
/// Returns `true` when the distorted-TAN (TPN) convention applies: a PVi_m
/// present on the latitude axis, or a PVi_m with `m > 4` on the longitude
/// axis.  Returns `false` when no qualifying PV cards are found, or when all
/// distortion coefficients (`m >= 1`) on the deciding axis are zero — in that
/// case the zero-valued PV cards are deleted to prevent later mis-use
/// (fitschan.c:14133-14145, 14058-14073).
///
/// The `PolyTan` AST attribute (positive/zero explicit values) is not exposed
/// in this port, so only the auto (`ret < 0` → `ret = 0`, then promote)
/// branch exists.  The function mirrors C's sequential both-axes guard: if the
/// latitude axis passes, the longitude axis is checked next; if either is
/// all-zero, the function demotes to standard TAN and deletes that axis's PV
/// cards.
///
/// Every PV read here comes from `src`, the untranslated header: C's
/// `astKeyFields` and `GetValue` calls (fitschan.c:14075, :14020) take `this`,
/// not the `GetValue2( ret, this, … )` pair the surrounding translations use,
/// so a PV card an earlier translation synthesized (e.g. `PROJPm` →
/// `PV<axlat>_m`, fitschan.c:31624) is invisible to the decision. The
/// deletions still target `cards`, matching C's `DeleteCard( this, … )` in a
/// port where the translations rewrite the header in place.
fn get_used_poly_tan(
    cards: &mut CardList,
    src: &CardList,
    poly_tan: i32,
    axlon: usize,
    axlat: usize,
    s: char,
    warnings: &mut Vec<Warning>,
) -> bool {
    // A PolyTan that is set decides on its own.
    if poly_tan >= 0 {
        return poly_tan != 0;
    }

    // Build the PVi_m keyword name for axis ax, order m, version s.
    let pv_name = |ax: usize, m: usize| -> String {
        if s == ' ' {
            format!("PV{ax}_{m}")
        } else {
            format!("PV{ax}_{m}{s}")
        }
    };

    // C's `astKeyFields` on "PV<ax>_%d": whether any such card is present,
    // and the largest m.
    let find_ubnd = |ax: usize| -> Option<usize> {
        let template = if s == ' ' {
            format!("PV{ax}_%d")
        } else {
            format!("PV{ax}_%d{s}")
        };
        let (n, _, hi) = src.key_fields(&template, 1);
        (n > 0).then(|| hi[0].max(0) as usize)
    };

    let mut ret: i32 = 0;

    let ubnd_lat = find_ubnd(axlat);
    let ubnd_lon = find_ubnd(axlon);
    let nfound1 = ubnd_lat.is_some();
    let nfound2 = ubnd_lon.is_some();

    // C: if any lat PV present, or lon PV present with m > 4, use TPN.
    if nfound1 || (nfound2 && ubnd_lon.is_some_and(|u| u > 4)) {
        ret = 1;
    }

    // C: if ret > 0, guard that at least one m>=1 coefficient is non-zero.
    if ret > 0 {
        // Latitude axis first (fitschan.c:14100-14145).
        let mut ok = false;
        let ulat = ubnd_lat.unwrap_or(0);
        let mut m = 1usize;
        while m <= ulat && !ok {
            let pval = src
                .get_float(&pv_name(axlat, m))
                .unwrap_or(if m == 1 { 1.0 } else { 0.0 });
            if pval != 0.0 {
                ok = true;
            }
            m += 1;
        }

        if !ok {
            warnings.push(Warning::new(
                "badpv",
                "This FITS header describes a distorted TAN projection, but \
                 all the distortion coefficients (the PVi_m headers) on the \
                 latitude axis are zero.",
            ));
            ret = 0;
            // Delete all PVlat_m (m = 1..=ubnd_lat) to prevent mis-use.
            for m in 1..=ulat {
                cards.delete(&pv_name(axlat, m));
            }
        } else {
            // Latitude OK; now check longitude (fitschan.c:14147-14169).
            ok = false;
            let ulon = ubnd_lon.unwrap_or(0);
            let mut m = 1usize;
            while m <= ulon && !ok {
                let pval =
                    src.get_float(&pv_name(axlon, m))
                        .unwrap_or(if m == 1 { 1.0 } else { 0.0 });
                if pval != 0.0 {
                    ok = true;
                }
                m += 1;
            }
            if !ok {
                warnings.push(Warning::new(
                    "badpv",
                    "This FITS header describes a distorted TAN projection, but \
                     all the distortion coefficients (the PVi_m headers) on the \
                     longitude axis are zero.",
                ));
                ret = 0;
                // Delete all PVlon_m (m = 1..=ubnd_lon) to prevent mis-use.
                for m in 1..=ulon {
                    cards.delete(&pv_name(axlon, m));
                }
            }
        }
    }

    ret == 1
}

/// Translation #16 helper: TPV → TPN, and TAN+PolyTan → TPN.
///
/// Mirrors fitschan.c:31554-31576. For the `-TPV` rename, the CTYPE suffix
/// is changed directly. For the TAN case, the C default `PolyTan = -1`
/// (auto-detect) is resolved by `get_used_poly_tan`: if PVi_m distortion
/// cards are present on the latitude axis (or on the longitude axis with
/// `m > 4`), the projection is promoted from TAN to TPN.
///
/// Per-version letter; no encoding gate. `src` is the untranslated header,
/// which is what `get_used_poly_tan` reads its PV values from.
fn translate_tpv_and_polytan_to_tpn(
    cards: &mut CardList,
    src: &CardList,
    poly_tan: i32,
    warnings: &mut Vec<Warning>,
) {
    for s in std::iter::once(' ').chain('A'..='Z') {
        let Some((axlon, axlat)) = celestial_axes(cards, s) else {
            continue;
        };
        let key = |prefix: &str, n: usize| {
            if s == ' ' {
                format!("{prefix}{n}")
            } else {
                format!("{prefix}{n}{s}")
            }
        };
        let Some(ctype) = cards.get_string(&key("CTYPE", axlon)) else {
            continue;
        };
        let should_rename =
            if projection_suffix(ctype.trim()).is_some_and(|p| p.eq_ignore_ascii_case("TPV")) {
                // Explicit TPV distortion suffix: always promote to TPN.
                true
            } else {
                // Standard TAN: promote to TPN only when PVi_m distortion
                // cards are present and non-zero (PolyTan = -1 auto-detect,
                // fitschan.c:13986).
                projection_suffix(ctype.trim()).is_some_and(|p| p.eq_ignore_ascii_case("TAN"))
                    && get_used_poly_tan(cards, src, poly_tan, axlon, axlat, s, warnings)
            };
        if should_rename {
            replace_projection_suffix(cards, &key("CTYPE", axlon), "TPN");
            replace_projection_suffix(cards, &key("CTYPE", axlat), "TPN");
        }
    }
}
/// Translation #17 helper: IRAF -ZPX projections.
///
/// Replace `-ZPX` with `-ZPN-ZPX` (ZPN projection with ZPX
/// distortion code) on both celestial CTYPEs, then look at the
/// `WAT1_*` and `WAT2_*` strings on each axis for `projp{n}=value`
/// terms; each one becomes `PV<axlat>_n`.
///
/// Mirrors fitschan.c:31573-31667. Primary plane only; no encoding
/// gate.
fn translate_iraf_zpx(cards: &mut CardList) {
    let Some((axlon, axlat)) = celestial_axes(cards, ' ') else {
        return;
    };
    // Confirm projection is ZPX on the longitude axis (C only checks
    // longitude; lon/lat are usually consistent).
    let Some(ctype_lon) = cards.get_string(&format!("CTYPE{axlon}")) else {
        return;
    };
    if !projection_suffix(ctype_lon.trim()).is_some_and(|p| p.eq_ignore_ascii_case("ZPX")) {
        return;
    }
    // Replace CTYPE -ZPX with -ZPN-ZPX. Stretch the suffix to the
    // 12-char form (4 chars system + 4 chars projection + 4 chars
    // distortion). C uses `lontype + 4 = "-ZPN-ZPX"` which is a
    // mid-string write into a 12-char buffer.
    for ax in [axlon, axlat] {
        let key = format!("CTYPE{ax}");
        let Some(ctype) = cards.get_string(&key) else {
            continue;
        };
        let prefix = ctype[..4.min(ctype.len())].to_string();
        let new_ctype = format!("{prefix}-ZPN-ZPX");
        let comment = cards
            .find(&key)
            .and_then(|c| c.comment.clone())
            .unwrap_or_default();
        cards.set_string(&key, &new_ctype, &comment);
    }
    // Walk WAT strings for both axes, extracting `projp{n}=value`.
    for ax in [axlon, axlat] {
        let watmem = concat_wat(cards, ax);
        if watmem.is_empty() {
            continue;
        }
        for n in 0..10 {
            let needle = format!("projp{n}=");
            if let Some(pos) = watmem.find(&needle) {
                let rest = &watmem[pos + needle.len()..];
                let value: f64 = rest
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E'))
                    .collect::<String>()
                    .parse()
                    .unwrap_or(f64::NAN);
                if value.is_finite() {
                    cards.set_float(&format!("PV{axlat}_{n}"), value, "ZPN projection parameter");
                }
            }
        }
    }
}

/// Translation #18 helper: IRAF -TNX projections.
///
/// Replace `-TNX` with `-TPN` on both celestial CTYPEs and parse
/// the polynomial coefficients from the `WAT1_*` and `WAT2_*`
/// strings into `PV<axis>_m` cards (mirrors fitschan.c:31617-31667).
///
/// When the polynomial cannot be represented as a TPN (i.e. order
/// greater than 7, asymmetric axis orders, or full cross-terms) the
/// partially-translated CTYPE is left in place and a `tnx` warning is
/// raised, as C does (fitschan.c:32125-32129).
fn translate_iraf_tnx(cards: &mut CardList, warnings: &mut Vec<Warning>) {
    let Some((axlon, axlat)) = celestial_axes(cards, ' ') else {
        return;
    };
    let Some(ctype_lon) = cards.get_string(&format!("CTYPE{axlon}")) else {
        return;
    };
    if !projection_suffix(ctype_lon.trim()).is_some_and(|p| p.eq_ignore_ascii_case("TNX")) {
        return;
    }
    for ax in [axlon, axlat] {
        let key = format!("CTYPE{ax}");
        replace_projection_suffix(cards, &key, "TPN");
    }
    // Parse the polynomial coefficients out of the WAT strings.
    // Mirrors fitschan.c:32100-32135.
    for (i, axis) in [(0_usize, axlon), (1_usize, axlat)].iter().copied() {
        let watmem = concat_wat(cards, axis);
        let (pvs, ok) = wat_coeffs(&watmem, i);
        if ok {
            for (m, value) in pvs {
                cards.set_float(&format!("PV{axis}_{m}"), value, "TAN projection parameter");
            }
        } else {
            warnings.push(Warning::new("tnx", TNX_WARNING));
        }
    }
}

/// The `tnx` warning text (fitschan.c:32126-32129). `tnx` is one of the
/// conditions enabled by the default `Warnings` value (fitschan.c:43453), so
/// it is always emitted.
const TNX_WARNING: &str = "This FITS header includes, or was derived from, a TNX projection which \
     requires unsupported IRAF-specific corrections. The WCS information may \
     therefore be incorrect.";

/// Port of fitschan.c::WATCoeffs (line 35102-35355). Extract
/// polynomial coefficients from the IRAF WAT-string `lngcor` /
/// `latcor` block and convert them into a list of (m, value) pairs
/// suitable for FITS-WCS `PVi_m` keys.
///
/// `iaxis` is 0 for longitude, 1 for latitude.
///
/// Returns the coefficient list and C's `*ok` flag. The two outputs are
/// independent: an empty list with `ok` still set means the WAT string
/// carries no correction surface, which callers treat as "no distortion",
/// whereas `ok == false` means a surface was found but uses features AST
/// cannot express as a TPN projection.
pub(crate) fn wat_coeffs(watstr: &str, iaxis: usize) -> (Vec<(usize, f64)>, bool) {
    // C looks for the regex `cor *= *"(.*)"` (fitschan.c:35394). When it does
    // not match, `WATCoeffs` returns zero coefficients with `*ok` left set.
    let Some(body) = correction_surface(watstr) else {
        return (Vec::new(), true);
    };

    // Split into whitespace-delimited words and convert each to a double.
    // C reports AST__BDFTS and abandons the read when `astChr2Double` fails
    // (fitschan.c:35415-35420); this reader has no error channel at the point
    // of use, so an unreadable word is reported as "not representable".
    let words: Vec<&str> = body.split_ascii_whitespace().collect();
    let mut parsed: Vec<f64> = Vec::with_capacity(words.len());
    for w in &words {
        match w.parse::<f64>() {
            Ok(v) if v.is_finite() => parsed.push(v),
            _ => return (Vec::new(), false),
        }
    }
    let nword = parsed.len();

    // Number of lngcor/latcor values needed for each order, indexed by
    // porder = order - 1.
    const NAB: [usize; 8] = [1, 3, 6, 10, 15, 21, 28, 36];

    let mut ok = true;
    let mut cheb = false;
    let mut order: i64 = 0;
    let mut porder: i64 = -1;
    let mut coeff: Vec<f64> = Vec::new();
    let mut ximin = 0.0;
    let mut ximax = 0.0;
    let mut etamin = 0.0;
    let mut etamax = 0.0;
    let mut xiorder: i64 = 0;
    let mut etaorder: i64 = 0;

    for (iword, &dval) in parsed.iter().enumerate() {
        if !ok {
            break;
        }
        match iword {
            // Surface type. Only type 2 (legendre) is rejected outright; C
            // recognizes type 1 as chebyshev and treats everything else as
            // the simple-polynomial form (fitschan.c:35425-35430).
            0 => {
                if dval == 1.0 {
                    cheb = true;
                } else if dval == 2.0 {
                    ok = false;
                }
            }
            // Order of the polynomial in xi.
            1 => {
                order = dval as i64;
                porder = order - 1;
            }
            // Order in eta; must match the xi order and lie in 0..=7.
            2 => {
                if dval as i64 - 1 != porder || !(0.0..=7.0).contains(&dval) {
                    ok = false;
                }
            }
            // Cross-term type; only 2 (half-cross terms) is supported. The
            // coefficient array is sized here, holding the terms as if full
            // cross terms had been supplied.
            3 => {
                if dval != 2.0 {
                    ok = false;
                } else if order > 0 {
                    coeff = vec![0.0_f64; (order * order) as usize];
                }
            }
            // Region of validity in IRAF's xi/eta space, used only for a
            // chebyshev surface.
            4 => ximin = dval,
            5 => ximax = dval,
            6 => etamin = dval,
            7 => etamax = dval,
            // The polynomial coefficients, stored so that the power of xi
            // increases fastest. Half-cross terms mean the maximum power of
            // xi decreases from `order` to zero through the list.
            _ => {
                if order > 0 && etaorder < order {
                    coeff[(xiorder + order * etaorder) as usize] = dval;
                    xiorder += 1;
                    if xiorder == order - etaorder {
                        xiorder = 0;
                        etaorder += 1;
                    }
                }
            }
        }
    }

    // Check that all the required coefficients were found. The `porder`
    // range test is not in C, which indexes `nab[porder]` unconditionally;
    // it is reachable when the word list stops before the order check at
    // word 2, so the bound is needed to keep the lookup in range.
    if !(0..8).contains(&porder) || nword != 8 + NAB[porder as usize] {
        ok = false;
    }
    if !ok || coeff.len() < 2 {
        // C adds 1.0 to `coeff[iaxis ? order : 1]` without a bounds check, so
        // a first-order (constant-only) surface indexes past the end of its
        // 1x1 array. Reject it rather than reproducing the overrun.
        return (Vec::new(), false);
    }
    let order = order as usize;

    // Convert from chebyshev to simple polynomial form if needed.
    if cheb {
        coeff = cheb2poly(&coeff, order, order, ximin, ximax, etamin, etamax);
    }

    // The polynomials are corrections; bump the linear coefficient
    // on the active axis by 1 so the result is the full mapping.
    if iaxis == 1 {
        coeff[order] += 1.0;
    } else {
        coeff[1] += 1.0;
    }

    // Walk the coefficient grid, emitting non-default entries.
    let mut out: Vec<(usize, f64)> = Vec::new();
    let mut pc = 0_usize;
    for et in 0..order {
        for xi in 0..order {
            let mn = xi + et;
            let default = if mn == 1 { 1.0 } else { 0.0 };
            if coeff[pc] != default {
                let mut m = mn * (1 + mn) / 2 + mn / 2;
                m += if iaxis == 1 { xi } else { et };
                out.push((m, coeff[pc]));
            }
            pc += 1;
        }
    }
    (out, true)
}

/// Extract the body of the `cor = "..."` assignment in an IRAF WAT string,
/// mirroring C's `astChrSplitRE( watstr, "cor *= *\"(.*)\"", ... )`
/// (fitschan.c:35394). `.*` is greedy, so the body runs to the *last* quote
/// in the string. Returns `None` when there is no correction surface.
fn correction_surface(watstr: &str) -> Option<&str> {
    let cor = watstr.find("cor")?;
    let rest = &watstr[cor + 3..];
    let mut it = rest.char_indices().skip_while(|&(_, c)| c == ' ');
    let (eq, '=') = it.next()? else {
        return None;
    };
    let after_eq = &rest[eq + 1..];
    let open = after_eq.find(|c| c != ' ')?;
    if after_eq.as_bytes()[open] != b'"' {
        return None;
    }
    let body = &after_eq[open + 1..];
    let close = body.rfind('"')?;
    Some(&body[..close])
}

/// Convert a 2-D Chebyshev polynomial to standard polynomial form.
/// Mirrors fitschan.c::Cheb2Poly (line 5677-5825). `c` holds the
/// Chebyshev coefficients in column-major order
/// (`c[i + j*nx]` = coefficient of `Ti(u)·Tj(v)`); the returned
/// vector uses the same layout for power coefficients
/// (`d[i + j*nx]` = coefficient of `x^i · y^j`).
fn cheb2poly(
    c: &[f64],
    nx: usize,
    ny: usize,
    xmin: f64,
    xmax: f64,
    ymin: f64,
    ymax: f64,
) -> Vec<f64> {
    let mut d = vec![0.0_f64; nx * ny];

    // Process each row (chebyshev in u for fixed Tj(v)).
    for j in 0..ny {
        let row_in: &[f64] = &c[j * nx..(j + 1) * nx];
        let mut tmp = vec![0.0_f64; nx];
        chpc1(row_in, &mut tmp);
        let mut row_out = vec![0.0_f64; nx];
        shpc1(xmin, xmax, &tmp, &mut row_out);
        d[j * nx..(j + 1) * nx].copy_from_slice(&row_out);
    }

    // Process each column (chebyshev in v for fixed power-of-x).
    for i in 0..nx {
        let mut col_in = vec![0.0_f64; ny];
        for j in 0..ny {
            col_in[j] = d[i + j * nx];
        }
        let mut tmp = vec![0.0_f64; ny];
        chpc1(&col_in, &mut tmp);
        let mut col_out = vec![0.0_f64; ny];
        shpc1(ymin, ymax, &tmp, &mut col_out);
        for j in 0..ny {
            d[i + j * nx] = col_out[j];
        }
    }
    d
}

/// Mirrors fitschan.c::Chpc1 (line 6152-6260). Convert a 1-D
/// Chebyshev polynomial to the equivalent simple polynomial.
fn chpc1(c: &[f64], d: &mut [f64]) {
    let n = c.len();
    debug_assert_eq!(n, d.len());
    if n == 0 {
        return;
    }
    for slot in d.iter_mut() {
        *slot = 0.0;
    }
    if n == 1 {
        d[0] = c[0];
        return;
    }
    let mut w0 = vec![0_i64; n];
    let mut w1 = vec![0_i64; n];
    w0[0] = 1;
    w1[1] = 1;
    d[0] = c[0];
    d[1] = c[1];
    for k in 1..(n - 1) {
        // Update w1 to coefficients of T_{k+1}.
        for j in (1..n).rev() {
            let sv = w0[j];
            w0[j] = w1[j];
            w1[j] = 2 * w1[j - 1] - sv;
        }
        let sv = w0[0];
        w0[0] = w1[0];
        w1[0] = -sv;
        let coef = c[k + 1];
        for j in 0..=(k + 1) {
            d[j] += coef * (w1[j] as f64);
        }
    }
}

/// Mirrors fitschan.c::Shpc1 (line 28140-28265). Rescale a 1-D
/// polynomial defined on the unit interval to one defined on
/// `[xmin, xmax]`.
fn shpc1(xmin: f64, xmax: f64, d: &[f64], w: &mut [f64]) {
    let n = d.len();
    debug_assert_eq!(n, w.len());
    if n == 0 {
        return;
    }
    let a = 2.0 / (xmax - xmin);
    let b = (xmin + xmax) / (xmin - xmax);
    for slot in w.iter_mut() {
        *slot = 0.0;
    }
    w[0] = d[n - 1];
    for i in 1..n {
        for j in (1..=i).rev() {
            w[j] = b * w[j] + a * w[j - 1];
        }
        w[0] = d[n - i - 1] + b * w[0];
    }
}

/// Concatenate all `WAT{axis}_{nnn}` strings for the given 1-based
/// axis. Mirrors C `ConcatWAT` (fitschan.c:8093-8184) — IRAF emits
/// the WAT keys with 3-digit zero-padded indices.
pub(crate) fn concat_wat(cards: &CardList, axis: usize) -> String {
    let mut out = String::new();
    for n in 1..=999 {
        let key = format!("WAT{axis}_{n:03}");
        let Some(value) = cards.get_string(&key) else {
            break;
        };
        out.push_str(&value);
    }
    out
}

/// Translation #19 helper: bring an image with a CAR projection into the valid
/// range of longitude.
///
/// The CAR projection is only defined for native longitudes from -180 to +180
/// degrees, where zero is the native longitude of the reference pixel. If the
/// center of the image is outside this range, store new CRPIX values that
/// change the native longitude of every pixel by the same number of complete
/// turns and leave the values on the other world axes unchanged.
///
/// Any pixel axis may contribute to the native longitude, for instance if the
/// image is rotated or the world axes are in a different order to the pixel
/// axes, so both the number of turns and the change in CRPIX are found using
/// the whole of the PCi_j matrix, to which any other form of matrix must already
/// have been converted. The header is left unchanged if there is no set of
/// CRPIX values with this effect, which only happens if the matrix is singular.
///
/// If the header does not give the size of the image, the reference pixel is
/// taken to be at its center, unless the image would then be more than 360
/// degrees across. The reference pixel is then a long way from the image, and
/// the first pixel is used in place of the center.
///
/// Primary axis description only; no encoding gate. The caller tests CarLin.
// C: ShiftCAR (fitschan.c).
fn shift_car(cards: &mut CardList) -> AstResult<()> {
    let Some((lon, lat)) = celestial_axes(cards, ' ') else {
        return Ok(());
    };
    // C takes the projection from the last of the two axes.
    let is_car = cards
        .get_string(&format!("CTYPE{}", lon.max(lat)))
        .is_some_and(|c| {
            projection_suffix(c.trim()).is_some_and(|p| p.eq_ignore_ascii_case("CAR"))
        });
    if !is_car {
        return Ok(());
    }

    // The highest axis index used by any of the relevant keywords, and zero
    // based axis indices.
    let naxis = [("CTYPE%d", 1), ("CRPIX%d", 1), ("PC%d_%d", 2)]
        .into_iter()
        .flat_map(|(template, nfld)| key_fields(cards, template, nfld).1)
        .fold(lon.max(lat), |n, top| {
            n.max(usize::try_from(top).unwrap_or(0))
        });
    let (axlon, axlat) = (lon - 1, lat - 1);

    // The matrix that converts an offset in pixels into an offset on each
    // world axis. An axis with no CDELT has the default of 1.0, except that
    // the longitude axis must have one.
    let mut mat = vec![0.0; naxis * naxis];
    for i in 0..naxis {
        let key = format!("CDELT{}", i + 1);
        let cdelt = match cards.get_float(&key) {
            Some(v) => v,
            None if i == axlon => {
                return Err(no_value(&key));
            }
            None => 1.0,
        };
        let cdelt = if i == axlon || i == axlat {
            cdelt * card_factor(cards, i + 1, ' ')
        } else {
            cdelt
        };
        for j in 0..naxis {
            let unit = if i == j { 1.0 } else { 0.0 };
            let pc = cards.get_float(&format!("PC{}_{}", i + 1, j + 1));
            mat[i * naxis + j] = pc.unwrap_or(unit) * cdelt;
        }
    }

    // The native longitude at the center of the image. On a pixel axis of
    // unknown size the reference pixel, which has a native longitude of zero,
    // is taken to be at the center.
    let mut x = 0.0;
    let mut xfirst = 0.0;
    let mut distant = false;
    let mut crpix = vec![0.0; naxis];
    for j in 0..naxis {
        crpix[j] = cards.get_float(&format!("CRPIX{}", j + 1)).unwrap_or(0.0);
        let per_pixel = mat[axlon * naxis + j];
        if let Some(dim) = cards.get_int(&format!("NAXIS{}", j + 1)) {
            x += per_pixel * (0.5 * (dim as f64 + 1.0) - crpix[j]);
        } else {
            // This cannot be right if the reference pixel is before the start
            // of the image, or would make the image more than 360 degrees
            // across. Images of the whole sky often have an extra pixel, so
            // allow for one at each end.
            xfirst += per_pixel * (0.5 - crpix[j]);
            let scale = crate::math::hypot(per_pixel, mat[axlat * naxis + j]);
            if scale != 0.0 && (crpix[j] < 0.5 || scale * (crpix[j] - 1.5) > 180.0) {
                distant = true;
            }
        }
    }
    if distant {
        x += xfirst;
    }

    // The number of complete turns between this and the equivalent value from
    // -180 to +180.
    let turns = if x.is_finite() {
        ((x - DR2D * crate::pal::drange(DD2R * x)) / 360.0 + 0.5).floor()
    } else {
        0.0
    };
    if turns == 0.0 {
        return Ok(());
    }

    // If a pixel axis affects the longitude and no other world axis, all that
    // is needed is to change the reference pixel on that axis. This can be used
    // even if some unrelated part of the matrix is singular. If possible, use
    // the pixel axis with the same index as the longitude axis.
    let only_lon = |&j: &usize| (0..naxis).all(|i| (mat[i * naxis + j] != 0.0) == (i == axlon));
    let jlon = (0..naxis).map(|k| (axlon + k) % naxis).find(only_lon);
    let mut shift = vec![0.0; naxis];
    if let Some(jlon) = jlon {
        shift[jlon] = 360.0 * turns / mat[axlon * naxis + jlon];
    } else {
        // Otherwise find the change in pixel position equivalent to that number
        // of turns in longitude and no change on any other world axis.
        shift[axlon] = 360.0 * turns;
        if !mtr_solve_vec(naxis, &mut mat, &mut shift) {
            return Ok(());
        }
    }

    for (j, shift) in shift.into_iter().enumerate() {
        if shift != 0.0 {
            let key = format!("CRPIX{}", j + 1);
            let comment = cards
                .find(&key)
                .and_then(|c| c.comment.clone())
                .unwrap_or_default();
            cards.set_float(&key, crpix[j] + shift, &comment);
        }
    }
    Ok(())
}

/// Translation #20 helper: RESTFREQ → RESTFRQ with MHz/GHz unit
/// detection from the comment string. Mirrors fitschan.c:32104-32137.
/// Per-version letter; no encoding gate.
fn translate_restfreq(cards: &mut CardList) {
    for s in std::iter::once(' ').chain('A'..='Z') {
        let from = if s == ' ' {
            "RESTFREQ".to_string()
        } else {
            format!("RESTFREQ{s}")
        };
        let to = if s == ' ' {
            "RESTFRQ".to_string()
        } else {
            format!("RESTFRQ{s}")
        };
        let Some(value) = cards.get_float(&from) else {
            continue;
        };
        let comment = cards
            .find(&from)
            .and_then(|c| c.comment.clone())
            .unwrap_or_default();
        // Detect MHz / GHz suffix in the original comment and scale.
        let (scaled, new_comment) = if comment.contains("GHz") {
            (value * 1.0e9, "[Hz] Rest Frequency".to_string())
        } else if comment.contains("MHz") {
            (value * 1.0e6, "[Hz] Rest Frequency".to_string())
        } else {
            (value, comment)
        };
        cards.delete_consumed(&from);
        if cards.find(&to).is_none() {
            cards.set_float(&to, scaled, &new_comment);
        }
    }
}

/// Translation #21 helper: replace the AIPS spectral CTYPE values and any
/// VELREF by the FITS-WCS CTYPE and SPECSYS they stand for (see
/// [`is_aips_spectral`](super::guess_encoding::is_aips_spectral)), and `LAMBDA`
/// by `WAVE`. Only the first such axis of each version is changed.
///
/// VELREF has no form for an alternate axis description, so is only used by the
/// primary one. A SPECSYS value in the header takes precedence over the AIPS
/// standard of rest. Per-version letter; no encoding gate.
// C: the AIPS spectral section of `SpecTrans` (fitschan.c).
fn translate_aips_spectral_ctype(cards: &mut CardList) {
    use super::guess_encoding::is_aips_spectral;
    for s in std::iter::once(' ').chain('A'..='Z') {
        for j in 1..=9 {
            let key = versioned(&format!("CTYPE{j}"), s);
            let Some(ctype) = cards.get_string(&key) else {
                continue;
            };
            let comment = cards
                .find(&key)
                .and_then(|c| c.comment.clone())
                .unwrap_or_default();
            // VELREF is only read if it could affect this axis.
            let velref = if s == ' ' && is_aips_spectral(&ctype, Some(1)).is_some() {
                super::celestial_units::velref(cards)
            } else {
                None
            };
            if let Some(aips) = is_aips_spectral(&ctype, velref) {
                cards.set_string(&key, aips.ctype, &comment);
                let key = versioned("SPECSYS", s);
                if let Some(specsys) = aips.specsys
                    && cards
                        .get_string(&key)
                        .is_none_or(|text| text.trim_end_matches(' ').is_empty())
                {
                    cards.set_string(&key, specsys, "Spectral reference frame");
                }
                break;
            }
            if ctype.trim_end() == "LAMBDA" {
                cards.set_string(&key, "WAVE", &comment);
                break;
            }
        }
    }
}

/// Translation #22 helper: case-insensitive CUNIT canonicalization.
///
/// Maps "Hz" / "ANGSTROM" / "Km/S" etc. variants to the canonical
/// case. Mirrors fitschan.c:32178-32210. Per-version letter; no
/// encoding gate.
fn translate_cunit_case(cards: &mut CardList) {
    for s in std::iter::once(' ').chain('A'..='Z') {
        for j in 1..=9 {
            let key = if s == ' ' {
                format!("CUNIT{j}")
            } else {
                format!("CUNIT{j}{s}")
            };
            let Some(value) = cards.get_string(&key) else {
                continue;
            };
            let trimmed = value.trim_end();
            let canon = if trimmed.is_empty() {
                None
            } else if trimmed.eq_ignore_ascii_case("Hz") {
                Some("Hz")
            } else if trimmed.eq_ignore_ascii_case("Angstrom") {
                Some("Angstrom")
            } else if trimmed.eq_ignore_ascii_case("km/s") {
                Some("km/s")
            } else if trimmed.eq_ignore_ascii_case("m/s") {
                Some("m/s")
            } else {
                None
            };
            if let Some(c) = canon {
                let comment = cards
                    .find(&key)
                    .and_then(|c| c.comment.clone())
                    .unwrap_or_default();
                cards.set_string(&key, c, &comment);
            }
        }
    }
}

/// The keywords CLASS uses to describe the velocity axis equivalent to the
/// frequency axis.
const CLASS_VELOCITY_KEYS: [&str; 8] = [
    "DELTAV", "VLSR", "VELO-HEL", "VELO-OBS", "VELO-TOP", "VELO-EAR", "VELO-GEO", "VELO-LSR",
];

/// Translation #23 helper: CLASS-specific rewrites.
///
///  1. The CRVAL value of the frequency axis, which CLASS stores as an offset
///     from the rest frequency, is increased by the rest frequency, and SPECSYS
///     is set to `SOURCE`.
///  2. A celestial CTYPE with no projection code is given the code `-GLS`,
///     which translation #11 then translates.
///  3. SSYSSRC, the rest frame in which the source velocity is specified, is
///     set from whichever velocity reference keyword is present, and ZSOURCE
///     from its value and the frequency of the reference channel.
///
/// This applies to the primary axis descriptions only. It fails if there is no
/// rest frequency, or if the axis that goes with a longitude and a latitude
/// axis is not frequency.
///
/// Every value used, and every other CLASS velocity keyword, is marked as read,
/// since they describe the same axis. If they were left in the header after it
/// had been given a new description in another encoding, it would still be
/// identified as a FITS-CLASS header.
// C: `ClassTrans`.
fn translate_class(cards: &mut CardList, warnings: &mut Vec<Warning>) -> AstResult<()> {
    let Some(restfreq) = cards
        .get_float_marked("RESTFRQ")
        .or_else(|| cards.get_float_marked("RESTFREQ"))
    else {
        return Err(AstError::new(
            ErrorCode::Bdfts,
            "astRead(FitsChan): Keyword RESTFREQ not found in CLASS FITS header.",
        ));
    };
    let (axlon, axlat) = lon_lat_axes(cards, ' ');

    // The index of the frequency axis.
    let naxis = key_fields(cards, "CTYPE%d", 1).1[0];
    let axspec = (1..=naxis).find(|i| {
        cards
            .get_string_marked(&format!("CTYPE{i}"))
            .is_some_and(|c| c.trim_end().eq_ignore_ascii_case("FREQ"))
    });

    // The frequency at the reference channel is taken to be zero if it is not
    // known.
    let mut crval = 0.0;
    if let Some(axspec) = axspec {
        // CRVAL for the frequency axis needs to be incremented by RESTFREQ.
        let key = format!("CRVAL{axspec}");
        if let Some(offset) = cards.get_float_marked(&key) {
            crval = offset + restfreq;
            let comment = cards
                .find(&key)
                .and_then(|c| c.comment.clone())
                .unwrap_or_default();
            cards.set_float(&key, crval, &comment);
        } else {
            return Err(no_value(&key));
        }

        // CLASS frequency axes describe source frame frequencies.
        cards.set_string("SPECSYS", "SOURCE", "Standard of rest");
    } else if let (Some(axlon), Some(axlat)) = (axlon, axlat) {
        // Only frequency axes are supported, so it is an error if there are
        // celestial axes and the first other axis has some other type.
        let key = (1..)
            .find(|&i| i != axlon && i != axlat)
            .map(|i| format!("CTYPE{i}"))
            .unwrap_or_default();
        if let Some(ctype) = cards.get_string_marked(&key) {
            return Err(AstError::new(
                ErrorCode::Bdfts,
                format!(
                    "astRead(FitsChan): FITS-CLASS keyword {key} has value \"{ctype}\" - \
                     CLASS support in AST only includes \"FREQ\" axes."
                ),
            ));
        }
    }

    // The projection code is blank if there are four spaces after the first
    // four characters of the value as stored, trailing spaces included.
    for ax in [axlon, axlat].into_iter().flatten() {
        let key = format!("CTYPE{ax}");
        if let Some(ctype) = cards.get_string_marked(&key)
            && ctype.as_bytes().get(4..8) == Some(b"    ".as_slice())
        {
            let comment = cards
                .find(&key)
                .and_then(|c| c.comment.clone())
                .unwrap_or_default();
            cards.set_string(&key, &format!("{}-GLS", &ctype[..4]), &comment);
        }
    }

    // The standard of rest is determined by the keyword name. The second name
    // for one standard of rest is only used if the first is absent.
    let (ssyssrc, vref) = if let Some(v) = cards.get_float_marked("VELO-HEL") {
        ("BARYCENT", v)
    } else if let Some(v) = cards
        .get_float_marked("VELO-OBS")
        .or_else(|| cards.get_float_marked("VELO-TOP"))
    {
        ("TOPOCENT", v)
    } else if let Some(v) = cards
        .get_float_marked("VELO-EAR")
        .or_else(|| cards.get_float_marked("VELO-GEO"))
    {
        ("GEOCENTR", v)
    } else if let Some(v) = cards
        .get_float_marked("VELO-LSR")
        .or_else(|| cards.get_float_marked("VLSR"))
    {
        ("LSRK", v)
    } else {
        warnings.push(Warning::new(
            "badval",
            "A FITS-CLASS header was identified (DELTAV and VLSR/VELO-xxx present) but no \
             usable velocity reference keyword was found. Assuming LSRK.",
        ));
        ("LSRK", 0.0)
    };
    for key in CLASS_VELOCITY_KEYS {
        cards.record_consumed(key);
    }
    cards.set_string("SSYSSRC", ssyssrc, "Source standard of rest");

    // `vref` is the radio velocity of the reference channel, so the frequency
    // of the channel in the rest frame given by the keyword name is
    // restfreq*( 1 - vref/c ). Its frequency in the rest frame of the source is
    // `crval`. The ratio of the two gives the redshift of the source. Rounding
    // errors dominate the ratio if the reference channel is at a frequency close
    // to zero, as it is in some headers written by the C library V9.6.0 and
    // earlier, so the velocity is left undefined in such cases. The test on
    // `crval` also fails if the rest frequency is not positive.
    const C_LIGHT_M_S: f64 = 299_792_458.0;
    if crval > 1.0e-3 * restfreq && crval < 1.0e3 * restfreq && vref < C_LIGHT_M_S {
        let zsource = (crval / restfreq) * (C_LIGHT_M_S / (C_LIGHT_M_S - vref)) - 1.0;
        cards.set_float("ZSOURCE", zsource, "Redshift of source");
    }
    Ok(())
}

/// Translation #24 helper: strip IRAF mini-WCS keywords (`WAT*`,
/// `MWCS*`, `WSV*`, `LTM*`, `LTV*`). These are IRAF-specific
/// equivalents of the AST native serialization; carrying them
/// through the read pipeline causes encoding ambiguity.
///
/// Mirrors fitschan.c:32213-32239. No encoding gate; runs once.
fn translate_iraf_mini_wcs_strip(cards: &mut CardList) {
    let mut to_remove: Vec<String> = Vec::new();
    for c in cards.iter() {
        let kw = c.keyword.as_str();
        let starts_with_digit_pair = |prefix: &str| {
            // Match patterns like "WAT1_001" / "MWCS3" / "WSV1_LEN".
            kw.starts_with(prefix) && {
                let rest = &kw[prefix.len()..];
                rest.chars().next().is_some_and(|c| c.is_ascii_digit())
            }
        };
        if starts_with_digit_pair("WAT")
            || starts_with_digit_pair("MWCS")
            || starts_with_digit_pair("LTM")
            || starts_with_digit_pair("LTV")
            || starts_with_digit_pair("WSV")
        {
            to_remove.push(kw.to_string());
        }
    }
    for kw in to_remove {
        cards.delete_consumed(&kw);
    }
}

/// Translation #11 helper: AIPS `-NCP` / `-GLS` projections.
///
/// `-NCP` is replaced with `-SIN` and PV<axlat>_1=0, PV<axlat>_2=cot(δ_ref)
/// per FITS-WCS paper II Sec. 5.1.5. Skipped when sin(δ_ref) is zero
/// (the limit doesn't apply at the equator).
///
/// `-GLS` is replaced with `-SFL`. GLS has two meanings, which differ if the
/// reference latitude is not zero. IRAF uses it as another name for SFL (see
/// the IRAF file wfgls.x), as did the draft of FITS-WCS paper II that the
/// FITS-PC encoding is based on. The AIPS convention has none of the keywords
/// which these use for the rotation of an image (`CDi_j`, `CDiiijjj` or
/// `PCiiijjj`) and for secondary axis descriptions (`CmVALi`), so a header
/// `src` that has any of them is taken to mean SFL.
///
/// Otherwise it is the AIPS projection, in which the graticule is not rotated,
/// whatever its reference position. FITS-WCS paper II (section 6.1.4) describes
/// how to handle this, but requires that the axes are not rotated. Instead, the
/// native latitude of the fiducial point, theta_0, is set to the reference
/// latitude, as is done in the wcslib function `celfix` (see also FITS-WCS paper
/// II section 2.5). This is only needed if the reference latitude is not zero.
///
/// `primary_prj` is the projection code of the primary axis descriptions; see
/// [`projection_code`] for the others. Per-version letter; no encoding gate.
// C: the "AIPS NCP" and "AIPS GLS" sections of `SpecTrans`.
fn translate_ncp_gls(
    cards: &mut CardList,
    src: &CardList,
    primary_prj: Option<String>,
) -> AstResult<()> {
    // Replace the projection code of a celestial axis.
    fn set_projection(cards: &mut CardList, key: &str, code: &str) {
        if let Some(ctype) = cards.get_string(key)
            && let Some(head) = ctype.get(..4)
        {
            let comment = cards
                .find(key)
                .and_then(|c| c.comment.clone())
                .unwrap_or_default();
            cards.set_string(key, &format!("{head}{code}"), &comment);
        }
    }

    for s in std::iter::once(' ').chain('A'..='Z') {
        let Some((axlon, axlat)) = celestial_axes(cards, s) else {
            continue;
        };
        let key = |prefix: &str, n: usize| versioned(&format!("{prefix}{n}"), s);
        let pv_key = |i: usize, m: usize| versioned(&format!("PV{i}_{m}"), s);
        let prj = if s == ' ' {
            primary_prj.clone()
        } else {
            projection_code(cards, s)
        };
        match prj.as_deref() {
            Some("-NCP") => {
                let crval_key = key("CRVAL", axlat);
                let crval = cards
                    .get_float(&crval_key)
                    .ok_or_else(|| no_value(&crval_key))?
                    * card_factor(cards, axlat, s);
                let sinval = crate::math::sin(crval * DD2R);
                if sinval == 0.0 {
                    continue;
                }
                let cot = crate::math::cos(crval * DD2R) / sinval;
                set_projection(cards, &key("CTYPE", axlon), "-SIN");
                set_projection(cards, &key("CTYPE", axlat), "-SIN");
                cards.set_float(&pv_key(axlat, 1), 0.0, "Projection parameter");
                cards.set_float(&pv_key(axlat, 2), cot, "Projection parameter");
            }
            Some("-GLS") => {
                set_projection(cards, &key("CTYPE", axlon), "-SFL");
                set_projection(cards, &key("CTYPE", axlat), "-SFL");

                let cd = versioned("CD%d_%d", s);
                let is_sfl = [cd.as_str(), "CD%3d%3d", "PC%3d%3d", "C%1dVAL%d"]
                    .iter()
                    .any(|template| key_fields(src, template, 0).0 > 0);
                let crval = match cards.get_float(&key("CRVAL", axlat)) {
                    Some(v) if !is_sfl && v != 0.0 => v * card_factor(cards, axlat, s),
                    _ => continue,
                };
                cards.set_float(&pv_key(axlon, 2), crval, "Projection parameter");
                cards.set_float(&pv_key(axlon, 1), 0.0, "Projection parameter");
                cards.set_float(&pv_key(axlon, 0), 1.0, "Projection parameter");

                // If the reference point is at a pole, the default value of
                // LONPOLE (zero) would rotate the graticule through 180
                // degrees. `wcs_nat_pole` uses the same tolerances to see if
                // the reference point is at a pole.
                let refval = crval * DD2R;
                let lonpole = versioned("LONPOLE", s);
                if (fiducial_at_native_pole(refval) == Some(NativePole::North)
                    || fiducial_at_pole(refval, refval))
                    && cards.get_float(&lonpole).is_none()
                {
                    cards.set_float(&lonpole, 180.0, "Longitude of native north pole");
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Return the 3-letter projection suffix at characters 5-7 of a CTYPE
/// (e.g. "TAN" for "RA---TAN"). Returns `None` when the CTYPE is
/// shorter than 8 characters or has no `-` at position 4.
fn projection_suffix(ctype: &str) -> Option<&str> {
    if ctype.len() < 8 {
        return None;
    }
    if ctype.get(4..5) != Some("-") {
        return None;
    }
    ctype.get(5..8)
}

/// Replace the 3-letter projection suffix in `cards[key]` with `new_prj`.
/// No-op if the card is missing or its value isn't an 8-char CTYPE.
fn replace_projection_suffix(cards: &mut CardList, key: &str, new_prj: &str) {
    let Some(ctype) = cards.get_string(key) else {
        return;
    };
    let ctype = ctype.trim_end();
    if ctype.len() < 8 {
        return;
    }
    let mut new_ctype = ctype[..5].to_string();
    new_ctype.push_str(new_prj);
    let comment = cards
        .find(key)
        .and_then(|c| c.comment.clone())
        .unwrap_or_default();
    cards.set_string(key, &new_ctype, &comment);
}

/// Translation #9 helper: DATE-OBS → MJD-OBS (fitschan.c:31953-31975).
///
/// DATE-OBS is read unconditionally, and only then is MJD-OBS consulted: a
/// header carrying both keeps its MJD-OBS, but its DATE-OBS is consumed either
/// way. MJD-OBS is read here purely as a test for its presence, so it is *not*
/// consumed — `WcsFcRead`'s own MJD-OBS branch deliberately leaves the card
/// unmarked so it survives a read, and whether it does must not depend on
/// whether DATE-OBS happens to sit alongside it.
///
/// The DATE-OBS card is left in the working list rather than deleted; MJD-OBS
/// takes priority in `read_time_keywords`, so the translated value is the one
/// that reaches the store.
fn translate_date_obs(cards: &mut CardList) {
    let Some(date) = cards.get_string_marked("DATE-OBS") else {
        return;
    };
    if cards.get_float("MJD-OBS").is_some() {
        return;
    }
    let Some(mjd) = crate::fitschan::wcs_write::date_str_to_mjd(&date) else {
        return;
    };
    cards.set_float("MJD-OBS", mjd, "Date of observation");
}

/// Translations 7, 8, 10 (fitschan.c:31709-31762). Three steps that
/// run in sequence on the primary plane:
///
///  1. EPOCH (float) → EQUINOX (float) when EQUINOX is absent. A
///     value of 0.0 is treated as 1950.0 (mirrors C:31585-31592).
///
///  2. String-valued EQUINOX with a 'B' or 'J' prefix is parsed,
///     converted to Julian via palEpj(palEpb2d(...)) when Besselian,
///     and stored as a float. C does this *after* the EPOCH branch
///     so a string EQUINOX wins over an EPOCH value.
///
///  3. EQUINOX = 0.0 (float) is replaced with 1950.0 (mirrors
///     C:31618-31625).
fn translate_epoch_equinox(cards: &mut CardList) {
    // Step 1: EPOCH → EQUINOX (when EQUINOX absent).
    if let Some(epoch) = cards.get_float("EPOCH") {
        let comment = cards
            .find("EPOCH")
            .and_then(|c| c.comment.clone())
            .unwrap_or_else(|| "Reference equinox".to_string());
        cards.delete_consumed("EPOCH");
        let value = if epoch == 0.0 { 1950.0 } else { epoch };
        if cards.find("EQUINOX").is_none() {
            cards.set_float("EQUINOX", value, &comment);
        }
        // Else: EQUINOX wins; EPOCH already consumed by delete above.
    }

    // Step 2: String EQUINOX 'B...' or 'J...' → numeric Julian. C reads
    // EQUINOX with `GetValue2`, which consumes the source cards.
    if let Some(s) = cards.get_string_marked("EQUINOX") {
        let s = s.trim();
        let prefix = s.chars().next().map(|c| c.to_ascii_uppercase());
        if matches!(prefix, Some('B') | Some('J')) {
            let bj = prefix.unwrap();
            if let Ok(year) = s[1..].trim().parse::<f64>() {
                let julian = if bj == 'B' {
                    crate::pal::epj(crate::pal::epb2d(year))
                } else {
                    year
                };
                let comment = cards
                    .find("EQUINOX")
                    .and_then(|c| c.comment.clone())
                    .unwrap_or_else(|| "Reference equinox".to_string());
                cards.delete("EQUINOX");
                cards.set_float("EQUINOX", julian, &comment);
            }
        }
    }

    // Step 3: EQUINOX = 0 → 1950.
    if let Some(0.0) = cards.get_float_marked("EQUINOX") {
        let comment = cards
            .find("EQUINOX")
            .and_then(|c| c.comment.clone())
            .unwrap_or_else(|| "Reference equinox".to_string());
        cards.delete("EQUINOX");
        cards.set_float("EQUINOX", 1950.0, &comment);
    }
}

/// Translation #6 helper: rewrite the names FITS-PC gives to the keywords of
/// an alternate description, `C{m}{VAL,PIX,YPE,NIT,ELT}{i}`, to the standard
/// `{CRVAL,CRPIX,CTYPE,CUNIT,CDELT}{i}{S}`. The value replaces any that the
/// standard keyword has. Mirrors fitschan.c:35344-35478.
///
/// An encoding that does not have these names, for which `pc_names` is
/// `false`, uses up the cards but takes only the values of CmELTi.
///
/// The version S is `A` for the lowest `m` in use, which is found for each
/// keyword separately, `B` for the next, and so on.
///
/// A CmELTi of zero is replaced by a hundredth of the CRVAL of the axis, or
/// 1.0 if that is zero, since the axis is redundant and its scale does not
/// matter. The PC matrix of the version is copied from any `PCjjjiii` cards.
///
/// # Errors
///
/// If one of the CmELTi keywords is missing, or its value is not a number.
fn translate_cnxxx(cards: &mut CardList, pc_names: bool) -> AstResult<()> {
    let versions = |lo: i32, hi: i32| (lo..=hi).zip('A'..='Z');
    for (kind, standard, string) in [
        ("VAL", "CRVAL", false),
        ("PIX", "CRPIX", false),
        ("YPE", "CTYPE", true),
        ("NIT", "CUNIT", true),
    ] {
        let (n, lo, hi) = cards.key_fields(&format!("C%1d{kind}%d"), 2);
        if n == 0 {
            continue;
        }
        for (m, alt) in versions(lo[0], hi[0]) {
            for i in lo[1]..=hi[1] {
                let from = format!("C{m}{kind}{i}");
                let to = format!("{standard}{i}{alt}");
                rename_keyword(cards, &from, &to, string, pc_names);
            }
        }
    }

    let (n, lo, hi) = cards.key_fields("C%1dELT%d", 2);
    if n == 0 {
        return Ok(());
    }
    let naxis = hi[1];
    for (m, alt) in versions(lo[0], hi[0]) {
        for j in 1..=naxis {
            let key = format!("C{m}ELT{j}");
            let mut cdelt = required_float(cards, &key)?;
            cards.delete_consumed(&key);
            if cdelt == 0.0 {
                cdelt = 0.01 * required_float(cards, &format!("CRVAL{j}{alt}"))?;
                if cdelt == 0.0 {
                    cdelt = 1.0;
                }
            }
            cards.set_float(&format!("CDELT{j}{alt}"), cdelt, "Pixel scale");
        }
        for j in 1..=naxis {
            for i in 1..=naxis {
                // Absent elements take the unit-matrix default. Every version
                // reads the same cards, so they are marked as used and not
                // deleted.
                let value = cards
                    .get_float_marked(&format!("PC{j:03}{i:03}"))
                    .unwrap_or(f64::from(i == j));
                cards.set_float(&format!("PC{j}_{i}{alt}"), value, "PC matrix element");
            }
        }
    }
    Ok(())
}

/// The floating point value of a keyword that must have one.
// C: GetValue with `report` set.
fn required_float(cards: &CardList, keyword: &str) -> AstResult<f64> {
    cards.get_float(keyword).ok_or_else(|| {
        if cards.find(keyword).is_some() {
            AstError::new_tracked(
                ErrorCode::Ftcnv,
                format!("Cannot convert FITS keyword '{keyword}' to floating point."),
            )
        } else {
            AstError::new_tracked(
                ErrorCode::Bdfts,
                format!("Unable to find a value for FITS keyword \"{keyword}\"."),
            )
        }
    })
}

/// Translation #5 helper: PROJPi → PV<axlat>_i. Mirrors
/// fitschan.c:31515-31631. Primary plane only.
fn translate_projp(cards: &mut CardList, encoding: Encoding) {
    // Need celestial axes (specifically the latitude axis) to know
    // where to write PV cards.
    let Some((axlon, axlat)) = celestial_axes(cards, ' ') else {
        return;
    };
    // Determine which PROJP indices are present.
    let mut projp_indices: Vec<usize> = Vec::new();
    for i in 0..=9 {
        if cards.find(&format!("PROJP{i}")).is_some() {
            projp_indices.push(i);
        }
    }
    if projp_indices.is_empty() {
        return;
    }
    // Decide whether to use PROJP. Default: yes. C's
    // disagreement-detection at fitschan.c:31519-31548: if any PV
    // values exist anywhere in the chan, default to using them — but
    // re-enable PROJP when PV{axlon}_{0..2} indicate the user's PV
    // set is incomplete.
    let any_pv = (1..=9).any(|i| (0..=9).any(|m| cards.find(&format!("PV{i}_{m}")).is_some()));
    let mut use_projp = true;
    if any_pv {
        use_projp = false;
        let pv_lon_0 = cards.find(&format!("PV{axlon}_0")).is_some();
        let pv_lon_1 = cards.find(&format!("PV{axlon}_1")).is_some();
        let pv_lon_2 = cards.find(&format!("PV{axlon}_2")).is_some();
        if pv_lon_1 || pv_lon_2 {
            // PV present but PV0 missing → use PROJP.
            if !pv_lon_0 {
                use_projp = true;
            }
        } else if pv_lon_0 {
            // Only PV0 present → use PROJP.
            use_projp = true;
        }
    }
    if !use_projp {
        // C's PROJP block (fitschan.c:31578-31631) is only entered at
        // all when `use_projp` is true; when it's false the PROJP
        // cards are simply left alone.
        return;
    }
    for i in projp_indices {
        let from = format!("PROJP{i}");
        // C reads PROJP with `GetValue2(ret, this, ...)`
        // (fitschan.c:31622-31623), which marks the card as used
        // only when the value comes from `this` (the source
        // FitsChan) — see the GetValue2 contract at
        // fitschan.c:18456-18458. `ret` never holds a PROJP value at
        // this point, so every hit here is a `this` hit and gets
        // marked, but the card itself is never deleted.
        let Some(value) = cards.get_float_marked(&from) else {
            continue;
        };
        let comment = cards
            .find(&from)
            .and_then(|c| c.comment.clone())
            .unwrap_or_default();
        // C writes the PV equivalent only for the two encodings that
        // read PROJP in the first place (fitschan.c:31624-31625).
        if matches!(encoding, Encoding::FitsPc | Encoding::FitsIraf) {
            cards.set_float(&format!("PV{axlat}_{i}"), value, &comment);
        }
    }
}

/// Count the cards whose keyword matches `template`, and return the highest
/// value taken by each of the template's integer (`%d`) fields.
///
/// Port of C `astKeyFields` (fitschan.c:14473). The whole card list is
/// searched irrespective of the current-card position; `ubnd[i]` is the maximum
/// value seen for the i'th `%d` field, or `-1` when nothing matched. C also
/// returns lower bounds, which no `SpecTrans` caller reads.
fn key_fields(cards: &CardList, template: &str, nfld: usize) -> (usize, Vec<i32>) {
    let mut nmatch = 0;
    let mut ubnd = vec![-1i32; nfld];
    for card in cards.iter() {
        if let Some(fields) = match_keyword(&card.keyword, template, nfld) {
            nmatch += 1;
            for (u, f) in ubnd.iter_mut().zip(fields) {
                *u = (*u).max(f);
            }
        }
    }
    (nmatch, ubnd)
}

/// Version-suffixed form of a template or keyword root: unchanged for the
/// primary plane (`s == ' '`), otherwise with `s` appended.
fn versioned(root: &str, s: char) -> String {
    if s == ' ' {
        root.to_string()
    } else {
        format!("{root}{s}")
    }
}

/// The version character as a keyword suffix: empty for the primary plane.
fn suffix(s: char) -> String {
    if s == ' ' {
        String::new()
    } else {
        s.to_string()
    }
}

/// The family of translations that produce `PCi_j` keywords, run once per
/// coordinate version. Mirrors the whole `if( !gotpcij )` block at
/// fitschan.c:31392-31574.
///
/// A single gate covers all four sources, in C's precedence order: the legacy
/// 6-digit `CDjjjiii` matrix, `CDj_i`, the 6-digit `PCjjjiii` matrix, and
/// `CROTAi`. The gate opens only when the header carries no `PCi_j` keyword for
/// this version, and each source that emits a matrix closes it against the
/// remaining ones — so, for example, a header with both `CDj_i` and `CROTAi`
/// takes its rotation from the CD matrix and leaves the CROTA cards untouched.
fn translate_pc_family(cards: &mut CardList, s: char, encoding: Encoding) -> AstResult<()> {
    if key_fields(cards, &versioned("PC%d_%d", s), 0).0 > 0 {
        return Ok(());
    }
    let mut gotpcij = false;

    // CDjjjiii (fitschan.c:31429-31465). Primary plane only, and FITS-IRAF
    // only: that is the sole encoding which translates the legacy matrix into
    // PCj_i, so under any other encoding the scan is skipped entirely and the
    // cards stay unread — and therefore still reach the output.
    if encoding == Encoding::FitsIraf && s == ' ' {
        let (nmatch, ubnd) = key_fields(cards, "CD%3d%3d", 1);
        if nmatch > 0 {
            let naxis = ubnd[0].max(0) as usize;
            for j in 1..=naxis {
                for i in 1..=naxis {
                    let key = format!("CD{j:03}{i:03}");
                    let Some(dval) = cards.get_float(&key) else {
                        continue;
                    };
                    cards.delete_consumed(&key);
                    cards.set_float(&format!("PC{j}_{i}"), dval, "PC matrix element");
                    // The CD matrix carries the pixel scale, so CDELT reverts
                    // to its default of 1.0.
                    cards.set_float(&format!("CDELT{j}{}", suffix(s)), 1.0, "Pixel scale");
                    gotpcij = true;
                }
            }
        }
    }

    // CDj_i (fitschan.c:31432-31479). Each row is normalized to a unit vector,
    // its length becoming that row's CDELT so the pixel scale stays meaningful.
    if !gotpcij {
        let (nmatch, ubnd) = key_fields(cards, &versioned("CD%d_%d", s), 2);
        if nmatch > 0 {
            let naxis = ubnd[0].max(ubnd[1]).max(0) as usize;
            for j in 1..=naxis {
                // Row-vector length, signed by the diagonal element so the
                // diagonal PC element comes out positive.
                let mut rowsum2 = 0.0;
                let mut diag = 1.0;
                for i in 1..=naxis {
                    if let Some(dval) = cards.get_float(&versioned(&format!("CD{j}_{i}"), s)) {
                        rowsum2 += dval * dval;
                        if i == j {
                            diag = if dval >= 0.0 { 1.0 } else { -1.0 };
                        }
                    }
                }
                let cdelti = crate::math::sqrt(rowsum2) * diag;
                cards.set_float(&versioned(&format!("CDELT{j}"), s), cdelti, "Pixel scale");
                for i in 1..=naxis {
                    // Every CD element defaults to zero, diagonal included.
                    let key = versioned(&format!("CD{j}_{i}"), s);
                    let mut dval = cards.get_float(&key).unwrap_or(0.0);
                    cards.delete_consumed(&key);
                    if cdelti != 0.0 {
                        dval /= cdelti;
                    }
                    cards.set_float(
                        &versioned(&format!("PC{j}_{i}"), s),
                        dval,
                        "PC matrix element",
                    );
                    gotpcij = true;
                }
            }
        }
    }

    // PCjjjiii and CROTAi (fitschan.c:31482-31573). Both need CDELT keywords:
    // the 6-digit rename because the matrix alone carries no scale, and the
    // CROTA derivation because it works from the CDELT ratio.
    if gotpcij {
        return Ok(());
    }
    let (nmatch, ubnd) = key_fields(cards, &versioned("CDELT%d", s), 1);
    if nmatch == 0 {
        return Ok(());
    }
    let naxis = ubnd[0].max(0) as usize;

    // C reads CROTA on the longitude axis first, then the latitude axis, so
    // latitude wins when both are present. Both are read either way, which
    // consumes them so neither reaches the output.
    let axes = celestial_axes(cards, s);
    let mut crota = None;
    if let Some((axlon, axlat)) = axes {
        for ax in [axlon, axlat] {
            let key = versioned(&format!("CROTA{ax}"), s);
            if let Some(v) = cards.get_float(&key) {
                crota = Some(v);
                cards.delete_consumed(&key);
            }
        }
    }

    // 6-digit PCjjjiii → PCj_i. Primary plane only; absent elements take the
    // unit-matrix default rather than being skipped.
    if s == ' ' && key_fields(cards, "PC%3d%3d", 0).0 > 0 {
        for j in 1..=naxis {
            for i in 1..=naxis {
                // The alternate descriptions of a FITS-PC header read the same
                // cards, so they are not deleted.
                let dval = cards
                    .get_float_marked(&format!("PC{j:03}{i:03}"))
                    .unwrap_or(f64::from(i == j));
                cards.set_float(&format!("PC{j}_{i}"), dval, "PC matrix element");
            }
        }
        return Ok(());
    }

    // CROTA → PCi_j, for the primary description only. C reads the CDELT of
    // the latitude axis and then the longitude axis, each of which must be
    // there (`GetValue2` with `report` set, fitschan.c:32561-32566).
    let (' ', Some((axlon, axlat)), Some(crota)) = (s, axes, crota) else {
        return Ok(());
    };
    let cdelt = |ax: usize| {
        let key = format!("CDELT{ax}");
        cards.get_float(&key).ok_or_else(|| {
            AstError::new(
                ErrorCode::Bdfts,
                format!("astRead(FitsChan): Unable to find a value for FITS keyword \"{key}\"."),
            )
        })
    };
    let cdeltj = cdelt(axlat)?;
    let cdelti = cdelt(axlon)?;
    let cosrota = crate::math::cos(crota.to_radians());
    let sinrota = crate::math::sin(crota.to_radians());
    let lambda =
        (cdeltj * card_factor(cards, axlat, ' ')) / (cdelti * card_factor(cards, axlon, ' '));
    // Diagonal: cos(crota) on the celestial axes, 1.0 elsewhere.
    for i in 1..=naxis {
        let dval = if i == axlon || i == axlat {
            cosrota
        } else {
            1.0
        };
        cards.set_float(
            &versioned(&format!("PC{i}_{i}"), s),
            dval,
            "PC matrix element",
        );
    }
    cards.set_float(
        &versioned(&format!("PC{axlat}_{axlon}"), s),
        sinrota / lambda,
        "PC matrix element",
    );
    cards.set_float(
        &versioned(&format!("PC{axlon}_{axlat}"), s),
        -sinrota * lambda,
        "PC matrix element",
    );
    Ok(())
}

/// Give the value of the keyword `from`, as text if `string` is set or else as
/// a floating point number, to the standard keyword `to`, and use up the cards
/// for `from`.
///
/// The value replaces any that `to` has. Nothing is changed if there is no
/// `from` card, or if its value cannot be converted. If `apply` is `false` the
/// cards for `from` are used up, but `to` is not changed.
///
/// Returns `true` if `to` was given a value.
// C: SpecTrans puts the value in a second FitsChan, whose cards WcsToStore
// reads after those of the header, so that they have precedence.
fn rename_keyword(cards: &mut CardList, from: &str, to: &str, string: bool, apply: bool) -> bool {
    let comment = cards
        .find(from)
        .and_then(|c| c.comment.clone())
        .unwrap_or_default();
    let found = if string {
        let value = cards.get_string(from);
        if let (Some(value), true) = (&value, apply) {
            cards.set_string(to, value, &comment);
        }
        value.is_some()
    } else {
        let value = cards.get_float(from);
        if let (Some(value), true) = (value, apply) {
            cards.set_float(to, value, &comment);
        }
        value.is_some()
    };
    if found {
        cards.delete_consumed(from);
    }
    found && apply
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_trans_is_a_no_op_when_all_keywords_are_already_standard() {
        let mut cards = CardList::from_header(
            "CRVAL1  =                180.0\n\
             CRVAL2  =                 45.0\n\
             CTYPE1  = 'RA---TAN'\n\
             CTYPE2  = 'DEC--TAN'\n\
             RADESYS = 'FK5     '\n\
             EQUINOX =               2000.0\n\
             END",
        )
        .unwrap();
        let before = cards.iter().count();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsWcs,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        let after = cards.iter().count();
        assert_eq!(before, after);
        assert_eq!(cards.get_string("RADESYS"), Some("FK5     ".to_string()));
    }

    #[test]
    fn zero_cdelt_uses_a_millionth_of_crval() {
        let mut cards = CardList::from_header(
            "CTYPE1  = 'WAVE    '\n\
             CTYPE2  = 'RA---TAN'\n\
             CTYPE3  = 'DEC--TAN'\n\
             CDELT1  =            1.000E-10\n\
             CDELT2  =                  0.0\n\
             CDELT3  =                  0.0\n\
             CDELT4  =                  0.0\n\
             CDELT5  =                  0.0\n\
             CDELT6  =                  0.0\n\
             CRVAL2  =                180.0\n\
             CRVAL3  =                -45.0\n\
             CRVAL5  = 'abc     '\n\
             CRVAL6  =             1.0E-320\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsWcs,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        // A non-zero CDELT is untouched. A zero one becomes a millionth of
        // the CRVAL of its axis, keeping its sign, or 1.0 when that is zero:
        // CRVAL absent (4), not a number (5), or so small that a millionth
        // of it underflows (6).
        assert_eq!(cards.get_float("CDELT1"), Some(1.0e-10));
        assert_eq!(cards.get_float("CDELT2"), Some(1.0e-6 * 180.0));
        assert_eq!(cards.get_float("CDELT3"), Some(1.0e-6 * -45.0));
        assert_eq!(cards.get_float("CDELT4"), Some(1.0));
        assert_eq!(cards.get_float("CDELT5"), Some(1.0));
        assert_eq!(cards.get_float("CDELT6"), Some(1.0));
    }

    #[test]
    fn crval_string_counts_only_when_wholly_numeric() {
        let mut cards = CardList::from_header(
            "CDELT1  =                  0.0\n\
             CDELT2  =                  0.0\n\
             CRVAL1  = '12.5    '\n\
             CRVAL2  = '12.5abc '\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsWcs,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        // A string that is a number converts; one with trailing text is not
        // a number, so CRVAL2 counts as zero, as it does in the projection.
        assert_eq!(cards.get_float("CDELT1"), Some(1.0e-6 * 12.5));
        assert_eq!(cards.get_float("CDELT2"), Some(1.0));
    }

    #[test]
    fn missing_or_non_numeric_cdelt_is_not_replaced() {
        let mut cards = CardList::from_header(
            "CDELT2  =                  0.0\n\
             CDELT3  = 'x       '\n\
             CRVAL2  =                 10.0\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsWcs,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert!(cards.find("CDELT1").is_none());
        assert_eq!(cards.get_float("CDELT2"), Some(1.0e-6 * 10.0));
        assert_eq!(cards.get_string("CDELT3"), Some("x       ".to_string()));
    }

    #[test]
    fn zero_cdelt_handles_alternate_versions() {
        let mut cards = CardList::from_header(
            "CDELT1A =                  0.0\n\
             CDELT2A =                  2.5\n\
             CRVAL1  =                  7.0\n\
             CRVAL1A =                2.0E6\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsWcs,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        // The replacement comes from the CRVAL of the same version.
        assert_eq!(cards.get_float("CDELT1A"), Some(1.0e-6 * 2.0e6));
        assert_eq!(cards.get_float("CDELT2A"), Some(2.5));
    }

    #[test]
    fn rename_keyword_moves_value_and_comment_to_new_name() {
        let mut cards =
            CardList::from_header("RADECSYS= 'FK5     '           / Reference frame\nEND").unwrap();
        assert!(rename_keyword(
            &mut cards, "RADECSYS", "RADESYS", true, true
        ));
        assert!(cards.find("RADECSYS").is_none());
        assert_eq!(cards.get_string("RADESYS"), Some("FK5     ".to_string()));
    }

    #[test]
    fn rename_keyword_no_op_when_source_absent() {
        let mut cards = CardList::from_header("END").unwrap();
        assert!(!rename_keyword(
            &mut cards, "RADECSYS", "RADESYS", true, true
        ));
        assert!(cards.find("RADECSYS").is_none());
        assert!(cards.find("RADESYS").is_none());
    }

    #[test]
    fn rename_keyword_replaces_a_value_that_is_already_present() {
        let mut cards = CardList::from_header(
            "RADECSYS= 'FK4     '           / Old\n\
             RADESYS = 'FK5     '           / New\n\
             END",
        )
        .unwrap();
        assert!(rename_keyword(
            &mut cards, "RADECSYS", "RADESYS", true, true
        ));
        assert!(cards.find("RADECSYS").is_none());
        assert_eq!(cards.get_string("RADESYS"), Some("FK4     ".to_string()));
    }

    #[test]
    fn translates_radecsys_to_radesys() {
        let mut cards =
            CardList::from_header("RADECSYS= 'FK5     '           / Old-style frame\nEND").unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert!(cards.find("RADECSYS").is_none());
        assert_eq!(cards.get_string("RADESYS"), Some("FK5     ".to_string()));
    }

    #[test]
    fn radecsys_replaces_radesys_when_both_are_present() {
        let mut cards =
            CardList::from_header("RADECSYS= 'FK4     '\nRADESYS = 'FK5     '\nEND").unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(cards.get_string("RADESYS"), Some("FK4     ".to_string()));
    }

    #[test]
    fn translates_longpole_to_lonpole() {
        let mut cards =
            CardList::from_header("LONGPOLE=                180.0 / Old name\nEND").unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert!(cards.find("LONGPOLE").is_none());
        assert_eq!(cards.get_float("LONPOLE"), Some(180.0));
    }

    #[test]
    fn translates_cdjjjiii_to_pc_with_unit_cdelt_for_fits_iraf() {
        let mut cards = CardList::from_header(
            "CD001001=                 -2.0\n\
             CD001002=                  0.0\n\
             CD002001=                  0.0\n\
             CD002002=                  3.0\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsIraf,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert!(cards.find("CD001001").is_none());
        assert_eq!(cards.get_float("PC1_1"), Some(-2.0));
        assert_eq!(cards.get_float("PC2_2"), Some(3.0));
        // CDELT is forced to 1.0 for every row that had a CDjjjiii.
        assert_eq!(cards.get_float("CDELT1"), Some(1.0));
        assert_eq!(cards.get_float("CDELT2"), Some(1.0));
    }

    #[test]
    fn cdjjjiii_survives_an_encoding_that_does_not_translate_it() {
        // Only FITS-IRAF turns CDjjjiii into a PC matrix, and the scan sits
        // inside that encoding test (fitschan.c:31436), so under any other
        // encoding the cards are neither read nor consumed and stay available
        // to the output rather than having their rotation silently dropped.
        let mut cards = CardList::from_header(
            "CD001001=                  1.0\n\
             CD002002=                  1.0\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert!(cards.find("CD001001").is_some());
        assert!(cards.find("CD002002").is_some());
        assert!(cards.find("PC1_1").is_none());
    }

    #[test]
    fn cdjjjiii_translated_and_consumed_under_fits_iraf() {
        // The positive control for the case above: FITS-IRAF is the encoding
        // that uses the values, so there the cards are read, translated into a
        // PC matrix, and consumed.
        let mut cards = CardList::from_header(
            "CD001001=                  1.0\n\
             CD002002=                  1.0\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsIraf,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert!(cards.find("CD001001").is_none());
        assert!(cards.find("CD002002").is_none());
        assert_eq!(cards.get_float("PC1_1"), Some(1.0));
        assert_eq!(cards.get_float("PC2_2"), Some(1.0));
    }

    #[test]
    fn translates_crota_to_pc_matrix() {
        // CROTA2 = 30°, CDELT2/CDELT1 = -1.0 → lambda = -1.
        let mut cards = CardList::from_header(
            "CTYPE1  = 'RA---TAN'\n\
             CTYPE2  = 'DEC--TAN'\n\
             CRPIX1  =                  0.0\n\
             CRPIX2  =                  0.0\n\
             CRVAL1  =                  0.0\n\
             CRVAL2  =                  0.0\n\
             CDELT1  =                 -1.0\n\
             CDELT2  =                  1.0\n\
             CROTA2  =                 30.0\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert!(cards.find("CROTA2").is_none());
        let cos30 = crate::math::cos(30.0_f64.to_radians());
        assert!((cards.get_float("PC1_1").unwrap() - cos30).abs() < 1e-10);
        assert!((cards.get_float("PC2_2").unwrap() - cos30).abs() < 1e-10);
        // CDELT preserved.
        assert_eq!(cards.get_float("CDELT1"), Some(-1.0));
        assert_eq!(cards.get_float("CDELT2"), Some(1.0));
    }

    #[test]
    fn crota_survives_when_pc_already_present() {
        // The CROTA reads live inside the `!gotpcij` gate, so an existing PC
        // matrix means CROTA is never looked at — and an unread card is an
        // unconsumed one, which reaches the output.
        let mut cards = CardList::from_header(
            "CTYPE1  = 'RA---TAN'\n\
             CTYPE2  = 'DEC--TAN'\n\
             CDELT1  =                  1.0\n\
             CDELT2  =                  1.0\n\
             PC1_1   =                  1.0\n\
             PC2_2   =                  1.0\n\
             CROTA2  =                 30.0\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(cards.get_float("CROTA2"), Some(30.0));
        // PC values were not overwritten.
        assert_eq!(cards.get_float("PC1_1"), Some(1.0));
    }

    #[test]
    fn crota_suppressed_by_pc_on_a_non_celestial_axis() {
        // The gate is `astKeyFields( this, "PC%d_%d", ... )` — a template sweep
        // over every card, so a PC keyword naming only the spectral axis still
        // suppresses the CROTA translation, leaving the CROTA card in place.
        let mut cards = CardList::from_header(
            "CTYPE1  = 'RA---TAN'\n\
             CTYPE2  = 'DEC--TAN'\n\
             CTYPE3  = 'FREQ'\n\
             CDELT1  =                 -1.0\n\
             CDELT2  =                  1.0\n\
             CDELT3  =                  1.0\n\
             PC3_3   =                  1.0\n\
             CROTA2  =                 30.0\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(cards.get_float("CROTA2"), Some(30.0));
        assert!(cards.find("PC1_1").is_none());
        assert!(cards.find("PC1_2").is_none());
        assert!(cards.find("PC2_1").is_none());
        assert!(cards.find("PC2_2").is_none());
        assert_eq!(cards.get_float("PC3_3"), Some(1.0));
    }

    #[test]
    fn translates_projp_to_pv_on_latitude_axis() {
        let mut cards = CardList::from_header(
            "CTYPE1  = 'RA---ZPN'\n\
             CTYPE2  = 'DEC--ZPN'\n\
             PROJP0  =                  0.0\n\
             PROJP1  =                  1.0\n\
             PROJP2  =                 -0.4\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        // C reads PROJP with `GetValue2(ret, this, ...)` (fitschan.c:
        // 31493-31494), which marks the source card used but never
        // deletes it (fitschan.c:18456-18458) — the card list itself
        // is untouched here; only the read pipeline's later
        // `fix_used(promote, remove)` pass (for a NATIVE-encoding
        // read) would actually strip it from output.
        assert!(cards.find("PROJP0").is_some());
        assert!(cards.find("PROJP1").is_some());
        assert_eq!(cards.get_float("PV2_0"), Some(0.0));
        assert_eq!(cards.get_float("PV2_1"), Some(1.0));
        assert_eq!(cards.get_float("PV2_2"), Some(-0.4));
    }

    #[test]
    fn projp_skipped_when_consistent_pv_set_present() {
        // PV0+PV1+PV2 all set on lon → C trusts PV, PROJP left alone
        // (fitschan.c:31578-31631 is never entered for this plane).
        let mut cards = CardList::from_header(
            "CTYPE1  = 'RA---ZPN'\n\
             CTYPE2  = 'DEC--ZPN'\n\
             PROJP0  =                999.0\n\
             PV1_0   =                  0.0\n\
             PV1_1   =                  1.0\n\
             PV1_2   =                 -0.4\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        // PROJP card untouched, no PV2_0 written from it.
        assert!(cards.find("PROJP0").is_some());
        assert!(cards.find("PV2_0").is_none());
    }

    #[test]
    fn projp_used_when_pv_set_is_incomplete() {
        // PV1+PV2 set but PV0 missing → C says PV is incomplete,
        // falls back to PROJP for the parameter set.
        let mut cards = CardList::from_header(
            "CTYPE1  = 'RA---ZPN'\n\
             CTYPE2  = 'DEC--ZPN'\n\
             PROJP0  =                  0.0\n\
             PV1_1   =                  1.0\n\
             PV1_2   =                 -0.4\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        // PROJP0 consumed and rewritten as PV2_0.
        assert_eq!(cards.get_float("PV2_0"), Some(0.0));
    }

    #[test]
    fn translates_cnxxx_to_alt_letter_form_for_fits_pc() {
        let mut cards = CardList::from_header(
            "C1YPE1  = 'GLON-TAN'\n\
             C1YPE2  = 'GLAT-TAN'\n\
             C1VAL1  =              101.255\n\
             C1VAL2  =               16.177\n\
             C1PIX1  =                 50.5\n\
             C1PIX2  =                 50.5\n\
             C1ELT1  =                -0.01\n\
             C1ELT2  =                 0.01\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert!(cards.find("C1YPE1").is_none());
        assert!(cards.find("C1ELT1").is_none());
        assert_eq!(cards.get_string("CTYPE1A"), Some("GLON-TAN".to_string()));
        assert_eq!(cards.get_string("CTYPE2A"), Some("GLAT-TAN".to_string()));
        assert_eq!(cards.get_float("CRVAL1A"), Some(101.255));
        assert_eq!(cards.get_float("CRPIX1A"), Some(50.5));
        assert_eq!(cards.get_float("CDELT1A"), Some(-0.01));
        // Default-identity PC matrix for an alt CDELT block (no
        // PCjjjiii present in input, so diagonals = 1, off-diags = 0).
        assert_eq!(cards.get_float("PC1_1A"), Some(1.0));
        assert_eq!(cards.get_float("PC1_2A"), Some(0.0));
        assert_eq!(cards.get_float("PC2_2A"), Some(1.0));
    }

    /// Translate `header`, and return the cards.
    fn translated(header: &str, encoding: Encoding) -> CardList {
        let mut cards = CardList::from_header(header).unwrap();
        spec_trans_inplace(
            &mut cards,
            encoding,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        cards
    }

    #[test]
    fn the_names_of_fits_pc_are_used_up_but_not_applied_by_other_encodings() {
        let header = "RADECSYS= 'FK4'\nLONGPOLE= 170.0\nC1YPE1  = 'GLON-TAN'\nEND";
        let cards = translated(header, Encoding::FitsWcs);
        for name in ["RADECSYS", "LONGPOLE", "C1YPE1"] {
            assert!(cards.find(name).is_none(), "{name}");
        }
        for name in ["RADESYS", "LONPOLE", "CTYPE1A"] {
            assert!(cards.find(name).is_none(), "{name}");
        }
        assert_eq!(
            cards.take_consumed_names(),
            ["RADECSYS", "LONGPOLE", "C1YPE1"]
        );
    }

    #[test]
    fn the_names_of_fits_pc_replace_the_standard_ones() {
        let header = "C1VAL1  = 30.0\nCRVAL1A = 100.0\nLONPOLE = 180.0\nLONGPOLE= 170.0\nEND";
        let cards = translated(header, Encoding::FitsPc);
        assert_eq!(cards.get_float("CRVAL1A"), Some(30.0));
        assert_eq!(cards.get_float("LONPOLE"), Some(170.0));
    }

    #[test]
    fn every_description_of_a_fits_pc_header_has_its_matrix() {
        let header = "CDELT1  = -0.1\nCDELT2  = 0.1\n\
             PC001001= 0.8\nPC001002= -0.6\nPC002001= 0.6\nPC002002= 0.8\n\
             C2ELT1  = -0.2\nC2ELT2  = 0.2\nC3ELT1  = -0.3\nC3ELT2  = 0.3\nEND";
        let cards = translated(header, Encoding::FitsPc);
        for s in ["", "A", "B"] {
            for (key, value) in [("1_1", 0.8), ("1_2", -0.6), ("2_1", 0.6), ("2_2", 0.8)] {
                let key = format!("PC{key}{s}");
                assert_eq!(cards.get_float(&key), Some(value), "{key}");
            }
        }
        // The first number in use is that of version A.
        assert_eq!(cards.get_float("CDELT1A"), Some(-0.2));
        assert_eq!(cards.get_float("CDELT1B"), Some(-0.3));
    }

    #[test]
    fn a_fits_pc_description_needs_the_scale_of_every_axis() {
        let mut cards = CardList::from_header("C1ELT2  = 0.2\nEND").unwrap();
        let error = spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap_err();
        assert_eq!(error.code(), ErrorCode::Bdfts);
    }

    #[test]
    fn cnxxx_zero_cdelt_falls_back_to_crval_or_one() {
        // CmELTi = 0 should be replaced by 0.01 * CRVAL or 1.0
        // (mirrors C:31543-31548).
        let mut cards = CardList::from_header(
            "C1YPE1  = 'GLON-TAN'\n\
             C1VAL1  =                100.0\n\
             C1ELT1  =                  0.0\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(cards.get_float("CDELT1A"), Some(1.0));
    }

    #[test]
    fn translates_epoch_to_equinox() {
        let mut cards = CardList::from_header("EPOCH   =               1995.0\nEND").unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert!(cards.find("EPOCH").is_none());
        assert_eq!(cards.get_float("EQUINOX"), Some(1995.0));
    }

    #[test]
    fn epoch_zero_becomes_b1950_equinox() {
        let mut cards = CardList::from_header("EPOCH   =                  0.0\nEND").unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(cards.get_float("EQUINOX"), Some(1950.0));
    }

    #[test]
    fn epoch_consumed_when_equinox_present() {
        let mut cards = CardList::from_header(
            "EPOCH   =               1995.0\nEQUINOX =               2000.0\nEND",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert!(cards.find("EPOCH").is_none());
        assert_eq!(cards.get_float("EQUINOX"), Some(2000.0));
    }

    #[test]
    fn equinox_zero_becomes_b1950() {
        let mut cards = CardList::from_header("EQUINOX =                  0.0\nEND").unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(cards.get_float("EQUINOX"), Some(1950.0));
    }

    #[test]
    fn translates_equinox_b1995_string_to_julian_number() {
        let mut cards = CardList::from_header("EQUINOX = 'B1995.0'\nEND").unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        let eq = cards.get_float("EQUINOX").unwrap_or(-1.0);
        // B1995 → MJD ≈ 49718.2 → J ≈ 1994.9988 (Besselian and
        // Julian years drift ~1 day per ~70 years between epochs).
        assert!(
            (eq - 1994.9988293).abs() < 1e-4,
            "expected ~1994.9988, got {eq}"
        );
    }

    #[test]
    fn translates_equinox_j2000_string_to_plain_number() {
        let mut cards = CardList::from_header("EQUINOX = 'J2000.0'\nEND").unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(cards.get_float("EQUINOX"), Some(2000.0));
    }

    #[test]
    fn translates_date_obs_to_mjd_obs() {
        let mut cards = CardList::from_header("DATE-OBS= '2000-01-15T12:00:00'\nEND").unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        let mjd = cards.get_float("MJD-OBS").unwrap();
        assert!((mjd - 51558.5).abs() < 1e-6);
        // DATE-OBS stays in the chan; downstream readers ignore it
        // when MJD-OBS is present.
        assert!(cards.find("DATE-OBS").is_some());
    }

    #[test]
    fn date_obs_skipped_when_mjd_obs_present() {
        let mut cards = CardList::from_header(
            "DATE-OBS= '2000-01-15T12:00:00'\nMJD-OBS =              50000.0\nEND",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(cards.get_float("MJD-OBS"), Some(50000.0));
    }

    #[test]
    fn translates_ncp_to_sin_with_pv2_2() {
        let mut cards = CardList::from_header(
            "CTYPE1  = 'RA---NCP'\n\
             CTYPE2  = 'DEC--NCP'\n\
             CRVAL2  =                 30.0\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(cards.get_string("CTYPE1"), Some("RA---SIN".to_string()));
        assert_eq!(cards.get_string("CTYPE2"), Some("DEC--SIN".to_string()));
        let cot30 = 1.0 / crate::math::tan(30.0_f64.to_radians());
        assert!((cards.get_float("PV2_2").unwrap() - cot30).abs() < 1e-10);
        assert_eq!(cards.get_float("PV2_1"), Some(0.0));
    }

    #[test]
    fn translates_gls_to_sfl() {
        let mut cards = CardList::from_header(
            "CTYPE1  = 'RA---GLS'\n\
             CTYPE2  = 'DEC--GLS'\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(cards.get_string("CTYPE1"), Some("RA---SFL".to_string()));
        assert_eq!(cards.get_string("CTYPE2"), Some("DEC--SFL".to_string()));
    }

    #[test]
    fn ncp_at_equator_left_alone() {
        // sin(0) = 0 → C gives up rather than divide by zero. We
        // mirror that: the CTYPE keeps its original NCP form.
        let mut cards = CardList::from_header(
            "CTYPE1  = 'RA---NCP'\n\
             CTYPE2  = 'DEC--NCP'\n\
             CRVAL2  =                  0.0\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(cards.get_string("CTYPE2"), Some("DEC--NCP".to_string()));
    }

    #[test]
    fn early_paper_iii_wave_frq_becomes_wave_f2w() {
        let mut cards = CardList::from_header("CTYPE3  = 'WAVE-FRQ'\nEND").unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(cards.get_string("CTYPE3"), Some("WAVE-F2W".to_string()));
    }

    #[test]
    fn early_paper_iii_velo_vel_redundant_blanks() {
        // VELO with X='V' and P='V' (because VELO maps to V) → blanks.
        let mut cards = CardList::from_header("CTYPE3  = 'VELO-VEL'\nEND").unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        // Trailing-blank padding to 8 chars.
        assert_eq!(cards.get_string("CTYPE3"), Some("VELO    ".to_string()));
    }

    #[test]
    fn translates_sao_co_to_pv_and_tpv() {
        let mut cards = CardList::from_header(
            "CTYPE1  = 'RA---TAN'\n\
             CTYPE2  = 'DEC--TAN'\n\
             CO1_1   =                  0.0\n\
             CO1_2   =                  1.0\n\
             CO1_3   =                  0.0\n\
             CO1_5   =                  0.5\n\
             CO2_1   =                  0.0\n\
             CO2_2   =                  1.0\n\
             CO2_3   =                  0.0\n\
             CO2_5   =                  0.7\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        // CTYPE rewrites: SAO writes TPV, then translation 16 rewrites
        // TPV→TPN before this assertion runs.
        assert_eq!(cards.get_string("CTYPE1"), Some("RA---TPN".to_string()));
        assert_eq!(cards.get_string("CTYPE2"), Some("DEC--TPN".to_string()));
        // PV1_5 = co[0][5] (1-based: CO1_6 — but only CO1_5=0.5 set).
        // PV1_1 = co[0][1] = CO1_2 = 1.0; PV1_2 = co[0][2] = CO1_3 = 0.0.
        assert_eq!(cards.get_float("PV1_1"), Some(1.0));
        assert_eq!(cards.get_float("PV2_2"), Some(1.0));
        // Identity PC + unit CDELT (the SAO polynomial subsumes them).
        assert_eq!(cards.get_float("PC1_1"), Some(1.0));
        assert_eq!(cards.get_float("CDELT1"), Some(1.0));
    }

    #[test]
    fn translates_atf_to_ait() {
        let mut cards = CardList::from_header(
            "CTYPE1  = 'RA---ATF'\n\
             CTYPE2  = 'DEC--ATF'\n\
             CTYPE3  = 'FREQ    '\n\
             CRVAL3  =                  0.0\n\
             CDELT3  =                1.0E4\n\
             CRPIX3  =                  1.0\n\
             RESTFREQ=               1.42E9\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsClass,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(cards.get_string("CTYPE1"), Some("RA---AIT".to_string()));
        assert_eq!(cards.get_string("CTYPE2"), Some("DEC--AIT".to_string()));
    }

    #[test]
    fn translates_qv_to_pv_and_tan_to_tpn() {
        let mut cards = CardList::from_header(
            "CTYPE1  = 'RA---TAN'\n\
             CTYPE2  = 'DEC--TAN'\n\
             QV2_1   =                  0.5\n\
             QV2_2   =                  0.7\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(cards.get_string("CTYPE1"), Some("RA---TPN".to_string()));
        assert_eq!(cards.get_string("CTYPE2"), Some("DEC--TPN".to_string()));
        assert_eq!(cards.get_float("PV2_1"), Some(0.5));
        assert_eq!(cards.get_float("PV2_2"), Some(0.7));
        assert!(cards.find("QV2_1").is_none());
    }

    #[test]
    fn translates_tpv_to_tpn() {
        let mut cards = CardList::from_header(
            "CTYPE1  = 'RA---TPV'\n\
             CTYPE2  = 'DEC--TPV'\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(cards.get_string("CTYPE1"), Some("RA---TPN".to_string()));
        assert_eq!(cards.get_string("CTYPE2"), Some("DEC--TPN".to_string()));
    }

    #[test]
    fn translates_zpx_to_zpn_and_extracts_projp() {
        let mut cards = CardList::from_header(
            "CTYPE1  = 'RA---ZPX'\n\
             CTYPE2  = 'DEC--ZPX'\n\
             WAT2_001= 'projp1=1.0 projp2=-0.4'\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(cards.get_string("CTYPE1"), Some("RA---ZPN-ZPX".to_string()));
        assert_eq!(cards.get_float("PV2_1"), Some(1.0));
        assert_eq!(cards.get_float("PV2_2"), Some(-0.4));
    }

    #[test]
    fn translates_tnx_to_tpn() {
        let mut cards =
            CardList::from_header("CTYPE1  = 'RA---TNX'\nCTYPE2  = 'DEC--TNX'\nEND").unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(cards.get_string("CTYPE1"), Some("RA---TPN".to_string()));
        assert_eq!(cards.get_string("CTYPE2"), Some("DEC--TPN".to_string()));
    }

    #[test]
    fn translates_msx_car_wraps_crpix() {
        // CRPIX so far outside [-180, 180] that the image would
        // be empty; expect CRPIX to wrap.
        let mut cards = CardList::from_header(
            "CTYPE1  = 'RA---CAR'\n\
             CTYPE2  = 'DEC--CAR'\n\
             NAXIS1  =                  100\n\
             CRPIX1  =               1000.0\n\
             CDELT1  =                 -1.0\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        // CRPIX should now lie close to the image (within one full
        // wrap cycle of the original).
        let crpix1 = cards.get_float("CRPIX1").unwrap();
        assert!(crpix1.abs() < 200.0 + 50.0, "CRPIX1 not wrapped: {crpix1}");
    }

    #[test]
    fn carlin_suppresses_the_msx_car_wrap() {
        // C fitschan.c:32141 gates the whole block on
        // `!astGetCarLin( this )`. car4.head is the fixture that needs it:
        // CRPIX1 = 211076 with CD1_1 = -0.0016666667 gives an unwrapped
        // shift of 6.1399520760316237 rad, which is what C emits.
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/wcsconv/inputs/car4.head",
        ))
        .expect("car4.head should be readable");
        let base = CardList::from_header(&text).unwrap();

        let mut wrapped = base.clone();
        spec_trans_inplace(
            &mut wrapped,
            Encoding::FitsWcs,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_ne!(
            wrapped.get_float("CRPIX1"),
            Some(211076.0),
            "CarLin off: the wrap must rewrite CRPIX1"
        );

        let mut kept = base.clone();
        spec_trans_inplace(
            &mut kept,
            Encoding::FitsWcs,
            TransAttrs {
                car_lin: true,
                ..TransAttrs::default()
            },
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(
            kept.get_float("CRPIX1"),
            Some(211076.0),
            "CarLin on: CRPIX1 must be left alone"
        );
    }

    #[test]
    fn translates_restfreq_to_restfrq_with_ghz_scale() {
        let mut cards =
            CardList::from_header("RESTFREQ=                1.42 / Rest frequency in GHz\nEND")
                .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert!(cards.find("RESTFREQ").is_none());
        let restfrq = cards.get_float("RESTFRQ").unwrap();
        assert!((restfrq - 1.42e9).abs() < 1.0);
    }

    #[test]
    fn translates_velo_lsr_to_vrad_plus_specsys() {
        let mut cards = CardList::from_header("CTYPE3  = 'VELO-LSR'\nEND").unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(cards.get_string("CTYPE3"), Some("VRAD    ".to_string()));
        assert_eq!(cards.get_string("SPECSYS"), Some("LSRK".to_string()));
    }

    #[test]
    fn translates_lambda_to_wave() {
        let mut cards = CardList::from_header("CTYPE3  = 'LAMBDA  '\nEND").unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(cards.get_string("CTYPE3"), Some("WAVE".to_string()));
    }

    #[test]
    fn translates_cunit_case_insensitively() {
        let mut cards = CardList::from_header(
            "CUNIT1  = 'HZ      '\n\
             CUNIT2  = 'M/S     '\n\
             CUNIT3  = 'KM/S    '\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert_eq!(cards.get_string("CUNIT1"), Some("Hz".to_string()));
        assert_eq!(cards.get_string("CUNIT2"), Some("m/s".to_string()));
        assert_eq!(cards.get_string("CUNIT3"), Some("km/s".to_string()));
    }

    #[test]
    fn iraf_mini_wcs_keywords_stripped() {
        let mut cards = CardList::from_header(
            "WAT1_001= 'foo'\nWAT2_001= 'bar'\nMWCS1   =                   1\nLTM1_1  =                  1.0\nLTV1    =                  0.0\nWSV1_LEN=                   3\nEND",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsPc,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        assert!(cards.find("WAT1_001").is_none());
        assert!(cards.find("WAT2_001").is_none());
        assert!(cards.find("MWCS1").is_none());
        assert!(cards.find("LTM1_1").is_none());
        assert!(cards.find("LTV1").is_none());
        assert!(cards.find("WSV1_LEN").is_none());
    }

    #[test]
    fn translates_class_spectral_crval_and_specsys() {
        let mut cards = CardList::from_header(
            "CTYPE1  = 'RA---GLS'\n\
             CTYPE2  = 'DEC--GLS'\n\
             CTYPE3  = 'FREQ    '\n\
             CRVAL1  =                  0.0\n\
             CRVAL2  =                  0.0\n\
             CRVAL3  =                  0.0\n\
             RESTFREQ=                1.0E9 / [Hz] Rest frequency\n\
             VELO-LSR=               1.0E4\n\
             END",
        )
        .unwrap();
        spec_trans_inplace(
            &mut cards,
            Encoding::FitsClass,
            TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
        )
        .unwrap();
        // Spectral CRVAL was 0; after CLASS shift = RESTFREQ.
        assert_eq!(cards.get_float("CRVAL3"), Some(1.0e9));
        assert_eq!(cards.get_string("SPECSYS"), Some("SOURCE".to_string()));
        assert_eq!(cards.get_string("SSYSSRC"), Some("LSRK".to_string()));
        // ZSOURCE non-zero (vsource non-zero because vref=1e4 and v0=0
        // when crval_orig == restfreq, but here crval_orig=0 so v0=c).
        assert!(cards.find("ZSOURCE").is_some());
    }

    #[test]
    fn rename_keyword_handles_float_values() {
        let mut cards =
            CardList::from_header("LONGPOLE=                180.0 / Old name\nEND").unwrap();
        assert!(rename_keyword(
            &mut cards, "LONGPOLE", "LONPOLE", false, true
        ));
        assert_eq!(cards.get_float("LONPOLE"), Some(180.0));
        assert!(cards.find("LONGPOLE").is_none());
    }
}
