// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! What `testpolymapblock.c`, `testchebymapblock.c` and
//! `testmatrixmapblock.c` in `ast_tester/` share: a Mapping must give the
//! same results however many points it transforms at once.
//!
//! Divergences from the C tests:
//! - C checks that one call raises no floating-point exception that small
//!   calls do not. The Rust standard library cannot read those flags, so that
//!   check is not made.
//! - C transforms in place, with an output array that is also an input. The
//!   Rust API takes the inputs shared and the outputs exclusively, so the
//!   compiler refuses it.

use starlink_ast::coords::{Points, PointsMut};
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

/// Transform points in one call and in calls of `chunk` points, require
/// every output to agree bit for bit, and return the outputs.
pub fn check_agree(
    what: &str,
    map: &dyn Mapping,
    axes: &[Vec<f64>],
    forward: bool,
    chunk: usize,
) -> Vec<Vec<f64>> {
    let npoint = axes[0].len();
    let one = tran(map, axes, forward, npoint);
    let many = tran(map, axes, forward, chunk);
    for (i, (a, b)) in one.iter().zip(&many).enumerate() {
        for (point, (a, b)) in a.iter().zip(b).enumerate() {
            assert!(
                a.to_bits() == b.to_bits(),
                "{what}: output {} of point {point} is {a:e} in one call of {npoint} points and \
                 {b:e} in calls of {chunk}",
                i + 1
            );
        }
    }
    one
}
