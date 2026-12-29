// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later
// Derived from WCSLIB (AST's fork of wcslib 2.9, with fixes from wcslib 8.10): Copyright 1995-2002 Mark Calabretta, GNU Library General Public License version 2 or later; this port is distributed under LGPL-3.0-or-later.

//! TPN: the gnomonic projection with polynomial correction terms.
//!
//! The projection is AST's own addition to its fork of wcslib, which uses it
//! to implement the IRAF TNX projection and the DSS plate solution encoding.
//! It is no longer part of the FITS-WCS standard.
//! `prm.p` holds the coefficients of the latitude-axis polynomial and
//! `prm.p2` those of the longitude axis; `prm.n` says whether the TAN
//! projection is applied as well as the polynomial.
//!
//! The bounds tests apply unconditionally, as [`super::prj`] explains.

// Lineage: every function lists its source in `reference/starlink-ast` at
// 3d3f255f; the `prj->flag > 0` tests of the C bodies are applied
// unconditionally.

// The bodies keep the shape of the C they are ported from.
#![allow(clippy::needless_late_init, clippy::too_many_lines)]

use super::math;

use super::WCSLIB_MXPAR;
use super::prj::{PrjPrm, Status};
use super::trig::{R2D, Trig, sincosd_covers};

// Newton's method in `astTPNfwd` stops when both corrections are within this
// fraction of the new coordinate, plus `NEWTON_ABSOLUTE_TOLERANCE` times `r0`
// (the `tol` and `atol` of `reference/starlink-ast/wcslib/tpn.c`). A coordinate
// that should be zero is only ever found to be some rounding error, which no
// step is small compared with.
pub(super) const NEWTON_RELATIVE_TOLERANCE: f64 = 1.0e-5;
const NEWTON_ABSOLUTE_TOLERANCE: f64 = 1.0e-12;

// The most iterations `astTPNfwd` makes before it gives up (the loop bound of
// `reference/starlink-ast/wcslib/tpn.c`).
pub(super) const NEWTON_MAX_ITERATIONS: usize = 50;

/// The largest step to a new coordinate `v` that ends the Newton iteration.
#[inline(always)]
pub(super) fn newton_threshold(prm: &PrjPrm, v: f64) -> f64 {
    NEWTON_RELATIVE_TOLERANCE * v.abs() + NEWTON_ABSOLUTE_TOLERANCE * prm.r0
}

/// The powers and products of a point (x, y) that the terms of the
/// polynomials up to third order use.
// In the names and with the arithmetic of `tpn.c`.
struct Terms {
    x: f64,
    y: f64,
    x2: f64,
    xy: f64,
    y2: f64,
    r2: f64,
    r: f64,
    x3: f64,
    x2y: f64,
    xy2: f64,
    y3: f64,
    r3: f64,
}

impl Terms {
    #[inline(always)]
    fn new(x: f64, y: f64) -> Terms {
        let x2 = x * x;
        let xy = x * y;
        let y2 = y * y;
        let r2 = x2 + y2;
        let r = math::sqrt(r2);
        let x3 = x2 * x;
        let x2y = x2 * y;
        let xy2 = x * y2;
        let y3 = y * y2;
        let r3 = r * r2;
        Terms {
            x,
            y,
            x2,
            xy,
            y2,
            r2,
            r,
            x3,
            x2y,
            xy2,
            y3,
            r3,
        }
    }

    /// The terms of the longitude-axis polynomial in `a` up to third order.
    #[inline(always)]
    fn xi(&self, a: &[f64]) -> f64 {
        a[0] + a[1] * self.x
            + a[2] * self.y
            + a[3] * self.r
            + a[4] * self.x2
            + a[5] * self.xy
            + a[6] * self.y2
            + a[7] * self.x3
            + a[8] * self.x2y
            + a[9] * self.xy2
            + a[10] * self.y3
            + a[11] * self.r3
    }

    /// The terms of the latitude-axis polynomial in `b` up to third order.
    #[inline(always)]
    fn eta(&self, b: &[f64]) -> f64 {
        b[0] + b[1] * self.y
            + b[2] * self.x
            + b[3] * self.r
            + b[4] * self.y2
            + b[5] * self.xy
            + b[6] * self.x2
            + b[7] * self.y3
            + b[8] * self.xy2
            + b[9] * self.x2y
            + b[10] * self.x3
            + b[11] * self.r3
    }
}

/// The powers and products of a point (x, y) that the terms of the
/// polynomials above third order use.
struct HighTerms {
    x4: f64,
    x3y: f64,
    x2y2: f64,
    xy3: f64,
    y4: f64,
    x5: f64,
    x4y: f64,
    x3y2: f64,
    x2y3: f64,
    xy4: f64,
    y5: f64,
    r5: f64,
    x6: f64,
    x5y: f64,
    x4y2: f64,
    x3y3: f64,
    x2y4: f64,
    xy5: f64,
    y6: f64,
    x7: f64,
    x6y: f64,
    x5y2: f64,
    x4y3: f64,
    x3y4: f64,
    x2y5: f64,
    xy6: f64,
    y7: f64,
    r7: f64,
}

impl HighTerms {
    #[inline(always)]
    fn new(terms: &Terms) -> HighTerms {
        let Terms {
            x,
            y,
            x2,
            y2,
            r2,
            x3,
            y3,
            r3,
            ..
        } = *terms;
        let x4 = x3 * x;
        let x3y = x3 * y;
        let x2y2 = x2 * y2;
        let xy3 = x * y3;
        let y4 = y * y3;
        let x5 = x4 * x;
        let x4y = x4 * y;
        let x3y2 = x3 * y2;
        let x2y3 = x2 * y3;
        let xy4 = x * y4;
        let y5 = y * y4;
        let r5 = r3 * r2;
        let x6 = x5 * x;
        let x5y = x5 * y;
        let x4y2 = x4 * y2;
        let x3y3 = x3 * y3;
        let x2y4 = x2 * y4;
        let xy5 = x * y5;
        let y6 = y * y5;
        let x7 = x6 * x;
        let x6y = x6 * y;
        let x5y2 = x5 * y2;
        let x4y3 = x4 * y3;
        let x3y4 = x3 * y4;
        let x2y5 = x2 * y5;
        let xy6 = x * y6;
        let y7 = y * y6;
        let r7 = r5 * r2;
        HighTerms {
            x4,
            x3y,
            x2y2,
            xy3,
            y4,
            x5,
            x4y,
            x3y2,
            x2y3,
            xy4,
            y5,
            r5,
            x6,
            x5y,
            x4y2,
            x3y3,
            x2y4,
            xy5,
            y6,
            x7,
            x6y,
            x5y2,
            x4y3,
            x3y4,
            x2y5,
            xy6,
            y7,
            r7,
        }
    }

    /// `f` with the terms of the longitude-axis polynomial in `a` above third
    /// order added to it.
    #[inline(always)]
    fn add_xi(&self, f: f64, a: &[f64]) -> f64 {
        f + a[12] * self.x4
            + a[13] * self.x3y
            + a[14] * self.x2y2
            + a[15] * self.xy3
            + a[16] * self.y4
            + a[17] * self.x5
            + a[18] * self.x4y
            + a[19] * self.x3y2
            + a[20] * self.x2y3
            + a[21] * self.xy4
            + a[22] * self.y5
            + a[23] * self.r5
            + a[24] * self.x6
            + a[25] * self.x5y
            + a[26] * self.x4y2
            + a[27] * self.x3y3
            + a[28] * self.x2y4
            + a[29] * self.xy5
            + a[30] * self.y6
            + a[31] * self.x7
            + a[32] * self.x6y
            + a[33] * self.x5y2
            + a[34] * self.x4y3
            + a[35] * self.x3y4
            + a[36] * self.x2y5
            + a[37] * self.xy6
            + a[38] * self.y7
            + a[39] * self.r7
    }

    /// `g` with the terms of the latitude-axis polynomial in `b` above third
    /// order added to it.
    #[inline(always)]
    fn add_eta(&self, g: f64, b: &[f64]) -> f64 {
        g + b[12] * self.y4
            + b[13] * self.xy3
            + b[14] * self.x2y2
            + b[15] * self.x3y
            + b[16] * self.x4
            + b[17] * self.y5
            + b[18] * self.xy4
            + b[19] * self.x2y3
            + b[20] * self.x3y2
            + b[21] * self.x4y
            + b[22] * self.x5
            + b[23] * self.r5
            + b[24] * self.y6
            + b[25] * self.xy5
            + b[26] * self.x2y4
            + b[27] * self.x3y3
            + b[28] * self.x4y2
            + b[29] * self.x5y
            + b[30] * self.x6
            + b[31] * self.y7
            + b[32] * self.xy6
            + b[33] * self.x2y5
            + b[34] * self.x3y4
            + b[35] * self.x4y3
            + b[36] * self.x5y2
            + b[37] * self.x6y
            + b[38] * self.x7
            + b[39] * self.r7
    }
}

/// Whether the polynomials have terms above third order, which most do not.
#[inline(always)]
fn has_high_terms(prm: &PrjPrm) -> bool {
    prm.w[1] != 0.0
}

/// The two polynomials at (`x`, `y`): xi and eta.
// reference/starlink-ast/wcslib/tpn.c, TPNpoly; reference/starlink-ast at 77e916f2.
#[inline(always)]
fn polynomials(prm: &PrjPrm, x: f64, y: f64) -> (f64, f64) {
    let terms = Terms::new(x, y);
    let mut f = terms.xi(&prm.p2);
    let mut g = terms.eta(&prm.p);
    if has_high_terms(prm) {
        let high = HighTerms::new(&terms);
        f = high.add_xi(f, &prm.p2);
        g = high.add_eta(g, &prm.p);
    }
    (f, g)
}

// reference/starlink-ast/wcslib/tpn.c, astTPNset; reference/starlink-ast at 77e916f2.
// The branches keep the shape of the C.
#[allow(clippy::if_same_then_else)]
pub(super) fn tpn_set(prm: &mut PrjPrm) -> Status {
    prm.phi0 = 0.0;
    prm.theta0 = 90.0;

    if prm.r0 == 0.0 {
        prm.r0 = R2D;
    }

    // If all coefficients have their "unit" values, the polynomial
    // correction is not needed.
    prm.w[0] = 0.0;

    if prm.p[0] != 0.0 || prm.p2[0] != 0.0 {
        prm.w[0] = 1.0;
    } else if prm.p[1] != 1.0 || prm.p2[1] != 1.0 {
        prm.w[0] = 1.0;
    } else {
        for m in 2..WCSLIB_MXPAR {
            if prm.p[m] != 0.0 || prm.p2[m] != 0.0 {
                prm.w[0] = 1.0;
                break;
            }
        }
    }

    // Most polynomials are cubic, so see if the higher terms can be skipped.
    let high = 12..40;
    let has_high =
        prm.p[high.clone()].iter().any(|&c| c != 0.0) || prm.p2[high].iter().any(|&c| c != 0.0);
    prm.w[1] = f64::from(u8::from(has_high));

    // Not in C: the magnitudes of the coefficients summed by degree,
    // `w[LON_SUMS]` for the longitude axis and `w[LAT_SUMS]` for the latitude
    // axis, which the slice entry uses to bound the rounding of the
    // polynomials (`tpn_fwd_step_noise` and `tpn_fwd_start`).
    let lon = degree_magnitude_sums(&prm.p2);
    let lat = degree_magnitude_sums(&prm.p);
    prm.w[LON_SUMS].copy_from_slice(&lon);
    prm.w[LAT_SUMS].copy_from_slice(&lat);

    Status::Ok
}

// reference/starlink-ast/wcslib/tpn.c, astTPNfwd; reference/starlink-ast at 77e916f2.
#[inline(always)]
pub(super) fn tpn_fwd<T: Trig>(prm: &PrjPrm, phi: f64, theta: f64) -> (Status, f64, f64) {
    let (status, xi, eta) = tpn_fwd_front::<T>(prm, phi, theta);
    if status != Status::Ok {
        return (status, 0.0, 0.0);
    }
    let solved = tpn_fwd_solve::<false>(prm, xi, eta, NEWTON_MAX_ITERATIONS)
        .expect("the start is not checked");
    (solved.status, solved.x, solved.y)
}

/// The first stage of [`tpn_fwd`], its only trigonometry: the gnomonic
/// projection of (`phi`, `theta`) to (xi, eta), or (`phi`, `theta`)
/// unchanged when the projection excludes the TAN term.
/// The status is [`Status::BadPoint`] for a point beyond the equator, with
/// the outputs the arithmetic gave, which [`tpn_fwd`] does not return.
// The first part of astTPNfwd, which returns before computing r for a point
// with a negative sine. The arithmetic is the same here with no branch on
// the point, so that the stage vectorizes.
#[inline(always)]
pub(super) fn tpn_fwd_front<T: Trig>(prm: &PrjPrm, phi: f64, theta: f64) -> (Status, f64, f64) {
    if prm.n != 0 {
        let s = T::sind(theta);
        let r = prm.r0 * T::cosd(theta) / s;
        let xi = r * T::sind(phi);
        let eta = -r * T::cosd(phi);
        let status = if s < 0.0 {
            Status::BadPoint
        } else {
            Status::Ok
        };
        (status, xi, eta)
    } else {
        (Status::Ok, phi, theta)
    }
}

/// What [`tpn_fwd_solve`] found.
pub(super) struct Solved {
    /// [`Status::BadPoint`] if the iteration did not converge.
    pub(super) status: Status,
    /// The last iterate.
    pub(super) x: f64,
    pub(super) y: f64,
    /// The partial derivatives `[fx, fy, gx, gy]` of the two polynomials at
    /// the iterate the last step was taken from, when the iteration
    /// converged; `None` when it did not, or when the projection has no
    /// polynomial correction and no step was taken.
    pub(super) jacobian: Option<[f64; 4]>,
}

/// Whether `lhs` and `rhs` are further apart than `noise`, so that their
/// comparison does not depend on it. False if any is a NaN.
#[inline(always)]
fn decided(lhs: f64, rhs: f64, noise: f64) -> bool {
    (lhs - rhs).abs() > noise
}

/// Where the Newton iteration of [`tpn_fwd_solve`] starts: the solution of
/// the linear part of the polynomials, or (`xi`, `eta`) itself where that is
/// the better guess.
///
/// With `CHECK`, `None` if a comparison that chooses between them could go
/// the other way for the (`xi`, `eta`) the per-value entry has.
// The first part of the iteration in astTPNfwd; `CHECK` is not in C. The
// linear solution can be a long way from the answer if the higher terms are
// large, as they often are for an image far from the reference point, where
// they cancel each other, and Newton's method may then converge to another
// root.
//
// The noise of each comparison, for `CHECK`, in units of 2^-53. The kernels'
// xi and eta are within 18 of the per-value entry's, relative (see
// STEP_NOISE_UNITS), and every other input is the same.
//
// Let mx be the sum of the magnitudes of the terms of the linear solution's
// numerator over that of its denominator, and my likewise. Each path rounds
// a numerator 4 times and the quotient once, so the paths' x differ by at
// most 18 + 2 * 5 = 28 of mx.
//
// 1. |x - xi| + |y - eta| against a tenth of dist = |xi| + |eta|: 28 of
//    mx + my, 18 of dist, and two paths' two roundings of the sum; and a
//    tenth of 18 and two paths' two roundings of dist. No more than 32 of
//    mx + my + dist.
// 2. The polynomials at (xi, eta), less (xi, eta), against a quarter of
//    dist. A term of degree d <= 7 moves by 18 d, at most 126, and the two
//    paths' evaluations by 94 (STEP_NOISE_UNITS), of its magnitude, for
//    which `term_magnitude_bound` at dist is a bound. With the subtraction
//    and dist's share, no more than 222 of the bounds and 30 of dist.
// 3. The polynomials at (x, y), less (xi, eta), against those of 2. A term
//    of degree d moves by 28 d, at most 196, of its magnitude at a distance
//    of mx + my, so with the evaluations, no more than 292 of the bounds
//    there, 222 of those at dist and 50 of dist.
//
// START_NOISE_UNITS of the sum of all these magnitudes is above each. It
// does not have to be close: a point it sends back is only computed again.
#[inline(always)]
pub(super) fn tpn_fwd_start<const CHECK: bool>(
    prm: &PrjPrm,
    xi: f64,
    eta: f64,
) -> Option<(f64, f64)> {
    let a = &prm.p2;
    let b = &prm.p;

    // The linear solution, assuming a3,... and b3,... are zero.
    let x;
    let y;
    let denom = a[1] * b[1] - a[2] * b[2];
    if denom != 0.0 {
        x = (xi * b[1] - eta * a[2] - a[0] * b[1] + b[0] * a[2]) / denom;
        y = -(xi * b[2] - eta * a[1] - a[0] * b[2] + b[0] * a[1]) / denom;
    } else {
        if a[1] != 0.0 {
            x = (xi - a[0]) / a[1];
        } else {
            x = a[0];
        }

        if b[1] != 0.0 {
            y = (eta - b[0]) / b[1];
        } else {
            y = b[0];
        }
    }

    let unit = START_NOISE_UNITS * (f64::EPSILON / 2.0);
    let dist = xi.abs() + eta.abs();
    // mx + my.
    let reach = || {
        let (axi, aeta) = (xi.abs(), eta.abs());
        let [a0, a1, a2] = [a[0].abs(), a[1].abs(), a[2].abs()];
        let [b0, b1, b2] = [b[0].abs(), b[1].abs(), b[2].abs()];
        if denom != 0.0 {
            (axi * (b1 + b2) + aeta * (a1 + a2) + a0 * (b1 + b2) + b0 * (a1 + a2)) / denom.abs()
        } else {
            let of = |v: f64, c0: f64, c1: f64| if c1 != 0.0 { (v + c0) / c1 } else { c0 };
            of(axi, a0, a1) + of(aeta, b0, b1)
        }
    };
    let bounds = |r: f64| {
        term_magnitude_bound(&prm.w[LON_SUMS], r) + term_magnitude_bound(&prm.w[LAT_SUMS], r)
    };

    // If the two guesses differ by more than a tenth of the distance from the
    // reference point, use (xi, eta) if the correction there is less than a
    // quarter of that distance, or if the polynomials take it closer to the
    // required position than they take the linear solution.
    let apart = (x - xi).abs() + (y - eta).abs();
    if CHECK && !decided(apart, 0.1 * dist, unit * (reach() + dist)) {
        return None;
    }
    if apart > 0.1 * dist {
        let (f, g) = polynomials(prm, xi, eta);
        let corr = (f - xi).abs() + (g - eta).abs();
        if CHECK && !decided(corr, 0.25 * dist, unit * (bounds(dist) + dist)) {
            return None;
        }
        let mut use_linear = corr >= 0.25 * dist;
        if use_linear {
            let (f, g) = polynomials(prm, x, y);
            let miss = (f - xi).abs() + (g - eta).abs();
            if CHECK && !decided(miss, corr, unit * (bounds(reach()) + bounds(dist) + dist)) {
                return None;
            }
            use_linear = miss <= corr;
        }
        if !use_linear {
            return Some((xi, eta));
        }
    }
    Some((x, y))
}

/// The second stage of [`tpn_fwd`]: the (x, y) whose polynomials give
/// (`xi`, `eta`), by Newton's method in at most `max_iterations` steps, or
/// [`Status::BadPoint`] with the last iterate if it has not converged by
/// then.
///
/// With `CHECK`, `None` if [`tpn_fwd_start`] gives `None`, or at a step that
/// is no smaller than the one before it and does not end the iteration.
// The rest of astTPNfwd. `max_iterations` is the C loop bound for the
// per-value entry; the slice entry passes a smaller one and checks the start
// and the steps (see `tpn_fwd_finish`). The Jacobian is returned for `tpn_fwd_finish`; the
// per-value entry discards it.
#[inline(always)]
pub(super) fn tpn_fwd_solve<const CHECK: bool>(
    prm: &PrjPrm,
    xi: f64,
    eta: f64,
    max_iterations: usize,
) -> Option<Solved> {
    // Simple tan.
    if prm.w[0] == 0.0 {
        return Some(Solved {
            status: Status::Ok,
            x: xi,
            y: eta,
            jacobian: None,
        });
    }

    // Tan with polynomial corrections: iterate using Newton's method to get
    // the (x, y) corresponding to the above (xi, eta).
    let a = &prm.p2;
    let b = &prm.p;
    let (mut x, mut y) = tpn_fwd_start::<CHECK>(prm, xi, eta)?;

    let mut ok = false;
    let mut jacobian = None;
    let mut last_step = f64::INFINITY;
    for _ in 0..max_iterations {
        let terms = Terms::new(x, y);
        let Terms {
            x2,
            xy,
            y2,
            x3,
            x2y,
            xy2,
            y3,
            r,
            r3,
            ..
        } = terms;

        // The xi and eta models corresponding to the current x and y.
        let mut f = terms.xi(a);
        let mut g = terms.eta(b);

        let xr = if r != 0.0 { x / r } else { 0.0 };
        let yr = if r != 0.0 { y / r } else { 0.0 };

        // Partial derivative of xi wrt x...
        let mut fx = a[1]
            + a[3] * xr
            + 2.0 * a[4] * x
            + a[5] * y
            + 3.0 * a[7] * x2
            + 2.0 * a[8] * xy
            + a[9] * y2
            + 3.0 * a[11] * r * x;
        // Partial derivative of xi wrt y...
        let mut fy = a[2]
            + a[3] * yr
            + a[5] * x
            + 2.0 * a[6] * y
            + a[8] * x2
            + 2.0 * a[9] * xy
            + 3.0 * a[10] * y2
            + 3.0 * a[11] * r * y;
        // Partial derivative of eta wrt x...
        let mut gx = b[2]
            + b[3] * xr
            + b[5] * y
            + 2.0 * b[6] * x
            + b[8] * y2
            + 2.0 * b[9] * xy
            + 3.0 * b[10] * x2
            + 3.0 * b[11] * r * x;
        // Partial derivative of eta wrt y...
        let mut gy = b[1]
            + b[3] * yr
            + 2.0 * b[4] * y
            + b[5] * x
            + 3.0 * b[7] * y2
            + 2.0 * b[8] * xy
            + b[9] * x2
            + 3.0 * b[11] * r * y;

        // Add the terms above third order, if there are any.
        if has_high_terms(prm) {
            let high = HighTerms::new(&terms);
            f = high.add_xi(f, a);
            g = high.add_eta(g, b);

            let HighTerms {
                x4,
                x3y,
                x2y2,
                xy3,
                y4,
                x5,
                x4y,
                x3y2,
                x2y3,
                xy4,
                y5,
                r5,
                x6,
                x5y,
                x4y2,
                x3y3,
                x2y4,
                xy5,
                y6,
                ..
            } = high;
            fx = fx
                + 4.0 * a[12] * x3
                + 3.0 * a[13] * x2y
                + 2.0 * a[14] * xy2
                + a[15] * y3
                + 5.0 * a[17] * x4
                + 4.0 * a[18] * x3y
                + 3.0 * a[19] * x2y2
                + 2.0 * a[20] * xy3
                + a[21] * y4
                + 5.0 * a[23] * r3 * x
                + 6.0 * a[24] * x5
                + 5.0 * a[25] * x4y
                + 4.0 * a[26] * x3y2
                + 3.0 * a[27] * x2y3
                + 2.0 * a[28] * xy4
                + a[29] * y5
                + 7.0 * a[31] * x6
                + 6.0 * a[32] * x5y
                + 5.0 * a[33] * x4y2
                + 4.0 * a[34] * x3y3
                + 3.0 * a[35] * x2y4
                + 2.0 * a[36] * xy5
                + a[37] * y6
                + 7.0 * a[39] * r5 * x;
            fy = fy
                + a[13] * x3
                + 2.0 * a[14] * x2y
                + 3.0 * a[15] * xy2
                + 4.0 * a[16] * y3
                + a[18] * x4
                + 2.0 * a[19] * x3y
                + 3.0 * a[20] * x2y2
                + 4.0 * a[21] * xy3
                + 5.0 * a[22] * y4
                + 5.0 * a[23] * r3 * y
                + a[25] * x5
                + 2.0 * a[26] * x4y
                + 3.0 * a[27] * x3y2
                + 4.0 * a[28] * x2y3
                + 5.0 * a[29] * xy4
                + 6.0 * a[30] * y5
                + a[32] * x6
                + 2.0 * a[33] * x5y
                + 3.0 * a[34] * x4y2
                + 4.0 * a[35] * x3y3
                + 5.0 * a[36] * x2y4
                + 6.0 * a[37] * xy5
                + 7.0 * a[38] * y6
                + 7.0 * a[39] * r5 * y;
            gx = gx
                + b[13] * y3
                + 2.0 * b[14] * xy2
                + 3.0 * b[15] * x2y
                + 4.0 * b[16] * x3
                + b[18] * y4
                + 2.0 * b[19] * xy3
                + 3.0 * b[20] * x2y2
                + 4.0 * b[21] * x3y
                + 5.0 * b[22] * x4
                + 5.0 * b[23] * r3 * x
                + b[25] * y5
                + 2.0 * b[26] * xy4
                + 3.0 * b[27] * x2y3
                + 4.0 * b[28] * x3y2
                + 5.0 * b[29] * x4y
                + 6.0 * b[30] * x5
                + b[32] * y6
                + 2.0 * b[33] * xy5
                + 3.0 * b[34] * x2y4
                + 4.0 * b[35] * x3y3
                + 5.0 * b[36] * x4y2
                + 6.0 * b[37] * x5y
                + 7.0 * b[38] * x6
                + 7.0 * b[39] * r5 * x;
            gy = gy
                + 4.0 * b[12] * y3
                + 3.0 * b[13] * xy2
                + 2.0 * b[14] * x2y
                + b[15] * x3
                + 5.0 * b[17] * y4
                + 4.0 * b[18] * xy3
                + 3.0 * b[19] * x2y2
                + 2.0 * b[20] * x3y
                + b[21] * x4
                + 5.0 * b[23] * r3 * y
                + 6.0 * b[24] * y5
                + 5.0 * b[25] * xy4
                + 4.0 * b[26] * x2y3
                + 3.0 * b[27] * x3y2
                + 2.0 * b[28] * x4y
                + b[29] * x5
                + 7.0 * b[31] * y6
                + 6.0 * b[32] * xy5
                + 5.0 * b[33] * x2y4
                + 4.0 * b[34] * x3y3
                + 3.0 * b[35] * x4y2
                + 2.0 * b[36] * x5y
                + b[37] * x6
                + 7.0 * b[39] * r5 * y;
        }

        // Calculate new x and y values.
        let f = f - xi;
        let g = g - eta;
        let dx = ((-f * gy) + (g * fy)) / ((fx * gy) - (fy * gx));
        let dy = ((-g * fx) + (f * gx)) / ((fx * gy) - (fy * gx));
        x += dx;
        y += dy;

        // Check if convergence has been achieved.
        if dx.abs() <= newton_threshold(prm, x) && dy.abs() <= newton_threshold(prm, y) {
            ok = true;
            jacobian = Some([fx, fy, gx, gy]);
            break;
        }

        // Not in C: an iteration that wanders amplifies rounding (see
        // `tpn_fwd_finish`). A NaN counts as a step that has not shrunk.
        if CHECK {
            let step = dx.abs() + dy.abs();
            if step < last_step {
                last_step = step;
            } else {
                return None;
            }
        }
    }

    Some(Solved {
        status: if ok { Status::Ok } else { Status::BadPoint },
        x,
        y,
        jacobian,
    })
}

// reference/starlink-ast/wcslib/tpn.c, astTPNrev; reference/starlink-ast at 77e916f2.
#[inline(always)]
pub(super) fn tpn_rev<T: Trig>(prm: &PrjPrm, x: f64, y: f64) -> (Status, f64, f64) {
    let xi;
    let eta;

    // Simple tan.
    if prm.w[0] == 0.0 {
        xi = x;
        eta = y;
    } else {
        // Tan with polynomial corrections.
        (xi, eta) = polynomials(prm, x, y);
    }

    // Now do the tan projection.
    let phi;
    let theta;
    if prm.n != 0 {
        let r = math::sqrt(xi * xi + eta * eta);
        phi = if r == 0.0 { 0.0 } else { T::atan2d(xi, -eta) };
        theta = T::atan2d(prm.r0, r);
    } else {
        phi = xi;
        theta = eta;
    }

    (Status::Ok, phi, theta)
}

// The predicate combines its tests with `|`, which evaluates both sides, so
// it vectorizes with the front end.

/// Whether [`tpn_fwd_front`] needs [`Libm`](super::trig::Libm) at (`phi`,
/// `theta`): a sine or cosine argument outside the kernels' cover, when the
/// projection includes the TAN term.
// The front end's only decision is its status, from the sign of
// `sind(theta)`, and it has no branch on the point. A covered `theta` is not
// a multiple of 180, so its sine is not zero, and the kernel's sine, within
// 2 ULP of libm's (see `Kernel`), has that sine's sign, as for TAN
// (`tan_fwd_needs_special`): the kernel cannot turn a bad point good or a
// good one bad. Without the TAN term there is no
// trigonometry. What the Newton iteration decides from the front end's
// output is `tpn_fwd_finish`'s concern.
#[inline(always)]
pub(super) fn tpn_fwd_needs_special<T: Trig>(prm: &PrjPrm, phi: f64, theta: f64) -> bool {
    (prm.n != 0) & (!sincosd_covers(theta) | !sincosd_covers(phi))
}

/// The most Newton iterations [`tpn_fwd_finish`] makes on the front end's
/// kernel output: one fewer than the per-value entry, for the reason
/// [`tpn_fwd_finish`] gives.
pub(super) const KERNEL_FED_MAX_ITERATIONS: usize = NEWTON_MAX_ITERATIONS - 1;

/// Where [`tpn_set`] puts the [`degree_magnitude_sums`] of the longitude-axis
/// polynomial and of the latitude-axis one in `w`.
const LON_SUMS: std::ops::Range<usize> = 2..10;
const LAT_SUMS: std::ops::Range<usize> = 10..18;

/// Where the terms of each degree start among the polynomials'
/// coefficients, and where the last degree's end: the terms of degree d are
/// `DEGREE_STARTS[d]..DEGREE_STARTS[d + 1]`, with `r` counted as degree 1,
/// `r^3` as 3 and so on.
const DEGREE_STARTS: [usize; 9] = [0, 1, 4, 7, 12, 17, 24, 31, 40];

/// The sum of the magnitudes of the coefficients `a` of each degree.
fn degree_magnitude_sums(a: &[f64]) -> [f64; 8] {
    std::array::from_fn(|d| {
        a[DEGREE_STARTS[d]..DEGREE_STARTS[d + 1]]
            .iter()
            .map(|c| c.abs())
            .sum()
    })
}

/// An upper bound on the sum of the magnitudes of the terms of a polynomial
/// at any point within `r` of the origin, from its
/// [`degree_magnitude_sums`]: each term of degree d is at most `r^d` in
/// magnitude.
// Estrin's scheme, whose short dependency chains keep the bound cheap
// beside the iteration.
#[inline(always)]
fn term_magnitude_bound(by_degree: &[f64], r: f64) -> f64 {
    let c = by_degree;
    let r2 = r * r;
    let r4 = r2 * r2;
    ((c[0] + c[1] * r) + r2 * (c[2] + c[3] * r)) + r4 * ((c[4] + c[5] * r) + r2 * (c[6] + c[7] * r))
}

/// How many units of 2^-53 of the polynomials' term magnitudes bound the
/// difference between the slice's and the per-value entry's computed
/// residuals at the same iterate (see [`tpn_fwd_step_noise`]).
// Each path's computed residual `fl(F) - xi` differs from the exact value at
// its iterate by at most the sum over the terms of each term's magnitude
// times its count of roundings: its own (none for `x`, 11 for `r7`, whose
// `r2` is rounded twice and reused: r2 2, r 2, r3 5, r5 8, r7 11), one for
// the product by its coefficient, one for each of the left-to-right
// additions it passes through, and one for the subtraction of `xi`. The
// largest count is `a[1] x`'s, 0 + 1 + 39 + 1 = 41; `a[39] r7`, added last,
// has 11 + 1 + 1 + 1 = 14. The uniform count used here, 47, the most
// roundings any monomial has (6) with the coefficient, the 39 additions
// and the subtraction, covers every term's; two paths make 94. The front
// end's xi and eta are TAN's forward arithmetic, within 9 * 2^-52 of Libm's
// relative (`TAN_FWD_SLICE_ULPS`'s derivation, with each kernel sine and
// cosine within 2 ULP of libm's), which is 18 units of 2^-53 of |xi|. |xi|
// is the computed polynomial less the residual, so at most the term
// magnitudes plus the sum's rounding, and 19 units of the term magnitudes
// cover the front end's difference. 94 + 19 = 113.
const STEP_NOISE_UNITS: f64 = 113.0;

/// How many units of 2^-53 of the magnitudes it is found from bound the
/// difference between the slice's and the per-value entry's values of either
/// side of a comparison [`tpn_fwd_start`] makes, which derives it.
const START_NOISE_UNITS: f64 = 512.0;

/// How far apart the Newton steps the slice and the per-value entry compute
/// at (`x`, `y`) can be from rounding alone, for each coordinate, given the
/// partial derivatives there: `[nu_x, nu_y]` times `|det J|`, and
/// `|det J|`, so that the caller can compare without dividing.
// A step is (dx, dy) = J^-1 (-f, -g) for the residuals (f, g), so residuals
// that differ by at most (uf, ug) give steps that differ by at most
// ((uf |gy| + ug |fy|) / |det J|, (ug |fx| + uf |gx|) / |det J|). What the
// floor and the drift bound need is the difference of the two paths' roots,
// J^-1 times the front end's difference, plus the rounding of one path's
// step; nu, with both paths' rounding in STEP_NOISE_UNITS, covers that. The
// step
// was taken from an iterate within NEWTON_RELATIVE_TOLERANCE of (x, y) in
// each coordinate, so within (|x| + |y|) (1 + NEWTON_RELATIVE_TOLERANCE) of
// the origin, a bound on its distance that needs no square root. The
// rounding of the computation of the bound itself changes it by a relative
// 1e-14 at most.
#[inline(always)]
pub(super) fn tpn_fwd_step_noise(
    prm: &PrjPrm,
    x: f64,
    y: f64,
    jacobian: [f64; 4],
) -> ([f64; 2], f64) {
    let [fx, fy, gx, gy] = jacobian;
    let r = (x.abs() + y.abs()) * (1.0 + NEWTON_RELATIVE_TOLERANCE);
    let unit = STEP_NOISE_UNITS * (f64::EPSILON / 2.0);
    let uf = unit * term_magnitude_bound(&prm.w[LON_SUMS], r);
    let ug = unit * term_magnitude_bound(&prm.w[LAT_SUMS], r);
    (
        [uf * gy.abs() + ug * fy.abs(), ug * fx.abs() + uf * gx.abs()],
        ((fx * gy) - (fy * gx)).abs(),
    )
}

/// The slice entry's second stage of [`tpn_fwd`]: [`tpn_fwd_solve`] on the
/// (status, xi, eta) of [`tpn_fwd_front`] run with the kernels, or `None`
/// so that the point is redone with [`Libm`](super::trig::Libm) when the
/// iteration could start from another place there, when its steps do not
/// shrink, when it has not converged within [`KERNEL_FED_MAX_ITERATIONS`], or
/// when a coordinate it converged to is so uncertain that rounding, rather
/// than the convergence of the iteration, decides its convergence test.
// Why a point this accepts has the per-value entry's status.
//
// A bad front-end status is the per-value entry's (`tpn_fwd_needs_special`).
// Otherwise the kernel's xi and eta are within a few ULP of Libm's. The two
// Newton iterations start from the same one of two guesses, since a point
// where they might not is redone (`tpn_fwd_start`), and each guess is linear
// in xi and eta, so the iterations are the same arithmetic on nearly the same
// numbers. Their iterates stay close as long as the iteration does not
// amplify differences.
//
// It does where it wanders: where the polynomials do not reach (xi, eta), as
// they often do not far outside the image they were fitted to, the iterates
// move about until the limit, or until one lands near a root of some other
// branch, and two that differ by an ULP soon have nothing in common. The
// iteration map's derivative is J^-1 H s, for s the step and H the
// polynomials' second derivatives. A quadratic step is followed by one of
// half J^-1 H s s, so along the step a difference grows by about twice the
// ratio of the next step to this one, and far from the root, where the
// polynomial's highest-degree term dominates, by 1 - 1/d for a term of degree
// d <= 7, which is that ratio. Over an iteration whose steps shrink to the
// convergence test's threshold, the product of those is far below one. A
// wandering iteration has a step that does not shrink, and is redone.
//
// The convergence test, |dx| <= t_x for t_x = NEWTON_RELATIVE_TOLERANCE |x| +
// NEWTON_ABSOLUTE_TOLERANCE r0 and likewise for y, can then decide
// differently on the two paths only where it is within nu of its threshold,
// where nu (`tpn_fwd_step_noise`) bounds the difference of the two paths'
// roots, from the front end's drift, plus the rounding of one path's computed
// step. Newton's method converges quadratically, so the step after one at the
// threshold is of order t_x^2 plus at most nu, and passes on both paths
// provided nu < t_x. So where both coordinates are above that floor, the
// iteration counts of the two paths differ by at most one: an iteration that
// converges here within KERNEL_FED_MAX_ITERATIONS converges in the per-value
// entry within NEWTON_MAX_ITERATIONS, and the point is good in both.
//
// Below the floor the test compares rounding noise with a threshold no larger
// than it. The absolute part of the threshold keeps most points above it,
// among them those on or next to an axis of the projection plane, such as the
// image of the reference row or column, whose coordinate there is rounding
// noise. A point is below it where a rounding error of xi is more than
// NEWTON_ABSOLUTE_TOLERANCE r0 in x, because the polynomials' scale is so
// small or their terms so large: there the per-value iteration can step about
// the root until it gives up and the point is bad. The step after a split
// decision need not pass there, so nothing bounds the counts' difference, and
// such a point is redone.
//
// Every point not accepted is redone with Libm, which gives the per-value
// entry's status and bits by construction. An accepted output can move by the
// extra step, of order t_x^2, plus nu for each path.
//
// Two premises remain, neither proven.
//
// First, that shrinking steps bound the growth of a difference in every
// direction. The ratio above is that along the step.
//
// Second, that the step after a split decision passes on both coordinates.
// The argument above is per coordinate, but Newton's quadratic error couples
// them: after a split on x, the next step in y is about K t_x^2, for K the
// polynomials' second derivatives over their first, not t_y^2. Where |y| is
// so small that t_y is below K t_x^2, that step can fail y's test and cost a
// second extra step, and a point the slice accepts at 49 iterations could
// take 51 in the per-value entry. That needs a split decision, which lands
// within nu of the threshold, a coordinate that small next to the other, and
// an iteration count at the limit, all at once. It is rare also because the
// iterations that run long are those far from the root, where the
// highest-degree term dominates and Newton's error is nearly radial, so each
// coordinate's error stays in proportion to the coordinate. No margin covers
// it, since K depends on the point.
//
// None of the inputs tested, among them points converging in 49, 50 and 51
// iterations, points just off the axes and points far outside the images of
// four sets of polynomials, shows the two paths' counts differing above the
// floor.
#[inline(always)]
pub(super) fn tpn_fwd_finish(
    prm: &PrjPrm,
    _phi: f64,
    _theta: f64,
    (status, xi, eta): (Status, f64, f64),
) -> Option<(Status, f64, f64)> {
    if status != Status::Ok {
        return Some((status, 0.0, 0.0));
    }
    let solved = tpn_fwd_solve::<true>(prm, xi, eta, KERNEL_FED_MAX_ITERATIONS)?;
    if solved.status != Status::Ok {
        return None;
    }
    let (x, y) = (solved.x, solved.y);
    let Some(jacobian) = solved.jacobian else {
        // No polynomial correction: no iteration and no test.
        return Some((Status::Ok, x, y));
    };
    let ([nu_x, nu_y], det) = tpn_fwd_step_noise(prm, x, y, jacobian);
    // nu below the threshold of the convergence test, multiplied through by
    // |det J|, and written so that a NaN declines.
    let above_floor =
        (newton_threshold(prm, x) * det > nu_x) & (newton_threshold(prm, y) * det > nu_y);
    above_floor.then_some((Status::Ok, x, y))
}
