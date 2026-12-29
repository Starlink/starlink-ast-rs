// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Port of `fitschan.c::SIPIntWorld` (fitschan.c:31804).
//!
//! Receives a pixel→IWC `Mapping` that contains a 2-in/2-out SIP
//! `PolyMap` somewhere inside its celestial-axis sub-chain, and:
//!
//! 1. Splits out the celestial-axis sub-mapping using
//!    [`Mapping::map_split`] (mirrors `astMapSplit` of the inverted
//!    map on the lon/lat outputs).
//! 2. Walks the simplified series chain looking for a `PolyMap`.
//! 3. Verifies the pre-PolyMap mapping is a pure shift (with optional
//!    scaling) and the post-PolyMap mapping is purely linear with no
//!    shift.
//! 4. Factors any scaling into the PolyMap via [`scale_poly_inputs`]
//!    and decomposes the result via [`analyse_poly`] into shift /
//!    canonical SIP / matrix segments.
//! 5. Fits polynomials to a transformation of the PolyMap that has none,
//!    being found by iteration.
//! 6. Stores the resulting CRPIX, CD matrix, and SIP A/B/AP/BP
//!    coefficients in the supplied [`FitsStore`]. Appends `-SIP` to
//!    the celestial CTYPE values.
//! 7. Returns a fresh `Mapping` equivalent to the input but with the
//!    PolyMap replaced by its linear flank, so `make_int_world` can
//!    re-extract CRPIX / CD on the celestial axes from the linear
//!    chain.
//!
//! Returns `None` if any of the structural checks fail (wrong shape,
//! rotation in the lower flank, shift in the upper flank, no PolyMap
//! present, etc.). In that case the FitsStore is left untouched.

#![allow(clippy::needless_range_loop)]

use crate::coords::PointSet;
use crate::error::AstResult;
use crate::fitschan::fits_store::FitsStore;
use crate::fitschan::sip_inverse::sip_inverse;
use crate::mappings::helpers::analyse_poly::analyse_poly;
use crate::mappings::helpers::scale_poly_inputs::scale_poly_inputs;
use crate::mappings::{
    CmpMap, Composition, DynMapping, Mapping, PermMap, PolyMap, PolyTerm, ShiftMap, UnitMap,
};

use crate::constants::BAD_VALUE;

/// Outputs returned by [`sip_int_world`] on success.
///
/// `inaxes` are the two 0-based input indices of the *original* map
/// that feed the celestial output pair (mirrors C's returned
/// `inaxes[2]`). `crpix` is in pixel coords (the origin of the
/// PolyMap's inputs). `cd[0..4]` is row-major
/// `(CDlon_j1, CDlon_j2, CDlat_j1, CDlat_j2)` where `j1 = inaxes[0]`
/// and `j2 = inaxes[1]`.
#[derive(Debug)]
pub(crate) struct SipResult {
    /// The supplied mapping with its celestial-axis PolyMap removed
    /// and replaced by the linear flanks (and any non-celestial axes
    /// preserved). Caller can re-fit CRPIX / CD on this stripped form.
    pub stripped: DynMapping,
    /// The two 0-based input indices that feed the celestial outputs.
    pub in_axes: [usize; 2],
    /// CRPIX values for `in_axes[0]` and `in_axes[1]` (pixel coords).
    pub crpix: [f64; 2],
    /// CD matrix elements: `[CDlon_j1, CDlon_j2, CDlat_j1, CDlat_j2]`.
    pub cd: [f64; 4],
}

/// Linear-fit gates from `astLinearApprox`.
const LINFIT_TOL: f64 = 1.0e-7;

/// Default sample-box edge when `dim` is unknown — mirrors C's
/// `if (ubnd == AST__BAD) ubnd = 1000.0`.
const DEFAULT_DIM: f64 = 1000.0;

/// Port of `fitschan.c::SIPIntWorld`.
///
/// `map` — pixel→IWC mapping.
/// `tol` — pixel-space tolerance for the linear-approximation gate.
/// `lonax` / `latax` — 0-based output indices of celestial lon / lat.
/// `dim` — pixel-axis lengths (`None` for unknown).
/// `store` — FitsStore to write SIP A/B/AP/BP coefficients into and
///   to which the `-SIP` CTYPE suffix is appended.
///
/// On success returns `Some(SipResult)`. On any structural failure
/// returns `None`; the store is mutated only when `Some` is returned.
pub(crate) fn sip_int_world(
    map: &dyn Mapping,
    tol: f64,
    lonax: usize,
    latax: usize,
    store: &mut FitsStore,
    dim: &[Option<f64>],
) -> AstResult<Option<SipResult>> {
    let nin = map.nin();
    let nout = map.nout();

    // Both transformations must be defined (mirrors C:28663).
    if !map.has_forward() || !map.has_inverse() {
        return Ok(None);
    }

    // Step 1: invert the supplied map and split on the celestial output
    // pair (which after inversion are inputs lonax/latax of the inverse).
    // Then invert it back.
    //
    // We can do this without mutating the supplied map by working on a
    // clone. Mirrors C's astInvert/astMapSplit/astInvert dance, but
    // structural rather than stateful.
    let mut inverted = map.clone_box();
    inverted.invert();
    // 0-based axis indices throughout this port (matches C's protected
    // astMapSplit), so call the zero-based method directly.
    let split = inverted.map_split_zero_based(&[lonax, latax])?;
    drop(inverted); // free clone before next step.

    let (inax1, mut tmap1) = match split {
        Some((axes, m)) if m.nout() == 2 => (axes, m),
        _ => return Ok(None),
    };
    // tmap1 is currently the inverse direction; flip it back so
    // tmap1 maps inax1 inputs (pixel) → (lon, lat) outputs.
    tmap1.invert();

    if inax1.len() != 2 {
        return Ok(None);
    }
    let in_axes = [inax1[0], inax1[1]];

    // Step 2: simplify and flatten the celestial-axis sub-mapping
    // into a list of series mappings.
    //
    // C reaches this through `astSimplify` before `astMapList`, and the
    // reduction that matters here — consolidating a PolyMap's duplicate terms
    // so the SIP identity term is folded into one coefficient — happens in the
    // merge loop.
    let smap = tmap1.simplify()?;
    let chain = crate::mappings::simplify::flatten(smap.as_ref(), false, true)?;

    // Step 3: locate the first PolyMap in the chain, which must have two inputs
    // and two outputs.
    //
    // C skips a ChebyMap here (fitschan.c SIPIntWorld, `astIsAPolyMap &&
    // !astIsAChebyMap`): its coefficients are Chebyshev, not monomial, so the
    // SIP analysis would misread them. The downcast to `PolyMap` excludes a
    // `ChebyMap`, which is its own type, so no test of the class is needed.
    let found = chain.iter().enumerate().find_map(|(i, (m, inv, _))| {
        let mut polymap = m.as_any().downcast_ref::<PolyMap>()?.clone();
        if *inv {
            polymap.invert();
        }
        Some((i, polymap))
    });
    let Some((imap_pm, mut polymap)) = found else {
        return Ok(None);
    };
    if polymap.nin() != 2 || polymap.nout() != 2 {
        return Ok(None);
    }

    // Step 4: assemble pre-PolyMap chain into map_lower (UnitMap if empty)
    // and post-PolyMap chain into map_upper (UnitMap if empty). Each
    // sub-chain may itself need its inv flag honored.
    let mut map_lower: Option<DynMapping> = None;
    for (m, inv, _) in chain.iter().take(imap_pm) {
        let mut piece = m.clone_box();
        if *inv {
            piece.invert();
        }
        map_lower = Some(match map_lower {
            None => piece,
            Some(prev) => Box::new(CmpMap::new(prev, piece, Composition::Series)?),
        });
    }
    let mut map_upper: Option<DynMapping> = None;
    for (m, inv, _) in chain.iter().skip(imap_pm + 1) {
        let mut piece = m.clone_box();
        if *inv {
            piece.invert();
        }
        map_upper = Some(match map_upper {
            None => piece,
            Some(prev) => Box::new(CmpMap::new(prev, piece, Composition::Series)?),
        });
    }
    let mut map_lower: DynMapping = map_lower.unwrap_or_else(|| Box::new(UnitMap::within_limit(2)));
    let mut map_upper: DynMapping = map_upper.unwrap_or_else(|| Box::new(UnitMap::within_limit(2)));

    // Sanity-check shapes (mirrors C:28759).
    if map_lower.nin() != 2
        || map_lower.nout() != 2
        || map_upper.nin() != 2
        || map_upper.nout() != 2
    {
        return Ok(None);
    }

    // Step 5: linear fit of map_lower over [(0, 0), (dim_x, dim_y)].
    let (ubnd_x, ubnd_y) = sample_ubnd(dim);
    let lbnd = vec![0.0_f64, 0.0];
    let ubnd = vec![ubnd_x, ubnd_y];

    let lower_fit = match map_lower.linear_approx(&lbnd, &ubnd, tol)? {
        Some(f) => f,
        None => return Ok(None),
    };
    // fit layout: shift[0..2] | matrix[0..4] (row-major nout×nin).
    let lower_shift_x = lower_fit.shift[0];
    let lower_shift_y = lower_fit.shift[1];
    // matrix[i, j] at row-major lower_fit.matrix[i*nin + j]; with
    // nin=2, lower_matrix [m00, m01, m10, m11] = [fit[2], fit[3],
    // fit[4], fit[5]] in C's `fit` indexing.
    let m00 = lower_fit.matrix[0];
    let m01 = lower_fit.matrix[1];
    let m10 = lower_fit.matrix[2];
    let m11 = lower_fit.matrix[3];

    let scaling = (m00 - 1.0).abs() > LINFIT_TOL || (m11 - 1.0).abs() > LINFIT_TOL;
    let rotation = m01.abs() > LINFIT_TOL || m10.abs() > LINFIT_TOL;
    if rotation {
        return Ok(None);
    }

    let mut shift_x = lower_shift_x;
    let mut shift_y = lower_shift_y;
    if scaling {
        // Replace map_lower with a pure ShiftMap; absorb the scaling
        // into a re-built PolyMap via scale_poly_inputs. Mirrors
        // fitschan.c:28909-28926.
        if m00 == 0.0 || m11 == 0.0 {
            return Ok(None);
        }
        shift_x /= m00;
        shift_y /= m11;
        map_lower = Box::new(ShiftMap::new(vec![shift_x, shift_y])?);

        let scales = [m00, m11];
        polymap = match scale_poly_inputs(&polymap, &scales)? {
            Some(p) => p,
            None => return Ok(None),
        };
    }

    // Step 6: AnalysePoly factors leading shift / canonical SIP /
    // trailing matrix from the PolyMap. The analysis is of the PolyMap before
    // it was inverted, if it has been, so it cannot be used in that case.
    let decomp = if polymap.is_inverted() {
        None
    } else {
        analyse_poly(&polymap)?
    };
    if let Some(decomp) = decomp {
        // map_lower ∘ map1 (shift)
        let map1: DynMapping = Box::new(decomp.map1);
        map_lower = Box::new(CmpMap::new(map_lower, map1, Composition::Series)?);

        // map3 (matrix or unit) ∘ map_upper
        let map3: DynMapping = match decomp.map3_matrix {
            Some(mm) => Box::new(mm),
            None => Box::new(UnitMap::within_limit(2)),
        };
        map_upper = Box::new(CmpMap::new(map3, map_upper, Composition::Series)?);

        // Replace polymap with the canonical-form middle.
        polymap = decomp.map2;
    }

    // Step 7: check that map_upper is linear and introduces no shift of
    // origin, retaining the fit for the CD matrix. Mirrors
    // fitschan.c:29174-29259.
    //
    // map_upper is not reached directly from grid coordinates — map_lower
    // and the PolyMap come first — so the box over which it must be linear
    // is not the grid box Step 5 used. Derive it by pushing a 3x3 grid
    // spanning the image through both. Two further positions, one pixel
    // from the image center along each grid axis, travel with them and
    // express the supplied tolerance, which is in pixels, in map_upper's
    // output space.
    let mut samples = [[0.0_f64; 2]; 11];
    let mut isamp = 0;
    for ix in 0..3 {
        for iy in 0..3 {
            samples[isamp] = [0.5 * ix as f64 * ubnd_x, 0.5 * iy as f64 * ubnd_y];
            isamp += 1;
        }
    }
    samples[9] = [0.5 * ubnd_x + 1.0, 0.5 * ubnd_y];
    samples[10] = [0.5 * ubnd_x, 0.5 * ubnd_y + 1.0];

    let lower_out = map_lower.transform(&PointSet::from_rows(samples), true)?;
    let iwc = polymap.transform(&lower_out, true)?;

    // The bounding box of the transformed image, and the box that the image
    // covers in the input space of the PolyMap. Give up if any of the
    // positions could not be transformed, since map_upper cannot then be
    // tested over the region in which it is used.
    let samples = 0..9;
    if samples
        .clone()
        .any(|i| iwc.axis(0)[i] == BAD_VALUE || iwc.axis(1)[i] == BAD_VALUE)
    {
        return Ok(None);
    }
    let bounds = |points: &PointSet| {
        let limits = |axis: usize| {
            let values = &points.axis(axis)[samples.clone()];
            values.iter().fold((values[0], values[0]), |(lo, hi), &v| {
                (lo.min(v), hi.max(v))
            })
        };
        let ((x0, x1), (y0, y1)) = (limits(0), limits(1));
        ([x0, y0], [x1, y1])
    };
    let (lbnd_u, ubnd_u) = bounds(&iwc);
    let (lbnd_in, ubnd_in) = bounds(&lower_out);

    // Displacement in map_upper's output space produced by a one pixel
    // step in grid coordinates at the center of the image, used to convert
    // the tolerance into that space: `linear_approx` expects a
    // displacement in the output space of the Mapping it is testing,
    // whereas FitsTol is expressed in pixels.
    let centre_step = PointSet::from_rows([iwc.point(4), iwc.point(9), iwc.point(10)]);
    let stepped = map_upper.transform(&centre_step, true)?;
    let uscale = if (0..3).all(|i| {
        let pt = stepped.point(i);
        pt[0] != BAD_VALUE && pt[1] != BAD_VALUE
    }) {
        let p0 = stepped.point(0);
        let dist = |p: &[f64]| {
            crate::math::sqrt(
                crate::math::powi(p[0] - p0[0], 2) + crate::math::powi(p[1] - p0[1], 2),
            )
        };
        dist(&stepped.point(1)).max(dist(&stepped.point(2)))
    } else {
        0.0
    };
    if uscale <= 0.0 {
        return Ok(None);
    }
    let utol = tol * uscale;

    let upper_fit = match map_upper.linear_approx(&lbnd_u, &ubnd_u, utol)? {
        Some(f) => f,
        None => return Ok(None),
    };
    if upper_fit.shift[0].abs() > LINFIT_TOL || upper_fit.shift[1].abs() > LINFIT_TOL {
        return Ok(None);
    }

    // Step 8: handle non-celestial trailing axes. Mirrors
    // fitschan.c:28963-28988. When the supplied mapping has more than
    // the two celestial outputs, split out a sub-mapping that produces
    // the remaining (non-celestial) outputs so it can be put in
    // parallel with the (cleaned) celestial 2-in/2-out chain when the
    // result mapping is rebuilt.
    let mut inax2: Option<Vec<usize>> = None;
    let mut tmap2: Option<DynMapping> = None;
    if nout > 2 {
        let mut outrem: Vec<usize> = Vec::with_capacity(nout - 2);
        for iout in 0..nout {
            if iout != lonax && iout != latax {
                outrem.push(iout);
            }
        }

        // Mirrors C's astInvert/astMapSplit/astInvert dance: invert
        // map, split on `outrem` (now inputs of the inverse), invert
        // map back. We work on a clone so we don't mutate the caller's
        // mapping.
        let mut inverted2 = map.clone_box();
        inverted2.invert();
        match inverted2.map_split_zero_based(&outrem)? {
            Some((axes, mut t2)) => {
                t2.invert();
                // The remaining outputs must be fed by all the grid axes
                // that do not feed the celestial axes, and by no others,
                // since the PermMap built below uses each grid axis once
                // (fitschan.c SIPIntWorld).
                if t2.nin() != nin - 2 || axes.iter().any(|&a| a == in_axes[0] || a == in_axes[1]) {
                    return Ok(None);
                }
                inax2 = Some(axes);
                tmap2 = Some(t2);
            }
            None => return Ok(None),
        }
    } else if nout != 2 || nin != 2 {
        return Ok(None);
    }

    // Step 9: CRPIX is the grid position of the origin of the PolyMap's input
    // space, since the inputs of the polynomials in a SIP header are offsets
    // from the reference pixel. The inverse of the PolyMap is not used to find
    // the position at which IWC is zero, since the two transformations of a
    // PolyMap may not be exact inverses of each other.
    let zero_in = PointSet::from_rows([[0.0_f64, 0.0]]);
    let crpix_pts = map_lower.transform(&zero_in, false)?;
    let crpix_arr = [crpix_pts.axis(0)[0], crpix_pts.axis(1)[0]];

    // The inverse transformation may be undefined, in which case there is no
    // reference pixel and so the SIP conventions cannot describe the celestial
    // axes.
    if crpix_arr[0] == BAD_VALUE || crpix_arr[1] == BAD_VALUE {
        return Ok(None);
    }

    // Step 10: get polynomials for both directions, since some software needs
    // those for the inverse. A PolyMap has no coefficients for a
    // transformation that it finds by iteration, so fit polynomials to it over
    // the area of the image. The inverse is left out of the header if there is
    // no good fit, but the forward transformation cannot be.
    let is_area = |lbnd: &[f64; 2], ubnd: &[f64; 2]| lbnd[0] < ubnd[0] && lbnd[1] < ubnd[1];
    let mut forward = polymap.coeffs(true);
    if forward.is_empty() {
        let fitted = if is_area(&lbnd_u, &ubnd_u) {
            polymap.poly_tran(true, 0.0001, 0.01, 7, &lbnd_u, &ubnd_u)?
        } else {
            None
        };
        let Some(fitted) = fitted else {
            return Ok(None);
        };
        forward = fitted.coeffs(true);
    }
    let mut inverse = polymap.coeffs(false);
    if inverse.is_empty()
        && is_area(&lbnd_in, &ubnd_in)
        && let Some(fitted) = sip_inverse(&polymap, &lbnd_in, &ubnd_in)?
    {
        inverse = fitted.coeffs(false);
    }

    // CD matrix from the upper fit.
    let cd_arr = [
        upper_fit.matrix[0],
        upper_fit.matrix[1],
        upper_fit.matrix[2],
        upper_fit.matrix[3],
    ];

    let lon_first = in_axes[0] < in_axes[1];
    store_sip_coeffs(&forward, lon_first, [&mut store.sip_a, &mut store.sip_b]);
    store_sip_coeffs(&inverse, lon_first, [&mut store.sip_ap, &mut store.sip_bp]);

    // Step 11: append `-SIP` to celestial CTYPE. Mirrors C:28966-28983.
    append_sip_suffix(&mut store.ctype[latax]);
    append_sip_suffix(&mut store.ctype[lonax]);

    // Step 12: build the stripped result Mapping.
    // result = map_lower ∘ map_upper, then sandwich PermMaps to
    // restore the original input/output axis order.
    let mut result: DynMapping = Box::new(CmpMap::new(map_lower, map_upper, Composition::Series)?);

    if let Some(t2) = tmap2 {
        result = Box::new(CmpMap::new(result, t2, Composition::Parallel)?);
    }

    // Output PermMap (forward: from sub-mapping's output order back
    // to original). Mirrors fitschan.c:29133-29161.
    let inax2_slice: &[usize] = inax2.as_deref().unwrap_or(&[]);
    let pm_out = build_perm_outputs(nout, lonax, latax, inax2_slice)?;
    result = Box::new(CmpMap::new(result, Box::new(pm_out), Composition::Series)?);

    // Input PermMap. Mirrors fitschan.c:29163-29191.
    let pm_in = build_perm_inputs(nin, &in_axes, inax2_slice)?;
    result = Box::new(CmpMap::new(Box::new(pm_in), result, Composition::Series)?);

    Ok(Some(SipResult {
        stripped: result,
        in_axes,
        crpix: crpix_arr,
        cd: cd_arr,
    }))
}

/// Pick the upper-bound corners for the linear-approximation sample
/// box. `dim[0]` / `dim[1]` are the celestial pixel-axis lengths
/// (`None` when unknown — falls back to the C default of 1000).
fn sample_ubnd(dim: &[Option<f64>]) -> (f64, f64) {
    let x = dim.first().and_then(|d| *d).unwrap_or(DEFAULT_DIM);
    let y = dim.get(1).and_then(|d| *d).unwrap_or(DEFAULT_DIM);
    (x, y)
}

/// Append "-SIP" to the supplied CTYPE, padding/truncating to leave
/// the suffix at offset 8 (matches the C `strcpy(buf+8, "-SIP")`
/// idiom). If the slot is `None`, leaves it `None`.
fn append_sip_suffix(slot: &mut Option<String>) {
    if let Some(orig) = slot {
        let mut buf = orig.clone();
        if buf.len() > 8 {
            buf.truncate(8);
        }
        // C overwrites index 8 with '\0' first, then strcpy "-SIP" —
        // i.e. CTYPE[..8] stays as-is even if shorter than 8 (with
        // trailing zero padding the buffer in C). We match the
        // observable behavior: keep the prefix exactly, regardless of
        // length, then append "-SIP".
        buf.push_str("-SIP");
        *orig = buf;
    }
}

/// Store the coefficients `terms` of one of the transformations of a PolyMap
/// in `tables`, which are the A and B tables of the forward transformation or
/// the AP and BP tables of the inverse. Nothing is stored if there are none.
///
/// `lon_first` is `false` if the celestial axes were swapped when the Mapping
/// was split, so that the first input and output of the PolyMap are those of
/// the second pixel axis.
fn store_sip_coeffs(terms: &[PolyTerm], lon_first: bool, tables: [&mut Vec<Vec<f64>>; 2]) {
    if terms.is_empty() {
        return;
    }
    let set = |table: &mut Vec<Vec<f64>>, [i, jm]: [usize; 2], value: f64| {
        if table.len() <= i {
            table.resize(i + 1, Vec::new());
        }
        if table[i].len() <= jm {
            table[i].resize(jm + 1, BAD_VALUE);
        }
        table[i][jm] = value;
    };

    // The SIP distortion is an additive correction, rather than a direct
    // transformation, so the coefficient of the linear term for the axis that
    // is being corrected is 1.0 less than the PolyMap coefficient. It is -1.0
    // if the PolyMap has no such term.
    let linear = [[1, 0], [0, 1]];
    for (table, linear) in tables.into_iter().zip(linear) {
        table.clear();
        set(table, linear, -1.0);
        let first = linear == [1, 0];
        for term in terms
            .iter()
            .filter(|t| (t.out_axis == 1) == (first == lon_first))
        {
            let powers = if lon_first {
                [term.powers[0], term.powers[1]]
            } else {
                [term.powers[1], term.powers[0]]
            };
            let mut value = term.coeff;
            if value != BAD_VALUE && powers == linear {
                value -= 1.0;
            }
            // Powers that are not used are not included in the header.
            set(table, powers, if value != 0.0 { value } else { BAD_VALUE });
        }
    }
}

/// Build the output-side PermMap for the stripped Mapping. Mirrors
/// fitschan.c:29135-29155. The PermMap permutes the sub-mapping's
/// outputs back into the original `nout`-sized output order.
///
/// `lonax` / `latax` are the original 0-based output indices of the
/// celestial axes. `outrem` lists the other 0-based output indices
/// (only non-empty when nout > 2; empty for the 2D fixture).
fn build_perm_outputs(
    nout: usize,
    lonax: usize,
    latax: usize,
    outrem: &[usize],
) -> AstResult<PermMap> {
    // inperm: nout entries, drives the inverse direction. Following the
    // C code's external (1-based) convention, position pos in the
    // stripped sub-mapping's output corresponds to original output
    // index `inperm1[pos]`.
    let mut inperm: Vec<i64> = vec![0; nout];
    let mut outperm: Vec<i64> = vec![0; nout];

    // First two slots: lon/lat.
    inperm[0] = (lonax as i64) + 1;
    inperm[1] = (latax as i64) + 1;
    outperm[lonax] = 1;
    outperm[latax] = 2;

    for (k, &orig_out) in outrem.iter().enumerate() {
        inperm[k + 2] = (orig_out as i64) + 1;
        outperm[orig_out] = (k + 2) as i64 + 1;
    }

    PermMap::new(&inperm, &outperm, &[])
}

/// Build the input-side PermMap. Mirrors fitschan.c:29163-29189.
///
/// `inaxes` are the 0-based input indices of the original mapping
/// that produce the celestial outputs. `inax2` lists the 0-based
/// input indices for the trailing-output sub-mapping (empty for 2D).
fn build_perm_inputs(nin: usize, inaxes: &[usize; 2], inax2: &[usize]) -> AstResult<PermMap> {
    let mut inperm: Vec<i64> = vec![0; nin];
    let mut outperm: Vec<i64> = vec![0; nin];

    outperm[0] = (inaxes[0] as i64) + 1;
    outperm[1] = (inaxes[1] as i64) + 1;
    inperm[inaxes[0]] = 1;
    inperm[inaxes[1]] = 2;

    for (k, &orig_in) in inax2.iter().enumerate() {
        outperm[k + 2] = (orig_in as i64) + 1;
        inperm[orig_in] = (k + 2) as i64 + 1;
    }

    PermMap::new(&inperm, &outperm, &[])
}

#[cfg(test)]
#[allow(clippy::excessive_precision)]
mod tests {
    use super::*;
    use crate::fitschan::fits_store::sip_order;
    use crate::mappings::{MatrixMap, ShiftMap};
    use ndarray::Array2;

    /// Captured fixtures from
    /// `tools/oracle_fixtures/sip_int_world.c`. Regenerate by running
    /// `make sip_int_world && ./sip_int_world > /tmp/captured.rs`
    /// from `tools/oracle_fixtures/` and copying the output here.
    mod oracle {
        pub const BAD: f64 = -f64::MAX;

        pub mod sip_2d {
            use super::BAD;
            pub const HAS_RESULT: bool = true;
            pub const NIN: usize = 2;
            pub const NOUT: usize = 2;
            pub const LONAX: usize = 0;
            pub const LATAX: usize = 1;
            pub const TOL: f64 = 0.001;
            pub const IN_AXES: [usize; 2] = [0, 1];
            pub const CRPIX: [f64; 2] = [128.0, 128.0];
            pub const CD: [f64; 4] = [
                0.00024975688027235502,
                0.000230177809743655,
                0.00023042851926541701,
                -0.00024996577057658702,
            ];

            pub const SIP_A_ORDER: Option<usize> = Some(3);
            pub const SIP_A: &[(usize, usize, f64)] = &[
                (0, 2, 2.9656e-06),
                (0, 3, 3.7745999999999998e-09),
                (1, 1, 2.1886e-05),
                (1, 2, -1.6847e-07),
                (2, 0, -2.3862999999999998e-05),
                (2, 1, -8.5609999999999997e-09),
                (3, 0, -1.4172e-07),
            ];
            pub const SIP_B_ORDER: Option<usize> = Some(3);
            pub const SIP_B: &[(usize, usize, f64)] = &[
                (0, 2, 2.3099999999999999e-05),
                (0, 3, -1.6168e-07),
                (1, 1, -2.4386e-05),
                (1, 2, -5.7813000000000003e-09),
                (2, 0, 2.1196999999999998e-06),
                (2, 1, -1.6583e-07),
                (3, 0, -2.0249000000000002e-08),
            ];
            pub const SIP_AP_ORDER: Option<usize> = Some(3);
            pub const SIP_AP: &[(usize, usize, f64)] = &[
                (0, 1, -6.4275000000000001e-07),
                (0, 2, -2.9425000000000002e-06),
                (0, 3, -3.5819999999999998e-09),
                (1, 0, -1.4897000000013705e-05),
                (1, 1, -2.2249999999999999e-05),
                (1, 2, 1.7195e-07),
                (2, 0, 2.4145999999999999e-05),
                (2, 1, 6.7089999999999999e-09),
                (3, 0, 1.4492e-07),
            ];
            pub const SIP_BP_ORDER: Option<usize> = Some(3);
            pub const SIP_BP: &[(usize, usize, f64)] = &[
                (0, 1, -1.6588000000039571e-05),
                (0, 2, -2.3424000000000001e-05),
                (0, 3, 1.6509999999999999e-07),
                (1, 0, -2.6782999999999998e-06),
                (1, 1, 2.4752999999999998e-05),
                (1, 2, 3.8916999999999997e-09),
                (2, 0, -2.1509999999999998e-06),
                (2, 1, 1.6999999999999999e-07),
                (3, 0, 2.0482000000000001e-08),
            ];
            pub const SAMPLE_FORWARD: &[([f64; 2], [f64; 2])] = &[
                ([1.0, 1.0], [-0.060951705632033275, 0.0024812309165185911]),
                ([64.0, 64.0], [-0.030715820161024643, 0.0012503840839148805]),
                ([128.0, 128.0], [0.0, 0.0]),
                (
                    [200.0, 200.0],
                    [0.034555297681152716, -0.0014066820944042407],
                ),
                (
                    [256.0, 256.0],
                    [0.061431640322049286, -0.0025007681678297609],
                ),
            ];

            // Silence unused warnings for fixtures not yet exercised
            // by a specific test.
            #[allow(dead_code)]
            pub const _UNUSED: f64 = BAD;
        }
    }

    /// SIP coefficients from the oracle fixture, packaged as
    /// PolyTerm sets for use in test-side construction of the
    /// synthetic chain. The forward polymap is `1*x_i + Σ A/B_i_j`,
    /// matching the fixture's `sip_fwd[]` layout in the .c source.
    fn sip_2d_fwd_terms() -> Vec<PolyTerm> {
        let mut t = vec![
            PolyTerm {
                coeff: 1.0,
                powers: vec![1, 0],
                out_axis: 1,
            },
            PolyTerm {
                coeff: 1.0,
                powers: vec![0, 1],
                out_axis: 2,
            },
        ];
        // A coefficients: out_axis 1, powers (i, j).
        let a: &[(usize, usize, f64)] = &[
            (0, 2, 2.9656e-06),
            (0, 3, 3.7746e-09),
            (1, 1, 2.1886e-05),
            (1, 2, -1.6847e-07),
            (2, 0, -2.3863e-05),
            (2, 1, -8.561e-09),
            (3, 0, -1.4172e-07),
        ];
        for &(i, j, c) in a {
            t.push(PolyTerm {
                coeff: c,
                powers: vec![i, j],
                out_axis: 1,
            });
        }
        let b: &[(usize, usize, f64)] = &[
            (0, 2, 2.31e-05),
            (0, 3, -1.6168e-07),
            (1, 1, -2.4386e-05),
            (1, 2, -5.7813e-09),
            (2, 0, 2.1197e-06),
            (2, 1, -1.6583e-07),
            (3, 0, -2.0249e-08),
        ];
        for &(i, j, c) in b {
            t.push(PolyTerm {
                coeff: c,
                powers: vec![i, j],
                out_axis: 2,
            });
        }
        t
    }

    fn sip_2d_inv_terms() -> Vec<PolyTerm> {
        let mut t = vec![
            PolyTerm {
                coeff: 1.0,
                powers: vec![1, 0],
                out_axis: 1,
            },
            PolyTerm {
                coeff: 1.0,
                powers: vec![0, 1],
                out_axis: 2,
            },
        ];
        let ap: &[(usize, usize, f64)] = &[
            (0, 1, -6.4275e-07),
            (0, 2, -2.9425e-06),
            (0, 3, -3.582e-09),
            (1, 0, -1.4897e-05),
            (1, 1, -2.225e-05),
            (1, 2, 1.7195e-07),
            (2, 0, 2.4146e-05),
            (2, 1, 6.709e-09),
            (3, 0, 1.4492e-07),
        ];
        for &(i, j, c) in ap {
            t.push(PolyTerm {
                coeff: c,
                powers: vec![i, j],
                out_axis: 1,
            });
        }
        let bp: &[(usize, usize, f64)] = &[
            (0, 1, -1.6588e-05),
            (0, 2, -2.3424e-05),
            (0, 3, 1.651e-07),
            (1, 0, -2.6783e-06),
            (1, 1, 2.4753e-05),
            (1, 2, 3.8917e-09),
            (2, 0, -2.151e-06),
            (2, 1, 1.7e-07),
            (3, 0, 2.0482e-08),
        ];
        for &(i, j, c) in bp {
            t.push(PolyTerm {
                coeff: c,
                powers: vec![i, j],
                out_axis: 2,
            });
        }
        t
    }

    /// CD matrix from the oracle fixture.
    fn cd_2d() -> [f64; 4] {
        [
            0.000249756880272355,
            0.000230177809743655,
            0.000230428519265417,
            -0.000249965770576587,
        ]
    }

    /// Build the synthetic SIP chain matching the oracle fixture:
    /// ShiftMap(-crpix) → PolyMap(SIP) → MatrixMap(CD).
    fn build_sip_2d_chain() -> DynMapping {
        let crpix = 128.0;
        let sm = ShiftMap::within_limit(vec![-crpix, -crpix]);
        let pm = PolyMap::new(2, 2, &sip_2d_fwd_terms(), Some(&sip_2d_inv_terms())).unwrap();
        let cd = cd_2d();
        let mm = MatrixMap::new(
            Array2::from_shape_vec((2, 2), vec![cd[0], cd[1], cd[2], cd[3]]).unwrap(),
        )
        .unwrap();
        let s_then_p = CmpMap::new(Box::new(sm), Box::new(pm), Composition::Series).unwrap();
        let chain = CmpMap::new(Box::new(s_then_p), Box::new(mm), Composition::Series).unwrap();
        Box::new(chain)
    }

    #[test]
    fn sip_2d_extracts_oracle_values() {
        let chain = build_sip_2d_chain();
        let mut store = FitsStore::new(2);
        // Pre-populate CTYPE so the -SIP suffix has something to
        // append to, mirroring how the FsetToStore upstream call
        // populates these before MakeIntWorld dispatches into us.
        store.ctype[0] = Some("RA---TAN".into());
        store.ctype[1] = Some("DEC--TAN".into());

        let dim = vec![Some(256.0), Some(256.0)];
        let result = sip_int_world(chain.as_ref(), 0.001, 0, 1, &mut store, &dim)
            .unwrap()
            .expect("oracle says HAS_RESULT=true");

        assert_eq!(result.in_axes, oracle::sip_2d::IN_AXES);
        // CRPIX: the oracle returned [128, 128].
        approx_eq(result.crpix[0], oracle::sip_2d::CRPIX[0], 1e-6, "crpix[0]");
        approx_eq(result.crpix[1], oracle::sip_2d::CRPIX[1], 1e-6, "crpix[1]");
        // CD matrix: the oracle returned the original CD bit-for-bit.
        for k in 0..4 {
            approx_eq(
                result.cd[k],
                oracle::sip_2d::CD[k],
                1e-12,
                &format!("cd[{k}]"),
            );
        }

        // SIP coefficients.
        assert_eq!(sip_order(&store.sip_a), oracle::sip_2d::SIP_A_ORDER);
        assert_eq!(sip_order(&store.sip_b), oracle::sip_2d::SIP_B_ORDER);
        assert_eq!(sip_order(&store.sip_ap), oracle::sip_2d::SIP_AP_ORDER);
        assert_eq!(sip_order(&store.sip_bp), oracle::sip_2d::SIP_BP_ORDER);
        check_sip_table(&store.sip_a, oracle::sip_2d::SIP_A, "SIP_A");
        check_sip_table(&store.sip_b, oracle::sip_2d::SIP_B, "SIP_B");
        check_sip_table(&store.sip_ap, oracle::sip_2d::SIP_AP, "SIP_AP");
        check_sip_table(&store.sip_bp, oracle::sip_2d::SIP_BP, "SIP_BP");

        // CTYPE got -SIP suffix.
        assert_eq!(store.ctype[0].as_deref(), Some("RA---TAN-SIP"));
        assert_eq!(store.ctype[1].as_deref(), Some("DEC--TAN-SIP"));

        // Sample-forward equivalence on the stripped mapping.
        for &(input, expected) in oracle::sip_2d::SAMPLE_FORWARD {
            let pts = PointSet::from_rows([input]);
            let out = result.stripped.transform(&pts, true).unwrap();
            let p = out.point(0);
            approx_eq(
                p[0],
                expected[0],
                1e-9,
                &format!("stripped({:?}) [0]", input),
            );
            approx_eq(
                p[1],
                expected[1],
                1e-9,
                &format!("stripped({:?}) [1]", input),
            );
        }
    }

    #[test]
    fn non_sip_returns_none() {
        // Same chain without a PolyMap.
        let crpix = 128.0;
        let sm = ShiftMap::within_limit(vec![-crpix, -crpix]);
        let cd = cd_2d();
        let mm = MatrixMap::new(
            Array2::from_shape_vec((2, 2), vec![cd[0], cd[1], cd[2], cd[3]]).unwrap(),
        )
        .unwrap();
        let chain: DynMapping =
            Box::new(CmpMap::new(Box::new(sm), Box::new(mm), Composition::Series).unwrap());

        let mut store = FitsStore::new(2);
        let dim = vec![Some(256.0), Some(256.0)];
        let result = sip_int_world(chain.as_ref(), 0.001, 0, 1, &mut store, &dim).unwrap();
        assert!(result.is_none(), "non-SIP chain should return None");
    }

    fn approx_eq(actual: f64, expected: f64, tol: f64, label: &str) {
        let diff = (actual - expected).abs();
        let rel = if expected.abs() > 1e-15 {
            diff / expected.abs()
        } else {
            diff
        };
        assert!(
            diff <= tol || rel <= tol,
            "{label}: actual={actual:e} expected={expected:e} diff={diff:e}",
        );
    }

    /// Verify each (i, j, val) in `expected` matches the corresponding
    /// `table[i][j]`, treating BAD_VALUE entries as "absent".
    fn check_sip_table(table: &[Vec<f64>], expected: &[(usize, usize, f64)], label: &str) {
        for &(i, j, want) in expected {
            let got = table
                .get(i)
                .and_then(|row| row.get(j))
                .copied()
                .unwrap_or(BAD_VALUE);
            assert!(
                (got - want).abs() < 1e-12 || ((got - want).abs() / want.abs()) < 1e-9,
                "{label}[{i}][{j}]: got {got:e}, want {want:e}",
            );
        }
    }
}
