// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Port of `fitschan.c::IsMapLinear` (fitschan.c:19405).
//!
//! Tests whether a specified output of a mapping is a linear function
//! of the inputs, for the writers that describe each kind of axis. The
//! inverse transformation is tried first and then, as `IsFwdLinear` does,
//! the forward one.

#![allow(dead_code)]
#![allow(clippy::needless_range_loop)] // mirrors C index loops line-for-line

use crate::constants::BAD_VALUE;
use crate::coords::PointSet;
use crate::error::AstResult;
use crate::mappings::Mapping;
use crate::mappings::helpers::{ast_equal_rel, is_bad};

/// Number of test points used for the inverse-transform fit.
/// Mirrors `NP` at `fitschan.c:19469`.
const NP: usize = 20;

/// Return `true` if the specified output axis of `smap` is a linear
/// function of the mapping inputs over the input box `[lbnd_in,
/// ubnd_in]`, as C's `IsMapLinear` (fitschan.c:19405) decides it:
/// `astMapBox` gives the range of the output and an input position at
/// which it is lowest; `NP` points spread along the output, the other
/// outputs held at their values there, are transformed back to the inputs;
/// and a straight line fitted to each input that varies must reproduce it
/// to within 1e-7 of its range. The output is first split off the Mapping
/// when a single input feeds it.
///
/// This can only show that the output is linear if those output positions are
/// ones that the forward transformation can produce. They are not if the
/// Mapping has more outputs than inputs, or an input that has no effect on the
/// outputs, such as a pixel axis that spans a single pixel. So an output that
/// does not pass is still linear if [`is_fwd_linear`] finds it so. An output
/// that depends on none of the inputs is not linear.
///
/// `coord_out` is 0-based. `err` is the rounding error in the output value: a
/// departure from linearity that it can explain is accepted. With zero, an
/// output that varies by less than about 1.0E-9 of its value may not appear to
/// be linear.
pub(crate) fn is_map_linear(
    smap: &dyn Mapping,
    lbnd_in: &[f64],
    ubnd_in: &[f64],
    coord_out: usize,
    err: f64,
) -> AstResult<bool> {
    if coord_out >= smap.nout() {
        return Ok(false);
    }

    // Split off the requested output, inverting the Mapping so that any
    // outputs whose inverse is undefined do not stop the split. If a single
    // input feeds the output, use the one-input Mapping and that input's
    // bounds.
    let (map, lbnd_in, ubnd_in, coord_out) = {
        let mut inv = smap.clone_box();
        inv.invert();
        match inv.map_split_zero_based(&[coord_out])? {
            Some((ins, mut single)) if single.nout() == 1 => {
                single.invert();
                let k = ins[0];
                (single, vec![lbnd_in[k]], vec![ubnd_in[k]], 0_usize)
            }
            _ => (
                smap.clone_box(),
                lbnd_in.to_vec(),
                ubnd_in.to_vec(),
                coord_out,
            ),
        }
    };

    // A Mapping with more outputs than inputs produces positions confined to
    // a surface in the output space, which varying one output while holding
    // the others fixed leaves, so its inverse is of no use here.
    let linear = map.has_forward()
        && map.has_inverse()
        && map.nin() >= map.nout()
        && is_inv_linear(map.as_ref(), &lbnd_in, &ubnd_in, coord_out)?;
    Ok(linear || is_fwd_linear(map.as_ref(), &lbnd_in, &ubnd_in, coord_out, err)?)
}

/// The part of [`is_map_linear`] that uses the inverse transformation: whether
/// each input of `map` that varies with output `coord_out` is a linear function
/// of it, and at least one does vary.
fn is_inv_linear(
    map: &dyn Mapping,
    lbnd_in: &[f64],
    ubnd_in: &[f64],
    coord_out: usize,
) -> AstResult<bool> {
    let nin = map.nin();
    let nout = map.nout();

    // The bounds of the output, and an input position at which it is lowest.
    // Some non-linear Mappings have no bounding box. Bounds that are equal, or
    // so close that rounding errors in the values would be significant below,
    // are widened. The difference is compared with the values themselves,
    // since they may be very small, such as an X-ray energy in joules.
    let Ok(bx) = map.map_box(lbnd_in, ubnd_in, true, coord_out + 1) else {
        return Ok(false);
    };
    let (mut lbnd_out, mut ubnd_out) = (bx.lbnd_out, bx.ubnd_out);
    let m = 0.5 * (lbnd_out + ubnd_out);
    if ubnd_out - lbnd_out <= 1.0e-8 * m.abs() {
        if m != 0.0 {
            lbnd_out = 0.9 * m;
            ubnd_out = 1.1 * m;
        } else {
            lbnd_out = -1.0;
            ubnd_out = 1.0;
        }
    }

    // The outputs at that input position.
    let p0 = map.transform(&PointSet::from_rows([bx.xl.clone()]), true)?;
    let p0: Vec<f64> = (0..nout).map(|i| p0.point(0)[i]).collect();

    // `NP` positions evenly spread along the output, the other outputs held
    // at their values above, transformed back to the inputs.
    let delta = (ubnd_out - lbnd_out) / (NP - 1) as f64;
    let rows: Vec<Vec<f64>> = (0..NP)
        .map(|j| {
            let mut row = p0.clone();
            row[coord_out] = lbnd_out + j as f64 * delta;
            row
        })
        .collect();
    let out = PointSet::from_rows(rows);
    let inp = map.transform(&out, false)?;

    // Fit a straight line to each input coordinate as a function of the
    // output. The fit is made to values offset by the first value of each,
    // since the sums formed from values far from zero compared to their
    // range lose the fit to rounding.
    let s: Vec<f64> = (0..NP).map(|j| out.point(j)[coord_out]).collect();
    let soff = s[0];
    let mut nvary = 0;
    for i in 0..nin {
        let mut p: Vec<f64> = (0..NP).map(|j| inp.point(j)[i]).collect();
        let poff = p[0];

        // The sums, and the smallest and largest input value.
        let (mut sp, mut ss, mut sps, mut sn, mut ss2) = (0.0, 0.0, 0.0, 0.0, 0.0);
        let mut in_lbnd = f64::MAX;
        let mut in_ubnd = -f64::MAX;
        for j in 0..NP {
            let (pv, sv) = (p[j], s[j]);
            if pv != BAD_VALUE && sv != BAD_VALUE {
                if pv < in_lbnd {
                    in_lbnd = pv;
                }
                if pv > in_ubnd {
                    in_ubnd = pv;
                }
                let (pv, sv) = (pv - poff, sv - soff);
                sp += pv;
                ss += sv;
                sps += pv * sv;
                sn += 1.0;
                ss2 += sv * sv;
            } else {
                sn = 0.0;
                break;
            }
        }

        // Inputs that do not vary with the output are ignored.
        if ast_equal_rel(in_lbnd, in_ubnd) {
            continue;
        }
        nvary += 1;
        let d = ss * ss - sn * ss2;
        if !(sn > 0.0 && d != 0.0) {
            return Ok(false);
        }

        // First fit, "input = m*output + c", and its residuals.
        let m = (sp * ss - sps * sn) / d;
        let c = (sps * ss - sp * ss2) / d;
        for j in 0..NP {
            p[j] -= poff + m * (s[j] - soff) + c;
        }

        // A second fit to the residuals, since the first sometimes leaves
        // them with a gradient, and their residuals.
        sp = 0.0;
        sps = 0.0;
        for j in 0..NP {
            sp += p[j];
            sps += p[j] * (s[j] - soff);
        }
        let m = (sp * ss - sps * sn) / d;
        let c = (sps * ss - sp * ss2) / d;
        for j in 0..NP {
            p[j] -= m * (s[j] - soff) + c;
        }

        // Every residual must be within 1e-7 of the range of the input.
        let tol = 1.0e-7 * (in_ubnd - in_lbnd);
        if p.iter().any(|r| r.abs() > tol) {
            return Ok(false);
        }
    }

    // If no input varied, nothing has been learnt about the output. It may be
    // constant, or the inverse transformation may not be usable: the
    // wavelength in air of an X-ray, for instance, is not defined.
    Ok(nvary > 0)
}

/// Return `true` if output `coord_out` (0-based) of `map` is a linear function
/// of its inputs, using only the forward transformation.
///
/// The output is found at points spread evenly along lines through the center
/// of the input box that reach its edges. One line is parallel to each input
/// axis, and the output at the ends of these defines the linear function. The
/// others are the two diagonals of each pair of input axes, which detect a
/// dependence on the product of two inputs. The output must agree with the
/// linear function at every point to within a small fraction of its range, or
/// to within what rounding errors of `err` in the output can explain. An output
/// that has the same value at every point is not linear.
// C: IsFwdLinear (fitschan.c).
fn is_fwd_linear(
    map: &dyn Mapping,
    lbnd_in: &[f64],
    ubnd_in: &[f64],
    coord_out: usize,
    err: f64,
) -> AstResult<bool> {
    /// The number of points on each line.
    const NP: usize = 21;

    if !map.has_forward() {
        return Ok(false);
    }

    // Line (i,i) is parallel to axis `i`. On lines (i,j) and (j,i) both axes
    // vary, in the same direction on one and in opposite directions on the
    // other. `frac` goes from -1 at one end of a line to +1 at the other.
    let nin = map.nin();
    let sign = |i: usize, j: usize| if j > i { 1.0 } else { -1.0 };
    let frac = |k: usize| 2.0 * k as f64 / (NP - 1) as f64 - 1.0;
    let lines = || (0..nin).flat_map(|i| (0..nin).map(move |j| (i, j)));
    let mut rows = Vec::with_capacity(NP * nin * nin);
    for (i, j) in lines() {
        for k in 0..NP {
            rows.push(
                (0..nin)
                    .map(|iax| {
                        let step = if iax == i {
                            1.0
                        } else if iax == j {
                            sign(i, j)
                        } else {
                            0.0
                        };
                        0.5 * (ubnd_in[iax] + lbnd_in[iax])
                            + 0.5 * step * frac(k) * (ubnd_in[iax] - lbnd_in[iax])
                    })
                    .collect::<Vec<f64>>(),
            );
        }
    }

    // A linear function never gives a bad or infinite value.
    let out = map.transform(&PointSet::from_rows(rows), true)?;
    let view = out.view();
    let p: Vec<f64> = view.row(coord_out).to_vec();
    if p.iter().any(|&v| is_bad(v) || !v.is_finite()) {
        return Ok(false);
    }
    let (mut lo, mut hi) = (p[0], p[0]);
    for &v in &p {
        if v < lo {
            lo = v;
        }
        if v > hi {
            hi = v;
        }
    }
    if hi == lo {
        return Ok(false);
    }

    // The value at the center of the box, and half of the change in value along
    // the line parallel to each axis.
    let v0 = p[NP / 2];
    let grad: Vec<f64> = (0..nin)
        .map(|i| {
            let k = i * (nin + 1) * NP;
            0.5 * (p[k + NP - 1] - p[k])
        })
        .collect();

    // The difference depends on the output at the point itself, at the center,
    // and at the ends of up to two lines (with half weight), so it may be up to
    // four times the rounding error in a single value.
    let mut tol = 1.0e-7 * (hi - lo);
    if tol < 4.0 * err {
        tol = 4.0 * err;
    }
    for ((i, j), line) in lines().zip(p.as_chunks::<NP>().0) {
        let step = if j == i { 0.0 } else { sign(i, j) };
        for (k, v) in line.iter().enumerate() {
            if (v - v0 - frac(k) * (grad[i] + step * grad[j])).abs() > tol {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mappings::{
        MathMap, PermMap, ShiftMap, UnitMap, WcsMap, WcsProjection, WinMap, ZoomMap,
    };

    /// A ZoomMap over a narrow range far from zero: the Hz to GHz unit
    /// Mapping of 20 channels of 39062.5 Hz at 1.1e11 Hz.
    #[test]
    fn linear_far_from_zero() {
        let m = ZoomMap::new(1, 1.0e-9).unwrap();
        let lo = 1.102e11 - 9.0 * 39062.5;
        let hi = 1.102e11 + 10.0 * 39062.5;
        assert!(is_map_linear(&m, &[lo], &[hi], 0, 0.0).unwrap());
    }

    #[test]
    fn unit_map_is_linear() {
        let m = UnitMap::within_limit(2);
        let r = is_map_linear(&m, &[0.0, 0.0], &[1.0, 1.0], 0, 0.0).unwrap();
        assert!(r);
        let r = is_map_linear(&m, &[0.0, 0.0], &[1.0, 1.0], 1, 0.0).unwrap();
        assert!(r);
    }

    #[test]
    fn shift_map_is_linear() {
        let m = ShiftMap::within_limit(vec![5.0, 10.0]);
        let r = is_map_linear(&m, &[0.0, 0.0], &[100.0, 100.0], 0, 0.0).unwrap();
        assert!(r);
    }

    #[test]
    fn zoom_map_is_linear() {
        let m = ZoomMap::new(2, 7.5).unwrap();
        let r = is_map_linear(&m, &[0.0, 0.0], &[1.0, 1.0], 0, 0.0).unwrap();
        assert!(r);
    }

    #[test]
    fn winmap_is_linear() {
        let m = WinMap::new(&[-128.0, -128.0], &[0.001, 0.001]).unwrap();
        let r = is_map_linear(&m, &[1.0, 1.0], &[100.0, 100.0], 0, 0.0).unwrap();
        assert!(r);
    }

    #[test]
    fn tan_over_large_box_is_not_linear() {
        // TAN over a radian of longitude and of native latitude is highly
        // non-linear. The box stays clear of the native equator, where TAN
        // overflows to an infinite projected coordinate, whose output range
        // is then infinite.
        let wm = WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap();
        let r = is_map_linear(&wm, &[-1.0, 0.5], &[1.0, 1.5], 0, 0.0).unwrap();
        assert!(!r);
    }

    /// Over a radian either side of the native equator, TAN's first output
    /// runs from -inf to inf, as C's `astMapBox` gives it (`TAN_MAP_BOX` in
    /// the infinity oracle). No position between those bounds has an inverse,
    /// so no input varies, and the forward transformation reaches infinity.
    #[test]
    fn tan_reaching_the_native_equator_is_not_linear() {
        let wm = WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap();
        let bx = wm.map_box(&[-1.0, -1.0], &[1.0, 1.0], true, 1).unwrap();
        assert_eq!(
            (bx.lbnd_out, bx.ubnd_out),
            (f64::NEG_INFINITY, f64::INFINITY)
        );
        assert!(!is_map_linear(&wm, &[-1.0, -1.0], &[1.0, 1.0], 0, 0.0).unwrap());
    }

    /// A Mapping with more outputs than inputs is tested with its forward
    /// transformation.
    #[test]
    fn an_output_of_a_mapping_with_more_outputs_can_be_linear() {
        let line = MathMap::new(2, 3, &["a=2*x-y", "b=x*y", "c=y*y"], &["x=a", "y=b"]).unwrap();
        let linear = |i| is_map_linear(&line, &[1.0, 1.0], &[9.0, 9.0], i, 0.0).unwrap();
        assert!(linear(0));
        assert!(!linear(1), "a product of two inputs is not linear");
        assert!(!linear(2));
    }

    #[test]
    fn a_constant_output_is_not_linear() {
        let m = PermMap::new(&[1, -1], &[1, -1], &[4.0]).unwrap();
        assert!(is_map_linear(&m, &[1.0, 1.0], &[9.0, 9.0], 0, 0.0).unwrap());
        assert!(!is_map_linear(&m, &[1.0, 1.0], &[9.0, 9.0], 1, 0.0).unwrap());
    }

    /// Inputs that are all negative count as varying.
    #[test]
    fn a_curve_over_negative_inputs_is_not_linear() {
        let m = MathMap::new(1, 1, &["y=exp(x)"], &["x=log(y)"]).unwrap();
        assert!(!is_map_linear(&m, &[-9.0], &[-1.0], 0, 0.0).unwrap());
    }

    /// A departure from linearity that rounding can explain is accepted.
    #[test]
    fn a_departure_within_the_rounding_error_is_linear() {
        let m = MathMap::new(1, 2, &["y=1.0e6+1.0e-6*x+1.0e-9*x*x", "z=x"], &["x=z"]).unwrap();
        assert!(!is_map_linear(&m, &[1.0], &[9.0], 0, 0.0).unwrap());
        assert!(is_map_linear(&m, &[1.0], &[9.0], 0, 1.0e-8).unwrap());
    }

    #[test]
    fn out_of_range_axis_returns_false() {
        let m = UnitMap::within_limit(2);
        let r = is_map_linear(&m, &[0.0, 0.0], &[1.0, 1.0], 5, 0.0).unwrap();
        assert!(!r);
    }
}
