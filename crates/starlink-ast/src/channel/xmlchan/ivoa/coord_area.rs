// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The reader of an STC-X `AstroCoordArea` element: the Region of the
//! intervals it gives on the sky, time, spectral and redshift axes of a
//! Frame, combined into one Region of all the axes.
//!
//! Each kind of interval is read in the component of the Frame for its
//! axes.
//! A Region of every combination of one interval of each kind, the sky
//! interval extruded along the others, is made, and their union, simplified
//! and mapped into the Frame, is the result.
//! A single sky position, a single time and a single spectral value given
//! by the intervals are the reference position, Epoch and rest frequency
//! of the Regions and of the Frame's components where they have none.

// C: xmlchan.c `AstroCoordAreaReader` (:562-1275).
//
// C passes NULL for the element of a location with no AstroCoordArea, and
// the result is then a NullRegion; `elem` is an Option for that.
// C's component Frames are pointers into `frm`, which the readers and the
// reference settings change in place; here each is borrowed from `frm`
// with `primary_frame_mut` when it is used. C changes the TimeOrigin of
// the Frames of the time uncertainty `uncs[1]` in place, so `uncs` is
// `&mut`, and it changes the Regions held in the KeyMaps `ancs` in place.
//
// C hands a NULL Frame to a reader when `frm` has no component for the
// intervals found, and the reader fails with AST__OBJIN; that is an
// AST__OBJIN error here, as is the union of no intervals, which C passes
// to `astSimplify` as NULL (see docs/issues/c-library-quirks.md).

use super::super::XmlChan;
use super::super::tree::XmlElement;
use super::coords::make_mjd;
use super::regions::{
    position_interval_reader, redshift_interval_reader, spectral_interval_reader, sphere_reader,
    stc_region_reader, time_interval_reader,
};
use super::{c_buffer, scan_ivoa_element};
use crate::attributes::{chr_len, scan_whole};
use crate::constants::BAD_VALUE;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::frames::axis_format::sprintf_double;
use crate::frames::date_time::read_date_time_checked;
use crate::frames::find_frame::{convert, frame_class_name};
use crate::frames::specframe::as_spec_frame_mut;
use crate::frames::{CmpFrame, Frame, FrameRef, SkyFrame, SkySystem, SpecFrame, TimeFrame};
use crate::keymap::KeyMap;
use crate::mappings::helpers::ast_equal;
use crate::mappings::{Mapping, UnitMap};
use crate::regions::{
    CmpOperator, CmpRegionBuilder, DynRegion, FrameSetting, NullRegionBuilder, PrismBuilder,
    Region, STC_ERROR, STC_PIXSZ, STC_RES, STC_SIZE, STC_VALUE,
};
use crate::serial::AnyObject;

/// The keys of the ancillary Regions an STC location keeps in each of its
/// KeyMaps.
// C: xmlchan.c:680-684, `key`.
pub(super) const ANCILLARY_KEYS: [&str; 5] = [STC_ERROR, STC_RES, STC_SIZE, STC_PIXSZ, STC_VALUE];

/// The precision the reference settings format values with.
// C: AST__DBL_DIG, which is DBL_DECIMAL_DIG.
const DBL_DIG: usize = 17;

/// The size of C's buffer for the rest frequency setting.
// C: AST__DBL_WIDTH + 30, AST__DBL_WIDTH being AST__DBL_DIG + 6.
const BUFF_LEN: usize = DBL_DIG + 6 + 30;

/// `value` formatted with [`DBL_DIG`] significant digits, as C's
/// `%.*g` with AST__DBL_DIG formats it.
pub(super) fn fmt_g(value: f64) -> String {
    sprintf_double(&format!("%.{DBL_DIG}g"), value)
}

/// The Region of the `AstroCoordArea` element `elem` in `frm`, or a
/// NullRegion in `frm` when there is no element.
///
/// The axes of `frm` are told apart by the Domain of their component
/// Frames: `SKY`, `TIME`, `SPECTRUM` and `REDSHIFT`.
/// `uncs` holds the uncertainty Regions of the four kinds of interval in
/// that order, given to each interval of the kind; `ancs` holds the
/// KeyMaps of ancillary Regions whose reference position, Epoch and rest
/// frequency are set with those of the intervals.
/// The Region takes the Ident and Title of `frm` on its Frame, and the
/// element's `ID` as its own Ident.
///
/// # Errors
///
/// [`ErrorCode::Badin`] for a Frame of more than one component of a kind
/// or of an unsupported Domain, [`ErrorCode::Objin`] for intervals of a
/// kind `frm` has no component for and for an element of no intervals,
/// [`ErrorCode::Inter`] when the Regions cannot be converted to `frm`, and
/// the errors of the interval readers and of combining the Regions.
// C: xmlchan.c `AstroCoordAreaReader` (:562-1275).
pub(crate) fn astro_coord_area_reader(
    chan: &mut XmlChan,
    elem: Option<&XmlElement>,
    frm: &mut dyn Frame,
    uncs: &mut [Option<DynRegion>; 4],
    ancs: &mut [KeyMap],
) -> AstResult<DynRegion> {
    let Some(elem) = elem else {
        return Ok(Box::new(
            NullRegionBuilder::from_dyn(frm.snapshot()).build()?,
        ));
    };

    // The axis of `frm` in each component Frame, from which the component
    // is found again when it is needed.
    let mut space_axis = None;
    let mut time_axis = None;
    let mut spec_axis = None;
    let mut red_axis = None;
    for i in 0..frm.naxes() {
        let (pfrm, _) = frm.primary_frame(i);
        let dom = pfrm.domain();
        if dom == "SKY" {
            match space_axis {
                None => space_axis = Some(i),
                Some(axis) => {
                    if !std::ptr::addr_eq(pfrm, frm.primary_frame(axis).0) {
                        return Err(chan.fail(elem, "contains more than 2 spatial axes"));
                    }
                }
            }
        } else if dom == "TIME" {
            if time_axis.is_none() {
                if pfrm.as_any().is::<TimeFrame>() {
                    time_axis = Some(i);
                } else {
                    return Err(not_a("TimeFrame", pfrm));
                }
            } else {
                return Err(chan.fail(elem, "contains more than 1 time axis"));
            }
        } else if dom == "SPECTRUM" {
            if spec_axis.is_none() {
                spec_axis = Some(i);
            } else {
                return Err(chan.fail(elem, "contains more than 1 spectral axis"));
            }
        } else if dom == "REDSHIFT" {
            if red_axis.is_none() {
                red_axis = Some(i);
            } else {
                return Err(chan.fail(elem, "contains more than 1 redshift axis"));
            }
        } else {
            return Err(chan.fail(elem, "contains axes for an unsupported domain"));
        }
    }

    let names = [
        "Sphere|PositionInterval|Region",
        "TimeInterval",
        "SpectralInterval",
        "RedshiftInterval",
    ];
    let scan = scan_ivoa_element(chan, elem, &names, &[0; 4], &[usize::MAX; 4])?;

    // The spatial Regions, and the one position they cover, if they cover
    // only one.
    let mut space_val = [BAD_VALUE; 2];
    let mut space_list: Vec<DynRegion> = Vec::with_capacity(scan.count(0));
    for el in &scan.el[0] {
        let name = el.name.as_str();
        let space_frame = component(frm, space_axis, "spatial")?;
        let mut reg = if name == "Sphere" {
            sphere_reader(chan, el, space_frame)?
        } else if name == "PositionInterval" {
            position_interval_reader(chan, el, space_frame)?
        } else if name == "Region" {
            stc_region_reader(chan, el, space_frame)?
        } else {
            return Err(AstError::new(
                ErrorCode::Inter,
                format!(
                    "AstroCoordAreaReader(XmlChan): SpatialInterval type {name} not yet \
                     supported (AST internal programming error)."
                ),
            ));
        };
        if let Some(unc) = &uncs[0] {
            reg.set_uncertainty(unc.clone_region())?;
        }
        space_list.push(reg);
    }
    if space_list.len() == 1 && space_list[0].is_bounded()? {
        let (lbnd, ubnd) = space_list[0].get_region_bounds()?;
        if ast_equal(lbnd[0], ubnd[0]) && ast_equal(lbnd[1], ubnd[1]) {
            space_val[0] = 0.5 * (lbnd[0] + ubnd[0]);
            space_val[1] = 0.5 * (lbnd[1] + ubnd[1]);
        }
    }

    // The time Regions, and the mid-point, or the one limit, of the first.
    let mut time_val = BAD_VALUE;
    let mut time_list: Vec<DynRegion> = Vec::with_capacity(scan.count(1));
    for el in &scan.el[1] {
        let time_frame = time_component(frm, time_axis)?;
        let mut reg = time_interval_reader(chan, el, time_frame)?;
        if let Some(unc) = uncs[1].as_mut() {
            // The TimeOrigin of the time Frame is given to the base and
            // current Frames of the uncertainty, without remapping it.
            let time_frame = time_component(frm, time_axis)?;
            if time_frame.test_time_origin() {
                for which in [FrameRef::Base, FrameRef::Current] {
                    let fr = unc.region_frameset_mut().frame_mut(which)?;
                    let Some(fs) = convert(&*time_frame, &*fr, &["TIME"])? else {
                        return Err(AstError::new(
                            ErrorCode::Inter,
                            "AstroCoordAreaReader(XmlChan): Cannot convert time origin to \
                             required system (internal AST programming error).",
                        ));
                    };
                    let torig2 = fs.tran1(&[0.0], true)?[0];
                    set_time_origin(fr, torig2)?;
                }
            }
            reg.set_uncertainty(unc.clone_region())?;
        }
        time_list.push(reg);
    }
    if let Some(first) = time_list.first() {
        let (lbnd, ubnd) = first.get_region_bounds()?;
        if lbnd[0].abs() != f64::MAX && lbnd[0] != BAD_VALUE {
            if ubnd[0].abs() != f64::MAX && ubnd[0] != BAD_VALUE {
                time_val = 0.5 * (lbnd[0] + ubnd[0]);
            } else {
                time_val = lbnd[0];
            }
        } else if ubnd[0].abs() != f64::MAX && ubnd[0] != BAD_VALUE {
            time_val = ubnd[0];
        }
    }

    // The spectral Regions, and the one value they cover, if they cover
    // only one.
    let mut spec_val = BAD_VALUE;
    let mut spec_list: Vec<DynRegion> = Vec::with_capacity(scan.count(2));
    for el in &scan.el[2] {
        let spec_frame = spec_component(frm, spec_axis, "spectral")?;
        let mut reg = spectral_interval_reader(chan, el, spec_frame)?;
        if let Some(unc) = &uncs[2] {
            reg.set_uncertainty(unc.clone_region())?;
        }
        spec_list.push(reg);
    }
    if spec_list.len() == 1 && spec_list[0].is_bounded()? {
        let (lbnd, ubnd) = spec_list[0].get_region_bounds()?;
        if ast_equal(lbnd[0], ubnd[0]) {
            spec_val = 0.5 * (lbnd[0] + ubnd[0]);
        }
    }

    // The redshift Regions.
    let mut red_list: Vec<DynRegion> = Vec::with_capacity(scan.count(3));
    for el in &scan.el[3] {
        let red_frame = spec_component(frm, red_axis, "redshift")?;
        let mut reg = redshift_interval_reader(chan, el, red_frame)?;
        if let Some(unc) = &uncs[3] {
            reg.set_uncertainty(unc.clone_region())?;
        }
        red_list.push(reg);
    }

    // A single spatial position, in FK5 J2000, is the reference position
    // of the spectral and redshift Frames and Regions that have none, and
    // of the ancillary Regions. The settings are made to both Frames of a
    // Region, so that it is not remapped.
    if space_val[0] != BAD_VALUE && space_val[1] != BAD_VALUE {
        let space_frame = component(frm, space_axis, "spatial")?;
        let mut fr = space_frame.snapshot();
        let class = frame_class_name(fr.as_ref());
        let sky = fr
            .as_any_mut()
            .downcast_mut::<SkyFrame>()
            .ok_or_else(|| wrong_class(class, "SkyFrame"))?;
        Frame::clear_format_str(sky, 1)?;
        Frame::clear_format_str(sky, 2)?;
        Frame::clear_axis_digits(sky, 1)?;
        Frame::clear_axis_digits(sky, 2)?;
        Frame::set_digits(sky, DBL_DIG as i32)?;
        sky.set_system(SkySystem::Fk5);
        let j2000 =
            read_date_time_checked("J2000").map_err(|e| AstError::new(ErrorCode::Attin, e))?;
        sky.set_equinox_mjd(j2000);
        let Some(fs) = convert(&*space_frame, fr.as_ref(), &[])? else {
            return Err(AstError::new(
                ErrorCode::Inter,
                "AstroCoordAreaReader(XmlChan): Cannot convert spatial position to FK5 J2000",
            ));
        };
        let (ra, dec) = fs.tran2(&[space_val[0]], &[space_val[1]], true)?;
        let (raref, decref) = (ra[0], dec[0]);
        // C gives the Regions the position as text, `refra=<RA>` and
        // `refdec=<Dec>`, which a SpecFrame reads back; the values they get
        // are those read back. C formats them with `astFormat( fs, raref, 0 )`
        // and `astFormat( fs, decref, 1 )` (xmlchan.c:964 and :969), the
        // value and axis arguments swapped; the port formats each value on
        // its own axis (see docs/issues/c-library-quirks.md).
        let ref_pos = RefPos::read_back(
            Frame::format(&fs, 1, raref)?,
            Frame::format(&fs, 2, decref)?,
        );

        let unset = match spec_axis {
            None => true,
            Some(_) => {
                let spec_frame = spec_component(frm, spec_axis, "spectral")?;
                !spec_frame.test_ref_ra() || !spec_frame.test_ref_dec()
            }
        };
        if unset {
            for reg in &mut spec_list {
                reg_set_ref_pos(reg.as_mut(), &ref_pos)?;
            }
            if spec_axis.is_some() {
                let spec_frame = spec_component(frm, spec_axis, "spectral")?;
                spec_frame.set_ref_ra(raref);
                spec_frame.set_ref_dec(decref);
            }
        }
        let unset = match red_axis {
            None => true,
            Some(_) => {
                let red_frame = spec_component(frm, red_axis, "redshift")?;
                !red_frame.test_ref_ra() || !red_frame.test_ref_dec()
            }
        };
        if unset {
            for reg in &mut red_list {
                reg_set_ref_pos(reg.as_mut(), &ref_pos)?;
            }
            if red_axis.is_some() {
                let red_frame = spec_component(frm, red_axis, "redshift")?;
                red_frame.set_ref_ra(raref);
                red_frame.set_ref_dec(decref);
            }
        }
        for_each_ancillary(ancs, |reg| reg_set_ref_pos(reg, &ref_pos))?;
    }

    // A typical time, as an MJD, is the Epoch of every Frame and Region
    // that has none.
    let mut epoch_set = None;
    if time_val != BAD_VALUE {
        let fr = time_list[0].get_region_frame();
        let time_frame = fr
            .as_any()
            .downcast_ref::<TimeFrame>()
            .ok_or_else(|| not_a("TimeFrame", fr.as_ref()))?;
        time_val = make_mjd(time_frame, time_val)?;
        // C gives the Regions the Epoch as the text `epoch= MJD <time>`,
        // which a Frame reads back; the value they get is the one read back.
        let epoch = EpochText::read_back(time_val);
        let lists = [
            (space_axis, "spatial", &mut space_list),
            (spec_axis, "spectral", &mut spec_list),
            (red_axis, "redshift", &mut red_list),
        ];
        for (axis, what, list) in lists {
            let unset = match axis {
                None => true,
                Some(_) => !component(frm, axis, what)?.test_epoch(),
            };
            if unset {
                for reg in list.iter_mut() {
                    reg_set_epoch(reg.as_mut(), &epoch)?;
                }
                if axis.is_some() {
                    component(frm, axis, what)?.set_epoch_mjd(time_val)?;
                }
            }
        }
        for_each_ancillary(ancs, |reg| reg_set_epoch(reg, &epoch))?;
        epoch_set = Some(epoch);
    }

    // A single spectral value, with its units, is the rest frequency of
    // the redshift Frame and Regions that have none, and of the ancillary
    // Regions.
    if spec_val != BAD_VALUE && !red_list.is_empty() {
        let text = component(frm, spec_axis, "spectral")?.unit(1)?;
        // C gives the Regions and the redshift Frame the rest frequency as
        // the text `restfreq= <value> <unit>`, cut to its buffer, which a
        // SpecFrame reads back.
        let buff = c_buffer(format!("restfreq= {} {text}", fmt_g(spec_val)), BUFF_LEN);
        let rest_freq = RestFreqText::read_back(&buff);
        let unset = match red_axis {
            None => true,
            Some(_) => !spec_component(frm, red_axis, "redshift")?.test_rest_freq(),
        };
        if unset {
            for reg in &mut red_list {
                reg_set_rest_freq(reg.as_mut(), &rest_freq)?;
            }
            if red_axis.is_some() {
                rest_freq.apply_to(component(frm, red_axis, "redshift")?)?;
            }
        }
        for_each_ancillary(ancs, |reg| reg_set_rest_freq(reg, &rest_freq))?;
    }

    // The union of a Region for every combination of one interval of each
    // kind: the spatial Region (which need not be an Interval) extruded
    // along the time, spectral and redshift Intervals in turn.
    let (nspace, ntime, nspec, nred) = (
        space_list.len(),
        time_list.len(),
        spec_list.len(),
        red_list.len(),
    );
    let mut sum: Option<DynRegion> = None;
    let (mut ispace, mut itime, mut ispec, mut ired) = (0, 0, 0, 0);
    loop {
        let mut reg = space_list.get(ispace).map(|r| r.clone_region());
        for extrusion in [
            time_list.get(itime),
            spec_list.get(ispec),
            red_list.get(ired),
        ]
        .into_iter()
        .flatten()
        {
            reg = Some(match reg {
                Some(reg) => {
                    Box::new(PrismBuilder::from_dyn(reg, extrusion.clone_region())?.build()?)
                }
                None => extrusion.clone_region(),
            });
        }
        if let Some(reg) = reg {
            sum = Some(match sum {
                None => reg,
                Some(sum) => {
                    Box::new(CmpRegionBuilder::from_dyn(sum, reg, CmpOperator::Or)?.build()?)
                }
            });
        }
        ired += 1;
        if ired >= nred {
            ired = 0;
            ispec += 1;
            if ispec >= nspec {
                ispec = 0;
                itime += 1;
                if itime >= ntime {
                    itime = 0;
                    ispace += 1;
                    if ispace >= nspace {
                        break;
                    }
                }
            }
        }
    }
    let Some(sum) = sum else {
        return Err(AstError::new(
            ErrorCode::Objin,
            "AstroCoordAreaReader(XmlChan): The element gives no intervals to combine \
             (internal AST programming error).",
        ));
    };
    let sum = simplify_region(sum.as_ref())?;

    // The axes of the union, in their order and units, are mapped into
    // those of `frm`. C's `astMapRegion` here (:1204) is the protected one,
    // which does not simplify, and the result is not simplified afterwards.
    let Some(fs) = convert(sum.as_dyn_frame(), &*frm, &[])? else {
        return Err(AstError::new(
            ErrorCode::Inter,
            "AstroCoordAreaReader(XmlChan): Cannot convert from supplied Frame to internal \
             Frame (AST internal programming error).",
        ));
    };
    let map = fs.mapping(FrameRef::Base, FrameRef::Current)?;
    let mut new = if (*map).as_any().is::<UnitMap>() {
        sum
    } else {
        sum.reg_map_region(map.as_ref(), &*frm)?
    };

    // The Ident and Title of `frm` go to the Frame of the Region, and the
    // Epoch to both its Frames.
    let ident = frm.test_ident().then(|| frm.ident().to_string());
    let title = if frm.test_title() {
        Some(frm.title()?)
    } else {
        None
    };
    let cfrm = new.region_frameset_mut().frame_mut(FrameRef::Current)?;
    if let Some(ident) = &ident {
        cfrm.set_ident(ident)?;
    }
    if let Some(title) = &title {
        cfrm.set_title(title)?;
    }
    if let Some(epoch) = &epoch_set {
        reg_set_epoch(new.as_mut(), epoch)?;
    }

    if let Some(id) = elem.attribute("ID") {
        Frame::set_ident(new.as_mut(), id)?;
    }
    Ok(new)
}

/// The component Frame of `frm` that holds `axis` (0-based), the axis of a
/// `what` kind of interval.
///
/// # Errors
///
/// [`ErrorCode::Objin`] when `frm` has no such component.
// C: the `space_frame`, `spec_frame` and `red_frame` pointers, which are
// NULL when `frm` has no such component.
fn component<'a>(
    frm: &'a mut dyn Frame,
    axis: Option<usize>,
    what: &str,
) -> AstResult<&'a mut dyn Frame> {
    match axis {
        Some(axis) => Ok(frm.primary_frame_mut(axis).0),
        None => Err(AstError::new(
            ErrorCode::Objin,
            format!(
                "AstroCoordAreaReader(XmlChan): The supplied Frame has no {what} axes for the \
                 {what} intervals (internal AST programming error)."
            ),
        )),
    }
}

/// [`component`] for the time axis, which is a TimeFrame.
///
/// # Errors
///
/// As for [`component`].
// C: the `time_frame` pointer.
fn time_component(frm: &mut dyn Frame, axis: Option<usize>) -> AstResult<&mut TimeFrame> {
    let frame = component(frm, axis, "time")?;
    let class = frame_class_name(frame);
    frame
        .as_any_mut()
        .downcast_mut::<TimeFrame>()
        .ok_or_else(|| wrong_class(class, "TimeFrame"))
}

/// [`component`] for a spectral or redshift axis, which is a SpecFrame.
///
/// # Errors
///
/// As for [`component`], and [`ErrorCode::Inter`] when the component is
/// not a SpecFrame.
// C: the `spec_frame` and `red_frame` pointers, which C uses as SpecFrames.
fn spec_component<'a>(
    frm: &'a mut dyn Frame,
    axis: Option<usize>,
    what: &str,
) -> AstResult<&'a mut SpecFrame> {
    let frame = component(frm, axis, what)?;
    let class = frame_class_name(frame);
    as_spec_frame_mut(frame).ok_or_else(|| wrong_class(class, "SpecFrame"))
}

/// The internal error of a `class` Frame where one of class `expected` is
/// needed.
// C: xmlchan.c:723-725 and :1033-1035.
fn wrong_class(class: &str, expected: &str) -> AstError {
    AstError::new(
        ErrorCode::Inter,
        format!(
            "AstroCoordAreaReader(XmlChan): {class} supplied where {expected} expected \
             (internal AST programming error)."
        ),
    )
}

/// [`wrong_class`] for `frame`.
fn not_a(expected: &str, frame: &dyn Frame) -> AstError {
    wrong_class(frame_class_name(frame), expected)
}

/// Set the TimeOrigin of the Frame `fr` to `value`, in its own system and
/// units, as C's `astSetD( fr, "TimeOrigin", value )` does.
///
/// # Errors
///
/// [`ErrorCode::Badat`] when `fr` is not a TimeFrame, and the errors of
/// setting the value.
// C: xmlchan.c:860, `astSetD`, which formats the value with AST__DBL_DIG
// digits, so the setting reads back to the same value.
fn set_time_origin(fr: &mut dyn Frame, value: f64) -> AstResult<()> {
    // C's `astSetD` would take a CmpFrame's setting to its components
    // (cmpframe.c `SetAttrib`); the uncertainty of a time interval is in a
    // TimeFrame, and the port refuses any other class (see
    // docs/issues/c-library-quirks.md).
    let class = frame_class_name(fr);
    match fr.as_any_mut().downcast_mut::<TimeFrame>() {
        Some(time) => time.set_time_origin_cur(value),
        None => Err(bad_setting(&format!("TimeOrigin={}", fmt_g(value)), class)),
    }
}

/// Call `f` on each ancillary Region of each KeyMap of `ancs`.
///
/// # Errors
///
/// The errors of `f`.
// C: the loops over `ancs` and `key`, e.g. xmlchan.c:1002-1011.
fn for_each_ancillary(
    ancs: &mut [KeyMap],
    mut f: impl FnMut(&mut dyn Region) -> AstResult<()>,
) -> AstResult<()> {
    for anc in ancs.iter_mut() {
        for key in ANCILLARY_KEYS {
            // C casts the object to a Region without a test (xmlchan.c:1005, :1065 and :1093),
            // so `astRegSetAttrib` fails on one that is not; the port skips
            // it. The KeyMaps the port builds hold only Regions under these
            // keys (see docs/issues/c-library-quirks.md).
            if let Some(reg) = anc.object_mut(key).and_then(AnyObject::as_region_mut) {
                f(reg)?;
            }
        }
    }
    Ok(())
}

/// One value of a reference position, as a SpecFrame reads it back from
/// the text it is given: the text, and the value read, `None` when the
/// text is not read to its end.
// C: specframe.c `SetAttrib`, its RefRA and RefDec branches: the value is
// unformatted by an FK5 SkyFrame, and must be read to its end.
struct RefValue {
    /// The formatted value.
    text: String,
    /// The value read back, or the error of reading it.
    value: AstResult<Option<f64>>,
}

impl RefValue {
    /// `text`, the value of axis `axis` (1-based) of an FK5 SkyFrame,
    /// read back.
    fn read_back(text: String, axis: usize) -> RefValue {
        let value = SkyFrame::new(SkySystem::Fk5)
            .unformat(axis, &text)
            .map(|(v, nc)| (nc == chr_len(&text)).then_some(v));
        RefValue { text, value }
    }

    /// The value read back, for a Frame of class `class`.
    ///
    /// # Errors
    ///
    /// [`ErrorCode::Attin`] when the text was not read to its end, and the
    /// error of reading it.
    fn value(&self, class: &str, what: &str) -> AstResult<f64> {
        match &self.value {
            Ok(Some(v)) => Ok(*v),
            Ok(None) => Err(AstError::new(
                ErrorCode::Attin,
                format!(
                    "astSetAttrib({class}): Invalid reference {what} \"{}\".",
                    self.text
                ),
            )),
            Err(e) => Err(e.clone()),
        }
    }
}

/// The reference position a SpecFrame reads back from the RA and Dec C
/// formats in an FK5 J2000 SkyFrame.
// C: xmlchan.c:964-972, `raset` and `decset`.
struct RefPos {
    /// The right ascension.
    ra: RefValue,
    /// The declination.
    dec: RefValue,
}

impl RefPos {
    /// The position formatted as `ra` and `dec`, read back.
    fn read_back(ra: String, dec: String) -> RefPos {
        RefPos {
            ra: RefValue::read_back(ra, 1),
            dec: RefValue::read_back(dec, 2),
        }
    }
}

/// The Epoch a Frame reads back from the text `epoch= MJD <time>`.
// C: xmlchan.c:1039 and :1226, `sprintf( buff, "epoch= MJD %.*g", ... )`,
// which frame.c `SetAttrib` reads with `astReadDateTime` from the
// character after the `=`.
pub(super) struct EpochText {
    /// The setting's value, from the character after the `=`.
    text: String,
    /// The MJD read back, or the date reader's message.
    mjd: Result<f64, String>,
}

impl EpochText {
    /// The time `mjd` formatted with [`DBL_DIG`] digits, read back.
    fn read_back(mjd: f64) -> EpochText {
        EpochText::read_back_value(format!(" MJD {}", fmt_g(mjd)))
    }

    /// The value `text` of an Epoch setting, the text after its `=`, read
    /// back.
    pub(super) fn read_back_value(text: String) -> EpochText {
        let mjd = read_date_time_checked(&text);
        EpochText { text, mjd }
    }

    /// Set the Epoch read back on `frame`.
    ///
    /// # Errors
    ///
    /// [`ErrorCode::Attin`] when the text could not be read, and the errors
    /// of setting the Epoch.
    // C: frame.c `SetAttrib`, its Epoch branch, which sets the value with
    // `astSetEpoch`; a CmpFrame's `SetEpoch` sets its components too.
    fn apply_to(&self, frame: &mut dyn Frame) -> AstResult<()> {
        match &self.mjd {
            Ok(mjd) => frame.set_epoch_mjd(*mjd),
            // C reports the reader's message and then its own.
            Err(first) => {
                let class = frame_class_name(frame);
                Err(
                    AstError::new(ErrorCode::Attin, first.clone()).with_context(format!(
                        "astSetAttrib({class}): Invalid epoch value \"{}\" given for \
                         coordinate system.",
                        self.text
                    )),
                )
            }
        }
    }
}

/// What a SpecFrame reads back from a `restfreq=` setting.
enum RestFreqValue {
    /// A number alone, in GHz.
    Ghz(f64),
    /// A number and the units that follow it.
    InUnit(f64, String),
    /// Neither, so not a RestFreq setting.
    Unread,
}

/// The rest frequency a SpecFrame reads back from the text
/// `restfreq= <value> <unit>`, cut to C's buffer.
// C: xmlchan.c:1080-1081, the `snprintf` into a buffer of
// AST__DBL_WIDTH + 30 bytes, which specframe.c `SetAttrib` reads in its
// RestFreq branch.
struct RestFreqText {
    /// The setting.
    setting: String,
    /// What is read from it.
    value: RestFreqValue,
}

impl RestFreqText {
    /// The setting `setting` read back.
    // C: specframe.c `SetAttrib`, its two RestFreq forms, each read to the
    // end of the setting.
    fn read_back(setting: &str) -> RestFreqText {
        let value = if let Some(scan) = scan_whole(setting, "restfreq= %lg %n", 1) {
            RestFreqValue::Ghz(scan.double(0))
        } else if let Some(scan) = scan_whole(setting, "restfreq= %lg %n%*s %n", 1) {
            RestFreqValue::InUnit(scan.double(0), setting[scan.count(1)..].to_string())
        } else {
            RestFreqValue::Unread
        };
        RestFreqText {
            setting: setting.to_string(),
            value,
        }
    }

    /// Set the rest frequency read back on `frame`, through
    /// [`for_each_spec_frame`].
    ///
    /// # Errors
    ///
    /// Those of [`for_each_spec_frame`], and of converting the value to Hz.
    fn apply_to(&self, frame: &mut dyn Frame) -> AstResult<()> {
        for_each_spec_frame(frame, &self.setting, &mut |spec, class| match &self.value {
            RestFreqValue::Ghz(v) => {
                spec.set_rest_freq(v * 1.0e9);
                Ok(())
            }
            RestFreqValue::InUnit(v, unit) => spec.set_rest_freq_in(*v, unit),
            RestFreqValue::Unread => Err(bad_setting(&self.setting, class)),
        })
    }
}

/// The error of a setting `setting` a `class` does not accept.
// C: object.c `SetAttrib`.
fn bad_setting(setting: &str, class: &str) -> AstError {
    AstError::new(
        ErrorCode::Badat,
        format!("astSet: The attribute setting \"{setting}\" is invalid for a {class}."),
    )
}

/// Call `f` on the SpecFrame `frame` is, or on each SpecFrame that is the
/// primary Frame of an axis of the CmpFrame `frame` is, with the class of
/// the Frame; `setting` names the setting being made, for the errors.
///
/// # Errors
///
/// The errors of `f` on a SpecFrame; for a CmpFrame,
/// [`ErrorCode::Badat`] when `f` succeeds on none of them, whose errors
/// are discarded; and [`ErrorCode::Badat`] for any other Frame.
// C: the route `astSetAttrib` takes a SpecFrame setting by: specframe.c
// `SetAttrib`, and cmpframe.c `SetAttrib`, which tries the CmpFrame (which
// has no SpecFrame attributes) and then the primary Frame of each axis,
// clearing their errors and failing only when none accepts the setting;
// any other class fails in object.c `SetAttrib`.
fn for_each_spec_frame(
    frame: &mut dyn Frame,
    setting: &str,
    f: &mut dyn FnMut(&mut SpecFrame, &str) -> AstResult<()>,
) -> AstResult<()> {
    let class = frame_class_name(frame);
    if let Some(cmp) = frame.as_any_mut().downcast_mut::<CmpFrame>() {
        let mut ok = false;
        for axis in 0..cmp.naxes() {
            let (pfrm, _) = cmp.primary_frame_mut(axis);
            ok |= for_each_spec_frame(pfrm, setting, f).is_ok();
        }
        return if ok {
            Ok(())
        } else {
            Err(AstError::new(
                ErrorCode::Badat,
                format!(
                    "astSet: The attribute setting \"{setting}\" is invalid for the given \
                     {class}."
                ),
            ))
        };
    }
    match as_spec_frame_mut(frame) {
        Some(spec) => f(spec, class),
        None => Err(bad_setting(setting, class)),
    }
}

/// Give both Frames of `region` the reference position `pos`, so that it
/// is not remapped.
///
/// # Errors
///
/// Those of [`for_each_spec_frame`] on the Frame `region` represents.
// C: `astRegSetAttrib( region, raset, NULL )` and then `decset`.
fn reg_set_ref_pos(region: &mut dyn Region, pos: &RefPos) -> AstResult<()> {
    let setting = format!("refra={}", pos.ra.text);
    let ra = |frame: &mut dyn Frame, _axis: usize| {
        for_each_spec_frame(frame, &setting, &mut |spec, class| {
            spec.set_ref_ra(pos.ra.value(class, "right ascension")?);
            Ok(())
        })
    };
    region.reg_frame_attrib(&FrameSetting::new(None, &ra))?;
    let setting = format!("refdec={}", pos.dec.text);
    let dec = |frame: &mut dyn Frame, _axis: usize| {
        for_each_spec_frame(frame, &setting, &mut |spec, class| {
            spec.set_ref_dec(pos.dec.value(class, "declination")?);
            Ok(())
        })
    };
    region.reg_frame_attrib(&FrameSetting::new(None, &dec))?;
    Ok(())
}

/// Give both Frames of `region` the Epoch `epoch`, so that it is not
/// remapped.
///
/// # Errors
///
/// Those of [`EpochText::apply_to`] on the Frame `region` represents.
// C: `astRegSetAttrib( region, buff, NULL )` with the Epoch setting.
pub(super) fn reg_set_epoch(region: &mut dyn Region, epoch: &EpochText) -> AstResult<()> {
    let apply = |frame: &mut dyn Frame, _axis: usize| epoch.apply_to(frame);
    region.reg_frame_attrib(&FrameSetting::new(None, &apply))?;
    Ok(())
}

/// Give both Frames of `region` the rest frequency `rest_freq`, so that it
/// is not remapped.
///
/// # Errors
///
/// Those of [`RestFreqText::apply_to`] on the Frame `region` represents.
// C: `astRegSetAttrib( region, buff, NULL )` with the RestFreq setting.
fn reg_set_rest_freq(region: &mut dyn Region, rest_freq: &RestFreqText) -> AstResult<()> {
    let apply = |frame: &mut dyn Frame, _axis: usize| rest_freq.apply_to(frame);
    region.reg_frame_attrib(&FrameSetting::new(None, &apply))?;
    Ok(())
}

/// `region` simplified, as a Region.
///
/// # Errors
///
/// The errors of simplifying it, and [`ErrorCode::Inter`] if the result
/// is not a Region.
// C: `astSimplify( sum )`.
fn simplify_region(region: &dyn Region) -> AstResult<DynRegion> {
    let simplified = <dyn Mapping>::simplify(region)?;
    AnyObject::from_mapping(simplified.as_ref())
        .and_then(AnyObject::into_region)
        .ok_or_else(|| {
            AstError::new(
                ErrorCode::Inter,
                "AstroCoordAreaReader(XmlChan): Simplifying a Region did not give a Region \
                 (internal AST programming error).",
            )
        })
}

#[cfg(test)]
mod tests {
    use super::super::frames::astro_coord_system_reader;
    use super::super::tests::{element, fixture};
    use super::*;
    use crate::frames::DynFrame;
    use crate::regions::{Interval, NullRegion};

    /// Degrees to radians.
    const DD2R: f64 = 0.017_453_292_519_943_295;

    // teststc-eg1.native: C simplifies the Prism of the AllSky, the
    // TimeInterval and the SpectralInterval to an Interval (line 89) with
    // the Ident "AllSky-CXO" (line 90), the fill factor 0.02 (line 107) and
    // the points of lines 111-115: no limits on the sky axes, the time from
    // 0 with no upper limit, and the energy from 0.12 to 10. Its Frame keeps
    // the Ident "ICRS-TT-CXO" (line 23) and has the Epoch 1999.556924480934
    // (line 28), which the CmpFrame given takes too, with the TimeOrigin
    // 51382.666666666664 (line 69) on its time axis.
    #[test]
    fn eg1_astro_coord_area_is_a_prism_with_the_native_bounds() {
        let doc = fixture("teststc-eg1.xml");
        let mut chan = XmlChan::new();
        let mut frm = astro_coord_system_reader(&mut chan, &element(&doc, "AstroCoordSystem"))
            .expect("AstroCoordSystem");
        let elem = element(&doc, "AstroCoordArea");
        let mut uncs = [None, None, None, None];
        let region =
            astro_coord_area_reader(&mut chan, Some(&elem), frm.as_mut(), &mut uncs, &mut [])
                .expect("AstroCoordArea");
        assert!((*region).as_any().is::<Interval>());
        assert_eq!(region.naxes(), 4);
        assert_eq!(Frame::ident(region.as_ref()), "AllSky-CXO");
        assert_eq!(region.fill_factor(), 0.02);
        let ps = region.base_points().unwrap();
        let b = BAD_VALUE;
        assert_eq!(ps.point(0).to_vec(), [b, b, 0.0, 0.12]);
        assert_eq!(ps.point(1).to_vec(), [b, b, b, 10.0]);
        let cfrm = region.get_region_frame();
        assert_eq!(cfrm.ident(), "ICRS-TT-CXO");
        let epoch = |f: &dyn Frame| sprintf_double("%.16g", crate::pal::epj(f.epoch_mjd()));
        assert_eq!(epoch(cfrm.as_ref()), "1999.556924480934");
        assert_eq!(epoch(frm.as_ref()), "1999.556924480934");
        let (time, _) = frm.primary_frame(2);
        let time = time
            .as_any()
            .downcast_ref::<TimeFrame>()
            .expect("TimeFrame");
        assert_eq!(time.time_origin(), 51382.666666666664);
        assert_eq!(epoch(time), "1999.556924480934");
        assert!(chan.base.warnings.is_empty());
    }

    // Derived from the C code, not captured: without an element the Region
    // is a NullRegion in the Frame.
    #[test]
    fn no_astro_coord_area_is_a_null_region() {
        let mut frm: DynFrame = Box::new(crate::frames::BasicFrameBuilder::new(2).build().unwrap());
        let mut uncs = [None, None, None, None];
        let region =
            astro_coord_area_reader(&mut XmlChan::new(), None, frm.as_mut(), &mut uncs, &mut [])
                .expect("NullRegion");
        assert!((*region).as_any().is::<NullRegion>());
        assert!(!region.is_negated());
    }

    // Derived from the C code, not captured: specframe.c reads a number
    // alone as GHz and a number with units through the units, and a
    // CmpFrame passes the setting to its SpecFrame component, while a
    // Frame with no SpecFrame refuses it.
    #[test]
    fn a_rest_freq_setting_reads_back_and_reaches_the_spec_frame() {
        use crate::frames::SpecSystem;
        let alone = RestFreqText::read_back("restfreq= 1.5 ");
        assert!(matches!(alone.value, RestFreqValue::Ghz(v) if v == 1.5));
        let mut spec = SpecFrame::new(SpecSystem::Freq);
        alone.apply_to(&mut spec).unwrap();
        assert_eq!(spec.rest_freq(), 1.5e9);
        let with_unit = RestFreqText::read_back("restfreq= 1420 MHz");
        let mut cmp = CmpFrame::new(
            Box::new(SkyFrame::new(SkySystem::Icrs)),
            Box::new(SpecFrame::new(SpecSystem::Freq)),
        )
        .unwrap();
        with_unit.apply_to(&mut cmp).unwrap();
        let (spec, _) = cmp.primary_frame(2);
        let spec = spec.as_any().downcast_ref::<SpecFrame>().unwrap();
        assert!((spec.rest_freq() - 1.42e9).abs() < 1.0);
        let err = with_unit
            .apply_to(&mut SkyFrame::new(SkySystem::Icrs))
            .expect_err("no SpecFrame");
        assert_eq!(err.code(), ErrorCode::Badat);
        assert_eq!(
            err.message(),
            "astSet: The attribute setting \"restfreq= 1420 MHz\" is invalid for a SkyFrame."
        );
    }

    // Derived from the C code, not captured: the reference position is
    // formatted with 17 digits in an FK5 SkyFrame and read back by one, and
    // text that is not read to its end is an invalid value.
    #[test]
    fn a_reference_position_reads_back_through_its_text() {
        let mut fk5 = SkyFrame::new(SkySystem::Fk5);
        Frame::set_digits(&mut fk5, DBL_DIG as i32).unwrap();
        let pos = RefPos::read_back(
            Frame::format(&fk5, 1, 1.25).unwrap(),
            Frame::format(&fk5, 2, -0.5).unwrap(),
        );
        assert!((pos.ra.value("SpecFrame", "right ascension").unwrap() - 1.25).abs() < 1e-12);
        assert!((pos.dec.value("SpecFrame", "declination").unwrap() + 0.5).abs() < 1e-12);
        let bad = RefValue::read_back("1:2:3 x".to_string(), 1);
        assert_eq!(
            bad.value("SpecFrame", "right ascension")
                .unwrap_err()
                .message(),
            "astSetAttrib(SpecFrame): Invalid reference right ascension \"1:2:3 x\"."
        );
    }

    // Derived from the C code, not captured: `epoch= MJD <time>` reads back
    // to the time.
    #[test]
    fn an_epoch_setting_reads_back_to_the_time() {
        let epoch = EpochText::read_back(51382.666666666664);
        assert_eq!(epoch.mjd, Ok(51382.666666666664));
        let mut sky = SkyFrame::new(SkySystem::Icrs);
        epoch.apply_to(&mut sky).unwrap();
        assert_eq!(Frame::epoch_mjd(&sky), 51382.666666666664);
    }

    // Derived from the C code, not captured: a single sky position at RA
    // 150 degrees (2.6 rad) and Dec -70 degrees (-1.2 rad), which C formats
    // on axes 2 and -1 (xmlchan.c:964 and :969, the arguments swapped) and
    // fails on, is the reference position of the spectral Region and of the
    // SpecFrame given, as its value formatted with 17 digits in an FK5
    // SkyFrame and read back.
    #[test]
    fn a_single_sky_position_far_from_the_origin_is_the_reference_position() {
        use crate::frames::SpecSystem;
        let text = "<AstroCoordArea xmlns=\"http://www.ivoa.net/xml/STC/stc-v1.20.xsd\">\
             <PositionInterval unit=\"deg\"><Coord2VecInterval>\
             <LoLimit2Vec>150 -70</LoLimit2Vec><HiLimit2Vec>150 -70</HiLimit2Vec>\
             </Coord2VecInterval></PositionInterval>\
             <SpectralInterval unit=\"GHz\"><LoLimit>1</LoLimit><HiLimit>2</HiLimit>\
             </SpectralInterval></AstroCoordArea>";
        let elem = element(text, "AstroCoordArea");
        let mut frm = CmpFrame::new(
            Box::new(SkyFrame::new(SkySystem::Fk5)),
            Box::new(SpecFrame::new(SpecSystem::Freq)),
        )
        .unwrap();
        let mut chan = XmlChan::new();
        let mut uncs = [None, None, None, None];
        let region = astro_coord_area_reader(&mut chan, Some(&elem), &mut frm, &mut uncs, &mut [])
            .expect("AstroCoordArea");

        let (ra, dec) = (150.0 * DD2R, -70.0 * DD2R);
        let mut fk5 = SkyFrame::new(SkySystem::Fk5);
        Frame::set_digits(&mut fk5, DBL_DIG as i32).unwrap();
        let read = |axis: usize, v: f64| {
            let text = Frame::format(&fk5, axis, v).unwrap();
            SkyFrame::new(SkySystem::Fk5)
                .unformat(axis, &text)
                .unwrap()
                .0
        };
        let ref_of = |f: &dyn Frame| {
            let (spec, _) = f.primary_frame(2);
            let spec = spec
                .as_any()
                .downcast_ref::<SpecFrame>()
                .expect("SpecFrame");
            (spec.ref_ra(), spec.ref_dec())
        };
        let (rra, rdec) = ref_of(region.get_region_frame().as_ref());
        assert!((rra - read(1, ra)).abs() < 1e-12 && (rdec - read(2, dec)).abs() < 1e-12);
        let (fra, fdec) = ref_of(&frm);
        assert!((fra - ra).abs() < 1e-12 && (fdec - dec).abs() < 1e-12);
    }
}
