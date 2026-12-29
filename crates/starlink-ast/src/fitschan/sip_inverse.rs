// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Fit a polynomial to the inverse of a SIP distortion.
// C: `SIPInverse` (fitschan.c:31702), which `SIPMapping` calls when a header
// is read and `SIPIntWorld` when one is written.

use crate::coords::PointSet;
use crate::error::AstResult;
use crate::mappings::{Mapping, PolyMap};

/// The largest acceptable error of the fit, in pixels.
const MAX_ERROR: f64 = 0.01;
/// The number of test positions on each axis.
const NTEST: usize = 21;

/// A copy of the 2-input, 2-output `polymap` that has a polynomial for its
/// inverse transformation, fitted to the forward transformation over the box
/// `lbnd` to `ubnd` of input positions, or `None` if there is no good fit.
///
/// The inputs are offsets in pixels from the reference pixel. The error of a
/// fitted polynomial increases rapidly outside the box.
///
/// The accuracy that [`PolyMap::poly_tran`] finds is an average over the
/// positions used to make the fit. So the fit is checked at the points of a
/// finer grid that includes the edges and corners, where the error is largest,
/// and rejected if it is wrong by more than 0.01 of a pixel at any of them.
pub(crate) fn sip_inverse(
    polymap: &PolyMap,
    lbnd: &[f64; 2],
    ubnd: &[f64; 2],
) -> AstResult<Option<PolyMap>> {
    let Some(fitted) = polymap.poly_tran(false, 0.0001, MAX_ERROR, 7, lbnd, ubnd)? else {
        return Ok(None);
    };

    let position = |axis: usize, i: usize| {
        lbnd[axis] + i as f64 * (ubnd[axis] - lbnd[axis]) / (NTEST - 1) as f64
    };
    let input = PointSet::from_rows(
        (0..NTEST * NTEST).map(|i| [position(0, i % NTEST), position(1, i / NTEST)]),
    );
    let output = polymap.transform(&input, true)?;
    let returned = fitted.transform(&output, false)?;

    // A bad value is so large that the distance is not acceptable.
    let good = (0..input.npoint()).all(|i| {
        let error = |axis: usize| returned.axis(axis)[i] - input.axis(axis)[i];
        crate::math::hypot(error(0), error(1)) <= MAX_ERROR
    });
    Ok(good.then_some(fitted))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mappings::PolyTerm;

    /// `x + quadratic*x*x` on the first axis and `y` on the second.
    fn distortion(quadratic: f64) -> PolyMap {
        let term = |coeff, out_axis, powers: [usize; 2]| PolyTerm {
            coeff,
            out_axis,
            powers: powers.to_vec(),
        };
        let terms = [
            term(1.0, 1, [1, 0]),
            term(quadratic, 1, [2, 0]),
            term(1.0, 2, [0, 1]),
        ];
        PolyMap::new(2, 2, &terms, None).unwrap()
    }

    #[test]
    fn a_small_distortion_has_a_polynomial_inverse() {
        let fitted = sip_inverse(&distortion(1.0e-6), &[-500.0; 2], &[500.0; 2])
            .unwrap()
            .expect("a fit");
        assert!(!fitted.iter_inverse());
        let output = PointSet::from_rows([[500.0 + 0.25, -500.0]]);
        let input = fitted.transform(&output, false).unwrap();
        assert!((input.axis(0)[0] - 500.0).abs() < 1.0e-3);
        assert!((input.axis(1)[0] + 500.0).abs() < 1.0e-3);
    }

    #[test]
    fn a_distortion_that_folds_the_image_has_none() {
        // The derivative on the first axis is zero at x = -250.
        let fitted = sip_inverse(&distortion(2.0e-3), &[-500.0; 2], &[500.0; 2]).unwrap();
        assert!(fitted.is_none());
    }
}
