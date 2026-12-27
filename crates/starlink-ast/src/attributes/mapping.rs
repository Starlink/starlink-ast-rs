// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The Mapping attributes: Invert and Report, and the read-only Nin, Nout,
//! IsLinear, IsSimple, TranForward and TranInverse.
//!
//! Two chains end here. The first, `mapping_set` and its siblings, serves a
//! Frame. In C every Frame is a Mapping, the unit transformation between its
//! own axes, so it has these attributes. A Frame here is not a Mapping and
//! stores no Mapping flags, so the read-only ones are given the values C
//! gives for a Frame, Invert and Report read as unset, and setting or
//! clearing either of those is an error. A FrameSet or a Plot is a Mapping,
//! and handles these names itself before they reach this file.
//!
//! The second, `real_mapping_set` and its siblings, serves a Mapping that is
//! not a Frame, which stores the flags and answers the read-only names from
//! its own transformation. Its Object link reads and writes the Mapping's
//! ID and Ident. A Mapping stores no UseDefs, which no Mapping reads: it
//! reads as its default, 1, and unset, and setting or clearing it is an
//! error.
// C: mapping.c SetAttrib, GetAttrib, TestAttrib and ClearAttrib, whose
// parent is Object.

use super::object::{ObjectAttrs, ObjectRead, object_clear, object_get, object_set, object_test};
use super::{fmt_int, int_value, is_read_only, not_stored, read_only_clear, read_only_set};
use crate::error::AstResult;
use crate::frames::Frame;
use crate::mappings::Mapping;

/// The read-only attributes of a Mapping.
const READ_ONLY: [&str; 6] = [
    "nin",
    "nout",
    "islinear",
    "issimple",
    "tranforward",
    "traninverse",
];

/// Mapping's `SetAttrib` for a Frame.
pub(crate) fn mapping_set<F: Frame + ?Sized>(frame: &mut F, setting: &str) -> AstResult<()> {
    if int_value(setting, "invert").is_some() {
        Err(not_stored("astSet", "Invert", frame.attr_class()))
    } else if int_value(setting, "report").is_some() {
        Err(not_stored("astSet", "Report", frame.attr_class()))
    } else if READ_ONLY.iter().any(|name| is_read_only(setting, name)) {
        Err(read_only_set(setting, frame.attr_class()))
    } else {
        object_set(frame, setting)
    }
}

/// Mapping's `GetAttrib` for a Frame.
pub(crate) fn mapping_get<F: Frame + ?Sized>(frame: &F, name: &str) -> AstResult<String> {
    // A Frame's transformation is the identity between its axes: linear,
    // defined both ways, and never marked as simplified.
    let naxes = i32::try_from(frame.naxes()).unwrap_or(i32::MAX);
    match name {
        "invert" | "report" | "issimple" => Ok(fmt_int(0)),
        "islinear" | "tranforward" | "traninverse" => Ok(fmt_int(1)),
        "nin" | "nout" => Ok(fmt_int(naxes)),
        _ => object_get(frame, name),
    }
}

/// Mapping's `TestAttrib` for a Frame.
pub(crate) fn mapping_test<F: Frame + ?Sized>(frame: &F, name: &str) -> AstResult<bool> {
    match name {
        "invert" | "report" => Ok(false),
        _ if READ_ONLY.contains(&name) => Ok(false),
        _ => object_test(frame, name),
    }
}

/// Mapping's `ClearAttrib` for a Frame.
pub(crate) fn mapping_clear<F: Frame + ?Sized>(frame: &mut F, name: &str) -> AstResult<()> {
    match name {
        "invert" => Err(not_stored("astClear", "Invert", frame.attr_class())),
        "report" => Err(not_stored("astClear", "Report", frame.attr_class())),
        _ if READ_ONLY.contains(&name) => Err(read_only_clear(name, frame.attr_class())),
        _ => object_clear(frame, name),
    }
}

/// The class of a Mapping, which is its Class attribute and the name the
/// attribute functions' errors give.
pub(crate) fn mapping_attr_class<M: Mapping + ?Sized>(mapping: &M) -> &'static str {
    crate::serial::mapping_any_class_name(mapping.as_any())
}

/// The not-yet-supported error of `method` when `mapping` is a Region,
/// whose attributes have no chain yet.
pub(crate) fn region_unsupported<M: Mapping + ?Sized>(mapping: &M, method: &str) -> AstResult<()> {
    if crate::regions::any_as_region(mapping.as_any()).is_some() {
        Err(super::not_supported(method, mapping_attr_class(mapping)))
    } else {
        Ok(())
    }
}

/// A Mapping as the Object functions read it.
struct MappingObject<'a, M: ?Sized>(&'a M);

/// A Mapping as the Object functions change it.
struct MappingObjectMut<'a, M: ?Sized>(&'a mut M);

macro_rules! mapping_object_read {
    ($ty:ident) => {
        impl<M: Mapping + ?Sized> ObjectRead for $ty<'_, M> {
            fn obj_class(&self) -> &'static str {
                mapping_attr_class(&*self.0)
            }
            fn obj_id(&self) -> String {
                self.0.id().to_string()
            }
            fn obj_test_id(&self) -> bool {
                self.0.test_id()
            }
            fn obj_ident(&self) -> String {
                self.0.ident().to_string()
            }
            fn obj_test_ident(&self) -> bool {
                self.0.test_ident()
            }
            fn obj_use_defs(&self) -> bool {
                true
            }
            fn obj_test_use_defs(&self) -> bool {
                false
            }
        }
    };
}
mapping_object_read!(MappingObject);
mapping_object_read!(MappingObjectMut);

impl<M: Mapping + ?Sized> ObjectAttrs for MappingObjectMut<'_, M> {
    fn obj_set_id(&mut self, id: &str) -> AstResult<()> {
        self.0.set_id(id);
        Ok(())
    }
    fn obj_clear_id(&mut self) -> AstResult<()> {
        self.0.clear_id();
        Ok(())
    }
    fn obj_set_ident(&mut self, ident: &str) -> AstResult<()> {
        self.0.set_ident(ident);
        Ok(())
    }
    fn obj_clear_ident(&mut self) -> AstResult<()> {
        self.0.clear_ident();
        Ok(())
    }
    fn obj_set_use_defs(&mut self, _value: bool) -> AstResult<()> {
        Err(not_stored("astSet", "UseDefs", self.obj_class()))
    }
    fn obj_clear_use_defs(&mut self) -> AstResult<()> {
        Err(not_stored("astClear", "UseDefs", self.obj_class()))
    }
}

/// Mapping's `SetAttrib` for a Mapping that is not a Frame.
pub(crate) fn real_mapping_set<M: Mapping + ?Sized>(
    mapping: &mut M,
    setting: &str,
) -> AstResult<()> {
    if let Some(v) = int_value(setting, "invert") {
        mapping.set_invert(v != 0);
        Ok(())
    } else if let Some(v) = int_value(setting, "report") {
        mapping.set_report(v != 0);
        Ok(())
    } else if READ_ONLY.iter().any(|name| is_read_only(setting, name)) {
        Err(read_only_set(setting, mapping_attr_class(mapping)))
    } else {
        object_set(&mut MappingObjectMut(mapping), setting)
    }
}

/// Mapping's `GetAttrib` for a Mapping that is not a Frame.
pub(crate) fn real_mapping_get<M: Mapping + ?Sized>(mapping: &M, name: &str) -> AstResult<String> {
    let flag = |value: bool| Ok(fmt_int(i32::from(value)));
    let count = |value: usize| Ok(fmt_int(i32::try_from(value).unwrap_or(i32::MAX)));
    match name {
        "invert" => flag(mapping.is_inverted()),
        "islinear" => flag(mapping.is_linear()),
        "issimple" => flag(mapping.has_been_simplified()),
        "nin" => count(mapping.nin()),
        "nout" => count(mapping.nout()),
        "report" => flag(mapping.report()),
        "tranforward" => flag(mapping.has_forward()),
        "traninverse" => flag(mapping.has_inverse()),
        _ => object_get(&MappingObject(mapping), name),
    }
}

/// Mapping's `TestAttrib` for a Mapping that is not a Frame.
pub(crate) fn real_mapping_test<M: Mapping + ?Sized>(mapping: &M, name: &str) -> AstResult<bool> {
    match name {
        "invert" => Ok(mapping.test_invert()),
        "report" => Ok(mapping.test_report()),
        _ if READ_ONLY.contains(&name) => Ok(false),
        _ => object_test(&MappingObject(mapping), name),
    }
}

/// Mapping's `ClearAttrib` for a Mapping that is not a Frame.
pub(crate) fn real_mapping_clear<M: Mapping + ?Sized>(
    mapping: &mut M,
    name: &str,
) -> AstResult<()> {
    match name {
        "invert" => {
            mapping.clear_invert();
            Ok(())
        }
        "report" => {
            mapping.clear_report();
            Ok(())
        }
        _ if READ_ONLY.contains(&name) => Err(read_only_clear(name, mapping_attr_class(mapping))),
        _ => object_clear(&mut MappingObjectMut(mapping), name),
    }
}
