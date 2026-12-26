// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Time a Mapping's two paths against each other: `transform_into` on points
//! whose bad values are `BAD_VALUE`, and `transform_into_nan` on the same
//! points with NaN in their place.
//!
//! Neither path converts anything, so this is what each costs a caller whose
//! data already uses its bad value. The NaN path makes no test that the other
//! does not, so it should never be the slower one.

use std::cell::RefCell;
use std::time::Duration;

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::mappings::Mapping;

use crate::cases::Case;
use crate::compare::{CONFIRM_RUNS, SLOWDOWN_THRESHOLD};
use crate::load::{Loaded, load_fixture};
use crate::oracle::Section;
use crate::points::{rows_to_pointset, select_rows};
use crate::timing::measure;

/// The points of one timing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    /// How many points.
    pub n: usize,
    /// Whether half of them, scattered at random, are made bad in every
    /// coordinate. Scattered bad points are the worst case for a kernel that
    /// branches on them, since the branches cannot be predicted.
    pub half_bad: bool,
}

/// The shapes every case is timed at: one point, a short run and a long one
/// of the oracle's own points, and the long one with half its points bad.
pub const SHAPES: [Shape; 4] = [
    Shape {
        n: 1,
        half_bad: false,
    },
    Shape {
        n: 100,
        half_bad: false,
    },
    Shape {
        n: 65_536,
        half_bad: false,
    },
    Shape {
        n: 65_536,
        half_bad: true,
    },
];

/// One case's times on the two paths, the fastest sample of each, in
/// nanoseconds per point.
#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    /// The fixture.
    pub case: String,
    /// `forward` or `inverse`.
    pub dir: &'static str,
    /// The points timed.
    pub shape: Shape,
    /// The time of `transform_into`.
    pub bad: f64,
    /// The time of `transform_into_nan`.
    pub nan: f64,
}

impl Pair {
    /// Whether the NaN path is slower than the other by more than
    /// [`SLOWDOWN_THRESHOLD`].
    pub fn nan_is_slower(&self) -> bool {
        self.nan > self.bad * (1.0 + SLOWDOWN_THRESHOLD)
    }
}

impl std::fmt::Display for Pair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} {} N={}{}: BAD {:.3}, NaN {:.3} ns/pt ({:+.0}%)",
            self.case,
            self.dir,
            self.shape.n,
            if self.shape.half_bad { " half bad" } else { "" },
            self.bad,
            self.nan,
            100.0 * (self.nan / self.bad - 1.0)
        )
    }
}

/// Whether point `i` is one of the scattered half that is made bad: a bit of
/// a mixing function of `i`, which has no period a branch predictor could
/// learn.
fn scattered(i: usize) -> bool {
    let h = (i as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (h ^ (h >> 31)) & 1 == 1
}

/// The points of `s` in `shape`, with `BAD_VALUE` for bad, and the same with
/// NaN.
fn points(s: &Section, shape: Shape) -> Result<(PointSet, PointSet), String> {
    let rows = select_rows(s, shape.n)?;
    let mut bad = rows_to_pointset(s, &rows);
    let mut nan = PointSet::zeros(shape.n, s.nin);
    for j in 0..s.nin {
        for (i, (b, x)) in bad.axis_mut(j).iter_mut().zip(nan.axis_mut(j)).enumerate() {
            if shape.half_bad && scattered(i) {
                *b = BAD_VALUE;
            }
            *x = if *b == BAD_VALUE { f64::NAN } else { *b };
        }
    }
    Ok((bad, nan))
}

/// Time `map`, the Mapping of `s`, on both paths, a sample of each in turn.
///
/// Where an array lies in memory can change a cheap transform's time by more
/// than the paths differ. Both write to the same array, and `swapped` puts
/// each path's points in the array that otherwise holds the other's.
fn time(
    map: &dyn Mapping,
    s: &Section,
    shape: Shape,
    samples: usize,
    swapped: bool,
) -> Result<Pair, String> {
    let dir = if s.forward { "forward" } else { "inverse" };
    let (mut bad, mut nan) = points(s, shape)?;
    if swapped {
        for j in 0..s.nin {
            bad.axis_mut(j).swap_with_slice(nan.axis_mut(j));
        }
        std::mem::swap(&mut bad, &mut nan);
    }
    let out = RefCell::new(PointSet::zeros(shape.n, s.nout));
    let why = |e: starlink_ast::error::AstError| format!("{} {dir}: {e}", s.relpath);
    let stats = measure(
        Duration::ZERO,
        samples,
        shape.n,
        &mut [
            &mut || {
                map.transform_into(bad.as_points(), s.forward, out.borrow_mut().as_points_mut())
                    .map_err(why)
            },
            &mut || {
                map.transform_into_nan(nan.as_points(), s.forward, out.borrow_mut().as_points_mut())
                    .map_err(why)
            },
        ],
    )?;
    Ok(Pair {
        case: s.relpath.clone(),
        dir,
        shape,
        bad: stats[0].min_ns_per_point,
        nan: stats[1].min_ns_per_point,
    })
}

/// Time every case at every one of [`SHAPES`]. Where the NaN path is slower,
/// it is timed again up to [`CONFIRM_RUNS`] times with more samples, the two
/// paths' arrays changing places each time, and the first timing that does not
/// show it is the one kept. A case that cannot be timed gives an `Err` naming
/// it.
pub fn time_paths(cases: &[Case]) -> Vec<Result<Pair, String>> {
    const SAMPLES: usize = 5;
    let mut out = Vec::new();
    for case in cases {
        let s = &case.section;
        let obj = match load_fixture(&case.root, &s.relpath) {
            Ok(Loaded::Mapping(obj)) => obj,
            Ok(Loaded::Untransformable(why)) => {
                out.push(Err(format!("{}: {why}", s.relpath)));
                continue;
            }
            Err(e) => {
                out.push(Err(format!("{}: {e}", s.relpath)));
                continue;
            }
        };
        let map = obj.as_mapping().expect("loaded as a Mapping");
        for shape in SHAPES {
            let mut pair = time(map, s, shape, SAMPLES, false);
            for run in 0..CONFIRM_RUNS {
                if !pair.as_ref().is_ok_and(Pair::nan_is_slower) {
                    break;
                }
                pair = time(map, s, shape, 4 * SAMPLES, run % 2 == 0);
            }
            out.push(pair);
        }
    }
    out
}

/// The geometric mean of the NaN path's time over the other's at `shape`,
/// and how many timings it is of.
pub fn mean_ratio(pairs: &[Pair], shape: Shape) -> (f64, usize) {
    let logs: Vec<f64> = pairs
        .iter()
        .filter(|p| p.shape == shape)
        .map(|p| (p.nan / p.bad).ln())
        .collect();
    (
        (logs.iter().sum::<f64>() / logs.len() as f64).exp(),
        logs.len(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section() -> Section {
        Section {
            relpath: "t.map".into(),
            nin: 2,
            nout: 2,
            forward: true,
            inputs: vec![vec![1.0, BAD_VALUE], vec![2.0, 3.0]],
            outputs: vec![vec![1.0, BAD_VALUE], vec![2.0, 3.0]],
        }
    }

    #[test]
    fn the_two_paths_get_the_same_points_in_their_own_bad_value() {
        for half_bad in [false, true] {
            let (bad, nan) = points(&section(), Shape { n: 1000, half_bad }).unwrap();
            let mut nbad = [0; 2];
            for (j, count) in nbad.iter_mut().enumerate() {
                for (&b, &x) in bad.axis(j).iter().zip(nan.axis(j)) {
                    assert!(b == x || (b == BAD_VALUE && x.is_nan()));
                    *count += usize::from(x.is_nan());
                }
            }
            if half_bad {
                // The first axis is bad in every second row as well.
                assert!((700..800).contains(&nbad[0]), "{nbad:?}");
                assert!((450..550).contains(&nbad[1]), "{nbad:?}");
            } else {
                assert_eq!(nbad, [500, 0]);
            }
        }
    }

    #[test]
    fn only_a_nan_path_beyond_the_threshold_is_slower() {
        let pair = |nan| Pair {
            case: "t.map".into(),
            dir: "forward",
            shape: SHAPES[0],
            bad: 10.0,
            nan,
        };
        assert!(!pair(8.0).nan_is_slower());
        assert!(!pair(10.9).nan_is_slower());
        assert!(pair(11.1).nan_is_slower());
        let (mean, n) = mean_ratio(&[pair(5.0), pair(20.0)], SHAPES[0]);
        assert!((mean - 1.0).abs() < 1e-12 && n == 2, "{mean} {n}");
    }

    #[test]
    fn every_shape_of_a_case_is_timed_on_both_paths() {
        let mut cases = crate::cases::load_set("bench").unwrap();
        cases.truncate(1);
        let pairs = time_paths(&cases);
        assert_eq!(pairs.len(), SHAPES.len());
        for (pair, shape) in pairs.iter().zip(SHAPES) {
            let p = pair.as_ref().unwrap();
            assert!(p.shape == shape && p.bad > 0.0 && p.nan > 0.0, "{p}");
        }
    }
}
