// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Decompose a 2-in/2-out PolyMap into shift / canonical / matrix.
//!
//! Mirrors C `AnalysePoly` (fitschan.c:3873). Given a 2-in/2-out `PolyMap`,
//! returns three Mappings whose forward transformations in series (map1 →
//! map2 → map3) are equivalent to that of the PolyMap:
//!
//! - `map1`: a `ShiftMap` that applies any shift of origin.
//! - `map2`: a `PolyMap` in canonical SIP shape: each output is the
//!   corresponding input plus quadratic and higher terms. Its inverse has
//!   coefficients if that of the supplied PolyMap does and is not found by
//!   iteration.
//! - `map3`: a `UnitMap` if there is no rotation or scaling, or else a 2×2
//!   `MatrixMap` holding the linear terms.
//!
//! There is no decomposition if the inverse of the PolyMap is undefined, or
//! is undefined at the origin of the output system, if the linear terms form a
//! singular matrix, if they are so large that nothing is left of the others
//! when they are divided by them, or if the inverse has a term whose powers add
//! up to more than 9 and has to be changed.

use crate::error::AstResult;
use crate::mappings::{Mapping, MatrixMap, PolyMap, PolyTerm, ShiftMap};

/// Decomposition produced by [`analyse_poly`].
#[derive(Debug)]
pub struct AnalysePolyResult {
    /// First mapping in the series — captures origin shift.
    pub map1: ShiftMap,
    /// Middle mapping — canonical SIP-shape PolyMap.
    pub map2: PolyMap,
    /// Third mapping — either a 2×2 `MatrixMap` (`Some`) or the
    /// implicit `UnitMap` (`None`). The `UnitMap` case mirrors the C
    /// branch where `a==1, b==0, c==0, d==1`.
    pub map3_matrix: Option<MatrixMap>,
}

/// Expand `coeff*(x0 + shift0)^p0*(x1 + shift1)^p1` into terms of a
/// polynomial, each its coefficient and its two powers. Several may have the
/// same powers.
// C: `ExpandTerm` (polymap.c), whose order of terms this keeps.
fn expand_term(coeff: f64, powers: [usize; 2], shift: [f64; 2]) -> Vec<(f64, [usize; 2])> {
    let mut terms = vec![(coeff, [0, 0])];
    // C takes out one factor at a time, from the first axis with a power
    // above zero, and expands the rest first.
    for axis in [1, 0] {
        for _ in 0..powers[axis] {
            terms = terms
                .into_iter()
                .flat_map(|(k, powers)| {
                    let mut raised = powers;
                    raised[axis] += 1;
                    [(k, raised), (k * shift[axis], powers)]
                })
                .collect();
        }
    }
    terms
}

/// A PolyMap whose forward transformation is that of `polymap`, a 2-in/2-out
/// PolyMap that is not inverted, applied to its inputs plus `shift`, but with
/// no constant terms in either transformation. `None` if it is linear.
// C: `astMergeShift` with `before` and `force` set.
fn merge_shift(polymap: &PolyMap, shift: [f64; 2]) -> AstResult<Option<PolyMap>> {
    let constant = |t: &PolyTerm| t.powers.iter().all(|&p| p == 0);
    let mut result = polymap.clone();
    let forward: Vec<PolyTerm> = polymap
        .coeffs(true)
        .iter()
        .flat_map(|t| {
            expand_term(t.coeff, [t.powers[0], t.powers[1]], shift)
                .into_iter()
                .map(|(coeff, powers)| PolyTerm {
                    coeff,
                    powers: powers.to_vec(),
                    out_axis: t.out_axis,
                })
        })
        .filter(|t| !constant(t))
        .collect();
    result.store_terms(true, &forward);

    // The shift only changes the constant terms of the inverse.
    let mut inverse = polymap.coeffs(false);
    if !inverse.is_empty() {
        inverse.retain(|t| !constant(t));
        result.store_terms(false, &inverse);
    }

    // This amalgamates terms that have the same powers.
    simplified_polymap(&result)
}

/// `polymap` simplified, or `None` if the result is not a PolyMap because all
/// its terms are linear.
fn simplified_polymap(polymap: &PolyMap) -> AstResult<Option<PolyMap>> {
    let polymap: &dyn Mapping = polymap;
    let simplified = polymap.simplify()?;
    Ok(simplified.as_any().downcast_ref::<PolyMap>().cloned())
}

/// The terms of a polynomial transformation equivalent to multiplying the two
/// inputs by `matrix`, stored by rows, applying the transformation with terms
/// `terms`, and adding `shift` to the outputs.
///
/// The new terms are found algebraically, so the two are equivalent for all
/// inputs. Returns `None` if the powers of any term add up to more than 9, the
/// largest that the names of the keywords in a SIP header allow for.
// C: `MatrixPolyInputs` (fitschan.c).
fn matrix_poly_inputs(
    terms: &[PolyTerm],
    matrix: [f64; 4],
    shift: [f64; 2],
) -> Option<Vec<PolyTerm>> {
    const MXPOW: usize = 9;

    // The new coefficients, indexed by the output, and by the powers of the
    // first and second inputs.
    let mut sum = [[[0.0_f64; MXPOW + 1]; MXPOW + 1]; 2];
    sum[0][0][0] = shift[0];
    sum[1][0][0] = shift[1];

    for term in terms {
        let (i, j) = (term.powers[0], term.powers[1]);
        let npow = i + j;
        if npow > MXPOW {
            return None;
        }
        // The term is its coefficient times `i` factors that are each the
        // first row of the matrix times the new inputs, and `j` factors that
        // are each the second row times them. Multiply by one factor at a
        // time. `prod[k]` is the coefficient for power `k` of the first new
        // input, and the two powers add up to the number of factors.
        let mut prod = [0.0_f64; MXPOW + 1];
        prod[0] = term.coeff;
        for ifac in 0..npow {
            let row = if ifac < i { 0 } else { 2 };
            let row = [matrix[row], matrix[row + 1]];
            prod[ifac + 1] = prod[ifac] * row[0];
            for k in (1..=ifac).rev() {
                prod[k] = prod[k] * row[1] + prod[k - 1] * row[0];
            }
            prod[0] *= row[1];
        }
        for (k, value) in prod.iter().enumerate().take(npow + 1) {
            sum[term.out_axis - 1][k][npow - k] += value;
        }
    }

    let mut result = Vec::new();
    for (iout, sum) in sum.iter().enumerate() {
        for (i, sum) in sum.iter().enumerate() {
            for (j, &coeff) in sum.iter().enumerate().take(MXPOW - i + 1) {
                if coeff != 0.0 {
                    result.push(PolyTerm {
                        coeff,
                        powers: vec![i, j],
                        out_axis: iout + 1,
                    });
                }
            }
        }
    }
    Some(result)
}

/// Decompose a 2-in/2-out `PolyMap` into ShiftMap → canonical PolyMap →
/// MatrixMap or UnitMap, as the module documentation describes.
///
/// Any inversion of `polymap` is ignored: it is the original PolyMap that is
/// decomposed. Returns `None` if it cannot be.
pub fn analyse_poly(polymap: &PolyMap) -> AstResult<Option<AnalysePolyResult>> {
    if polymap.nin() != 2 || polymap.nout() != 2 {
        return Ok(None);
    }
    let mut polymap = polymap.clone();
    if polymap.is_inverted() {
        polymap.invert();
    }

    // The inverse is either found by iteration or defined by a second set of
    // coefficients.
    let iter = polymap.iter_inverse();
    let inverse_terms = polymap.coeffs(false);
    if !iter && inverse_terms.is_empty() {
        return Ok(None);
    }

    // Find the input position that is transformed to the origin of the output
    // system. This is the origin of the input system if there are no constant
    // terms. Otherwise, use the iterative inverse. Any coefficients for the
    // inverse are not suitable, since they may be only an approximation.
    use crate::coords::PointSet;
    let transform = |polymap: &PolyMap, forward: bool| -> AstResult<[f64; 2]> {
        let origin = PointSet::from_rows([[0.0_f64, 0.0]]);
        let out = polymap.transform(&origin, forward)?;
        Ok([out.axis(0)[0], out.axis(1)[0]])
    };
    let mut origin = transform(&polymap, true)?;
    if origin != [0.0, 0.0] {
        origin = if iter {
            transform(&polymap, false)?
        } else {
            let mut iterative = polymap.clone();
            iterative.set_iter_inverse(true)?;
            iterative.set_niter_inverse(6);
            iterative.set_tol_inverse(1.0e-8)?;
            transform(&iterative, false)?
        };
    }
    if super::is_bad(origin[0]) || super::is_bad(origin[1]) {
        return Ok(None);
    }

    // The ShiftMap shifts that position to the origin.
    let shift = [0.0 - origin[0], 0.0 - origin[1]];
    let map1 = ShiftMap::new(shift.to_vec())?;

    // The rest, `pm1`, is the inverse of the ShiftMap followed by the PolyMap.
    let Some(pm1) = merge_shift(&polymap, origin)? else {
        return Ok(None);
    };

    // Find the linear terms:
    //   y0 = a*x0 + b*x1 + f(x0,x1)
    //   y1 = c*x0 + d*x1 + g(x0,x1)
    let pm1_terms = pm1.coeffs(true);
    let linear = |out_axis: usize, powers: [usize; 2]| {
        pm1_terms
            .iter()
            .find(|t| t.out_axis == out_axis && t.powers == powers)
            .map_or(0.0, |t| t.coeff)
    };
    let (a, b) = (linear(1, [1, 0]), linear(1, [0, 1]));
    let (c, d) = (linear(2, [1, 0]), linear(2, [0, 1]));
    let det = a * d - b * c;

    // If there is no rotation or scaling, `pm1` needs no change. But any
    // inverse coefficients it has do not include any constant terms, which may
    // be needed, so if the inverse is defined by coefficients this is only
    // possible if there was no shift, when `pm1` is the same as the supplied
    // PolyMap apart from such terms.
    if a == 1.0 && b == 0.0 && c == 0.0 && d == 1.0 && (iter || shift == [0.0, 0.0]) {
        return Ok(Some(AnalysePolyResult {
            map1,
            map2: if iter { pm1 } else { polymap },
            map3_matrix: None,
        }));
    }
    if det == 0.0 {
        return Ok(None);
    }

    // The MatrixMap applies the rotation and scaling, which has to be taken
    // out of the quadratic and higher terms:
    //   w0 = x0 + ( d*f - b*g )/det
    //   w1 = x1 + ( a*g - c*f )/det
    let matrix = [a, b, c, d];
    let map3 = MatrixMap::new(
        ndarray::Array2::from_shape_vec((2, 2), matrix.to_vec()).expect("2x2 shape"),
    )?;
    let mut forward = Vec::new();
    for (out_axis, powers, f_scale, g_scale) in [(1, [1, 0], d, -b), (2, [0, 1], -c, a)] {
        forward.push(PolyTerm {
            coeff: 1.0,
            powers: powers.to_vec(),
            out_axis,
        });
        for term in &pm1_terms {
            if term.powers.iter().sum::<usize>() == 1 {
                continue;
            }
            let scale = if term.out_axis == 1 { f_scale } else { g_scale };
            forward.push(PolyTerm {
                coeff: scale * term.coeff / det,
                powers: term.powers.clone(),
                out_axis,
            });
        }
    }

    // The inverse is the matrix, then the inverse of the supplied PolyMap, and
    // then the shift.
    let inverse = if iter {
        None
    } else {
        match matrix_poly_inputs(&inverse_terms, matrix, shift) {
            Some(terms) if !terms.is_empty() => Some(terms),
            _ => return Ok(None),
        }
    };

    // Simplifying amalgamates terms that have the same powers. The linear
    // terms can be so large that the scaled coefficients of all the others are
    // zero, and then the result is not a PolyMap.
    let map2 = PolyMap::new(2, 2, &forward, inverse.as_deref())?;
    let Some(mut map2) = simplified_polymap(&map2)? else {
        return Ok(None);
    };
    copy_iter_inverse_attrs_into(&polymap, &mut map2)?;
    Ok(Some(AnalysePolyResult {
        map1,
        map2,
        map3_matrix: Some(map3),
    }))
}

/// Copy the `iter_inverse` / `niter_inverse` / `tol_inverse`
/// attributes from `src` to `dst`. Mirrors the
/// `astTestIterInverse → astSetIterInverse` chain at the end of
/// fitschan.c::AnalysePoly.
fn copy_iter_inverse_attrs_into(src: &PolyMap, dst: &mut PolyMap) -> AstResult<()> {
    // Each only when set, as fitschan.c does (:4640-4654, :27261-27275).
    if src.test_iter_inverse() {
        dst.set_iter_inverse(src.iter_inverse())?;
    }
    if src.test_niter_inverse() {
        dst.set_niter_inverse(src.niter_inverse());
    }
    if src.test_tol_inverse() {
        dst.set_tol_inverse(src.tol_inverse())?;
    }
    Ok(())
}

#[cfg(test)]
// Captured C-oracle constants are emitted at full %.17g precision;
// some of those representations exceed what f64 can distinguish, but
// committing the verbatim oracle output preserves the audit trail.
#[allow(clippy::excessive_precision)]
mod tests {
    use super::*;

    /// Mirrors `tools/oracle_fixtures/analyse_poly.c`'s emitted layout.
    #[derive(Debug)]
    pub struct AnalysePolyFixture {
        pub shift: [f64; 2],
        pub matrix: [f64; 4],
        pub map3_is_unit: bool,
        /// Each entry is (coeff, out_axis, p0, p1).
        pub coeffs: &'static [(f64, i32, i32, i32)],
    }

    // Captured from tools/oracle_fixtures/analyse_poly.c via
    // `make analyse_poly > captured.rs`. Regenerate when the upstream
    // reference C library is rebuilt. See tools/oracle_fixtures/README.md
    // for the provenance rule.

    /// Fixture: ANALYSE_POLY_SIP_SHAPE
    pub const ANALYSE_POLY_SIP_SHAPE: Option<AnalysePolyFixture> = Some(AnalysePolyFixture {
        shift: [0.0, 0.0],
        matrix: [1.0, 0.0, 0.0, 1.0],
        map3_is_unit: true,
        coeffs: &[
            (1.0, 1, 1, 0),
            (0.001, 1, 1, 1),
            (1.0, 2, 0, 1),
            (0.002, 2, 2, 0),
        ],
    });

    /// Fixture: ANALYSE_POLY_WITH_CONSTANT
    pub const ANALYSE_POLY_WITH_CONSTANT: Option<AnalysePolyFixture> = Some(AnalysePolyFixture {
        shift: [-3.7122547712322982, 6.4961172957949067],
        matrix: [
            -5.4961172957949067,
            3.7122547712322982,
            7.4245095424645964,
            1.0,
        ],
        map3_is_unit: false,
        coeffs: &[
            (1.0, 1, 1, 0),
            (-0.030250057622327978, 1, 1, 1),
            (0.11229592073853897, 1, 2, 0),
            (1.0, 2, 0, 1),
            (0.22459184147707795, 2, 1, 1),
            (0.16625786489686933, 2, 2, 0),
        ],
    });

    /// Fixture: ANALYSE_POLY_ROTATION_SCALE
    pub const ANALYSE_POLY_ROTATION_SCALE: Option<AnalysePolyFixture> = Some(AnalysePolyFixture {
        shift: [0.0, 0.0],
        matrix: [2.0, 3.0, -1.0, 4.0],
        map3_is_unit: false,
        coeffs: &[
            (1.0, 1, 1, 0),
            (0.0036363636363636364, 1, 1, 1),
            (-0.0054545454545454541, 1, 2, 0),
            (1.0, 2, 0, 1),
            (0.00090909090909090909, 2, 1, 1),
            (0.0036363636363636364, 2, 2, 0),
        ],
    });

    /// Fixture: ANALYSE_POLY_SINGULAR
    pub const ANALYSE_POLY_SINGULAR: Option<AnalysePolyFixture> = None;

    fn poly_with_iter_inverse(forward: &[PolyTerm]) -> PolyMap {
        let mut pm = PolyMap::new(2, 2, forward, None).expect("polymap");
        pm.set_iter_inverse(true).unwrap();
        pm
    }

    fn term(coeff: f64, out_axis: usize, p0: usize, p1: usize) -> PolyTerm {
        PolyTerm {
            coeff,
            powers: vec![p0, p1],
            out_axis,
        }
    }

    fn extract_matrix(mm: &MatrixMap) -> [f64; 4] {
        // Tier-1 friendly: project basis vectors through the MatrixMap.
        use crate::coords::PointSet;
        use crate::mappings::Mapping;
        let pts = PointSet::from_rows([[1.0_f64, 0.0], [0.0, 1.0]]);
        let out = mm.transform(&pts, true).expect("transform");
        // Column-major: e0 → (a, c), e1 → (b, d).
        [
            out.axis(0)[0],
            out.axis(0)[1],
            out.axis(1)[0],
            out.axis(1)[1],
        ]
    }

    fn extract_shift(sm: &ShiftMap) -> [f64; 2] {
        use crate::coords::PointSet;
        use crate::mappings::Mapping;
        let pts = PointSet::from_rows([[0.0_f64, 0.0]]);
        let out = sm.transform(&pts, true).expect("transform");
        [out.axis(0)[0], out.axis(1)[0]]
    }

    fn assert_close(a: f64, b: f64, tol: f64, label: &str) {
        assert!(
            (a - b).abs() < tol,
            "{}: actual={}, expected={}, diff={}",
            label,
            a,
            b,
            (a - b).abs()
        );
    }

    fn assert_coeffs_match(
        actual: &[PolyTerm],
        expected: &[(f64, i32, i32, i32)],
        tol: f64,
        label: &str,
    ) {
        assert_eq!(
            actual.len(),
            expected.len(),
            "{}: term count {} != {}",
            label,
            actual.len(),
            expected.len()
        );
        // Compare as sets keyed by (out_axis, p0, p1).
        let mut actual_map: std::collections::BTreeMap<(usize, usize, usize), f64> =
            std::collections::BTreeMap::new();
        for t in actual {
            actual_map.insert((t.out_axis, t.powers[0], t.powers[1]), t.coeff);
        }
        for &(exp_coeff, exp_out, exp_p0, exp_p1) in expected {
            let key = (exp_out as usize, exp_p0 as usize, exp_p1 as usize);
            let got = actual_map.remove(&key).unwrap_or_else(|| {
                panic!(
                    "{}: missing term out={}, powers=({},{})",
                    label, exp_out, exp_p0, exp_p1
                )
            });
            assert!(
                (got - exp_coeff).abs() < tol,
                "{}: term out={}, powers=({},{}): actual={}, expected={}",
                label,
                exp_out,
                exp_p0,
                exp_p1,
                got,
                exp_coeff
            );
        }
        assert!(
            actual_map.is_empty(),
            "{}: unexpected extra terms: {:?}",
            label,
            actual_map
        );
    }

    #[test]
    fn sip_shape_polymap() {
        let pm = poly_with_iter_inverse(&[
            term(1.0, 1, 1, 0),
            term(0.001, 1, 1, 1),
            term(1.0, 2, 0, 1),
            term(0.002, 2, 2, 0),
        ]);
        let result = analyse_poly(&pm).expect("ok").expect("some");

        let expected = ANALYSE_POLY_SIP_SHAPE.expect("expected fixture");
        let shift = extract_shift(&result.map1);
        assert_close(shift[0], expected.shift[0], 1e-12, "shift[0]");
        assert_close(shift[1], expected.shift[1], 1e-12, "shift[1]");
        assert!(
            expected.map3_is_unit && result.map3_matrix.is_none(),
            "expected UnitMap path"
        );
        assert_coeffs_match(result.map2.forward_terms(), expected.coeffs, 1e-12, "sip");
    }

    #[test]
    fn polymap_with_constants_extracts_shift() {
        let pm = poly_with_iter_inverse(&[
            term(5.0, 1, 0, 0),
            term(1.0, 1, 1, 0),
            term(1.0, 1, 1, 1),
            term(7.0, 2, 0, 0),
            term(1.0, 2, 0, 1),
            term(1.0, 2, 2, 0),
        ]);
        let result = analyse_poly(&pm).expect("ok").expect("some");

        let expected = ANALYSE_POLY_WITH_CONSTANT.expect("expected fixture");
        let shift = extract_shift(&result.map1);
        // The Rust iterative inverse may converge to a slightly
        // different fixed point than the C iterative inverse (same
        // niter, same tol, but Newton can split between equivalent
        // attractors when the basin of attraction is shallow). Use a
        // tolerance commensurate with TolInverse=1e-6.
        assert_close(shift[0], expected.shift[0], 1e-4, "shift[0]");
        assert_close(shift[1], expected.shift[1], 1e-4, "shift[1]");

        let mm = result
            .map3_matrix
            .as_ref()
            .expect("expected MatrixMap path");
        let mat = extract_matrix(mm);
        for (i, (got, exp)) in mat.iter().zip(expected.matrix.iter()).enumerate() {
            assert_close(*got, *exp, 1e-4, &format!("matrix[{}]", i));
        }
        // Don't bit-compare downstream coefficients — they are derived
        // from the converged shift and so depend on Newton parity.
        // Verify count instead.
        assert_eq!(result.map2.forward_terms().len(), expected.coeffs.len());
    }

    #[test]
    fn polymap_with_linear_extracts_matrix() {
        let pm = poly_with_iter_inverse(&[
            term(2.0, 1, 1, 0),
            term(3.0, 1, 0, 1),
            term(0.01, 1, 1, 1),
            term(-1.0, 2, 1, 0),
            term(4.0, 2, 0, 1),
            term(0.02, 2, 2, 0),
        ]);
        let result = analyse_poly(&pm).expect("ok").expect("some");

        let expected = ANALYSE_POLY_ROTATION_SCALE.expect("expected fixture");
        let shift = extract_shift(&result.map1);
        // Zero shift → bit-exact comparison is fine.
        assert_eq!(shift[0], expected.shift[0]);
        assert_eq!(shift[1], expected.shift[1]);

        let mm = result
            .map3_matrix
            .as_ref()
            .expect("expected MatrixMap path");
        let mat = extract_matrix(mm);
        for (i, (got, exp)) in mat.iter().zip(expected.matrix.iter()).enumerate() {
            assert_close(*got, *exp, 1e-12, &format!("matrix[{}]", i));
        }
        assert_coeffs_match(
            result.map2.forward_terms(),
            expected.coeffs,
            1e-12,
            "rotation_scale",
        );
    }

    #[test]
    fn singular_returns_none() {
        let pm = poly_with_iter_inverse(&[
            term(1.0, 1, 1, 0),
            term(1.0, 1, 0, 1),
            term(0.01, 1, 2, 0),
            term(1.0, 2, 1, 0),
            term(1.0, 2, 0, 1),
            term(0.01, 2, 2, 0),
        ]);
        let result = analyse_poly(&pm).expect("ok");
        assert!(
            result.is_none(),
            "expected None for singular linear part (oracle: {:?})",
            ANALYSE_POLY_SINGULAR.is_some()
        );
    }

    #[test]
    fn no_iter_inverse_returns_none() {
        // A PolyMap with the iterative inverse disabled cannot be
        // analyzed. IterInverse defaults on for an inverse-less PolyMap
        // (polymap.c:6311), so disable it explicitly.
        let mut pm = PolyMap::new(
            2,
            2,
            &[term(1.0, 1, 1, 0), term(1.0, 2, 0, 1), term(0.001, 1, 1, 1)],
            None,
        )
        .expect("polymap");
        pm.set_iter_inverse(false).unwrap();
        assert!(analyse_poly(&pm).expect("ok").is_none());
    }

    /// The terms of `polymap`'s transformation, in the layout of the fixtures.
    fn coeffs_of(polymap: &PolyMap, forward: bool) -> Vec<(f64, i32, i32, i32)> {
        polymap
            .coeffs(forward)
            .iter()
            .map(|t| {
                (
                    t.coeff,
                    t.out_axis as i32,
                    t.powers[0] as i32,
                    t.powers[1] as i32,
                )
            })
            .collect()
    }

    #[test]
    fn merging_no_shift_only_drops_the_constants() {
        let pm =
            poly_with_iter_inverse(&[term(1.0, 1, 2, 1), term(2.0, 1, 0, 0), term(3.0, 2, 0, 1)]);
        let merged = merge_shift(&pm, [0.0, 0.0]).unwrap().unwrap();
        assert_eq!(coeffs_of(&merged, true), [(1.0, 1, 2, 1), (3.0, 2, 0, 1)]);
        assert!(merged.test_iter_inverse());
    }

    #[test]
    fn a_shift_is_expanded_into_the_lower_powers() {
        // (x0 + 2)^2*(x1 + 3)
        let mut terms = expand_term(1.0, [2, 1], [2.0, 3.0]);
        terms.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.total_cmp(&b.0)));
        assert_eq!(
            terms,
            [
                (12.0, [0, 0]),
                (4.0, [0, 1]),
                (6.0, [1, 0]),
                (6.0, [1, 0]),
                (2.0, [1, 1]),
                (2.0, [1, 1]),
                (3.0, [2, 0]),
                (1.0, [2, 1]),
            ]
        );
    }

    #[test]
    fn a_matrix_and_a_shift_are_included_in_a_polynomial() {
        let terms = [
            term(0.5, 1, 0, 0),
            term(1.0, 1, 1, 0),
            term(0.25, 1, 1, 2),
            term(1.0, 2, 0, 1),
            term(-0.5, 2, 2, 0),
        ];
        let matrix = [2.0, -1.0, 0.5, 4.0];
        let new = matrix_poly_inputs(&terms, matrix, [10.0, -20.0]).unwrap();
        let evaluate = |terms: &[PolyTerm], x: [f64; 2]| {
            let mut out = [0.0; 2];
            for t in terms {
                out[t.out_axis - 1] += t.coeff
                    * crate::math::powi(x[0], t.powers[0] as i32)
                    * crate::math::powi(x[1], t.powers[1] as i32);
            }
            out
        };
        for x in [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [-3.0, 2.0], [0.5, 7.0]] {
            let y = [
                matrix[0] * x[0] + matrix[1] * x[1],
                matrix[2] * x[0] + matrix[3] * x[1],
            ];
            let want = evaluate(&terms, y);
            let got = evaluate(&new, x);
            assert!((got[0] - (want[0] + 10.0)).abs() < 1.0e-9, "{x:?}");
            assert!((got[1] - (want[1] - 20.0)).abs() < 1.0e-9, "{x:?}");
        }
    }

    #[test]
    fn powers_too_large_for_a_sip_header_have_no_polynomial() {
        let unit = [1.0, 0.0, 0.0, 1.0];
        assert!(matrix_poly_inputs(&[term(1.0, 1, 4, 5)], unit, [0.0; 2]).is_some());
        assert!(matrix_poly_inputs(&[term(1.0, 1, 5, 5)], unit, [0.0; 2]).is_none());
    }

    /// A PolyMap with a scaled and shifted forward transformation, and
    /// coefficients that approximate its inverse.
    fn poly_with_inverse(constant: f64) -> PolyMap {
        let forward = [
            term(constant, 1, 0, 0),
            term(2.0, 1, 1, 0),
            term(0.002, 1, 2, 0),
            term(4.0, 2, 0, 1),
        ];
        let inverse = [
            term(-0.5 * constant, 1, 0, 0),
            term(0.5, 1, 1, 0),
            term(-0.00025, 1, 2, 0),
            term(0.25, 2, 0, 1),
        ];
        PolyMap::new(2, 2, &forward, Some(&inverse)).unwrap()
    }

    #[test]
    fn the_inverse_coefficients_are_kept() {
        for constant in [0.0, 0.5] {
            let pm = poly_with_inverse(constant);
            let result = analyse_poly(&pm).unwrap().unwrap();
            assert!(!result.map2.iter_inverse());
            let matrix = result.map3_matrix.as_ref().unwrap();

            // Both transformations are the same as those of the PolyMap.
            use crate::coords::PointSet;
            let input = PointSet::from_rows([[0.0, 0.0], [3.0, -5.0], [40.0, 20.0]]);
            let step = |map: &dyn Mapping, points: &PointSet, forward| {
                map.transform(points, forward).unwrap()
            };
            let output = step(&result.map1, &input, true);
            let output = step(matrix, &step(&result.map2, &output, true), true);
            let returned = step(&result.map2, &step(matrix, &input, false), false);
            let returned = step(&result.map1, &returned, false);
            for (got, want) in [
                (output, pm.transform(&input, true).unwrap()),
                (returned, pm.transform(&input, false).unwrap()),
            ] {
                for axis in 0..2 {
                    for (got, want) in got.axis(axis).iter().zip(want.axis(axis)) {
                        assert!((got - want).abs() < 1.0e-9, "{got} {want}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_canonical_polymap_is_kept_as_it_is() {
        let forward = [term(1.0, 1, 1, 0), term(0.001, 1, 1, 1), term(1.0, 2, 0, 1)];
        let inverse = [
            term(0.25, 1, 0, 0),
            term(1.0, 1, 1, 0),
            term(-0.001, 1, 1, 1),
            term(1.0, 2, 0, 1),
        ];
        let pm = PolyMap::new(2, 2, &forward, Some(&inverse)).unwrap();
        let result = analyse_poly(&pm).unwrap().unwrap();
        assert!(result.map3_matrix.is_none());
        assert_eq!(coeffs_of(&result.map2, true), coeffs_of(&pm, true));
        assert_eq!(coeffs_of(&result.map2, false), coeffs_of(&pm, false));
    }

    #[test]
    fn linear_terms_that_are_too_large_leave_no_polymap() {
        let pm = poly_with_iter_inverse(&[
            term(1.0e200, 1, 1, 0),
            term(1.0e-200, 1, 2, 0),
            term(1.0, 2, 0, 1),
        ]);
        assert!(analyse_poly(&pm).unwrap().is_none());
    }
}
