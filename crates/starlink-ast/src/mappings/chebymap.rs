// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Chebyshev polynomial transformation mapping.
//!
//! A `ChebyMap` is similar to a [`PolyMap`] but uses Chebyshev polynomial
//! basis functions instead of simple powers. The input domain is normalized
//! to [-1, 1] before evaluation, and points outside the domain produce
//! [`BAD_VALUE`] outputs.
//!
//! C defines no `chebymap.c::MapMerge`, so a ChebyMap inherits PolyMap's
//! (`polymap.c:3617`), and this class ports both of its halves: the coefficient
//! consolidation (`polymap.c:3644-3765`), which combines terms over the same
//! basis-function orders, and the linear replacement (`:3767-3918`), which
//! rebuilds an all-linear transformation as a `MatrixMap` and a `ShiftMap` with
//! the input normalization folded in.
//!
//! The iterative inverse is the ChebyMap's own (`chebymap.c` `IterInverse`,
//! `IterSteps`, `GetJacobian` and `LinearGuess`, the protected PolyMap hooks it
//! overrides): a Newton iteration confined to the forward bounding box, with
//! the Jacobian of the Chebyshev series taken analytically and the first guess
//! an affine approximation at the center of the box. A ChebyMap whose forward
//! series has no Chebyshev normalization (an ordinary polynomial, the state a
//! dump without `FSCL` cards loads) uses PolyMap's unbounded algorithm, as the C
//! overrides call their parent for it.
//!
//! C holds each normalization as a pair of pointers, `scale_f`/`offset_f` and
//! `scale_i`/`offset_i`, NULL when the series has none; here each is an
//! `Option<Vec<f64>>`, `None` in the same cases: no coefficients for that
//! direction, or a dump with no scale cards for it. The forward bounds the
//! ChebyMap was created with are kept beside the normalization, for
//! [`forward_lbnd`](ChebyMap::forward_lbnd) and
//! [`forward_ubnd`](ChebyMap::forward_ubnd), and are `None` exactly when it is.

use crate::mappings::helpers::{BadRule, Checked, Propagate};
use std::cell::{Ref, RefCell};

use ndarray::Array2;

use crate::constants::BAD_VALUE;
use crate::coords::{PointSet, Points, PointsMut};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::serial::{Node, Serializable, read_mapping_base, write_mapping_base};

use super::cmpmap::{CmpMap, Composition};
use super::helpers::ast_equal;
use super::mtr_solve::mtr_solve_vec;
use super::polymap::{
    InverseSpace, PolyFit, PolyMap, PolyPowers, PolyTerm, PowerBlock, clear, grow, inverse_batches,
    monomial_powers, monomial_powers_block, poly_transform, values_of,
};
use super::rate::numeric_rate;
use super::unit::UnitMap;
use super::{DynMapping, Mapping, MatrixMap, PermMap, ShiftMap};
use crate::mappings::SimplifiedRecord;

/// A Jacobian row whose norm is at most this fraction of the bound on the
/// variation of its output over the box is singular: an output the series
/// does not change, or changes by an amount rounding can produce (chebymap.c
/// `SINGULAR_SLOPE`).
const SINGULAR_SLOPE: f64 = 1.0e-10;

/// C's `astISGOOD`: neither bad, as the rule `R` marks it, nor non-finite.
#[inline(always)]
fn is_good<R: BadRule>(x: f64) -> bool {
    !(R::CHECKS && x == BAD_VALUE) && x.is_finite()
}

/// C's `astMAX`, which keeps the second value when the comparison fails.
fn c_max(a: f64, b: f64) -> f64 {
    if a > b { a } else { b }
}

/// C's `astMIN`, which keeps the second value when the comparison fails.
fn c_min(a: f64, b: f64) -> f64 {
    if a < b { a } else { b }
}

/// C's `nextafter(x, toward)`.
fn next_after(x: f64, toward: f64) -> f64 {
    if x.is_nan() || toward.is_nan() {
        x + toward
    } else if toward > x {
        x.next_up()
    } else if toward < x {
        x.next_down()
    } else {
        toward
    }
}

/// Move `bound` toward `towards` one representable value at a time while its
/// normalized value `bound * scale + offset` lies outside [-1, 1] and the
/// move brings it closer (chebymap.c `NudgeIntoDomain`). The test is C's
/// negated comparison, so a residual that is NaN ends the loop.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
fn nudge_into_domain(mut bound: f64, towards: f64, scale: f64, offset: f64) -> f64 {
    let mut resid = (bound * scale + offset).abs();
    while resid > 1.0 {
        let next = next_after(bound, towards);
        if next == bound {
            break;
        }
        let nresid = (next * scale + offset).abs();
        if !(nresid < resid) {
            break;
        }
        bound = next;
        resid = nresid;
    }
    bound
}

/// The normalized coordinate `x`, or the end of [-1, 1] it lies just outside
/// of if no more than rounding put it there (chebymap.c `PolyPowers`). At an
/// end of the box the product `bound * scale` is at most `1 + |offset|` in
/// magnitude, so rounding it, and the stored scale and offset, can move the
/// end outside the range, most of all where the two terms nearly cancel. A
/// position further out is left outside, and the series is never evaluated
/// beyond the range.
#[inline(always)]
fn clamp_round_off(x: f64, offset: f64) -> f64 {
    let excess = x.abs() - 1.0;
    if excess > 0.0 && x.is_finite() && excess <= 2.0 * f64::EPSILON * (1.0 + offset.abs()) {
        1.0_f64.copysign(x)
    } else {
        x
    }
}

/// The bounds that `scale` and `offset` normalize onto [-1, 1], as `(lbnd,
/// ubnd)`, or `None` when they describe no usable interval: a zero or
/// non-finite scale, a non-finite offset, a bound that does not fit a double,
/// or an interval too narrow to hold a value that normalizes within [-1, 1]
/// (chebymap.c `AxisBounds`). Each bound is moved inward until it normalizes
/// within [-1, 1], without the allowance [`clamp_round_off`] makes, so a bound
/// returned here always evaluates without BAD, and the orientation of the box
/// is kept: a descending box gives `lbnd > ubnd`.
fn axis_bounds(scale: f64, offset: f64) -> Option<(f64, f64)> {
    if scale == 0.0 || !scale.is_finite() || !offset.is_finite() {
        return None;
    }
    let a = (-1.0 - offset) / scale;
    let b = (1.0 - offset) / scale;
    if !a.is_finite() || !b.is_finite() {
        return None;
    }
    let a = nudge_into_domain(a, b, scale, offset);
    let b = nudge_into_domain(b, a, scale, offset);
    if (a * scale + offset).abs() > 1.0 {
        return None;
    }
    if (b * scale + offset).abs() > 1.0 {
        return None;
    }
    Some((a, b))
}

/// The scale and offset that normalize `[lbnd, ubnd]` onto [-1, 1] on each
/// axis (chebymap.c `astInitChebyMap`), or the zero-width axis.
fn normalization(lbnd: &[f64], ubnd: &[f64]) -> Result<(Vec<f64>, Vec<f64>), usize> {
    let mut scale = vec![0.0; lbnd.len()];
    let mut offset = vec![0.0; lbnd.len()];
    for i in 0..lbnd.len() {
        if ubnd[i] == lbnd[i] {
            return Err(i);
        }
        scale[i] = 2.0 / (ubnd[i] - lbnd[i]);
        offset[i] = -(ubnd[i] + lbnd[i]) / (ubnd[i] - lbnd[i]);
    }
    Ok((scale, offset))
}

/// The scale factors and offsets of one direction's normalization, each
/// `None` when the series has none.
type Normalization = (Option<Vec<f64>>, Option<Vec<f64>>);

/// One term of the derivative of a Chebyshev series with respect to one input
/// (chebymap.c `ChebyDerivTerm`), its `powers` already holding the derivative
/// order on that input.
struct DerivTerm {
    output: usize,
    powers: Vec<usize>,
    coeff: f64,
}

/// What one pass of the iterative inverse solves for each position, and what
/// it records about them (chebymap.c `IterInverse`).
///
/// The slices over inputs are indexed by axis and those over positions by
/// position; `scales` and `steps` hold every axis of one position together.
struct NewtonSolver<'a> {
    /// Whether this is the final pass, which only checks the last candidate.
    last: bool,
    tol: f64,
    lbnd: &'a [f64],
    ubnd: &'a [f64],
    /// The half-width of the box on each input.
    width: &'a [f64],
    /// The bound on the variation of each output over the box.
    outscale: &'a [f64],
    /// The norm of each row of the Jacobian, for the positions in `stepping`.
    scales: &'a mut [f64],
    /// The step in each input over its half-width, likewise.
    steps: &'a mut [f64],
    /// The scaled residual, likewise.
    norms: &'a mut [f64],
    /// Whether each position is to search for an acceptable step.
    stepping: &'a mut [bool],
    /// Whether each position is resolved.
    flags: &'a mut [bool],
    /// Whether each position has been moved off a singular point.
    nudged: &'a mut [bool],
    /// The number of positions resolved.
    nconv: &'a mut usize,
    /// The number of positions whose forward value is out of date.
    stale: &'a mut usize,
}

impl NewtonSolver<'_> {
    /// For each position not yet resolved, invert `Dy = Jacobian.Dx` for the
    /// offset `Dx` from the current guess to its required value.
    ///
    /// `n` is the number of axes. `slopes` holds the derivative of each output
    /// with respect to each input, an output at a time, `offsets` the distance
    /// of each output from its target, and `guesses` the current inputs.
    #[inline(always)]
    fn solve<R: BadRule>(
        &mut self,
        n: usize,
        slopes: &[&[f64]],
        offsets: &[&[f64]],
        guesses: &mut [&mut [f64]],
    ) {
        let slopes = &slopes[..n * n];
        let offsets = &offsets[..n];
        let guesses = &mut guesses[..n];
        let (lbnd, ubnd) = (&self.lbnd[..n], &self.ubnd[..n]);
        let (width, outscale) = (&self.width[..n], &self.outscale[..n]);
        let mut mat = vec![0.0; n * n];
        let mut vec = vec![0.0; n];
        let mut scale = vec![0.0; n];
        let (mat, vec, scale) = (&mut mat[..n * n], &mut vec[..n], &mut scale[..n]);

        for ipoint in 0..self.flags.len() {
            if self.flags[ipoint] {
                continue;
            }
            for (m, slope) in mat.iter_mut().zip(slopes) {
                *m = slope[ipoint];
            }
            for (v, offset) in vec.iter_mut().zip(offsets) {
                *v = offset[ipoint];
            }

            // Check the residual before the Jacobian: an exact solution is
            // usable even at a singular point. BAD values must never reach
            // the equation solver.
            let mut sing = false;
            let mut norm = 0.0;
            let mut valid = true;
            let mut exact = true;
            for &v in &*vec {
                if !is_good::<R>(v) {
                    valid = false;
                }
                if v != 0.0 {
                    exact = false;
                }
            }
            if valid && exact {
                self.flags[ipoint] = true;
                *self.nconv += 1;
                continue;
            }

            // Solve for dimensionless steps (dx divided by the input
            // half-width). Scale each equation by its Jacobian row norm to
            // avoid dependence on arbitrary input or output units in the
            // singularity and residual tests. A row that is negligible
            // against the bound on its output is singular for this purpose,
            // whatever the equation solver would make of it: once normalized
            // to unit norm it would yield a step far outside the box that no
            // amount of backtracking could bring back inside.
            for irow in 0..n {
                let row = &mut mat[irow * n..][..n];
                scale[irow] = 0.0;
                for (m, &w) in row.iter_mut().zip(width) {
                    if !is_good::<R>(*m) {
                        valid = false;
                    }
                    *m *= w;
                    scale[irow] += m.abs();
                }
                if !scale[irow].is_finite() {
                    valid = false;
                }
                if scale[irow] <= SINGULAR_SLOPE * outscale[irow] {
                    sing = true;
                }
                if scale[irow] > 0.0 {
                    for m in row {
                        *m /= scale[irow];
                    }
                    vec[irow] /= scale[irow];
                }
                if !vec[irow].is_finite() {
                    valid = false;
                }
                norm = c_max(norm, vec[irow].abs());
            }
            if !valid {
                sing = true;
            }
            if !sing {
                sing = !mtr_solve_vec(n, mat, vec);
            }

            if sing {
                // Nudge the position once off the seed that produced the
                // singular matrix and try again next iteration. A position
                // singular a second time, or singular on the final pass,
                // cannot be evaluated, so it is unsolved.
                if !self.nudged[ipoint] && !self.last {
                    // Move once off a stationary point and evaluate the
                    // forward transformation there next time. This needs an
                    // update still to come: on the final pass the moved
                    // position could not be checked against the target. Nudge
                    // upward unless that would leave the box, rather than
                    // comparing room on each side: the seed is usually the
                    // exact box midpoint, and a room comparison there is a
                    // tie broken only by the last bit of rounding, which a
                    // fused multiply-add can flip.
                    self.nudged[ipoint] = true;
                    *self.stale += 1;
                    for (icoord, guess) in guesses.iter_mut().enumerate() {
                        let xx = guess[ipoint];
                        guess[ipoint] = if xx + 0.25 * width[icoord] <= ubnd[icoord] {
                            xx + 0.25 * width[icoord]
                        } else {
                            xx - 0.25 * width[icoord]
                        };
                    }
                } else {
                    ChebyMap::mark_unsolved::<R>(guesses, ipoint, self.flags, self.nconv);
                }
                continue;
            }

            // Has the position converged, run out of updates, or does it need
            // a step?
            let mut valid = true;
            let mut stepnorm = 0.0;
            for &v in &*vec {
                if !v.is_finite() {
                    valid = false;
                }
                stepnorm = c_max(stepnorm, v.abs());
            }
            if valid && stepnorm <= self.tol && norm <= self.tol {
                // Apply the converged correction, so the returned position is
                // accurate to roughly the square of TolInverse rather than to
                // TolInverse itself, and is insensitive to which iterate
                // first met the tolerance.
                for (icoord, guess) in guesses.iter_mut().enumerate() {
                    let xx = guess[ipoint] + vec[icoord] * width[icoord];
                    guess[ipoint] = c_max(lbnd[icoord], c_min(ubnd[icoord], xx));
                }
                self.flags[ipoint] = true;
                *self.nconv += 1;
            } else if !valid || self.last {
                ChebyMap::mark_unsolved::<R>(guesses, ipoint, self.flags, self.nconv);
            } else {
                // Defer the backtracking search, so that all the positions
                // looking for an acceptable step share one evaluation of the
                // forward transformation at each trial size.
                self.steps[ipoint * n..][..n].copy_from_slice(vec);
                self.scales[ipoint * n..][..n].copy_from_slice(scale);
                self.norms[ipoint] = norm;
                self.stepping[ipoint] = true;
            }
        }
    }
}

/// Map coordinates using Chebyshev polynomial functions.
///
/// A ChebyMap performs a Chebyshev polynomial transformation.
/// Each output coordinate is a linear combination of Chebyshev polynomials of
/// the first kind, of order zero up to a specified maximum order, evaluated at
/// the input coordinates.
/// The coefficients of the linear combination are specified separately for
/// each output coordinate, as [`PolyTerm`]s.
///
/// For a 1-dimensional ChebyMap the forward transformation is
///
/// ```text
/// f(x) = c0 T0(x') + c1 T1(x') + c2 T2(x') + ...
/// ```
///
/// where `Tn` is the Chebyshev polynomial of the first kind of order `n`
/// (`T0(x') = 1`, `T1(x') = x'`, `Tn+1(x') = 2 x' Tn(x') - Tn-1(x')`), and `x'`
/// is the input value `x` offset and scaled to the range [-1, 1] as `x` ranges
/// over a bounding box given when the ChebyMap is created.
/// Input positions must fall within the bounding box: a point outside it
/// transforms to [`BAD_VALUE`].
///
/// For an N-dimensional ChebyMap each output value is the sum of its terms,
/// where each term is the product of a coefficient and N factors `Tn(x'_i)`,
/// `x'_i` being the normalized value of input `i`.
///
/// The forward and inverse transformations are defined independently by
/// separate sets of coefficients.
/// If no inverse coefficients are supplied, [`poly_tran`](ChebyMap::poly_tran)
/// can create an inverse transformation: a Chebyshev polynomial whose
/// coefficients minimize the residuals left by a round trip (forward
/// transformation followed by inverse transformation).
/// Otherwise a ChebyMap with as many outputs as inputs has an iterative
/// inverse by default, as a [`PolyMap`] does, controlled by
/// [`iter_inverse`](ChebyMap::iter_inverse),
/// [`niter_inverse`](ChebyMap::niter_inverse) and
/// [`tol_inverse`](ChebyMap::tol_inverse).
/// The iteration is confined to the forward bounding box, so a position
/// whose inverse lies outside the box, or which the iteration cannot solve
/// within the box, is returned as [`BAD_VALUE`].
///
/// [`domain`](ChebyMap::domain) returns the bounding box of either
/// transformation.
#[derive(Debug, Clone)]
pub struct ChebyMap {
    /// Inner PolyMap that stores the term structure (used for serialization).
    poly: PolyMap,
    /// Lower bounds for the forward input domain, when the forward series has
    /// a normalization.
    lbnd_f: Option<Vec<f64>>,
    /// Upper bounds for the forward input domain.
    ubnd_f: Option<Vec<f64>>,
    /// Normalization scale factors for forward: maps [lbnd, ubnd] to [-1, 1].
    /// `None` when the forward series is an ordinary polynomial.
    scale_f: Option<Vec<f64>>,
    /// Normalization offsets for forward.
    offset_f: Option<Vec<f64>>,
    /// Lower bounds for inverse input domain (if inverse exists).
    lbnd_i: Option<Vec<f64>>,
    /// Upper bounds for inverse input domain.
    ubnd_i: Option<Vec<f64>>,
    /// Normalization scale factors for inverse.
    scale_i: Option<Vec<f64>>,
    /// Normalization offsets for inverse.
    offset_i: Option<Vec<f64>>,
    /// Whether the mapping is currently inverted.
    inverted: bool,
    /// Whether this mapping has already been simplified (C `IsSimple`).
    simplified: SimplifiedRecord,
    ident: Option<String>,
    /// The Object-class ID attribute, which a clone does not inherit.
    id: crate::object_id::ObjectId,
    /// The flags C keeps on the base Mapping class (mapping.c).
    mapping_flags: crate::mappings::MappingFlags,
    /// The original forward transformation and its derivatives, as
    /// [`ChebyMap::with_derivatives`] arranges them, built on first use by the
    /// iterative inverse.
    newton: RefCell<Option<Box<ChebyMap>>>,
    /// The affine approximation that seeds the iterative inverse, built on
    /// first use (C `lintrunc`).
    lintrunc: RefCell<Option<DynMapping>>,
}

impl ChebyMap {
    /// Create a ChebyMap with `nin` input and `nout` output coordinates from
    /// the given Chebyshev polynomial terms.
    ///
    /// `forward` defines the forward transformation: each term's `powers`
    /// holds one Chebyshev polynomial order per input, and its `out_axis` is
    /// in `1..=nout`.
    /// For instance, with three inputs, the term
    /// `PolyTerm { coeff: 1.2, powers: vec![1, 3, 0], out_axis: 2 }` adds to
    /// output 2 the product of 1.2, `T1` evaluated at input 1 and `T3`
    /// evaluated at input 2; input 3 is not used.
    /// A term whose powers are all zero adds a constant.
    /// An empty `forward` leaves the forward transformation undefined.
    ///
    /// `inverse`, if given and not empty, defines the inverse transformation
    /// the same way with inputs and outputs transposed; otherwise the inverse
    /// is undefined.
    ///
    /// `lbnd_f` and `ubnd_f` hold the lower and upper bounds, one per input,
    /// of the input bounding box within which the forward transformation is
    /// defined.
    /// They are ignored when `forward` is empty.
    /// `lbnd_i` and `ubnd_i` hold the bounds, one per output, of the output
    /// bounding box within which the inverse transformation is defined.
    /// They are required when inverse coefficients are given, and ignored
    /// otherwise.
    ///
    /// ```
    /// use starlink_ast::mappings::{ChebyMap, Mapping, PolyTerm};
    ///
    /// // f(x) = 1 + 2 T2(x') with x in [0, 10]: T2(x') = 2 x'^2 - 1.
    /// let terms = [
    ///     PolyTerm { coeff: 1.0, powers: vec![0], out_axis: 1 },
    ///     PolyTerm { coeff: 2.0, powers: vec![2], out_axis: 1 },
    /// ];
    /// let map = ChebyMap::new(1, 1, &terms, None, &[0.0], &[10.0], None, None).unwrap();
    /// // x = 10 gives x' = 1 and T2 = 1.
    /// assert_eq!(map.tran1(&[10.0], true).unwrap(), vec![3.0]);
    /// ```
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Badin` if `nin` or `nout` is zero, a bounds slice that is
    ///   used has the wrong length, or a term has the wrong number of powers.
    /// - `ErrorCode::Nobox` if inverse coefficients are given without `lbnd_i`
    ///   and `ubnd_i`.
    /// - `ErrorCode::Badbx` if a bounding box has zero width on any axis.
    /// - `ErrorCode::Badci` if a term's `out_axis` is out of range.
    #[doc(alias = "astChebyMap")]
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        nin: usize,
        nout: usize,
        forward: &[PolyTerm],
        inverse: Option<&[PolyTerm]>,
        lbnd_f: &[f64],
        ubnd_f: &[f64],
        lbnd_i: Option<&[f64]>,
        ubnd_i: Option<&[f64]>,
    ) -> AstResult<Self> {
        if nin == 0 {
            return Err(AstError::new(ErrorCode::Badin, "ChebyMap nin must be > 0"));
        }
        if nout == 0 {
            return Err(AstError::new(ErrorCode::Badin, "ChebyMap nout must be > 0"));
        }

        // A bounding box is needed for each direction that has coefficients
        // (chebymap.c astInitChebyMap). The forward box cannot be left out
        // through this signature; the inverse one can.
        let has_inverse = inverse.is_some_and(|t| !t.is_empty());
        let (Some(lbnd_i), Some(ubnd_i)) = (lbnd_i, ubnd_i) else {
            if has_inverse {
                return Err(AstError::new(
                    ErrorCode::Nobox,
                    "astInitChebyMap(ChebyMap): No output bounding box supplied, but the \
                     inverse transformation is defined.",
                ));
            }
            return Self::from_parts(nin, nout, forward, inverse, lbnd_f, ubnd_f, None);
        };
        Self::from_parts(
            nin,
            nout,
            forward,
            inverse,
            lbnd_f,
            ubnd_f,
            has_inverse.then_some((lbnd_i, ubnd_i)),
        )
    }

    /// [`ChebyMap::new`] once the boxes have been checked for presence: the
    /// forward box is read only when there are forward coefficients and the
    /// inverse box only when it is given, as C reads its pointers.
    fn from_parts(
        nin: usize,
        nout: usize,
        forward: &[PolyTerm],
        inverse: Option<&[PolyTerm]>,
        lbnd_f: &[f64],
        ubnd_f: &[f64],
        inverse_box: Option<(&[f64], &[f64])>,
    ) -> AstResult<Self> {
        // The scales and offsets that map the input bounding box onto
        // [-1, +1] on each input axis (chebymap.c astInitChebyMap). Only a box
        // of zero width is an error: reversed bounds give a negative scale.
        let (lbnd_f, ubnd_f, scale_f, offset_f) = if !forward.is_empty() {
            if lbnd_f.len() != nin {
                return Err(AstError::new(
                    ErrorCode::Badin,
                    format!("lbnd_f has {} elements but nin = {}", lbnd_f.len(), nin),
                ));
            }
            if ubnd_f.len() != nin {
                return Err(AstError::new(
                    ErrorCode::Badin,
                    format!("ubnd_f has {} elements but nin = {}", ubnd_f.len(), nin),
                ));
            }
            let (scale, offset) = normalization(lbnd_f, ubnd_f).map_err(|i| {
                AstError::new(
                    ErrorCode::Badbx,
                    format!(
                        "astInitChebyMap(ChebyMap): Input bounding box has zero width on input \
                         axis {}.",
                        i + 1
                    ),
                )
            })?;
            (
                Some(lbnd_f.to_vec()),
                Some(ubnd_f.to_vec()),
                Some(scale),
                Some(offset),
            )
        } else {
            (None, None, None, None)
        };

        // Likewise for the output bounding box.
        let (lbnd_i, ubnd_i, scale_i, offset_i) = if let Some((li, ui)) = inverse_box {
            if li.len() != nout {
                return Err(AstError::new(
                    ErrorCode::Badin,
                    format!("lbnd_i has {} elements but nout = {}", li.len(), nout),
                ));
            }
            if ui.len() != nout {
                return Err(AstError::new(
                    ErrorCode::Badin,
                    format!("ubnd_i has {} elements but nout = {}", ui.len(), nout),
                ));
            }
            let (scale, offset) = normalization(li, ui).map_err(|i| {
                AstError::new(
                    ErrorCode::Badbx,
                    format!(
                        "astInitChebyMap(ChebyMap): Output bounding box has zero width on \
                         output axis {}.",
                        i + 1
                    ),
                )
            })?;
            (
                Some(li.to_vec()),
                Some(ui.to_vec()),
                Some(scale),
                Some(offset),
            )
        } else {
            (None, None, None, None)
        };

        // Create the inner PolyMap for term storage and serialization.
        let poly = PolyMap::new(nin, nout, forward, inverse)?;

        Ok(Self {
            poly,
            lbnd_f,
            ubnd_f,
            scale_f,
            offset_f,
            lbnd_i,
            ubnd_i,
            scale_i,
            offset_i,
            inverted: false,
            simplified: SimplifiedRecord::default(),
            ident: None,
            id: Default::default(),
            mapping_flags: crate::mappings::MappingFlags::default(),
            newton: RefCell::new(None),
            lintrunc: RefCell::new(None),
        })
    }

    /// The numbers of inputs and outputs of the original, uninverted
    /// ChebyMap, which size the forward and inverse normalizations.
    fn orig_dims(&self) -> (usize, usize) {
        if self.inverted {
            (self.nout(), self.nin())
        } else {
            (self.nin(), self.nout())
        }
    }

    /// The original forward terms grouped by output, in the order given, as C
    /// holds `coeff_f[out][ico]`.
    fn forward_terms_by_output(&self, nout: usize) -> Vec<Vec<&PolyTerm>> {
        let mut by_output: Vec<Vec<&PolyTerm>> = vec![Vec::new(); nout];
        for term in self.poly.forward_terms() {
            by_output[term.out_axis - 1].push(term);
        }
        by_output
    }

    /// Drop the derivatives and the seed, which describe the coefficients and
    /// the box as they were (polymap.c `StoreArrays` frees both).
    fn clear_caches(&self) {
        *self.newton.borrow_mut() = None;
        *self.lintrunc.borrow_mut() = None;
    }

    /// polymap.c `StoreArrays` on the inner PolyMap, with the caches that
    /// described the old coefficients dropped.
    fn store_terms(&mut self, forward: bool, terms: &[PolyTerm]) {
        self.poly.store_terms(forward, terms);
        self.clear_caches();
    }

    /// Return the lower bounds of the forward input domain, if the forward
    /// transformation has one.
    pub fn forward_lbnd(&self) -> Option<&[f64]> {
        self.lbnd_f.as_deref()
    }

    /// Return the upper bounds of the forward input domain, if the forward
    /// transformation has one.
    pub fn forward_ubnd(&self) -> Option<&[f64]> {
        self.ubnd_f.as_deref()
    }

    /// Return the lower bounds of the inverse input domain, if defined.
    pub fn inverse_lbnd(&self) -> Option<&[f64]> {
        self.lbnd_i.as_deref()
    }

    /// Return the upper bounds of the inverse input domain, if defined.
    pub fn inverse_ubnd(&self) -> Option<&[f64]> {
        self.ubnd_i.as_deref()
    }

    /// Return a reference to the forward polynomial terms of the original,
    /// uninverted ChebyMap, in the order they were given.
    /// [`coeffs`](ChebyMap::coeffs) gives them relative to the ChebyMap as it
    /// stands.
    pub fn forward_terms(&self) -> &[PolyTerm] {
        self.poly.forward_terms()
    }

    /// Return a reference to the inverse polynomial terms of the original,
    /// uninverted ChebyMap, if defined, in the order they were given.
    pub fn inverse_terms(&self) -> Option<&[PolyTerm]> {
        self.poly.inverse_terms()
    }

    /// The Chebyshev coefficients of the forward (`forward` true) or inverse
    /// transformation of this ChebyMap, in the form [`new`](ChebyMap::new)
    /// takes them.
    ///
    /// The transformation is that of the ChebyMap as it stands, so the
    /// forward coefficients of an inverted ChebyMap are the inverse
    /// coefficients it was created with.
    /// The terms are grouped by the output each defines, in output order, and
    /// within each output in the order they were given.
    /// The result is empty when the transformation has no defining
    /// polynomials.
    ///
    /// ```
    /// use starlink_ast::mappings::{ChebyMap, Mapping, PolyTerm};
    ///
    /// let terms = [PolyTerm { coeff: 2.0, powers: vec![1], out_axis: 1 }];
    /// let mut map = ChebyMap::new(1, 1, &terms, None, &[0.0], &[10.0], None, None).unwrap();
    /// assert_eq!(map.coeffs(true), terms.to_vec());
    /// map.invert();
    /// assert!(map.coeffs(true).is_empty());
    /// ```
    #[doc(alias = "astPolyCoeffs")]
    pub fn coeffs(&self, forward: bool) -> Vec<PolyTerm> {
        // The inner PolyMap is inverted together with the ChebyMap, so its
        // coefficients already follow the ChebyMap's orientation.
        self.poly.coeffs(forward)
    }

    /// Whether the inverse transformation is found by iterating on the
    /// forward transformation rather than from inverse coefficients.
    ///
    /// As for a [`PolyMap`](PolyMap::iter_inverse): an explicitly set value
    /// wins; otherwise it is true for a ChebyMap with as many outputs as
    /// inputs that has forward coefficients and no inverse coefficients.
    /// The iteration is confined to the forward bounding box (see
    /// [`domain`](ChebyMap::domain)) and seeded by an affine approximation to
    /// the forward transformation at the center of the box.
    ///
    /// [`set_iter_inverse`](ChebyMap::set_iter_inverse),
    /// [`test_iter_inverse`](ChebyMap::test_iter_inverse) and
    /// [`clear_iter_inverse`](ChebyMap::clear_iter_inverse) set, test and
    /// clear it.
    #[doc(alias = "IterInverse")]
    pub fn iter_inverse(&self) -> bool {
        self.poly.iter_inverse()
    }

    /// Set [`iter_inverse`](ChebyMap::iter_inverse).
    ///
    /// A value different from the one held clears the record that the
    /// ChebyMap has been simplified.
    ///
    /// # Errors
    ///
    /// `ErrorCode::Attin` if `v` is true and the ChebyMap has unequal numbers
    /// of inputs and outputs or has no forward transformation; the value is
    /// left unchanged.
    pub fn set_iter_inverse(&mut self, v: bool) -> AstResult<()> {
        let same = self.poly.test_iter_inverse() && self.poly.iter_inverse() == v;
        self.poly.set_iter_inverse_as("ChebyMap", v)?;
        if !same {
            self.simplified.clear();
        }
        Ok(())
    }

    /// Whether [`iter_inverse`](ChebyMap::iter_inverse) is set.
    pub fn test_iter_inverse(&self) -> bool {
        self.poly.test_iter_inverse()
    }

    /// Clear [`iter_inverse`](ChebyMap::iter_inverse), so that it reads as
    /// its default.
    ///
    /// This also clears the record that the ChebyMap has been simplified.
    pub fn clear_iter_inverse(&mut self) {
        self.poly.clear_iter_inverse();
        self.simplified.clear();
    }

    /// The maximum number of Newton updates the iterative inverse makes for
    /// a position before giving it up as [`BAD_VALUE`].
    ///
    /// Default: 10 for a ChebyMap whose forward series has a Chebyshev
    /// normalization, and otherwise the [`PolyMap`](PolyMap::niter_inverse)
    /// default of 4.
    /// The bounded iteration checks the last candidate after its final
    /// update and returns bad on exhaustion, so it needs more headroom than
    /// the unbounded one, which returns its last iterate.
    ///
    /// [`set_niter_inverse`](ChebyMap::set_niter_inverse),
    /// [`test_niter_inverse`](ChebyMap::test_niter_inverse) and
    /// [`clear_niter_inverse`](ChebyMap::clear_niter_inverse) set, test and
    /// clear it.
    #[doc(alias = "NiterInverse")]
    pub fn niter_inverse(&self) -> usize {
        // chebymap.c GetNiterInverse.
        if self.poly.test_niter_inverse() || self.scale_f.is_none() {
            self.poly.niter_inverse()
        } else {
            10
        }
    }

    /// Set [`niter_inverse`](ChebyMap::niter_inverse).
    ///
    /// A value different from the one held clears the record that the
    /// ChebyMap has been simplified.
    pub fn set_niter_inverse(&mut self, v: usize) {
        let same = self.poly.test_niter_inverse() && self.poly.niter_inverse() == v;
        self.poly.set_niter_inverse(v);
        if !same {
            self.simplified.clear();
        }
    }

    /// Whether [`niter_inverse`](ChebyMap::niter_inverse) is set.
    pub fn test_niter_inverse(&self) -> bool {
        self.poly.test_niter_inverse()
    }

    /// Clear [`niter_inverse`](ChebyMap::niter_inverse), so that it reads as
    /// its default.
    ///
    /// This also clears the record that the ChebyMap has been simplified.
    pub fn clear_niter_inverse(&mut self) {
        self.poly.clear_niter_inverse();
        self.simplified.clear();
    }

    /// The target relative error of the iterative inverse.
    ///
    /// For a Chebyshev forward series it is a fraction of each input's
    /// half-width over the bounding box rather than of the coordinate value,
    /// so it does not depend on where the coordinate origin lies: each Newton
    /// correction divided by its axis half-width must be no larger than this
    /// value, and so must the forward residual scaled by the sum of the
    /// absolute Jacobian elements times their input half-widths.
    /// An exact zero residual is accepted even where the Jacobian is
    /// singular.
    /// This is a local convergence criterion, not a bound on the error of an
    /// ill-conditioned transformation.
    ///
    /// Default: 1e-6.
    ///
    /// [`set_tol_inverse`](ChebyMap::set_tol_inverse),
    /// [`test_tol_inverse`](ChebyMap::test_tol_inverse) and
    /// [`clear_tol_inverse`](ChebyMap::clear_tol_inverse) set, test and clear
    /// it.
    #[doc(alias = "TolInverse")]
    pub fn tol_inverse(&self) -> f64 {
        self.poly.tol_inverse()
    }

    /// Set [`tol_inverse`](ChebyMap::tol_inverse).
    ///
    /// A value different from the one held clears the record that the
    /// ChebyMap has been simplified.
    ///
    /// # Errors
    ///
    /// `ErrorCode::Attin` if `v` is not positive and finite; the value is left
    /// unchanged.
    pub fn set_tol_inverse(&mut self, v: f64) -> AstResult<()> {
        let same = self.poly.test_tol_inverse() && self.poly.tol_inverse() == v;
        self.poly.set_tol_inverse_as("ChebyMap", v)?;
        if !same {
            self.simplified.clear();
        }
        Ok(())
    }

    /// Whether [`tol_inverse`](ChebyMap::tol_inverse) is set.
    pub fn test_tol_inverse(&self) -> bool {
        self.poly.test_tol_inverse()
    }

    /// Clear [`tol_inverse`](ChebyMap::tol_inverse), so that it reads as the
    /// default 1e-6.
    ///
    /// This also clears the record that the ChebyMap has been simplified.
    pub fn clear_tol_inverse(&mut self) {
        self.poly.clear_tol_inverse();
        self.simplified.clear();
    }

    /// The bounding box of the domain of the forward (`forward` true) or
    /// inverse transformation, as `(lbnd, ubnd)`.
    ///
    /// These are the bounds given when the ChebyMap was created, recovered
    /// from its normalization and moved inward by at most a few representable
    /// values where rounding would otherwise put the normalized value of one
    /// outside [-1, 1], with one value per input for the forward
    /// transformation and one per output for the inverse, both for the ChebyMap
    /// as it stands, after any inversion.
    /// A transformation has a box only when it has coefficients: the forward
    /// box given to [`new`](ChebyMap::new), or the inverse box given there or
    /// fitted by [`poly_tran`](ChebyMap::poly_tran).
    /// When the requested transformation has no box of its own, its box is
    /// found by mapping the other transformation's box with
    /// [`map_box`](Mapping::map_box).
    /// Bounds that cannot be found, including those of an axis whose
    /// normalization describes no usable interval, are [`BAD_VALUE`]; this is
    /// not an error.
    #[doc(alias = "astChebyDomain")]
    pub fn domain(&self, forward: bool) -> (Vec<f64>, Vec<f64>) {
        // chebymap.c ChebyDomain. The scale and offset arrays describe the
        // original transformations, so their lengths are the original numbers
        // of inputs and outputs. "fwd_o" selects, relative to the current
        // Invert setting, the transformation that maps the other box into the
        // requested space.
        let (orig_nin, orig_nout) = self.orig_dims();
        let fwd_norm = self.scale_f.as_deref().zip(self.offset_f.as_deref());
        let inv_norm = self.scale_i.as_deref().zip(self.offset_i.as_deref());
        let (own, nax, other, nax_o, fwd_o) = if forward != self.inverted {
            (fwd_norm, orig_nin, inv_norm, orig_nout, self.inverted)
        } else {
            (inv_norm, orig_nout, fwd_norm, orig_nin, !self.inverted)
        };
        let box_of = |scale: &[f64], offset: &[f64], nax: usize| -> (Vec<f64>, Vec<f64>) {
            let mut lbnd = vec![BAD_VALUE; nax];
            let mut ubnd = vec![BAD_VALUE; nax];
            for iax in 0..nax {
                if let Some((a, b)) = axis_bounds(scale[iax], offset[iax]) {
                    lbnd[iax] = a;
                    ubnd[iax] = b;
                }
            }
            (lbnd, ubnd)
        };
        if let Some((scale, offset)) = own {
            return box_of(scale, offset, nax);
        }
        let mut lbnd = vec![BAD_VALUE; nax];
        let mut ubnd = vec![BAD_VALUE; nax];
        if let Some((scale_o, offset_o)) = other {
            // The other transformation's box is mapped by the direction
            // opposite to the requested one, as this ChebyMap stands.
            let (lbnd_o, ubnd_o) = box_of(scale_o, offset_o, nax_o);
            for iax in 0..nax {
                if let Ok(b) = self.map_box(&lbnd_o, &ubnd_o, fwd_o, iax + 1) {
                    lbnd[iax] = b.lbnd_out;
                    ubnd[iax] = b.ubnd_out;
                }
            }
        }
        (lbnd, ubnd)
    }

    /// The box the iterative inverse is confined to, each axis in ascending
    /// order, or `None` when the forward series has no normalization or some
    /// axis of it describes no usable interval (chebymap.c `GetIterDomain`).
    fn get_iter_domain(&self) -> Option<(Vec<f64>, Vec<f64>)> {
        let scale_f = self.scale_f.as_deref()?;
        let offset_f = self.offset_f.as_deref()?;
        let (nin, _) = self.orig_dims();
        let mut lbnd = vec![0.0; nin];
        let mut ubnd = vec![0.0; nin];
        for i in 0..nin {
            let (a, b) = axis_bounds(scale_f[i], offset_f[i])?;
            // AxisBounds keeps the orientation of the supplied box. The
            // iteration clips positions into the box and measures corrections
            // against its half-width, so it needs each lower bound below its
            // upper bound.
            lbnd[i] = c_min(a, b);
            ubnd[i] = c_max(a, b);
        }
        Some((lbnd, ubnd))
    }

    fn effective_forward(&self, forward: bool) -> bool {
        forward != self.inverted
    }

    /// Fit a ChebyMap inverse or forward transformation.
    ///
    /// As [`PolyMap::poly_tran`], returning a ChebyMap whose new
    /// transformation is a weighted sum of Chebyshev functions of the first
    /// kind, or `None` if no fit achieves `maxacc`.
    /// The bounding box of the new transformation is the box spanned by the
    /// sampled values.
    /// [`iter_inverse`](ChebyMap::iter_inverse) is cleared in the returned
    /// ChebyMap, so that it uses the new fit by default.
    ///
    /// `lbnd` and `ubnd` bound the rectangle sampled, in the input space of
    /// the transformation that is sampled, one value per axis of it.
    /// Either may be `None` to use the bounding box of that transformation,
    /// as [`domain`](ChebyMap::domain) reports it; a descending box is
    /// sampled in ascending order.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Nobox` if `lbnd` or `ubnd` is `None` and the sampled
    ///   transformation has no bounding box, or has one that describes no
    ///   usable interval on some axis.
    /// - The errors of [`PolyMap::poly_tran`].
    #[doc(alias = "astPolyTran")]
    pub fn poly_tran(
        &self,
        forward: bool,
        acc: f64,
        maxacc: f64,
        maxorder: usize,
        lbnd: Option<&[f64]>,
        ubnd: Option<&[f64]>,
    ) -> AstResult<Option<ChebyMap>> {
        // chebymap.c PolyTran: select the scales and offsets of the
        // transformation to be sampled.
        let (orig_nin, orig_nout) = self.orig_dims();
        let (word, norm, nax) = if forward != self.inverted {
            (
                "inverse",
                self.scale_i.as_deref().zip(self.offset_i.as_deref()),
                orig_nout,
            )
        } else {
            (
                "forward",
                self.scale_f.as_deref().zip(self.offset_f.as_deref()),
                orig_nin,
            )
        };

        // The scaled box for a Chebyshev polynomial spans [-1,+1] on each
        // axis. Create the corresponding unscaled box. If the user supplies
        // both bounds arrays, use them in preference to the bounds in the
        // ChebyMap. Otherwise reconstruct the missing bound(s) from the
        // ChebyMap's own normalization, through the same AxisBounds helper
        // used elsewhere, so that a bound used here always evaluates without
        // BAD. The parent method requires each lower bound to be below the
        // upper bound and only samples the box, so a descending pair goes in
        // ascending order.
        let mut this_lbnd = vec![BAD_VALUE; nax];
        let mut this_ubnd = vec![BAD_VALUE; nax];
        let copy = |dst: &mut Vec<f64>, src: &[f64]| {
            for (d, s) in dst.iter_mut().zip(src) {
                *d = *s;
            }
        };
        if let (Some(lbnd), Some(ubnd)) = (lbnd, ubnd) {
            copy(&mut this_lbnd, lbnd);
            copy(&mut this_ubnd, ubnd);
        } else if let Some((scale, offset)) = norm {
            for k in 0..nax {
                match axis_bounds(scale[k], offset[k]) {
                    None => {
                        return Err(AstError::new(
                            ErrorCode::Nobox,
                            format!(
                                "astPolyTran(ChebyMap): The {word} transformation has no usable \
                                 bounding box on axis {}.",
                                k + 1
                            ),
                        ));
                    }
                    Some((a, b)) => {
                        if a > b {
                            this_lbnd[k] = b;
                            this_ubnd[k] = a;
                        } else {
                            this_lbnd[k] = a;
                            this_ubnd[k] = b;
                        }
                    }
                }
            }
            if let Some(lbnd) = lbnd {
                copy(&mut this_lbnd, lbnd);
            }
            if let Some(ubnd) = ubnd {
                copy(&mut this_ubnd, ubnd);
            }
        } else {
            let Some(lbnd) = lbnd else {
                return Err(AstError::new(
                    ErrorCode::Nobox,
                    format!(
                        "astPolyTran(ChebyMap): The {word} transformation is not a Chebyshev \
                         polynomial and therefore requires a user-supplied bounding box. But no \
                         lower bounds were supplied. "
                    ),
                ));
            };
            copy(&mut this_lbnd, lbnd);
            let Some(ubnd) = ubnd else {
                return Err(AstError::new(
                    ErrorCode::Nobox,
                    format!(
                        "astPolyTran(ChebyMap): The {word} transformation is not a Chebyshev \
                         polynomial and therefore requires a user-supplied bounding box. But no \
                         upper bounds were supplied. "
                    ),
                ));
            };
            copy(&mut this_ubnd, ubnd);
        }

        // The parent method (polymap.c PolyTran): replace a transformation of
        // a copy, sampling this ChebyMap, which the fit never touches. The fit
        // is made in Chebyshev form (chebymap.c FitPoly1DInit and
        // FitPoly2DInit). The copy's simplified record no longer applies once
        // a transformation is replaced.
        let mut result = self.clone();
        result.simplified = SimplifiedRecord::default();
        let Some(new_terms) = crate::mappings::helpers::poly_tran::replace_transformation(
            &mut result,
            self,
            forward,
            acc,
            maxacc,
            maxorder,
            &this_lbnd,
            &this_ubnd,
        )?
        else {
            return Ok(None);
        };
        result.store_terms(forward != self.inverted, &new_terms);

        // The new fit is used in preference to any iterative inverse.
        result.poly.clear_iter_inverse();
        Ok(Some(result))
    }

    /// Store the scaling of a new fit into [-1, +1] for the transformation
    /// `forward` replaces, as chebymap.c `FitPoly1DInit` and
    /// `FitPoly2DInit` do, with the bounds it implies.
    fn set_fit_box(&mut self, forward: bool, scale: Vec<f64>, offset: Vec<f64>) {
        let (lbnd, ubnd): (Vec<f64>, Vec<f64>) = scale
            .iter()
            .zip(&offset)
            .map(|(&s, &o)| ((-1.0 - o) / s, (1.0 - o) / s))
            .unzip();
        if forward != self.inverted {
            self.lbnd_f = Some(lbnd);
            self.ubnd_f = Some(ubnd);
            self.scale_f = Some(scale);
            self.offset_f = Some(offset);
        } else {
            self.lbnd_i = Some(lbnd);
            self.ubnd_i = Some(ubnd);
            self.scale_i = Some(scale);
            self.offset_i = Some(offset);
        }
        self.clear_caches();
    }

    /// Compose in series with another mapping.
    pub fn then(self, next: DynMapping) -> AstResult<CmpMap> {
        CmpMap::new(Box::new(self), next, Composition::Series)
    }

    /// Compose in parallel with another mapping.
    pub fn alongside(self, other: DynMapping) -> AstResult<CmpMap> {
        CmpMap::new(Box::new(self), other, Composition::Parallel)
    }
}

// ---------------------------------------------------------------------------
// Iterative inverse
// ---------------------------------------------------------------------------

impl ChebyMap {
    /// The bound on the variation of original forward output `out` over the
    /// box: the sum of the absolute values of its coefficients other than the
    /// constant ones (chebymap.c `OutputScale`).
    fn output_scale(&self, out: usize, nin: usize) -> f64 {
        let mut result = 0.0;
        for term in self.poly.forward_terms() {
            if term.out_axis != out + 1 {
                continue;
            }
            let c = term.coeff;
            if c == BAD_VALUE {
                continue;
            }
            if term.powers[..nin].iter().any(|&p| p != 0) {
                result += c.abs();
            }
        }
        result
    }

    /// The original forward transformation and its derivatives as one
    /// ChebyMap: the outputs of the first, then for each of them its
    /// derivative with respect to each input. It is built on first use and
    /// kept until the coefficients or the box change.
    ///
    /// The derivative of `Tn` is `2n (T(n-1) + T(n-3) + ...)`, the series
    /// ending in `n T0` when `n` is odd; each derivative term carries the
    /// input's scale factor, and equal terms are combined. The ChebyMap is
    /// built on the canonical box [-1, 1] and then given this one's
    /// normalization, which adds no rounding and stands for a box narrower
    /// than the resolution of its own center.
    // C holds the derivatives as a ChebyMap for each input (chebymap.c
    // `GetJacobian`) and transforms the guesses with each, which forms the
    // same Chebyshev polynomials every time. A derivative has no degree above
    // the series' own, so evaluating them together forms them once.
    fn with_derivatives(&self) -> AstResult<Ref<'_, ChebyMap>> {
        if self.newton.borrow().is_none() {
            let built = self.build_with_derivatives()?;
            *self.newton.borrow_mut() = Some(Box::new(built));
        }
        Ok(Ref::map(self.newton.borrow(), |j| {
            j.as_deref().expect("the ChebyMap was built above")
        }))
    }

    fn build_with_derivatives(&self) -> AstResult<ChebyMap> {
        let (Some(scale_f), Some(offset_f)) = (self.scale_f.as_deref(), self.offset_f.as_deref())
        else {
            return Err(AstError::new(
                ErrorCode::Inter,
                "GetJacobian(ChebyMap): the forward series has no Chebyshev normalization \
                 (internal AST programming error).",
            ));
        };
        if !self.poly.forward_defined() {
            return Err(AstError::new(
                ErrorCode::Inter,
                "GetJacobian(ChebyMap): the forward transformation is not defined (internal \
                 AST programming error).",
            ));
        }
        let (nin, nout) = self.orig_dims();
        let by_output = self.forward_terms_by_output(nout);
        let mut combined: Vec<PolyTerm> = self.poly.forward_terms().to_vec();
        for axis in 0..nin {
            let first = combined.len();
            let mut terms: Vec<DerivTerm> = Vec::new();
            for (out, row) in by_output.iter().enumerate() {
                for term in row {
                    let n = term.powers[axis];
                    let mut degree = n as i64 - 1;
                    while degree >= 0 {
                        let mut powers = term.powers.clone();
                        powers[axis] = degree as usize;
                        let mut coeff = term.coeff;
                        if coeff != BAD_VALUE {
                            coeff *=
                                scale_f[axis] * (n as f64) * if degree != 0 { 2.0 } else { 1.0 };
                        }
                        terms.push(DerivTerm {
                            output: out + 1,
                            powers,
                            coeff,
                        });
                        degree -= 2;
                    }
                }
            }
            // Combine equal terms (C `CompareDerivTerms`: by output, then by
            // the powers).
            terms.sort_by(|a, b| (a.output, &a.powers).cmp(&(b.output, &b.powers)));
            for term in &terms {
                let output = nout + (term.output - 1) * nin + axis + 1;
                match combined[first..].last_mut() {
                    Some(last) if last.out_axis == output && last.powers == term.powers => {
                        last.coeff = if last.coeff == BAD_VALUE || term.coeff == BAD_VALUE {
                            BAD_VALUE
                        } else {
                            last.coeff + term.coeff
                        };
                    }
                    _ => combined.push(PolyTerm {
                        coeff: term.coeff,
                        powers: term.powers.clone(),
                        out_axis: output,
                    }),
                }
            }
        }
        // No terms means a transformation that is zero, not an undefined one.
        if combined.is_empty() {
            combined.push(PolyTerm {
                coeff: 0.0,
                powers: vec![0; nin],
                out_axis: 1,
            });
        }
        let mut result = ChebyMap::new(
            nin,
            nout * (nin + 1),
            &combined,
            None,
            &vec![-1.0; nin],
            &vec![1.0; nin],
            None,
            None,
        )?;
        result.scale_f = Some(scale_f.to_vec());
        result.offset_f = Some(offset_f.to_vec());
        result.lbnd_f = self.lbnd_f.clone();
        result.ubnd_f = self.ubnd_f.clone();
        Ok(result)
    }

    /// An affine approximation to the original forward transformation whose
    /// inverse seeds the iterative inverse, built on first use and kept until
    /// the coefficients or the box change (chebymap.c `LinearGuess`).
    ///
    /// The approximation is the forward value and the Jacobian at the center
    /// of the box; where that is singular, the constant and linear Chebyshev
    /// terms alone; and where that is singular too, a PermMap whose inverse
    /// returns the center for every position. A row of the Jacobian is
    /// singular when its norm, per half-width of each input, is at most
    /// [`SINGULAR_SLOPE`] times the bound on the variation of its output.
    fn linear_guess(&self) -> AstResult<DynMapping> {
        let (Some(scale_f), Some(offset_f)) = (self.scale_f.as_deref(), self.offset_f.as_deref())
        else {
            return self.poly.linear_guess();
        };
        if let Some(cached) = self.lintrunc.borrow().as_ref() {
            return Ok(cached.clone_box());
        }
        let (nin, nout) = self.orig_dims();
        if nin != nout || !self.poly.forward_defined() {
            return Err(AstError::new(
                ErrorCode::Inter,
                "LinearGuess(ChebyMap): the ChebyMap has no invertible forward transformation \
                 (internal AST programming error).",
            ));
        }
        let newton = self.with_derivatives()?;
        let center: Vec<f64> = (0..nin).map(|i| -offset_f[i] / scale_f[i]).collect();
        let center_ps = PointSet::from_rows([center.as_slice()]);
        let mut value: Vec<f64> = newton.transform(&center_ps, true)?.point(0).to_vec();
        let mut matrix = value.split_off(nin);
        let by_output = self.forward_terms_by_output(nout);
        let mut mm: Option<MatrixMap> = None;
        for attempt in 0..2 {
            if attempt == 1 {
                matrix.fill(0.0);
                value.fill(0.0);
                for (out, row) in by_output.iter().enumerate() {
                    for term in row {
                        let mut axis: Option<usize> = None;
                        let mut order = 0;
                        for (j, &p) in term.powers.iter().enumerate().take(nin) {
                            if p != 0 {
                                if axis.is_some() || p != 1 {
                                    order = 2;
                                    break;
                                }
                                axis = Some(j);
                                order = 1;
                            }
                        }
                        let c = term.coeff;
                        if order == 0 {
                            value[out] += c;
                        } else if order == 1 {
                            let axis = axis.expect("a linear term names its input");
                            matrix[out * nin + axis] += c * scale_f[axis];
                            value[out] += c * (scale_f[axis] * center[axis] + offset_f[axis]);
                        }
                    }
                }
            }
            let mut valid = true;
            for i in 0..nin {
                if value[i] == BAD_VALUE || !value[i].is_finite() {
                    valid = false;
                }
                let mut rownorm = 0.0;
                for j in 0..nin {
                    let c = matrix[i * nin + j];
                    if c == BAD_VALUE || !c.is_finite() {
                        valid = false;
                    }
                    rownorm += c.abs() / scale_f[j].abs();
                }
                // The row gives the change in output "i" for a move of one
                // half-width along each input. A row that is negligible
                // against the bound on the variation of that output describes
                // an output this approximation cannot invert, even where
                // rounding has left it a slope of order 1e-17 rather than an
                // exact zero.
                let outscale = self.output_scale(i, nin);
                if rownorm <= SINGULAR_SLOPE * outscale {
                    valid = false;
                }
            }
            if valid {
                let m = MatrixMap::new(
                    Array2::from_shape_vec((nin, nin), matrix.clone())
                        .expect("the matrix is nin by nin"),
                )?;
                if m.has_inverse() {
                    // A diagonal MatrixMap can advertise an inverse but return
                    // BAD for a zero diagonal element. Check that its inverse
                    // actually yields a seed.
                    let seed = m.transform(&PointSet::from_rows([value.as_slice()]), false)?;
                    let column = seed.point(0);
                    for i in 0..nin {
                        if column[i] == BAD_VALUE || !column[i].is_finite() {
                            valid = false;
                        }
                    }
                    if valid {
                        mm = Some(m);
                        break;
                    }
                }
            }
        }
        let result: DynMapping = if let Some(mm) = mm {
            // Keep the shifts separate to avoid subtracting a large J*center
            // from the function value when the domain is far from the origin.
            let shift: Vec<f64> = center.iter().map(|c| -c).collect();
            let sm = ShiftMap::new(shift)?;
            let tmp = CmpMap::new(Box::new(sm), Box::new(mm), Composition::Series)?;
            let sm = ShiftMap::new(value)?;
            Box::new(CmpMap::new(
                Box::new(tmp),
                Box::new(sm),
                Composition::Series,
            )?)
        } else {
            let inperm: Vec<i64> = (0..nin).map(|i| -(i as i64) - 1).collect();
            let outperm: Vec<i64> = (1..=nin as i64).collect();
            Box::new(PermMap::new(&inperm, &outperm, &center)?)
        };
        *self.lintrunc.borrow_mut() = Some(result.clone_box());
        Ok(result)
    }

    /// Mark the position `ipoint` as one that cannot be solved (chebymap.c
    /// `MarkUnsolved`).
    fn mark_unsolved<R: BadRule>(
        inputs: &mut [&mut [f64]],
        ipoint: usize,
        flags: &mut [bool],
        nconv: &mut usize,
    ) {
        for axis in inputs {
            axis[ipoint] = R::BAD;
        }
        flags[ipoint] = true;
        *nconv += 1;
    }

    /// The inverse of the original forward transformation found by iteration
    /// within the forward bounding box (chebymap.c `IterInverse`): `pts` are
    /// the supplied output positions and `out` receives the input positions.
    fn iter_inverse_transform<R: BadRule>(
        &self,
        pts: Points<'_>,
        out: &mut PointsMut<'_>,
    ) -> AstResult<()> {
        let ncoord = self.nin();
        if ncoord != self.nout() {
            return Err(AstError::new(
                ErrorCode::Inter,
                "astTransform(ChebyMap): Supplied ChebyMap has unequal numbers of inputs and \
                 outputs and therefore an iterative inverse cannot be used (internal AST \
                 Programming error).",
            ));
        }
        let npoint = pts.npoint();

        // A ChebyMap whose forward series is an ordinary polynomial has no
        // box to restrict the iteration to, so the parent algorithm is used
        // for it.
        if self.scale_f.is_none() {
            return R::transform(&self.poly, pts, self.inverted, out.reborrow());
        }

        // A Chebyshev series whose box holds no position that normalizes
        // within [-1, 1] is inverted nowhere. The unbounded algorithm would
        // iterate on bad forward values and return finite nonsense, so every
        // position is returned bad instead.
        let Some((lbnd, ubnd)) = self.get_iter_domain() else {
            for icoord in 0..ncoord {
                out.axis_mut(icoord)[..npoint].fill(R::BAD);
            }
            return Ok(());
        };

        // The box half-widths, and the bound on the variation of each output
        // over the box, against which a Jacobian row is judged negligible.
        let mut width = vec![0.0; ncoord];
        let outscale: Vec<f64> = (0..ncoord)
            .map(|irow| self.output_scale(irow, ncoord))
            .collect();
        // The affine approximation to the forward transformation, whose
        // inverse gives the initial guesses, and the forward transformation
        // with its derivatives.
        let lintrunc = self.linear_guess()?;
        let newton = self.with_derivatives()?;

        // The iteration controls are validated by their setters, so only the
        // box need be checked here, then every initial guess is clipped into
        // it. A position with a bad or non-finite target, or an unusable box,
        // is resolved immediately as bad.
        let mut valid = true;
        for icoord in 0..ncoord {
            width[icoord] = 0.5 * ubnd[icoord] - 0.5 * lbnd[icoord];
            if !lbnd[icoord].is_finite()
                || !ubnd[icoord].is_finite()
                || !width[icoord].is_finite()
                || width[icoord] <= 0.0
            {
                valid = false;
            }
        }
        let iteration = InverseIteration {
            lintrunc: &*lintrunc,
            newton: &newton,
            maxiter: self.niter_inverse(),
            tol: self.tol_inverse(),
            lbnd: &lbnd,
            ubnd: &ubnd,
            width: &width,
            outscale: &outscale,
            valid,
        };
        let mut space = ChebyInverseSpace::default();
        for batch in inverse_batches(npoint) {
            let mut result = out.points_mut(batch.clone());
            iteration.batch::<R>(pts.points(batch), &mut result, &mut space)?;
        }
        Ok(())
    }
}

/// Work space of the iterative inverse, which every batch of points uses. All
/// of it but `parent.flags` and `nudged` means nothing between batches.
#[derive(Default)]
struct ChebyInverseSpace {
    parent: InverseSpace,
    /// Whether each position has been moved off a singular point.
    nudged: Vec<bool>,
    /// The deferred Newton update of each position; see [`NewtonSolver`].
    scales: Vec<f64>,
    steps: Vec<f64>,
    norms: Vec<f64>,
    stepping: Vec<bool>,
    /// The trial positions, their outputs with derivatives, and the position
    /// in the batch that each is for.
    trial: Vec<f64>,
    trial_values: Vec<f64>,
    index: Vec<usize>,
}

/// The iterative inverse of a ChebyMap, set up for any batch of points.
struct InverseIteration<'a> {
    /// The affine approximation whose inverse gives the initial guesses.
    lintrunc: &'a dyn Mapping,
    /// The forward transformation with its derivatives, an output at a time.
    newton: &'a ChebyMap,
    maxiter: usize,
    tol: f64,
    /// The box that holds every guess, and its half-widths.
    lbnd: &'a [f64],
    ubnd: &'a [f64],
    width: &'a [f64],
    /// The bound on the variation of each output over the box.
    outscale: &'a [f64],
    /// Whether the box is usable.
    valid: bool,
}

impl InverseIteration<'_> {
    /// Find the inputs `result` of the forward transformation that give the
    /// outputs `pts`.
    fn batch<R: BadRule>(
        &self,
        pts: Points<'_>,
        result: &mut PointsMut<'_>,
        space: &mut ChebyInverseSpace,
    ) -> AstResult<()> {
        let npoint = pts.npoint();
        let ncoord = pts.ncoord();
        let Self { lbnd, ubnd, .. } = *self;

        // The outputs at the current guesses, which become their offsets from
        // the targets, and then the derivatives, an output at a time.
        let mut values = values_of(&mut space.parent.values, npoint, ncoord * (ncoord + 1));
        let flags = clear(&mut space.parent.flags, npoint);
        let nudged = clear(&mut space.nudged, npoint);
        let stepping = clear(&mut space.stepping, npoint);
        let scales = grow(&mut space.scales, npoint * ncoord);
        let steps = grow(&mut space.steps, npoint * ncoord);
        let norms = grow(&mut space.norms, npoint);
        let mut nconv = 0usize;
        // Positions whose values at the top of the next iteration cannot be
        // taken from the previous iteration's trial.
        let mut stale = 0usize;

        // The initial guess at the required input positions: the supplied
        // output positions through the inverse of an affine approximation to
        // the forward transformation. Every one is clipped into the box, and
        // a position with a bad or non-finite target, or an unusable box, is
        // resolved immediately as bad.
        R::transform(self.lintrunc, pts.clone(), false, result.reborrow())?;
        let targets = pts.axis_slices();
        {
            let guesses = result.axis_list_mut();
            for ipoint in 0..npoint {
                let mut good = self.valid;
                for (icoord, (target, guess)) in targets.iter().zip(&mut *guesses).enumerate() {
                    if !is_good::<R>(target[ipoint]) {
                        good = false;
                    }
                    let mut xx = guess[ipoint];
                    if !is_good::<R>(xx) {
                        xx = 0.5 * lbnd[icoord] + 0.5 * ubnd[icoord];
                    }
                    guess[ipoint] = c_max(lbnd[icoord], c_min(ubnd[icoord], xx));
                }
                if !good {
                    ChebyMap::mark_unsolved::<R>(guesses, ipoint, flags, &mut nconv);
                }
            }
        }

        // Newton-Raphson iterations until every position is resolved or the
        // maximum number of updates has been made. The final pass only checks
        // the last candidate.
        let mut iter = 0;
        while iter <= self.maxiter && nconv < npoint {
            // The forward transformation and its derivatives at the current
            // guesses. Every position still iterating was either just
            // stepped, which recorded them, or nudged, which did not; only
            // the first iteration and a nudge need a fresh evaluation of the
            // whole batch.
            if iter == 0 || stale > 0 {
                R::transform(self.newton, result.as_points(), true, values.reborrow())?;
                stale = 0;
            }

            // The offsets from the output positions the current guesses give
            // to the required output positions.
            for (icoord, target) in targets.iter().enumerate() {
                for (b, &a) in values.axis_mut(icoord).iter_mut().zip(*target) {
                    *b = if R::CHECKS && ((a == BAD_VALUE) | (*b == BAD_VALUE)) {
                        R::BAD
                    } else {
                        a - *b
                    };
                }
            }

            // Solve for every position's step. A constant number of axes lets
            // the compiler unroll the loops over them.
            let mut solver = NewtonSolver {
                last: iter == self.maxiter,
                tol: self.tol,
                lbnd,
                ubnd,
                width: self.width,
                outscale: self.outscale,
                scales: &mut *scales,
                steps: &mut *steps,
                norms: &mut *norms,
                stepping: &mut *stepping,
                flags: &mut *flags,
                nudged: &mut *nudged,
                nconv: &mut nconv,
                stale: &mut stale,
            };
            let current = values.as_points();
            let (offsets, slopes) = current.axis_slices().split_at(ncoord);
            let guesses = result.axis_list_mut();
            match ncoord {
                1 => solver.solve::<R>(1, slopes, offsets, guesses),
                2 => solver.solve::<R>(2, slopes, offsets, guesses),
                3 => solver.solve::<R>(3, slopes, offsets, guesses),
                n => solver.solve::<R>(n, slopes, offsets, guesses),
            }

            // Apply the deferred Newton updates for the whole batch.
            self.steps::<R>(
                guesses,
                targets,
                values.axis_list_mut(),
                (&*scales, &*steps, &*norms),
                stepping,
                flags,
                &mut nconv,
                (&mut space.trial, &mut space.trial_values, &mut space.index),
            )?;
            iter += 1;
        }
        Ok(())
    }

    /// Apply the deferred Newton updates of one iteration, backtracking each
    /// position's step by halves until its scaled forward residual falls,
    /// all the positions at one trial size sharing one evaluation of the
    /// forward transformation (chebymap.c `IterSteps`). A position with no
    /// acceptable step is unsolved.
    ///
    /// `values` receives the outputs, with their derivatives, at each accepted
    /// trial. The next iteration needs the derivatives there, so evaluating
    /// them with the trial saves forming the Chebyshev polynomials again.
    #[allow(clippy::too_many_arguments)]
    fn steps<R: BadRule>(
        &self,
        inputs: &mut [&mut [f64]],
        outputs: &[&[f64]],
        values: &mut [&mut [f64]],
        (scales, steps, norms): (&[f64], &[f64], &[f64]),
        stepping: &mut [bool],
        flags: &mut [bool],
        nconv: &mut usize,
        (trial_space, value_space, index): (&mut Vec<f64>, &mut Vec<f64>, &mut Vec<usize>),
    ) -> AstResult<()> {
        let npoint = stepping.len();
        let ncoord = inputs.len();
        let Self {
            lbnd, ubnd, width, ..
        } = *self;
        let mut nsearch = stepping.iter().filter(|&&s| s).count();
        if nsearch == 0 {
            return Ok(());
        }
        let index = grow(index, nsearch);

        // Try the full correction first, then successive halvings.
        let mut alpha = 1.0;
        let mut backtrack = 0;
        while backtrack < 32 && nsearch > 0 {
            // Gather the trial positions. A position whose trial position is
            // the one it already holds cannot be improved by any smaller
            // correction, so it stops searching.
            let nstart = nsearch;
            let mut trials = values_of(trial_space, nstart, ncoord);
            let mut ntrial = 0;
            for ipoint in 0..npoint {
                if !stepping[ipoint] {
                    continue;
                }
                let step = &steps[ipoint * ncoord..][..ncoord];
                let mut changed = false;
                for (i, (trial, guess)) in trials.axes_iter_mut().zip(&*inputs).enumerate() {
                    let mut value = guess[ipoint] + alpha * step[i] * width[i];
                    value = c_max(lbnd[i], c_min(ubnd[i], value));
                    trial[ntrial] = value;
                    if value != guess[ipoint] {
                        changed = true;
                    }
                }
                if changed {
                    index[ntrial] = ipoint;
                    ntrial += 1;
                } else {
                    ChebyMap::mark_unsolved::<R>(inputs, ipoint, flags, nconv);
                    stepping[ipoint] = false;
                    nsearch -= 1;
                }
            }

            // Evaluate them all at once, and accept the first trial that
            // reduces the scaled residual.
            if ntrial > 0 {
                let trial = trials.points_mut(0..ntrial);
                let trial = trial.as_points();
                let mut y = values_of(value_space, ntrial, values.len());
                R::transform(self.newton, trial.clone(), true, y.reborrow())?;
                let y = y.as_points();
                let (trial, y) = (trial.axis_slices(), y.axis_slices());
                for (jpoint, &ipoint) in index.iter().enumerate().take(ntrial) {
                    let scale = &scales[ipoint * ncoord..][..ncoord];
                    let mut valid = true;
                    let mut newnorm = 0.0;
                    for i in 0..ncoord {
                        let value = y[i][jpoint];
                        if !is_good::<R>(value) {
                            valid = false;
                            break;
                        }
                        let mut residual = (outputs[i][ipoint] - value).abs();
                        if scale[i] > 0.0 {
                            residual /= scale[i];
                        }
                        if !residual.is_finite() || (scale[i] == 0.0 && residual != 0.0) {
                            valid = false;
                            break;
                        }
                        newnorm = c_max(newnorm, residual);
                    }
                    if valid && newnorm < norms[ipoint] {
                        for i in 0..ncoord {
                            inputs[i][ipoint] = trial[i][jpoint];
                        }
                        for (value, y) in values.iter_mut().zip(y) {
                            value[ipoint] = y[jpoint];
                        }
                        stepping[ipoint] = false;
                        nsearch -= 1;
                    }
                }
            }
            backtrack += 1;
            alpha *= 0.5;
        }

        // Any position that exhausted the trials has no acceptable step.
        for (ipoint, searching) in stepping.iter_mut().enumerate() {
            if *searching {
                ChebyMap::mark_unsolved::<R>(inputs, ipoint, flags, nconv);
                *searching = false;
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Chebyshev evaluation helpers
// ---------------------------------------------------------------------------

/// The smallest and largest of `values`, found as chebymap.c's
/// `FitPoly1DInit` and `FitPoly2DInit` find them.
fn sample_range(values: &[f64]) -> (f64, f64) {
    let (mut min, mut max) = (values[0], values[0]);
    for &v in &values[1..] {
        if v > max {
            max = v;
        } else if v < min {
            min = v;
        }
    }
    (min, max)
}

/// The Chebyshev polynomials T0 to T(order-1) of each value, scaled into
/// [-1, +1] as `x * scl * scale + off`, sample by sample.
fn chebyshev_basis(values: &[f64], scl: f64, scale: f64, off: f64, order: usize) -> Vec<f64> {
    let mut xp = Vec::with_capacity(values.len() * order);
    for &v in values {
        let x = v * scl * scale + off;
        let base = xp.len();
        xp.push(1.0);
        xp.push(x);
        for w in 2..order {
            let t = 2.0 * x * xp[base + w - 1] - xp[base + w - 2];
            xp.push(t);
        }
    }
    xp
}

impl PolyFit for ChebyMap {
    /// chebymap.c `FitPoly1DInit`: the fit is in Chebyshev form over the
    /// range of the sampled values, which becomes the replaced
    /// transformation's bounding box. The ChebyMap applies that scaling
    /// itself, so `scales[0]` is reset to 1.
    fn fit_poly_1d_init(
        &mut self,
        forward: bool,
        table: &[Vec<f64>],
        order: usize,
        scales: &mut [f64],
    ) -> AstResult<Vec<f64>> {
        let (minx, maxx) = sample_range(&table[0]);
        let pmax = maxx * scales[0];
        let pmin = minx * scales[0];
        if pmax == pmin {
            return Err(AstError::new(
                ErrorCode::Badbx,
                "astPolyTran(ChebyMap): New bounding box has zero width on axis 1.",
            ));
        }
        let scl = 2.0 / (pmax - pmin);
        let off = -(pmax + pmin) / (pmax - pmin);
        self.set_fit_box(forward, vec![scl], vec![off]);
        let xp1 = chebyshev_basis(&table[0], scl, scales[0], off, order);
        scales[0] = 1.0;
        Ok(xp1)
    }

    /// chebymap.c `FitPoly2DInit`: as
    /// [`fit_poly_1d_init`](PolyFit::fit_poly_1d_init) for each input.
    fn fit_poly_2d_init(
        &mut self,
        forward: bool,
        table: &[Vec<f64>],
        order: usize,
        scales: &mut [f64],
    ) -> AstResult<(Vec<f64>, Vec<f64>)> {
        let (minx, maxx) = sample_range(&table[0]);
        let (miny, maxy) = sample_range(&table[1]);
        let pxmax = maxx * scales[0];
        let pxmin = minx * scales[0];
        let pymax = maxy * scales[1];
        let pymin = miny * scales[1];
        if pxmax == pxmin || pymax == pymin {
            return Err(AstError::new(
                ErrorCode::Badbx,
                "astPolyTran(ChebyMap): New bounding box has zero width on or both axes.",
            ));
        }
        let scl = [2.0 / (pxmax - pxmin), 2.0 / (pymax - pymin)];
        let off = [
            -(pxmax + pxmin) / (pxmax - pxmin),
            -(pymax + pymin) / (pymax - pymin),
        ];
        self.set_fit_box(forward, scl.to_vec(), off.to_vec());
        let xp1 = chebyshev_basis(&table[0], scl[0], scales[0], off[0], order);
        let xp2 = chebyshev_basis(&table[1], scl[1], scales[1], off[1], order);
        scales[0] = 1.0;
        scales[1] = 1.0;
        Ok((xp1, xp2))
    }

    fn has_coeffs(&self, forward: bool) -> bool {
        self.poly.has_coeffs(forward)
    }
}

impl ChebyMap {
    /// The scale and offset of each input that map the box of one of the
    /// original transformations onto [-1, 1], or `None` when that
    /// transformation is an ordinary polynomial.
    fn normalization(&self, forward: bool) -> Option<(&[f64], &[f64])> {
        if forward {
            self.scale_f.as_deref().zip(self.offset_f.as_deref())
        } else {
            self.scale_i.as_deref().zip(self.offset_i.as_deref())
        }
    }
}

impl PolyPowers for ChebyMap {
    /// The Chebyshev polynomials of the first kind of each input, scaled
    /// into [-1, 1] by the transformation's bounding box, in place of its
    /// powers (chebymap.c `PolyPowers`). An input that is bad, or outside the
    /// box by more than rounding, has bad values above degree zero. A
    /// transformation with no box is an ordinary polynomial.
    fn poly_powers(
        &self,
        work: &mut [f64],
        stride: usize,
        max_pows: &[usize],
        input: &[f64],
        forward: bool,
    ) -> bool {
        let Some((scale, offset)) = self.normalization(forward) else {
            return monomial_powers(work, stride, max_pows, input);
        };
        let mut all_good = true;
        for (axis, pwork) in work.chunks_exact_mut(stride).enumerate() {
            pwork[0] = 1.0;
            let mp = max_pows[axis];
            let x = input[axis];
            if x == BAD_VALUE {
                pwork[1..=mp].fill(BAD_VALUE);
                all_good &= mp == 0;
                continue;
            }
            let x = clamp_round_off(x * scale[axis] + offset[axis], offset[axis]);
            if x.abs() <= 1.0 {
                // T1(x) = x, and T(n+1)(x) = 2 x Tn(x) - T(n-1)(x).
                pwork[1] = x;
                for ip in 2..=mp {
                    pwork[ip] = 2.0 * x * pwork[ip - 1] - pwork[ip - 2];
                }
            } else {
                pwork[1..=mp].fill(BAD_VALUE);
                all_good &= mp == 0;
            }
        }
        all_good
    }

    #[inline(always)]
    fn poly_powers_block(&self, block: &mut PowerBlock<'_>, forward: bool) {
        let Some((scale, offset)) = self.normalization(forward) else {
            return monomial_powers_block(block);
        };
        block.fill(
            |axis, x, row| {
                let (scale, offset) = (scale[axis], offset[axis]);
                // Few blocks have a position outside the range, and the first
                // loop is much faster for finding only whether there is one.
                let mut outside = false;
                for (t, &x) in row.iter_mut().zip(x) {
                    *t = x * scale + offset;
                    outside |= !((t.abs() <= 1.0) & (x != BAD_VALUE));
                }
                if outside {
                    for (t, &x) in row.iter_mut().zip(x) {
                        let v = clamp_round_off(*t, offset);
                        *t = if x != BAD_VALUE && v.abs() <= 1.0 {
                            v
                        } else {
                            f64::NAN
                        };
                    }
                }
            },
            |x, prev, prev2| 2.0 * x * prev - prev2,
        );
    }
}

// ---------------------------------------------------------------------------
// Mapping trait
// ---------------------------------------------------------------------------

impl ChebyMap {
    /// The transformation under the bad-value rule `R`: [`Checked`] for
    /// [`Mapping::transform_into`], [`Propagate`] for
    /// [`Mapping::transform_into_nan`].
    fn transform_under<R: BadRule>(
        &self,
        pts: Points<'_>,
        forward: bool,
        mut out: PointsMut<'_>,
    ) -> AstResult<()> {
        crate::mappings::validate_transform_into(self, &pts, forward, Some(&out))?;
        let fwd = self.effective_forward(forward);
        if !fwd && self.poly.iter_inverse() {
            return self.iter_inverse_transform::<R>(pts, &mut out);
        }
        if let Some(tables) = self.poly.term_tables(fwd) {
            poly_transform(self, fwd, &tables, &pts, &mut out, R::BAD);
        }
        Ok(())
    }
}

impl Mapping for ChebyMap {
    #[cfg(feature = "attribute-strings")]
    fn map_attr_set(&mut self, setting: &str) -> AstResult<()> {
        crate::attributes::mapping_classes::poly_set(self, setting)
    }

    #[cfg(feature = "attribute-strings")]
    fn map_attr_get(&self, name: &str) -> AstResult<String> {
        crate::attributes::mapping_classes::poly_get(self, name)
    }

    #[cfg(feature = "attribute-strings")]
    fn map_attr_test(&self, name: &str) -> AstResult<bool> {
        crate::attributes::mapping_classes::poly_test(self, name)
    }

    #[cfg(feature = "attribute-strings")]
    fn map_attr_clear(&mut self, name: &str) -> AstResult<()> {
        crate::attributes::mapping_classes::poly_clear(self, name)
    }

    fn mapping_flags(&self) -> &crate::mappings::MappingFlags {
        &self.mapping_flags
    }

    fn mapping_flags_mut(&mut self) -> &mut crate::mappings::MappingFlags {
        &mut self.mapping_flags
    }

    fn nin(&self) -> usize {
        self.poly.nin()
    }

    fn nout(&self) -> usize {
        self.poly.nout()
    }

    fn is_inverted(&self) -> bool {
        self.inverted
    }

    fn invert_orientation(&mut self) {
        self.inverted = !self.inverted;
        // Keep the inner PolyMap in sync.
        self.poly.invert();
    }

    fn transform_into(&self, pts: Points<'_>, forward: bool, out: PointsMut<'_>) -> AstResult<()> {
        self.transform_under::<Checked>(pts, forward, out)
    }

    fn transform_into_nan(
        &self,
        pts: Points<'_>,
        forward: bool,
        out: PointsMut<'_>,
    ) -> AstResult<()> {
        self.transform_under::<Propagate>(pts, forward, out)
    }

    fn try_merge(
        &self,
        other: &dyn Mapping,
        series: bool,
        self_inv: bool,
        other_inv: bool,
    ) -> Option<DynMapping> {
        if !series {
            return None;
        }
        // Only handle inverse cancellation: same ChebyMap in opposite directions.
        if self_inv == other_inv {
            return None;
        }
        let other_cheby = other.as_any().downcast_ref::<ChebyMap>()?;

        // C forces both stored `Invert` flags to the direction the list applies
        // to the nominated Mapping and then calls `astEqual`
        // (`polymap.c:3933-3967`), which reaches `chebymap.c::Equal`: the
        // comparison inherited from PolyMap plus the two bounding boxes
        // (`chebymap.c:407-515`). The inherited half rejects a pair whose
        // `Invert` flags differ (`polymap.c:824-829`), so the forcing is what
        // lets two entries pointing in opposite directions compare at all;
        // what it then compares is each transformation as constructed.
        let mut a = self.clone();
        let mut b = other_cheby.clone();
        if a.inverted != self_inv {
            a.invert();
        }
        if b.inverted != self_inv {
            b.invert();
        }
        if !a.equal(&b) {
            return None;
        }

        // The pair's input dimension depends on which direction self is used.
        let pair_nin = if self_inv { self.nout() } else { self.nin() };
        Some(Box::new(UnitMap::within_limit(pair_nin)))
    }

    fn map_merge(
        &self,
        ctx: &mut super::simplify::MergeCtx,
        where_: usize,
        series: bool,
    ) -> Option<usize> {
        // C has no `chebymap.c::MapMerge`, so a ChebyMap's is PolyMap's whole
        // body (`polymap.c:3617`), and both of its replace-with-simpler halves
        // run: the coefficient consolidation (`polymap.c:3644-3765`), which
        // combines terms over the same basis-function orders, and then the
        // linear replacement (`:3767-3918`) on the terms the first half leaves.
        //
        // The coefficients are those of a Chebyshev series in the normalized
        // input `z = scale*x + offset`, and `T0(z) = 1` and `T1(z) = z` are the
        // only Chebyshev polynomials of degree one or less, so a term the
        // linearity test accepts is linear in the input as well as in `z` — with
        // the normalization folded into the matrix and the offsets
        // (`polymap.c:3787-3793`).
        //
        // Like PolyMap, this works from the transformation as *constructed* and
        // leaves the list's applied direction alone (`polymap.c:3899-3902`), so
        // the replacement inherits `eff_inv` rather than absorbing it.
        let eff_inv = ctx.entry(where_).1;
        let consolidation = self.poly.consolidated_terms();
        let terms = match &consolidation {
            Some((fwd, _)) => fwd.as_slice(),
            None => self.poly.forward_terms(),
        };

        // The normalization is the one applied to the constructed forward
        // transformation's inputs, which is what those coefficients belong to;
        // a forward series without one is an ordinary polynomial.
        if let Some(linear) = self
            .poly
            .linear_replacement(terms, self.scale_f.as_deref().zip(self.offset_f.as_deref()))
        {
            ctx.set_pair_single(where_, (linear, eff_inv, false));
            return Some(where_);
        }

        if let Some((fwd, inv)) = consolidation {
            // C copies the Mapping and stores the combined coefficients in the
            // copy (`polymap.c:3767`, `StoreArrays`), so the normalization is
            // carried over as it stands.
            let mut rebuilt = self.clone();
            rebuilt.simplified = SimplifiedRecord::default();
            rebuilt.store_terms(true, &fwd);
            if let Some(inv) = inv {
                rebuilt.store_terms(false, &inv);
            }
            ctx.set_pair_single(where_, (Box::new(rebuilt), eff_inv, false));
            return Some(where_);
        }

        super::simplify::default_map_merge(ctx, where_, series)
    }

    fn rate(&self, at: &[f64], ax1: usize, ax2: usize) -> AstResult<f64> {
        crate::mappings::validate_rate(self, at, ax1, ax2)?;
        numeric_rate(self, at, ax1, ax2)
    }

    fn equal(&self, other: &dyn Mapping) -> bool {
        let Some(other) = other.as_any().downcast_ref::<ChebyMap>() else {
            return false;
        };
        if self.inverted != other.inverted {
            return false;
        }
        // The comparison inherited from PolyMap, then the two normalizations
        // (chebymap.c Equal): both present and equal on every axis of the
        // original transformation, or both absent.
        if !self.poly.equal(&other.poly) {
            return false;
        }
        let (nin, nout) = self.orig_dims();
        let same =
            |a: Option<(&[f64], &[f64])>, b: Option<(&[f64], &[f64])>, nax: usize| match (a, b) {
                (Some((sa, oa)), Some((sb, ob))) => {
                    (0..nax).all(|i| ast_equal(sa[i], sb[i]) && ast_equal(oa[i], ob[i]))
                }
                (None, None) => true,
                _ => false,
            };
        same(
            self.scale_f.as_deref().zip(self.offset_f.as_deref()),
            other.scale_f.as_deref().zip(other.offset_f.as_deref()),
            nin,
        ) && same(
            self.scale_i.as_deref().zip(self.offset_i.as_deref()),
            other.scale_i.as_deref().zip(other.offset_i.as_deref()),
            nout,
        )
    }

    fn ident(&self) -> &str {
        self.ident.as_deref().unwrap_or("")
    }

    fn set_ident(&mut self, ident: &str) {
        self.ident = Some(ident.to_string());
    }

    fn clear_ident(&mut self) {
        self.ident = None;
    }

    fn test_ident(&self) -> bool {
        self.ident.is_some()
    }

    fn id(&self) -> &str {
        self.id.get()
    }
    fn set_id(&mut self, id: &str) {
        self.id.set(id);
    }
    fn clear_id(&mut self) {
        self.id.clear();
    }
    fn test_id(&self) -> bool {
        self.id.test()
    }

    fn has_been_simplified(&self) -> bool {
        self.simplified.get(self.inverted)
    }

    fn set_has_been_simplified(&mut self, flag: bool) {
        self.simplified.set(self.inverted, flag);
    }

    // The inner PolyMap's Invert state is kept in sync by
    // `ChebyMap::invert`, so its definedness flags already reflect this
    // ChebyMap's orientation.
    fn has_forward(&self) -> bool {
        self.poly.has_forward()
    }

    fn has_inverse(&self) -> bool {
        self.poly.has_inverse()
    }

    fn clone_box(&self) -> DynMapping {
        Box::new(self.clone())
    }
}

// ---------------------------------------------------------------------------
// Serializable
// ---------------------------------------------------------------------------

impl Serializable for ChebyMap {
    fn class_name(&self) -> &'static str {
        "ChebyMap"
    }

    fn to_node(&self) -> AstResult<Node> {
        // The C library writes ChebyMap dumps with the following section
        // structure, reflecting the class hierarchy Mapping -> PolyMap ->
        // ChebyMap (each `IsA <Parent>` marker terminates the parent's
        // instance-variable block):
        //
        //     Begin ChebyMap
        //        Nin / Nout / Fwd / Inv      <- Mapping section
        //     IsA Mapping
        //        MPF/NCF/CF/PF (+inverse)    <- PolyMap section
        //     IsA PolyMap
        //        FSCL/FOFF/ISCL/IOFF         <- ChebyMap section
        //     End ChebyMap
        //
        // The Rust serializer must follow the same order *exactly* — both
        // for byte-exact round-tripping against the simplify-fixture
        // corpus and because the C library's astLoadChebyMap reads the
        // sections in this order; ChebyMap-level attributes that arrive
        // before `IsA PolyMap` get applied to the PolyMap parent struct
        // instead and never reach the ChebyMap-specific fields, leading
        // to a segfault on first eval.
        let mut node = Node::new(self.class_name());
        node.class_comment = Some("Chebyshev polynomial transformation".to_string());
        write_mapping_base(&mut node, self)?;

        // Get the underlying (un-inverted) dimensions.
        let (base_nin, base_nout) = self.orig_dims();

        // --- PolyMap section: polynomial coefficient structure ---
        let fwd_terms = self.poly.forward_terms();
        if self.poly.forward_defined() {
            // Max power per input axis.
            let mut mxpow_f = vec![0usize; base_nin];
            for term in fwd_terms {
                for (i, &p) in term.powers.iter().enumerate() {
                    if p > mxpow_f[i] {
                        mxpow_f[i] = p;
                    }
                }
            }
            for (i, &mp) in mxpow_f.iter().enumerate() {
                node.push_int(
                    &format!("MPF{}", i + 1),
                    mp as i64,
                    Some(format!(
                        "Max. power of input {} in any forward polynomial",
                        i + 1
                    )),
                );
            }

            // Group terms by output axis.
            let terms_by_out = self.forward_terms_by_output(base_nout);

            // Number of coefficients per output.
            for (i, terms) in terms_by_out.iter().enumerate() {
                node.push_int(
                    &format!("NCF{}", i + 1),
                    terms.len() as i64,
                    Some(format!("No. of coeff.s for forward polynomial {}", i + 1)),
                );
            }

            // Coefficient values.
            let mut iv = 0usize;
            for (i, terms) in terms_by_out.iter().enumerate() {
                for (j, term) in terms.iter().enumerate() {
                    iv += 1;
                    if term.coeff != BAD_VALUE {
                        node.push_double(
                            &format!("CF{iv}"),
                            term.coeff,
                            Some(format!("Coeff {} of forward polynomial {}", j + 1, i + 1)),
                        );
                    }
                }
            }

            // Powers.
            iv = 0;
            for (i, terms) in terms_by_out.iter().enumerate() {
                for (j, term) in terms.iter().enumerate() {
                    for (k, &p) in term.powers.iter().enumerate() {
                        iv += 1;
                        if p > 0 {
                            node.push_double(
                                &format!("PF{iv}"),
                                p as f64,
                                Some(format!(
                                    "Power of i/p {} for coeff {} of fwd poly {}",
                                    k + 1,
                                    j + 1,
                                    i + 1,
                                )),
                            );
                        }
                    }
                }
            }
        }

        // Inverse terms.
        if let Some(inv_terms) = self.poly.inverse_terms()
            && !inv_terms.is_empty()
        {
            let mut mxpow_i = vec![0usize; base_nout];
            for term in inv_terms {
                for (i, &p) in term.powers.iter().enumerate() {
                    if p > mxpow_i[i] {
                        mxpow_i[i] = p;
                    }
                }
            }
            for (i, &mp) in mxpow_i.iter().enumerate() {
                node.push_int(
                    &format!("MPI{}", i + 1),
                    mp as i64,
                    Some(format!(
                        "Max. power of output {} in any inverse polynomial",
                        i + 1
                    )),
                );
            }

            let mut terms_by_out: Vec<Vec<&PolyTerm>> = vec![Vec::new(); base_nin];
            for term in inv_terms {
                terms_by_out[term.out_axis - 1].push(term);
            }

            for (i, terms) in terms_by_out.iter().enumerate() {
                node.push_int(
                    &format!("NCI{}", i + 1),
                    terms.len() as i64,
                    Some(format!("No. of coeff.s for inverse polynomial {}", i + 1)),
                );
            }

            let mut iv = 0usize;
            for (i, terms) in terms_by_out.iter().enumerate() {
                for (j, term) in terms.iter().enumerate() {
                    iv += 1;
                    if term.coeff != BAD_VALUE {
                        node.push_double(
                            &format!("CI{iv}"),
                            term.coeff,
                            Some(format!("Coeff {} of inverse polynomial {}", j + 1, i + 1)),
                        );
                    }
                }
            }

            iv = 0;
            for (i, terms) in terms_by_out.iter().enumerate() {
                for (j, term) in terms.iter().enumerate() {
                    for (k, &p) in term.powers.iter().enumerate() {
                        iv += 1;
                        if p > 0 {
                            node.push_double(
                                &format!("PI{iv}"),
                                p as f64,
                                Some(format!(
                                    "Power of o/p {} for coeff {} of inv poly {}",
                                    k + 1,
                                    j + 1,
                                    i + 1,
                                )),
                            );
                        }
                    }
                }
            }
        }

        // The PolyMap part's iterative inverse attributes, active when set
        // and otherwise the defaults their getters give (polymap.c `Dump`).
        let v = self.poly.iter_inverse();
        node.write_int(
            "IterInv",
            self.poly.test_iter_inverse(),
            false,
            i64::from(v),
            if v {
                "Use an iterative inverse"
            } else {
                "Do not use an iterative inverse"
            },
        );
        node.write_int(
            "NiterInv",
            self.poly.test_niter_inverse(),
            false,
            self.niter_inverse() as i64,
            "Max number of iterations for iterative inverse",
        );
        node.write_double(
            "TolInv",
            self.poly.test_tol_inverse(),
            false,
            self.tol_inverse(),
            "Target relative error for iterative inverse",
        );

        // --- IsA marker terminating the PolyMap instance-variable block ---
        node.push_isa("PolyMap", Some("Polynomial transformation".to_string()));

        // --- ChebyMap section: forward and inverse scale/offset, each
        // written only when the series has them (chebymap.c Dump) ---
        if let Some(sf) = &self.scale_f {
            for (i, &s) in sf.iter().enumerate().take(base_nin) {
                node.push_double(
                    &format!("FSCL{}", i + 1),
                    s,
                    Some(format!("Scale factor on input {}", i + 1)),
                );
            }
        }
        if let Some(of) = &self.offset_f {
            for (i, &o) in of.iter().enumerate().take(base_nin) {
                node.push_double(
                    &format!("FOFF{}", i + 1),
                    o,
                    Some(format!("Offset on input {}", i + 1)),
                );
            }
        }
        if let Some(si) = &self.scale_i {
            for (i, &s) in si.iter().enumerate().take(base_nout) {
                node.push_double(
                    &format!("ISCL{}", i + 1),
                    s,
                    Some(format!("Scale factor on output {}", i + 1)),
                );
            }
        }
        if let Some(oi) = &self.offset_i {
            for (i, &o) in oi.iter().enumerate().take(base_nout) {
                node.push_double(
                    &format!("IOFF{}", i + 1),
                    o,
                    Some(format!("Offset on output {}", i + 1)),
                );
            }
        }

        Ok(node)
    }

    fn from_node(node: &Node) -> AstResult<Self> {
        // Each class's items come from its own part of the description, as
        // C's loaders read them through astReadClassData (channel.c): the
        // coefficients and the iteration attributes from the PolyMap part,
        // read as a PolyMap reads them, and the normalizations from the
        // ChebyMap part.
        let whole = node;
        let node = &whole.section("ChebyMap");
        let base = read_mapping_base(whole);
        let nin = base.nin;
        let nout = base.nout;
        let poly = <PolyMap as Serializable>::from_node(whole)?;

        // The scales and offsets of a direction are read only when it is
        // defined. All bad means an ordinary polynomial, which has none; any
        // other shortfall is an error (chebymap.c astLoadChebyMap).
        let read_norm = |defined: bool,
                         nax: usize,
                         scl: &str,
                         off: &str,
                         which: &str|
         -> AstResult<Normalization> {
            if !defined {
                return Ok((None, None));
            }
            let mut ngood = 0;
            let scale: Vec<f64> = (0..nax)
                .map(|i| node.get_double(&format!("{scl}{}", i + 1), BAD_VALUE))
                .inspect(|&s| ngood += usize::from(s != BAD_VALUE))
                .collect();
            let offset: Vec<f64> = (0..nax)
                .map(|i| node.get_double(&format!("{off}{}", i + 1), BAD_VALUE))
                .inspect(|&o| ngood += usize::from(o != BAD_VALUE))
                .collect();
            if ngood == 0 {
                Ok((None, None))
            } else if ngood != 2 * nax {
                Err(AstError::new(
                    ErrorCode::Objin,
                    format!(
                        "astLoadChebyMap: insufficient scale and offset values for the {which} \
                         transformation in loaded ChebyMap."
                    ),
                ))
            } else {
                Ok((Some(scale), Some(offset)))
            }
        };
        let (scale_f, offset_f) =
            read_norm(poly.forward_defined(), nin, "FSCL", "FOFF", "forward")?;
        let (scale_i, offset_i) = read_norm(
            poly.inverse_terms().is_some_and(|t| !t.is_empty()),
            nout,
            "ISCL",
            "IOFF",
            "inverse",
        )?;

        // The bounds each normalization stands for.
        let bounds = |norm: Option<(&[f64], &[f64])>| -> Normalization {
            let Some((scale, offset)) = norm else {
                return (None, None);
            };
            let (lbnd, ubnd): (Vec<f64>, Vec<f64>) = scale
                .iter()
                .zip(offset)
                .map(|(&s, &o)| axis_bounds(s, o).unwrap_or((BAD_VALUE, BAD_VALUE)))
                .unzip();
            (Some(lbnd), Some(ubnd))
        };
        let (lbnd_f, ubnd_f) = bounds(scale_f.as_deref().zip(offset_f.as_deref()));
        let (lbnd_i, ubnd_i) = bounds(scale_i.as_deref().zip(offset_i.as_deref()));

        // The inner PolyMap already follows the dump's Invert setting.
        Ok(ChebyMap {
            poly,
            lbnd_f,
            ubnd_f,
            scale_f,
            offset_f,
            lbnd_i,
            ubnd_i,
            scale_i,
            offset_i,
            inverted: base.inverted,
            simplified: SimplifiedRecord::for_orientation(base.inverted, base.has_been_simplified),
            ident: None,
            id: Default::default(),
            mapping_flags: crate::mappings::MappingFlags::default(),
            newton: RefCell::new(None),
            lintrunc: RefCell::new(None),
        })
    }
}

// ---------------------------------------------------------------------------
// The protected hooks, as testchebyinverse.c exercises them through
// astGetJacobian and astLinearGuess.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// Terms from a C coefficient array: each coefficient is followed by its
    /// output axis and its `nin` powers.
    fn c_terms(nin: usize, cofs: &[f64]) -> Vec<PolyTerm> {
        cofs.chunks(nin + 2)
            .map(|c| PolyTerm {
                coeff: c[0],
                out_axis: c[1] as usize,
                powers: c[2..].iter().map(|&p| p as usize).collect(),
            })
            .collect()
    }

    fn cheby(nin: usize, cofs: &[f64], lbnd: &[f64], ubnd: &[f64]) -> ChebyMap {
        ChebyMap::new(nin, nin, &c_terms(nin, cofs), None, lbnd, ubnd, None, None).unwrap()
    }

    /// C's `near`: bad, non-finite, or further from `want` than
    /// `1e-11 (1 + |want|)` fails.
    fn near(got: f64, want: f64, message: &str) {
        assert!(
            got != BAD_VALUE
                && got.is_finite()
                && (got - want).abs() <= 1.0e-11 * (1.0 + want.abs()),
            "{message}: got {got:.17}, expected {want:.17}"
        );
    }

    fn tran1(m: &dyn Mapping, x: &[f64], forward: bool) -> Vec<f64> {
        let out = m
            .transform(&PointSet::from_columns(&[x]).unwrap(), forward)
            .unwrap();
        (0..x.len()).map(|i| out.point(i)[0]).collect()
    }

    /// Independent derivative reference: `T_n' = n U_(n-1)`.
    fn tprime(n: usize, z: f64) -> f64 {
        if n == 0 {
            return 0.0;
        }
        if n == 1 {
            return 1.0;
        }
        let (mut prev, mut value) = (1.0, 2.0 * z);
        for _ in 2..n {
            let next = 2.0 * z * value - prev;
            prev = value;
            value = next;
        }
        n as f64 * value
    }

    /// The derivative of a ChebyMap with one input and one output.
    fn derivs(newton: &ChebyMap, x: &[f64]) -> Vec<f64> {
        let points = PointSet::from_rows(x.iter().map(|&x| [x]));
        newton.transform(&points, true).unwrap().axis(1).to_vec()
    }

    #[test]
    fn derivatives() {
        let (lbnd, ubnd) = (-3.0, 13.0);
        let x = [-3.0, -1.0, 5.0, 9.0, 13.0];
        for n in 0..=12 {
            let mut cm = cheby(1, &[2.5, 1.0, n as f64], &[lbnd], &[ubnd]);
            let got = {
                let newton = cm.with_derivatives().unwrap();
                assert!(newton.has_forward(), "Zero derivative must be defined");
                assert!(!newton.has_inverse(), "Derivatives have no inverse");
                derivs(&newton, &x)
            };
            for i in 0..5 {
                near(
                    got[i],
                    2.5 / 8.0 * tprime(n, (x[i] - 5.0) / 8.0),
                    "Scaled derivative",
                );
            }
            cm.invert();
            let after = derivs(&cm.with_derivatives().unwrap(), &x);
            assert_eq!(after, got, "Jacobian describes original forward");
        }

        // Cross terms, duplicate orders, cancellation and a constant output:
        // F = (3 T3(z) T2(w), 2 T4(t), 7), with different axis
        // normalizations.
        let lo = [0.0, -3.0, 10.0];
        let hi = [10.0, 5.0, 12.0];
        #[rustfmt::skip]
        let coeffs = [
            4.0, 1.0, 3.0, 2.0, 0.0,   -1.0, 1.0, 3.0, 2.0, 0.0,
            2.0, 2.0, 0.0, 0.0, 4.0,    7.0, 3.0, 0.0, 0.0, 0.0,
            5.0, 1.0, 1.0, 0.0, 0.0,   -5.0, 1.0, 1.0, 0.0, 0.0,
        ];
        let cm = cheby(3, &coeffs, &lo, &hi);
        let at = PointSet::from_rows([[6.0, 2.0, 10.5]]);
        let (z, w, t) = (0.2, 0.25, -0.5);
        let newton = cm.with_derivatives().unwrap().transform(&at, true).unwrap();
        let forward = cm.transform(&at, true).unwrap();
        assert_eq!(newton.point(0).to_vec()[..3], forward.point(0).to_vec());
        for i in 0..3 {
            let value: Vec<f64> = (0..3).map(|out| newton.axis(3 + 3 * out + i)[0]).collect();
            let want0 = match i {
                0 => 3.0 * 0.2 * tprime(3, z) * (2.0 * w * w - 1.0),
                1 => 3.0 * 0.25 * (4.0 * z * z * z - 3.0 * z) * tprime(2, w),
                _ => 0.0,
            };
            near(value[0], want0, "Mixed derivative");
            let want1 = if i == 2 { 2.0 * tprime(4, t) } else { 0.0 };
            near(value[1], want1, "Independent axis");
            near(value[2], 0.0, "Constant output");
        }
    }

    #[test]
    fn seeds() {
        let (lo, hi) = (0.0, 10.0);
        let target = [-2.0, -1.6, 2.0];
        let mut cm = cheby(1, &[2.0, 1.0, 1.0], &[lo], &[hi]);
        let guess = cm.linear_guess().unwrap();
        let got = tran1(guess.as_ref(), &target, false);
        near(got[0], 0.0, "Affine seed lower endpoint");
        near(got[1], 1.0, "Affine seed physical normalisation");
        near(got[2], 10.0, "Affine seed upper endpoint");
        cm.invert();
        let (dlo, dhi) = cm.domain(false);
        near(dlo[0], lo, "Original forward lower bound");
        near(dhi[0], hi, "Original forward upper bound");
        let guess = cm.linear_guess().unwrap();
        let got = tran1(guess.as_ref(), &target, false);
        near(got[1], 1.0, "Seed ignores Invert");

        // T3 has slope -3 at the center although it has no T1 coefficient.
        let cm = cheby(1, &[2.0, 1.0, 3.0], &[lo], &[hi]);
        let guess = cm.linear_guess().unwrap();
        let got = tran1(guess.as_ref(), &[1.2], false);
        near(got[0], 4.0, "Higher-order contribution to centre Jacobian");

        // A singular constant map has a usable midpoint seed, not an error.
        let cm = cheby(1, &[2.0, 1.0, 0.0], &[lo], &[hi]);
        let guess = cm.linear_guess().unwrap();
        let got = tran1(guess.as_ref(), &[1.2], false);
        near(got[0], 5.0, "Midpoint fallback");

        // A pure T2 series has zero slope at the midpoint. On this box
        // rounding leaves a slope of order 1e-17 rather than exactly zero,
        // which must not be mistaken for a usable affine approximation: the
        // seed is the midpoint, not a position far outside the box.
        let cm = cheby(1, &[2.0, 1.0, 2.0], &[lo], &[hi]);
        let guess = cm.linear_guess().unwrap();
        let got = tran1(guess.as_ref(), &[1.2], false);
        near(
            got[0],
            5.0,
            "Near-singular affine seed falls back to the midpoint",
        );

        // A constant term far larger than the variation of the output
        // across the box must not make its slope look negligible: the seed
        // is the affine inverse, not the midpoint fallback. The target is
        // resolved only to the spacing of the doubles near the constant,
        // which bounds the seed.
        let cm = cheby(1, &[1e10, 1.0, 0.0, 0.5, 1.0, 1.0], &[lo], &[hi]);
        let guess = cm.linear_guess().unwrap();
        let got = tran1(guess.as_ref(), &[1e10 + 0.25], false);
        assert!(
            got[0] != BAD_VALUE && (got[0] - 7.5).abs() < 1e-4,
            "Large constant term does not hide the slope from the seed: {}",
            got[0]
        );

        // A series with no odd terms has zero slope at the midpoint, so both
        // affine seeds are rejected and every target starts from the
        // midpoint, on a symmetric box and on one where rounding leaves a
        // slope of order 1e-17.
        for (boxlo, boxhi) in [(-1.0, 1.0), (0.0, 10.0)] {
            let mut cm = cheby(1, &[1.0, 1.0, 2.0, 0.125, 1.0, 4.0], &[boxlo], &[boxhi]);
            cm.set_niter_inverse(40);
            cm.set_tol_inverse(1e-12).unwrap();
            let guess = cm.linear_guess().unwrap();
            let got = tran1(guess.as_ref(), &[-0.75], false);
            near(
                got[0],
                0.5 * (boxlo + boxhi),
                "Even series seeds at the midpoint",
            );
        }
    }

    /// The Jacobian and the seed are built once and dropped when the
    /// coefficients or the box change.
    #[test]
    fn caches() {
        let mut cm = cheby(1, &[2.0, 1.0, 1.0], &[-1.0], &[1.0]);
        assert!(cm.newton.borrow().is_none());
        assert!(cm.lintrunc.borrow().is_none());
        let _ = cm.linear_guess().unwrap();
        assert!(cm.newton.borrow().is_some());
        assert!(cm.lintrunc.borrow().is_some());
        cm.store_terms(true, &c_terms(1, &[3.0, 1.0, 1.0]));
        assert!(cm.newton.borrow().is_none());
        assert!(cm.lintrunc.borrow().is_none());
        let _ = cm.linear_guess().unwrap();
        cm.set_fit_box(true, vec![0.5], vec![0.0]);
        assert!(cm.newton.borrow().is_none());
        assert!(cm.lintrunc.borrow().is_none());
    }
}
