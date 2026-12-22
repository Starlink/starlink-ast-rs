// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Tests for WinMap.
//!
//! The port's own tests of the transforms, serialization and merge rules
//! come first; the checks of
//! `reference/starlink-ast/ast_tester/testwinmap.c` follow the "Ported from
//! testwinmap.c" banner, one test per C check. Divergences from the C: a
//! MatrixMap is built from an `ndarray` array, `Invert=1` at construction is
//! `invert()` after it, and `astToString` is `to_native_string`.

use crate::common::native_dump;
use ndarray::array;
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::mappings::{DynMapping, Mapping, MatrixMap, ShiftMap, UnitMap, WinMap, ZoomMap};
use starlink_ast::{AnyObject, from_native_string};

#[test]
fn winmap_dimensions() {
    let m = WinMap::new(&[10.0, 20.0], &[2.0, 3.0]).unwrap();
    assert_eq!(m.nin(), 2);
    assert_eq!(m.nout(), 2);
}

#[test]
fn winmap_forward() {
    // output = shift + scale * input
    // axis 1: 10 + 2 * 1 = 12
    // axis 2: 20 + 3 * 2 = 26
    let m = WinMap::new(&[10.0, 20.0], &[2.0, 3.0]).unwrap();
    let pts = PointSet::from_rows([[1.0, 2.0]]);
    let out = m.transform(&pts, true).unwrap();
    assert_eq!(out.point(0), &[12.0, 26.0]);
}

#[test]
fn winmap_inverse() {
    // inverse: (input - shift) / scale
    // axis 1: (12 - 10) / 2 = 1
    // axis 2: (26 - 20) / 3 = 2
    let m = WinMap::new(&[10.0, 20.0], &[2.0, 3.0]).unwrap();
    let pts = PointSet::from_rows([[12.0, 26.0]]);
    let out = m.transform(&pts, false).unwrap();
    assert_eq!(out.point(0), &[1.0, 2.0]);
}

#[test]
fn winmap_from_corners() {
    // [0,0]->[10,10] maps to [100,200]->[200,400]
    // axis 1: scale = (200-100)/(10-0) = 10, shift = 100 - 10*0 = 100
    // axis 2: scale = (400-200)/(10-0) = 20, shift = 200 - 20*0 = 200
    let m =
        WinMap::from_corners(&[0.0, 0.0], &[10.0, 10.0], &[100.0, 200.0], &[200.0, 400.0]).unwrap();

    let pts = PointSet::from_rows([[5.0, 5.0]]);
    let out = m.transform(&pts, true).unwrap();
    // axis 1: 100 + 10 * 5 = 150
    // axis 2: 200 + 20 * 5 = 300
    assert_eq!(out.point(0), &[150.0, 300.0]);

    // Check the corners themselves
    let pts_c1 = PointSet::from_rows([[0.0, 0.0]]);
    let out_c1 = m.transform(&pts_c1, true).unwrap();
    assert_eq!(out_c1.point(0), &[100.0, 200.0]);

    let pts_c2 = PointSet::from_rows([[10.0, 10.0]]);
    let out_c2 = m.transform(&pts_c2, true).unwrap();
    assert_eq!(out_c2.point(0), &[200.0, 400.0]);
}

#[test]
fn winmap_from_corners_zero_range() {
    // If input range is zero, shift and scale become BAD_VALUE
    let m =
        WinMap::from_corners(&[5.0, 0.0], &[5.0, 10.0], &[100.0, 200.0], &[200.0, 400.0]).unwrap();

    let pts = PointSet::from_rows([[5.0, 5.0]]);
    let out = m.transform(&pts, true).unwrap();
    // axis 1 is BAD (zero input range), axis 2 is fine
    assert_eq!(out.point(0)[0], BAD_VALUE);
    assert_eq!(out.point(0)[1], 300.0);
}

#[test]
fn winmap_zero_scale_inverse() {
    // A zero scale makes the inverse undefined on that axis
    let m = WinMap::new(&[10.0, 20.0], &[0.0, 3.0]).unwrap();
    let pts = PointSet::from_rows([[12.0, 26.0]]);
    let out = m.transform(&pts, false).unwrap();
    assert_eq!(out.point(0)[0], BAD_VALUE);
    assert_eq!(out.point(0)[1], 2.0);
}

#[test]
fn winmap_bad_input_propagation() {
    let m = WinMap::new(&[10.0, 20.0], &[2.0, 3.0]).unwrap();

    // BAD_VALUE in axis 1 -> only axis 1 output BAD (per-axis handling)
    let pts = PointSet::from_rows([[BAD_VALUE, 2.0]]);
    let out = m.transform(&pts, true).unwrap();
    assert_eq!(out.point(0)[0], BAD_VALUE);
    assert_eq!(out.point(0)[1], 26.0); // 20 + 3*2

    // NaN in axis 1 -> only axis 1 output BAD
    let pts_nan = PointSet::from_rows([[f64::NAN, 2.0]]);
    let out_nan = m.transform(&pts_nan, true).unwrap();
    assert_eq!(out_nan.point(0)[0], BAD_VALUE);
    assert_eq!(out_nan.point(0)[1], 26.0); // 20 + 3*2
}

#[test]
fn winmap_bad_shift_propagation() {
    // Axis 1 has BAD shift -> output axis 1 is BAD, axis 2 is fine
    let m = WinMap::new(&[BAD_VALUE, 20.0], &[2.0, 3.0]).unwrap();
    let pts = PointSet::from_rows([[1.0, 2.0]]);
    let out = m.transform(&pts, true).unwrap();
    assert_eq!(out.point(0)[0], BAD_VALUE);
    assert_eq!(out.point(0)[1], 26.0);
}

#[test]
fn winmap_rate_diagonal() {
    let m = WinMap::new(&[10.0, 20.0], &[2.0, 3.0]).unwrap();
    // On-diagonal: rate = scale for that axis
    let r1 = m.rate(&[1.0, 1.0], 1, 1).unwrap();
    assert!((r1 - 2.0).abs() < 1e-10);
    let r2 = m.rate(&[1.0, 1.0], 2, 2).unwrap();
    assert!((r2 - 3.0).abs() < 1e-10);
}

#[test]
fn winmap_rate_off_diagonal() {
    let m = WinMap::new(&[10.0, 20.0], &[2.0, 3.0]).unwrap();
    let r = m.rate(&[1.0, 1.0], 1, 2).unwrap();
    assert_eq!(r, 0.0);
    let r2 = m.rate(&[1.0, 1.0], 2, 1).unwrap();
    assert_eq!(r2, 0.0);
}

#[test]
fn winmap_rate_inverted() {
    let mut m = WinMap::new(&[10.0, 20.0], &[2.0, 3.0]).unwrap();
    m.invert();
    // When inverted, rate = 1/scale
    let r1 = m.rate(&[1.0, 1.0], 1, 1).unwrap();
    assert!((r1 - 0.5).abs() < 1e-10);
    let r2 = m.rate(&[1.0, 1.0], 2, 2).unwrap();
    assert!((r2 - 1.0 / 3.0).abs() < 1e-10);
}

#[test]
fn winmap_invert_flag() {
    let mut m = WinMap::new(&[10.0], &[2.0]).unwrap();
    assert!(!m.is_inverted());
    m.invert();
    assert!(m.is_inverted());

    // After invert, forward applies the inverse formula
    let pts = PointSet::from_rows([[12.0]]);
    let out = m.transform(&pts, true).unwrap();
    // "forward" on inverted map = inverse: (12 - 10) / 2 = 1
    assert_eq!(out.point(0), &[1.0]);
}

#[test]
fn winmap_serialisation_round_trip() {
    let m = WinMap::new(&[10.0, 20.0], &[2.0, 3.0]).unwrap();
    let text = native_dump(&AnyObject::WinMap(m.clone())).unwrap();
    let restored = from_native_string(&text).unwrap();
    let m2 = restored.into_mapping().unwrap();

    // Verify the restored mapping produces the same result
    let pts = PointSet::from_rows([[1.0, 2.0]]);
    let out1 = m.transform(&pts, true).unwrap();
    let out2 = m2.transform(&pts, true).unwrap();
    assert_eq!(out1.point(0), out2.point(0));
}

#[test]
fn winmap_serialisation_text_content() {
    let m = WinMap::new(&[10.0, 20.0], &[2.0, 3.0]).unwrap();
    let text = native_dump(&AnyObject::WinMap(m)).unwrap();
    assert!(text.contains("Begin WinMap"));
    assert!(text.contains("Sft1"));
    assert!(text.contains("Sft2"));
    assert!(text.contains("Scl1"));
    assert!(text.contains("Scl2"));
    assert!(text.contains("End WinMap"));
}

#[test]
fn winmap_serialisation_default_omission() {
    // Zero shifts and unit scales are omitted from native output
    let m = WinMap::new(&[0.0, 0.0], &[1.0, 1.0]).unwrap();
    let text = native_dump(&AnyObject::WinMap(m)).unwrap();
    assert!(text.contains("Begin WinMap"));
    assert!(!text.contains("Sft1"));
    assert!(!text.contains("Sft2"));
    assert!(!text.contains("Scl1"));
    assert!(!text.contains("Scl2"));
}

#[test]
fn winmap_validation_mismatched_lengths() {
    let result = WinMap::new(&[1.0, 2.0], &[3.0]);
    assert!(result.is_err());
}

#[test]
fn winmap_validation_empty() {
    let result = WinMap::new(&[], &[]);
    assert!(result.is_err());
}

#[test]
fn winmap_bad_per_axis() {
    // WinMap is diagonal: each output depends only on its corresponding input.
    // BAD on one axis must not contaminate other axes.
    let wm = WinMap::new(&[1.0, 2.0, 3.0], &[2.0, 3.0, 4.0]).unwrap();

    // Forward with axis 2 (middle) BAD
    let pts = PointSet::from_rows([[5.0, BAD_VALUE, 7.0]]);
    let out = wm.transform(&pts, true).unwrap();
    assert_eq!(out.point(0)[0], 1.0 + 2.0 * 5.0); // 11.0
    assert_eq!(out.point(0)[1], BAD_VALUE);
    assert_eq!(out.point(0)[2], 3.0 + 4.0 * 7.0); // 31.0

    // Inverse with axis 1 (first) BAD. The inverse is -shift/scale +
    // input/scale, with the coefficients inverted first (winmap.c
    // `Transform`), so axis 2 gives C's 5.9999999999999991 rather than 6.
    let pts_inv = PointSet::from_rows([[BAD_VALUE, 20.0, 31.0]]);
    let out_inv = wm.transform(&pts_inv, false).unwrap();
    assert_eq!(out_inv.point(0)[0], BAD_VALUE);
    assert_eq!(out_inv.point(0)[1], 5.999_999_999_999_999);
    assert_eq!(out_inv.point(0)[2], 7.0);
}

#[test]
fn winmap_parallel_merge() {
    use starlink_ast::mappings::WinMap;

    let w1 = WinMap::new(&[1.0, 2.0], &[3.0, 4.0]).unwrap();
    let w2 = WinMap::new(&[5.0], &[6.0]).unwrap();

    // Parallel merge: result should be a 3-axis WinMap.
    let merged = w1.try_merge(&w2, false, false, false);
    assert!(merged.is_some());
    let m = merged.unwrap();
    assert_eq!(m.nin(), 3);
    assert_eq!(m.nout(), 3);

    // Verify output: w1 on [1,2] then w2 on [3]
    let pts = PointSet::from_rows([[1.0, 2.0, 3.0]]);
    let actual = m.transform(&pts, true).unwrap();
    assert_eq!(actual.point(0)[0], 1.0 + 3.0 * 1.0); // 4.0
    assert_eq!(actual.point(0)[1], 2.0 + 4.0 * 2.0); // 10.0
    assert_eq!(actual.point(0)[2], 5.0 + 6.0 * 3.0); // 23.0
}

#[test]
fn winmap_parallel_merge_with_zoommap() {
    use starlink_ast::mappings::ZoomMap;

    let w = WinMap::new(&[1.0], &[2.0]).unwrap();
    let z = ZoomMap::new(2, 3.0).unwrap();

    // WinMap parallel with ZoomMap
    let merged = w.try_merge(&z, false, false, false);
    assert!(merged.is_some());
    let m = merged.unwrap();
    assert_eq!(m.nin(), 3);

    let pts = PointSet::from_rows([[5.0, 7.0, 9.0]]);
    let actual = m.transform(&pts, true).unwrap();
    assert_eq!(actual.point(0)[0], 1.0 + 2.0 * 5.0); // 11.0
    assert_eq!(actual.point(0)[1], 3.0 * 7.0); // 21.0
    assert_eq!(actual.point(0)[2], 3.0 * 9.0); // 27.0
}

#[test]
fn winmap_merge_with_diagonal_matrix() {
    use ndarray::array;
    use starlink_ast::mappings::{MatrixMap, WinMap};

    // WinMap [shift=1, scale=2] for each axis, followed by diagonal MatrixMap [[3,0],[0,4]]
    let wm = WinMap::new(&[1.0, 1.0], &[2.0, 2.0]).unwrap();
    let m = array![[3.0, 0.0], [0.0, 4.0]];
    let mm = MatrixMap::new(m).unwrap();

    // Should merge: WinMap then MatrixMap = (shift=1, scale=2) then (scale=3 or 4)
    // Combined: shift = 3*1 = 3, scale = 3*2 = 6 for axis 0
    //           shift = 4*1 = 4, scale = 4*2 = 8 for axis 1
    let merged = wm.try_merge(&mm, true, false, false);
    assert!(merged.is_some());

    let pts = PointSet::from_rows([[5.0, 7.0]]);
    let wm_out = wm.transform(&pts, true).unwrap();
    let expected = mm.transform(&wm_out, true).unwrap();
    let actual = merged.unwrap().transform(&pts, true).unwrap();
    assert!((actual.point(0)[0] - expected.point(0)[0]).abs() < 1e-10);
    assert!((actual.point(0)[1] - expected.point(0)[1]).abs() < 1e-10);
}

#[test]
fn winmap_no_merge_with_full_matrix() {
    use ndarray::array;
    use starlink_ast::mappings::{MatrixMap, WinMap};

    // Non-diagonal matrix should NOT merge
    let wm = WinMap::new(&[1.0, 1.0], &[2.0, 2.0]).unwrap();
    let m = array![[1.0, 2.0], [3.0, 4.0]];
    let mm = MatrixMap::new(m).unwrap();

    let merged = wm.try_merge(&mm, true, false, false);
    assert!(merged.is_none());
}

#[test]
fn winmap_simplifies_to_shiftmap() {
    use starlink_ast::mappings::{Mapping, ShiftMap, WinMap};

    // All scales = 1.0 → should simplify to ShiftMap
    let wm = WinMap::new(&[3.0, 5.0], &[1.0, 1.0]).unwrap();
    let s = <dyn Mapping>::simplify(&wm).unwrap();
    assert!(s.as_any().is::<ShiftMap>());
    assert_eq!(s.nin(), 2);
}

#[test]
fn winmap_simplifies_to_zoommap() {
    use starlink_ast::mappings::{Mapping, WinMap, ZoomMap};

    // All shifts = 0.0, uniform scale → should simplify to ZoomMap
    let wm = WinMap::new(&[0.0, 0.0], &[4.0, 4.0]).unwrap();
    let s = <dyn Mapping>::simplify(&wm).unwrap();
    assert!(s.as_any().is::<ZoomMap>());
}

#[test]
fn winmap_simplifies_to_unitmap() {
    use starlink_ast::mappings::{Mapping, UnitMap, WinMap};

    // Identity: all shifts=0, all scales=1
    let wm = WinMap::new(&[0.0, 0.0], &[1.0, 1.0]).unwrap();
    let s = <dyn Mapping>::simplify(&wm).unwrap();
    assert!(s.as_any().is::<UnitMap>());
}

#[test]
fn winmap_non_uniform_stays_winmap() {
    use starlink_ast::mappings::{Mapping, WinMap};

    // Non-uniform scales → stays WinMap
    let wm = WinMap::new(&[1.0, 2.0], &[3.0, 4.0]).unwrap();
    let s = <dyn Mapping>::simplify(&wm).unwrap();
    assert!(s.as_any().is::<WinMap>());
}

#[test]
fn winmap_cancels_with_own_inverse_exactly() {
    // C winmap.c WinWin: a WinMap composed in series with its own inverse
    // simplifies to the *exact* identity. The equal-and-opposite check
    // compares the raw (uninverted) shift/scale terms, so it never carries the
    // last-bit drift that `scale * (1/scale)` would introduce. Scales chosen to
    // be deliberately not exactly representable.
    use starlink_ast::mappings::{CmpMap, Composition, DynMapping, Mapping, UnitMap, WinMap};

    let w = WinMap::new(&[3.5, -2.0], &[0.999_999_999_977_888, 1.000_000_3]).unwrap();
    let mut winv = w.clone();
    winv.invert();

    let cmp: DynMapping =
        Box::new(CmpMap::new(Box::new(w), Box::new(winv), Composition::Series).unwrap());
    let simp = cmp.simplify().unwrap();

    // The exact identity collapses to a UnitMap (the merge yields scale 1.0 /
    // shift 0.0 exactly, which the series loop then strips).
    assert!(
        simp.as_any().is::<UnitMap>(),
        "W ∘ W^-1 should simplify to the exact identity (UnitMap)"
    );
}

#[test]
fn offdiagonal_cd_chain_fuses_deg2rad_into_the_matrixmap() {
    // The FITS-WCS read path for a header with an off-diagonal CD matrix builds
    //
    //   WinMap(-CRPIX, unit scale) ; MatrixMap(CD) ; UnitMap ;
    //   MatrixMap(deg2rad, diagonal) ; WcsMap(TAN)^-1
    //
    // and C simplifies it to a leading ShiftMap plus a single full MatrixMap
    // carrying CD·(pi/180). Reaching that shape depends on the WinMap-family
    // direct merges staying WinMaps: `matrixmap.c::MapMerge` will swap a
    // nominated MatrixMap past a WinMap or a PermMap (matrixmap.c:2102-2104)
    // but not past a ShiftMap, so a merged product narrowed to a ShiftMap too
    // early strands the deg2rad MatrixMap between the CD matrix and the
    // WcsMap. The matrix values below are the C oracle's.
    use ndarray::array;
    use starlink_ast::mappings::{
        CmpMap, Composition, DynMapping, Mapping, MatrixMap, UnitMap, WcsMap, WcsProjection, WinMap,
    };

    let crpix = [75.910_204_f64, 60.359_184];
    let win = WinMap::new(&[-crpix[0], -crpix[1]], &[1.0, 1.0]).unwrap();
    let cd = MatrixMap::new(array![
        [-0.001_831_773_954_f64, -8.541_702_226e-4],
        [0.000_854_170_222_6, -0.001_831_773_954]
    ])
    .unwrap();
    let d2r = std::f64::consts::PI / 180.0;
    let deg2rad = MatrixMap::new(array![[d2r, 0.0], [0.0, d2r]]).unwrap();
    let mut wcs = WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap();
    wcs.invert();

    let c1 = CmpMap::new(Box::new(win), Box::new(cd), Composition::Series).unwrap();
    let c2 = CmpMap::new(
        Box::new(c1),
        Box::new(UnitMap::new(2).unwrap()),
        Composition::Series,
    )
    .unwrap();
    let c3 = CmpMap::new(Box::new(c2), Box::new(deg2rad), Composition::Series).unwrap();
    let chain: DynMapping =
        Box::new(CmpMap::new(Box::new(c3), Box::new(wcs), Composition::Series).unwrap());

    let simp = chain.simplify().unwrap();
    let outer = simp
        .as_any()
        .downcast_ref::<CmpMap>()
        .expect("simplified chain is a series CmpMap");
    let text = native_dump(&AnyObject::CmpMap(outer.clone())).unwrap();

    // Exactly three leaves, in series order: ShiftMap, MatrixMap, WcsMap. No
    // WinMap survives, and no second MatrixMap is stranded behind the
    // projection.
    let classes: Vec<&str> = text
        .lines()
        .filter_map(|l| l.trim().strip_prefix("Begin "))
        .map(|l| l.split_whitespace().next().unwrap_or(""))
        .filter(|c| *c != "CmpMap")
        .collect();
    assert_eq!(classes, ["ShiftMap", "MatrixMap", "WcsMap"], "{text}");

    // CRPIX survives as the leading shift; the CD matrix carries the deg2rad
    // scaling, so its off-diagonals stay non-zero and the form stays Full.
    for token in [
        "Sft1 = -75.910203999999993",
        "Sft2 = -60.359183999999999",
        "M0 = -3.1970486649575151e-05",
        "M1 = -1.4908082756862879e-05",
        "M2 = 1.4908082756862879e-05",
        "M3 = -3.1970486649575151e-05",
        "Form = \"Full\"",
    ] {
        assert!(text.contains(token), "expected {token} in:\n{text}");
    }
}

#[test]
fn nonuniform_cdelt_chain_keeps_deg2rad_in_the_winmap() {
    // The FITS-WCS read path for the ZPX header
    // (`fixtures/wcsconv/inputs/zpx.head`) builds
    //
    //   WinMap(-CRPIX, unit scale) ; MatrixMap(PC) ; MatrixMap(CDELT) ;
    //   UnitMap ; MatrixMap(deg2rad, diagonal) ; WcsMap(ZPN)^-1
    //
    // where the UnitMap is the ZPX distortion correction (`DistortMaps`'
    // fourth slot, which degenerates to a UnitMap because the header carries
    // only `projp` terms and no correction surface). `SpecTrans` split the
    // header's CD matrix by row norm, so the two CDELT values differ in
    // magnitude and the CDELT matrix stays a non-uniform diagonal MatrixMap
    // rather than narrowing to a ZoomMap.
    //
    // C's normal form for that chain keeps the degrees→radians factor in a
    // WinMap's scales and leaves the fused PC·CDELT product in degrees, behind
    // the WinMap in series order
    // (`fixtures/wcsconv/expected/zpx.native:52-92`). The values below are the
    // C oracle's.
    use ndarray::array;
    use starlink_ast::mappings::{
        CmpMap, Composition, DynMapping, Mapping, MatrixMap, UnitMap, WcsMap, WcsProjection, WinMap,
    };

    let crpix = [-319.077_517_318_151_f64, 3_035.649_826_355_72];
    let win = WinMap::new(&[-crpix[0], -crpix[1]], &[1.0, 1.0]).unwrap();
    let pc = MatrixMap::new(array![
        [0.017_123_380_684_552_016_f64, 0.999_853_384_168_865],
        [-0.999_844_421_650_356_9, 0.017_638_948_230_076_08]
    ])
    .unwrap();
    let cdelt = MatrixMap::new(array![
        [-9.253_475_713_904_881e-5_f64, 0.0],
        [0.0, 9.255_325_538_402_174e-5]
    ])
    .unwrap();
    let d2r = std::f64::consts::PI / 180.0;
    let deg2rad = MatrixMap::new(array![[d2r, 0.0], [0.0, d2r]]).unwrap();
    let mut wcs = WcsMap::new(2, WcsProjection::Zpn, 1, 2).unwrap();
    wcs.invert();

    let c1 = CmpMap::new(Box::new(win), Box::new(pc), Composition::Series).unwrap();
    let c2 = CmpMap::new(Box::new(c1), Box::new(cdelt), Composition::Series).unwrap();
    let c3 = CmpMap::new(
        Box::new(c2),
        Box::new(UnitMap::new(2).unwrap()),
        Composition::Series,
    )
    .unwrap();
    let c4 = CmpMap::new(Box::new(c3), Box::new(deg2rad), Composition::Series).unwrap();
    let chain: DynMapping =
        Box::new(CmpMap::new(Box::new(c4), Box::new(wcs), Composition::Series).unwrap());

    let simp = chain.simplify().unwrap();
    let outer = simp
        .as_any()
        .downcast_ref::<CmpMap>()
        .expect("simplified chain is a series CmpMap");
    let text = native_dump(&AnyObject::CmpMap(outer.clone())).unwrap();

    // Three leaves: the fused PC·CDELT matrix first, then the WinMap carrying
    // the CRPIX shift and the deg2rad scaling, then the projection. No
    // ShiftMap: narrowing the WinMap would strand the deg2rad factor.
    let classes: Vec<&str> = text
        .lines()
        .filter_map(|l| l.trim().strip_prefix("Begin "))
        .map(|l| l.split_whitespace().next().unwrap_or(""))
        .filter(|c| *c != "CmpMap")
        .collect();
    assert_eq!(classes, ["MatrixMap", "WinMap", "WcsMap"], "{text}");

    // PC·CDELT reproduces the header's CD matrix, still in degrees, and the
    // WinMap holds CD·(-CRPIX)·d2r as its shifts.
    for token in [
        "M0 = -1.5845078730445003e-06",
        "M1 = -9.2521190078721999e-05",
        "M2 = -9.2538856101294999e-05",
        "M3 = 1.6325420802437699e-06",
        "Form = \"Full\"",
        "Sft1 = 0.0048931414519699694",
        "Scl1 = 0.017453292519943295",
        "Sft2 = -0.00060184004538763232",
        "Scl2 = 0.017453292519943295",
    ] {
        assert!(text.contains(token), "expected {token} in:\n{text}");
    }
}

/// Merging a WinMap with an inverted ShiftMap of `+DBL_MAX`, whose shift is
/// then the bad value, gives a WinMap with bad terms, as C's `WinShift`
/// does (checked against the C library: the simplified Mapping is
/// `WinMap(<bad>, <bad>)` and maps 0.0013 to AST__BAD).
#[test]
fn winmap_merge_with_a_bad_term_is_undefined() {
    use starlink_ast::mappings::{CmpMap, Composition, DynMapping, ShiftMap, ZoomMap};
    let w: DynMapping = Box::new(
        CmpMap::new(
            Box::new(ZoomMap::new(1, 1e10).unwrap()),
            Box::new(ShiftMap::new(vec![f64::MAX]).unwrap()),
            Composition::Series,
        )
        .unwrap(),
    );
    let w = w.simplify().unwrap();
    let mut s: DynMapping = Box::new(ShiftMap::new(vec![f64::MAX]).unwrap());
    s.invert();
    let m: DynMapping = Box::new(CmpMap::new(w, s, Composition::Series).unwrap());
    let simplified = m.simplify().unwrap();
    assert!(simplified.as_any().is::<WinMap>());
    let dump = native_dump(&AnyObject::from_mapping(simplified.as_ref()).unwrap()).unwrap();
    assert!(
        dump.contains("Sft1 = <bad>") && dump.contains("Scl1 = <bad>"),
        "{dump}"
    );
    let out = simplified
        .transform(&PointSet::from_rows([[0.0013]]), true)
        .unwrap();
    assert_eq!(out.point(0)[0], BAD_VALUE);
}

/// An inverted WinMap whose scale is so small (1e-320) that its inverse
/// scale overflows, before a ZoomMap, simplifies without error to a WinMap
/// whose scale is infinite and whose shift is NaN (-0 times infinity), as in
/// C; both its transformations are bad, where the original's inverse is not.
#[test]
fn winmap_with_a_subnormal_scale_beside_a_zoommap_simplifies() {
    use starlink_ast::mappings::{CmpMap, Composition, ZoomMap};
    let mut w = WinMap::from_corners(&[0.0], &[1.0], &[0.0], &[1e-320]).unwrap();
    w.invert();
    let map = CmpMap::new(
        Box::new(w),
        Box::new(ZoomMap::new(1, 3.0).unwrap()),
        Composition::Series,
    )
    .unwrap();
    let simp = <dyn Mapping>::simplify(&map).unwrap();
    assert_eq!(class_of(simp.as_ref()), "WinMap");
    assert_eq!(simp.rate(&[0.5], 1, 1).unwrap(), f64::INFINITY);
    let pts = PointSet::from_columns(&[&[0.5, 2.0]]).unwrap();
    for forward in [true, false] {
        let out = simp.transform(&pts, forward).unwrap();
        assert_eq!(out.axis(0), [BAD_VALUE, BAD_VALUE], "forward {forward}");
    }
}

// ===========================================================================
// Ported from testwinmap.c
// ===========================================================================

/// A WinMap for x -> shift + scale*x, given as windows (0,1) -> (shift,
/// shift + scale), so that the shift is stored exactly (testwinmap.c
/// `winmap`).
fn winmap(shift: f64, scale: f64) -> WinMap {
    WinMap::from_corners(&[0.0], &[1.0], &[shift], &[shift + scale]).unwrap()
}

fn simplify(m: &dyn Mapping) -> DynMapping {
    m.simplify().unwrap()
}

fn class_of(m: &dyn Mapping) -> String {
    AnyObject::from_mapping(m)
        .map(|o| o.class_name().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

/// `simp` transforms the 1-D inputs as `map` does, to a relative tolerance
/// (testwinmap.c `check_same`).
fn check_same(map: &dyn Mapping, simp: &dyn Mapping, input: &[f64], what: &str) {
    let out1 = map.tran1(input, true).unwrap();
    let out2 = simp.tran1(input, true).unwrap();
    for (i, x) in input.iter().enumerate() {
        assert!(
            (out2[i] - out1[i]).abs() <= 1.0e-12 * out1[i].abs(),
            "{what}: simplified Mapping gives {:.17e} at {x}, original {:.17e}",
            out2[i],
            out1[i]
        );
    }
}

/// `simp` transforms the 1-D inputs as `map` does, to an absolute tolerance
/// (testwinmap.c `check_same_within`).
fn check_same_within(map: &dyn Mapping, simp: &dyn Mapping, input: &[f64], tol: f64, what: &str) {
    let out1 = map.tran1(input, true).unwrap();
    let out2 = simp.tran1(input, true).unwrap();
    for (i, x) in input.iter().enumerate() {
        assert!(
            (out2[i] - out1[i]).abs() <= tol,
            "{what}: simplified Mapping gives {:.17e} at {x}, original {:.17e}",
            out2[i],
            out1[i]
        );
    }
}

/// testwinmap.c `check_small_shift`: x -> 1.5e-14 + 3e-16*x, a grism
/// parameter for a ruling density of 3e-6 m^-1 (the shift that places the
/// reference pixel), keeps its shift.
#[test]
fn a_small_shift_survives_simplification() {
    let input = [0.0, 50.0, 100.0];
    let map = ZoomMap::new(1, 3.0e-16)
        .unwrap()
        .then(Box::new(ShiftMap::new([1.5e-14]).unwrap()))
        .unwrap();
    let simp = simplify(&map);
    let out = simp.tran1(&[0.0], true).unwrap()[0];
    assert_eq!(out, 1.5e-14, "a shift of 1.5e-14 simplifies to {out:.17e}");
    check_same(&map, simp.as_ref(), &input, "small shift");
}

/// testwinmap.c `check_joules`: the pixel-to-energy chain of a FITS axis
/// in joules maps CRPIX to CRVAL.
#[test]
fn an_energy_axis_in_joules_maps_crpix_to_crval() {
    let (crpix, cdelt, crval) = (512.5, 9.425e-29, 9.425e-25);
    let input = [1.0, 512.5, 1024.0];
    let inner = ShiftMap::new([-crpix])
        .unwrap()
        .then(Box::new(ZoomMap::new(1, cdelt).unwrap()))
        .unwrap();
    let map = (Box::new(inner) as DynMapping)
        .then(Box::new(ShiftMap::new([crval]).unwrap()))
        .unwrap();
    let simp = simplify(&map);
    let out = simp.tran1(&[crpix], true).unwrap()[0];
    assert!(
        (out - crval).abs() <= 1.0e-14 * crval,
        "energy axis in joules maps CRPIX to {out:.17e} J, not CRVAL {crval:.17e} J"
    );
    check_same(&map, simp.as_ref(), &input, "energy axis in joules");
}

/// testwinmap.c `check_distinct_shifts`: x + 1e-14 followed by the inverse
/// of x + 5e-14 is x - 4e-14, not the identity, and astEqual tells the two
/// WinMaps apart.
#[test]
fn distinct_small_shifts_are_kept() {
    let input = [0.0, 1.0, -2.0];
    let w1 = winmap(1.0e-14, 1.0);
    let mut w2 = winmap(5.0e-14, 1.0);
    assert!(
        !w1.equal(&w2),
        "WinMaps with shifts 1e-14 and 5e-14 are equal"
    );

    w2.invert();
    let map = w1.then(Box::new(w2)).unwrap();
    let simp = simplify(&map);
    let out = simp.tran1(&[0.0], true).unwrap()[0];
    assert!(
        (out + 4.0e-14).abs() <= 1.0e-12 * 4.0e-14,
        "x + 1e-14 then the inverse of x + 5e-14 maps 0 to {out:.17e}, not -4e-14"
    );
    check_same(&map, simp.as_ref(), &input, "distinct small shifts");
}

/// testwinmap.c `check_residue`: x + 1.1 followed by 7e6*x - 7.7e6 is
/// 7e6*x. Merging leaves a shift of about 1e-9, within the rounding error
/// of the 7.7e6 terms that cancel.
#[test]
fn canceling_shifts_leave_no_residue() {
    let input = [1.0, 2.0, -3.0];
    let map = ShiftMap::new([1.1])
        .unwrap()
        .then(Box::new(winmap(-7.7e6, 7.0e6)))
        .unwrap();
    let simp = simplify(&map);
    let out = simp.tran1(&[0.0], true).unwrap()[0];
    assert_eq!(
        out, 0.0,
        "x + 1.1 then 7e6*x - 7.7e6 maps 0 to {out:.17e}, not 0"
    );
    assert!(
        !simp.as_any().is::<WinMap>(),
        "x + 1.1 then 7e6*x - 7.7e6 simplifies to a WinMap with a shift"
    );
    check_same(&map, simp.as_ref(), &input, "canceling shifts");
}

/// testwinmap.c `check_identity_chain`: shifts that cancel in a series of
/// ShiftMaps. The first two are added before either is canceled, and their
/// sum is rounded. Once the larger has been canceled, that rounding error
/// is much larger than the rounding error of the smaller shift it is left
/// in, so it can only be recognized by looking at every value that was
/// added.
#[test]
fn shift_chains_that_cancel_become_a_unitmap() {
    let shifts = [[1023.5, 0.3], [-10.0, -0.1], [512.5, 1.0e-3]];
    let input = [0.0, 1.0, -37.5];
    for pair in &shifts {
        // The larger shift, the smaller, and then either the inverse of
        // each or a ShiftMap with the opposite shift.
        for opposite in [false, true] {
            let mut sm: Vec<ShiftMap> = Vec::new();
            for k in 0..4 {
                let mut sh = pair[k % 2];
                if k > 1 && opposite {
                    sh = -sh;
                }
                let mut m = ShiftMap::new([sh]).unwrap();
                if k > 1 && !opposite {
                    m.invert();
                }
                sm.push(m);
            }
            let mut map: DynMapping = Box::new(sm[0].clone());
            for m in &sm[1..] {
                map = Box::new(map.then(Box::new(m.clone())).unwrap());
            }
            let simp = simplify(map.as_ref());
            assert!(
                simp.as_any().is::<UnitMap>(),
                "shifts of {} and {} followed by {} simplify to a {}, not a UnitMap",
                pair[0],
                pair[1],
                if opposite {
                    "the opposite shifts"
                } else {
                    "their inverses"
                },
                class_of(simp.as_ref())
            );
            check_same_within(
                map.as_ref(),
                simp.as_ref(),
                &input,
                4.0e-13,
                "shifts that cancel",
            );
        }
    }
}

/// testwinmap.c `check_matrix_swap`: a shift moved past a full MatrixMap is
/// the sum of the old shifts, each multiplied by a matrix element. Here the
/// two products that make up the first new shift cancel, but only if both
/// are rounded in the same way, which they are not if the compiler
/// contracts a multiply and an add. The ShiftMap in the result must have no
/// shift on that axis either way.
#[test]
fn a_shift_moved_past_a_matrixmap_leaves_no_rounding_shift() {
    let mut m1 = MatrixMap::new(array![[0.3, -0.3], [1.0, 1.0]]).unwrap();
    m1.invert();
    let wm = WinMap::from_corners(&[0.0, 0.0], &[1.0, 1.0], &[0.1, 0.1], &[1.1, 1.1]).unwrap();
    let m2 = MatrixMap::new(array![[1.5, 0.25], [-0.5, 2.0]]).unwrap();
    let inner = m1.then(Box::new(wm)).unwrap();
    let map = (Box::new(inner) as DynMapping).then(Box::new(m2)).unwrap();
    let simp = simplify(&map);

    let text = AnyObject::from_mapping(simp.as_ref())
        .expect("the simplified Mapping dumps")
        .to_native_string()
        .unwrap();
    assert!(
        !text.contains("Sft1"),
        "a shift moved past a MatrixMap leaves a shift on an axis where its terms cancel:\n{text}"
    );

    let pts = PointSet::from_rows([[0.0, 0.0], [1.0, 2.0], [-3.0, 5.0]]);
    let out1 = map.transform(&pts, true).unwrap();
    let out2 = simp.transform(&pts, true).unwrap();
    for i in 0..3 {
        let (p1, p2) = (out1.point(i), out2.point(i));
        assert!(
            (p2[0] - p1[0]).abs() <= 1.0e-13 && (p2[1] - p1[1]).abs() <= 1.0e-13,
            "shift moved past a MatrixMap: simplified Mapping gives ({:.17e},{:.17e}) at {:?}, \
             original ({:.17e},{:.17e})",
            p2[0],
            p2[1],
            pts.point(i),
            p1[0],
            p1[1]
        );
    }
}

/// testwinmap.c `check_exact_difference`: two shifts that are nearly equal
/// and opposite leave a difference that is exact. It is kept if it is four
/// or more units in the last place of the shifts, as each of these is: two
/// Julian Dates 161 microseconds apart, two Modified Julian Dates 2.5
/// microseconds apart, and two frequencies of 230 GHz that are 0.12 mHz
/// apart.
#[test]
fn the_exact_difference_of_large_shifts_is_kept() {
    let pairs = [
        [2460000.5, 2460000.499999998],
        [60000.0, 59999.99999999997],
        [2.3e11, 2.3e11 - 1.2e-4],
    ];
    for pair in &pairs {
        let want = pair[0] - pair[1];
        let sh = -pair[1];
        let map = ShiftMap::new([pair[0]])
            .unwrap()
            .then(Box::new(ShiftMap::new([sh]).unwrap()))
            .unwrap();
        let simp = simplify(&map);
        let out = simp.tran1(&[0.0], true).unwrap()[0];
        assert_eq!(
            out,
            want,
            "shifts of {:.17e} and {sh:.17e} simplify to a {} that maps 0 to {out:.17e}, not {want:.17e}",
            pair[0],
            class_of(simp.as_ref())
        );
    }
}

/// testwinmap.c `check_corners`: the corners of two windows that differ
/// only in scale give a shift that is zero but for rounding, so the WinMap
/// is a ZoomMap if the scale is the same on every axis. A window that is
/// shifted as well keeps its shift.
#[test]
fn corners_that_only_scale_give_a_zoommap() {
    let wm = WinMap::from_corners(&[0.1, 0.7], &[0.3, 1.9], &[0.3, 2.1], &[0.9, 5.7]).unwrap();
    let simp = simplify(&wm);
    assert!(
        simp.as_any().is::<ZoomMap>(),
        "a WinMap that scales both axes by 3 simplifies to a {}, not a ZoomMap",
        class_of(simp.as_ref())
    );

    let mut nbad = 0;
    for i in 1..40 {
        for j in 1..25 {
            let scale = 1.0 + 0.1 * f64::from(j);
            let a = 0.01 * f64::from(i);
            let b = a + 0.37 * f64::from(j);
            let wm = WinMap::from_corners(&[a], &[b], &[scale * a], &[scale * b]).unwrap();
            if !simplify(&wm).as_any().is::<ZoomMap>() {
                nbad += 1;
            }
        }
    }
    assert_eq!(
        nbad, 0,
        "{nbad} of 936 WinMaps that only scale an axis do not simplify to a ZoomMap"
    );

    // x -> 3*x + 1e-13, from the windows (0.1,0.3) and (0.3 + 1e-13, 0.9 +
    // 1e-13), has a shift that is far larger than the rounding error of the
    // corners, so it is kept.
    let wm = WinMap::from_corners(&[0.1], &[0.3], &[0.3 + 1.0e-13], &[0.9 + 1.0e-13]).unwrap();
    let simp = simplify(&wm);
    let out = simp.tran1(&[0.0], true).unwrap()[0];
    assert!(
        !simp.as_any().is::<ZoomMap>() && (out - 1.0e-13).abs() <= 1.0e-15,
        "a window shifted by 1e-13 gives a {} that maps 0 to {out:.17e}",
        class_of(simp.as_ref())
    );
}

/// testwinmap.c `check_small_terms`: terms that carry the units of an axis
/// are compared using a relative tolerance alone by each of the classes
/// that a WinMap is simplified to.
#[test]
fn small_terms_are_compared_relatively() {
    let scl = [1.0e-26, 3.0e-26];
    let pts = PointSet::from_rows([[50.0, 50.0]]);

    // x -> 1e-26*x, y -> 3e-26*y is not a ZoomMap, whether it is given as a
    // WinMap or as a diagonal MatrixMap.
    for pass in 0..2 {
        let simp = if pass == 1 {
            simplify(&MatrixMap::diagonal(2, 2, &scl).unwrap())
        } else {
            simplify(&WinMap::from_corners(&[0.0, 0.0], &[1.0, 1.0], &[0.0, 0.0], &scl).unwrap())
        };
        let out = simp.transform(&pts, true).unwrap();
        let (xout, yout) = (out.point(0)[0], out.point(0)[1]);
        assert!(
            !simp.as_any().is::<ZoomMap>()
                && (xout - 5.0e-25).abs() <= 1.0e-37
                && (yout - 1.5e-24).abs() <= 1.0e-36,
            "scales of 1e-26 and 3e-26 in a {} simplify to a {} that maps (50,50) to ({xout:.17e},{yout:.17e})",
            if pass == 1 { "MatrixMap" } else { "WinMap" },
            class_of(simp.as_ref())
        );
    }

    assert!(
        !ZoomMap::new(1, scl[0])
            .unwrap()
            .equal(&ZoomMap::new(1, scl[1]).unwrap()),
        "ZoomMaps with factors 1e-26 and 3e-26 are equal"
    );
    assert!(
        !ShiftMap::new([1.5e-14])
            .unwrap()
            .equal(&ShiftMap::new([2.5e-14]).unwrap()),
        "ShiftMaps with shifts 1.5e-14 and 2.5e-14 are equal"
    );
    assert!(
        !MatrixMap::diagonal(1, 1, &scl[..1])
            .unwrap()
            .equal(&MatrixMap::diagonal(1, 1, &scl[1..]).unwrap()),
        "MatrixMaps with elements 1e-26 and 3e-26 are equal"
    );

    // Two matrices are still equal if they differ by an amount that is
    // negligible beside the other elements in the same row and column,
    // whatever the size of the elements.
    let full1 = MatrixMap::new(array![[1.0, 1.0e-7], [0.0, 1.0]]).unwrap();
    let full2 = MatrixMap::new(array![[1.0, 1.000005e-7], [0.0, 1.0]]).unwrap();
    assert!(
        full1.equal(&full2),
        "matrices of order one that differ by 5e-13 are not equal"
    );
    let tiny1 = MatrixMap::new(array![[1.0e-26, 1.0e-33], [0.0, 1.0e-26]]).unwrap();
    let tiny2 = MatrixMap::new(array![[1.0e-26, 1.000005e-33], [0.0, 1.0e-26]]).unwrap();
    let tiny3 = MatrixMap::new(array![[1.0e-26, 3.0e-33], [0.0, 1.0e-26]]).unwrap();
    assert!(
        tiny1.equal(&tiny2),
        "matrices of order 1e-26 that differ by 5e-39 are not equal"
    );
    assert!(
        !tiny1.equal(&tiny3),
        "matrices of order 1e-26 that differ by 2e-33 are equal"
    );
}
