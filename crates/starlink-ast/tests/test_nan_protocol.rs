// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Acceptance tests for [`dyn Mapping::transform_nan_protocol`].
//!
//! The NaN entries must give the results of the classical ones, with NaN and
//! `BAD_VALUE` taken as the same bad value, for a class with a NaN kernel of
//! its own and for one that inherits the converting default.

use std::sync::{Arc, Mutex};

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::{PointSet, Points, PointsMut};
use starlink_ast::error::{AstError, AstResult, ErrorCode};
use starlink_ast::frames::{BasicFrameBuilder, CmpFrame, Frame, FrameRef, FrameSet};
use starlink_ast::from_native_string;
use starlink_ast::mappings::{IntraFlags, IntraMap, IntraTransform, Mapping, UnitMap};

fn load_lsst() -> Box<dyn Mapping> {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/wcsconv/inputs/lsst.ast"
    ))
    .expect("lsst.ast");
    from_native_string(&text)
        .unwrap()
        .into_mapping()
        .unwrap()
        .simplify()
        .unwrap()
}

fn make_points(n: usize) -> PointSet {
    PointSet::from_rows(
        (0..n)
            .map(|i| vec![100.0 + i as f64 * 0.01, 200.0 + i as f64 * 0.005])
            .collect::<Vec<_>>(),
    )
}

#[test]
fn nan_protocol_forward_matches_transform() {
    let map = load_lsst();
    let pts = make_points(1024);

    let regular = map.transform(&pts, true).unwrap();
    let via_nan = map.transform_nan_protocol(&pts, true).unwrap();

    for i in 0..pts.npoint() {
        let r = regular.point(i);
        let n = via_nan.point(i);
        for axis in 0..2 {
            let diff = (r[axis] - n[axis]).abs();
            assert!(
                diff < 1e-14,
                "pt {i} axis {axis}: regular={:.17e} nan_protocol={:.17e} diff={:.2e}",
                r[axis],
                n[axis],
                diff
            );
        }
    }
}

#[test]
fn nan_protocol_inverse_matches_transform() {
    let map = load_lsst();
    let pts = make_points(1024);
    let sky = map.transform(&pts, true).unwrap();

    let regular = map.transform(&sky, false).unwrap();
    let via_nan = map.transform_nan_protocol(&sky, false).unwrap();

    for i in 0..pts.npoint() {
        let r = regular.point(i);
        let n = via_nan.point(i);
        for axis in 0..2 {
            let diff = (r[axis] - n[axis]).abs();
            assert!(
                diff < 1e-10,
                "pt {i} axis {axis}: regular={:.17e} nan_protocol={:.17e} diff={:.2e}",
                r[axis],
                n[axis],
                diff
            );
        }
    }
}

#[test]
fn nan_protocol_slamap_matches_transform() {
    // Build a minimal SlaMap (Equatorial → Galactic) and exercise the
    // NaN-as-bad fast path directly, alongside a few BAD-injected points.
    // The pal-backed `transform_into_nan` should produce results identical
    // to the BAD-checked `transform_into`, including BAD propagation on
    // input.
    use starlink_ast::mappings::{SlaCvtType, SlaMap};

    let mut map = SlaMap::new();
    map.add(SlaCvtType::Eqgal, &[]).unwrap();

    let mut rows: Vec<Vec<f64>> = (0..256)
        .map(|i| {
            // RA in [0, 2π), Dec in [-π/2, π/2]
            let ra = (i as f64) * 0.01;
            let dec = -0.5 + (i as f64) * 0.001;
            vec![ra, dec]
        })
        .collect();
    rows[10][0] = BAD_VALUE;
    rows[42][1] = f64::NAN;
    rows[100][0] = f64::NAN;
    rows[100][1] = BAD_VALUE;
    let pts = PointSet::from_rows(rows);

    let regular = map.transform(&pts, true).expect("scalar");
    // Wrap as a trait object to access the NaN-protocol entry.
    let map_dyn: &dyn Mapping = &map;
    let via_nan = map_dyn
        .transform_nan_protocol(&pts, true)
        .expect("nan protocol");

    for i in 0..pts.npoint() {
        let r = regular.point(i);
        let n = via_nan.point(i);
        for axis in 0..2 {
            // Either both are finite and close, or both are BAD.
            if r[axis] == BAD_VALUE || n[axis] == BAD_VALUE {
                assert_eq!(
                    r[axis], n[axis],
                    "pt {i} ax {axis}: BAD mismatch r={} n={}",
                    r[axis], n[axis]
                );
            } else {
                let diff = (r[axis] - n[axis]).abs();
                assert!(
                    diff < 1e-14,
                    "pt {i} ax {axis}: regular={:.17e} nan={:.17e} diff={:.2e}",
                    r[axis],
                    n[axis],
                    diff
                );
            }
        }
    }
}

/// Helper: build a target/result pair via the NaN protocol entry,
/// and via the standard `transform`, and assert "invalid-equivalence"
/// per axis. A scalar path may legitimately leak NaN through
/// (CLAUDE.md says outputs should use `BAD_VALUE` but not every
/// mapping converts at exit) while the NaN-protocol path canonicalizes
/// to `BAD_VALUE` at the boundary. Both signal "invalid" — we treat
/// NaN-or-BAD as the same outcome for the parity check.
fn assert_nan_protocol_matches_transform(
    map: &dyn Mapping,
    pts: &PointSet,
    forward: bool,
    tol: f64,
) {
    let regular = map.transform(pts, forward).expect("scalar");
    let via_nan = map.transform_nan_protocol(pts, forward).expect("nan");
    let nout = if forward { map.nout() } else { map.nin() };
    let is_invalid = |v: f64| v == BAD_VALUE || v.is_nan();
    for i in 0..pts.npoint() {
        let r = regular.point(i);
        let n = via_nan.point(i);
        for axis in 0..nout {
            let r_bad = is_invalid(r[axis]);
            let n_bad = is_invalid(n[axis]);
            if r_bad || n_bad {
                assert!(
                    r_bad && n_bad,
                    "pt {i} ax {axis}: invalid-mismatch r={} n={}",
                    r[axis],
                    n[axis]
                );
            } else {
                let diff = (r[axis] - n[axis]).abs();
                assert!(
                    diff <= tol,
                    "pt {i} ax {axis}: regular={:.17e} nan={:.17e} diff={:.2e}",
                    r[axis],
                    n[axis],
                    diff
                );
            }
        }
    }
}

#[test]
fn nan_protocol_zoommap() {
    use starlink_ast::mappings::ZoomMap;
    let map = ZoomMap::new(2, 3.5).unwrap();
    let mut rows: Vec<Vec<f64>> = (0..64)
        .map(|i| vec![i as f64 * 0.1, -i as f64 * 0.2])
        .collect();
    rows[0][0] = BAD_VALUE;
    rows[10][1] = f64::NAN;
    let pts = PointSet::from_rows(rows);
    let m: &dyn Mapping = &map;
    assert_nan_protocol_matches_transform(m, &pts, true, 0.0);
    assert_nan_protocol_matches_transform(m, &pts, false, 0.0);
}

#[test]
fn nan_protocol_shiftmap() {
    use starlink_ast::mappings::ShiftMap;
    let map = ShiftMap::new([1.0, -2.0]).unwrap();
    let mut rows: Vec<Vec<f64>> = (0..64)
        .map(|i| vec![i as f64 * 0.1, -i as f64 * 0.2])
        .collect();
    rows[5][0] = f64::NAN;
    rows[7][1] = BAD_VALUE;
    let pts = PointSet::from_rows(rows);
    let m: &dyn Mapping = &map;
    assert_nan_protocol_matches_transform(m, &pts, true, 0.0);
    assert_nan_protocol_matches_transform(m, &pts, false, 0.0);
}

#[test]
fn nan_protocol_matrixmap() {
    use ndarray::Array2;
    use starlink_ast::mappings::MatrixMap;
    // 2x2 full matrix; both rows have non-zero in both columns so the
    // "zero coefficient masks BAD" semantic isn't relevant for these
    // points — that's covered by a dedicated test below.
    let m_arr = Array2::from_shape_vec((2, 2), vec![1.5, 0.2, -0.3, 1.1]).unwrap();
    let map = MatrixMap::new(m_arr).unwrap();
    let mut rows: Vec<Vec<f64>> = (0..64)
        .map(|i| vec![i as f64 * 0.1, -i as f64 * 0.2])
        .collect();
    rows[3][0] = BAD_VALUE;
    rows[8][1] = f64::NAN;
    let pts = PointSet::from_rows(rows);
    let m: &dyn Mapping = &map;
    assert_nan_protocol_matches_transform(m, &pts, true, 1e-14);
}

#[test]
fn nan_protocol_matrixmap_zero_coefficient_masks_bad() {
    use ndarray::Array2;
    use starlink_ast::mappings::MatrixMap;
    // Row 0 has zero coefficient in column 1 → output 0 must NOT see BAD
    // even when input axis 1 is BAD. Row 1 depends on both inputs.
    let m_arr = Array2::from_shape_vec((2, 2), vec![2.0, 0.0, 1.0, 3.0]).unwrap();
    let map = MatrixMap::new(m_arr).unwrap();
    let mut rows: Vec<Vec<f64>> = (0..16).map(|i| vec![i as f64, 10.0 + i as f64]).collect();
    rows[5][1] = BAD_VALUE; // BAD in column 1 only
    rows[7][1] = f64::NAN;
    let pts = PointSet::from_rows(rows);
    let m: &dyn Mapping = &map;
    let regular = m.transform(&pts, true).unwrap();
    let via_nan = m.transform_nan_protocol(&pts, true).unwrap();

    // Both BAD-in-column-1 rows: scalar path produces a valid value for axis 0
    // (since the zero coefficient masks BAD), BAD for axis 1. The NaN path
    // must match.
    for &bad_ix in &[5usize, 7] {
        let r = regular.point(bad_ix);
        let n = via_nan.point(bad_ix);
        assert_eq!(r[1], BAD_VALUE);
        assert_eq!(n[1], BAD_VALUE);
        // axis 0 is well-defined (depends only on column 0, which is finite).
        assert!(r[0].is_finite() && r[0] != BAD_VALUE);
        assert!(n[0].is_finite() && n[0] != BAD_VALUE);
        assert!((r[0] - n[0]).abs() < 1e-14);
    }
}

#[test]
fn nan_protocol_permmap() {
    use starlink_ast::mappings::PermMap;
    // 2-out permutation: inperm and outperm are 1-based axis selections.
    // outperm = [2, 1] swaps the two axes; inperm matches.
    let map = PermMap::new(&[2, 1], &[2, 1], &[]).unwrap();
    let mut rows: Vec<Vec<f64>> = (0..32).map(|i| vec![i as f64, -(i as f64)]).collect();
    rows[2][0] = BAD_VALUE;
    rows[6][1] = f64::NAN;
    let pts = PointSet::from_rows(rows);
    let m: &dyn Mapping = &map;
    assert_nan_protocol_matches_transform(m, &pts, true, 0.0);
    assert_nan_protocol_matches_transform(m, &pts, false, 0.0);
}

#[test]
fn nan_protocol_lutmap() {
    use starlink_ast::mappings::{LutInterp, LutMap};
    // 5-entry table covering x in [0, 4].
    let mut map = LutMap::new(&[10.0, 12.0, 14.0, 16.0, 18.0], 0.0, 1.0).unwrap();
    map.set_interp(LutInterp::Linear);

    let mut rows: Vec<Vec<f64>> = (0..32).map(|i| vec![i as f64 * 0.1]).collect();
    rows[3][0] = BAD_VALUE;
    rows[10][0] = f64::NAN;
    let pts = PointSet::from_rows(rows);
    let m: &dyn Mapping = &map;
    assert_nan_protocol_matches_transform(m, &pts, true, 1e-14);
}

#[test]
fn nan_protocol_grismmap() {
    use starlink_ast::mappings::GrismMap;
    // Realistic-ish grism parameters.
    let map = GrismMap::new(1.5, 0.0, 5000.0e-10, 0.0, 1.0e7, 1, 1.0, 0.0);
    let mut rows: Vec<Vec<f64>> = (0..32).map(|i| vec![i as f64 * 0.001]).collect();
    rows[5][0] = BAD_VALUE;
    rows[12][0] = f64::NAN;
    let pts = PointSet::from_rows(rows);
    let m: &dyn Mapping = &map;
    assert_nan_protocol_matches_transform(m, &pts, true, 1e-14);
}

#[test]
fn nan_protocol_timemap() {
    use starlink_ast::mappings::{TimeCvtType, TimeMap};
    let mut map = TimeMap::new();
    // TAI -> UTC conversion (needs an MJD-ish argument).
    map.add(
        TimeCvtType::TaiToUtc,
        &[50000.0, starlink_ast::constants::BAD_VALUE],
    )
    .unwrap();

    let mut rows: Vec<Vec<f64>> = (0..32).map(|i| vec![50000.0 + i as f64 * 0.1]).collect();
    rows[7][0] = BAD_VALUE;
    rows[11][0] = f64::NAN;
    let pts = PointSet::from_rows(rows);
    let m: &dyn Mapping = &map;
    assert_nan_protocol_matches_transform(m, &pts, true, 1e-14);
}

#[test]
fn nan_protocol_specmap() {
    use starlink_ast::mappings::{SpecCvtType, SpecMap};
    let mut map = SpecMap::new();
    map.add(SpecCvtType::WnToFr, &[]).unwrap();

    let mut rows: Vec<Vec<f64>> = (1..33).map(|i| vec![i as f64]).collect();
    rows[7][0] = BAD_VALUE;
    rows[11][0] = f64::NAN;
    let pts = PointSet::from_rows(rows);
    let m: &dyn Mapping = &map;
    assert_nan_protocol_matches_transform(m, &pts, true, 1e-14);
}

#[test]
fn nan_protocol_normmap() {
    use starlink_ast::frames::BasicFrameBuilder;
    use starlink_ast::mappings::NormMap;
    // BasicFrame's norm is identity, so this just tests the per-point
    // copy + (no-op) norm call path.
    let frame = BasicFrameBuilder::new(2).build().unwrap();
    let map = NormMap::new(Box::new(frame));
    let mut rows: Vec<Vec<f64>> = (0..32).map(|i| vec![i as f64, -(i as f64)]).collect();
    rows[3][0] = BAD_VALUE;
    rows[9][1] = f64::NAN;
    let pts = PointSet::from_rows(rows);
    let m: &dyn Mapping = &map;
    assert_nan_protocol_matches_transform(m, &pts, true, 0.0);
}

#[test]
fn nan_protocol_unitnormmap() {
    use starlink_ast::mappings::UnitNormMap;
    let map = UnitNormMap::new(vec![0.0, 0.0]).unwrap();
    let mut rows: Vec<Vec<f64>> = (1..33).map(|i| vec![i as f64, i as f64 * 0.5]).collect();
    rows[5][0] = BAD_VALUE;
    rows[7][1] = f64::NAN;
    let pts = PointSet::from_rows(rows);
    let m: &dyn Mapping = &map;
    assert_nan_protocol_matches_transform(m, &pts, true, 1e-14);
}

#[test]
fn nan_protocol_propagates_bad_and_nan_inputs() {
    let map = load_lsst();
    let mut rows: Vec<Vec<f64>> = (0..200)
        .map(|i| vec![100.0 + i as f64 * 0.01, 200.0 + i as f64 * 0.005])
        .collect();
    rows[0][0] = BAD_VALUE;
    rows[5][1] = f64::NAN;
    rows[100][0] = f64::NAN;
    rows[100][1] = BAD_VALUE;
    let pts = PointSet::from_rows(rows);

    let out = map.transform_nan_protocol(&pts, true).unwrap();

    for &i in &[0usize, 5, 100] {
        let p = out.point(i);
        assert_eq!(p[0], BAD_VALUE, "pt {i} axis 0: {}", p[0]);
        assert_eq!(p[1], BAD_VALUE, "pt {i} axis 1: {}", p[1]);
    }
    // Adjacent valid points must remain finite (NaN-or-BAD didn't leak).
    let p1 = out.point(1);
    assert!(p1[0].is_finite() && p1[0] != BAD_VALUE);
    assert!(p1[1].is_finite() && p1[1] != BAD_VALUE);
}

/// Halves (forward) or doubles (inverse) a value, a negative one being bad.
struct Positive;

/// [`Positive`] with a NaN path of its own.
struct PositiveNan;

/// Write what `Positive` gives for `input` into `out`, `bad` marking a bad
/// value.
fn positive(input: &Points<'_>, forward: bool, out: &mut PointsMut<'_>, bad: f64) {
    let scale = if forward { 0.5 } else { 2.0 };
    for (o, &v) in out.axis_mut(0).iter_mut().zip(input.axis(0)) {
        *o = if v < 0.0 { bad } else { scale * v };
    }
}

/// The methods of a transformation that a test does not look at, given its
/// name and, if it is not of one coordinate, its numbers of coordinates.
macro_rules! described_as {
    ($name:literal) => {
        described_as!($name, 1, 1);
    };
    ($name:literal, $nin:literal, $nout:literal) => {
        fn name(&self) -> &str {
            $name
        }
        fn nin(&self) -> Option<usize> {
            Some($nin)
        }
        fn nout(&self) -> Option<usize> {
            Some($nout)
        }
        fn flags(&self) -> IntraFlags {
            IntraFlags::default()
        }
        fn purpose(&self) -> &str {
            "a test"
        }
        fn author(&self) -> &str {
            "AST test suite"
        }
        fn contact(&self) -> &str {
            "starlink-ast"
        }
    };
}

impl IntraTransform for Positive {
    described_as!("positive");
    fn transform(
        &self,
        _map: &IntraMap,
        input: &Points<'_>,
        forward: bool,
        out: &mut PointsMut<'_>,
    ) -> AstResult<()> {
        positive(input, forward, out, BAD_VALUE);
        Ok(())
    }
}

impl IntraTransform for PositiveNan {
    described_as!("positive_nan");
    fn transform(
        &self,
        map: &IntraMap,
        input: &Points<'_>,
        forward: bool,
        out: &mut PointsMut<'_>,
    ) -> AstResult<()> {
        Positive.transform(map, input, forward, out)
    }
    fn transform_nan(
        &self,
        _map: &IntraMap,
        input: &Points<'_>,
        forward: bool,
        out: &mut PointsMut<'_>,
    ) -> AstResult<()> {
        assert!(input.axis(0).iter().all(|v| *v != BAD_VALUE));
        positive(input, forward, out, f64::NAN);
        Ok(())
    }
}

/// An IntraMap gives the same bits on both entries, whether its
/// transformation has a NaN path or is left with the one that converts.
#[test]
fn every_intramap_gives_the_same_bits_on_both_entries() {
    let rows: Vec<Vec<f64>> = telling_values(&[3.0, -3.0])
        .into_iter()
        .map(|v| vec![v])
        .collect();
    let transforms: [Arc<dyn IntraTransform>; 2] = [Arc::new(Positive), Arc::new(PositiveNan)];
    for transform in transforms {
        let mut map = IntraMap::new(transform, 1, 1).unwrap();
        assert_both_entries_agree(&map, &rows, map.transform_name());
        map.invert();
        assert_both_entries_agree(&map, &rows, &format!("inverted {}", map.transform_name()));
    }
}

/// Gives a value and its square root (forward), or the first of two values
/// (inverse), and has no NaN path of its own.
struct WithRoot;

impl IntraTransform for WithRoot {
    described_as!("with_root", 1, 2);
    fn transform(
        &self,
        _map: &IntraMap,
        input: &Points<'_>,
        forward: bool,
        out: &mut PointsMut<'_>,
    ) -> AstResult<()> {
        out.axis_mut(0).copy_from_slice(input.axis(0));
        if forward {
            for (o, &v) in out.axis_mut(1).iter_mut().zip(input.axis(0)) {
                *o = if v < 0.0 { BAD_VALUE } else { v.sqrt() };
            }
        }
        Ok(())
    }
}

/// The default NaN path converts every output coordinate, of which there are
/// more than inputs in the transformation's own direction, whichever way the
/// IntraMap applies it.
#[test]
fn an_intramap_of_unequal_coordinates_gives_the_same_bits_on_both_entries() {
    let mut map = IntraMap::new(Arc::new(WithRoot), 1, 2).unwrap();
    for what in ["IntraMap", "inverted IntraMap"] {
        for ncoord in [1, 2] {
            let rows = positions(&[3.0, 4.0][..ncoord], &telling_values(&[-3.0]));
            assert_both_entries_agree(&map, &rows, what);
        }
        map.invert();
    }
}

/// A transformation that only its NaN path can apply, which records the bits
/// it was given and gives a NaN of its own.
struct OnlyNan(Mutex<Vec<u64>>);

const A_NAN: u64 = 0x7ff8_0000_0000_1234;

impl IntraTransform for OnlyNan {
    described_as!("only_nan");
    fn transform(
        &self,
        _map: &IntraMap,
        _input: &Points<'_>,
        _forward: bool,
        _out: &mut PointsMut<'_>,
    ) -> AstResult<()> {
        panic!("transform_into_nan called the classical path");
    }
    fn transform_nan(
        &self,
        _map: &IntraMap,
        input: &Points<'_>,
        forward: bool,
        out: &mut PointsMut<'_>,
    ) -> AstResult<()> {
        if !forward {
            return Err(AstError::new(ErrorCode::Itfer, "no inverse today"));
        }
        self.0
            .lock()
            .unwrap()
            .extend(input.axis(0).iter().map(|v| v.to_bits()));
        out.axis_mut(0).fill(f64::from_bits(A_NAN));
        Ok(())
    }
}

/// A transformation's own NaN path is trusted: it is given the caller's
/// values and its values are the result, with nothing converted between. An
/// error from it is reported as one from the classical path is.
#[test]
fn an_intramap_trusts_the_nan_path_its_transformation_has() {
    let transform = Arc::new(OnlyNan(Mutex::new(Vec::new())));
    let map = IntraMap::new(transform.clone(), 1, 1).unwrap();
    let input = [1.0, f64::from_bits(A_NAN + 1), f64::INFINITY];
    let pts = PointSet::from_rows(input.map(|v| [v]));
    let mut out = PointSet::zeros(3, 1);
    map.transform_into_nan(pts.as_points(), true, out.as_points_mut())
        .unwrap();
    assert_eq!(*transform.0.lock().unwrap(), input.map(f64::to_bits));
    assert!(out.axis(0).iter().all(|v| v.to_bits() == A_NAN));

    let err = map
        .transform_into_nan(pts.as_points(), false, out.as_points_mut())
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::Itfer);
    assert_eq!(
        err.message(),
        "no inverse today\nastTransform(IntraMap): Error signalled by \"only_nan\" \
         transformation function."
    );
}

/// A Mapping with no NaN path of its own writes `BAD_VALUE` for a bad
/// output; inside the NaN protocol that must reach the next stage as NaN,
/// not as a number for it to scale.
#[test]
fn nan_protocol_carries_a_bad_output_of_a_mapping_without_its_own_nan_path() {
    use starlink_ast::mappings::{CmpMap, Composition, ZoomMap};
    let map: Box<dyn Mapping> = Box::new(
        CmpMap::new(
            Box::new(IntraMap::new(Arc::new(Positive), 1, 1).unwrap()),
            Box::new(ZoomMap::new(1, 0.5).unwrap()),
            Composition::Series,
        )
        .unwrap(),
    );
    let pts = PointSet::from_rows([[-3.0], [40.0]]);
    let regular = map.transform(&pts, true).unwrap();
    let via_nan = map.transform_nan_protocol(&pts, true).unwrap();
    assert_eq!(regular.axis(0), [BAD_VALUE, 10.0]);
    assert_eq!(via_nan.axis(0), [BAD_VALUE, 10.0]);
}

/// Each Mapping class with more than one input that writes its own NaN kernel
/// treats a point with some coordinates bad the same way on both entries:
/// every point with one coordinate bad, in turn, gives the same bits through
/// `transform` and `transform_nan_protocol`. The good values include zeros, so
/// a kernel that skips arithmetic for a zero coordinate is exercised too.
#[test]
fn a_point_with_one_coordinate_bad_gives_the_same_bits_on_both_entries() {
    use ndarray::Array2;
    use starlink_ast::frames::{SkyFrame, SkySystem};
    use starlink_ast::mappings::{MatrixMap, NormMap, PcdMap, PermMap, SphMap, WinMap, ZoomMap};
    let matrix = Array2::from_shape_vec((2, 2), vec![1.5, 0.2, -0.3, 1.1]).unwrap();
    let maps: Vec<Box<dyn Mapping>> = vec![
        Box::new(SphMap::new()),
        Box::new(PcdMap::new(1e-3, [0.5, -0.5])),
        Box::new(MatrixMap::new(matrix).unwrap()),
        Box::new(WinMap::new(&[1.0, -2.0], &[2.0, 3.0]).unwrap()),
        Box::new(ZoomMap::new(2, 2.0).unwrap()),
        Box::new(PermMap::new(&[2, 1], &[2, 1], &[]).unwrap()),
        Box::new(NormMap::new(Box::new(SkyFrame::new(SkySystem::Icrs)))),
    ];
    for map in &maps {
        for forward in [true, false] {
            let n = if forward { map.nin() } else { map.nout() };
            let mut rows = Vec::new();
            for good in [[1.0, 2.0, 0.3], [0.0, 1.0, 0.0]] {
                rows.push(good[..n].to_vec());
                for k in 0..n {
                    let mut row = good[..n].to_vec();
                    row[k] = BAD_VALUE;
                    rows.push(row);
                }
            }
            let pts = PointSet::from_rows(rows);
            let plain = map.transform(&pts, forward).unwrap();
            let via_nan = map.transform_nan_protocol(&pts, forward).unwrap();
            for i in 0..pts.npoint() {
                let bits = |p: &[f64]| p.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
                assert_eq!(
                    bits(&plain.point(i)),
                    bits(&via_nan.point(i)),
                    "{map:?} forward={forward} input {:?}: transform {:?}, NaN protocol {:?}",
                    pts.point(i),
                    plain.point(i),
                    via_nan.point(i)
                );
            }
        }
    }
}

/// A class that transforms through a Mapping it holds or builds passes the NaN
/// call to it, rather than running that Mapping's `transform_into` and
/// converting what it writes. A UnitMap's NaN kernel copies its input, so a
/// NaN with bits of its own comes out with them, where a converted `BAD_VALUE`
/// is `f64::NAN`.
#[test]
fn a_class_that_transforms_through_a_mapping_passes_the_nan_call_to_it() {
    let marked = f64::from_bits(f64::NAN.to_bits() | 0x2a);
    let frame = |naxes| Box::new(BasicFrameBuilder::new(naxes).build().unwrap());
    let mut frameset = FrameSet::new(frame(2));
    frameset
        .add_frame(FrameRef::Base, Box::new(UnitMap::new(2).unwrap()), frame(2))
        .unwrap();
    let mut permuted = CmpFrame::new(frame(1), frame(1)).unwrap();
    permuted.perm_axes(&[2, 1]).unwrap();
    let maps: [(&str, Box<dyn Mapping>); 3] = [
        ("FrameSet", Box::new(frameset)),
        (
            "CmpFrame",
            Box::new(CmpFrame::new(frame(1), frame(1)).unwrap()),
        ),
        ("permuted CmpFrame", Box::new(permuted)),
    ];
    let pts = PointSet::from_rows([[marked, 1.0], [2.0, marked]]);
    for (what, map) in &maps {
        for forward in [true, false] {
            let mut out = PointSet::zeros(2, 2);
            map.transform_into_nan(pts.as_points(), forward, out.as_points_mut())
                .unwrap();
            for i in 0..2 {
                for (got, given) in out.point(i).iter().zip(pts.point(i).iter()) {
                    assert_eq!(
                        got.to_bits(),
                        given.to_bits(),
                        "{what} forward={forward} point {i}"
                    );
                }
            }
        }
    }
}

/// Transform `rows` through both entries of `map` and require the same bits,
/// with a NaN of the NaN entry taken as `BAD_VALUE`. The NaN entry must write
/// no `BAD_VALUE` and the classical one no NaN. A direction the Mapping does
/// not define, or that takes positions of another length, is passed over.
fn assert_both_entries_agree(map: &dyn Mapping, rows: &[Vec<f64>], what: &str) {
    let mut compared = false;
    for forward in [true, false] {
        let (defined, nin) = if forward {
            (map.has_forward(), map.nin())
        } else {
            (map.has_inverse(), map.nout())
        };
        if defined && nin == rows[0].len() {
            compared = true;
            assert_direction_agrees(map, forward, rows, what);
        }
    }
    assert!(compared, "{what}: no direction takes these positions");
}

/// [`assert_both_entries_agree`] for one direction.
fn assert_direction_agrees(map: &dyn Mapping, forward: bool, rows: &[Vec<f64>], what: &str) {
    let nan_for_bad = |v: &f64| if *v == BAD_VALUE { f64::NAN } else { *v };
    let pts = PointSet::from_rows(rows.to_vec());
    let nan_pts = PointSet::from_rows(
        rows.iter()
            .map(|r| r.iter().map(nan_for_bad).collect::<Vec<_>>())
            .collect::<Vec<_>>(),
    );
    let nout = if forward { map.nout() } else { map.nin() };
    // The outputs start different, so that a value left unwritten, or worked
    // out from what was there, differs too.
    let mut plain = PointSet::zeros(rows.len(), nout);
    let mut nan = PointSet::zeros(rows.len(), nout);
    for axis in 0..nout {
        plain.axis_mut(axis).fill(7.25);
        nan.axis_mut(axis).fill(-3.5);
    }
    map.transform_into(pts.as_points(), forward, plain.as_points_mut())
        .unwrap();
    map.transform_into_nan(nan_pts.as_points(), forward, nan.as_points_mut())
        .unwrap();
    for (i, row) in rows.iter().enumerate() {
        for (axis, (p, n)) in plain.point(i).iter().zip(nan.point(i).iter()).enumerate() {
            let same = if n.is_nan() {
                *p == BAD_VALUE
            } else {
                *n != BAD_VALUE && p.to_bits() == n.to_bits()
            };
            assert!(
                same,
                "{what} forward={forward} input {row:?} of {} output {axis}: \
                 transform_into {p:?}, transform_into_nan {n:?}",
                rows.len()
            );
        }
    }
}

/// `base`, then `base` with each value on each axis and on each pair of axes.
fn positions(base: &[f64], values: &[f64]) -> Vec<Vec<f64>> {
    let mut rows = vec![base.to_vec()];
    for a in 0..base.len() {
        for &v in values {
            let mut row = base.to_vec();
            row[a] = v;
            rows.push(row.clone());
            for b in a + 1..base.len() {
                for &w in values {
                    row[b] = w;
                    rows.push(row.clone());
                    row[b] = base[b];
                }
            }
        }
    }
    rows
}

/// Values that take a kernel through its tests: `good` ones, zero, both bad
/// values and both infinities.
fn telling_values(good: &[f64]) -> Vec<f64> {
    let mut v = good.to_vec();
    v.extend([0.0, BAD_VALUE, f64::NAN, f64::INFINITY, f64::NEG_INFINITY]);
    v
}

/// `args` as given, then with each argument in turn `BAD_VALUE`.
fn with_each_argument_bad(args: &[f64]) -> Vec<Vec<f64>> {
    let mut all = vec![args.to_vec()];
    for i in 0..args.len() {
        let mut bad = args.to_vec();
        bad[i] = BAD_VALUE;
        all.push(bad);
    }
    all
}

/// Every TimeMap conversion, alone and after another, gives the same bits on
/// both entries, whatever is bad: the time, or an argument, which C uses as a
/// number where it does not test it.
#[test]
fn every_time_conversion_gives_the_same_bits_on_both_entries() {
    use starlink_ast::mappings::{TimeCvtType, TimeMap};
    let rows: Vec<Vec<f64>> = telling_values(&[41317.0, 57754.25, 2000.5, 2457000.5])
        .into_iter()
        .map(|t| vec![t])
        .collect();
    let args = [51000.0, 0.25, 0.7, 1500.0, 37.0];
    let types: Vec<TimeCvtType> = (1..).map_while(TimeCvtType::from_int).collect();
    assert_eq!(types.len(), 27);
    for (i, &cvt) in types.iter().enumerate() {
        for args in with_each_argument_bad(&args[..cvt.nargs()]) {
            let mut map = TimeMap::new();
            map.add(cvt, &args).unwrap();
            assert_both_entries_agree(&map, &rows, &format!("{cvt:?} {args:?}"));
        }
        let next = types[(i + 1) % types.len()];
        let mut map = TimeMap::new();
        for cvt in [cvt, next] {
            map.add(cvt, &args[..cvt.nargs()]).unwrap();
        }
        assert_both_entries_agree(&map, &rows, &format!("{cvt:?} then {next:?}"));
    }
    assert_both_entries_agree(&TimeMap::new(), &rows, "no conversion");
}

/// Every SpecMap conversion, alone and after another, with one axis and with
/// three, gives the same bits on both entries, whatever is bad.
#[test]
fn every_spectral_conversion_gives_the_same_bits_on_both_entries() {
    use starlink_ast::mappings::{SpecCvtType, SpecMap};
    let values = telling_values(&[1.42e9, 2.5e5, -3.0e5, 5.0e-7]);
    let one_axis: Vec<Vec<f64>> = values.iter().map(|&v| vec![v]).collect();
    let mut three_axes = Vec::new();
    for &v in &values {
        for &ra in &telling_values(&[1.1]) {
            for &dec in &telling_values(&[0.4]) {
                three_axes.push(vec![v, ra, dec]);
            }
        }
    }
    let args = [1.42e9, 0.6, 2100.0, 51544.0, 1.1, 0.4];
    let types: Vec<SpecCvtType> = (1..).map_while(SpecCvtType::from_int).collect();
    assert_eq!(types.len(), 34);
    for nin in [1, 3] {
        let rows = if nin == 1 { &one_axis } else { &three_axes };
        for (i, &cvt) in types.iter().enumerate() {
            for args in with_each_argument_bad(&args[..cvt.nargs()]) {
                let mut map = SpecMap::with_nin(nin).unwrap();
                map.add(cvt, &args).unwrap();
                assert_both_entries_agree(&map, rows, &format!("{nin}-D {cvt:?} {args:?}"));
            }
            let next = types[(i + 1) % types.len()];
            let mut map = SpecMap::with_nin(nin).unwrap();
            for cvt in [cvt, next] {
                map.add(cvt, &args[..cvt.nargs()]).unwrap();
            }
            assert_both_entries_agree(&map, rows, &format!("{nin}-D {cvt:?} then {next:?}"));
        }
        let map = SpecMap::with_nin(nin).unwrap();
        assert_both_entries_agree(&map, rows, &format!("{nin}-D no conversion"));
    }
}

/// Every SlaMap conversion, alone and after another, gives the same bits on
/// both entries, whatever is bad. A step makes both coordinates bad when
/// either is, `R2H` and `H2R` among them, though their arithmetic would leave
/// the other as a number.
#[test]
fn every_sky_conversion_gives_the_same_bits_on_both_entries() {
    use starlink_ast::mappings::{SlaCvtType, SlaMap};
    let mut rows = Vec::new();
    for &lon in &telling_values(&[1.1, 5.9]) {
        for &lat in &telling_values(&[0.4, -1.2]) {
            rows.push(vec![lon, lat]);
        }
    }
    // The FK4/FK5 steps gather points in blocks of 32, or of 4 when there are
    // at most 4: all the points fill a block of 32, and three at a time do not
    // fill one of 4.
    assert!(rows.len() > 32);
    let check = |map: &SlaMap, what: &str| {
        for rows in std::iter::once(&rows[..]).chain(rows.chunks(3)) {
            assert_both_entries_agree(map, rows, what);
        }
    };
    let args = [2000.0, 51544.0, 0.3, 0.9];
    let types: Vec<SlaCvtType> = (1..).map_while(SlaCvtType::from_int).collect();
    assert_eq!(types.len(), 28);
    for (i, &cvt) in types.iter().enumerate() {
        for args in with_each_argument_bad(&args[..cvt.nargs()]) {
            let mut map = SlaMap::new();
            map.add(cvt, &args).unwrap();
            check(&map, &format!("{cvt:?} {args:?}"));
        }
        let next = types[(i + 1) % types.len()];
        let mut map = SlaMap::new();
        for cvt in [cvt, next] {
            map.add(cvt, &args[..cvt.nargs()]).unwrap();
        }
        check(&map, &format!("{cvt:?} then {next:?}"));
    }
    check(&SlaMap::new(), "no conversion");
}

/// A Region of every class, un-negated and negated, gives the same bits on
/// both entries for points inside it, outside it, and with one or both
/// coordinates bad or infinite, one of them inside the Region's extent on its
/// own axis.
#[test]
fn every_region_gives_the_same_bits_on_both_entries() {
    use starlink_ast::frames::{SkyFrame, SkySystem};
    use starlink_ast::regions::{
        BoxRegionBuilder, CircleBuilder, CmpOperator, CmpRegionBuilder, DynRegion, EllipseBuilder,
        IntervalBuilder, Moc, NullRegionBuilder, PointListBuilder, PolygonBuilder, PrismBuilder,
        StcSearchLocationBuilder,
    };
    let plain = |naxes| BasicFrameBuilder::new(naxes).build().unwrap();
    let sky = || SkyFrame::new(SkySystem::Icrs);
    let bx = || {
        BoxRegionBuilder::new(plain(2), vec![0.5, 0.5], vec![1.0, 1.0])
            .unwrap()
            .build()
            .unwrap()
    };
    let circle = || {
        CircleBuilder::new(plain(2), vec![0.7, 0.4])
            .unwrap()
            .radius(0.5)
            .build()
            .unwrap()
    };
    let interval = |lo: f64, hi: f64| {
        IntervalBuilder::new(plain(1), vec![lo], vec![hi])
            .unwrap()
            .build()
            .unwrap()
    };
    let polygon = vec![vec![0.0, 0.0], vec![1.0, 0.1], vec![0.6, 0.9]];
    let sky_circle = || {
        CircleBuilder::new(sky(), vec![0.7, 0.4])
            .unwrap()
            .radius(0.5)
            .build()
            .unwrap()
    };
    let mut moc = Moc::new();
    moc.set_max_order(5).unwrap();
    moc.add_region(CmpOperator::Or, &sky_circle()).unwrap();
    let cmp = |oper| {
        CmpRegionBuilder::new(bx(), circle(), oper)
            .unwrap()
            .build()
            .unwrap()
    };
    let regions: Vec<(&str, DynRegion)> = vec![
        ("Box", Box::new(bx())),
        ("Circle", Box::new(circle())),
        ("sky Circle", Box::new(sky_circle())),
        (
            "Ellipse",
            Box::new(
                EllipseBuilder::new(plain(2), vec![0.7, 0.4], [0.6, 0.3], 0.3)
                    .unwrap()
                    .build()
                    .unwrap(),
            ),
        ),
        (
            "Interval",
            Box::new(
                IntervalBuilder::new(plain(2), vec![0.1, 0.2], vec![0.9, 0.8])
                    .unwrap()
                    .build()
                    .unwrap(),
            ),
        ),
        (
            "Interval unbounded on an axis",
            Box::new(
                IntervalBuilder::new(plain(2), vec![0.1, BAD_VALUE], vec![0.9, BAD_VALUE])
                    .unwrap()
                    .build()
                    .unwrap(),
            ),
        ),
        (
            "PointList",
            Box::new(
                PointListBuilder::new(plain(2), vec![vec![0.7, 0.4], vec![0.0, 0.0]])
                    .unwrap()
                    .build()
                    .unwrap(),
            ),
        ),
        (
            "Polygon",
            Box::new(
                PolygonBuilder::new(plain(2), polygon.clone())
                    .unwrap()
                    .build()
                    .unwrap(),
            ),
        ),
        (
            "sky Polygon",
            Box::new(
                PolygonBuilder::new(sky(), polygon)
                    .unwrap()
                    .build()
                    .unwrap(),
            ),
        ),
        ("CmpRegion And", Box::new(cmp(CmpOperator::And))),
        ("CmpRegion Or", Box::new(cmp(CmpOperator::Or))),
        ("CmpRegion Xor", Box::new(cmp(CmpOperator::Xor))),
        (
            "Prism",
            Box::new(
                PrismBuilder::new(interval(0.1, 0.9), interval(0.2, 0.8))
                    .unwrap()
                    .build()
                    .unwrap(),
            ),
        ),
        ("Moc", Box::new(moc)),
        (
            "NullRegion",
            Box::new(NullRegionBuilder::new(plain(2)).build().unwrap()),
        ),
        (
            "Stc",
            Box::new(StcSearchLocationBuilder::new(circle()).build().unwrap()),
        ),
    ];
    let mut rows = Vec::new();
    for &x in &telling_values(&[0.7, 0.45, 3.0]) {
        for &y in &telling_values(&[0.4, -0.9]) {
            rows.push(vec![x, y]);
        }
    }
    for (what, region) in &regions {
        assert_both_entries_agree(&**region, &rows, what);
        let negated = region.negated_copy();
        assert_both_entries_agree(&*negated, &rows, &format!("negated {what}"));
    }
}

/// A Region of three coordinates whose test does not see the third, because
/// its FrameSet drops it, still makes a point bad for a NaN there.
#[test]
fn a_region_that_drops_a_coordinate_gives_the_same_bits_on_both_entries() {
    use starlink_ast::mappings::PermMap;
    use starlink_ast::regions::{CircleBuilder, Region};
    let frame = |naxes| BasicFrameBuilder::new(naxes).build().unwrap();
    let circle = CircleBuilder::new(frame(2), vec![0.7, 0.4])
        .unwrap()
        .radius(0.5)
        .build()
        .unwrap();
    // Forward, the third output is a constant; inverse, the third input goes
    // nowhere.
    let add_axis = PermMap::new(&[1, 2], &[1, 2, -1], &[0.25]).unwrap();
    let region = circle.map_region(&add_axis, &frame(3)).unwrap();
    let rows = positions(&[0.7, 0.4, 9.0], &telling_values(&[0.6]));
    assert_both_entries_agree(&*region, &rows, "Circle of three coordinates");

    let mut out = PointSet::zeros(2, 3);
    let pts = PointSet::from_rows([[0.7, 0.4, 9.0], [0.7, 0.4, f64::NAN]]);
    region
        .transform_into(pts.as_points(), true, out.as_points_mut())
        .unwrap();
    assert_eq!(out.point(0)[..], [0.7, 0.4, 9.0], "the third is not tested");
    assert_eq!(out.point(1)[2], BAD_VALUE);
}

/// Every kind of table and interpolation, with values on, between and beyond
/// the entries.
#[test]
fn every_lutmap_gives_the_same_bits_on_both_entries() {
    use starlink_ast::mappings::{LutInterp, LutMap};
    let tables: [&[f64]; 9] = [
        &[1.0, 2.0, 4.0, 7.0],
        &[7.0, 4.0, 2.0, 1.0],
        &[1.0, 2.0, 2.0, 2.0, 5.0],
        &[1.0, 5.0, 2.0],
        &[BAD_VALUE, 2.0, 4.0, 7.0],
        &[1.0, 2.0, 4.0, BAD_VALUE],
        &[1.0, BAD_VALUE, 4.0, 7.0, 9.0],
        &[1.0, BAD_VALUE, 4.0, BAD_VALUE, 9.0],
        &[BAD_VALUE, BAD_VALUE, BAD_VALUE],
    ];
    let values = [
        -9.0, 1.0, 1.5, 2.0, 2.5, 3.0, 4.0, 4.5, 5.0, 6.0, 7.0, 8.0, 9.0, 40.0,
    ];
    let rows: Vec<Vec<f64>> = telling_values(&values)
        .into_iter()
        .map(|v| vec![v])
        .collect();
    for table in tables {
        for interp in [LutInterp::Linear, LutInterp::Nearest] {
            for (start, inc) in [(1.0, 1.0), (8.0, -2.0)] {
                let Ok(mut map) = LutMap::new(table, start, inc) else {
                    continue;
                };
                map.set_interp(interp);
                let what = format!("{table:?} {interp:?} start {start} inc {inc}");
                assert_both_entries_agree(&map, &rows, &what);
                map.invert();
                assert_both_entries_agree(&map, &rows, &format!("inverted {what}"));
            }
        }
    }
}

/// Each of UnitNormMap's kernels, which its number of coordinates picks, with
/// a position at its center and a center that is bad.
#[test]
fn every_unitnormmap_gives_the_same_bits_on_both_entries() {
    use starlink_ast::mappings::UnitNormMap;
    for n in 1..=5 {
        let center: Vec<f64> = (0..n).map(|i| 0.5 + i as f64).collect();
        for center in with_each_argument_bad(&center) {
            let map = UnitNormMap::new(center.clone()).unwrap();
            let what = format!("UnitNormMap {center:?}");
            let base: Vec<f64> = (0..=n).map(|i| 0.5 + i as f64).collect();
            let values = telling_values(&[0.5, -3.0]);
            assert_both_entries_agree(&map, &positions(&base[..n], &values), &what);
            assert_both_entries_agree(&map, &positions(&base, &values), &what);
        }
    }
}

/// The iterative inverses of PolyMap and ChebyMap, whose guesses, offsets and
/// Jacobians are all worked out under the bad-value rule of the entry that was
/// called.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn a_polynomials_iterative_inverse_gives_the_same_bits_on_both_entries() {
    for name in [
        "neg_chebymap_iterinverse_2d",
        "neg_chebymap_iterinverse_3d",
        "neg_polymap_iterinverse_3d",
    ] {
        let path = format!(
            "{}/tests/fixtures/simplify/{name}.map",
            env!("CARGO_MANIFEST_DIR")
        );
        let map = from_native_string(&std::fs::read_to_string(path).unwrap())
            .unwrap()
            .into_mapping()
            .unwrap();
        let base = vec![0.25; map.nin()];
        let there = map
            .transform(&PointSet::from_rows([base.clone()]), true)
            .unwrap()
            .point(0)
            .to_vec();
        for base in [base, there] {
            let rows = positions(&base, &telling_values(&[0.5, 1.0e6]));
            assert_both_entries_agree(map.as_ref(), &rows, name);
        }
    }
}

/// SplineMap's iterative inverse, as for PolyMap's, with a coefficient that is
/// bad, which makes bad the positions that use it.
#[test]
fn a_splinemaps_iterative_inverse_gives_the_same_bits_on_both_entries() {
    use starlink_ast::mappings::SplineMap;
    let knots = vec![0.0, 0.0, 1.0, 1.0];
    for cu in with_each_argument_bad(&[0.0, 1.0, 0.0, 1.0]) {
        for out_unit in [false, true] {
            let what = format!("SplineMap {cu:?} out_unit={out_unit}");
            let cv = vec![0.0, 0.1, 1.0, 1.1];
            let mut map =
                SplineMap::new(2, 2, 2, 2, knots.clone(), knots.clone(), cu.clone(), cv).unwrap();
            map.set_out_unit(out_unit);
            let rows = positions(&[0.5, 0.25], &telling_values(&[0.75, 2.0]));
            assert_both_entries_agree(&map, &rows, &what);
        }
    }
}

/// A Plot, which normalizes what its FrameSet gives and makes bad the
/// positions its clip region leaves out.
#[test]
fn a_clipped_plot_gives_the_same_bits_on_both_entries() {
    use starlink_ast::plot::{Draw, Plot};
    let frame = BasicFrameBuilder::new(2).build().unwrap();
    let mut plot = Plot::new(&frame, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 10.0, 10.0]).unwrap();
    let rows = positions(&[0.5, 0.5], &telling_values(&[0.05, 0.95]));
    assert_both_entries_agree(&plot, &rows, "Plot");
    plot.set_clip_region(FrameRef::Current, &[2.0, 2.0], &[8.0, 8.0])
        .unwrap();
    for clip_op in [false, true] {
        plot.set_clip_op(clip_op);
        let what = format!("clipped Plot clip_op={clip_op}");
        assert_both_entries_agree(&plot, &rows, &what);
    }
}

/// A MathMap of several outputs and an intermediate result, whose expressions
/// pass a bad value on, test for one, replace one and make one, one of them
/// from finite values by arithmetic.
#[test]
fn a_mathmap_gives_the_same_bits_on_both_entries() {
    use starlink_ast::mappings::MathMap;
    let map = MathMap::new(
        2,
        4,
        &[
            "t = x - x*y",
            "a = t + 1",
            "b = qif(isbad(t), y, x/y)",
            "c = max(x, y, t)",
            "d = -<max> + 0*x",
        ],
        &["x = a/b", "y = min(c, d) || a"],
    )
    .unwrap();
    let values = telling_values(&[-1.5, 2.0, f64::MAX]);
    assert_both_entries_agree(&map, &positions(&[0.5, 3.0], &values), "forward");
    let base = [0.5, 3.0, -2.0, 1.0];
    assert_both_entries_agree(&map, &positions(&base, &values), "inverse");
}

/// The classes of two coordinates that give a bad value off a grid, plate or
/// surface.
#[test]
fn every_two_dimensional_projection_gives_the_same_bits_on_both_entries() {
    use starlink_ast::mappings::SplineMap;
    let grid = positions(&[3.0, 5.0], &telling_values(&[1.0, 4.5, 9.2, 300.0]));
    for projection in ["HPX0", "HPX12", "XPHN", "XPHS"] {
        let dump = format!(
            " Begin XphMap\n    Nin = 2\n IsA Mapping\n    Order = 1\n    Type = \"{projection}\"\n End XphMap\n"
        );
        let starlink_ast::AnyObject::XphMap(map) = from_native_string(&dump).unwrap() else {
            panic!("not an XphMap");
        };
        assert_both_entries_agree(&map, &grid, &format!("XphMap {projection}"));
    }

    let dump = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/serialisation/c_dssmap.ast"
    ))
    .unwrap();
    let starlink_ast::AnyObject::DssMap(dss) = from_native_string(&dump).unwrap() else {
        panic!("not a DssMap");
    };
    let pixels = positions(&[100.0, 200.0], &telling_values(&[1.0, 5000.0, 1.0e300]));
    let sky = positions(&[2.8, -1.05], &telling_values(&[2.83, 1.2, -0.5, 1.0e300]));
    assert_both_entries_agree(&dss, &pixels, "DssMap pixels");
    assert_both_entries_agree(&dss, &sky, "DssMap sky");

    let knots = |top: f64| vec![0.0, 0.0, 0.0, 0.0, top, top, top, top];
    let (mut cu, mut cv) = (Vec::new(), Vec::new());
    for i in 0..4 {
        for j in 0..4 {
            let (x, y) = (40.0 * f64::from(i) / 3.0, 20.0 * f64::from(j) / 3.0);
            cu.push(x + 0.3 * y);
            cv.push(y - 0.3 * x);
        }
    }
    let on_and_off = positions(&[12.0, 7.0], &telling_values(&[20.0, 40.0, -5.0, 1.0e300]));
    for out_unit in [false, true] {
        let mut map =
            SplineMap::new(4, 4, 4, 4, knots(40.0), knots(20.0), cu.clone(), cv.clone()).unwrap();
        map.set_out_unit(out_unit);
        assert_both_entries_agree(&map, &on_and_off, &format!("SplineMap {out_unit}"));
    }
}

/// The classes whose answer is another object's: a Region that holds the
/// position, the route a selector picks, and the rate of a Mapping.
#[test]
fn every_selecting_mapping_gives_the_same_bits_on_both_entries() {
    use starlink_ast::mappings::{
        LutMap, RateMap, SelectorMapBuilder, SwitchMap, UnitNormMap, WcsMap, WcsProjection, ZoomMap,
    };
    use starlink_ast::regions::{DynRegion, IntervalBuilder};
    let interval = |lo: f64, hi: f64| -> DynRegion {
        let frame = BasicFrameBuilder::new(2).build().unwrap();
        Box::new(
            IntervalBuilder::new(frame, vec![lo, lo], vec![hi, hi])
                .unwrap()
                .build()
                .unwrap(),
        )
    };
    let rows = positions(&[0.5, 0.6], &telling_values(&[0.2, 1.0, 1.5, 7.0]));
    let selector = |badval| {
        SelectorMapBuilder::new(vec![interval(0.0, 1.0), interval(1.0, 2.0)])
            .unwrap()
            .badval(badval)
            .build()
    };
    for badval in [BAD_VALUE, f64::NAN, 2.0, -1.0] {
        let map = selector(badval);
        assert_both_entries_agree(&map, &rows, &format!("SelectorMap {badval}"));
        let mut inverted = map.clone();
        inverted.invert();
        assert_both_entries_agree(&inverted, &rows, &format!("inverted SelectorMap {badval}"));

        let lut = || LutMap::new(&[1.0, BAD_VALUE, 4.0, 7.0, 9.0], 0.0, 0.25).unwrap();
        let routes: Vec<Box<dyn Mapping>> = vec![
            Box::new(ZoomMap::new(2, 3.0).unwrap()),
            Box::new(lut().alongside(Box::new(lut())).unwrap()),
        ];
        let switch = SwitchMap::new(
            Some(Box::new(map)),
            Some(Box::new(inverted)),
            routes.clone(),
        )
        .unwrap();
        assert_both_entries_agree(&switch, &rows, &format!("SwitchMap {badval}"));
    }

    let mapped: Vec<(&str, Box<dyn Mapping>)> = vec![
        ("ZoomMap", Box::new(ZoomMap::new(2, 3.0).unwrap())),
        (
            "UnitNormMap",
            Box::new(UnitNormMap::new(vec![0.5, 0.6]).unwrap()),
        ),
        (
            "WcsMap",
            Box::new(WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap()),
        ),
    ];
    for (class, map) in mapped {
        for ax1 in 1..=2 {
            for ax2 in 1..=2 {
                let rate = RateMap::new(map.clone(), ax1, ax2).unwrap();
                let what = format!("RateMap of {class} {ax1} {ax2}");
                assert_both_entries_agree(&rate, &rows, &what);
            }
        }
    }
}

/// A NaN path that writes `BAD_VALUE`, against its contract.
#[cfg(debug_assertions)]
struct WritesBad;

#[cfg(debug_assertions)]
impl IntraTransform for WritesBad {
    described_as!("writes_bad");
    fn transform(
        &self,
        map: &IntraMap,
        input: &Points<'_>,
        forward: bool,
        out: &mut PointsMut<'_>,
    ) -> AstResult<()> {
        Positive.transform(map, input, forward, out)
    }
    fn transform_nan(
        &self,
        map: &IntraMap,
        input: &Points<'_>,
        forward: bool,
        out: &mut PointsMut<'_>,
    ) -> AstResult<()> {
        Positive.transform(map, input, forward, out)
    }
}

/// A debug build names a transformation whose NaN path writes `BAD_VALUE`.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "transform_nan of \"writes_bad\" wrote BAD_VALUE")]
fn a_debug_build_rejects_a_nan_path_that_writes_bad_value() {
    let map = IntraMap::new(Arc::new(WritesBad), 1, 1).unwrap();
    let pts = PointSet::from_rows([[-1.0]]);
    let mut out = PointSet::zeros(1, 1);
    let _ = map.transform_into_nan(pts.as_points(), true, out.as_points_mut());
}
