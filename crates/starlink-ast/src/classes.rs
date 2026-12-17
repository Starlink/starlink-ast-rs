// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The AST class of an object held as a bare `dyn Frame` or `dyn Mapping`.
//!
//! An [`AnyObject`](crate::AnyObject) names its class through its variant.
//! A Frame or Mapping held behind a trait object has no variant, and these
//! functions give the name C's `Class` attribute gives it.
//! They are free functions rather than trait methods because a FrameSet is
//! both a Frame and a Mapping, and a method on each trait would be ambiguous
//! on it.

use crate::frames::Frame;
use crate::mappings::Mapping;

/// The class of `mapping`, as C spells it: `"ZoomMap"`, `"FrameSet"`,
/// `"Box"`.
///
/// A class the library does not know (a Mapping implemented outside it) is
/// `"Mapping"`.
#[doc(alias = "Class")]
pub fn mapping_class_name(mapping: &dyn Mapping) -> &'static str {
    crate::serial::mapping_class_name(mapping)
}

/// The class of `frame`, as C spells it: `"SkyFrame"`, `"FrameSet"`, and
/// `"Frame"` for a [`BasicFrame`](crate::frames::BasicFrame).
///
/// A class the library does not know (a Frame implemented outside it) is
/// `"Frame"`.
#[doc(alias = "Class")]
pub fn frame_class_name(frame: &dyn Frame) -> &'static str {
    crate::serial::frame_class_name(frame.as_any())
}
