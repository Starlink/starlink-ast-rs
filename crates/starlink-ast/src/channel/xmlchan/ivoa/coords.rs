// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The readers of an STC-X `AstroCoords` element and of the coordinate
//! values it holds: a `Position2D` (or `Position3D`), `Time`, `Spectral`
//! and `Redshift` element, each giving the uncertainty of its axes and
//! ancillary Regions (its value, error, resolution, size and pixel size);
//! an `AstronTime` element (a `StartTime`, `StopTime` or time value) read
//! into a TimeFrame; a time converted to the Modified Julian Date of an
//! Epoch; and the `PosAngle` of an ellipse.
//!
//! The ancillary Regions of an `AstroCoords` element are combined into
//! Regions of all the axes of the coordinate system, one under each of the
//! keys of an Stc's ancillary KeyMaps, and are later moved to the centre of
//! the location's Region.

// C: xmlchan.c. One function here for each C function, of the same name in
// snake case; the ranges are on each function.
//
// C's component Frames are pointers into the Frame it is given, which the
// readers and the settings of Epoch, reference position and rest frequency
// change in place; here each is found again in `frm` with
// `primary_frame_mut` when it is used, from the index of its first axis.
// C's out-parameters are returned in tuples, with the KeyMap C always
// creates (it returns NULL only on error) as a KeyMap.
//
// A reader's `Report( FAILURE )` is `return Err(chan.fail(..))`: C goes on
// with the status set, and every later call is then a no-op, so the first
// failure is the one reported either way.

use super::super::XmlChan;
use super::super::tree::{XmlElement, XmlItem};
use super::coord_area::{ANCILLARY_KEYS, EpochText, fmt_g, reg_set_epoch};
use super::frames::{redshift_sys, spec_sys, time_scale_reader};
use super::{
    IvoaScan, Severity, c_buffer, elem_list_d, elem_value_d, is_c_space, scan_ivoa_element,
};
use crate::attributes::chr_len;
use crate::constants::BAD_VALUE;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::frames::find_frame::{convert, frame_class_name};
use crate::frames::specframe::as_spec_frame_mut;
use crate::frames::{
    CmpFrame, Frame, FrameRef, SkyFrame, SpecFrame, SpecSystem, TimeFrame, TimeScale, TimeSystem,
    pick_axes,
};
use crate::keymap::KeyMap;
use crate::mappings::{DynMapping, Mapping, UnitMap};
use crate::regions::{
    BoxRegionBuilder, DynRegion, EllipseBuilder, FrameSetting, Interval, PointListBuilder,
    PrismBuilder, Region, STC_ERROR, STC_NAME, STC_PIXSZ, STC_RES, STC_SIZE, STC_VALUE,
};
use crate::serial::AnyObject;
use crate::units::unit_mapper;

/// Degrees to radians, as C's `AST__DD2R` gives it.
const DD2R: f64 = 0.017_453_292_519_943_295;

/// The time an `AstronTime` element (a `StartTime` or `StopTime`) gives, in
/// the system, units and time scale of `frm`.
///
/// The element holds a `JDTime`, `MJDTime` or `ISOTime` element, and may
/// hold a `TimeOffset` (in the units of its `unit` attribute, days by
/// default) and a `TimeScale` (or `Timescale`) element.
/// The time read is the TimeOrigin of a copy of `frm` in the system the
/// element uses, and the result is the offset converted into `frm`.
/// Where `frm` has no TimeScale, System, TimeOrigin or Unit set, it takes
/// the element's.
///
/// # Errors
///
/// [`ErrorCode::Badin`](crate::error::ErrorCode::Badin), through
/// [`XmlChan::report`], for an ISO time that cannot be read and for times
/// that cannot be converted into `frm`, and the errors of the element and
/// time scale readers.
// C: xmlchan.c `AstronTimeReader` (:1923-2248). The two failure messages
// are formatted into 200-byte buffers. C sets the TimeOrigin with the
// public `astSetD( cfrm, "TimeOrigin", val )`, a value in the current Unit,
// which is `set_time_origin_cur`; `astSetD` formats the value with
// AST__DBL_DIG (17) digits, so the text reads back to the same value.
pub(crate) fn astron_time_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &mut TimeFrame,
) -> AstResult<f64> {
    let mut val = BAD_VALUE;
    let names = [
        "JDTime|MJDTime|ISOTime",
        "TimeOffset",
        "TimeScale|Timescale",
    ];
    let scan = scan_ivoa_element(chan, elem, &names, &[1, 0, 0], &[1, 1, 1])?;

    let mut cfrm = frm.clone();
    if scan.count(2) > 0 {
        let ts = time_scale_reader(chan, scan.el[2][0])?;
        cfrm.set_timescale(ts)?;
        if !frm.test_timescale() {
            frm.set_timescale(ts)?;
        }
    }

    let time_type = scan.el[0][0].name.as_str();
    if time_type == "JDTime" {
        val = elem_value_d(chan, scan.el[0][0], 2400000.5)?;
        cfrm.set_system(TimeSystem::Jd)?;
        if !frm.test_system() {
            frm.set_system(TimeSystem::Jd)?;
        }
    } else if time_type == "ISOTime" {
        cfrm.set_system(TimeSystem::Mjd)?;
        if !frm.test_system() {
            frm.set_system(TimeSystem::Mjd)?;
        }
        let iso = scan.el[0][0].text();
        cfrm.clear_time_origin();
        if let Some(iso) = iso {
            let (value, nc) = cfrm.unformat(1, iso)?;
            val = value;
            if nc != iso.len() {
                let buff = c_buffer(
                    format!("contains unsupported ISO time format \"{iso}\""),
                    200,
                );
                return Err(chan.fail(elem, &buff));
            }
        }
    } else {
        val = elem_value_d(chan, scan.el[0][0], 2400000.5)?;
        cfrm.set_system(TimeSystem::Mjd)?;
        if !frm.test_system() {
            frm.set_system(TimeSystem::Mjd)?;
        }
    }

    cfrm.set_time_origin_cur(val)?;

    if !frm.test_time_origin() {
        match convert(&cfrm, frm, &[])? {
            Some(fs) => {
                let fval = fs.tran1(&[0.0], true)?[0];
                frm.set_time_origin_cur(fval)?;
            }
            None => {
                let buff = c_buffer(
                    format!(
                        "contains inconsistent timescale ({})",
                        cfrm.timescale().as_str()
                    ),
                    200,
                );
                return Err(chan.fail(elem, &buff));
            }
        }
    }

    let offset = if scan.count(1) > 0 {
        let offset = elem_value_d(chan, scan.el[1][0], 0.0)?;
        let unit = scan.el[1][0].attribute("unit").unwrap_or("d");
        Frame::set_unit(&mut cfrm, 1, unit)?;
        if !Frame::test_unit(frm, 1)? {
            Frame::set_unit(frm, 1, unit)?;
        }
        offset
    } else {
        0.0
    };

    let result = match convert(&cfrm, frm, &[])? {
        Some(fs) => fs.tran1(&[offset], true)?[0],
        None => {
            let buff = c_buffer(
                format!(
                    "contains inconsistent timescale ({})",
                    cfrm.timescale().as_str()
                ),
                200,
            );
            return Err(chan.fail(elem, &buff));
        }
    };
    Ok(result)
}

/// The Modified Julian Date, in TDB, of the time `time` in the system,
/// units and time scale of `frm`: the form a Frame's Epoch takes.
///
/// [`BAD_VALUE`] when `frm` cannot be converted to such a TimeFrame.
///
/// # Errors
///
/// The errors of setting the attributes of the copy of `frm` the time is
/// converted to, and of the conversion.
// C: xmlchan.c `MakeMJD` (:5444-5515). `astSetTimeOrigin` is the protected
// setter, a value in the default units of the System.
pub(crate) fn make_mjd(frm: &TimeFrame, time: f64) -> AstResult<f64> {
    let mut result = BAD_VALUE;
    let mut cfrm = frm.clone();
    cfrm.set_system(TimeSystem::Mjd)?;
    Frame::set_unit(&mut cfrm, 1, "d")?;
    cfrm.set_timescale(TimeScale::Tdb)?;
    cfrm.set_time_origin(0.0);
    if let Some(fs) = convert(frm, &cfrm, &[])? {
        result = fs.tran1(&[time], true)?[0];
    }
    Ok(result)
}

/// The position angle a `PosAngle` element gives, in radians from the
/// second axis through the first, the sense of the angles of a Region.
///
/// The value is in degrees, or in the units of the element's `unit`
/// attribute, `h`, `arcmin` or `arcsec`; its `reference` attribute `X` (the
/// default) gives an angle from the first axis to the second, and `Y` or
/// `North`, compared without regard to case, one from the second to the
/// first.
/// Any other `reference` is warned of, and taken to be `Y`.
///
/// # Errors
///
/// [`ErrorCode::Badin`](crate::error::ErrorCode::Badin), through
/// [`XmlChan::report`], for a value that is not a number or units that are
/// not an angle, and for the warning when Strict is set.
// C: xmlchan.c `PosAngleReader` (:6450-6541). Both messages are formatted
// into 200-byte buffers.
pub(crate) fn pos_angle_reader(chan: &mut XmlChan, elem: &XmlElement) -> AstResult<f64> {
    let mut result = elem_value_d(chan, elem, 0.0)?;

    let paunit = elem.attribute("unit");
    match paunit {
        None | Some("deg") => result *= DD2R,
        Some("h") => result *= 15.0 * DD2R,
        Some("arcmin") => result *= DD2R / 60.0,
        Some("arcsec") => result *= DD2R / 3600.0,
        Some(paunit) => {
            let buff = c_buffer(format!("contains unusable angle units \"{paunit}\""), 200);
            return Err(chan.fail(elem, &buff));
        }
    }

    let reference = elem.attribute("reference");
    match reference {
        None => result = std::f64::consts::FRAC_PI_2 - result,
        Some(r) if r.eq_ignore_ascii_case("X") => result = std::f64::consts::FRAC_PI_2 - result,
        Some(r) if !r.eq_ignore_ascii_case("Y") && !r.eq_ignore_ascii_case("North") => {
            let buff = c_buffer(
                format!(
                    "contains unusable reference attribute \"{r}\" (will assume \"Y\" \
                     instead)"
                ),
                200,
            );
            chan.report(elem, Severity::Warning, &buff)?;
        }
        Some(_) => {}
    }
    Ok(result)
}

/// What an `AstroCoords` element gives: the uncertainty of each kind of
/// axis, and the ancillary Regions of all the axes.
pub(crate) struct AstroCoords {
    /// The uncertainty Regions of the sky, time, spectral and redshift
    /// axes, in that order, each in the component Frame of its axes;
    /// `None` for a kind the element gives no uncertainty for.
    pub(crate) uncs: [Option<DynRegion>; 4],
    /// The ancillary KeyMap: the names of the axes under
    /// [`STC_NAME`], and a Region of all the axes under each of
    /// [`STC_ERROR`], [`STC_RES`], [`STC_SIZE`], [`STC_PIXSZ`] and
    /// [`STC_VALUE`] that any of the element's coordinates gives;
    /// `None` when there is nothing to hold.
    pub(crate) anc: Option<KeyMap>,
}

impl AstroCoords {
    /// Whether the element gives the uncertainty of any kind of axis.
    // C: the value `AstroCoordsReader` returns.
    pub(crate) fn has_uncertainty(&self) -> bool {
        self.uncs.iter().any(Option::is_some)
    }
}

/// Read the `AstroCoords` element `elem` for the Frame `frm` of its
/// coordinate system, whose axes are those of a sky (or terrestrial)
/// position, a time, a spectral value and a redshift, in that order, each
/// kind there or not.
///
/// The `Position2D` (or `Position3D`), `Time`, `Spectral` and `Redshift`
/// elements are read in the component Frames of their axes, which take
/// the units and systems they give where they have none.
/// A time value gives the Epoch of `frm` and of each component, a sky
/// position the reference position of the spectral and redshift Frames,
/// and a spectral value the rest frequency of the redshift Frame.
/// An element for a kind of axis `frm` does not have is warned of and
/// ignored.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], for the content of
/// the elements, [`ErrorCode::Inter`] for a component of Domain `TIME`
/// that is not a TimeFrame and for spectral and redshift components that
/// are not SpecFrames, and the errors of the readers and of making the
/// Regions.
// C: xmlchan.c `AstroCoordsReader` (:1276-1768). Its error for a time
// component that is not a TimeFrame names `AstroCoordAreaReader` and the
// class of the sky component (:1484-1487), as C has it (see
// docs/issues/c-library-quirks.md).
pub(crate) fn astro_coords_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &mut dyn Frame,
) -> AstResult<AstroCoords> {
    let mut uncs: [Option<DynRegion>; 4] = [None, None, None, None];

    let names = ["Position2D|Position3D", "Time", "Spectral", "Redshift"];
    let scan = scan_ivoa_element(chan, elem, &names, &[0; 4], &[1; 4])?;

    // The first axis of each component Frame, C's `pfrm`, `tfrm`, `sfrm`
    // and `rfrm`, and the ancillary KeyMap each reader returns.
    let mut p_axis = None;
    let mut t_axis = None;
    let mut s_axis = None;
    let mut r_axis = None;
    let mut panc: Option<KeyMap> = None;
    let mut tanc: Option<KeyMap> = None;
    let mut sanc: Option<KeyMap> = None;
    let mut ranc: Option<KeyMap> = None;

    let nax = frm.naxes();
    let mut anames: Vec<Option<String>> = vec![None; nax];
    let mut axis = 0;

    // C leaves `pos` unset when there is no Position2D, and then reads it
    // (:1600-1610); the port starts it bad, so that it gives no
    // reference position (see docs/issues/c-library-quirks.md).
    let mut pos = [BAD_VALUE; 2];
    let (afrm, _) = pick_axes(&*frm, &[1, 2])?;
    let dom = afrm.domain();
    let isearth = dom == "GEO_D" || dom == "GEO_C";
    if isearth || dom == "SKY" {
        p_axis = Some(axis);
        if scan.count(0) > 0 {
            let el = make_pos2d(chan, scan.el[0][0])?;
            let pfrm = frm.primary_frame(axis).0;
            let (unc, p, anc) = position2d_reader(chan, &el, pfrm)?;
            uncs[0] = unc;
            pos = p;
            if let Some(nam) = anc.get_0c(STC_NAME)? {
                anames[axis] = Some(nam.clone());
                anames[axis + 1] = Some(nam);
            }
            panc = Some(anc);
        }
        axis += 2;
    } else if scan.count(0) > 0 {
        let buff = c_buffer(
            format!(
                "contains a <{}> which is not being used.",
                scan.el[0][0].name
            ),
            100,
        );
        chan.report(elem, Severity::Warning, &buff)?;
    }

    let mut epoch = BAD_VALUE;
    let (afrm, _) = pick_axes(&*frm, &[axis + 1])?;
    if afrm.domain() == "TIME" {
        if !frm.primary_frame(axis).0.as_any().is::<TimeFrame>() {
            let class = match p_axis {
                Some(a) => frame_class_name(frm.primary_frame(a).0),
                None => "<NULL>",
            };
            return Err(AstError::new(
                ErrorCode::Inter,
                format!(
                    "AstroCoordAreaReader(XmlChan): {class} supplied where TimeFrame expected \
                     (internal AST programming error)."
                ),
            ));
        }
        t_axis = Some(axis);
        if scan.count(1) > 0 {
            let tfrm = time_frame_mut(frm, axis)?;
            let (unc, e, anc) = time_reader(chan, scan.el[1][0], tfrm)?;
            uncs[1] = unc;
            epoch = e;
            if let Some(nam) = anc.get_0c(STC_NAME)? {
                anames[axis] = Some(nam);
            }
            tanc = Some(anc);
        }
        axis += 1;
    } else if scan.count(1) > 0 {
        chan.report(
            elem,
            Severity::Warning,
            "contains a <Time> which is not needed",
        )?;
    }

    let mut rf = BAD_VALUE;
    let (afrm, _) = pick_axes(&*frm, &[axis + 1])?;
    if afrm.domain() == "SPECTRUM" {
        s_axis = Some(axis);
        if scan.count(2) > 0 {
            let sfrm = spec_frame_mut(frm, axis, "SpectralReader")?;
            let (unc, r, anc) = spectral_reader(chan, scan.el[2][0], sfrm)?;
            uncs[2] = unc;
            rf = r;
            if let Some(nam) = anc.get_0c(STC_NAME)? {
                anames[axis] = Some(nam);
            }
            sanc = Some(anc);
        }
        axis += 1;
    } else if scan.count(2) > 0 {
        chan.report(
            elem,
            Severity::Warning,
            "contains a <Spectral> which is not needed",
        )?;
    }

    let (afrm, _) = pick_axes(&*frm, &[axis + 1])?;
    if afrm.domain() == "REDSHIFT" {
        r_axis = Some(axis);
        if scan.count(3) > 0 {
            let rfrm = spec_frame_mut(frm, axis, "RedshiftReader")?;
            let (unc, anc) = redshift_reader(chan, scan.el[3][0], rfrm)?;
            uncs[3] = unc;
            if let Some(nam) = anc.get_0c(STC_NAME)? {
                anames[axis] = Some(nam);
            }
            ranc = Some(anc);
        }
    } else if scan.count(3) > 0 {
        chan.report(
            elem,
            Severity::Warning,
            "contains a <Redshift> which is not needed",
        )?;
    }

    // The time is the Epoch of each component and of the whole Frame.
    if epoch != BAD_VALUE {
        for a in [p_axis, t_axis, s_axis, r_axis].into_iter().flatten() {
            frm.primary_frame_mut(a).0.set_epoch_mjd(epoch)?;
        }
        frm.set_epoch_mjd(epoch)?;
    }

    // A celestial position is the reference position of the spectral and
    // redshift Frames, and a spectral value the rest frequency of the
    // redshift Frame.
    let sky: Option<SkyFrame> = p_axis.and_then(|a| {
        frm.primary_frame(a)
            .0
            .as_any()
            .downcast_ref::<SkyFrame>()
            .cloned()
    });
    let usable_pos = !isearth && pos[0] != BAD_VALUE && pos[1] != BAD_VALUE;
    if let (Some(s), Some(sky)) = (s_axis, &sky)
        && usable_pos
        && let Some(spec) = as_spec_frame_mut(frm.primary_frame_mut(s).0)
    {
        spec.set_ref_pos(Some(sky), pos[0], pos[1])?;
    }
    if let Some(r) = r_axis
        && rf != BAD_VALUE
        && let Some(spec) = as_spec_frame_mut(frm.primary_frame_mut(r).0)
    {
        spec.set_rest_freq(rf);
        if let Some(sky) = &sky
            && usable_pos
        {
            spec.set_ref_pos(Some(sky), pos[0], pos[1])?;
        }
    }

    // The ancillary Regions of the components combined into Regions of all
    // the axes.
    let mut anc = KeyMap::new();
    let mut empty = true;
    let anames: Vec<String> = anames.into_iter().map(Option::unwrap_or_default).collect();
    if anames.iter().any(|n| !n.is_empty()) {
        let refs: Vec<&str> = anames.iter().map(String::as_str).collect();
        anc.put_1c(STC_NAME, &refs, None)?;
        empty = false;
    }
    let comps = [
        (p_axis, &panc),
        (t_axis, &tanc),
        (s_axis, &sanc),
        (r_axis, &ranc),
    ];
    for key in ANCILLARY_KEYS {
        let mut use_it = false;
        let mut t: Option<DynRegion> = None;
        for (comp_axis, canc) in comps {
            let Some(comp_axis) = comp_axis else {
                continue;
            };
            // A zero-width Interval marks an item a component does not
            // give.
            let r = match ancillary_region(canc.as_ref(), key)? {
                Some(r) => {
                    use_it = true;
                    r
                }
                None => {
                    let cfrm = frm.primary_frame(comp_axis).0;
                    let zero = vec![0.0; cfrm.naxes()];
                    Box::new(Interval::from_bounds_frame(
                        cfrm.snapshot(),
                        zero.clone(),
                        zero,
                    )?)
                }
            };
            t = Some(match t {
                Some(t) => Box::new(PrismBuilder::from_dyn(t, r)?.build()?),
                None => r,
            });
        }
        if use_it && let Some(mut t) = t {
            t.set_region_fs(&*frm);
            let tt = simplified(t.as_ref(), "AstroCoordsReader")?;
            anc.put_0a(key, region_object(tt.as_ref())?, None)?;
            empty = false;
        }
    }

    Ok(AstroCoords {
        uncs,
        anc: (!empty).then_some(anc),
    })
}

/// The TimeFrame holding axis `axis` (0-based) of `frm`.
///
/// # Errors
///
/// [`ErrorCode::Inter`] when it is not a TimeFrame.
fn time_frame_mut(frm: &mut dyn Frame, axis: usize) -> AstResult<&mut TimeFrame> {
    let pfrm = frm.primary_frame_mut(axis).0;
    let class = frame_class_name(pfrm);
    pfrm.as_any_mut()
        .downcast_mut::<TimeFrame>()
        .ok_or_else(|| wrong_class("AstroCoordsReader", class, "TimeFrame"))
}

/// The SpecFrame holding axis `axis` (0-based) of `frm`, for the reader
/// `reader`.
///
/// # Errors
///
/// [`ErrorCode::Inter`] when it is not a SpecFrame.
// C hands the component to the reader as a Frame; it is the spectral or
// redshift component of an AstroCoordSystem, so a SpecFrame here.
fn spec_frame_mut<'a>(
    frm: &'a mut dyn Frame,
    axis: usize,
    reader: &str,
) -> AstResult<&'a mut SpecFrame> {
    let pfrm = frm.primary_frame_mut(axis).0;
    let class = frame_class_name(pfrm);
    as_spec_frame_mut(pfrm).ok_or_else(|| wrong_class(reader, class, "SpecFrame"))
}

/// The internal error of a `class` Frame given to `reader` where one of
/// class `expected` is needed.
fn wrong_class(reader: &str, class: &str, expected: &str) -> AstError {
    AstError::new(
        ErrorCode::Inter,
        format!(
            "{reader}(XmlChan): {class} supplied where {expected} expected (internal AST \
             programming error)."
        ),
    )
}

/// The Region `anc` holds under `key`, if it holds one.
///
/// # Errors
///
/// The errors of reading the KeyMap.
// C: `astMapGet0A( anc, key, &o )` and the cast of `o` to a Region; the
// KeyMaps the readers here build hold only Regions under the keys.
fn ancillary_region(anc: Option<&KeyMap>, key: &str) -> AstResult<Option<DynRegion>> {
    let Some(anc) = anc else {
        return Ok(None);
    };
    Ok(anc.get_0a(key)?.flatten().and_then(AnyObject::into_region))
}

/// `region` as an Object to store in a KeyMap.
///
/// # Errors
///
/// [`ErrorCode::Inter`] for a Region class with no Object variant.
fn region_object(region: &dyn Region) -> AstResult<AnyObject> {
    AnyObject::from_mapping(region).ok_or_else(|| {
        AstError::new(
            ErrorCode::Inter,
            "astMapPut0A(KeyMap): The Region has no Object class (internal AST programming \
             error).",
        )
    })
}

/// `region` simplified, as a Region, for the reader `reader`.
///
/// # Errors
///
/// The errors of simplifying it, and [`ErrorCode::Inter`] if the result
/// is not a Region.
// C: `astSimplify` of a Region.
fn simplified(region: &dyn Region, reader: &str) -> AstResult<DynRegion> {
    let simplified = <dyn Mapping>::simplify(region)?;
    AnyObject::from_mapping(simplified.as_ref())
        .and_then(AnyObject::into_region)
        .ok_or_else(|| {
            AstError::new(
                ErrorCode::Inter,
                format!(
                    "{reader}(XmlChan): Simplifying a Region did not give a Region (internal \
                     AST programming error)."
                ),
            )
        })
}

/// A KeyMap holding the text of the first `Name` element of `scan`, which
/// is the element's names at index 0, under [`STC_NAME`].
///
/// # Errors
///
/// The errors of storing it.
// C: `astMapPut0C( *anc, AST__STCNAME, astXmlGetValue( scan->el[0][0], 0 ),
// NULL )`. C passes the NULL of a `Name` that holds no single item of
// character data on to `strlen`, and crashes; the port stores no name for
// it, as the frame readers leave such a Name's Title unset (see
// docs/issues/c-library-quirks.md).
fn name_keymap(scan: &IvoaScan<'_>) -> AstResult<KeyMap> {
    let mut anc = KeyMap::new();
    if scan.count(0) > 0
        && let Some(name) = scan.el[0][0].text()
    {
        anc.put_0c(STC_NAME, name, None)?;
    }
    Ok(anc)
}

/// Warn, through [`XmlChan::report`], of more than one `what` element
/// when `count` is more than one.
///
/// # Errors
///
/// [`ErrorCode::Badin`] when Strict is set.
// C: the `Report( .., WARNING, "contains more than one <..> element. AST can
// only use the first" )` of each of the four coordinate readers.
fn warn_of_more_than_one(
    chan: &mut XmlChan,
    elem: &XmlElement,
    count: usize,
    what: &str,
) -> AstResult<()> {
    if count > 1 {
        chan.report(
            elem,
            Severity::Warning,
            &format!("contains more than one <{what}> element. AST can only use the first"),
        )?;
    }
    Ok(())
}

/// The words of `text`, separated by white space as C's `isspace` sees it.
// C: `astChrSplit`.
fn c_words(text: &str) -> Vec<&str> {
    text.split(is_c_space).filter(|w| !w.is_empty()).collect()
}

/// A `Position2D` element made from the `Position3D` element `elem` by
/// dropping its third axis: its `unit` attribute cut to two words, its
/// `Name`, and its `Value3` and `Error3` cut to two values, as `Value2`
/// and `Error2`.
/// Any other element is returned as it is.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], for the content of
/// the element.
// C: xmlchan.c `MakePos2D` (:5516-5664). C's `pos` is unset before the
// first `ElemListD` and is shared by the Value3 and the Error3, so an
// Error3 of fewer than two values keeps those of the Value3; the port
// starts it bad (see docs/issues/c-library-quirks.md). A `unit` of no
// words gives no `unit` attribute.
pub(crate) fn make_pos2d(chan: &mut XmlChan, elem: &XmlElement) -> AstResult<XmlElement> {
    if elem.name != "Position3D" {
        return Ok(elem.clone());
    }
    let names = ["Name", "Error3", "Value3"];
    let scan = scan_ivoa_element(chan, elem, &names, &[1, 0, 0], &[1, 2, 1])?;

    let mut new = new_element("Position2D");
    if let Some(unit) = elem.attribute("unit") {
        let words = c_words(unit);
        if words.len() > 2 {
            new.attrs
                .push(("unit".to_string(), format!("{} {}", words[0], words[1])));
        } else if !words.is_empty() {
            new.attrs.push(("unit".to_string(), unit.to_string()));
        }
    }

    if scan.count(0) > 0 {
        let mut el = new_element("Name");
        if let Some(text) = scan.el[0][0].text() {
            el.items.push(XmlItem::Text(text.to_string()));
        }
        new.items.push(XmlItem::Element(el));
    }

    let mut pos = [BAD_VALUE; 3];
    if scan.count(2) > 0 {
        elem_list_d(chan, scan.el[2][0], &mut pos)?;
        let mut el = new_element("Value2");
        el.items.push(XmlItem::Text(two_values(&pos)));
        new.items.push(XmlItem::Element(el));
    }
    if scan.count(1) > 0 {
        elem_list_d(chan, scan.el[1][0], &mut pos)?;
        let mut el = new_element("Error2");
        el.items.push(XmlItem::Text(two_values(&pos)));
        new.items.push(XmlItem::Element(el));
    }
    Ok(new)
}

/// An element named `name` with no namespace, attributes or content.
// C: `astXmlAddElement( parent, name, NULL )`.
fn new_element(name: &str) -> XmlElement {
    XmlElement {
        name: name.to_string(),
        prefix: None,
        namespace: None,
        declarations: Vec::new(),
        attrs: Vec::new(),
        items: Vec::new(),
    }
}

/// The first two of `pos`, each formatted with 17 significant digits.
// C: `sprintf( buff, "%.*g %.*g", AST__DBL_DIG, pos[0], AST__DBL_DIG,
// pos[1] )`.
fn two_values(pos: &[f64]) -> String {
    format!("{} {}", fmt_g(pos[0]), fmt_g(pos[1]))
}

/// The uncertainty a `Position2D` element gives in the two-axis sky Frame
/// `frm`, the position it gives (each axis [`BAD_VALUE`] when it gives
/// none), and a KeyMap of its ancillary Regions.
///
/// The `unit` attribute gives the units of both axes, or of each in turn.
/// The KeyMap holds the `Name` under [`STC_NAME`], a PointList of the
/// `Value2` under [`STC_VALUE`], and under [`STC_ERROR`], [`STC_RES`],
/// [`STC_SIZE`] and [`STC_PIXSZ`] a Box of half the sizes the `Error2`,
/// `Resolution2`, `Size2` and `PixSize2` give around the origin, or an
/// Ellipse of those half-sizes for the `Error2PA`, `Resolution2PA`,
/// `Size2PA` and `PixSize2PA` forms.
/// The uncertainty is the Region of the error, and `None` when there is
/// none.
/// Only the first of two errors, resolutions, sizes or pixel sizes is
/// used, and the second is warned of.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], for a missing
/// `Name` or `unit`, for units that are not an angle, and for the content
/// of the elements, and the errors of making the Regions.
// C: xmlchan.c `Position2DReader` (:6542-6935). C's `hw` is unset before
// the first `ElemListD` or `Error2PAReader` and is shared by the four
// items, so one of fewer than two values keeps those of the item before;
// the port starts it bad (see docs/issues/c-library-quirks.md).
pub(crate) fn position2d_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &dyn Frame,
) -> AstResult<(Option<DynRegion>, [f64; 2], KeyMap)> {
    let mut result = None;
    let mut pos = [BAD_VALUE; 2];

    let names = [
        "Name",
        "Error2|Error2PA",
        "Value2",
        "Resolution2|Resolution2PA",
        "Size2|Size2PA",
        "PixSize2|PixSize2PA",
    ];
    let scan = scan_ivoa_element(chan, elem, &names, &[1, 0, 0, 0, 0, 0], &[1, 2, 1, 2, 2, 2])?;

    let mut anc = name_keymap(&scan)?;

    let Some(unit) = elem.attribute("unit") else {
        return Err(chan.fail(elem, "contains no unit attribute"));
    };
    let words = c_words(unit);
    let (unit1, unit2) = match words.first() {
        Some(w0) => (*w0, *words.get(1).unwrap_or(w0)),
        None => ("", ""),
    };

    let Some(map1) = unit_mapper(unit1, "rad")? else {
        return Err(chan.fail(elem, "contains unusable units for axis 1"));
    };
    let map2 = if unit1 != unit2 {
        match unit_mapper(unit2, "rad")? {
            Some(map2) => Some(map2),
            None => return Err(chan.fail(elem, "contains unusable units for axis 2")),
        }
    } else {
        None
    };
    let maps = (&map1, map2.as_ref());

    if scan.count(2) > 0 {
        elem_list_d(chan, scan.el[2][0], &mut pos)?;
        to_radians(maps, &mut pos)?;
        if pos[1] == BAD_VALUE {
            chan.report(elem, Severity::Warning, "contains an unreadable <Value>")?;
        }
        let r = PointListBuilder::from_dyn(frm.snapshot(), vec![pos.to_vec()])?.build()?;
        anc.put_0a(STC_VALUE, AnyObject::PointList(r), None)?;
    }

    let mut hw = [BAD_VALUE; 2];
    let items = [
        (1, "Error", "Error2", STC_ERROR),
        (3, "Resolution", "Resolution2", STC_RES),
        (4, "Size", "Size2", STC_SIZE),
        (5, "PixSize", "PixSize2", STC_PIXSZ),
    ];
    for (j, what, plain, key) in items {
        if scan.count(j) > 0 {
            warn_of_more_than_one(chan, elem, scan.count(j), what)?;
            let r = position2d_item(chan, scan.el[j][0], plain, maps, &mut hw, frm)?;
            anc.put_0a(key, region_object(r.as_ref())?, None)?;
            if key == STC_ERROR {
                result = Some(r);
            }
        }
    }
    Ok((result, pos, anc))
}

/// Convert `vals` in place from the units of the axes to radians, with
/// `maps.0` for both or, when `maps.1` is given, for the first only.
///
/// # Errors
///
/// The errors of the transformation.
// C: the `astTran1` pairs of `Position2DReader`, e.g. :6709-6714.
fn to_radians(maps: (&DynMapping, Option<&DynMapping>), vals: &mut [f64; 2]) -> AstResult<()> {
    match maps.1 {
        None => {
            let out = maps.0.tran1(vals, true)?;
            vals.copy_from_slice(&out);
        }
        Some(map2) => {
            vals[0] = maps.0.tran1(&vals[..1], true)?[0];
            vals[1] = map2.tran1(&vals[1..], true)?[0];
        }
    }
    Ok(())
}

/// The Region of one of a `Position2D` element's errors, resolutions,
/// sizes or pixel sizes, the element `el`, which is of the plain form when
/// it is named `plain` and of the position angle form otherwise: a Box,
/// or an Ellipse, of half its sizes around the origin of `frm`.
/// `hw` receives the half-sizes.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], for the content of
/// the element, and the errors of making the Region.
// C: xmlchan.c:6732-6772, repeated for each item at :6779-6820,
// :6827-6868 and :6875-6916.
fn position2d_item(
    chan: &mut XmlChan,
    el: &XmlElement,
    plain: &str,
    maps: (&DynMapping, Option<&DynMapping>),
    hw: &mut [f64; 2],
    frm: &dyn Frame,
) -> AstResult<DynRegion> {
    let pa = if el.name == plain {
        elem_list_d(chan, el, hw)?;
        BAD_VALUE
    } else {
        error2pa_reader(chan, el, hw)?
    };
    to_radians(maps, hw)?;
    if hw[0] != BAD_VALUE {
        hw[0] *= 0.5;
    }
    if hw[1] != BAD_VALUE {
        hw[1] *= 0.5;
    }
    let cen = vec![0.0, 0.0];
    Ok(if pa != BAD_VALUE {
        Box::new(EllipseBuilder::from_dyn(frm.snapshot(), cen, *hw, pa)?.build()?)
    } else {
        Box::new(BoxRegionBuilder::from_dyn(frm.snapshot(), cen, hw.to_vec())?.build()?)
    })
}

/// The position angle of an `Error2PA` element (or a `Resolution2PA`,
/// `Size2PA` or `PixSize2PA`, which are the same), in radians from the
/// second axis through the first; `size` receives the two sizes of its
/// `Size` element.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], for a missing
/// `Size` or `PosAngle` and for the content of the elements.
// C: xmlchan.c `Error2PAReader` (:3902-3983). C reads the PosAngle with
// `scan->el[1][0]`, which is a NULL dereference when there is none; the
// port fails as the scan fails for a missing Size (see
// docs/issues/c-library-quirks.md).
pub(crate) fn error2pa_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    size: &mut [f64; 2],
) -> AstResult<f64> {
    let scan = scan_ivoa_element(chan, elem, &["Size", "PosAngle"], &[1, 0], &[1, 1])?;
    elem_list_d(chan, scan.el[0][0], size)?;
    let Some(pa) = scan.el[1].first() else {
        return Err(chan.fail(
            elem,
            "contains 0 <PosAngle> elements but at least 1 is needed",
        ));
    };
    pos_angle_reader(chan, pa)
}

/// The uncertainty a `Time` element gives in the TimeFrame `frm`, the
/// Epoch its time value gives (a Modified Julian Date in TDB, or
/// [`BAD_VALUE`] when it gives none), and a KeyMap of its ancillary
/// Regions.
///
/// The values are in the units of the element's `unit` attribute, which
/// `frm` takes if it has no Unit set; the Regions are in the units of
/// `frm`, and keep its Title.
/// The KeyMap holds the `Name` under [`STC_NAME`], an Interval of the
/// `TimeInstant` under [`STC_VALUE`], and under [`STC_ERROR`],
/// [`STC_RES`], [`STC_SIZE`] and [`STC_PIXSZ`] an Interval of half the
/// `Error`, `Resolution`, `Size` and `PixSize` either side of zero.
/// The uncertainty is the Interval of the error, and `None` when there is
/// none.
/// The time value gives `frm` its TimeScale, System and TimeOrigin where
/// it has none, as [`astron_time_reader`] does, and its units.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], for a missing
/// `Name` and for the content of the elements, and the errors of
/// [`astron_time_reader`] and of making the Regions.
// C: xmlchan.c `TimeReader` (:11303-11633). Without a `unit` C's `cfrm` is
// a clone of `frm`, the same object, so the time value is read into `frm`
// itself and the attributes passed back are its own.
pub(crate) fn time_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &mut TimeFrame,
) -> AstResult<(Option<DynRegion>, f64, KeyMap)> {
    let mut result = None;
    let mut epoch = BAD_VALUE;

    let names = [
        "Name",
        "Error",
        "TimeInstant",
        "Resolution",
        "Size",
        "PixSize",
    ];
    let scan = scan_ivoa_element(chan, elem, &names, &[1, 0, 0, 0, 0, 0], &[1, 2, 1, 2, 2, 2])?;

    let mut anc = name_keymap(&scan)?;

    let unit = elem.attribute("unit");

    // The units the Regions are given at the end, when they differ from
    // the element's.
    let mut funit: Option<String> = None;
    let mut title: Option<String> = None;
    let mut copy: Option<TimeFrame> = None;
    if let Some(unit) = unit
        && chr_len(unit) > 0
    {
        let mut cfrm = frm.clone();
        if Frame::test_title(frm) {
            title = Some(Frame::title(frm)?);
        }
        Frame::set_unit(&mut cfrm, 1, unit)?;
        if let Some(title) = &title {
            Frame::set_title(&mut cfrm, title)?;
        }
        if Frame::test_unit(frm, 1)? {
            let f = Frame::unit(frm, 1)?;
            if f != unit {
                funit = Some(f);
            }
        } else {
            Frame::set_unit(frm, 1, unit)?;
        }
        copy = Some(cfrm);
    }

    if scan.count(2) > 0 {
        let value = match copy.as_mut() {
            Some(cfrm) => astron_time_reader(chan, scan.el[2][0], cfrm)?,
            None => astron_time_reader(chan, scan.el[2][0], frm)?,
        };
        let cfrm = copy.clone().unwrap_or_else(|| frm.clone());
        epoch = make_mjd(&cfrm, value)?;

        if cfrm.test_timescale() {
            frm.set_timescale(cfrm.timescale())?;
        }
        if cfrm.test_system() {
            frm.set_system(cfrm.system())?;
        }
        if Frame::test_unit(&cfrm, 1)? {
            Frame::set_unit(frm, 1, &Frame::unit(&cfrm, 1)?)?;
        }
        if cfrm.test_time_origin() {
            frm.set_time_origin(cfrm.time_origin());
        }

        let mut r: DynRegion = Box::new(Interval::from_bounds_frame(
            Box::new(cfrm),
            vec![value],
            vec![value],
        )?);
        time_units_and_title(r.as_mut(), funit.as_deref(), title.as_deref())?;
        anc.put_0a(STC_VALUE, region_object(r.as_ref())?, None)?;
    }

    let items = [
        (1, "Error", STC_ERROR),
        (3, "Resolution", STC_RES),
        (4, "Size", STC_SIZE),
        (5, "PixSize", STC_PIXSZ),
    ];
    for (j, what, key) in items {
        if scan.count(j) > 0 {
            warn_of_more_than_one(chan, elem, scan.count(j), what)?;
            let v = elem_value_d(chan, scan.el[j][0], BAD_VALUE)?;
            if v != BAD_VALUE {
                let ubnd = 0.5 * v.abs();
                let lbnd = -ubnd;
                let cfrm = copy.as_ref().unwrap_or(frm);
                let mut r: DynRegion = Box::new(Interval::from_bounds_frame(
                    Box::new(cfrm.clone()),
                    vec![lbnd],
                    vec![ubnd],
                )?);
                time_units_and_title(r.as_mut(), funit.as_deref(), title.as_deref())?;
                anc.put_0a(key, region_object(r.as_ref())?, None)?;
                if key == STC_ERROR {
                    result = Some(r);
                }
            }
        }
    }
    Ok((result, epoch, anc))
}

/// Give the time Region `r` the units `funit`, remapping it, and the Title
/// `title`, where they are given.
///
/// # Errors
///
/// The errors of setting them.
// C: `if( funit ) astSetUnit( r, 0, funit ); if( title ) astSetTitle( r,
// title );`, the protected setters on a Region, which remap it.
fn time_units_and_title(
    r: &mut dyn Region,
    funit: Option<&str>,
    title: Option<&str>,
) -> AstResult<()> {
    if let Some(funit) = funit {
        r.remap_frame(&|f| f.set_unit(1, funit))?;
    }
    if let Some(title) = title {
        r.remap_frame(&|f| f.set_title(title))?;
    }
    Ok(())
}

/// The uncertainty a `Spectral` element gives in the SpecFrame `frm`, the
/// rest frequency its value gives (in Hz, or [`BAD_VALUE`] when it gives
/// none), and a KeyMap of its ancillary Regions.
///
/// The values are in the System and units the element's `unit` attribute
/// implies, or in those of `frm` when it has none; `frm` takes them when
/// it has no System set, and the units alone when it has that System and
/// no Unit set.
/// The KeyMap holds the `Name` under [`STC_NAME`], an Interval of the
/// `Value` under [`STC_VALUE`], and under [`STC_ERROR`], [`STC_RES`],
/// [`STC_SIZE`] and [`STC_PIXSZ`] an Interval of half the `Error`,
/// `Resolution`, `Size` and `PixSize` either side of zero, mapped into
/// `frm`.
/// The uncertainty is the Region of the error, and `None` when there is
/// none.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], for a missing
/// `Name`, for units of no spectral system, for values that cannot be
/// converted into `frm` or to frequency, and for the content of the
/// elements, and the errors of making the Regions.
// C: xmlchan.c `SpectralReader` (:9801-10121). C reads the Frame through
// an `AstFrame` pointer; it is the spectral component of an
// AstroCoordSystem, so a SpecFrame here. Without a `unit` C's `sf1` is a
// clone of `frm`, which is not changed while `sf1` is used. Both failure
// texts are C's, `connot` and the missing space included (see
// docs/issues/c-library-quirks.md).
pub(crate) fn spectral_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &mut SpecFrame,
) -> AstResult<(Option<DynRegion>, f64, KeyMap)> {
    let mut rf = BAD_VALUE;

    let names = ["Name", "Error", "Value", "Resolution", "Size", "PixSize"];
    let scan = scan_ivoa_element(chan, elem, &names, &[1, 0, 0, 0, 0, 0], &[1, 2, 1, 2, 2, 2])?;

    let mut anc = name_keymap(&scan)?;

    let sf1 = match elem.attribute("unit") {
        Some(unit) => {
            let mut sf1 = frm.clone();
            let fsys = spec_sys(chan, elem, unit)?;
            sf1.set_system(fsys)?;
            Frame::set_unit(&mut sf1, 1, unit)?;
            if !frm.test_system() {
                frm.set_system(fsys)?;
                Frame::set_unit(frm, 1, unit)?;
            } else if frm.system() == fsys && !Frame::test_unit(frm, 1)? {
                Frame::set_unit(frm, 1, unit)?;
            }
            sf1
        }
        None => frm.clone(),
    };

    let map = match convert(&sf1, &*frm, &[])? {
        Some(fs) => fs.mapping(FrameRef::Base, FrameRef::Current)?,
        None => {
            return Err(chan.fail(
                elem,
                "connot convert AstroCoords spectral values to the required spectral system",
            ));
        }
    };

    if scan.count(2) > 0 && scan.el[2][0].name == "Value" {
        let v = elem_value_d(chan, scan.el[2][0], BAD_VALUE)?;
        let tmp = map.tran1(&[v], true)?[0];
        let r = Interval::from_bounds_frame(Box::new(frm.clone()), vec![tmp], vec![tmp])?;
        anc.put_0a(STC_VALUE, AnyObject::Interval(r), None)?;

        // C: `astSet( sf2, "system=freq,unit=Hz" )`.
        let mut sf2 = sf1.clone();
        sf2.set_system(SpecSystem::Freq)?;
        Frame::set_unit(&mut sf2, 1, "Hz")?;
        match convert(&sf1, &sf2, &[])? {
            Some(fs) => rf = fs.tran1(&[v], true)?[0],
            None => {
                return Err(chan.fail(elem, "Cannot convert spectral valueto frequency in Hz."));
            }
        }
    }

    let result = value_bars(
        chan,
        elem,
        &scan,
        (&sf1, map.as_ref()),
        &*frm,
        &mut anc,
        "SpectralReader",
    )?;
    Ok((result, rf, anc))
}

/// Read the `Error`, `Resolution`, `Size` and `PixSize` of a `Spectral`
/// or `Redshift` element, whose scan is `scan`, into `anc`: each an
/// Interval of half its value either side of zero in `from.0`, the Frame
/// of the element's values, mapped through `from.1` into `frm` and
/// simplified.
/// The Region of the error is returned; `reader` names the reader in an
/// internal error.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], for the content of
/// the elements, and the errors of making the Regions.
// C: xmlchan.c:9993-10019, repeated for each item at :10022-10050,
// :10053-10081 and :10084-10112 in `SpectralReader`, and the same four
// blocks at :8572-8691 in `RedshiftReader`.
fn value_bars(
    chan: &mut XmlChan,
    elem: &XmlElement,
    scan: &IvoaScan<'_>,
    from: (&SpecFrame, &dyn Mapping),
    frm: &dyn Frame,
    anc: &mut KeyMap,
    reader: &str,
) -> AstResult<Option<DynRegion>> {
    let (sf1, map) = from;
    let mut result = None;
    let items = [
        (1, "Error", STC_ERROR),
        (3, "Resolution", STC_RES),
        (4, "Size", STC_SIZE),
        (5, "PixSize", STC_PIXSZ),
    ];
    for (j, what, key) in items {
        if scan.count(j) > 0 {
            warn_of_more_than_one(chan, elem, scan.count(j), what)?;
            let v = elem_value_d(chan, scan.el[j][0], BAD_VALUE)?;
            if v != BAD_VALUE {
                let ubnd = 0.5 * v.abs();
                let lbnd = -ubnd;
                let r = Interval::from_bounds_frame(Box::new(sf1.clone()), vec![lbnd], vec![ubnd])?;
                let r2 = r.reg_map_region(map, frm)?;
                let r3 = simplified(r2.as_ref(), reader)?;
                anc.put_0a(key, region_object(r3.as_ref())?, None)?;
                if key == STC_ERROR {
                    result = Some(r3);
                }
            }
        }
    }
    Ok(result)
}

/// The uncertainty a `Redshift` element gives in the redshift SpecFrame
/// `frm`, and a KeyMap of its ancillary Regions.
///
/// The values are redshifts, or velocities in the units the element's
/// `unit` and `vel_time_unit` give; `frm` takes the System those imply
/// (radio velocity, or redshift) when it has none, and the units when it
/// has no Unit set and is not a redshift.
/// A velocity is optical where `frm` has an optical velocity System set.
/// The KeyMap holds what [`spectral_reader`] gives, the value and the
/// errors mapped into `frm`.
/// The uncertainty is the Region of the error, and `None` when there is
/// none.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], for a missing
/// `Name`, for units of no velocity, for values that cannot be converted
/// into `frm`, and for the content of the elements, and the errors of
/// making the Regions.
// C: xmlchan.c `RedshiftReader` (:8394-8700). C reads the Frame through an
// `AstFrame` pointer; it is the redshift component of an
// AstroCoordSystem, so a SpecFrame here. The failure text is C's,
// `connot` included.
pub(crate) fn redshift_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &mut SpecFrame,
) -> AstResult<(Option<DynRegion>, KeyMap)> {
    let names = ["Name", "Error", "Value", "Resolution", "Size", "PixSize"];
    let scan = scan_ivoa_element(chan, elem, &names, &[1, 0, 0, 0, 0, 0], &[1, 2, 1, 2, 2, 2])?;

    let mut anc = name_keymap(&scan)?;

    let (mut fsys, unit) = redshift_sys(chan, elem, true)?;
    if !frm.test_system() {
        frm.set_system(fsys)?;
    } else if fsys != SpecSystem::Redshift {
        fsys = frm.system();
        if fsys == SpecSystem::Redshift {
            fsys = SpecSystem::Vradio;
        }
    }

    if let Some(unit) = &unit
        && fsys != SpecSystem::Redshift
        && frm.system() != SpecSystem::Redshift
        && !Frame::test_unit(frm, 1)?
    {
        Frame::set_unit(frm, 1, unit)?;
    }

    let mut sf1 = frm.clone();
    sf1.set_system(fsys)?;
    if let Some(unit) = &unit {
        Frame::set_unit(&mut sf1, 1, unit)?;
    }

    let map = match convert(&sf1, &*frm, &[])? {
        Some(fs) => fs.mapping(FrameRef::Base, FrameRef::Current)?,
        None => {
            return Err(chan.fail(
                elem,
                "connot convert AstroCoords redshift values to the required redshift system",
            ));
        }
    };

    if scan.count(2) > 0 && scan.el[2][0].name == "Value" {
        let v = elem_value_d(chan, scan.el[2][0], BAD_VALUE)?;
        let tmp = map.tran1(&[v], true)?[0];
        let r = Interval::from_bounds_frame(Box::new(frm.clone()), vec![tmp], vec![tmp])?;
        anc.put_0a(STC_VALUE, AnyObject::Interval(r), None)?;
    }

    let result = value_bars(
        chan,
        elem,
        &scan,
        (&sf1, map.as_ref()),
        &*frm,
        &mut anc,
        "RedshiftReader",
    )?;
    Ok((result, anc))
}

/// What the time axis of a location's Region gives its ancillary Regions.
struct TimeAxis {
    /// The axis, 0-based.
    axis: usize,
    /// The System of its TimeFrame, when set.
    system: Option<TimeSystem>,
    /// The TimeOrigin of its TimeFrame in its current units, when set.
    origin: Option<f64>,
    /// The units of its TimeFrame.
    unit: String,
}

/// Move the ancillary Regions of the KeyMaps `ancs`, other than the
/// [`STC_VALUE`] Regions, to the centre of the location's Region
/// `region`, in its Frame and with its Epoch.
///
/// The centre on an axis without an upper or lower limit is the limit it
/// has, and 0 on an axis with neither.
/// Where the time axis of `region` has a System and a TimeOrigin set and
/// an ancillary Region has neither, the Region (the value too) takes both,
/// the origin in the units of `region`'s time axis.
///
/// # Errors
///
/// The errors of finding the bounds of `region`, of mapping the ancillary
/// Regions into its Frame, of setting their attributes and of moving
/// them.
// C: xmlchan.c `ReCentreAnc` (:7870-8100). C gives the System and
// TimeOrigin as the settings `System(<axis>)=<system>` and
// `TimeOrigin(<axis>)=<value>`, the origin formatted with 17 digits, which
// read back to the same values; cmpframe.c `TestAttrib` and `SetAttrib`
// take such a setting to the primary Frame of the axis, and frame.c
// `SetAttrib` (:10709) and `TestAttrib` (:11833), when the Axis refuses the
// name and the Frame is its own primary Frame, use the attribute without
// the axis index, so a TimeFrame alone takes both too.
pub(crate) fn re_centre_anc(region: &dyn Region, ancs: &mut [KeyMap]) -> AstResult<()> {
    if ancs.is_empty() {
        return Ok(());
    }

    let frm = region.get_region_frame();
    let ndim = frm.naxes();
    let (lbnd, ubnd) = region.get_region_bounds()?;

    let mut mid = vec![0.0; ndim];
    let mut time: Option<TimeAxis> = None;
    for i in 0..ndim {
        mid[i] = if lbnd[i] > -0.5 * f64::MAX {
            if ubnd[i] < 0.5 * f64::MAX {
                0.5 * (lbnd[i] + ubnd[i])
            } else {
                lbnd[i]
            }
        } else if ubnd[i] < 0.5 * f64::MAX {
            ubnd[i]
        } else {
            0.0
        };

        if time.is_none()
            && let Some(pfrm) = frm.primary_frame(i).0.as_any().downcast_ref::<TimeFrame>()
        {
            time = Some(TimeAxis {
                axis: i,
                origin: if pfrm.test_time_origin() {
                    Some(pfrm.time_origin_cur()?)
                } else {
                    None
                },
                system: pfrm.test_system().then(|| pfrm.system()),
                unit: Frame::unit(pfrm, 1)?,
            });
        }
    }

    // C: `sprintf( setting, "Epoch=MJD %.*g", AST__DBL_DIG, epoch )`.
    let epoch = frm
        .test_epoch()
        .then(|| EpochText::read_back_value(format!("MJD {}", fmt_g(frm.epoch_mjd()))));

    for anc in ancs.iter_mut() {
        for key in ANCILLARY_KEYS {
            // C casts the object to a Region without a test; the KeyMaps
            // the port builds hold only Regions under these keys.
            let Some(r) = anc.object_mut(key).and_then(AnyObject::as_region_mut) else {
                continue;
            };

            if let Some(TimeAxis {
                axis,
                system: Some(system),
                origin: Some(origin),
                unit: time_unit,
            }) = &time
                && !time_attribs_set(r, *axis)
            {
                reg_set_time_system(r, *axis, *system)?;

                let mut old_unit = Some(Frame::unit(r, axis + 1)?);
                if let Some(old) = &old_unit
                    && old != time_unit
                {
                    if !Frame::test_unit(r, axis + 1)? {
                        old_unit = None;
                    }
                    r.remap_frame(&|f| f.set_unit(axis + 1, time_unit))?;
                }
                reg_set_time_origin(r, *axis, *origin)?;
                match &old_unit {
                    None => r.remap_frame(&|f| f.clear_unit(axis + 1))?,
                    Some(old) if old != time_unit => {
                        r.remap_frame(&|f| f.set_unit(axis + 1, old))?;
                    }
                    Some(_) => {}
                }
            }

            if key == STC_VALUE {
                continue;
            }
            let Some(fs) = convert(r.as_dyn_frame(), frm.as_ref(), &[])? else {
                continue;
            };
            let map = fs.mapping(FrameRef::Base, FrameRef::Current)?;
            let smap = map.simplify()?;
            if (*smap).as_any().is::<UnitMap>() {
                re_centre(r, epoch.as_ref(), &mid)?;
            } else {
                let mut r2 = r.reg_map_region(smap.as_ref(), frm.as_ref())?;
                re_centre(r2.as_mut(), epoch.as_ref(), &mid)?;
                anc.put_0a(key, region_object(r2.as_ref())?, None)?;
            }
        }
    }
    Ok(())
}

/// Whether the TimeFrame of axis `axis` (0-based) of the Frame `r`
/// represents has its System or its TimeOrigin set.
// C: `astTest( r, sysatt )` and `astTest( r, orgatt )`, which C tests only
// while the first is not set.
fn time_attribs_set(r: &dyn Region, axis: usize) -> bool {
    let fr = r.get_region_frame();
    match fr
        .primary_frame(axis)
        .0
        .as_any()
        .downcast_ref::<TimeFrame>()
    {
        Some(t) => t.test_system() || t.test_time_origin(),
        None => false,
    }
}

/// The TimeFrame of axis `axis` (1-based) of `frame`, for the setting
/// `setting`.
///
/// # Errors
///
/// [`ErrorCode::Badat`] when the axis is not in a TimeFrame.
// C: cmpframe.c `SetAttrib`, which takes a setting with an axis index to
// the primary Frame of the axis, and fails when that Frame does not
// accept it.
fn time_frame_of_axis<'a>(
    frame: &'a mut dyn Frame,
    axis: usize,
    setting: &str,
) -> AstResult<&'a mut TimeFrame> {
    let class = frame_class_name(frame);
    let is_cmp = frame.as_any().is::<CmpFrame>();
    let pfrm = frame.primary_frame_mut(axis - 1).0;
    pfrm.as_any_mut()
        .downcast_mut::<TimeFrame>()
        .ok_or_else(|| {
            let given = if is_cmp { "the given" } else { "a" };
            AstError::new(
                ErrorCode::Badat,
                format!(
                    "astSet: The attribute setting \"{setting}\" is invalid for {given} {class}."
                ),
            )
        })
}

/// Give both Frames of `r` the System `system` on the TimeFrame of axis
/// `axis` (0-based), so that it is not remapped.
///
/// # Errors
///
/// Those of [`time_frame_of_axis`] and of setting the System.
// C: `astRegSetAttrib( r, sysset, NULL )`.
fn reg_set_time_system(r: &mut dyn Region, axis: usize, system: TimeSystem) -> AstResult<()> {
    let apply = |frame: &mut dyn Frame, axis: usize| {
        let setting = format!("System({axis})={}", system.as_str());
        time_frame_of_axis(frame, axis, &setting)?.set_system(system)
    };
    region_attrib(r, axis, &apply)
}

/// Give both Frames of `r` the TimeOrigin `origin`, in the current units,
/// on the TimeFrame of axis `axis` (0-based), so that it is not remapped.
///
/// # Errors
///
/// Those of [`time_frame_of_axis`] and of setting the TimeOrigin.
// C: `astRegSetAttrib( r, orgset, NULL )`, the value read with
// `timeorigin= %lg` in the current Unit.
fn reg_set_time_origin(r: &mut dyn Region, axis: usize, origin: f64) -> AstResult<()> {
    let apply = |frame: &mut dyn Frame, axis: usize| {
        let setting = format!("TimeOrigin({axis})={}", fmt_g(origin));
        time_frame_of_axis(frame, axis, &setting)?.set_time_origin_cur(origin)
    };
    region_attrib(r, axis, &apply)
}

/// Apply `apply` to axis `axis` (0-based) of both Frames of `r`.
///
/// # Errors
///
/// The errors of `apply`.
fn region_attrib(
    r: &mut dyn Region,
    axis: usize,
    apply: &dyn Fn(&mut dyn Frame, usize) -> AstResult<()>,
) -> AstResult<()> {
    r.reg_frame_attrib(&FrameSetting::new(Some(axis + 1), apply))?;
    Ok(())
}

/// Give `r` the Epoch `epoch`, if any, and move its centre to `mid`.
///
/// # Errors
///
/// The errors of setting the Epoch and of moving the Region.
// C: `if( epoch != AST__BAD ) astRegSetAttrib( r, setting, NULL );
// astRegCentre( r, mid, NULL, 0, AST__CURRENT );`.
fn re_centre(r: &mut dyn Region, epoch: Option<&EpochText>, mid: &[f64]) -> AstResult<()> {
    if let Some(epoch) = epoch {
        reg_set_epoch(r, epoch)?;
    }
    r.reg_centre_set(mid, FrameRef::Current)
}

#[cfg(test)]
mod tests {
    use super::super::coord_area::astro_coord_area_reader;
    use super::super::frames::{
        astro_coord_system_reader, redshift_frame_reader, space_frame_reader,
        spectral_frame_reader, time_frame_reader,
    };
    use super::super::tests::{element, fixture};
    use super::*;
    use crate::regions::{BoxRegion, Ellipse, PointList};
    use std::path::Path;

    /// `content` inside a wrapper declaring the STC-X 1.20 namespace.
    fn in_stc(content: &str) -> String {
        format!("<w xmlns=\"http://www.ivoa.net/xml/STC/stc-v1.20.xsd\">{content}</w>")
    }

    // teststc-eg1.native: the TimeFrame takes System "MJD" (line 62) and
    // TmOrg 51382.666666666664 (line 69) from the StartTime's ISOTime
    // 1999-07-23T16:00:00 (teststc-eg1.xml line 59), and the start is 0 from
    // that origin (X3 = 0 at line 113).
    #[test]
    fn eg1_start_time_sets_the_time_origin() {
        let elem = element(&fixture("teststc-eg1.xml"), "StartTime");
        let mut chan = XmlChan::new();
        let mut frm = TimeFrame::unset_system();
        Frame::set_unit(&mut frm, 1, "d").unwrap();
        frm.set_timescale(TimeScale::Tt).unwrap();
        let start = astron_time_reader(&mut chan, &elem, &mut frm).expect("time");
        assert_eq!(start, 0.0);
        assert_eq!(frm.system(), TimeSystem::Mjd);
        assert_eq!(frm.time_origin(), 51382.666666666664);
        assert!(chan.base.warnings.is_empty());
    }

    // Derived from C, not captured: 90 degrees from X is 0 radians from Y,
    // and 30 arcmin from Y is kept as it is in radians.
    #[test]
    fn pos_angle_reference_and_units() {
        let mut chan = XmlChan::new();
        let elem = element(&in_stc("<PosAngle>90</PosAngle>"), "PosAngle");
        assert_eq!(pos_angle_reader(&mut chan, &elem).unwrap(), 0.0);
        let elem = element(
            &in_stc("<PosAngle unit=\"arcmin\" reference=\"north\">30</PosAngle>"),
            "PosAngle",
        );
        assert_eq!(
            pos_angle_reader(&mut chan, &elem).unwrap(),
            30.0 * (DD2R / 60.0)
        );
        let elem = element(
            &in_stc("<PosAngle reference=\"Z\">0</PosAngle>"),
            "PosAngle",
        );
        assert_eq!(pos_angle_reader(&mut chan, &elem).unwrap(), 0.0);
        assert_eq!(
            chan.base.warnings,
            [
                "astRead(XmlChan): Warning whilst reading a PosAngle element: contains unusable \
                 reference attribute \"Z\" (will assume \"Y\" instead)"
            ]
        );
        let elem = element(&in_stc("<PosAngle unit=\"rad\">1</PosAngle>"), "PosAngle");
        let err = pos_angle_reader(&mut chan, &elem).expect_err("rad");
        assert_eq!(
            err.message(),
            "astRead(XmlChan): Failed to read <PosAngle unit=\"rad\"> element: contains \
             unusable angle units \"rad\""
        );
    }

    /// The text of `tests/fixtures/xml/rejected/<name>`.
    fn rejected(name: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/xml/rejected")
            .join(name);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    /// The lines of `tests/fixtures/xml/ivoa/<name>`.
    fn lines(name: &str) -> Vec<String> {
        fixture(name).lines().map(str::to_string).collect()
    }

    /// The defining points of `region`, each as a vector of its axis values.
    fn points(region: &dyn Region) -> Vec<Vec<f64>> {
        let ps = region.base_points().expect("points");
        (0..ps.npoint()).map(|i| ps.point(i).to_vec()).collect()
    }

    /// The Region `anc` holds under `key`.
    fn region_at(anc: &KeyMap, key: &str) -> DynRegion {
        ancillary_region(Some(anc), key)
            .unwrap()
            .unwrap_or_else(|| panic!("no {key}"))
    }

    /// The value a dump line `<name> = <value>` gives.
    fn native_value(line: &str) -> f64 {
        let value = line.split('=').nth(1).expect("a value");
        let value = value.split('#').next().unwrap().trim();
        value.parse().expect("a number")
    }

    // teststc-eg1.native, the AstroCoords KeyMap (lines 217-333): the Name
    // vector "Position", "Position", "Time", "Energy" (lines 258-261) and
    // the Error, Resolution and Size Boxes (keys 1, 3 and 4), no PixSize or
    // Value. The dump holds the Regions only after they are moved to the
    // area's centre, which `eg1_ancillary_regions_are_recentred_on_the_area`
    // pins; before that, derived from the C code, the Error Box is centred
    // on the origin with half-widths of 0.5 arcsec on the sky, 0.00005 s as
    // days and, from the Error of 0.1 keV, 0.05 keV, to the rounding of
    // simplifying the Prism of the three into a Box. The warnings are those
    // of teststc-eg1.warnings, in its order.
    #[test]
    fn eg1_astro_coords_keymap_has_the_axis_names_and_ancillary_regions() {
        let doc = fixture("teststc-eg1.xml");
        let mut chan = XmlChan::new();
        let mut frm = astro_coord_system_reader(&mut chan, &element(&doc, "AstroCoordSystem"))
            .expect("AstroCoordSystem");
        let coords = astro_coords_reader(&mut chan, &element(&doc, "AstroCoords"), frm.as_mut())
            .expect("AstroCoords");
        assert!(coords.has_uncertainty());
        assert!(coords.uncs[0].is_some() && coords.uncs[1].is_some());
        assert!(coords.uncs[2].is_some() && coords.uncs[3].is_none());
        let anc = coords.anc.expect("ancillary KeyMap");
        assert_eq!(
            anc.get_1c(STC_NAME).unwrap().unwrap(),
            ["Position", "Position", "Time", "Energy"]
        );
        for key in [STC_ERROR, STC_RES, STC_SIZE] {
            assert!(anc.map_has_key(key).unwrap(), "{key}");
        }
        for key in [STC_PIXSZ, STC_VALUE] {
            assert!(!anc.map_has_key(key).unwrap(), "{key}");
        }
        let error = region_at(&anc, STC_ERROR);
        assert!((*error).as_any().is::<BoxRegion>());
        let sky = 0.5 * DD2R / 3600.0;
        let expected = [[0.0, 0.0, 0.0, 0.0], [sky, sky, 0.00005 / 86400.0, 0.05]];
        for (got, want) in points(error.as_ref()).iter().zip(expected) {
            for (g, w) in got.iter().zip(want) {
                assert!((g - w).abs() <= 1e-12 * w.abs().max(1e-6), "{got:?}");
            }
        }
        let warnings = lines("teststc-eg1.warnings");
        assert_eq!(chan.base.warnings, warnings);
    }

    // teststc-eg1.native: moved to the centre of the area's Interval, the
    // Error Box of the AstroCoords KeyMap is centred at 5.06 keV, between
    // the area's 0.12 and 10, with the corner of lines 244-251.
    #[test]
    fn eg1_ancillary_regions_are_recentred_on_the_area() {
        let doc = fixture("teststc-eg1.xml");
        let native = lines("teststc-eg1.native");
        let mut chan = XmlChan::new();
        let mut frm = astro_coord_system_reader(&mut chan, &element(&doc, "AstroCoordSystem"))
            .expect("AstroCoordSystem");
        let coords = astro_coords_reader(&mut chan, &element(&doc, "AstroCoords"), frm.as_mut())
            .expect("AstroCoords");
        let mut uncs = coords.uncs;
        let mut ancs = [coords.anc.expect("ancillary KeyMap")];
        let region = astro_coord_area_reader(
            &mut chan,
            Some(&element(&doc, "AstroCoordArea")),
            frm.as_mut(),
            &mut uncs,
            &mut ancs,
        )
        .expect("AstroCoordArea");
        re_centre_anc(region.as_ref(), &mut ancs).expect("re-centred");
        let error = region_at(&ancs[0], STC_ERROR);
        let x: Vec<f64> = native[243..251].iter().map(|l| native_value(l)).collect();
        assert_eq!(
            points(error.as_ref()),
            [x[..4].to_vec(), x[4..].to_vec()],
            "teststc-eg1.native lines 244-251"
        );
    }

    // teststc-eg1.native line 1 of teststc-eg1.warnings: of the two Size2
    // elements (teststc-eg1.xml lines 40-45) the first, 1000 arcsec, gives
    // the Size Box, of half-width 500 arcsec, and the second is warned of.
    // The Error2 of 1 arcsec is the uncertainty, a Box of half-width 0.5
    // arcsec. Both half-widths are derived from the C code: the dump holds
    // them only mapped into the area's Frame.
    #[test]
    fn eg1_position2d_with_two_sizes_uses_the_first_and_warns() {
        let doc = fixture("teststc-eg1.xml");
        let mut chan = XmlChan::new();
        let frm = space_frame_reader(&mut chan, &element(&doc, "SpaceFrame")).unwrap();
        let el = make_pos2d(&mut chan, &element(&doc, "Position2D")).unwrap();
        let (unc, pos, anc) = position2d_reader(&mut chan, &el, &frm).expect("Position2D");
        assert_eq!(pos, [BAD_VALUE, BAD_VALUE]);
        assert_eq!(anc.get_0c(STC_NAME).unwrap().as_deref(), Some("Position"));
        let unc = unc.expect("an uncertainty");
        assert!((*unc).as_any().is::<BoxRegion>());
        let near = |got: &[f64], want: f64| got.iter().all(|g| ((g - want) / want).abs() < 1e-15);
        let corner = &points(unc.as_ref())[1];
        assert!(near(corner, 0.5 * DD2R / 3600.0), "{corner:?}");
        let size = region_at(&anc, STC_SIZE);
        let corner = &points(size.as_ref())[1];
        assert!(near(corner, 500.0 * DD2R / 3600.0), "{corner:?}");
        assert!(!anc.map_has_key(STC_VALUE).unwrap());
        assert_eq!(
            chan.base.warnings,
            [lines("teststc-eg1.warnings")[0].clone()]
        );
    }

    // jniast-m81kpno.xml lines 46-53: the one Time element with a
    // TimeInstant, an ISOTime of 2004-07-15T08:23:56 TT with `unit="s"`.
    // jniast-m81kpno.native: the TimeFrame takes the Unit "s" (line 66) and
    // TmOrg 53201.349953703699 (line 70), the value is 0 from that origin
    // (X3 of the Value PointList, line 432), and the Epoch it gives is the
    // Julian epoch 2004.5362079498975 (line 27).
    #[test]
    fn m81_time_iso_to_mjd() {
        let doc = fixture("jniast-m81kpno.xml");
        let native = lines("jniast-m81kpno.native");
        let mut chan = XmlChan::new();
        let mut frm = time_frame_reader(&mut chan, &element(&doc, "TimeFrame")).unwrap();
        let (unc, epoch, anc) =
            time_reader(&mut chan, &element(&doc, "Time"), &mut frm).expect("Time");
        assert!(unc.is_none());
        assert_eq!(Frame::unit(&frm, 1).unwrap(), "s");
        assert_eq!(frm.time_origin(), native_value(&native[69]));
        assert_eq!(crate::pal::epj(epoch), native_value(&native[26]));
        let value = region_at(&anc, STC_VALUE);
        assert_eq!(points(value.as_ref()), [[0.0], [0.0]]);
        assert!(anc.map_has_key(STC_PIXSZ).unwrap());
        assert_eq!(anc.get_0c(STC_NAME).unwrap().as_deref(), Some("Time"));
        assert!(chan.base.warnings.is_empty());
    }

    // teststc-eg2.xml lines 79-82: a StartTime of JDTime 2440000.
    // teststc-eg2.native: the TimeFrame takes System "JD" (line 69) and
    // TmOrg 2440000 (line 76), and the start is 0 from that origin.
    #[test]
    fn a_jd_time_from_the_row_that_holds_one() {
        let doc = fixture("teststc-eg2.xml");
        let native = lines("teststc-eg2.native");
        let mut chan = XmlChan::new();
        let mut frm = time_frame_reader(&mut chan, &element(&doc, "TimeFrame")).unwrap();
        let start = astron_time_reader(&mut chan, &element(&doc, "StartTime"), &mut frm)
            .expect("StartTime");
        assert_eq!(start, 0.0);
        assert!(native[68].contains("System = \"JD\""));
        assert_eq!(frm.system(), TimeSystem::Jd);
        assert_eq!(frm.time_origin(), native_value(&native[75]));
    }

    // Derived from the C code, not captured: an MJDTime of 51544.5 is the
    // TimeOrigin of a TimeFrame with none, a TimeOffset of 12 in hours is
    // 12 in the hours the TimeFrame then takes, and a time with no offset
    // is 0 from the origin.
    #[test]
    fn ungated_astron_time_mjd_and_offset_forms() {
        let mut chan = XmlChan::new();
        let text = in_stc(
            "<StartTime><MJDTime>51544.5</MJDTime>\
             <TimeOffset unit=\"h\">12</TimeOffset></StartTime>",
        );
        let mut frm = TimeFrame::unset_system();
        frm.set_timescale(TimeScale::Tt).unwrap();
        let t = astron_time_reader(&mut chan, &element(&text, "StartTime"), &mut frm).unwrap();
        assert_eq!(t, 12.0);
        assert_eq!(frm.system(), TimeSystem::Mjd);
        assert_eq!(frm.time_origin(), 51544.5);
        assert_eq!(Frame::unit(&frm, 1).unwrap(), "h");

        let text = in_stc("<StopTime><MJDTime>51545</MJDTime></StopTime>");
        let mut frm = TimeFrame::unset_system();
        let t = astron_time_reader(&mut chan, &element(&text, "StopTime"), &mut frm).unwrap();
        assert_eq!(t, 0.0);
        assert_eq!(frm.time_origin(), 51545.0);
        assert!(chan.base.warnings.is_empty());
    }

    // teststc-eg2.xml lines 58-62: the Redshift holds a ValueRef and an
    // ErrorRef, which are ignored with the warnings of lines 6 and 7 of
    // teststc-eg2.warnings, so it gives no value and no uncertainty; the
    // name is "Vrad(barycenter)" (teststc-eg2.native line 161), and the
    // optical velocity Frame (line 99) takes the units "km/s" (line 102).
    #[test]
    fn eg2_redshift_value() {
        let doc = fixture("teststc-eg2.xml");
        let native = lines("teststc-eg2.native");
        let mut chan = XmlChan::new();
        let mut frm = redshift_frame_reader(&mut chan, &element(&doc, "RedshiftFrame")).unwrap();
        let (unc, anc) =
            redshift_reader(&mut chan, &element(&doc, "Redshift"), &mut frm).expect("Redshift");
        assert!(unc.is_none());
        assert!(!anc.map_has_key(STC_VALUE).unwrap());
        assert!(!anc.map_has_key(STC_ERROR).unwrap());
        assert!(native[160].contains("\"Vrad(barycenter)\""));
        assert_eq!(
            anc.get_0c(STC_NAME).unwrap().as_deref(),
            Some("Vrad(barycenter)")
        );
        assert!(native[98].contains("System = \"VOPT\""));
        assert_eq!(frm.system(), SpecSystem::Voptical);
        assert!(native[101].contains("Unit = \"km/s\""));
        assert_eq!(Frame::unit(&frm, 1).unwrap(), "km/s");
        let warnings = lines("teststc-eg2.warnings");
        assert_eq!(chan.base.warnings, warnings[5..7]);
    }

    // Derived from the C code, not captured: in an optical velocity Frame
    // a Redshift in km/s keeps the optical System, the Value of 300 is an
    // Interval at 300 km/s, and the Error of 10 an Interval of 5 either
    // side of zero, which is the uncertainty.
    #[test]
    fn redshift_value_and_error_from_the_c_code() {
        let mut chan = XmlChan::new();
        let text = in_stc(
            "<RedshiftFrame><DopplerDefinition>OPTICAL</DopplerDefinition><BARYCENTER/>\
             </RedshiftFrame><Redshift unit=\"km\" vel_time_unit=\"s\"><Name>z</Name>\
             <Value>300</Value><Error>10</Error></Redshift>",
        );
        let mut frm = redshift_frame_reader(&mut chan, &element(&text, "RedshiftFrame")).unwrap();
        let (unc, anc) =
            redshift_reader(&mut chan, &element(&text, "Redshift"), &mut frm).expect("Redshift");
        assert_eq!(frm.system(), SpecSystem::Voptical);
        assert_eq!(Frame::unit(&frm, 1).unwrap(), "km/s");
        let value = region_at(&anc, STC_VALUE);
        assert_eq!(
            value.get_region_bounds().unwrap(),
            (vec![300.0], vec![300.0])
        );
        let unc = unc.expect("an uncertainty");
        assert_eq!(unc.get_region_bounds().unwrap(), (vec![-5.0], vec![5.0]));
        assert!(chan.base.warnings.is_empty());
    }

    // teststc-eg1.xml lines 47-54: the Spectral in keV gives the SpecFrame,
    // which has no System, the System "ENER" and Unit "keV"
    // (teststc-eg1.native lines 76 and 79); the Error of 0.1 is the
    // uncertainty, 0.05 either side of zero, the first Resolution and Size
    // are used, and the second of each is warned of (teststc-eg1.warnings
    // lines 4 and 5). There is no Value, so no rest frequency.
    #[test]
    fn eg1_spectral_value_with_unit() {
        let doc = fixture("teststc-eg1.xml");
        let mut chan = XmlChan::new();
        let mut frm = spectral_frame_reader(&mut chan, &element(&doc, "SpectralFrame")).unwrap();
        let (unc, rf, anc) =
            spectral_reader(&mut chan, &element(&doc, "Spectral"), &mut frm).expect("Spectral");
        assert_eq!(rf, BAD_VALUE);
        assert_eq!(frm.system(), SpecSystem::Energy);
        assert_eq!(Frame::unit(&frm, 1).unwrap(), "keV");
        let unc = unc.expect("an uncertainty");
        assert_eq!(unc.get_region_bounds().unwrap(), (vec![-0.05], vec![0.05]));
        let res = region_at(&anc, STC_RES);
        assert_eq!(res.get_region_bounds().unwrap(), (vec![-0.01], vec![0.01]));
        let size = region_at(&anc, STC_SIZE);
        assert_eq!(size.get_region_bounds().unwrap(), (vec![-1.0], vec![1.0]));
        assert!(!anc.map_has_key(STC_VALUE).unwrap());
        assert_eq!(anc.get_0c(STC_NAME).unwrap().as_deref(), Some("Energy"));
        let warnings = lines("teststc-eg1.warnings");
        assert_eq!(chan.base.warnings, warnings[3..5]);
    }

    // jniast-m81kpno.xml lines 67-72: a Spectral Value of 4600 Angstrom is
    // an Interval at 4600 (X4 of the Value PointList, jniast-m81kpno.native
    // line 433). Derived from the C code, not captured: the rest frequency
    // is the speed of light over 4600 Angstrom, in Hz.
    #[test]
    fn a_spectral_value_gives_the_rest_frequency_in_hz() {
        let doc = fixture("jniast-m81kpno.xml");
        let native = lines("jniast-m81kpno.native");
        let mut chan = XmlChan::new();
        let mut frm = spectral_frame_reader(&mut chan, &element(&doc, "SpectralFrame")).unwrap();
        let (unc, rf, anc) =
            spectral_reader(&mut chan, &element(&doc, "Spectral"), &mut frm).expect("Spectral");
        assert!(unc.is_none());
        let v = native_value(&native[432]);
        let value = region_at(&anc, STC_VALUE);
        assert_eq!(value.get_region_bounds().unwrap(), (vec![v], vec![v]));
        let expected = 299_792_458.0 / 4600.0e-10;
        assert!(((rf - expected) / expected).abs() < 1e-15, "{rf}");
    }

    // jniast-m81kpno.xml lines 21-24: the Position3D of the observatory, in
    // "deg deg m", becomes a Position2D in "deg deg" holding its Name and
    // the first two values of its Value3, each formatted with 17 digits.
    // Read in the geodetic SkyFrame, the value is the position of
    // jniast-m81kpno.native lines 504-505.
    #[test]
    fn a_position3d_becomes_a_position2d() {
        let doc = fixture("jniast-m81kpno.xml");
        let native = lines("jniast-m81kpno.native");
        let mut chan = XmlChan::new();
        let el = make_pos2d(&mut chan, &element(&doc, "Position3D")).unwrap();
        assert_eq!(el.name, "Position2D");
        assert_eq!(el.attribute("unit"), Some("deg deg"));
        let texts: Vec<(String, Option<String>)> = el
            .child_elements()
            .map(|c| (c.name.clone(), c.text().map(str::to_string)))
            .collect();
        assert_eq!(
            texts,
            [
                ("Name".to_string(), Some("LongLatElev".to_string())),
                (
                    "Value2".to_string(),
                    Some("248.40559999999999 31.958600000000001".to_string())
                ),
            ]
        );
        let frm = space_frame_reader(&mut chan, &element(&doc, "SpaceFrame")).unwrap();
        let (unc, pos, anc) = position2d_reader(&mut chan, &el, &frm).expect("Position2D");
        assert!(unc.is_none());
        let expected = [native_value(&native[503]), native_value(&native[504])];
        assert_eq!(pos, expected);
        let value = region_at(&anc, STC_VALUE);
        assert!((*value).as_any().is::<PointList>());
        assert_eq!(points(value.as_ref()), [expected.to_vec()]);
    }

    // rejected/stc-long-time.error: the StartTime's ISOTime of 300
    // characters is not a time C can read, and the message holds the text
    // cut to its 200-byte buffer.
    #[test]
    fn a_time_of_300_characters_fails_as_badin() {
        let doc = rejected("stc-long-time.xml");
        let expected = rejected("stc-long-time.error");
        let expected: Vec<&str> = expected.lines().collect();
        let mut chan = XmlChan::new();
        let mut frm = time_frame_reader(&mut chan, &element(&doc, "TimeFrame")).unwrap();
        let err = astron_time_reader(&mut chan, &element(&doc, "StartTime"), &mut frm)
            .expect_err("a long time");
        assert_eq!(expected[0], "AST__BADIN");
        assert_eq!(err.code(), ErrorCode::Badin);
        assert_eq!(err.message(), expected[1]);
    }

    // rejected/stc-long-unit.error: the Spectral `unit` of 300 characters
    // names no spectral system, and the message holds the opening tag cut
    // as C cuts it and the unit cut to its 200-byte buffer.
    #[test]
    fn a_spectral_unit_of_300_characters_fails_as_badin() {
        let doc = rejected("stc-long-unit.xml");
        let expected = rejected("stc-long-unit.error");
        let expected: Vec<&str> = expected.lines().collect();
        let mut chan = XmlChan::new();
        let mut frm = spectral_frame_reader(&mut chan, &element(&doc, "SpectralFrame")).unwrap();
        let err = spectral_reader(&mut chan, &element(&doc, "Spectral"), &mut frm)
            .expect_err("a long unit");
        assert_eq!(expected[0], "AST__BADIN");
        assert_eq!(err.code(), ErrorCode::Badin);
        assert_eq!(err.message(), expected[1]);
    }

    // Derived from the C code, not captured: a Size2PA is an Ellipse of half
    // its sizes, at the angle of its PosAngle measured from the first axis,
    // 90 degrees from the second.
    #[test]
    fn a_size2pa_is_an_ellipse() {
        let mut chan = XmlChan::new();
        let text = in_stc(
            "<Position2D unit=\"deg\"><Name>P</Name><Size2PA><Size>2 1</Size>\
             <PosAngle>0</PosAngle></Size2PA></Position2D>",
        );
        let frm = SkyFrame::new(crate::frames::SkySystem::Icrs);
        let el = make_pos2d(&mut chan, &element(&text, "Position2D")).unwrap();
        let (unc, _, anc) = position2d_reader(&mut chan, &el, &frm).unwrap();
        assert!(unc.is_none());
        let size = region_at(&anc, STC_SIZE);
        let ellipse = (*size).as_any().downcast_ref::<Ellipse>().expect("Ellipse");
        let pars = ellipse.ellipse_pars().unwrap();
        assert!((pars.a - DD2R).abs() < 1e-15 && (pars.b - 0.5 * DD2R).abs() < 1e-15);
        assert!((pars.angle - std::f64::consts::FRAC_PI_2).abs() < 1e-15);
    }

    // C dereferences the missing PosAngle of an Error2PA; the port fails as
    // the scan of a required element fails (see
    // docs/issues/c-library-quirks.md).
    #[test]
    fn an_error2pa_without_a_pos_angle_fails() {
        let mut chan = XmlChan::new();
        let text = in_stc("<Error2PA><Size>1 1</Size></Error2PA>");
        let mut hw = [BAD_VALUE; 2];
        let err = error2pa_reader(&mut chan, &element(&text, "Error2PA"), &mut hw)
            .expect_err("no PosAngle");
        assert_eq!(err.code(), ErrorCode::Badin);
        assert_eq!(
            err.message(),
            "astRead(XmlChan): Failed to read <Error2PA> element: contains 0 <PosAngle> \
             elements but at least 1 is needed"
        );
        assert_eq!(hw, [1.0, 1.0]);
    }

    // C passes the NULL value of a Name holding no character data to
    // `strlen`; the port stores no name for it (see
    // docs/issues/c-library-quirks.md).
    #[test]
    fn a_name_with_no_character_data_gives_no_name() {
        let mut chan = XmlChan::new();
        let text = in_stc("<Position2D unit=\"deg\"><Name/><Size2>2 2</Size2></Position2D>");
        let frm = SkyFrame::new(crate::frames::SkySystem::Icrs);
        let el = make_pos2d(&mut chan, &element(&text, "Position2D")).unwrap();
        let (_, _, anc) = position2d_reader(&mut chan, &el, &frm).unwrap();
        assert!(!anc.map_has_key(STC_NAME).unwrap());
        assert!(anc.map_has_key(STC_SIZE).unwrap());
    }

    // An Error2 of one value leaves the second half-width bad, where C reads
    // an unset value, so its Box cannot be made (see
    // docs/issues/c-library-quirks.md).
    #[test]
    fn an_error2_of_one_value_fails() {
        let mut chan = XmlChan::new();
        let frm = SkyFrame::new(crate::frames::SkySystem::Icrs);
        let text = in_stc("<Position2D unit=\"deg\"><Name>P</Name><Error2>2</Error2></Position2D>");
        let el = make_pos2d(&mut chan, &element(&text, "Position2D")).unwrap();
        let err = position2d_reader(&mut chan, &el, &frm).expect_err("one value");
        assert_eq!(err.code(), ErrorCode::Badin);
        assert_eq!(
            err.message(),
            "astInitBox: The value of axis 2 is undefined at point 2 of the box."
        );
    }

    // C reads the unset position when there is no Position2D, for the
    // reference position of the spectral Frame; the port gives it none (see
    // docs/issues/c-library-quirks.md). Derived from the C code, not
    // captured: a Time value is the Epoch of the Frame and its components.
    #[test]
    fn a_spectral_axis_with_no_position2d_gets_no_reference_position() {
        let mut chan = XmlChan::new();
        let text = in_stc(
            "<AstroCoordSystem><TimeFrame><Name>T</Name><TimeScale>TT</TimeScale>\
             <TOPOCENTER/></TimeFrame><SpaceFrame><Name>S</Name><ICRS/><TOPOCENTER/>\
             <SPHERICAL coord_naxes=\"2\"/></SpaceFrame><SpectralFrame><Name>E</Name>\
             <TOPOCENTER/></SpectralFrame></AstroCoordSystem>\
             <AstroCoords><Time unit=\"d\"><Name>T</Name><TimeInstant><MJDTime>51544.5\
             </MJDTime></TimeInstant></Time><Spectral unit=\"keV\"><Name>E</Name>\
             <Value>1</Value></Spectral></AstroCoords>",
        );
        let mut frm =
            astro_coord_system_reader(&mut chan, &element(&text, "AstroCoordSystem")).unwrap();
        let coords =
            astro_coords_reader(&mut chan, &element(&text, "AstroCoords"), frm.as_mut()).unwrap();
        assert!(!coords.has_uncertainty());
        let anc = coords.anc.expect("ancillary KeyMap");
        assert_eq!(anc.get_1c(STC_NAME).unwrap().unwrap(), ["", "", "T", "E"]);
        assert!(anc.map_has_key(STC_VALUE).unwrap());
        let (spec, _) = frm.primary_frame(3);
        let spec = spec.as_any().downcast_ref::<SpecFrame>().unwrap();
        assert!(!spec.test_ref_ra() && !spec.test_ref_dec());
        let (time, _) = frm.primary_frame(2);
        let time = time.as_any().downcast_ref::<TimeFrame>().unwrap();
        let mjd = make_mjd(time, 0.0).unwrap();
        assert_eq!(frm.epoch_mjd(), mjd);
        assert_eq!(spec.epoch_mjd(), mjd);
    }

    // C names the axis in the System and TimeOrigin it gives an ancillary
    // Region; a TimeFrame that is not part of a CmpFrame takes them without
    // the axis index (frame.c `SetAttrib` :10709, `TestAttrib` :11833).
    #[test]
    fn a_lone_time_frame_takes_the_system_and_time_origin() {
        let mut area_frm = TimeFrame::new(TimeSystem::Mjd);
        area_frm.set_time_origin(51544.0);
        let region = Interval::from_bounds_frame(Box::new(area_frm), vec![1.0], vec![3.0]).unwrap();
        let anc_frm = TimeFrame::unset_system();
        let error = Interval::from_bounds_frame(Box::new(anc_frm), vec![-0.5], vec![0.5]).unwrap();
        let mut anc = KeyMap::new();
        anc.put_0a(STC_ERROR, AnyObject::Interval(error), None)
            .unwrap();
        let mut ancs = [anc];
        re_centre_anc(&region, &mut ancs).expect("re-centred");
        let error = region_at(&ancs[0], STC_ERROR);
        let fr = error.get_region_frame();
        let time = fr.as_any().downcast_ref::<TimeFrame>().unwrap();
        assert!(time.test_system() && time.test_time_origin());
        assert_eq!(time.time_origin(), 51544.0);
        assert_eq!(error.get_region_bounds().unwrap(), (vec![1.5], vec![2.5]));
    }
}
