// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Per-axis linear (shift + scale) mapping.

use crate::constants::BAD_VALUE;
use crate::coords::{Points, PointsMut};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::serial::{Node, Serializable, read_mapping_base, write_mapping_base};

use super::cmpmap::{CmpMap, Composition};
use super::helpers::{ast_equal_rel, is_bad_or_nonfinite};
use super::matrix::MatrixMap;
use super::shift::ShiftMap;
use super::unit::UnitMap;
use super::unitnormmap::try_merge_into_unitnormmap;
use super::zoom::ZoomMap;
use super::{DynMapping, Mapping};
use crate::mappings::SimplifiedRecord;

/// Map one window on to another by scaling and shifting each axis.
///
/// A WinMap is a linear Mapping which transforms a rectangular window in one
/// coordinate system into a similar window in another coordinate system by
/// scaling and shifting each axis, the window edges being parallel to the
/// coordinate axes.
/// Its forward transformation is `output[i] = shift[i] + scale[i] * input[i]`.
///
/// A shift, scale or coordinate is bad only if it is [`BAD_VALUE`] (or, for
/// an input coordinate, NaN); an infinite one is a number like any other.
/// Where the arithmetic gives NaN, as infinity less infinity or zero times
/// infinity do, the output is [`BAD_VALUE`].
///
/// A WinMap is specified either by the coordinates of two opposite corners of
/// the window in both the input and output coordinate systems
/// ([`from_corners`](WinMap::from_corners)), or by the shift and scale of each
/// axis ([`new`](WinMap::new)).
/// It generalizes [`ShiftMap`](super::ShiftMap) (unit scales) and
/// [`ZoomMap`](super::ZoomMap) (a single uniform scale and no shift).
#[derive(Debug, Clone)]
pub struct WinMap {
    shifts: Vec<f64>,
    scales: Vec<f64>,
    inverted: bool,
    simplified: SimplifiedRecord,
    ident: Option<String>,
    /// The Object-class ID attribute, which a clone does not inherit.
    id: crate::object_id::ObjectId,
    /// The flags C keeps on the base Mapping class (mapping.c).
    mapping_flags: crate::mappings::MappingFlags,
}

impl WinMap {
    /// Access the shift array.
    pub(crate) fn shifts(&self) -> &[f64] {
        &self.shifts
    }

    /// The stored shift terms, for a merge that sets one to zero after
    /// finding it to be the rounding error of the terms that formed it
    /// (winmap.c `MergeSeries`).
    pub(crate) fn shifts_mut(&mut self) -> &mut [f64] {
        &mut self.shifts
    }

    /// Access the scale array.
    pub(crate) fn scales(&self) -> &[f64] {
        &self.scales
    }

    /// Create a WinMap from explicit per-axis shifts and scales.
    ///
    /// The forward transformation is
    /// `output[i] = shifts[i] + scales[i] * input[i]`, and the number of input
    /// and output coordinates is the length of `shifts`.
    ///
    /// # Errors
    ///
    /// `ErrorCode::Badwm` if `shifts` and `scales` differ in length or are
    /// empty.
    pub fn new(shifts: &[f64], scales: &[f64]) -> AstResult<Self> {
        crate::mappings::check_init_mapping("WinMap", shifts.len(), shifts.len())?;
        if shifts.len() != scales.len() {
            return Err(AstError::new(
                ErrorCode::Badwm,
                format!(
                    "shifts length ({}) must equal scales length ({})",
                    shifts.len(),
                    scales.len()
                ),
            ));
        }
        if shifts.is_empty() {
            return Err(AstError::new(
                ErrorCode::Badwm,
                "WinMap must have at least one axis",
            ));
        }
        Ok(Self {
            shifts: shifts.to_vec(),
            scales: scales.to_vec(),
            inverted: false,
            simplified: SimplifiedRecord::default(),
            ident: None,
            id: Default::default(),
            mapping_flags: crate::mappings::MappingFlags::default(),
        })
    }

    /// Create a WinMap that maps the window with opposite corners
    /// `corner1_in` and `corner2_in` in the input coordinate system on to the
    /// window with corners `corner1_out` and `corner2_out` in the output
    /// coordinate system.
    ///
    /// Each slice holds one coordinate per axis, and their common length is
    /// the number of input and output coordinates.
    /// Corner 1 of the input window maps to corner 1 of the output window,
    /// and corner 2 to corner 2.
    /// An axis on which the two input corners coincide, or on which any of
    /// the four corners is [`BAD_VALUE`] or not finite, has no defined
    /// transformation: it transforms every value to [`BAD_VALUE`].
    ///
    /// ```
    /// use starlink_ast::mappings::{Mapping, WinMap};
    ///
    /// // Map the pixel range [0, 10] on to [100, 200].
    /// let map = WinMap::from_corners(&[0.0], &[10.0], &[100.0], &[200.0]).unwrap();
    /// assert_eq!(map.tran1(&[5.0], true).unwrap(), vec![150.0]);
    /// ```
    ///
    /// # Errors
    ///
    /// `ErrorCode::Badwm` if the four slices differ in length or are empty.
    #[doc(alias = "astWinMap")]
    pub fn from_corners(
        corner1_in: &[f64],
        corner2_in: &[f64],
        corner1_out: &[f64],
        corner2_out: &[f64],
    ) -> AstResult<Self> {
        let n = corner1_in.len();
        if corner2_in.len() != n || corner1_out.len() != n || corner2_out.len() != n {
            return Err(AstError::new(
                ErrorCode::Badwm,
                "all corner arrays must have the same length",
            ));
        }
        if n == 0 {
            return Err(AstError::new(
                ErrorCode::Badwm,
                "WinMap must have at least one axis",
            ));
        }

        let mut shifts = vec![0.0; n];
        let mut scales = vec![1.0; n];
        for i in 0..n {
            let c1i = corner1_in[i];
            let c2i = corner2_in[i];
            let c1o = corner1_out[i];
            let c2o = corner2_out[i];
            if is_bad_or_nonfinite(c1i)
                || is_bad_or_nonfinite(c2i)
                || is_bad_or_nonfinite(c1o)
                || is_bad_or_nonfinite(c2o)
            {
                // C tests the corners with astISGOOD, so a non-finite corner
                // leaves the axis undefined (winmap.c astInitWinMap).
                shifts[i] = BAD_VALUE;
                scales[i] = BAD_VALUE;
            } else {
                let denom = c2i - c1i;
                if denom == 0.0 {
                    shifts[i] = BAD_VALUE;
                    scales[i] = BAD_VALUE;
                } else {
                    let diff = c2o - c1o;
                    let scale = diff / denom;
                    let prod = scale * c1i;
                    let mut shift = c1o - prod;
                    // The shift is the difference of two values that are
                    // equal if the two windows differ only in scale. It is
                    // then zero but for rounding, and what is left depends
                    // on how each operation above was rounded, not on the
                    // windows. So find the uncertainty of the shift, taking
                    // each corner, and the result of each operation, to be
                    // good to one unit in its last place, and set the shift
                    // to zero if it is no larger than that (winmap.c
                    // astInitWinMap). Each uncertainty is held as the
                    // absolute value of the value it refers to, and the
                    // factor of one unit in the last place is applied at
                    // the end. First that of the scale, from the two
                    // differences and their ratio; then that of the shift,
                    // from the corner of each window, the scale and the
                    // product.
                    let mut unc = (c1o.abs() + c2o.abs() + diff.abs()) / denom.abs()
                        + scale.abs() * (c1i.abs() + c2i.abs() + denom.abs()) / denom.abs()
                        + scale.abs();
                    unc = c1o.abs() + 2.0 * prod.abs() + unc * c1i.abs();
                    if unc <= f64::MAX && shift.abs() <= f64::EPSILON * unc {
                        shift = 0.0;
                    }
                    scales[i] = scale;
                    shifts[i] = shift;
                }
            }
        }
        Ok(Self {
            shifts,
            scales,
            inverted: false,
            simplified: SimplifiedRecord::default(),
            ident: None,
            id: Default::default(),
            mapping_flags: crate::mappings::MappingFlags::default(),
        })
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
}

impl WinMap {
    /// The shifts and scales this WinMap applies when its Invert flag is
    /// `inverted`, as C's `astWinTerms` returns them: inverted, the scale is
    /// `1/b` and the shift `a * -(1/b)`, bad where `a` is bad or `b` is zero
    /// or bad.
    // astWinTerms forms the inverse shift as the shift times minus the
    // reciprocal scale, not as -shift/scale; the two differ in the last bit
    // for some values.
    pub(crate) fn terms(&self, inverted: bool) -> (Vec<f64>, Vec<f64>) {
        if !inverted {
            return (self.shifts.clone(), self.scales.clone());
        }
        self.shifts
            .iter()
            .zip(&self.scales)
            .map(|(&a, &b)| {
                if a != BAD_VALUE && b != 0.0 && b != BAD_VALUE {
                    let b = 1.0 / b;
                    (a * -b, b)
                } else {
                    (BAD_VALUE, BAD_VALUE)
                }
            })
            .unzip()
    }

    /// Store the shifts and scales this WinMap is to apply in its current
    /// orientation, as C's `astWinTerms` stores them: inverted, the stored
    /// scale is `1/b` and the stored shift `-a/b`, bad where `a` is bad or
    /// `b` is zero or bad.
    pub(crate) fn set_terms(&mut self, shifts: &[f64], scales: &[f64]) {
        for (i, (&a, &b)) in shifts.iter().zip(scales).enumerate() {
            (self.shifts[i], self.scales[i]) = if !self.inverted {
                (a, b)
            } else if a != BAD_VALUE && b != 0.0 && b != BAD_VALUE {
                (-a / b, 1.0 / b)
            } else {
                (BAD_VALUE, BAD_VALUE)
            };
        }
    }
}

impl Mapping for WinMap {
    fn mapping_flags(&self) -> &crate::mappings::MappingFlags {
        &self.mapping_flags
    }

    fn mapping_flags_mut(&mut self) -> &mut crate::mappings::MappingFlags {
        &mut self.mapping_flags
    }

    /// Always true: a WinMap is linear.
    // C's GetIsLinear for the class reports it linear.
    fn is_linear(&self) -> bool {
        true
    }

    fn nin(&self) -> usize {
        self.shifts.len()
    }
    fn nout(&self) -> usize {
        self.shifts.len()
    }
    fn is_inverted(&self) -> bool {
        self.inverted
    }
    fn invert_orientation(&mut self) {
        self.inverted = !self.inverted;
    }

    fn transform_into(
        &self,
        pts: Points<'_>,
        forward: bool,
        mut out: PointsMut<'_>,
    ) -> AstResult<()> {
        crate::mappings::validate_transform_into(self, &pts, forward, Some(&out))?;
        let fwd = self.effective_forward(forward);
        let n = pts.npoint();
        let axes = self.shifts.iter().zip(&self.scales).take(pts.ncoord());
        for (j, (&shift, &scale)) in axes.enumerate() {
            let o = &mut out.axis_mut(j)[..n];
            let x = pts.axis(j);
            // As winmap.c `Transform`: a term is bad only if it is
            // `BAD_VALUE`, and so is an input coordinate (or NaN), so
            // infinite terms and coordinates are numbers. A result that is
            // NaN (infinity less infinity, zero times infinity) is bad.
            let (a, bb) = if fwd {
                if shift == BAD_VALUE || scale == BAD_VALUE {
                    o.fill(BAD_VALUE);
                    continue;
                }
                (shift, scale)
            } else {
                // The coefficients are inverted first as winmap.c
                // `Transform` does, so the rounding matches C's.
                if shift == BAD_VALUE || scale == BAD_VALUE || scale == 0.0 {
                    o.fill(BAD_VALUE);
                    continue;
                }
                let bb = 1.0 / scale;
                (-shift * bb, bb)
            };
            for (o, &v) in o.iter_mut().zip(x) {
                let r = a + bb * v;
                *o = if (v == BAD_VALUE) | r.is_nan() {
                    BAD_VALUE
                } else {
                    r
                };
            }
        }
        Ok(())
    }

    /// NaN-as-bad fast path. Skips the per-point `is_bad` check on the input
    /// (the caller has substituted `BAD_VALUE → NaN` at the pipeline boundary
    /// — see [`dyn Mapping::transform_nan_protocol`]) and lets NaN propagate
    /// through the linear arithmetic naturally.
    ///
    /// The static checks for BAD shifts/scales (an attribute-level invariant,
    /// not a per-point condition) still apply: we precompute whether any
    /// channel is structurally invalid and short-circuit to NaN once, rather
    /// than per-point. For LSST's WinMap (4 finite shifts and scales) this
    /// branch is never taken.
    fn transform_into_nan(
        &self,
        pts: Points<'_>,
        forward: bool,
        mut out: PointsMut<'_>,
    ) -> AstResult<()> {
        let fwd = self.effective_forward(forward);
        let n = pts.npoint();
        let axes = self.shifts.iter().zip(&self.scales).take(pts.ncoord());
        for (j, (&shift, &scale)) in axes.enumerate() {
            let o = &mut out.axis_mut(j)[..n];
            let x = pts.axis(j);
            // A channel with a bad shift or scale, or a zero scale on the
            // inverse, is NaN throughout.
            if shift == BAD_VALUE || scale == BAD_VALUE || (!fwd && scale == 0.0) {
                o.fill(f64::NAN);
                continue;
            }
            if fwd {
                for (o, &v) in o.iter_mut().zip(x) {
                    *o = shift + scale * v;
                }
            } else {
                let bb = 1.0 / scale;
                let a = -shift * bb;
                for (o, &v) in o.iter_mut().zip(x) {
                    *o = a + bb * v;
                }
            }
        }
        Ok(())
    }

    fn equal(&self, other: &dyn Mapping) -> bool {
        let Some(other) = other.as_any().downcast_ref::<WinMap>() else {
            return false;
        };
        if self.shifts.len() != other.shifts.len() {
            return false;
        }
        let same = |s1: &[f64], c1: &[f64], s2: &[f64], c2: &[f64]| {
            s1.iter().zip(s2).all(|(a, b)| ast_equal_rel(*a, *b))
                && c1.iter().zip(c2).all(|(a, b)| ast_equal_rel(*a, *b))
        };
        // winmap.c Equal: identical stored terms are equal only with the
        // same Invert flag, so a self-inverse WinMap differs from its
        // inverted copy. Otherwise, with different Invert flags, the terms
        // each applies are compared.
        if same(&self.shifts, &self.scales, &other.shifts, &other.scales) {
            self.inverted == other.inverted
        } else if self.inverted != other.inverted {
            let (s1, c1) = self.terms(self.inverted);
            let (s2, c2) = other.terms(other.inverted);
            same(&s1, &c1, &s2, &c2)
        } else {
            false
        }
    }

    fn map_split_zero_based(
        &self,
        in_axes: &[usize],
    ) -> AstResult<Option<(Vec<usize>, DynMapping)>> {
        // C allocates the returned output indices with astMalloc, which
        // gives NULL for none, so an empty selection gives no split.
        if in_axes.is_empty() {
            return Ok(None);
        }
        // winmap.c MapSplit: any selection of inputs in range splits off a
        // WinMap of the selected terms, a repeated one included; one out of
        // range gives no split. The terms are those this WinMap applies
        // (`astWinTerms`), so the new WinMap is not inverted.
        if in_axes.iter().any(|&ix| ix >= self.nin()) {
            return Ok(None);
        }
        let (shifts, scales) = self.terms(self.inverted);
        let shifts: Vec<f64> = in_axes.iter().map(|&ix| shifts[ix]).collect();
        let scales: Vec<f64> = in_axes.iter().map(|&ix| scales[ix]).collect();
        let sub = WinMap::new(&shifts, &scales)?;
        Ok(Some((in_axes.to_vec(), Box::new(sub))))
    }

    fn try_merge(
        &self,
        other: &dyn Mapping,
        series: bool,
        self_inv: bool,
        other_inv: bool,
    ) -> Option<DynMapping> {
        if !series {
            // Parallel: concatenate axis terms from both mappings.
            let (s1, c1) = self.terms(self_inv);
            let (s2, c2) = extract_linear_params(other, other_inv)?;
            let mut new_shifts = s1;
            new_shifts.extend(s2);
            let mut new_scales = c1;
            new_scales.extend(c2);
            return WinMap::new(&new_shifts, &new_scales)
                .ok()
                .map(|m| Box::new(m) as DynMapping);
        }

        // Check for equal and opposite WinMaps (C winmap.c WinWin). When one
        // map is applied inverted and the other forward, and their stored
        // shift/scale terms are equal, the composition is the identity. This
        // is done explicitly on the *raw* (uninverted) terms to avoid the
        // rounding errors introduced by inverting one map's terms — the same
        // reason C compares `wm1->a/b` against `wm2->a/b` directly.
        if self_inv != other_inv {
            if let Some(ow) = other.as_any().downcast_ref::<WinMap>() {
                if self.shifts.len() == ow.shifts.len()
                    && self
                        .shifts
                        .iter()
                        .zip(&ow.shifts)
                        .all(|(a, b)| ast_equal_rel(*a, *b))
                    && self
                        .scales
                        .iter()
                        .zip(&ow.scales)
                        .all(|(a, b)| ast_equal_rel(*a, *b))
                {
                    return Some(Box::new(UnitMap::within_limit(self.shifts.len())));
                }
            }
        }

        // WinMap (unit scale) + UnitNormMap(forward) → UnitNormMap(forward).
        if let Some(unm) = other
            .as_any()
            .downcast_ref::<super::unitnormmap::UnitNormMap>()
        {
            return try_merge_into_unitnormmap(self, self_inv, unm, other_inv);
        }

        // Extract effective parameters for self (applied first).
        let (s1, c1) = self.terms(self_inv);
        // Extract effective parameters for other (applied second).
        // Accepts WinMap, ZoomMap, or ShiftMap.
        let (s2, c2) = extract_linear_params(other, other_inv)?;

        if s1.len() != s2.len() {
            return None;
        }

        // C routes a WinMap neighbor through WinWin (with its rounding
        // snaps); ZoomMap/ShiftMap/UnitMap neighbors go through
        // WinZoom/WinShift/WinUnit, which do not snap.
        compose_linear(&s1, &c1, &s2, &c2, other.as_any().is::<WinMap>())
    }

    fn map_merge(
        &self,
        ctx: &mut super::simplify::MergeCtx,
        where_: usize,
        series: bool,
    ) -> Option<usize> {
        super::winmap_merge::win_map_merge(self, ctx, where_, series)
    }

    fn rate(&self, _at: &[f64], ax1: usize, ax2: usize) -> AstResult<f64> {
        crate::mappings::validate_rate(self, _at, ax1, ax2)?;
        // For a diagonal linear mapping, the rate is known analytically.
        if ax1 == ax2 {
            let idx = ax1 - 1;
            let scale = self.scales[idx];
            if scale == BAD_VALUE {
                return Ok(BAD_VALUE);
            }
            if self.inverted {
                if scale == 0.0 {
                    return Ok(BAD_VALUE);
                }
                return Ok(1.0 / scale);
            }
            return Ok(scale);
        }
        // Off-diagonal: axes are independent, so the rate is exactly 0.
        Ok(0.0)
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

/// Extract effective `(shifts, scales)` from a linear mapping,
/// accounting for inversion.
///
/// Returns `None` if the mapping is not one of `WinMap`, `ZoomMap`,
/// `ShiftMap`, or a diagonal `MatrixMap`.
pub(crate) fn extract_linear_params(
    mapping: &dyn Mapping,
    inv: bool,
) -> Option<(Vec<f64>, Vec<f64>)> {
    if let Some(wm) = mapping.as_any().downcast_ref::<WinMap>() {
        return Some(wm.terms(inv));
    }
    if let Some(zm) = mapping.as_any().downcast_ref::<ZoomMap>() {
        let n = zm.nin();
        let f = if inv { 1.0 / zm.zoom() } else { zm.zoom() };
        return Some((vec![0.0; n], vec![f; n]));
    }
    if let Some(sm) = mapping.as_any().downcast_ref::<ShiftMap>() {
        let shifts: Vec<f64> = sm
            .shifts()
            .iter()
            .map(|&s| if inv { -s } else { s })
            .collect();
        return Some((shifts, vec![1.0; sm.nin()]));
    }
    if let Some(mm) = mapping.as_any().downcast_ref::<MatrixMap>() {
        let scales = mm.square_diagonal(inv)?;
        let shifts = vec![0.0; scales.len()];
        return Some((shifts, scales));
    }
    if let Some(um) = mapping.as_any().downcast_ref::<UnitMap>() {
        let n = um.nin();
        return Some((vec![0.0; n], vec![1.0; n]));
    }
    None
}

/// Compose two linear mappings given their per-axis `(shifts, scales)`.
///
/// The composition is: `out = s2 + c2 * (s1 + c1 * x)`.
/// This is the result of applying mapping 1 (`s1`, `c1`) first, then
/// mapping 2 (`s2`, `c2`) second.
///
/// `snap` applies C `WinWin`'s rounding check (winmap.c): a scale that is
/// one but for rounding snaps to 1. A shift that is zero but for rounding
/// is left to the caller, which knows what went into it (`MergeSeries`'s
/// uncertainty tracking in `winmap_merge`). Only the series merge of two
/// WinMaps has the check in C — `WinShift`, `WinZoom`, `WinUnit`,
/// `WinDiagMat` (winmap.c), `MatWin2` (matrixmap.c) and the zoommap.c
/// absorption arithmetic all fold terms without snapping, so callers pass
/// `snap` only for the WinMap+WinMap pair (including a nominated ShiftMap,
/// which C converts to a WinMap before delegating, reaching `WinWin` when
/// its neighbor is a WinMap).
///
/// Returns a `UnitMap` if the result is the identity, otherwise a
/// `WinMap`.
pub(crate) fn compose_linear(
    s1: &[f64],
    c1: &[f64],
    s2: &[f64],
    c2: &[f64],
    snap: bool,
) -> Option<DynMapping> {
    let (new_shifts, new_scales) = compose_linear_terms(s1, c1, s2, c2, snap);
    finalize_linear(new_shifts, new_scales)
}

/// Compose two linear mappings and return the result as a `WinMap`, without
/// collapsing it to a narrower class.
///
/// This is the shape C's `winmap.c::MapMerge` direct-merge branch produces:
/// `WinWin`, `WinZoom`, `WinShift` and `WinDiagMat` all return an
/// `AstWinMap *` (winmap.c:1189-1229), and the narrowing to a ShiftMap
/// happens only in the *deferred* final step of `MapMerge` (winmap.c:1653)
/// or at top-level `astSimplify`. Keeping the merged product a WinMap
/// matters because a WinMap is a class a nominated MatrixMap will swap past
/// (matrixmap.c:2102-2104) while a ShiftMap is not.
pub(crate) fn compose_linear_win(
    s1: &[f64],
    c1: &[f64],
    s2: &[f64],
    c2: &[f64],
    snap: bool,
) -> AstResult<DynMapping> {
    let (new_shifts, new_scales) = compose_linear_terms(s1, c1, s2, c2, snap);
    Ok(Box::new(WinMap::new(&new_shifts, &new_scales)?))
}

/// Per-axis arithmetic shared by [`compose_linear`] and
/// [`compose_linear_win`]: `out = s2 + c2 * (s1 + c1 * x)`. A term that is
/// bad on either side leaves the axis undefined, so both merged terms are
/// bad (winmap.c `WinWin`, `WinZoom`, `WinShift`); an inverted ShiftMap of
/// `+DBL_MAX` is such a term, its shift being the bad value.
fn compose_linear_terms(
    s1: &[f64],
    c1: &[f64],
    s2: &[f64],
    c2: &[f64],
    snap: bool,
) -> (Vec<f64>, Vec<f64>) {
    let n = s1.len();
    let mut new_shifts = vec![0.0; n];
    let mut new_scales = vec![0.0; n];
    for i in 0..n {
        // winmap.c `WinWin` and `WinZoom`: a term is bad only if it is
        // `BAD_VALUE`; an infinite term is composed as a number.
        if [s1[i], c1[i], s2[i], c2[i]].contains(&BAD_VALUE) {
            new_shifts[i] = BAD_VALUE;
            new_scales[i] = BAD_VALUE;
            continue;
        }
        new_scales[i] = c2[i] * c1[i];
        new_shifts[i] = c2[i] * s1[i] + s2[i];

        if snap && (new_scales[i] - 1.0).abs() < 1e-15 {
            new_scales[i] = 1.0;
        }
    }
    (new_shifts, new_scales)
}

/// Collapse per-axis `(shifts, scales)` into the simplest equivalent mapping.
///
/// Returns a `UnitMap` if the result is the identity, a `ShiftMap` if all
/// scales are unity, a `ZoomMap` / diagonal `MatrixMap` if all shifts are
/// zero, otherwise a `WinMap`. The tests are those of the C narrowing steps
/// this stands in for: a shift is zero only if exactly zero (winmap.c
/// MapMerge's diagonal test), and scales are compared by AST's relative
/// tolerance alone (winmap.c's ShiftMap step and matrixmap.c's ZoomMap
/// step), since a term carries the units of its axis.
pub(crate) fn finalize_linear(new_shifts: Vec<f64>, new_scales: Vec<f64>) -> Option<DynMapping> {
    let n = new_shifts.len();

    // Check if the result is the identity.
    if new_scales.iter().all(|&s| ast_equal_rel(s, 1.0)) && new_shifts.iter().all(|&s| s == 0.0) {
        return Some(Box::new(UnitMap::within_limit(n)));
    }

    // Pure shift: all scales are 1.
    if new_scales.iter().all(|&s| ast_equal_rel(s, 1.0)) {
        return Some(Box::new(ShiftMap::within_limit(new_shifts)));
    }

    // Pure scale (all shifts are 0): zoom or diagonal matrix.
    if new_shifts.iter().all(|&s| s == 0.0) && n > 0 {
        let first = new_scales[0];
        if (1..n).all(|i| ast_equal_rel(new_scales[i], first)) {
            if let Ok(zm) = ZoomMap::new(n, first) {
                return Some(Box::new(zm));
            }
        }
        // Non-uniform scales → diagonal MatrixMap.
        if let Ok(mm) = MatrixMap::diagonal(n, n, &new_scales) {
            return Some(Box::new(mm));
        }
    }

    WinMap::new(&new_shifts, &new_scales)
        .ok()
        .map(|m| Box::new(m) as DynMapping)
}

impl Serializable for WinMap {
    fn class_name(&self) -> &'static str {
        "WinMap"
    }

    fn to_node(&self) -> AstResult<Node> {
        let mut node = Node::new(self.class_name());
        node.class_comment = Some("Map one window on to another".to_string());
        write_mapping_base(&mut node, self)?;
        // C library writes Sft/Scl interleaved per axis: Sft1, Scl1, Sft2, Scl2, ...
        // each set when not the default.
        for i in 0..self.shifts.len() {
            node.write_double(
                &format!("Sft{}", i + 1),
                self.shifts[i] != 0.0,
                false,
                self.shifts[i],
                &format!("Shift for axis {}", i + 1),
            );
            node.write_double(
                &format!("Scl{}", i + 1),
                self.scales[i] != 1.0,
                false,
                self.scales[i],
                &format!("Scale factor for axis {}", i + 1),
            );
        }
        Ok(node)
    }

    fn from_node(node: &Node) -> AstResult<Self> {
        // Each class's items come from its own part of the description, as
        // C's loaders read them through astReadClassData (channel.c).
        let whole = node;
        let node = &whole.section("WinMap");
        let base = read_mapping_base(whole);
        crate::serial::check_loaded_coords(&whole.class, &base, base.nin, base.nin)?;
        let mut shifts = Vec::with_capacity(base.nin);
        let mut scales = Vec::with_capacity(base.nin);
        for i in 0..base.nin {
            shifts.push(node.get_double(&format!("Sft{}", i + 1), 0.0));
            scales.push(node.get_double(&format!("Scl{}", i + 1), 1.0));
        }
        let mut m = WinMap {
            shifts,
            scales,
            inverted: false,
            simplified: SimplifiedRecord::for_orientation(base.inverted, base.has_been_simplified),
            ident: None,
            id: Default::default(),
            mapping_flags: crate::mappings::MappingFlags::default(),
        };
        if base.inverted {
            m.invert();
        }
        Ok(m)
    }
}
