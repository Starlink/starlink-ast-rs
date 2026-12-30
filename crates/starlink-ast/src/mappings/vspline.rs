// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The arithmetic of bivariate splines, for a block of points at a time.
//!
//! A [`Splines`] evaluates a pair of splines, and their derivatives, and
//! [`guess`] and [`step`] do the arithmetic of an iterative inverse. The
//! result for a point does not depend on the others in its block, or on the
//! CPU, but for one without fused multiply-adds, whose results may differ in
//! the last bits. Nothing here knows of bad values, or of positions at which a
//! spline has no value.

// Ported from vspline.c, whose functions these are: EvalKernel and what it
// calls, astVsplineGuess and astVsplineStep. The loops over the points of a
// block are innermost, so that the compiler vectorizes them.

use crate::vmath::{HAS_FMA, ma};

/// The highest order of a spline (six is a quintic).
pub(super) const MAX_ORDER: usize = 6;

/// The largest number of points in a block.
pub(super) const BLOCK: usize = 64;

/// One value for each of up to `N` points.
pub(super) type Row<const N: usize> = [f64; N];

/// The outputs at the points of a block, one row each: u and v, and then
/// du/dx, du/dy, dv/dx and dv/dy where derivatives are wanted.
pub(super) type Outputs<const N: usize> = [Row<N>; 6];

/// The number of knots on one axis that the B-splines of a point depend on,
/// for the highest order.
const MAX_KNOTS: usize = 2 * MAX_ORDER - 2;

/// Two bivariate splines, u and v, with the same knots.
///
/// `kx` and `ky` are their orders and `nx` and `ny` the numbers of
/// coefficients on each axis. `tx` has `nx + kx` knots and `ty` has `ny + ky`,
/// in increasing order. The coefficient with index i on the x axis and j on
/// the y axis is element `i + nx*j` of `cu` or `cv`.
pub(super) struct Splines<'a> {
    pub(super) kx: usize,
    pub(super) ky: usize,
    pub(super) nx: usize,
    pub(super) ny: usize,
    pub(super) tx: &'a [f64],
    pub(super) ty: &'a [f64],
    pub(super) cu: &'a [f64],
    pub(super) cv: &'a [f64],
}

/// Work space for one axis of a block of up to `N` points.
struct Axis<const N: usize> {
    /// The knot interval that holds each point.
    interval: [usize; N],
    knots: [Row<N>; MAX_KNOTS],
    saved: Row<N>,
    /// The B-splines divided by the distance between their knots.
    weights: [Row<N>; MAX_ORDER + 1],
    /// The B-splines that are not zero, and their derivatives.
    basis: [Row<N>; MAX_ORDER],
    slopes: [Row<N>; MAX_ORDER],
}

/// Work space of [`Splines::eval`] for blocks of up to `N` points. It is kept
/// from one block to the next, since clearing it takes about as long as
/// evaluating a block.
pub(super) struct Work<const N: usize> {
    x: Axis<N>,
    y: Axis<N>,
}

impl<const N: usize> Work<N> {
    pub(super) fn new() -> Self {
        let axis = || Axis {
            interval: [0; N],
            knots: [[0.0; N]; MAX_KNOTS],
            saved: [0.0; N],
            weights: [[0.0; N]; MAX_ORDER + 1],
            basis: [[0.0; N]; MAX_ORDER],
            slopes: [[0.0; N]; MAX_ORDER],
        };
        Work {
            x: axis(),
            y: axis(),
        }
    }
}

impl Splines<'_> {
    /// Evaluate the splines, and their derivatives if `DERIV` is set, at the
    /// positions (`x`, `y`), of which there must be between 1 and `N`.
    ///
    /// Each position must be within knots `kx - 1` and `nx` of `tx` and
    /// `ky - 1` and `ny` of `ty`, and those limits must not be equal. A knot
    /// belongs to the interval above it, so that is where the values at a
    /// repeated knot come from. Those at the upper limit of an axis are the
    /// limits from below.
    pub(super) fn eval<const DERIV: bool, const N: usize>(
        &self,
        x: &[f64],
        y: &[f64],
        work: &mut Work<N>,
        out: &mut Outputs<N>,
    ) {
        #[cfg(target_arch = "x86_64")]
        if crate::vmath::x86_has_avx512() {
            // SAFETY: the CPU has all of the function's target features.
            return unsafe { self.eval_avx512::<DERIV, N>(x, y, work, out) };
        }
        #[cfg(target_arch = "x86_64")]
        if crate::vmath::x86_has_avx2_fma() {
            // SAFETY: the CPU has both of the function's target features.
            return unsafe { self.eval_avx2_fma::<DERIV, N>(x, y, work, out) };
        }
        self.eval_base::<HAS_FMA, DERIV, N>(x, y, work, out);
    }

    /// [`Splines::eval_base`] built for AVX2 and FMA.
    ///
    /// # Safety
    ///
    /// The CPU must have AVX2 and FMA.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,fma")]
    unsafe fn eval_avx2_fma<const DERIV: bool, const N: usize>(
        &self,
        x: &[f64],
        y: &[f64],
        work: &mut Work<N>,
        out: &mut Outputs<N>,
    ) {
        self.eval_base::<true, DERIV, N>(x, y, work, out);
    }

    /// [`Splines::eval_base`] built for AVX-512.
    ///
    /// # Safety
    ///
    /// The CPU must have the features [`crate::vmath::x86_has_avx512`] tests
    /// for.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,fma,avx512f,avx512dq,avx512vl")]
    unsafe fn eval_avx512<const DERIV: bool, const N: usize>(
        &self,
        x: &[f64],
        y: &[f64],
        work: &mut Work<N>,
        out: &mut Outputs<N>,
    ) {
        self.eval_base::<true, DERIV, N>(x, y, work, out);
    }

    /// Evaluate the splines on any CPU, with code compiled for cubic splines
    /// alone where they are cubic on both axes.
    #[inline(always)]
    fn eval_base<const FMA: bool, const DERIV: bool, const N: usize>(
        &self,
        x: &[f64],
        y: &[f64],
        work: &mut Work<N>,
        out: &mut Outputs<N>,
    ) {
        if self.kx == 4 && self.ky == 4 {
            self.kernel::<FMA, DERIV, N>(4, 4, x, y, work, out);
        } else {
            self.kernel::<FMA, DERIV, N>(self.kx, self.ky, x, y, work, out);
        }
    }

    /// The arithmetic of [`Splines::eval`]. The orders are given as arguments,
    /// so that a call with constants is compiled for those orders alone.
    #[inline(always)]
    fn kernel<const FMA: bool, const DERIV: bool, const N: usize>(
        &self,
        kx: usize,
        ky: usize,
        x: &[f64],
        y: &[f64],
        work: &mut Work<N>,
        out: &mut Outputs<N>,
    ) {
        let nx = self.nx;
        let n = x.len();
        assert!(n <= N && y.len() == n && kx <= MAX_ORDER && ky <= MAX_ORDER);
        let Work { x: wx, y: wy } = work;
        wx.find_basis::<FMA, DERIV>(kx, nx, self.tx, x);
        wy.find_basis::<FMA, DERIV>(ky, self.ny, self.ty, y);

        // Add up the coefficients that apply to each point: along x first, and
        // then over the rows.
        for p in 0..n {
            let first = wx.interval[p] + 1 - kx + nx * (wy.interval[p] + 1 - ky);
            let len = nx * (ky - 1) + kx;
            let cu = &self.cu[first..][..len];
            let cv = &self.cv[first..][..len];
            let (by, dy) = (&wy.basis, &wy.slopes);
            let along = |c: &[f64], r: usize, rows: &[Row<N>; MAX_ORDER]| {
                row_sum::<FMA, N>(kx, &c[r * nx..][..kx], rows, p)
            };

            let (su, sv) = (along(cu, 0, &wx.basis), along(cv, 0, &wx.basis));
            let mut sum = [by[0][p] * su, by[0][p] * sv];
            if !DERIV {
                for (r, by) in by[..ky].iter().enumerate().skip(1) {
                    sum[0] = ma::<FMA>(by[p], along(cu, r, &wx.basis), sum[0]);
                    sum[1] = ma::<FMA>(by[p], along(cv, r, &wx.basis), sum[1]);
                }
            } else {
                let mut ux = by[0][p] * along(cu, 0, &wx.slopes);
                let mut vx = by[0][p] * along(cv, 0, &wx.slopes);
                let mut uy = dy[0][p] * su;
                let mut vy = dy[0][p] * sv;
                for (r, (by, dy)) in by[..ky].iter().zip(&dy[..ky]).enumerate().skip(1) {
                    let s = along(cu, r, &wx.basis);
                    sum[0] = ma::<FMA>(by[p], s, sum[0]);
                    uy = ma::<FMA>(dy[p], s, uy);
                    let s = along(cv, r, &wx.basis);
                    sum[1] = ma::<FMA>(by[p], s, sum[1]);
                    vy = ma::<FMA>(dy[p], s, vy);
                    ux = ma::<FMA>(by[p], along(cu, r, &wx.slopes), ux);
                    vx = ma::<FMA>(by[p], along(cv, r, &wx.slopes), vx);
                }
                out[2][p] = ux;
                out[3][p] = uy;
                out[4][p] = vx;
                out[5][p] = vy;
            }
            out[0][p] = sum[0];
            out[1][p] = sum[1];
        }
    }
}

impl<const N: usize> Axis<N> {
    /// Find the knot interval of each position `x`, and the B-splines of order
    /// `k` that are not zero there, with their derivatives if `DERIV` is set.
    /// Row r is that of the B-spline that multiplies coefficient
    /// `interval - k + 1 + r`, of the `ncoef` on the axis.
    #[inline(always)]
    fn find_basis<const FMA: bool, const DERIV: bool>(
        &mut self,
        k: usize,
        ncoef: usize,
        t: &[f64],
        x: &[f64],
    ) {
        let n = x.len();

        // Neighboring points are often in the same interval.
        let mut hint = k - 1;
        for (interval, &x) in self.interval.iter_mut().zip(x) {
            hint = find_interval(t, k, ncoef, x, hint);
            *interval = hint;
        }

        // Row r of the knots is knot r - k + 2 from the start of the interval.
        // They are taken point by point, which needs one test of the bounds of
        // `t` for each point.
        let nknot = 2 * k - 2;
        for (p, &i) in self.interval[..n].iter().enumerate() {
            let near = &t[i + 2 - k..][..nknot];
            for (row, &knot) in self.knots[..nknot].iter_mut().zip(near) {
                row[p] = knot;
            }
        }

        // Start with the B-spline of order one, and raise the order.
        self.basis[0][..n].fill(1.0);
        for j in 1..k {
            self.saved[..n].fill(0.0);
            for r in 0..j {
                raise_order::<FMA>(
                    x,
                    &self.knots[r + k - 1 - j][..n],
                    &self.knots[r + k - 1][..n],
                    &mut self.basis[r][..n],
                    &mut self.saved[..n],
                    &mut self.weights[r + 1][..n],
                );
            }
            self.basis[j][..n].copy_from_slice(&self.saved[..n]);
        }

        // The last pass has left the values that give the derivatives in rows
        // 1 to k-1 of the weights. The rows on either side are zero.
        if DERIV {
            self.weights[0][..n].fill(0.0);
            self.weights[k][..n].fill(0.0);
            let factor = (k - 1) as f64;
            for (r, slope) in self.slopes[..k].iter_mut().enumerate() {
                let (w0, w1) = (&self.weights[r][..n], &self.weights[r + 1][..n]);
                for ((d, &w0), &w1) in slope[..n].iter_mut().zip(w0).zip(w1) {
                    *d = factor * (w0 - w1);
                }
            }
        }
    }
}

/// The index `i` of the interval that holds a position on one axis, such that
/// `t[i] <= x < t[i + 1]`.
///
/// At the upper limit of the spline, `t[n]`, it is the last interval that has
/// a width. The position must be from `t[k - 1]` to `t[n]`, and these must
/// differ. The interval `hint` is tried first, and has no effect on the
/// result.
#[inline(always)]
fn find_interval(t: &[f64], k: usize, n: usize, x: f64, hint: usize) -> usize {
    if x >= t[hint] && x < t[hint + 1] {
        return hint;
    }
    if x >= t[n] {
        let mut lo = n - 1;
        while t[lo] == t[n] {
            lo -= 1;
        }
        return lo;
    }
    let (mut lo, mut hi) = (k - 1, n);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if x < t[mid] {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    lo
}

/// Do one step of the recurrence for the B-splines at each point.
///
/// On entry `b` is a B-spline of one order and `lo` and `hi` are the knots
/// between which it is not zero. It contributes to two B-splines of the next
/// order. `saved` has what the one before it contributed to the first of
/// these, which is completed and returned in `b`, and is returned holding what
/// it contributes to the second. `w` is returned holding the B-spline divided
/// by the distance between the knots.
#[inline(always)]
fn raise_order<const FMA: bool>(
    x: &[f64],
    lo: &[f64],
    hi: &[f64],
    b: &mut [f64],
    saved: &mut [f64],
    w: &mut [f64],
) {
    let points = b.iter_mut().zip(saved).zip(w).zip(x).zip(lo).zip(hi);
    for (((((b, saved), w), &x), &lo), &hi) in points {
        let q = *b / (hi - lo);
        *b = ma::<FMA>(hi - x, q, *saved);
        *saved = (x - lo) * q;
        *w = q;
    }
}

/// The sum of the products of the `k` coefficients `c` in a row with the
/// values at point `p` of the B-splines, or of their derivatives.
#[inline(always)]
fn row_sum<const FMA: bool, const N: usize>(
    k: usize,
    c: &[f64],
    b: &[Row<N>; MAX_ORDER],
    p: usize,
) -> f64 {
    let mut sum = c[0] * b[0][p];
    if k > 1 {
        sum = ma::<FMA>(c[1], b[1][p], sum);
    }
    if k == 3 {
        sum = ma::<FMA>(c[2], b[2][p], sum);
    } else if k > 3 {
        sum += ma::<FMA>(c[3], b[3][p], c[2] * b[2][p]);
    }
    if k == 5 {
        sum = ma::<FMA>(c[4], b[4][p], sum);
    } else if k > 5 {
        sum += ma::<FMA>(c[5], b[5][p], c[4] * b[4][p]);
    }
    sum
}

/// Estimate the position at which a spline has each value in `want`.
///
/// The spline is taken to add a small displacement to a position, which hardly
/// changes over that distance. `guess` holds its value at the position `want`,
/// so the displacement is their difference, and is returned holding the
/// estimate.
pub(super) fn guess(want: &[f64], guess: &mut [f64]) {
    for (guess, &want) in guess.iter_mut().zip(want) {
        *guess = 2.0 * want - *guess;
    }
}

/// The smallest usable determinant, as a fraction of the sum of the absolute
/// values of its two terms, and the limits that sum must be between.
pub(super) struct Limits {
    pub(super) det_tol: f64,
    pub(super) min_sum: f64,
    pub(super) max_sum: f64,
}

/// Find the step at each of the first `n` points that removes a residual, by
/// solving two linear equations.
///
/// `f` has the residuals in u and v, and then du/dx, du/dy, dv/dx and dv/dy.
/// `solved` is returned holding whether the equations for a point were solved.
/// They are not if they are outside `limits`, or not finite, and the step then
/// has no meaning.
pub(super) fn step<const N: usize>(
    n: usize,
    f: &Outputs<N>,
    limits: &Limits,
    dx: &mut Row<N>,
    dy: &mut Row<N>,
    solved: &mut [bool; N],
) {
    let [ru, rv, ux, uy, vx, vy] = f.each_ref().map(|row| &row[..n]);
    let (dx, dy, solved) = (&mut dx[..n], &mut dy[..n], &mut solved[..n]);
    for p in 0..n {
        let p0 = ux[p] * vy[p];
        let p1 = uy[p] * vx[p];
        let sum = p0.abs() + p1.abs();
        let det = p0 - p1;
        dx[p] = (vy[p] * ru[p] - uy[p] * rv[p]) / det;
        dy[p] = (ux[p] * rv[p] - vx[p] * ru[p]) / det;
        // Written so that a NaN fails it.
        solved[p] =
            sum > limits.min_sum && sum < limits.max_sum && det.abs() > limits.det_tol * sum;
    }
}

#[cfg(test)]
mod tests;
