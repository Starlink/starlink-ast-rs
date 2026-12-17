// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The attributes of the Mapping classes that have their own: each class's
//! functions handle its names and pass any other to the Mapping link,
//! `mapping::real_mapping_set` and its siblings, as C's pass them to their
//! parent class.
// C: SetAttrib, GetAttrib, TestAttrib and ClearAttrib in each class's file.

use super::mapping::{real_mapping_clear, real_mapping_get, real_mapping_set, real_mapping_test};
use super::{double_value, fmt_double, fmt_int, int_value};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::mappings::{ChebyMap, LutInterp, LutMap, Mapping, MathMap, PolyMap, SphMap, ZoomMap};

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

// ---------------------------------------------------------------------------
// PolyMap, and ChebyMap, whose attributes are PolyMap's
// C: polymap.c; chebymap.c has no attribute functions of its own.
// ---------------------------------------------------------------------------

/// The accessors of the attributes a PolyMap and a ChebyMap share, so that
/// one chain serves both as C's PolyMap functions serve its subclass.
pub(crate) trait PolyAttributes: Mapping {
    fn class(&self) -> &'static str;
    fn iter_inverse(&self) -> bool;
    fn set_iter_inverse(&mut self, value: bool) -> AstResult<()>;
    fn test_iter_inverse(&self) -> bool;
    fn clear_iter_inverse(&mut self);
    fn niter_inverse(&self) -> usize;
    fn set_niter_inverse(&mut self, value: usize);
    fn test_niter_inverse(&self) -> bool;
    fn clear_niter_inverse(&mut self);
    fn tol_inverse(&self) -> f64;
    fn set_tol_inverse(&mut self, value: f64) -> AstResult<()>;
    fn test_tol_inverse(&self) -> bool;
    fn clear_tol_inverse(&mut self);
}

macro_rules! poly_attributes {
    ($ty:ty, $class:literal) => {
        impl PolyAttributes for $ty {
            fn class(&self) -> &'static str {
                $class
            }
            fn iter_inverse(&self) -> bool {
                <$ty>::iter_inverse(self)
            }
            fn set_iter_inverse(&mut self, value: bool) -> AstResult<()> {
                <$ty>::set_iter_inverse(self, value)
            }
            fn test_iter_inverse(&self) -> bool {
                <$ty>::test_iter_inverse(self)
            }
            fn clear_iter_inverse(&mut self) {
                <$ty>::clear_iter_inverse(self)
            }
            fn niter_inverse(&self) -> usize {
                <$ty>::niter_inverse(self)
            }
            fn set_niter_inverse(&mut self, value: usize) {
                <$ty>::set_niter_inverse(self, value)
            }
            fn test_niter_inverse(&self) -> bool {
                <$ty>::test_niter_inverse(self)
            }
            fn clear_niter_inverse(&mut self) {
                <$ty>::clear_niter_inverse(self)
            }
            fn tol_inverse(&self) -> f64 {
                <$ty>::tol_inverse(self)
            }
            fn set_tol_inverse(&mut self, value: f64) -> AstResult<()> {
                <$ty>::set_tol_inverse(self, value)
            }
            fn test_tol_inverse(&self) -> bool {
                <$ty>::test_tol_inverse(self)
            }
            fn clear_tol_inverse(&mut self) {
                <$ty>::clear_tol_inverse(self)
            }
        }
    };
}

poly_attributes!(PolyMap, "PolyMap");
poly_attributes!(ChebyMap, "ChebyMap");

/// PolyMap's `SetAttrib`. `IterInverse` is set from any integer, non-zero
/// being true; a negative `NiterInverse` is refused here, as C's setter
/// refuses it, since the typed setter cannot be given one.
pub(crate) fn poly_set<P: PolyAttributes>(map: &mut P, setting: &str) -> AstResult<()> {
    if let Some(iter) = int_value(setting, "iterinverse") {
        map.set_iter_inverse(iter != 0)
    } else if let Some(niter) = int_value(setting, "niterinverse") {
        let Ok(niter) = usize::try_from(niter) else {
            return Err(AstError::new(
                ErrorCode::Attin,
                format!(
                    "astSetNiterInverse({}): Invalid value {niter} supplied for \
                     NiterInverse (must be zero or positive).",
                    map.class()
                ),
            ));
        };
        map.set_niter_inverse(niter);
        Ok(())
    } else if let Some(tol) = double_value(setting, "tolinverse") {
        map.set_tol_inverse(tol)
    } else {
        real_mapping_set(map, setting)
    }
}

/// PolyMap's `GetAttrib`.
pub(crate) fn poly_get<P: PolyAttributes>(map: &P, name: &str) -> AstResult<String> {
    match name {
        "iterinverse" => Ok(fmt_int(i32::from(map.iter_inverse()))),
        "niterinverse" => Ok(map.niter_inverse().to_string()),
        "tolinverse" => Ok(fmt_double(map.tol_inverse())),
        _ => real_mapping_get(map, name),
    }
}

/// PolyMap's `TestAttrib`.
pub(crate) fn poly_test<P: PolyAttributes>(map: &P, name: &str) -> AstResult<bool> {
    match name {
        "iterinverse" => Ok(map.test_iter_inverse()),
        "niterinverse" => Ok(map.test_niter_inverse()),
        "tolinverse" => Ok(map.test_tol_inverse()),
        _ => real_mapping_test(map, name),
    }
}

/// PolyMap's `ClearAttrib`.
pub(crate) fn poly_clear<P: PolyAttributes>(map: &mut P, name: &str) -> AstResult<()> {
    match name {
        "iterinverse" => map.clear_iter_inverse(),
        "niterinverse" => map.clear_niter_inverse(),
        "tolinverse" => map.clear_tol_inverse(),
        _ => return real_mapping_clear(map, name),
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// SphMap
// C: sphmap.c.
// ---------------------------------------------------------------------------

/// SphMap's `SetAttrib`. `UnitRadius` is set from any integer, non-zero
/// being true.
pub(crate) fn sphmap_set(map: &mut SphMap, setting: &str) -> AstResult<()> {
    if let Some(unit) = int_value(setting, "unitradius") {
        map.set_unit_radius(unit != 0);
        Ok(())
    } else if let Some(long) = double_value(setting, "polarlong") {
        map.set_polar_long(long);
        Ok(())
    } else {
        real_mapping_set(map, setting)
    }
}

/// SphMap's `GetAttrib`.
pub(crate) fn sphmap_get(map: &SphMap, name: &str) -> AstResult<String> {
    match name {
        "unitradius" => Ok(fmt_int(i32::from(map.unit_radius()))),
        "polarlong" => Ok(fmt_double(map.polar_long())),
        _ => real_mapping_get(map, name),
    }
}

/// SphMap's `TestAttrib`.
pub(crate) fn sphmap_test(map: &SphMap, name: &str) -> AstResult<bool> {
    match name {
        "unitradius" => Ok(map.test_unit_radius()),
        "polarlong" => Ok(map.test_polar_long()),
        _ => real_mapping_test(map, name),
    }
}

/// SphMap's `ClearAttrib`.
pub(crate) fn sphmap_clear(map: &mut SphMap, name: &str) -> AstResult<()> {
    match name {
        "unitradius" => map.clear_unit_radius(),
        "polarlong" => map.clear_polar_long(),
        _ => return real_mapping_clear(map, name),
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// MathMap
// C: mathmap.c.
// ---------------------------------------------------------------------------

/// MathMap's `SetAttrib`. `SimpFI` and `SimpIF` are set from any integer,
/// non-zero being true.
pub(crate) fn mathmap_set(map: &mut MathMap, setting: &str) -> AstResult<()> {
    if let Some(seed) = int_value(setting, "seed") {
        map.set_seed(seed);
    } else if let Some(simp) = int_value(setting, "simpfi") {
        map.set_simp_fi(simp != 0);
    } else if let Some(simp) = int_value(setting, "simpif") {
        map.set_simp_if(simp != 0);
    } else {
        return real_mapping_set(map, setting);
    }
    Ok(())
}

/// MathMap's `GetAttrib`.
pub(crate) fn mathmap_get(map: &MathMap, name: &str) -> AstResult<String> {
    match name {
        "seed" => Ok(fmt_int(map.seed())),
        "simpfi" => Ok(fmt_int(i32::from(map.simp_fi()))),
        "simpif" => Ok(fmt_int(i32::from(map.simp_if()))),
        _ => real_mapping_get(map, name),
    }
}

/// MathMap's `TestAttrib`.
pub(crate) fn mathmap_test(map: &MathMap, name: &str) -> AstResult<bool> {
    match name {
        "seed" => Ok(map.test_seed()),
        "simpfi" => Ok(map.test_simp_fi()),
        "simpif" => Ok(map.test_simp_if()),
        _ => real_mapping_test(map, name),
    }
}

/// MathMap's `ClearAttrib`.
pub(crate) fn mathmap_clear(map: &mut MathMap, name: &str) -> AstResult<()> {
    match name {
        "seed" => map.clear_seed(),
        "simpfi" => map.clear_simp_fi(),
        "simpif" => map.clear_simp_if(),
        _ => return real_mapping_clear(map, name),
    }
    Ok(())
}
