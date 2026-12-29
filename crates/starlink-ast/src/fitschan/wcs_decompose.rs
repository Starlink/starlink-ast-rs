// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Decompose a FrameSet mapping into FITS-WCS linear components.
//!
//! The decomposition extracts: CRPIX (reference pixel shift), a rotation/scale
//! matrix (PC or CD), and identifies the non-linear portion (projection) if
//! present. This mirrors the C library's `MakeIntWorld` function (fitschan.c
//! ~line 21689).

use ndarray::Array2;

use crate::coords::PointSet;
use crate::error::AstResult;
use crate::mappings::Mapping;
use crate::mappings::helpers::is_bad;

// ---------------------------------------------------------------------------
// FindBasisVectors / FitLine port (fitschan.c:10393-15171)
// ---------------------------------------------------------------------------

/// Result of [`find_basis_vectors`]: the chosen root pixel, the IWC
/// coordinates at it, and a per-output-axis tolerance derived from
/// the local Jacobian (used by `FitLine` to decide whether the fit is
/// usable). All vectors are length `nout` for `w0` / `tol` and length
/// `nin` for `g0`; `step` has `nin` vectors of length `nout`.
///
/// Used by [`crate::fitschan::fset_to_store::make_int_world`] (the
/// MakeIntWorld port).
#[derive(Debug, Clone)]
pub(crate) struct BasisVectors {
    /// Root pixel position.
    pub g0: Vec<f64>,
    /// `mapping(g0)`.
    pub w0: Vec<f64>,
    /// `mapping` of the position one pixel from `g0` along each input axis.
    pub step: Vec<Vec<f64>>,
    /// Per-output-axis fit tolerance (RMS).
    pub tol: Vec<f64>,
}

impl BasisVectors {
    /// The number of input axes along which moving one pixel changes any
    /// output.
    pub fn n_used(&self) -> usize {
        self.step
            .iter()
            .filter(|step| step.iter().zip(&self.w0).any(|(s, w)| s != w))
            .count()
    }
}

/// Probe the mapping at a candidate pixel `g0` and check that no output of
/// the transformed root or unit-step neighbors is bad; an infinite one is a
/// number, as C's `AST__BAD` test takes it. Mirrors `MakeBasisVectors`
/// (fitschan.c:10861). Returns `Some((w0, step_iwc))` where `step_iwc[i]`
/// is the IWC vector at `g0 + e_i`, or `None` if any output is bad.
fn make_basis_vectors(
    mapping: &dyn Mapping,
    nin: usize,
    nout: usize,
    g0: &[f64],
) -> Option<(Vec<f64>, Vec<Vec<f64>>)> {
    let mut rows: Vec<Vec<f64>> = Vec::with_capacity(nin + 1);
    rows.push(g0.to_vec());
    for i in 0..nin {
        let mut row = g0.to_vec();
        row[i] += 1.0;
        rows.push(row);
    }
    let pts = PointSet::from_rows(rows);
    let out = mapping.transform(&pts, true).ok()?;
    let view = out.view();

    let mut w0 = vec![0.0_f64; nout];
    for j in 0..nout {
        let v = view[[j, 0]];
        if is_bad(v) {
            return None;
        }
        w0[j] = v;
    }
    let mut step = vec![vec![0.0_f64; nout]; nin];
    for i in 0..nin {
        for j in 0..nout {
            let v = view[[j, i + 1]];
            if is_bad(v) {
                return None;
            }
            step[i][j] = v;
        }
    }
    Some((w0, step))
}

/// Pick a root pixel `g0` for which the mapping produces all-finite
/// IWC coordinates at `g0` and at each unit-step neighbor. Mirrors
/// `FindBasisVectors` (fitschan.c:10518-10663): try grid center
/// `0.5*(1+dim)` first, then `(1, 1, …)`, then progressively further
/// out along the diagonal and individual axes. Returns the chosen
/// `g0` plus the tolerance derived from the local IWC step sizes.
pub(crate) fn find_basis_vectors(
    mapping: &dyn Mapping,
    nin: usize,
    nout: usize,
    dim: &[Option<f64>],
    fitstol: f64,
) -> Option<BasisVectors> {
    let mut ddlim: f64 = 0.0;
    let mut g0: Vec<f64>;
    let mut probe: Option<(Vec<f64>, Vec<Vec<f64>>)> = None;

    // Attempt 1: grid center when all dims are known.
    let centred: Option<Vec<f64>> = (0..nin)
        .map(|i| dim.get(i).copied().flatten())
        .collect::<Option<Vec<f64>>>();
    if let Some(centre_dims) = &centred {
        g0 = centre_dims.iter().map(|d| 0.5 * (1.0 + d)).collect();
        for &d in centre_dims {
            if d > ddlim {
                ddlim = d;
            }
        }
        probe = make_basis_vectors(mapping, nin, nout, &g0);
    } else {
        g0 = vec![1.0; nin];
    }

    // Attempt 2: (1, 1, ...).
    if probe.is_none() {
        g0 = vec![1.0; nin];
        probe = make_basis_vectors(mapping, nin, nout, &g0);
    }

    // Attempts 3+: diagonal sweep moving out from the origin.
    let mut dd = 10.0_f64;
    if ddlim == 0.0 {
        ddlim = 10240.0;
    }
    while probe.is_none() && dd <= ddlim {
        // Diagonal across the center, scaled by aspect ratio when
        // dims are known.
        for (i, slot) in g0.iter_mut().enumerate().take(nin) {
            *slot = match dim.get(i).copied().flatten() {
                Some(d) => dd * d / ddlim,
                None => dd,
            };
        }
        probe = make_basis_vectors(mapping, nin, nout, &g0);

        // Move out along each axis individually if the diagonal failed.
        if probe.is_none() {
            for ii in 0..nin {
                for v in g0.iter_mut() {
                    *v = 1.0;
                }
                g0[ii] = dd;
                probe = make_basis_vectors(mapping, nin, nout, &g0);
                if probe.is_some() {
                    break;
                }
            }
        }
        dd *= 2.0;
    }

    let (w0, step) = probe?;

    // Tolerance per output axis: max over input axes of the IWC
    // step magnitude × `fitstol`. fitschan.c:22064-22076.
    let mut tol = vec![0.0_f64; nout];
    for j in 0..nout {
        let mut t = 0.0_f64;
        for step_row in step.iter().take(nin) {
            let err = (step_row[j] - w0[j]).abs();
            if err > t {
                t = err;
            }
        }
        t *= fitstol;
        if t == 0.0 {
            t = w0[j].abs() * f64::EPSILON * 1.0e5;
        }
        if t == 0.0 {
            t = crate::math::sqrt(f64::MIN_POSITIVE);
        }
        tol[j] = t;
    }

    Some(BasisVectors { g0, w0, step, tol })
}

/// RMS-residual gate. Mirrors `FitOK` (fitschan.c:11066).
fn fit_ok(actual: &[f64], estimated: &[f64], tol: f64) -> bool {
    let mut s1 = 0.0_f64;
    let mut s2 = 0.0_f64;
    for (a, e) in actual.iter().zip(estimated.iter()) {
        if is_bad(*a) || is_bad(*e) {
            continue;
        }
        let d = a - e;
        s1 += d * d;
        s2 += 1.0;
    }
    if s2 == 0.0 {
        return false;
    }
    crate::math::sqrt(s1 / s2) <= tol
}

/// Least-squares straight-line fit along input axis `axis` of
/// `mapping`. Returns the per-pixel slope as a vector of `nout`
/// elements (the column of the CD matrix), or `None` if the fit
/// is not linear (RMS residual exceeds the supplied tolerance per
/// output axis). Mirrors `FitLine` (fitschan.c:14931-15171).
pub(crate) fn fit_line(
    mapping: &dyn Mapping,
    axis: usize,
    g0: &[f64],
    w0: &[f64],
    dim: Option<f64>,
    tol: &[f64],
) -> Option<Vec<f64>> {
    const NPO2: i64 = 50;
    const NP_USIZE: usize = (2 * NPO2 + 1) as usize;
    let nin = g0.len();
    let nout = w0.len();
    if nout < nin {
        return None;
    }
    if w0.iter().any(|&v| is_bad(v)) {
        return None;
    }
    // Mirrors C `FitLine` (~line 14950): when dim is BAD/unknown,
    // use a gap of 1.0 (corresponds to an axis length of NP pixels).
    let gap = match dim {
        Some(0.0) => return None,
        Some(d) => d / NP_USIZE as f64,
        None => 1.0,
    };

    // Sample NP_USIZE points along input axis `axis`, centered at g0,
    // spaced by `gap`.
    let mut rows: Vec<Vec<f64>> = Vec::with_capacity(NP_USIZE);
    for k in -NPO2..=NPO2 {
        let mut row = g0.to_vec();
        row[axis] += gap * (k as f64);
        rows.push(row);
    }
    let pts = PointSet::from_rows(rows);
    let out = mapping.transform(&pts, true).ok()?;
    let view = out.view();

    // Per output axis: least-squares fit
    //   pax[k] = slope·k + offset
    // (k counted from −NPO2 to +NPO2). The slope is `col[j]`; we
    // divide by `gap` at the end to get per-pixel.
    let mut col = vec![0.0_f64; nout];
    let mut offset = vec![0.0_f64; nout];
    for j in 0..nout {
        let mut sdw = 0.0_f64;
        let mut sw = 0.0_f64;
        let mut sd = 0.0_f64;
        let mut sd2 = 0.0_f64;
        let mut n = 0_usize;
        let mut wmax = f64::MIN;
        let mut wmin = f64::MAX;
        for (idx, k) in (-NPO2..=NPO2).enumerate() {
            let v = view[[j, idx]];
            if is_bad(v) {
                continue;
            }
            let kf = k as f64;
            sdw += kf * v;
            sw += v;
            sd += kf;
            sd2 += kf * kf;
            n += 1;
            if v > wmax {
                wmax = v;
            }
            if v < wmin {
                wmin = v;
            }
        }
        let denom = sd2 * (n as f64) - sd * sd;
        if n <= NP_USIZE / 4 || denom == 0.0 {
            return None;
        }
        col[j] = if wmax > wmin {
            (sdw * (n as f64) - sw * sd) / denom
        } else {
            0.0
        };
        offset[j] = (sw * sd2 - sdw * sd) / denom;
    }

    // Verify the fit is good on every output axis.
    let mut estimated = vec![0.0_f64; NP_USIZE];
    for j in 0..nout {
        for (idx, k) in (-NPO2..=NPO2).enumerate() {
            estimated[idx] = (k as f64) * col[j] + offset[j];
        }
        let actual: Vec<f64> = (0..NP_USIZE).map(|idx| view[[j, idx]]).collect();
        if !fit_ok(&actual, &estimated, tol[j]) {
            return None;
        }
    }

    // Per-pixel slope.
    for v in col.iter_mut() {
        *v /= gap;
    }
    Some(col)
}

/// Whether the effect of each grid axis (input of `mapping`) does not depend
/// on the others.
///
/// [`fit_line`] finds that a Mapping is linear along the lines through `g0`
/// parallel to each grid axis, which does not show that it is linear: an
/// output `x + y + c*x*y` is linear along every such line, but the change made
/// by one pixel in `x` depends on `y`. The wavelength in an image of a tilted
/// slit has this form.
///
/// So the outputs are found on a grid of positions in the plane of each pair
/// of grid axes, and each is compared with the sum of the changes made by
/// moving along each axis separately. The Mapping is linear if these agree and
/// it is linear along each axis. The changes along each axis come from single
/// lines of positions, so a rounding error in one affects a whole row or column
/// of differences, and the mean of each row and column is removed; a term
/// `c*x*y` has a mean of zero in both.
///
/// `dim` holds the length of each grid axis in pixels, if known, and `tol` the
/// largest acceptable RMS difference for each output. Positions at which the
/// Mapping is undefined are ignored. The positions are chosen so that they are
/// unlikely to be on an edge of a map of the whole sky, where a rounding error
/// could cause a large change in the output values.
// C: CrossOK (fitschan.c).
pub(crate) fn cross_ok(
    mapping: &dyn Mapping,
    g0: &[f64],
    dim: &[Option<f64>],
    tol: &[f64],
) -> AstResult<bool> {
    // The positions either side of `g0`, those on each axis, and those that
    // `fit_line` uses on each axis.
    const NPO2: usize = 5;
    const NP: usize = 2 * NPO2 + 1;
    const NPLINE: f64 = 101.0;
    // The gaps between the positions on the two axes, in units of the gap that
    // `fit_line` uses.
    const STEP1: f64 = 10.007;
    const STEP2: f64 = 10.002;

    let nin = g0.len();
    let length = |axis: usize| dim.get(axis).copied().flatten();

    // Every pair of grid axes that both have more than one pixel.
    for i1 in 0..nin {
        if length(i1) == Some(1.0) {
            continue;
        }
        for i2 in i1 + 1..nin {
            if length(i2) == Some(1.0) {
                continue;
            }

            // Use a position for about every tenth one that `fit_line` uses on
            // each axis. They cover the length of the axis, or 100 pixels if it
            // is not known. None should be on an edge of the sky, since the
            // same celestial position is then also on another edge, and a
            // rounding error could move it there. The edges of a map of the
            // whole sky are often at a native longitude of exactly -180 and
            // +180 degrees, so the positions do not quite reach the ends of the
            // axis. A map can also have edges inside it, at an angle to the
            // axes, such as those of the polar facets in the HPX projection.
            // These often pass through the centers of many pixels, or along a
            // diagonal of the array. So each gap is very slightly more than ten
            // times that of `fit_line`, by a different amount on each axis, and
            // is not a whole number of pixels. A position is then unlikely to
            // be on such an edge, although it can be for an unusual fraction in
            // the reference pixel.
            //
            // The amounts added to 10 in `STEP1` and `STEP2` (`a1` and `a2`)
            // cannot be chosen freely. Consider the position that is `n1` gaps
            // from `g0` on axis `i1` and `n2` gaps on axis `i2`, where neither
            // exceeds `NPO2`, and an edge with a slope `s` of 1, 2 or 1/2.
            // Unless `n1` and `n2` are both zero, `n1*a1 + s*n2*a2` and
            // `n1*a1 - s*n2*a2` must not be a multiple of a half, or zero. For
            // instance, 0.004 and 0.002 are not suitable, since `n1 = 1` and
            // `n2 = 2` give zero if `s` is 1. The amounts must also be small, so
            // that the outermost positions stay on the map: undefined positions
            // are ignored, so with 0.07 and 0.02 a map that is distorted near
            // its edge can be accepted.
            //
            // Position (k1, k2) is number `k1*NP + k2`, so `g0` is in the
            // middle.
            let gap1 = STEP1 * length(i1).map_or(1.0, |d| d / NPLINE);
            let gap2 = STEP2 * length(i2).map_or(1.0, |d| d / NPLINE);
            let offset = |k: usize| k as f64 - NPO2 as f64;
            let rows: Vec<Vec<f64>> = (0..NP * NP)
                .map(|k| {
                    let mut row = g0.to_vec();
                    row[i1] += gap1 * offset(k / NP);
                    row[i2] += gap2 * offset(k % NP);
                    row
                })
                .collect();
            let out = mapping.transform(&PointSet::from_rows(rows), true)?;
            let view = out.view();

            for (i, &tol) in tol.iter().enumerate() {
                let w = |k1: usize, k2: usize| view[[i, k1 * NP + k2]];
                let w0 = w(NPO2, NPO2);

                // The change made by moving from `g0` to each position, less
                // the changes made by moving as far along each axis alone.
                let mut diff: Vec<Option<f64>> = (0..NP * NP)
                    .map(|k| {
                        let (k1, k2) = (k / NP, k % NP);
                        let values = [w(k1, k2), w(k1, NPO2), w(NPO2, k2), w0];
                        (!values.iter().any(|&v| is_bad(v)))
                            .then(|| (values[0] - values[1]) - (values[2] - values[3]))
                    })
                    .collect();

                // Remove the mean of each row, then of each column.
                for (start, step) in [(NP, 1), (1, NP)] {
                    for k1 in 0..NP {
                        let line = || (0..NP).map(|k2| k1 * start + k2 * step);
                        let (mut sum, mut ngood) = (0.0, 0.0);
                        for d in line().filter_map(|k| diff[k]) {
                            sum += d;
                            ngood += 1.0;
                        }
                        for k in line() {
                            if let Some(d) = &mut diff[k] {
                                *d -= sum / ngood;
                            }
                        }
                    }
                }

                // Check the RMS of what remains.
                let (mut sum, mut ngood) = (0.0, 0.0);
                for d in diff.into_iter().flatten() {
                    sum += d * d;
                    ngood += 1.0;
                }
                if sum > ngood * tol * tol {
                    return Ok(false);
                }
            }
        }
    }
    Ok(true)
}

/// Split a CD matrix into CDELT (diagonal scale) and PC (rotation) components.
///
/// `CD = diag(CDELT) * PC`, where each row of PC is normalized to unit
/// length. The sign of CDELT[i] is chosen so the diagonal element of the
/// resulting PC matrix is positive. PC entries with `|val| < 1e-7` are
/// snapped to 0 to suppress floating-point residue from upstream linear
/// extraction.
///
/// Mirrors C `SplitMat` (fitschan.c:33272-33375).
pub(crate) fn split_cd(cd: &Array2<f64>) -> (Vec<f64>, Array2<f64>) {
    const SPLITMAT_THRESHOLD: f64 = 1.0e-7;

    let naxis = cd.nrows();
    let mut cdelt = vec![0.0; naxis];
    let mut pc = Array2::zeros((naxis, naxis));

    for i in 0..naxis {
        // Note the sign of the diagonal term *before* magnitude
        // computation so we can flip CDELT below.
        let dineg = cd[[i, i]] < 0.0;

        // CDELT magnitude = √(Σ_j CD[i][j]²).
        let mut mag_sq = 0.0;
        for j in 0..naxis {
            mag_sq += cd[[i, j]] * cd[[i, j]];
        }
        let mut cdlt = crate::math::sqrt(mag_sq);
        if dineg {
            cdlt = -cdlt;
        }
        cdelt[i] = cdlt;

        // PC[i][j] = CD[i][j] / CDELT[i], with the C 1e-7 snap.
        for j in 0..naxis {
            if cdlt != 0.0 {
                let v = cd[[i, j]] / cdlt;
                pc[[i, j]] = if v.abs() < SPLITMAT_THRESHOLD { 0.0 } else { v };
            } else {
                pc[[i, j]] = 0.0;
            }
        }
    }

    (cdelt, pc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_cd_diagonal() {
        let mut cd = Array2::zeros((2, 2));
        cd[[0, 0]] = -0.001;
        cd[[1, 1]] = 0.001;
        let (cdelt, pc) = split_cd(&cd);
        assert!((cdelt[0] - (-0.001)).abs() < 1e-15);
        assert!((cdelt[1] - 0.001).abs() < 1e-15);
        assert!((pc[[0, 0]] - 1.0).abs() < 1e-15);
        assert!((pc[[1, 1]] - 1.0).abs() < 1e-15);
    }

    #[test]
    fn split_cd_rotated() {
        let s = 0.001_f64;
        let cos45 = std::f64::consts::FRAC_1_SQRT_2;
        let mut cd = Array2::zeros((2, 2));
        cd[[0, 0]] = s * cos45;
        cd[[0, 1]] = -s * cos45;
        cd[[1, 0]] = s * cos45;
        cd[[1, 1]] = s * cos45;
        let (cdelt, pc) = split_cd(&cd);
        assert!((cdelt[0].abs() - s).abs() < 1e-12);
        assert!((cdelt[1].abs() - s).abs() < 1e-12);
        let row0_mag =
            crate::math::sqrt(crate::math::powi(pc[[0, 0]], 2) + crate::math::powi(pc[[0, 1]], 2));
        let row1_mag =
            crate::math::sqrt(crate::math::powi(pc[[1, 0]], 2) + crate::math::powi(pc[[1, 1]], 2));
        assert!((row0_mag - 1.0).abs() < 1e-12);
        assert!((row1_mag - 1.0).abs() < 1e-12);
    }
}
