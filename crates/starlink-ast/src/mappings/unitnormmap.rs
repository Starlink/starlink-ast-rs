// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Mapping that decomposes a vector into a unit vector and its norm.
//!
//! See [`UnitNormMap`].

use crate::constants::BAD_VALUE;
use crate::coords::{PointSet, Points, PointsMut};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::serial::{Node, Serializable, read_mapping_base, write_mapping_base};

use super::cmpmap::{CmpMap, Composition};
use super::helpers::{BadRule, Checked, Propagate, ast_equal, is_bad};
use super::rate::numeric_rate;
use super::shift::ShiftMap;
use super::unit::UnitMap;
use super::winmap::WinMap;
use super::{DynMapping, Mapping};
use crate::mappings::SimplifiedRecord;

/// Convert a vector to a unit vector and its norm, relative to a specified
/// center.
///
/// The forward transformation of a UnitNormMap subtracts the specified
/// center and then transforms the resulting vector to a unit vector and the
/// vector norm.
/// The output contains one more coordinate than the input: the initial `nin`
/// outputs are in the same order as the input; the final output is the norm.
/// If the norm is 0, the output of the forward transformation is
/// [`BAD_VALUE`] for each component of the unit vector and 0 for the norm.
///
/// The inverse transformation multiplies each component of the provided
/// vector by the provided norm and adds the specified center.
/// The output contains one fewer coordinate than the input: the initial `nin`
/// inputs are in the same order as the output; the final input is the norm.
/// If the provided norm is 0, the other input values are ignored and the
/// output vector is the center.
///
/// For example, if the center is `[1, -1]` then `[5, 2]` becomes `[4, 3]`
/// after subtracting the center; the norm is 5, so the output is
/// `[0.8, 0.6, 5]`.
///
/// A UnitNormMap enables radially symmetric transformations:
///
/// - apply a UnitNormMap to produce a unit vector and norm (radius);
/// - apply a one-dimensional Mapping to the norm, while passing the unit
///   vector unchanged;
/// - apply the same UnitNormMap in the inverse direction to produce the
///   result.
///
/// Both transformations are discontinuous at the center.
/// The forward transformation tests whether the supplied position coincides
/// with the center, and the inverse tests whether the supplied norm is zero;
/// each test is exact, because a position that differs from the center by
/// any representable amount does have a direction.
/// A consequence is that a Mapping which computes a position close to a
/// UnitNormMap's center, rather than supplying one directly, may not give the
/// same result on every platform.
/// The case to watch is the inverse of one UnitNormMap composed with the
/// forward transformation of another whose center is the position the first
/// one reconstructs: the reconstruction is a multiply-add, which a compiler
/// may contract into a fused multiply-add that rounds once instead of twice.
/// Where the unfused arithmetic lands exactly on the second center, the fused
/// arithmetic can land a few ulp away, so one build reports no direction while
/// the other reports a direction derived from that residue.
/// A caller that needs the same answer everywhere should avoid depending on
/// an exact coincidence with the center.
#[derive(Debug, Clone)]
pub struct UnitNormMap {
    centre: Vec<f64>,
    inverted: bool,
    simplified: SimplifiedRecord,
    ident: Option<String>,
    /// The Object-class ID attribute, which a clone does not inherit.
    id: crate::object_id::ObjectId,
    /// The flags C keeps on the base Mapping class (mapping.c).
    mapping_flags: crate::mappings::MappingFlags,
}

impl UnitNormMap {
    /// Create a UnitNormMap with the given center.
    ///
    /// `centre` holds the values subtracted from the input coordinates before
    /// the unit vector and norm are computed, one per coordinate; its length
    /// is the number of inputs, and the output has one more coordinate.
    ///
    /// ```
    /// use starlink_ast::coords::PointSet;
    /// use starlink_ast::mappings::{Mapping, UnitNormMap};
    ///
    /// let map = UnitNormMap::new([1.0, -1.0]).unwrap();
    /// assert_eq!((map.nin(), map.nout()), (2, 3));
    /// let out = map.transform(&PointSet::from_rows([[5.0, 2.0]]), true).unwrap();
    /// assert!((out.axis(0)[0] - 0.8).abs() < 1e-15);
    /// assert!((out.axis(1)[0] - 0.6).abs() < 1e-15);
    /// assert_eq!(out.axis(2)[0], 5.0);
    /// // The inverse with a zero norm gives the center.
    /// let back = map.transform(&PointSet::from_rows([[0.3, 0.4, 0.0]]), false).unwrap();
    /// assert_eq!((back.axis(0)[0], back.axis(1)[0]), (1.0, -1.0));
    /// ```
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Badsm` if `centre` is empty.
    #[doc(alias = "astUnitNormMap")]
    pub fn new(centre: impl Into<Vec<f64>>) -> AstResult<Self> {
        let centre = centre.into();
        crate::mappings::check_init_mapping("UnitNormMap", centre.len(), centre.len() + 1)?;
        if centre.is_empty() {
            return Err(AstError::new(
                ErrorCode::Badsm,
                "UnitNormMap: the centre must have at least one axis",
            ));
        }
        Ok(Self {
            centre,
            inverted: false,
            simplified: SimplifiedRecord::default(),
            ident: None,
            id: Default::default(),
            mapping_flags: crate::mappings::MappingFlags::default(),
        })
    }

    /// The center subtracted from each input position, one value per input
    /// coordinate.
    pub fn centre(&self) -> &[f64] {
        &self.centre
    }

    /// The number of spatial axes (length of the center array).
    fn ncoord(&self) -> usize {
        self.centre.len()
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

/// The forward transformation for a fixed number of coordinates, as one
/// branchless loop over points so that it vectorizes. Each point's
/// arithmetic is done in the order of a per-point loop. A bad input makes
/// every output bad, and a zero norm leaves the unit vector unknown.
///
/// It is a macro so that the input and output axes are tuples of slices,
/// each cut to the point count: the compiler can then drop every bounds
/// check and vectorize. Each choice is a select rather than a branch for the
/// same reason, so the square root is taken for every point and counted, as
/// a C call, only where C takes it.
macro_rules! forward_fixed {
    ($R:ident, $centre:expr, $pin:expr, $units:expr, $norms:expr, [$($c:tt),+]) => {{
        let n = $norms.len();
        let x = ($( &$pin[$c][..n], )+);
        let cen = ($( $centre[$c], )+);
        let mut axes = $units.iter_mut();
        let u = ($( { let _ = $c; &mut axes.next().expect("one axis per coordinate")[..n] }, )+);
        for (k, norm_out) in $norms.iter_mut().enumerate() {
            // `c_bad` is C's test of a bad input; `bad` adds an offset from
            // the center that is not finite. An infinite coordinate is a
            // number, as in C. An infinite largest offset over itself, or a
            // NaN offset (an infinite input at an infinite center
            // coordinate) over any, gives a NaN norm and unit vector, which
            // are bad, unless the largest offset is zero: a NaN offset is
            // never the largest, so with every other offset zero the norm is
            // 0 and the unit vector unknown, as for any zero norm.
            let mut c_bad = false;
            let mut bad = false;
            let mut max = 0.0_f64;
            $(
                let v = x.$c[k];
                let rel = v - cen.$c;
                c_bad |= $R::is_bad(v);
                bad |= ($R::CHECKS & (v == BAD_VALUE)) | !rel.is_finite();
                let abs_relin = rel.abs();
                max = if abs_relin > max { abs_relin } else { max };
            )+
            let mut sum = 0.0;
            $(
                let scaled = (x.$c[k] - cen.$c) / max;
                sum += scaled * scaled;
            )+
            // As in C, only a good point with a non-zero norm takes a root.
            let norm = max * crate::math::sqrt_counted_if(sum, !c_bad && max != 0.0);
            let good = !bad && max != 0.0;
            $(
                u.$c[k] = if good { (x.$c[k] - cen.$c) / norm } else { $R::BAD };
            )+
            *norm_out = if c_bad {
                $R::BAD
            } else if max == 0.0 {
                0.0
            } else if bad {
                $R::BAD
            } else {
                norm
            };
        }
    }};
}

impl UnitNormMap {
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
        let ncoord = self.ncoord();

        // Check if any center coordinate is bad — if so, all outputs are bad.
        for &c in &self.centre {
            if is_bad(c) {
                let n = pts.npoint();
                let nout = if fwd { ncoord + 1 } else { ncoord };
                for axis in out.axes_iter_mut().take(nout) {
                    axis[..n].fill(R::BAD);
                }
                return Ok(());
            }
        }

        let n = pts.npoint();
        let pin = pts.axis_slices();
        // Up to three coordinates, which covers the unit vectors AST builds,
        // use one unrolled loop over points. More use the blocked passes
        // below; their extra passes cost little at large point counts but
        // dominate a call of a few points.
        if fwd && ncoord <= 3 {
            // The unit-vector axes, then the norm: fixed-size, so taking them
            // costs nothing per call.
            let missing = || unreachable!("validated output axes");
            match ncoord {
                1 => {
                    let Some([u0, nm]) = out.first_axes_mut() else {
                        missing()
                    };
                    let mut units = [u0];
                    forward_fixed!(R, self.centre, pin, units, &mut nm[..n], [0])
                }
                2 => {
                    let Some([u0, u1, nm]) = out.first_axes_mut() else {
                        missing()
                    };
                    let mut units = [u0, u1];
                    forward_fixed!(R, self.centre, pin, units, &mut nm[..n], [0, 1])
                }
                _ => {
                    let Some([u0, u1, u2, nm]) = out.first_axes_mut() else {
                        missing()
                    };
                    let mut units = [u0, u1, u2];
                    forward_fixed!(R, self.centre, pin, units, &mut nm[..n], [0, 1, 2])
                }
            }
        } else if fwd {
            // Forward: vector → unit vector + norm.
            // The passes below run over blocks of points that stay in cache,
            // doing each point's arithmetic in the same order as a per-point
            // loop. The norm output axis holds each point's state between
            // passes: bad for a bad input, otherwise the largest
            // |v - c|, and finally the norm. The first unit-vector axis holds
            // the scaled sum of squares until the last pass overwrites it.
            const BLOCK: usize = 512;
            let axes = out.axis_list_mut();
            let (units, rest) = axes.split_at_mut(ncoord);
            for lo in (0..n).step_by(BLOCK) {
                let hi = (lo + BLOCK).min(n);
                let norms = &mut rest[0][lo..hi];
                norms.fill(0.0);
                for (axis, &c) in pin[..ncoord].iter().zip(&self.centre) {
                    for (m, &v) in norms.iter_mut().zip(&axis[lo..hi]) {
                        let abs_relin = (v - c).abs();
                        *m = if R::is_bad(*m) | R::is_bad(v) {
                            R::BAD
                        } else if abs_relin > *m {
                            abs_relin
                        } else {
                            *m
                        };
                    }
                }

                // Compute norm using scaled sum to avoid overflow.
                let sums = &mut units[0][lo..hi];
                sums.fill(0.0);
                for (axis, &c) in pin[..ncoord].iter().zip(&self.centre) {
                    for ((s, &m), &v) in sums.iter_mut().zip(norms.iter()).zip(&axis[lo..hi]) {
                        let scaled = (v - c) / m;
                        *s += scaled * scaled;
                    }
                }
                for (m, &s) in norms.iter_mut().zip(sums.iter()) {
                    // A zero largest |v - c| leaves the norm 0. As in C,
                    // only a good, non-zero point takes a square root.
                    // An infinite coordinate is a number, as in C; an
                    // infinite largest offset over itself gives a NaN norm.
                    // So does an offset that is NaN, an infinite input at an
                    // infinite center coordinate, when another offset is not
                    // zero; the NaN offset is never the largest, so with
                    // every other offset zero the norm stays 0. A NaN norm
                    // is bad, and so is the unit vector.
                    let max = *m;
                    let good = !R::is_bad(max) & (max != 0.0) & (max != f64::INFINITY);
                    let norm = max * crate::math::sqrt_counted_if(s, good);
                    *m = if max == 0.0 {
                        max
                    } else if (max == f64::INFINITY)
                        | (R::CHECKS & ((max == BAD_VALUE) | norm.is_nan()))
                    {
                        R::BAD
                    } else {
                        norm
                    };
                }

                // Output unit vector. A bad input makes every output bad, and
                // a zero norm leaves the unit vector unknown.
                for ((unit, axis), &c) in units.iter_mut().zip(&pin[..ncoord]).zip(&self.centre) {
                    for ((u, &v), &norm) in
                        unit[lo..hi].iter_mut().zip(&axis[lo..hi]).zip(norms.iter())
                    {
                        *u = if (R::CHECKS & is_bad(norm)) | (norm == 0.0) {
                            R::BAD
                        } else {
                            (v - c) / norm
                        };
                    }
                }
            }
        } else {
            // Inverse: unit vector + norm → vector.
            // The last input coordinate is the norm.
            let norms = &pin[ncoord][..n];
            for ((outp, axis), &c) in out.axes_iter_mut().zip(&pin[..ncoord]).zip(&self.centre) {
                for ((o, &v), &norm) in outp[..n].iter_mut().zip(&axis[..n]).zip(norms) {
                    // Multiply unit vector by norm and add center. A zero
                    // norm gives the center whatever the unit vector; a bad
                    // norm or unit vector gives a bad output, as does a NaN
                    // result, which a NaN input or infinite values make and
                    // which is already bad where NaN marks bad.
                    let r = v * norm + c;
                    let bad = R::CHECKS & ((norm == BAD_VALUE) | (v == BAD_VALUE) | r.is_nan());
                    *o = if norm == 0.0 {
                        c
                    } else if bad {
                        R::BAD
                    } else {
                        r
                    };
                }
            }
        }
        Ok(())
    }
}

impl Mapping for UnitNormMap {
    fn mapping_flags(&self) -> &crate::mappings::MappingFlags {
        &self.mapping_flags
    }

    fn mapping_flags_mut(&mut self) -> &mut crate::mappings::MappingFlags {
        &mut self.mapping_flags
    }

    fn nin(&self) -> usize {
        if self.inverted {
            self.ncoord() + 1
        } else {
            self.ncoord()
        }
    }

    fn nout(&self) -> usize {
        if self.inverted {
            self.ncoord()
        } else {
            self.ncoord() + 1
        }
    }

    fn is_inverted(&self) -> bool {
        self.inverted
    }

    fn invert_orientation(&mut self) {
        self.inverted = !self.inverted;
    }

    fn transform(&self, pts: &PointSet, forward: bool) -> AstResult<PointSet> {
        crate::mappings::validate_transform(self, pts, forward, None)?;
        let ncoord = self.ncoord();
        let fwd = self.effective_forward(forward);
        let nout = if fwd { ncoord + 1 } else { ncoord };
        let mut out = PointSet::zeros(pts.npoint(), nout);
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

    fn rate(&self, at: &[f64], ax1: usize, ax2: usize) -> AstResult<f64> {
        crate::mappings::validate_rate(self, at, ax1, ax2)?;
        numeric_rate(self, at, ax1, ax2)
    }

    fn equal(&self, other: &dyn Mapping) -> bool {
        let Some(other) = other.as_any().downcast_ref::<UnitNormMap>() else {
            return false;
        };
        if self.inverted != other.inverted {
            return false;
        }
        if self.ncoord() != other.ncoord() {
            return false;
        }
        for i in 0..self.ncoord() {
            if !ast_equal(self.centre[i], other.centre[i]) {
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

        // Determine effective forward/inverse state for self and other.
        // self_inv/other_inv indicate whether each mapping should be treated
        // as inverted in this composition.
        let self_is_inverted = self_inv != self.inverted;

        // Case: UnitNormMap + UnitNormMap (opposite directions)
        if let Some(other_unm) = other.as_any().downcast_ref::<UnitNormMap>() {
            let other_effective_inv = other_inv != other_unm.inverted;

            // Must be opposite directions to merge.
            if self_is_inverted == other_effective_inv {
                return None;
            }

            // Check if centers are the same.
            let centres_equal = self.ncoord() == other_unm.ncoord()
                && self
                    .centre
                    .iter()
                    .zip(other_unm.centre.iter())
                    .all(|(&a, &b)| ast_equal(a, b));

            if centres_equal {
                // Identical centers cancel to UnitMap.
                // The UnitMap has nin of the forward map.
                let n = if self_is_inverted {
                    self.ncoord() + 1
                } else {
                    self.ncoord()
                };
                return Some(Box::new(UnitMap::within_limit(n)));
            }

            // Different centers: forward + inverse = ShiftMap
            if !self_is_inverted && other_effective_inv {
                // UnitNormMap(forward) + UnitNormMap(inverse) → ShiftMap
                let shift: Vec<f64> = self
                    .centre
                    .iter()
                    .zip(other_unm.centre.iter())
                    .map(|(&a, &b)| b - a)
                    .collect();
                return Some(Box::new(ShiftMap::within_limit(shift)));
            }

            return None;
        }

        // Case: ShiftMap + UnitNormMap(forward)
        // This is: self = ShiftMap, other = UnitNormMap — but try_merge is called
        // ON this (the UnitNormMap). So we need to handle:
        //   - other is a ShiftMap and self is forward → not this case
        //   - other is a ShiftMap and self is inverted → UnitNormMap(inv) + ShiftMap

        if let Some(shift_map) = other.as_any().downcast_ref::<ShiftMap>() {
            // UnitNormMap(inverted) + ShiftMap = UnitNormMap(inverted) with adjusted center
            if !self_is_inverted {
                return None; // UnitNormMap(forward) + ShiftMap not supported
            }

            let shift_effective_inv = other_inv != shift_map.is_inverted();
            let shift_mult = if shift_effective_inv { -1.0 } else { 1.0 };
            let shifts = shift_map.shifts();

            if shifts.len() != self.ncoord() {
                return None;
            }

            let new_centre: Vec<f64> = self
                .centre
                .iter()
                .zip(shifts.iter())
                .map(|(&c, &s)| c + shift_mult * s)
                .collect();

            let mut result = UnitNormMap::new(new_centre).ok()?;
            result.invert(); // Return in inverted state
            return Some(Box::new(result));
        }

        // Case: UnitNormMap(inverted) + WinMap with unit scale
        if let Some(win_map) = other.as_any().downcast_ref::<WinMap>() {
            if !self_is_inverted {
                return None; // UnitNormMap(forward) + WinMap not supported
            }

            let win_effective_inv = other_inv != win_map.is_inverted();
            let shift_mult = if win_effective_inv { -1.0 } else { 1.0 };
            let scales = win_map.scales();
            let shifts = win_map.shifts();

            if scales.len() != self.ncoord() {
                return None;
            }

            // Check unit scale on all axes.
            for &s in scales {
                if !ast_equal(s, 1.0) {
                    return None;
                }
            }

            let new_centre: Vec<f64> = self
                .centre
                .iter()
                .zip(shifts.iter())
                .map(|(&c, &s)| c + shift_mult * s)
                .collect();

            let mut result = UnitNormMap::new(new_centre).ok()?;
            result.invert(); // Return in inverted state
            return Some(Box::new(result));
        }

        // Case: UnitMap → keep self unchanged
        if other.as_any().downcast_ref::<UnitMap>().is_some() {
            let mut result = self.clone();
            result.inverted = self_inv;
            return Some(Box::new(result));
        }

        None
    }

    fn map_merge(
        &self,
        ctx: &mut super::simplify::MergeCtx,
        where_: usize,
        series: bool,
    ) -> Option<usize> {
        // C `unitnormmap.c::MapMerge` (820-880). A UnitNormMap cannot combine
        // in parallel with anything.
        if !series {
            return None;
        }

        // C walks every pair from `i1 = MAX( where - 1, 0 )` to the end of the
        // list, taking the first that merges, so a merge is found whether the
        // UnitNormMap is the second member of the pair (the
        // `<linear> ; UnitNormMap(forward)` absorptions) or the first (the
        // `UnitNormMap(inverted) ; <linear>` ones). Neither `default_map_merge`
        // nor the neighbors' own MapMerge covers the lower pair: WinMap's
        // routes every case through `merge_linear_pair`, which handles only
        // linear classes.
        let i1_start = where_.saturating_sub(1);
        for i1 in i1_start..ctx.len().saturating_sub(1) {
            let i2 = i1 + 1;
            let (m1, inv1, _) = ctx.entry(i1);
            let (m2, inv2, _) = ctx.entry(i2);
            if let Some(merged) = make_merged_map(m1.as_ref(), *inv1, m2.as_ref(), *inv2) {
                ctx.replace_pair_with(i1, merged, false);
                return Some(i1);
            }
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

/// Merge an adjacent pair of Mappings, one of which must be a UnitNormMap.
///
/// Port of C `unitnormmap.c::MakeMergedMap` (323). The supported series
/// merges, in C's own order, are:
///
/// | first | second | result |
/// |---|---|---|
/// | ShiftMap | UnitNormMap(forward) | UnitNormMap(forward) |
/// | WinMap (unit scale) | UnitNormMap(forward) | UnitNormMap(forward) |
/// | UnitNormMap(inverted) | ShiftMap | UnitNormMap(inverted) |
/// | UnitNormMap(inverted) | WinMap (unit scale) | UnitNormMap(inverted) |
/// | UnitNormMap | opposite-direction UnitNormMap | UnitMap or ShiftMap |
///
/// Returns `None` unless both members are one of UnitNormMap / ShiftMap /
/// WinMap and at least one is a UnitNormMap — C's `GetMappingType` gate.
fn make_merged_map(
    m1: &dyn Mapping,
    inv1: bool,
    m2: &dyn Mapping,
    inv2: bool,
) -> Option<DynMapping> {
    let unm1 = m1.as_any().downcast_ref::<UnitNormMap>();
    let unm2 = m2.as_any().downcast_ref::<UnitNormMap>();

    // One of the pair must be a UnitNormMap; the other must be a UnitNormMap,
    // a ShiftMap or a WinMap (C type 1/2/3, everything else type 0).
    let is_linear = |m: &dyn Mapping| {
        m.as_any().is::<ShiftMap>() || m.as_any().is::<WinMap>() || m.as_any().is::<UnitNormMap>()
    };
    if !is_linear(m1) || !is_linear(m2) {
        return None;
    }

    match (unm1, unm2) {
        // Two UnitNormMaps in opposite directions — C's final `else` branch,
        // reached through the nominated map's own pairwise merge.
        (Some(unm), Some(_)) => unm.try_merge(m2, true, inv1, inv2),
        // `<linear> ; UnitNormMap(forward)` — C's type1 == 2 / type1 == 3.
        (None, Some(unm)) => try_merge_into_unitnormmap(m1, inv1, unm, inv2),
        // `UnitNormMap(inverted) ; <linear>` — C's type2 == 2 / type2 == 3.
        (Some(unm), None) => unm.try_merge(m2, true, inv1, inv2),
        (None, None) => None,
    }
}

/// Try to merge another mapping followed by a UnitNormMap.
///
/// This is called from the ShiftMap and WinMap try_merge paths,
/// or from the simplification engine when iterating over map pairs.
/// We expose it as a free function so external merge logic can call it.
pub(crate) fn try_merge_into_unitnormmap(
    first: &dyn Mapping,
    first_inv: bool,
    unm: &UnitNormMap,
    unm_inv: bool,
) -> Option<DynMapping> {
    let unm_is_inverted = unm_inv != unm.inverted;

    // Only supported when UnitNormMap is in the forward direction.
    if unm_is_inverted {
        return None;
    }

    if let Some(shift_map) = first.as_any().downcast_ref::<ShiftMap>() {
        // ShiftMap + UnitNormMap(forward) = UnitNormMap(forward)
        let shift_effective_inv = first_inv != shift_map.is_inverted();
        let shift_mult = if shift_effective_inv { -1.0 } else { 1.0 };
        let shifts = shift_map.shifts();

        if shifts.len() != unm.ncoord() {
            return None;
        }

        let new_centre: Vec<f64> = unm
            .centre
            .iter()
            .zip(shifts.iter())
            .map(|(&c, &s)| c - shift_mult * s)
            .collect();

        return Some(Box::new(UnitNormMap::new(new_centre).ok()?));
    }

    if let Some(win_map) = first.as_any().downcast_ref::<WinMap>() {
        // WinMap(unit scale) + UnitNormMap(forward) = UnitNormMap(forward)
        let win_effective_inv = first_inv != win_map.is_inverted();
        let shift_mult = if win_effective_inv { -1.0 } else { 1.0 };
        let scales = win_map.scales();
        let shifts = win_map.shifts();

        if scales.len() != unm.ncoord() {
            return None;
        }

        // Check unit scale on all axes.
        for &s in scales {
            if !ast_equal(s, 1.0) {
                return None;
            }
        }

        let new_centre: Vec<f64> = unm
            .centre
            .iter()
            .zip(shifts.iter())
            .map(|(&c, &s)| c - shift_mult * s)
            .collect();

        return Some(Box::new(UnitNormMap::new(new_centre).ok()?));
    }

    None
}

impl Serializable for UnitNormMap {
    fn class_name(&self) -> &'static str {
        "UnitNormMap"
    }

    fn to_node(&self) -> AstResult<Node> {
        let mut node = Node::new(self.class_name());
        node.class_comment = Some("Compute unit vector and norm relative to a centre".to_string());
        write_mapping_base(&mut node, self)?;

        // Each center value, set when not zero.
        for (axis, &c) in self.centre.iter().enumerate() {
            node.write_double(
                &format!("Ctr{}", axis + 1),
                c != 0.0,
                false,
                c,
                &format!("Centre for axis {}", axis + 1),
            );
        }

        Ok(node)
    }

    fn from_node(node: &Node) -> AstResult<Self> {
        // Each class's items come from its own part of the description, as
        // C's loaders read them through astReadClassData (channel.c).
        let whole = node;
        let node = &whole.section("UnitNormMap");
        let base = read_mapping_base(whole);

        // The length of the centre, the number of inputs in the forward
        // direction, which the stored Nin is whatever the Invert flag
        // (unitnormmap.c `astLoadUnitNormMap`).
        let ncoord = base.nin;
        if ncoord == 0 {
            return Err(AstError::new(
                ErrorCode::Lderr,
                format!(
                    "astLoadUnitNormMap({0}): The {0} read has 0 axes - it must have at least \
                     one.",
                    whole.class
                ),
            ));
        }

        let mut centre = vec![0.0; ncoord];
        for (axis, c) in centre.iter_mut().enumerate() {
            let key = format!("Ctr{}", axis + 1);
            *c = node.get_double(&key, 0.0);
        }

        crate::serial::check_loaded_coords(&whole.class, &base, ncoord, ncoord + 1)?;
        let mut m = UnitNormMap::new(centre)?;
        if base.inverted {
            m.invert();
        }
        m.simplified = SimplifiedRecord::for_orientation(base.inverted, base.has_been_simplified);
        Ok(m)
    }
}
