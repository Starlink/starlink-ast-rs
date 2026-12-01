// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The geometry of every grid line a Plot draws, checked against the Mapping.
//!
//! Ported from `reference/starlink-ast/ast_tester/testgridgeom.c`.
//! Each row of `fixtures/plot/geometry.txt` is drawn as `testgrid.c` draws
//! it, with `Border=0` (the border follows the edge of the valid region, not
//! a grid line), into a backend that records every polyline, and the
//! polylines are judged against the Plot's own Mapping, so the checks hold
//! on every platform however the curves are segmented.
//!
//! Check A: every drawn segment lies on a grid line. Both ends of each
//! segment at least `TINY` Tol long are mapped into the current Frame. For
//! each axis in turn the segment is assumed to lie on the line along which
//! that axis is constant; the line's value is read from the end whose value
//! agrees better with the value at the midpoint of the segment. The line is
//! sampled at `NSUB + 1` values of the other axis between the ends, the
//! samples are mapped back to graphics coordinates, and the first and last
//! must land within `RTRIP` Tol of the ends or the hypothesis is dropped.
//! The residual is the distance from the midpoint of the segment to the
//! polyline through the samples, where a sub-chord more than five times the
//! median and longer than `TINY` Tol is a jump in the mapping, such as the
//! gap between two HPX facets, measured to its ends instead. The smaller
//! residual of the two hypotheses must not exceed `KRES` Tol.
//!
//! Check B: every grid line is drawn where it is visible, when the Plot's
//! Grid attribute is on. The values found by check A are clustered into
//! lines on each axis; a cluster is a line when its own segments within a
//! single polyline add up to at least a couple of major tick lengths and,
//! when the Plot's Gap for the axis is known and its ticks are linear, when
//! its value is a multiple of that gap. Each line is sampled at `NCOV`
//! values of the other axis over the range seen in the plotting area, and
//! every sample inside the graphics box must have a segment of the same
//! line within `KCOV` Tol of it; samples next to a jump in the mapping or on
//! a boundary of the projection are not counted. A run of uncovered samples
//! longer than `KRUN` Tol is a gap, and every multiple of the gap strictly
//! between the lowest and highest line on an axis of which a couple of tick
//! lengths would be visible must also be a line.
//!
//! Tol is the Plot's Tol attribute times the larger side of the graphics
//! box. Crv accepts a lateral deviation of up to Tol/sqrt(2), the largest
//! legitimate residual seen over every projection WcsMap supports is 0.46
//! Tol, and a straight line across a gap in the sky scores from 0.8 Tol
//! upwards, so `KRES` is 0.75.
//!
//! Divergences from the C:
//!
//! - Six oblique rows with a Galactic grid are gated on Linux only
//!   (`GRIDGEOM_EXCLUDED_OFF_LINUX`): the port's grid for them aborts with
//!   too many breaks on macOS, where C draws it. Two companions keep the
//!   list honest: on Linux the rows pass, off Linux they still abort.
//! - One test runs every row, in parallel threads, and names the rows that
//!   fail at their level, where C runs one ctest per row. The table costs
//!   about two CPU-minutes in a debug build: 32 s on four cores, 64 s on
//!   two.
//! - The used `Grid`, `Gap` and `LogTicks` are read through
//!   `Plot::used_values`, which works the grid out again without drawing,
//!   where C reads them back from the Plot after `astGrid`.
//! - The `GRIDGEOM_DROP` and `GRIDGEOM_HOP` self-tests are the tests
//!   `dropping_the_longest_polyline_is_seen` and
//!   `a_chord_across_an_invalid_region_fails_check_a`; `GRIDGEOM_DEBUG` is
//!   not ported. A hop whose end has no graphics position is an error
//!   rather than a note.
//! - The summary line is held in an `Outcome` and printed only on failure.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::error::AstResult;
use starlink_ast::frames::{Frame, FrameRef, SkyFrame};
use starlink_ast::grf::LogGrf;
use starlink_ast::mappings::Mapping;
use starlink_ast::plot::{Draw, Plot, UsedValues};

use crate::common::plot::{
    GeometryRow, Level, RecordingGrf, apply_settings, fixture_plot, geometry_rows,
};

/// Sub-samples of the true curve between the ends of a segment.
const NSUB: usize = 8;
/// Largest acceptable residual, in units of Tol.
const KRES: f64 = 0.75;
/// Segments shorter than this, in units of Tol, are not checked.
const TINY: f64 = 0.25;
/// Largest acceptable round-trip error of a segment end, in units of Tol.
const RTRIP: f64 = 0.25;
/// Samples along each grid line in check B.
const NCOV: usize = 3000;
/// A sample is covered by a segment of its line within this, in units of Tol.
const KCOV: f64 = 2.0;
/// A run of uncovered samples longer than this, in units of Tol, is a gap.
const KRUN: f64 = 3.0;
/// A cluster is a line when one polyline of its own holds at least the
/// larger of `KLINE` Tol and `KTICK` default major tick lengths (0.015 of
/// the plot).
const KLINE: f64 = 5.0;
const KTICK: f64 = 2.5;
/// Detail lines kept before the summary.
const MAXDETAIL: usize = 12;
/// Degrees to radians.
const DD2R: f64 = std::f64::consts::PI / 180.0;

/// Rows the gate runs only on Linux, each with the reason: on macOS the
/// port's grid for them aborts with `ErrorCode::Cvbrk` where the C library,
/// whose products clang fuses there, draws it. The port's and C's call logs
/// for these rows are identical on Linux, where
/// `excluded_geometry_rows_pass_on_linux` keeps gating them, and
/// `excluded_geometry_rows_still_fail_off_linux` fails once one of them
/// draws elsewhere, so that the exclusion is removed.
const GRIDGEOM_EXCLUDED_OFF_LINUX: &[(&str, &str)] = &[
    (
        "cyp-oblique-galactic",
        "its grid aborts with Cvbrk (more than 1000 breaks in a curve) on macOS: the Galactic meridian through the reference point lies on the projection's native seam at longitude 180, where the edge a point lands on is the sign of a rounding residual in the rotated direction cosines; glibc changes that sign a few times along the curve, Apple's libm densely",
    ),
    (
        "mer-oblique-galactic",
        "its grid aborts with Cvbrk (more than 1000 breaks in a curve) on macOS: the Galactic meridian through the reference point lies on the projection's native seam at longitude 180, where the edge a point lands on is the sign of a rounding residual in the rotated direction cosines; glibc changes that sign a few times along the curve, Apple's libm densely",
    ),
    (
        "cop-oblique-galactic",
        "its grid aborts with Cvbrk (more than 1000 breaks in a curve) on macOS: the Galactic meridian through the reference point lies on the projection's native seam at longitude 180, where the edge a point lands on is the sign of a rounding residual in the rotated direction cosines; glibc changes that sign a few times along the curve, Apple's libm densely",
    ),
    (
        "cod-oblique-galactic",
        "its grid aborts with Cvbrk (more than 1000 breaks in a curve) on macOS: the Galactic meridian through the reference point lies on the projection's native seam at longitude 180, where the edge a point lands on is the sign of a rounding residual in the rotated direction cosines; glibc changes that sign a few times along the curve, Apple's libm densely",
    ),
    (
        "coo-oblique-galactic",
        "its grid aborts with Cvbrk (more than 1000 breaks in a curve) on macOS: the Galactic meridian through the reference point lies on the projection's native seam at longitude 180, where the edge a point lands on is the sign of a rounding residual in the rotated direction cosines; glibc changes that sign a few times along the curve, Apple's libm densely",
    ),
    (
        "hpx-oblique-galactic",
        "its grid aborts with Cvbrk (more than 1000 breaks in a curve) on macOS: the Galactic meridian through the reference point lies on the projection's native seam at longitude 180, where the edge a point lands on is the sign of a rounding residual in the rotated direction cosines; glibc changes that sign a few times along the curve, Apple's libm densely",
    ),
];

/// The polylines drawn, as the Line function receives them.
// C: Record.
struct Record {
    x: Vec<f64>,
    y: Vec<f64>,
    /// The first vertex of each polyline, and one past the last.
    start: Vec<usize>,
}

impl Record {
    fn npoly(&self) -> usize {
        self.start.len() - 1
    }

    fn nv(&self) -> usize {
        self.x.len()
    }

    /// Append a polyline; one of no vertices is not recorded.
    // C: RecordLine.
    fn add(&mut self, points: impl IntoIterator<Item = (f64, f64)>) {
        let before = self.x.len();
        for (x, y) in points {
            self.x.push(x);
            self.y.push(y);
        }
        if self.x.len() > before {
            self.start.push(self.x.len());
        }
    }

    fn from_grf(grf: &RecordingGrf) -> Record {
        let mut rec = Record {
            x: Vec::new(),
            y: Vec::new(),
            start: vec![0],
        };
        for poly in &grf.polylines {
            rec.add(poly.iter().copied());
        }
        rec
    }

    /// Remove the longest polyline.
    // C: DropLongest.
    fn drop_longest(&mut self) {
        let mut best = -1.0;
        let mut drop = None;
        for p in 0..self.npoly() {
            let len: f64 = (self.start[p]..self.start[p + 1].saturating_sub(1))
                .map(|k| (self.x[k + 1] - self.x[k]).hypot(self.y[k + 1] - self.y[k]))
                .sum();
            if len > best {
                best = len;
                drop = Some(p);
            }
        }
        let Some(drop) = drop else { return };
        let (from, to) = (self.start[drop], self.start[drop + 1]);
        let n = to - from;
        self.x.drain(from..to);
        self.y.drain(from..to);
        for p in drop..self.npoly() {
            self.start[p] = self.start[p + 1] - n;
        }
        self.start.pop();
    }
}

/// What is known about each segment after check A.
// C: Classify.
struct Classify {
    /// The first and second vertex of each segment.
    a: Vec<usize>,
    b: Vec<usize>,
    /// The polyline holding the segment.
    poly: Vec<usize>,
    /// The constant axis (0 or 1), or `None`.
    axis: Vec<Option<usize>>,
    /// The value of that axis on the line.
    value: Vec<f64>,
    /// The residual, or -1 if not classified.
    residual: Vec<f64>,
    /// The length in graphics coordinates.
    length: Vec<f64>,
}

impl Classify {
    fn nseg(&self) -> usize {
        self.a.len()
    }
}

/// Counts and extremes reported in the summary line.
// C: Stats.
#[derive(Debug, Default)]
pub struct Outcome {
    /// The Plot's Tol attribute.
    pub tol: f64,
    /// Tol in graphics coordinates.
    pub tolg: f64,
    /// Least own-polyline support of a line.
    pub linemin: f64,
    pub nseg: usize,
    pub nclass: usize,
    pub ntiny: usize,
    pub nunmap: usize,
    pub nsing: usize,
    pub namb: usize,
    /// Segments whose residual exceeds `KRES` Tol.
    pub nflag: usize,
    /// Largest residual, in graphics coordinates.
    pub maxres: f64,
    /// Was the Grid attribute on?
    pub grid: bool,
    /// Lines found on each axis.
    pub nlines: [usize; 2],
    /// Lines with an uncovered run over `KRUN` Tol.
    pub ngap: usize,
    /// Longest uncovered run, in graphics coordinates.
    pub worst: f64,
    /// Gap multiples between lines with no line.
    pub nmissing: usize,
    /// Detail lines, at most `MAXDETAIL`.
    pub details: Vec<String>,
    /// Detail lines offered, counted past `MAXDETAIL`.
    ndetail: usize,
}

impl Outcome {
    fn detail(&mut self, line: String) {
        if self.ndetail < MAXDETAIL {
            self.details.push(line);
        }
        self.ndetail += 1;
    }

    /// The summary line, as C prints it.
    // C: PrintSummary.
    pub fn summary(&self) -> String {
        format!(
            "tol={} seg={} class={} tiny={} unmapped={} singular={} ambig={} maxres={:.2}tol \
             flagged={} | grid={} lines={}/{} gaps={} worst={:.1}tol missing={}",
            self.tol,
            self.nseg,
            self.nclass,
            self.ntiny,
            self.nunmap,
            self.nsing,
            self.namb,
            self.maxres / self.tolg,
            self.nflag,
            u8::from(self.grid),
            self.nlines[0],
            self.nlines[1],
            self.ngap,
            self.worst / self.tolg,
            self.nmissing
        )
    }

    /// Whether the row fails at `level`.
    pub fn fails_at(&self, level: Level) -> bool {
        (matches!(level, Level::Gate | Level::Residual) && self.nflag > 0)
            || (level == Level::Gate && (self.ngap > 0 || self.nmissing > 0))
    }
}

/// Distance from a point to a chord, including its ends.
// C: ChordDist.
fn chord_dist(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let mut t = 0.0;
    if len2 > 0.0 {
        t = ((px - ax) * dx + (py - ay) * dy) / len2;
        t = t.clamp(0.0, 1.0);
    }
    (px - (ax + t * dx)).hypot(py - (ay + t * dy))
}

/// Add a straight line between two current Frame positions, given in
/// degrees as `[lon0, lat0, lon1, lat1]`, to the record.
// C: InjectHop.
fn inject_hop(plot: &Plot, rec: &mut Record, spec: [f64; 4]) -> Result<(), String> {
    let w1 = [spec[0] * DD2R, spec[2] * DD2R];
    let w2 = [spec[1] * DD2R, spec[3] * DD2R];
    let (gx, gy) = plot.tran2(&w1, &w2, false).map_err(|e| e.to_string())?;
    if gx[0] == BAD_VALUE || gx[1] == BAD_VALUE {
        return Err("a hop end has no graphics position".to_string());
    }
    rec.add((0..2).map(|i| (f64::from(gx[i] as f32), f64::from(gy[i] as f32))));
    Ok(())
}

/// The median of a sample, as C takes it: the middle element of the sorted
/// values.
fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

/// Check A. Fills the classification and the outcome's counts.
// C: CheckResidual.
fn check_residual(plot: &Plot, r: &Record, st: &mut Outcome) -> AstResult<Classify> {
    let tolg = st.tolg;
    let per = 2 * (NSUB + 1);

    // Segments: every pair of consecutive vertices within a polyline.
    let mut cls = Classify {
        a: Vec::new(),
        b: Vec::new(),
        poly: Vec::new(),
        axis: Vec::new(),
        value: Vec::new(),
        residual: Vec::new(),
        length: Vec::new(),
    };
    for p in 0..r.npoly() {
        for k in r.start[p]..r.start[p + 1].saturating_sub(1) {
            cls.a.push(k);
            cls.b.push(k + 1);
            cls.poly.push(p);
        }
    }
    let nseg = cls.nseg();
    cls.axis = vec![None; nseg];
    cls.value = vec![0.0; nseg];
    cls.residual = vec![-1.0; nseg];
    cls.length = vec![0.0; nseg];
    st.nseg = nseg;

    // Current Frame coordinates of every vertex and of every midpoint.
    let (c1, c2) = plot.tran2(&r.x, &r.y, true)?;
    let mx: Vec<f64> = (0..nseg)
        .map(|s| 0.5 * (r.x[cls.a[s]] + r.x[cls.b[s]]))
        .collect();
    let my: Vec<f64> = (0..nseg)
        .map(|s| 0.5 * (r.y[cls.a[s]] + r.y[cls.b[s]]))
        .collect();
    let (m1, m2) = plot.tran2(&mx, &my, true)?;

    // For each segment and each hypothesis, the samples of the true curve.
    let mut s1 = vec![BAD_VALUE; nseg * per];
    let mut s2 = vec![BAD_VALUE; nseg * per];
    let mut gcand = vec![0.0; 2 * nseg];
    for s in 0..nseg {
        let (a, b) = (cls.a[s], cls.b[s]);
        cls.length[s] = (r.x[b] - r.x[a]).hypot(r.y[b] - r.y[a]);
        if cls.length[s] < TINY * tolg {
            st.ntiny += 1;
            continue;
        }
        if c1[a] == BAD_VALUE || c2[a] == BAD_VALUE || c1[b] == BAD_VALUE || c2[b] == BAD_VALUE {
            st.nunmap += 1;
            continue;
        }
        let c = [[c1[a], c1[b]], [c2[a], c2[b]]];
        for hyp in 0..2 {
            let (cax, vax) = (hyp, 1 - hyp);
            let gm = if cax == 0 { m1[s] } else { m2[s] };
            let g = if gm == BAD_VALUE {
                c[cax][0] + 0.5 * plot.ax_distance(cax + 1, c[cax][0], c[cax][1])?
            } else if plot.ax_distance(cax + 1, c[cax][0], gm)?.abs()
                <= plot.ax_distance(cax + 1, c[cax][1], gm)?.abs()
            {
                c[cax][0]
            } else {
                c[cax][1]
            };
            gcand[2 * s + hyp] = g;
            let v0 = c[vax][0];
            let dv = plot.ax_distance(vax + 1, c[vax][0], c[vax][1])?;
            let base = s * per + hyp * (NSUB + 1);
            for i in 0..=NSUB {
                let mut inp = [0.0; 2];
                inp[cax] = g;
                inp[vax] = v0 + dv * (i as f64 / NSUB as f64);
                s1[base + i] = inp[0];
                s2[base + i] = inp[1];
            }
        }
    }
    let (gx, gy) = plot.tran2(&s1, &s2, false)?;

    // Judge each segment.
    for s in 0..nseg {
        let (a, b) = (cls.a[s], cls.b[s]);
        if s1[s * per] == BAD_VALUE && s1[s * per + NSUB + 1] == BAD_VALUE {
            continue;
        }
        let mut res = [-1.0; 2];
        let mut nvalid = 0;
        for (hyp, res_h) in res.iter_mut().enumerate() {
            let base = s * per + hyp * (NSUB + 1);

            // The ends must round-trip, or the frame coordinates there are
            // degenerate.
            if gx[base] == BAD_VALUE || gx[base + NSUB] == BAD_VALUE {
                continue;
            }
            let mut rt = (gx[base] - r.x[a]).hypot(gy[base] - r.y[a]);
            let rt_b = (gx[base + NSUB] - r.x[b]).hypot(gy[base + NSUB] - r.y[b]);
            if rt_b > rt {
                rt = rt_b;
            }
            if rt > RTRIP * tolg {
                continue;
            }
            nvalid += 1;

            // The sampled curve as a polyline; sub-chords that are jumps, or
            // that end at a bad sample, are measured to their ends only.
            let mut cl = [-1.0; NSUB];
            let mut srt = Vec::with_capacity(NSUB);
            for i in 0..NSUB {
                if gx[base + i] != BAD_VALUE && gx[base + i + 1] != BAD_VALUE {
                    cl[i] =
                        (gx[base + i + 1] - gx[base + i]).hypot(gy[base + i + 1] - gy[base + i]);
                    srt.push(cl[i]);
                }
            }
            // With no good sub-chord at all the curve leaves the valid region
            // right after each end, and the midpoint is measured to the ends.
            let med = if srt.is_empty() {
                0.0
            } else {
                median(&mut srt)
            };
            *res_h = 1.0e30;
            for i in 0..NSUB {
                let bad = cl[i] < 0.0 || (cl[i] > 5.0 * med && cl[i] > TINY * tolg);
                if bad {
                    if gx[base + i] != BAD_VALUE {
                        let d = (mx[s] - gx[base + i]).hypot(my[s] - gy[base + i]);
                        if d < *res_h {
                            *res_h = d;
                        }
                    }
                    if gx[base + i + 1] != BAD_VALUE {
                        let d = (mx[s] - gx[base + i + 1]).hypot(my[s] - gy[base + i + 1]);
                        if d < *res_h {
                            *res_h = d;
                        }
                    }
                } else {
                    let d = chord_dist(
                        mx[s],
                        my[s],
                        gx[base + i],
                        gy[base + i],
                        gx[base + i + 1],
                        gy[base + i + 1],
                    );
                    if d < *res_h {
                        *res_h = d;
                    }
                }
            }
        }
        if nvalid == 0 {
            st.nsing += 1;
            continue;
        }

        // The better hypothesis; when both fit, the axis that changes less.
        let best =
            if res[0] >= 0.0 && res[1] >= 0.0 && res[0] <= KRES * tolg && res[1] <= KRES * tolg {
                let da = plot.ax_distance(1, c1[a], c1[b])?.abs();
                let db = plot.ax_distance(2, c2[a], c2[b])?.abs();
                if da <= db { 0 } else { 1 }
            } else if res[0] < 0.0 {
                1
            } else if res[1] < 0.0 || res[0] <= res[1] {
                // C's two cases: the second hypothesis dropped, or the first
                // with the smaller residual.
                0
            } else {
                1
            };
        if res[best] < 0.0 {
            st.nsing += 1;
            continue;
        }
        st.nclass += 1;
        cls.residual[s] = res[best];
        cls.axis[s] = Some(best);
        let mut inp = [0.0; 2];
        inp[best] = gcand[2 * s + best];
        plot.norm(&mut inp)?;
        cls.value[s] = inp[best];
        if res[best] > st.maxres {
            st.maxres = res[best];
        }

        // A segment along which both axes change comparably lies on neither
        // line: its residual counts but it does not vote for a line.
        let (cb, co) = if best == 0 { (&c1, &c2) } else { (&c2, &c1) };
        let da = plot.ax_distance(best + 1, cb[a], cb[b])?.abs();
        let db = plot.ax_distance(2 - best, co[a], co[b])?.abs();
        if da > 0.1 * db {
            st.namb += 1;
            cls.axis[s] = None;
        }

        if res[best] > KRES * tolg {
            st.nflag += 1;
            let formatted = plot.format(best + 1, cls.value[s])?;
            st.detail(format!(
                "seg ({:.4},{:.4})-({:.4},{:.4}) len={:.2} tol: residual {:.2} tol (axis {} = {})",
                r.x[a],
                r.y[a],
                r.x[b],
                r.y[b],
                cls.length[s] / tolg,
                res[best] / tolg,
                best + 1,
                formatted
            ));
        }
    }
    Ok(cls)
}

/// Give every segment without a line the line of the nearest segment with
/// one in the same polyline, so that a whole drawn polyline counts towards
/// its line's coverage.
// C: PropagateLines.
fn propagate_lines(cls: &mut Classify) {
    let nseg = cls.nseg();
    for s in 0..nseg {
        if cls.axis[s].is_some() {
            continue;
        }
        // Search outwards from the segment until both directions have left
        // its polyline, taking the first classified segment met.
        let mut lo = s as isize - 1;
        let mut hi = s + 1;
        let same = |i: usize| cls.poly[i] == cls.poly[s];
        while (lo >= 0 && same(lo as usize)) || (hi < nseg && same(hi)) {
            let mut q = None;
            if lo >= 0 && same(lo as usize) {
                if cls.axis[lo as usize].is_some() {
                    q = Some(lo as usize);
                }
                lo -= 1;
            }
            if q.is_none() && hi < nseg && same(hi) {
                if cls.axis[hi].is_some() {
                    q = Some(hi);
                }
                hi += 1;
            }
            if let Some(q) = q {
                cls.axis[s] = cls.axis[q];
                cls.value[s] = cls.value[q];
                break;
            }
        }
    }
}

/// A bucket grid over the plotting area for finding nearby segments.
// C: Buckets.
struct Buckets {
    nx: usize,
    ny: usize,
    x0: f64,
    y0: f64,
    cell: f64,
    /// The segments whose bounding box overlaps each cell.
    items: Vec<Vec<usize>>,
}

impl Buckets {
    /// The cells covering `[lo, hi]` along an axis, clamped to the grid.
    fn range(&self, lo: f64, hi: f64, origin: f64, n: usize) -> std::ops::RangeInclusive<usize> {
        // C clamps the lower cell up to the first and the upper cell down to
        // the last, each on its own, so a span wholly outside the grid
        // covers no cell.
        let a = ((lo - origin) / self.cell).floor().max(0.0);
        let b = ((hi - origin) / self.cell).floor().min(n as f64 - 1.0);
        if a > b {
            return std::ops::RangeInclusive::new(1, 0);
        }
        (a as usize)..=(b as usize)
    }

    /// Sort every segment into the cells its bounding box overlaps.
    // C: BuildBuckets.
    fn build(r: &Record, cls: &Classify, x0: f64, y0: f64, w: f64, h: f64, cell: f64) -> Buckets {
        let nx = (w / cell) as usize + 2;
        let ny = (h / cell) as usize + 2;
        let mut bk = Buckets {
            nx,
            ny,
            x0,
            y0,
            cell,
            items: vec![Vec::new(); nx * ny],
        };
        for s in 0..cls.nseg() {
            let (ax, ay) = (r.x[cls.a[s]], r.y[cls.a[s]]);
            let (bx, by) = (r.x[cls.b[s]], r.y[cls.b[s]]);
            for iy in bk.range(ay.min(by), ay.max(by), y0, ny) {
                for ix in bk.range(ax.min(bx), ax.max(bx), x0, nx) {
                    bk.items[iy * nx + ix].push(s);
                }
            }
        }
        bk
    }

    /// Distance from a point to the nearest segment of the given line within
    /// `reach` of it, or `reach` itself if there is none.
    // C: NearestOwn.
    #[allow(clippy::too_many_arguments)]
    fn nearest_own(
        &self,
        r: &Record,
        cls: &Classify,
        plot: &Plot,
        axis: usize,
        value: f64,
        ctol: f64,
        px: f64,
        py: f64,
        reach: f64,
    ) -> AstResult<f64> {
        let mut best = reach;
        for iy in self.range(py - reach, py + reach, self.y0, self.ny) {
            for ix in self.range(px - reach, px + reach, self.x0, self.nx) {
                for &s in &self.items[iy * self.nx + ix] {
                    if cls.axis[s] != Some(axis) {
                        continue;
                    }
                    if plot.ax_distance(axis + 1, cls.value[s], value)?.abs() > ctol {
                        continue;
                    }
                    let d = chord_dist(
                        px,
                        py,
                        r.x[cls.a[s]],
                        r.y[cls.a[s]],
                        r.x[cls.b[s]],
                        r.y[cls.b[s]],
                    );
                    if d < best {
                        best = d;
                    }
                }
            }
        }
        Ok(best)
    }
}

/// A graphics coordinate of the range grid: `lo` plus the box side `side`
/// times the index `i` of `ng`, as C computes it with the side and the
/// index in single precision and the division in double.
// C: CheckCoverage's range grid.
fn range_grid_coordinate(lo: f64, side: f32, i: usize, ng: usize) -> f64 {
    lo + f64::from(side * i as f32) / (ng as f64 - 1.0)
}

/// Is a sample inside the graphics box by a margin of 1.5 Tol?
// C: Inside.
fn inside(x: f64, y: f64, gbox: &[f64; 4], tolg: f64) -> bool {
    x != BAD_VALUE
        && y != BAD_VALUE
        && x > gbox[0] + 1.5 * tolg
        && x < gbox[2] - 1.5 * tolg
        && y > gbox[1] + 1.5 * tolg
        && y < gbox[3] - 1.5 * tolg
}

/// Sample the line `axis = value` at `NCOV` values of the other axis between
/// `lo` and `hi`, mapped to graphics coordinates: the world coordinates of
/// the samples and their graphics positions.
// C: SampleLine.
#[allow(clippy::type_complexity)]
fn sample_line(
    plot: &Plot,
    axis: usize,
    value: f64,
    lo: f64,
    hi: f64,
) -> AstResult<(Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>)> {
    let mut w1 = vec![0.0; NCOV];
    let mut w2 = vec![0.0; NCOV];
    for k in 0..NCOV {
        let mut inp = [0.0; 2];
        inp[axis] = value;
        inp[1 - axis] = lo + (hi - lo) * (k as f64 + 0.5) / NCOV as f64;
        w1[k] = inp[0];
        w2[k] = inp[1];
    }
    let (gx, gy) = plot.tran2(&w1, &w2, false)?;
    Ok((w1, w2, gx, gy))
}

/// Check B. Needs the classification as check A left it.
// C: CheckCoverage.
fn check_coverage(
    plot: &Plot,
    r: &Record,
    cls: &mut Classify,
    st: &mut Outcome,
    gbox: &[f64; 4],
    used: &UsedValues,
) -> AstResult<()> {
    let tolg = st.tolg;
    let linemin = st.linemin;

    propagate_lines(cls);
    let current = plot.frameset().frame(FrameRef::Current)?;
    let sky = current.as_any().downcast_ref::<SkyFrame>();
    let issky = sky.is_some();
    let latax = sky.map_or(0, SkyFrame::lat_axis);

    // The box sides as C has them: differences of the single-precision box.
    let w32 = gbox[2] as f32 - gbox[0] as f32;
    let h32 = gbox[3] as f32 - gbox[1] as f32;
    let wf = f64::from(w32);
    let hf = f64::from(h32);

    // The range of each axis over the plotting area.
    let mut lo = [1.0e300; 2];
    let mut hi = [-1.0e300; 2];
    {
        let ng = 61;
        let mut bx = Vec::with_capacity(ng * ng);
        let mut by = Vec::with_capacity(ng * ng);
        for i in 0..ng {
            for j in 0..ng {
                bx.push(range_grid_coordinate(gbox[0], w32, i, ng));
                by.push(range_grid_coordinate(gbox[1], h32, j, ng));
            }
        }
        let (a1, a2) = plot.tran2(&bx, &by, true)?;
        for q in 0..ng * ng {
            if a1[q] == BAD_VALUE || a2[q] == BAD_VALUE {
                continue;
            }
            let mut inp = [a1[q], a2[q]];
            if issky {
                plot.norm(&mut inp)?;
            }
            for ax in 0..2 {
                if inp[ax] < lo[ax] {
                    lo[ax] = inp[ax];
                }
                if inp[ax] > hi[ax] {
                    hi[ax] = inp[ax];
                }
            }
        }
        if issky {
            let lonax = 3 - latax;
            if hi[lonax - 1] - lo[lonax - 1] > std::f64::consts::PI {
                lo[lonax - 1] = 0.0;
                hi[lonax - 1] = 2.0 * std::f64::consts::PI;
            }
            if lo[latax - 1] < -std::f64::consts::FRAC_PI_2 {
                lo[latax - 1] = -std::f64::consts::FRAC_PI_2;
            }
            if hi[latax - 1] > std::f64::consts::FRAC_PI_2 {
                hi[latax - 1] = std::f64::consts::FRAC_PI_2;
            }
        }
    }

    let bk = Buckets::build(
        r,
        cls,
        gbox[0] - 2.0 * tolg,
        gbox[1] - 2.0 * tolg,
        wf + 4.0 * tolg,
        hf + 4.0 * tolg,
        (KCOV * tolg).max(wf / 400.0),
    );

    for axis in 0..2 {
        let other = 1 - axis;

        // Cluster the values of the segments on this axis into lines.
        let mut vals: Vec<f64> = (0..cls.nseg())
            .filter(|&s| cls.axis[s] == Some(axis))
            .map(|s| cls.value[s])
            .collect();
        if vals.is_empty() {
            continue;
        }
        vals.sort_by(f64::total_cmp);
        let nvals = vals.len();
        let span = vals[nvals - 1] - vals[0];
        let ctol = if span > 0.0 { 1.0e-3 * span } else { 1.0 };
        let mut reps = Vec::new();
        {
            let mut first = 0;
            for i in 1..=nvals {
                if i == nvals || vals[i] - vals[i - 1] > ctol {
                    reps.push(vals[(first + i) / 2]);
                    first = i;
                }
            }
        }
        let mut i = 0;
        while i < reps.len() {
            let mut j = i + 1;
            while j < reps.len() {
                if plot.ax_distance(axis + 1, reps[i], reps[j])?.abs() < ctol {
                    reps[j] = reps[reps.len() - 1];
                    reps.pop();
                } else {
                    j += 1;
                }
            }
            i += 1;
        }
        let nreps = reps.len();

        // Support of each cluster: total, and the most within one polyline.
        let mut rlen = vec![0.0; nreps];
        let mut rmax = vec![0.0; nreps];
        let mut ci = vec![None; cls.nseg()];
        for s in 0..cls.nseg() {
            if cls.axis[s] != Some(axis) {
                continue;
            }
            for (i, &rep) in reps.iter().enumerate() {
                if plot.ax_distance(axis + 1, rep, cls.value[s])?.abs() <= ctol {
                    ci[s] = Some(i);
                    rlen[i] += cls.length[s];
                    break;
                }
            }
        }
        for (i, rm) in rmax.iter_mut().enumerate() {
            let mut own = vec![0.0; r.npoly()];
            for s in 0..cls.nseg() {
                if ci[s] == Some(i) {
                    own[cls.poly[s]] += cls.length[s];
                }
            }
            for &o in &own {
                if o > *rm {
                    *rm = o;
                }
            }
        }

        // The gap the Plot used, when its ticks on this axis are linear.
        let gap = if used.log_ticks[axis] {
            0.0
        } else {
            used.gap[axis]
        };

        // A line has enough support within one polyline and sits at a
        // multiple of the gap.
        let mut isline = vec![false; nreps];
        let mut vmin = 1.0e300;
        let mut vmax = -1.0e300;
        for i in 0..nreps {
            isline[i] = rmax[i] >= linemin;
            if gap > 0.0 {
                let ratio = reps[i] / gap;
                if (ratio - (ratio + 0.5).floor()).abs() * gap > ctol {
                    isline[i] = false;
                }
            }
            if isline[i] {
                st.nlines[axis] += 1;
                if reps[i] < vmin {
                    vmin = reps[i];
                }
                if reps[i] > vmax {
                    vmax = reps[i];
                }
            }
        }

        // Every multiple of the gap strictly between the outermost lines
        // should be a line, if enough of it would be visible.
        if gap > 0.0
            && vmax > vmin
            && !(issky && axis + 1 != latax && vmax - vmin > std::f64::consts::PI)
        {
            let n0 = (vmin / gap + 0.5).ceil() as i64;
            let mut n1 = (vmax / gap - 0.5).floor() as i64;
            if n1 - n0 > 400 {
                n1 = n0 + 400;
            }
            for n in n0..=n1 {
                let val = n as f64 * gap;
                let mut found = false;
                for i in 0..nreps {
                    if isline[i] && plot.ax_distance(axis + 1, reps[i], val)?.abs() <= ctol {
                        found = true;
                        break;
                    }
                }
                if found {
                    continue;
                }
                let (_, _, gx, gy) = sample_line(plot, axis, val, lo[other], hi[other])?;
                let mut vislen = 0.0;
                let mut nvis = 0;
                let mut prev: Option<usize> = None;
                for k in 0..NCOV {
                    if !inside(gx[k], gy[k], gbox, tolg) {
                        continue;
                    }
                    nvis += 1;
                    if let Some(p) = prev
                        && p == k - 1
                    {
                        vislen += (gx[k] - gx[p]).hypot(gy[k] - gy[p]);
                    }
                    prev = Some(k);
                }
                if nvis > 20 && vislen >= linemin {
                    st.nmissing += 1;
                    let formatted = plot.format(axis + 1, val)?;
                    st.detail(format!(
                        "line axis {} = {} lies between drawn lines and {:.0} tol of it would be \
                         visible, but it is not drawn",
                        axis + 1,
                        formatted,
                        vislen / tolg
                    ));
                }
            }
        }

        // Coverage of each line by its own segments.
        for i in 0..nreps {
            if !isline[i] {
                continue;
            }
            let (_, _, gx, gy) = sample_line(plot, axis, reps[i], lo[other], hi[other])?;
            let mut good: Vec<bool> = (0..NCOV)
                .map(|k| gx[k] != BAD_VALUE && gy[k] != BAD_VALUE)
                .collect();
            let mut stp: Vec<f64> = (1..NCOV)
                .filter(|&k| good[k] && good[k - 1])
                .map(|k| (gx[k] - gx[k - 1]).hypot(gy[k] - gy[k - 1]))
                .collect();
            let med = if stp.is_empty() {
                0.0
            } else {
                median(&mut stp)
            };
            let mut njump = 0;

            // Samples on a boundary of the projection. With a tiny offset
            // either side of the line, the two points map far apart on a face
            // edge (the Plot drew the line on whichever face its own samples
            // fell) or one of them is bad. With an offset that moves about
            // KCOV Tol, one of them is bad when the line runs along a limb,
            // where the Plot can only draw fragments.
            let eps2 = if med > 0.0 {
                KCOV * tolg * ((hi[other] - lo[other]) / NCOV as f64) / med
            } else {
                0.0
            };
            for j in 0..2 {
                let eps = if j == 0 { 1.0e-6 } else { eps2 };
                if eps <= 0.0 {
                    continue;
                }
                let (_, _, px1, py1) =
                    sample_line(plot, axis, reps[i] - eps, lo[other], hi[other])?;
                let (_, _, px2, py2) =
                    sample_line(plot, axis, reps[i] + eps, lo[other], hi[other])?;
                for k in 0..NCOV {
                    if !good[k] {
                        continue;
                    }
                    if px1[k] == BAD_VALUE
                        || px2[k] == BAD_VALUE
                        || (j == 0
                            && med > 0.0
                            && (px1[k] - px2[k]).hypot(py1[k] - py2[k]) > 5.0 * med)
                    {
                        good[k] = false;
                        njump += 1;
                    }
                }
            }

            let (mut nunc, mut nin) = (0, 0);
            let (mut run, mut lrun) = (0.0, 0.0);
            let (mut lx, mut ly) = (0.0, 0.0);
            let mut inrun = false;
            for k in 0..NCOV {
                let mut is_inside = good[k] && inside(gx[k], gy[k], gbox, tolg);
                let jump = is_inside
                    && med > 0.0
                    && ((k > 0
                        && good[k - 1]
                        && (gx[k] - gx[k - 1]).hypot(gy[k] - gy[k - 1]) > 5.0 * med)
                        || (k < NCOV - 1
                            && good[k + 1]
                            && (gx[k + 1] - gx[k]).hypot(gy[k + 1] - gy[k]) > 5.0 * med));
                if jump {
                    njump += 1;
                    is_inside = false;
                }
                if is_inside {
                    let dmin = bk.nearest_own(
                        r,
                        cls,
                        plot,
                        axis,
                        reps[i],
                        ctol,
                        gx[k],
                        gy[k],
                        4.0 * KCOV * tolg,
                    )?;
                    nin += 1;
                    if dmin > KCOV * tolg {
                        nunc += 1;
                        if inrun {
                            run += (gx[k] - lx).hypot(gy[k] - ly);
                        }
                        inrun = true;
                        lx = gx[k];
                        ly = gy[k];
                        continue;
                    }
                }
                if inrun {
                    if run > lrun {
                        lrun = run;
                    }
                    run = 0.0;
                    inrun = false;
                }
            }
            if inrun && run > lrun {
                lrun = run;
            }
            if lrun > KRUN * tolg {
                st.ngap += 1;
                if lrun > st.worst {
                    st.worst = lrun;
                }
                let formatted = plot.format(axis + 1, reps[i])?;
                st.detail(format!(
                    "line axis {} = {} (drawn {:.0} tol): {} of {} visible samples uncovered \
                     ({} at boundaries skipped), longest run {:.1} tol",
                    axis + 1,
                    formatted,
                    rlen[i] / tolg,
                    nunc,
                    nin,
                    njump,
                    lrun / tolg
                ));
            }
        }
    }
    Ok(())
}

/// Draw the grid of a row and check it: with `drop_longest`, the longest
/// polyline is removed from the record first; with `hop`, a straight line
/// between the two current Frame positions it gives in degrees is added.
// C: main.
pub fn check_row(
    row: &GeometryRow,
    drop_longest: bool,
    hop: Option<[f64; 4]>,
) -> Result<Outcome, String> {
    let ast = |e: starlink_ast::error::AstError| e.to_string();
    let mut plot = fixture_plot(&row.head, &row.attr, &row.fattr, row.pbox);
    apply_settings(&mut plot, "Border=0").map_err(ast)?;
    let mut grf = RecordingGrf::new();
    plot.draw_grid(&mut grf)
        .map_err(|e| format!("an error was reported while drawing the grid: {e}"))?;
    let mut rec = Record::from_grf(&grf);
    if rec.nv() < 2 {
        return Err("the grid drew nothing".to_string());
    }

    let mut st = Outcome {
        tol: plot.tol(),
        ..Outcome::default()
    };
    let gbox = plot.graphics_box();
    let w = f64::from(gbox[2] as f32 - gbox[0] as f32);
    let h = f64::from(gbox[3] as f32 - gbox[1] as f32);
    let side = if w > h { w } else { h };
    st.tolg = st.tol * side;
    st.linemin = KLINE * st.tolg;
    if KTICK * 0.015 * side > st.linemin {
        st.linemin = KTICK * 0.015 * side;
    }
    let used = plot
        .used_values(&mut LogGrf::new(Vec::new()))
        .map_err(ast)?;
    st.grid = used.grid;

    if drop_longest {
        rec.drop_longest();
    }
    if let Some(spec) = hop {
        inject_hop(&plot, &mut rec, spec)?;
    }

    let mut cls = check_residual(&plot, &rec, &mut st)
        .map_err(|e| format!("an error was reported while checking the grid: {e}"))?;
    if st.grid {
        check_coverage(&plot, &rec, &mut cls, &mut st, &gbox, &used)
            .map_err(|e| format!("an error was reported while checking the grid: {e}"))?;
    }
    Ok(st)
}

/// Check B must see a polyline that is not drawn: with the longest polyline
/// removed from the record, a line has an uncovered run or a gap multiple
/// has no line.
// C: GRIDGEOM_DROP.
#[test]
fn dropping_the_longest_polyline_is_seen() {
    for name in ["car3", "hpx", "tsc", "zpx"] {
        let row = geometry_rows()
            .into_iter()
            .find(|r| r.name == name)
            .unwrap();
        let outcome = check_row(&row, true, None).unwrap();
        assert!(
            outcome.ngap + outcome.nmissing > 0,
            "{name}: dropping a polyline is not seen ({})",
            outcome.summary()
        );
    }
}

/// A span of the bucket grid's axis, as C clamps it: the lower cell up to
/// the first and the upper cell down to the last, independently, so a span
/// wholly outside the grid covers no cell.
#[test]
fn a_span_outside_the_bucket_grid_covers_no_cell() {
    let bk = Buckets {
        nx: 10,
        ny: 10,
        x0: 0.0,
        y0: 0.0,
        cell: 1.0,
        items: Vec::new(),
    };
    assert!(bk.range(-5.0, -3.0, 0.0, 10).is_empty());
    assert!(bk.range(12.0, 15.0, 0.0, 10).is_empty());
    assert_eq!(bk.range(-1.0, 2.5, 0.0, 10), 0..=2);
    assert_eq!(bk.range(7.5, 30.0, 0.0, 10), 7..=9);
}

/// A graphics position of the range grid is computed as C computes it: the
/// box side times the index in single precision, then divided in double.
#[test]
fn the_range_grid_is_sampled_in_c_precision() {
    let side = 0.9f32 - 0.1f32;
    let i = (1..61)
        .find(|&i| f64::from(side * i as f32) != f64::from(side) * i as f64)
        .expect("an index at which the single-precision product rounds");
    assert_eq!(
        range_grid_coordinate(0.1, side, i, 61),
        0.1 + f64::from(side * i as f32) / 60.0
    );
    assert_ne!(
        range_grid_coordinate(0.1, side, i, 61),
        0.1 + f64::from(side) * i as f64 / 60.0
    );
}

/// Check A must fail a chord whose curve leaves the valid region between
/// its ends: on the oblique COP header a chord between Galactic (80, -50)
/// and (160, -50) crosses the invalid cap of the projection, so a sample of
/// the parallel between the ends has no graphics position. The COP row is
/// one the port cannot yet draw off Linux (`GRIDGEOM_EXCLUDED_OFF_LINUX`),
/// and the other projections of the sweep with an invalid cap are in the
/// same list, so the control runs on Linux.
// C: GRIDGEOM_HOP.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "the oblique COP grid aborts off Linux; see GRIDGEOM_EXCLUDED_OFF_LINUX"
)]
fn a_chord_across_an_invalid_region_fails_check_a() {
    let row = geometry_rows()
        .into_iter()
        .find(|r| r.name == "cop-oblique-galactic")
        .unwrap();
    let plot = fixture_plot(&row.head, &row.attr, &row.fattr, row.pbox);
    let lon: Vec<f64> = (1..8).map(|k| (80.0 + 10.0 * k as f64) * DD2R).collect();
    let lat = vec![-50.0 * DD2R; lon.len()];
    let (gx, _) = plot.tran2(&lon, &lat, false).unwrap();
    assert!(
        gx.contains(&BAD_VALUE),
        "the parallel between the hop's ends stays in the valid region: {gx:?}"
    );
    let outcome = check_row(&row, false, Some([80.0, -50.0, 160.0, -50.0])).unwrap();
    assert!(
        outcome.nflag > 0,
        "the chord across the cap is not flagged ({})",
        outcome.summary()
    );
}

/// Every drawn segment lies on its grid line within 0.75 Tol (check A),
/// and every grid line is drawn where it is visible (check B), for every
/// row of `geometry.txt`, each judged at its own level.
#[test]
fn every_grid_line_lies_on_its_curve_and_is_drawn_where_visible() {
    let rows = geometry_rows();
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(row) = rows.get(i) else { break };
                    if cfg!(not(target_os = "linux"))
                        && GRIDGEOM_EXCLUDED_OFF_LINUX.iter().any(|e| e.0 == row.name)
                    {
                        continue;
                    }
                    let failure = match check_row(row, false, None) {
                        Err(e) => Some(format!("{}: {e}", row.name)),
                        Ok(outcome) => outcome.fails_at(row.level).then(|| {
                            format!(
                                "{}: {}\n{}",
                                row.name,
                                outcome.summary(),
                                outcome.details.join("\n")
                            )
                        }),
                    };
                    if let Some(f) = failure {
                        failures.lock().unwrap().push((i, f));
                    }
                }
            });
        }
    });
    let mut failures = failures.into_inner().unwrap();
    failures.sort_by_key(|(i, _)| *i);
    let failures: Vec<String> = failures.into_iter().map(|(_, f)| f).collect();
    assert!(
        failures.is_empty(),
        "{} of {} rows fail:\n{}",
        failures.len(),
        rows.len(),
        failures.join("\n")
    );
}

/// Off Linux, the excluded rows still abort as recorded; one that draws has
/// outgrown its exclusion.
#[test]
#[cfg_attr(
    target_os = "linux",
    ignore = "the excluded rows draw on Linux, which excluded_geometry_rows_pass_on_linux checks"
)]
fn excluded_geometry_rows_still_fail_off_linux() {
    for &(name, reason) in GRIDGEOM_EXCLUDED_OFF_LINUX {
        let row = geometry_rows()
            .into_iter()
            .find(|r| r.name == name)
            .unwrap();
        let outcome = check_row(&row, false, None);
        assert!(
            matches!(&outcome, Err(e) if e.contains("breaks")),
            "{name} no longer aborts with too many breaks ({reason}); remove its exclusion: {outcome:?}"
        );
    }
}

/// On Linux the excluded rows pass at their level: the exclusion stands for
/// the other platforms, not for a difference the port has everywhere.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "the excluded rows abort off Linux, which excluded_geometry_rows_still_fail_off_linux checks"
)]
fn excluded_geometry_rows_pass_on_linux() {
    for &(name, _) in GRIDGEOM_EXCLUDED_OFF_LINUX {
        let row = geometry_rows()
            .into_iter()
            .find(|r| r.name == name)
            .unwrap();
        let outcome = check_row(&row, false, None).unwrap();
        assert!(
            !outcome.fails_at(row.level),
            "{name}: {}",
            outcome.summary()
        );
    }
}

/// The seam defect reproduced on every platform: the oblique CYP header's
/// FrameSet aborts its Galactic grid with too many breaks when its
/// celestial-to-native rotation matrix holds the elements a macOS build of
/// the port computes, and draws it with the elements a Linux build computes
/// (five of the nine differ by a few ULP). Everything after the matrix is
/// platform independent, so both matrices are written into the dump
/// explicitly and the two results hold wherever the test runs. It passes
/// while the defect stands; it fails once a curve on the seam is drawn
/// whatever the matrix, which is when `GRIDGEOM_EXCLUDED_OFF_LINUX` goes.
#[test]
fn the_seam_abort_reproduces_with_the_macos_rotation_matrix() {
    use starlink_ast::attributes::Attributes;
    use starlink_ast::channel::Channel;
    use starlink_ast::fitschan::FitsChan;
    use starlink_ast::{AnyObject, from_native_string};
    // The forward elements M0..M8 and the inverse IM0..IM8, as each platform's
    // libm gives them for CRVAL (120, 45) and the default LONPOLE.
    const LINUX: [&str; 18] = [
        "-0.35355339059327362",
        "-0.86602540378443871",
        "0.35355339059327356",
        "0.61237243569579458",
        "-0.49999999999999978",
        "-0.61237243569579447",
        "0.70710678118654746",
        "0",
        "0.70710678118654757",
        "-0.35355339059327362",
        "0.61237243569579458",
        "0.70710678118654746",
        "-0.86602540378443871",
        "-0.49999999999999978",
        "0",
        "0.35355339059327356",
        "-0.61237243569579447",
        "0.70710678118654757",
    ];
    const MACOS: [&str; 18] = [
        "-0.35355339059327373",
        "-0.86602540378443871",
        "0.35355339059327362",
        "0.61237243569579469",
        "-0.49999999999999983",
        "-0.61237243569579447",
        "0.70710678118654746",
        "0",
        "0.70710678118654768",
        "-0.35355339059327373",
        "0.61237243569579469",
        "0.70710678118654746",
        "-0.86602540378443871",
        "-0.49999999999999983",
        "0",
        "0.35355339059327362",
        "-0.61237243569579447",
        "0.70710678118654768",
    ];
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/plot/proj/cyp-oblique.head");
    let text = std::fs::read_to_string(path).unwrap();
    let AnyObject::FrameSet(mut fs) = FitsChan::from_header(&text)
        .unwrap()
        .read()
        .unwrap()
        .unwrap()
    else {
        panic!("a FrameSet")
    };
    fs.set_attributes("System=Galactic").unwrap();
    let dump = fs.to_native_string().unwrap();
    let with_matrix = |elements: &[&str; 18]| {
        let mut out = String::new();
        let mut substituted = 0;
        for line in dump.lines() {
            let indent = &line[..line.len() - line.trim_start().len()];
            let swapped = (0..18).find_map(|k| {
                let key = if k < 9 {
                    format!("M{k} = ")
                } else {
                    format!("IM{} = ", k - 9)
                };
                line.trim_start()
                    .starts_with(&key)
                    .then(|| format!("{indent}{key}{}", elements[k]))
            });
            if swapped.is_some() {
                substituted += 1;
            }
            out.push_str(&swapped.unwrap_or_else(|| line.to_string()));
            out.push('\n');
        }
        assert_eq!(substituted, 18, "every matrix element is substituted");
        out
    };
    let draw = |text: &str| {
        let AnyObject::FrameSet(fs) = from_native_string(text).unwrap() else {
            panic!("a FrameSet")
        };
        let pbox = [0.5, 0.5, 800.5, 400.5];
        let mut plot = Plot::new(&fs, crate::common::plot::testgrid_gbox(pbox), pbox).unwrap();
        apply_settings(&mut plot, "Grid=1,System=Galactic,Border=0").unwrap();
        plot.draw_grid(&mut RecordingGrf::new())
    };
    assert!(
        draw(&with_matrix(&LINUX)).is_ok(),
        "the Linux matrix draws the grid"
    );
    let err = draw(&with_matrix(&MACOS)).expect_err("the macOS matrix aborts the grid");
    assert!(
        err.message().contains("breaks"),
        "the macOS matrix fails for another reason: {err}"
    );
}
