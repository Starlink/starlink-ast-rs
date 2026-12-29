// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Inverting a square matrix, and solving simultaneous equations.
//!
//! The elements of a matrix that connects two sets of axes carry the units of
//! those axes, so the size of an element, or of the determinant, says nothing
//! about whether the matrix is singular: the matrix for a cube with sky axes
//! in radians and wavelength in meters may have a determinant of 1.0e-22 or
//! less. Neither function here lets the units decide it.
// C: the protected functions astMtrSolve and astMtrSolveVec of matrixmap.c,
// whose arithmetic these follow operation for operation, so that an inverse
// written to a dump has C's digits.

use smallvec::{SmallVec, smallvec};

use crate::math::{frexp, ldexp};

/// The largest number of rows for which [`mtr_solve`] allocates no memory.
const NSMALL: usize = 10;

/// Room for the elements of a matrix of that many rows: `smallvec` holds no
/// array of exactly 100.
const NSMALL2: usize = 128;

/// A sum is taken to be nothing but rounding error if it is less than this
/// fraction of the sum of the absolute values of its terms: a pivot, or the
/// determinant that [`mtr_solve_vec`] finds for a 2x2 or 3x3 matrix, which is
/// then singular. It allows for errors of a few times `f64::EPSILON` in each
/// element.
pub(super) const DETTOL: f64 = 16.0 * f64::EPSILON;

/// The range of that sum for which [`mtr_solve_vec`] evaluates the terms
/// directly. The terms may underflow or overflow outside it.
pub(super) const MINSUM: f64 = 1.0e-200;
pub(super) const MAXSUM: f64 = 1.0e200;

/// Replace the `n` by `n` matrix `a`, held row by row, by its inverse, and
/// the vector `y`, if one is given, by the vector X for which A.X = Y.
///
/// Returns the determinant of the matrix, or `None` if it is singular, when
/// `a` and `y` are left with no useful value. The determinant of a matrix
/// that is not singular may be too small to be represented, and is then zero.
///
/// The matrix is taken to be singular only if subtracting nearly equal
/// numbers has left nothing but rounding error, either in one of the pivots
/// or in the product of the inverse with the matrix. Each test compares a sum
/// with the sum of the absolute values of its terms. Multiplying a row or
/// column of the matrix by a constant changes both by the same factor, and so
/// does not affect the result.
///
/// Each row, and then each column, is first scaled so that its largest
/// element is of order unity. This gives a better choice of pivots, and
/// prevents overflow. The scale factors are powers of two, so that applying
/// and removing them introduces no rounding error.
///
/// The inverse is then corrected so that the error in each element is small
/// compared to the terms from which that element is formed, and not just
/// compared to the largest element. In particular, an element that would be
/// zero if there were no rounding errors is returned as exactly zero. An axis
/// value may be many orders of magnitude larger than the size of a pixel on
/// that axis, so even a very small error in such an element could cause a
/// significant change on an unrelated axis.
///
/// No element should be `BAD_VALUE`.
pub(crate) fn mtr_solve(n: usize, a: &mut [f64], y: Option<&mut [f64]>) -> Option<f64> {
    solve_matrix(n, a, y, true)
}

/// Do the work of [`mtr_solve`] and [`mtr_solve_vec`].
///
/// The inverse is left without its correction if `refine` is false, which is
/// enough if only the solution of the equations is of interest, since that is
/// always corrected.
// The comparisons are C's, whose outcome for a NaN they keep: a NaN is found
// to be the largest element, and fails the tests of the pivot and the product.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
fn solve_matrix(n: usize, a: &mut [f64], y: Option<&mut [f64]>, refine: bool) -> Option<f64> {
    debug_assert_eq!(a.len(), n * n, "matrix must be n*n");
    debug_assert!(y.as_ref().is_none_or(|y| y.len() == n), "vector length");

    let mut rfac: SmallVec<[f64; NSMALL]> = smallvec![0.0; n];
    let mut cfac: SmallVec<[f64; NSMALL]> = smallvec![0.0; n];
    let mut pivot: SmallVec<[usize; NSMALL]> = smallvec![0; n];
    let mut dexp = 0;

    // Scale each row so that its largest element is in the range 0.5 to 1.0.
    // The matrix is singular if a row is entirely zero.
    for (row, fac) in a.chunks_exact_mut(n).zip(&mut rfac) {
        let mut big = 0.0;
        for v in &*row {
            let t = v.abs();
            if !(t <= big) {
                big = t;
            }
        }
        if big == 0.0 || !big.is_finite() {
            return None;
        }
        let e = scale_exponent(big);
        *fac = ldexp(1.0, -e);
        for v in row {
            *v *= *fac;
        }
        dexp += e;
    }

    // Do the same for each column. No element is now greater than one, so the
    // columns that have an element of 0.5 or more need no scaling.
    for j in 0..n {
        let mut big = 0.0;
        for i in 0..n {
            let t = a[i * n + j].abs();
            if t > big {
                big = t;
            }
        }
        if big == 0.0 {
            return None;
        }
        if big >= 0.5 {
            cfac[j] = 1.0;
        } else {
            let e = scale_exponent(big);
            cfac[j] = ldexp(1.0, -e);
            for i in 0..n {
                a[i * n + j] *= cfac[j];
            }
            dexp += e;
        }
    }

    // A copy of the scaled matrix, and for each element of the matrix the sum
    // of the absolute values of all the terms that have been added together to
    // form it.
    let orig: SmallVec<[f64; NSMALL2]> = SmallVec::from_slice(a);
    let mut mag: SmallVec<[f64; NSMALL2]> = a.iter().map(|v| v.abs()).collect();

    // Invert the scaled matrix in place, one pivot at a time.
    let mut d = 1.0;
    for k in 0..n {
        // Use the largest remaining element in this column as the pivot.
        pivot[k] = k;
        let mut big = a[k * n + k].abs();
        for i in k + 1..n {
            let t = a[i * n + k].abs();
            if t > big {
                big = t;
                pivot[k] = i;
            }
        }

        // The matrix is singular if the pivot is no larger than the rounding
        // error in the terms from which it was formed. The test succeeds if
        // the pivot is zero or a NaN.
        if !(big > DETTOL * mag[pivot[k] * n + k]) {
            return None;
        }

        // Move it to the diagonal by swapping rows.
        if pivot[k] != k {
            for j in 0..n {
                a.swap(k * n + j, pivot[k] * n + j);
                mag.swap(k * n + j, pivot[k] * n + j);
            }
            d = -d;
        }
        d *= a[k * n + k];

        // Divide the pivot row by the pivot, and then subtract a multiple of
        // it from every other row so as to clear the rest of the column. The
        // column is used to hold the corresponding column of the inverse.
        let (above, rest) = a.split_at_mut(k * n);
        let (rowk, below) = rest.split_at_mut(n);
        rowk[k] = 1.0 / rowk[k];
        for j in 0..n {
            if j != k {
                rowk[j] *= rowk[k];
            }
        }
        let others = (0..k).chain(k + 1..n);
        for (i, row) in others.zip(above.chunks_exact_mut(n).chain(below.chunks_exact_mut(n))) {
            for j in 0..n {
                if j != k {
                    let t = row[k] * rowk[j];
                    row[j] -= t;
                    mag[i * n + j] += t.abs();
                }
            }
            row[k] *= -rowk[k];
        }
    }

    // Swapping two rows of a matrix swaps the corresponding columns of its
    // inverse, so undo the swaps in reverse order.
    for k in (0..n).rev() {
        if pivot[k] != k {
            for row in a.chunks_exact_mut(n) {
                row.swap(k, pivot[k]);
            }
        }
    }

    // Each diagonal element of the product of the inverse and the matrix is a
    // sum of terms that should come to one. No digit of it is significant if
    // the sum of their absolute values is of order 1.0/EPSILON, and the matrix
    // is then singular. The test fails if the inverse contains a NaN.
    for i in 0..n {
        let mut sum = 0.0;
        for j in 0..n {
            sum += (a[i * n + j] * orig[j * n + i]).abs();
        }
        if !(DETTOL * sum < 1.0) {
            return None;
        }
    }

    if refine {
        refine_inverse(n, a, &orig, mag);
    }

    // Multiply the scaled Y vector by the inverse to get the solution. Then
    // find the amount by which the solution fails to satisfy the equations,
    // and use it to correct the solution in the same way.
    if let Some(y) = y {
        let mut corr: SmallVec<[f64; NSMALL]> = smallvec![0.0; n];
        for i in 0..n {
            y[i] *= rfac[i];
        }
        for i in 0..n {
            for j in 0..n {
                corr[i] += a[i * n + j] * y[j];
            }
        }
        for i in 0..n {
            for j in 0..n {
                y[i] -= orig[i * n + j] * corr[j];
            }
        }
        for i in 0..n {
            for j in 0..n {
                corr[i] += a[i * n + j] * y[j];
            }
        }
        for i in 0..n {
            y[i] = corr[i] * cfac[i];
        }
    }

    // Remove the scaling. The rows of the inverse correspond to the columns of
    // the supplied matrix, and its columns to the rows.
    for i in 0..n {
        for j in 0..n {
            a[i * n + j] *= cfac[i] * rfac[j];
            if !a[i * n + j].is_finite() {
                return None;
            }
        }
    }
    Some(ldexp(d, dexp))
}

/// Correct `a`, the approximate inverse of the `n` by `n` matrix `orig`, with
/// one step of iterative refinement. `res` is work space of the same size.
///
/// If X is the approximate inverse of the matrix A, and R is the difference
/// between the unit matrix and A.X, then the exact inverse is
/// X.(I + R + R.R + ...), of which X + X.R is returned.
fn refine_inverse(n: usize, a: &mut [f64], orig: &[f64], mut res: SmallVec<[f64; NSMALL2]>) {
    for i in 0..n {
        for j in 0..n {
            let mut t = if i == j { 1.0 } else { 0.0 };
            for k in 0..n {
                t -= orig[i * n + k] * a[k * n + j];
            }
            res[i * n + j] = t;
        }
    }

    // Improve X by adding X.R on to it, one row at a time. The uncertainty in
    // each new element is the rounding error in the sum, plus an upper limit
    // on the size of the first term that has been left out, (X.R).R.
    let mut corr: SmallVec<[f64; NSMALL]> = smallvec![0.0; n];
    let mut err: SmallVec<[f64; NSMALL]> = smallvec![0.0; n];
    for row in a.chunks_exact_mut(n) {
        for j in 0..n {
            corr[j] = 0.0;
            let mut sum = row[j].abs();
            for k in 0..n {
                let t = row[k] * res[k * n + j];
                corr[j] += t;
                sum += t.abs();
            }
            err[j] = DETTOL * sum;
        }

        // Leave an element unchanged if the correction is no larger than a
        // few rounding errors in its value. Otherwise correct it. If the new
        // value is no larger than its uncertainty it has no significant
        // digits, and would be zero if there were no rounding errors.
        for j in 0..n {
            if corr[j].abs() > DETTOL * row[j].abs() {
                for k in 0..n {
                    err[j] += (corr[k] * res[k * n + j]).abs();
                }
                row[j] += corr[j];
                if row[j].abs() <= err[j] {
                    row[j] = 0.0;
                }
            }
        }
    }
}

/// The power of two that brings `big` into the range 0.5 to 1.0, limited so
/// that the reciprocal of the smallest number does not overflow.
fn scale_exponent(big: f64) -> i32 {
    frexp(big).1.max(f64::MIN_EXP)
}

/// Replace the vector `y` by the vector X for which A.X = Y, where `a` is an
/// `n` by `n` matrix held row by row.
///
/// Returns whether the equations were solved: they are not if the matrix is
/// singular, when `y` is left with no useful value. The elements of `a` have
/// none after either result, and none of them should be `BAD_VALUE`.
///
/// This is faster than [`mtr_solve`] if there are two or three equations, and
/// is for iterative algorithms that solve a different set of equations for
/// every point that is transformed.
///
/// The determinant of a matrix is a sum of products that each contain one
/// element from every row and column. So multiplying a row or column by a
/// constant multiplies every product by the same constant, and does not
/// change the ratio of the determinant to the sum of the absolute values of
/// the products. The matrix is singular if that ratio is no greater than
/// could be caused by rounding errors.
#[inline]
pub(crate) fn mtr_solve_vec(n: usize, a: &mut [f64], y: &mut [f64]) -> bool {
    match (&*a, &mut *y) {
        // The tests of `sum` fail if it is a NaN.
        (&[a0, a1, a2, a3], [y0, y1]) if n == 2 => {
            let p0 = a0 * a3;
            let p1 = a1 * a2;
            let sum = p0.abs() + p1.abs();
            if sum > MINSUM && sum < MAXSUM {
                let det = p0 - p1;
                if det.abs() <= DETTOL * sum {
                    return false;
                }
                let x0 = (a3 * *y0 - a1 * *y1) / det;
                let x1 = (a0 * *y1 - a2 * *y0) / det;
                *y0 = x0;
                *y1 = x1;
                return true;
            }
        }

        // Find the cofactors of the first row, and so the determinant.
        (&[a0, a1, a2, a3, a4, a5, a6, a7, a8], [y0, y1, y2]) if n == 3 => {
            let p0 = a4 * a8;
            let p1 = a5 * a7;
            let p2 = a5 * a6;
            let p3 = a3 * a8;
            let p4 = a3 * a7;
            let p5 = a4 * a6;
            let sum = a0.abs() * (p0.abs() + p1.abs())
                + a1.abs() * (p2.abs() + p3.abs())
                + a2.abs() * (p4.abs() + p5.abs());
            if sum > MINSUM && sum < MAXSUM {
                let c0 = p0 - p1;
                let c1 = p2 - p3;
                let c2 = p4 - p5;
                let det = a0 * c0 + a1 * c1 + a2 * c2;
                if det.abs() <= DETTOL * sum {
                    return false;
                }

                // Each element of the solution is the product of Y with the
                // cofactors of one column, divided by the determinant.
                let x0 = c0 * *y0 + (a2 * a7 - a1 * a8) * *y1 + (a1 * a5 - a2 * a4) * *y2;
                let x1 = c1 * *y0 + (a0 * a8 - a2 * a6) * *y1 + (a2 * a3 - a0 * a5) * *y2;
                let x2 = c2 * *y0 + (a1 * a6 - a0 * a7) * *y1 + (a0 * a4 - a1 * a3) * *y2;
                *y0 = x0 / det;
                *y1 = x1 / det;
                *y2 = x2 / det;
                return true;
            }
        }
        _ => {}
    }

    // Use the general method for more equations, or if the terms could not be
    // evaluated safely. The accuracy of the solution does not depend on
    // whether the inverse matrix is refined.
    solve_matrix(n, a, Some(y), false).is_some()
}

// Generated; formatted by its generator rather than rustfmt.
#[cfg(test)]
#[rustfmt::skip]
#[path = "../../tests/mtr_solve_oracle/cases.rs"]
mod cases;

#[cfg(test)]
mod tests {
    use super::*;

    fn values(bits: &[u64]) -> Vec<f64> {
        bits.iter().map(|&b| f64::from_bits(b)).collect()
    }

    /// The bits of each value, every NaN being the same one.
    fn bits(values: &[f64]) -> Vec<u64> {
        values
            .iter()
            .map(|v| if v.is_nan() { f64::NAN } else { *v }.to_bits())
            .collect()
    }

    /// Both functions give C's results bit for bit, captured by
    /// `tools/oracle_fixtures/mtr_solve_probe.c`, and the inverse and the
    /// determinant do not depend on whether a vector is given.
    #[test]
    fn the_solvers_match_the_c_library_bit_for_bit() {
        for &(name, n, matrix, vector, solved, solved_vec) in cases::CASES {
            let (mut a, mut y) = (values(matrix), values(vector));
            let det = mtr_solve(n, &mut a, Some(&mut y));
            let got = det.map(|d| (bits(&[d])[0], bits(&a), bits(&y)));
            let want = solved.map(|(d, a, y)| (d, a.to_vec(), y.to_vec()));
            assert_eq!(got, want, "{name}: mtr_solve");

            let mut a = values(matrix);
            let det = mtr_solve(n, &mut a, None);
            let got = det.map(|d| (bits(&[d])[0], bits(&a)));
            assert_eq!(got, want.map(|(d, a, _)| (d, a)), "{name}: with no vector");

            let (mut a, mut y) = (values(matrix), values(vector));
            let got = mtr_solve_vec(n, &mut a, &mut y).then(|| bits(&y));
            assert_eq!(got.as_deref(), solved_vec, "{name}: mtr_solve_vec");
        }
    }
}
