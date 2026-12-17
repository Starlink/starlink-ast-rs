// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The attributes of the Mapping classes that have their own: each class's
//! functions handle its names and pass any other to the Mapping link,
//! `mapping::real_mapping_set` and its siblings, as C's pass them to their
//! parent class.
// C: SetAttrib, GetAttrib, TestAttrib and ClearAttrib in each class's file.

use super::mapping::{real_mapping_clear, real_mapping_get, real_mapping_set, real_mapping_test};
use super::{
    axis_double_value, axis_name, double_value, fmt_double, fmt_int, int_value, is_read_only,
    read_only_clear, read_only_set, scan_whole, string_value,
};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::mappings::{
    ChebyMap, GrismMap, IntraMap, LutInterp, LutMap, Mapping, MathMap, PcdMap, PolyMap, SphMap,
    SplineMap, WcsMap, ZoomMap,
};
use crate::wcslib::WcsProjection;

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

// ---------------------------------------------------------------------------
// PcdMap
// C: pcdmap.c.
// ---------------------------------------------------------------------------

/// The 1-based `PcdCen` axis a name gives, checked as the function `method`
/// checks it.
fn pcd_axis(axis: i32, method: &str) -> AstResult<usize> {
    usize::try_from(axis)
        .ok()
        .filter(|axis| (1..=2).contains(axis))
        .ok_or_else(|| PcdMap::pcd_cen_invalid(method, axis))
}

/// PcdMap's `SetAttrib`. `PcdCen` without an axis sets both axes.
pub(crate) fn pcdmap_set(map: &mut PcdMap, setting: &str) -> AstResult<()> {
    if let Some(disc) = double_value(setting, "disco") {
        map.set_disc(disc);
        Ok(())
    } else if let Some((axis, value)) = axis_double_value(setting, "pcdcen") {
        map.set_pcd_cen(pcd_axis(axis, "astSetPcdCen")?, value)
    } else if let Some(value) = double_value(setting, "pcdcen") {
        map.set_pcd_cen(1, value)?;
        map.set_pcd_cen(2, value)
    } else {
        real_mapping_set(map, setting)
    }
}

/// PcdMap's `GetAttrib`. `PcdCen` without an axis is the first axis's.
pub(crate) fn pcdmap_get(map: &PcdMap, name: &str) -> AstResult<String> {
    if name == "disco" {
        Ok(fmt_double(map.disc()))
    } else if let Some(axis) = axis_name(name, "pcdcen") {
        Ok(fmt_double(
            map.pcdcen()[pcd_axis(axis, "astGetPcdCen")? - 1],
        ))
    } else if name == "pcdcen" {
        Ok(fmt_double(map.pcdcen()[0]))
    } else {
        real_mapping_get(map, name)
    }
}

/// PcdMap's `TestAttrib`. `PcdCen` without an axis tests the first axis.
pub(crate) fn pcdmap_test(map: &PcdMap, name: &str) -> AstResult<bool> {
    if name == "disco" {
        Ok(map.test_disc())
    } else if name == "pcdcen" {
        map.test_pcd_cen(1)
    } else if let Some(axis) = axis_name(name, "pcdcen") {
        map.test_pcd_cen(pcd_axis(axis, "astTestPcdCen")?)
    } else {
        real_mapping_test(map, name)
    }
}

/// PcdMap's `ClearAttrib`. `PcdCen` without an axis clears both axes.
pub(crate) fn pcdmap_clear(map: &mut PcdMap, name: &str) -> AstResult<()> {
    if let Some(axis) = axis_name(name, "pcdcen") {
        map.clear_pcd_cen(pcd_axis(axis, "astClearPcdCen")?)
    } else if name == "pcdcen" {
        map.clear_pcd_cen(1)?;
        map.clear_pcd_cen(2)
    } else if name == "disco" {
        map.clear_disc();
        Ok(())
    } else {
        real_mapping_clear(map, name)
    }
}

// ---------------------------------------------------------------------------
// GrismMap
// C: grismmap.c.
// ---------------------------------------------------------------------------

/// A GrismMap attribute's name and the setter a floating point value of it
/// goes to.
type GrismSetter = (&'static str, fn(&mut GrismMap, f64));

/// GrismMap's `SetAttrib`. Every value is read as floating point, and
/// `GrismM` is the integer C's conversion makes of it, truncated toward zero.
pub(crate) fn grismmap_set(map: &mut GrismMap, setting: &str) -> AstResult<()> {
    // C converts the double to int implicitly; for a value outside the int
    // range, or NaN, that is undefined. Rust's saturating `as` gives what the
    // conversion gives on arm64; on x86-64 C gives INT_MIN for those values,
    // where the port gives INT_MAX or 0.
    let setters: [GrismSetter; 8] = [
        ("grismnr", GrismMap::set_grism_nr),
        ("grismnrp", GrismMap::set_grism_nrp),
        ("grismwaver", GrismMap::set_grism_wave_r),
        ("grismalpha", GrismMap::set_grism_alpha),
        ("grismg", GrismMap::set_grism_g),
        ("grismm", |map, value| map.set_grism_m(value as i32)),
        ("grismeps", GrismMap::set_grism_eps),
        ("grismtheta", GrismMap::set_grism_theta),
    ];
    for (name, set) in setters {
        if let Some(value) = double_value(setting, name) {
            set(map, value);
            return Ok(());
        }
    }
    real_mapping_set(map, setting)
}

/// GrismMap's `GetAttrib`; `GrismM` is formatted as floating point, as C
/// formats it.
pub(crate) fn grismmap_get(map: &GrismMap, name: &str) -> AstResult<String> {
    let value = match name {
        "grismnr" => map.grism_nr(),
        "grismnrp" => map.grism_nrp(),
        "grismwaver" => map.grism_wave_r(),
        "grismalpha" => map.grism_alpha(),
        "grismg" => map.grism_g(),
        "grismm" => f64::from(map.grism_m()),
        "grismeps" => map.grism_eps(),
        "grismtheta" => map.grism_theta(),
        _ => return real_mapping_get(map, name),
    };
    Ok(fmt_double(value))
}

/// GrismMap's `TestAttrib`.
pub(crate) fn grismmap_test(map: &GrismMap, name: &str) -> AstResult<bool> {
    match name {
        "grismnr" => Ok(map.test_grism_nr()),
        "grismnrp" => Ok(map.test_grism_nrp()),
        "grismwaver" => Ok(map.test_grism_wave_r()),
        "grismalpha" => Ok(map.test_grism_alpha()),
        "grismg" => Ok(map.test_grism_g()),
        "grismm" => Ok(map.test_grism_m()),
        "grismeps" => Ok(map.test_grism_eps()),
        "grismtheta" => Ok(map.test_grism_theta()),
        _ => real_mapping_test(map, name),
    }
}

/// GrismMap's `ClearAttrib`.
pub(crate) fn grismmap_clear(map: &mut GrismMap, name: &str) -> AstResult<()> {
    match name {
        "grismnr" => map.clear_grism_nr(),
        "grismnrp" => map.clear_grism_nrp(),
        "grismwaver" => map.clear_grism_wave_r(),
        "grismalpha" => map.clear_grism_alpha(),
        "grismg" => map.clear_grism_g(),
        "grismm" => map.clear_grism_m(),
        "grismeps" => map.clear_grism_eps(),
        "grismtheta" => map.clear_grism_theta(),
        _ => return real_mapping_clear(map, name),
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// SplineMap
// C: splinemap.c.
// ---------------------------------------------------------------------------

/// SplineMap's read-only attributes: the orders and coefficient counts.
const SPLINE_READ_ONLY: [&str; 4] = ["splinekx", "splineky", "splinenx", "splineny"];

/// SplineMap's `SetAttrib`. `OutUnit` is set from any integer, non-zero being
/// true.
pub(crate) fn splinemap_set(map: &mut SplineMap, setting: &str) -> AstResult<()> {
    if let Some(niter) = int_value(setting, "invniter") {
        map.set_inv_niter(niter);
    } else if let Some(tol) = double_value(setting, "invtol") {
        map.set_inv_tol(tol);
    } else if let Some(unit) = int_value(setting, "outunit") {
        map.set_out_unit(unit != 0);
    } else if SPLINE_READ_ONLY
        .iter()
        .any(|name| is_read_only(setting, name))
    {
        return Err(read_only_set(setting, "SplineMap"));
    } else {
        return real_mapping_set(map, setting);
    }
    Ok(())
}

/// SplineMap's `GetAttrib`.
pub(crate) fn splinemap_get(map: &SplineMap, name: &str) -> AstResult<String> {
    let value = match name {
        "invniter" => map.inv_niter(),
        "invtol" => return Ok(fmt_double(map.inv_tol())),
        "outunit" => i32::from(map.out_unit()),
        "splinekx" => map.kx() as i32,
        "splineky" => map.ky() as i32,
        "splinenx" => map.nx() as i32,
        "splineny" => map.ny() as i32,
        _ => return real_mapping_get(map, name),
    };
    Ok(fmt_int(value))
}

/// SplineMap's `TestAttrib`; a read-only attribute is never set.
pub(crate) fn splinemap_test(map: &SplineMap, name: &str) -> AstResult<bool> {
    match name {
        "invniter" => Ok(map.test_inv_niter()),
        "invtol" => Ok(map.test_inv_tol()),
        "outunit" => Ok(map.test_out_unit()),
        _ if SPLINE_READ_ONLY.contains(&name) => Ok(false),
        _ => real_mapping_test(map, name),
    }
}

/// SplineMap's `ClearAttrib`.
pub(crate) fn splinemap_clear(map: &mut SplineMap, name: &str) -> AstResult<()> {
    match name {
        "invniter" => map.clear_inv_niter(),
        "invtol" => map.clear_inv_tol(),
        "outunit" => map.clear_out_unit(),
        _ if SPLINE_READ_ONLY.contains(&name) => {
            return Err(read_only_clear(name, "SplineMap"));
        }
        _ => return real_mapping_clear(map, name),
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// IntraMap
// C: intramap.c.
// ---------------------------------------------------------------------------

/// IntraMap's `SetAttrib`: `IntraFlag` is the whole of the setting after its
/// `=`.
pub(crate) fn intramap_set(map: &mut IntraMap, setting: &str) -> AstResult<()> {
    match string_value(setting, "intraflag") {
        Some(flag) => {
            map.set_intra_flag(flag);
            Ok(())
        }
        None => real_mapping_set(map, setting),
    }
}

/// IntraMap's `GetAttrib`; an unset `IntraFlag` reads as an empty string.
pub(crate) fn intramap_get(map: &IntraMap, name: &str) -> AstResult<String> {
    match name {
        "intraflag" => Ok(map.intra_flag().unwrap_or_default().to_string()),
        _ => real_mapping_get(map, name),
    }
}

/// IntraMap's `TestAttrib`.
pub(crate) fn intramap_test(map: &IntraMap, name: &str) -> AstResult<bool> {
    match name {
        "intraflag" => Ok(map.test_intra_flag()),
        _ => real_mapping_test(map, name),
    }
}

/// IntraMap's `ClearAttrib`.
pub(crate) fn intramap_clear(map: &mut IntraMap, name: &str) -> AstResult<()> {
    match name {
        "intraflag" => {
            map.clear_intra_flag();
            Ok(())
        }
        _ => real_mapping_clear(map, name),
    }
}

// ---------------------------------------------------------------------------
// WcsMap
// C: wcsmap.c.
// ---------------------------------------------------------------------------

/// The C library's number for each projection, from 1, in the order of its
/// `AST__AZP` to `AST__XPH`; any other is `AST__WCSBAD`, 32.
fn wcs_type(proj: WcsProjection) -> i32 {
    use WcsProjection::*;
    const ORDER: [WcsProjection; 31] = [
        Azp, Szp, Tan, Stg, Sin, Arc, Zpn, Zea, Air, Cyp, Cea, Car, Mer, Sfl, Par, Mol, Ait, Cop,
        Coe, Cod, Coo, Bon, Pco, Tsc, Csc, Qsc, Ncp, Gls, Tpn, Hpx, Xph,
    ];
    ORDER
        .iter()
        .position(|&p| p == proj)
        .map_or(32, |i| i as i32 + 1)
}

/// The 1-based axis and parameter index of `"pv%d_%d"` with the `%n` and
/// any value conversions `rest` adds, read whole.
fn pv_scan(text: &str, rest: &str, nfield: i32) -> Option<super::Scan> {
    if !text.starts_with("pv") {
        return None;
    }
    scan_whole(text, &format!("pv%d_%d{rest}"), nfield)
}

/// A PV set through C's `astSetPV`, with its checks and messages.
fn wcs_set_pv(map: &mut WcsMap, axis: i32, m: i32, value: f64) -> AstResult<()> {
    let (axis, m) = (i64::from(axis), i64::from(m));
    if !map.pv_in_range("astSetPV", axis, m)? {
        return Err(map.pv_param_invalid("astSetPV", axis, m));
    }
    map.set_pv(axis as usize, m as usize, value)
}

/// A PV read through C's `astGetPV`.
fn wcs_get_pv(map: &WcsMap, axis: i32, m: i32) -> AstResult<String> {
    let (axis, m) = (i64::from(axis), i64::from(m));
    if !map.pv_in_range("astGetPV", axis, m)? {
        return Err(map.pv_param_invalid("astGetPV", axis, m));
    }
    Ok(fmt_double(map.get_pv(axis as usize, m as usize)?))
}

/// A PV tested through C's `astTestPV`: a parameter index out of range is
/// unset.
fn wcs_test_pv(map: &WcsMap, axis: i32, m: i32) -> AstResult<bool> {
    let (axis, m) = (i64::from(axis), i64::from(m));
    Ok(map.pv_in_range("astTestPV", axis, m)? && map.test_pv(axis as usize, m as usize))
}

/// A PV cleared through C's `astClearPV`: a parameter index out of range is
/// left alone.
fn wcs_clear_pv(map: &mut WcsMap, axis: i32, m: i32) -> AstResult<()> {
    let (axis, m) = (i64::from(axis), i64::from(m));
    if map.pv_in_range("astClearPV", axis, m)? {
        map.clear_pv(axis as usize, m as usize)?;
    }
    Ok(())
}

/// WcsMap's read-only attributes without an index.
const WCS_READ_ONLY: [&str; 3] = ["wcstype", "natlat", "natlon"];

/// WcsMap's `SetAttrib`: `PVi_m`, and `ProjP(m)`, a parameter of the latitude
/// axis.
pub(crate) fn wcsmap_set(map: &mut WcsMap, setting: &str) -> AstResult<()> {
    if let Some((m, value)) = axis_double_value(setting, "projp") {
        let latax = map.latax() as i32;
        wcs_set_pv(map, latax, m, value)
    } else if let Some(scan) = pv_scan(setting, "= %lg %n", 3) {
        wcs_set_pv(map, scan.int(0), scan.int(1), scan.double(2))
    } else if WCS_READ_ONLY.iter().any(|name| is_read_only(setting, name))
        || scan_whole(setting, "wcsaxis(%d)=%*[^\n]%n", 1).is_some()
    {
        Err(read_only_set(setting, "WcsMap"))
    } else {
        real_mapping_set(map, setting)
    }
}

/// WcsMap's `GetAttrib`. `PVMax(i)` and `WcsAxis(i)` can be read but are
/// not otherwise known by name.
pub(crate) fn wcsmap_get(map: &WcsMap, name: &str) -> AstResult<String> {
    if let Some(m) = axis_name(name, "projp") {
        wcs_get_pv(map, map.latax() as i32, m)
    } else if let Some(scan) = pv_scan(name, "%n", 2) {
        wcs_get_pv(map, scan.int(0), scan.int(1))
    } else if name == "wcstype" {
        Ok(fmt_int(wcs_type(map.projection())))
    } else if let Some(axis) = axis_name(name, "pvmax") {
        let naxes = map.nin();
        match usize::try_from(axis)
            .ok()
            .filter(|a| (1..=naxes).contains(a))
        {
            Some(axis) => Ok(map.pv_max_c(axis).to_string()),
            None => Err(AstError::new(
                ErrorCode::Axiin,
                format!(
                    "astGetPVMax(WcsMap): Axis index ({axis}) is invalid in attribute \
                     PVMax({axis})  - it should be in the range 1 to {naxes}."
                ),
            )),
        }
    } else if name == "natlat" {
        Ok(fmt_double(map.nat_lat()))
    } else if name == "natlon" {
        Ok(fmt_double(map.nat_lon()))
    } else if let Some(axis) = axis_name(name, "wcsaxis") {
        match axis {
            1 => Ok(fmt_int(map.lonax() as i32)),
            2 => Ok(fmt_int(map.latax() as i32)),
            _ => Err(AstError::new(
                ErrorCode::Axiin,
                format!(
                    "astGetWcsAxis(WcsMap): Index ({axis}) is invalid for attribute WcsAxis - \
                     it should be in the range 1 to 2."
                ),
            )),
        }
    } else {
        real_mapping_get(map, name)
    }
}

/// WcsMap's `TestAttrib`; a read-only attribute is never set, and
/// `WcsAxis(i)` is answered for any index.
pub(crate) fn wcsmap_test(map: &WcsMap, name: &str) -> AstResult<bool> {
    if let Some(m) = axis_name(name, "projp") {
        wcs_test_pv(map, map.latax() as i32, m)
    } else if let Some(scan) = pv_scan(name, "%n", 2) {
        wcs_test_pv(map, scan.int(0), scan.int(1))
    } else if WCS_READ_ONLY.contains(&name) || axis_name(name, "wcsaxis").is_some() {
        Ok(false)
    } else {
        real_mapping_test(map, name)
    }
}

/// WcsMap's `ClearAttrib`. C looks for `prpjp(m)` here rather than
/// `projp(m)`, so a `ProjP` cannot be cleared by name, and `PrPjP(m)` clears
/// the latitude axis's parameter `m`.
pub(crate) fn wcsmap_clear(map: &mut WcsMap, name: &str) -> AstResult<()> {
    // C: the misspelt name is wcsmap.c ClearAttrib's, and is mirrored so that
    // a string clears what the C library clears.
    if let Some(m) = axis_name(name, "prpjp") {
        let latax = map.latax() as i32;
        wcs_clear_pv(map, latax, m)
    } else if let Some(scan) = pv_scan(name, "%n", 2) {
        wcs_clear_pv(map, scan.int(0), scan.int(1))
    } else if axis_name(name, "wcsaxis").is_some() || WCS_READ_ONLY.contains(&name) {
        Err(read_only_clear(name, "WcsMap"))
    } else {
        real_mapping_clear(map, name)
    }
}
