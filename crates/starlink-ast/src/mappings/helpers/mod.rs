// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Shared utilities for Mapping implementations.

pub mod analyse_poly;
pub(crate) mod poly_tran;
pub mod scale_poly_inputs;

use crate::constants::BAD_VALUE;
use crate::coords::{PointSet, Points, PointsMut};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::mappings::{CmpMap, Composition, DynMapping, Mapping, PermMap};

/// Whether `v` is bad as a transform tests a coordinate or a term: equal to
/// `BAD_VALUE`, or NaN.
///
/// This is the C library's `== AST__BAD` test, which nearly every transform,
/// rate and merge of terms makes, with NaN added because the port accepts NaN
/// as a bad input. An infinite value is a number and is not bad; arithmetic
/// on it gives what C's arithmetic gives, and a NaN result becomes
/// `BAD_VALUE` in the output.
///
/// Both tests are always made (`|`, not `||`). With a short-circuit, the
/// compiler turns a kernel's `if bad { BAD_VALUE } else { .. }` select back
/// into a branch that skips the arithmetic, and the loop no longer vectorizes.
#[inline]
pub fn is_bad(v: f64) -> bool {
    (v == BAD_VALUE) | v.is_nan()
}

/// Whether `v` is bad or not finite.
///
/// The places where C tests for a value that is bad or not finite, rather
/// than for the bad value alone, use this. So do
/// the Frame formatting and Native-writing code, which give a non-finite value
/// the bad value's text (`<bad>`, or no item), since C's Channel cannot read
/// a non-finite number back.
// C: `astISBAD` (`!astISGOOD`), and the `== AST__BAD || !astISFINITE` pair.
#[inline]
pub fn is_bad_or_nonfinite(v: f64) -> bool {
    (v == BAD_VALUE) | !v.is_finite()
}

/// Whether `v` is bad as the C library's Frame geometry tests it: equal to
/// `BAD_VALUE`, and nothing else. An infinite value is a number, and so is
/// a NaN that arithmetic on infinities gives, as in C.
#[inline]
pub(crate) fn is_c_bad(v: f64) -> bool {
    v == BAD_VALUE
}

/// How a transform kernel treats bad values.
///
/// A Mapping writes its kernel once, generic over the rule, and the compiler
/// builds it once for each:
///
/// - [`Checked`], behind [`Mapping::transform_into`], tests each input value
///   and writes `BAD_VALUE` for a bad point, and for a NaN result, which
///   arithmetic on infinite values can make;
/// - [`Propagate`], behind [`Mapping::transform_into_nan`], tests nothing that
///   arithmetic settles: a bad input is NaN, which the arithmetic carries to
///   the output, and a point the kernel itself rejects is written as NaN.
///
/// Each kernel keeps its own test of what a bad input is, behind
/// [`BadRule::CHECKS`]. A test that decides more than whether the arithmetic
/// is poisoned, such as a bad coefficient blanking an axis or a zero matrix
/// element masking an input, runs under both rules, so that the two give the
/// same results with `BAD_VALUE` and NaN taken as the same bad value.
///
/// A kernel whose test skips arithmetic that costs much more than the test,
/// or whose arithmetic would not carry NaN to every output, tests under both
/// rules with [`BadRule::is_bad`], and writes [`BadRule::BAD`] in several
/// steps or one: what one step writes as bad, the next recognizes.
pub(crate) trait BadRule {
    /// Whether the kernel tests each input value for bad.
    const CHECKS: bool;

    /// The value written for a bad point.
    const BAD: f64;

    /// Whether `v`, an input value or one a step of the kernel wrote, is bad.
    fn is_bad(v: f64) -> bool;

    /// `v` as this rule writes it, where `v` marks bad as a Mapping's own
    /// values do under either rule, with `BAD_VALUE`: an entry of a table, or
    /// what a function that knows no other bad value returned.
    #[inline]
    fn stored(v: f64) -> f64 {
        if is_bad(v) { Self::BAD } else { v }
    }

    /// Transform through a component Mapping under this rule.
    fn transform(
        map: &dyn Mapping,
        pts: Points<'_>,
        forward: bool,
        out: PointsMut<'_>,
    ) -> AstResult<()>;

    /// Ready `pts` for a kernel that recognizes only `BAD_VALUE`, such as an
    /// iterative inverse: under [`Propagate`] its NaN values become
    /// `BAD_VALUE`.
    fn to_bad_value(pts: &mut PointSet);

    /// Undo [`BadRule::to_bad_value`] on what that kernel wrote for `npoint`
    /// points of `map` in direction `forward`: under [`Propagate`] its
    /// `BAD_VALUE`s become NaN.
    fn from_bad_value<M: Mapping + ?Sized>(
        map: &M,
        forward: bool,
        npoint: usize,
        out: &mut PointsMut<'_>,
    );
}

/// The rule of [`Mapping::transform_into`]; see [`BadRule`].
pub(crate) enum Checked {}

/// The rule of [`Mapping::transform_into_nan`]; see [`BadRule`].
pub(crate) enum Propagate {}

impl BadRule for Checked {
    const CHECKS: bool = true;
    const BAD: f64 = BAD_VALUE;

    #[inline]
    fn is_bad(v: f64) -> bool {
        is_bad(v)
    }

    #[inline]
    fn transform(
        map: &dyn Mapping,
        pts: Points<'_>,
        forward: bool,
        out: PointsMut<'_>,
    ) -> AstResult<()> {
        map.transform_into(pts, forward, out)
    }

    #[inline]
    fn to_bad_value(_pts: &mut PointSet) {}

    #[inline]
    fn from_bad_value<M: Mapping + ?Sized>(
        _map: &M,
        _forward: bool,
        _npoint: usize,
        _out: &mut PointsMut<'_>,
    ) {
    }
}

impl BadRule for Propagate {
    const CHECKS: bool = false;
    const BAD: f64 = f64::NAN;

    #[inline]
    fn is_bad(v: f64) -> bool {
        v.is_nan()
    }

    #[inline]
    fn transform(
        map: &dyn Mapping,
        pts: Points<'_>,
        forward: bool,
        out: PointsMut<'_>,
    ) -> AstResult<()> {
        map.transform_into_nan(pts, forward, out)
    }

    fn to_bad_value(pts: &mut PointSet) {
        for j in 0..pts.ncoord() {
            for v in pts.axis_mut(j) {
                if v.is_nan() {
                    *v = BAD_VALUE;
                }
            }
        }
    }

    fn from_bad_value<M: Mapping + ?Sized>(
        map: &M,
        forward: bool,
        npoint: usize,
        out: &mut PointsMut<'_>,
    ) {
        crate::mappings::bad_to_nan(map, forward, npoint, out);
    }
}

/// Whether any coordinate of `point` is bad by [`is_c_bad`].
#[inline]
pub(crate) fn point_has_c_bad(point: &[f64]) -> bool {
    point.iter().any(|&v| is_c_bad(v))
}

#[inline]
pub fn point_has_bad(point: &[f64]) -> bool {
    point.iter().any(|&v| is_bad(v))
}

/// Compare two f64 values with a scalable tolerance.
///
/// Matches the C library's `astEQUALS(a, b, tol)` macro:
/// `|a - b| <= max(tol * ((|a| + |b|) * f64::EPSILON), 1e-12)`
///
/// The operands are scaled by `f64::EPSILON` before the tolerance multiplier
/// is applied. Multiplying first overflows for operands near the top of the
/// double range — `1e5 * f64::MAX` is infinity, and an infinite tolerance
/// makes every comparison report equality.
///
/// Two identical values are equal, as are two NaNs, which matters for
/// infinite and NaN values: the tolerance test never finds them equal to
/// anything, themselves included, so a step repeated until its result
/// stops changing would otherwise never stop once it had one.
/// Both BAD values are considered equal. One BAD + one non-BAD are not.
#[inline]
pub fn ast_equals(a: f64, b: f64, tol: f64) -> bool {
    // object.h.in astEQUALS, which tests this first.
    if a == b || (a.is_nan() && b.is_nan()) {
        return true;
    }
    if a == BAD_VALUE {
        return b == BAD_VALUE;
    }
    if b == BAD_VALUE {
        return false;
    }
    let eps = (tol * ((a.abs() + b.abs()) * f64::EPSILON)).max(1.0e-12);
    (a - b).abs() <= eps
}

/// Compare two f64 values with AST's standard tolerance.
///
/// Matches the C library's `astEQUAL` macro (`astEQUALS(a, b, 1e5)`):
/// `|a - b| <= max(1e5 * ((|a| + |b|) * f64::EPSILON), 1e-12)`
///
/// Both BAD values are considered equal. One BAD + one non-BAD are not.
#[inline]
pub fn ast_equal(a: f64, b: f64) -> bool {
    ast_equals(a, b, 1.0e5)
}

/// Compare two f64 values with AST's relative tolerance and no absolute
/// floor.
///
/// Matches the C library's `astEQUALREL` macro:
/// `|a - b| <= 1e5 * ((|a| + |b|) * f64::EPSILON)`, with no `1e-12` floor,
/// so values that carry the units of an axis (a shift of `1e-14` m, a scale
/// of `1e-26` J) are told apart. Identical values and two NaNs are equal;
/// one BAD value is never equal to a non-BAD one; and a difference that
/// overflows is not equal.
#[inline]
pub fn ast_equal_rel(a: f64, b: f64) -> bool {
    // memory.h astEQUALREL, which tests identity and NaN first, then BAD.
    if a == b || (a.is_nan() && b.is_nan()) {
        return true;
    }
    if a == BAD_VALUE || b == BAD_VALUE {
        return false;
    }
    let diff = (a - b).abs();
    diff <= f64::MAX && diff <= 1.0e5 * ((a.abs() + b.abs()) * f64::EPSILON)
}

/// Whether every entry of `in_axes` is in `0..nin` and none is repeated:
/// `Some(())` if so. C's base `MapSplit` splits a full selection only when
/// it is such a permutation (mapping.c), which [`full_set_split`] tests with
/// this.
pub(super) fn validate_in_axes(in_axes: &[usize], nin: usize) -> Option<()> {
    for (i, &ix) in in_axes.iter().enumerate() {
        if ix >= nin || in_axes[..i].contains(&ix) {
            return None;
        }
    }
    Some(())
}

/// The form of `s` that C's `astChrMatch` (memory.c) compares: matching is
/// case-insensitive and ignores trailing white space, as C's `isspace`
/// defines it. Matching the upper-cased result against upper-case names is
/// `astChrMatch` against those names.
pub(crate) fn chr_match_key(s: &str) -> String {
    s.trim_end_matches([' ', '\t', '\n', '\x0b', '\x0c', '\r'])
        .to_ascii_uppercase()
}

/// C's base `MapSplit` (mapping.c): an index out of range is
/// `ErrorCode::Axiin`, and otherwise [`full_set_split`]. The classes whose C
/// `MapSplit` calls the parent first call this first.
pub(crate) fn base_map_split<M: Mapping + ?Sized>(
    this: &M,
    in_axes: &[usize],
) -> AstResult<Option<(Vec<usize>, DynMapping)>> {
    // C allocates the returned output indices with astMalloc, which
    // gives NULL for none, so an empty selection gives no split.
    if in_axes.is_empty() {
        return Ok(None);
    }
    let mapnin = this.nin();
    if let Some(&bad) = in_axes.iter().find(|&&ix| ix >= mapnin) {
        return Err(AstError::new(
            ErrorCode::Axiin,
            format!(
                "astMapSplit: one of the supplied Mapping input indices has value {} \
                 which is invalid; it should be in the range 1 to {mapnin}",
                bad.wrapping_add(1) as isize,
            ),
        ));
    }
    Ok(full_set_split(this, in_axes))
}

/// Default `Mapping::map_split` body for the full-input case
/// (`in_axes.len() == this.nin()`). Mirrors `mapping.c::MapSplit`
/// (~line 7902): identity-perm fast path returns `this.clone_box()`,
/// other permutations build a `PermMap → this` composition and try
/// `simplified()`. Returns `None` for partial input (caller must
/// dispatch to its per-class partial-input logic).
pub(super) fn full_set_split<M: Mapping + ?Sized>(
    this: &M,
    in_axes: &[usize],
) -> Option<(Vec<usize>, DynMapping)> {
    let mapnin = this.nin();
    if in_axes.len() != mapnin {
        return None;
    }
    validate_in_axes(in_axes, mapnin)?;

    // The supplied `in_axes` array can act as the PermMap's "inperm"
    // array (the inverse-direction perm): for output i of the inverse
    // transform, take input axis `in_axes[i]` of the new mapping.
    // The forward direction needs the matching "outperm": for output i
    // of the forward (= original-mapping input axis i), take input
    // position `outperm[i]` of the new mapping. Build it by inversion:
    //     outperm[in_axes[iin]] = iin
    // This also lets us check that every original input axis is filled
    // exactly once and detect the identity-permutation fast path.
    let mut outperm_zb = vec![usize::MAX; mapnin];
    let mut perm_needed = false;
    for (iin, &iout) in in_axes.iter().enumerate() {
        outperm_zb[iout] = iin;
        if iout != iin {
            perm_needed = true;
        }
    }
    // (Validation above guarantees no duplicates / out-of-range, so
    //  every slot of outperm_zb is now filled. No need to re-check.)

    let nout = this.nout();
    let out_axes: Vec<usize> = (0..nout).collect();

    let sub: DynMapping = if !perm_needed {
        // No input permutation needed: returned mapping is just self.
        this.clone_box()
    } else {
        // 1-based perm entries (PermMap convention).
        let inperm: Vec<i64> = in_axes.iter().map(|&v| (v as i64) + 1).collect();
        let outperm: Vec<i64> = outperm_zb.iter().map(|&v| (v as i64) + 1).collect();
        let pm = PermMap::new(&inperm, &outperm, &[]).ok()?;
        let cmp = CmpMap::new(Box::new(pm), this.clone_box(), Composition::Series).ok()?;
        <dyn Mapping>::simplify(&cmp).ok()?
    };

    Some((out_axes, sub))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ast_equal_does_not_overflow_near_the_top_of_the_range() {
        // A Frame axis has Top/Bottom of +/-f64::MAX unless they are set, so
        // bounds tests routinely compare against these values. Scaling by the
        // tolerance multiplier first would make the tolerance infinite and
        // every such comparison would report equality.
        assert!(!ast_equal(f64::MAX, 0.0));
        assert!(!ast_equal(-f64::MAX, 0.0));
        assert!(!ast_equal(f64::MAX, -f64::MAX));
        assert!(ast_equal(f64::MAX, f64::MAX));
    }

    #[test]
    fn ast_equals_keeps_its_relative_tolerance() {
        // 1e5 * eps is about 2.2e-11 relative, so a value perturbed by 1e-13
        // of its own magnitude compares equal and one perturbed by 1e-9 does
        // not.
        let a = 1.4204e9;
        assert!(ast_equal(a, a * (1.0 + 1.0e-13)));
        assert!(!ast_equal(a, a * (1.0 + 1.0e-9)));
    }

    #[test]
    fn ast_equals_keeps_its_near_zero_floor() {
        assert!(ast_equal(0.0, 1.0e-13));
        assert!(!ast_equal(0.0, 1.0e-11));
    }

    #[test]
    fn ast_equals_identical_or_both_nan() {
        assert!(ast_equal(f64::INFINITY, f64::INFINITY));
        assert!(ast_equal(f64::NEG_INFINITY, f64::NEG_INFINITY));
        assert!(ast_equal(f64::NAN, f64::NAN));
        assert!(!ast_equal(f64::NAN, 0.0));
        assert!(!ast_equal(0.0, f64::NAN));
    }

    #[test]
    fn ast_equals_bad_handling() {
        assert!(ast_equal(BAD_VALUE, BAD_VALUE));
        assert!(!ast_equal(BAD_VALUE, 0.0));
        assert!(!ast_equal(0.0, BAD_VALUE));
    }

    #[test]
    fn ast_equal_rel_has_no_absolute_floor() {
        // Terms that carry the units of an axis can be far below 1e-12 and
        // still differ: shifts of 1e-14 and 5e-14, or scales of 1e-26 and
        // 3e-26 (testwinmap.c), are distinct values.
        assert!(!ast_equal_rel(1.0e-14, 5.0e-14));
        assert!(!ast_equal_rel(1.0e-26, 3.0e-26));
        assert!(!ast_equal_rel(0.0, 1.0e-13));
        // The relative part is astEQUAL's: 1e5 ulp-scale either side.
        let a = 1.4204e9;
        assert!(ast_equal_rel(a, a * (1.0 + 1.0e-13)));
        assert!(!ast_equal_rel(a, a * (1.0 + 1.0e-9)));
        let b = 1.0e-26;
        assert!(ast_equal_rel(b, b * (1.0 + 1.0e-13)));
    }

    #[test]
    fn ast_equal_rel_identical_nan_and_bad() {
        assert!(ast_equal_rel(f64::NAN, f64::NAN));
        assert!(!ast_equal_rel(f64::NAN, 0.0));
        assert!(ast_equal_rel(f64::INFINITY, f64::INFINITY));
        assert!(ast_equal_rel(BAD_VALUE, BAD_VALUE));
        assert!(!ast_equal_rel(BAD_VALUE, 0.0));
        assert!(!ast_equal_rel(0.0, BAD_VALUE));
        assert!(!ast_equal_rel(f64::MAX, -f64::MAX));
        assert!(!ast_equal_rel(f64::MAX, 0.0));
    }
}
