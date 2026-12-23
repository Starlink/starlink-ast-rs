// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The writer of a Mapping, and the writers of the Mapping classes ASDF
//! holds.
//!
//! A Mapping whose associated KeyMap describes the ASDF transform it stands
//! in for (a `divide` or a `fitswcs_imaging` read from ASDF, or a sequence
//! of Mappings that one transform describes) is written as that transform.
//! Any other is written by the writer of its class: a CmpMap as a `compose`
//! or `concatenate` of its components, a TranMap as the transform of its
//! forward Mapping with the inverse Mapping as its custom inverse, a UnitMap
//! as an `identity`, a ZoomMap as a `scale`, a ShiftMap as a `shift`, a
//! WinMap as a `scale` and a `shift` or an `affine`, a MatrixMap of two axes
//! as an `affine`, a PermMap as a `remap_axes` or with `constant`s, a PolyMap
//! or ChebyMap of at most two inputs and outputs as polynomials, a WcsMap as
//! a sky projection and a SphMap as a `spherical_cartesian`.
//! A Mapping of one of these classes with more axes than the transform holds
//! is written as a `concatenate` of the transforms of its first axes and of
//! the rest.
//! Any other Mapping, and a Mapping of these classes that ASDF cannot hold,
//! cannot be written.
//!
//! The sky projections and the `spherical_cartesian` work in degrees, where
//! the Mappings work in radians, so each is written between scalings named
//! `AST__DR2D` and `AST__DD2R` that convert between the two.

// C: yamlchan.c at 7e348462: `WriteMapping` (:17891) and the writers it
// dispatches to, in its order: `WriteProxy` (:18634) with
// `WriteProxyRotate3d` (:18545), `WriteProxyAffine` (:18562),
// `WriteProxyDivide` (:18577) and `WriteProxyFitswcsImaging` (:18600);
// `WriteCmpMap` (:17667), `WriteTranMap` (:18846), `WriteUnitMap` (:18957),
// `WriteZoomMap` (:21073), `WriteShiftMap` (:18754), `WriteWinMap` (:19461),
// `WriteMatrixMap` (:18007), `WritePermMap` (:18090), `WritePolyMap`
// (:18333), `WriteWcsMap` (:19254) and `WriteSphMap` (:20978); and `AddR2D`
// (:2485).
//
// C's `astOK` checks become `?`: an error ends the write at once.
//
// Where C passes a NULL KeyMap to `WriteAsdfCompose` or
// `WriteAsdfConcatenate`, its `astIsAKeyMap( NULL )` reports an invalid
// Object pointer; `keymap_part` gives that error.

use super::leaf::{
    wcsmap_asdf_params, write_asdf_affine, write_asdf_compose, write_asdf_concatenate,
    write_asdf_constant, write_asdf_divide, write_asdf_fitswcs_imaging, write_asdf_identity,
    write_asdf_polynomial, write_asdf_projection, write_asdf_remap_axes, write_asdf_rotate3d,
    write_asdf_scale, write_asdf_shift, write_asdf_spherical_cartesian,
};
use super::patterns::{Matched, is_asdf_transform, lost_inverse, write_chain};
use super::tree::get_name;
use super::{Ahead, Inverse, MapRef, Part, Proxy, Tree, Writer, null_object_error};
use crate::channel::yamlchan::asdf::{DD2R, DR2D, c_int, check_ncoord};
use crate::constants::BAD_VALUE;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::keymap::KeyMap;
use crate::mappings::{
    ChebyMap, CmpMap, Composition, DynMapping, Mapping, MatrixMap, PermMap, PolyMap, PolyTerm,
    ShiftMap, SphMap, TranMap, UnitMap, WcsMap, WinMap, ZoomMap,
};
use std::rc::Rc;

/// The key of the associated KeyMap entry naming the ASDF transform a
/// Mapping stands in for.
const PROXY_TYPE: &str = "PROXY_TYPE";

/// The Ident of the Mapping a `fitswcs_imaging` is read as, which is not
/// written as the transform's name.
// C: FITSWCS_IDENT.
const FITSWCS_IDENT: &str = "fitswcs_imaging";

/// An internal error of a writer.
fn internal(what: &str) -> AstError {
    AstError::new(
        ErrorCode::Inter,
        format!("astWrite(YamlChan): {what} (internal AST programming error)."),
    )
}

/// `km` as a transform given to a writer, or the error C reports for the
/// NULL KeyMap it would pass.
fn keymap_part<'a>(km: Option<Tree>) -> AstResult<Part<'a>> {
    km.map(Part::KeyMap).ok_or_else(null_object_error)
}

/// `map` applied with the Invert `invert`: `None` if that is its own Invert,
/// else a clone with that Invert and `map`'s ID.
// C sets the Invert of the Mapping itself for the duration of the write,
// which keeps its ID; a clone does not inherit one.
pub(super) fn oriented(map: &dyn Mapping, invert: bool) -> Option<DynMapping> {
    (map.is_inverted() != invert).then(|| {
        let mut copy = map.clone_box();
        copy.set_invert(invert);
        if map.test_id() {
            copy.set_id(map.id());
        }
        copy
    })
}

/// A copy of the custom inverse `mapinv`, for a writer that may give it
/// back unused.
fn duplicate<'a>(mapinv: &Inverse<'a>) -> Inverse<'a> {
    mapinv.as_ref().map(|part| match part {
        Part::Mapping(map) => Part::Mapping(*map),
        Part::KeyMap(km) => Part::KeyMap(km.clone()),
        Part::Written(ahead) => Part::Written(Rc::clone(ahead)),
    })
}

/// The KeyMap of the ASDF transform of `map`, with the custom inverse
/// `mapinv` and the name `name` if given, or `None` if ASDF cannot hold it.
///
/// A Mapping whose associated KeyMap describes the transform it stands in
/// for is written as that transform; any other Mapping by the writer of its
/// class.
// C: WriteMapping (:17891).
pub(super) fn write_mapping(
    w: &mut Writer,
    map: MapRef<'_>,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    if let Some(ret) = write_proxy(w, map, &mapinv, name)? {
        return Ok(Some(ret));
    }
    let any = map.map.as_any();
    if let Some(m) = any.downcast_ref::<CmpMap>() {
        write_cmpmap(w, m, map.proxy, mapinv, name)
    } else if let Some(m) = any.downcast_ref::<TranMap>() {
        write_tranmap(w, m, mapinv, name)
    } else {
        write_other_mapping(w, map, mapinv, name)
    }
}

/// The KeyMap of the ASDF transform of `map`, a Mapping that is neither a
/// CmpMap nor a TranMap, as [`write_mapping`] gives it.
///
/// The writers of a CmpMap and a TranMap recurse through [`write_mapping`]
/// once for each level of the Mappings they hold, so the dispatch to the
/// other writers is kept out of its stack frame.
#[inline(never)]
fn write_other_mapping(
    w: &mut Writer,
    map: MapRef<'_>,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let any = map.map.as_any();
    if let Some(m) = any.downcast_ref::<UnitMap>() {
        write_unitmap(w, m, mapinv, name)
    } else if let Some(m) = any.downcast_ref::<ZoomMap>() {
        write_zoommap(w, m, mapinv, name)
    } else if let Some(m) = any.downcast_ref::<ShiftMap>() {
        write_shiftmap(w, m, mapinv, name)
    } else if let Some(m) = any.downcast_ref::<WinMap>() {
        write_winmap(w, m, mapinv, name)
    } else if let Some(m) = any.downcast_ref::<MatrixMap>() {
        write_matrixmap(w, m, mapinv, name)
    } else if let Some(m) = any.downcast_ref::<PermMap>() {
        write_permmap(w, m, map.proxy, mapinv, name)
    } else if let Some(m) = any.downcast_ref::<PolyMap>() {
        write_polymap(w, Poly::plain(m), map.proxy, mapinv, name)
    } else if let Some(m) = any.downcast_ref::<ChebyMap>() {
        write_polymap(w, Poly::chebyshev(m), map.proxy, mapinv, name)
    } else if let Some(m) = any.downcast_ref::<WcsMap>() {
        write_wcsmap(w, m, mapinv, name)
    } else if let Some(m) = any.downcast_ref::<SphMap>() {
        write_sphmap(w, m, mapinv, name)
    } else {
        Ok(None)
    }
}

/// The KeyMap of the ASDF transform the associated KeyMap of `map`
/// describes, or `None` if it has none, or describes none that can be
/// written.
///
/// # Errors
///
/// [`ErrorCode::Inter`] for a transform type the writers do not know.
// C: the test of WriteMapping (:17891) for an associated KeyMap holding
// PROXY_TYPE, and WriteProxy (:18634), which tests for the KeyMap again; the
// port tests once. Each handler is given a copy of the custom inverse, since
// `write_mapping` writes the Mapping by its class, with the same inverse,
// when a handler gives none: C passes the same pointer to both. Not inlined,
// so that its work is outside the stack frame of `write_mapping`, which
// recurses once for each level of a CmpMap.
#[inline(never)]
pub(super) fn write_proxy(
    w: &mut Writer,
    map: MapRef<'_>,
    mapinv: &Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let Some(km) = map.map.mapping_flags().assoc.get() else {
        return Ok(None);
    };
    if !km.map_has_key(PROXY_TYPE)? {
        return Ok(None);
    }
    let Some(proxy_type) = km.get_0c(PROXY_TYPE)? else {
        return Ok(None);
    };
    let name = get_name(w, name, map.map);
    match proxy_type.as_str() {
        "rotate3d" => write_proxy_rotate3d(w, km, duplicate(mapinv), name),
        "affine" => write_proxy_affine(w, km, duplicate(mapinv), name),
        "divide" => write_proxy_divide(w, km, map.map, duplicate(mapinv), name),
        "fitswcs_imaging" => write_proxy_fitswcs_imaging(w, km, map.map, duplicate(mapinv), name),
        _ => Err(AstError::new(
            ErrorCode::Inter,
            format!(
                "WriteProxy(YamlChan): KeyMap has unrecognised PROXY_TYPE \"{proxy_type}\" -- \
                 was it added to the proxy_writers table? (internal AST programming error)"
            ),
        )),
    }
}

/// The first `N` numbers of the entry `key` of `km`, or `None` if `km` has
/// no such entry.
// C: `astMapGet1D( km, key, N, &nval, values )`, which leaves the elements
// past the entry's length unset; the port reports an entry that is too
// short.
fn get_numbers<const N: usize>(km: &KeyMap, key: &str) -> AstResult<Option<[f64; N]>> {
    let Some(values) = km.get_1d(key)? else {
        return Ok(None);
    };
    let values: [f64; N] = values
        .get(..N)
        .and_then(|v| v.try_into().ok())
        .ok_or_else(|| internal(&format!("the ASDF summary entry {key} is too short")))?;
    Ok(Some(values))
}

/// A `rotate3d` by the Euler angles of the summary `km`, between scalings
/// from radians to degrees and back.
// C: WriteProxyRotate3d (:18545).
fn write_proxy_rotate3d(
    w: &mut Writer,
    km: &KeyMap,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let Some(angles) = get_numbers::<3>(km, "ANGLES")? else {
        return Ok(None);
    };
    let ret = write_asdf_rotate3d(w, angles, mapinv, name)?;
    // The rotate3d takes and gives degrees, and the Mappings beside it
    // radians.
    let ret = add_r2d(w, ret, true, true, 2)?;
    add_r2d(w, Some(ret), false, false, 2).map(Some)
}

/// An `affine` with the matrix and shift of the summary `km`.
// C: WriteProxyAffine (:18562). An ASDF affine has two axes.
fn write_proxy_affine(
    w: &mut Writer,
    km: &KeyMap,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let Some(shift) = get_numbers::<2>(km, "AFFINE_SHIFT")? else {
        return Ok(None);
    };
    let Some(matrix) = get_numbers::<4>(km, "AFFINE_MATRIX")? else {
        return Ok(None);
    };
    write_asdf_affine(w, 2, &matrix, Some(&shift), mapinv, name)
}

/// The Mapping held as the entry `key` of `km`, if there is one.
///
/// # Errors
///
/// [`ErrorCode::Inter`] if the entry holds an Object that is not a Mapping.
// C casts what `astMapGet0A` gives to a Mapping whatever it is.
fn get_mapping<'k>(km: &'k KeyMap, key: &str) -> AstResult<Option<&'k dyn Mapping>> {
    match km.object(key) {
        None => Ok(None),
        Some(obj) => obj
            .as_mapping()
            .map(Some)
            .ok_or_else(|| internal(&format!("the ASDF summary entry {key} is not a Mapping"))),
    }
}

/// A `divide` of the two Mappings of the summary `km`, or `None` if `map` is
/// inverted.
// C: WriteProxyDivide (:18577).
fn write_proxy_divide(
    w: &mut Writer,
    km: &KeyMap,
    map: &dyn Mapping,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    // The Mappings describe the forward direction, so an inverted Mapping is
    // written in some other way.
    if map.is_inverted() {
        return Ok(None);
    }
    let oa = get_mapping(km, "DIVIDE_MAPA")?;
    let ob = get_mapping(km, "DIVIDE_MAPB")?;
    let (Some(oa), Some(ob)) = (oa, ob) else {
        return Ok(None);
    };
    write_asdf_divide(w, MapRef::new(oa), MapRef::new(ob), mapinv, name)
}

/// A `fitswcs_imaging` with the parameters of the summary `km`, or `None`
/// if `map` is inverted.
// C: WriteProxyFitswcsImaging (:18600).
fn write_proxy_fitswcs_imaging(
    w: &mut Writer,
    km: &KeyMap,
    map: &dyn Mapping,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    // The parameters describe the transformation from pixels to the sky, so
    // an inverted Mapping is written in some other way.
    if map.is_inverted() {
        return Ok(None);
    }
    // The Ident a read gives the Mapping keeps it whole when it is
    // simplified, and is not the transform's name.
    let name = name.filter(|n| *n != FITSWCS_IDENT);
    let (Some(crpix), Some(crval), Some(cdelt), Some(pc)) = (
        get_numbers::<2>(km, "FITSWCS_CRPIX")?,
        get_numbers::<2>(km, "FITSWCS_CRVAL")?,
        get_numbers::<2>(km, "FITSWCS_CDELT")?,
        get_numbers::<4>(km, "FITSWCS_PC")?,
    ) else {
        return Ok(None);
    };
    let Some(proj) = get_mapping(km, "FITSWCS_PROJ")? else {
        return Ok(None);
    };
    // C casts the Object to a WcsMap whatever it is.
    let proj = proj
        .as_any()
        .downcast_ref::<WcsMap>()
        .ok_or_else(|| internal("the ASDF summary entry FITSWCS_PROJ is not a WcsMap"))?;
    write_asdf_fitswcs_imaging(w, &crpix, &crval, &cdelt, &pc, proj, mapinv, name)
}

/// The CmpMap `map`, of which `proxy` is what is known, as the one ASDF
/// transform it is a sequence of Mappings of, as a chain of transforms if it
/// holds such sequences among other Mappings, or else as the `compose` or
/// `concatenate` of its two components.
///
/// After a failed match the components whose Mappings were part of the
/// list searched, those that are CmpMaps combining their own two in the
/// same way and that may be simplified, are written knowing that they too
/// match nothing; any other component is matched when it is written.
/// A CmpMap that is one sequence whose transform cannot be written, a
/// `divide` whose transforms cannot be, is written as the `compose` or
/// `concatenate` of its components, and those that are CmpMaps are matched
/// in their turn.
// C: WriteCmpMap (:17667) with what IsAsdfTransform (:6492) does with what
// it finds. After a failed match `SetNotAsdf` (:13231) has stamped every
// CmpMap that `astMapList` expanded into the list searched (`Expanded`), for
// the Invert `map` gives it (or `map` was stamped already, and they with
// it); after a match of the whole whose transform gives NULL, nothing is
// stamped and C writes `map` itself, as the clone in `newmap`.
// The transform of the whole is given `name`, not the name of `map`, as C's
// WriteProxy names it from the new CmpMap.
fn write_cmpmap(
    w: &mut Writer,
    map: &CmpMap,
    proxy: Proxy,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let mut mapinv = mapinv;
    let components = match write_matched(w, map, proxy, &mut mapinv, name)? {
        Matching::Written(ret) => return Ok(ret),
        Matching::Components(components) => components,
    };
    let (parts, kind) = map.decompose();
    let held1 = oriented(parts.map1, parts.invert1);
    let held2 = oriented(parts.map2, parts.invert2);
    let map1 = held1.as_deref().unwrap_or(parts.map1);
    let map2 = held2.as_deref().unwrap_or(parts.map2);
    let not_asdf = |m: &dyn Mapping| match m.as_any().downcast_ref::<CmpMap>() {
        Some(held) if held.decompose().1 == kind && !held.do_not_simplify() => components,
        _ => Proxy::Unset,
    };
    let map1 = Part::Mapping(MapRef {
        map: map1,
        proxy: not_asdf(map1),
    });
    let map2 = Part::Mapping(MapRef {
        map: map2,
        proxy: not_asdf(map2),
    });
    let name = get_name(w, name, map);
    match kind {
        Composition::Series => write_asdf_compose(w, map1, map2, mapinv, name),
        Composition::Parallel => write_asdf_concatenate(w, map1, map2, mapinv, name),
    }
}

/// What [`write_matched`] did with a CmpMap.
enum Matching {
    /// It wrote the CmpMap, as this.
    Written(Option<Tree>),
    /// The CmpMap is to be written as the `compose` or `concatenate` of its
    /// components, those that are CmpMaps with this known of them.
    Components(Proxy),
}

/// Find the sequences of Mappings in the CmpMap `map`, of which `proxy` is
/// what is known, and write `map` as what they make of it, if they make
/// it more than the `compose` or `concatenate` of its components; `mapinv`
/// is taken if it is written.
///
/// Not inlined, so that its work is outside the stack frame of
/// [`write_cmpmap`], which recurses once for each level of a CmpMap.
#[inline(never)]
fn write_matched(
    w: &mut Writer,
    map: &CmpMap,
    proxy: Proxy,
    mapinv: &mut Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Matching> {
    match is_asdf_transform(map, proxy)? {
        Matched::Nothing => Ok(Matching::Components(Proxy::NotAsdf)),
        Matched::Chain(chain) => {
            let name = get_name(w, name, map);
            write_chain(w, *chain, mapinv.take(), name).map(Matching::Written)
        }
        Matched::Whole(whole) => {
            // `whole` is a new CmpMap of `map`'s Mappings, with no ID or
            // Ident, so the name is that of `map`.
            let name = get_name(w, name, map);
            match write_proxy(w, MapRef::new(whole.as_ref()), mapinv, name)? {
                Some(ret) => Ok(Matching::Written(Some(ret))),
                None => Ok(Matching::Components(Proxy::Unset)),
            }
        }
    }
}

/// The transform of the forward Mapping of the TranMap `map`, with its
/// inverse Mapping as the custom inverse unless `mapinv` is given, named by
/// `name` or by `map`.
///
/// The transform is the TranMap's own, so the forward Mapping is written at
/// the TranMap's level of nesting, and its inverse Mapping a level below.
// C: WriteTranMap (:18846).
fn write_tranmap(
    w: &mut Writer,
    map: &TranMap,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let parts = map.decompose();
    let held1 = oriented(parts.map1, parts.invert1);
    let map1 = held1.as_deref().unwrap_or(parts.map1);
    let mapinv = match mapinv {
        Some(mapinv) => mapinv,
        None => write_tranmap_inverse(w, parts.map2, parts.invert2),
    };
    let name = get_name(w, name, map);
    w.write_mapping_at_same_level(MapRef::new(map1), Some(mapinv), name)
}

/// The custom inverse of the transform of a TranMap whose inverse Mapping
/// is `map2` with the Invert `invert2`, written now.
///
/// The custom inverse is a transform whose forward direction is the
/// inverse, so the inverse Mapping is inverted.
// C passes the inverse Mapping to WriteMapping as `mapinv`, and the writer
// of the forward Mapping's class writes it in StartAsdfTransform. The port
// writes it here, so that the recursion through a chain of TranMaps, each
// the inverse Mapping of the last, holds only the stack frames of the
// TranMap writer and not those of the writer of each forward Mapping's
// class; the writer it is given to gives what writing it gave when it comes
// to write it, so the outcome, its errors included, is C's.
#[inline(never)]
fn write_tranmap_inverse<'a>(w: &mut Writer, map2: &'a dyn Mapping, invert2: bool) -> Part<'a> {
    let held2 = match oriented(map2, !invert2) {
        Some(copy) => Err(copy),
        None => Ok(map2),
    };
    Part::Written(Ahead::write(w, held2))
}

/// An `identity` of the axes of the UnitMap `map`.
// C: WriteUnitMap (:18957).
fn write_unitmap(
    w: &mut Writer,
    map: &UnitMap,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let name = get_name(w, name, map);
    write_asdf_identity(w, c_int(map.nin()), mapinv, name)
}

/// The name a ZoomMap of the Zoom `zoom`, inverted if `inverted` is true,
/// is given when it has no other: `AST__DD2R` or `AST__DR2D` if it converts
/// between degrees and radians.
// C: the tolerances of WriteZoomMap (:21140 and :21142), which test the Zoom
// attribute and swap the direction of an inverted ZoomMap.
fn zoom_name(zoom: f64, inverted: bool) -> Option<&'static str> {
    if (zoom - DD2R).abs() < 1.0e-12 {
        Some(if inverted { "AST__DR2D" } else { "AST__DD2R" })
    } else if (zoom - DR2D).abs() < 1.0e-8 {
        Some(if inverted { "AST__DD2R" } else { "AST__DR2D" })
    } else {
        None
    }
}

/// The name a `concatenate` named `name` passes on to the Mappings it is
/// given: its own name if that is a scaling between radians and degrees.
// C: the `name` WriteAsdfConcatenate passes to WriteMapping.
fn concatenate_name(name: Option<&str>) -> Option<&str> {
    name.filter(|n| ["AST__DR2D", "AST__DD2R"].contains(n))
}

/// The `concatenate` of `levels` levels a ShiftMap, ZoomMap or WinMap of
/// several axes is written as, with the custom inverse `mapinv` and the name
/// `name`.
///
/// Each level is a `concatenate` of the transform of the axes of the first
/// level and the levels after it; the last is the transform of its own axes
/// alone. `leaf` gives the transform of the axes of the level of the index
/// it is given (from 0), with the name it is given, and `named` the name the
/// writer of the class gives a Mapping of the axes of a level and those
/// after it when given the name the `concatenate` around it passes on.
///
/// # Errors
///
/// [`ErrorCode::Yaml`] if the levels would nest more deeply than the
/// writers allow, counting a level after the first as a call of the writer
/// of a Mapping, and `extra` more levels below the last.
// C: WriteShiftMap (:18754), WriteZoomMap (:21073) and WriteWinMap (:19461)
// write a Mapping of several axes as a concatenate of a new Mapping of the
// axes of the first level and a new Mapping of the rest, through
// WriteMapping, and so recurse once for each level. The port builds the same
// right-nested tree of concatenates from the last level out, naming each
// level as the recursion would.
fn write_axis_levels<'a>(
    w: &mut Writer,
    levels: usize,
    extra: usize,
    name: Option<&'a str>,
    named: impl Fn(Option<&'a str>) -> Option<&'a str>,
    leaf: impl Fn(&mut Writer, usize, Option<&str>) -> AstResult<Option<Tree>>,
    mapinv: Inverse<'_>,
) -> AstResult<Option<Tree>> {
    let (first, rest) = write_lower_axis_levels(w, levels, extra, name, named, leaf)?;
    write_asdf_concatenate(w, keymap_part(first)?, keymap_part(rest)?, mapinv, name)
}

/// The transforms [`write_axis_levels`] concatenates at its first level:
/// that of the axes of the first level, and that of the levels after it.
///
/// Not inlined, so that its work is outside the stack frames of the writers
/// that call it, which recurse through the custom inverse.
#[inline(never)]
fn write_lower_axis_levels<'a>(
    w: &mut Writer,
    levels: usize,
    extra: usize,
    name: Option<&'a str>,
    named: impl Fn(Option<&'a str>) -> Option<&'a str>,
    leaf: impl Fn(&mut Writer, usize, Option<&str>) -> AstResult<Option<Tree>>,
) -> AstResult<(Option<Tree>, Option<Tree>)> {
    w.check_nesting(levels - 1 + extra)?;
    // `names[i]` is the name of the concatenate of level i and those after
    // it, and of the transform of the last level's axes.
    let mut names = Vec::with_capacity(levels);
    names.push(name);
    for i in 1..levels {
        names.push(named(concatenate_name(names[i - 1])));
    }
    let mut rest = leaf(w, levels - 1, names[levels - 1])?;
    for i in (1..levels - 1).rev() {
        let first = leaf(w, i, names[i + 1])?;
        rest = write_asdf_concatenate(w, keymap_part(first)?, keymap_part(rest)?, None, names[i])?;
    }
    Ok((leaf(w, 0, names[1])?, rest))
}

/// A `scale` by the factor the ZoomMap `map` applies, or a `concatenate`
/// of the scalings of its first axis and of the rest.
///
/// A ZoomMap converting between degrees and radians with no other name is
/// named `AST__DD2R` or `AST__DR2D`.
///
/// # Errors
///
/// [`ErrorCode::Badni`] for a ZoomMap of no axes, as in the C library.
// C: WriteZoomMap (:21073), whose recursion for several axes is
// `write_axis_levels`. For no axes C's `astZoomMap( -1, ... )` fails.
fn write_zoommap(
    w: &mut Writer,
    map: &ZoomMap,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let zoom = map.zoom();
    let inverted = map.is_inverted();
    let name = name.or_else(|| zoom_name(zoom, inverted));
    let factor = if inverted { 1.0 / zoom } else { zoom };
    let name = get_name(w, name, map);
    let nin = map.nin();
    if nin == 1 {
        return write_asdf_scale(w, factor, mapinv, name);
    }
    if nin == 0 {
        check_ncoord("ZoomMap", -1, -1)?;
        return Ok(None);
    }
    write_axis_levels(
        w,
        nin,
        0,
        name,
        |given| given.or_else(|| zoom_name(factor, false)),
        |w, _, name| write_asdf_scale(w, factor, None, name),
        mapinv,
    )
}

/// A `shift` by the offset the ShiftMap `map` applies, or a `concatenate`
/// of the shifts of its first axis and of the rest.
///
/// # Errors
///
/// [`ErrorCode::Badni`] for a ShiftMap of no axes, as in the C library.
// C: WriteShiftMap (:18754), with `astGetShifts`, which negates the shifts
// of an inverted ShiftMap, and whose recursion for several axes is
// `write_axis_levels`. For no axes C's `astShiftMap( -1, ... )` fails.
fn write_shiftmap(
    w: &mut Writer,
    map: &ShiftMap,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let sign = if map.is_inverted() { -1.0 } else { 1.0 };
    let shifts: Vec<f64> = map.shifts().iter().map(|s| s * sign).collect();
    let name = get_name(w, name, map);
    let nin = shifts.len();
    if nin == 1 {
        return write_asdf_shift(w, shifts[0], mapinv, name);
    }
    if nin == 0 {
        check_ncoord("ShiftMap", -1, -1)?;
        return Ok(None);
    }
    write_axis_levels(
        w,
        nin,
        0,
        name,
        |given| given,
        |w, i, name| write_asdf_shift(w, shifts[i], None, name),
        mapinv,
    )
}

/// The WinMap `map` as a `compose` of a `scale` and a `shift` for one axis,
/// an `affine` for two, and a `concatenate` of the WinMaps of its first two
/// axes and of the rest for more.
///
/// # Errors
///
/// [`ErrorCode::Badni`] for a WinMap of no axes, as in the C library.
// C: WriteWinMap (:19461), with `astWinTerms`, which gives the terms of the
// transformation the WinMap applies, and whose recursion for more than two
// axes, a level for each two, is `write_axis_levels`. For no axes C's
// `astWinMap( -2, ... )` fails.
fn write_winmap(
    w: &mut Writer,
    map: &WinMap,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let (shifts, scales) = map.terms(map.is_inverted());
    let name = get_name(w, name, map);
    let nin = shifts.len();
    if nin == 1 || nin == 2 {
        return write_winmap_axes(w, &shifts, &scales, mapinv, name);
    }
    if nin == 0 {
        check_ncoord("WinMap", -2, -2)?;
        return Ok(None);
    }
    // A last level of a single axis is a compose of the transforms of a
    // ZoomMap and a ShiftMap, written by calls of the writer of a Mapping
    // inside it.
    write_axis_levels(
        w,
        nin.div_ceil(2),
        nin % 2,
        name,
        |given| given,
        |w, i, name| {
            let axes = 2 * i..(2 * i + 2).min(nin);
            write_winmap_axes(w, &shifts[axes.clone()], &scales[axes], None, name)
        },
        mapinv,
    )
}

/// The transform of a WinMap of one or two axes with the terms `shifts` and
/// `scales`, as [`write_winmap`] writes it.
fn write_winmap_axes(
    w: &mut Writer,
    shifts: &[f64],
    scales: &[f64],
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    if let [shift] = shifts {
        let zoom = ZoomMap::new(1, scales[0])?;
        let shift = ShiftMap::new(vec![*shift])?;
        write_asdf_compose(
            w,
            Part::Mapping(MapRef::new(&zoom)),
            Part::Mapping(MapRef::new(&shift)),
            mapinv,
            name,
        )
    } else {
        let mtr = [scales[0], 0.0, 0.0, scales[1]];
        write_asdf_affine(w, 2, &mtr, Some(shifts), mapinv, name)
    }
}

/// An `affine` with the matrix the MatrixMap `map` applies, if it has two
/// inputs and two outputs and that matrix is defined.
///
/// An inverted MatrixMap whose matrix is singular has no matrix to write,
/// and gives `None`, as does one whose matrix holds a bad value standing
/// for the reciprocal of a zero in its inverse matrix.
// C: WriteMatrixMap (:18007), which writes nothing unless the MatrixMap's
// forward transformation is defined (`astGetTranForward`) and it has lost
// no inverse (`LostInverse`), and then writes the full matrix
// `astMtrGet( map, 1, 1, &form )` gives.
fn write_matrixmap(
    w: &mut Writer,
    map: &MatrixMap,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    if map.nin() != 2 || map.nout() != 2 {
        return Ok(None);
    }
    let Some(matrix) = map.expanded(map.is_inverted()) else {
        return Ok(None);
    };
    if lost_inverse(map, map.is_inverted()) {
        return Ok(None);
    }
    let matrix: Vec<f64> = matrix.iter().copied().collect();
    let name = get_name(w, name, map);
    write_asdf_affine(w, 2, &matrix, None, mapinv, name)
}

/// A transform of the `concatenate` a PermMap with constant outputs is
/// written with.
enum Run {
    /// A constant output.
    Constant(f64),
    /// This many outputs in a row, each fed by an input.
    Identity(usize),
}

/// What gives one output of a PermMap.
#[derive(Clone, Copy, PartialEq)]
enum PermOutput {
    /// The input of this 0-based index.
    Input(usize),
    /// This constant.
    Constant(f64),
}

/// The outputs of the transformation the PermMap `map` applies.
// C: the part of WritePermMap (:18090) that reads the arrays of an
// uninverted copy when the PermMap is inverted, and the tests of each
// output. The port's arrays are 1-based, with 0 for an output with no value,
// where C's are 0-based, with an index past the last input for that; and
// C's `astGetConstants` gives NULL for a PermMap with no constants.
fn perm_outputs(map: &PermMap) -> Vec<PermOutput> {
    let perm = if map.is_inverted() {
        map.inperm()
    } else {
        map.outperm()
    };
    let nin = map.nin();
    let constants = map.constants();
    perm.iter()
        .map(|&p| match p {
            p if p > 0 && (p as usize) <= nin => PermOutput::Input(p as usize - 1),
            p if p < 0 => {
                // C reads past the end of the constants for an index beyond
                // them; the PermMap itself gives such an output no value.
                let i = p.unsigned_abs() as usize - 1;
                PermOutput::Constant(constants.get(i).copied().unwrap_or(BAD_VALUE))
            }
            _ => PermOutput::Constant(BAD_VALUE),
        })
        .collect()
}

/// The PermMap `map` as a `remap_axes`, as a `constant` if it has one
/// output, which is constant, and one or two inputs, or as a `compose` of a
/// `remap_axes` and a `concatenate` of an `identity` for each run of outputs
/// fed by inputs and a `constant` of one input for each constant output.
///
/// Unless `mapinv` is given, or `proxy` says it is to have none, the
/// transform's custom inverse is the inverse of the PermMap.
/// A PermMap with constant outputs and no inputs cannot be written.
///
/// # Errors
///
/// [`ErrorCode::Yaml`] if the `concatenate` would nest its transforms more
/// deeply than the writer allows.
// C: WritePermMap (:18090).
fn write_permmap(
    w: &mut Writer,
    map: &PermMap,
    proxy: Proxy,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let inverse;
    let mapinv = match mapinv {
        None if proxy == Proxy::Unset => {
            let mut copy = map.clone();
            copy.invert();
            inverse = copy;
            Some(Part::Mapping(MapRef {
                map: &inverse,
                proxy: Proxy::NoInv,
            }))
        }
        mapinv => mapinv,
    };

    let outputs = perm_outputs(map);
    let nin = map.nin();
    let nout = outputs.len();
    let mut nfixed = 0;
    let mut con = BAD_VALUE;
    for out in &outputs {
        if let PermOutput::Constant(c) = *out {
            nfixed += 1;
            con = c;
        }
    }

    if nfixed == 1 && nout == 1 && (nin == 1 || nin == 2) {
        let name = get_name(w, name, map);
        write_asdf_constant(w, c_int(nin), con, mapinv, name)
    } else if nfixed > 0 {
        if nin == 0 {
            return Ok(None);
        }
        let remap: Vec<i32> = outputs
            .iter()
            .map(|out| match *out {
                PermOutput::Input(i) => c_int(i),
                PermOutput::Constant(_) => 0,
            })
            .collect();
        let kmremap = write_asdf_remap_axes(w, c_int(nin), &remap, None, None)?;

        // Each constant output and each run of outputs fed by inputs is a
        // transform of the concatenate, which nests one more deeply for
        // each after the first.
        let mut runs = Vec::new();
        let mut i = 0;
        while i < nout {
            match outputs[i] {
                PermOutput::Constant(c) => {
                    runs.push(Run::Constant(c));
                    i += 1;
                }
                PermOutput::Input(_) => {
                    let j = outputs[i + 1..]
                        .iter()
                        .position(|o| matches!(o, PermOutput::Constant(_)))
                        .map_or(nout, |k| i + 1 + k);
                    runs.push(Run::Identity(j - i));
                    i = j;
                }
            }
        }
        w.check_nesting(runs.len())?;
        let mut kmcat: Option<Tree> = None;
        for run in runs {
            let kmnew = match run {
                Run::Constant(c) => write_asdf_constant(w, 1, c, None, None)?,
                Run::Identity(n) => write_asdf_identity(w, c_int(n), None, None)?,
            };
            kmcat = match kmcat {
                Some(cat) => {
                    write_asdf_concatenate(w, Part::KeyMap(cat), keymap_part(kmnew)?, None, None)?
                }
                None => kmnew,
            };
        }
        let (Some(kmremap), Some(kmcat)) = (kmremap, kmcat) else {
            return Ok(None);
        };
        let name = get_name(w, name, map);
        write_asdf_compose(w, Part::KeyMap(kmremap), Part::KeyMap(kmcat), mapinv, name)
    } else {
        let mapping: Vec<i32> = outputs
            .iter()
            .map(|out| match *out {
                PermOutput::Input(i) => c_int(i),
                PermOutput::Constant(_) => 0,
            })
            .collect();
        let name = get_name(w, name, map);
        write_asdf_remap_axes(w, c_int(nin), &mapping, mapinv, name)
    }
}

/// What the writer of a PolyMap or ChebyMap needs to know of it.
struct Poly<'a> {
    /// The Mapping.
    map: &'a dyn Mapping,
    /// The terms of the transformation it applies.
    coeffs: Vec<PolyTerm>,
    /// Whether its inverse is found by iteration.
    iter_inverse: bool,
    /// The ChebyMap, for a ChebyMap.
    cheby: Option<&'a ChebyMap>,
}

impl<'a> Poly<'a> {
    /// What the writer needs to know of the PolyMap `map`.
    #[inline(never)]
    fn plain(map: &'a PolyMap) -> Self {
        Poly {
            map,
            coeffs: map.coeffs(true),
            iter_inverse: map.iter_inverse(),
            cheby: None,
        }
    }

    /// What the writer needs to know of the ChebyMap `map`.
    #[inline(never)]
    fn chebyshev(map: &'a ChebyMap) -> Self {
        Poly {
            map,
            coeffs: map.coeffs(true),
            iter_inverse: map.iter_inverse(),
            cheby: Some(map),
        }
    }
}

/// The PolyMap or ChebyMap `poly`, with at most two inputs and two outputs,
/// as a polynomial for one output, or for two as a `compose` of a
/// `remap_axes` copying the inputs and a `concatenate` of a polynomial for
/// each output.
///
/// Unless `mapinv` is given, or `proxy` says it is to have none, the
/// transform's custom inverse is the inverse of the Mapping if that is
/// defined by polynomials.
/// A Mapping with an output whose transformation has no terms cannot be
/// written.
// C: WritePolyMap (:18333).
fn write_polymap(
    w: &mut Writer,
    poly: Poly<'_>,
    proxy: Proxy,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let map = poly.map;
    let nin = map.nin();
    let nout = map.nout();
    if nin >= 3 || nout >= 3 {
        return Ok(None);
    }
    let domain = poly.cheby.map(|c| c.domain(true));
    let cheby = domain
        .as_ref()
        .map(|(lbnd, ubnd)| (lbnd.as_slice(), ubnd.as_slice()));

    let inverse;
    let mapinv = match mapinv {
        None if proxy == Proxy::Unset && map.has_inverse() && !poly.iter_inverse => {
            let mut copy = map.clone_box();
            copy.invert();
            inverse = copy;
            Some(Part::Mapping(MapRef {
                map: inverse.as_ref(),
                proxy: Proxy::NoInv,
            }))
        }
        mapinv => mapinv,
    };

    let coeffs = &poly.coeffs;
    if coeffs.is_empty() {
        return Ok(None);
    }
    if nout == 1 {
        let name = get_name(w, name, map);
        return write_asdf_polynomial(w, nin, 0, coeffs, cheby, mapinv, name);
    }

    // An output that cannot be written as a polynomial, such as one with
    // no terms, makes the PolyMap unwritable.
    let Some(mut km_all) = write_asdf_polynomial(w, nin, 0, coeffs, cheby, None, None)? else {
        return Ok(None);
    };
    for iout in 1..nout {
        let Some(km_op) = write_asdf_polynomial(w, nin, iout, coeffs, cheby, None, None)? else {
            return Ok(None);
        };
        let Some(km) =
            write_asdf_concatenate(w, Part::KeyMap(km_all), Part::KeyMap(km_op), None, None)?
        else {
            return Ok(None);
        };
        km_all = km;
    }
    let outperm: Vec<i32> = (0..nout).flat_map(|_| 0..c_int(nin)).collect();
    let km_ra = write_asdf_remap_axes(w, c_int(nin), &outperm, None, None)?;
    let name = get_name(w, name, map);
    write_asdf_compose(w, keymap_part(km_ra)?, Part::KeyMap(km_all), mapinv, name)
}

/// The WcsMap `map` as the sky projection of its class, between scalings
/// from radians to degrees and back, if ASDF has one: alone for two axes
/// with the longitude first, and otherwise, in a `concatenate` with an
/// `identity` of any other axes, between `remap_axes` that move the
/// longitude and latitude axes first and back.
// C: WriteWcsMap (:19254).
fn write_wcsmap(
    w: &mut Writer,
    map: &WcsMap,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let nax = map.nin();
    let Some((class, pv)) = wcsmap_asdf_params(map)? else {
        return Ok(None);
    };
    // A WcsMap goes from the sky to pixels, and an inverted one the other
    // way.
    let pix2sky = map.is_inverted();
    let ret = if nax == 2 && map.lonax() == 1 {
        let name = get_name(w, name, map);
        write_asdf_projection(w, Some(class), pix2sky, &pv, mapinv, name)?
    } else {
        let km_proj = write_asdf_projection(w, Some(class), pix2sky, &pv, None, None)?;
        let km_conc = if nax > 2 {
            let um = UnitMap::new(nax - 2)?;
            write_asdf_concatenate(
                w,
                keymap_part(km_proj)?,
                Part::Mapping(MapRef::new(&um)),
                None,
                None,
            )?
        } else {
            km_proj
        };

        // Output 1 is fed by the longitude axis, output 2 by the latitude
        // axis, and the others by the other axes in order (1-based).
        let (ilon, ilat) = (map.lonax(), map.latax());
        let mut outperm = vec![0_i64; nax];
        let mut iout = 2;
        for iin in 1..=nax {
            if iin == ilon {
                outperm[0] = iin as i64;
            } else if iin == ilat {
                outperm[1] = iin as i64;
            } else if let Some(slot) = outperm.get_mut(iout) {
                *slot = iin as i64;
                iout += 1;
            }
        }
        // Input `outperm[i]` is fed by output `i + 1` in the inverse
        // direction, which undoes the reordering.
        let mut inperm = vec![0_i64; nax];
        for (iout, &iin) in outperm.iter().enumerate() {
            inperm[iin as usize - 1] = iout as i64 + 1;
        }
        let mut pm = PermMap::with_null_perms(nax, Some(&inperm), nax, Some(&outperm), &[])?;
        let km_comp = write_asdf_compose(
            w,
            Part::Mapping(MapRef::new(&pm)),
            keymap_part(km_conc)?,
            None,
            None,
        )?;
        // Inverted, the PermMap puts the outputs back in their order.
        pm.invert();
        let name = get_name(w, name, map);
        write_asdf_compose(
            w,
            keymap_part(km_comp)?,
            Part::Mapping(MapRef::new(&pm)),
            mapinv,
            name,
        )?
    };
    // The projection takes and gives degrees, and the WcsMap radians.
    let Some(ret) = ret else {
        return Ok(None);
    };
    let ret = add_r2d(w, Some(ret), true, true, nax)?;
    add_r2d(w, Some(ret), false, false, nax).map(Some)
}

/// The SphMap `map` as a `spherical_cartesian`, with a scaling from degrees
/// to radians after it, or from radians to degrees before it if `map` is
/// inverted.
// C: WriteSphMap (:20978).
fn write_sphmap(
    w: &mut Writer,
    map: &SphMap,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    // A SphMap goes from Cartesian to spherical coordinates, and an inverted
    // one the other way.
    let spherical_to_cartesian = map.is_inverted();
    let name = get_name(w, name, map);
    let ret = write_asdf_spherical_cartesian(w, spherical_to_cartesian, mapinv, name)?;
    // The spherical coordinates of the transform are in degrees, and those
    // of the SphMap in radians.
    if spherical_to_cartesian {
        add_r2d(w, ret, true, true, 2).map(Some)
    } else {
        add_r2d(w, ret, false, false, 2).map(Some)
    }
}

/// A `compose` of the transform `km` and a `scale` of `nax` axes, from
/// radians to degrees if `r2d` is true, else from degrees to radians, which
/// comes first if `before` is true, else last.
///
/// The `scale` is named `AST__DR2D` or `AST__DD2R`.
///
/// # Errors
///
/// [`ErrorCode::Objin`] if `km` is `None`, as in the C library.
// C: AddR2D (:2485). The ZoomMap is given the name as its Ident if the write
// preserves names, else as its ID, as C does, though the writer of a
// ZoomMap names a ZoomMap of either factor so whatever its Ident and ID.
pub(super) fn add_r2d(
    w: &mut Writer,
    km: Option<Tree>,
    r2d: bool,
    before: bool,
    nax: usize,
) -> AstResult<Tree> {
    let (factor, label) = if r2d {
        (DR2D, "AST__DR2D")
    } else {
        (DD2R, "AST__DD2R")
    };
    let mut zm = ZoomMap::new(nax, factor)?;
    if w.preserve_name() {
        zm.set_ident(label);
    } else {
        zm.set_id(label);
    }
    let zm = Part::Mapping(MapRef::new(&zm));
    let km = keymap_part(km)?;
    let ret = if before {
        write_asdf_compose(w, zm, km, None, None)?
    } else {
        write_asdf_compose(w, km, zm, None, None)?
    };
    ret.ok_or_else(|| internal("a compose of a scale could not be written"))
}
