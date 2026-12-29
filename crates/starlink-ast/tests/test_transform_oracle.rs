// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Investigative transform-output oracle checker.
//!
//! Ported from the C `check_transform_oracle` / `transform_oracle_util`
//! (reference/starlink-ast `ast_tester/`, submodule commit f1473813). Reads
//! the committed `.oracle` files, reloads each named fixture through the
//! public Rust API, re-transforms the recorded inputs, and reports how far
//! the Rust outputs diverge from the C reference values. This harness never
//! regenerates the oracle: the C values are the frozen baseline.
//!
//! As in C, the absolute tolerance of every comparison is scaled to the
//! recorded values of its axis ([`axis_atol`]), a `.map` and its `.simp` must
//! agree at every sampled point both as recorded and as computed now, and a
//! fixture whose recorded outputs give a value at fewer than
//! [`MIN_CHECKED_INPUTS`] distinct inputs fails as barely checked unless
//! `transform_oracle_overrides.txt` accepts it.

use crate::common::from_native_string;
use starlink_ast::AnyObject;
use starlink_ast::channel::Channel;
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::fitschan::FitsChan;
use starlink_ast::frames::{Frame, FrameRef};

use starlink_ast::mappings::Mapping;

/// Exact section count across the three committed transform oracles.
const EXPECTED_ORACLE_SECTION_COUNT: usize = 2638;

/// Golden tolerance: live outputs vs recorded oracle values. Wide enough to
/// absorb cross-architecture libm differences (~5e-9 near singularities)
/// while still catching real algorithmic change (>= ~1e-6 relative).
const GOLDEN_RTOL: f64 = 1e-7;
const GOLDEN_ATOL: f64 = 1e-7;
/// Equivalence tolerance: live `.map` vs live `.simp`, same run/machine.
const EQUIV_RTOL: f64 = 1e-9;
const EQUIV_ATOL: f64 = 1e-9;
/// Round-trip accuracy: absolute pixel tolerance for GRID-domain corpora.
const RTRIP_RTOL: f64 = 1e-6;
const RTRIP_ATOL: f64 = 0.05;
/// A Mapping and its simplification nearly always agree at one point, the
/// origin, whatever the simplification did: a Mapping that sends every input
/// to zero agrees there with a UnitMap. So a fixture counts as checked only if
/// it gives a value at this many distinct sampled inputs (C
/// `MIN_CHECKED_INPUTS`).
const MIN_CHECKED_INPUTS: usize = 2;

const TWO_PI: f64 = std::f64::consts::PI * 2.0;

/// Port of C `oracle_within_tol`: `|got-ref| <= atol + rtol*|ref|`.
/// `BAD_VALUE` matches only `BAD_VALUE`; any NaN never matches.
fn within_tol(got: f64, reference: f64, rtol: f64, atol: f64) -> bool {
    let got_bad = got == BAD_VALUE;
    let ref_bad = reference == BAD_VALUE;
    if got_bad || ref_bad {
        return got_bad && ref_bad;
    }
    if got.is_nan() || reference.is_nan() {
        return false;
    }
    (got - reference).abs() <= atol + rtol * reference.abs()
}

/// Port of C `oracle_within_tol_wrap`: as `within_tol`, but also accepts a
/// difference of one full turn (2*pi) — a longitude may emerge as 0 vs 2*pi
/// or +pi vs -pi across architectures. Angular axes only.
fn within_tol_wrap(got: f64, reference: f64, rtol: f64, atol: f64) -> bool {
    if within_tol(got, reference, rtol, atol) {
        return true;
    }
    if got == BAD_VALUE || reference == BAD_VALUE || got.is_nan() || reference.is_nan() {
        return false;
    }
    ((got - reference).abs() - TWO_PI).abs() <= atol + rtol * reference.abs()
}

/// Largest |value| among the values of one axis, ignoring `BAD_VALUE` and
/// non-finite values; 0 if there is none (C `oracle_axis_scale`). Callers pass
/// recorded values, so that the tolerance does not depend on the output being
/// checked.
fn axis_scale(v: &[f64]) -> f64 {
    v.iter()
        .filter(|&&x| x != BAD_VALUE && x.is_finite())
        .fold(0.0, |scale, &x| scale.max(x.abs()))
}

/// The absolute tolerance for an axis of the given scale (C
/// `oracle_axis_atol`): `atol*scale` when the scale is below 1, so that the
/// tolerance is relative to the axis's own magnitude, and `atol` otherwise.
/// Without that, an axis in meters (a wavelength of 5e-7) would be allowed an
/// error of 20%, and one in joules (1e-24) any error at all. An axis whose
/// recorded values are all zero has no magnitude to measure against and also
/// gets `atol`.
fn axis_atol(atol: f64, scale: f64) -> f64 {
    if scale > 0.0 && scale < 1.0 {
        atol * scale
    } else {
        atol
    }
}

/// One corpus entry: recorded inputs and outputs for one fixture+direction.
struct Section {
    relpath: String,
    nin: usize,
    nout: usize,
    forward: bool,
    /// Column-major: `inputs[axis][row]`, `axis in 0..nin`.
    inputs: Vec<Vec<f64>>,
    /// Column-major: `outputs[axis][row]`, `axis in 0..nout`.
    outputs: Vec<Vec<f64>>,
}

impl Section {
    fn npoint(&self) -> usize {
        self.inputs.first().map_or(0, Vec::len)
    }
}

/// Port of C `oracle_parse_double`: the `BAD` token maps to `BAD_VALUE`;
/// otherwise the whole token must parse as an `f64`.
fn parse_double(tok: &str) -> Option<f64> {
    if tok == "BAD" {
        return Some(BAD_VALUE);
    }
    tok.parse::<f64>().ok()
}

/// Parse a whole `.oracle` file. Section headers look like
/// `[<relpath>  nin=N nout=M dir=forward]`; data rows are `nin` inputs then
/// `nout` outputs. A malformed data row is a hard error (a truncated oracle
/// must not pass on reduced coverage), matching the C checker.
fn parse_oracle(text: &str) -> Result<Vec<Section>, String> {
    let mut sections: Vec<Section> = Vec::new();
    for line in text.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            let inside = rest.strip_suffix(']').unwrap_or(rest);
            let mut it = inside.split_whitespace();
            let relpath = it.next().ok_or("empty section header")?.to_string();
            let mut nin = None;
            let mut nout = None;
            let mut forward = true;
            for tok in it {
                if let Some(v) = tok.strip_prefix("nin=") {
                    nin = v.parse().ok();
                } else if let Some(v) = tok.strip_prefix("nout=") {
                    nout = v.parse().ok();
                } else if let Some(v) = tok.strip_prefix("dir=") {
                    forward = v != "inverse";
                }
            }
            let nin = nin.ok_or_else(|| format!("bad section header: {line}"))?;
            let nout = nout.ok_or_else(|| format!("bad section header: {line}"))?;
            sections.push(Section {
                relpath,
                nin,
                nout,
                forward,
                inputs: vec![Vec::new(); nin],
                outputs: vec![Vec::new(); nout],
            });
            continue;
        }
        let cur = sections
            .last_mut()
            .ok_or("data row before any section header")?;
        let vals: Vec<f64> = line
            .split_whitespace()
            .map(|t| parse_double(t).ok_or_else(|| format!("unparseable token {t:?}")))
            .collect::<Result<_, _>>()?;
        if vals.len() != cur.nin + cur.nout {
            return Err(format!(
                "malformed data row in [{}]: got {} of {} columns",
                cur.relpath,
                vals.len(),
                cur.nin + cur.nout
            ));
        }
        for (axis, v) in vals.iter().take(cur.nin).enumerate() {
            cur.inputs[axis].push(*v);
        }
        for (axis, v) in vals.iter().skip(cur.nin).enumerate() {
            cur.outputs[axis].push(*v);
        }
    }
    Ok(sections)
}

use std::path::PathBuf;

/// A loaded fixture: the owned object plus whether it is a FrameSet (so the
/// checker knows to pull base/current frames for angular detection).
struct Loaded {
    obj: AnyObject,
    is_frameset: bool,
}

impl Loaded {
    /// The mapping under test. For a FrameSet this is the object itself
    /// (it implements `Mapping` as base->current); for a bare Mapping,
    /// itself; `None` for a non-Mapping object.
    fn mapping(&self) -> Option<&dyn Mapping> {
        self.obj.as_mapping()
    }

    /// The output frame for a given direction: current frame (forward) or
    /// base frame (inverse). `None` unless the fixture is a FrameSet.
    fn frame(&self, forward: bool) -> Option<&dyn Frame> {
        if !self.is_frameset {
            return None;
        }
        let AnyObject::FrameSet(fs) = &self.obj else {
            return None;
        };
        let which = if forward {
            FrameRef::Current
        } else {
            FrameRef::Base
        };
        fs.frame(which).ok()
    }
}

/// A loaded fixture, or the reason the corpus cannot transform it.
enum LoadOutcome {
    /// Boxed to keep the two variants a similar size: an `AnyObject` is
    /// several hundred bytes, a reason is a fat pointer.
    Transformable(Box<Loaded>),
    /// Resolved and read, but has no transform to compare against the
    /// oracle. The string is the reason, reported verbatim as the skip.
    Untransformable(&'static str),
}
use LoadOutcome::{Transformable, Untransformable};

impl LoadOutcome {
    /// The loaded fixture, panicking with the recorded reason otherwise.
    /// For tests that name a fixture known to be transformable.
    fn expect_transformable(self) -> Loaded {
        match self {
            Transformable(l) => *l,
            Untransformable(reason) => panic!("fixture is not transformable: {reason}"),
        }
    }
}

/// Load a fixture named by an oracle relpath. Dispatches by extension:
/// `.head` through a `FitsChan`, everything else through
/// `from_native_string`.
///
/// `Err` means resolved but unreadable. `Ok(Untransformable(reason))` means
/// resolved to an object this corpus cannot transform, and names which case
/// it is: a bare Frame, or an object that is not a Mapping in either
/// library (KeyMap, non-Region STC).
///
/// A bare Frame is a Mapping in C, so C's `oracle_load_mapping`
/// (`transform_oracle_util.c:136`) accepts one and the generator recorded
/// real sections for it — `specflux.ast` is a CmpFrame whose recorded
/// output columns equal its inputs. The Rust port makes `Frame` and
/// `Mapping` sibling traits, so a Frame has no transform to call, and these
/// sections are skipped rather than checked.
///
/// Used as a Mapping, a Frame implements a unit transform in both directions
/// (`frame.c:115-119`), so for most of these the recorded values are an
/// identity. The one Frame class that overrides `Transform` is CmpFrame, and
/// it departs from the identity when a component is a Region
/// (`cmpframe.c:9920-9922`); the port loads such a CmpFrame as a CmpFrame,
/// with no transform. `UNTRANSFORMABLE` names every such fixture and records
/// which are identities in C, and the gates check both.
fn load_fixture(relpath: &str) -> Result<LoadOutcome, String> {
    let path = match resolve_fixture(relpath) {
        Some(p) => p,
        None => return Err(format!("fixture not found: {relpath}")),
    };
    let text = std::fs::read_to_string(&path).map_err(|e| format!("read {relpath}: {e}"))?;

    let obj = if relpath.ends_with(".head") {
        let mut fc =
            FitsChan::from_header(&text).map_err(|e| format!("from_header {relpath}: {e}"))?;
        match fc.read().map_err(|e| format!("read {relpath}: {e}"))? {
            Some(o) => o,
            None => return Err(format!("FitsChan read returned None: {relpath}")),
        }
    } else {
        from_native_string(&text).map_err(|e| format!("from_native_string {relpath}: {e}"))?
    };

    let is_frameset = matches!(obj, AnyObject::FrameSet(_));
    if obj.as_mapping().is_none() {
        let reason = if obj.as_frame().is_some() {
            "bare Frame: not a Mapping in the Rust port, and a Frame's C \
             transform is a unit transform, so there is no math to check"
        } else {
            "not a Mapping in C either, so the oracle records no transform"
        };
        return Ok(Untransformable(reason));
    }
    Ok(Transformable(Box::new(Loaded { obj, is_frameset })))
}

/// Resolve an oracle relpath to its on-disk fixture.
///
/// The relpath is relative to the fixture root and names exactly one file, so
/// this is a join and nothing more. It used to search a list of directories and
/// fall back to the basename, which the tree no longer permits: the oracles
/// reference both `serialisation/degen1.ast` and `wcsconv/inputs/degen1.ast`, and
/// those differ -- the first is the round-tripped form of the second.
fn resolve_fixture(relpath: &str) -> Option<PathBuf> {
    const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let p = PathBuf::from(format!("{ROOT}/{relpath}"));
    p.is_file().then_some(p)
}

#[cfg(test)]
mod resolve_tests {
    use super::*;

    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn resolves_every_oracle_relpath() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/oracle");
        let mut missing = Vec::new();
        for name in [
            "simplify_fixtures.oracle",
            "headers.oracle",
            "framesets.oracle",
        ] {
            let text = std::fs::read_to_string(format!("{dir}/{name}")).unwrap();
            for s in parse_oracle(&text).unwrap() {
                if resolve_fixture(&s.relpath).is_none() {
                    missing.push(s.relpath);
                }
            }
        }
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "unresolved fixtures: {missing:?}");
    }

    /// Two fixtures share a basename and differ in content, so resolution must be
    /// by full relative path. `serialisation/degen1.ast` is the round-tripped form
    /// of `wcsconv/inputs/degen1.ast`, and the oracles reference both.
    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn duplicate_basenames_resolve_to_their_own_files() {
        let a = resolve_fixture("wcsconv/inputs/degen1.ast").expect("wcsconv copy");
        let b = resolve_fixture("serialisation/degen1.ast").expect("serialisation copy");
        assert_ne!(a, b);
        assert_ne!(
            std::fs::read_to_string(&a).unwrap(),
            std::fs::read_to_string(&b).unwrap(),
            "if these two were identical the test would prove nothing"
        );
    }

    /// A bare basename is not a key into the tree and must not resolve.
    #[test]
    fn bare_basename_does_not_resolve() {
        assert!(resolve_fixture("degen1.ast").is_none());
        assert!(resolve_fixture("brad.map").is_none());
    }
}

#[cfg(test)]
mod parse_tests {
    use super::*;

    #[test]
    fn parses_header_bad_token_and_direction() {
        let text = "# header\n\n\
                    [foo.map  nin=2 nout=1 dir=forward]\n\
                    \x201 2  3\n\
                    \x204 5  BAD\n\n\
                    [bar.head  nin=1 nout=1 dir=inverse]\n\
                    \x207  8\n";
        let secs = parse_oracle(text).expect("parse ok");
        assert_eq!(secs.len(), 2);
        assert_eq!(secs[0].relpath, "foo.map");
        assert_eq!((secs[0].nin, secs[0].nout, secs[0].forward), (2, 1, true));
        assert_eq!(secs[0].npoint(), 2);
        assert_eq!(secs[0].inputs[0][0], 1.0);
        assert_eq!(secs[0].inputs[1][1], 5.0);
        assert_eq!(secs[0].outputs[0][0], 3.0);
        assert_eq!(secs[0].outputs[0][1], BAD_VALUE);
        assert!(!secs[1].forward);
    }

    #[test]
    fn malformed_row_is_hard_error() {
        let text = "[foo.map  nin=2 nout=1 dir=forward]\n  1 2\n";
        assert!(parse_oracle(text).is_err());
    }

    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn parses_all_three_committed_oracles() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/oracle");
        let mut total = 0;
        for name in [
            "simplify_fixtures.oracle",
            "headers.oracle",
            "framesets.oracle",
        ] {
            let text = std::fs::read_to_string(format!("{dir}/{name}")).unwrap();
            total += parse_oracle(&text).expect("committed oracle parses").len();
        }
        assert_eq!(total, EXPECTED_ORACLE_SECTION_COUNT);
    }
}

#[cfg(test)]
mod primitive_tests {
    use super::*;

    #[test]
    fn within_tol_matches_c_semantics() {
        assert!(within_tol(1.0, 1.0, 0.0, 0.0));
        assert!(within_tol(1.0 + 4e-16, 1.0, GOLDEN_RTOL, GOLDEN_ATOL));
        assert!(!within_tol(1.0001, 1.0, GOLDEN_RTOL, GOLDEN_ATOL));
        assert!(within_tol(5e-13, 0.0, GOLDEN_RTOL, GOLDEN_ATOL));
        assert!(within_tol(BAD_VALUE, BAD_VALUE, GOLDEN_RTOL, GOLDEN_ATOL));
        assert!(!within_tol(BAD_VALUE, 1.0, GOLDEN_RTOL, GOLDEN_ATOL));
        assert!(!within_tol(1.0, BAD_VALUE, GOLDEN_RTOL, GOLDEN_ATOL));
        assert!(!within_tol(f64::NAN, 1.0, 1e9, 1e9));
    }

    #[test]
    #[allow(clippy::approx_constant, clippy::excessive_precision)]
    fn within_tol_wrap_accepts_full_turn_and_ci_pairs() {
        assert!(within_tol_wrap(1.0, 1.0, GOLDEN_RTOL, GOLDEN_ATOL));
        assert!(within_tol_wrap(TWO_PI, 0.0, GOLDEN_RTOL, GOLDEN_ATOL));
        assert!(within_tol_wrap(0.0, TWO_PI, GOLDEN_RTOL, GOLDEN_ATOL));
        assert!(within_tol_wrap(
            std::f64::consts::PI,
            -std::f64::consts::PI,
            GOLDEN_RTOL,
            GOLDEN_ATOL
        ));
        assert!(!within_tol_wrap(1.0, 2.0, GOLDEN_RTOL, GOLDEN_ATOL));
        assert!(!within_tol_wrap(BAD_VALUE, 0.0, GOLDEN_RTOL, GOLDEN_ATOL));
        // Exact arm64-ref vs x86-64-got pairs observed in C CI.
        assert!(within_tol_wrap(
            5.0999352672935785e-17,
            6.2831853071795862,
            GOLDEN_RTOL,
            GOLDEN_ATOL
        ));
        assert!(within_tol_wrap(
            1.9478449064398693e-20,
            6.2831853071795862,
            GOLDEN_RTOL,
            GOLDEN_ATOL
        ));
        assert!(within_tol_wrap(
            3.1415926535897931,
            -3.1415926535897931,
            GOLDEN_RTOL,
            GOLDEN_ATOL
        ));
        assert!(within_tol_wrap(
            1.0,
            1.0000000047018207,
            GOLDEN_RTOL,
            GOLDEN_ATOL
        ));
    }
}

#[cfg(test)]
mod loader_tests {
    use super::*;

    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn loads_native_mapping() {
        let l = load_fixture("simplify/matrix_diagonal_to_zoom.map")
            .expect("no error")
            .expect_transformable();
        let m = l.mapping().expect("mapping");
        assert_eq!(m.nin(), 2);
        assert!(l.frame(true).is_none(), "bare mapping has no frame");
    }

    #[test]
    fn loads_head_frameset_with_frames() {
        let l = load_fixture("wcsconv/inputs/cobe.head")
            .expect("no error")
            .expect_transformable();
        assert!(l.is_frameset);
        let m = l.mapping().expect("mapping");
        assert_eq!(m.nin(), 2);
        assert!(l.frame(true).is_some(), "forward -> current frame");
        assert!(l.frame(false).is_some(), "inverse -> base frame");
    }

    /// A bare Frame loads but is untransformable, and says why. C checks
    /// these sections because a Frame is a Mapping there; the reason is
    /// carried into the report so the skip does not have to be re-derived.
    #[test]
    fn bare_frame_is_untransformable_and_says_why() {
        match load_fixture("plot3d/inputs/frame3d.ast").expect("loads") {
            Transformable(_) => panic!("a bare Frame has no transform in the Rust port"),
            Untransformable(reason) => {
                assert!(reason.contains("bare Frame"), "reason names the case");
                assert!(
                    reason.contains("unit transform"),
                    "reason says why it is safe"
                );
            }
        }
    }
}

/// Port of C `axis_is_cyclic`: is output `axis` (0-based slice index) of
/// `frame` 2*pi-periodic?  Normalizes a test point and a copy shifted by
/// 2*pi on that axis; the axis is cyclic iff the normalized values agree to
/// within 1e-6.
fn axis_is_cyclic(frame: &dyn Frame, axis: usize) -> bool {
    let naxes = frame.naxes();
    if axis >= naxes {
        return false;
    }
    let mut p = vec![0.1_f64; naxes];
    let mut q = vec![0.1_f64; naxes];
    q[axis] += TWO_PI;
    if frame.norm(&mut p).is_err() || frame.norm(&mut q).is_err() {
        return false;
    }
    (p[axis] - q[axis]).abs() < 1e-6
}

/// One angular flag per output axis (`section.nout` long).  For a bare
/// Mapping (no frame) every axis is treated as angular — the C fallback.
fn angular_flags(loaded: &Loaded, section: &Section) -> Vec<bool> {
    match loaded.frame(section.forward) {
        Some(frame) => (0..section.nout)
            .map(|a| axis_is_cyclic(frame, a))
            .collect(),
        None => vec![true; section.nout],
    }
}

/// Run the recorded inputs through the live mapping.  Returns column-major
/// `[nout][npoint]`.  Returns `Err` on arity mismatch (a structural fixture
/// change) or on a transform error.
fn transform_section(map: &dyn Mapping, s: &Section) -> Result<Vec<Vec<f64>>, String> {
    let (want_in, want_out) = if s.forward {
        (s.nin, s.nout)
    } else {
        (s.nout, s.nin)
    };
    if map.nin() != want_in || map.nout() != want_out {
        return Err(format!(
            "arity: fixture nin/nout {}/{} != mapping {}/{}",
            want_in,
            want_out,
            map.nin(),
            map.nout()
        ));
    }
    let npoint = s.npoint();
    let rows: Vec<Vec<f64>> = (0..npoint)
        .map(|r| (0..s.nin).map(|a| s.inputs[a][r]).collect())
        .collect();
    let pts = PointSet::from_rows(rows);
    let out = map
        .transform(&pts, s.forward)
        .map_err(|e| format!("transform: {e}"))?;
    let cols: Vec<Vec<f64>> = (0..s.nout)
        .map(|a| (0..out.npoint()).map(|r| out.point(r)[a]).collect())
        .collect();
    Ok(cols)
}

use std::collections::HashMap;
use std::fmt::Write as _;

#[derive(Clone, Copy, Debug)]
struct RtripRule {
    off: bool,
    rtol: f64,
    atol: f64,
}
#[derive(Clone, Copy, Debug, Default)]
struct GoldenRule {
    fwd_off: bool,
    inv_off: bool,
    /// Bitmaps of 0-based row indices to leave uncompared, for rows whose
    /// recorded value sits on a mathematical singularity. Rows at or beyond 64
    /// cannot be named, matching the C checker's `uint64_t`.
    fwd_rows: u64,
    inv_rows: u64,
}

/// Parse a comma-separated list of 0-based row indices into a bitmap. Rows at
/// or beyond 64 are ignored, as is any token that is not a number.
fn parse_row_list(list: &str) -> u64 {
    let mut rows = 0u64;
    for tok in list.split(&[',', ' '][..]) {
        let tok = tok.trim();
        if tok.is_empty() {
            continue;
        }
        match tok.parse::<u32>() {
            Ok(v) if v < 64 => rows |= 1u64 << v,
            Ok(_) => {}
            Err(_) => break,
        }
    }
    rows
}

/// Parsed `transform_oracle_overrides.txt`. Round-trip, golden, equivalence
/// and value rules are looked up independently, matching the C checker.
///
/// Equivalence lines are keyed on a `.map` relpath: `equiv off` accepts a
/// `.map`/`.simp` pair whose recorded outputs agree, with a value, at fewer
/// than [`MIN_CHECKED_INPUTS`] sampled inputs; `equiv-rows <list>` accepts a
/// recorded disagreement between the two at only the listed rows, which are
/// then not compared; and `equiv-tol <rtol> <atol>` compares the pair to a
/// looser tolerance. `values off` accepts a `.map` with no `.simp` partner
/// whose recorded outputs have a value at fewer than [`MIN_CHECKED_INPUTS`]
/// sampled inputs.
#[derive(Default)]
struct Overrides {
    rtrip: HashMap<String, RtripRule>,
    golden: HashMap<String, GoldenRule>,
    equiv_off: std::collections::HashSet<String>,
    equiv_rows: HashMap<String, u64>,
    equiv_tol: HashMap<String, (f64, f64)>,
    values_off: std::collections::HashSet<String>,
    /// Lines that could not be read, each reported rather than applied, so
    /// that a line with a typo does not silently waive or tighten a check.
    bad_lines: Vec<String>,
}

fn parse_overrides(text: &str) -> Overrides {
    let mut o = Overrides::default();
    for line in text.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let mut it = line.split_whitespace();
        let (Some(rel), Some(what)) = (it.next(), it.next()) else {
            continue;
        };
        if what == "equiv-tol" {
            let rtol = it.next().and_then(|t| t.parse::<f64>().ok());
            let atol = it.next().and_then(|t| t.parse::<f64>().ok());
            match (rtol, atol) {
                (Some(r), Some(a)) if r > 0.0 && a > 0.0 => {
                    o.equiv_tol.insert(rel.to_string(), (r, a));
                }
                _ => o.bad_lines.push(format!(
                    "bad overrides line (equiv-tol needs two positive tolerances): {line}"
                )),
            }
        } else if what == "equiv-rows" {
            *o.equiv_rows.entry(rel.to_string()).or_default() |=
                parse_row_list(it.next().unwrap_or(""));
        } else if what == "equiv" {
            if it.next() == Some("off") {
                o.equiv_off.insert(rel.to_string());
            }
        } else if what == "values" {
            if it.next() == Some("off") {
                o.values_off.insert(rel.to_string());
            }
        } else if let Some(kind) = what.strip_prefix("golden") {
            let entry = o.golden.entry(rel.to_string()).or_default();
            match kind {
                // A row list narrows the skip instead of disabling the
                // direction, leaving the rest of the section pinned.
                "-fwd-rows" => entry.fwd_rows |= parse_row_list(it.next().unwrap_or("")),
                "-inv-rows" => entry.inv_rows |= parse_row_list(it.next().unwrap_or("")),
                _ => {
                    let (fwd, inv) = match kind {
                        "" => (true, true), // "golden"
                        "-fwd" => (true, false),
                        "-inv" => (false, true),
                        _ => (false, false),
                    };
                    entry.fwd_off |= fwd;
                    entry.inv_off |= inv;
                }
            }
        } else if what == "off" {
            o.rtrip.insert(
                rel.to_string(),
                RtripRule {
                    off: true,
                    rtol: 0.0,
                    atol: 0.0,
                },
            );
        } else {
            // "<rtol> <atol>" loosened tolerances (fall back to defaults).
            let rtol = what.parse().unwrap_or(RTRIP_RTOL);
            let atol = it.next().and_then(|t| t.parse().ok()).unwrap_or(RTRIP_ATOL);
            o.rtrip.insert(
                rel.to_string(),
                RtripRule {
                    off: false,
                    rtol,
                    atol,
                },
            );
        }
    }
    o
}

impl Overrides {
    /// `None` = round-trip disabled for this fixture; `Some((rtol, atol))`
    /// = enabled with these tolerances.
    fn rtrip(&self, relpath: &str) -> Option<(f64, f64)> {
        match self.rtrip.get(relpath) {
            Some(r) if r.off => None,
            Some(r) => Some((r.rtol, r.atol)),
            None => Some((RTRIP_RTOL, RTRIP_ATOL)),
        }
    }

    fn golden_off(&self, relpath: &str, forward: bool) -> bool {
        self.golden
            .get(relpath)
            .is_some_and(|g| if forward { g.fwd_off } else { g.inv_off })
    }

    /// Bitmap of rows the golden comparison should leave uncompared for this
    /// fixture and direction.
    fn golden_skip_rows(&self, relpath: &str, forward: bool) -> u64 {
        self.golden
            .get(relpath)
            .map_or(0, |g| if forward { g.fwd_rows } else { g.inv_rows })
    }

    /// Is a `.map` fixture accepted although its recorded `.map` and `.simp`
    /// outputs agree, with a value, at fewer than `MIN_CHECKED_INPUTS` inputs?
    fn equiv_off(&self, relpath: &str) -> bool {
        self.equiv_off.contains(relpath)
    }

    /// Bitmap of rows at which a `.map` fixture's recorded `.map` and `.simp`
    /// outputs are accepted to disagree.
    fn equiv_accept_rows(&self, relpath: &str) -> u64 {
        self.equiv_rows.get(relpath).copied().unwrap_or(0)
    }

    /// The tolerances for a `.map` fixture's equivalence check.
    fn equiv_tol(&self, relpath: &str) -> (f64, f64) {
        self.equiv_tol
            .get(relpath)
            .copied()
            .unwrap_or((EQUIV_RTOL, EQUIV_ATOL))
    }

    /// Is a `.map` fixture with no `.simp` partner accepted although its
    /// recorded outputs have a value at fewer than `MIN_CHECKED_INPUTS` inputs?
    fn values_off(&self, relpath: &str) -> bool {
        self.values_off.contains(relpath)
    }
}

/// The committed overrides file, which must read without a bad line: C's
/// checker exits on one, so that a typo waives or tightens nothing.
fn committed_overrides(dir: &str) -> Overrides {
    let o = parse_overrides(
        &std::fs::read_to_string(format!("{dir}/transform_oracle_overrides.txt"))
            .expect("overrides file present"),
    );
    assert!(
        o.bad_lines.is_empty(),
        "transform_oracle_overrides.txt has lines the checker cannot read:\n{}",
        o.bad_lines.join("\n")
    );
    o
}

#[cfg(test)]
mod override_tests {
    use super::*;

    #[test]
    fn parses_independent_rtrip_and_golden_lines() {
        let text = "# comment\n\
                    rtoff.head off\n\
                    loose.head 2e-3 4e-2\n\
                    noisy.map golden-inv off\n\
                    both.map golden off\n\
                    fwdonly.map golden-fwd off\n\
                    rows.map golden-inv-rows 2,3\n\
                    rows.map golden-fwd-rows 0\n";
        let o = parse_overrides(text);
        assert_eq!(o.rtrip("rtoff.head"), None);
        assert_eq!(o.rtrip("loose.head"), Some((2e-3, 4e-2)));
        // golden-only fixture keeps default round-trip enabled
        assert_eq!(o.rtrip("noisy.map"), Some((RTRIP_RTOL, RTRIP_ATOL)));
        assert!(!o.golden_off("rtoff.head", true) && !o.golden_off("rtoff.head", false));
        assert!(!o.golden_off("noisy.map", true) && o.golden_off("noisy.map", false));
        assert!(o.golden_off("both.map", true) && o.golden_off("both.map", false));
        assert!(o.golden_off("fwdonly.map", true) && !o.golden_off("fwdonly.map", false));
        // A row list narrows the skip instead of disabling the direction.
        assert!(!o.golden_off("rows.map", true) && !o.golden_off("rows.map", false));
        assert_eq!(o.golden_skip_rows("rows.map", false), 0b1100);
        assert_eq!(o.golden_skip_rows("rows.map", true), 0b1);
        assert_eq!(o.golden_skip_rows("noisy.map", true), 0);
    }

    #[test]
    fn parses_committed_overrides_file() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/oracle/transform_oracle_overrides.txt"
        );
        let o = parse_overrides(&std::fs::read_to_string(path).unwrap());

        // Every override pinned with its reason. An allowlist rather than an
        // emptiness assertion, so a new one cannot appear unnoticed, and rather
        // than no assertion at all, which would let any switch-off through.
        //
        // tnx-cheb: FitsChan converts the TNX Chebyshev distortion to ordinary
        // polynomial coefficients for a TPN WcsMap (WATCoeffs / Cheb2Poly in
        // fitschan.c), so no ChebyMap is involved. An inverse exists and returns
        // finite coordinates, but the round trip is inaccurate; upstream leaves
        // the TPN inverse, the polynomial branches and the fixture's validity to
        // be investigated apart from ChebyMap. It appears twice because an
        // override is keyed on the relpath and the same object is reached both as
        // the header and as its dump under wcsconv/framesets/.
        //
        // The two CSC sweep headers: wcslib's quadrilateralized spherical cube is
        // a single-precision polynomial fit in both directions, so
        // inverse(forward(P)) lands about 3e-4 deg from forward(P). The pixel
        // tolerance absorbs that, but the sweep image spans 360 deg in x, wider
        // than the quad-cube's canonical plane, so for pixels in the duplicated
        // part the inverse returns the canonical preimage 800 px away, and that
        // preimage forward-maps 3e-4 deg from the original sky, which the alias
        // test cannot absorb. The golden checks still pin both directions.
        let mut rtrip_off: Vec<&str> = o
            .rtrip
            .iter()
            .filter(|(_, v)| v.off)
            .map(|(k, _)| k.as_str())
            .collect();
        rtrip_off.sort_unstable();
        assert_eq!(
            rtrip_off,
            vec![
                "plot/proj/csc-oblique.head",
                "plot/proj/csc.head",
                "wcsconv/framesets/tnx-cheb-head.ast",
                "wcsconv/inputs/tnx-cheb.head",
            ],
            "unexpected round-trip override"
        );
        assert!(
            o.rtrip.values().all(|v| v.off),
            "no fixture should carry a loosened round-trip tolerance, only a \
             disabled one; found {:?}",
            o.rtrip
        );

        // neg_unitnormmap_inv_fwd_diffcentre's inverse output at the all-zero
        // sample is BAD or a rounding-noise direction depending on whether the
        // compiler fuses a multiply and an add, so no recorded value is stable
        // there. Row 2 is that sample. Only that row is skipped: the rest of
        // the inverse section, and the whole forward section, stay pinned.
        //
        // One inverse row of each CSC header: the inverse is a single-precision
        // polynomial, whose result depends on whether multiply-adds are fused.
        // A sky position can change by 0.08 arcsec, which only a row with a
        // small pixel coordinate does not absorb: row 19, axis 0 of the sweep
        // headers is 25.971472740173311 px fused and 25.971496582031193 px
        // not, and row 11, axis 0 of csc-pole.head, and so of its dump, is
        // 7.2033763974905067 px and 7.2033730447292399 px. Only that row is
        // left uncompared in each section.
        let mut golden: Vec<&str> = o.golden.keys().map(String::as_str).collect();
        golden.sort_unstable();
        assert_eq!(
            golden,
            vec![
                "plot/proj/csc-oblique.head",
                "plot/proj/csc.head",
                "simplify/neg_unitnormmap_inv_fwd_diffcentre.map",
                "wcsconv/framesets/csc-pole-head.ast",
                "wcsconv/inputs/csc-pole.head",
            ],
            "unexpected golden override"
        );
        let unm = "simplify/neg_unitnormmap_inv_fwd_diffcentre.map";
        assert!(!o.golden_off(unm, false) && !o.golden_off(unm, true));
        assert_eq!(o.golden_skip_rows(unm, false), 0b100);
        assert_eq!(o.golden_skip_rows(unm, true), 0);
        for (csc, row) in [
            ("plot/proj/csc.head", 19),
            ("plot/proj/csc-oblique.head", 19),
            ("wcsconv/inputs/csc-pole.head", 11),
            ("wcsconv/framesets/csc-pole-head.ast", 11),
        ] {
            assert!(!o.golden_off(csc, false) && !o.golden_off(csc, true));
            assert_eq!(o.golden_skip_rows(csc, false), 1 << row);
            assert_eq!(o.golden_skip_rows(csc, true), 0);
        }

        assert!(o.bad_lines.is_empty(), "{:?}", o.bad_lines);

        // Pairs whose recorded outputs agree, with a value, at fewer than
        // MIN_CHECKED_INPUTS sampled inputs: Regions that are BAD outside
        // themselves at almost every sample, and the spherical cancellation
        // whose rows all disagree as recorded (below).
        let mut equiv_off: Vec<&str> = o.equiv_off.iter().map(String::as_str).collect();
        equiv_off.sort_unstable();
        assert_eq!(
            equiv_off,
            vec![
                "simplify/box_pointlist_merge.map",
                "simplify/cap_box_permmap_null.map",
                "simplify/cap_box_permmap_null_first.map",
                "simplify/cap_pointlist_01.map",
                "simplify/cap_pointlist_02.map",
                "simplify/defunc_nullregion_2d.map",
                "simplify/interval_pointlist_merge.map",
                "simplify/nullregion_merge_tail.map",
                "simplify/nullregion_parallel_merge_pair.map",
                "simplify/nullregion_self_simplify.map",
                "simplify/nullregion_unc_fillfactor_merge.map",
                "simplify/pointlist_parallel_merge_pair.map",
                "simplify/pointlist_unc_fillfactor_merge.map",
                "simplify/sph_fwd_inv_unitradius_cancel.map",
            ],
            "unexpected equiv off override"
        );

        // Rows at which the recorded .map and .simp outputs disagree: Region
        // merges whose uncertainty or mesh differs at the boundary samples,
        // a polygon whose bend is allowed, and the spherical cancellation at
        // every row.
        let mut equiv_rows: Vec<(&str, u64)> =
            o.equiv_rows.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        equiv_rows.sort_unstable();
        let rows = |list: &str| parse_row_list(list);
        assert_eq!(
            equiv_rows,
            vec![
                (
                    "simplify/box_nullregion_merge.map",
                    rows("0,1,7,10,11,14,15,18,19,22,23")
                ),
                (
                    "simplify/box_parallel_merge.map",
                    rows("5,6,7,9,10,12,13,18,19,20,23")
                ),
                ("simplify/box_pointlist_merge.map", rows("3,6,8")),
                (
                    "simplify/box_unc_fillfactor_merge.map",
                    rows("6,7,8,9,10,12,14,17,18,19,20,21,22,23")
                ),
                ("simplify/cap_poly_bend_allowed.map", rows("8")),
                (
                    "simplify/interval_nullregion_merge.map",
                    rows("0,5,7,9,11,13,15,17,19,21,23")
                ),
                (
                    "simplify/interval_parallel_merge.map",
                    rows("5,6,7,9,10,12,13,18,19,20,23")
                ),
                ("simplify/interval_pointlist_merge.map", rows("3,6")),
                (
                    "simplify/interval_unc_fillfactor_merge.map",
                    rows("4,5,6,11,12,16,17,18,19,22,23")
                ),
                (
                    "simplify/merge_box_fillfactor_product.map",
                    rows("5,6,7,9,10,12,13,18,19,20,23")
                ),
                (
                    "simplify/merge_box_meshsize_scaled.map",
                    rows("5,6,7,9,10,12,13,18,19,20,23")
                ),
                (
                    "simplify/merge_interval_meshsize_scaled.map",
                    rows("5,6,7,9,11,12,13,17,19,23")
                ),
                ("simplify/pointlist_parallel_merge_pair.map", rows("6")),
                ("simplify/pointlist_unc_fillfactor_merge.map", rows("6")),
                (
                    "simplify/sph_fwd_inv_unitradius_cancel.map",
                    (1u64 << 24) - 1
                ),
            ],
            "unexpected equiv-rows override"
        );

        // The fitted inverse of a PolyMap is itself an approximation.
        let mut equiv_tol: Vec<(&str, (f64, f64))> =
            o.equiv_tol.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        equiv_tol.sort_by(|a, b| a.0.cmp(b.0));
        assert_eq!(
            equiv_tol,
            vec![("simplify/poly_fitted_inverse_cancel.map", (1e-7, 1e-7))],
            "unexpected equiv-tol override"
        );

        // Lone .maps that are BAD at almost every sample.
        let mut values_off: Vec<&str> = o.values_off.iter().map(String::as_str).collect();
        values_off.sort_unstable();
        assert_eq!(
            values_off,
            vec![
                "simplify/neg_nullregion_series.map",
                "simplify/neg_pointlist_series.map",
                "simplify/neg_wcsmap_perm_disconnect_lower.map",
            ],
            "unexpected values off override"
        );

        // The parser still works, so a future entry would take effect.
        let probe = parse_overrides(
            "a.head off\nb.map golden-inv off\nc.map golden-fwd-rows 0,5,63\n\
             waived.map equiv off\nnotoff.map equiv on\nallbad.map values off\n\
             differs.map equiv-rows 1,2\nloose.map equiv-tol 1e-7 2e-7\n",
        );
        assert_eq!(probe.rtrip("a.head"), None);
        assert!(probe.golden_off("b.map", false));
        assert!(!probe.golden_off("c.map", true));
        assert_eq!(probe.golden_skip_rows("c.map", true), 1 | 1 << 5 | 1 << 63);
        assert_eq!(probe.golden_skip_rows("c.map", false), 0);
        // An equivalence line affects neither round-trip nor golden lookups,
        // and only "off" waives the check.
        assert!(probe.equiv_off("waived.map") && !probe.equiv_off("noisy.map"));
        assert!(!probe.equiv_off("notoff.map"));
        assert_eq!(probe.rtrip("waived.map"), Some((RTRIP_RTOL, RTRIP_ATOL)));
        assert!(!probe.golden_off("waived.map", true) && !probe.golden_off("waived.map", false));
        // A value line is looked up independently of an equivalence line, and
        // a row list for disagreements independently of both.
        assert!(probe.values_off("allbad.map") && !probe.equiv_off("allbad.map"));
        assert!(!probe.values_off("waived.map"));
        assert_eq!(probe.equiv_accept_rows("differs.map"), 0x6);
        assert!(!probe.equiv_off("differs.map"));
        assert_eq!(probe.equiv_accept_rows("waived.map"), 0);
        assert_eq!(probe.rtrip("differs.map"), Some((RTRIP_RTOL, RTRIP_ATOL)));
        assert_eq!(probe.equiv_tol("loose.map"), (1e-7, 2e-7));
        assert_eq!(probe.equiv_tol("differs.map"), (EQUIV_RTOL, EQUIV_ATOL));
        assert_eq!(probe.rtrip("loose.map"), Some((RTRIP_RTOL, RTRIP_ATOL)));
        assert!(probe.bad_lines.is_empty());
        // An equiv-tol line with a tolerance missing, or not positive, is
        // reported and ignored rather than applied with a zero tolerance.
        let probe = parse_overrides(
            "short.map equiv-tol 1e-7\nzero.map equiv-tol 0 0\nfine.map equiv-tol 1e-5 1e-6\n",
        );
        assert_eq!(probe.bad_lines.len(), 2, "{:?}", probe.bad_lines);
        assert_eq!(probe.equiv_tol("short.map"), (EQUIV_RTOL, EQUIV_ATOL));
        assert_eq!(probe.equiv_tol("zero.map"), (EQUIV_RTOL, EQUIV_ATOL));
        assert_eq!(probe.equiv_tol("fine.map"), (1e-5, 1e-6));
    }
}

#[cfg(test)]
mod transform_tests {
    use super::*;

    #[test]
    fn skyframe_longitude_is_cyclic_pixel_is_not() {
        let l = load_fixture("wcsconv/inputs/cobe.head")
            .unwrap()
            .expect_transformable();
        let flags = angular_flags(
            &l,
            &Section {
                relpath: "cobe.head".into(),
                nin: 2,
                nout: 2,
                forward: true,
                inputs: vec![vec![], vec![]],
                outputs: vec![vec![], vec![]],
            },
        );
        assert!(
            flags.iter().any(|&f| f),
            "at least one axis cyclic (sky lon)"
        );
    }

    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn bare_mapping_all_axes_angular() {
        let l = load_fixture("simplify/matrix_diagonal_to_zoom.map")
            .unwrap()
            .expect_transformable();
        let s = Section {
            relpath: "x.map".into(),
            nin: 2,
            nout: 2,
            forward: true,
            inputs: vec![vec![], vec![]],
            outputs: vec![vec![], vec![]],
        };
        assert_eq!(angular_flags(&l, &s), vec![true, true]);
    }

    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn transform_reproduces_oracle_shape() {
        let l = load_fixture("simplify/matrix_diagonal_to_zoom.map")
            .unwrap()
            .expect_transformable();
        let s = Section {
            relpath: "x.map".into(),
            nin: 2,
            nout: 2,
            forward: true,
            inputs: vec![vec![1.0, 2.0], vec![3.0, 4.0]],
            outputs: vec![vec![0.0, 0.0], vec![0.0, 0.0]],
        };
        let out = transform_section(l.mapping().unwrap(), &s).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].len(), 2);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CheckKind {
    GoldenFwd,
    GoldenInv,
    /// Live `.map` and `.simp` outputs differ where the recorded ones agree.
    Equivalence,
    /// The recorded `.map` and `.simp` outputs differ at a row no override
    /// accepts: the simplification changes the transform.
    EquivRecorded,
    /// An `equiv-rows` override names a row whose recorded outputs agree.
    EquivStale,
    /// The recorded `.map` and `.simp` outputs agree, with a value, at fewer
    /// than `MIN_CHECKED_INPUTS` inputs and no override accepts the pair.
    EquivNever,
    /// An `equiv off` override for a pair that is compared.
    EquivOverride,
    /// The `.map` and `.simp` sections have different numbers of outputs.
    EquivShape,
    /// The `.map` and `.simp` sections were sampled at different inputs.
    EquivInputs,
    /// A lone `.map` whose recorded outputs have a value at fewer than
    /// `MIN_CHECKED_INPUTS` inputs and no override accepts it.
    ValuesNever,
    /// A `values off` override for a `.map` that has values.
    ValuesOverride,
    RoundTrip,
}

#[derive(Clone, Copy, Debug)]
struct AxisMiss {
    check: CheckKind,
    row: usize,
    axis: usize,
    reference: f64,
    got: f64,
    rel: f64,
}

fn rel_diff(got: f64, reference: f64) -> f64 {
    let d = (got - reference).abs();
    if reference != 0.0 {
        d / reference.abs()
    } else {
        d
    }
}

/// Wrap-aware on angular axes, plain otherwise (C `axis_match`).
fn axis_match(got: f64, reference: f64, rtol: f64, atol: f64, angular: bool) -> bool {
    if angular {
        within_tol_wrap(got, reference, rtol, atol)
    } else {
        within_tol(got, reference, rtol, atol)
    }
}

/// Golden check A/B: live output vs recorded output, per axis. The absolute
/// tolerance on each axis is scaled to that axis's recorded values.
fn compare_golden(
    check: CheckKind,
    live: &[Vec<f64>],
    recorded: &[Vec<f64>],
    angular: &[bool],
    skip_rows: u64,
) -> Vec<AxisMiss> {
    let mut misses = Vec::new();
    let npoint = recorded.first().map_or(0, Vec::len);
    let atols: Vec<f64> = recorded
        .iter()
        .map(|col| axis_atol(GOLDEN_ATOL, axis_scale(col)))
        .collect();
    for row in 0..npoint {
        if row < 64 && (skip_rows >> row) & 1 == 1 {
            continue;
        }
        for (axis, rec_col) in recorded.iter().enumerate() {
            let (got, reference) = (live[axis][row], rec_col[row]);
            if !axis_match(got, reference, GOLDEN_RTOL, atols[axis], angular[axis]) {
                misses.push(AxisMiss {
                    check,
                    row,
                    axis,
                    reference,
                    got,
                    rel: rel_diff(got, reference),
                });
            }
        }
    }
    misses
}

/// Rows where C's own recorded inverse does not recover the recorded forward
/// input, keyed by fixture. `compare_rtrip` excuses exactly these, and only
/// after the live result has failed both the direct and the aliased
/// comparison, so a row C round-trips is never excused here.
///
/// This is a statement about the corpus, and
/// `reference_rtrip_gaps_are_exactly_the_recorded_set` checks it against the
/// `.oracle` files with no fixture loaded and no live transform involved. It
/// assumes the default round-trip tolerances, which is safe while
/// `transform_oracle_overrides.txt` declares none.
const RTRIP_REFERENCE_GAPS_LICENSED: &[(&str, &[usize])] = &[
    // Keyed on the full relpath: the same object appears both as a header and as
    // its dump under wcsconv/framesets/, and each needs its own entry.
    //
    // tnx-cheb's TNX Chebyshev distortion is converted by FitsChan to ordinary
    // polynomial coefficients for a TPN WcsMap, so no ChebyMap is involved. Its
    // inverse exists and returns finite coordinates, but the round trip is
    // inaccurate for every row, and upstream disables the round-trip check for
    // both relpaths in transform_oracle_overrides.txt until the TPN inverse,
    // the polynomial branches and the fixture's validity are investigated.
    (
        "wcsconv/inputs/tnx-cheb.head",
        &[
            0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
        ],
    ),
    (
        "wcsconv/framesets/tnx-cheb-head.ast",
        &[
            0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
        ],
    ),
    // tsc row 10 is a 360-degree alias: the image is wider than the quad-cube
    // period, so the inverse returns a different pixel that forward-maps to the
    // same sky.
    ("wcsconv/inputs/tsc.head", &[10]),
    ("wcsconv/framesets/tsc-head.ast", &[10]),
    // The six quad-cube sweep headers under plot/proj/ are the same alias three
    // times over: 800 px at 0.45 deg/px span 360 deg, wider than the quad-cube's
    // canonical plane, so for the pixels in the duplicated part (rows 10, 16 and
    // 22 of the sample) the recorded inverse is the canonical preimage 800 px
    // away. For CSC the whole round-trip check is off in
    // transform_oracle_overrides.txt as well, since its single-precision
    // polynomial puts that preimage 3e-4 deg from the original sky.
    ("plot/proj/csc.head", &[10, 16, 22]),
    ("plot/proj/csc-oblique.head", &[10, 16, 22]),
    ("plot/proj/qsc.head", &[10, 16, 22]),
    ("plot/proj/qsc-oblique.head", &[10, 16, 22]),
    ("plot/proj/tsc.head", &[10, 16, 22]),
    ("plot/proj/tsc-oblique.head", &[10, 16, 22]),
    // total_hi row 3: an all-sky CAR header whose corner pixel does not recover.
    ("programs/joye_car_headers/total_hi.head", &[3]),
];

/// Oracle rows whose recorded values were produced by the generator host's
/// compiler contracting a multiply-add, where the unfused arithmetic C's own
/// source prescribes gives a different answer. Each entry replaces the recorded
/// row with the unfused expectation for the golden comparison only, keyed by
/// `(relpath, forward, row, expected outputs)`.
///
/// This is a strengthening, not a relaxation: the substituted row is asserted
/// exactly, at the same tolerance as every other row.
/// `fma_substitutions_replace_rows_that_really_differ` keeps each entry honest
/// by requiring the recorded values to still be the ones being replaced.
const FMA_SUBSTITUTIONS_LICENSED: &[(&str, bool, usize, &[f64])] = &[
    // Empty. It held two rows of
    // `simplify/neg_unitnormmap_inv_fwd_diffcentre.map`, whose inverse
    // reconstructs a center and so lands either exactly on it -- residual zero,
    // output BAD -- or about 1e-16 away, output a unit vector made of rounding
    // noise, depending on whether the compiler contracted a multiply and an add.
    // No value there is stable, so upstream disables that section's inverse
    // golden check outright rather than pinning a value, and a substitution can
    // no longer apply. See `docs/issues/c-library-quirks.md`.
];

/// The reference a golden comparison should use: the recorded outputs, with any
/// `FMA_SUBSTITUTIONS_LICENSED` row replaced. Borrows when nothing applies,
/// which is every section but one.
fn substituted_reference<'a>(
    relpath: &str,
    forward: bool,
    recorded: &'a [Vec<f64>],
) -> std::borrow::Cow<'a, [Vec<f64>]> {
    let subs: Vec<_> = FMA_SUBSTITUTIONS_LICENSED
        .iter()
        .filter(|(rp, fwd, _, _)| *rp == relpath && *fwd == forward)
        .collect();
    if subs.is_empty() {
        return std::borrow::Cow::Borrowed(recorded);
    }
    let mut patched = recorded.to_vec();
    for (_, _, row, expect) in subs {
        assert_eq!(
            expect.len(),
            patched.len(),
            "FMA substitution for {relpath} row {row} has {} values but the \
             section has {} axes",
            expect.len(),
            patched.len(),
        );
        for (axis, col) in patched.iter_mut().enumerate() {
            col[*row] = expect[axis];
        }
    }
    std::borrow::Cow::Owned(patched)
}

/// Equivalence check C, gated on stored agreement: compare live `.map` vs
/// live `.simp` only where the recorded values already agree.
/// Number of distinct input points among the rows `p` of `inputs` for which
/// `keep[p]` is set (C `distinct_inputs`).
fn distinct_inputs(inputs: &[Vec<f64>], keep: &[bool]) -> usize {
    let same_row = |p: usize, q: usize| inputs.iter().all(|col| col[q] == col[p]);
    (0..keep.len())
        .filter(|&p| keep[p])
        .filter(|&p| !(0..p).any(|q| keep[q] && same_row(p, q)))
        .count()
}

/// Number of distinct sampled inputs at which a section's recorded outputs
/// include at least one value that is not `BAD_VALUE` (C `valued_inputs`).
fn valued_inputs(s: &Section) -> usize {
    let keep: Vec<bool> = (0..s.npoint())
        .map(|p| s.outputs.iter().any(|col| col[p] != BAD_VALUE))
        .collect();
    distinct_inputs(&s.inputs, &keep)
}

/// What `compare_equiv` found.
struct EquivResult {
    misses: Vec<AxisMiss>,
    /// Distinct inputs at which the recorded outputs agree on every axis and
    /// include a value that is not `BAD_VALUE`: zero when the recorded values
    /// agree nowhere, or only where both forms are BAD.
    nagree: usize,
    /// Accepted rows whose recorded outputs agree, so whose `equiv-rows`
    /// override is stale.
    nstale: usize,
}

/// Equivalence check C. Simplification must not change a Mapping's values, so
/// the `.map` and `.simp` forward outputs must agree at every sampled point,
/// both as recorded and as computed now. Values that are both `BAD_VALUE`
/// agree, since a Region must stay BAD outside itself.
///
/// A row whose recorded outputs disagree is reported as a simplification that
/// changes the transform, unless it is one of `accept_rows` (a bitmap of
/// 0-based rows from the overrides file), in which case the row is not
/// compared at all. A listed row whose recorded outputs agree is stale and
/// reported too. `inputs` holds the sampled inputs, which the `.map` and
/// `.simp` sections share. The absolute tolerance on each axis is scaled to
/// the larger of the two forms' recorded values.
#[allow(clippy::too_many_arguments)]
fn compare_equiv(
    inputs: &[Vec<f64>],
    map_live: &[Vec<f64>],
    simp_live: &[Vec<f64>],
    map_ref: &[Vec<f64>],
    simp_ref: &[Vec<f64>],
    angular: &[bool],
    rtol: f64,
    atol: f64,
    accept_rows: u64,
) -> EquivResult {
    let mut misses = Vec::new();
    let npoint = map_ref.first().map_or(0, Vec::len);
    let mut agree = vec![false; npoint];
    let mut nstale = 0;
    let atols: Vec<f64> = map_ref
        .iter()
        .zip(simp_ref)
        .map(|(m, s)| axis_atol(atol, axis_scale(m).max(axis_scale(s))))
        .collect();
    for row in 0..npoint {
        let mut bad_axis = None;
        let mut row_valued = false;
        for axis in 0..map_ref.len() {
            if !axis_match(
                map_ref[axis][row],
                simp_ref[axis][row],
                rtol,
                atols[axis],
                angular[axis],
            ) {
                bad_axis = Some(axis);
                break;
            } else if map_ref[axis][row] != BAD_VALUE {
                row_valued = true;
            }
        }
        let accepted = row < 64 && (accept_rows >> row) & 1 == 1;
        if accepted {
            if bad_axis.is_none() {
                misses.push(AxisMiss {
                    check: CheckKind::EquivStale,
                    row,
                    axis: 0,
                    reference: simp_ref[0][row],
                    got: map_ref[0][row],
                    rel: 0.0,
                });
                nstale += 1;
            }
            continue;
        }
        if let Some(axis) = bad_axis {
            let (got, reference) = (map_ref[axis][row], simp_ref[axis][row]);
            misses.push(AxisMiss {
                check: CheckKind::EquivRecorded,
                row,
                axis,
                reference,
                got,
                rel: rel_diff(got, reference),
            });
            continue;
        }
        agree[row] = row_valued;
        for axis in 0..map_ref.len() {
            let (a, b) = (map_live[axis][row], simp_live[axis][row]);
            if !axis_match(a, b, rtol, atols[axis], angular[axis]) {
                misses.push(AxisMiss {
                    check: CheckKind::Equivalence,
                    row,
                    axis,
                    reference: b,
                    got: a,
                    rel: rel_diff(a, b),
                });
            }
        }
    }
    EquivResult {
        misses,
        nagree: distinct_inputs(inputs, &agree),
        nstale,
    }
}

/// How a `.simp` forward section relates to the `.map` forward section that
/// comes before it in the oracle (C `pair_state`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PairState {
    /// Not the two forms of one fixture.
    None,
    /// A pair with different numbers of outputs, so their outputs cannot be
    /// compared.
    Shape,
    /// A pair not sampled at the same inputs, so their rows cannot be paired.
    Inputs,
    /// A pair that can be compared.
    Ok,
}

fn pair_state(map: Option<&Section>, simp: &Section) -> PairState {
    let Some(map) = map else {
        return PairState::None;
    };
    if path_stem(&map.relpath) != path_stem(&simp.relpath) {
        return PairState::None;
    }
    if map.nout != simp.nout {
        return PairState::Shape;
    }
    let same_inputs = map.nin == simp.nin
        && map.npoint() == simp.npoint()
        && map.inputs.iter().zip(&simp.inputs).all(|(a, b)| a == b);
    if !same_inputs {
        return PairState::Inputs;
    }
    PairState::Ok
}

/// A failure that is about a section as a whole, not one value: `n` is what
/// was counted against `MIN_CHECKED_INPUTS`, or the `.map`'s output count
/// against the `.simp`'s.
fn section_miss(check: CheckKind, n: usize, against: usize) -> AxisMiss {
    AxisMiss {
        check,
        row: 0,
        axis: 0,
        reference: against as f64,
        got: n as f64,
        rel: 0.0,
    }
}

/// Does C's own recorded inverse recover the recorded forward input at this
/// row? When it does not, `inverse(forward(P)) == P` is not a property of the
/// fixture, and requiring it of the port would assert something about the
/// corpus. Decided from stored data alone — the live transform plays no part —
/// which is the gate `compare_equiv` applies to the shared domain.
fn reference_round_trips(
    fwd: &Section,
    inv_ref: &[Vec<f64>],
    row: usize,
    rtol: f64,
    atol: f64,
) -> bool {
    (0..fwd.nin).all(|a| within_tol(inv_ref[a][row], fwd.inputs[a][row], rtol, atol))
}

/// Round-trip accuracy (GRID corpora): inverse(forward(P)) ~= P, BAD-skipping
/// and alias-aware (a different recovered pixel is accepted if it
/// forward-maps to the same sky). `inv_live` is the live output of the
/// inverse section (i.e. inverse(forward(P))); `inv_ref` is C's recorded
/// output for the same section, which excuses a row C does not round-trip
/// either — checked last, so it can only excuse a row the live comparison has
/// already failed.
fn compare_rtrip(
    map: &dyn Mapping,
    fwd: &Section,
    inv_live: &[Vec<f64>],
    inv_ref: &[Vec<f64>],
    rtol: f64,
    atol: f64,
) -> Vec<AxisMiss> {
    let mut misses = Vec::new();
    let npoint = fwd.npoint();
    // Forward-transform the recovered pixels to detect aliased preimages.
    let recovered = Section {
        relpath: fwd.relpath.clone(),
        nin: fwd.nin,
        nout: fwd.nout,
        forward: true,
        inputs: inv_live.to_vec(),
        outputs: Vec::new(),
    };
    let sky2 = transform_section(map, &recovered).ok();
    let sky_atol: Vec<f64> = fwd
        .outputs
        .iter()
        .map(|col| axis_atol(GOLDEN_ATOL, axis_scale(col)))
        .collect();

    for row in 0..npoint {
        // Skip points whose forward output was BAD (no inverse).
        if (0..fwd.nout).any(|b| fwd.outputs[b][row] == BAD_VALUE) {
            continue;
        }
        let pixel_ok =
            (0..fwd.nin).all(|a| within_tol(inv_live[a][row], fwd.inputs[a][row], rtol, atol));
        if pixel_ok {
            continue;
        }
        // Different pixel: accept if it forward-maps to the same sky.
        if let Some(sky2) = &sky2 {
            let alias = (0..fwd.nout).all(|b| {
                within_tol_wrap(sky2[b][row], fwd.outputs[b][row], GOLDEN_RTOL, sky_atol[b])
            });
            if alias {
                continue;
            }
        }
        // Last: C's own recorded inverse does not recover this pixel either,
        // so the identity is not a property of the fixture.
        if !reference_round_trips(fwd, inv_ref, row, rtol, atol) {
            continue;
        }
        for (a, (inv_col, inp_col)) in inv_live.iter().zip(fwd.inputs.iter()).enumerate() {
            let (got, reference) = (inv_col[row], inp_col[row]);
            if !within_tol(got, reference, rtol, atol) {
                misses.push(AxisMiss {
                    check: CheckKind::RoundTrip,
                    row,
                    axis: a,
                    reference,
                    got,
                    rel: rel_diff(got, reference),
                });
            }
        }
    }
    misses
}

#[cfg(test)]
mod check_tests {
    use super::*;

    #[test]
    fn golden_flags_out_of_tolerance_axis() {
        let live = vec![vec![1.0, 2.0]];
        let recorded = vec![vec![1.0, 2.5]];
        let misses = compare_golden(CheckKind::GoldenFwd, &live, &recorded, &[false], 0);
        assert_eq!(misses.len(), 1);
        assert_eq!((misses[0].row, misses[0].axis), (1, 0));
    }

    /// The absolute tolerance is scaled per axis. Each axis here is out by
    /// 1e-9: a mismatch on the axis in meters, where it is 0.2% of the value,
    /// but not on the axis in radians.
    #[test]
    fn golden_scales_the_absolute_tolerance_to_each_axis() {
        let recorded = vec![vec![0.0, 1.5], vec![5.0e-7, 5.05e-7]];
        let live = vec![vec![1e-9, 1.5], vec![5.01e-7, 5.05e-7]];
        let misses = compare_golden(CheckKind::GoldenFwd, &live, &recorded, &[true, false], 0);
        assert_eq!(misses.len(), 1, "{misses:?}");
        assert_eq!((misses[0].row, misses[0].axis), (0, 1));
    }

    /// Live `.map` and `.simp` outputs that differ where the record agrees
    /// are a mismatch.
    #[test]
    fn equiv_flags_live_divergence_where_the_record_agrees() {
        let inputs = vec![vec![0.0, 1.0]];
        let map_ref = vec![vec![10.0, 1.0]];
        let map_live = vec![vec![10.0, 1.0]];
        let simp_live = vec![vec![10.0, 9.0]];
        let r = compare_equiv(
            &inputs,
            &map_live,
            &simp_live,
            &map_ref,
            &map_ref,
            &[false],
            EQUIV_RTOL,
            EQUIV_ATOL,
            0,
        );
        assert_eq!(r.misses.len(), 1);
        assert_eq!(
            (r.misses[0].row, r.misses[0].check),
            (1, CheckKind::Equivalence)
        );
        assert_eq!((r.nagree, r.nstale), (2, 0));
    }

    /// A row whose recorded `.map` and `.simp` outputs disagree fails unless
    /// the row is accepted, and the distinct inputs at which they agree with
    /// a value are counted: not rows that disagree, not rows that are BAD in
    /// both, and not a repeated input twice. An accepted row that agrees is
    /// stale.
    #[test]
    fn equiv_fails_rows_where_recorded_disagree_unless_accepted() {
        let inputs = vec![vec![0.0, 1.0, 2.0]];
        let r0 = vec![vec![1.0, 2.0, 3.0]];
        let r1 = vec![vec![1.0, 9.0, BAD_VALUE]];
        let eq = |inp: &[Vec<f64>],
                  ml: &[Vec<f64>],
                  sl: &[Vec<f64>],
                  mr: &[Vec<f64>],
                  sr: &[Vec<f64>],
                  acc| {
            compare_equiv(inp, ml, sl, mr, sr, &[false], EQUIV_RTOL, EQUIV_ATOL, acc)
        };
        let r = eq(&inputs, &r0, &r0, &r0, &r1, 0);
        assert_eq!(r.misses.len(), 2, "{:?}", r.misses);
        assert!(r.misses.iter().all(|m| m.check == CheckKind::EquivRecorded));
        assert_eq!((r.misses[0].row, r.misses[1].row), (1, 2));
        assert_eq!((r.nagree, r.nstale), (1, 0));
        let r = eq(&inputs, &r0, &r0, &r0, &r1, 0x6);
        assert!(r.misses.is_empty(), "{:?}", r.misses);
        assert_eq!((r.nagree, r.nstale), (1, 0));
        let none = vec![vec![5.0, 9.0, BAD_VALUE]];
        let r = eq(&inputs, &r0, &r0, &r0, &none, 0x7);
        assert!(r.misses.is_empty(), "{:?}", r.misses);
        assert_eq!(r.nagree, 0);
        let bad2 = vec![vec![BAD_VALUE, BAD_VALUE, 3.0]];
        let r = eq(&inputs, &bad2, &bad2, &bad2, &bad2, 0);
        assert!(r.misses.is_empty(), "{:?}", r.misses);
        assert_eq!(r.nagree, 1);
        let r = eq(&inputs, &bad2, &bad2, &bad2, &bad2, 0x1);
        assert_eq!(r.nstale, 1);
        assert_eq!(r.misses.len(), 1);
        assert_eq!(
            (r.misses[0].check, r.misses[0].row),
            (CheckKind::EquivStale, 0)
        );
        let rep_in = vec![vec![0.0, 0.0, 1.0]];
        let r = eq(&rep_in, &r0, &r0, &r0, &r0, 0);
        assert!(r.misses.is_empty(), "{:?}", r.misses);
        assert_eq!(r.nagree, 2);
    }

    /// A row counts as valued if any of its outputs is not BAD, and a
    /// repeated input once.
    #[test]
    fn valued_inputs_count_distinct_rows_with_a_value() {
        let sec = Section {
            relpath: "synthetic.map".into(),
            nin: 1,
            nout: 2,
            forward: true,
            inputs: vec![vec![0.0, 1.0, 2.0, 1.0]],
            outputs: vec![
                vec![BAD_VALUE, 1.0, BAD_VALUE, 4.0],
                vec![BAD_VALUE, BAD_VALUE, 2.0, 5.0],
            ],
        };
        assert_eq!(valued_inputs(&sec), 2);
    }

    /// The `.simp` of a `.map` is found by its name, and a pair that cannot be
    /// compared is told apart from two sections that are not a pair, since the
    /// first is a failure and the second is not.
    #[test]
    fn pair_state_tells_an_uncomparable_pair_from_no_pair() {
        let section = |relpath: &str, nin: usize, nout: usize, inputs: Vec<Vec<f64>>| Section {
            relpath: relpath.into(),
            nin,
            nout,
            forward: true,
            inputs,
            outputs: vec![vec![0.0; 2]; nout],
        };
        let map = section("same.map", 1, 1, vec![vec![1.0, 2.0]]);
        let simp = section("same.simp", 1, 1, vec![vec![1.0, 2.0]]);
        assert_eq!(pair_state(Some(&map), &simp), PairState::Ok);
        assert_eq!(pair_state(None, &simp), PairState::None);
        let other = section("nout.simp", 1, 2, vec![vec![1.0, 2.0]]);
        assert_eq!(pair_state(Some(&map), &other), PairState::None);
        let nout = section("same.simp", 1, 2, vec![vec![1.0, 2.0]]);
        assert_eq!(pair_state(Some(&map), &nout), PairState::Shape);
        let npoint = section("same.simp", 1, 1, vec![vec![1.0]]);
        assert_eq!(pair_state(Some(&map), &npoint), PairState::Inputs);
        let where_ = section("same.simp", 1, 1, vec![vec![1.0, 5.0]]);
        assert_eq!(pair_state(Some(&map), &where_), PairState::Inputs);
        let nin = section("same.simp", 2, 1, vec![vec![1.0, 2.0], vec![0.0, 0.0]]);
        assert_eq!(pair_state(Some(&map), &nin), PairState::Inputs);
    }

    #[test]
    fn rtrip_excuses_only_rows_the_reference_also_fails() {
        // A 1-axis identity mapping, so the alias escape is easy to reason
        // about: a recovered pixel forward-maps to itself.
        let map = starlink_ast::mappings::UnitMap::new(1).unwrap();
        let fwd = Section {
            relpath: "synthetic.head".into(),
            nin: 1,
            nout: 1,
            forward: true,
            inputs: vec![vec![10.0, 20.0, 30.0, 40.0]],
            outputs: vec![vec![10.0, 20.0, 30.0, 40.0]],
        };
        //            row 0: live recovers                     -> pass
        //            row 1: live wrong, reference recovers    -> MISS
        //            row 2: live wrong, reference also wrong  -> excused
        //            row 3: live recovers, reference wrong    -> pass (order)
        let inv_live = vec![vec![10.0, 99.0, 99.0, 40.0]];
        let inv_ref = vec![vec![10.0, 20.0, 77.0, 55.0]];
        let misses = compare_rtrip(&map, &fwd, &inv_live, &inv_ref, RTRIP_RTOL, RTRIP_ATOL);
        assert_eq!(misses.len(), 1, "only row 1 may be reported: {misses:?}");
        assert_eq!(misses[0].row, 1);
    }
}

enum Outcome {
    Pass,
    LoadFail(String),
    /// Loads as something with no transform in the port (a bare Frame);
    /// `identity` says whether C's recorded outputs equal the inputs.
    Untransformable {
        reason: String,
        identity: bool,
    },
    SkippedByOverride(String),
    Arity(String),
    Mismatch(Vec<AxisMiss>),
}

struct SectionReport {
    relpath: String,
    forward: bool,
    outcome: Outcome,
    /// The round-trip check ran for this section.
    rtrip: bool,
    /// The `.map`/`.simp` equivalence check ran for this section.
    equiv: bool,
}

/// Does relpath end with the given extension?
fn has_ext(relpath: &str, ext: &str) -> bool {
    relpath.rsplit('.').next().map(|e| format!(".{e}")) == Some(ext.to_string())
}

/// Stem (path minus final extension).
fn path_stem(relpath: &str) -> &str {
    match relpath.rfind('.') {
        Some(i) => &relpath[..i],
        None => relpath,
    }
}

/// Run every section of one oracle file. Never asserts; records an outcome
/// per section. Section pairing mirrors the C generator's emission order.
fn run_oracle(oracle_text: &str, overrides: &Overrides) -> Vec<SectionReport> {
    let sections = parse_oracle(oracle_text).expect("oracle parses");
    let mut reports = Vec::with_capacity(sections.len());
    // The forward .simp sections of this oracle, for finding a .map's partner.
    let simp_fwd: std::collections::HashSet<String> = sections
        .iter()
        .filter(|s| s.forward && has_ext(&s.relpath, ".simp"))
        .map(|s| s.relpath.clone())
        .collect();

    // One-slot caches keyed on the C emission order.
    let mut prev_fwd: Option<Section> = None; // for round-trip
    let mut prev_map: Option<(Section, Vec<Vec<f64>>)> = None; // (.map fwd, its live outputs) for equiv

    for s in sections {
        let loaded = match load_fixture(&s.relpath) {
            Ok(Transformable(l)) => *l,
            Ok(Untransformable(reason)) => {
                let identity = s.nin == s.nout
                    && s.inputs
                        .iter()
                        .zip(&s.outputs)
                        .all(|(i, o)| i.iter().zip(o).all(|(a, b)| a.to_bits() == b.to_bits()));
                reports.push(SectionReport {
                    relpath: s.relpath.clone(),
                    forward: s.forward,
                    outcome: Outcome::Untransformable {
                        reason: reason.into(),
                        identity,
                    },
                    rtrip: false,
                    equiv: false,
                });
                continue;
            }
            Err(e) => {
                reports.push(SectionReport {
                    relpath: s.relpath.clone(),
                    forward: s.forward,
                    outcome: Outcome::LoadFail(e),
                    rtrip: false,
                    equiv: false,
                });
                continue;
            }
        };
        let map = loaded.mapping().expect("load_fixture guaranteed a mapping");
        let live = match transform_section(map, &s) {
            Ok(v) => v,
            Err(e) => {
                reports.push(SectionReport {
                    relpath: s.relpath.clone(),
                    forward: s.forward,
                    outcome: Outcome::Arity(e),
                    rtrip: false,
                    equiv: false,
                });
                continue;
            }
        };
        let angular = angular_flags(&loaded, &s);
        let mut misses: Vec<AxisMiss> = Vec::new();
        let mut skipped_by_override = false;
        let (mut rtrip_ran, mut equiv_ran) = (false, false);

        // Golden check (fwd or inv), unless disabled by an override. A row
        // list narrows the skip to the named rows rather than the direction,
        // so the section still counts as compared.
        let skip_rows = overrides.golden_skip_rows(&s.relpath, s.forward);
        if overrides.golden_off(&s.relpath, s.forward) {
            skipped_by_override = true;
        } else {
            let kind = if s.forward {
                CheckKind::GoldenFwd
            } else {
                CheckKind::GoldenInv
            };
            let reference = substituted_reference(&s.relpath, s.forward, &s.outputs);
            misses.extend(compare_golden(kind, &live, &reference, &angular, skip_rows));
        }

        // Round-trip: an inverse section of a GRID fixture paired with the
        // immediately-preceding forward section of the same fixture.
        let grid = has_ext(&s.relpath, ".head") || has_ext(&s.relpath, ".ast");
        if !s.forward
            && grid
            && let Some(fwd) = prev_fwd
                .as_ref()
                .filter(|f| f.relpath == s.relpath && f.nin == s.nout && f.npoint() == s.npoint())
            && let Some((rtol, atol)) = overrides.rtrip(&s.relpath)
        {
            misses.extend(compare_rtrip(map, fwd, &live, &s.outputs, rtol, atol));
            rtrip_ran = true;
        }

        // Equivalence: a .simp forward whose stem matches the cached .map fwd.
        // A pair that cannot be compared fails, since it would otherwise pass
        // whatever its simplification did.
        if s.forward && has_ext(&s.relpath, ".simp") {
            match pair_state(prev_map.as_ref().map(|(m, _)| m), &s) {
                PairState::None => {}
                PairState::Shape => {
                    let (mmap, _) = prev_map.as_ref().expect("a pair has a .map");
                    misses.push(section_miss(CheckKind::EquivShape, mmap.nout, s.nout));
                }
                PairState::Inputs => {
                    // The comparison pairs rows by index, so it means nothing
                    // unless the two forms were sampled at the same points.
                    misses.push(section_miss(CheckKind::EquivInputs, 0, 0));
                }
                PairState::Ok => {
                    let (mmap, mlive) = prev_map.as_ref().expect("a pair has a .map");
                    let (ertol, eatol) = overrides.equiv_tol(&mmap.relpath);
                    let r = compare_equiv(
                        &s.inputs,
                        mlive,
                        &live,
                        &mmap.outputs,
                        &s.outputs,
                        &angular,
                        ertol,
                        eatol,
                        overrides.equiv_accept_rows(&mmap.relpath),
                    );
                    misses.extend(r.misses);
                    // A pair whose recorded outputs agree, with a value, at
                    // too few inputs is barely compared, so it fails unless
                    // the overrides file accepts it, and an override for a
                    // pair that is compared is stale. Both depend only on the
                    // recorded values.
                    let waived = overrides.equiv_off(&mmap.relpath);
                    if r.nagree < MIN_CHECKED_INPUTS && !waived {
                        misses.push(section_miss(
                            CheckKind::EquivNever,
                            r.nagree,
                            MIN_CHECKED_INPUTS,
                        ));
                    } else if r.nagree >= MIN_CHECKED_INPUTS && waived {
                        misses.push(section_miss(
                            CheckKind::EquivOverride,
                            r.nagree,
                            MIN_CHECKED_INPUTS,
                        ));
                    }
                    equiv_ran = true;
                }
            }
        }

        // A .map with no .simp partner is checked only against its recorded
        // outputs, so those must give a value at enough inputs to pin
        // something; the same rules apply as to a pair.
        if s.forward
            && has_ext(&s.relpath, ".map")
            && !simp_fwd.contains(&format!("{}.simp", path_stem(&s.relpath)))
        {
            let nvalued = valued_inputs(&s);
            let waived = overrides.values_off(&s.relpath);
            if nvalued < MIN_CHECKED_INPUTS && !waived {
                misses.push(section_miss(
                    CheckKind::ValuesNever,
                    nvalued,
                    MIN_CHECKED_INPUTS,
                ));
            } else if nvalued >= MIN_CHECKED_INPUTS && waived {
                misses.push(section_miss(
                    CheckKind::ValuesOverride,
                    nvalued,
                    MIN_CHECKED_INPUTS,
                ));
            }
        }

        // Update caches (before moving `s` into the report).
        if s.forward {
            prev_fwd = Some(clone_section_meta(&s));
        }
        if s.forward && has_ext(&s.relpath, ".map") {
            prev_map = Some((clone_section_meta(&s), live.clone()));
        }

        let outcome = if skipped_by_override && misses.is_empty() {
            Outcome::SkippedByOverride(format!("golden-{}", if s.forward { "fwd" } else { "inv" }))
        } else if misses.is_empty() {
            Outcome::Pass
        } else {
            Outcome::Mismatch(misses)
        };
        reports.push(SectionReport {
            relpath: s.relpath,
            forward: s.forward,
            outcome,
            rtrip: rtrip_ran,
            equiv: equiv_ran,
        });
    }
    reports
}

/// Cheap copy of a section including its data columns (the caches need the
/// recorded inputs/outputs for later pairing).
fn clone_section_meta(s: &Section) -> Section {
    Section {
        relpath: s.relpath.clone(),
        nin: s.nin,
        nout: s.nout,
        forward: s.forward,
        inputs: s.inputs.clone(),
        outputs: s.outputs.clone(),
    }
}

#[cfg(test)]
mod driver_tests {
    use super::*;

    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn runs_framesets_oracle_without_panicking() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/oracle");
        let oracle = std::fs::read_to_string(format!("{dir}/framesets.oracle")).unwrap();
        let ov = committed_overrides(dir);
        let reports = run_oracle(&oracle, &ov);
        assert_eq!(reports.len(), 430, "framesets.oracle has 430 sections");
    }
}

fn check_name(c: CheckKind) -> &'static str {
    match c {
        CheckKind::GoldenFwd => "golden-fwd",
        CheckKind::GoldenInv => "golden-inv",
        CheckKind::Equivalence => "equivalence",
        CheckKind::EquivRecorded => "equiv-recorded",
        CheckKind::EquivStale => "equiv-rows",
        CheckKind::EquivNever => "equiv-never",
        CheckKind::EquivOverride => "equiv-override",
        CheckKind::EquivShape => "equiv-shape",
        CheckKind::EquivInputs => "equiv-inputs",
        CheckKind::ValuesNever => "values-never",
        CheckKind::ValuesOverride => "values-override",
        CheckKind::RoundTrip => "round-trip",
    }
}

/// Coarse magnitude bucket for a mismatch's worst relative divergence.
fn magnitude_bucket(rel: f64, bad_mismatch: bool) -> &'static str {
    if bad_mismatch {
        "bad-mismatch"
    } else if rel <= 1e-6 {
        "<=1e-6"
    } else if rel <= 1e-3 {
        "1e-6..1e-3"
    } else if rel <= 1.0 {
        "1e-3..1"
    } else {
        ">1"
    }
}

/// Minimal JSON string escaping (quotes, backslashes, control chars).
fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

/// A mismatch's worst (highest-rel) axis, and whether it is a BAD mismatch.
fn worst_miss(misses: &[AxisMiss]) -> Option<(&AxisMiss, bool)> {
    misses
        .iter()
        .map(|m| {
            let bad = m.got == BAD_VALUE || m.reference == BAD_VALUE;
            (m, bad)
        })
        .max_by(|a, b| {
            a.0.rel
                .partial_cmp(&b.0.rel)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
}

/// Write the machine-readable divergence report as JSON (no serde: this crate
/// has no serde dependency, and the schema is tiny and fixed).
fn write_json_report(path: &str, reports: &[SectionReport]) -> std::io::Result<()> {
    let mut pass = 0;
    let mut load_fail = 0;
    let mut skipped = 0;
    let mut skipped_override = 0;
    let mut arity = 0;
    let mut failed = 0;

    let mut sections_json = String::new();
    for r in reports {
        let (status, detail) = match &r.outcome {
            Outcome::Pass => {
                pass += 1;
                ("pass".to_string(), String::new())
            }
            Outcome::LoadFail(e) => {
                load_fail += 1;
                ("load-fail".to_string(), e.clone())
            }
            Outcome::Untransformable { reason, .. } => {
                skipped += 1;
                ("skipped".to_string(), reason.clone())
            }
            Outcome::SkippedByOverride(e) => {
                skipped_override += 1;
                ("skipped-override".to_string(), e.clone())
            }
            Outcome::Arity(e) => {
                arity += 1;
                ("arity".to_string(), e.clone())
            }
            Outcome::Mismatch(m) => {
                failed += 1;
                let (worst, bad) = worst_miss(m).unwrap();
                (
                    format!("mismatch:{}", check_name(worst.check)),
                    format!(
                        "bucket={} worst_rel={:.3e} nmiss={} ref={:.17e} got={:.17e}",
                        magnitude_bucket(worst.rel, bad),
                        worst.rel,
                        m.len(),
                        worst.reference,
                        worst.got
                    ),
                )
            }
        };
        let _ = writeln!(
            sections_json,
            "    {{\"relpath\":\"{}\",\"forward\":{},\"status\":\"{}\",\"detail\":\"{}\"}},",
            json_escape(&r.relpath),
            r.forward,
            status,
            json_escape(&detail)
        );
    }
    // Trim trailing comma+newline for valid JSON.
    let sections_json = sections_json.trim_end().trim_end_matches(',');

    let json = format!(
        "{{\n  \"totals\": {{\"sections\":{},\"pass\":{},\"failed\":{},\"skipped\":{},\"skipped_override\":{},\"load_fail\":{},\"arity\":{}}},\n  \"sections\": [\n{}\n  ]\n}}\n",
        reports.len(),
        pass,
        failed,
        skipped,
        skipped_override,
        load_fail,
        arity,
        sections_json
    );
    std::fs::write(path, json)?;

    // stdout human summary: headline + worst divergences.
    println!(
        "transform-oracle: {} sections | pass={} fail={} skip={} skip-override={} load-fail={} arity={}",
        reports.len(),
        pass,
        failed,
        skipped,
        skipped_override,
        load_fail,
        arity
    );
    let mut worst: Vec<(&str, bool, f64, &AxisMiss)> = reports
        .iter()
        .filter_map(|r| match &r.outcome {
            Outcome::Mismatch(m) => {
                worst_miss(m).map(|(w, _bad)| (r.relpath.as_str(), r.forward, w.rel, w))
            }
            _ => None,
        })
        .collect();
    worst.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    println!("worst {} divergences:", worst.len().min(40));
    for (relpath, forward, rel, m) in worst.iter().take(40) {
        println!(
            "  {:<52} {:<7} {:<11} rel={:.3e} row={} axis={} ref={:.6e} got={:.6e}",
            relpath,
            if *forward { "fwd" } else { "inv" },
            check_name(m.check),
            rel,
            m.row,
            m.axis,
            m.reference,
            m.got
        );
    }
    Ok(())
}

/// SlaMap-family oracle sections not yet matching C, each with a one-line
/// reason. The goal is to keep this list empty; it only ever shrinks. A
/// section is identified by `(relpath, forward)`. Reasons must name the
/// divergence class (e.g. `"simplifier: normal-form"` for a `.simp`
/// equivalence gap that belongs to Phase 2, not to SlaMap transform math). A
/// precession-only divergence is never a legitimate entry: palPrec is the
/// same C code on both sides, so C and Rust must agree there.
///
/// After the Phase 1 transform fixes (scalar carrier, AMP arg order,
/// per-step longitude normalization, bad-args guard) every SlaMap section
/// matches the C oracle, so this list is empty.
const SLAMAP_ORACLE_EXCLUDED: &[(&str, bool, &str)] = &[
    // Empty: SlaMap transform parity with C is proven for the whole *sla*
    // simplify corpus. Add a row only for a genuinely out-of-Phase-1 gap,
    // with a specific reason.
];

/// SlaMap-family sections the gate compares, exactly, so that a rename,
/// deletion or addition of a fixture fails it; then the round-trip and
/// equivalence checks those sections run.
const SLAMAP_SECTION_FLOOR: usize = 136;
const SLAMAP_RTRIP_CHECKS: usize = 0;
const SLAMAP_EQUIV_CHECKS: usize = 31;

/// Is this oracle section owned by SlaMap transform math (a *sla* fixture in
/// the simplify corpus)?
fn is_slamap_section(relpath: &str) -> bool {
    let base = relpath.rsplit('/').next().unwrap_or(relpath);
    base.contains("sla") // cap_slamap_*, sla_*, slamap_*, neg_sla_*
}

/// Regression gate: every SlaMap-family oracle section matches C, except the
/// explicitly-excluded ones. Mirrors the `NATIVE_READ_EXCLUDED` discipline in
/// `test_wcsconv.rs` — the list only shrinks; an empty list means parity is
/// proven for this class. The two invariants: no un-excluded SlaMap section
/// diverges, and no excluded section secretly passes (a stale entry).
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn slamap_sections_match_oracle() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/oracle");
    let ov = committed_overrides(dir);
    let text =
        std::fs::read_to_string(format!("{dir}/simplify_fixtures.oracle")).expect("oracle present");
    let reports = run_oracle(&text, &ov);

    let excluded: std::collections::HashSet<(&str, bool)> = SLAMAP_ORACLE_EXCLUDED
        .iter()
        .map(|(rp, fwd, _)| (*rp, *fwd))
        .collect();

    // A section fails the gate when its transform outputs diverge from C, the
    // fixture won't load, or its arity no longer matches. Pass /
    // SkippedByOverride / Skipped are all acceptable ("not a divergence").
    let is_fail = |o: &Outcome| {
        matches!(
            o,
            Outcome::Mismatch(_) | Outcome::LoadFail(_) | Outcome::Arity(_)
        )
    };

    let mut unexpected_failures: Vec<String> = Vec::new();
    // Every excluded key that never turned up as a live failure is stale.
    let mut stale_exclusions: std::collections::HashSet<(&str, bool)> = excluded.clone();
    let mut checked = 0usize;

    for r in &reports {
        if !is_slamap_section(&r.relpath) || matches!(r.outcome, Outcome::Untransformable { .. }) {
            continue;
        }
        checked += 1;
        let key = (r.relpath.as_str(), r.forward);
        if excluded.contains(&key) {
            if is_fail(&r.outcome) {
                stale_exclusions.remove(&key);
            }
            // An excluded section that now passes stays in `stale_exclusions`.
        } else if is_fail(&r.outcome) {
            unexpected_failures.push(format!(
                "{} (forward={}): {:?}",
                r.relpath,
                r.forward,
                describe_outcome(&r.outcome),
            ));
        }
    }

    assert!(
        unexpected_failures.is_empty(),
        "SlaMap oracle sections diverged from C (not excluded):\n{}",
        unexpected_failures.join("\n"),
    );
    assert!(
        stale_exclusions.is_empty(),
        "SLAMAP_ORACLE_EXCLUDED entries now pass — remove them:\n{:?}",
        stale_exclusions,
    );
    assert_eq!(
        checked, SLAMAP_SECTION_FLOOR,
        "gate compared {checked} SlaMap sections, not {SLAMAP_SECTION_FLOOR}; fixtures may \
         have been renamed, removed or added"
    );
    let t = tally(&reports, is_slamap_section);
    assert!(t.problems.is_empty(), "{}", t.problems.join("\n"));
    assert_eq!(
        (t.rtrip, t.equiv),
        (SLAMAP_RTRIP_CHECKS, SLAMAP_EQUIV_CHECKS),
        "SlaMap round-trip and equivalence checks run; a regenerated oracle that \
         reorders sections stops them silently"
    );
}

/// Fixtures that load as something with no transform in the port (a bare
/// Frame; see `load_fixture`), so every gate skips their sections, as
/// `(relpath, (forward identity, inverse identity), reason)`: whether C's
/// recorded outputs equal its inputs in each direction, which is what C's
/// unit transform for a Frame gives; a `false` is C behavior the port does
/// not reproduce. A gate fails on a skipped section not listed here, on a
/// listed fixture that is no longer skipped, and on an `identity` that does
/// not match the oracle.
const UNTRANSFORMABLE: &[(&str, (bool, bool), &str)] = &[
    ("serialisation/basicframe.ast", (true, true), "a Frame"),
    ("serialisation/jan-dsb.ast", (true, true), "a DSBSpecFrame"),
    ("serialisation/skyframe.ast", (true, true), "a SkyFrame"),
    (
        "serialisation/skyframe_galactic.ast",
        (true, true),
        "a SkyFrame",
    ),
    ("serialisation/specframe.ast", (true, true), "a SpecFrame"),
    ("serialisation/timeframe.ast", (true, true), "a TimeFrame"),
    ("plot3d/inputs/frame3d.ast", (true, true), "a Frame"),
];

/// What a gate saw over the sections it covers, beyond pass and fail.
struct Tally {
    /// Sections whose round-trip check ran.
    rtrip: usize,
    /// Sections whose `.map`/`.simp` equivalence check ran.
    equiv: usize,
    /// Untransformable sections that do not match `UNTRANSFORMABLE`.
    problems: Vec<String>,
}

fn tally(reports: &[SectionReport], in_gate: impl Fn(&str) -> bool) -> Tally {
    let mut t = Tally {
        rtrip: 0,
        equiv: 0,
        problems: Vec::new(),
    };
    let mut seen = std::collections::BTreeSet::new();
    for r in reports.iter().filter(|r| in_gate(&r.relpath)) {
        t.rtrip += usize::from(r.rtrip);
        t.equiv += usize::from(r.equiv);
        let Outcome::Untransformable { identity, .. } = &r.outcome else {
            continue;
        };
        seen.insert(r.relpath.as_str());
        match UNTRANSFORMABLE.iter().find(|(p, ..)| *p == r.relpath) {
            None => t.problems.push(format!(
                "{} (forward={}) has no transform in the port and is not in UNTRANSFORMABLE",
                r.relpath, r.forward
            )),
            Some((_, (fwd, inv), _)) if (if r.forward { fwd } else { inv }) != identity => t.problems.push(format!(
                "{} (forward={}): UNTRANSFORMABLE disagrees with C's oracle, which says identity={identity}",
                r.relpath, r.forward
            )),
            Some(_) => {}
        }
    }
    for (p, ..) in UNTRANSFORMABLE.iter().filter(|(p, ..)| in_gate(p)) {
        if !seen.contains(p) {
            t.problems
                .push(format!("UNTRANSFORMABLE entry {p} is no longer skipped"));
        }
    }
    t
}

/// Short human description of a non-pass outcome for gate failure messages.
fn describe_outcome(o: &Outcome) -> String {
    match o {
        Outcome::Pass => "pass".to_string(),
        Outcome::LoadFail(e) => format!("load-fail: {e}"),
        Outcome::Untransformable { reason, .. } => format!("untransformable: {reason}"),
        Outcome::SkippedByOverride(e) => format!("skipped-override: {e}"),
        Outcome::Arity(e) => format!("arity: {e}"),
        Outcome::Mismatch(m) => {
            let (worst, bad) = worst_miss(m).expect("mismatch has >=1 miss");
            format!(
                "mismatch:{} bucket={} worst_rel={:.3e} nmiss={} ref={:.6e} got={:.6e}",
                check_name(worst.check),
                magnitude_bucket(worst.rel, bad),
                worst.rel,
                m.len(),
                worst.reference,
                worst.got,
            )
        }
    }
}

/// `.head` oracle sections not yet matching C, each with a one-line reason
/// naming the unported C read-path branch. The goal is to keep this list
/// empty; it only ever shrinks. A section is identified by `(relpath,
/// forward)`. These are FITS-read structural gaps (the decoded object has a
/// different shape/attribute than C), never serialization or simplifier
/// artifacts — the `.ast`/`.simp` corpus is already byte-exact.
const HEAD_ORACLE_EXCLUDED: &[(&str, bool, &str)] = &[];

/// `.head` sections the gate compares, exactly, so that a rename, deletion or
/// addition of a fixture fails it; then the round-trip and equivalence checks
/// those sections run.
const HEAD_SECTION_FLOOR: usize = 482;
const HEAD_RTRIP_CHECKS: usize = 238;
const HEAD_EQUIV_CHECKS: usize = 0;

/// Is this oracle section a `.head` FITS-read fixture?
fn is_head_section(relpath: &str) -> bool {
    relpath.ends_with(".head")
}

/// Regression gate: every `.head` oracle section matches C, except the
/// explicitly-excluded ones. The list only shrinks; an empty list means parity
/// is proven for all FITS-read fixtures. The two invariants: no un-excluded
/// head section diverges, and no excluded section secretly passes (a stale
/// entry).
#[test]
fn head_sections_match_oracle() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/oracle");
    let ov = committed_overrides(dir);
    let text = std::fs::read_to_string(format!("{dir}/headers.oracle")).expect("oracle present");
    let reports = run_oracle(&text, &ov);

    let excluded: std::collections::HashSet<(&str, bool)> = HEAD_ORACLE_EXCLUDED
        .iter()
        .map(|(rp, fwd, _)| (*rp, *fwd))
        .collect();

    // A section fails the gate when its transform outputs diverge from C, the
    // fixture won't load, or its arity no longer matches. Pass /
    // SkippedByOverride / Skipped are all acceptable ("not a divergence").
    let is_fail = |o: &Outcome| {
        matches!(
            o,
            Outcome::Mismatch(_) | Outcome::LoadFail(_) | Outcome::Arity(_)
        )
    };

    let mut unexpected_failures: Vec<String> = Vec::new();
    // Every excluded key that never turned up as a live failure is stale.
    let mut stale_exclusions: std::collections::HashSet<(&str, bool)> = excluded.clone();
    let mut checked = 0usize;

    for r in &reports {
        if !is_head_section(&r.relpath) || matches!(r.outcome, Outcome::Untransformable { .. }) {
            continue;
        }
        checked += 1;
        let key = (r.relpath.as_str(), r.forward);
        if excluded.contains(&key) {
            if is_fail(&r.outcome) {
                stale_exclusions.remove(&key);
            }
            // An excluded section that now passes stays in `stale_exclusions`.
        } else if is_fail(&r.outcome) {
            unexpected_failures.push(format!(
                "{} (forward={}): {:?}",
                r.relpath,
                r.forward,
                describe_outcome(&r.outcome),
            ));
        }
    }

    assert!(
        unexpected_failures.is_empty(),
        "head oracle sections diverged from C (not excluded):\n{}",
        unexpected_failures.join("\n"),
    );
    assert!(
        stale_exclusions.is_empty(),
        "HEAD_ORACLE_EXCLUDED entries now pass — remove them:\n{:?}",
        stale_exclusions,
    );
    assert_eq!(
        checked, HEAD_SECTION_FLOOR,
        "gate compared {checked} head sections, not {HEAD_SECTION_FLOOR}; fixtures may \
         have been renamed, removed or added"
    );
    let t = tally(&reports, is_head_section);
    assert!(t.problems.is_empty(), "{}", t.problems.join("\n"));
    assert_eq!(
        (t.rtrip, t.equiv),
        (HEAD_RTRIP_CHECKS, HEAD_EQUIV_CHECKS),
        "head round-trip and equivalence checks run; a regenerated oracle that \
         reorders sections stops them silently"
    );
}

/// Simplify-corpus oracle sections not yet matching C, each with a one-line
/// reason. Same discipline as `HEAD_ORACLE_EXCLUDED` and
/// `SLAMAP_ORACLE_EXCLUDED`: identified by `(relpath, forward)`, only ever
/// shrinks, and empty means parity is proven.
///
/// A `LoadFail` on a fixture naming a class the port has not implemented does
/// not belong here: those are named in `DEFERRED_LOAD` above, and counted in
/// `test_deferred_fixtures.rs` (`PLAN.md` §4). Everything else is a defect to
/// fix.
const SIMPLIFY_ORACLE_EXCLUDED: &[(&str, bool, &str)] = &[];

/// Simplify-corpus sections the gate compares, exactly, so that a rename,
/// deletion or addition of a fixture fails it: every section `is_simplify_section`
/// admits, which leaves out the `.head` and SlaMap sections, less the
/// `UNTRANSFORMABLE` ones. The number is read from the regenerated oracles at
/// each pin move, not derived. The round-trip and equivalence counts after
/// it are the checks those sections run, which depend on the oracle's
/// section order.
const SIMPLIFY_SECTION_FLOOR: usize = 2006;
const SIMPLIFY_RTRIP_CHECKS: usize = 206;
const SIMPLIFY_EQUIV_CHECKS: usize = 324;

/// Is this oracle section part of the simplify corpus (a `simplify/`
/// relpath or a top-level `.ast`/`.map`/`.simp` fixture)? This is everything
/// the `.head` and SlaMap gates do not already cover.
fn is_simplify_section(relpath: &str) -> bool {
    !is_head_section(relpath) && !is_slamap_section(relpath)
}

/// Does this section's fixture resolve to the deferred-class staging area?
///
/// Oracle sections whose fixture this port cannot load, each with the class that
/// stops it.
///
/// A named list rather than a directory: the fixture tree is a byte-identical
/// mirror of upstream's, and a carve-out directory would encode a fact about this
/// port as a property of both repositories. Every entry was checked against the
/// fixture's own contents, not inferred from its name.
///
/// Empty: every fixture the oracle names loads. The table survives so a
/// fixture the reader cannot build has a home, and
/// `deferred_fixtures_still_fail_to_load` fails when an entry starts loading.
const DEFERRED_LOAD: &[(&str, &str)] = &[];

fn is_deferred_class_fixture(relpath: &str) -> bool {
    DEFERRED_LOAD.iter().any(|(f, _)| *f == relpath)
}

/// A deferred entry that has started loading must surface, or the port keeps
/// skipping work it could now do. The complement of the gates' own exclusion
/// lists: those shrink when a divergence is fixed, this shrinks when a class
/// lands.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn deferred_fixtures_still_fail_to_load() {
    let mut now_loading = Vec::new();
    for (file, reason) in DEFERRED_LOAD {
        let path = resolve_fixture(file).unwrap_or_else(|| panic!("stale entry: {file}"));
        let text = std::fs::read_to_string(&path).unwrap();
        if from_native_string(&text).is_ok() {
            now_loading.push((*file, *reason));
        }
    }
    assert!(
        now_loading.is_empty(),
        "these now load -- delete their DEFERRED_LOAD rows and let the gates \
         cover them: {now_loading:?}"
    );
}

/// Regression gate over every oracle section the `.head` and SlaMap gates do
/// not cover — the simplify corpus, which contains most of the sections.
///
/// Without this the majority of the corpus was read only by
/// `transform_oracle_report`, which is `#[ignore]` and does not assert, so a
/// divergence there failed nothing.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn simplify_sections_match_oracle() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/oracle");
    let ov = committed_overrides(dir);
    let mut reports = Vec::new();
    for name in [
        "simplify_fixtures.oracle",
        "headers.oracle",
        "framesets.oracle",
    ] {
        let text = std::fs::read_to_string(format!("{dir}/{name}")).expect("oracle present");
        reports.extend(run_oracle(&text, &ov));
    }

    let excluded: std::collections::HashSet<(&str, bool)> = SIMPLIFY_ORACLE_EXCLUDED
        .iter()
        .map(|(rp, fwd, _)| (*rp, *fwd))
        .collect();

    // A section fails the gate when its transform outputs diverge from C, the
    // fixture won't load, or its arity no longer matches. Pass /
    // SkippedByOverride / Skipped are all acceptable ("not a divergence").
    let is_fail = |o: &Outcome| {
        matches!(
            o,
            Outcome::Mismatch(_) | Outcome::LoadFail(_) | Outcome::Arity(_)
        )
    };

    let mut unexpected_failures: Vec<String> = Vec::new();
    let mut stale_exclusions: std::collections::HashSet<(&str, bool)> = excluded.clone();
    let mut checked = 0usize;

    for r in &reports {
        if !is_simplify_section(&r.relpath) {
            continue;
        }
        // A deferred-class fixture may fail to load, and only that way.
        if matches!(r.outcome, Outcome::LoadFail(_)) && is_deferred_class_fixture(&r.relpath) {
            continue;
        }
        if matches!(r.outcome, Outcome::Untransformable { .. }) {
            continue;
        }
        checked += 1;
        let key = (r.relpath.as_str(), r.forward);
        if excluded.contains(&key) {
            if is_fail(&r.outcome) {
                stale_exclusions.remove(&key);
            }
            // An excluded section that now passes stays in `stale_exclusions`.
        } else if is_fail(&r.outcome) {
            unexpected_failures.push(format!(
                "{} (forward={}): {:?}",
                r.relpath,
                r.forward,
                describe_outcome(&r.outcome),
            ));
        }
    }

    assert!(
        unexpected_failures.is_empty(),
        "simplify oracle sections diverged from C (not excluded):\n{}",
        unexpected_failures.join("\n"),
    );
    assert!(
        stale_exclusions.is_empty(),
        "SIMPLIFY_ORACLE_EXCLUDED entries now pass — remove them:\n{:?}",
        stale_exclusions,
    );
    assert_eq!(
        checked, SIMPLIFY_SECTION_FLOOR,
        "gate compared {checked} simplify sections, not {SIMPLIFY_SECTION_FLOOR}; fixtures may \
         have been renamed, removed or added"
    );
    let t = tally(&reports, is_simplify_section);
    assert!(t.problems.is_empty(), "{}", t.problems.join("\n"));
    assert_eq!(
        (t.rtrip, t.equiv),
        (SIMPLIFY_RTRIP_CHECKS, SIMPLIFY_EQUIV_CHECKS),
        "simplify round-trip and equivalence checks run; a regenerated oracle that \
         reorders sections stops them silently"
    );
}

/// Every oracle section is covered by one of the three asserting gates, so a
/// divergence anywhere in the corpus fails a test rather than only showing up
/// in the `#[ignore]` report.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn every_oracle_section_is_gated() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/oracle");
    let mut ungated = Vec::new();
    let mut total = 0usize;
    for name in [
        "simplify_fixtures.oracle",
        "headers.oracle",
        "framesets.oracle",
    ] {
        let text = std::fs::read_to_string(format!("{dir}/{name}")).expect("oracle present");
        for s in parse_oracle(&text).expect("oracle parses") {
            total += 1;
            if !is_head_section(&s.relpath)
                && !is_slamap_section(&s.relpath)
                && !is_simplify_section(&s.relpath)
            {
                ungated.push(s.relpath);
            }
        }
    }
    assert!(
        ungated.is_empty(),
        "oracle sections covered by no gate:\n{ungated:?}",
    );
    assert_eq!(
        total, EXPECTED_ORACLE_SECTION_COUNT,
        "gates must span every section"
    );
}

/// Fixtures the generator scans that have no oracle section, each with its
/// reason, as `fixtures/oracle/README.md` accounts for them: the simplify
/// fixtures with no transform in either direction, the two headers that are
/// dumps of a bare CmpFrame carrying no Mapping, and the dumps that are not
/// Mappings at all. An allowlist rather than a count, so a fixture that gains
/// or loses its section is named.
const NO_SECTION: &[(&str, &str)] = &[
    (
        "simplify/cap_matrixmap_04.map",
        "no transform in either direction",
    ),
    (
        "simplify/cap_specmap_02.map",
        "no transform in either direction",
    ),
    (
        "simplify/cap_specmap_02.simp",
        "no transform in either direction",
    ),
    (
        "simplify/neg_ratemap_different_inner.map",
        "no transform in either direction",
    ),
    (
        "simplify/neg_ratemap_diff_indices.map",
        "no transform in either direction",
    ),
    (
        "simplify/neg_ratemap_diff_inner.map",
        "no transform in either direction",
    ),
    (
        "simplify/ratemap_inverse_cancel.map",
        "no transform in either direction",
    ),
    (
        "simplify/selectormap_inverse_cancel.map",
        "no transform in either direction",
    ),
    (
        "simplify/selectormap_inverse_cancel_tail.map",
        "no transform in either direction",
    ),
    (
        "wcsconv/inputs/specflux.head",
        "reads as a bare CmpFrame, which C's loader takes from a header only as a FrameSet",
    ),
    (
        "wcsconv/inputs/timeplot.head",
        "reads as a bare CmpFrame, which C's loader takes from a header only as a FrameSet",
    ),
    (
        "programs/teststcschan/stcschan-test1-doc3-props.ast",
        "a KeyMap",
    ),
    (
        "programs/testmocchan/backcompat_json.ast",
        "a MocChan, not a Mapping",
    ),
    (
        "programs/testmocchan/backcompat_string.ast",
        "a MocChan, not a Mapping",
    ),
];

/// Every fixture the generator scans has a section for each direction it
/// defines, unless `NO_SECTION` accounts for it: the port of
/// `check_transform_oracle.c`'s `--corpus` scan (`check_coverage`), which loads
/// each fixture that lacks a section for either direction and fails with
/// `NOSECTION` for a direction the fixture defines, because
/// `gen_transform_oracle` writes a section for every such direction and a
/// missing one means the oracle predates the fixture, or a change that gave it
/// that direction. The scan is the generator's:
/// `simplify/` for `.map` and `.simp`, and the whole tree for `.head` and
/// `.ast`. C passes over a fixture that does not load or has no transform;
/// this test also requires each such absence to be listed, so the accounting
/// the README keeps is checked rather than described.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn every_transformable_fixture_has_a_section() {
    const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    // Whether each fixture has an inverse and a forward section.
    let mut covered = std::collections::BTreeMap::new();
    for name in [
        "simplify_fixtures.oracle",
        "headers.oracle",
        "framesets.oracle",
    ] {
        let text =
            std::fs::read_to_string(format!("{ROOT}/oracle/{name}")).expect("oracle present");
        for s in parse_oracle(&text).expect("oracle parses") {
            covered.entry(s.relpath).or_insert([false; 2])[usize::from(s.forward)] = true;
        }
    }

    fn walk(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("fixture directory readable") {
            let path = entry.expect("directory entry").path();
            if path.is_dir() {
                walk(&path, out);
            } else {
                out.push(path);
            }
        }
    }
    let mut files = Vec::new();
    walk(std::path::Path::new(ROOT), &mut files);
    files.sort();

    let in_scan = |rel: &str| {
        (rel.starts_with("simplify/") && (rel.ends_with(".map") || rel.ends_with(".simp")))
            || rel.ends_with(".head")
            || rel.ends_with(".ast")
    };
    // C's rule: a fixture that does not load, or loads as something with no
    // transform in either direction, is rightly absent. C's loader
    // (`oracle_load_mapping`, `transform_oracle_util.c`) takes a header only
    // when it reads as a FrameSet, and a dump as a FrameSet or a Mapping, so a
    // header that reads as a bare Frame does not load there.
    // Gives whether the fixture defines the inverse and the forward direction.
    let defined = |rel: &str| match load_fixture(rel) {
        Ok(Transformable(loaded)) => {
            if rel.ends_with(".head") && !loaded.is_frameset {
                return [false; 2];
            }
            let map = loaded
                .obj
                .as_mapping()
                .expect("a Transformable fixture holds a Mapping");
            [map.has_inverse(), map.has_forward()]
        }
        Ok(Untransformable(_)) | Err(_) => [false; 2],
    };

    let mut scanned = 0usize;
    let mut unaccounted = Vec::new();
    for path in &files {
        let rel = path
            .strip_prefix(ROOT)
            .expect("under the fixture root")
            .to_string_lossy()
            .into_owned();
        if !in_scan(&rel) {
            continue;
        }
        scanned += 1;
        let sections = covered.get(&rel).copied().unwrap_or_default();
        if sections == [true; 2] || NO_SECTION.iter().any(|(p, _)| *p == rel) {
            continue;
        }
        let defined = defined(&rel);
        for (dir, name) in [(1, "forward"), (0, "inverse")] {
            if defined[dir] && !sections[dir] {
                unaccounted.push(format!(
                    "NOSECTION {rel} dir={name} (fixture has this transform but no section)"
                ));
            }
        }
        if sections == [false; 2] && defined == [false; 2] {
            unaccounted.push(format!(
                "{rel} has no section and is not accounted for in NO_SECTION"
            ));
        }
    }
    assert!(
        unaccounted.is_empty(),
        "fixtures outside the oracle:\n{}",
        unaccounted.join("\n")
    );
    let covered_in_scan = covered.keys().filter(|r| in_scan(r)).count();
    assert_eq!(
        scanned,
        covered_in_scan + NO_SECTION.len(),
        "the scan found {scanned} fixtures, not the {covered_in_scan} with sections plus the {} \
         accounted for without one",
        NO_SECTION.len()
    );

    let mut stale = Vec::new();
    for (rel, reason) in NO_SECTION {
        if resolve_fixture(rel).is_none() {
            stale.push(format!("{rel}: no such fixture ({reason})"));
        } else if covered.contains_key(*rel) {
            stale.push(format!("{rel}: now has a section ({reason})"));
        } else if defined(rel) != [false; 2] {
            stale.push(format!(
                "{rel}: has a transform in the port, so C should record a section ({reason})"
            ));
        }
    }
    assert!(
        stale.is_empty(),
        "NO_SECTION entries to remove or revisit:\n{}",
        stale.join("\n")
    );
}

/// The set of rows where C's own recorded inverse does not recover the pixel is
/// exactly `RTRIP_REFERENCE_GAPS_LICENSED`. Corpus-only: no fixture is loaded
/// and no transform runs, so this cannot be satisfied by a change in the port.
/// A regenerated corpus, a new fixture whose reference does not round-trip, or
/// a stale entry all fail here.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn reference_rtrip_gaps_are_exactly_the_recorded_set() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/oracle");
    let mut found: std::collections::BTreeMap<String, Vec<usize>> = Default::default();
    for name in [
        "simplify_fixtures.oracle",
        "headers.oracle",
        "framesets.oracle",
    ] {
        let text = std::fs::read_to_string(format!("{dir}/{name}")).expect("oracle present");
        let sections = parse_oracle(&text).expect("oracle parses");
        // Same pairing as `run_oracle`: an inverse section of a GRID fixture
        // with the immediately-preceding forward section of the same fixture.
        let mut prev_fwd: Option<&Section> = None;
        for s in &sections {
            let grid = has_ext(&s.relpath, ".head") || has_ext(&s.relpath, ".ast");
            if !s.forward
                && grid
                && let Some(fwd) = prev_fwd.filter(|f| {
                    f.relpath == s.relpath && f.nin == s.nout && f.npoint() == s.npoint()
                })
            {
                for row in 0..fwd.npoint() {
                    // `compare_rtrip` skips a row whose forward output was
                    // BAD before any comparison happens.
                    if (0..fwd.nout).any(|b| fwd.outputs[b][row] == BAD_VALUE) {
                        continue;
                    }
                    if !reference_round_trips(fwd, &s.outputs, row, RTRIP_RTOL, RTRIP_ATOL) {
                        found.entry(s.relpath.clone()).or_default().push(row);
                    }
                }
            }
            if s.forward {
                prev_fwd = Some(s);
            }
        }
    }

    let expected: std::collections::BTreeMap<String, Vec<usize>> = RTRIP_REFERENCE_GAPS_LICENSED
        .iter()
        .map(|(rp, rows)| ((*rp).to_string(), rows.to_vec()))
        .collect();
    assert_eq!(
        found, expected,
        "the rows where C's own inverse does not recover the pixel have \
         changed. Update RTRIP_REFERENCE_GAPS_LICENSED, the ledger and \
         PLAN.md §6 together, with a reason per fixture",
    );
}

/// Every FMA substitution must name a row that exists and whose recorded values
/// actually differ from the substituted ones. A regenerated corpus that agrees
/// with the unfused arithmetic makes the entry dead weight, and this fails
/// rather than letting it sit there unnoticed.
#[test]
fn fma_substitutions_replace_rows_that_really_differ() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/oracle");
    for (relpath, forward, row, expect) in FMA_SUBSTITUTIONS_LICENSED {
        let name = if has_ext(relpath, ".head") {
            "headers.oracle"
        } else if has_ext(relpath, ".ast") {
            "framesets.oracle"
        } else {
            "simplify_fixtures.oracle"
        };
        let text = std::fs::read_to_string(format!("{dir}/{name}")).expect("oracle present");
        let sections = parse_oracle(&text).expect("oracle parses");
        let s = sections
            .iter()
            .find(|s| s.relpath == *relpath && s.forward == *forward)
            .unwrap_or_else(|| panic!("no section for {relpath} (forward={forward})"));
        assert!(
            *row < s.npoint(),
            "{relpath} row {row} is past the section's {} rows",
            s.npoint(),
        );
        assert_eq!(
            expect.len(),
            s.outputs.len(),
            "{relpath} row {row}: axis count"
        );
        let differs = (0..s.outputs.len())
            .any(|a| !within_tol(s.outputs[a][*row], expect[a], GOLDEN_RTOL, GOLDEN_ATOL));
        assert!(
            differs,
            "{relpath} row {row}: the recorded values already agree with the \
             substitution, so the entry is dead. Delete it from \
             FMA_SUBSTITUTIONS_LICENSED, the ledger and PLAN.md §6",
        );
    }
}

/// Investigative harness. Not part of the normal suite or CI: run with
///   cargo test -p starlink-ast --test mappings test_transform_oracle:: -- --ignored --nocapture
/// It runs every oracle section, prints a summary, and writes a JSON report
/// to `target/transform_oracle_report.json`. It never asserts on divergence
/// (the whole point is to measure it); it panics only on a broken harness.
#[test]
#[ignore = "investigative: measures Rust-vs-C transform divergence; run with --ignored"]
fn transform_oracle_report() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/oracle");
    let ov = committed_overrides(dir);
    let mut reports = Vec::new();
    for name in [
        "simplify_fixtures.oracle",
        "headers.oracle",
        "framesets.oracle",
    ] {
        let text = std::fs::read_to_string(format!("{dir}/{name}")).expect("oracle present");
        reports.extend(run_oracle(&text, &ov));
    }
    assert_eq!(
        reports.len(),
        EXPECTED_ORACLE_SECTION_COUNT,
        "harness must cover every section"
    );
    let out = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../target/transform_oracle_report.json"
    );
    write_json_report(out, &reports).expect("report writes");
    println!("wrote {out}");
}
