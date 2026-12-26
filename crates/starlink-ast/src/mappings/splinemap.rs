// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! 2-D mapping using bivariate B-splines.
//!
//! See [`SplineMap`].

// SplineMap::new takes the coefficients in CMLIB order, X index fastest
// (i + j*nx), which is the order of C's Fortran API (AST_SPLINEMAP) and of
// the internal storage, the Native dump and cu/cv. C's C API (astSplineMap,
// and pyast through it) takes the SciPy order, Y index fastest (j + i*ny),
// and transposes it on entry (splinemap.c astSplineMapId_); from_scipy and
// coeffs are that API's order.

use crate::constants::BAD_VALUE;
use crate::coords::{Points, PointsMut};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::serial::{
    MXLOADEL, Node, Serializable, read_mapping_base, too_many_values, write_mapping_base,
};

use super::helpers::{BadRule, Checked, Propagate, ast_equal, is_bad};
use super::mtr_solve::mtr_solve_vec;
use super::rate::numeric_rate;
use super::unit::UnitMap;
use super::{DynMapping, Mapping};
use crate::mappings::SimplifiedRecord;

/// Maximum spline order (order 4 = cubic).
const MAX_K: usize = 6;

/// Default maximum iterations for Newton-Raphson inverse.
const DEFAULT_INV_NITER: i32 = 6;

/// Default relative error tolerance for the iterative inverse.
const DEFAULT_INV_TOL: f64 = 1.0e-6;

/// Map coordinates using spline functions.
///
/// A SplineMap is a Mapping that has two input axes and two output axes and
/// contains a pair of two-dimensional splines, stored in B-spline form.
/// Each output coordinate is the value of one of these two-dimensional
/// splines defined over the two input coordinates.
/// The two splines, one generating the first output coordinate and the other
/// the second, share the same order and the same knot positions, but have
/// coefficients that are specified separately.
///
/// No extrapolation is performed: input positions outside the area covered by
/// the knots cannot be transformed (but see
/// [`out_unit`](SplineMap::out_unit)).
/// On each axis, a spline of order K with N coefficients covers the range
/// from knot K to knot N+1 (counting from one).
/// This is the full range of the knots if the first K knots are coincident
/// and the last K knots are coincident, as is usual.
///
/// An iterative method is used to evaluate the inverse transformation from
/// the forward transformation (see [`inv_tol`](SplineMap::inv_tol) and
/// [`inv_niter`](SplineMap::inv_niter)).
/// This restricts how a SplineMap can be used: the output axis values must
/// represent perturbed input axis values, rather than the perturbations
/// themselves, and the perturbations must be small.
/// If the input axis values are (x, y), the output axis values are (u, v)
/// and the perturbations in u and v are Pu(x, y) and Pv(x, y), then:
///
/// - u = x + Pu(x, y)
/// - v = y + Pv(x, y)
///
/// The perturbations should be small enough that u always increases with x
/// and v always increases with y.
/// The knots and coefficients supplied when the SplineMap is constructed
/// should make each B-spline represent the sum of the input axis value and
/// the perturbation: the first B-spline should have the value x + Pu(x, y),
/// not just Pu(x, y).
///
/// The order and number of coefficients along each input axis are
/// [`kx`](SplineMap::kx), [`ky`](SplineMap::ky), [`nx`](SplineMap::nx) and
/// [`ny`](SplineMap::ny); [`tx`](SplineMap::tx), [`ty`](SplineMap::ty) and
/// [`coeffs`](SplineMap::coeffs) return the knots and coefficients.
///
/// # Coefficient order
///
/// [`SplineMap::new`] takes the coefficients with the X index varying
/// fastest: element `i + j*nx` is the coefficient for X index `i` and Y index
/// `j`.
/// This is the order [`cu`](SplineMap::cu) and [`cv`](SplineMap::cv) return.
/// [`SplineMap::from_scipy`] takes them with the Y index varying fastest
/// (element `j + i*ny`), the order of SciPy's
/// `BivariateSpline.get_coeffs()`, and [`coeffs`](SplineMap::coeffs) returns
/// that order.
/// Both orders have `nx * ny` elements, so coefficients in one order given to
/// the constructor for the other build a transposed spline, without error.
#[derive(Debug, Clone)]
pub struct SplineMap {
    /// Polynomial order in X input direction (e.g. 4 = cubic).
    kx: usize,
    /// Polynomial order in Y input direction.
    ky: usize,
    /// Number of B-spline coefficients in X direction.
    nx: usize,
    /// Number of B-spline coefficients in Y direction.
    ny: usize,
    /// Knot positions in X direction (length nx + kx).
    tx: Vec<f64>,
    /// Knot positions in Y direction (length ny + ky).
    ty: Vec<f64>,
    /// Coefficients for the first (u) output (length nx * ny).
    cu: Vec<f64>,
    /// Coefficients for the second (v) output (length nx * ny).
    cv: Vec<f64>,
    /// Maximum number of iterations for iterative inverse (None = default).
    inv_niter: Option<i32>,
    /// Target relative error for iterative inverse (None = default).
    inv_tol: Option<f64>,
    /// How to handle out-of-bounds: false = BAD, true = unit (identity);
    /// `None` while unset (C's `-INT_MAX`), reading as false.
    out_unit: Option<bool>,
    /// Whether the mapping is inverted.
    inverted: bool,
    /// Whether this mapping has already been simplified (C `IsSimple`).
    simplified: SimplifiedRecord,
    ident: Option<String>,
    /// The Object-class ID attribute, which a clone does not inherit.
    id: crate::object_id::ObjectId,
    /// The flags C keeps on the base Mapping class (mapping.c).
    mapping_flags: crate::mappings::MappingFlags,
}

impl SplineMap {
    /// Create a SplineMap from its spline orders, knots and coefficients,
    /// with the coefficients in X-fastest order.
    ///
    /// # Arguments
    ///
    /// - `kx`, `ky`: the order of the splines along the first (x) and second
    ///   (y) input axes, in the range 1 to 6 (4 for a bicubic spline).
    /// - `nx`, `ny`: the number of B-spline coefficients along each input
    ///   axis, at least `kx` and `ky` respectively.
    /// - `tx`, `ty`: the knots along each input axis, `nx + kx` and
    ///   `ny + ky` of them, in non-decreasing order.
    /// - `cu`, `cv`: the `nx * ny` coefficients of the splines that generate
    ///   the first (u) and second (v) outputs, element `i + j*nx` being the
    ///   coefficient for X index `i` and Y index `j`.
    ///
    /// [`SplineMap::from_scipy`] takes the coefficients in SciPy's order.
    ///
    /// ```
    /// use starlink_ast::constants::BAD_VALUE;
    /// use starlink_ast::mappings::{Mapping, SplineMap};
    ///
    /// // Linear splines over the unit square giving u = x and v = y + 0.1 x.
    /// let knots = vec![0.0, 0.0, 1.0, 1.0];
    /// let mut map = SplineMap::new(
    ///     2, 2, 2, 2,
    ///     knots.clone(), knots,
    ///     vec![0.0, 1.0, 0.0, 1.0],
    ///     vec![0.0, 0.1, 1.0, 1.1],
    /// )
    /// .unwrap();
    /// let (u, v) = map.tran2(&[0.5], &[0.25], true).unwrap();
    /// assert!((u[0] - 0.5).abs() < 1e-12 && (v[0] - 0.3).abs() < 1e-12);
    /// // The iterative inverse recovers the input.
    /// let (x, y) = map.tran2(&u, &v, false).unwrap();
    /// assert!((x[0] - 0.5).abs() < 1e-6 && (y[0] - 0.25).abs() < 1e-6);
    /// // Outside the knots the result is bad, unless OutUnit is set.
    /// assert_eq!(map.tran2(&[2.0], &[0.5], true).unwrap().0[0], BAD_VALUE);
    /// map.set_out_unit(true);
    /// assert_eq!(map.tran2(&[2.0], &[0.5], true).unwrap().0[0], 2.0);
    /// ```
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Attin` if an order is outside 1 to 6, a number of
    ///   coefficients is smaller than the order, an array has the wrong
    ///   length, or the knots along an axis decrease.
    #[doc(alias = "astSplineMap")]
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        kx: usize,
        ky: usize,
        nx: usize,
        ny: usize,
        tx: Vec<f64>,
        ty: Vec<f64>,
        cu: Vec<f64>,
        cv: Vec<f64>,
    ) -> AstResult<Self> {
        // splinemap.c astInitSplineMap: each is AST__ATTIN.
        check_sizes("astSplineMap", kx as i64, ky as i64, nx as i64, ny as i64)?;
        // The array lengths C takes on trust from its arguments.
        if tx.len() != nx + kx || ty.len() != ny + ky || cu.len() != nx * ny || cv.len() != nx * ny
        {
            return Err(AstError::new(
                ErrorCode::Attin,
                "astSplineMap: The knot or coefficient arrays have the wrong lengths.",
            ));
        }
        check_knots("astSplineMap", "X", &tx)?;
        check_knots("astSplineMap", "Y", &ty)?;

        Ok(Self {
            kx,
            ky,
            nx,
            ny,
            tx,
            ty,
            cu,
            cv,
            inv_niter: None,
            inv_tol: None,
            out_unit: None,
            inverted: false,
            simplified: SimplifiedRecord::default(),
            ident: None,
            id: Default::default(),
            mapping_flags: crate::mappings::MappingFlags::default(),
        })
    }

    /// Create a SplineMap from coefficients in SciPy's order, the Y index
    /// varying fastest.
    ///
    /// Element `j + i*ny` of `cu` and `cv` is the coefficient for X index `i`
    /// and Y index `j`, the order of SciPy's `BivariateSpline.get_coeffs()`:
    /// the first `ny` elements hold the coefficients for the first column,
    /// the next `ny` those for the second column, and so on.
    /// The other arguments are as for [`SplineMap::new`].
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Attin` as for [`SplineMap::new`].
    #[doc(alias = "astSplineMap")]
    #[allow(clippy::too_many_arguments)]
    pub fn from_scipy(
        kx: usize,
        ky: usize,
        nx: usize,
        ny: usize,
        tx: Vec<f64>,
        ty: Vec<f64>,
        cu: &[f64],
        cv: &[f64],
    ) -> AstResult<Self> {
        // The transposition C's astSplineMapId_ makes on entry.
        if cu.len() != nx * ny || cv.len() != nx * ny {
            return Err(AstError::new(
                ErrorCode::Attin,
                "SplineMap: the knot or coefficient arrays have the wrong lengths",
            ));
        }
        let transpose = |c: &[f64]| -> Vec<f64> {
            let mut out = vec![0.0; nx * ny];
            for j in 0..ny {
                for i in 0..nx {
                    out[i + j * nx] = c[j + i * ny];
                }
            }
            out
        };
        Self::new(kx, ky, nx, ny, tx, ty, transpose(cu), transpose(cv))
    }

    /// The coefficients of the spline that generates output `axis` (1 for u,
    /// 2 for v), in the SciPy order [`SplineMap::from_scipy`] takes.
    ///
    /// Inversion is ignored: they always refer to the forward transformation
    /// of the SplineMap as originally constructed.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Axiin` if `axis` is not 1 or 2.
    #[doc(alias = "astSplineCoeffs")]
    pub fn coeffs(&self, axis: usize) -> AstResult<Vec<f64>> {
        let c = match axis {
            1 => &self.cu,
            2 => &self.cv,
            _ => {
                return Err(AstError::new(
                    ErrorCode::Axiin,
                    format!("SplineMap: the output axis ({axis}) must be 1 or 2"),
                ));
            }
        };
        let (nx, ny) = (self.nx, self.ny);
        let mut out = vec![0.0; nx * ny];
        for j in 0..ny {
            for i in 0..nx {
                out[j + i * ny] = c[i + j * nx];
            }
        }
        Ok(out)
    }

    /// The order of the splines along the first input axis (x).
    ///
    /// It is one more than the degree of the piecewise polynomial used by
    /// the spline (4 for a cubic spline in the x direction).
    /// It is fixed when the SplineMap is created.
    #[doc(alias = "SplineKx")]
    pub fn kx(&self) -> usize {
        self.kx
    }

    /// The order of the splines along the second input axis (y).
    ///
    /// It is one more than the degree of the piecewise polynomial used by
    /// the spline (4 for a cubic spline in the y direction).
    /// It is fixed when the SplineMap is created.
    #[doc(alias = "SplineKy")]
    pub fn ky(&self) -> usize {
        self.ky
    }

    /// The number of spline coefficients along the first input axis (x).
    ///
    /// It is fixed when the SplineMap is created.
    #[doc(alias = "SplineNx")]
    pub fn nx(&self) -> usize {
        self.nx
    }

    /// The number of spline coefficients along the second input axis (y).
    ///
    /// It is fixed when the SplineMap is created.
    #[doc(alias = "SplineNy")]
    pub fn ny(&self) -> usize {
        self.ny
    }

    /// The knot positions along the first input axis (x), `nx + kx` of them.
    ///
    /// Inversion is ignored: they always refer to the forward transformation
    /// as originally constructed.
    #[doc(alias = "astSplineKnots")]
    pub fn tx(&self) -> &[f64] {
        &self.tx
    }

    /// The knot positions along the second input axis (y), `ny + ky` of them.
    ///
    /// Inversion is ignored: they always refer to the forward transformation
    /// as originally constructed.
    #[doc(alias = "astSplineKnots")]
    pub fn ty(&self) -> &[f64] {
        &self.ty
    }

    /// The coefficients of the spline that generates the first (u) output, in
    /// the X-fastest order [`SplineMap::new`] takes.
    pub fn cu(&self) -> &[f64] {
        &self.cu
    }

    /// The coefficients of the spline that generates the second (v) output, in
    /// the X-fastest order [`SplineMap::new`] takes.
    pub fn cv(&self) -> &[f64] {
        &self.cv
    }

    /// The maximum number of Newton-Raphson iterations the iterative inverse
    /// transformation uses for each transformed position.
    ///
    /// If the iteration does not converge to the relative error given by
    /// [`inv_tol`](SplineMap::inv_tol) within this number of iterations,
    /// [`BAD_VALUE`] is returned for both output axis values.
    ///
    /// Default: 6.
    ///
    /// [`set_inv_niter`](SplineMap::set_inv_niter),
    /// [`test_inv_niter`](SplineMap::test_inv_niter) and
    /// [`clear_inv_niter`](SplineMap::clear_inv_niter) set, test and clear it.
    #[doc(alias = "InvNiter")]
    pub fn inv_niter(&self) -> i32 {
        self.inv_niter.unwrap_or(DEFAULT_INV_NITER)
    }

    /// Set [`inv_niter`](SplineMap::inv_niter).
    ///
    /// A count of zero or less makes no iterations, so that every position
    /// the inverse transformation is given transforms to [`BAD_VALUE`];
    /// `-i32::MAX` clears it instead.
    /// A value different from the one held clears the record that the
    /// SplineMap has been simplified.
    pub fn set_inv_niter(&mut self, n: i32) {
        // `InvNiter` changes what the iterative inverse computes, so a
        // conclusion an earlier simplification reached about this SplineMap no
        // longer holds. SplineMap's own MapMerge does not read the attribute,
        // but C discards the records on every setter it covers, because doing so
        // costs only a redundant simplification (splinemap.c:2547-2549, the
        // convention at mapping.h:449-472). The clear is guarded on the value
        // differing, as C's is -- see `LutMap::set_interp` for why that guard
        // matters to the loader.
        //
        // C keeps any count, and its unset value is -INT_MAX, so a set to that
        // value leaves it unset (splinemap.c:2726-2731).
        if n != self.inv_niter.unwrap_or(-i32::MAX) {
            self.simplified.clear();
        }
        self.inv_niter = (n != -i32::MAX).then_some(n);
    }

    /// The target relative error of the iterative inverse transformation: the
    /// change in an axis value divided by the absolute axis value.
    ///
    /// Iterations continue until this is reached or
    /// [`inv_niter`](SplineMap::inv_niter) iterations have been made; if it is
    /// not reached, [`BAD_VALUE`] is returned for both output axis values.
    ///
    /// Default: 1.0e-6.
    ///
    /// [`set_inv_tol`](SplineMap::set_inv_tol),
    /// [`test_inv_tol`](SplineMap::test_inv_tol) and
    /// [`clear_inv_tol`](SplineMap::clear_inv_tol) set, test and clear it.
    #[doc(alias = "InvTol")]
    pub fn inv_tol(&self) -> f64 {
        self.inv_tol.unwrap_or(DEFAULT_INV_TOL)
    }

    /// Set [`inv_tol`](SplineMap::inv_tol).
    ///
    /// [`BAD_VALUE`] clears it instead.
    /// A value different from the one held clears the record that the
    /// SplineMap has been simplified.
    pub fn set_inv_tol(&mut self, tol: f64) {
        // As for `set_inv_niter` (splinemap.c:2586-2588).
        // C compares the raw value, AST__BAD while unset (splinemap.c:2590).
        if tol != self.inv_tol.unwrap_or(BAD_VALUE) {
            self.simplified.clear();
        }
        // AST__BAD is C's unset value, so setting it unsets the attribute.
        self.inv_tol = (tol != BAD_VALUE).then_some(tol);
    }

    /// How the original forward transformation (that of the SplineMap before
    /// any inversion) handles input positions outside the bounds of the
    /// knots.
    ///
    /// If false, [`BAD_VALUE`] is returned for both output axes at such
    /// points.
    /// If true, the forward transformation behaves like a unit Mapping there,
    /// copying the input axis values to the outputs.
    /// It also affects the value [`rate`](Mapping::rate) returns.
    ///
    /// Default: false.
    ///
    /// [`set_out_unit`](SplineMap::set_out_unit),
    /// [`test_out_unit`](SplineMap::test_out_unit) and
    /// [`clear_out_unit`](SplineMap::clear_out_unit) set, test and clear it.
    #[doc(alias = "OutUnit")]
    pub fn out_unit(&self) -> bool {
        self.out_unit.unwrap_or(false)
    }

    /// Set [`out_unit`](SplineMap::out_unit).
    ///
    /// A value different from the one held clears the record that the
    /// SplineMap has been simplified.
    pub fn set_out_unit(&mut self, flag: bool) {
        // `OutUnit` changes what the transformation returns outside the
        // spline's bounds (splinemap.c:2630-2632).
        if Some(flag) != self.out_unit {
            self.simplified.clear();
        }
        self.out_unit = Some(flag);
    }

    /// Whether [`inv_niter`](SplineMap::inv_niter) is set.
    pub fn test_inv_niter(&self) -> bool {
        self.inv_niter.is_some()
    }

    /// Clear [`inv_niter`](SplineMap::inv_niter), so that it reads as the
    /// default of 6.
    ///
    /// This also clears the record that the SplineMap has been simplified.
    pub fn clear_inv_niter(&mut self) {
        // splinemap.c ClearInvNiter.
        self.simplified.clear();
        self.inv_niter = None;
    }

    /// Whether [`inv_tol`](SplineMap::inv_tol) is set.
    pub fn test_inv_tol(&self) -> bool {
        self.inv_tol.is_some()
    }

    /// Clear [`inv_tol`](SplineMap::inv_tol), so that it reads as the default
    /// of 1.0e-6.
    ///
    /// This also clears the record that the SplineMap has been simplified.
    pub fn clear_inv_tol(&mut self) {
        // splinemap.c ClearInvTol.
        self.simplified.clear();
        self.inv_tol = None;
    }

    /// Whether [`out_unit`](SplineMap::out_unit) is set, to either value.
    pub fn test_out_unit(&self) -> bool {
        self.out_unit.is_some()
    }

    /// Clear [`out_unit`](SplineMap::out_unit), so that it reads as the
    /// default of false.
    ///
    /// This also clears the record that the SplineMap has been simplified.
    pub fn clear_out_unit(&mut self) {
        // splinemap.c ClearOutUnit.
        self.simplified.clear();
        self.out_unit = None;
    }

    /// Whether the effective forward direction is true forward.
    fn effective_forward(&self, forward: bool) -> bool {
        forward != self.inverted
    }

    // -----------------------------------------------------------------------
    // B-spline evaluation (port of CMLIB Dbvalu / Db2val / Dintrv)
    // -----------------------------------------------------------------------

    /// Find the knot interval containing `x`.
    ///
    /// Computes the largest index `ileft` in [0, lxt-1] such that
    /// `xt[ileft] <= x`. Returns `(ileft, mflag)` where mflag indicates
    /// if x is out of bounds: -1 = below, 0 = in range, +1 = above.
    ///
    /// Port of CMLIB `Dintrv`. The `ilo` parameter is the initial search
    /// hint (set to 0 on first call).
    #[inline]
    fn dintrv(xt: &[f64], lxt: usize, x: f64, ilo: &mut usize) -> (usize, i32) {
        let xt = &xt[..lxt];
        let mut ihi = *ilo + 1;

        if ihi >= lxt - 1 {
            if x >= xt[lxt - 1] {
                // x is at or above the last knot
                *ilo = lxt - 1;
                return (lxt - 1, 1);
            }
            if lxt <= 1 {
                return (0, -1);
            }
            *ilo = lxt - 2;
            ihi = lxt - 1;
        }

        if x >= xt[ihi] {
            // x is above xt[ihi], search upward
            let mut istep = 1;
            loop {
                *ilo = ihi;
                ihi = *ilo + istep;
                if ihi >= lxt - 1 {
                    if x >= xt[lxt - 1] {
                        *ilo = lxt - 1;
                        return (lxt - 1, 1);
                    }
                    ihi = lxt - 1;
                    break;
                }
                if x < xt[ihi] {
                    break;
                }
                istep *= 2;
            }
        } else if x >= xt[*ilo] {
            // x is in [xt[ilo], xt[ihi])
            return (*ilo, 0);
        } else {
            // x is below xt[ilo], search downward
            let mut istep = 1;
            loop {
                ihi = *ilo;
                if *ilo <= istep {
                    *ilo = 0;
                    if x < xt[0] {
                        return (0, -1);
                    }
                    break;
                }
                *ilo = ihi - istep;
                if x >= xt[*ilo] {
                    break;
                }
                istep *= 2;
            }
        }

        // Binary search in [ilo, ihi]
        loop {
            let middle = (*ilo + ihi) / 2;
            if middle == *ilo {
                return (*ilo, 0);
            }
            if x < xt[middle] {
                ihi = middle;
            } else {
                *ilo = middle;
            }
        }
    }

    /// Evaluate a 1-D B-spline or its derivative at position `x`.
    ///
    /// Port of CMLIB `Dbvalu`.
    ///
    /// Parameters:
    /// - `t`: knot vector of length n + k
    /// - `a`: coefficient vector of length n
    /// - `n`: number of coefficients
    /// - `k`: order of the B-spline (1 to `MAX_K`)
    /// - `ideriv`: derivative order (0 = function value)
    /// - `x`: evaluation point
    /// - `inbv`: initial search hint (set to 0 for first call)
    ///
    /// Returns the value, or `R::BAD` if out of range.
    ///
    /// This runs several times per point, so each order has its own copy
    /// ([`Self::dbvalu_k`]) whose loops have fixed lengths; the arithmetic
    /// is C's, in C's order.
    fn dbvalu<R: BadRule>(
        t: &[f64],
        a: &[f64],
        n: usize,
        k: usize,
        ideriv: usize,
        x: f64,
        inbv: usize,
    ) -> f64 {
        match k {
            1 => Self::dbvalu_k::<R, 1>(t, a, n, ideriv, x, inbv),
            2 => Self::dbvalu_k::<R, 2>(t, a, n, ideriv, x, inbv),
            3 => Self::dbvalu_k::<R, 3>(t, a, n, ideriv, x, inbv),
            4 => Self::dbvalu_k::<R, 4>(t, a, n, ideriv, x, inbv),
            5 => Self::dbvalu_k::<R, 5>(t, a, n, ideriv, x, inbv),
            6 => Self::dbvalu_k::<R, 6>(t, a, n, ideriv, x, inbv),
            _ => R::BAD,
        }
    }

    /// [`Self::dbvalu`] for order `K`. C's work array holds the coefficients,
    /// then `dp`, then `dm`, `K` values each; here they are three arrays.
    // C's range tests are negated so that a NaN fails them.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    fn dbvalu_k<R: BadRule, const K: usize>(
        t: &[f64],
        a: &[f64],
        n: usize,
        ideriv: usize,
        x: f64,
        inbv: usize,
    ) -> f64 {
        if n < K {
            return R::BAD;
        }

        // A spline of order k is a piecewise polynomial of degree k-1, so a
        // derivative of order k or higher is zero within each piece; the
        // iterative inverse asks for it when taking the Jacobian of an
        // order-1 spline (splinemap.c `Dbvalu`).
        if ideriv >= K {
            return 0.0;
        }

        // Written so that a NaN fails it too (splinemap.c `Dbvalu`).
        if !(x >= t[K - 1]) {
            return R::BAD;
        }

        // Find i in [K-1, n-1] such that t[i] <= x < t[i+1], or
        // t[i] < t[i+1] = t[n] for x on the upper limit.
        let mut inbv_local = inbv;
        let (mut i, mflag) = Self::dintrv(t, n + 1, x, &mut inbv_local);

        if mflag != 0 {
            if x > t[i] {
                return R::BAD;
            }
            // Step back to the last knot interval of non-zero width; there
            // is no left limit if the first interval has zero width too.
            loop {
                if i == K - 1 {
                    return R::BAD;
                }
                i -= 1;
                if x != t[i] {
                    break;
                }
            }
        }

        // The coefficients and knots the rest reads: a[i+1-K..=i] and
        // t[i+1-K..=i+K], so t[i+d] is tw[d+K-1].
        let mut aj: [f64; K] = a[i + 1 - K..=i].try_into().unwrap();
        let tw: &[f64; 2 * MAX_K] = &{
            let mut w = [0.0; 2 * MAX_K];
            w[..2 * K].copy_from_slice(&t[i + 1 - K..=i + K]);
            w
        };

        // Difference the coefficients ideriv times.
        for j in 1..=ideriv {
            let kmj = K - j;
            let fkmj = kmj as f64;
            for jj in 0..kmj {
                aj[jj] = (aj[jj + 1] - aj[jj]) / (tw[jj + K] - tw[jj + K - kmj]) * fkmj;
            }
        }

        // Compute value at x
        if ideriv != K - 1 {
            let mut dp = [0.0f64; K];
            let mut dm = [0.0f64; K];
            for j in 1..=K - ideriv {
                dp[j - 1] = tw[j + K - 1] - x;
                dm[j - 1] = x - tw[K - j];
            }
            for j in ideriv + 1..K {
                let kmj = K - j;
                for jj in 0..kmj {
                    let ilo = kmj - 1 - jj;
                    aj[jj] = (aj[jj + 1] * dm[ilo] + aj[jj] * dp[jj]) / (dm[ilo] + dp[jj]);
                }
            }
        }

        aj[0]
    }

    /// Evaluate a 2-D B-spline or its partial derivative at (xval, yval).
    ///
    /// Port of CMLIB `Db2val`.
    ///
    /// Parameters:
    /// - `def`: value to return if (xval, yval) is outside knot domain
    /// - `xval`, `yval`: evaluation point
    /// - `idx`, `idy`: derivative orders in x and y
    /// - `bcoef`: coefficient array (nx * ny)
    ///
    /// Returns the spline value, `def` if out of range, or `R::BAD` if the
    /// value is bad. A coefficient can be `BAD_VALUE` under either rule, and
    /// arithmetic on it can give `BAD_VALUE` again, so the values computed
    /// from the coefficients are tested for both.
    // C's range tests are negated so that a NaN fails them.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    fn db2val<R: BadRule>(
        &self,
        def: f64,
        xval: f64,
        yval: f64,
        idx: usize,
        idy: usize,
        bcoef: &[f64],
    ) -> f64 {
        let tx = &self.tx;
        let ty = &self.ty;
        let nx = self.nx;
        let ny = self.ny;
        let kx = self.kx;
        let ky = self.ky;

        // The spline is defined only within the basic interval of each
        // knot sequence, knot k-1 to knot n, which is the full extent of
        // the knots only when the first k and last k are coincident. The
        // test is written so that a NaN fails it too (splinemap.c `Db2val`).
        if !(xval >= tx[kx - 1] && xval <= tx[nx] && yval >= ty[ky - 1] && yval <= ty[ny]) {
            return def;
        }

        // Find lefty such that ty[lefty] <= yval < ty[lefty+1], searching
        // only the knots up to the end of the basic interval, so that a
        // position on its upper limit is flagged whatever the multiplicity
        // of the final knots.
        let mut iloy: usize = 0;
        let (mut lefty, mflag) = Self::dintrv(ty, ny + 1, yval, &mut iloy);

        // On the upper limit, step back to the last knot interval of
        // non-zero width, as Dbvalu does, so that the value is the limit
        // from below; none if the first interval has zero width too.
        if mflag != 0 {
            if yval > ty[lefty] {
                return R::BAD;
            }
            loop {
                if lefty == ky - 1 {
                    return R::BAD;
                }
                lefty -= 1;
                if yval != ty[lefty] {
                    break;
                }
            }
        }

        // Evaluate the ky 1-D B-splines in x for each relevant row, giving
        // the coefficients of a 1-D B-spline in y.
        let mut ycoef = [0.0f64; MAX_K];
        let mut kcol = lefty as isize - ky as isize;
        for c in ycoef.iter_mut().take(ky) {
            kcol += 1;
            let coef_offset = nx * kcol as usize;
            *c = Self::dbvalu::<R>(tx, &bcoef[coef_offset..], nx, kx, idx, xval, 0);
            // No value if no knot interval in x has a non-zero width.
            if is_bad(*c) {
                return R::BAD;
            }
        }

        // Now evaluate the resulting 1-D B-spline in y.
        let kcol_start = (lefty as isize - ky as isize + 1) as usize;
        R::stored(Self::dbvalu::<R>(
            &ty[kcol_start..],
            &ycoef[..ky],
            ky,
            ky,
            idy,
            yval,
            0,
        ))
    }

    /// Evaluate the forward transform for a single point.
    fn forward_point<R: BadRule>(&self, x: f64, y: f64) -> (f64, f64) {
        let def_u = if self.out_unit() { x } else { R::BAD };
        let def_v = if self.out_unit() { y } else { R::BAD };
        let u = self.db2val::<R>(def_u, x, y, 0, 0, &self.cu);
        let v = self.db2val::<R>(def_v, x, y, 0, 0, &self.cv);
        (u, v)
    }

    /// Evaluate the iterative inverse transform.
    ///
    /// Transforms output positions (u, v) back to input positions (x, y)
    /// using Newton-Raphson iteration.
    #[allow(clippy::needless_range_loop)]
    fn iter_inverse<R: BadRule>(&self, pts: &Points<'_>, out: &mut PointsMut<'_>) {
        let npoint = pts.npoint();
        let maxiter = self.inv_niter();
        let maxerr = self.inv_tol() * self.inv_tol(); // squared tolerance

        // Bounds of the knot domain (slightly shrunk to avoid edge issues)
        let xlo_orig = self.tx[0];
        let xhi_orig = self.tx[self.nx + self.kx - 1];
        let a = 1.0e-16 * (xhi_orig - xlo_orig);
        let xlo = xlo_orig + a;
        let xhi = xhi_orig - a;

        let ylo_orig = self.ty[0];
        let yhi_orig = self.ty[self.ny + self.ky - 1];
        let a = 1.0e-16 * (yhi_orig - ylo_orig);
        let ylo = ylo_orig + a;
        let yhi = yhi_orig - a;

        // Flags: true = converged (or bad)
        let mut flags = vec![false; npoint];
        let mut nconv = 0usize;

        let (tu, tv) = (&pts.axis(0)[..npoint], &pts.axis(1)[..npoint]);
        let (ox, oy) = out.axis_pair_mut(0, 1);
        let (ox, oy) = (&mut ox[..npoint], &mut oy[..npoint]);

        // Initial guess: x = 2*u - spline_u(u,v), y = 2*v - spline_v(u,v)
        for ipoint in 0..npoint {
            let u = tu[ipoint];
            let v = tv[ipoint];

            if R::is_bad(u) || R::is_bad(v) {
                ox[ipoint] = R::BAD;
                oy[ipoint] = R::BAD;
                flags[ipoint] = true;
                nconv += 1;
                continue;
            }

            let def_u = if self.out_unit() { u } else { R::BAD };
            let def_v = if self.out_unit() { v } else { R::BAD };

            let a_val = self.db2val::<R>(def_u, u, v, 0, 0, &self.cu);
            if !R::is_bad(u) && !R::is_bad(a_val) {
                ox[ipoint] = 2.0 * u - a_val;
            } else {
                ox[ipoint] = u;
            }

            let a_val = self.db2val::<R>(def_v, u, v, 0, 0, &self.cv);
            if !R::is_bad(v) && !R::is_bad(a_val) {
                oy[ipoint] = 2.0 * v - a_val;
            } else {
                oy[ipoint] = v;
            }

            // Check if initial guess is bad
            if R::is_bad(ox[ipoint]) || R::is_bad(oy[ipoint]) {
                ox[ipoint] = R::BAD;
                oy[ipoint] = R::BAD;
                flags[ipoint] = true;
                nconv += 1;
            }
        }

        // Newton-Raphson iterations
        let mut wu = vec![0.0; npoint];
        let mut wv = vec![0.0; npoint];

        for _iter in 0..maxiter {
            if nconv >= npoint {
                break;
            }

            // Clamp every guess to the knot domain, converged ones included,
            // as C does at the start of each iteration.
            for x in ox.iter_mut() {
                if !(R::CHECKS && is_bad(*x)) {
                    *x = x.clamp(xlo, xhi);
                }
            }
            for y in oy.iter_mut() {
                if !(R::CHECKS && is_bad(*y)) {
                    *y = y.clamp(ylo, yhi);
                }
            }

            // Forward-transform the current input guesses
            for ipoint in 0..npoint {
                let (x, y) = (ox[ipoint], oy[ipoint]);
                if R::is_bad(x) || R::is_bad(y) {
                    wu[ipoint] = R::BAD;
                    wv[ipoint] = R::BAD;
                } else {
                    (wu[ipoint], wv[ipoint]) = self.forward_point::<R>(x, y);
                }
            }

            // Compute D_out = target - forward(guess)
            for (w, &t) in wu.iter_mut().zip(tu) {
                *w = if R::CHECKS && (is_bad(t) | is_bad(*w)) {
                    R::BAD
                } else {
                    t - *w
                };
            }
            for (w, &t) in wv.iter_mut().zip(tv) {
                *w = if R::CHECKS && (is_bad(t) | is_bad(*w)) {
                    R::BAD
                } else {
                    t - *w
                };
            }

            // For each point, solve: Jacobian * D_in = D_out
            for ipoint in 0..npoint {
                if flags[ipoint] {
                    continue;
                }

                let outp_x = ox[ipoint];
                let outp_y = oy[ipoint];

                // Compute Jacobian at current guess
                let def_du_dx = if self.out_unit() { 1.0 } else { R::BAD };
                let def_du_dy = if self.out_unit() { 0.0 } else { R::BAD };
                let def_dv_dx = if self.out_unit() { 0.0 } else { R::BAD };
                let def_dv_dy = if self.out_unit() { 1.0 } else { R::BAD };

                let j00 = self.db2val::<R>(def_du_dx, outp_x, outp_y, 1, 0, &self.cu);
                let j01 = self.db2val::<R>(def_du_dy, outp_x, outp_y, 0, 1, &self.cu);
                let j10 = self.db2val::<R>(def_dv_dx, outp_x, outp_y, 1, 0, &self.cv);
                let j11 = self.db2val::<R>(def_dv_dy, outp_x, outp_y, 0, 1, &self.cv);

                let vec0 = wu[ipoint];
                let vec1 = wv[ipoint];

                // Solve 2x2 system: J * d = vec
                if R::is_bad(vec0)
                    || R::is_bad(vec1)
                    || R::is_bad(j00)
                    || R::is_bad(j01)
                    || R::is_bad(j10)
                    || R::is_bad(j11)
                {
                    // Singular or bad — mark as converged with BAD
                    ox[ipoint] = R::BAD;
                    oy[ipoint] = R::BAD;
                    flags[ipoint] = true;
                    nconv += 1;
                    continue;
                }

                // A singular matrix makes the point bad.
                let mut mat = [j00, j01, j10, j11];
                let mut vec = [vec0, vec1];
                if !mtr_solve_vec(2, &mut mat, &mut vec) {
                    ox[ipoint] = R::BAD;
                    oy[ipoint] = R::BAD;
                    flags[ipoint] = true;
                    nconv += 1;
                    continue;
                }
                let [dx, dy] = vec;

                // Update guess
                ox[ipoint] += dx;
                oy[ipoint] += dy;

                // Check convergence
                let xlensq = ox[ipoint] * ox[ipoint] + oy[ipoint] * oy[ipoint];
                let vlensq = dx * dx + dy * dy;
                if vlensq <= maxerr * xlensq {
                    flags[ipoint] = true;
                    nconv += 1;
                }
            }
        }

        // Mark unconverged points as BAD
        if nconv < npoint {
            for ipoint in 0..npoint {
                if !flags[ipoint] {
                    ox[ipoint] = R::BAD;
                    oy[ipoint] = R::BAD;
                }
            }
        }
    }
}

impl SplineMap {
    /// The transformation, under the bad-value rule `R`: [`Checked`] for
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

        if fwd {
            // Forward: evaluate B-splines
            let n = pts.npoint();
            let (x, y) = (&pts.axis(0)[..n], &pts.axis(1)[..n]);
            let (ou, ov) = out.axis_pair_mut(0, 1);
            let (ou, ov) = (&mut ou[..n], &mut ov[..n]);
            // An infinite coordinate is a number, as in C (outside the knots
            // it takes the default); a NaN its arithmetic makes is bad.
            for i in 0..n {
                if R::is_bad(x[i]) || R::is_bad(y[i]) {
                    ou[i] = R::BAD;
                    ov[i] = R::BAD;
                } else {
                    (ou[i], ov[i]) = self.forward_point::<R>(x[i], y[i]);
                }
            }
        } else {
            // Inverse: iterative Newton-Raphson. Its guesses live in the output
            // until the last iteration, so a NaN that arithmetic on an
            // infinity leaves there is made bad after it.
            self.iter_inverse::<R>(&pts, &mut out);
            if R::CHECKS {
                for axis in out.axes_iter_mut().take(2) {
                    for v in &mut axis[..pts.npoint()] {
                        *v = if v.is_nan() { R::BAD } else { *v };
                    }
                }
            }
        }
        Ok(())
    }
}

impl Mapping for SplineMap {
    #[cfg(feature = "attribute-strings")]
    fn map_attr_set(&mut self, setting: &str) -> AstResult<()> {
        crate::attributes::mapping_classes::splinemap_set(self, setting)
    }

    #[cfg(feature = "attribute-strings")]
    fn map_attr_get(&self, name: &str) -> AstResult<String> {
        crate::attributes::mapping_classes::splinemap_get(self, name)
    }

    #[cfg(feature = "attribute-strings")]
    fn map_attr_test(&self, name: &str) -> AstResult<bool> {
        crate::attributes::mapping_classes::splinemap_test(self, name)
    }

    #[cfg(feature = "attribute-strings")]
    fn map_attr_clear(&mut self, name: &str) -> AstResult<()> {
        crate::attributes::mapping_classes::splinemap_clear(self, name)
    }

    fn mapping_flags(&self) -> &crate::mappings::MappingFlags {
        &self.mapping_flags
    }

    fn mapping_flags_mut(&mut self) -> &mut crate::mappings::MappingFlags {
        &mut self.mapping_flags
    }

    fn nin(&self) -> usize {
        2
    }

    fn nout(&self) -> usize {
        2
    }

    fn is_inverted(&self) -> bool {
        self.inverted
    }

    fn invert_orientation(&mut self) {
        self.inverted = !self.inverted;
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

    fn map_merge(
        &self,
        ctx: &mut super::simplify::MergeCtx,
        where_: usize,
        series: bool,
    ) -> Option<usize> {
        // C `splinemap.c::MapMerge` (1757) has one step and it is a neighbor
        // cancellation: a SplineMap adjacent to an equal SplineMap used in the
        // opposite direction becomes UnitMaps. There is no replace-with-simpler
        // step, so a nominated SplineMap goes straight to the pairwise merge,
        // which `SplineMap::try_merge` performs.
        super::simplify::default_map_merge(ctx, where_, series)
    }

    fn rate(&self, at: &[f64], ax1: usize, ax2: usize) -> AstResult<f64> {
        crate::mappings::validate_rate(self, at, ax1, ax2)?;
        // splinemap.c Rate: the splines give the forward transformation's
        // derivatives only, so an inverted SplineMap's rate, that of its
        // inverse, is found numerically by the parent method.
        if self.inverted {
            return numeric_rate(self, at, ax1, ax2);
        }
        if is_bad(at[0]) || is_bad(at[1]) {
            return Ok(BAD_VALUE);
        }
        // ax1, ax2 are 1-based
        let coef = if ax1 == 1 { &self.cu } else { &self.cv };
        let (xder, yder) = if ax2 == 1 { (1, 0) } else { (0, 1) };
        let def = if self.out_unit() {
            if ax1 == ax2 { 1.0 } else { 0.0 }
        } else {
            BAD_VALUE
        };
        Ok(self.db2val::<Checked>(def, at[0], at[1], xder, yder, coef))
    }

    fn equal(&self, other: &dyn Mapping) -> bool {
        let Some(other) = other.as_any().downcast_ref::<SplineMap>() else {
            return false;
        };
        // Invert flags must match (inverted SplineMap has no analytic forward)
        if self.inverted != other.inverted {
            return false;
        }
        if self.kx != other.kx || self.ky != other.ky || self.nx != other.nx || self.ny != other.ny
        {
            return false;
        }
        // Compare knots
        for i in 0..self.nx + self.kx {
            if !ast_equal(self.tx[i], other.tx[i]) {
                return false;
            }
        }
        for i in 0..self.ny + self.ky {
            if !ast_equal(self.ty[i], other.ty[i]) {
                return false;
            }
        }
        // Compare coefficients
        let nc = self.nx * self.ny;
        for i in 0..nc {
            if !ast_equal(self.cu[i], other.cu[i]) {
                return false;
            }
            if !ast_equal(self.cv[i], other.cv[i]) {
                return false;
            }
        }
        true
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

        // Inverse cancellation: SplineMap + inverse SplineMap → UnitMap
        if let Some(other_sp) = other.as_any().downcast_ref::<SplineMap>() {
            // They must be used in opposite directions
            if self_inv == other_inv {
                return None;
            }
            // Check equality (comparing stored fields, ignoring inverted flag)
            if self.kx != other_sp.kx
                || self.ky != other_sp.ky
                || self.nx != other_sp.nx
                || self.ny != other_sp.ny
            {
                return None;
            }
            for i in 0..self.nx + self.kx {
                if !ast_equal(self.tx[i], other_sp.tx[i]) {
                    return None;
                }
            }
            for i in 0..self.ny + self.ky {
                if !ast_equal(self.ty[i], other_sp.ty[i]) {
                    return None;
                }
            }
            let nc = self.nx * self.ny;
            for i in 0..nc {
                if !ast_equal(self.cu[i], other_sp.cu[i]) {
                    return None;
                }
                if !ast_equal(self.cv[i], other_sp.cv[i]) {
                    return None;
                }
            }
            return Some(Box::new(UnitMap::within_limit(2)));
        }

        None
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

    fn clone_box(&self) -> DynMapping {
        Box::new(self.clone())
    }
}

impl Serializable for SplineMap {
    fn class_name(&self) -> &'static str {
        "SplineMap"
    }

    fn to_node(&self) -> AstResult<Node> {
        let mut node = Node::new(self.class_name());
        node.class_comment = Some("Map using a bi-cubic spline".to_string());
        write_mapping_base(&mut node, self)?;

        // Order and dimensions
        node.push_int(
            "KX",
            self.kx as i64,
            Some("Polynomial order in X direction".to_string()),
        );
        node.push_int(
            "KY",
            self.ky as i64,
            Some("Polynomial order in Y direction".to_string()),
        );
        node.push_int(
            "NX",
            self.nx as i64,
            Some("No. of coeffs in X direction".to_string()),
        );
        node.push_int(
            "NY",
            self.ny as i64,
            Some("No. of coeffs in Y direction".to_string()),
        );

        // Knots
        #[allow(clippy::needless_range_loop)]
        for i in 0..self.nx + self.kx {
            node.push_double(
                &format!("TX{}", i + 1),
                self.tx[i],
                Some(format!("Knot {} x position", i + 1)),
            );
        }
        #[allow(clippy::needless_range_loop)]
        for i in 0..self.ny + self.ky {
            node.push_double(
                &format!("TY{}", i + 1),
                self.ty[i],
                Some(format!("Knot {} y position", i + 1)),
            );
        }

        // Coefficients
        let nc = self.nx * self.ny;
        #[allow(clippy::needless_range_loop)]
        for i in 0..nc {
            node.push_double(
                &format!("CU{}", i + 1),
                self.cu[i],
                Some(format!("X coeff {}", i + 1)),
            );
        }
        #[allow(clippy::needless_range_loop)]
        for i in 0..nc {
            node.push_double(
                &format!("CV{}", i + 1),
                self.cv[i],
                Some(format!("Y coeff {}", i + 1)),
            );
        }

        // The iterative inverse and out-of-bounds attributes, active when
        // set and otherwise the defaults their getters give (splinemap.c
        // `Dump`).
        node.write_int(
            "NiterInv",
            self.inv_niter.is_some(),
            false,
            i64::from(self.inv_niter()),
            "Max number of iterations for iterative inverse",
        );
        node.write_int(
            "OutUnit",
            self.out_unit.is_some(),
            false,
            i64::from(self.out_unit()),
            "How to handle out-of-bounds points",
        );
        node.write_double(
            "TolInv",
            self.inv_tol.is_some(),
            false,
            self.inv_tol(),
            "Target relative error for iterative inverse",
        );

        Ok(node)
    }

    fn from_node(node: &Node) -> AstResult<Self> {
        // Each class's items come from its own part of the description, as
        // C's loaders read them through astReadClassData (channel.c).
        let whole = node;
        let node = &whole.section("SplineMap");
        let base = read_mapping_base(whole);

        // A SplineMap has two inputs and two outputs, and the spline orders,
        // coefficient counts and knots pass the constructor's checks, the
        // sizes before anything is sized from them (splinemap.c
        // `astLoadSplineMap`).
        let (nin, nout) = if base.inverted {
            (base.nout, base.nin)
        } else {
            (base.nin, base.nout)
        };
        if nin != 2 || nout != 2 {
            return Err(AstError::new(
                ErrorCode::Lderr,
                format!(
                    "astLoadSplineMap({0}): Invalid number of inputs ({nin}) or outputs ({nout}) \
                     read for a {0} - both must be 2.",
                    whole.class
                ),
            ));
        }
        let kx = node.get_int("KX", 0);
        let ky = node.get_int("KY", 0);
        let nx = node.get_int("NX", 0);
        let ny = node.get_int("NY", 0);
        check_sizes("astLoadSplineMap", kx, ky, nx, ny)?;
        let (kx, ky, nx, ny) = (kx as usize, ky as usize, nx as usize, ny as usize);
        // The coefficients are named `CU1` onward (see `MXLOADEL`).
        if nx * ny > MXLOADEL {
            return Err(too_many_values(
                "astLoadSplineMap",
                &whole.class,
                &format!("The spline read has {nx} by {ny} coefficients"),
            ));
        }

        let tx: Vec<f64> = (0..nx + kx)
            .map(|i| node.get_double(&format!("TX{}", i + 1), BAD_VALUE))
            .collect();

        let ty: Vec<f64> = (0..ny + ky)
            .map(|i| node.get_double(&format!("TY{}", i + 1), BAD_VALUE))
            .collect();

        let nc = nx * ny;
        let cu: Vec<f64> = (0..nc)
            .map(|i| node.get_double(&format!("CU{}", i + 1), BAD_VALUE))
            .collect();

        let cv: Vec<f64> = (0..nc)
            .map(|i| node.get_double(&format!("CV{}", i + 1), BAD_VALUE))
            .collect();
        check_knots("astLoadSplineMap", "X", &tx)?;
        check_knots("astLoadSplineMap", "Y", &ty)?;

        // Read optional attributes
        // C reads the card as an int whose absence is -INT_MAX, its unset
        // value, and keeps a negative count.
        let inv_niter =
            Some(node.get_int("NiterInv", i64::from(-i32::MAX)) as i32).filter(|&n| n != -i32::MAX);

        let out_unit_raw = node.get_int("OutUnit", i64::MIN);
        let out_unit = (out_unit_raw != i64::MIN).then_some(out_unit_raw != 0);

        let inv_tol_raw = node.get_double("TolInv", BAD_VALUE);
        let inv_tol = if is_bad(inv_tol_raw) {
            None
        } else {
            Some(inv_tol_raw)
        };

        let mut m = SplineMap {
            kx,
            ky,
            nx,
            ny,
            tx,
            ty,
            cu,
            cv,
            inv_niter,
            inv_tol,
            out_unit,
            inverted: false,
            simplified: SimplifiedRecord::default(),
            ident: None,
            id: Default::default(),
            mapping_flags: crate::mappings::MappingFlags::default(),
        };

        if base.inverted {
            m.invert();
        }
        m.simplified = SimplifiedRecord::for_orientation(base.inverted, base.has_been_simplified);
        // C assigns the structure component and only then re-applies it through
        // the setter, so the set changes nothing and the setter's guarded
        // `astClearIsSimple` does not fire (splinemap.c:3643-3652): the struct literal
        // above already holds the values read from the cards.
        if let Some(n) = inv_niter {
            m.set_inv_niter(n);
        }
        if let Some(tol) = inv_tol {
            m.set_inv_tol(tol);
        }
        if let Some(out_unit) = out_unit {
            m.set_out_unit(out_unit);
        }
        Ok(m)
    }
}

/// C's `CheckSizes` (splinemap.c), shared by the constructor and the
/// loader, `method` naming the C function: each spline order is in
/// `1..=MAX_K`, each count of coefficients at least its order, and the
/// counts small enough that the knot and coefficient arrays can be
/// counted with a C `int`.
fn check_sizes(method: &str, kx: i64, ky: i64, nx: i64, ny: i64) -> AstResult<()> {
    let max_k = MAX_K as i64;
    let int_max = i64::from(i32::MAX);
    let message = if !(1..=max_k).contains(&kx) {
        format!(
            "The supplied spline order in the X direction ({kx}) is invalid - it must be in \
             the range [1,{max_k}]."
        )
    } else if !(1..=max_k).contains(&ky) {
        format!(
            "The supplied spline order in the Y direction ({ky}) is invalid - it must be in \
             the range [1,{max_k}]."
        )
    } else if nx < kx {
        format!(
            "The supplied number of coefficients in the X direction ({nx}) is too small - it \
             must be larger than or equal to {kx}."
        )
    } else if ny < ky {
        format!(
            "The supplied number of coefficients in the Y direction ({ny}) is too small - it \
             must be larger than or equal to {ky}."
        )
    } else if nx > int_max - kx || ny > int_max - ky || nx > int_max / ny {
        format!(
            "The supplied numbers of coefficients in the X and Y directions ({nx} and {ny}) are \
             too large."
        )
    } else {
        return Ok(());
    };
    Err(AstError::new(
        ErrorCode::Attin,
        format!("{method}: {message}"),
    ))
}

/// C's `CheckKnots` (splinemap.c): the knots `t` in direction `dir` (`"X"`
/// or `"Y"`) are monotonic increasing.
fn check_knots(method: &str, dir: &str, t: &[f64]) -> AstResult<()> {
    if t.windows(2).any(|w| w[0] > w[1]) {
        return Err(AstError::new(
            ErrorCode::Attin,
            format!(
                "{method}: The supplied knots in the {dir} direction are not monotonic increasing."
            ),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A NaN reaches the evaluators from the iterative inverse, whose
    /// Jacobian is taken at each guess unchecked; it must be outside the
    /// spline and give a bad value, where it used to select columns of
    /// coefficients before the first.
    #[test]
    fn nan_is_outside_the_spline_in_the_evaluators() {
        let c: Vec<f64> = (1..=6).map(f64::from).collect();
        let map = SplineMap::from_scipy(
            2,
            2,
            2,
            3,
            vec![0.0, 0.0, 1.0, 1.0],
            vec![0.0, 1.0, 2.0, 3.0, 4.0],
            &c,
            &c,
        )
        .unwrap();
        for (x, y) in [(f64::NAN, 2.0), (0.5, f64::NAN)] {
            for (idx, idy) in [(0, 0), (1, 0), (0, 1)] {
                assert_eq!(
                    map.db2val::<Checked>(BAD_VALUE, x, y, idx, idy, &map.cu),
                    BAD_VALUE
                );
            }
        }
        let t = [0.0, 0.0, 1.0, 1.0];
        assert_eq!(
            SplineMap::dbvalu::<Checked>(&t, &[1.0, 2.0], 2, 2, 0, f64::NAN, 0),
            BAD_VALUE
        );
    }

    /// A derivative of the spline's order or higher is zero, not bad
    /// (splinemap.c `Dbvalu`): an order-1 spline is constant on each piece.
    #[test]
    fn dbvalu_high_order_derivative_is_zero() {
        let t = [0.0, 1.0];
        let a = [1.5];
        assert_eq!(SplineMap::dbvalu::<Checked>(&t, &a, 1, 1, 0, 0.5, 0), 1.5);
        assert_eq!(SplineMap::dbvalu::<Checked>(&t, &a, 1, 1, 1, 0.5, 0), 0.0);
    }
}
