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

/// [`mtr_solve_vec`] takes a 2x2 or 3x3 matrix to be singular if its
/// determinant is less than this fraction of the sum of the absolute values
/// of the terms that are added to form it. It allows for errors of a few
/// times `f64::EPSILON` in each element.
const DETTOL: f64 = 16.0 * f64::EPSILON;

/// The range of that sum for which [`mtr_solve_vec`] evaluates the terms
/// directly. The terms may underflow or overflow outside it.
const MINSUM: f64 = 1.0e-200;
const MAXSUM: f64 = 1.0e200;

/// Replace the `n` by `n` matrix `a`, held row by row, by its inverse, and
/// the vector `y`, if one is given, by the vector X for which A.X = Y.
///
/// Returns the determinant of the matrix, or `None` if it is singular, when
/// `a` and `y` are left with no useful value. The determinant of a matrix
/// that is not singular may be too small to be represented, and is then zero.
///
/// Each row, and then each column, is first scaled so that its largest
/// element is of order unity, which removes the units. The scaled matrix is
/// taken to be singular if its condition number is so large that rounding
/// errors alone could make it singular, when no digit of the inverse would be
/// significant. The scale factors are powers of two, so that applying and
/// removing them introduces no rounding error.
///
/// No element should be `BAD_VALUE`.
// The comparisons are C's, whose outcome for a NaN they keep: a NaN is found
// to be the largest element, and fails the test of the condition number.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub(crate) fn mtr_solve(n: usize, a: &mut [f64], mut y: Option<&mut [f64]>) -> Option<f64> {
    debug_assert_eq!(a.len(), n * n, "matrix must be n*n");
    debug_assert!(y.as_ref().is_none_or(|y| y.len() == n), "vector length");

    let mut rfac: SmallVec<[f64; NSMALL]> = smallvec![0.0; n];
    let mut cfac: SmallVec<[f64; NSMALL]> = smallvec![0.0; n];
    let mut pivot: SmallVec<[usize; NSMALL]> = smallvec![0; n];
    let mut dexp = 0;

    // Scale each row so that its largest element is in the range 0.5 to 1.0.
    // The matrix is singular if a row is entirely zero.
    for i in 0..n {
        let row = &mut a[i * n..(i + 1) * n];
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
        rfac[i] = ldexp(1.0, -e);
        for v in row {
            *v *= rfac[i];
        }
        if let Some(y) = y.as_deref_mut() {
            y[i] *= rfac[i];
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

    // The norm of the scaled matrix: the largest sum of the absolute values
    // in any row.
    let mut anorm = 0.0;
    for row in a.chunks_exact(n) {
        let sum = abs_sum(row);
        if sum > anorm {
            anorm = sum;
        }
    }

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
        if big == 0.0 {
            return None;
        }

        // Move it to the diagonal by swapping rows.
        if pivot[k] != k {
            for j in 0..n {
                a.swap(k * n + j, pivot[k] * n + j);
            }
            if let Some(y) = y.as_deref_mut() {
                y.swap(k, pivot[k]);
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
        if let Some(y) = y.as_deref_mut() {
            y[k] *= rowk[k];
        }
        let others = (0..k).chain(k + 1..n);
        for (i, row) in others.zip(above.chunks_exact_mut(n).chain(below.chunks_exact_mut(n))) {
            for j in 0..n {
                if j != k {
                    row[j] -= row[k] * rowk[j];
                }
            }
            if let Some(y) = y.as_deref_mut() {
                y[i] -= row[k] * y[k];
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

    // The product of the norms of the scaled matrix and of its inverse is the
    // condition number. Relative errors of EPSILON in the elements can make
    // the matrix singular if this is of order 1.0/EPSILON. The factor of "n"
    // allows for the errors that accumulate along a row.
    let mut inorm = 0.0;
    for row in a.chunks_exact(n) {
        let sum = abs_sum(row);
        if !(sum <= inorm) {
            inorm = sum;
        }
    }
    if !(anorm * inorm < 1.0 / (n as f64 * f64::EPSILON)) {
        return None;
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
        if let Some(y) = y.as_deref_mut() {
            y[i] *= cfac[i];
        }
    }
    Some(ldexp(d, dexp))
}

/// The power of two that brings `big` into the range 0.5 to 1.0, limited so
/// that the reciprocal of the smallest number does not overflow.
fn scale_exponent(big: f64) -> i32 {
    frexp(big).1.max(f64::MIN_EXP)
}

/// The sum of the absolute values in a row.
fn abs_sum(row: &[f64]) -> f64 {
    row.iter().fold(0.0, |sum, v| sum + v.abs())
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
    // evaluated safely.
    mtr_solve(n, a, Some(y)).is_some()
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
