// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Tests for PermMap.
//!
//! Ancestor: behavior derived from the C AST PermMap documentation.

use crate::common::native_dump;
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::mappings::{CmpMap, Composition, Mapping, PermMap, UnitMap};

/// Swap axes: outperm=[2,1] maps (x,y) → (y,x).
#[test]
fn perm_map_swap_axes_forward() {
    // nin=2 (inperm length), nout=2 (outperm length)
    let pm = PermMap::new(&[2, 1], &[2, 1], &[]).unwrap();
    assert_eq!(pm.nin(), 2);
    assert_eq!(pm.nout(), 2);
    let pts = PointSet::from_rows([[3.0, 7.0]]);
    let out = pm.transform(&pts, true).unwrap();
    assert_eq!(out.point(0), &[7.0, 3.0]);
}

/// Constant axis: outperm=[1, -1] maps x → (x, constant[0]).
#[test]
fn perm_map_constant_axis() {
    let pm = PermMap::new(&[1], &[1, -1], &[42.0]).unwrap();
    assert_eq!(pm.nin(), 1);
    assert_eq!(pm.nout(), 2);
    let pts = PointSet::from_rows([[5.0]]);
    let out = pm.transform(&pts, true).unwrap();
    assert_eq!(out.point(0)[0], 5.0);
    assert_eq!(out.point(0)[1], 42.0);
}

/// Inverse transform uses inperm.
#[test]
fn perm_map_inverse_uses_inperm() {
    // outperm=[2,1] swaps, inperm=[2,1] also swaps (self-inverse).
    let pm = PermMap::new(&[2, 1], &[2, 1], &[]).unwrap();
    let pts = PointSet::from_rows([[10.0, 20.0]]);
    let out = pm.transform(&pts, false).unwrap();
    assert_eq!(out.point(0), &[20.0, 10.0]);
}

/// Zero perm entry → BAD_VALUE in that output slot.
#[test]
fn perm_map_zero_entry_is_bad() {
    let pm = PermMap::new(&[1], &[1, 0], &[]).unwrap();
    let pts = PointSet::from_rows([[5.0]]);
    let out = pm.transform(&pts, true).unwrap();
    assert_eq!(out.point(0)[0], 5.0);
    assert_eq!(out.point(0)[1], BAD_VALUE);
}

/// BAD_VALUE in an input coord → only output axes that select it are BAD.
#[test]
fn perm_map_bad_value_propagation() {
    // outperm=[2,1]: out[0]=in[1], out[1]=in[0]
    let pm = PermMap::new(&[2, 1], &[2, 1], &[]).unwrap();
    let pts = PointSet::from_rows([[BAD_VALUE, 7.0]]);
    let out = pm.transform(&pts, true).unwrap();
    // out[0] = in[1] = 7.0 (unaffected by BAD in in[0])
    assert_eq!(out.point(0)[0], 7.0);
    // out[1] = in[0] = BAD
    assert_eq!(out.point(0)[1], BAD_VALUE);
}

/// Per-axis BAD handling: only the selected source axis matters for each output.
#[test]
fn perm_bad_per_axis() {
    // outperm: [2, -1, 1] => out[0]=in[1], out[1]=const[0], out[2]=in[0]
    // inperm: [3, 1, 0]   => inv: out[0]=in[2], out[1]=in[0], out[2]=BAD
    let pm = PermMap::new(&[3, 1, 0], &[2, -1, 1], &[99.0]).unwrap();

    // Forward: input[0]=BAD. out[0]=in[1]=5.0 (not affected),
    //          out[1]=const=99.0 (never affected), out[2]=in[0]=BAD.
    let pts = PointSet::from_rows([[BAD_VALUE, 5.0, 7.0]]);
    let out = pm.transform(&pts, true).unwrap();
    assert_eq!(out.point(0)[0], 5.0);
    assert_eq!(out.point(0)[1], 99.0);
    assert_eq!(out.point(0)[2], BAD_VALUE);
}

/// Identity permutation [1, 2] simplifies to a working UnitMap.
#[test]
fn perm_map_identity_simplifies() {
    let pm = PermMap::new(&[1, 2], &[1, 2], &[]).unwrap();
    let simplified = <dyn Mapping>::simplify(&pm).unwrap();
    let pts = PointSet::from_rows([[4.0, 8.0]]);
    let out = simplified.transform(&pts, true).unwrap();
    assert_eq!(out.point(0), &[4.0, 8.0]);
}

/// Non-identity permutation does not simplify to UnitMap.
#[test]
fn perm_map_non_identity_not_simplified() {
    let pm = PermMap::new(&[2, 1], &[2, 1], &[]).unwrap();
    let simplified = <dyn Mapping>::simplify(&pm).unwrap();
    let pts = PointSet::from_rows([[1.0, 2.0]]);
    let out = simplified.transform(&pts, true).unwrap();
    // Should still swap.
    assert_eq!(out.point(0), &[2.0, 1.0]);
}

/// Analytical rate for PermMap: 1.0 if output axis depends on input axis, else 0.0.
#[test]
fn perm_rate_analytical() {
    // outperm: [2, 1] => out[0]=in[1], out[1]=in[0]
    let pm = PermMap::new(&[2, 1], &[2, 1], &[]).unwrap();
    // rate(output 1, input 1) = 0 (output 1 doesn't depend on input 1)
    assert_eq!(pm.rate(&[0.0, 0.0], 1, 1).unwrap(), 0.0);
    // rate(output 1, input 2) = 1 (output 1 = input 2)
    assert_eq!(pm.rate(&[0.0, 0.0], 1, 2).unwrap(), 1.0);
    // rate(output 2, input 1) = 1 (output 2 = input 1)
    assert_eq!(pm.rate(&[0.0, 0.0], 2, 1).unwrap(), 1.0);
    // rate(output 2, input 2) = 0
    assert_eq!(pm.rate(&[0.0, 0.0], 2, 2).unwrap(), 0.0);
}

/// Analytical rate for inverted PermMap uses inperm.
#[test]
fn perm_rate_analytical_inverted() {
    // outperm: [2, 1], inperm: [2, 1] (swap both ways)
    let mut pm = PermMap::new(&[2, 1], &[2, 1], &[]).unwrap();
    pm.invert();
    // Inverted: uses inperm [2, 1] => same swap pattern
    assert_eq!(pm.rate(&[0.0, 0.0], 1, 1).unwrap(), 0.0);
    assert_eq!(pm.rate(&[0.0, 0.0], 1, 2).unwrap(), 1.0);
    assert_eq!(pm.rate(&[0.0, 0.0], 2, 1).unwrap(), 1.0);
    assert_eq!(pm.rate(&[0.0, 0.0], 2, 2).unwrap(), 0.0);
}

/// Parallel merge: two adjacent parallel PermMaps simplify to one larger
/// PermMap.
#[test]
fn perm_parallel_merge() {
    // PermMap [2,1] parallel with PermMap [1] → combined 3-axis PermMap
    // First 2 outputs come from first PermMap (swaps inputs 1,2),
    // third output comes from second PermMap (passes input 3).
    let p1 = PermMap::new(&[2, 1], &[2, 1], &[]).unwrap();
    let p2 = PermMap::new(&[1], &[1], &[]).unwrap();

    let cmp = CmpMap::new(Box::new(p1), Box::new(p2), Composition::Parallel).unwrap();
    let m = <dyn Mapping>::simplify(&cmp).unwrap();
    assert!(m.as_any().is::<PermMap>());
    assert_eq!(m.nin(), 3);
    assert_eq!(m.nout(), 3);

    // Verify: input [a, b, c] → [b, a, c]
    let pts = PointSet::from_rows([[1.0, 2.0, 3.0]]);
    let out = m.transform(&pts, true).unwrap();
    assert_eq!(out.point(0)[0], 2.0);
    assert_eq!(out.point(0)[1], 1.0);
    assert_eq!(out.point(0)[2], 3.0);
}

/// simplified() must check both inperm and outperm for identity.
#[test]
fn perm_simplified_checks_both_perms() {
    // Identity outperm but non-identity inperm -> NOT a UnitMap.
    let pm = PermMap::new(&[2, 1], &[1, 2], &[]).unwrap();
    let s = <dyn Mapping>::simplify(&pm).unwrap();
    assert!(!s.as_any().is::<UnitMap>());

    // Both identity -> IS a UnitMap.
    let pm2 = PermMap::new(&[1, 2], &[1, 2], &[]).unwrap();
    let s2 = <dyn Mapping>::simplify(&pm2).unwrap();
    assert!(s2.as_any().is::<UnitMap>());
}

// ---------------------------------------------------------------------------
// Equality: C `PermMap::Equal` compares referenced constant *values*, not
// the constants pool positionally (permmap.c:224). All four cases below are
// oracle-verified against the reference C library.
// ---------------------------------------------------------------------------

#[test]
fn perm_equal_same_constant_index_differing_values() {
    // Both inputs are fed by constants[0]. Upstream 0fbd9cc3 compares the
    // referenced constant *values* whenever both entries are negative, so
    // PermMaps storing different values (5.0 vs 7.0) compare UNEQUAL even
    // though the constant index matches. Oracle: astEqual == 0.
    let a = PermMap::new(&[-1], &[1], &[5.0]).unwrap();
    let b = PermMap::new(&[-1], &[1], &[7.0]).unwrap();
    assert!(!a.equal(&b));
}

#[test]
fn perm_equal_same_constant_index_same_value() {
    // Same index (-1), identical stored value -> equal. Oracle: == 1.
    let a = PermMap::new(&[-1], &[1], &[5.0]).unwrap();
    let b = PermMap::new(&[-1], &[1], &[5.0]).unwrap();
    assert!(a.equal(&b));
}

#[test]
fn perm_equal_different_index_same_referenced_value() {
    // The inputs reference different constant slots (-1 vs -2), but both
    // referenced values are 9.0, so the PermMaps are equal. Oracle: == 1.
    let a = PermMap::new(&[-1], &[1], &[9.0, 0.0]).unwrap();
    let b = PermMap::new(&[-2], &[1], &[0.0, 9.0]).unwrap();
    assert!(a.equal(&b));
}

#[test]
fn perm_equal_different_index_different_referenced_value() {
    // Different slots whose referenced values differ (9.0 vs 4.0) -> the
    // PermMaps are unequal. Oracle: == 0.
    let a = PermMap::new(&[-1], &[1], &[9.0, 0.0]).unwrap();
    let b = PermMap::new(&[-2], &[1], &[0.0, 4.0]).unwrap();
    assert!(!a.equal(&b));
}

#[test]
fn perm_equal_ignores_unreferenced_surplus_constants() {
    // Neither PermMap references a constant (both axes pass through), so
    // the differing surplus constants (1.0 vs 2.0) are ignored and the
    // PermMaps are equal. Oracle: == 1.
    let a = PermMap::new(&[1], &[1], &[1.0]).unwrap();
    let b = PermMap::new(&[1], &[1], &[2.0]).unwrap();
    assert!(a.equal(&b));
}

// ---------------------------------------------------------------------------
// Out-of-range perm entries: C `astInitPermMap` (permmap.c:2849-2903) performs
// NO validation of the perm-array values, and `Transform` (permmap.c:1976-1997)
// substitutes AST__BAD for a negative entry whose constant slot is absent or a
// positive entry past the axis count. Construction must therefore SUCCEED and
// the value resolve to BAD at transform time. All cases oracle-verified against
// the reference C library (see /tmp probes in the DM-54793 work log).
// ---------------------------------------------------------------------------

#[test]
fn perm_negative_entry_without_constant_is_bad_not_rejected() {
    // outperm=[-1], inperm=[-1], NO constants supplied. C accepts this
    // (NULL constants array) and transforms to AST__BAD in both directions.
    // Oracle: construct astOK==1, forward==AST__BAD, inverse==AST__BAD.
    let pm = PermMap::new(&[-1], &[-1], &[]).unwrap();
    let pts = PointSet::from_rows([[99.0]]);
    let fwd = pm.transform(&pts, true).unwrap();
    assert_eq!(fwd.point(0)[0], BAD_VALUE);
    let inv = pm.transform(&pts, false).unwrap();
    assert_eq!(inv.point(0)[0], BAD_VALUE);
}

#[test]
fn perm_negative_entry_past_constants_pool_is_bad() {
    // outperm=[-2] references constants[1], but only constants[0] is given.
    // C reads past the (shorter) caller array at construction but resolves
    // missing slots to BAD; the safe Rust port substitutes BAD directly.
    let pm = PermMap::new(&[-2], &[-2], &[5.0]).unwrap();
    let pts = PointSet::from_rows([[99.0]]);
    let fwd = pm.transform(&pts, true).unwrap();
    assert_eq!(fwd.point(0)[0], BAD_VALUE);
}

#[test]
fn perm_positive_entry_past_axis_count_is_bad() {
    // nin=1, outperm=[2] selects input axis 2 which does not exist. C's
    // Transform yields AST__BAD. Oracle-verified (probe case B).
    let pm = PermMap::new(&[1], &[2], &[]).unwrap();
    let pts = PointSet::from_rows([[7.0]]);
    let fwd = pm.transform(&pts, true).unwrap();
    assert_eq!(fwd.point(0)[0], BAD_VALUE);
}

#[test]
fn perm_c_dump_with_negative_entry_no_nconst_roundtrips() {
    // A C PermMap built with NULL constants and negative perm entries dumps
    // as `Out1 = -1` / `In1 = -1` with NO `Nconst` line. Rust must be able
    // to read this native form and transform it to BAD, matching C's reread
    // behavior (oracle probe: reread forward == AST__BAD).
    use starlink_ast::{AnyObject, from_native_string};
    let pm = PermMap::new(&[-1], &[-1], &[]).unwrap();
    let text = native_dump(&AnyObject::PermMap(pm)).unwrap();
    let obj = from_native_string(&text).unwrap();
    let AnyObject::PermMap(reread) = obj else {
        panic!("expected PermMap");
    };
    let pts = PointSet::from_rows([[3.0]]);
    let fwd = reread.transform(&pts, true).unwrap();
    assert_eq!(fwd.point(0)[0], BAD_VALUE);
}

/// An entry naming a coordinate that does not exist is written as zero, as
/// C's dump writes it.
#[test]
fn perm_dump_writes_a_missing_coordinate_as_bad() {
    use starlink_ast::AnyObject;
    let pm = PermMap::new(&[3, 1], &[-1, 4], &[2.5]).unwrap();
    let text = native_dump(&AnyObject::PermMap(pm)).unwrap();
    assert!(
        text.contains("Out2 = 0 \t# Output coordinate 2 is \"bad\""),
        "{text}"
    );
    assert!(
        text.contains("In1 = 0 \t# Input coordinate 1 is \"bad\""),
        "{text}"
    );
    assert!(
        text.contains("In2 = 1 \t# Input coordinate 2 = output coordinate 1"),
        "{text}"
    );

    // Inverted, the entries are still tested against the counts of the
    // PermMap as made: input 4 of 3 outputs and output 2 of 1 input are bad.
    // The text is the C library's dump of the same PermMap.
    let mut pm = PermMap::new(&[4], &[1, 2, -1], &[2.5]).unwrap();
    pm.invert();
    let text = native_dump(&AnyObject::PermMap(pm)).unwrap();
    assert_eq!(
        text,
        " Begin PermMap \t# Coordinate permutation
    Nin = 1 \t# Number of input coordinates
    Nout = 3 \t# Number of output coordinates
    Invert = 1 \t# Mapping inverted
 IsA Mapping \t# Mapping between coordinate systems
    Out1 = 1 \t# Output coordinate 1 = input coordinate 1
    Out2 = 0 \t# Output coordinate 2 is \"bad\"
    Out3 = -1 \t# Output coordinate 3 = constant no. 1
    In1 = 0 \t# Input coordinate 1 is \"bad\"
    Nconst = 1 \t# Number of constants
    Con1 = 2.5 \t# Constant number 1
 End PermMap
"
    );
}

#[test]
fn perm_dimension_changing_merge_preserves_invertibility() {
    // A dimension-changing PermMap (2->3, copying input 2 to two outputs) is
    // invertible (it copies/drops axes). When such a PermMap is series-
    // composed with a diagonal scaling MatrixMap-equivalent (here a parallel
    // ZoomMap pair), the simplify engine must NOT fold the PermMap into a
    // rectangular (3x2) MatrixMap — that would be non-invertible and silently
    // drop the inverse direction. The simplified mapping must still round-trip.
    use starlink_ast::mappings::{CmpMap, Composition, ZoomMap};

    // 2->3 PermMap: out0=in0, out1=in1, out2=in1 (C outperm=[0,1,1] 1-based [1,2,2]).
    let perm = PermMap::new(&[1, 3], &[1, 2, 2], &[]).unwrap();
    // 3->3 diagonal scaling that drops nothing: scale each axis.
    let scale = {
        let z01 = CmpMap::new(
            Box::new(ZoomMap::new(1, 1.0e-26).unwrap()),
            Box::new(ZoomMap::new(1, 2.0).unwrap()),
            Composition::Parallel,
        )
        .unwrap();
        CmpMap::new(
            Box::new(z01),
            Box::new(ZoomMap::new(1, 3.0).unwrap()),
            Composition::Parallel,
        )
        .unwrap()
    };
    let chain = CmpMap::new(Box::new(perm), Box::new(scale), Composition::Series).unwrap();
    let simp = <dyn Mapping>::simplify(&chain).unwrap();

    // Forward then inverse must round-trip (the inverse must exist).
    let pts = PointSet::from_rows([[5.0, 7.0]]);
    let fwd = simp.transform(&pts, true).unwrap();
    let back = simp
        .transform(&fwd, false)
        .expect("simplified mapping must retain an inverse");
    assert!((back.point(0)[0] - 5.0).abs() < 1.0e-12);
    assert!((back.point(0)[1] - 7.0).abs() < 1.0e-12);
}

// --- PermSplit attribute: the alternative astMapSplit strategy. ---
//
// Oracle ground truth from the built reference libast (testspecflux-style
// probe, protected `astSetPermSplit`/`astMapSplit`), for the PermMap with
// C-internal inperm = [out1, out0, const0] (Rust 1-based inperm = [2, 1, -1])
// and outperm = [in1, in0] (Rust [2, 1]), constants = [99.0]:
//
//   PermSplit=1, pick {0,1}      -> UnitMap(2), outs (0-based) [1, 0]
//   PermSplit=1, pick {2}=const  -> NONE
//   PermSplit=1, pick {0}        -> UnitMap(1), outs [1]
//   PermSplit=1, pick {1}        -> UnitMap(1), outs [0]
//   dup map (both inputs <- out0), pick {0,1} -> NONE; pick {0} -> UnitMap(1) [0]
//
// The Rust public `map_split` is 1-based on both `in_axes` and the returned
// output indices, so the oracle's 0-based outs become +1 here.

fn is_unit_map(m: &dyn Mapping) -> bool {
    m.as_any().downcast_ref::<UnitMap>().is_some()
}

#[test]
fn perm_split_default_is_normal_method() {
    let pm = PermMap::new(&[2, 1, -1], &[2, 1], &[99.0]).unwrap();
    assert!(!pm.perm_split());
    assert!(!pm.test_perm_split());
}

#[test]
fn perm_split_alternative_uses_inperm() {
    let mut pm = PermMap::new(&[2, 1, -1], &[2, 1], &[99.0]).unwrap();
    pm.set_perm_split(true);
    assert!(pm.perm_split());

    // Pick inputs {1,2} (1-based) -> UnitMap(2), outs [2,1] (1-based).
    let (outs, sub) = pm.map_split(&[1, 2]).unwrap().expect("split {1,2}");
    assert_eq!(sub.nin(), 2);
    assert_eq!(sub.nout(), 2);
    assert!(is_unit_map(sub.as_ref()));
    assert_eq!(outs, vec![2, 1]);

    // Single inputs.
    let (outs, sub) = pm.map_split(&[1]).unwrap().expect("split {1}");
    assert!(is_unit_map(sub.as_ref()));
    assert_eq!(sub.nin(), 1);
    assert_eq!(outs, vec![2]);

    let (outs, sub) = pm.map_split(&[2]).unwrap().expect("split {2}");
    assert!(is_unit_map(sub.as_ref()));
    assert_eq!(outs, vec![1]);
}

#[test]
fn perm_split_alternative_rejects_constant_fed_input() {
    let mut pm = PermMap::new(&[2, 1, -1], &[2, 1], &[99.0]).unwrap();
    pm.set_perm_split(true);
    // Input 3 (1-based) is fed by a constant -> cannot split.
    assert!(pm.map_split(&[3]).unwrap().is_none());
}

#[test]
fn perm_split_alternative_rejects_duplicate_output() {
    // Both inputs fed by output 1 (1-based inperm = [1, 1]).
    let mut pm = PermMap::new(&[1, 1], &[1], &[]).unwrap();
    pm.set_perm_split(true);
    // Selecting both inputs: two inputs fed by the same output -> NONE.
    assert!(pm.map_split(&[1, 2]).unwrap().is_none());
    // Selecting a single input still works.
    let (outs, sub) = pm.map_split(&[1]).unwrap().expect("split {1}");
    assert!(is_unit_map(sub.as_ref()));
    assert_eq!(outs, vec![1]);
}

#[test]
fn perm_split_roundtrips_through_native_dump() {
    use starlink_ast::{AnyObject, from_native_string};
    let mut pm = PermMap::new(&[2, 1, -1], &[2, 1], &[99.0]).unwrap();
    pm.set_perm_split(true);

    let text = native_dump(&AnyObject::PermMap(pm)).unwrap();
    assert!(text.contains("pmsplt"), "dump must carry pmsplt: {text}");

    let AnyObject::PermMap(reread) = from_native_string(&text).unwrap() else {
        panic!("expected PermMap");
    };
    assert!(reread.perm_split());
    // And it still drives the alternative split after a round-trip.
    let (outs, sub) = reread
        .map_split(&[1, 2])
        .unwrap()
        .expect("split after reload");
    assert!(is_unit_map(sub.as_ref()));
    assert_eq!(outs, vec![2, 1]);
}

/// A PermMap that keeps the first two of three axes is already simple, as C
/// finds it: C's `NullPerm` (permmap.c:1705) reads the inverse array's bad
/// third entry, stored internally as the number of outputs, as the same
/// index, so dropping that array is not a simplification and C keeps both
/// arrays as given. Simplifying again changes nothing.
#[test]
fn perm_map_keeping_leading_axes_simplifies_once() {
    let pm = PermMap::new(&[1, 2, 0], &[1, 2], &[]).unwrap();
    let once = <dyn Mapping>::simplify(&pm).unwrap();
    let twice = once.simplify().unwrap();
    let dump =
        |m: &dyn Mapping| native_dump(&starlink_ast::AnyObject::from_mapping(m).unwrap()).unwrap();
    let text = dump(once.as_ref());
    assert!(
        text.contains("Out2 = 2") && text.contains("In3 = 0") && !text.contains("Cpy"),
        "{text}"
    );
    assert_eq!(dump(twice.as_ref()), text);
}

/// A PermMap built with a null inverse or forward array dumps it as
/// `InCpy` / `OutCpy`, byte for byte as C's `astPermMap` with a NULL array
/// does, transforms as the null permutation, and reads back the same.
#[test]
fn null_permutation_dumps_as_cpy_like_c() {
    use starlink_ast::{AnyObject, from_native_string};
    let c_one_null = " Begin PermMap \t# Coordinate permutation
    Nin = 2 \t# Number of input coordinates
    Nout = 3 \t# Number of output coordinates
 IsA Mapping \t# Mapping between coordinate systems
    Out1 = 2 \t# Output coordinate 1 = input coordinate 2
    Out2 = 1 \t# Output coordinate 2 = input coordinate 1
    Out3 = -1 \t# Output coordinate 3 = constant no. 1
    InCpy = 1 \t# Input coordinates = output coordinates
    Nconst = 1 \t# Number of constants
    Con1 = 7.5 \t# Constant number 1
 End PermMap
";
    let c_both_null = " Begin PermMap \t# Coordinate permutation
    Nin = 3 \t# Number of input coordinates
    Nout = 2 \t# Number of output coordinates
 IsA Mapping \t# Mapping between coordinate systems
    OutCpy = 1 \t# Output coordinates = input coordinates
    InCpy = 1 \t# Input coordinates = output coordinates
 End PermMap
";
    let p1 = PermMap::with_null_perms(2, None, 3, Some(&[2, 1, -1]), &[7.5]).unwrap();
    assert_eq!((p1.nin(), p1.nout()), (2, 3));
    // C probe: forward (1, 2) -> (2, 1, 7.5); inverse (5, 6, 7) -> (5, 6).
    let fwd = p1
        .transform(&PointSet::from_rows([[1.0, 2.0]]), true)
        .unwrap();
    assert_eq!(fwd.point(0), &[2.0, 1.0, 7.5]);
    let inv = p1
        .transform(&PointSet::from_rows([[5.0, 6.0, 7.0]]), false)
        .unwrap();
    assert_eq!(inv.point(0), &[5.0, 6.0]);
    assert_eq!(native_dump(&AnyObject::PermMap(p1)).unwrap(), c_one_null);

    let p2 = PermMap::with_null_perms(3, None, 2, None, &[]).unwrap();
    let fwd = p2
        .transform(&PointSet::from_rows([[1.0, 2.0, 3.0]]), true)
        .unwrap();
    assert_eq!(fwd.point(0), &[1.0, 2.0]);
    let inv = p2
        .transform(&PointSet::from_rows([[4.0, 5.0]]), false)
        .unwrap();
    assert_eq!(inv.point(0), &[4.0, 5.0, BAD_VALUE]);
    assert_eq!(native_dump(&AnyObject::PermMap(p2)).unwrap(), c_both_null);

    // Reading C's dumps gives PermMaps that write the same text again.
    for text in [c_one_null, c_both_null] {
        let obj = from_native_string(text).unwrap();
        assert_eq!(native_dump(&obj).unwrap(), text);
    }
}

/// A supplied array must have one entry per coordinate it describes.
#[test]
fn null_permutation_constructor_checks_array_lengths() {
    use starlink_ast::error::ErrorCode;
    let e = PermMap::with_null_perms(2, Some(&[1]), 2, None, &[]).unwrap_err();
    assert_eq!(e.code(), ErrorCode::Badni);
    let e = PermMap::with_null_perms(2, None, 2, Some(&[1, 2, 3]), &[]).unwrap_err();
    assert_eq!(e.code(), ErrorCode::Badno);
}

/// With PermSplit set, an input fed by a bad value, or by an output the
/// PermMap does not have, cannot be split off, as in the C library.
#[test]
fn perm_split_refuses_an_input_with_no_output() {
    for inperm in [[1, 0], [1, 5]] {
        let mut pm = PermMap::new(&inperm, &[1, 2], &[]).unwrap();
        pm.set_perm_split(true);
        assert!(pm.map_split(&[2]).unwrap().is_none(), "inperm {inperm:?}");
        // The input fed by an output it has still splits.
        let (outs, _) = pm.map_split(&[1]).unwrap().expect("input 1 splits");
        assert_eq!(outs, [1], "inperm {inperm:?}");
    }
}

/// The PermMap from picking no axes, or an axis the Frame does not have,
/// dumps as the C library's does: an empty array is not stored, and an
/// axis with no partner is -1. The text is a probe of the pinned C library.
#[test]
fn picked_axes_dump_as_the_c_library_does() {
    use starlink_ast::AnyObject;
    use starlink_ast::frames::{BasicFrameBuilder, pick_axes};
    let f = BasicFrameBuilder::new(2).build().unwrap();
    let dump = |axes: &[usize]| {
        let (_, map) = pick_axes(&f, axes).unwrap();
        native_dump(&AnyObject::from_mapping(map.as_ref()).unwrap()).unwrap()
    };
    assert_eq!(
        dump(&[]),
        " Begin PermMap \t# Coordinate permutation\n\
         \x20   Nin = 2 \t# Number of input coordinates\n\
         \x20   Nout = 0 \t# Number of output coordinates\n\
         \x20IsA Mapping \t# Mapping between coordinate systems\n\
         \x20   OutCpy = 1 \t# Output coordinates = input coordinates\n\
         \x20   In1 = -1 \t# Input coordinate 1 is \"bad\"\n\
         \x20   In2 = -1 \t# Input coordinate 2 is \"bad\"\n\
         \x20End PermMap\n"
    );
    assert_eq!(
        dump(&[0]),
        " Begin PermMap \t# Coordinate permutation\n\
         \x20   Nin = 2 \t# Number of input coordinates\n\
         \x20   Nout = 1 \t# Number of output coordinates\n\
         \x20IsA Mapping \t# Mapping between coordinate systems\n\
         \x20   Out1 = -1 \t# Output coordinate 1 is \"bad\"\n\
         \x20   In1 = -1 \t# Input coordinate 1 is \"bad\"\n\
         \x20   In2 = -1 \t# Input coordinate 2 is \"bad\"\n\
         \x20End PermMap\n"
    );
}

/// A negative entry with no constant to name is a bad value, as in the C
/// library, when the PermMap is simplified with its neighbors in series,
/// in parallel, or with a WinMap whose scaling folds into the constants.
/// Such an entry comes from a picked axis the Frame does not have, or from
/// a dump.
#[test]
fn a_constant_the_perm_map_does_not_have_simplifies_to_bad() {
    use starlink_ast::mappings::{CmpMap, Composition, WinMap};
    // One input, two outputs: the first output names constant 1, which
    // the PermMap does not have, and the second copies the input.
    let lone = || PermMap::new(&[2], &[-1, 1], &[]).unwrap();
    let swap = || PermMap::new(&[2, 1], &[2, 1], &[]).unwrap();
    let cases: Vec<(&str, CmpMap)> = vec![
        (
            "first in series",
            CmpMap::new(Box::new(lone()), Box::new(swap()), Composition::Series).unwrap(),
        ),
        (
            "second in series",
            CmpMap::new(
                Box::new(swap()),
                Box::new(PermMap::new(&[1, 2], &[-1, 2], &[]).unwrap()),
                Composition::Series,
            )
            .unwrap(),
        ),
        (
            "first in parallel",
            CmpMap::new(Box::new(lone()), Box::new(swap()), Composition::Parallel).unwrap(),
        ),
        (
            "second in parallel",
            CmpMap::new(Box::new(swap()), Box::new(lone()), Composition::Parallel).unwrap(),
        ),
        (
            "before a WinMap",
            CmpMap::new(
                Box::new(lone()),
                Box::new(WinMap::new(&[1.0, 2.0], &[3.0, 4.0]).unwrap()),
                Composition::Series,
            )
            .unwrap(),
        ),
    ];
    for (what, map) in cases {
        let want = map
            .transform(&PointSet::from_rows([vec![5.0; map.nin()]]), true)
            .unwrap();
        let simp = <dyn Mapping>::simplify(&map).unwrap_or_else(|e| panic!("{what}: {e}"));
        let got = simp
            .transform(&PointSet::from_rows([vec![5.0; map.nin()]]), true)
            .unwrap();
        assert_eq!(got.point(0), want.point(0), "{what}");
        assert!(got.point(0).contains(&BAD_VALUE), "{what}");
    }
}
