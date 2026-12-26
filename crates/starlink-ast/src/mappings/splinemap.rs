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
use super::mtr_solve::{DETTOL, MAXSUM, MINSUM, mtr_solve_vec};
use super::rate::numeric_rate;
use super::unit::UnitMap;
use super::vspline::{self, BLOCK, MAX_ORDER, Outputs, Splines};
use super::{DynMapping, Mapping};
use crate::mappings::SimplifiedRecord;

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

    /// The splines in the form that [`Splines::eval`] takes.
    fn splines(&self) -> Splines<'_> {
        Splines {
            kx: self.kx,
            ky: self.ky,
            nx: self.nx,
            ny: self.ny,
            tx: &self.tx,
            ty: &self.ty,
            cu: &self.cu,
            cv: &self.cv,
        }
    }

    /// Evaluate the two splines, and their derivatives if `DERIV` is set, at
    /// any positions (`x`, `y`), of which there must be between 1 and `N`.
    ///
    /// The splines are defined only within the basic interval of each sequence
    /// of knots, which runs from knot k-1 to knot n and includes both. This is
    /// the whole extent of the knots if the first k and the last k of them are
    /// coincident, but is smaller otherwise.
    ///
    /// The first rows of `out` receive the outputs, laid out as
    /// [`Splines::eval`] does. All are bad at a position that is bad under the
    /// rule `R` on either axis. At one outside that area, they are those of a
    /// unit transformation if [`out_unit`](Self::out_unit) is true, and bad if
    /// not. If no knot interval on an axis has a width, they are bad at every
    /// position inside.
    // splinemap.c EvalBlock, but for the rule for NaN, which C takes to be
    // outside the area.
    #[inline]
    fn eval_block<R: BadRule, const DERIV: bool, const N: usize>(
        &self,
        x: &[f64],
        y: &[f64],
        work: &mut BlockWork<N>,
        out: &mut Outputs<N>,
    ) {
        let n = x.len();
        let (xlo, xhi) = (self.tx[self.kx - 1], self.tx[self.nx]);
        let (ylo, yhi) = (self.ty[self.ky - 1], self.ty[self.ny]);
        let flat = !(xhi > xlo && yhi > ylo);
        let nout = if DERIV { 6 } else { 2 };
        let is_bad = |v: f64| if R::CHECKS { is_bad(v) } else { v.is_nan() };
        // A NaN fails this. A bad value fails it too, unless the knots extend
        // that far.
        let inside = |x: f64, y: f64| x >= xlo && x <= xhi && y >= ylo && y <= yhi;

        // Gather the positions at which the splines have a value.
        let BlockWork {
            spline,
            x: xin,
            y: yin,
            values,
        } = work;
        let mut nin = 0;
        for (&x, &y) in x.iter().zip(y) {
            if inside(x, y) && !is_bad(x) && !is_bad(y) && !flat {
                xin[nin] = x;
                yin[nin] = y;
                nin += 1;
            }
        }
        let (xin, yin) = (&xin[..nin], &yin[..nin]);
        if nin == n {
            return self.splines().eval::<DERIV, N>(xin, yin, spline, out);
        }
        if nin > 0 {
            self.splines().eval::<DERIV, N>(xin, yin, spline, values);
        }

        // Store the results for all of the positions.
        let outunit = self.out_unit();
        let mut nin = 0;
        for (i, (&x, &y)) in x.iter().zip(y).enumerate() {
            if is_bad(x) || is_bad(y) || (inside(x, y) && flat) {
                out[..nout].iter_mut().for_each(|row| row[i] = R::BAD);
            } else if inside(x, y) {
                for (out, value) in out[..nout].iter_mut().zip(&*values) {
                    out[i] = value[nin];
                }
                nin += 1;
            } else if outunit {
                let unit = [x, y, 1.0, 0.0, 0.0, 1.0];
                for (out, value) in out[..nout].iter_mut().zip(unit) {
                    out[i] = value;
                }
            } else {
                out[..nout].iter_mut().for_each(|row| row[i] = R::BAD);
            }
        }
    }

    /// Find the positions (`x`, `y`) at which the splines have the values
    /// (`u`, `v`), for between 1 and `N` points, by Newton-Raphson iteration.
    ///
    /// A point takes no further part in the iterations once it has converged,
    /// or has been found to have no position, so its result does not depend on
    /// the other points in the block. It is bad if there is none.
    // splinemap.c InverseBlock.
    fn inverse_block<R: BadRule, const N: usize>(
        &self,
        settings: &InverseSettings,
        [u, v]: [&[f64]; 2],
        [x, y]: [&mut [f64]; 2],
        work: &mut BlockWork<N>,
        f: &mut Outputs<N>,
    ) {
        let InverseSettings {
            maxiter,
            maxerr,
            box_x,
            box_y,
        } = *settings;

        // Gather the wanted values, leaving out points for which either is
        // bad, with the point that each is for. All positions are bad until
        // better ones are found.
        let is_bad = |v: f64| if R::CHECKS { is_bad(v) } else { v.is_nan() };
        let (mut uu, mut vv, mut index) = ([0.0; N], [0.0; N], [0usize; N]);
        let mut nleft = 0;
        for (i, (&u, &v)) in u.iter().zip(v).enumerate() {
            if !is_bad(u) && !is_bad(v) {
                uu[nleft] = u;
                vv[nleft] = v;
                index[nleft] = i;
                nleft += 1;
            }
        }
        x.fill(R::BAD);
        y.fill(R::BAD);
        if nleft == 0 {
            return;
        }

        // Form the initial guess at each position. It is assumed that the
        // splines transform (x,y) into (u,v) as follows:
        //
        //    u = x + Pu(x,y)
        //    v = y + Pv(x,y)
        //
        // where (Pu,Pv) are small perturbations, so that Pu(x,y) is close to
        // Pu(u,v) and Pv(x,y) to Pv(u,v):
        //
        //    x = u - Pu(u,v)
        //    y = v - Pv(u,v)
        //
        // The splines applied to the supplied (u,v) values give:
        //
        //    u' = u + Pu(u,v)
        //    v' = v + Pv(u,v)
        //
        // Eliminating Pu and Pv gives:
        //
        //    x = 2.u - u'
        //    y = 2.v - v'
        //
        // If the splines have no value at (u,v), it is (u,v) itself.
        //
        // `Checked` marks with BAD_VALUE a guess at which the splines have no
        // value, whatever `R` is: a NaN among their values is not such a mark.
        self.eval_block::<Checked, false, N>(&uu[..nleft], &vv[..nleft], work, f);
        for i in 0..nleft {
            if f[0][i] == BAD_VALUE {
                f[0][i] = uu[i];
            }
            if f[1][i] == BAD_VALUE {
                f[1][i] = vv[i];
            }
        }
        let (mut px, mut py) = (f[0], f[1]);
        vspline::guess(&uu[..nleft], &mut px[..nleft]);
        vspline::guess(&vv[..nleft], &mut py[..nleft]);

        // The points that are left are kept together at the start of the
        // arrays.
        let (mut dx, mut dy, mut solved) = ([0.0; N], [0.0; N], [false; N]);
        for _ in 0..maxiter {
            if nleft == 0 {
                break;
            }

            // Restrict the guesses to the region covered by the knots, and
            // find the values of the splines and the elements of the Jacobian
            // matrix there.
            for (px, py) in px[..nleft].iter_mut().zip(&mut py[..nleft]) {
                *px = restrict(*px, box_x);
                *py = restrict(*py, box_y);
            }
            self.eval_block::<Checked, true, N>(&px[..nleft], &py[..nleft], work, f);

            // Drop any points at which there is no value, leaving their
            // positions bad. For the others, replace the values by the offsets
            // from them to the wanted values.
            let nused = std::mem::take(&mut nleft);
            for i in 0..nused {
                if f.iter().any(|row| row[i] == BAD_VALUE) {
                    continue;
                }
                if nleft < i {
                    uu[nleft] = uu[i];
                    vv[nleft] = vv[i];
                    px[nleft] = px[i];
                    py[nleft] = py[i];
                    index[nleft] = index[i];
                    for row in &mut *f {
                        row[nleft] = row[i];
                    }
                }
                f[0][nleft] = uu[nleft] - f[0][nleft];
                f[1][nleft] = vv[nleft] - f[1][nleft];
                nleft += 1;
            }

            // Solve D_out = Jacobian.D_in for the offsets D_in from the
            // current guesses to the required positions.
            vspline::step(nleft, f, &STEP_LIMITS, &mut dx, &mut dy, &mut solved);

            // Keep the points that need another iteration.
            let nused = std::mem::take(&mut nleft);
            for i in 0..nused {
                // Equations that are not suitable for `step` are solved with
                // more care. A singular matrix leaves the position bad.
                if !solved[i] {
                    let mut mat = [f[2][i], f[3][i], f[4][i], f[5][i]];
                    let mut vec = [f[0][i], f[1][i]];
                    if !mtr_solve_vec(2, &mut mat, &mut vec) {
                        continue;
                    }
                    [dx[i], dy[i]] = vec;
                }
                px[i] += dx[i];
                py[i] += dy[i];

                // The position a point converges to may be just outside the
                // region covered by the knots. If the wanted value is far too
                // large both sides of the test can overflow, so check that the
                // step has not.
                let step = dx[i] * dx[i] + dy[i] * dy[i];
                if step <= f64::MAX && step <= maxerr * (px[i] * px[i] + py[i] * py[i]) {
                    x[index[i]] = restrict(px[i], box_x);
                    y[index[i]] = restrict(py[i], box_y);
                } else {
                    uu[nleft] = uu[i];
                    vv[nleft] = vv[i];
                    px[nleft] = px[i];
                    py[nleft] = py[i];
                    index[nleft] = index[i];
                    nleft += 1;
                }
            }
        }
    }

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
        let forward = self.effective_forward(forward);
        // Clearing the work space for a full block would take much longer than
        // transforming a few points.
        const FEW: usize = 8;
        match pts.npoint() {
            0 | 1 => self.transform_blocks::<R, 1>(&pts, forward, &mut out),
            2..=FEW => self.transform_blocks::<R, FEW>(&pts, forward, &mut out),
            _ => self.transform_blocks::<R, BLOCK>(&pts, forward, &mut out),
        }
        Ok(())
    }

    /// Transform one block of up to `N` points after another, by the splines
    /// if `forward` is true and by their inverse if not.
    fn transform_blocks<R: BadRule, const N: usize>(
        &self,
        pts: &Points<'_>,
        forward: bool,
        out: &mut PointsMut<'_>,
    ) {
        let settings = InverseSettings::new(self);
        let mut work = BlockWork::new();
        let mut values: Outputs<N> = [[0.0; N]; 6];
        let npoint = pts.npoint();
        let inputs = [&pts.axis(0)[..npoint], &pts.axis(1)[..npoint]];
        let (out0, out1) = out.axis_pair_mut(0, 1);
        for start in (0..npoint).step_by(N) {
            let end = npoint.min(start + N);
            let n = end - start;
            let input = inputs.map(|axis| &axis[start..end]);
            let output = [&mut out0[start..end], &mut out1[start..end]];
            if forward {
                self.eval_block::<R, false, N>(input[0], input[1], &mut work, &mut values);
                for (out, values) in output.into_iter().zip(&values) {
                    for (out, &v) in out.iter_mut().zip(&values[..n]) {
                        // A coefficient can be BAD_VALUE under either rule,
                        // and so can a value worked out from one.
                        *out = R::stored(v);
                    }
                }
            } else {
                self.inverse_block::<R, N>(&settings, input, output, &mut work, &mut values);
            }
        }
    }
}

/// Work space for transforming blocks of up to `N` points.
struct BlockWork<const N: usize> {
    spline: vspline::Work<N>,
    /// The positions at which the splines have a value, and those values, when
    /// there are none at others in the block.
    x: [f64; N],
    y: [f64; N],
    values: Outputs<N>,
}

impl<const N: usize> BlockWork<N> {
    fn new() -> Self {
        BlockWork {
            spline: vspline::Work::new(),
            x: [0.0; N],
            y: [0.0; N],
            values: [[0.0; N]; 6],
        }
    }
}

/// The equations that [`vspline::step`] can solve are those for which
/// [`mtr_solve_vec`] uses the same formulae.
const STEP_LIMITS: vspline::Limits = vspline::Limits {
    det_tol: DETTOL,
    min_sum: MINSUM,
    max_sum: MAXSUM,
};

/// The value nearest to `value` in the range from `lo` to `hi`, or NaN if it
/// is NaN. Unlike `f64::clamp` it accepts limits that are NaN, which infinite
/// knots give.
#[inline(always)]
fn restrict(value: f64, (lo, hi): (f64, f64)) -> f64 {
    if value < lo {
        lo
    } else if value > hi {
        hi
    } else {
        value
    }
}

/// What controls the iterations of an inverse.
struct InverseSettings {
    maxiter: i32,
    /// The square of the largest relative error in a position.
    maxerr: f64,
    /// The limits on each axis of the region covered by the knots, which is
    /// reduced by a tiny amount to avoid edge cases.
    box_x: (f64, f64),
    box_y: (f64, f64),
}

impl InverseSettings {
    fn new(map: &SplineMap) -> Self {
        let limits = |knots: &[f64]| {
            let (lo, hi) = (knots[0], knots[knots.len() - 1]);
            let a = 1.0e-16 * (hi - lo);
            (lo + a, hi - a)
        };
        InverseSettings {
            maxiter: map.inv_niter(),
            maxerr: map.inv_tol() * map.inv_tol(),
            box_x: limits(&map.tx[..map.nx + map.kx]),
            box_y: limits(&map.ty[..map.ny + map.ky]),
        }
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
        // Find both values and all four derivatives, and pick out the one that
        // is wanted.
        let mut values: Outputs<1> = [[0.0]; 6];
        self.eval_block::<Checked, true, 1>(
            &at[..1],
            &at[1..2],
            &mut BlockWork::new(),
            &mut values,
        );
        Ok(values[2 + 2 * (ax1 - 1) + (ax2 - 1)][0])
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
/// `1..=MAX_ORDER`, each count of coefficients at least its order, and the
/// counts small enough that the knot and coefficient arrays can be
/// counted with a C `int`.
fn check_sizes(method: &str, kx: i64, ky: i64, nx: i64, ny: i64) -> AstResult<()> {
    let max_k = MAX_ORDER as i64;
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

    /// A NaN reaches the splines from the iterative inverse, and is outside
    /// the area they cover.
    #[test]
    fn nan_is_outside_the_spline() {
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
            let mut out = [[0.0]; 6];
            map.eval_block::<Checked, true, 1>(&[x], &[y], &mut BlockWork::new(), &mut out);
            assert_eq!(out, [[BAD_VALUE]; 6]);
        }
    }

    /// An order-1 spline is constant on each interval between knots.
    #[test]
    fn derivative_of_an_order_1_spline_is_zero() {
        let knots = vec![0.0, 1.0];
        let map = SplineMap::new(1, 1, 1, 1, knots.clone(), knots, vec![1.5], vec![2.5]).unwrap();
        let mut out = [[0.0]; 6];
        map.eval_block::<Checked, true, 1>(&[0.5], &[0.5], &mut BlockWork::new(), &mut out);
        assert_eq!(out, [[1.5], [2.5], [0.0], [0.0], [0.0], [0.0]]);
    }
}
