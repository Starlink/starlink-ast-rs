// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The arithmetic of splines against their definition, in blocks of every
//! size and in every build that this CPU can run.
//!
//! Ancestor: `ast_tester/testvspline.c`. C checks that nothing beyond a block
//! is written, which the slices here rule out, and uses `long double` for the
//! reference where the platform has one that is longer.

use super::*;

/// The most coefficients on an axis, and the points for each spline.
const MAX_COEFS: usize = 16;
const NPOINT: usize = 200;

const NAMES: [&str; 6] = ["u", "v", "du/dx", "du/dy", "dv/dx", "dv/dy"];
const SIZES: [usize; 10] = [1, 2, 3, 7, 8, 15, 16, 17, 63, 64];

/// C's deterministic sequence of values in [0,1) (SplitMix64).
struct Uniform(u64);

impl Uniform {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^= z >> 31;
        (z >> 11) as f64 / 9007199254740992.0
    }
}

/// The arrangements of the knots on an axis.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Style {
    /// Unevenly spaced, with the first and last k coincident.
    Uneven,
    /// Unevenly spaced throughout.
    Wide,
    /// As `Uneven`, but up to k of the knots in between coincide too, and the
    /// last interval has no width.
    Repeated,
}

struct Knotted {
    kx: usize,
    ky: usize,
    nx: usize,
    ny: usize,
    tx: Vec<f64>,
    ty: Vec<f64>,
    cu: Vec<f64>,
    cv: Vec<f64>,
}

fn make_knots(u: &mut Uniform, k: usize, n: usize, style: Style) -> Vec<f64> {
    let mut x = -3.0;
    let mut t = Vec::new();
    for i in 0..n + k {
        t.push(x);
        if style == Style::Wide || (i >= k - 1 && i < n) {
            x += 0.3 + u.next();
        }
    }
    if style == Style::Repeated {
        let first = k + 1;
        for i in first..n.min(first + k) {
            t[i] = t[first];
        }
        t[n - 1] = t[n];
    }
    t
}

impl Knotted {
    fn new(u: &mut Uniform, [kx, ky]: [usize; 2], [nx, ny]: [usize; 2], style: Style) -> Self {
        let tx = make_knots(u, kx, nx, style);
        let ty = make_knots(u, ky, ny, style);
        let (cu, cv) = (0..nx * ny)
            .map(|_| (20.0 * u.next() - 10.0, 1000.0 * u.next()))
            .unzip();
        Knotted {
            kx,
            ky,
            nx,
            ny,
            tx,
            ty,
            cu,
            cv,
        }
    }

    fn splines(&self) -> Splines<'_> {
        Splines {
            kx: self.kx,
            ky: self.ky,
            nx: self.nx,
            ny: self.ny,
            tx: &self.tx,
            ty: &self.ty,
            cu: &self.cu,
            cv: &self.cv,
        }
    }
}

/// Positions on one axis: the knots, including both limits, and then random
/// ones. The order of the points is different for each value of `step`, which
/// must share no factor with `NPOINT`.
fn make_points(u: &mut Uniform, t: &[f64], k: usize, n: usize, step: usize) -> Vec<f64> {
    let mut x = vec![0.0; NPOINT];
    for i in 0..NPOINT {
        x[i * step % NPOINT] = if k - 1 + i <= n {
            t[k - 1 + i]
        } else {
            t[k - 1] + u.next() * (t[n] - t[k - 1])
        };
    }
    x
}

/// The interval that the definition uses for a position: the last one with a
/// width that starts at or below it.
fn ref_interval(t: &[f64], k: usize, n: usize, x: f64) -> usize {
    (k - 1..n).rfind(|&i| t[i] < t[i + 1] && t[i] <= x).unwrap()
}

/// B-spline `i` of order `k`, with that interval given.
fn ref_basis(t: &[f64], i: usize, k: usize, x: f64, interval: usize) -> f64 {
    if k == 1 {
        return if i == interval { 1.0 } else { 0.0 };
    }
    if i > interval || i + k <= interval {
        return 0.0;
    }
    let mut sum = 0.0;
    if t[i + k - 1] > t[i] {
        sum += (x - t[i]) / (t[i + k - 1] - t[i]) * ref_basis(t, i, k - 1, x, interval);
    }
    if t[i + k] > t[i + 1] {
        sum += (t[i + k] - x) / (t[i + k] - t[i + 1]) * ref_basis(t, i + 1, k - 1, x, interval);
    }
    sum
}

/// Its derivative.
fn ref_slope(t: &[f64], i: usize, k: usize, x: f64, interval: usize) -> f64 {
    if k == 1 {
        return 0.0;
    }
    let mut sum = 0.0;
    if t[i + k - 1] > t[i] {
        sum += ref_basis(t, i, k - 1, x, interval) / (t[i + k - 1] - t[i]);
    }
    if t[i + k] > t[i + 1] {
        sum -= ref_basis(t, i + 1, k - 1, x, interval) / (t[i + k] - t[i + 1]);
    }
    (k - 1) as f64 * sum
}

/// All six outputs at a point, each with the limit on its error.
fn ref_eval(s: &Splines<'_>, x: f64, y: f64) -> [(f64, f64); 6] {
    let ix = ref_interval(s.tx, s.kx, s.nx, x);
    let iy = ref_interval(s.ty, s.ky, s.ny, y);
    let fx = (s.kx - 1) as f64 / (s.tx[ix + 1] - s.tx[ix]);
    let fy = (s.ky - 1) as f64 / (s.ty[iy + 1] - s.ty[iy]);
    let mut sum = [0.0; 6];
    let mut most = [0.0_f64; 2];
    let along_x: Vec<_> = (0..s.nx)
        .map(|i| {
            (
                ref_basis(s.tx, i, s.kx, x, ix),
                ref_slope(s.tx, i, s.kx, x, ix),
            )
        })
        .collect();
    for j in 0..s.ny {
        let by = ref_basis(s.ty, j, s.ky, y, iy);
        let dy = ref_slope(s.ty, j, s.ky, y, iy);
        for (i, &(bx, dx)) in along_x.iter().enumerate() {
            let (cu, cv) = (s.cu[i + s.nx * j], s.cv[i + s.nx * j]);
            let terms = [
                cu * bx * by,
                cv * bx * by,
                cu * dx * by,
                cu * bx * dy,
                cv * dx * by,
                cv * bx * dy,
            ];
            for (sum, term) in sum.iter_mut().zip(terms) {
                *sum += term;
            }
            if i <= ix && i + s.kx > ix && j <= iy && j + s.ky > iy {
                most[0] = most[0].max(cu.abs());
                most[1] = most[1].max(cv.abs());
            }
        }
    }
    let [u, v] = most.map(|most| 50.0 * f64::EPSILON * most);
    let limits = [u, v, u * fx, u * fy, v * fx, v * fy];
    std::array::from_fn(|j| (sum[j], limits[j]))
}

/// A build of the arithmetic, which evaluates a block of up to 64 points with
/// or without the derivatives.
type Eval = fn(&Splines<'_>, &[f64], &[f64], bool, &mut Outputs<BLOCK>);

/// The builds that this CPU can run, with whether each fuses.
fn builds() -> Vec<(&'static str, bool, Eval)> {
    let mut builds: Vec<(&str, bool, Eval)> = vec![("any CPU", HAS_FMA, |s, x, y, deriv, out| {
        let work = &mut Work::new();
        if deriv {
            s.eval_base::<HAS_FMA, true, BLOCK>(x, y, work, out);
        } else {
            s.eval_base::<HAS_FMA, false, BLOCK>(x, y, work, out);
        }
    })];
    #[cfg(target_arch = "x86_64")]
    if crate::vmath::x86_has_avx2_fma() {
        // SAFETY: the CPU has the target features.
        builds.push(("AVX2", true, |s, x, y, deriv, out| unsafe {
            let work = &mut Work::new();
            if deriv {
                s.eval_avx2_fma::<true, BLOCK>(x, y, work, out);
            } else {
                s.eval_avx2_fma::<false, BLOCK>(x, y, work, out);
            }
        }));
    }
    #[cfg(target_arch = "x86_64")]
    if crate::vmath::x86_has_avx512() {
        // SAFETY: the CPU has the target features.
        builds.push(("AVX-512", true, |s, x, y, deriv, out| unsafe {
            let work = &mut Work::new();
            if deriv {
                s.eval_avx512::<true, BLOCK>(x, y, work, out);
            } else {
                s.eval_avx512::<false, BLOCK>(x, y, work, out);
            }
        }));
    }
    let chosen_fuses = builds.last().unwrap().1;
    builds.push(("the CPU's own", chosen_fuses, |s, x, y, deriv, out| {
        let work = &mut Work::new();
        if deriv {
            s.eval::<true, BLOCK>(x, y, work, out);
        } else {
            s.eval::<false, BLOCK>(x, y, work, out);
        }
    }));
    builds
}

/// Evaluate all the points in blocks of `size`.
fn eval_blocks(
    eval: Eval,
    s: &Splines<'_>,
    x: &[f64],
    y: &[f64],
    size: usize,
    deriv: bool,
) -> Vec<Vec<f64>> {
    let mut result = vec![Vec::new(); if deriv { 6 } else { 2 }];
    for (x, y) in x.chunks(size).zip(y.chunks(size)) {
        let mut out = [[0.0; BLOCK]; 6];
        eval(s, x, y, deriv, &mut out);
        for (result, out) in result.iter_mut().zip(&out) {
            result.extend_from_slice(&out[..x.len()]);
        }
    }
    result
}

/// Check one spline against the reference, and every size of block in every
/// build against blocks of one point in a build that treats a multiplication
/// and an addition alike.
fn check_spline(u: &mut Uniform, spline: &Knotted, style: Style) {
    let s = &spline.splines();
    let what = format!("{style:?} knots, orders {} and {}", s.kx, s.ky);
    let builds = builds();
    for sorted in [false, true] {
        let mut x = make_points(u, s.tx, s.kx, s.nx, 7);
        let mut y = make_points(u, s.ty, s.ky, s.ny, 11);
        if sorted {
            x.sort_by(f64::total_cmp);
            y.sort_by(f64::total_cmp);
        }
        for fused in [false, true] {
            let mut same = builds.iter().filter(|build| build.1 == fused).peekable();
            let Some(&&(_, _, first)) = same.peek() else {
                continue;
            };
            let one = eval_blocks(first, s, &x, &y, 1, true);
            for i in 0..NPOINT {
                for (j, (want, limit)) in ref_eval(s, x[i], y[i]).into_iter().enumerate() {
                    assert!(
                        (one[j][i] - want).abs() <= limit,
                        "{what}: {} of point {i} is {:e}, not {want:e}",
                        NAMES[j],
                        one[j][i]
                    );
                }
            }
            for &(name, _, eval) in same {
                for size in SIZES {
                    for deriv in [false, true] {
                        let many = eval_blocks(eval, s, &x, &y, size, deriv);
                        for (j, (many, one)) in many.iter().zip(&one).enumerate() {
                            assert!(
                                many.iter()
                                    .zip(one)
                                    .all(|(a, b)| a.to_bits() == b.to_bits()),
                                "{what}: {} differs in blocks of {size} built for {name}, \
                                 derivatives {deriv}",
                                NAMES[j]
                            );
                        }
                    }
                }
            }
        }

        // The code for any order gives the bits of that for cubics.
        if s.kx == 4 && s.ky == 4 {
            let any: Eval = |s, x, y, _, out| {
                s.kernel::<HAS_FMA, true, BLOCK>(s.kx, s.ky, x, y, &mut Work::new(), out);
            };
            assert_eq!(
                eval_blocks(any, s, &x, &y, BLOCK, true),
                eval_blocks(builds[0].2, s, &x, &y, 1, true),
                "{what}: code for any order"
            );
        }
    }
}

#[test]
fn every_order_and_arrangement_of_knots() {
    const N: usize = MAX_COEFS;
    let mut u = Uniform(1);
    for kx in 1..=MAX_ORDER {
        for ky in 1..=MAX_ORDER {
            for (ncoef, style) in [
                ([N, N - 2], Style::Uneven),
                ([N - 1, N], Style::Wide),
                ([N, N], Style::Repeated),
                ([kx, ky], Style::Uneven),
            ] {
                let spline = Knotted::new(&mut u, [kx, ky], ncoef, style);
                check_spline(&mut u, &spline, style);
            }
        }
    }
}

/// The first estimate and the step of an inverse.
#[test]
fn guess_and_step() {
    const LIMITS: Limits = Limits {
        det_tol: 16.0 * f64::EPSILON,
        min_sum: 1.0e-200,
        max_sum: 1.0e200,
    };
    let mut u = Uniform(1);
    for n in SIZES {
        let want: Vec<f64> = (0..n).map(|_| 100.0 * u.next()).collect();
        let got: Vec<f64> = (0..n).map(|_| 100.0 * u.next()).collect();
        let mut estimate = got.clone();
        guess(&want, &mut estimate);
        for i in 0..n {
            assert_eq!(estimate[i], want[i] + want[i] - got[i], "point {i} of {n}");
        }

        // Every seventh is singular, and others are tiny, huge or infinite.
        let mut f = [[0.0; BLOCK]; 6];
        for row in &mut f {
            row[..n].fill_with(|| 2.0 * u.next() - 1.0);
        }
        for i in 0..n {
            let scale = match i % 7 {
                2 => {
                    f[4][i] = 2.0 * f[2][i];
                    f[5][i] = 2.0 * f[3][i];
                    1.0
                }
                3 => 1.0e-101,
                4 => 1.0e101,
                5 => f64::INFINITY,
                _ => 1.0,
            };
            for row in &mut f[2..] {
                row[i] *= scale;
            }
        }
        let (mut dx, mut dy, mut solved) = ([0.0; BLOCK], [0.0; BLOCK], [false; BLOCK]);
        step(n, &f, &LIMITS, &mut dx, &mut dy, &mut solved);
        for i in 0..n {
            assert_eq!(solved[i], [0, 1, 6].contains(&(i % 7)), "point {i} of {n}");
            if solved[i] {
                let tol = 1.0e-14 * (1.0 + dx[i].abs() + dy[i].abs());
                let u = f[2][i] * dx[i] + f[3][i] * dy[i];
                let v = f[4][i] * dx[i] + f[5][i] * dy[i];
                assert!((u - f[0][i]).abs() <= tol, "point {i} of {n}: {u}");
                assert!((v - f[1][i]).abs() <= tol, "point {i} of {n}: {v}");
            }
        }
    }
}
