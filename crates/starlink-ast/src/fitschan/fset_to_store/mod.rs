// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Port of `astFsetToStore` and its callees (`CelestialAxes`,
//! `SpectralAxes`, `OtherAxes`, `MakeIntWorld`, `SIPIntWorld`).
//!
//! Builds a [`FitsStore`](super::fits_store::FitsStore) from a
//! `FrameSet` by constructing the `wcs→iwc` and `pixel→iwc` mappings
//! from chosen header values, then extracting CRPIX / CD / PC / CDELT
//! via a least-squares fit. Mirrors `fitschan.c` (function references
//! on each item).
//!
//! See `docs/superpowers/specs/2026-05-25-makeintworld-port-design.md`
//! for the design.
//!
//! Naming note: the upstream-equivalent module name `wcs_keywords/`
//! collides with the existing `fitschan/wcs_keywords.rs` reading-side
//! helper; we use `fset_to_store/` (matching the C entry-point name)
//! to keep the read/write halves of the pipeline distinguishable.

// `fset_to_store` is wired into `wcs_write::store_from_frameset_to`
// in Task 7.2; until then nothing here is reachable from outside the
// cfg(test) block, so allow dead_code for the whole module. The
// index-style loops in snap_small_crval / round_crpix mirror the C
// source line-for-line; revisited in the post-validation idiomatic
// pass.
#![allow(dead_code)]
#![allow(clippy::needless_range_loop)]

mod celestial_axes;
pub(crate) mod fiducial;
mod grism;
mod invertable;
mod is_map_linear;
mod log_axis;
mod make_int_world;
pub(crate) mod map_tab;
mod orth;
mod other_axes;
mod sip_int_world;
pub(crate) mod sky_pole;
pub(crate) mod sky_sys;
mod spectral_axes;
mod world_axes;

use crate::error::AstResult;
pub(crate) use crate::fitschan::AltAxes;
use crate::fitschan::Encoding;
use crate::fitschan::fits_store::FitsStore;
use crate::fitschan::warning::Warnings;
use crate::frames::{Frame, FrameRef, FrameSet};
use crate::mappings::{CmpMap, Composition, DynMapping};

use celestial_axes::{CelestialAxesArgs, celestial_axes};
use make_int_world::make_int_world;
use other_axes::{OtherAxesArgs, other_axes};
use spectral_axes::{SpectralAxesArgs, spectral_axes};
use world_axes::world_axes;

/// Default `FitsTol` value (matches the C library's FitsChan default).
/// Mirrors C `astGetFitsTol` default at fitschan.c:2967.
pub(crate) const FITS_TOL_DEFAULT: f64 = 0.1;

/// The FitsChan attributes C's `AddVersion` reads while it builds a
/// FitsStore.
#[derive(Clone)]
pub(crate) struct WriteAttrs {
    /// FitsTol: the largest departure from linearity, in pixels, allowed
    /// in a linear description of the pixel to IWC Mapping.
    pub fits_tol: f64,
    /// SipOK: whether distortion may be described by SIP coefficients.
    pub sip_ok: bool,
    /// The value of the FitsChan's TIMESYS card, whether or not a read has
    /// used it, without the blanks that pad it: the timescale `SkySys`
    /// writes the date of observation in.
    pub timesys: Option<String>,
    /// The warnings the write raises, which C's `Warn` stores in the
    /// FitsChan as they are raised; shared by every copy of these
    /// attributes the write makes.
    pub warnings: std::rc::Rc<std::cell::RefCell<Warnings>>,
    /// AltAxes: which Frames are described by alternate axes.
    pub alt_axes: AltAxes,
    /// FitsAxisOrder: the order of the WCS axes in the header.
    pub fits_axis_order: String,
    /// The FitsChan being written to, as it was when the write began, from
    /// which C's `ReadCrval` takes the reference point already in its
    /// header; `None` when there is none to consult.
    pub crval_source: Option<std::rc::Rc<crate::fitschan::FitsChan>>,
    /// TabOK: when positive, axes may be described by the `-TAB`
    /// algorithm, and it is the table's EXTVER.
    pub tab_ok: i32,
    /// ForceTab: whether `-TAB` is used even where another algorithm would
    /// do.
    pub force_tab: bool,
    /// The look-up table the `-TAB` axes of every axis description share,
    /// stored as the extension `WCS-TAB` (C's `store->tables`); shared by
    /// every copy of these attributes the write makes.
    pub tables: std::rc::Rc<std::cell::RefCell<Option<crate::fitstable::FitsTable>>>,
}

impl Default for WriteAttrs {
    fn default() -> Self {
        WriteAttrs {
            fits_tol: FITS_TOL_DEFAULT,
            sip_ok: true,
            timesys: None,
            warnings: Default::default(),
            alt_axes: AltAxes::All,
            fits_axis_order: "<auto>".to_string(),
            crval_source: None,
            tab_ok: 0,
            force_tab: false,
            tables: Default::default(),
        }
    }
}

/// Build a [`FitsStore`] describing the primary plane of the supplied
/// FrameSet. Mirrors the body of `fitschan.c::AddVersion` (~2674) for
/// the `s == ' '` (primary) case — `FsetToStore` itself is a thin
/// wrapper that dispatches to `AddVersion` per coordinate-version
/// letter, but the heavy lifting (building the WCS→IWC mapping
/// segment-by-segment, then extracting CRPIX/CD/PC/CDELT) is here.
///
/// `dim[i]` carries each base-frame axis's pixel length (`None` when
/// unknown — mirrors C `dim[i] == AST__BAD`). The returned `FitsStore`
/// has length `naxis = fs.base().naxes()`.
///
/// `encoding` selects the FITS-WCS variant; this gates whether SIP
/// distortion headers may be emitted.
///
/// The returned flag is C `AddVersion`'s own return value
/// (fitschan.c:3065): false when the pixel→IWC Mapping has no linear
/// approximation good enough to describe with CRPIX / CD / PC / CDELT,
/// with or without SIP distortion. The store then holds only the partial
/// description built before that test, and the caller must not use this
/// version.
pub(crate) fn fset_to_store(
    fs: &FrameSet,
    dim: &[Option<f64>],
    encoding: Encoding,
    s: char,
    attrs: WriteAttrs,
) -> AstResult<(FitsStore, bool)> {
    fset_to_store_impl(fs, dim, encoding, s, attrs, false)
}

/// Variant of [`fset_to_store`] that describes the *absolute*
/// coordinate system of an offset SkyFrame.
///
/// Mirrors the negative-`isoff` path of C `AddVersion`
/// (fitschan.c:2856-2889): the current Frame's `SkyRefIs` attribute is
/// temporarily cleared *through the FrameSet* (so the SkyFrame is
/// re-mapped within the FrameSet to produce absolute coordinates),
/// then the FitsStore is built from the re-mapped FrameSet. This is
/// used to emit the extra alternate axis description (e.g. version
/// `'A'`) that `FsetToStore` adds whenever the primary (or an alt)
/// Frame is an offset SkyFrame (fitschan.c:12324-12351).
pub(crate) fn fset_to_store_absolute(
    fs: &FrameSet,
    dim: &[Option<f64>],
    encoding: Encoding,
    s: char,
    attrs: WriteAttrs,
) -> AstResult<(FitsStore, bool)> {
    fset_to_store_impl(fs, dim, encoding, s, attrs, true)
}

fn fset_to_store_impl(
    fs: &FrameSet,
    dim: &[Option<f64>],
    encoding: Encoding,
    s: char,
    attrs: WriteAttrs,
    absolute_offset: bool,
) -> AstResult<(FitsStore, bool)> {
    let fits_tol = attrs.fits_tol;
    // Negative-isoff path of C `AddVersion` (fitschan.c:2856-2889):
    // when the description should be for absolute coordinates but the
    // current Frame is an offset SkyFrame, clear `SkyRefIs` through the
    // FrameSet so the SkyFrame is re-mapped to absolute coordinates
    // before the store is built. The clear goes through FrameSet
    // integrity, which re-fuses the pixel→WCS Mapping.
    // C records the SkyRefIs value it clears as a negative `isoff`: -1
    // for POLE, -2 for ORIGIN and -3 otherwise, which SkySys stores as
    // SREFIS.
    let mut absolute_isoff = 0;
    let cleared_fs;
    let fs = if absolute_offset {
        absolute_isoff = match offset_sky_ref_is(fs.current()) {
            Some(crate::frames::SkyRefIs::Pole) => -1,
            Some(crate::frames::SkyRefIs::Origin) => -2,
            _ => -3,
        };
        let mut owned = fs.clone();
        owned.with_integrity(|cur| {
            clear_offset_sky_ref_is(cur);
            Ok(())
        })?;
        cleared_fs = owned;
        &cleared_fs
    } else {
        fs
    };

    // Step 0: build the FITS-WCS-conforming FrameSet. Mirrors C
    // `MakeFitsFrameSet` (fitschan.c:21194). The relevant action for
    // bit-exactness is the SpecFrame/SkyFrame fiducial propagation:
    // when the WCS frame contains both, the SpecFrame's
    // RefRA/RefDec are overwritten with the celestial axes' fiducial
    // (computed via the WcsMap), through the FrameSet integrity
    // machinery — which re-fuses the pixel→spec mapping. Without
    // this, the bounds returned by astMapBox over the spec axis
    // can differ from C by O(1e-2 m/s) for typical millimeter-wave
    // velocity systems.
    // C's AddVersion writes nothing for a FrameSet MakeFitsFrameSet
    // cannot make (fitschan.c AddVersion).
    let Some(mut owned_fs) = make_fits_frameset(fs, encoding)? else {
        return Ok((FitsStore::new(fs.base().naxes()), false));
    };
    let fs = &mut owned_fs;

    // Step 1: pixel→WCS Mapping from base to current frame.
    let mapping = fs.mapping(FrameRef::Base, FrameRef::Current)?;

    let nwcs = mapping.nout();
    // FitsStore needs to be wide enough to hold a slot for every WCS
    // axis as well as every base (pixel) axis: when nwcs > base.naxes()
    // the FrameSet has degenerate axes whose CRVAL / CTYPE still need
    // to be stored. The C library handles this via FitsStore's dynamic
    // SetItem; we pre-size to max(naxes, nwcs).
    let naxis = fs.base().naxes().max(nwcs);
    let mut store = FitsStore::new(naxis);

    // A Mapping with no inverse can be described only by the `-TAB`
    // algorithm (fitschan.c `AddVersion`).
    if !mapping.has_inverse() && attrs.tab_ok <= 0 {
        return Ok((store, false));
    }

    // Step 2: choose `wperm[i]` — the FITS axis index for each WCS
    // frame axis, as FitsAxisOrder gives it, or with `<auto>` as
    // `WorldAxes` finds it, failing which the version cannot be
    // described (fitschan.c:3039-3047).
    let (order, chosen) = fits_axis_order(&attrs.fits_axis_order, nwcs, fs.current())?;
    let mut wperm: Vec<usize> = if chosen {
        order
    } else {
        match world_axes(mapping.as_ref(), dim, fits_tol, attrs.tab_ok)? {
            Some(p) => p,
            None => return Ok((store, false)),
        }
    };

    // Step 3: per-axis "this axis has been described" flags.
    let mut axis_done = vec![false; nwcs];

    // Step 4: the reference point C's `ReadCrval` finds in the FitsChan
    // being written to (fitschan.c:3050), in the WCS Frame's axis order;
    // the per-axis writers adopt it where they can, and the axes it gives no
    // value for fall back to world(g0).
    let mut crvals: Vec<Option<f64>> = vec![None; nwcs];
    if let Some(chan) = attrs.crval_source.as_deref()
        && let Some(point) = chan.read_crval(s, fs.current())
    {
        for (slot, v) in crvals.iter_mut().zip(point) {
            *slot = (v != crate::constants::BAD_VALUE).then_some(v);
        }
    }

    // Step 5: build the WCS→IWC mapping segment by segment.
    //
    // The structure mirrors C:2826-2848:
    //   iwcmap = CelestialAxes(...)
    //   tmap   = SpectralAxes(...)
    //   iwcmap = iwcmap ∘ tmap
    //   tmap   = OtherAxes(...)
    //   iwcmap = iwcmap ∘ tmap
    //
    // Each segment defaults to UnitMap on the axes it doesn't claim,
    // so series composition leaves those axes untouched.
    // Detect whether the current Frame contains an offset SkyFrame
    // (SkyRefIs == Pole or Origin). Mirrors C `IsSkyOff`
    // (fitschan.c:20333), called from FsetToStore at line 12155
    // before the primary AddVersion. When set, SkySys writes
    // `OFLN`/`OFLT` CTYPEs and `WCSNAME = 'SKY_POLE'` /
    // `'SKY_ORIGIN'` instead of the standard equatorial CTYPEs.
    let isoff = if absolute_offset {
        absolute_isoff
    } else {
        sky_sys::is_sky_off(fs, fs.current_idx())
    };

    let tab = map_tab::TabWrite {
        tab_ok: attrs.tab_ok,
        force_tab: attrs.force_tab,
        tables: &attrs.tables,
    };
    let cel_seg = celestial_axes(CelestialAxesArgs {
        tab,
        fs,
        dim,
        wperm: &mut wperm,
        s,
        store: &mut store,
        axis_done: &mut axis_done,
        isoff,
        fits_tol,
        timesys: attrs.timesys.as_deref(),
        warnings: &attrs.warnings,
        auto_order: crate::fitschan::chr_match(&attrs.fits_axis_order, "<auto>"),
    })?;

    let mut unit_remap = None;
    let spec_seg = spectral_axes(SpectralAxesArgs {
        tab,
        fs,
        dim,
        wperm: &mut wperm,
        s,
        store: &mut store,
        crvals: &crvals,
        axis_done: &mut axis_done,
        unit_remap: &mut unit_remap,
    })?;

    let other_seg = other_axes(OtherAxesArgs {
        tab,
        fs,
        dim,
        wperm: &mut wperm,
        store: &mut store,
        crvals: &mut crvals,
        axis_done: &mut axis_done,
    })?;

    let wcs_iwc: DynMapping = Box::new(CmpMap::new(cel_seg, spec_seg, Composition::Series)?);
    let wcs_iwc: DynMapping = Box::new(CmpMap::new(wcs_iwc, other_seg, Composition::Series)?);

    // Step 6: pixel→IWC = pixel→WCS ∘ WCS→IWC. C takes the pixel→WCS
    // Mapping again from the FrameSet (fitschan.c:3111-3113), which
    // `SpectralAxes` may have re-mapped by clearing a spectral Unit.
    let pixel_wcs: DynMapping = match unit_remap {
        Some(remap) => {
            let remapped: DynMapping = Box::new(CmpMap::new(
                mapping.clone_box(),
                remap,
                Composition::Series,
            )?);
            remapped.simplify()?
        }
        None => mapping.clone_box(),
    };
    let pixel_iwc: DynMapping = Box::new(CmpMap::new(pixel_wcs, wcs_iwc, Composition::Series)?);

    // Step 7: extract CRPIX / CD / PC / CDELT (and SIP if enabled)
    // via make_int_world. Mirrors C:2870-2871.
    // Only FITS-WCS writes SIP coefficients (fitschan.c `AddVersion`).
    let sip_ok = encoding == Encoding::FitsWcs && attrs.sip_ok;
    let ok = make_int_world(
        pixel_iwc.as_ref(),
        fs.current(),
        &wperm,
        &mut store,
        dim,
        fits_tol,
        sip_ok,
    )?;

    // Step 8: post-processing, which only means anything for a
    // description Step 7 managed to build. Mirrors C's `if( ret )` at
    // fitschan.c:3069, guarding WCSNAME, the CRVAL snap and the CRPIX
    // rounding alike.
    if ok {
        // (a) Store the WCS Frame's Domain as WCSNAME when explicitly set.
        //     Mirrors C:2892-2895 (which uses astTestDomain). Each Frame
        //     class returns true from `test_domain` only when its domain
        //     attribute has been set by the user, distinguishing that
        //     from the per-class default ("SKY", "SPECTRUM", "TIME", …).
        //     Don't overwrite a value sky_sys already populated.
        if store.wcsname.is_none() {
            let cur = fs.current();
            if cur.test_domain() {
                let d = cur.domain();
                if !d.is_empty() {
                    store.wcsname = Some(d.to_string());
                }
            }
        }

        // The UT1-UTC correction (in days) and the TAI-UTC correction, if
        // set, for the primary description only (fitschan.c:3144). No
        // encoding writes them.
        if s == ' ' {
            let cur = fs.current();
            if cur.test_dut1() {
                store.dut1 = Some(cur.dut1() / 86_400.0);
            }
            if cur.test_dtai() {
                store.dtai = Some(cur.dtai());
            }
        }

        // (b) Snap small-CRVAL residue to zero (when |CRVAL| is much
        //     smaller than the per-pixel scale). Mirrors C:2920-2942.
        snap_small_crval(&mut store, &wperm, nwcs);

        // (c) Round the CRPIX values of the pixel axes.
        round_crpix(&mut store, fs.base().naxes());
    }

    // (d) FITS-CLASS spatial-CRVAL adjustment when the spatial pixel
    //     axes are degenerate. Mirrors fitschan.c:6552-6583 inside
    //     CLASSFromStore. Done here (rather than in the enc_class
    //     writer) because it mutates the FitsStore based on the
    //     FrameSet, which the writer does not have access to.
    if matches!(encoding, Encoding::FitsClass) {
        class_adjust_spatial_crval(fs, &mut store, dim, &wperm)?;
    }

    Ok((store, ok))
}

/// Mirrors C `MakeFitsFrameSet` (fitschan.c:21194) — the writer-side
/// preconditioning that ensures the FrameSet matches FITS-WCS paper
/// requirements before per-axis encoding runs.
///
/// Currently models only the SpecFrame/SkyFrame fiducial propagation:
/// when the WCS Frame contains both a SpecFrame and a SkyFrame, the
/// SpecFrame's RefRA/RefDec are overwritten with the celestial axes'
/// fiducial position (computed via the WcsMap), through the FrameSet
/// integrity machinery — which re-fuses the pixel→spec mapping. C
/// always overwrites RefRA/RefDec when both attributes are already
/// set and a SkyFrame is present (see fitschan.c:21455-21620); we
/// mirror that exactly.
///
/// The other branches of C `MakeFitsFrameSet` — adding new sky axes
/// when the SpecFrame has RefRA/RefDec but no SkyFrame, and remapping
/// non-SkyFrame celestial axes from radians to degrees — are
/// out-of-scope for the current fixture coverage and tracked in
/// docs/issues/fset_to_store-port-gaps.md.
pub(crate) fn make_fits_frameset(fs: &FrameSet, encoding: Encoding) -> AstResult<Option<FrameSet>> {
    use crate::fitschan::fset_to_store::celestial_axes;
    use crate::frames::{SkySystem, SpecFrame};

    // C `MakeFitsFrameSet` (fitschan.c:21345-21416) first walks every
    // WCS axis and, for any axis that is neither a SpecFrame nor an
    // `IsASkyFrame` (Domain == "SKY") axis, remaps it from its internal
    // units into its external units. The only axes that reach this in
    // our fixtures are offset SkyFrame axes (Domain == SKY_ORIGIN /
    // SKY_POLE), whose internal "rad" must be converted to external
    // "deg" so the extracted CD matrix is in degrees. Apply that remap
    // first, rebuilding `owned` as a fresh pixel→(remapped WCS)
    // FrameSet, exactly as C does.
    let mut owned = apply_unit_remap(fs)?;

    // Locate spec/sky in the world frame. Walk the axes via
    // primary_frame, in case the world frame is a CmpFrame whose
    // children are themselves CmpFrames.
    let nwcs = owned.current().naxes();
    let mut spec_axis: Option<usize> = None;
    let mut sky_lon: Option<usize> = None;
    let mut sky_lat: Option<usize> = None;
    // The first SkyFrame found, by address: a second, different one means C's
    // MakeFitsFrameSet gives no FrameSet.
    let mut sky_frame: Option<*const ()> = None;
    for iax in 0..nwcs {
        let (pframe, paxis) = owned.current().primary_frame(iax);
        if pframe.as_any().downcast_ref::<SpecFrame>().is_some()
            || pframe
                .as_any()
                .downcast_ref::<crate::frames::DSBSpecFrame>()
                .is_some()
        {
            if spec_axis.is_some() {
                // C's MakeFitsFrameSet gives no FrameSet for a second
                // SpecFrame, so this description is not written.
                return Ok(None);
            }
            spec_axis = Some(iax);
        } else if celestial_axes::is_a_sky_frame(pframe) {
            let this = std::ptr::from_ref(pframe).cast::<()>();
            if sky_frame.is_some_and(|first| first != this) {
                return Ok(None);
            }
            sky_frame = Some(this);
            if paxis == 0 {
                sky_lon = Some(iax);
            } else {
                sky_lat = Some(iax);
            }
        }
    }

    // Only proceed when both a SpecFrame and a SkyFrame (lon+lat) are
    // present. Mirrors C's gate at fitschan.c:21455-21462 (in the
    // `else` branch where both RefRA AND RefDec are already set —
    // which for our wcsconv fixtures is always the case when a
    // DSBSpecFrame is present in the .ast).
    let (Some(_spec_iax), Some(ilon), Some(ilat)) = (spec_axis, sky_lon, sky_lat) else {
        return Ok(Some(owned));
    };

    // C gate at fitschan.c:21455-21462: only proceed into the
    // RefRA/RefDec-overwrite branch if both attributes are already
    // explicitly set on the SpecFrame. Without this gate we trigger a
    // FrameSet integrity remap on every SpecFrame+SkyFrame fixture —
    // which is fine when SpecFrame::map_from collapses to identity
    // for a no-op RefRA change, but produces a non-trivial SpecMap
    // once MakeSpecMapping mirrors the C non-trivial step3+step6
    // behavior (cf. specframe.c:2750-2754 + 2823+2847).
    let has_ref_radec = peek_spec(owned.current())
        .map(|s| s.test_ref_ra() && s.test_ref_dec())
        .unwrap_or(false);
    if !has_ref_radec {
        return Ok(Some(owned));
    }

    // Save the SkyFrame's System / Equinox is-set state plus the
    // current values so we can restore them after computing the
    // FK5/J2000 fiducial. Mirrors C:21446-21459 — C uses `astTest`
    // and only re-sets the attribute if it was originally set.
    // We must not silently "restore" an unset attribute by calling
    // set_*: that would mark it as explicitly set with the default
    // value, which then trips downstream attribute-test gates (e.g.
    // `astTestEpoch` in SkySys at fitschan.c:29832, which controls
    // whether MJD-OBS is emitted).
    //
    // Epoch is intentionally NOT touched here — C's
    // MakeFitsFrameSet (fitschan.c:21552-21616) only saves and
    // restores System and Equinox on the celestial axes; it never
    // reaches Epoch.
    let (orig_sys_set, orig_sys, orig_eqn_set, orig_equinox) = {
        let cur = owned.current();
        let Some(sky) = peek_sky(cur) else {
            return Ok(Some(owned));
        };
        (
            sky.test_system(),
            sky.system(),
            sky.test_equinox(),
            sky.equinox_mjd(),
        )
    };

    // Step 1: switch SkyFrame to FK5/J2000 via FrameSet integrity.
    // The CmpFrame::map_from delta picks up the SkyFrame change and
    // re-fuses the pixel→world mapping so the celestial axes now
    // produce FK5 J2000 RA/Dec. Mirrors C:21452-21459 (which sets
    // System and Equinox via astSetC on the FrameSet — Epoch is
    // intentionally not touched).
    owned.with_integrity(|cur| {
        if let Some(sky) = sky_mut(cur) {
            sky.set_system(SkySystem::Fk5);
            sky.set_equinox_year(2000.0);
        }
        Ok(())
    })?;

    // Step 2: compute the celestial fiducial via SplitMap +
    // GetFiducialWCS. Mirrors C:21468-21474. SplitMap finds the
    // (map1, WcsMap, map3) triple within the pixel→WCS mapping;
    // GetFiducialWCS feeds the WcsMap's native fiducial through
    // map3 to land in the celestial Frame.
    // Helper: restore SkyFrame system/equinox to their pre-step-1
    // is-set state. Mirrors C:21503-21505 — only re-set attributes
    // that were originally set; clear those that weren't, so the
    // FK5/J2000 override doesn't leak as an explicit value.
    let restore_sky = |cur: &mut dyn crate::frames::Frame| -> AstResult<()> {
        if let Some(sky) = sky_mut(cur) {
            if orig_sys_set {
                sky.set_system(orig_sys);
            } else {
                sky.set_system(orig_sys);
                sky.clear_system();
            }
            if orig_eqn_set {
                sky.set_equinox_mjd(orig_equinox);
            } else {
                sky.clear_equinox();
            }
        }
        Ok(())
    };

    let mapping = owned.mapping(FrameRef::Base, FrameRef::Current)?;
    let Some((_map1, wcsmap, map3)) = celestial_axes::split_map(mapping.as_ref(), ilon, ilat)?
    else {
        // No WcsMap found — celestial axes have no reference point;
        // C falls through and returns the FrameSet as-is. Restore
        // the SkyFrame's original system/equinox first so we don't
        // leak the FK5/J2000 override.
        owned.with_integrity(restore_sky)?;
        return Ok(Some(owned));
    };

    let fid = fiducial::get_fiducial_wcs(&wcsmap, map3.as_ref(), ilon, ilat)?;
    // With no fiducial point C's MakeFitsFrameSet gives no FrameSet.
    let Some((reflon, reflat)) = fid else {
        return Ok(None);
    };

    // Step 3: set RefRA/RefDec on the SpecFrame via FrameSet
    // integrity. The SpecFrame::map_from delta for RefRA/RefDec is
    // generally identity (these only affect rest-frame conversions),
    // but going through FrameSet integrity matches C's flow and
    // ensures any future SpecFrame integrity logic kicks in. Mirrors
    // C:21483-21484.
    //
    // C uses `astSetC(tfs, "RefRA", astFormat(tfs, ilon, reflon))`, but
    // upstream (fitschan.c, commit ad04291c) temporarily raises the
    // SkyFrame's Digits to 20 before the format/unformat round-trip so no
    // precision is lost. The net effect is that the SpecFrame receives the
    // full-precision fiducial position, so we set the values directly
    // rather than replaying a lossy default-precision round-trip.
    //
    // Normalize to AST's canonical ranges: RA in `[0, 2π)` (via `eraAnp`),
    // Dec in `(-π, π]` (via `eraAnpm`). Without this, the SlaMap output's
    // `(-π, π]` RA representation gives a different f64 from C's `[0, 2π)`
    // one, perturbing the downstream VELOSYS for sources near RA≈0/2π.
    use crate::frames::skyaxis::{normalise_dec, normalise_ra};
    let (reflon_quant, reflat_quant) = (normalise_ra(reflon), normalise_dec(reflat));

    owned.with_integrity(|cur| {
        if let Some(spec) = spec_mut(cur) {
            spec.set_ref_ra(reflon_quant);
            spec.set_ref_dec(reflat_quant);
        }
        Ok(())
    })?;

    // Step 4: restore SkyFrame's original system/equinox is-set
    // state. Mirrors C:21503-21505.
    owned.with_integrity(restore_sky)?;

    // Step 5 (fitschan.c:21628 → AddEncodingFrame at fitschan.c:2504):
    // per-encoding postprocessing. For FITS-CLASS this swaps the
    // current Frame for a CmpFrame(SpecFrame{Freq,Source,Hz},
    // SkyFrame{FK5/FK4/Galactic}) so the downstream FitsStore
    // extraction sees Source-rest-frame Hz CRVALs.
    if matches!(encoding, Encoding::FitsClass) {
        add_encoding_frame_class(&mut owned)?;
    }

    Ok(Some(owned))
}

/// Mirrors the unit-remap pass of C `MakeFitsFrameSet`
/// (fitschan.c:21345-21431): for every WCS axis that is neither a
/// SpecFrame axis nor an `IsASkyFrame` (Domain == "SKY") axis, convert
/// the axis from its internal units to its external units. The per-axis
/// conversions are composed into a parallel `remap`; if the simplified
/// `remap` is non-trivial it is appended (in series) to the pixel→WCS
/// Mapping, and a fresh two-Frame FrameSet (pixel base, remapped WCS
/// current) is returned. Otherwise the supplied FrameSet is cloned
/// unchanged.
///
/// In our fixtures the only axes that trigger a conversion are offset
/// SkyFrame axes (Domain == SKY_ORIGIN / SKY_POLE): their internal
/// "rad" maps to external "deg" via a ZoomMap(DR2D), which is what
/// turns the radian-valued pixel→offset-sky Mapping into the
/// degree-valued one whose CD matrix the writer extracts.
fn apply_unit_remap(fs: &FrameSet) -> AstResult<FrameSet> {
    use crate::frames::{DSBSpecFrame, SpecFrame};
    use crate::mappings::{Composition, UnitMap, ZoomMap};

    const DR2D: f64 = 180.0 / std::f64::consts::PI;

    let wcsfrm = fs.current();
    let nwcs = wcsfrm.naxes();

    // Build a parallel CmpMap of per-axis unit conversions. Mirrors
    // C's `remap` accumulator (fitschan.c:21417-21429).
    let mut remap: Option<DynMapping> = None;
    let mut any_remap = false;
    for iax in 0..nwcs {
        let (pframe, paxis_0) = wcsfrm.primary_frame(iax);
        let paxis_1 = paxis_0 + 1;

        // Skip SpecFrame and IsASkyFrame (Domain == "SKY") axes — they
        // are handled elsewhere. Mirrors C's `astIsASpecFrame` /
        // `IsASkyFrame` branches (fitschan.c:21353-21374).
        let is_spec = pframe.as_any().is::<SpecFrame>() || pframe.as_any().is::<DSBSpecFrame>();
        let is_sky_domain = pframe.as_any().is::<crate::frames::SkyFrame>()
            && crate::frames::Frame::domain(pframe) == "SKY";

        let axmap: DynMapping = if is_spec || is_sky_domain {
            Box::new(UnitMap::new(1)?)
        } else {
            let extunit = pframe.unit(paxis_1)?;
            let intunit = pframe.internal_unit(paxis_1)?;
            if intunit == extunit {
                Box::new(UnitMap::new(1)?)
            } else if let Some(umap) = crate::units::unit_mapper(&intunit, &extunit)? {
                any_remap = true;
                umap
            } else if intunit == "rad" {
                // C fallback (fitschan.c:21400-21410): when the unit
                // mapper fails and the internal unit is "rad", convert
                // radians to external degrees via a ZoomMap(DR2D).
                any_remap = true;
                Box::new(ZoomMap::new(1, DR2D)?)
            } else {
                Box::new(UnitMap::new(1)?)
            }
        };

        remap = Some(match remap.take() {
            None => axmap,
            Some(prev) => Box::new(CmpMap::new(prev, axmap, Composition::Parallel)?),
        });
    }

    // If no axis needed remapping, the FrameSet is used as-is.
    if !any_remap {
        return Ok(fs.clone());
    }

    let remap = match remap {
        Some(m) => m.simplify()?,
        None => return Ok(fs.clone()),
    };
    if remap.as_any().is::<UnitMap>() {
        return Ok(fs.clone());
    }

    // Build the pixel→(remapped WCS) Mapping and a fresh two-Frame
    // FrameSet, mirroring C's `astFrameSet(pixfrm, …)` +
    // `astAddFrame(ret, AST__BASE, map, wcsfrm)` (fitschan.c:21636-21671
    // for the no-SpecFrame return path).
    let map = fs.mapping(FrameRef::Base, FrameRef::Current)?;
    let new_map: DynMapping = Box::new(CmpMap::new(map, remap, Composition::Series)?);
    let pixfrm = fs.base().snapshot();
    let wcsfrm_owned = fs.current().snapshot();
    let mut ret = FrameSet::new(pixfrm);
    ret.add_frame(FrameRef::Base, new_map, wcsfrm_owned)?;
    Ok(ret)
}

/// Mirrors C `AddEncodingFrame` (fitschan.c:2428) for the FITS-CLASS
/// branch (lines 2433-2513).
///
/// When the FrameSet's current Frame contains both a SpecFrame and a
/// SkyFrame component, build a new `CmpFrame(SpecFrame{Freq,Source,
/// Hz}, SkyFrame{FK5/FK4/Galactic})` and add it as the new current
/// Frame.
///
/// The C path uses `astConvert(curfrm, cmpfrm)` to compute the
/// CmpFrame→CmpFrame conversion Mapping; that walks each component
/// pair and composes the per-component conversions in parallel. Our
/// CmpFrame::convert today returns a UnitMap for same-axes targets,
/// which would defeat the purpose. Instead we go a step lower:
/// compute the per-component Mappings (SpecFrame→SpecFrame using the
/// existing `SpecFrame::convert`, SkyFrame→SkyFrame using
/// `SkyFrame::convert`) and parallel-compose them via CmpMap. The
/// resulting Mapping shifts the CRVAL through the SpecMap chain that
/// converts Barycentric Hz to Source Hz.
fn add_encoding_frame_class(fs: &mut FrameSet) -> AstResult<()> {
    use crate::frames::{
        CmpFrame, DSBSpecFrame, SkyFrame, SkySystem, SpecFrame, SpecSystem, StdOfRest,
    };

    // Locate SpecFrame and SkyFrame components in the current Frame
    // by walking primary frames and copying the first match of each
    // (mirrors C:2440-2448 — `astPrimaryFrame` + `astCopy(pfrm)`).
    let cfrm_naxes = fs.current().naxes();
    let mut matched_spec: Option<SpecFrame> = None;
    // When the matched spectral frame is a DSBSpecFrame, keep the full
    // DSBSpecFrame so the encoding Frame stays dual-sideband — C copies
    // the primary frame (`astCopy(pfrm)`, fitschan.c:2512), and since
    // `astIsASpecFrame` is true for a DSBSpecFrame the copy preserves the
    // sideband attributes. The downstream IMAGFREQ extraction
    // (spectral_axes) relies on this.
    let mut matched_dsb: Option<DSBSpecFrame> = None;
    let mut matched_sky: Option<SkyFrame> = None;
    for iax in 0..cfrm_naxes {
        let (pframe, _) = crate::frames::specframe::primary_frame_walk(fs.current(), iax);
        if matched_spec.is_none() {
            if let Some(dsb) = pframe.as_any().downcast_ref::<DSBSpecFrame>() {
                matched_spec = Some(dsb.spec().clone());
                matched_dsb = Some(dsb.clone());
            } else if let Some(spec) = pframe.as_any().downcast_ref::<SpecFrame>() {
                matched_spec = Some(spec.clone());
            }
        }
        if matched_sky.is_none()
            && celestial_axes::is_a_sky_frame(pframe)
            && let Some(sky) = pframe.as_any().downcast_ref::<SkyFrame>()
        {
            matched_sky = Some(sky.clone());
        }
    }

    // Cannot proceed without both components. Mirrors C:2451.
    let (Some(matched_spec), Some(matched_sky)) = (matched_spec, matched_sky) else {
        return Ok(());
    };

    // Build the Source-Hz target SpecFrame: a copy of the matched
    // SpecFrame with System=Freq, StdOfRest=Source, Unit=Hz forced
    // (C:2456-2463).
    let mut source_spec = matched_spec.clone();
    source_spec.set_system(SpecSystem::Freq)?;
    source_spec.set_std_of_rest(StdOfRest::Source)?;
    source_spec.set_unit(1, "Hz")?;

    // The spectral component of the canonical template: a DSBSpecFrame
    // (preserving IF / Dsbcenter / SideBand) when the matched frame was
    // dual-sideband, else the plain SpecFrame. Mirrors C copying the
    // primary frame and forcing its System/StdOfRest/Unit while keeping
    // the original class (fitschan.c:2512-2532).
    let source_spec_frame: crate::frames::DynFrame = if let Some(dsb) = &matched_dsb {
        let mut d = dsb.clone();
        *d.spec_mut() = source_spec.clone();
        Box::new(d)
    } else {
        Box::new(source_spec.clone())
    };

    // Build a CLASS-acceptable target SkyFrame (C:2466-2477):
    // System ∈ {FK4, FK5, Galactic}; FK5 ⇒ J2000.0; FK4 ⇒ B1950.0.
    let mut target_sky = matched_sky.clone();
    let sys = target_sky.system();
    let class_sys = match sys {
        SkySystem::Fk4 | SkySystem::Fk5 | SkySystem::Galactic => sys,
        _ => SkySystem::Fk5,
    };
    if class_sys != sys {
        target_sky.set_system(class_sys);
    }
    match class_sys {
        SkySystem::Fk5 => target_sky.set_equinox_mjd(51544.5), // J2000.0
        SkySystem::Fk4 => target_sky.set_equinox_mjd(33281.92345905), // B1950.0
        _ => {}
    }

    // Combine the spectral and celestial Frames into a single
    // canonical CmpFrame with the spectral axis first. Mirrors C
    // `astCmpFrame( specfrm, skyfrm, "" )` (fitschan.c:2550).
    let cmpfrm: crate::frames::DynFrame =
        Box::new(CmpFrame::new(source_spec_frame, Box::new(target_sky))?);

    // Convert the current Frame to the canonical template via the
    // generic frame-conversion machinery. Mirrors C `astConvert( cfrm,
    // cmpfrm, "" )` (fitschan.c:2554). The conversion FrameSet's
    // base→current Mapping carries any axis permutation needed to take
    // the current Frame's external (FITS) axis order into the template's
    // (spec, sky) component order, so the new current Frame and Mapping
    // honor the original CmpFrame permutation — unlike a hand-built
    // per-component parallel CmpMap, which would assume the components
    // are already in physical order and silently drop the permutation.
    let Some(fsconv) = crate::frames::find_frame::convert(fs.current(), cmpfrm.as_ref(), &[])?
    else {
        return Ok(());
    };
    let map = fsconv.mapping(FrameRef::Base, FrameRef::Current)?;
    let newfrm = fsconv.frame(FrameRef::Current)?.snapshot();

    // Add the new Frame as the new current. Subsequent extraction
    // (CelestialAxes/SpectralAxes) operates on this new Frame. Mirrors
    // C `astAddFrame( fs, AST__CURRENT, map, newfrm )` (fitschan.c:2567).
    fs.add_frame(FrameRef::Current, map, newfrm)?;

    Ok(())
}

/// Clear the `SkyRefIs` attribute (reset to its default `Ignored`) on
/// the first offset SkyFrame found within `frame`, recursing through
/// any enclosing CmpFrame. Mirrors C `astClear(fs, "SkyRefIs")` in the
/// negative-`isoff` branch of `AddVersion` (fitschan.c:2869). Run
/// through FrameSet integrity so the SkyFrame is re-mapped to absolute
/// coordinates.
fn clear_offset_sky_ref_is(frame: &mut dyn crate::frames::Frame) {
    use crate::frames::{CmpFrame, SkyFrame};
    if let Some(sky) = frame.as_any_mut().downcast_mut::<SkyFrame>() {
        sky.clear_sky_ref_is();
        return;
    }
    if let Some(cmp) = frame.as_any_mut().downcast_mut::<CmpFrame>() {
        clear_offset_sky_ref_is(cmp.frame1_mut());
        clear_offset_sky_ref_is(cmp.frame2_mut());
    }
}

/// The SkyRefIs value of the first SkyFrame in `frame`, searching a
/// CmpFrame's components in order, as C's `astGetC( fs, "SkyRefIs" )`
/// reaches it.
fn offset_sky_ref_is(frame: &dyn crate::frames::Frame) -> Option<crate::frames::SkyRefIs> {
    use crate::frames::{CmpFrame, SkyFrame};
    if let Some(sky) = frame.as_any().downcast_ref::<SkyFrame>() {
        return Some(sky.sky_ref_is());
    }
    let cmp = frame.as_any().downcast_ref::<CmpFrame>()?;
    offset_sky_ref_is(cmp.frame1()).or_else(|| offset_sky_ref_is(cmp.frame2()))
}

fn peek_spec(frame: &dyn crate::frames::Frame) -> Option<&crate::frames::SpecFrame> {
    use crate::frames::{CmpFrame, DSBSpecFrame, SpecFrame};
    if let Some(s) = frame.as_any().downcast_ref::<SpecFrame>() {
        return Some(s);
    }
    if let Some(d) = frame.as_any().downcast_ref::<DSBSpecFrame>() {
        return Some(d.spec());
    }
    if let Some(cmp) = frame.as_any().downcast_ref::<CmpFrame>() {
        if let Some(s) = peek_spec(cmp.frame1()) {
            return Some(s);
        }
        return peek_spec(cmp.frame2());
    }
    None
}

fn peek_sky(frame: &dyn crate::frames::Frame) -> Option<&crate::frames::SkyFrame> {
    use crate::frames::{CmpFrame, SkyFrame};
    if let Some(s) = frame.as_any().downcast_ref::<SkyFrame>() {
        return Some(s);
    }
    if let Some(cmp) = frame.as_any().downcast_ref::<CmpFrame>() {
        if let Some(s) = peek_sky(cmp.frame1()) {
            return Some(s);
        }
        return peek_sky(cmp.frame2());
    }
    None
}

fn spec_mut(frame: &mut dyn crate::frames::Frame) -> Option<&mut crate::frames::SpecFrame> {
    use crate::frames::{CmpFrame, DSBSpecFrame, SpecFrame};
    if frame.as_any().downcast_ref::<SpecFrame>().is_some() {
        return frame.as_any_mut().downcast_mut::<SpecFrame>();
    }
    if frame.as_any().downcast_ref::<DSBSpecFrame>().is_some() {
        return frame
            .as_any_mut()
            .downcast_mut::<DSBSpecFrame>()
            .map(|d| d.spec_mut());
    }
    if let Some(cmp) = frame.as_any_mut().downcast_mut::<CmpFrame>() {
        let pick_first = peek_spec(cmp.frame1()).is_some();
        if pick_first {
            return spec_mut(cmp.frame1_mut());
        }
        return spec_mut(cmp.frame2_mut());
    }
    None
}

fn sky_mut(frame: &mut dyn crate::frames::Frame) -> Option<&mut crate::frames::SkyFrame> {
    use crate::frames::{CmpFrame, SkyFrame};
    if frame.as_any().downcast_ref::<SkyFrame>().is_some() {
        return frame.as_any_mut().downcast_mut::<SkyFrame>();
    }
    if let Some(cmp) = frame.as_any_mut().downcast_mut::<CmpFrame>() {
        let pick_first = peek_sky(cmp.frame1()).is_some();
        if pick_first {
            return sky_mut(cmp.frame1_mut());
        }
        return sky_mut(cmp.frame2_mut());
    }
    None
}

/// For each WCS axis: if `|CRVAL| < sqrt(DBL_EPSILON · cdelt²)`, set
/// CRVAL = 0. The squared-pixel-scale `cdelt2` multiplies the squared
/// CDELT by the squared L2 norm of the PC row. Mirrors fitschan.c:2989-3011.
fn snap_small_crval(store: &mut FitsStore, wperm: &[usize], nwcs: usize) {
    for iax in 0..nwcs {
        let fits_i = wperm[iax];
        let Some(crval) = store.crval.get(fits_i).copied().flatten() else {
            continue;
        };
        // L2 norm² of the PC row (defaulted to identity).
        let mut row_norm2 = 0.0_f64;
        for fits_j in 0..nwcs {
            let pc = store
                .pc
                .get(fits_i)
                .and_then(|row| row.get(fits_j))
                .copied()
                .flatten()
                .unwrap_or(if fits_i == fits_j { 1.0 } else { 0.0 });
            row_norm2 += pc * pc;
        }
        let cdelt = store.cdelt.get(fits_i).copied().flatten().unwrap_or(1.0);
        let cdelt2 = row_norm2 * cdelt * cdelt;
        if crval.abs() < crate::math::sqrt(f64::EPSILON * cdelt2) {
            store.crval[fits_i] = Some(0.0);
        }
    }
}

/// Find longitude / latitude / spectral axis indices in a FitsStore by
/// inspecting CTYPE prefixes. Mirrors `fitschan.c::FindLonLatSpecAxes`
/// (line 10571). Returns `(axlon, axlat, axspec)`, each `None` when no
/// matching axis is found.
fn find_lon_lat_spec_axes(store: &FitsStore) -> (Option<usize>, Option<usize>, Option<usize>) {
    let mut axlon: Option<usize> = None;
    let mut axlat: Option<usize> = None;
    let mut axspec: Option<usize> = None;
    let wcsaxes = store.wcsaxes.unwrap_or(store.naxis);
    let nax = wcsaxes.min(store.ctype.len());
    for i in 0..nax {
        let ctype = match store.ctype[i].as_deref() {
            Some(s) => s,
            None => continue,
        };
        // Spectral axes: handled by the spectral_axes writer; we
        // recognize "FREQ", "VRAD" etc. via a 4-char check on common
        // forms, plus AIPS-style "FELO-LSR" / "VELO-OBS". A simpler
        // pragmatic check matches the FITS-WCS Paper III spectral
        // CTYPE prefixes used by AST.
        let ct4: &str = if ctype.len() >= 4 { &ctype[..4] } else { ctype };
        if matches!(
            ct4,
            "FREQ" | "ENER" | "WAVN" | "VRAD" | "WAVE" | "VOPT" | "ZOPT" | "AWAV" | "VELO" | "BETA"
        ) {
            axspec = Some(i);
            continue;
        }
        // AIPS-style spectral codes "FELO-...", "VELO-..." both already
        // match the VELO branch above; explicit "FELO" prefix:
        if ctype.starts_with("FELO") {
            axspec = Some(i);
            continue;
        }
        // Celestial axes: 5th char must be '-' (e.g. "RA---TAN",
        // "GLON-TAN", "DEC--TAN"). C: ctype[4] == '-'.
        if ctype.len() <= 4 || ctype.as_bytes()[4] != b'-' {
            continue;
        }
        let b = ctype.as_bytes();
        // Longitude: "RA--", "AZ--", "xLON", "xxLN".
        let is_lon = (&b[..4] == b"RA--")
            || (&b[..4] == b"AZ--")
            || (b.len() >= 4 && &b[1..4] == b"LON")
            || (b.len() >= 4 && &b[2..4] == b"LN");
        if is_lon {
            axlon = Some(i);
            continue;
        }
        // Latitude: "DEC-", "EL--", "xLAT", "xxLT".
        let is_lat = (&b[..4] == b"DEC-")
            || (&b[..4] == b"EL--")
            || (b.len() >= 4 && &b[1..4] == b"LAT")
            || (b.len() >= 4 && &b[2..4] == b"LT");
        if is_lat {
            axlat = Some(i);
        }
    }
    (axlon, axlat, axspec)
}

/// FITS-CLASS spatial-CRVAL adjustment for degenerate spatial axes.
///
/// Mirrors `fitschan.c::CLASSFromStore` lines 6465-6496: when both
/// spatial pixel axes span exactly one pixel (`dim[axlon] == 1.0 &&
/// dim[axlat] == 1.0`), re-evaluate the WCS at pixel `(1, 1, 1)` and
/// update `store.crval[axlon]`, `store.crval[axlat]`, and the two
/// CRPIX values to put the reference at the center of the one and
/// only spatial pixel.
fn class_adjust_spatial_crval(
    fs: &FrameSet,
    store: &mut FitsStore,
    dim: &[Option<f64>],
    wperm: &[usize],
) -> AstResult<()> {
    use crate::coords::PointSet;

    let (axlon, axlat, _axspec) = find_lon_lat_spec_axes(store);
    let (Some(axlon), Some(axlat)) = (axlon, axlat) else {
        return Ok(());
    };

    if store.naxis < 3 {
        return Ok(());
    }
    let lon_is_degen = matches!(dim.get(axlon).copied().flatten(), Some(d) if d == 1.0);
    let lat_is_degen = matches!(dim.get(axlat).copied().flatten(), Some(d) if d == 1.0);
    if !(lon_is_degen && lat_is_degen) {
        return Ok(());
    }

    // Transform pixel (1, 1, 1) through pixel→WCS. The resulting xout
    // is indexed by WCS axis (output of the FrameSet mapping), not by
    // FITS axis. C uses `astHasAttribute(curfrm, "IsLonAxis(i+1)")`
    // to find which output axis is lon vs lat; we already have wperm,
    // which maps WCS axis → FITS axis, so the WCS axis whose
    // wperm[wcs_iax] == axlon is the longitude output.
    let mapping = fs.mapping(FrameRef::Base, FrameRef::Current)?;
    let nin = mapping.nin();
    let nout = mapping.nout();
    if nin < 3 || nout < 3 {
        return Ok(());
    }
    let pts = PointSet::from_rows([vec![1.0; nin]]);
    let out = mapping.transform(&pts, true)?;
    let xout = out.point(0);

    let mut lon_world_idx: Option<usize> = None;
    let mut lat_world_idx: Option<usize> = None;
    for (wi, &fi) in wperm.iter().enumerate() {
        if fi == axlon {
            lon_world_idx = Some(wi);
        } else if fi == axlat {
            lat_world_idx = Some(wi);
        }
    }
    let (Some(lon_world_idx), Some(lat_world_idx)) = (lon_world_idx, lat_world_idx) else {
        return Ok(());
    };

    let lonval_rad = xout[lon_world_idx];
    let latval_rad = xout[lat_world_idx];
    if lonval_rad == crate::constants::BAD_VALUE || latval_rad == crate::constants::BAD_VALUE {
        return Ok(());
    }
    const D2R: f64 = std::f64::consts::PI / 180.0;
    store.crval[axlon] = Some(lonval_rad / D2R);
    store.crval[axlat] = Some(latval_rad / D2R);
    store.crpix[axlon] = Some(1.0);
    store.crpix[axlat] = Some(1.0);
    Ok(())
}

/// Round the CRPIX value of each of the first `npix` axes, those that are
/// pixel axes, to the nearest millionth of a pixel.
///
/// The size of a pixel on an axis that `make_int_world` added, when there are
/// fewer pixel axes than WCS axes, is arbitrary, and may be many times the
/// change in a WCS axis value from one real pixel to the next, so that a
/// millionth of it is significant.
// C: the end of AddVersion (fitschan.c:3387).
fn round_crpix(store: &mut FitsStore, npix: usize) {
    for slot in store.crpix.iter_mut().take(npix) {
        if let Some(v) = slot {
            *slot = Some((*v * 1.0e6 + 0.5).floor() * 1.0e-6);
        }
    }
}

/// C's `FitsAxisOrder` (fitschan.c:11296): the zero-based FITS axis for
/// each axis of `wcsfrm` that the FitsAxisOrder value `attr` gives, and
/// whether it gives one (it does unless `attr` is `<auto>`; `<copy>` gives
/// the axes their own order). Each word of a list is matched, ignoring
/// case, against the axis Symbols, and the axes are numbered in the order
/// their Symbols occur; a Symbol named twice, or an axis left out, is
/// AST__ATTIN.
fn fits_axis_order(
    attr: &str,
    nwcs: usize,
    wcsfrm: &dyn crate::frames::Frame,
) -> AstResult<(Vec<usize>, bool)> {
    let mut perm: Vec<usize> = (0..nwcs).collect();
    let result = !crate::fitschan::chr_match(attr, "<auto>");
    if result && !crate::fitschan::chr_match(attr, "<copy>") {
        // C's KeyMap with KeyCase=0: one entry per Symbol, ignoring case, a
        // later axis replacing an earlier one with the same Symbol.
        let mut km: Vec<(String, i64)> = Vec::new();
        let put = |km: &mut Vec<(String, i64)>, key: &str, v: i64| {
            let key = key.to_ascii_lowercase();
            match km.iter_mut().find(|(k, _)| *k == key) {
                Some(e) => e.1 = v,
                None => km.push((key, v)),
            }
        };
        let get = |km: &Vec<(String, i64)>, key: &str| {
            let key = key.to_ascii_lowercase();
            km.iter().find(|(k, _)| *k == key).map(|e| e.1)
        };
        let mut symbols = Vec::with_capacity(nwcs);
        for i in 0..nwcs {
            let sym = wcsfrm.symbol(i + 1)?;
            put(&mut km, &sym, i as i64);
            symbols.push(sym);
        }
        let mut k = 0;
        for word in attr.split(|c: char| c.is_ascii_whitespace() || c == '\x0b') {
            if word.is_empty() {
                continue;
            }
            if let Some(j) = get(&km, word) {
                if j < 0 {
                    return Err(crate::error::AstError::new(
                        crate::error::ErrorCode::Attin,
                        format!(
                            "astWrite(fitschan): attribute FitsAxisOrder ({attr}) refers to \
                             axis {word} more than once."
                        ),
                    ));
                }
                perm[j as usize] = k;
                k += 1;
                put(&mut km, word, -1);
            }
        }
        for sym in &symbols {
            if get(&km, sym).is_some_and(|j| j >= 0) {
                return Err(crate::error::AstError::new(
                    crate::error::ErrorCode::Attin,
                    format!(
                        "astWrite(fitschan): attribute FitsAxisOrder ({attr}) does not \
                         specify a position for WCS axis '{sym}'."
                    ),
                ));
            }
        }
    }
    Ok((perm, result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constants::BAD_VALUE;
    use crate::frames::{BasicFrameBuilder, FrameSet};
    use crate::mappings::{PermMap, ShiftMap, UnitMap};

    /// Smoke test: a 2-axis BasicFrame → BasicFrame chain with no
    /// celestial / spectral axes, using a per-axis ShiftMap. Expect
    /// fset_to_store to return a populated FitsStore where
    /// other_axes covers both axes and make_int_world recovers the
    /// shift-only CRPIX/CD.
    #[test]
    fn basic_two_axis_shift() {
        let pixel = BasicFrameBuilder::new(2)
            .domain("GRID")
            .label(1, "x")
            .label(2, "y")
            .build()
            .unwrap();
        let world = BasicFrameBuilder::new(2)
            .domain("WORLD")
            .label(1, "wx")
            .label(2, "wy")
            .unit(1, "m")
            .unit(2, "m")
            .build()
            .unwrap();
        let mut fs = FrameSet::new(Box::new(pixel));
        fs.add_frame(
            FrameRef::Base,
            Box::new(ShiftMap::within_limit(vec![10.0, 20.0])),
            Box::new(world),
        )
        .unwrap();

        let dim = vec![Some(100.0), Some(100.0)];
        let (store, ok) =
            fset_to_store(&fs, &dim, Encoding::FitsWcs, ' ', WriteAttrs::default()).unwrap();
        assert!(
            ok,
            "a linear pixel\u{2192}IWC Mapping should be describable"
        );

        // Both axes should have CTYPE / CUNIT populated by other_axes.
        assert!(store.ctype[0].is_some(), "CTYPE1 should be set");
        assert!(store.ctype[1].is_some(), "CTYPE2 should be set");
        // CRPIX populated.
        assert!(store.crpix[0].is_some(), "CRPIX1 should be set");
        assert!(store.crpix[1].is_some(), "CRPIX2 should be set");
        // WCSNAME from the WORLD domain.
        assert_eq!(store.wcsname.as_deref(), Some("WORLD"));
    }

    /// Identity mapping → CRPIX lands at the central pixel
    /// `floor(0.5*(1+dim))`. With dim=100 that's 50; CRVAL is then
    /// world(50) = 50, IWC at g0 is 0, and the CRPIX solve recovers
    /// pixel coord = 50 (where IWC = 0 under the identity).
    #[test]
    fn identity_chain_yields_central_pixel_crpix() {
        let pixel = BasicFrameBuilder::new(2).domain("GRID").build().unwrap();
        let world = BasicFrameBuilder::new(2)
            .domain("WORLD")
            .label(1, "wx")
            .label(2, "wy")
            .build()
            .unwrap();
        let mut fs = FrameSet::new(Box::new(pixel));
        fs.add_frame(
            FrameRef::Base,
            Box::new(UnitMap::within_limit(2)),
            Box::new(world),
        )
        .unwrap();

        let dim = vec![Some(100.0), Some(100.0)];
        let (store, ok) =
            fset_to_store(&fs, &dim, Encoding::FitsWcs, ' ', WriteAttrs::default()).unwrap();
        assert!(
            ok,
            "a linear pixel\u{2192}IWC Mapping should be describable"
        );
        let crpix0 = store.crpix[0].unwrap();
        let crpix1 = store.crpix[1].unwrap();
        // dim=100 ⇒ g0 = floor(0.5*(1+100)) = 50.
        assert!((crpix0 - 50.0).abs() < 1e-6, "CRPIX1 = {crpix0}");
        assert!((crpix1 - 50.0).abs() < 1e-6, "CRPIX2 = {crpix1}");
    }

    /// A spatial pixel that has no sky position leaves the reference
    /// point of a FITS-CLASS store alone, as C's test for bad values does.
    #[test]
    fn class_spatial_crval_ignores_a_bad_sky_position() {
        let pixel = BasicFrameBuilder::new(3).build().unwrap();
        let world = BasicFrameBuilder::new(3).build().unwrap();
        let mut fs = FrameSet::new(Box::new(pixel));
        fs.add_frame(
            FrameRef::Base,
            Box::new(PermMap::new(&[1, 2, 3], &[1, -1, -1], &[BAD_VALUE]).unwrap()),
            Box::new(world),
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
        let dim = vec![Some(10.0), Some(1.0), Some(1.0)];

        class_adjust_spatial_crval(&fs, &mut store, &dim, &[0, 1, 2]).unwrap();
        assert_eq!(store.crval[1], Some(10.0));
        assert_eq!(store.crval[2], Some(20.0));
        assert_eq!(store.crpix[1], Some(1000.0));
        assert_eq!(store.crpix[2], Some(1000.0));
    }
}
