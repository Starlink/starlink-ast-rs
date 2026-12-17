// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The attributes of the Mapping classes that have their own: each class's
//! functions handle its names and pass any other to the Mapping link,
//! `mapping::real_mapping_set` and its siblings, as C's pass them to their
//! parent class.
// C: SetAttrib, GetAttrib, TestAttrib and ClearAttrib in each class's file.

use super::mapping::{real_mapping_clear, real_mapping_get, real_mapping_set, real_mapping_test};
use super::{double_value, fmt_double, fmt_int, int_value};
use crate::error::AstResult;
use crate::mappings::{LutInterp, LutMap, ZoomMap};

// ---------------------------------------------------------------------------
// ZoomMap
// C: zoommap.c.
// ---------------------------------------------------------------------------

/// ZoomMap's `SetAttrib`.
pub(crate) fn zoommap_set(map: &mut ZoomMap, setting: &str) -> AstResult<()> {
    if let Some(zoom) = double_value(setting, "zoom") {
        map.set_zoom(zoom)
    } else {
        real_mapping_set(map, setting)
    }
}

/// ZoomMap's `GetAttrib`.
pub(crate) fn zoommap_get(map: &ZoomMap, name: &str) -> AstResult<String> {
    match name {
        "zoom" => Ok(fmt_double(map.zoom())),
        _ => real_mapping_get(map, name),
    }
}

/// ZoomMap's `TestAttrib`.
pub(crate) fn zoommap_test(map: &ZoomMap, name: &str) -> AstResult<bool> {
    match name {
        "zoom" => Ok(map.test_zoom()),
        _ => real_mapping_test(map, name),
    }
}

/// ZoomMap's `ClearAttrib`.
pub(crate) fn zoommap_clear(map: &mut ZoomMap, name: &str) -> AstResult<()> {
    match name {
        "zoom" => {
            map.clear_zoom();
            Ok(())
        }
        _ => real_mapping_clear(map, name),
    }
}

// ---------------------------------------------------------------------------
// LutMap
// C: lutmap.c.
// ---------------------------------------------------------------------------

/// LutMap's `SetAttrib`. A `LutInterp` of 0 is linear interpolation and any
/// other value the nearest entry, as C's setter maps it.
pub(crate) fn lutmap_set(map: &mut LutMap, setting: &str) -> AstResult<()> {
    if let Some(interp) = int_value(setting, "lutinterp") {
        map.set_interp(if interp == 0 {
            LutInterp::Linear
        } else {
            LutInterp::Nearest
        });
        Ok(())
    } else if let Some(epsilon) = double_value(setting, "lutepsilon") {
        map.set_lut_epsilon(epsilon);
        Ok(())
    } else {
        real_mapping_set(map, setting)
    }
}

/// LutMap's `GetAttrib`.
pub(crate) fn lutmap_get(map: &LutMap, name: &str) -> AstResult<String> {
    match name {
        "lutinterp" => Ok(fmt_int(match map.interp() {
            LutInterp::Linear => 0,
            LutInterp::Nearest => 1,
        })),
        "lutepsilon" => Ok(fmt_double(map.lut_epsilon())),
        _ => real_mapping_get(map, name),
    }
}

/// LutMap's `TestAttrib`.
pub(crate) fn lutmap_test(map: &LutMap, name: &str) -> AstResult<bool> {
    match name {
        "lutinterp" => Ok(map.test_interp()),
        "lutepsilon" => Ok(map.test_lut_epsilon()),
        _ => real_mapping_test(map, name),
    }
}

/// LutMap's `ClearAttrib`.
pub(crate) fn lutmap_clear(map: &mut LutMap, name: &str) -> AstResult<()> {
    match name {
        "lutinterp" => map.clear_interp(),
        "lutepsilon" => map.clear_lut_epsilon(),
        _ => return real_mapping_clear(map, name),
    }
    Ok(())
}
