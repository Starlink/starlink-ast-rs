// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! FITS-CLASS encoding reader/writer.
//!
//! CLASS is the data format used by the GILDAS/CLASS radio spectral survey
//! software from Grenoble. Key features of this encoding:
//!
//! - Enforces 3 axes: 2 spatial + 1 spectral (FREQ)
//! - Spectral CRVAL is stored as an **offset** from RESTFREQ, not an absolute
//!   frequency: `absolute_freq = CRVAL + RESTFREQ`
//! - Requires DELTAV (velocity channel spacing in m/s) and VELO-LSR/VLSR
//! - Older projection codes: GLS (= SFL), ATF (= AIT)
//! - SPECSYS is typically "SOURCE" (source rest frame)
//!
//! This module provides:
//! - [`write_to_cards`]: write a FitsStore as CLASS keywords into a CardList

use super::card_list::CardList;
use super::celestial_units::degree_units;
use super::fits_store::{FitsStore, names_start_of};
use super::wcs_celestial::wcs_prj_type;
use crate::constants::BAD_VALUE;
use crate::coords::PointSet;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::frames::{
    Frame, FrameRef, FrameSet, SkyFrame, SkySystem, SpecFrame, SpecSystem, StdOfRest,
};
use crate::mappings::Mapping;
use crate::mappings::helpers::is_bad;
use crate::wcslib::WcsProjection as P;

/// Degrees to radians.
const DD2R: f64 = std::f64::consts::PI / 180.0;
/// Radians to degrees.
const DR2D: f64 = 180.0 / std::f64::consts::PI;

/// The values a FITS-CLASS header derives its velocity and horizon keywords
/// from.
struct Reference {
    /// Frequency of the reference channel in the source rest frame, in Hz.
    freq: f64,
    /// Channel spacing in Hz.
    width: f64,
    /// Celestial longitude of the reference point, in degrees.
    lon: f64,
    /// Celestial latitude of the reference point, in degrees.
    lat: f64,
}

/// Write the [`FitsStore`] made from the FrameSet `fs`, whose pixel axes have
/// the sizes `dim`, as FITS-CLASS keywords into a [`CardList`], and return
/// whether it can be described in this encoding.
///
/// - The celestial and spectral axes must be the first three.
/// - The projection must be TAN, ARC, STG, SIN with no parameters, AIT with its
///   reference point at the origin, or an SFL projection that is the AIPS GLS
///   projection (see [`FitsStore::is_gls`]). AIT and SFL are written with the
///   older codes ATF and GLS.
/// - The celestial axes must be equatorial, FK4 or FK5, or galactic.
/// - The spectral axis must be frequency in the rest frame of the source. Its
///   CRVAL is written as an offset from the rest frequency.
/// - There must be no rotation, unless there is only one spatial pixel.
// C: `CLASSFromStore`.
pub(crate) fn write_to_cards(
    store: &FitsStore,
    cards: &mut CardList,
    fs: &FrameSet,
    dim: &[Option<f64>],
) -> AstResult<bool> {
    let mut store = store.clone();
    let single = centre_on_single_pixel(&mut store, fs, dim)?;
    let Some(reference) = write_store(&store, cards, fs.nin(), single)? else {
        return Ok(false);
    };
    write_velocities(fs, &reference, cards)?;
    write_azel(fs, &reference, cards)?;
    Ok(true)
}

/// If the spatial pixel axes span only a single pixel, put the reference point
/// of `store` at the center of that pixel, and return whether this was done.
/// The position of the pixel then does not depend on the projection.
fn centre_on_single_pixel(
    store: &mut FitsStore,
    fs: &FrameSet,
    dim: &[Option<f64>],
) -> AstResult<bool> {
    let (Some(axlon), Some(axlat), Some(axspec)) = store.lon_lat_spec_axes() else {
        return Ok(false);
    };
    let one_pixel = |ax: usize| dim.get(ax).copied().flatten() == Some(1.0);
    if axlon.max(axlat).max(axspec) >= 3 || fs.nin() < 3 || !one_pixel(axlon) || !one_pixel(axlat) {
        return Ok(false);
    }

    let out = fs.transform(&PointSet::from_rows([vec![1.0; fs.nin()]]), true)?;
    let world = out.point(0);

    // The spatial axes of the current Frame may not have the same indices as
    // those of the header, so look for them.
    let frame = fs.current();
    let (mut lon, mut lat) = (BAD_VALUE, BAD_VALUE);
    for (i, &value) in world.iter().enumerate() {
        let (primary, axis) = frame.primary_frame(i);
        if let Some(sky) = primary.as_any().downcast_ref::<SkyFrame>() {
            if sky.is_lon_axis(axis + 1)? {
                lon = value;
            } else {
                lat = value;
            }
        }
    }
    if lon == BAD_VALUE || lat == BAD_VALUE {
        return Ok(false);
    }
    store.crval[axlon] = Some(lon * DR2D);
    store.crval[axlat] = Some(lat * DR2D);
    store.crpix[axlon] = Some(1.0);
    store.crpix[axlat] = Some(1.0);
    Ok(true)
}

/// Write the keywords that depend only on `store`, or return `None` if it
/// does not meet the requirements of FITS-CLASS.
///
/// `npix` is the number of pixel axes in the FrameSet, and `single` says
/// whether the reference pixel is the only spatial pixel.
fn write_store(
    store: &FitsStore,
    cards: &mut CardList,
    npix: usize,
    single: bool,
) -> AstResult<Option<Reference>> {
    // Spectral and celestial axes must be present in the first three axes.
    let (Some(axlon), Some(axlat), Some(axspec)) = store.lon_lat_spec_axes() else {
        return Ok(None);
    };
    if axlon.max(axlat).max(axspec) >= 3 {
        return Ok(None);
    }
    let (Some(lonval), Some(latval)) = (store.crval[axlon], store.crval[axlat]) else {
        return Ok(None);
    };
    let (Some(lontype), Some(lattype)) =
        (store.ctype[axlon].as_deref(), store.ctype[axlat].as_deref())
    else {
        return Ok(None);
    };

    // The older code for the projection, if there is one.
    let mut gls = false;
    let mut code = None;
    match lattype.get(4..).and_then(wcs_prj_type) {
        // CLASS uses the older code GLS for the SFL projection, and like AIPS
        // has a graticule that is never rotated.
        Some(P::Sfl) => {
            gls = store.is_gls(axlon, axlat);
            if !gls && !single {
                return Ok(None);
            }
            code = Some("-GLS");
        }
        // CLASS has no projection parameters, so cannot describe any other
        // projection in which they shift the fiducial point.
        Some(_) if !single && store.is_shifted(axlon, axlat)? => return Ok(None),
        // SIN projections are only acceptable if the projection parameters
        // are both zero.
        Some(P::Sin) => {
            if [1, 2]
                .iter()
                .any(|&m| store.pv_item(axlat, m).is_some_and(|v| v != 0.0))
            {
                return Ok(None);
            }
        }
        Some(P::Tan | P::Arc | P::Stg) => {}
        // AIT must have its reference point at the origin of the celestial
        // co-ordinate system.
        Some(P::Ait) => {
            if latval != 0.0 || lonval != 0.0 {
                return Ok(None);
            }
            code = Some("-ATF");
        }
        _ => return Ok(None),
    }
    let ctype = |old: &str| match (code, old.get(..4)) {
        (Some(code), Some(head)) => format!("{head}{code}"),
        _ => old.to_string(),
    };

    // Only RA and galactic longitude can be stored.
    if !lontype.starts_with("RA--") && !lontype.starts_with("GLON") {
        return Ok(None);
    }

    // The spectral axis must be frequency in the rest frame of the source.
    if !store.ctype[axspec]
        .as_deref()
        .is_some_and(|c| names_start_of(c, "FREQ"))
        || !store
            .specsys
            .as_deref()
            .is_some_and(|c| names_start_of(c, "SOURCE"))
    {
        return Ok(None);
    }
    let specfactor = match store.cunit[axspec].as_deref() {
        Some("Hz") => 1.0,
        Some("kHz") => 1.0e3,
        Some("MHz") => 1.0e6,
        Some("GHz") => 1.0e9,
        _ => return Ok(None),
    };

    // Any WCS axes after the first three are ignored. Each of those three
    // needs a reference pixel.
    const NAXIS: usize = 3;
    if store.max_crpix_axis().is_none_or(|top| top + 1 < NAXIS) {
        return Ok(None);
    }

    // There must be no rotation, unless the spatial axes cover only a single
    // pixel.
    let one_pixel = |ax: usize| cards.get_int(&format!("NAXIS{}", ax + 1)) == Some(1);
    let degenerate = one_pixel(axlon) && one_pixel(axlat);
    let rotated = (0..NAXIS)
        .flat_map(|i| (0..NAXIS).map(move |j| (i, j)))
        .any(|(i, j)| i != j && store.cd_element(i, j) != 0.0);
    if rotated && !degenerate {
        return Ok(None);
    }
    let mut cdelt: [f64; NAXIS] = std::array::from_fn(|i| store.cd_element(i, i));

    // Only FK4 and FK5 are supported, with an equinox that is consistent with
    // the IAU 1984 rule.
    let equinox = match (store.radesys.as_deref(), store.equinox) {
        (None, equinox) => equinox,
        (Some("FK4"), None) => Some(1950.0),
        (Some("FK5"), None) => Some(2000.0),
        (Some("FK4"), Some(e)) if e < 1984.0 => Some(e),
        (Some("FK5"), Some(e)) if e >= 1984.0 => Some(e),
        _ => return Ok(None),
    };
    let Some(restfreq) = store.restfrq else {
        return Ok(None);
    };

    // LONPOLE and LATPOLE cannot be written, unless there is only one spatial
    // pixel or the GLS code implies the value. LONPOLE values of +/- 180
    // degrees can be tolerated, since they are the default for a zenithal
    // projection unless its reference point is the celestial north pole.
    if !gls
        && !degenerate
        && (store.latpole.is_some()
            || store
                .lonpole
                .is_some_and(|v| v.abs() != 180.0 || latval >= 90.0))
    {
        return Ok(None);
    }

    // The CLASS encoding does not support the WCSAXES keyword, so if celestial
    // axes have been added to a spectrum the header needs three main array
    // axes. NAXIS2 and NAXIS3 follow NAXIS1, or NAXIS if there is no NAXIS1,
    // and are 1 since the spatial axes are degenerate.
    if npix == 1 {
        cards.clear_card();
        cards.set_int("NAXIS", 3, "");
        if cards.find_key_card("NAXIS1", "astWrite")? {
            cards.move_card(1);
        }
        cards.set_int("NAXIS2", 1, "");
        cards.set_int("NAXIS3", 1, "");
        cards.position_write_cursor();
    }

    for (j, &val) in store.crpix.iter().enumerate().take(NAXIS) {
        let Some(val) = val else {
            return Ok(None);
        };
        cards.set_float(
            &format!("CRPIX{}", j + 1),
            val,
            &format!("Reference pixel on axis {}", j + 1),
        );
    }

    // The CRVAL of the frequency axis is the offset from the rest frequency.
    let mut freq = 0.0;
    for (i, &val) in store.crval.iter().enumerate().take(NAXIS) {
        let Some(mut val) = val else {
            return Ok(None);
        };
        if i == axspec {
            freq = val * specfactor;
            val = freq - restfreq;
        }
        cards.set_float(
            &format!("CRVAL{}", i + 1),
            val,
            &format!("Value at ref. pixel on axis {}", i + 1),
        );
    }

    for (i, comment) in store.ctype_com.iter().enumerate().take(NAXIS) {
        let value = if i == axlat {
            ctype(lattype)
        } else if i == axlon {
            ctype(lontype)
        } else {
            "FREQ".to_string()
        };
        let comment = comment
            .clone()
            .unwrap_or_else(|| format!("Type of co-ordinate on axis {}", i + 1));
        cards.set_string(&format!("CTYPE{}", i + 1), &value, &comment);
    }

    cdelt[axspec] *= specfactor;
    for (i, &val) in cdelt.iter().enumerate() {
        cards.set_float(&format!("CDELT{}", i + 1), val, "Pixel size");
    }

    // CLASS has no units keyword.
    for i in 0..NAXIS {
        degree_units(cards, store, i, &format!("CUNIT{}", i + 1));
    }

    if let Some(equinox) = equinox {
        cards.set_float("EQUINOX", equinox, "Epoch of reference equinox");
    }
    if let Some(dateobs) = &store.dateobs {
        cards.set_string("DATE-OBS", dateobs, "Date of observation");
    }
    // A read leaves any MJD-OBS card in the header, since other software may
    // use it, so update it to agree with DATE-OBS.
    if cards.find("MJD-OBS").is_some()
        && let Some(mjdobs) = store.mjdobs
    {
        cards.set_float("MJD-OBS", mjdobs, "Modified Julian Date of observation");
    }
    cards.set_float("RESTFREQ", restfreq, "[Hz] Rest frequency");

    // The image frequency corresponding to the rest frequency, for double
    // sideband data.
    if let Some(imagfreq) = store.imagfreq {
        cards.set_float("IMAGFREQ", imagfreq, "[Hz] Image frequency");
    }

    // CLASS needs OBJECT and LINE keywords.
    for key in ["OBJECT", "LINE"] {
        if cards.find(key).is_none() {
            cards.set_string(key, " ", "");
        }
    }
    Ok(Some(Reference {
        freq,
        width: cdelt[axspec],
        lon: lonval,
        lat: latval,
    }))
}

/// Write VELO-LSR, VLSR and DELTAV.
///
/// CLASS expects VELO-LSR to hold the radio velocity of the reference channel
/// with respect to the LSRK rest frame, and DELTAV the radio velocity channel
/// spacing in the LSR. Both are found by converting frequencies from the rest
/// frame of the source, with every attribute that the conversion depends on
/// taken from the spectral axis of `fs` as supplied, before any change made to
/// describe it in FITS.
fn write_velocities(fs: &FrameSet, reference: &Reference, cards: &mut CardList) -> AstResult<()> {
    // Locate the matched SpecFrame in the cube via find_frame with a
    // velocity SpecFrame template. C constructs:
    //   velofrm = SpecFrame(System=vrad, StdOfRest=lsrk, Unit=m/s,
    //                       MinAxes=1, MaxAxes=3)
    let velo_template = {
        let mut v = SpecFrame::new(SpecSystem::Vradio);
        v.set_std_of_rest(StdOfRest::Lsrk)?;
        v.set_unit(1, "m/s")?;
        v.set_min_axes(1)?;
        v.set_max_axes(3)?;
        v
    };
    let Some(found) = crate::frames::find_frame::find_frame(fs.current(), &velo_template, "")?
    else {
        return Ok(());
    };
    // The match is a copy of the cube's spectral Frame, which may be a
    // DSBSpecFrame; C uses it through the SpecFrame interface, and with
    // AlignSideBand unset a DSBSpecFrame converts as its SpecFrame part does.
    let velo_frame = crate::frames::specframe::as_spec_frame(found.current())
        .expect("find_frame returns a SpecFrame for a SpecFrame template")
        .clone();

    // Build the freq frame (Source-Hz) from a copy of velo_frame.
    let mut freq_frame = velo_frame.clone();
    freq_frame.set_system(SpecSystem::Freq)?;
    freq_frame.set_std_of_rest(StdOfRest::Source)?;
    freq_frame.set_unit(1, "Hz")?;

    // Convert freq → velo to get the Mapping that takes Source-Hz
    // to LSRK-vrad-m/s.
    let Some(conv_fs) = crate::frames::find_frame::convert(&freq_frame, &velo_frame, &[])? else {
        return Ok(());
    };
    let mapping = conv_fs.mapping(FrameRef::Base, FrameRef::Current)?;

    // Transform the frequencies of the reference channel and its neighbor.
    let pts = PointSet::from_rows([vec![reference.freq], vec![reference.freq + reference.width]]);
    let out = mapping.transform(&pts, true)?;
    let velo_lsr = out.point(0)[0];
    let velo_next = out.point(1)[0];

    if is_bad(velo_lsr) {
        return Err(AstError::new(
            ErrorCode::Bdfts,
            "astWrite(FitsChan): The required FITS keyword \"VELO-LSR\" is indeterminate.",
        ));
    }

    cards.set_float("VELO-LSR", velo_lsr, "[m/s] Reference velocity");
    cards.set_float("VLSR", velo_lsr, "[m/s] Reference velocity");
    cards.set_float("DELTAV", velo_next - velo_lsr, "[m/s] Velocity resolution");

    Ok(())
}

/// Write AZIMUTH and ELEVATIO, the horizon coordinates equivalent to the
/// reference point, in degrees.
///
/// The conversion depends on the position of the telescope, the epoch and so
/// on, all of which are taken from the current Frame of `fs` as supplied. The
/// Mapping from the celestial system of the header to that Frame is followed
/// by the one from that Frame to horizon coordinates.
fn write_azel(fs: &FrameSet, reference: &Reference, cards: &mut CardList) -> AstResult<()> {
    use crate::mappings::{CmpMap, Composition};

    // C invokes astFindFrame on the current Frame (extracted via
    // astGetFrame), not on the FrameSet itself. So the dispatch is
    // through the Frame trait's find_frame_template method.
    let curfrm = fs.current();

    // SkyFrame template for the source celestial frame. Mirrors
    // C:6908 — `astSkyFrame("Permute=0,MinAxes=3,MaxAxes=3")`
    // leaves the System attribute unset, which lets it inherit from
    // the matched target axes. For class-gal that's Galactic; for
    // FK5 inputs it stays FK5. Without `unset_system` the template
    // would force the result to a specific system, miscomputing
    // AZIMUTH for galactic inputs by O(degrees) since the chain
    // would expect FK5 RA/Dec while CLASS feeds the lon/lat CRVAL
    // in whatever the CTYPE system is.
    let radec_template = {
        let mut sky = SkyFrame::unset_system();
        sky.set_permute(false)?;
        sky.set_min_axes(3)?;
        sky.set_max_axes(3)?;
        sky
    };
    let Some(fsconv1) = crate::frames::find_frame::find_frame(curfrm, &radec_template, "")? else {
        return Ok(());
    };

    // SkyFrame template for the AzEl frame. Mirrors C:6912.
    let azel_template = {
        let mut sky = SkyFrame::new(SkySystem::Azel);
        sky.set_permute(false)?;
        sky.set_min_axes(3)?;
        sky.set_max_axes(3)?;
        sky
    };
    let Some(fsconv2) = crate::frames::find_frame::find_frame(curfrm, &azel_template, "")? else {
        return Ok(());
    };

    // Compose fsconv1 (radec → curfrm via Current → Base) ∘
    // fsconv2 (curfrm → azel via Base → Current) = radec → azel.
    // Mirrors C:6918-6920.
    let map_radec_to_cur = fsconv1.mapping(FrameRef::Current, FrameRef::Base)?;
    let map_cur_to_azel = fsconv2.mapping(FrameRef::Base, FrameRef::Current)?;
    let map_radec_to_azel: crate::mappings::DynMapping = Box::new(CmpMap::new(
        map_radec_to_cur,
        map_cur_to_azel,
        Composition::Series,
    )?);

    let pts = PointSet::from_rows([vec![reference.lon * DD2R, reference.lat * DD2R]]);
    let out = map_radec_to_azel.transform(&pts, true)?;
    let mut out_pair = [out.point(0)[0], out.point(0)[1]];
    if out_pair.contains(&BAD_VALUE) {
        return Ok(());
    }

    // Normalize via the matched AzEl SkyFrame (C:6929) and read the
    // azimuth / elevation back from the SkyFrame's external axes
    // (perm-aware: a lat-first AzEl frame returns El at slot 0 and
    // Az at slot 1).
    let (az, el) = if let Some(azel_frame) = fsconv2.current().as_any().downcast_ref::<SkyFrame>() {
        azel_frame.norm(&mut out_pair)?;
        let lon = out_pair[azel_frame.lon_pos()];
        let lat = out_pair[azel_frame.lat_pos()];
        (lon, lat)
    } else {
        (out_pair[0], out_pair[1])
    };

    cards.set_float("AZIMUTH", az * DR2D, "[Deg] Telescope azimuth");
    cards.set_float("ELEVATIO", el * DR2D, "[Deg] Telescope elevation");

    Ok(())
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fitschan::Encoding;
    use crate::fitschan::spec_trans::spec_trans;

    /// The store C's `WcsToStore` makes of a translated header.
    fn read_from_cards(cards: &CardList) -> AstResult<FitsStore> {
        Ok(
            super::super::wcs_keywords::extract_wcs_keywords_with_alts(cards)?
                .primary
                .expect("a primary axis description"),
        )
    }

    /// Apply CLASS-encoding `spec_trans` translations to a header
    /// before reading. Tests that exercise CLASS-specific keyword
    /// translations (CRVAL→CRVAL+RESTFREQ shift, SSYSSRC/ZSOURCE
    /// synthesis, GLS→SFL CTYPE rewrites) must go through this
    /// pipeline because `read_from_cards` expects already-
    /// translated cards (mirrors C's runtime: `astRead` calls
    /// `SpecTrans` before the per-axis store extraction). Direct
    /// callers of `read_from_cards` on un-translated CLASS headers
    /// will see absolute frequencies that haven't been shifted.
    fn translated(header: &str) -> CardList {
        let cards = CardList::from_header(header).unwrap();
        spec_trans(
            &cards,
            Encoding::FitsClass,
            crate::fitschan::spec_trans::TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
            &crate::fitschan::warning::Warnings::new(),
        )
        .unwrap()
    }

    /// Standard CLASS header for testing.
    const CLASS_HEADER: &str = "\
NAXIS   =                    3
CTYPE1  = 'FREQ    '
CRVAL1  =  0.000000000000E+000
CRPIX1  =              512.500
CDELT1  =  0.390625000000E+005
CTYPE2  = 'RA---TAN'
CRVAL2  =               40.738
CRPIX2  =                  0.5
CDELT2  =              -0.0100
CTYPE3  = 'DEC--TAN'
CRVAL3  =               62.933
CRPIX3  =                  0.5
CDELT3  =               0.0100
RADESYS = 'FK5     '
EQUINOX =               2000.0
SPECSYS = 'SOURCE  '
RESTFREQ=  0.110201354300E+012
VELO-LSR=  0.250000000000E+004
DELTAV  = -0.106265872717E+003
MJD-OBS =            52413.59
";

    #[test]
    fn read_class_offset_frequency() {
        // CRVAL1=0, RESTFREQ=1.102e11 → store.crval[0] ≈ 1.102e11
        let cards = translated(CLASS_HEADER);
        let store = read_from_cards(&cards).unwrap();

        let restfreq = 0.110201354300e12;
        // Offset is 0, so absolute = 0 + RESTFREQ
        let crval_spec = store.crval[0].unwrap();
        assert!(
            (crval_spec - restfreq).abs() < 1.0,
            "Expected crval[0] ≈ {restfreq}, got {crval_spec}"
        );
    }

    #[test]
    fn read_class_with_nonzero_offset() {
        // CRVAL1=1e6, RESTFREQ=1.102e11 → store.crval[0] ≈ 1.102e11 + 1e6
        let header = "\
NAXIS   =                    3
CTYPE1  = 'FREQ    '
CRVAL1  =  1.000000000000E+006
CRPIX1  =              512.500
CDELT1  =  0.390625000000E+005
CTYPE2  = 'RA---TAN'
CRVAL2  =               40.738
CRPIX2  =                  0.5
CDELT2  =              -0.0100
CTYPE3  = 'DEC--TAN'
CRVAL3  =               62.933
CRPIX3  =                  0.5
CDELT3  =               0.0100
RESTFREQ=  0.110201354300E+012
VELO-LSR=  0.250000000000E+004
DELTAV  = -0.106265872717E+003
";
        let cards = translated(header);
        let store = read_from_cards(&cards).unwrap();

        let restfreq = 0.110201354300e12;
        let offset = 1.0e6;
        let expected = restfreq + offset;
        let crval_spec = store.crval[0].unwrap();
        assert!(
            (crval_spec - expected).abs() < 1.0,
            "Expected crval[0] ≈ {expected}, got {crval_spec}"
        );
    }

    #[test]
    fn read_class_gls_to_sfl() {
        // CTYPE "GLON-GLS" → "GLON-SFL"
        let header = "\
NAXIS   =                    3
CTYPE1  = 'FREQ    '
CRVAL1  =  0.000000000000E+000
CRPIX1  =              512.500
CDELT1  =  0.390625000000E+005
CTYPE2  = 'GLON-GLS'
CRVAL2  =               40.738
CRPIX2  =                  0.5
CDELT2  =              -0.0100
CTYPE3  = 'GLAT-GLS'
CRVAL3  =               62.933
CRPIX3  =                  0.5
CDELT3  =               0.0100
RESTFREQ=  0.110201354300E+012
VELO-LSR=  0.250000000000E+004
DELTAV  = -0.106265872717E+003
";
        let cards = translated(header);
        let store = read_from_cards(&cards).unwrap();

        assert_eq!(store.ctype[1], Some("GLON-SFL".to_string()));
        assert_eq!(store.ctype[2], Some("GLAT-SFL".to_string()));
    }

    #[test]
    fn read_class_ssyssrc_from_velo_lsr() {
        // CLASS data is always in SOURCE rest frame. VELO-LSR
        // present → ssyssrc="LSRK". Mirrors C `ClassTrans`
        // (fitschan.c:7151-7207).
        let cards = translated(CLASS_HEADER);
        let store = read_from_cards(&cards).unwrap();

        assert_eq!(store.specsys, Some("SOURCE".to_string()));
        assert_eq!(store.ssyssrc, Some("LSRK".to_string()));
    }

    #[test]
    fn read_class_ssyssrc_from_velo_hel() {
        // VELO-HEL present → ssyssrc="BARYCENT" (specsys still SOURCE).
        let header = "\
NAXIS   =                    3
CTYPE1  = 'FREQ    '
CRVAL1  =  0.000000000000E+000
CRPIX1  =              512.500
CDELT1  =  0.390625000000E+005
CTYPE2  = 'RA---TAN'
CRVAL2  =               40.738
CRPIX2  =                  0.5
CDELT2  =              -0.0100
CTYPE3  = 'DEC--TAN'
CRVAL3  =               62.933
CRPIX3  =                  0.5
CDELT3  =               0.0100
RESTFREQ=  0.110201354300E+012
VELO-HEL=  0.250000000000E+004
DELTAV  = -0.106265872717E+003
";
        let cards = translated(header);
        let store = read_from_cards(&cards).unwrap();

        assert_eq!(store.specsys, Some("SOURCE".to_string()));
        assert_eq!(store.ssyssrc, Some("BARYCENT".to_string()));
    }

    #[test]
    fn write_class_subtracts_restfreq() {
        // store.crval[spec]=1.102e11, restfreq=1.102e11 → output CRVAL≈0
        let restfreq = 0.110201354300e12;
        let mut store = FitsStore::new(3);
        store.ctype[0] = Some("FREQ".to_string());
        store.crval[0] = Some(restfreq); // absolute freq = restfreq → offset = 0
        store.crpix[0] = Some(512.5);
        store.cdelt[0] = Some(39062.5);
        store.ctype[1] = Some("RA---TAN".to_string());
        store.crval[1] = Some(40.738);
        store.crpix[1] = Some(0.5);
        store.cdelt[1] = Some(-0.01);
        store.ctype[2] = Some("DEC--TAN".to_string());
        store.crval[2] = Some(62.933);
        store.crpix[2] = Some(0.5);
        store.cdelt[2] = Some(0.01);
        store.restfrq = Some(restfreq);
        store.radesys = Some("FK5".to_string());
        store.equinox = Some(2000.0);
        store.specsys = Some("SOURCE".to_string());
        store.cunit[0] = Some("Hz".to_string());

        let mut cards = CardList::new();
        assert!(write_store(&store, &mut cards, 3, false).unwrap().is_some());

        // The output CRVAL1 should be approximately 0 (absolute - restfreq)
        let crval1 = cards.get_float("CRVAL1").unwrap();
        assert!(crval1.abs() < 1.0, "Expected CRVAL1 ≈ 0, got {crval1}");

        // Non-spectral axes should remain unchanged
        let crval2 = cards.get_float("CRVAL2").unwrap();
        assert!((crval2 - 40.738).abs() < 1e-10);
    }

    #[test]
    fn write_class_sfl_to_gls() {
        // An SFL projection with its reference point at the origin is the
        // same as GLS.
        let mut store = FitsStore::new(3);
        store.ctype[0] = Some("FREQ".to_string());
        store.crval[0] = Some(1.0e11);
        store.crpix[0] = Some(512.5);
        store.cdelt[0] = Some(39062.5);
        store.ctype[1] = Some("GLON-SFL".to_string());
        store.crval[1] = Some(0.0);
        store.crpix[1] = Some(0.5);
        store.cdelt[1] = Some(-0.01);
        store.ctype[2] = Some("GLAT-SFL".to_string());
        store.crval[2] = Some(0.0);
        store.crpix[2] = Some(0.5);
        store.cdelt[2] = Some(0.01);
        store.restfrq = Some(1.0e11);
        store.specsys = Some("SOURCE".to_string());
        store.cunit[0] = Some("Hz".to_string());

        let mut cards = CardList::new();
        assert!(write_store(&store, &mut cards, 3, false).unwrap().is_some());

        assert_eq!(cards.get_string("CTYPE2"), Some("GLON-GLS".to_string()));
        assert_eq!(cards.get_string("CTYPE3"), Some("GLAT-GLS".to_string()));
    }

    #[test]
    fn read_class_spatial_axes_unchanged() {
        // Spatial axes (RA, DEC) should not have offset correction applied.
        let cards = CardList::from_header(CLASS_HEADER).unwrap();
        let store = read_from_cards(&cards).unwrap();

        let crval_ra = store.crval[1].unwrap();
        let crval_dec = store.crval[2].unwrap();
        assert!((crval_ra - 40.738).abs() < 1e-10);
        assert!((crval_dec - 62.933).abs() < 1e-10);
    }

    #[test]
    fn read_class_equinox_and_radesys() {
        let cards = CardList::from_header(CLASS_HEADER).unwrap();
        let store = read_from_cards(&cards).unwrap();

        assert_eq!(store.equinox, Some(2000.0));
        assert_eq!(store.radesys, Some("FK5".to_string()));
    }

    #[test]
    fn read_class_mjdobs() {
        let cards = CardList::from_header(CLASS_HEADER).unwrap();
        let store = read_from_cards(&cards).unwrap();

        assert_eq!(store.mjdobs, Some(52413.59));
    }

    #[test]
    fn round_trip_class() {
        // Read → write → read should preserve values when both reads
        // go through the spec_trans pipeline (which mirrors C's
        // runtime path).
        let cards_in = translated(CLASS_HEADER);
        let mut store = read_from_cards(&cards_in).unwrap();
        // The header gives no CUNIT1; a store made from a FrameSet has the
        // SpecFrame's unit, which FITS-CLASS needs.
        store.cunit[0] = Some("Hz".to_string());

        let mut cards_out = CardList::new();
        assert!(
            write_store(&store, &mut cards_out, 3, false)
                .unwrap()
                .is_some()
        );

        let cards_out_translated = spec_trans(
            &cards_out,
            Encoding::FitsClass,
            crate::fitschan::spec_trans::TransAttrs::default(),
            &mut crate::fitschan::spec_trans::TransWarnings::default(),
            &crate::fitschan::warning::Warnings::new(),
        )
        .unwrap();
        let store2 = read_from_cards(&cards_out_translated).unwrap();

        // Spectral axis should round-trip
        let crval1_orig = store.crval[0].unwrap();
        let crval1_rt = store2.crval[0].unwrap();
        assert!(
            (crval1_orig - crval1_rt).abs() < 1.0,
            "Spectral CRVAL round-trip failed: {crval1_orig} vs {crval1_rt}"
        );

        // Spatial axes should round-trip
        let crval2_orig = store.crval[1].unwrap();
        let crval2_rt = store2.crval[1].unwrap();
        assert!((crval2_orig - crval2_rt).abs() < 1e-10);
    }

    /// A spatial pixel that has no sky position leaves the reference point
    /// of the store alone.
    #[test]
    fn a_single_pixel_with_no_sky_position_does_not_move_the_reference_point() {
        use crate::frames::{BasicFrameBuilder, CmpFrame};
        use crate::mappings::PermMap;

        let mut fs = FrameSet::new(Box::new(BasicFrameBuilder::new(3).build().unwrap()));
        fs.add_frame(
            FrameRef::Base,
            Box::new(PermMap::new(&[1, 2, 3], &[1, -1, -1], &[BAD_VALUE]).unwrap()),
            Box::new(
                CmpFrame::new(
                    Box::new(SpecFrame::new(SpecSystem::Freq)),
                    Box::new(SkyFrame::new(SkySystem::Icrs)),
                )
                .unwrap(),
            ),
        )
        .unwrap();

        let mut store = FitsStore::new(3);
        store.ctype[0] = Some("FREQ".to_string());
        store.ctype[1] = Some("RA---SIN".to_string());
        store.ctype[2] = Some("DEC--SIN".to_string());
        store.crval[1] = Some(10.0);
        store.crval[2] = Some(20.0);
        store.crpix[1] = Some(1000.0);
        store.crpix[2] = Some(1000.0);
        let dim = [Some(10.0), Some(1.0), Some(1.0)];

        assert!(!centre_on_single_pixel(&mut store, &fs, &dim).unwrap());
        assert_eq!(store.crval[1], Some(10.0));
        assert_eq!(store.crval[2], Some(20.0));
        assert_eq!(store.crpix[1], Some(1000.0));
        assert_eq!(store.crpix[2], Some(1000.0));
    }
}
