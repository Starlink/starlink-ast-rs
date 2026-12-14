// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The writers of Frames and FrameSets: a Frame as a GWCS frame, and a
//! FrameSet as a GWCS `wcs` of steps.
//!
//! A SkyFrame is a `celestial_frame` and a basic Frame a `frame2d` or
//! `frame`; any other Frame cannot be written, and nor can a FrameSet
//! holding one on the path from its base Frame to its current Frame.
//! A FrameSet is written as the Frames on that path, each with the
//! transform of the Mapping to the next, the last with none.
//! A celestial frame is in degrees where a SkyFrame is in radians, so the
//! transform of a step from a SkyFrame starts with a scaling from degrees to
//! radians, and that of a step to a SkyFrame ends with one from radians to
//! degrees; each step's transform is then simplified, which cancels or
//! absorbs such scalings where it can.
//!
//! # Owned values
//!
//! The C library's writers of Frames change nothing in the Frames they are
//! given, but the writer of a FrameSet writes a new FrameSet, built from
//! copies of the Frames and Mappings of the path, and so does the port
//! ([`FrameSet::frame_chain`]): the `wcs` takes its name from that
//! FrameSet, which has none.
//! The Frames' attributes are read through their accessors, and whether an
//! attribute is set, which decides which properties are written, through
//! their tests, on the copies, which keep the set state of each.
//! The scalings a step adds are new Mappings written by the writer of a
//! Mapping, and the simplification of a step's transform works on the
//! KeyMaps of the tree, never on the Mappings.

// C: yamlchan.c at 459ccd91: `WriteFrame` (:16651), `WriteAsdfFrame`
// (:15268), `WriteAsdfCelestialFrame` (:14798), `WriteAsdfBaseFrame`
// (:14664), `WriteAsdfStep` (:16218), `WriteAsdfWcs` (:16410) and
// `WriteFrameSet` (:16706), which calls `astFrameChain` (frameset.c :4082).
//
// C's `astOK` checks become `?`: an error ends the write at once.

use super::leaf::{write_asdf_earth_location, write_asdf_time};
use super::mappings::add_r2d;
use super::simplify::simplify_asdf;
use super::tree::{start_asdf_keymap, store_0c, store_1c, store_keymap, tags};
use super::{MapRef, Tree, Writer, nesting_error, null_object_error};
use crate::channel::yamlchan::asdf::Size;
use crate::channel::yamlchan::asdf::frames::get_ucd;
use crate::constants::{BAD_VALUE, MAX_YAML_WRITE_NESTING};
use crate::error::AstResult;
use crate::frames::{BasicFrame, Frame, FrameRef, FrameSet, SkyFrame, SkySystem};
use crate::mappings::Mapping;
use crate::serial::AnyObject;

/// The GWCS frame of `frame`, or `None` if it is neither a SkyFrame nor a
/// basic Frame.
// C: WriteFrame (:16651), whose test for a SkyFrame takes any subclass and
// whose test for a basic Frame is of the class name "Frame".
pub(super) fn write_frame(frame: &dyn Frame) -> AstResult<Option<Tree>> {
    let any = frame.as_any();
    if let Some(sky) = any.downcast_ref::<SkyFrame>() {
        write_asdf_celestial_frame(sky)
    } else if let Some(basic) = any.downcast_ref::<BasicFrame>() {
        write_asdf_frame(basic).map(Some)
    } else {
        Ok(None)
    }
}

/// The values of an attribute of each of `naxes` axes, `get` giving the
/// value and `test` whether it is set, and whether any is set.
///
/// A value that is not set is replaced by the default of the last axis
/// whose value is not set.
// C: the loops of WriteAsdfFrame (:15268), which keep the pointers
// `astGetSymbol` and `astGetLabel` return. For an axis whose attribute is
// not set the pointer is to the Frame class's static buffer of the default
// (frame.c `GetDefaultSymbol` :5590, `GetDefaultLabel` :5550), which the
// next default overwrites, so every such pointer shows the last default by
// the time the values are stored. The Unit has no such buffer: its default
// is the Axis's.
fn axis_values(
    naxes: usize,
    test: impl Fn(usize) -> AstResult<bool>,
    get: impl Fn(usize) -> AstResult<String>,
    buffered: bool,
) -> AstResult<(bool, Vec<String>)> {
    let mut set = false;
    let mut values = Vec::with_capacity(naxes);
    let mut defaults = Vec::new();
    for axis in 1..=naxes {
        let is_set = test(axis)?;
        set |= is_set;
        if !is_set {
            defaults.push(axis - 1);
        }
        values.push(get(axis)?);
    }
    if buffered && let Some(&last) = defaults.last() {
        let shown = values[last].clone();
        for &i in &defaults {
            values[i].clone_from(&shown);
        }
    }
    Ok((set, values))
}

/// The GWCS `frame2d` of a basic Frame of two axes, or `frame` of any other
/// number, named by its Domain in lower case, with its axis names, units and
/// physical types if any of each is set.
///
/// The axis names are the Symbols, the units the Units and the physical
/// types the Labels; an axis whose Symbol or Label is not set is given the
/// default of the last such axis, as the C library gives it.
// C: WriteAsdfFrame (:15268). C collects the values in an array of MXDIM
// (10) elements, which a Frame of more axes overruns; the port collects
// every axis's.
fn write_asdf_frame(frame: &BasicFrame) -> AstResult<Tree> {
    let naxes = frame.naxes();
    let tag = if naxes == 2 {
        tags::FRAME2D
    } else {
        tags::FRAME
    };
    let mut ret = start_asdf_keymap(Some(tag), false)?;
    let km = Some(&mut *ret);
    store_0c(km, "name", false, &string_case_lower(frame.domain()), None)?;

    let (set, values) = axis_values(naxes, |i| frame.test_symbol(i), |i| frame.symbol(i), true)?;
    if set {
        store_1c(Some(&mut *ret), "axes_names", false, &refs(&values), None)?;
    }
    let (set, values) = axis_values(naxes, |i| frame.test_unit(i), |i| frame.unit(i), false)?;
    if set {
        store_1c(
            Some(&mut *ret),
            "unit",
            false,
            &refs(&values),
            Some(tags::UNIT),
        )?;
    }
    let (set, values) = axis_values(naxes, |i| frame.test_label(i), |i| frame.label(i), true)?;
    if set {
        store_1c(
            Some(&mut *ret),
            "axis_physical_types",
            true,
            &refs(&values),
            None,
        )?;
    }
    Ok(ret)
}

/// The strings of `values`.
fn refs(values: &[String]) -> Vec<&str> {
    values.iter().map(String::as_str).collect()
}

/// `text` with each ASCII letter in lower case.
// C: astStringCase (memory.c :4386) with `upper` 0, which applies `tolower`
// to each byte; in the C locale that changes the ASCII letters alone.
fn string_case_lower(text: &str) -> String {
    text.to_ascii_lowercase()
}

/// The GWCS `celestial_frame` of `sky`, or `None` if its System has no
/// astropy reference frame.
///
/// # Errors
///
/// [`ErrorCode::Objin`](crate::error::ErrorCode::Objin) for a System that
/// has neither an astropy reference frame nor physical types for its axes
/// (HELIOECLIPTIC and UNKNOWN), as in the C library.
// C: WriteAsdfCelestialFrame (:14798). When the reference frame cannot be
// written the KeyMap is NULL, and when the System has no UCDs C annuls it;
// a System with neither annuls a NULL KeyMap, which reports AST__OBJIN.
fn write_asdf_celestial_frame(sky: &SkyFrame) -> AstResult<Option<Tree>> {
    let system = sky.system();
    let mut ret = Some(start_asdf_keymap(Some(tags::CELESTIAL_FRAME), false)?);
    let name = string_case_lower(system.as_str());
    store_0c(ret.as_deref_mut(), "name", false, &name, None)?;

    // The 0-based indices of the longitude and latitude axes.
    let ilon = sky.lon_axis() - 1;
    let ilat = 1 - ilon;
    let mut values = [""; 2];
    values[ilon] = "lon";
    values[ilat] = "lat";
    store_1c(ret.as_deref_mut(), "axes_names", false, &values, None)?;

    let km = write_asdf_base_frame(sky)?;
    ret = store_keymap(ret, "reference_frame", km)?;

    store_1c(
        ret.as_deref_mut(),
        "unit",
        false,
        &["deg", "deg"],
        Some(tags::UNIT),
    )?;

    match get_ucd(system) {
        Some((lon, lat)) => {
            values[ilon] = lon;
            values[ilat] = lat;
            store_1c(
                ret.as_deref_mut(),
                "axis_physical_types",
                true,
                &values,
                None,
            )?;
            Ok(ret)
        }
        None => match ret {
            Some(_) => Ok(None),
            None => Err(null_object_error()),
        },
    }
}

/// The astropy reference frame of `sky`, with the frame attributes its
/// class has: the observer's location for `altaz`, the epoch of observation
/// for `fk4`, `fk4noeterms` and `altaz` if it is set, and the equinox for
/// `fk4`, `fk4noeterms`, `fk5` and the ecliptic, set or not; `None` for a
/// System astropy has no reference frame for.
///
/// The times carry the observer's location if it is set.
// C: WriteAsdfBaseFrame (:14664).
fn write_asdf_base_frame(sky: &SkyFrame) -> AstResult<Option<Tree>> {
    let system = sky.system();
    let class = match system {
        SkySystem::Icrs => tags::ICRS,
        SkySystem::Fk4 => tags::FK4,
        SkySystem::Fk4NoE => tags::FK4_NOETERMS,
        SkySystem::Fk5 => tags::FK5,
        SkySystem::Galactic => tags::GALACTIC,
        SkySystem::Supergalactic => tags::SUPERGALACTIC,
        SkySystem::Ecliptic => tags::ECLIPTIC,
        SkySystem::Azel => tags::ALTAZ,
        _ => return Ok(None),
    };
    let ret = start_asdf_keymap(Some(class), false)?;
    let mut fakm = Some(start_asdf_keymap(None, false)?);

    let obsgeo = if Frame::test_obs_lat(sky) && Frame::test_obs_lon(sky) {
        let geolat = Frame::obs_lat(sky);
        let geolon = Frame::obs_lon(sky);
        let h = Frame::obs_alt(sky);
        // C: eraGd2gc( 1, ... ), which gives zeros where it fails, as it
        // cannot for the WGS84 ellipsoid.
        let obsgeo = crate::erfa::gd2gc(crate::erfa::Ellipsoid::Wgs84, geolon, geolat, h)
            .unwrap_or([0.0; 3]);
        if system == SkySystem::Azel {
            let elkm = write_asdf_earth_location(&obsgeo)?;
            fakm = store_keymap(fakm, "location", elkm)?;
        }
        obsgeo
    } else {
        [BAD_VALUE; 3]
    };

    if matches!(system, SkySystem::Fk4 | SkySystem::Fk4NoE | SkySystem::Azel) && sky.test_epoch() {
        let tkm = write_asdf_time(sky.epoch_mjd(), &obsgeo)?;
        fakm = store_keymap(fakm, "obstime", tkm)?;
    }

    if matches!(
        system,
        SkySystem::Fk4 | SkySystem::Fk4NoE | SkySystem::Fk5 | SkySystem::Ecliptic
    ) {
        let tkm = write_asdf_time(sky.equinox_mjd(), &obsgeo)?;
        fakm = store_keymap(fakm, "equinox", tkm)?;
    }

    store_keymap(Some(ret), "frame_attributes", fakm)
}

/// Whether `frame` is a SkyFrame.
// C: astIsASkyFrame.
fn is_sky_frame(frame: &dyn Frame) -> bool {
    frame.as_any().is::<SkyFrame>()
}

/// The GWCS `step` of the Frame `frame` and the transform of the Mapping
/// `map` from it to `nextframe`, or of `frame` alone for the last step;
/// `None` if either cannot be written.
///
/// The transform is given a scaling from degrees to radians before it if
/// `frame` is a SkyFrame, and one from radians to degrees after it if
/// `nextframe` is, and then simplified.
///
/// # Errors
///
/// [`ErrorCode::Yaml`](crate::error::ErrorCode::Yaml) for a Mapping beyond
/// the limits of the writer of a Mapping, and for a transform that would
/// nest, simplified, more deeply than
/// [`MAX_YAML_WRITE_STEP_DEPTH`](crate::constants::MAX_YAML_WRITE_STEP_DEPTH).
// C: WriteAsdfStep (:16218), which writes the Frame before the Mapping, and
// the Mapping whatever the Frame gave.
//
// The writer of a Mapping recurses below this, so the work that does not
// recurse is kept in functions of its own.
#[inline(never)]
fn write_asdf_step(
    w: &mut Writer,
    frame: &dyn Frame,
    map: Option<&dyn Mapping>,
    nextframe: Option<&dyn Frame>,
) -> AstResult<Option<Tree>> {
    let km_frame = write_frame(frame)?;
    let km_transform = match map {
        Some(map) => match write_step_mapping(w, map)? {
            Some(km) => Some(scale_and_simplify(w, km, frame, nextframe)?),
            None => return Ok(None),
        },
        None => None,
    };
    finish_step(km_frame, km_transform)
}

/// The transform of the Mapping of a step, or `None` if it cannot be
/// written.
// C: the `WriteMapping` call of WriteAsdfStep (:16218).
#[inline(never)]
fn write_step_mapping(w: &mut Writer, map: &dyn Mapping) -> AstResult<Option<Tree>> {
    // Port-only limit: C writes a Mapping however deeply it nests.
    if Size::of(map).depth > MAX_YAML_WRITE_NESTING {
        return Err(nesting_error());
    }
    w.write_mapping(MapRef::new(map), None, None)
}

/// The transform `km` of the Mapping of the step from `frame` to
/// `nextframe`, with its scalings, simplified.
// C: the `AddR2D` and `SimplifyAsdf` calls of WriteAsdfStep (:16218).
#[inline(never)]
fn scale_and_simplify(
    w: &mut Writer,
    km: Tree,
    frame: &dyn Frame,
    nextframe: Option<&dyn Frame>,
) -> AstResult<Tree> {
    let mut km = km;
    if is_sky_frame(frame) {
        km = add_r2d(w, Some(km), false, true, 2)?;
    }
    if nextframe.is_some_and(is_sky_frame) {
        km = add_r2d(w, Some(km), true, false, 2)?;
    }
    let (km, _) = simplify_asdf(w, km)?;
    Ok(km)
}

/// The `step` holding the frame `km_frame` and the transform
/// `km_transform`, if given; `None` if the frame is `None`.
// C: the end of WriteAsdfStep (:16218).
#[inline(never)]
fn finish_step(km_frame: Option<Tree>, km_transform: Option<Tree>) -> AstResult<Option<Tree>> {
    let Some(km_frame) = km_frame else {
        return Ok(None);
    };
    let mut ret = start_asdf_keymap(Some(tags::STEP), false)?;
    ret.put_0a("frame", AnyObject::KeyMap(km_frame), None)?;
    if let Some(km) = km_transform {
        ret.put_0a("transform", AnyObject::KeyMap(km), None)?;
    }
    Ok(Some(ret))
}

/// The GWCS `wcs` of the steps of `fs`, a FrameSet whose base Frame is its
/// first and whose current Frame its last, each Frame joined to the next;
/// `None` if any step cannot be written.
///
/// It is named with the Ident of `fs` if the write preserves names, else
/// with its ID, set or not.
// C: WriteAsdfWcs (:16410), which writes every step, whether or not an
// earlier one could be written.
fn write_asdf_wcs(w: &mut Writer, fs: &FrameSet) -> AstResult<Option<Tree>> {
    let mut ret = start_asdf_keymap(Some(tags::WCS), false)?;
    let name = if w.preserve_name() {
        Frame::ident(fs)
    } else {
        Frame::id(fs)
    };
    ret.put_0c("name", name, None)?;
    ret.put_0i("name_QUOTE", 1, None)?;

    let nfrm = fs.nframe();
    let mut steps = Vec::with_capacity(nfrm);
    let mut ok = true;
    for ifrm in 1..=nfrm {
        match write_step_of(w, fs, ifrm)? {
            Some(km) => steps.push(Some(AnyObject::KeyMap(km))),
            None => ok = false,
        }
    }

    if !ok {
        return Ok(None);
    }
    ret.put_1a("steps", steps, None)?;
    Ok(Some(ret))
}

/// The `step` of the Frame `ifrm` of `fs`, whose Frames are each joined to
/// the next, with the transform of the Mapping to the next Frame unless it
/// is the last.
// C: the body of the loop of WriteAsdfWcs (:16410), and the last step.
#[inline(never)]
fn write_step_of(w: &mut Writer, fs: &FrameSet, ifrm: usize) -> AstResult<Option<Tree>> {
    let frame = fs.frame(FrameRef::Index(ifrm))?;
    if ifrm == fs.nframe() {
        return write_asdf_step(w, frame, None, None);
    }
    let nextframe = fs.frame(FrameRef::Index(ifrm + 1))?;
    let mapping = fs.mapping(FrameRef::Index(ifrm), FrameRef::Index(ifrm + 1))?;
    write_asdf_step(w, frame, Some(mapping.as_ref()), Some(nextframe))
}

/// The GWCS `wcs` of the Frames of `fs` on the path from its base Frame to
/// its current Frame, or `None` if it cannot be written.
// C: WriteFrameSet (:16706).
pub(super) fn write_frameset(w: &mut Writer, fs: &FrameSet) -> AstResult<Option<Tree>> {
    let chain = fs.frame_chain()?;
    write_asdf_wcs(w, &chain)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A value that is not set shows the default of the last axis whose
    /// value is not set, as C's shared buffer does.
    #[test]
    fn an_unset_value_shows_the_last_default() {
        let set = [false, true, false, false];
        let (any, values) =
            axis_values(4, |i| Ok(set[i - 1]), |i| Ok(format!("v{i}")), true).unwrap();
        assert!(any);
        assert_eq!(values, ["v4", "v2", "v4", "v4"]);
        let (_, values) =
            axis_values(4, |i| Ok(set[i - 1]), |i| Ok(format!("v{i}")), false).unwrap();
        assert_eq!(values, ["v1", "v2", "v3", "v4"]);
        let (any, _) = axis_values(2, |_| Ok(false), |i| Ok(format!("v{i}")), true).unwrap();
        assert!(!any);
    }
}
