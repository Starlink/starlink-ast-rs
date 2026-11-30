// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Which classes may implement the per-class simplify seam.
//!
//! C overrides the `Simplify` vtab slot in 12 of this port's classes. For every
//! other class all reduction lives in `MapMerge`, and the base `Simplify`
//! (`mapping.c:16752`) reaches it by nominating the Mapping in a list of one
//! (`mapping.c:16871-16883`).
//!
//! The companion rule — that the seam has one caller — is a compile error rather
//! than a test: `Mapping::simplified` takes a `ViaSimplify`, which only
//! `mappings::simplify_entry` can construct.

use crate::common::native_dump;
use std::path::{Path, PathBuf};

/// Port files whose C counterpart overrides the `Simplify` vtab slot.
///
/// Derived, not chosen:
/// `grep -l 'static AstMapping \*Simplify' reference/starlink-ast/src/*.c`
/// returns `box circle cmpframe cmpmap cmpregion ellipse frameset interval
/// mapping nullregion pointlist polygon prism region stc`. `mapping` is the base
/// every other class inherits, and `cmpframe`'s Mapping methods are in their
/// own file.
const C_SIMPLIFY_CLASSES: &[&str] = &[
    "mappings/cmpmap.rs",
    "frames/cmpframe_mapping.rs",
    "frames/frameset.rs",
    "regions/box_region.rs",
    "regions/circle.rs",
    "regions/cmpregion.rs",
    "regions/ellipse.rs",
    "regions/interval.rs",
    "regions/nullregion.rs",
    "regions/pointlist.rs",
    "regions/polygon.rs",
    "regions/prism.rs",
    "regions/stc.rs",
];

/// Port files whose C class inherits region.c's `Simplify` (the `region`
/// entry above) without overriding it. A Rust trait has no parent method to
/// inherit, so such a class implements `simplified()` to call
/// `parent_region_simplify`, region.c's `Simplify`; the base Mapping
/// simplification would skip the FrameSet and uncertainty a Region carries.
///
/// Derived, not chosen: the Region subclasses in
/// `grep -l 'astMAKE_ISA(\w*,Region)' reference/starlink-ast/src/*.c` that are
/// not in the list above and have a port counterpart.
const REGION_SIMPLIFY_INHERITORS: &[&str] = &["regions/moc.rs"];

fn src_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

#[test]
fn only_c_simplify_classes_implement_simplified() {
    let root = src_root();
    let mut stray = Vec::new();
    let mut stack = vec![root.clone()];

    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("source dir readable") {
            let path = entry.expect("readable entry").path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("source readable");
            if !text.contains("fn simplified(&self, _gate: ViaSimplify)") {
                continue;
            }
            let rel = path
                .strip_prefix(&root)
                .expect("under src")
                .to_string_lossy()
                .replace('\\', "/");
            // `mappings/mod.rs` declares the method; it does not implement it.
            if rel == "mappings/mod.rs"
                || C_SIMPLIFY_CLASSES.contains(&rel.as_str())
                || REGION_SIMPLIFY_INHERITORS.contains(&rel.as_str())
            {
                continue;
            }
            stray.push(rel);
        }
    }

    stray.sort();
    assert!(
        stray.is_empty(),
        "these classes implement `simplified()` and their C counterpart does not \
         override the `Simplify` slot, so the reduction belongs in `map_merge` \
         where the base `Simplify` can reach it: {stray:#?}"
    );
}

/// A FrameSet whose only edge is a UnitMap comes back untouched, and the
/// working copy the seam simplified into is discarded rather than returned.
///
/// C's `FrameSet::Simplify` simplifies the edges of a deep copy
/// (`frameset.c:10175`) and then returns `astClone( simpler ? new : this )`
/// (`frameset.c:10226`). Nothing reduces here, so `this` comes back and the
/// copy — whose UnitMap edge `astSimplify` did stamp — is thrown away. The
/// stamp is what makes the case falsifiable: return the copy instead and the
/// dump gains an `IsSimp = 1` inside `Begin UnitMap`. A FrameSet never carries
/// the card itself, because `Frame` overrides `GetIsSimple` to zero
/// (`frame.c:5590`) — a Frame's Mapping can still change under it.
///
/// The fixture pair lives in the simplify corpus but not in `simplify/cases.txt`:
/// that harness reduces a FrameSet input to its base→current Mapping, which is
/// the one thing this case must not do.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn frameset_with_no_reducible_edge_returns_the_original() {
    use starlink_ast::mappings::Mapping;
    use starlink_ast::{AnyObject, from_native_string};

    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/simplify");
    let input = std::fs::read_to_string(dir.join("cap_frameset_nochange.map")).expect("read .map");
    let want = std::fs::read_to_string(dir.join("cap_frameset_nochange.simp")).expect("read .simp");

    let AnyObject::FrameSet(fs) = from_native_string(&input).expect("parse fixture") else {
        panic!("cap_frameset_nochange.map must hold a FrameSet");
    };

    let simplified = (&fs as &dyn Mapping).simplify().expect("simplify");
    let obj = AnyObject::from_mapping(simplified.as_ref()).expect("result serialises");
    assert!(
        matches!(obj, AnyObject::FrameSet(_)),
        "C returns the FrameSet itself, not the Mapping it composes"
    );
    let got = native_dump(&obj).expect("serialise");

    assert_eq!(
        got.trim_end(),
        want.trim_end(),
        "simplified FrameSet must match C byte for byte"
    );
}
