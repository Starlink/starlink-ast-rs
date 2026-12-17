// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The class of an object held as a bare `dyn Frame` or `dyn Mapping`, the
//! wrapping of a Frame as an [`AnyObject`], and the C names of the error
//! codes.
//!
//! No C ancestor: `ast_tester/` has no test of `astGetC(obj, "Class")` on its
//! own, and the C error names are the constants of `ast_err.h`.

use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::common::native_dump;
use starlink_ast::classes;
use starlink_ast::error::ErrorCode;
use starlink_ast::frames::{BasicFrameBuilder, Frame, FrameRef, SkyFrame, SkySystem};
use starlink_ast::mappings::{Mapping, ZoomMap};
use starlink_ast::{AnyObject, from_native_string};

#[test]
fn class_names_of_bare_objects() {
    let zoom: Box<dyn Mapping> = Box::new(ZoomMap::new(2, 2.5).unwrap());
    assert_eq!(classes::mapping_class_name(zoom.as_ref()), "ZoomMap");
    let sky: Box<dyn Frame> = Box::new(SkyFrame::new(SkySystem::Icrs));
    assert_eq!(classes::frame_class_name(sky.as_ref()), "SkyFrame");
    let basic = BasicFrameBuilder::new(2).build().unwrap();
    assert_eq!(classes::frame_class_name(&basic), "Frame");
}

/// Wraps `frame` with `AnyObject::from_frame` and compares its Native dump
/// with `original`'s, recording the class.
fn check_from_frame(
    name: &str,
    original: &AnyObject,
    frame: &dyn Frame,
    seen: &mut BTreeSet<String>,
    failures: &mut Vec<String>,
) {
    let class = classes::frame_class_name(frame);
    seen.insert(class.to_string());
    match AnyObject::from_frame(frame) {
        None => failures.push(format!("{name}: from_frame gives None for {class}")),
        Some(wrapped) => {
            if native_dump(&wrapped).unwrap() != native_dump(original).unwrap() {
                failures.push(format!("{name}: {class} dumps differently once wrapped"));
            }
        }
    }
}

#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn from_frame_round_trips_every_frame_class() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut files = vec![root.join("specfluxframe_swapped.native")];
    for dir in ["serialisation", "plot3d/inputs"] {
        let mut found: Vec<PathBuf> = std::fs::read_dir(root.join(dir))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "ast"))
            .collect();
        found.sort();
        files.extend(found);
    }
    let mut seen = BTreeSet::new();
    let mut failures = Vec::new();
    for path in &files {
        let name = path.strip_prefix(&root).unwrap().display().to_string();
        let obj = from_native_string(&std::fs::read_to_string(path).unwrap()).unwrap();
        if let Some(frame) = obj.as_frame() {
            check_from_frame(&name, &obj, frame, &mut seen, &mut failures);
        }
        if let AnyObject::FrameSet(fs) = &obj {
            // A FrameSet's own Frames have no dump of their own to compare
            // with; their wrapped dump must begin with their class.
            for i in 1..=fs.nframe() {
                let frame = fs.frame(FrameRef::Index(i)).unwrap();
                let class = classes::frame_class_name(frame);
                seen.insert(class.to_string());
                match AnyObject::from_frame(frame) {
                    None => failures.push(format!("{name}: from_frame gives None for {class}")),
                    Some(wrapped) => {
                        let dump = native_dump(&wrapped).unwrap();
                        if dump.split_whitespace().take(2).ne(["Begin", class]) {
                            failures.push(format!("{name}: {class} wraps as {dump:.40}"));
                        }
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    for class in [
        "Frame",
        "SkyFrame",
        "SpecFrame",
        "DSBSpecFrame",
        "TimeFrame",
        "SpecFluxFrame",
        "CmpFrame",
        "FrameSet",
    ] {
        assert!(seen.contains(class), "no fixture held a {class}: {seen:?}");
    }
}

#[test]
fn error_codes_have_their_c_names() {
    assert_eq!(ErrorCode::Badin.c_name(), "AST__BADIN");
    assert_eq!(ErrorCode::Badat.c_name(), "AST__BADAT");
    assert_eq!(ErrorCode::Threedfset.c_name(), "AST__3DFSET");
    // The codes are consecutive messages of one facility, eight apart.
    let first = ErrorCode::Atger.as_raw();
    let mut names = BTreeSet::new();
    let mut count = 0;
    for raw in (first..first + 8 * 4096).step_by(8) {
        let Some(code) = ErrorCode::from_raw(raw) else {
            continue;
        };
        count += 1;
        assert_eq!(ErrorCode::from_raw(code.as_raw()), Some(code));
        let name = code.c_name();
        assert!(name.starts_with("AST__"), "{code:?}: {name}");
        assert!(names.insert(name), "{name} names two codes");
    }
    assert!(count > 150, "only {count} codes found");
}

#[test]
fn is_a_follows_the_hierarchy() {
    assert_eq!(classes::class_is_a("DSBSpecFrame", "SpecFrame"), Some(true));
    assert_eq!(classes::class_is_a("DSBSpecFrame", "Frame"), Some(true));
    assert_eq!(classes::class_is_a("DSBSpecFrame", "Mapping"), Some(false));
    assert_eq!(classes::class_is_a("ChebyMap", "PolyMap"), Some(true));
    assert_eq!(classes::class_is_a("PolyMap", "ChebyMap"), Some(false));
    assert_eq!(classes::class_is_a("FrameSet", "Frame"), Some(true));
    assert_eq!(classes::class_is_a("FrameSet", "Mapping"), Some(true));
    assert_eq!(classes::class_is_a("Plot3D", "FrameSet"), Some(true));
    assert_eq!(classes::class_is_a("Plot3D", "Mapping"), Some(true));
    assert_eq!(classes::class_is_a("Box", "Region"), Some(true));
    assert_eq!(classes::class_is_a("Box", "Mapping"), Some(true));
    assert_eq!(classes::class_is_a("StcObsDataLocation", "Stc"), Some(true));
    assert_eq!(classes::class_is_a("SpecFluxFrame", "CmpFrame"), Some(true));
    assert_eq!(classes::class_is_a("SpecFluxFrame", "Mapping"), Some(false));
    assert_eq!(classes::class_is_a("FitsTable", "KeyMap"), Some(true));
    assert_eq!(classes::class_is_a("FitsChan", "Channel"), Some(true));
    assert_eq!(classes::class_is_a("ZoomMap", "Object"), Some(true));
    assert_eq!(classes::class_is_a("Object", "Object"), Some(true));
    assert_eq!(classes::class_is_a("Frame", "Mapping"), Some(false));
    assert_eq!(classes::class_is_a("SkyFrame", "SpecFrame"), Some(false));
    assert_eq!(classes::class_is_a("SkyFrame", "Skyframe"), None);
    assert_eq!(classes::class_is_a("Nonsense", "Frame"), None);
    assert_eq!(classes::class_is_a("", "Frame"), None);
}

#[test]
fn an_any_object_is_a_class_of_its_hierarchy() {
    let zoom = AnyObject::ZoomMap(ZoomMap::new(2, 2.5).unwrap());
    assert_eq!(zoom.is_a("Mapping"), Some(true));
    assert_eq!(zoom.is_a("ZoomMap"), Some(true));
    assert_eq!(zoom.is_a("Frame"), Some(false));
    assert_eq!(zoom.is_a("zoommap"), None);
    let sky = AnyObject::SkyFrame(SkyFrame::new(SkySystem::Icrs));
    assert_eq!(sky.is_a("Frame"), Some(true));
    assert_eq!(sky.is_a("Mapping"), Some(false));
    assert_eq!(sky.is_a("Object"), Some(true));
}
