// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Time a transform: repeat it until a time budget is filled and report the
//! median and minimum time per point.

use std::time::{Duration, Instant};

/// Per-point timing of one engine on one case, direction and point count.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stats {
    /// The median over samples of the time per point, in nanoseconds.
    pub median_ns_per_point: f64,
    /// The fastest sample's time per point, in nanoseconds.
    pub min_ns_per_point: f64,
    /// How many samples were taken.
    pub samples: usize,
}

/// One timed operation: a single transform call.
pub type Op<'a> = &'a mut dyn FnMut() -> Result<(), String>;

/// The shortest a sample may be; calls are repeated within a sample until
/// it is at least this long, so the clock's resolution does not dominate.
const MIN_SAMPLE: Duration = Duration::from_millis(1);

/// Time each of `ops` on `npoint` points, taking samples in rounds (every op
/// once per round, in order) until `budget` has passed and every op has at
/// least `min_samples` samples. Rounds keep drift from favoring one op.
pub fn measure(
    budget: Duration,
    min_samples: usize,
    npoint: usize,
    ops: &mut [Op<'_>],
) -> Result<Vec<Stats>, String> {
    let start = Instant::now();
    measure_by(|| start.elapsed(), budget, min_samples, npoint, ops)
}

/// [`measure`] by `clock`, which gives the time since some fixed moment.
fn measure_by(
    clock: impl Fn() -> Duration,
    budget: Duration,
    min_samples: usize,
    npoint: usize,
    ops: &mut [Op<'_>],
) -> Result<Vec<Stats>, String> {
    let mut reps = vec![1usize; ops.len()];
    for (k, op) in ops.iter_mut().enumerate() {
        loop {
            let t = clock();
            for _ in 0..reps[k] {
                op()?;
            }
            if clock() - t >= MIN_SAMPLE || reps[k] >= 1 << 24 {
                break;
            }
            reps[k] *= 2;
        }
    }
    let mut samples: Vec<Vec<f64>> = vec![Vec::new(); ops.len()];
    let start = clock();
    while samples.iter().any(|s| s.len() < min_samples) || clock() - start < budget {
        for (k, op) in ops.iter_mut().enumerate() {
            let t = clock();
            for _ in 0..reps[k] {
                op()?;
            }
            samples[k].push((clock() - t).as_nanos() as f64 / (reps[k] * npoint.max(1)) as f64);
        }
    }
    Ok(samples
        .into_iter()
        .map(|mut s| {
            s.sort_by(f64::total_cmp);
            Stats {
                median_ns_per_point: s[s.len() / 2],
                min_ns_per_point: s[0],
                samples: s.len(),
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// Time an op by a clock that only the op moves, by the next of `costs`
    /// at each call and by the last of them once they run out.
    ///
    /// How long real work takes varies several times over from one moment to
    /// the next on a loaded machine, so no bound on it holds everywhere.
    fn measure_costs(budget: Duration, min_samples: usize, npoint: usize, costs: &[u64]) -> Stats {
        let now = Cell::new(Duration::ZERO);
        let mut calls = 0;
        let mut op = || -> Result<(), String> {
            let micros = costs[calls.min(costs.len() - 1)];
            now.set(now.get() + Duration::from_micros(micros));
            calls += 1;
            Ok(())
        };
        measure_by(|| now.get(), budget, min_samples, npoint, &mut [&mut op]).unwrap()[0]
    }

    #[test]
    fn measure_reports_per_point_time() {
        // A call takes 100 µs, so a sample needs 16 of them to last a
        // millisecond. Its time is spread over those calls and the points.
        for (npoint, ns_per_point) in [(1, 100_000.0), (1000, 100.0)] {
            let stats = measure_costs(Duration::ZERO, 5, npoint, &[100]);
            assert_eq!(
                stats,
                Stats {
                    median_ns_per_point: ns_per_point,
                    min_ns_per_point: ns_per_point,
                    samples: 5,
                }
            );
        }
    }

    #[test]
    fn measure_reports_the_median_and_the_fastest_sample() {
        // Each call is long enough to be a sample. The first sets the number
        // of calls in a sample and is not one itself.
        let stats = measure_costs(Duration::ZERO, 3, 1, &[2_000, 9_000, 1_000, 4_000]);
        assert_eq!(
            stats,
            Stats {
                median_ns_per_point: 4_000_000.0,
                min_ns_per_point: 1_000_000.0,
                samples: 3,
            }
        );
    }

    #[test]
    fn measure_samples_until_the_budget_has_passed() {
        let stats = measure_costs(Duration::from_millis(20), 5, 1, &[2_000]);
        assert_eq!(stats.samples, 10);
    }

    #[test]
    fn measure_reads_the_real_clock() {
        // A sleep may last far longer than asked for, but never less.
        let mut nap = || -> Result<(), String> {
            std::thread::sleep(Duration::from_millis(2));
            Ok(())
        };
        let stats = measure(Duration::ZERO, 1, 1, &mut [&mut nap]).unwrap()[0];
        assert!(stats.min_ns_per_point >= 2e6, "{stats:?}");
    }

    #[test]
    fn measure_propagates_an_error() {
        let mut f = || -> Result<(), String> { Err("boom".into()) };
        assert!(measure(Duration::from_millis(5), 1, 1, &mut [&mut f]).is_err());
    }

    #[test]
    fn measure_alternates_engines() {
        let order = std::cell::RefCell::new(Vec::new());
        let mut a = || -> Result<(), String> {
            order.borrow_mut().push('a');
            Ok(())
        };
        let mut b = || -> Result<(), String> {
            order.borrow_mut().push('b');
            Ok(())
        };
        let stats = measure(Duration::from_millis(5), 3, 1, &mut [&mut a, &mut b]).unwrap();
        assert_eq!(stats.len(), 2);
        let o = order.borrow();
        // Both run in every round, a then b.
        assert!(o.windows(2).any(|w| w == ['a', 'b']) && o.windows(2).any(|w| w == ['b', 'a']));
    }
}
