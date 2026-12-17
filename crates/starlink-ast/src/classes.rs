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
//!
//! [`class_is_a`] tests a class name against an ancestor, through the class
//! tree of the C library.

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

/// Each AST class and its parents, `Object` having none.
// C: the parent is the first member of the class's structure in
// `src/<class>.h`, but for a Frame, whose parent in C is Mapping.
// `tools/oracle_fixtures/check_class_parents.sh` holds this to the headers.
const CLASSES: &[(&str, &[&str])] = &[
    ("Object", &[]),
    ("Axis", &["Object"]),
    ("Box", &["Region"]),
    ("Channel", &["Object"]),
    ("ChebyMap", &["PolyMap"]),
    ("Circle", &["Region"]),
    ("CmpFrame", &["Frame"]),
    ("CmpMap", &["Mapping"]),
    ("CmpRegion", &["Region"]),
    ("DSBSpecFrame", &["SpecFrame"]),
    ("DssMap", &["Mapping"]),
    ("Ellipse", &["Region"]),
    ("FitsChan", &["Channel"]),
    ("FitsTable", &["Table"]),
    ("FluxFrame", &["Frame"]),
    ("Frame", &["Object"]),
    ("FrameSet", &["Frame", "Mapping"]),
    ("GrismMap", &["Mapping"]),
    ("Interval", &["Region"]),
    ("IntraMap", &["Mapping"]),
    ("KeyMap", &["Object"]),
    ("LutMap", &["Mapping"]),
    ("Mapping", &["Object"]),
    ("MathMap", &["Mapping"]),
    ("MatrixMap", &["Mapping"]),
    ("Moc", &["Region"]),
    ("MocChan", &["Channel"]),
    ("NormMap", &["Mapping"]),
    ("NullRegion", &["Region"]),
    ("PcdMap", &["Mapping"]),
    ("PermMap", &["Mapping"]),
    ("Plot", &["FrameSet"]),
    ("Plot3D", &["Plot"]),
    ("PointList", &["Region"]),
    ("PointSet", &["Object"]),
    ("Polygon", &["Region"]),
    ("PolyMap", &["Mapping"]),
    ("Prism", &["Region"]),
    ("RateMap", &["Mapping"]),
    ("Region", &["Frame", "Mapping"]),
    ("SelectorMap", &["Mapping"]),
    ("ShiftMap", &["Mapping"]),
    ("SkyAxis", &["Axis"]),
    ("SkyFrame", &["Frame"]),
    ("SlaMap", &["Mapping"]),
    ("SpecFluxFrame", &["CmpFrame"]),
    ("SpecFrame", &["Frame"]),
    ("SpecMap", &["Mapping"]),
    ("SphMap", &["Mapping"]),
    ("SplineMap", &["Mapping"]),
    ("Stc", &["Region"]),
    ("StcCatalogEntryLocation", &["Stc"]),
    ("StcObsDataLocation", &["Stc"]),
    ("StcResourceProfile", &["Stc"]),
    ("StcsChan", &["Channel"]),
    ("StcSearchLocation", &["Stc"]),
    ("SwitchMap", &["Mapping"]),
    ("Table", &["KeyMap"]),
    ("TimeFrame", &["Frame"]),
    ("TimeMap", &["Mapping"]),
    ("TranMap", &["Mapping"]),
    ("UnitMap", &["Mapping"]),
    ("UnitNormMap", &["Mapping"]),
    ("WcsMap", &["Mapping"]),
    ("WinMap", &["Mapping"]),
    ("XmlChan", &["Channel"]),
    ("XphMap", &["Mapping"]),
    ("YamlChan", &["Channel"]),
    ("ZoomMap", &["Mapping"]),
];

/// The parents of `class`, or `None` when it is not an AST class.
fn parents(class: &str) -> Option<&'static [&'static str]> {
    CLASSES.iter().find(|(c, _)| *c == class).map(|(_, p)| *p)
}

fn derives_from(class: &str, ancestor: &str) -> bool {
    class == ancestor
        || parents(class)
            .unwrap_or_default()
            .iter()
            .any(|p| derives_from(p, ancestor))
}

/// Whether an object of class `class` is of class `ancestor` or of a class
/// derived from it: `class_is_a("DSBSpecFrame", "SpecFrame")` is
/// `Some(true)`.
///
/// `None` means `class` or `ancestor` is not an AST class. Names are matched
/// exactly, as the C library spells them (`"Box"`, `"DSBSpecFrame"`).
///
/// The classes are AST's documented class tree, and a name in it need not be
/// a type or trait of this library: `Object`, the root of every class, is a
/// name here and nothing else, and so are the classes of the C library this
/// library does not have, such as `Axis` and `YamlChan`.
/// The tree is the C library's with one difference, the one between this
/// library's traits: a Frame is not a Mapping, so `class_is_a("SkyFrame",
/// "Mapping")` is `Some(false)`, where in the C library every Frame is a
/// Mapping.
/// A FrameSet (a Plot included) and a Region are both.
/// A [`CmpFrame`](crate::frames::CmpFrame), which transforms as a component of
/// a compound Frame, is a Frame here and not a Mapping, as its C subclass
/// SpecFluxFrame is.
///
/// # See also
///
/// - `astIsA<Class>`, one function per class `<Class>`.
#[doc(alias = "astIsA")]
pub fn class_is_a(class: &str, ancestor: &str) -> Option<bool> {
    parents(class)?;
    parents(ancestor)?;
    Some(derives_from(class, ancestor))
}

/// Every AST class and its parents, as [`class_is_a`] follows them.
#[doc(hidden)]
pub fn class_parents() -> impl Iterator<Item = (&'static str, &'static [&'static str])> {
    CLASSES.iter().copied()
}
