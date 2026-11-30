// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Tests for the `equal` method on Mapping and Frame types.
//!
//! Covers identity equality, value equality, inequality on field
//! differences, invert-aware comparisons, cross-type rejection,
//! recursive compound equality, float tolerance, and BAD_VALUE
//! handling.

use crate::common::native_dump;
use ndarray::array;

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::frames::{
    BasicFrameBuilder, CmpFrame, Frame, FrameRef, FrameSet, SkyFrame, SkyRefIs, SkySystem,
};
use starlink_ast::mappings::{
    ChebyMap, CmpMap, Composition, LutMap, Mapping, MatrixMap, PermMap, PolyMap, PolyTerm,
    ShiftMap, SlaCvtType, SlaMap, SphMap, UnitMap, WcsMap, WcsProjection, WinMap, ZoomMap,
};

// =========================================================================
// ast_equal tolerance behavior (via ZoomMap as a vehicle)
// =========================================================================

#[test]
fn float_tolerance_within() {
    // Two ZoomMaps whose factors differ by less than the AST tolerance
    // should be equal.
    let a = ZoomMap::new(2, 1.0).unwrap();
    let b = ZoomMap::new(2, 1.0 + 1.0e-14).unwrap();
    assert!(a.equal(&b));
}

#[test]
fn float_tolerance_outside() {
    // Factors that differ by more than tolerance should be unequal.
    let a = ZoomMap::new(2, 1.0).unwrap();
    let b = ZoomMap::new(2, 1.1).unwrap();
    assert!(!a.equal(&b));
}

#[test]
fn bad_value_comparison() {
    // Two PermMaps with BAD_VALUE constants should be equal.
    let a = PermMap::new(&[-1], &[-1], &[BAD_VALUE]).unwrap();
    let b = PermMap::new(&[-1], &[-1], &[BAD_VALUE]).unwrap();
    assert!(a.equal(&b));
}

#[test]
fn bad_vs_non_bad_same_index_is_not_equal() {
    // Both PermMaps reference the SAME constant slot (index -1). Upstream
    // 0fbd9cc3 compares the referenced constant values whenever both
    // entries are negative, so BAD_VALUE vs 42.0 compare UNEQUAL even with
    // a matching index. Oracle-verified: astEqual == 0.
    let a = PermMap::new(&[-1], &[-1], &[BAD_VALUE]).unwrap();
    let b = PermMap::new(&[-1], &[-1], &[42.0]).unwrap();
    assert!(!a.equal(&b));
}

#[test]
fn bad_vs_non_bad_different_index_is_not_equal() {
    // When the inputs reference *different* constant slots, C does compare
    // the referenced values: BAD_VALUE vs 42.0 are unequal. Slot 0 holds
    // the referenced constant in each (inperm -1 vs -2).
    let a = PermMap::new(&[-1], &[-1], &[BAD_VALUE, 0.0]).unwrap();
    let b = PermMap::new(&[-2], &[-2], &[0.0, 42.0]).unwrap();
    assert!(!a.equal(&b));
}

// =========================================================================
// UnitMap
// =========================================================================

#[test]
fn unitmap_identity() {
    let a = UnitMap::new(3).unwrap();
    assert!(a.equal(&a));
}

#[test]
fn unitmap_same_ncoord() {
    let a = UnitMap::new(3).unwrap();
    let b = UnitMap::new(3).unwrap();
    assert!(a.equal(&b));
}

#[test]
fn unitmap_different_ncoord() {
    let a = UnitMap::new(3).unwrap();
    let b = UnitMap::new(2).unwrap();
    assert!(!a.equal(&b));
}

// =========================================================================
// ZoomMap
// =========================================================================

#[test]
fn zoommap_identity() {
    let a = ZoomMap::new(2, 3.5).unwrap();
    assert!(a.equal(&a));
}

#[test]
fn zoommap_same_values() {
    let a = ZoomMap::new(2, 3.5).unwrap();
    let b = ZoomMap::new(2, 3.5).unwrap();
    assert!(a.equal(&b));
}

#[test]
fn zoommap_different_factor() {
    let a = ZoomMap::new(2, 3.5).unwrap();
    let b = ZoomMap::new(2, 4.0).unwrap();
    assert!(!a.equal(&b));
}

#[test]
fn zoommap_different_ncoord() {
    let a = ZoomMap::new(2, 3.5).unwrap();
    let b = ZoomMap::new(3, 3.5).unwrap();
    assert!(!a.equal(&b));
}

#[test]
fn zoommap_invert_aware() {
    // ZoomMap(2) inverted should equal ZoomMap(0.5) non-inverted.
    let mut a = ZoomMap::new(2, 2.0).unwrap();
    a.invert();
    let b = ZoomMap::new(2, 0.5).unwrap();
    assert!(a.equal(&b));
}

#[test]
fn zoommap_invert_aware_mismatch() {
    // ZoomMap(3) inverted should NOT equal ZoomMap(0.5) non-inverted.
    let mut a = ZoomMap::new(2, 3.0).unwrap();
    a.invert();
    let b = ZoomMap::new(2, 0.5).unwrap();
    assert!(!a.equal(&b));
}

// =========================================================================
// ShiftMap
// =========================================================================

#[test]
fn shiftmap_identity() {
    let a = ShiftMap::new(vec![1.0, 2.0, 3.0]).unwrap();
    assert!(a.equal(&a));
}

#[test]
fn shiftmap_same_values() {
    let a = ShiftMap::new(vec![1.0, 2.0]).unwrap();
    let b = ShiftMap::new(vec![1.0, 2.0]).unwrap();
    assert!(a.equal(&b));
}

#[test]
fn shiftmap_different_shifts() {
    let a = ShiftMap::new(vec![1.0, 2.0]).unwrap();
    let b = ShiftMap::new(vec![1.0, 3.0]).unwrap();
    assert!(!a.equal(&b));
}

#[test]
fn shiftmap_different_length() {
    let a = ShiftMap::new(vec![1.0, 2.0]).unwrap();
    let b = ShiftMap::new(vec![1.0, 2.0, 3.0]).unwrap();
    assert!(!a.equal(&b));
}

#[test]
fn shiftmap_invert_aware() {
    // ShiftMap([1, 2]) inverted should equal ShiftMap([-1, -2]) non-inverted.
    let mut a = ShiftMap::new(vec![1.0, 2.0]).unwrap();
    a.invert();
    let b = ShiftMap::new(vec![-1.0, -2.0]).unwrap();
    assert!(a.equal(&b));
}

#[test]
fn shiftmap_invert_aware_mismatch() {
    let mut a = ShiftMap::new(vec![1.0, 2.0]).unwrap();
    a.invert();
    let b = ShiftMap::new(vec![1.0, 2.0]).unwrap();
    assert!(!a.equal(&b));
}

// =========================================================================
// MatrixMap
// =========================================================================

#[test]
fn matrixmap_same() {
    let m = array![[2.0_f64, 0.0], [0.0, 3.0]];
    let a = MatrixMap::new(m.clone()).unwrap();
    let b = MatrixMap::new(m).unwrap();
    assert!(a.equal(&b));
}

#[test]
fn matrixmap_different_element() {
    let a = MatrixMap::new(array![[2.0_f64, 0.0], [0.0, 3.0]]).unwrap();
    let b = MatrixMap::new(array![[2.0_f64, 0.0], [0.0, 4.0]]).unwrap();
    assert!(!a.equal(&b));
}

#[test]
fn matrixmap_inverted_not_equal() {
    let mut a = MatrixMap::new(array![[2.0_f64, 0.0], [0.0, 3.0]]).unwrap();
    let b = MatrixMap::new(array![[2.0_f64, 0.0], [0.0, 3.0]]).unwrap();
    a.invert();
    assert!(!a.equal(&b));
}

// =========================================================================
// PermMap
// =========================================================================

#[test]
fn permmap_same() {
    let a = PermMap::new(&[1, 2], &[2, 1], &[]).unwrap();
    let b = PermMap::new(&[1, 2], &[2, 1], &[]).unwrap();
    assert!(a.equal(&b));
}

#[test]
fn permmap_different_perm() {
    let a = PermMap::new(&[1, 2], &[2, 1], &[]).unwrap();
    let b = PermMap::new(&[1, 2], &[1, 2], &[]).unwrap();
    assert!(!a.equal(&b));
}

#[test]
fn permmap_equal_cross_inversion() {
    // A symmetric swap PermMap: inperm=[2,1], outperm=[2,1].
    // Its inverse is itself (swap is self-inverse).
    let pm1 = PermMap::new(&[2, 1], &[2, 1], &[]).unwrap();
    let mut pm2 = PermMap::new(&[2, 1], &[2, 1], &[]).unwrap();
    pm2.invert();
    // Inverted swap is still a swap — should be equal
    // because effective outperm (was inperm=[2,1]) equals pm1's outperm=[2,1]
    assert!(pm1.equal(&pm2));

    // Asymmetric case: outperm=[3,1,2], inperm=[2,3,1]
    // Inverting swaps: effective outperm becomes [2,3,1]
    let pm3 = PermMap::new(&[2, 3, 1], &[3, 1, 2], &[]).unwrap();
    let mut pm3_inv = pm3.clone();
    pm3_inv.invert();
    // pm3_inv has effective outperm=[2,3,1], inperm=[3,1,2]
    // Compare with a fresh PermMap constructed with those arrays directly
    let pm4 = PermMap::new(&[3, 1, 2], &[2, 3, 1], &[]).unwrap();
    assert!(pm3_inv.equal(&pm4));
}

// =========================================================================
// WinMap
// =========================================================================

#[test]
fn winmap_same() {
    let a = WinMap::new(&[1.0, 2.0], &[3.0, 4.0]).unwrap();
    let b = WinMap::new(&[1.0, 2.0], &[3.0, 4.0]).unwrap();
    assert!(a.equal(&b));
}

#[test]
fn winmap_different_scale() {
    let a = WinMap::new(&[1.0, 2.0], &[3.0, 4.0]).unwrap();
    let b = WinMap::new(&[1.0, 2.0], &[3.0, 5.0]).unwrap();
    assert!(!a.equal(&b));
}

#[test]
fn winmap_inverted_not_equal() {
    let mut a = WinMap::new(&[1.0, 2.0], &[3.0, 4.0]).unwrap();
    let b = WinMap::new(&[1.0, 2.0], &[3.0, 4.0]).unwrap();
    a.invert();
    assert!(!a.equal(&b));
}

#[test]
fn winmap_equal_cross_inversion() {
    // Forward: out = 2 + 3*x. Inverse: out = (x-2)/3 = -2/3 + (1/3)*x.
    let wm1 = WinMap::new(&[2.0], &[3.0]).unwrap();
    let mut wm1_inv = wm1.clone();
    wm1_inv.invert();

    // Construct the inverse explicitly.
    let wm2 = WinMap::new(&[-2.0 / 3.0], &[1.0 / 3.0]).unwrap();

    // wm1 inverted should equal wm2 non-inverted.
    assert!(wm1_inv.equal(&wm2));
}

// =========================================================================
// CmpMap (recursive)
// =========================================================================

#[test]
fn cmpmap_series_same() {
    let a = CmpMap::new(
        Box::new(ZoomMap::new(2, 3.0).unwrap()),
        Box::new(ShiftMap::new(vec![1.0, 2.0]).unwrap()),
        Composition::Series,
    )
    .unwrap();
    let b = CmpMap::new(
        Box::new(ZoomMap::new(2, 3.0).unwrap()),
        Box::new(ShiftMap::new(vec![1.0, 2.0]).unwrap()),
        Composition::Series,
    )
    .unwrap();
    assert!(a.equal(&b));
}

#[test]
fn cmpmap_different_component() {
    let a = CmpMap::new(
        Box::new(ZoomMap::new(2, 3.0).unwrap()),
        Box::new(ShiftMap::new(vec![1.0, 2.0]).unwrap()),
        Composition::Series,
    )
    .unwrap();
    let b = CmpMap::new(
        Box::new(ZoomMap::new(2, 4.0).unwrap()),
        Box::new(ShiftMap::new(vec![1.0, 2.0]).unwrap()),
        Composition::Series,
    )
    .unwrap();
    assert!(!a.equal(&b));
}

#[test]
fn cmpmap_different_kind() {
    let a = CmpMap::new(
        Box::new(UnitMap::new(2).unwrap()),
        Box::new(UnitMap::new(2).unwrap()),
        Composition::Series,
    )
    .unwrap();
    let b = CmpMap::new(
        Box::new(UnitMap::new(2).unwrap()),
        Box::new(UnitMap::new(2).unwrap()),
        Composition::Parallel,
    )
    .unwrap();
    assert!(!a.equal(&b));
}

// =========================================================================
// PolyMap
// =========================================================================

#[test]
fn polymap_same() {
    let terms = vec![
        PolyTerm {
            coeff: 2.0,
            powers: vec![1, 0],
            out_axis: 1,
        },
        PolyTerm {
            coeff: 3.0,
            powers: vec![0, 1],
            out_axis: 2,
        },
    ];
    let a = PolyMap::new(2, 2, &terms, None).unwrap();
    let b = PolyMap::new(2, 2, &terms, None).unwrap();
    assert!(a.equal(&b));
}

#[test]
fn polymap_different_coeff() {
    let terms_a = vec![PolyTerm {
        coeff: 2.0,
        powers: vec![1],
        out_axis: 1,
    }];
    let terms_b = vec![PolyTerm {
        coeff: 3.0,
        powers: vec![1],
        out_axis: 1,
    }];
    let a = PolyMap::new(1, 1, &terms_a, None).unwrap();
    let b = PolyMap::new(1, 1, &terms_b, None).unwrap();
    assert!(!a.equal(&b));
}

// =========================================================================
// ChebyMap
// =========================================================================

#[test]
fn chebymap_same() {
    let terms = vec![PolyTerm {
        coeff: 1.0,
        powers: vec![1],
        out_axis: 1,
    }];
    let a = ChebyMap::new(1, 1, &terms, None, &[-1.0], &[1.0], None, None).unwrap();
    let b = ChebyMap::new(1, 1, &terms, None, &[-1.0], &[1.0], None, None).unwrap();
    assert!(a.equal(&b));
}

#[test]
fn chebymap_different_bounds() {
    let terms = vec![PolyTerm {
        coeff: 1.0,
        powers: vec![1],
        out_axis: 1,
    }];
    let a = ChebyMap::new(1, 1, &terms, None, &[-1.0], &[1.0], None, None).unwrap();
    let b = ChebyMap::new(1, 1, &terms, None, &[-2.0], &[2.0], None, None).unwrap();
    assert!(!a.equal(&b));
}

// =========================================================================
// LutMap
// =========================================================================

#[test]
fn lutmap_same() {
    let a = LutMap::new(&[0.0, 1.0, 4.0, 9.0], 0.0, 1.0).unwrap();
    let b = LutMap::new(&[0.0, 1.0, 4.0, 9.0], 0.0, 1.0).unwrap();
    assert!(a.equal(&b));
}

#[test]
fn lutmap_different_values() {
    let a = LutMap::new(&[0.0, 1.0, 4.0, 9.0], 0.0, 1.0).unwrap();
    let b = LutMap::new(&[0.0, 1.0, 4.0, 16.0], 0.0, 1.0).unwrap();
    assert!(!a.equal(&b));
}

#[test]
fn lutmap_different_start() {
    let a = LutMap::new(&[0.0, 1.0], 0.0, 1.0).unwrap();
    let b = LutMap::new(&[0.0, 1.0], 1.0, 1.0).unwrap();
    assert!(!a.equal(&b));
}

// =========================================================================
// WcsMap
// =========================================================================

#[test]
fn wcsmap_same() {
    let a = WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap();
    let b = WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap();
    assert!(a.equal(&b));
}

#[test]
fn wcsmap_different_proj() {
    let a = WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap();
    let b = WcsMap::new(2, WcsProjection::Sin, 1, 2).unwrap();
    assert!(!a.equal(&b));
}

#[test]
fn wcsmap_different_axes() {
    let a = WcsMap::new(3, WcsProjection::Tan, 1, 2).unwrap();
    let b = WcsMap::new(3, WcsProjection::Tan, 1, 3).unwrap();
    assert!(!a.equal(&b));
}

// =========================================================================
// SlaMap
// =========================================================================

#[test]
fn slamap_same() {
    let mut a = SlaMap::new();
    a.add(SlaCvtType::Eqgal, &[]).unwrap();
    let mut b = SlaMap::new();
    b.add(SlaCvtType::Eqgal, &[]).unwrap();
    assert!(a.equal(&b));
}

#[test]
fn slamap_different_type() {
    let mut a = SlaMap::new();
    a.add(SlaCvtType::Eqgal, &[]).unwrap();
    let mut b = SlaMap::new();
    b.add(SlaCvtType::Galeq, &[]).unwrap();
    assert!(!a.equal(&b));
}

#[test]
fn slamap_different_args() {
    let mut a = SlaMap::new();
    a.add(SlaCvtType::Prec, &[50000.0, 51000.0]).unwrap();
    let mut b = SlaMap::new();
    b.add(SlaCvtType::Prec, &[50000.0, 52000.0]).unwrap();
    assert!(!a.equal(&b));
}

// =========================================================================
// SphMap
// =========================================================================

#[test]
fn sphmap_same() {
    let a = SphMap::new();
    let b = SphMap::new();
    assert!(a.equal(&b));
}

#[test]
fn sphmap_different_polar_long() {
    let mut a = SphMap::new();
    a.set_polar_long(1.5);
    let b = SphMap::new();
    assert!(!a.equal(&b));
}

#[test]
fn sphmap_different_unit_radius() {
    let mut a = SphMap::new();
    a.set_unit_radius(true);
    let b = SphMap::new();
    assert!(!a.equal(&b));
}

#[test]
fn sphmap_inverted() {
    let mut a = SphMap::new();
    a.invert();
    let b = SphMap::new();
    assert!(!a.equal(&b));
}

#[test]
fn cmpmap_equal_different_tree_structure() {
    // (A ; (B ; C)) vs ((A ; B) ; C) — same effective pipeline.
    let a = ShiftMap::new(vec![1.0, 2.0]).unwrap();
    let b = ZoomMap::new(2, 3.0).unwrap();
    let c = ShiftMap::new(vec![4.0, 5.0]).unwrap();

    // Tree 1: A ; (B ; C)
    let bc = CmpMap::new(
        Box::new(b.clone()),
        Box::new(c.clone()),
        Composition::Series,
    )
    .unwrap();
    let abc_1 = CmpMap::new(Box::new(a.clone()), Box::new(bc), Composition::Series).unwrap();

    // Tree 2: (A ; B) ; C
    let ab = CmpMap::new(
        Box::new(a.clone()),
        Box::new(b.clone()),
        Composition::Series,
    )
    .unwrap();
    let abc_2 = CmpMap::new(Box::new(ab), Box::new(c.clone()), Composition::Series).unwrap();

    assert!(abc_1.equal(&abc_2));
}

// =========================================================================
// Cross-type rejection
// =========================================================================

#[test]
fn cross_type_zoom_vs_shift() {
    let a = ZoomMap::new(2, 1.0).unwrap();
    let b = ShiftMap::new(vec![0.0, 0.0]).unwrap();
    assert!(!a.equal(&b));
}

#[test]
fn cross_type_unit_vs_zoom() {
    let a = UnitMap::new(2).unwrap();
    let b = ZoomMap::new(2, 1.0).unwrap();
    assert!(!a.equal(&b));
}

#[test]
fn cross_type_winmap_vs_shiftmap() {
    let a = WinMap::new(&[0.0], &[1.0]).unwrap();
    let b = ShiftMap::new(vec![0.0]).unwrap();
    assert!(!a.equal(&b));
}

// =========================================================================
// BasicFrame
// =========================================================================

#[test]
fn basicframe_same() {
    let a = BasicFrameBuilder::new(2)
        .title("test")
        .domain("PIXEL")
        .build()
        .unwrap();
    let b = BasicFrameBuilder::new(2)
        .title("test")
        .domain("PIXEL")
        .build()
        .unwrap();
    assert!(a.equal(&b));
}

#[test]
fn basicframe_different_naxes() {
    let a = BasicFrameBuilder::new(2).build().unwrap();
    let b = BasicFrameBuilder::new(3).build().unwrap();
    assert!(!a.equal(&b));
}

#[test]
fn basicframe_different_title_is_equal() {
    // Title is descriptive only: C Frame equality (frame.c Equal) is
    // conversion-based and ignores it.
    let a = BasicFrameBuilder::new(2).title("A").build().unwrap();
    let b = BasicFrameBuilder::new(2).title("B").build().unwrap();
    assert!(a.equal(&b));
}

#[test]
fn basicframe_different_domain() {
    let a = BasicFrameBuilder::new(2).domain("X").build().unwrap();
    let b = BasicFrameBuilder::new(2).domain("Y").build().unwrap();
    assert!(!a.equal(&b));
}

#[test]
fn basicframe_different_epoch_is_equal() {
    // C Frame equality is conversion-based (frame.c:3549). A plain Frame
    // has no Epoch-dependent coordinate transform, so two Frames differing
    // only in Epoch convert via a UnitMap and compare EQUAL. Oracle-
    // verified: astEqual(Frame Epoch=MJD50000, Frame Epoch=MJD51000) == 1.
    let a = BasicFrameBuilder::new(2)
        .epoch_mjd(50000.0)
        .build()
        .unwrap();
    let b = BasicFrameBuilder::new(2)
        .epoch_mjd(51000.0)
        .build()
        .unwrap();
    assert!(a.equal(&b));
}

#[test]
fn basicframe_epoch_set_vs_unset_is_equal() {
    // Same reasoning: Epoch does not affect a plain Frame's conversion, so
    // a set Epoch equals an unset one. Oracle-verified.
    let a = BasicFrameBuilder::new(2)
        .epoch_mjd(50000.0)
        .build()
        .unwrap();
    let b = BasicFrameBuilder::new(2).build().unwrap();
    assert!(a.equal(&b));
}

#[test]
fn basicframe_different_labels_is_equal() {
    // Labels are descriptive only: C Frame equality ignores them.
    let a = BasicFrameBuilder::new(2).label(1, "X").build().unwrap();
    let b = BasicFrameBuilder::new(2).label(1, "Y").build().unwrap();
    assert!(a.equal(&b));
}

// =========================================================================
// CmpFrame
// =========================================================================

#[test]
fn cmpframe_same() {
    let a = CmpFrame::new(
        Box::new(BasicFrameBuilder::new(1).build().unwrap()),
        Box::new(BasicFrameBuilder::new(1).build().unwrap()),
    )
    .unwrap();
    let b = CmpFrame::new(
        Box::new(BasicFrameBuilder::new(1).build().unwrap()),
        Box::new(BasicFrameBuilder::new(1).build().unwrap()),
    )
    .unwrap();
    assert!(Frame::equal(&a, &b));
}

#[test]
fn cmpframe_different_child() {
    // The differing attribute must be one that affects equality
    // (Domain); cosmetic differences like Title are ignored per C.
    let a = CmpFrame::new(
        Box::new(BasicFrameBuilder::new(1).domain("A").build().unwrap()),
        Box::new(BasicFrameBuilder::new(1).build().unwrap()),
    )
    .unwrap();
    let b = CmpFrame::new(
        Box::new(BasicFrameBuilder::new(1).domain("B").build().unwrap()),
        Box::new(BasicFrameBuilder::new(1).build().unwrap()),
    )
    .unwrap();
    assert!(!Frame::equal(&a, &b));
}

// =========================================================================
// SkyFrame
// =========================================================================

#[test]
fn skyframe_same() {
    let a = SkyFrame::new(SkySystem::Fk5);
    let b = SkyFrame::new(SkySystem::Fk5);
    assert!(a.equal(&b));
}

#[test]
fn skyframe_different_system() {
    let a = SkyFrame::new(SkySystem::Fk5);
    let b = SkyFrame::new(SkySystem::Galactic);
    assert!(!a.equal(&b));
}

#[test]
fn skyframe_different_equinox() {
    let mut a = SkyFrame::new(SkySystem::Fk5);
    a.set_equinox_mjd(50000.0);
    let mut b = SkyFrame::new(SkySystem::Fk5);
    b.set_equinox_mjd(51000.0);
    assert!(!a.equal(&b));
}

#[test]
fn skyframe_equinox_set_vs_unset_default_is_equal() {
    // 51544.5 (J2000.0) is the default FK5 Equinox, so explicitly setting
    // it equals leaving it unset: the conversion is a UnitMap. Oracle-
    // verified. (Contrast skyframe_different_equinox above, where the two
    // Equinox values genuinely differ and the frames are unequal.)
    let mut a = SkyFrame::new(SkySystem::Fk5);
    a.set_equinox_mjd(51544.5);
    let b = SkyFrame::new(SkySystem::Fk5);
    assert!(a.equal(&b));
}

#[test]
fn skyframe_different_epoch() {
    let mut a = SkyFrame::new(SkySystem::Fk5);
    a.set_epoch_mjd(50000.0);
    let mut b = SkyFrame::new(SkySystem::Fk5);
    b.set_epoch_mjd(51000.0);
    assert!(!a.equal(&b));
}

#[test]
fn skyframe_sky_ref_is_origin_without_sky_ref_is_equal() {
    // C uses an offset coordinate system only when SkyRefIs != Ignored AND
    // SkyRef has been set (skyframe.c:7722-7724 SkyOffsetMap). Setting only
    // SkyRefIs=Origin, with SkyRef left at its (0,0) default, produces an
    // identity conversion, so the frame equals a plain SkyFrame. Oracle-
    // verified.
    let mut a = SkyFrame::new(SkySystem::Fk5);
    a.set_sky_ref_is(SkyRefIs::Origin);
    let b = SkyFrame::new(SkySystem::Fk5);
    assert!(a.equal(&b));
}

#[test]
fn skyframe_offset_origin_with_sky_ref_is_not_equal() {
    // A genuine offset system: SkyRefIs=Origin AND a non-default SkyRef.
    // The conversion to a plain SkyFrame is a real rotation, not a UnitMap,
    // so the frames are unequal. Oracle-verified
    // (astEqual == 0 for SkyRefIs=Origin + SkyRef=(1,0.5) vs plain).
    let mut a = SkyFrame::new(SkySystem::Fk5);
    a.set_sky_ref_is(SkyRefIs::Origin);
    a.set_sky_ref_lon_lat(1.0, 0.5);
    let b = SkyFrame::new(SkySystem::Fk5);
    assert!(!a.equal(&b));
}

#[test]
fn skyframe_sky_ref_without_sky_ref_is_is_equal() {
    // SkyRef set but SkyRefIs left at its default (Ignored): C ignores the
    // SkyRef entirely, so the conversion is a UnitMap and the frames are
    // equal. Oracle-verified.
    let mut a = SkyFrame::new(SkySystem::Fk5);
    a.set_sky_ref_lon_lat(1.0, 0.5);
    let b = SkyFrame::new(SkySystem::Fk5);
    assert!(a.equal(&b));
}

#[test]
fn skyframe_different_neglon_is_equal() {
    // NegLon only controls how longitude is *formatted* for display; it
    // does not change the coordinate conversion, so two SkyFrames differing
    // only in NegLon compare equal. Oracle-verified.
    let mut a = SkyFrame::new(SkySystem::Fk5);
    a.set_neg_lon(true);
    let b = SkyFrame::new(SkySystem::Fk5);
    assert!(a.equal(&b));
}

#[test]
fn skyframe_different_title_is_equal() {
    // Title is descriptive only: C Frame equality ignores it.
    let mut a = SkyFrame::new(SkySystem::Fk5);
    a.set_title("A");
    let mut b = SkyFrame::new(SkySystem::Fk5);
    b.set_title("B");
    assert!(a.equal(&b));
}

// =========================================================================
// Cross-type frame rejection
// =========================================================================

#[test]
fn cross_type_skyframe_vs_basicframe() {
    let a = SkyFrame::new(SkySystem::Fk5);
    let b = BasicFrameBuilder::new(2).build().unwrap();
    assert!(!a.equal(&b));
}

#[test]
fn cross_type_basicframe_vs_skyframe() {
    let a = BasicFrameBuilder::new(2).build().unwrap();
    let b = SkyFrame::new(SkySystem::Fk5);
    assert!(!a.equal(&b));
}

// =========================================================================
// FrameSet equality (both as Frame and as Mapping)
// =========================================================================

#[test]
fn frameset_same() {
    let mut a = FrameSet::new(Box::new(BasicFrameBuilder::new(2).build().unwrap()));
    a.add_frame(
        FrameRef::Base,
        Box::new(ZoomMap::new(2, 2.0).unwrap()),
        Box::new(BasicFrameBuilder::new(2).title("current").build().unwrap()),
    )
    .unwrap();

    let mut b = FrameSet::new(Box::new(BasicFrameBuilder::new(2).build().unwrap()));
    b.add_frame(
        FrameRef::Base,
        Box::new(ZoomMap::new(2, 2.0).unwrap()),
        Box::new(BasicFrameBuilder::new(2).title("current").build().unwrap()),
    )
    .unwrap();

    // Test as Frame.
    assert!(Frame::equal(&a, &b));
    // Test as Mapping.
    assert!(Mapping::equal(&a, &b));
}

#[test]
fn frameset_different_mapping() {
    let mut a = FrameSet::new(Box::new(BasicFrameBuilder::new(2).build().unwrap()));
    a.add_frame(
        FrameRef::Base,
        Box::new(ZoomMap::new(2, 2.0).unwrap()),
        Box::new(BasicFrameBuilder::new(2).build().unwrap()),
    )
    .unwrap();

    let mut b = FrameSet::new(Box::new(BasicFrameBuilder::new(2).build().unwrap()));
    b.add_frame(
        FrameRef::Base,
        Box::new(ZoomMap::new(2, 3.0).unwrap()),
        Box::new(BasicFrameBuilder::new(2).build().unwrap()),
    )
    .unwrap();

    assert!(!Frame::equal(&a, &b));
}

// =========================================================================
// Serialization round-trip preserves equality
// =========================================================================

#[test]
#[allow(clippy::approx_constant)] // 3.14159 is opaque test zoom factor
fn serialise_round_trip_zoommap() {
    let original = ZoomMap::new(2, 3.14159).unwrap();
    let native = native_dump(&starlink_ast::AnyObject::ZoomMap(original.clone())).unwrap();
    let parsed = starlink_ast::from_native_string(&native).unwrap();
    if let starlink_ast::AnyObject::ZoomMap(ref restored) = parsed {
        assert!(original.equal(restored));
    } else {
        panic!("expected ZoomMap from round-trip");
    }
}

#[test]
fn serialise_round_trip_shiftmap() {
    let original = ShiftMap::new(vec![1.5, -2.7, 0.001]).unwrap();
    let native = native_dump(&starlink_ast::AnyObject::ShiftMap(original.clone())).unwrap();
    let parsed = starlink_ast::from_native_string(&native).unwrap();
    if let starlink_ast::AnyObject::ShiftMap(ref restored) = parsed {
        assert!(original.equal(restored));
    } else {
        panic!("expected ShiftMap from round-trip");
    }
}

#[test]
fn serialise_round_trip_skyframe() {
    let mut original = SkyFrame::new(SkySystem::Fk5);
    original.set_epoch_mjd(52000.0);
    original.set_equinox_mjd(51544.5);
    original.set_neg_lon(true);
    original.set_title("Test Sky");

    let native = native_dump(&starlink_ast::AnyObject::SkyFrame(original.clone())).unwrap();
    let parsed = starlink_ast::from_native_string(&native).unwrap();
    if let starlink_ast::AnyObject::SkyFrame(ref restored) = parsed {
        assert!(original.equal(restored));
    } else {
        panic!("expected SkyFrame from round-trip");
    }
}

// =========================================================================
// MatrixMap equality with inversion / storage normalization
// =========================================================================

#[test]
fn matrixmap_equal_cross_inversion() {
    // A MatrixMap storing the inverse matrix (non-inverted)
    // should equal the original matrix with invert flag set.
    let m = array![[1.0, 2.0], [3.0, 4.0]];
    let mut mm_inv = MatrixMap::new(m.clone()).unwrap();
    mm_inv.invert(); // Now uses the inverse matrix as its forward transform

    // Compute what the inverse matrix is: for [[1,2],[3,4]], inv = [[-2,1],[1.5,-0.5]]
    let m_inv = array![[-2.0, 1.0], [1.5, -0.5]];
    let mm_direct = MatrixMap::new(m_inv).unwrap();

    // Both compute the same effective forward transform => equal
    assert!(mm_inv.equal(&mm_direct));

    // But a non-inverted [[1,2],[3,4]] is NOT equal to inverted [[1,2],[3,4]]
    // (they do different things)
    let mm_fwd = MatrixMap::new(m).unwrap();
    assert!(!mm_fwd.equal(&mm_inv));
}

/// Two Mappings holding the same infinite value are equal, as in C, where
/// `astEQUAL` finds identical values equal whatever their size.
#[test]
fn shiftmap_with_an_infinite_shift_equals_itself() {
    let a = ShiftMap::new(vec![f64::INFINITY]).unwrap();
    assert!(a.equal(&a.clone()));
}

#[test]
fn winmap_with_an_infinite_scale_equals_itself() {
    let a = WinMap::from_corners(&[0.0], &[1.0], &[0.0], &[f64::INFINITY]).unwrap();
    assert!(a.equal(&a.clone()));
}
