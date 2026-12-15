// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The GWCS `wcs` object, its steps and their frames.
//!
//! A `wcs` becomes a FrameSet holding the frame of each step, the Mapping
//! from each frame to the next being the transform of the earlier step.
//! A celestial frame becomes a SkyFrame, whose axes are in radians where
//! the frame's are in degrees, so a step's transform is joined to the
//! scaling between the two; any other frame becomes a basic Frame.

// C: yamlchan.c `ReadWcs` (:12105), `ReadStep` (:11511), `ReadFrame`
// (:8768), `ReadBaseFrame` (:7652), `ReadCelestialFrame` (:7785) and
// `GetUCD` (:5706).
//
// C composes a step's transform with the inverse of the unit-scaling Mapping
// by inverting that shared Mapping, building the CmpMap, which records the
// inverted state as its InvA, and inverting the Mapping back, so the CmpMap's
// component keeps Invert 0 beside InvA 1. The port builds the CmpMap from an
// inverted copy and then restores the copy's own Invert with
// `CmpMap::set_first_orientation`, giving C's shape (see the C-ARTIFACT note
// in `mappings/cmpmap.rs`). The same Mapping, uninverted, is also the next
// step's unit-scaling Mapping, as in C.

use crate::attributes::split_formatted_setting;
use crate::constants::MAX_YAML_FRAME_AXES;
use crate::error::{AstResult, ErrorCode};
use crate::frames::{BasicFrameBuilder, DynFrame, Frame, FrameRef, FrameSet, SkyFrame, SkySystem};
use crate::keymap::{AstType, KeyMap};
use crate::mappings::{DynMapping, Mapping, MatrixMap, ZoomMap};

use super::class::{
    error_naming_class, error_naming_class_in, get_asdf_class, get0_a, get0_c, get0_i, get1_a,
    get1_c, get1_i, is_a,
};
use super::simple::series;
use super::values::{get_time, read_earth_location};
use super::{AsdfReader, DD2R, Nested, Size, expect_class, read_error, read_transform};

/// The FrameSet the GWCS `wcs` object `km` describes.
///
/// Its Ident, if [PreserveName](crate::YamlChan::preserve_name) is set, or
/// else its ID, is the name of the `wcs`.
///
/// # Errors
///
/// - [`ErrorCode::Basdf`] if the `wcs` has no steps, or its last step has a
///   transform.
/// - [`ErrorCode::Byaml`] if a step that is not the last has no transform,
///   and for the other errors of reading the steps.
/// - The KeyMap's error if a step is not a mapping.
// C: ReadWcs (:12006).
pub(super) fn read_wcs(r: &mut AsdfReader, km: &KeyMap) -> AstResult<FrameSet> {
    read_wcs_inner(r, km)
        .map_err(|e| e.with_context("Error occurred when reading an ASDF 'wcs' object."))
}

fn read_wcs_inner(r: &mut AsdfReader, km: &KeyMap) -> AstResult<FrameSet> {
    if !is_a(km, "wcs")? {
        // C names another class in this message.
        return Err(error_naming_class_in(
            km,
            ErrorCode::Inter,
            "astRead(StcChan)",
            |class| {
                format!(
                    "Expected KeyMap to hold an ASDF WCS but got a {class} (internal AST \
                 programming error)."
                )
            },
        ));
    }

    let name = get0_c(km, "name", false, None)?.unwrap_or_default();
    let named = crate::attributes::chr_len(&name) > 0;

    let nstep = km.map_length("steps")?;
    if nstep == 0 {
        return Err(if named {
            read_error(
                ErrorCode::Basdf,
                &format!("ASDF 'wcs' object named '{name}' contains no steps."),
            )
        } else {
            read_error(ErrorCode::Basdf, "ASDF 'wcs' object contains no steps.")
        });
    }
    let steps = get_steps(km, nstep)?;

    // The first step: a step reports a missing transform only if it is not
    // the last. `get_steps` gives at least one step.
    let first = read_step(r, steps[0], nstep > 1, 0)?;
    let mut result = FrameSet::new(first.frame);
    set_name(
        &mut result,
        if r.preserve_name { "Ident" } else { "ID" },
        &name,
    )?;

    let mut map = first.map;
    for (istep, step) in steps.iter().enumerate().skip(1) {
        let nax_next = map.as_ref().map_or(0, |m| m.map.nout());
        let next = read_step(r, step, istep < nstep - 1, nax_next)?;

        // The Mapping to the units of the AST Frame goes at the end of the
        // chain, merged into its last component by the restricted
        // simplification below, which touches only the Mappings flagged to
        // allow it.
        let totmap = match (map, next.pmap) {
            (Some(map), Some(pmap)) => {
                Size::wrap(map.size, Size::of(pmap.as_ref()))?;
                Box::new(series(map.map, pmap)?) as DynMapping
            }
            (Some(map), None) => map.map,
            // A step before the last always has a transform: its absence
            // has already been reported.
            (None, _) => {
                return Err(read_error(
                    ErrorCode::Inter,
                    "A step before the last has no transform (internal AST programming error).",
                ));
            }
        };
        let mut totmap = totmap;
        totmap.set_restricted_simplify(true);
        // The Mapping is read from the step before.
        r.simplifying(steps[istep - 1], totmap.as_ref())?;
        // The simplification can rebuild the Mapping, so its size is found
        // again.
        let simplified = Nested::simplified(totmap.simplify()?)?.map;
        result.add_frame(FrameRef::Current, simplified, next.frame)?;

        map = next.map;
    }

    if map.is_some() {
        return Err(if named {
            read_error(
                ErrorCode::Basdf,
                &format!(
                    "The final step in ASDF 'wcs' object named '{name}' contained an \
                     unrequired mapping."
                ),
            )
        } else {
            read_error(
                ErrorCode::Basdf,
                "The final step in an ASDF 'wcs' object contained an unrequired mapping.",
            )
        });
    }
    Ok(result)
}

/// Set the attribute `attr`, ID or Ident, of `fs` to the name `name` of a
/// `wcs`, as the attribute setting string `<attr>=%s` sets it with `name` in
/// place of `%s`.
///
/// The name is kept whole, commas and `=` included, but for the changes an
/// attribute setting makes to its value: an empty name gives a single space,
/// a value in double quotes loses them, a carriage return becomes a comma,
/// and a newline ends the setting, the text after it being another setting.
///
/// # Errors
///
/// [`ErrorCode::Inter`] if a newline in the name starts a setting of another
/// attribute, which the reader does not apply.
// C: ReadWcs builds the FrameSet with `astFrameSet( frame, "ID=%s", name )`
// (or "Ident=%s"). object.c `VSet` marks separating commas in the format
// text before it is expanded, and "ID=%s" holds one `=`, so it marks none;
// after expansion it splits only at newlines and normalises each setting,
// as `split_formatted_setting` does. `SetAttrib` takes the value after
// "id=" or "ident=". C's FrameSet would apply a setting of another attribute to its
// current Frame; without the attribute-strings layer the port cannot, so it
// refuses it.
fn set_name(fs: &mut FrameSet, attr: &str, name: &str) -> AstResult<()> {
    let lower = attr.to_ascii_lowercase();
    let settings = split_formatted_setting(attr, name);
    for setting in settings {
        let value = setting
            .strip_prefix(&lower)
            .and_then(|rest| rest.strip_prefix('='))
            .ok_or_else(|| {
                read_error(
                    ErrorCode::Inter,
                    &format!(
                        "The name '{name}' of an ASDF 'wcs' object gives the attribute setting \
                         '{setting}', which this port does not apply."
                    ),
                )
            })?;
        if lower == "ident" {
            Mapping::set_ident(fs, value);
        } else {
            Mapping::set_id(fs, value);
        }
    }
    Ok(())
}

/// The `nstep` steps of the `wcs` object `km`.
// C: `astMapGet1A( km, "steps", ... )`, whose error for a value that is not
// an Object is the KeyMap's.
fn get_steps(km: &KeyMap, nstep: usize) -> AstResult<Vec<&KeyMap>> {
    if km.map_type("steps")? != AstType::Object {
        // Any other type fails to convert at its first value.
        km.get_1a("steps")?;
    }
    let mxval = i32::try_from(nstep).unwrap_or(i32::MAX);
    match get1_a(km, "steps", true, mxval)? {
        Some(steps) if !steps.is_empty() => Ok(steps),
        _ => Err(read_error(
            ErrorCode::Inter,
            "The steps of a wcs are not KeyMaps (internal AST programming error).",
        )),
    }
}

/// What a step gives: its frame, the transform from it to the frame of the
/// next step (joined to the Mapping from the frame's ASDF axis values to the
/// Frame's), and that last Mapping on its own.
pub(super) struct Step {
    pub(super) frame: DynFrame,
    pub(super) map: Option<Nested>,
    pub(super) pmap: Option<DynMapping>,
}

/// The step `km` of a `wcs`.
///
/// If `report` is true, a missing or null transform is an error.
/// `nax_hint` is the number of axes the frame should have when there is no
/// transform to give it (the number of outputs of the previous step's
/// transform), or 0 if it is not known.
///
/// # Errors
///
/// [`ErrorCode::Byaml`] for a transform that is required and absent, and the
/// errors of reading the transform and the frame.
// C: ReadStep (:11412). C returns the unit-scaling Mapping only to a caller
// that asks for it; the port always returns it and the first step's caller
// drops it.
pub(super) fn read_step(
    r: &mut AsdfReader,
    km: &KeyMap,
    report: bool,
    nax_hint: usize,
) -> AstResult<Step> {
    read_step_inner(r, km, report, nax_hint)
        .map_err(|e| e.with_context("Error occurred when reading an ASDF 'step' object."))
}

fn read_step_inner(
    r: &mut AsdfReader,
    km: &KeyMap,
    report: bool,
    nax_hint: usize,
) -> AstResult<Step> {
    if !is_a(km, "step")? {
        // C names another class in this message.
        return Err(error_naming_class_in(
            km,
            ErrorCode::Inter,
            "astRead(StcChan)",
            |class| {
                format!(
                    "Expected KeyMap to hold an ASDF step but got a {class} (internal AST \
                 programming error)."
                )
            },
        ));
    }

    // A YAML null is stored as the string "null", so a transform that is
    // not a mapping is taken to be absent.
    let subkm = if km.map_has_key("transform")? && km.map_type("transform")? != AstType::Object {
        if report {
            return Err(error_naming_class(km, ErrorCode::Byaml, |class| {
                format!("Failed to find property 'transform' in a '{class}'.")
            }));
        }
        None
    } else {
        get0_a(km, "transform", !report, Some("transform"))?
    };

    let (stepmap, nax) = match subkm {
        Some(subkm) => {
            let stepmap = read_transform(r, subkm)?;
            let nax = stepmap.map.nin();
            (Some(stepmap), nax)
        }
        None => (None, nax_hint),
    };

    let frame_km = get0_a(km, "frame", false, Some("frame"))?.ok_or_else(|| {
        read_error(
            ErrorCode::Inter,
            "No frame (internal AST programming error).",
        )
    })?;
    let (frame, axesmap) = read_frame(frame_km, nax)?;

    let map = match (&axesmap, stepmap) {
        (Some(axesmap), Some(stepmap)) => {
            let size = Size::wrap(Size::of(axesmap.as_ref()), stepmap.size)?;
            let mut inverse = axesmap.clone_box();
            inverse.invert();
            let mut cmp = series(inverse, stepmap.map)?;
            // The CmpMap records the inverted direction; the component itself
            // keeps the axes Mapping's own Invert, as C's re-inversion of the
            // shared Mapping leaves it.
            cmp.set_first_orientation(axesmap.is_inverted());
            Some(Nested {
                map: Box::new(cmp),
                size,
            })
        }
        (_, stepmap) => stepmap,
    };
    Ok(Step {
        frame,
        map,
        pmap: axesmap,
    })
}

/// The Frame the GWCS frame `km` describes, with `nax` axes if its
/// properties do not say how many (0 if that is not known either), and the
/// Mapping from the frame's ASDF axis values to the Frame's, if they differ.
///
/// A celestial frame is read by [`read_celestial_frame`]; any other frame
/// whose class names a `frame` becomes a basic Frame, its Domain its name and
/// each axis's Symbol, Unit and Label its name, unit and physical type (or
/// its name if it has no physical type).
///
/// # Errors
///
/// - [`ErrorCode::Basdf`] if the properties give a number of axes other
///   than a known `nax`.
/// - [`ErrorCode::Byaml`] for a frame class the reader does not know, and
///   for properties of different lengths.
// C: ReadFrame (:8669).
pub(super) fn read_frame(km: &KeyMap, nax: usize) -> AstResult<(DynFrame, Option<DynMapping>)> {
    read_frame_inner(km, nax)
        .map_err(|e| e.with_context("Error occurred when reading an ASDF 'frame' object."))
}

/// Refuse a frame of more than [`MAX_YAML_FRAME_AXES`] axes, given by its
/// `naxes` or by the transform beside it.
// Port-only limit: C makes a Frame of as many axes as either gives, however
// many. A Frame of more axes taken from a transform would fail the limit on
// the simplification of that transform.
fn check_frame_axes(n: usize) -> AstResult<()> {
    if n > MAX_YAML_FRAME_AXES {
        return Err(read_error(
            ErrorCode::Yaml,
            &format!("A frame with more than {MAX_YAML_FRAME_AXES} axes cannot be read."),
        ));
    }
    Ok(())
}

fn read_frame_inner(km: &KeyMap, nax: usize) -> AstResult<(DynFrame, Option<DynMapping>)> {
    expect_class(km, "frame", |class| {
        format!("Expected KeyMap to hold a frame but got a {class}")
    })?;
    if is_a(km, "celestial_frame")? {
        let (frame, map) = read_celestial_frame(km)?;
        return Ok((Box::new(frame), map));
    }

    // The class is read directly, not through `is_a`, to refuse the
    // subclasses of frame the reader does not support.
    let km_class = get_asdf_class(km)?;
    if !km_class.contains("/frame") {
        return Err(read_error(
            ErrorCode::Byaml,
            &format!(
                "The supplied ASDF wcs contains a '{km_class}' obect, which is not yet \
                 supported by the AST library."
            ),
        ));
    }

    let name = get0_c(km, "name", true, None)?;

    // Once one property gives the number of axes, every later one must have
    // that many values, which a negative `mxdim` asks for. None holds more
    // values than the longest of them.
    let mut mxlen = 0;
    for key in ["axes_order", "axes_names", "unit", "axis_physical_types"] {
        mxlen = mxlen.max(km.map_length(key)?);
    }
    let mxdim_max = i32::try_from(mxlen).unwrap_or(i32::MAX);
    let mut ndim = 0_usize;
    let mut mxdim = mxdim_max;
    if let Some(order) = get1_i(km, "axes_order", true, mxdim_max)? {
        ndim = order.len();
        mxdim = -(ndim as i32);
    }
    let axes_names = get1_c(km, "axes_names", true, mxdim)?;
    if let Some(v) = &axes_names {
        ndim = v.len();
        mxdim = -(ndim as i32);
    }
    let unit = get1_c(km, "unit", true, mxdim)?;
    if let Some(v) = &unit {
        ndim = v.len();
        mxdim = -(ndim as i32);
    }
    let types = get1_c(km, "axis_physical_types", true, mxdim)?;
    if let Some(v) = &types {
        ndim = v.len();
        mxdim = -(ndim as i32);
    }

    // Failing those, the number of axes is the `naxes` property, or two for
    // a `frame2d`. The frame schema does not define `naxes`; gwcs writes it
    // with `axes_type`, and the writer here writes it alone.
    if mxdim >= 0 && km.map_has_key("naxes")? {
        let naxes = get0_i(km, "naxes", false, 0)?;
        let Ok(n) = usize::try_from(naxes) else {
            return Err(read_error(
                ErrorCode::Basdf,
                &format!("The number of axes in an ASDF frame ({naxes}) is negative."),
            ));
        };
        check_frame_axes(n)?;
        ndim = n;
        mxdim = -naxes;
    } else if mxdim >= 0 && nax == 0 && km_class.contains("/frame2d-") {
        ndim = 2;
        mxdim = -2;
    }

    if mxdim >= 0 {
        check_frame_axes(nax)?;
        ndim = nax;
    } else if ndim != nax && nax > 0 {
        return Err(match &name {
            Some(name) => read_error(
                ErrorCode::Basdf,
                &format!(
                    "The number of axes in the ASDF '{name}' frame ({ndim}) is wrong - \
                     expected {nax}."
                ),
            ),
            None => read_error(
                ErrorCode::Basdf,
                &format!(
                    "The number of axes in the supplied ASDF frame ({ndim}) is wrong - \
                     expected {nax}."
                ),
            ),
        });
    }

    crate::mappings::check_init_mapping("Frame", ndim, ndim)?;
    let mut result = BasicFrameBuilder::new(ndim).build()?;
    if let Some(name) = &name {
        Frame::set_domain(&mut result, name)?;
    }
    // Every property present holds exactly `ndim` values: the first one read
    // set `ndim` and the later ones were held to it, and when none is present
    // `ndim` is from `naxes`, the class or `nax`, and no vector is indexed.
    for iaxis in 0..ndim {
        let axis = iaxis + 1;
        if let Some(names) = &axes_names {
            result.set_symbol(axis, &names[iaxis])?;
        }
        if let Some(unit) = &unit {
            result.set_unit(axis, &unit[iaxis])?;
        }
        if let Some(types) = &types {
            result.set_label(axis, &types[iaxis])?;
        } else if let Some(names) = &axes_names {
            result.set_label(axis, &names[iaxis])?;
        }
    }
    Ok((Box::new(result), None))
}

/// The SkyFrame the GWCS celestial frame `km` describes, and the Mapping
/// from its axis values, in degrees, arc-minutes, arc-seconds or radians, to
/// the SkyFrame's radians, if they differ.
///
/// The axes are swapped if the physical types give latitude first.
/// An axis in arc-seconds is scaled as one in arc-minutes, as in the C
/// library.
///
/// # Errors
///
/// [`ErrorCode::Basdf`] for an unsupported unit or reference frame, or
/// physical types that do not match the reference frame; and, a divergence
/// of the port, for an axis in radians beside one in another unit.
// C: ReadCelestialFrame (:7686). C gives `arcsec` the factor of `arcmin`
// (AST__DD2R/60.0). For `rad` C assigns no factor, and reads the
// uninitialized element when the other axis has a unit that is scaled; the
// port reports an error for that input rather than inventing a value.
pub(super) fn read_celestial_frame(km: &KeyMap) -> AstResult<(SkyFrame, Option<DynMapping>)> {
    read_celestial_frame_inner(km).map_err(|e| {
        e.with_context("Error occurred when reading an ASDF 'celestial_frame' object.")
    })
}

fn read_celestial_frame_inner(km: &KeyMap) -> AstResult<(SkyFrame, Option<DynMapping>)> {
    expect_class(km, "celestial_frame", |class| {
        format!("Expected KeyMap to hold a frame but got a {class}")
    })?;
    let mut result = SkyFrame::new(SkySystem::Icrs);

    let subkm = get0_a(km, "reference_frame", false, Some("baseframe"))?.ok_or_else(|| {
        read_error(
            ErrorCode::Inter,
            "No reference frame (internal AST programming error).",
        )
    })?;
    let system = read_base_frame(subkm, &mut result)?;

    let mut map = None;
    // An `mxval` of -2 gives exactly two values, so `unit[0]`, `unit[1]`,
    // `types[0]` and `types[1]` below exist.
    if let Some(unit) = get1_c(km, "unit", false, -2)? {
        let ndim = unit.len();
        let mut scale: [Option<f64>; 2] = [None; 2];
        let mut use_matrix = false;
        let mut do_scale = false;
        let mut lscale = None;
        for iaxis in 0..2 {
            match unit[iaxis].as_str() {
                "deg" => scale[iaxis] = Some(DD2R),
                "arcmin" | "arcsec" => scale[iaxis] = Some(DD2R / 60.0),
                "rad" => {}
                other => {
                    return Err(read_error(
                        ErrorCode::Basdf,
                        &format!(
                            "The supplied ASDF celestial_frame uses unsupported unit '{other}' \
                             on axis {}.",
                            iaxis + 1
                        ),
                    ));
                }
            }
            if scale[iaxis].is_some() {
                do_scale = true;
            }
            if iaxis > 0 && scale[iaxis] != lscale {
                use_matrix = true;
            }
            lscale = scale[iaxis];
        }
        if do_scale {
            let [Some(s0), Some(s1)] = scale else {
                let iaxis = if scale[0].is_none() { 1 } else { 2 };
                return Err(read_error(
                    ErrorCode::Basdf,
                    &format!(
                        "The supplied ASDF celestial_frame uses unit 'rad' on axis {iaxis} \
                         and a scaled unit on the other, which this port does not read."
                    ),
                ));
            };
            let mut scaling: DynMapping = if use_matrix {
                Box::new(MatrixMap::diagonal(2, 2, &[s0, s1])?)
            } else {
                Box::new(ZoomMap::new(ndim, s0)?)
            };
            // The restricted simplification of the whole chain may merge
            // this Mapping into its neighbours.
            scaling.set_allow_simplify(true);
            map = Some(scaling);
        }
    }

    let mut swap = false;
    if let Some(types) = get1_c(km, "axis_physical_types", false, -2)? {
        match get_ucd(system) {
            None => {
                return Err(read_error(
                    ErrorCode::Basdf,
                    &format!(
                        "The supplied ASDF celestial_frame has an unsupported system ({}).",
                        system.as_str()
                    ),
                ));
            }
            Some((lon_ucd, lat_ucd)) => {
                if types[0] == lat_ucd && types[1] == lon_ucd {
                    swap = true;
                } else if types[0] != lon_ucd || types[1] != lat_ucd {
                    return Err(read_error(
                        ErrorCode::Basdf,
                        &format!(
                            "The supplied ASDF {} celestial_frame unexpected axis types '{}' \
                             and '{}' (expected {lon_ucd} and {lat_ucd}).",
                            system.as_str(),
                            types[0],
                            types[1]
                        ),
                    ));
                }
            }
        }
    }
    if swap {
        result.perm_axes(&[2, 1])?;
    }
    Ok((result, map))
}

/// Set the System of `frm`, and its observer, epoch and equinox as the
/// system uses them, from the astropy reference frame `km`, and return the
/// System.
///
/// # Errors
///
/// [`ErrorCode::Basdf`] for a reference frame the reader does not know, and
/// the errors of reading its attributes.
// C: ReadBaseFrame (:7553). Both `barycentricmeanecliptic` and `ecliptic`
// are read as the ecliptic.
pub(super) fn read_base_frame(km: &KeyMap, frm: &mut SkyFrame) -> AstResult<SkySystem> {
    read_base_frame_inner(km, frm)
        .map_err(|e| e.with_context("Error occurred when reading an ASDF 'base_frame' object."))
}

fn read_base_frame_inner(km: &KeyMap, frm: &mut SkyFrame) -> AstResult<SkySystem> {
    expect_class(km, "baseframe", |class| {
        format!("Expected KeyMap to hold a baseframe but got a {class}")
    })?;
    let result = if is_a(km, "icrs")? {
        SkySystem::Icrs
    } else if is_a(km, "fk4")? {
        SkySystem::Fk4
    } else if is_a(km, "fk4noeterms")? {
        SkySystem::Fk4NoE
    } else if is_a(km, "fk5")? {
        SkySystem::Fk5
    } else if is_a(km, "galactic")? {
        SkySystem::Galactic
    } else if is_a(km, "supergalactic")? {
        SkySystem::Supergalactic
    } else if is_a(km, "barycentricmeanecliptic")? {
        SkySystem::Ecliptic
    } else if is_a(km, "altaz")? {
        SkySystem::Azel
    } else {
        return Err(error_naming_class(km, ErrorCode::Basdf, |class| {
            format!(
                "The supplied ASDF celestial_frame has an unsupported reference frame ({class})."
            )
        }));
    };
    frm.set_system(result);

    let attskm = get0_a(km, "frame_attributes", false, None)?.ok_or_else(|| {
        read_error(
            ErrorCode::Inter,
            "No frame attributes (internal AST programming error).",
        )
    })?;
    if result == SkySystem::Azel {
        let location =
            get0_a(attskm, "location", false, Some("earthlocation"))?.ok_or_else(|| {
                read_error(
                    ErrorCode::Inter,
                    "No location (internal AST programming error).",
                )
            })?;
        read_earth_location(location, frm)?;
    }
    if matches!(result, SkySystem::Fk4 | SkySystem::Fk4NoE | SkySystem::Azel) {
        let epoch = get_time(attskm, "obstime", frm)?;
        frm.set_epoch_mjd(epoch);
    }
    if matches!(
        result,
        SkySystem::Fk4 | SkySystem::Fk4NoE | SkySystem::Fk5 | SkySystem::Ecliptic
    ) {
        let equinox = get_time(attskm, "equinox", frm)?;
        frm.set_equinox_mjd(equinox);
    }
    Ok(result)
}

/// The UCDs of the longitude and latitude axes of the sky system `system`,
/// or `None` for a system that has none.
// C: GetUCD (:5607).
pub(super) fn get_ucd(system: SkySystem) -> Option<(&'static str, &'static str)> {
    match system {
        SkySystem::Icrs
        | SkySystem::Fk4
        | SkySystem::Fk4NoE
        | SkySystem::Fk5
        | SkySystem::Gappt
        | SkySystem::J2000 => Some(("pos.eq.ra", "pos.eq.dec")),
        SkySystem::Ecliptic => Some(("pos.ecliptic.lon", "pos.ecliptic.lat")),
        SkySystem::Galactic => Some(("pos.galactic.lon", "pos.galactic.lat")),
        SkySystem::Supergalactic => Some(("pos.supergalactic.lon", "pos.supergalactic.lat")),
        SkySystem::Azel => Some(("pos.az.azi", "pos.az.alt")),
        _ => None,
    }
}
