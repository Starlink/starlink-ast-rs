// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! N-dimensional polynomial transformation mapping.

use crate::mappings::helpers::{BadRule, Checked, Propagate};
use levenberg_marquardt::{LeastSquaresProblem, LevenbergMarquardt};
use nalgebra::{DMatrix, DVector, Dyn, OMatrix, OVector, VecStorage};

use crate::constants::BAD_VALUE;
use crate::coords::{PointSet, Points, PointsMut};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::serial::{
    MXLOADEL, Node, Serializable, read_mapping_base, too_many_values, write_mapping_base,
};

use super::cmpmap::{CmpMap, Composition};
use super::helpers::ast_equal;
use super::matrix::MatrixMap;
use super::mtr_solve::mtr_solve_vec;
use super::rate::numeric_rate;
use super::shift::ShiftMap;
use super::unit::UnitMap;
use super::{DynMapping, Mapping};
use crate::mappings::SimplifiedRecord;

/// A single coefficient of a [`PolyMap`] or [`ChebyMap`](super::ChebyMap)
/// transformation.
///
/// For a PolyMap the term is `coeff * x1^p1 * x2^p2 * ... * xN^pN`, where `xi`
/// is input `i` and `pi` is `powers[i - 1]`; for a ChebyMap each power is
/// instead the order of a Chebyshev polynomial evaluated at that input.
/// Each term adds to exactly one output, `out_axis`, and each output is the
/// sum of its terms.
///
/// For an inverse transformation "input" and "output" are transposed: the
/// powers apply to the Mapping's outputs and `out_axis` names one of its
/// inputs.
#[derive(Debug, Clone, PartialEq)]
pub struct PolyTerm {
    /// Coefficient value.
    pub coeff: f64,
    /// Power of each input axis (length = `nin` for forward, `nout` for inverse).
    pub powers: Vec<usize>,
    /// 1-based output axis this term contributes to.
    pub out_axis: usize,
}

/// Map coordinates using polynomial functions.
///
/// A PolyMap performs a general polynomial transformation.
/// Each output coordinate is a polynomial function of all the input
/// coordinates, built from [`PolyTerm`]s whose coefficients are specified
/// separately for each output.
/// The forward and inverse transformations are defined independently by
/// separate sets of coefficients.
/// If a forward but no inverse transformation is supplied, the default is an
/// iterative inverse that uses only the forward transformation (see
/// [`iter_inverse`](PolyMap::iter_inverse)).
///
/// [`coeffs`](PolyMap::coeffs) returns the coefficients, and
/// [`poly_tran`](PolyMap::poly_tran) fits a polynomial to replace either
/// transformation.
/// [`niter_inverse`](PolyMap::niter_inverse) and
/// [`tol_inverse`](PolyMap::tol_inverse) control the iterative inverse.
#[derive(Debug, Clone)]
pub struct PolyMap {
    nin: usize,
    nout: usize,
    forward: Vec<PolyTerm>,
    /// Whether the original forward transformation is defined, which is C's
    /// `ncoeff_f` array being allocated: true when forward coefficients were
    /// supplied or read from a dump, even if every one of them was zero and so
    /// dropped from `forward`, in which case each output is zero.
    forward_defined: bool,
    inverse: Option<Vec<PolyTerm>>,
    /// IterInverse attribute. `None` = unset; the effective default is
    /// "no inverse coefficients supplied" (polymap.c:6311).
    iter_inverse: Option<bool>,
    /// `None` while unset (C's `-INT_MAX`), reading as 4.
    niter_inverse: Option<usize>,
    /// `None` while unset (C's `AST__BAD`), reading as 1e-6.
    tol_inverse: Option<f64>,
    inverted: bool,
    simplified: SimplifiedRecord,
    ident: Option<String>,
    /// The Object-class ID attribute, which a clone does not inherit.
    id: crate::object_id::ObjectId,
    /// The flags C keeps on the base Mapping class (mapping.c).
    mapping_flags: crate::mappings::MappingFlags,
    /// The forward transformation and its derivatives, as
    /// [`with_derivatives`] arranges them, built on first use by the iterative
    /// inverse and dropped when the coefficients change.
    newton: std::cell::OnceCell<IndexedTerms>,
    /// C's `lintrunc`: the linear truncation [`PolyMap::linear_guess`]
    /// builds for the iterative inverse's first guess, kept once built
    /// (polymap.c `LinearGuess`) and cleared when the coefficients change.
    /// A clone keeps it, as C's Copy copies it.
    lintrunc: std::cell::RefCell<Option<DynMapping>>,
    // -- Pre-computed evaluation indices for power-table evaluation --
    /// Indices into `forward` grouped by output axis (0-based).
    /// `forward_by_output[i]` contains indices of terms contributing to output axis `i+1`.
    forward_by_output: Vec<Vec<usize>>,
    /// Maximum power per input axis across all forward terms.
    forward_max_pows: Vec<usize>,
    /// Indices into `inverse` terms grouped by output axis, if inverse exists.
    inverse_by_output: Option<Vec<Vec<usize>>>,
    /// Maximum power per input axis across all inverse terms.
    inverse_max_pows: Vec<usize>,
}

// ---------------------------------------------------------------------------
// Pre-computation helpers for power-table evaluation
// ---------------------------------------------------------------------------

/// Compute the maximum power per input axis across a set of terms.
fn compute_max_powers(terms: &[PolyTerm], nin: usize) -> Vec<usize> {
    let mut max_pows = vec![0usize; nin];
    for term in terms {
        for (i, &p) in term.powers.iter().enumerate().take(nin) {
            if p > max_pows[i] {
                max_pows[i] = p;
            }
        }
    }
    max_pows
}

/// The terms with non-zero coefficients, which are the ones C stores
/// (polymap.c `AddCoeff`).
fn nonzero(terms: &[PolyTerm]) -> Vec<PolyTerm> {
    terms.iter().filter(|t| t.coeff != 0.0).cloned().collect()
}

/// Group term indices by their output axis (0-based output index).
fn compute_terms_by_output(terms: &[PolyTerm], nout: usize) -> Vec<Vec<usize>> {
    let mut by_output = vec![Vec::new(); nout];
    for (idx, term) in terms.iter().enumerate() {
        by_output[term.out_axis - 1].push(idx);
    }
    by_output
}

impl PolyMap {
    /// Create a PolyMap with `nin` input and `nout` output coordinates from
    /// the given polynomial terms.
    ///
    /// `forward` defines the forward transformation: each term's `powers` has
    /// one entry per input, and its `out_axis` is in `1..=nout`.
    /// Each output is the sum of the terms naming it.
    /// An empty `forward` leaves the forward transformation undefined.
    ///
    /// `inverse`, if given, defines the inverse transformation the same way
    /// with inputs and outputs transposed: each term's `powers` has one entry
    /// per output, and its `out_axis` is in `1..=nin`.
    /// When `inverse` is `None` or empty, `forward` is not, and `nin` equals
    /// `nout`, the inverse is the iterative one described at
    /// [`iter_inverse`](PolyMap::iter_inverse); otherwise it is undefined.
    ///
    /// A term with a zero coefficient contributes nothing and is dropped.
    ///
    /// ```
    /// use starlink_ast::mappings::{Mapping, PolyMap, PolyTerm};
    ///
    /// // out1 = 1 + 2 x1 x2^2, out2 = 3 x1
    /// let terms = [
    ///     PolyTerm { coeff: 1.0, powers: vec![0, 0], out_axis: 1 },
    ///     PolyTerm { coeff: 2.0, powers: vec![1, 2], out_axis: 1 },
    ///     PolyTerm { coeff: 3.0, powers: vec![1, 0], out_axis: 2 },
    /// ];
    /// let map = PolyMap::new(2, 2, &terms, None).unwrap();
    /// let (out1, out2) = map.tran2(&[2.0], &[3.0], true).unwrap();
    /// assert_eq!((out1, out2), (vec![37.0], vec![6.0]));
    /// ```
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Badin` if `nin` or `nout` is zero, or a term has the
    ///   wrong number of powers.
    /// - `ErrorCode::Badci` if a term's `out_axis` is out of range.
    #[doc(alias = "astPolyMap")]
    pub fn new(
        nin: usize,
        nout: usize,
        forward: &[PolyTerm],
        inverse: Option<&[PolyTerm]>,
    ) -> AstResult<Self> {
        if nin == 0 {
            return Err(AstError::new(ErrorCode::Badin, "PolyMap nin must be > 0"));
        }
        if nout == 0 {
            return Err(AstError::new(ErrorCode::Badin, "PolyMap nout must be > 0"));
        }

        // A zero coefficient is dropped as polymap.c AddCoeff drops it.
        // Validate forward terms.
        for (i, term) in forward.iter().enumerate() {
            if term.powers.len() != nin {
                return Err(AstError::new(
                    ErrorCode::Badin,
                    format!(
                        "forward term {} has {} powers but nin = {}",
                        i,
                        term.powers.len(),
                        nin
                    ),
                ));
            }
            // polymap.c StoreArrays: AST__BADCI.
            if term.out_axis < 1 || term.out_axis > nout {
                return Err(AstError::new(
                    ErrorCode::Badci,
                    format!(
                        "PolyMap: forward coefficient {} referred to an illegal output \
                         coordinate {}; this number should be in the range 1 to {nout}",
                        i + 1,
                        term.out_axis
                    ),
                ));
            }
        }

        // Validate inverse terms, if provided.
        let inv = if let Some(inv_terms) = inverse {
            for (i, term) in inv_terms.iter().enumerate() {
                if term.powers.len() != nout {
                    return Err(AstError::new(
                        ErrorCode::Badin,
                        format!(
                            "inverse term {} has {} powers but nout = {}",
                            i,
                            term.powers.len(),
                            nout
                        ),
                    ));
                }
                if term.out_axis < 1 || term.out_axis > nin {
                    return Err(AstError::new(
                        ErrorCode::Badci,
                        format!(
                            "PolyMap: inverse coefficient {} referred to an illegal input \
                             coordinate {}; this number should be in the range 1 to {nin}",
                            i + 1,
                            term.out_axis
                        ),
                    ));
                }
            }
            Some(nonzero(inv_terms))
        } else {
            None
        };

        let fwd_vec = nonzero(forward);
        let forward_defined = !forward.is_empty();
        let forward_by_output = compute_terms_by_output(&fwd_vec, nout);
        let forward_max_pows = compute_max_powers(&fwd_vec, nin);
        let (inverse_by_output, inverse_max_pows) = if let Some(ref inv_terms) = inv {
            (
                Some(compute_terms_by_output(inv_terms, nin)),
                compute_max_powers(inv_terms, nout),
            )
        } else {
            (None, Vec::new())
        };

        Ok(Self {
            nin,
            nout,
            forward: fwd_vec,
            forward_defined,
            inverse: inv,
            iter_inverse: None,
            niter_inverse: None,
            tol_inverse: None,
            inverted: false,
            simplified: SimplifiedRecord::default(),
            ident: None,
            id: Default::default(),
            mapping_flags: crate::mappings::MappingFlags::default(),
            newton: Default::default(),
            lintrunc: Default::default(),
            forward_by_output,
            forward_max_pows,
            inverse_by_output,
            inverse_max_pows,
        })
    }

    /// Whether the inverse transformation of the original PolyMap is an
    /// iterative Newton-Raphson approximation.
    ///
    /// The iterative inverse uses the forward transformation to transform
    /// candidate input positions until it finds one whose output is close to
    /// the required output position.
    /// [`niter_inverse`](PolyMap::niter_inverse) and
    /// [`tol_inverse`](PolyMap::tol_inverse) control it.
    ///
    /// The iterative inverse transforms a position at which the inverse is
    /// undefined to [`BAD_VALUE`]: for a forward transformation `y = x*x`,
    /// `y = -1` gives `x = BAD_VALUE`.
    /// Where the inverse has several solutions, it returns the one closest
    /// to the supplied position: for `y = x*x`, `y = 4` gives `x = 2`, the
    /// solution closer to 4.
    ///
    /// "Inverse", "input" and "output" here refer to the PolyMap as created,
    /// ignoring any later inversion.
    /// The transformation the iterative algorithm provides is always the one
    /// from the original output space to the original input space, so in an
    /// inverted PolyMap it is the forward transformation.
    /// The other transformation cannot be made iterative.
    ///
    /// An iterative inverse can be used only if the PolyMap has as many
    /// inputs as outputs and was created with a forward transformation.
    ///
    /// Default: true if forward coefficients but no inverse coefficients were
    /// supplied, and the PolyMap has as many inputs as outputs; false
    /// otherwise.
    ///
    /// [`set_iter_inverse`](PolyMap::set_iter_inverse),
    /// [`test_iter_inverse`](PolyMap::test_iter_inverse) and
    /// [`clear_iter_inverse`](PolyMap::clear_iter_inverse) set, test and
    /// clear it.
    #[doc(alias = "IterInverse")]
    pub fn iter_inverse(&self) -> bool {
        // The default is C's GetIterInverse default (polymap.c:6434-6438).
        self.iter_inverse.unwrap_or_else(|| {
            self.inverse.as_ref().is_none_or(|v| v.is_empty())
                && self.forward_defined()
                && self.nin == self.nout
        })
    }

    /// Set [`iter_inverse`](PolyMap::iter_inverse).
    ///
    /// A value different from the one held clears the record that the PolyMap
    /// has been simplified.
    ///
    /// # Errors
    ///
    /// `ErrorCode::Attin` if `v` is true and the PolyMap has unequal numbers
    /// of inputs and outputs or has no forward transformation; the value is
    /// left unchanged.
    pub fn set_iter_inverse(&mut self, v: bool) -> AstResult<()> {
        self.set_iter_inverse_as("PolyMap", v)
    }

    /// [`set_iter_inverse`](PolyMap::set_iter_inverse) reporting its error
    /// for `class`, the class of the Mapping holding this PolyMap, as C's
    /// `astGetClass(this)` names a subclass.
    pub(crate) fn set_iter_inverse_as(&mut self, class: &str, v: bool) -> AstResult<()> {
        // As C's SetIterInverse (polymap.c:6439-6447).
        if v && !(self.nin == self.nout && self.forward_defined()) {
            let why = if self.forward_defined() {
                "has unequal numbers of inputs and outputs"
            } else {
                "was created without a forward transformation"
            };
            return Err(AstError::new(
                ErrorCode::Attin,
                format!(
                    "astSetIterInverse({class}): Cannot use an iterative inverse because the \
                     {class} {why}."
                ),
            ));
        }
        // `IterInverse` decides whether the inverse transformation is defined
        // at all, so it changes what a simplification of this PolyMap could
        // conclude. PolyMap's own MapMerge does not read the attribute, but C
        // discards the records on every setter it covers, because doing so costs
        // only a redundant simplification (polymap.c:6340-6347, the convention at
        // mapping.h:449-472). The clear is guarded on the value differing, as C's
        // is -- see `LutMap::set_interp` for why that guard matters to the
        // loader.
        if Some(v) != self.iter_inverse {
            self.simplified.clear();
        }
        self.iter_inverse = Some(v);
        Ok(())
    }

    /// Whether [`iter_inverse`](PolyMap::iter_inverse) is set.
    pub fn test_iter_inverse(&self) -> bool {
        self.iter_inverse.is_some()
    }

    /// Clear [`iter_inverse`](PolyMap::iter_inverse), so that it reads as its
    /// default.
    ///
    /// This also clears the record that the PolyMap has been simplified.
    pub fn clear_iter_inverse(&mut self) {
        // As for `set_iter_inverse` (polymap.c:6340).
        self.simplified.clear();
        self.iter_inverse = None;
    }

    /// The maximum number of Newton-Raphson iterations the iterative inverse
    /// transformation makes for each transformed position.
    ///
    /// It has an effect only when [`iter_inverse`](PolyMap::iter_inverse) is
    /// true.
    /// See also [`tol_inverse`](PolyMap::tol_inverse).
    ///
    /// Default: 4.
    ///
    /// [`set_niter_inverse`](PolyMap::set_niter_inverse),
    /// [`test_niter_inverse`](PolyMap::test_niter_inverse) and
    /// [`clear_niter_inverse`](PolyMap::clear_niter_inverse) set, test and
    /// clear it.
    #[doc(alias = "NiterInverse")]
    pub fn niter_inverse(&self) -> usize {
        self.niter_inverse.unwrap_or(4)
    }

    /// Set [`niter_inverse`](PolyMap::niter_inverse).
    ///
    /// A value different from the one held clears the record that the PolyMap
    /// has been simplified.
    /// C refuses a negative count; `usize` cannot carry one.
    pub fn set_niter_inverse(&mut self, v: usize) {
        // `NiterInverse` changes what the iterative inverse computes
        // (polymap.c:6383-6385).
        if Some(v) != self.niter_inverse {
            self.simplified.clear();
        }
        self.niter_inverse = Some(v);
    }

    /// Whether [`niter_inverse`](PolyMap::niter_inverse) is set.
    pub fn test_niter_inverse(&self) -> bool {
        // polymap.c TestNiterInverse.
        self.niter_inverse.is_some()
    }

    /// Clear [`niter_inverse`](PolyMap::niter_inverse), so that it reads as
    /// the default 4.
    ///
    /// This also clears the record that the PolyMap has been simplified.
    pub fn clear_niter_inverse(&mut self) {
        // polymap.c ClearNiterInverse, which also discards both simplified
        // records.
        self.simplified.clear();
        self.niter_inverse = None;
    }

    /// The target relative error in the axis values of each position
    /// transformed by the iterative inverse transformation.
    ///
    /// Iterations continue until this relative error is reached, or until
    /// [`niter_inverse`](PolyMap::niter_inverse) iterations have been made.
    /// It has an effect only when [`iter_inverse`](PolyMap::iter_inverse) is
    /// true.
    ///
    /// Default: 1e-6.
    ///
    /// [`set_tol_inverse`](PolyMap::set_tol_inverse),
    /// [`test_tol_inverse`](PolyMap::test_tol_inverse) and
    /// [`clear_tol_inverse`](PolyMap::clear_tol_inverse) set, test and clear
    /// it.
    #[doc(alias = "TolInverse")]
    pub fn tol_inverse(&self) -> f64 {
        self.tol_inverse.unwrap_or(1e-6)
    }

    /// Set [`tol_inverse`](PolyMap::tol_inverse).
    ///
    /// A value different from the one held clears the record that the PolyMap
    /// has been simplified.
    ///
    /// # Errors
    ///
    /// `ErrorCode::Attin` if `v` is not positive and finite; the value is left
    /// unchanged.
    pub fn set_tol_inverse(&mut self, v: f64) -> AstResult<()> {
        self.set_tol_inverse_as("PolyMap", v)
    }

    /// [`set_tol_inverse`](PolyMap::set_tol_inverse) reporting its error for
    /// `class`, the class of the Mapping holding this PolyMap.
    pub(crate) fn set_tol_inverse_as(&mut self, class: &str, v: f64) -> AstResult<()> {
        // polymap.c SetTolInverse refuses a value that is not positive and
        // finite.
        if !v.is_finite() || v <= 0.0 {
            return Err(AstError::new(
                ErrorCode::Attin,
                format!(
                    "astSetTolInverse({class}): Invalid value {} supplied for TolInverse (must \
                     be positive and finite).",
                    crate::serial::native_write::format_double_g(v, 6)
                ),
            ));
        }
        // `TolInverse` changes what the iterative inverse computes
        // (polymap.c:6420-6422).
        // C compares the raw value, AST__BAD while unset (polymap.c:6467).
        if v != self.tol_inverse.unwrap_or(BAD_VALUE) {
            self.simplified.clear();
        }
        self.tol_inverse = Some(v);
        Ok(())
    }

    /// Whether [`tol_inverse`](PolyMap::tol_inverse) is set.
    pub fn test_tol_inverse(&self) -> bool {
        // polymap.c TestTolInverse.
        self.tol_inverse.is_some()
    }

    /// Clear [`tol_inverse`](PolyMap::tol_inverse), so that it reads as the
    /// default 1e-6.
    ///
    /// This also clears the record that the PolyMap has been simplified.
    pub fn clear_tol_inverse(&mut self) {
        // polymap.c ClearTolInverse, which also discards both simplified
        // records.
        self.simplified.clear();
        self.tol_inverse = None;
    }

    /// Return a reference to the forward polynomial terms of the original,
    /// uninverted PolyMap, in the order they were given.
    /// [`coeffs`](PolyMap::coeffs) gives them relative to the PolyMap as it
    /// stands.
    pub fn forward_terms(&self) -> &[PolyTerm] {
        &self.forward
    }

    /// Return a reference to the inverse polynomial terms of the original,
    /// uninverted PolyMap, if defined, in the order they were given.
    pub fn inverse_terms(&self) -> Option<&[PolyTerm]> {
        self.inverse.as_deref()
    }

    /// The coefficients of the forward (`forward` true) or inverse
    /// transformation of this PolyMap, in the form [`new`](PolyMap::new)
    /// takes them.
    ///
    /// The transformation is that of the PolyMap as it stands, so the
    /// forward coefficients of an inverted PolyMap are the inverse
    /// coefficients it was created with.
    /// The terms are grouped by the output each defines, in output order, and
    /// within each output in the order they were given.
    /// The result is empty when the transformation has no defining
    /// polynomials, such as an iterative inverse.
    #[doc(alias = "astPolyCoeffs")]
    pub fn coeffs(&self, forward: bool) -> Vec<PolyTerm> {
        let (terms, by_output) = if forward != self.inverted {
            (Some(&self.forward), Some(&self.forward_by_output))
        } else {
            (self.inverse.as_ref(), self.inverse_by_output.as_ref())
        };
        match (terms, by_output) {
            (Some(terms), Some(by_output)) => by_output
                .iter()
                .flatten()
                .map(|&i| terms[i].clone())
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Whether the original (uninverted) forward transformation is
    /// defined, i.e. forward coefficients were supplied. Mirrors C
    /// `GetTranForward` (polymap.c:2222).
    pub(crate) fn forward_defined(&self) -> bool {
        self.forward_defined
    }

    /// The coefficient tables of the original forward (`forward`) or inverse
    /// transformation, if it has coefficients.
    pub(crate) fn term_tables(&self, forward: bool) -> Option<TermTables<'_>> {
        if forward {
            Some(TermTables {
                terms: &self.forward,
                by_output: &self.forward_by_output,
                max_pows: &self.forward_max_pows,
            })
        } else {
            Some(TermTables {
                terms: self.inverse.as_deref()?,
                by_output: self.inverse_by_output.as_deref()?,
                max_pows: &self.inverse_max_pows,
            })
        }
    }

    /// Whether the original (uninverted) inverse transformation is
    /// defined: inverse coefficients were supplied or the iterative
    /// inverse is enabled. Mirrors C `GetTranInverse` (polymap.c:2285).
    fn inverse_defined(&self) -> bool {
        self.inverse.as_ref().is_some_and(|v| !v.is_empty()) || self.iter_inverse()
    }

    /// Fit a PolyMap inverse or forward transformation.
    ///
    /// Returns a copy of this PolyMap in which one transformation has been
    /// replaced by a new polynomial transformation, whose coefficients are
    /// estimated by sampling the other transformation and making a least
    /// squares polynomial fit in the opposite direction.
    /// Only PolyMaps with one input and one output, or two inputs and two
    /// outputs, can be used.
    ///
    /// Write `X` for the inputs of the PolyMap and `Y` for its outputs, so
    /// that the forward transformation is `Y = P_f(X)` and the inverse is
    /// `X = P_i(Y)`.
    /// With `forward` false (the more usual case) a new inverse is created:
    /// the forward transformation, which must have coefficients, is used to
    /// find `Y` at a regular grid of points `X` covering the rectangle
    /// `lbnd`..`ubnd` of the input space, and `P_i` is chosen to minimize the
    /// sum of the squared residuals between the sampled `X` and `P_i(Y)`.
    /// With `forward` true a new forward transformation is created the same
    /// way, sampling the inverse transformation over a rectangle of the
    /// output space.
    /// The transformations are those of the PolyMap as it stands, after any
    /// inversion.
    ///
    /// The fit is repeated with increasing polynomial order, starting with
    /// linear, until the RMS residual is below `acc` or the order reaches
    /// `maxorder`.
    /// If even the maximum-order fit misses `acc`, it is returned as long as
    /// its residual is below `maxacc`; otherwise the result is `Ok(None)`.
    /// `acc` and `maxacc` are distances in the space the new transformation
    /// transforms into (the input space when `forward` is false).
    ///
    /// `maxorder` is one more than the maximum power of either input, so 3
    /// gives a quadratic; a value below 2 is treated as 2.
    /// Cross terms with a total power of `maxorder` or more are not included,
    /// so each fitted polynomial has at most `maxorder * (maxorder + 1) / 2`
    /// terms.
    ///
    /// [`iter_inverse`](PolyMap::iter_inverse) is always cleared in the
    /// returned PolyMap, so that it uses the new fit by default rather than
    /// an iterative inverse.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Badni` if the PolyMap does not have one input and one
    ///   output, or two of each.
    /// - `ErrorCode::Nodef` if the transformation to be sampled has no
    ///   coefficients (an iterative inverse cannot be sampled), if `lbnd` or
    ///   `ubnd` does not have one value per axis, or if an upper bound is not
    ///   greater than its lower bound.
    #[doc(alias = "astPolyTran")]
    pub fn poly_tran(
        &self,
        forward: bool,
        acc: f64,
        maxacc: f64,
        maxorder: usize,
        lbnd: &[f64],
        ubnd: &[f64],
    ) -> AstResult<Option<PolyMap>> {
        // C copies the PolyMap and replaces a transformation of the copy.
        // The copy's simplified record no longer applies once that is done
        // (C `astClearIsSimple( result )`, polymap.c:5030).
        let mut result = self.clone();
        result.simplified = SimplifiedRecord::default();
        let Some(new_terms) = crate::mappings::helpers::poly_tran::replace_transformation(
            &mut result,
            self,
            forward,
            acc,
            maxacc,
            maxorder,
            lbnd,
            ubnd,
        )?
        else {
            return Ok(None);
        };
        result.store_terms(forward != self.inverted, &new_terms);

        // The new fit is used in preference to any iterative inverse.
        result.clear_iter_inverse();
        Ok(Some(result))
    }

    /// polymap.c `StoreArrays`: replace the coefficients of the original
    /// forward (`forward`) or inverse transformation.
    pub(crate) fn store_terms(&mut self, forward: bool, terms: &[PolyTerm]) {
        let defined = !terms.is_empty();
        let terms = nonzero(terms);
        if forward {
            self.forward_defined = defined;
            self.forward_by_output = compute_terms_by_output(&terms, self.nout);
            self.forward_max_pows = compute_max_powers(&terms, self.nin);
            self.forward = terms;
        } else {
            self.inverse_by_output = Some(compute_terms_by_output(&terms, self.nin));
            self.inverse_max_pows = compute_max_powers(&terms, self.nout);
            self.inverse = Some(terms);
        }
        // Neither is reliable any longer (polymap.c:4110).
        self.newton.take();
        *self.lintrunc.borrow_mut() = None;
    }

    fn effective_forward(&self, forward: bool) -> bool {
        forward != self.inverted
    }

    /// Compose in series with another mapping.
    pub fn then(self, next: DynMapping) -> AstResult<CmpMap> {
        CmpMap::new(Box::new(self), next, Composition::Series)
    }

    /// Compose in parallel with another mapping.
    pub fn alongside(self, other: DynMapping) -> AstResult<CmpMap> {
        CmpMap::new(Box::new(self), other, Composition::Parallel)
    }

    // ------------------------------------------------------------------
    // Newton-Raphson iterative inverse helpers
    // ------------------------------------------------------------------

    /// The linear truncation of this PolyMap's transformation, as polymap.c
    /// `LinearGuess` builds it: a MatrixMap of the linear coefficients
    /// followed by a ShiftMap of the constant ones, from the forward
    /// coefficients, or from the inverse ones (and then inverted) when there
    /// are no forward ones. A later coefficient for the same input replaces
    /// an earlier one rather than adding to it, as C assigns them. A row
    /// with no linear coefficient gets 1.0 on the diagonal so that the
    /// matrix can be inverted, and a matrix that still cannot be inverted
    /// is replaced by a UnitMap.
    pub(crate) fn linear_guess(&self) -> AstResult<DynMapping> {
        let (terms, by_output, nin, nout, inverse) = if self.forward_defined {
            (
                &self.forward,
                &self.forward_by_output,
                self.nin,
                self.nout,
                false,
            )
        } else {
            match (self.inverse.as_ref(), self.inverse_by_output.as_ref()) {
                (Some(terms), Some(by_output)) => (terms, by_output, self.nout, self.nin, true),
                _ => (
                    &self.forward,
                    &self.forward_by_output,
                    self.nin,
                    self.nout,
                    false,
                ),
            }
        };
        let mut matrix = ndarray::Array2::<f64>::zeros((nout, nin));
        let mut vector = vec![0.0; nout];
        for (iout, indices) in by_output.iter().enumerate() {
            for &ico in indices {
                let term = &terms[ico];
                // 0: constant, 1: linear in input `jin`, 2: anything else.
                let mut flag = 0;
                let mut jin = 0;
                for (iin, &pow) in term.powers.iter().enumerate() {
                    if pow != 0 {
                        if pow != 1 || flag == 1 {
                            flag = 2;
                            break;
                        }
                        flag = 1;
                        jin = iin;
                    }
                }
                match flag {
                    0 => vector[iout] = term.coeff,
                    1 => matrix[[iout, jin]] = term.coeff,
                    _ => {}
                }
            }
        }
        for iout in 0..nout {
            if (0..nin).all(|iin| matrix[[iout, iin]] == 0.0) {
                matrix[[iout, iout]] = 1.0;
            }
        }
        let mm = MatrixMap::new(matrix)?;
        let mm: DynMapping = if mm.has_inverse() {
            Box::new(mm)
        } else {
            Box::new(UnitMap::new(nin)?)
        };
        let mut result: DynMapping = Box::new(CmpMap::new(
            mm,
            Box::new(ShiftMap::new(vector)?),
            Composition::Series,
        )?);
        if inverse {
            result.invert();
        }
        Ok(result)
    }

    /// The iterative inverse, transcribing polymap.c `Transform` with
    /// IterInverse set. The initial guess is the inverse of
    /// [`PolyMap::linear_guess`]. Each Newton-Raphson iteration transforms
    /// the current guesses with the forward transformation and its derivatives,
    /// and solves the Jacobian equation for each point not yet converged
    /// in [`newton_step`]. Each result C gets from `astTransform` has its NaN
    /// values replaced by bad ones, as `astTransform` does, and so does the
    /// final one, under [`Checked`].
    ///
    /// Under [`Propagate`] a bad target, a guess that cannot be transformed and
    /// a point that cannot be solved are NaN throughout, so nothing is replaced.
    ///
    /// `target` holds the outputs whose inputs are stored in `result`.
    fn newton_raphson_inverse<R: BadRule>(
        &self,
        target: Points<'_>,
        result: &mut PointsMut<'_>,
        space: &mut InverseSpace,
    ) -> AstResult<()> {
        let npoint = target.npoint();
        let ncoord = self.nin; // nin == nout for iterative inverse
        debug_assert_eq!(self.nin, self.nout);

        let newton = self
            .newton
            .get_or_init(|| with_derivatives(&self.forward, self.nin));

        if self.lintrunc.borrow().is_none() {
            *self.lintrunc.borrow_mut() = Some(self.linear_guess()?);
        }
        R::transform(
            self.lintrunc.borrow().as_deref().expect("built above"),
            target.clone(),
            false,
            result.reborrow(),
        )?;
        if R::CHECKS {
            super::nan_to_bad(self, self.inverted, npoint, result);
        }

        let maxiter = self.niter_inverse();
        let maxerr = self.tol_inverse() * self.tol_inverse();
        // The outputs at the current guesses, which become their offsets from
        // the targets, and then the derivatives, an output at a time.
        let mut values = values_of(&mut space.values, npoint, ncoord * (ncoord + 1));
        let flags = clear(&mut space.flags, npoint);
        let mut nconv = 0;

        let mut iter = 0;
        while iter < maxiter && nconv < npoint {
            iter += 1;
            poly_transform(
                self,
                true,
                &newton.tables(),
                &result.as_points(),
                &mut values,
                R::BAD,
            );
            for ic in 0..ncoord {
                let t = target.axis(ic);
                for (w, &t) in values.axis_mut(ic).iter_mut().zip(t) {
                    *w = if R::CHECKS && ((t == BAD_VALUE) | (*w == BAD_VALUE)) {
                        R::BAD
                    } else {
                        t - *w
                    };
                }
            }

            // A constant number of axes lets the compiler unroll the loops
            // over them.
            let values = values.as_points();
            let (offsets, slopes) = values.axis_slices().split_at(ncoord);
            let guesses = result.axis_list_mut();
            nconv += match ncoord {
                1 => newton_step::<R>(1, slopes, offsets, guesses, maxerr, flags),
                2 => newton_step::<R>(2, slopes, offsets, guesses, maxerr, flags),
                3 => newton_step::<R>(3, slopes, offsets, guesses, maxerr, flags),
                n => newton_step::<R>(n, slopes, offsets, guesses, maxerr, flags),
            };
        }
        if R::CHECKS {
            super::nan_to_bad(self, self.inverted, npoint, result);
        }
        Ok(())
    }

    /// Combine coefficients that refer to the same combination of input powers,
    /// forward then inverse (`polymap.c:3644-3765`). `None` when neither
    /// direction changed, which is C leaving `result` at -1 for this half.
    ///
    /// Basis-independent: two terms over the same powers add whether those
    /// powers index monomials or Chebyshev polynomials, which is why
    /// `ChebyMap::map_merge` calls this and not the linear half.
    pub(crate) fn consolidated_terms(&self) -> Option<(Vec<PolyTerm>, Option<Vec<PolyTerm>>)> {
        // Two constant terms for one output become one constant term. C does
        // the forward transformation and then the inverse (`polymap.c:3650`,
        // `for( check_fwd = 0; check_fwd < 2; check_fwd++ )`), so both
        // directions are consolidated here too. Doing only one leaves a SIP
        // inverse polynomial holding its identity term and its linear
        // correction as two separate coefficients, which the SIP extractor then
        // reads one of.
        let consolidate = |terms: &[PolyTerm]| -> Vec<PolyTerm> {
            let mut out: Vec<PolyTerm> = Vec::new();
            for term in terms {
                if let Some(existing) = out
                    .iter_mut()
                    .find(|t| t.out_axis == term.out_axis && t.powers == term.powers)
                {
                    existing.coeff += term.coeff;
                } else {
                    out.push(term.clone());
                }
            }
            // Remove zero-coefficient terms. C uses an exact `!= 0.0` test when
            // shuffling merged coefficients (`polymap.c:3724`), so mirror it
            // rather than a threshold — a legitimately tiny coefficient
            // survives in C.
            out.retain(|t| t.coeff != 0.0);
            out
        };

        let consolidated = consolidate(&self.forward);
        let consolidated_inv = self.inverse.as_deref().map(consolidate);

        // C's `mod` flag (`polymap.c:3649`, set at `:3746`, read at `:3754`). A
        // structural fingerprint of the forward terms is not enough, because
        // consolidating the *inverse* coefficients leaves the forward
        // transformation, and so the fingerprint, untouched.
        let inv_changed = match (self.inverse.as_deref(), consolidated_inv.as_ref()) {
            (Some(orig), Some(new)) => new.len() != orig.len(),
            _ => false,
        };
        if consolidated.len() == self.forward.len() && !inv_changed {
            return None;
        }

        Some((consolidated, consolidated_inv))
    }

    /// C's linear half (`polymap.c:3767-3918`): a polynomial whose every
    /// remaining term is constant or first-order is rebuilt out of a
    /// `MatrixMap` and a `ShiftMap`. Returns the replacement, or `None` when the
    /// polynomial is not linear.
    ///
    /// `terms` are the coefficients the reduction reads, which is C's `pmap0`
    /// after the consolidation half has had its say.
    ///
    /// `norm` is the per-input scale and offset applied to an input *before* the
    /// coefficients are used, or `None` where the coefficients apply to the
    /// input itself. A PolyMap has no normalization; a ChebyMap's coefficients
    /// are those of a Chebyshev series in `z = scale*x + offset`, which maps its
    /// bounding box onto `[-1,1]` (`polymap.c:3778-3784`, `:3787-3793`).
    pub(crate) fn linear_replacement(
        &self,
        terms: &[PolyTerm],
        norm: Option<(&[f64], &[f64])>,
    ) -> Option<DynMapping> {
        // A term is constant if the sum of its powers is 0, linear if the sum is
        // 1 with exactly one power equal to 1. C tests only the constructed
        // forward transformation, and its own guard is that the forward
        // coefficients exist and the coordinate counts match (`polymap.c:3785`,
        // `if( pmap0->ncoeff_f && nout == nin )`). An empty consolidated set is
        // therefore still linear: a forward transformation whose coefficients all
        // cancel is the zero matrix, which is what C builds from its
        // zero-initialized workspace.
        let nin = self.nin;
        let nout = self.nout;
        let is_linear = self.forward_defined()
            && nin == nout
            && terms.iter().all(|t| {
                let power_sum: usize = t.powers.iter().sum();
                power_sum <= 1 && t.powers.iter().all(|&p| p <= 1)
            });
        if !is_linear {
            return None;
        }

        // C accumulates into a zero-initialized offset vector and coefficient
        // matrix (`polymap.c:3858-3877`): a term with no input powers adds to an
        // offset, and a term with a single unit power adds to a matrix element.
        // Under a normalization a term `c*z_j` contributes `c*scale_j` to the
        // matrix and `c*offset_j` to the constant term, so an output can collect
        // a constant contribution from each of its linear terms as well as from
        // its own constant term — which is why both arrays accumulate.
        let mut offsets = vec![0.0; nout];
        let mut matrix = vec![0.0; nout * nin];

        for term in terms {
            let out_idx = term.out_axis - 1;
            let power_sum: usize = term.powers.iter().sum();
            if power_sum == 0 {
                offsets[out_idx] += term.coeff;
            } else {
                let in_idx = term.powers.iter().position(|&p| p == 1).unwrap();
                match norm {
                    Some((scale, offset)) => {
                        matrix[out_idx * nin + in_idx] += term.coeff * scale[in_idx];
                        offsets[out_idx] += term.coeff * offset[in_idx];
                    }
                    None => matrix[out_idx * nin + in_idx] += term.coeff,
                }
            }
        }

        // C builds the MatrixMap and the ShiftMap, composes them in series and
        // hands the pair to `astSimplify` (`polymap.c:3890-3894`), so whatever
        // shape the linear transformation reduces to is the simplifier's answer
        // rather than a shape decided here. The simplification is also what
        // leaves `IsSimp` on the replacement.
        let m = ndarray::Array2::from_shape_vec((nout, nin), matrix).ok()?;
        let mm = MatrixMap::new(m).ok()?;
        let sm = ShiftMap::within_limit(offsets);
        let cm = CmpMap::new(Box::new(mm), Box::new(sm), Composition::Series).ok()?;
        let cm: &dyn Mapping = &cm;
        cm.simplify().ok()
    }

    /// The two "replace with simpler" steps C runs at the head of
    /// `polymap.c::MapMerge` (`polymap.c:3626-3918`), before it looks at any
    /// neighbor: coefficients over the same combination of input powers are
    /// combined, and a PolyMap whose remaining terms are all constant or
    /// first-order is rebuilt out of a `MatrixMap` and a `ShiftMap`.
    ///
    /// Returns the replacement, or `None` when neither transformation changed.
    ///
    /// Everything here reads the transformation as *constructed*: C uses
    /// `coeff_f` / `coeff_i` directly and takes the coordinate counts from
    /// before any inversion (`polymap.c:3630-3638`, `:3785`), so the stored
    /// `Invert` flag selects nothing and the caller keeps the list entry's
    /// direction flag rather than folding it in.
    fn replace_with_simpler(&self) -> Option<DynMapping> {
        // C's consolidation half. When it changes nothing the linear test below
        // runs on the terms as stored, which is C reading `pmap0` when its
        // `mod` flag is clear (`polymap.c:3754-3765`).
        let consolidation = self.consolidated_terms();
        let consolidated_changed = consolidation.is_some();
        let (consolidated, consolidated_inv) = match consolidation {
            Some((fwd, inv)) => (fwd, inv),
            None => (self.forward.clone(), self.inverse.clone()),
        };

        if let Some(linear) = self.linear_replacement(&consolidated, None) {
            return Some(linear);
        }

        // The linear test failed, so the only replacement left is the
        // consolidated PolyMap — and only if the consolidation changed
        // something.
        if !consolidated_changed {
            return None;
        }

        // Build a new PolyMap with the consolidated terms. C makes a deep copy
        // of the original and edits the copy's coefficient arrays in place
        // (`polymap.c:3640-3642`), so the replacement keeps every other
        // attribute, the stored `Invert` flag included.
        let mut pm = PolyMap::new(
            self.nin,
            self.nout,
            &consolidated,
            consolidated_inv.as_deref(),
        )
        .ok()?;

        if let Some(v) = self.iter_inverse {
            pm.set_iter_inverse(v).ok()?;
        }
        pm.niter_inverse = self.niter_inverse;
        pm.tol_inverse = self.tol_inverse;
        if self.inverted {
            pm.invert();
        }

        Some(Box::new(pm))
    }
}

// ---------------------------------------------------------------------------
// Polynomial evaluation (power-table approach)
// ---------------------------------------------------------------------------

/// The class-specific parts of `astPolyTran`, which polymap.c's fitting
/// driver (`ReplaceTransformation`, `FitPoly1D`, `FitPoly2D`) calls through
/// the vtab: `FitPoly1DInit` and `FitPoly2DInit` (polymap.c:1262, :1608),
/// which ChebyMap overrides (chebymap.c:523, :668), and the coefficient
/// counts and `StoreArrays` the driver reads and writes.
pub(crate) trait PolyFit: Mapping {
    /// C's `FitPoly1DInit`: the values each coefficient of a 1-D fit of
    /// `order` terms multiplies at each sample of `table[0]`, as
    /// `nsamp * order` values, sample by sample. `scales` holds the RMS that
    /// restores each table column, and a class that applies the input scaling
    /// itself resets `scales[0]` to 1. `forward` is the transformation being
    /// replaced.
    fn fit_poly_1d_init(
        &mut self,
        forward: bool,
        table: &[Vec<f64>],
        order: usize,
        scales: &mut [f64],
    ) -> AstResult<Vec<f64>>;

    /// C's `FitPoly2DInit`: as [`fit_poly_1d_init`](PolyFit::fit_poly_1d_init)
    /// for the two inputs `table[0]` and `table[1]`, giving the values for
    /// each.
    fn fit_poly_2d_init(
        &mut self,
        forward: bool,
        table: &[Vec<f64>],
        order: usize,
        scales: &mut [f64],
    ) -> AstResult<(Vec<f64>, Vec<f64>)>;

    /// Whether the original forward (`forward`) or inverse transformation has
    /// coefficients: C's `ncoeff_f` or `ncoeff_i` being non-zero.
    fn has_coeffs(&self, forward: bool) -> bool;
}

/// polymap.c `FitPoly1DInit`: the powers of each sample.
pub(crate) fn power_basis(x: &[f64], order: usize) -> Vec<f64> {
    let mut xp = Vec::with_capacity(x.len() * order);
    for &x1 in x {
        let mut tv = 1.0;
        for _ in 0..order {
            xp.push(tv);
            tv *= x1;
        }
    }
    xp
}

/// The values a polynomial term multiplies its coefficient by: C's
/// `PolyPowers`, the method PolyMap's `Transform` calls once per point
/// (polymap.c:4725) and ChebyMap overrides to give Chebyshev polynomials in
/// place of powers (chebymap.c:1062).
///
/// `work` holds `stride` values for each axis in turn, of which value `p`
/// receives what stands for that input raised to power `p`, for `p` up to
/// `max_pows[axis]`; value 0 is always 1. `stride` is at least 2 and more than
/// the highest power. A value that cannot be formed, such as any power above
/// zero of a bad input, is `BAD_VALUE`. `forward` says which of the original
/// transformations the terms belong to. Returns whether every value is good,
/// which lets the caller skip the per-term checks.
pub(crate) trait PolyPowers {
    fn poly_powers(
        &self,
        work: &mut [f64],
        stride: usize,
        max_pows: &[usize],
        input: &[f64],
        forward: bool,
    ) -> bool;

    /// The values of [`poly_powers`](Self::poly_powers) for a block of
    /// points, bit for bit, except that a value that cannot be formed is NaN:
    /// arithmetic then carries it into every output that uses it and into no
    /// other, so [`poly_transform`] needs no check per term.
    // C's `astPolyPowersBlock` instead flags each point that has such a value
    // and its caller evaluates those points again one at a time.
    fn poly_powers_block(&self, block: &mut PowerBlock<'_>, forward: bool);
}

/// The points that [`PolyPowers::poly_powers_block`] forms values for, and
/// the rows it writes them to.
pub(crate) struct PowerBlock<'a> {
    /// The rows, axis by axis. The first [`power_rows`] of them are for the
    /// first axis, and row `p` of an axis stands for its input to the power
    /// `p`. The caller has filled each axis's row 0 with 1.
    rows: &'a mut [f64],
    /// The distance between the starts of successive rows.
    stride: usize,
    max_pows: &'a [usize],
    /// The whole input axes, of which the block is `start..start + len`.
    input: &'a [&'a [f64]],
    start: usize,
    len: usize,
}

/// The number of rows a [`PowerBlock`] has for an input whose highest power
/// is `max_pow`.
fn power_rows(max_pow: usize) -> usize {
    max_pow + 1
}

impl PowerBlock<'_> {
    /// Fill the rows of every input that some term uses. `first_power` fills
    /// row 1 of an axis from its input values, and `next_power` gives each
    /// value of a later row from those of row 1, of the row before it and of
    /// the row before that.
    #[inline(always)]
    pub(crate) fn fill(
        &mut self,
        first_power: impl Fn(usize, &[f64], &mut [f64]),
        next_power: impl Fn(f64, f64, f64) -> f64,
    ) {
        let (len, stride) = (self.len, self.stride);
        let mut rest = &mut *self.rows;
        for (axis, (input, &max_pow)) in self.input.iter().zip(self.max_pows).enumerate() {
            let (rows, after) = rest.split_at_mut(power_rows(max_pow) * stride);
            rest = after;
            if max_pow == 0 {
                continue;
            }
            first_power(
                axis,
                &input[self.start..][..len],
                &mut rows[stride..][..len],
            );
            for p in 2..=max_pow {
                let (done, new) = rows.split_at_mut(p * stride);
                let row = |p: usize| &done[p * stride..][..len];
                next_row(&mut new[..len], row(1), row(p - 1), row(p - 2), &next_power);
            }
        }
    }
}

/// One later row of [`PowerBlock::fill`]. A function of its own, with slices
/// of one length, tells the compiler that the rows do not overlap and end
/// together, which it needs to know to unroll the loop.
#[inline(always)]
fn next_row(
    new: &mut [f64],
    x1: &[f64],
    prev: &[f64],
    prev2: &[f64],
    next_power: impl Fn(f64, f64, f64) -> f64,
) {
    let n = new.len();
    let earlier = x1[..n].iter().zip(&prev[..n]).zip(&prev2[..n]);
    for (v, ((&x1, &prev), &prev2)) in new.iter_mut().zip(earlier) {
        *v = next_power(x1, prev, prev2);
    }
}

/// The coefficients of one of a PolyMap's original transformations, with the
/// indices of each output's terms and the highest power of each input.
pub(crate) struct TermTables<'a> {
    pub(crate) terms: &'a [PolyTerm],
    pub(crate) by_output: &'a [Vec<usize>],
    pub(crate) max_pows: &'a [usize],
}

/// Transform `pts` through polynomial terms, as PolyMap's `Transform` does
/// (polymap.c:6180-6283): the powers come from `basis`, a term with a bad
/// coefficient or a bad power makes its output bad, and every other term
/// adds to its output. An output that is bad, or NaN, is set to `bad`, which
/// is `BAD_VALUE` or, for the NaN protocol, NaN.
pub(crate) fn poly_transform<P: PolyPowers + ?Sized>(
    basis: &P,
    forward: bool,
    tables: &TermTables<'_>,
    pts: &Points<'_>,
    out: &mut PointsMut<'_>,
    bad: f64,
) {
    let pin = pts.axis_slices();
    let pout = out.axis_list_mut();
    // Below this many points the per-point loop is faster: the blocked
    // loop's buffers cost more than its vectorized arithmetic saves. Both
    // give the same results.
    const BLOCKED_MIN: usize = 8;
    if pts.npoint() >= BLOCKED_MIN {
        poly_transform_blocked(basis, forward, tables, pin, pout, pts.npoint(), bad);
        return;
    }
    // C allocates at least two values per axis, since ChebyMap stores the
    // first-degree value whatever the highest power (polymap.c:6199).
    let stride = tables.max_pows.iter().fold(1, |m, &p| m.max(p)) + 1;
    // The input values of the point and its powers. A buffer on the stack
    // holds them for most PolyMaps, since an allocation takes longer than
    // evaluating one point.
    let mut small = [0.0; 32];
    let mut large;
    let nvalue = pin.len() * (1 + stride);
    let values = if nvalue <= small.len() {
        &mut small[..nvalue]
    } else {
        large = vec![0.0; nvalue];
        &mut large[..]
    };
    let (inp, work) = values.split_at_mut(pin.len());
    let bad_coeff = tables.terms.iter().any(|t| t.coeff == BAD_VALUE);
    for i in 0..pts.npoint() {
        eval_point(
            basis, forward, tables, bad_coeff, pin, pout, work, stride, inp, i, bad,
        );
    }
}

/// One point of [`poly_transform`]: polymap.c:6180-6283 for point `i`.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn eval_point<P: PolyPowers + ?Sized>(
    basis: &P,
    forward: bool,
    tables: &TermTables<'_>,
    bad_coeff: bool,
    pin: &[&[f64]],
    pout: &mut [&mut [f64]],
    work: &mut [f64],
    stride: usize,
    inp: &mut [f64],
    i: usize,
    bad: f64,
) {
    for (v, axis) in inp.iter_mut().zip(pin) {
        *v = axis[i];
    }
    let all_good = basis.poly_powers(work, stride, tables.max_pows, inp, forward);
    if all_good && !bad_coeff {
        // No term can be bad, so this is the loop below without its checks.
        for (out_idx, term_indices) in tables.by_output.iter().enumerate() {
            let mut outval = 0.0;
            for &idx in term_indices {
                let term = &tables.terms[idx];
                outval += eval_term(term, work.chunks_exact(stride));
            }
            pout[out_idx][i] = if outval.is_nan() { bad } else { outval };
        }
        return;
    }
    for (out_idx, term_indices) in tables.by_output.iter().enumerate() {
        let mut outval = 0.0;
        'terms: for &idx in term_indices {
            let term = &tables.terms[idx];
            let mut value = term.coeff;
            if value == BAD_VALUE {
                outval = BAD_VALUE;
                break;
            }
            for (axis, &pow) in term.powers.iter().enumerate() {
                if pow > 0 {
                    let xp = work[axis * stride + pow];
                    if xp == BAD_VALUE {
                        outval = BAD_VALUE;
                        break 'terms;
                    }
                    value *= xp;
                }
            }
            outval += value;
        }
        pout[out_idx][i] = if outval == BAD_VALUE || outval.is_nan() {
            bad
        } else {
            outval
        };
    }
}

/// [`poly_transform`] over blocks of points with the point loop innermost:
/// each input's powers for the block, then each output's terms, one term at a
/// time across the block. The compiler can then vectorize across points.
///
/// Each point's arithmetic is [`eval_point`]'s in the same order: a term is
/// the coefficient times each power above zero in axis order, and the terms
/// are added to 0.0 in order. A bad coefficient is NaN here, as a bad power
/// is, so a NaN sum is one that [`eval_point`] finds to be bad or NaN, and
/// the results are identical.
// The loop order is that of C's `TransformLoopBlocked` (polymap.c). It is
// kept out of line because the per-point loop, which small point counts use,
// is about 15% slower when both are inlined into the caller.
//
// Nothing is fused, whatever the build, so every CPU gives the same bits.
#[inline(never)]
fn poly_transform_blocked<P: PolyPowers + ?Sized>(
    basis: &P,
    forward: bool,
    tables: &TermTables<'_>,
    pin: &[&[f64]],
    pout: &mut [&mut [f64]],
    npoint: usize,
    bad: f64,
) {
    #[cfg(target_arch = "x86_64")]
    if crate::vmath::x86_has_avx512() {
        // SAFETY: the CPU has all of the function's target features.
        return unsafe { poly_blocks_avx512(basis, forward, tables, pin, pout, npoint, bad) };
    }
    #[cfg(target_arch = "x86_64")]
    if crate::vmath::x86_has_avx2_fma() {
        // SAFETY: the CPU has AVX2, which is all the function's target
        // feature requires.
        return unsafe { poly_blocks_avx2(basis, forward, tables, pin, pout, npoint, bad) };
    }
    poly_blocks(basis, forward, tables, pin, pout, npoint, bad);
}

/// [`poly_blocks`] built for AVX2.
///
/// # Safety
///
/// The CPU must have AVX2.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn poly_blocks_avx2<P: PolyPowers + ?Sized>(
    basis: &P,
    forward: bool,
    tables: &TermTables<'_>,
    pin: &[&[f64]],
    pout: &mut [&mut [f64]],
    npoint: usize,
    bad: f64,
) {
    poly_blocks(basis, forward, tables, pin, pout, npoint, bad);
}

/// [`poly_blocks`] built for AVX-512.
///
/// # Safety
///
/// The CPU must have the features [`crate::vmath::x86_has_avx512`] tests for.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,avx512f,avx512dq,avx512vl")]
unsafe fn poly_blocks_avx512<P: PolyPowers + ?Sized>(
    basis: &P,
    forward: bool,
    tables: &TermTables<'_>,
    pin: &[&[f64]],
    pout: &mut [&mut [f64]],
    npoint: usize,
    bad: f64,
) {
    poly_blocks(basis, forward, tables, pin, pout, npoint, bad);
}

/// The loops of [`poly_transform_blocked`]. This and all that it calls for
/// each block are inlined, so that each of its callers holds a build of them
/// for its own target features.
#[inline(always)]
fn poly_blocks<P: PolyPowers + ?Sized>(
    basis: &P,
    forward: bool,
    tables: &TermTables<'_>,
    pin: &[&[f64]],
    pout: &mut [&mut [f64]],
    npoint: usize,
    bad: f64,
) {
    const BLOCK: usize = 256;
    let stride = BLOCK.min(npoint);
    // The first row of each axis, whose values are all 1.
    let first: Vec<usize> = tables
        .max_pows
        .iter()
        .scan(0, |next, &m| {
            let f = *next;
            *next += power_rows(m);
            Some(f)
        })
        .collect();
    let nrows: usize = tables.max_pows.iter().map(|&m| power_rows(m)).sum();
    // The rows, and after them two more for the sum and for a product. They
    // start at a multiple of 64 bytes, the size of the longest vectors and of
    // most CPUs' cache lines, so that no vector of a full block's rows is
    // split between two lines.
    const ALIGN: usize = 64;
    const SPARE: usize = ALIGN / size_of::<f64>() - 1;
    let mut buffer = vec![0.0; (nrows + 2) * stride + SPARE];
    // `align_offset` may decline to answer, which costs only speed.
    let skip = buffer.as_ptr().align_offset(ALIGN).min(SPARE);
    let (rows, work) = buffer[skip..].split_at_mut(nrows * stride);
    let (sum, term) = work.split_at_mut(stride);
    for &row in &first {
        rows[row * stride..][..stride].fill(1.0);
    }
    for start in (0..npoint).step_by(BLOCK) {
        let len = BLOCK.min(npoint - start);
        basis.poly_powers_block(
            &mut PowerBlock {
                rows: &mut *rows,
                stride,
                max_pows: tables.max_pows,
                input: pin,
                start,
                len,
            },
            forward,
        );
        for (out, term_indices) in pout.iter_mut().zip(tables.by_output) {
            // A NaN sum is what the NaN protocol stores, so there the sum is
            // formed in the output. Otherwise the output is written once, with
            // `bad` for NaN.
            let out = &mut out[start..start + len];
            let sum = &mut sum[..len];
            let acc = if bad.is_nan() { &mut *out } else { &mut *sum };
            acc.fill(0.0);
            let term_of = |idx: usize| {
                let t = &tables.terms[idx];
                let coeff = if t.coeff == BAD_VALUE {
                    f64::NAN
                } else {
                    t.coeff
                };
                let factors = first
                    .iter()
                    .zip(&t.powers)
                    .filter(|&(_, &pow)| pow > 0)
                    .map(|(&first, &pow)| &rows[(first + pow) * stride..][..len]);
                (coeff, factors)
            };
            let mut indices = term_indices.iter().copied().peekable();
            while let Some(idx) = indices.next() {
                let (c, mut f) = term_of(idx);
                // Two neighbours with one or two factors each share a pass.
                if let Some(short) = short_term(f.clone())
                    && let Some(&next) = indices.peek()
                {
                    let (d, g) = term_of(next);
                    if let Some(next_short) = short_term(g) {
                        indices.next();
                        add_pair(acc, c, short, d, next_short);
                        continue;
                    }
                }
                add_term(acc, c, &mut f, &mut term[..len]);
            }
            if !bad.is_nan() {
                for (o, &a) in out.iter_mut().zip(sum.iter()) {
                    *o = if a.is_nan() { bad } else { a };
                }
            }
        }
    }
}

/// The factors of a term that has one or two of them.
#[derive(Clone, Copy)]
enum ShortTerm<'a> {
    One(&'a [f64]),
    Two(&'a [f64], &'a [f64]),
}

/// The factors as a [`ShortTerm`], or `None` if there are none or more than
/// two.
#[inline(always)]
fn short_term<'a>(mut factors: impl Iterator<Item = &'a [f64]>) -> Option<ShortTerm<'a>> {
    let f1 = factors.next()?;
    match (factors.next(), factors.next()) {
        (None, _) => Some(ShortTerm::One(f1)),
        (Some(f2), None) => Some(ShortTerm::Two(f1, f2)),
        _ => None,
    }
}

/// Add two terms to `acc`, the one with coefficient `c` first. This gives the
/// bits of two calls of [`add_term`], but loads and stores each sum once.
#[inline(always)]
fn add_pair(acc: &mut [f64], c: f64, f: ShortTerm<'_>, d: f64, g: ShortTerm<'_>) {
    match (f, g) {
        (ShortTerm::One(f1), ShortTerm::One(g1)) => {
            for ((a, &f1), &g1) in acc.iter_mut().zip(f1).zip(g1) {
                *a = *a + c * f1 + d * g1;
            }
        }
        (ShortTerm::One(f1), ShortTerm::Two(g1, g2)) => {
            for (((a, &f1), &g1), &g2) in acc.iter_mut().zip(f1).zip(g1).zip(g2) {
                *a = *a + c * f1 + d * g1 * g2;
            }
        }
        (ShortTerm::Two(f1, f2), ShortTerm::One(g1)) => {
            for (((a, &f1), &f2), &g1) in acc.iter_mut().zip(f1).zip(f2).zip(g1) {
                *a = *a + c * f1 * f2 + d * g1;
            }
        }
        (ShortTerm::Two(f1, f2), ShortTerm::Two(g1, g2)) => {
            for ((((a, &f1), &f2), &g1), &g2) in acc.iter_mut().zip(f1).zip(f2).zip(g1).zip(g2) {
                *a = *a + c * f1 * f2 + d * g1 * g2;
            }
        }
    }
}

/// Add `coeff` times the product of `factors`, multiplied in order, to `acc`,
/// point by point. `term` is work space. Up to three factors take one pass
/// over the points.
#[inline(always)]
fn add_term<'a>(
    acc: &mut [f64],
    coeff: f64,
    factors: &mut impl Iterator<Item = &'a [f64]>,
    term: &mut [f64],
) {
    let Some(f1) = factors.next() else {
        for a in acc {
            *a += coeff;
        }
        return;
    };
    let Some(f2) = factors.next() else {
        for (a, &v1) in acc.iter_mut().zip(f1) {
            *a += coeff * v1;
        }
        return;
    };
    let Some(f3) = factors.next() else {
        for ((a, &v1), &v2) in acc.iter_mut().zip(f1).zip(f2) {
            *a += coeff * v1 * v2;
        }
        return;
    };
    let Some(mut next) = factors.next() else {
        for (((a, &v1), &v2), &v3) in acc.iter_mut().zip(f1).zip(f2).zip(f3) {
            *a += coeff * v1 * v2 * v3;
        }
        return;
    };
    for (((t, &v1), &v2), &v3) in term.iter_mut().zip(f1).zip(f2).zip(f3) {
        *t = coeff * v1 * v2 * v3;
    }
    loop {
        for (t, &v) in term.iter_mut().zip(next) {
            *t *= v;
        }
        match factors.next() {
            Some(f) => next = f,
            None => break,
        }
    }
    for (a, &t) in acc.iter_mut().zip(term.iter()) {
        *a += t;
    }
}

/// Fill `work` with the powers of each input value (polymap.c `PolyPowers`):
/// a bad input has bad powers above zero. Returns whether every power is
/// good.
pub(crate) fn monomial_powers(
    work: &mut [f64],
    stride: usize,
    max_pows: &[usize],
    input: &[f64],
) -> bool {
    let mut all_good = true;
    for (axis, pwork) in work.chunks_exact_mut(stride).enumerate() {
        pwork[0] = 1.0;
        let x = input[axis];
        let mp = max_pows[axis];
        if x == BAD_VALUE {
            pwork[1..=mp].fill(BAD_VALUE);
            all_good &= mp == 0;
        } else {
            for p in 1..=mp {
                pwork[p] = pwork[p - 1] * x;
            }
        }
    }
    all_good
}

/// [`monomial_powers`] for a block of points, a bad input's powers being NaN.
#[inline(always)]
pub(crate) fn monomial_powers_block(block: &mut PowerBlock<'_>) {
    block.fill(
        |_, x, row| {
            for (v, &x) in row.iter_mut().zip(x) {
                *v = if x == BAD_VALUE { f64::NAN } else { x };
            }
        },
        |x, prev, _| prev * x,
    );
}

impl PolyFit for PolyMap {
    fn fit_poly_1d_init(
        &mut self,
        _forward: bool,
        table: &[Vec<f64>],
        order: usize,
        _scales: &mut [f64],
    ) -> AstResult<Vec<f64>> {
        Ok(power_basis(&table[0], order))
    }

    fn fit_poly_2d_init(
        &mut self,
        _forward: bool,
        table: &[Vec<f64>],
        order: usize,
        _scales: &mut [f64],
    ) -> AstResult<(Vec<f64>, Vec<f64>)> {
        Ok((power_basis(&table[0], order), power_basis(&table[1], order)))
    }

    fn has_coeffs(&self, forward: bool) -> bool {
        if forward {
            self.forward_defined
        } else {
            self.inverse.as_ref().is_some_and(|v| !v.is_empty())
        }
    }
}

impl PolyPowers for PolyMap {
    fn poly_powers(
        &self,
        work: &mut [f64],
        stride: usize,
        max_pows: &[usize],
        input: &[f64],
        _forward: bool,
    ) -> bool {
        monomial_powers(work, stride, max_pows, input)
    }

    #[inline(always)]
    fn poly_powers_block(&self, block: &mut PowerBlock<'_>, _forward: bool) {
        monomial_powers_block(block);
    }
}

/// Fill the power table for one point's input values.
///
/// `power_table[axis][p] = input[axis]^p`, computed incrementally:
/// `table[0] = 1.0, table[1] = x, table[p] = table[p-1] * x`.
///
/// The power table must be pre-allocated with `power_table[axis].len() >= max_pows[axis] + 1`.
#[inline]
fn fill_power_table(input: &[f64], max_pows: &[usize], power_table: &mut [Vec<f64>]) {
    for (axis, table) in power_table.iter_mut().enumerate() {
        let x = input[axis];
        table[0] = 1.0;
        let mp = max_pows[axis];
        if mp >= 1 {
            table[1] = x;
            for p in 2..=mp {
                table[p] = table[p - 1] * x;
            }
        }
    }
}

/// Evaluate a single term using the powers of each input in turn.
///
/// C skips an input whose power is zero (polymap.c:6279). This multiplies by
/// its table entry, which is always exactly 1, so the product is unchanged
/// and the loop has no branch; that makes PolyMap's forward transformation
/// about a quarter faster.
#[inline]
fn eval_term<'a>(term: &PolyTerm, power_table: impl Iterator<Item = &'a [f64]>) -> f64 {
    let mut prod = term.coeff;
    for (table, &pow) in power_table.zip(&term.powers) {
        prod *= table[pow];
    }
    prod
}

/// Evaluate polynomial terms for a single input point using power-table lookup.
///
/// `terms` are the polynomial terms, `n_in` is the number of input axes,
/// `n_out` is the number of output axes, and `input` is the input point
/// (length `n_in`).
///
/// Returns a vector of `n_out` output values.
fn eval_poly(terms: &[PolyTerm], n_in: usize, n_out: usize, input: &[f64]) -> Vec<f64> {
    debug_assert_eq!(input.len(), n_in);

    // Compute max powers on the fly for standalone calls.
    let max_pows = compute_max_powers(terms, n_in);
    let mut power_table: Vec<Vec<f64>> = max_pows.iter().map(|&m| vec![0.0; m + 1]).collect();
    fill_power_table(input, &max_pows, &mut power_table);

    let mut output = vec![0.0; n_out];
    for term in terms {
        output[term.out_axis - 1] += eval_term(term, power_table.iter().map(Vec::as_slice));
    }
    output
}

/// Evaluate polynomial terms for ALL points in a PointSet using power-table
/// lookup.
///
/// The power table is allocated once and reused for every point. For each
/// point, powers are computed incrementally (`x^p = x^(p-1) * x`), then
/// all terms are evaluated via table lookup — avoiding redundant `powi()`
/// calls across terms that share the same input axis powers.
///
/// Points whose corresponding `skip` entry is true are left unchanged in
/// the output.
#[allow(dead_code)]
fn eval_poly_into(
    terms: &[PolyTerm],
    n_in: usize,
    n_out: usize,
    input: &PointSet,
    output: &mut PointSet,
    skip: &[bool],
) {
    let npoint = input.npoint();
    debug_assert_eq!(output.npoint(), npoint);
    debug_assert_eq!(input.ncoord(), n_in);
    debug_assert_eq!(output.ncoord(), n_out);
    debug_assert_eq!(skip.len(), npoint);

    // Pre-compute max powers and term grouping.
    let max_pows = compute_max_powers(terms, n_in);
    let terms_by_output = compute_terms_by_output(terms, n_out);

    // Allocate power table once, reuse for each point.
    let mut power_table: Vec<Vec<f64>> = max_pows.iter().map(|&m| vec![0.0; m + 1]).collect();

    #[allow(clippy::needless_range_loop)]
    for ip in 0..npoint {
        if skip[ip] {
            continue;
        }
        let inp = input.point(ip);
        fill_power_table(&inp, &max_pows, &mut power_table);

        let mut outp = output.point_mut(ip);
        for (out_idx, term_indices) in terms_by_output.iter().enumerate() {
            let mut sum = 0.0;
            for &idx in term_indices {
                sum += eval_term(&terms[idx], power_table.iter().map(Vec::as_slice));
            }
            outp[out_idx] = sum;
        }
    }
}

/// The ranges of points that an iterative inverse solves for in turn, so that
/// the arrays each iteration works on stay in the last level of cache. A
/// point's result does not depend on the others in its batch.
// The size is not a power of two, since arrays of such a length can start at
// addresses that compete for the same lines of a cache.
pub(crate) fn inverse_batches(npoint: usize) -> impl Iterator<Item = std::ops::Range<usize>> {
    const BATCH: usize = 12_000;
    (0..npoint)
        .step_by(BATCH)
        .map(move |start| start..npoint.min(start + BATCH))
}

/// Work space of an iterative inverse, which every batch of points uses. An
/// allocation of this size for each batch can cost more than batches save, if
/// the allocator returns the memory to the system in between.
#[derive(Default)]
pub(crate) struct InverseSpace {
    /// The outputs at the current guesses, and their derivatives.
    pub(crate) values: Vec<f64>,
    /// Whether each point is resolved.
    pub(crate) flags: Vec<bool>,
}

/// `ncoord` axes of `npoint` values each in `space`, which grows if it is too
/// small. The values are those of its last use.
pub(crate) fn values_of(space: &mut Vec<f64>, npoint: usize, ncoord: usize) -> PointsMut<'_> {
    let axes = grow(space, npoint * ncoord).chunks_exact_mut(npoint.max(1));
    PointsMut::from_parts(axes.collect(), npoint)
}

/// The first `len` elements of `space`, which grows if it is too small. They
/// are those of its last use.
pub(crate) fn grow<T: Copy + Default>(space: &mut Vec<T>, len: usize) -> &mut [T] {
    if space.len() < len {
        space.resize(len, T::default());
    }
    &mut space[..len]
}

/// [`grow`], with every element set to its default.
pub(crate) fn clear<T: Copy + Default>(space: &mut Vec<T>, len: usize) -> &mut [T] {
    let space = grow(space, len);
    space.fill(T::default());
    space
}

/// Take one Newton-Raphson step at each point not yet flagged as resolved,
/// flag each point that it resolves, and return the number of those.
///
/// `n` is the number of axes. `slopes` holds the derivative of each output
/// with respect to each input, an output at a time, `offsets` the distance of
/// each output from its target, and `guesses` the current inputs. A singular
/// Jacobian, or a bad value in it or in the offset, makes the point bad. A
/// point has converged when `|dx|^2 <= maxerr |x|^2`.
#[inline(always)]
fn newton_step<R: BadRule>(
    n: usize,
    slopes: &[&[f64]],
    offsets: &[&[f64]],
    guesses: &mut [&mut [f64]],
    maxerr: f64,
    flags: &mut [bool],
) -> usize {
    let slopes = &slopes[..n * n];
    let offsets = &offsets[..n];
    let guesses = &mut guesses[..n];
    let mut mat = vec![0.0; n * n];
    let mut vec = vec![0.0; n];
    let (mat, vec) = (&mut mat[..n * n], &mut vec[..n]);
    let mut resolved = 0;
    for (ip, flag) in flags.iter_mut().enumerate() {
        if *flag {
            continue;
        }
        let mut good = true;
        for (m, slope) in mat.iter_mut().zip(slopes) {
            *m = slope[ip];
            good &= !R::is_bad(*m);
        }
        for (v, offset) in vec.iter_mut().zip(offsets) {
            *v = offset[ip];
            good &= !R::is_bad(*v);
        }
        if !(good && mtr_solve_vec(n, mat, vec)) {
            for guess in &mut *guesses {
                guess[ip] = R::BAD;
            }
            *flag = true;
            resolved += 1;
            continue;
        }
        let mut vlensq = 0.0;
        let mut xlensq = 0.0;
        for (guess, &v) in guesses.iter_mut().zip(&*vec) {
            let xx = guess[ip] + v;
            guess[ip] = xx;
            xlensq += xx * xx;
            vlensq += v * v;
        }
        if vlensq <= maxerr * xlensq {
            *flag = true;
            resolved += 1;
        }
    }
    resolved
}

/// The terms of a polynomial and the indices that evaluate them.
#[derive(Debug, Clone)]
struct IndexedTerms {
    terms: Vec<PolyTerm>,
    by_output: Vec<Vec<usize>>,
    max_pows: Vec<usize>,
}

impl IndexedTerms {
    fn tables(&self) -> TermTables<'_> {
        TermTables {
            terms: &self.terms,
            by_output: &self.by_output,
            max_pows: &self.max_pows,
        }
    }
}

/// The polynomial with the terms `forward`, which has as many outputs as its
/// `ncoord` inputs, and its derivatives, as one polynomial: the outputs of the
/// first, then for each of them its derivative with respect to each input.
///
/// An output that does not depend on an input has no terms for that
/// derivative, which is then zero.
// C holds the derivatives as a PolyMap for each input (polymap.c
// `GetJacobian`) and transforms the guesses with each, which forms the same
// powers every time. A derivative has no power above the polynomial's own, so
// evaluating them together forms the powers once.
fn with_derivatives(forward: &[PolyTerm], ncoord: usize) -> IndexedTerms {
    let mut terms = forward.to_vec();
    for axis in 0..ncoord {
        for term in forward.iter().filter(|term| term.powers[axis] > 0) {
            let mut powers = term.powers.clone();
            powers[axis] -= 1;
            terms.push(PolyTerm {
                coeff: term.coeff * (term.powers[axis] as f64),
                powers,
                out_axis: ncoord * term.out_axis + axis + 1,
            });
        }
    }
    IndexedTerms {
        by_output: compute_terms_by_output(&terms, ncoord * (ncoord + 1)),
        max_pows: compute_max_powers(&terms, ncoord),
        terms,
    }
}

// ---------------------------------------------------------------------------
// Levenberg-Marquardt iterative inverse (legacy, kept for reference)
// ---------------------------------------------------------------------------

/// Problem struct for the LM solver. Solves: find `x` such that
/// `forward(x) = target`.
#[allow(dead_code)]
struct PolyInverseProblem<'a> {
    /// Current parameter estimate (the unknown input coordinates).
    params: DVector<f64>,
    /// The target output we want to invert.
    target: &'a [f64],
    /// Forward polynomial terms.
    terms: &'a [PolyTerm],
    /// Number of input axes.
    nin: usize,
    /// Number of output axes.
    nout: usize,
}

impl<'a> LeastSquaresProblem<f64, Dyn, Dyn> for PolyInverseProblem<'a> {
    type ParameterStorage = VecStorage<f64, Dyn, nalgebra::U1>;
    type ResidualStorage = VecStorage<f64, Dyn, nalgebra::U1>;
    type JacobianStorage = VecStorage<f64, Dyn, Dyn>;

    fn set_params(&mut self, p: &OVector<f64, Dyn>) {
        self.params.copy_from(p);
    }

    fn params(&self) -> OVector<f64, Dyn> {
        self.params.clone()
    }

    fn residuals(&self) -> Option<OVector<f64, Dyn>> {
        let x: Vec<f64> = self.params.iter().copied().collect();
        let fwd = eval_poly(self.terms, self.nin, self.nout, &x);
        let mut residuals = DVector::zeros(self.nout);
        for i in 0..self.nout {
            residuals[i] = fwd[i] - self.target[i];
        }
        Some(residuals)
    }

    fn jacobian(&self) -> Option<OMatrix<f64, Dyn, Dyn>> {
        let x: Vec<f64> = self.params.iter().copied().collect();
        let mut jac = DMatrix::zeros(self.nout, self.nin);

        // For each term, compute d(term)/d(x_j) for each input axis j,
        // and add to the appropriate row (output axis).
        for term in self.terms {
            let out_idx = term.out_axis - 1;
            for j in 0..self.nin {
                if term.powers[j] == 0 {
                    // Derivative with respect to x_j is zero if power is 0.
                    continue;
                }
                // d(term)/d(x_j) = coeff * powers[j] * x_j^(powers[j]-1)
                //                   * product(x_k^powers[k] for k != j)
                let mut deriv = term.coeff * (term.powers[j] as f64);
                for (k, (&xk, &pk)) in x.iter().zip(term.powers.iter()).enumerate() {
                    if k == j {
                        deriv *= crate::math::powi(xk, pk as i32 - 1);
                    } else {
                        deriv *= crate::math::powi(xk, pk as i32);
                    }
                }
                jac[(out_idx, j)] += deriv;
            }
        }
        Some(jac)
    }
}

/// Attempt to invert a single point using Levenberg-Marquardt.
#[allow(dead_code)]
fn lm_inverse(
    terms: &[PolyTerm],
    nin: usize,
    nout: usize,
    target: &[f64],
    niter: usize,
    tol: f64,
) -> Vec<f64> {
    // Initial guess: use target values, padded or truncated.
    let mut x0 = DVector::zeros(nin);
    for i in 0..nin {
        if i < nout {
            x0[i] = target[i];
        }
    }

    let problem = PolyInverseProblem {
        params: x0,
        target,
        terms,
        nin,
        nout,
    };

    let (result, report) = LevenbergMarquardt::new()
        .with_patience(niter)
        .minimize(problem);

    // Check convergence: if the residual norm is small enough, return.
    if report.termination.was_successful() || crate::math::sqrt(report.objective_function) < tol {
        let solution: Vec<f64> = result.params.iter().copied().collect();
        // Final check: compute residual norm.
        let fwd = eval_poly(terms, nin, nout, &solution);
        let residual_sq: f64 = fwd
            .iter()
            .zip(target.iter())
            .map(|(f, t)| crate::math::powi(f - t, 2))
            .sum();
        if crate::math::sqrt(residual_sq) < tol {
            return solution;
        }
    }

    vec![BAD_VALUE; nin]
}

// ---------------------------------------------------------------------------
// Mapping trait
// ---------------------------------------------------------------------------

impl PolyMap {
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

        if fwd {
            if let Some(tables) = self.term_tables(true) {
                poly_transform(self, true, &tables, &pts, &mut out, R::BAD);
            }
        } else if self.iter_inverse() {
            // The iterative inverse takes priority over any supplied inverse
            // coefficients (polymap.c:6092), which are typically only an
            // approximation of the true inverse (the FITS-SIP convention).
            let mut space = InverseSpace::default();
            for batch in inverse_batches(pts.npoint()) {
                let mut result = out.points_mut(batch.clone());
                self.newton_raphson_inverse::<R>(pts.points(batch), &mut result, &mut space)?;
            }
        } else if let Some(tables) = self.term_tables(false) {
            poly_transform(self, false, &tables, &pts, &mut out, R::BAD);
        } else {
            unreachable!("validate_transform_into refuses an undefined inverse")
        }
        Ok(())
    }
}

impl Mapping for PolyMap {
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
        if self.inverted { self.nout } else { self.nin }
    }

    fn nout(&self) -> usize {
        if self.inverted { self.nin } else { self.nout }
    }

    fn is_inverted(&self) -> bool {
        self.inverted
    }

    fn invert_orientation(&mut self) {
        self.inverted = !self.inverted;
    }

    fn transform(&self, pts: &PointSet, forward: bool) -> AstResult<PointSet> {
        crate::mappings::validate_transform(self, pts, forward, None)?;
        let n_out = if self.effective_forward(forward) {
            self.nout
        } else {
            self.nin
        };
        let mut out = PointSet::zeros(pts.npoint(), n_out);
        self.transform_into(pts.as_points(), forward, out.as_points_mut())?;
        Ok(out)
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
        // C's two replace-with-simpler steps, "without reference to the
        // neighboring Mappings in the list" (`polymap.c:3626-3918`), taken
        // before any neighbor is considered. See
        // [`PolyMap::replace_with_simpler`].
        //
        // C works from the transformation as *constructed*, before any
        // inversion, and leaves `invert_list` untouched
        // (`polymap.c:3899-3902`) — so the replacement inherits the entry's
        // applied direction rather than absorbing it.
        if let Some(simp) = self.replace_with_simpler() {
            let eff_inv = ctx.entry(where_).1;
            ctx.set_pair_single(where_, (simp, eff_inv, false));
            return Some(where_);
        }

        super::simplify::default_map_merge(ctx, where_, series)
    }

    fn rate(&self, at: &[f64], ax1: usize, ax2: usize) -> AstResult<f64> {
        crate::mappings::validate_rate(self, at, ax1, ax2)?;
        numeric_rate(self, at, ax1, ax2)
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
        // Only handle inverse cancellation: same PolyMap in opposite directions.
        if self_inv == other_inv {
            return None;
        }
        let other_poly = other.as_any().downcast_ref::<PolyMap>()?;

        // C forces the stored `Invert` flag of both PolyMaps to the direction
        // the list applies to the nominated one and then compares them with
        // `astEqual` (`polymap.c:3933-3967`). `PolyMap`'s own `Equal` rejects a
        // pair whose `Invert` flags differ (`polymap.c:824-829`), so the forcing
        // is what lets two list entries pointing in opposite directions compare
        // at all; what it then compares is each transformation as constructed.
        let mut a = self.clone();
        let mut b = other_poly.clone();
        if a.inverted != self_inv {
            a.invert();
        }
        if b.inverted != self_inv {
            b.invert();
        }
        if !a.equal(&b) {
            return None;
        }

        // Input dimension of the pair depends on which direction
        // self is being used in.
        let pair_nin = if self_inv { self.nout } else { self.nin };
        Some(Box::new(UnitMap::within_limit(pair_nin)))
    }

    fn equal(&self, other: &dyn Mapping) -> bool {
        let Some(other) = other.as_any().downcast_ref::<PolyMap>() else {
            return false;
        };
        if self.nin != other.nin || self.nout != other.nout {
            return false;
        }
        if self.inverted != other.inverted {
            return false;
        }
        // Compare forward terms.
        if self.forward.len() != other.forward.len() {
            return false;
        }
        for (a, b) in self.forward.iter().zip(&other.forward) {
            if !ast_equal(a.coeff, b.coeff) || a.powers != b.powers || a.out_axis != b.out_axis {
                return false;
            }
        }
        // Inverse transformation: C compares its own per-axis coefficient
        // counts, per-axis maximum powers, coefficient values and power
        // patterns (`polymap.c:772-822`), each array indexed by the axis count
        // it was allocated with. A term list carries all four, so the inverse
        // terms compare exactly as the forward ones do.
        match (&self.inverse, &other.inverse) {
            (Some(a), Some(b)) => {
                if a.len() != b.len() {
                    return false;
                }
                a.iter().zip(b).all(|(x, y)| {
                    ast_equal(x.coeff, y.coeff) && x.powers == y.powers && x.out_axis == y.out_axis
                })
            }
            (None, None) => true,
            _ => false,
        }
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

    fn has_forward(&self) -> bool {
        if self.inverted {
            self.inverse_defined()
        } else {
            self.forward_defined()
        }
    }

    fn has_inverse(&self) -> bool {
        if self.inverted {
            self.forward_defined()
        } else {
            self.inverse_defined()
        }
    }

    fn clone_box(&self) -> DynMapping {
        Box::new(self.clone())
    }
}

// ---------------------------------------------------------------------------
// Serializable
// ---------------------------------------------------------------------------

impl Serializable for PolyMap {
    fn class_name(&self) -> &'static str {
        "PolyMap"
    }

    fn to_node(&self) -> AstResult<Node> {
        let mut node = Node::new(self.class_name());
        node.class_comment = Some("Polynomial transformation".to_string());
        write_mapping_base(&mut node, self)?;

        let nin = self.nin;
        let nout = self.nout;

        // Forward transformation.
        if self.forward_defined {
            // Compute max power of each input axis across all forward terms.
            let mut mxpow_f = vec![0usize; nin];
            for term in &self.forward {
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
            let mut terms_by_out: Vec<Vec<&PolyTerm>> = vec![Vec::new(); nout];
            for term in &self.forward {
                terms_by_out[term.out_axis - 1].push(term);
            }

            // Write number of coefficients per output.
            for (i, terms) in terms_by_out.iter().enumerate() {
                node.push_int(
                    &format!("NCF{}", i + 1),
                    terms.len() as i64,
                    Some(format!("No. of coeff.s for forward polynomial {}", i + 1)),
                );
            }

            // Write coefficient values, sequentially across all outputs.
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

            // Write powers, sequentially: for each output, for each term,
            // for each input axis.
            iv = 0;
            for (out_idx, terms) in terms_by_out.iter().enumerate() {
                for (term_idx, term) in terms.iter().enumerate() {
                    for (k, &p) in term.powers.iter().enumerate() {
                        iv += 1;
                        if p > 0 {
                            node.push_double(
                                &format!("PF{iv}"),
                                p as f64,
                                Some(format!(
                                    "Power of i/p {} for coeff {} of fwd poly {}",
                                    k + 1,
                                    term_idx + 1,
                                    out_idx + 1
                                )),
                            );
                        }
                    }
                }
            }
        }

        // Inverse transformation.
        if let Some(ref inv_terms) = self.inverse
            && !inv_terms.is_empty()
        {
            // Compute max power of each output axis (inverse input).
            let mut mxpow_i = vec![0usize; nout];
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

            // Group inverse terms by their output axis (which maps
            // to input axes of the PolyMap).
            let mut terms_by_out: Vec<Vec<&PolyTerm>> = vec![Vec::new(); nin];
            for term in inv_terms {
                terms_by_out[term.out_axis - 1].push(term);
            }

            // Write number of coefficients per output.
            for (i, terms) in terms_by_out.iter().enumerate() {
                node.push_int(
                    &format!("NCI{}", i + 1),
                    terms.len() as i64,
                    Some(format!("No. of coeff.s for inverse polynomial {}", i + 1)),
                );
            }

            // Write coefficient values.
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

            // Write powers.
            iv = 0;
            for (out_idx, terms) in terms_by_out.iter().enumerate() {
                for (term_idx, term) in terms.iter().enumerate() {
                    for (k, &p) in term.powers.iter().enumerate() {
                        iv += 1;
                        if p > 0 {
                            node.push_double(
                                &format!("PI{iv}"),
                                p as f64,
                                Some(format!(
                                    "Power of o/p {} for coeff {} of inv poly {}",
                                    k + 1,
                                    term_idx + 1,
                                    out_idx + 1
                                )),
                            );
                        }
                    }
                }
            }
        }

        // The iterative inverse attributes, active when set and otherwise
        // the defaults their getters give (polymap.c `Dump`).
        let v = self.iter_inverse();
        node.write_int(
            "IterInv",
            self.iter_inverse.is_some(),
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
            self.niter_inverse.is_some(),
            false,
            self.niter_inverse() as i64,
            "Max number of iterations for iterative inverse",
        );
        node.write_double(
            "TolInv",
            self.tol_inverse.is_some(),
            false,
            self.tol_inverse(),
            "Target relative error for iterative inverse",
        );

        Ok(node)
    }

    fn from_node(node: &Node) -> AstResult<Self> {
        // Each class's items come from its own part of the description, as
        // C's loaders read them through astReadClassData (channel.c).
        let whole = node;
        let node = &whole.section("PolyMap");
        let base = read_mapping_base(whole);
        let nin = base.nin;
        let nout = base.nout;

        // A forward part with its MPF cards is defined even with no
        // coefficients (C allocates `ncoeff_f` on reading them).
        let forward = read_poly_terms(node, &whole.class, 'F', nin, nout)?;
        let forward_defined = forward.is_some();
        let forward = forward.unwrap_or_default();
        let inverse = read_poly_terms(node, &whole.class, 'I', nout, nin)?;

        // Read the iterative inverse attributes (polymap.c:7910; a default
        // item is never seen by `astReadInt`). An absent card leaves the
        // attribute unset so the C default applies. A recorded value the
        // setter would now refuse is also left unset, without error, so that
        // dumps written by earlier versions still load (polymap.c
        // astLoadPolyMap): a non-zero IterInv with no forward coefficients, a
        // negative NiterInv, and a TolInv that is not positive and finite.
        let iter_inv = node
            .get_int_any_if_set("IterInv")
            .map(|v| v != 0)
            .filter(|&v| !v || forward_defined);
        let niter_inv = node
            .get("NiterInv")
            .map(|_| node.get_int("NiterInv", 0))
            .filter(|&v| v >= 0)
            .map(|v| v as usize);
        let tol_inv = node
            .get("TolInv")
            .map(|_| node.get_double("TolInv", BAD_VALUE))
            .filter(|&v| v != BAD_VALUE && v.is_finite() && v > 0.0);

        // Build directly rather than using `new()` to avoid re-validation
        // of terms that may include BAD_VALUE sentinel coefficients from the
        // serialized format.
        let forward_by_output = compute_terms_by_output(&forward, nout);
        let forward_max_pows = compute_max_powers(&forward, nin);
        let (inverse_by_output, inverse_max_pows) = if let Some(ref inv) = inverse {
            (
                Some(compute_terms_by_output(inv, nin)),
                compute_max_powers(inv, nout),
            )
        } else {
            (None, Vec::new())
        };
        let mut m = PolyMap {
            nin,
            nout,
            forward,
            forward_defined,
            inverse,
            iter_inverse: iter_inv,
            niter_inverse: niter_inv,
            tol_inverse: tol_inv,
            inverted: false,
            simplified: SimplifiedRecord::for_orientation(base.inverted, base.has_been_simplified),
            ident: None,
            id: Default::default(),
            mapping_flags: crate::mappings::MappingFlags::default(),
            newton: Default::default(),
            lintrunc: Default::default(),
            forward_by_output,
            forward_max_pows,
            inverse_by_output,
            inverse_max_pows,
        };
        if base.inverted {
            m.invert();
        }
        // C assigns the structure component and only then re-applies it through
        // the setter, so the set changes nothing and the setter's guarded
        // `astClearIsSimple` does not fire (polymap.c:7461-7470): the struct literal
        // above already holds the values read from the cards. The setters still
        // run because they carry side effects -- `IterInverse` builds the
        // Jacobian terms.
        if let Some(v) = iter_inv {
            m.set_iter_inverse(v)?;
        }
        if let Some(v) = niter_inv {
            m.set_niter_inverse(v);
        }
        if let Some(v) = tol_inv {
            m.set_tol_inverse(v)?;
        }
        Ok(m)
    }
}

/// One direction's polynomial terms from a PolyMap's part of a dump, as
/// polymap.c `astLoadPolyMap` reads them: `None` when the direction is not
/// defined, which is when the maximum power of any of its `nvar` input
/// variables (`MPF<i>` or `MPI<i>`) or the term count of any of its `nout`
/// outputs (`NCF<i>` or `NCI<i>`) is missing. Each coefficient is
/// `CF<n>`, numbered through all the terms, or, if that is bad, the older
/// `CF<i>_<j>`; each power is `PF<n>`, or, if that is 0, `PF<i>_<j>_<k>`.
/// `dir` is `'F'` or `'I'`, and `class` the class being read, for messages.
///
/// The maximum powers and term counts must not be negative, and each power
/// must lie between 0 and its variable's maximum (C's `CheckLoadedCounts`
/// and `CheckLoadedPowers`).
pub(crate) fn read_poly_terms(
    node: &Node,
    class: &str,
    dir: char,
    nvar: usize,
    nout: usize,
) -> AstResult<Option<Vec<PolyTerm>>> {
    let direction = if dir == 'F' { "forward" } else { "inverse" };
    let mut mxpow = Vec::with_capacity(nvar);
    for i in 1..=nvar {
        let Some(m) = node.get_int_any_if_set(&format!("MP{dir}{i}")) else {
            return Ok(None);
        };
        mxpow.push(m);
    }
    let mut ncoeff = Vec::with_capacity(nout);
    for i in 1..=nout {
        let Some(n) = node.get_int_any_if_set(&format!("NC{dir}{i}")) else {
            return Ok(None);
        };
        ncoeff.push(n);
    }
    if let Some((iax, m)) = mxpow.iter().enumerate().find(|(_, m)| **m < 0) {
        return Err(AstError::new(
            ErrorCode::Lderr,
            format!(
                "astLoadPolyMap({class}): Illegal maximum power ({m}) read for axis {} of the \
                 {direction} transformation - it should not be negative.",
                iax + 1
            ),
        ));
    }
    if let Some((ipoly, n)) = ncoeff.iter().enumerate().find(|(_, n)| **n < 0) {
        return Err(AstError::new(
            ErrorCode::Lderr,
            format!(
                "astLoadPolyMap({class}): Illegal number of coefficients ({n}) read for \
                 polynomial {} of the {direction} transformation - it should not be negative.",
                ipoly + 1
            ),
        ));
    }
    // The coefficients are named `C<dir><n>` and their powers
    // `P<dir><n>`, and a power sizes a table of that many values, so none
    // of them can be more than a dump can name (see `MXLOADEL`).
    if let Some((iax, m)) = mxpow
        .iter()
        .enumerate()
        .find(|(_, m)| **m as u64 > MXLOADEL as u64)
    {
        return Err(too_many_values(
            "astLoadPolyMap",
            class,
            &format!(
                "The maximum power read for axis {} of the {direction} transformation is {m}",
                iax + 1
            ),
        ));
    }
    let total: u64 = ncoeff.iter().map(|&n| n as u64).sum();
    if total.saturating_mul(nvar as u64) > MXLOADEL as u64 {
        return Err(too_many_values(
            "astLoadPolyMap",
            class,
            &format!(
                "The {direction} transformation read has {total} coefficients of {nvar} powers \
                 each"
            ),
        ));
    }
    let ncoeff: Vec<usize> = ncoeff.iter().map(|&n| n as usize).collect();
    let mut coeffs = Vec::new();
    let mut iv = 0;
    for (i, &nc) in ncoeff.iter().enumerate() {
        for j in 1..=nc {
            iv += 1;
            let mut coeff = node.get_double(&format!("C{dir}{iv}"), BAD_VALUE);
            if coeff == BAD_VALUE {
                coeff = node.get_double(&format!("C{dir}{}_{j}", i + 1), BAD_VALUE);
            }
            coeffs.push(coeff);
        }
    }
    let mut terms = Vec::with_capacity(coeffs.len());
    let mut coeffs = coeffs.into_iter();
    let mut iv = 0;
    for (i, &nc) in ncoeff.iter().enumerate() {
        for j in 1..=nc {
            let mut powers = Vec::with_capacity(nvar);
            for k in 1..=nvar {
                iv += 1;
                let mut power = node.get_int(&format!("P{dir}{iv}"), 0);
                if power == 0 {
                    power = node.get_int(&format!("P{dir}{}_{j}_{k}", i + 1), 0);
                }
                if power < 0 || power > mxpow[k - 1] {
                    return Err(AstError::new(
                        ErrorCode::Badpw,
                        format!(
                            "astLoadPolyMap({class}): Illegal power ({power}) read for axis {k} \
                             of coefficient {j} - it should be in the range 0 to {}.",
                            mxpow[k - 1]
                        ),
                    ));
                }
                powers.push(power as usize);
            }
            // A coefficient missing from the dump is bad, as C reads it
            // (polymap.c:7388), and makes its output bad.
            terms.push(PolyTerm {
                coeff: coeffs.next().unwrap_or(BAD_VALUE),
                powers,
                out_axis: i + 1,
            });
        }
    }
    Ok(Some(terms))
}
