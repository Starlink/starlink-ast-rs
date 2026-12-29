// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! What `testpolymapblock.c`, `testchebymapblock.c`, `testmatrixmapblock.c`
//! and `testsphmapblock.c` in `ast_tester/` share: a Mapping must give the
//! same results however many points it transforms at once.
//!
//! Divergences from the C tests:
//! - C checks that one call raises no floating-point exception that small
//!   calls do not. The Rust standard library cannot read those flags, so that
//!   check is not made.
//! - C transforms in place, with an output array that is also an input. The
//!   Rust API takes the inputs shared and the outputs exclusively, so the
//!   compiler refuses it.
//!
//! [`check_agree`] also requires `transform_into_nan`, which C does not have,
//! to give the same results.

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::{Points, PointsMut};
use starlink_ast::from_native_string;
use starlink_ast::mappings::{Mapping, PolyTerm};

/// C's deterministic sequence of values, a linear congruential generator.
pub struct Uniform(u64);

impl Uniform {
    /// The sequence from C's seed.
    pub fn new() -> Self {
        Uniform(42)
    }

    /// The next `n` values, each in `[lo, hi)`.
    pub fn fill(&mut self, n: usize, lo: f64, hi: f64) -> Vec<f64> {
        (0..n)
            .map(|_| {
                self.0 = self
                    .0
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                lo + (hi - lo) * ((self.0 >> 11) as f64 / 9007199254740992.0)
            })
            .collect()
    }
}

/// Coefficients from C's table, whose rows are the coefficient, the output
/// and the power of each of `nin` inputs.
pub fn terms(nin: usize, table: &[f64]) -> Vec<PolyTerm> {
    table
        .chunks_exact(nin + 2)
        .map(|row| PolyTerm {
            coeff: row[0],
            out_axis: row[1] as usize,
            powers: row[2..].iter().map(|&p| p as usize).collect(),
        })
        .collect()
}

/// Transform points, held as one array per axis, in calls of at most `chunk`
/// points each.
pub fn tran(map: &dyn Mapping, axes: &[Vec<f64>], forward: bool, chunk: usize) -> Vec<Vec<f64>> {
    let npoint = axes[0].len();
    let nout = if forward { map.nout() } else { map.nin() };
    let mut out = vec![vec![0.0; npoint]; nout];
    for start in (0..npoint).step_by(chunk) {
        let end = npoint.min(start + chunk);
        let input = Points::new(axes.iter().map(|a| &a[start..end])).unwrap();
        let output = PointsMut::new(out.iter_mut().map(|a| &mut a[start..end])).unwrap();
        map.transform_into(input, forward, output).unwrap();
    }
    out
}

/// [`tran`] through `transform_into_nan`: a bad input is given as NaN, and a
/// NaN output returned as `BAD_VALUE`. An output of `BAD_VALUE` itself, which
/// that function must not write, is returned as NaN.
fn tran_nan(map: &dyn Mapping, axes: &[Vec<f64>], forward: bool, chunk: usize) -> Vec<Vec<f64>> {
    let each = |axes: &[Vec<f64>], convert: fn(f64) -> f64| -> Vec<Vec<f64>> {
        axes.iter()
            .map(|a| a.iter().copied().map(convert).collect())
            .collect()
    };
    let axes = each(axes, |v| if v == BAD_VALUE { f64::NAN } else { v });
    let npoint = axes[0].len();
    let nout = if forward { map.nout() } else { map.nin() };
    let mut out = vec![vec![0.0; npoint]; nout];
    for start in (0..npoint).step_by(chunk) {
        let end = npoint.min(start + chunk);
        let input = Points::new(axes.iter().map(|a| &a[start..end])).unwrap();
        let output = PointsMut::new(out.iter_mut().map(|a| &mut a[start..end])).unwrap();
        map.transform_into_nan(input, forward, output).unwrap();
    }
    each(&out, |v| match v {
        BAD_VALUE => f64::NAN,
        v if v.is_nan() => BAD_VALUE,
        v => v,
    })
}

/// Transform points in one call and in calls of `chunk` points, through
/// `transform_into` and through `transform_into_nan`, require every output to
/// agree bit for bit, and return the outputs.
pub fn check_agree(
    what: &str,
    map: &dyn Mapping,
    axes: &[Vec<f64>],
    forward: bool,
    chunk: usize,
) -> Vec<Vec<f64>> {
    let npoint = axes[0].len();
    let one = tran(map, axes, forward, npoint);
    let others = [
        (chunk, "", tran(map, axes, forward, chunk)),
        (
            npoint,
            " with NaN for bad",
            tran_nan(map, axes, forward, npoint),
        ),
        (
            chunk,
            " with NaN for bad",
            tran_nan(map, axes, forward, chunk),
        ),
    ];
    for (size, how, other) in &others {
        for (i, (a, b)) in one.iter().zip(other).enumerate() {
            for (point, (a, b)) in a.iter().zip(b).enumerate() {
                assert!(
                    a.to_bits() == b.to_bits(),
                    "{what}: output {} of point {point} is {a:e} in one call of {npoint} points \
                     and {b:e} in calls of {size}{how}",
                    i + 1
                );
            }
        }
    }
    one
}

/// Require the iterative inverse of `map` to give the same bits after `map`
/// has been used, copied, written and read back, and inverted twice.
/// `text` is `map` as Native text.
pub fn check_inverse_after_use(map: &(impl Mapping + Clone), text: &str, axes: &[Vec<f64>]) {
    let npoint = axes[0].len();
    let first = tran(map, axes, false, npoint);
    let mut inverted = map.clone();
    inverted.invert();
    assert!(tran(&inverted, axes, true, npoint) == first, "inverted");
    inverted.invert();
    let read = from_native_string(text).unwrap();
    let others: [(&str, &dyn Mapping); 4] = [
        ("again", map),
        ("copy", &map.clone()),
        ("read back", read.as_mapping().unwrap()),
        ("inverted twice", &inverted),
    ];
    for (what, other) in others {
        assert!(tran(other, axes, false, npoint) == first, "{what}");
    }
}
