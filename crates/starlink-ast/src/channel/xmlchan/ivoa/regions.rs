// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The readers of the STC-X elements that describe a Region: the shapes
//! (`AllSky`, `Circle`, `Ellipse`, `Polygon`, `Box`, `Convex`), their
//! combinations (`Intersection`, `Union`, `Negation`), and the intervals on
//! the axes of each kind of coordinate (`Sphere`, `PositionInterval`,
//! `TimeInterval`, `SpectralInterval` and `RedshiftInterval`).
//!
//! Each reader makes its Region in the Frame it is given, or in a copy of
//! it with the units the element gives.
//! The Frame takes those units, and the System the element implies, when
//! it has none of its own; when it has some, the Region is mapped into
//! them.
//! So a reader changes the Frame it is given, and the readers of
//! `AstroCoordArea`, which hand each reader a component of one compound
//! Frame, leave that Frame with what the elements gave.

// C: xmlchan.c. One function here for each C reader, of the same name in
// snake case; the ranges are on each function.
//
// C passes the Frame by pointer and changes its Unit and System through
// that pointer, so a reader that changes it takes `&mut`. `astCopy` is
// `snapshot` (or `clone` of a concrete Frame), and the protected
// `astSetUnit`, `astSetSystem` and `astSetTitle` on a Region, which set
// the attribute on its FrameSet with the public `astSet` and so remap the
// Region, are `Region::remap_frame`.
//
// A reader's `Report( FAILURE )` is `return Err(chan.fail(..))`: C goes on
// with the status set, and every later call is then a no-op, so the first
// failure is the one reported either way.

use super::super::XmlChan;
use super::super::tree::XmlElement;
use super::coords::{astron_time_reader, pos_angle_reader};
use super::frames::{redshift_sys, spec_sys};
use super::{
    Severity, c_buffer, elem_list_d, elem_value_d, fill_and_lims, find_element, scan_ivoa_element,
};
use crate::constants::BAD_VALUE;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::frames::specframe::as_spec_frame_mut;
use crate::frames::{DynFrame, Frame, SkyFrame, SpecFrame, TimeFrame};
use crate::mappings::helpers::ast_equal;
use crate::regions::{
    BoxRegionBuilder, CircleBuilder, CmpOperator, CmpRegionBuilder, DynRegion, EllipseBuilder,
    Interval, NullRegionBuilder, PolygonBuilder, Region,
};
use crate::units::unit_mapper;

/// The names of the elements that describe a Region, as one set of names
/// for [`scan_ivoa_element`].
// C: xmlchan.c:10994-10995, :5172-5173, :5711-5712 and :11776-11777.
const REGION_NAMES: &str = "Intersection|Union|Negation|AllSky|Circle|Ellipse|Polygon|Convex|Box";

/// Whether `frm` is a SkyFrame, whose axis values a reader gives in
/// radians, as it has no active units.
// C: astIsASkyFrame.
fn is_sky_frame(frm: &dyn Frame) -> bool {
    frm.as_any().is::<SkyFrame>()
}

/// The `unit` attribute of `elem`.
///
/// # Errors
///
/// [`ErrorCode::Badin`] when `elem` has none.
// C: the `astXmlGetAttributeValue( elem, "unit" )` and FAILURE report that
// most readers open with, e.g. xmlchan.c:2589-2593.
fn unit_attribute<'a>(chan: &mut XmlChan, elem: &'a XmlElement) -> AstResult<&'a str> {
    elem.attribute("unit")
        .ok_or_else(|| chan.fail(elem, "contains no unit attribute"))
}

/// Convert `vals` in place from the units `unit` to radians.
///
/// # Errors
///
/// [`ErrorCode::Badin`] when `unit` cannot be converted to radians, and
/// the errors of the conversion.
// C: the `astUnitMapper( unit, "rad", NULL, NULL )` and `astTran1` that the
// readers apply in a SkyFrame, e.g. xmlchan.c:2613-2619.
fn to_radians(
    chan: &mut XmlChan,
    elem: &XmlElement,
    unit: &str,
    vals: &mut [f64],
) -> AstResult<()> {
    match unit_mapper(unit, "rad")? {
        Some(map) => {
            let out = map.tran1(vals, true)?;
            vals.copy_from_slice(&out);
            Ok(())
        }
        None => Err(chan.fail(elem, "contains unusable units")),
    }
}

/// A copy of `frm` with the Unit of each of its first `naxes` axes set to
/// `unit`.
///
/// # Errors
///
/// The errors of setting the Unit.
fn with_units(frm: &dyn Frame, unit: &str, naxes: usize) -> AstResult<DynFrame> {
    let mut cfrm = frm.snapshot();
    for axis in 1..=naxes {
        cfrm.set_unit(axis, unit)?;
    }
    Ok(cfrm)
}

/// Bring the units of `new`, made with the units `unit` on its first
/// `naxes` axes, into those of `frm`: each axis of `frm` with a Unit set
/// that differs from `unit` is given to `new`, which is remapped into it,
/// and each axis of `frm` with no Unit set takes `unit`.
///
/// # Errors
///
/// The errors of getting, testing and setting the Units, and of remapping
/// `new`.
// C: the loop over the axes that ends most readers, e.g.
// xmlchan.c:2655-2662 and :2808-2815.
fn adopt_units(
    frm: &mut dyn Frame,
    new: &mut dyn Region,
    unit: &str,
    naxes: usize,
) -> AstResult<()> {
    for axis in 1..=naxes {
        if frm.test_unit(axis)? {
            let funit = frm.unit(axis)?;
            if funit != unit {
                new.remap_frame(&|f| f.set_unit(axis, &funit))?;
            }
        } else {
            frm.set_unit(axis, unit)?;
        }
    }
    Ok(())
}

/// A negated NullRegion in `frame`: the Region of every point in it.
///
/// # Errors
///
/// The errors of making the NullRegion.
// C: `astNullRegion( frm, NULL, "negated=1", status )`.
fn everywhere(frame: DynFrame) -> AstResult<DynRegion> {
    let mut new = NullRegionBuilder::from_dyn(frame).build()?;
    new.set_negated(true);
    Ok(Box::new(new))
}

/// The Region of an Interval from `lbnd` to `ubnd` in `frame`, or of all of
/// `frame` when every limit is [`BAD_VALUE`].
///
/// # Errors
///
/// The errors of making the Region.
// C: the `astInterval` or `astNullRegion` choice of the interval readers,
// e.g. xmlchan.c:3216-3222.
fn interval_or_everywhere(frame: DynFrame, lbnd: &[f64], ubnd: &[f64]) -> AstResult<DynRegion> {
    if lbnd.iter().chain(ubnd).any(|&v| v != BAD_VALUE) {
        Ok(Box::new(Interval::from_bounds_frame(
            frame,
            lbnd.to_vec(),
            ubnd.to_vec(),
        )?))
    } else {
        everywhere(frame)
    }
}

/// The SpecFrame `frm` is, as the system of a remapped spectral Region's
/// Frame is set on it.
///
/// # Errors
///
/// [`ErrorCode::Inter`] when `frm` is not a SpecFrame.
fn spec_frame_of(frm: &mut dyn Frame) -> AstResult<&mut SpecFrame> {
    let class = crate::frames::find_frame::frame_class_name(frm);
    as_spec_frame_mut(frm).ok_or_else(|| {
        AstError::new(
            ErrorCode::Inter,
            format!(
                "SpectralIntervalReader(XmlChan): {class} supplied where SpecFrame expected \
                 (internal AST programming error)."
            ),
        )
    })
}

/// The Region an element describing one, `Intersection`, `Union`,
/// `Negation`, `AllSky`, `Circle`, `Ellipse`, `Polygon`, `Box` or `Convex`,
/// gives in `frm`.
///
/// # Errors
///
/// [`ErrorCode::Inter`] for an element of any other name, and the errors
/// of the element's reader.
// C: xmlchan.c `RegionReader` (:8807-8899).
pub(crate) fn region_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &mut dyn Frame,
) -> AstResult<DynRegion> {
    let name = elem.name.as_str();
    if name == "Intersection" {
        intersection_reader(chan, elem, frm)
    } else if name == "Union" {
        union_reader(chan, elem, frm)
    } else if name == "Negation" {
        negation_reader(chan, elem, frm)
    } else if name == "AllSky" {
        all_sky_reader(chan, elem, frm)
    } else if name == "Circle" {
        circle_reader(chan, elem, frm)
    } else if name == "Ellipse" {
        ellipse_reader(chan, elem, frm)
    } else if name == "Polygon" {
        polygon_reader(chan, elem, frm)
    } else if name == "Box" {
        box_reader(chan, elem, frm)
    } else if name == "Convex" {
        convex_reader(chan, elem, frm)
    } else {
        Err(AstError::new(
            ErrorCode::Inter,
            format!(
                "RegionReader(XmlChan): Does not yet support \"{name}\" regions (internal AST \
                 programming error)."
            ),
        ))
    }
}

/// The Region a `Region` element gives in `frm`: that of the one element
/// describing a Region it holds.
///
/// # Errors
///
/// [`ErrorCode::Badin`] when it does not hold exactly one, and the errors
/// of [`region_reader`].
// C: xmlchan.c `StcRegionReader` (:10948-11025).
pub(crate) fn stc_region_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &mut dyn Frame,
) -> AstResult<DynRegion> {
    let scan = scan_ivoa_element(chan, elem, &[REGION_NAMES], &[1], &[1])?;
    region_reader(chan, scan.el[0][0], frm)
}

/// The Region an `AllSky` element gives: every point of `frm`, with the
/// element's fill factor.
///
/// # Errors
///
/// The errors of [`fill_and_lims`].
// C: xmlchan.c `AllSkyReader` (:498-561).
pub(crate) fn all_sky_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &dyn Frame,
) -> AstResult<DynRegion> {
    let mut new = everywhere(frm.snapshot())?;
    fill_and_lims(chan, elem, new.as_mut())?;
    Ok(new)
}

/// The Region a `Box` element gives: the Polygon of the four corners of
/// the box of its `Center` and `Size`.
///
/// In a SkyFrame the corners go round from the one with the lowest axis
/// values, in radians; in any other Frame they go round the other way from
/// the corner with the highest first and lowest second axis value, and
/// `frm` takes the element's units on any axis without a Unit.
///
/// # Errors
///
/// [`ErrorCode::Badin`] for a missing `Center`, `Size` or `unit`, and for
/// units that do not convert to radians in a SkyFrame, and the errors of
/// the values and of making the Polygon.
// C: xmlchan.c `BoxReader` (:2511-2689). Outside a SkyFrame C makes a copy
// of `frm` with the element's units and then makes the Polygon in `frm`,
// not in the copy, so the copy has no effect and is not made here (see
// docs/issues/c-library-quirks.md).
pub(crate) fn box_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &mut dyn Frame,
) -> AstResult<DynRegion> {
    let scan = scan_ivoa_element(chan, elem, &["Center", "Size"], &[1, 1], &[1, 1])?;
    let mut cen = [0.0; 2];
    elem_list_d(chan, scan.el[0][0], &mut cen)?;
    let mut size = [0.0; 2];
    elem_list_d(chan, scan.el[1][0], &mut size)?;
    let unit = unit_attribute(chan, elem)?;

    let mut new: DynRegion = if is_sky_frame(frm) {
        // x then y, anti-clockwise from the corner of the lowest values.
        let mut pos = [0.0; 8];
        let (x, y) = pos.split_at_mut(4);
        x[3] = cen[0] + 0.5 * size[0];
        y[3] = cen[1] - 0.5 * size[1];
        x[2] = cen[0] + 0.5 * size[0];
        y[2] = cen[1] + 0.5 * size[1];
        x[1] = cen[0] - 0.5 * size[0];
        y[1] = cen[1] + 0.5 * size[1];
        x[0] = cen[0] - 0.5 * size[0];
        y[0] = cen[1] - 0.5 * size[1];
        to_radians(chan, elem, unit, &mut pos)?;
        let vertices = (0..4).map(|i| vec![pos[i], pos[4 + i]]).collect();
        Box::new(PolygonBuilder::from_dyn(frm.snapshot(), vertices)?.build()?)
    } else {
        let mut pos = [0.0; 8];
        let (x, y) = pos.split_at_mut(4);
        x[0] = cen[0] + 0.5 * size[0];
        y[0] = cen[1] - 0.5 * size[1];
        x[1] = cen[0] + 0.5 * size[0];
        y[1] = cen[1] + 0.5 * size[1];
        x[2] = cen[0] - 0.5 * size[0];
        y[2] = cen[1] + 0.5 * size[1];
        x[3] = cen[0] - 0.5 * size[0];
        y[3] = cen[1] - 0.5 * size[1];
        let vertices = (0..4).map(|i| vec![pos[i], pos[4 + i]]).collect();
        let mut new: DynRegion =
            Box::new(PolygonBuilder::from_dyn(frm.snapshot(), vertices)?.build()?);
        adopt_units(frm, new.as_mut(), unit, 2)?;
        new
    };
    fill_and_lims(chan, elem, new.as_mut())?;
    Ok(new)
}

/// The Region a `Circle` element gives: the Circle of its `Center` and
/// `Radius`, in radians in a SkyFrame and otherwise in a copy of `frm` with
/// the element's units, which `frm` takes on any axis without a Unit.
///
/// # Errors
///
/// [`ErrorCode::Badin`] for a missing `Center`, `Radius` or `unit`, and for
/// units that do not convert to radians in a SkyFrame, and the errors of
/// the values and of making the Circle.
// C: xmlchan.c `CircleReader` (:2690-2840).
pub(crate) fn circle_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &mut dyn Frame,
) -> AstResult<DynRegion> {
    let scan = scan_ivoa_element(chan, elem, &["Radius", "Center"], &[1, 1], &[1, 1])?;
    let mut rad = [elem_value_d(chan, scan.el[0][0], 0.0)?];
    let mut cen = [0.0; 2];
    elem_list_d(chan, scan.el[1][0], &mut cen)?;
    let unit = unit_attribute(chan, elem)?;

    let mut new: DynRegion = if is_sky_frame(frm) {
        to_radians(chan, elem, unit, &mut cen)?;
        to_radians(chan, elem, unit, &mut rad)?;
        Box::new(
            CircleBuilder::from_dyn(frm.snapshot(), cen.to_vec())?
                .radius(rad[0])
                .build()?,
        )
    } else {
        let cfrm = with_units(frm, unit, 2)?;
        let mut new: DynRegion = Box::new(
            CircleBuilder::from_dyn(cfrm, cen.to_vec())?
                .radius(rad[0])
                .build()?,
        );
        adopt_units(frm, new.as_mut(), unit, 2)?;
        new
    };
    fill_and_lims(chan, elem, new.as_mut())?;
    Ok(new)
}

/// The Region a `Constraint` element of a `Convex` gives in the SkyFrame
/// `frm`: the Circle centered on the direction of its `Vector`, whose
/// radius is the arc cosine of its `Offset`.
///
/// # Errors
///
/// [`ErrorCode::Badin`] for a missing `Vector` or `Offset`, and the errors
/// of the values and of making the Circle.
// C: xmlchan.c `ConstraintReader` (:2908-3004).
pub(crate) fn constraint_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &dyn Frame,
) -> AstResult<DynRegion> {
    let scan = scan_ivoa_element(chan, elem, &["Vector", "Offset"], &[1, 1], &[1, 1])?;
    let mut vec = [1.0, 0.0, 0.0];
    elem_list_d(chan, scan.el[0][0], &mut vec)?;
    let (lon, lat) = crate::pal::dcc2s(&vec);
    let rad = crate::math::acos(elem_value_d(chan, scan.el[1][0], 1.0)?);
    let mut new: DynRegion = Box::new(
        CircleBuilder::from_dyn(frm.snapshot(), vec![lon, lat])?
            .radius(rad)
            .build()?,
    );
    fill_and_lims(chan, elem, new.as_mut())?;
    Ok(new)
}

/// The Region a `Convex` element gives: the intersection of the Circles of
/// its `Constraint` elements, nested from the left.
///
/// A `unit` attribute is reported as a warning, as the constraints are on
/// the unit sphere.
/// In a SkyFrame the Circles are in a copy of `frm` in radians; in any
/// other Frame the Region is mapped into the Units `frm` has set.
///
/// # Errors
///
/// [`ErrorCode::Badin`] for an element with no `Constraint`, and the
/// errors of [`constraint_reader`] and of combining the Circles.
// C: xmlchan.c `ConvexReader` (:3005-3127).
pub(crate) fn convex_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &dyn Frame,
) -> AstResult<DynRegion> {
    let scan = scan_ivoa_element(chan, elem, &["Constraint"], &[1], &[usize::MAX])?;
    if elem.attribute("unit").is_some() {
        chan.report(
            elem,
            Severity::Warning,
            "contains unnecessary unit attribute",
        )?;
    }
    let issky = is_sky_frame(frm);
    let cfrm = if issky {
        with_units(frm, "rad", 2)?
    } else {
        frm.snapshot()
    };
    let mut new = constraint_reader(chan, scan.el[0][0], cfrm.as_ref())?;
    for el in &scan.el[0][1..] {
        let reg = constraint_reader(chan, el, cfrm.as_ref())?;
        new = Box::new(CmpRegionBuilder::from_dyn(new, reg, CmpOperator::And)?.build()?);
    }
    if !issky {
        for axis in 1..=2 {
            if frm.test_unit(axis)? {
                let funit = frm.unit(axis)?;
                new.remap_frame(&|f| f.set_unit(axis, &funit))?;
            }
        }
    }
    fill_and_lims(chan, elem, new.as_mut())?;
    Ok(new)
}

/// The Region a `Coord2VecInterval` element gives on the two axes of
/// `frm`, its `LoLimit2Vec` and `HiLimit2Vec` in the units `unit`: an
/// Interval, or all of the Frame when it has neither limit.
///
/// In a SkyFrame the limits are converted to radians; in any other Frame
/// the Region is made in a copy of `frm` with `unit` on its first axis, and
/// `frm` takes `unit` on its first axis if it has no Unit there.
///
/// # Errors
///
/// [`ErrorCode::Badin`] for units that do not convert to radians in a
/// SkyFrame, and the errors of the values and of making the Region.
// C: xmlchan.c `Coord2VecIntervalReader` (:3128-3280). Outside a SkyFrame
// C gives the unit to the first axis only (see
// docs/issues/c-library-quirks.md).
pub(crate) fn coord2vec_interval_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    unit: &str,
    frm: &mut dyn Frame,
) -> AstResult<DynRegion> {
    let names = ["LoLimit2Vec", "HiLimit2Vec"];
    let scan = scan_ivoa_element(chan, elem, &names, &[0, 0], &[1, 1])?;
    let mut lolimit = [BAD_VALUE; 2];
    if scan.count(0) > 0 {
        elem_list_d(chan, scan.el[0][0], &mut lolimit)?;
    }
    let mut hilimit = [BAD_VALUE; 2];
    if scan.count(1) > 0 {
        elem_list_d(chan, scan.el[1][0], &mut hilimit)?;
    }
    let mut new = if is_sky_frame(frm) {
        to_radians(chan, elem, unit, &mut lolimit)?;
        to_radians(chan, elem, unit, &mut hilimit)?;
        interval_or_everywhere(frm.snapshot(), &lolimit, &hilimit)?
    } else {
        let cfrm = with_units(frm, unit, 1)?;
        let mut new = interval_or_everywhere(cfrm, &lolimit, &hilimit)?;
        adopt_units(frm, new.as_mut(), unit, 1)?;
        new
    };
    fill_and_lims(chan, elem, new.as_mut())?;
    Ok(new)
}

/// The Region a `Coord3VecInterval` element gives on the three axes of
/// `frm`, its `LoLimit3Vec` and `HiLimit3Vec` in the units `unit`: an
/// Interval, or all of the Frame when it has neither limit, made in a copy
/// of `frm` with `unit` on its first axis; `frm` takes `unit` on its first
/// axis if it has no Unit there.
///
/// # Errors
///
/// The errors of the values and of making the Region.
// C: xmlchan.c `Coord3VecIntervalReader` (:3281-3407), which gives the
// unit to the first axis only (see docs/issues/c-library-quirks.md).
pub(crate) fn coord3vec_interval_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    unit: &str,
    frm: &mut dyn Frame,
) -> AstResult<DynRegion> {
    let names = ["LoLimit3Vec", "HiLimit3Vec"];
    let scan = scan_ivoa_element(chan, elem, &names, &[0, 0], &[1, 1])?;
    let mut lolimit = [BAD_VALUE; 3];
    if scan.count(0) > 0 {
        elem_list_d(chan, scan.el[0][0], &mut lolimit)?;
    }
    let mut hilimit = [BAD_VALUE; 3];
    if scan.count(1) > 0 {
        elem_list_d(chan, scan.el[1][0], &mut hilimit)?;
    }
    let cfrm = with_units(frm, unit, 1)?;
    let mut new = interval_or_everywhere(cfrm, &lolimit, &hilimit)?;
    adopt_units(frm, new.as_mut(), unit, 1)?;
    fill_and_lims(chan, elem, new.as_mut())?;
    Ok(new)
}

/// The Region a `CoordScalarInterval` element gives on the one axis of
/// `frm`, its `LoLimit` and `HiLimit` in the units `unit`: an Interval, or
/// all of the Frame when it has neither limit, made in a copy of `frm`
/// with `unit`; `frm` takes `unit` if it has no Unit.
///
/// # Errors
///
/// The errors of the values and of making the Region.
// C: xmlchan.c `CoordScalarIntervalReader` (:3408-3524).
pub(crate) fn coord_scalar_interval_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    unit: &str,
    frm: &mut dyn Frame,
) -> AstResult<DynRegion> {
    let scan = scan_ivoa_element(chan, elem, &["LoLimit", "HiLimit"], &[0, 0], &[1, 1])?;
    let lolimit = if scan.count(0) > 0 {
        elem_value_d(chan, scan.el[0][0], 0.0)?
    } else {
        BAD_VALUE
    };
    let hilimit = if scan.count(1) > 0 {
        elem_value_d(chan, scan.el[1][0], 0.0)?
    } else {
        BAD_VALUE
    };
    let cfrm = with_units(frm, unit, 1)?;
    let mut new = interval_or_everywhere(cfrm, &[lolimit], &[hilimit])?;
    adopt_units(frm, new.as_mut(), unit, 1)?;
    fill_and_lims(chan, elem, new.as_mut())?;
    Ok(new)
}

/// The Region an `Ellipse` element gives: the Ellipse of its `Center`,
/// `Radius` and `MinorRadius`, and of its `PosAngle`, in radians in a
/// SkyFrame and otherwise in a copy of `frm` with the element's units,
/// which `frm` takes on any axis without a Unit.
///
/// # Errors
///
/// [`ErrorCode::Badin`] for a missing sub-element or `unit`, and for units
/// that do not convert to radians in a SkyFrame, and the errors of the
/// values and of making the Ellipse.
// C: xmlchan.c `EllipseReader` (:3736-3901).
pub(crate) fn ellipse_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &mut dyn Frame,
) -> AstResult<DynRegion> {
    let names = ["Radius", "Center", "MinorRadius", "PosAngle"];
    let scan = scan_ivoa_element(chan, elem, &names, &[1, 1, 1, 1], &[1, 1, 1, 1])?;
    let mut rad = [0.0; 2];
    rad[0] = elem_value_d(chan, scan.el[0][0], 0.0)?;
    rad[1] = elem_value_d(chan, scan.el[2][0], 0.0)?;
    let mut cen = [0.0; 2];
    elem_list_d(chan, scan.el[1][0], &mut cen)?;
    let pa = pos_angle_reader(chan, scan.el[3][0])?;
    let unit = unit_attribute(chan, elem)?;

    let mut new: DynRegion = if is_sky_frame(frm) {
        to_radians(chan, elem, unit, &mut cen)?;
        to_radians(chan, elem, unit, &mut rad)?;
        Box::new(EllipseBuilder::from_dyn(frm.snapshot(), cen.to_vec(), rad, pa)?.build()?)
    } else {
        let cfrm = with_units(frm, unit, 2)?;
        let mut new: DynRegion =
            Box::new(EllipseBuilder::from_dyn(cfrm, cen.to_vec(), rad, pa)?.build()?);
        adopt_units(frm, new.as_mut(), unit, 2)?;
        new
    };
    fill_and_lims(chan, elem, new.as_mut())?;
    Ok(new)
}

/// The Region an `Intersection` element gives: the intersection of the
/// Regions of the two or more elements describing a Region it holds,
/// nested from the left.
///
/// # Errors
///
/// [`ErrorCode::Badin`] when it holds fewer than two, and the errors of
/// [`region_reader`] and of combining the Regions.
// C: xmlchan.c `IntersectionReader` (:5124-5216).
pub(crate) fn intersection_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &mut dyn Frame,
) -> AstResult<DynRegion> {
    let scan = scan_ivoa_element(chan, elem, &[REGION_NAMES], &[2], &[usize::MAX])?;
    let mut new = region_reader(chan, scan.el[0][0], frm)?;
    for el in &scan.el[0][1..] {
        let reg = region_reader(chan, el, frm)?;
        new = Box::new(CmpRegionBuilder::from_dyn(new, reg, CmpOperator::And)?.build()?);
    }
    fill_and_lims(chan, elem, new.as_mut())?;
    Ok(new)
}

/// The Region a `Negation` element gives: the negation of the Region of
/// the one element describing a Region it holds.
///
/// # Errors
///
/// [`ErrorCode::Badin`] when it does not hold exactly one, and the errors
/// of [`region_reader`].
// C: xmlchan.c `NegationReader` (:5665-5746).
pub(crate) fn negation_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &mut dyn Frame,
) -> AstResult<DynRegion> {
    let scan = scan_ivoa_element(chan, elem, &[REGION_NAMES], &[1], &[1])?;
    let mut new = region_reader(chan, scan.el[0][0], frm)?;
    new.negate();
    fill_and_lims(chan, elem, new.as_mut())?;
    Ok(new)
}

/// The Region a `Polygon` element gives: a Polygon through its `Vertex`
/// elements, or a Box when there are four whose edges each keep one axis
/// constant (in a SkyFrame, an edge ending at a vertex with a
/// `SmallCircle` keeps the latitude constant).
///
/// In a SkyFrame the values are converted to radians; in any other Frame
/// the Region is made in a copy of `frm` with the element's units, which
/// `frm` takes on any axis without a Unit.
///
/// # Errors
///
/// [`ErrorCode::Badin`] for an element with no `Vertex` or no `unit`, and
/// for units that do not convert to radians in a SkyFrame, and the errors
/// of [`vertex_reader`] and of making the Region.
// C: xmlchan.c `PolygonReader` (:6197-6449). C's `small` array is not
// initialised; it is read only for four vertices, which set all of it.
pub(crate) fn polygon_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &mut dyn Frame,
) -> AstResult<DynRegion> {
    let scan = scan_ivoa_element(chan, elem, &["Vertex"], &[1], &[usize::MAX])?;
    let is_sky = is_sky_frame(frm);
    // C's astGetLonAxis is 0-based.
    let axlon: isize = match frm.as_any().downcast_ref::<SkyFrame>() {
        Some(sky) => sky.lon_axis() as isize - 1,
        None => -1,
    };
    let unit = unit_attribute(chan, elem)?;

    let nv = scan.count(0);
    let mut pos = vec![0.0; 2 * nv];
    let mut small = [0usize; 4];
    for (i, el) in scan.el[0].iter().enumerate() {
        let (count, x, y) = vertex_reader(chan, el)?;
        small[i % 4] = count;
        pos[i] = x;
        pos[nv + i] = y;
    }
    if is_sky {
        to_radians(chan, elem, unit, &mut pos)?;
    }
    let (x0, y0) = pos.split_at(nv);

    let mut is_box = false;
    let mut lbnd = [x0[0], y0[0]];
    let mut ubnd = lbnd;
    if nv == 4 {
        is_box = true;
        let mut laxcon: isize = 0;
        if is_sky && small[0] != 0 {
            laxcon = 1 - axlon;
        } else if ast_equal(x0[0], x0[3]) {
            laxcon = 0;
        } else if ast_equal(y0[0], y0[3]) {
            laxcon = 1;
        } else {
            is_box = false;
        }
        if is_box {
            for i in 1..4 {
                let axcon: isize = if is_sky && small[i] != 0 {
                    1 - axlon
                } else if ast_equal(x0[i], x0[i - 1]) {
                    0
                } else if ast_equal(y0[i], y0[i - 1]) {
                    1
                } else {
                    is_box = false;
                    break;
                };
                if axcon != 1 - laxcon {
                    is_box = false;
                    break;
                }
                if x0[i] > ubnd[0] {
                    ubnd[0] = x0[i];
                } else if x0[i] < lbnd[0] {
                    lbnd[0] = x0[i];
                }
                if y0[i] > ubnd[1] {
                    ubnd[1] = y0[i];
                } else if y0[i] < lbnd[1] {
                    lbnd[1] = y0[i];
                }
                laxcon = axcon;
            }
        }
    }

    let make = |frame: DynFrame| -> AstResult<DynRegion> {
        if is_box {
            Ok(Box::new(
                BoxRegionBuilder::from_dyn_bounds(frame, &lbnd, &ubnd)?.build()?,
            ))
        } else {
            let vertices = (0..nv).map(|i| vec![x0[i], y0[i]]).collect();
            Ok(Box::new(
                PolygonBuilder::from_dyn(frame, vertices)?.build()?,
            ))
        }
    };
    let mut new = if is_sky {
        make(frm.snapshot())?
    } else {
        let mut new = make(with_units(frm, unit, 2)?)?;
        adopt_units(frm, new.as_mut(), unit, 2)?;
        new
    };
    fill_and_lims(chan, elem, new.as_mut())?;
    Ok(new)
}

/// The values a `Vertex` element of a `Polygon` gives: the number of
/// `SmallCircle` elements it holds (0 or 1), and the two axis values of
/// its `Position`, [`BAD_VALUE`] where it has none.
///
/// A `SmallCircle` with a `Pole` is reported as a warning, as AST does not
/// support poles.
///
/// # Errors
///
/// [`ErrorCode::Badin`] for a vertex with no `Position`, and the errors of
/// the values.
// C: xmlchan.c `VertexReader` (:12066-12155), whose x and y are returned
// here with the count.
pub(crate) fn vertex_reader(chan: &mut XmlChan, elem: &XmlElement) -> AstResult<(usize, f64, f64)> {
    let scan = scan_ivoa_element(chan, elem, &["Position", "SmallCircle"], &[1, 0], &[1, 1])?;
    let mut xy = [BAD_VALUE; 2];
    elem_list_d(chan, scan.el[0][0], &mut xy)?;
    let result = scan.count(1);
    if result > 0 && find_element(chan, scan.el[1][0], "Pole")?.is_some() {
        chan.report(
            scan.el[1][0],
            Severity::Warning,
            "contains a <Pole> tag (poles are not supported by AST)",
        )?;
    }
    Ok((result, xy[0], xy[1]))
}

/// The Region a `PositionInterval` element gives on the 1, 2 or 3 axes of
/// `frm`: that of its `CoordScalarInterval`, `Coord2VecInterval` or
/// `Coord3VecInterval`, in the units of its `unit` attribute.
///
/// # Errors
///
/// [`ErrorCode::Inter`] for a Frame of more than 3 axes,
/// [`ErrorCode::Badin`] for a missing interval or `unit`, and the errors of
/// the interval's reader.
// C: xmlchan.c `PositionIntervalReader` (:6936-7047).
pub(crate) fn position_interval_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &mut dyn Frame,
) -> AstResult<DynRegion> {
    let too_many = || {
        AstError::new(
            ErrorCode::Inter,
            "PositionIntervalReader(XmlChan): Supplied Frame has more than 3 axes (internal \
             AST programming error ).",
        )
    };
    let ndim = frm.naxes();
    let name = match ndim {
        1 => "CoordScalarInterval",
        2 => "Coord2VecInterval",
        3 => "Coord3VecInterval",
        _ => return Err(too_many()),
    };
    let scan = scan_ivoa_element(chan, elem, &[name], &[1], &[1])?;
    let unit = unit_attribute(chan, elem)?;
    match ndim {
        1 => coord_scalar_interval_reader(chan, scan.el[0][0], unit, frm),
        2 => coord2vec_interval_reader(chan, scan.el[0][0], unit, frm),
        3 => coord3vec_interval_reader(chan, scan.el[0][0], unit, frm),
        _ => Err(too_many()),
    }
}

/// The Region a `Sphere` element gives in the 3-axis `frm`: the Circle of
/// its `Center` and `Radius`, the radius converted from the units of its
/// `radius_unit` attribute to those of its `unit`, made in a copy of `frm`
/// with those units, which `frm` takes on any axis without a Unit.
///
/// # Errors
///
/// [`ErrorCode::Inter`] when `frm` does not have 3 axes,
/// [`ErrorCode::Badin`] for a missing sub-element or `unit` and for a
/// `radius_unit` that does not convert to the `unit`, and the errors of the
/// values and of making the Circle.
// C: xmlchan.c `SphereReader` (:10388-10546).
pub(crate) fn sphere_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &mut dyn Frame,
) -> AstResult<DynRegion> {
    if frm.naxes() != 3 {
        return Err(AstError::new(
            ErrorCode::Inter,
            "SphereReader(XmlChan): Supplied Frame does not have 3 axes (internal AST \
             programming error ).",
        ));
    }
    let scan = scan_ivoa_element(chan, elem, &["Radius", "Center"], &[1, 1], &[1, 1])?;
    let mut rad = elem_value_d(chan, scan.el[0][0], 0.0)?;
    let mut cen = [0.0; 3];
    elem_list_d(chan, scan.el[1][0], &mut cen)?;
    let unit = unit_attribute(chan, elem)?;
    if let Some(runit) = elem.attribute("radius_unit")
        && unit != runit
    {
        match unit_mapper(runit, unit)? {
            Some(map) => rad = map.tran1(&[rad], true)?[0],
            None => {
                let buff = c_buffer(
                    format!("has inconsistent units attributes \"{unit}\" and \"{runit}\""),
                    200,
                );
                return Err(chan.fail(elem, &buff));
            }
        }
    }
    let cfrm = with_units(frm, unit, 3)?;
    let mut new: DynRegion = Box::new(
        CircleBuilder::from_dyn(cfrm, cen.to_vec())?
            .radius(rad)
            .build()?,
    );
    adopt_units(frm, new.as_mut(), unit, 3)?;
    fill_and_lims(chan, elem, new.as_mut())?;
    Ok(new)
}

/// The Region a `Union` element gives: the union of the Regions of the two
/// or more elements describing a Region it holds, nested from the left.
///
/// # Errors
///
/// [`ErrorCode::Badin`] when it holds fewer than two, and the errors of
/// [`region_reader`] and of combining the Regions.
// C: xmlchan.c `UnionReader` (:11728-11820).
pub(crate) fn union_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &mut dyn Frame,
) -> AstResult<DynRegion> {
    let scan = scan_ivoa_element(chan, elem, &[REGION_NAMES], &[2], &[usize::MAX])?;
    let mut new = region_reader(chan, scan.el[0][0], frm)?;
    for el in &scan.el[0][1..] {
        let reg = region_reader(chan, el, frm)?;
        new = Box::new(CmpRegionBuilder::from_dyn(new, reg, CmpOperator::Or)?.build()?);
    }
    fill_and_lims(chan, elem, new.as_mut())?;
    Ok(new)
}

/// The Region a `TimeInterval` element gives on the TimeFrame `frm`: an
/// Interval from its `StartTime` to its `StopTime`, or all of the Frame
/// when it has neither.
///
/// `frm` takes as its Epoch the start time, or the stop time when there is
/// no start, before the Interval is made in it.
///
/// # Errors
///
/// The errors of [`astron_time_reader`](super::coords::astron_time_reader)
/// and of making the Region.
// C: xmlchan.c `TimeIntervalReader` (:11200-11302).
pub(crate) fn time_interval_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &mut TimeFrame,
) -> AstResult<DynRegion> {
    let scan = scan_ivoa_element(chan, elem, &["StartTime", "StopTime"], &[0, 0], &[1, 1])?;
    let start = if scan.count(0) > 0 {
        astron_time_reader(chan, scan.el[0][0], frm)?
    } else {
        BAD_VALUE
    };
    let stop = if scan.count(1) > 0 {
        astron_time_reader(chan, scan.el[1][0], frm)?
    } else {
        BAD_VALUE
    };
    let mut new = if start != BAD_VALUE || stop != BAD_VALUE {
        if start != BAD_VALUE {
            let mjd = super::coords::make_mjd(frm, start)?;
            Frame::set_epoch_mjd(frm, mjd)?;
        } else if stop != BAD_VALUE {
            let mjd = super::coords::make_mjd(frm, stop)?;
            Frame::set_epoch_mjd(frm, mjd)?;
        }
        interval_or_everywhere(Box::new(frm.clone()), &[start], &[stop])?
    } else {
        everywhere(Box::new(frm.clone()))?
    };
    fill_and_lims(chan, elem, new.as_mut())?;
    Ok(new)
}

/// The Region a `SpectralInterval` element gives on the SpecFrame `frm`:
/// an Interval from its `LoLimit` to its `HiLimit`, or all of the Frame
/// when it has neither, in the System its `unit` implies and in that unit.
///
/// The Region is made in a copy of `frm` with that System and unit, and is
/// then mapped into the System and Unit `frm` has set; `frm` takes each it
/// does not have.
/// The Title of `frm`, if set, is kept on both.
///
/// # Errors
///
/// [`ErrorCode::Badin`] for a missing `unit` and for one that is not
/// spectral, and the errors of the values and of making the Region.
// C: xmlchan.c `SpectralIntervalReader` (:10233-10387). C reads the Frame
// through an `AstFrame` pointer; it is the spectral component of an
// AstroCoordSystem, so a SpecFrame here.
pub(crate) fn spectral_interval_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &mut SpecFrame,
) -> AstResult<DynRegion> {
    let scan = scan_ivoa_element(chan, elem, &["LoLimit", "HiLimit"], &[0, 0], &[1, 1])?;
    let lolimit = if scan.count(0) > 0 {
        elem_value_d(chan, scan.el[0][0], 0.0)?
    } else {
        BAD_VALUE
    };
    let hilimit = if scan.count(1) > 0 {
        elem_value_d(chan, scan.el[1][0], 0.0)?
    } else {
        BAD_VALUE
    };
    let unit = unit_attribute(chan, elem)?;
    let sys = spec_sys(chan, elem, unit)?;

    let mut cfrm = frm.clone();
    let title = if Frame::test_title(frm) {
        Some(Frame::title(frm)?)
    } else {
        None
    };
    cfrm.set_system(sys)?;
    Frame::set_unit(&mut cfrm, 1, unit)?;
    if let Some(title) = &title {
        Frame::set_title(&mut cfrm, title)?;
    }
    let mut new = interval_or_everywhere(Box::new(cfrm), &[lolimit], &[hilimit])?;

    if frm.test_system() {
        let fsys = frm.system();
        if fsys != sys {
            new.remap_frame(&|f| spec_frame_of(f)?.set_system(fsys))?;
        }
    } else {
        frm.set_system(sys)?;
    }
    adopt_units(frm, new.as_mut(), unit, 1)?;
    if let Some(title) = &title {
        new.remap_frame(&|f| f.set_title(title))?;
        Frame::set_title(frm, title)?;
    }
    fill_and_lims(chan, elem, new.as_mut())?;
    Ok(new)
}

/// The Region a `RedshiftInterval` element gives on the redshift SpecFrame
/// `frm`: an Interval from its `LoLimit` to its `HiLimit`, or all of the
/// Frame when it has neither, in the units its `unit` and `vel_time_unit`
/// attributes give.
///
/// `frm` takes the System those attributes imply if it has none (radio
/// velocity with both, redshift otherwise).
/// The Region is made in a copy of `frm` with those units, and is mapped
/// into the Unit `frm` has set; `frm` takes the units if it has none.
///
/// # Errors
///
/// [`ErrorCode::Badin`] for a `unit` without a `vel_time_unit` or the other
/// way round, and the errors of the values and of making the Region.
// C: xmlchan.c `RedshiftIntervalReader` (:8256-8393). When `frm` has a
// System and the units are a velocity, C assigns the velocity System of
// `frm` to `sys`, which nothing then reads; that has no effect and is not
// done here. Without units C passes a NULL unit, which is "" here (see
// docs/issues/c-library-quirks.md for both).
pub(crate) fn redshift_interval_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    frm: &mut SpecFrame,
) -> AstResult<DynRegion> {
    let scan = scan_ivoa_element(chan, elem, &["LoLimit", "HiLimit"], &[0, 0], &[1, 1])?;
    let lolimit = if scan.count(0) > 0 {
        elem_value_d(chan, scan.el[0][0], 0.0)?
    } else {
        BAD_VALUE
    };
    let hilimit = if scan.count(1) > 0 {
        elem_value_d(chan, scan.el[1][0], 0.0)?
    } else {
        BAD_VALUE
    };
    let (sys, unit) = redshift_sys(chan, elem, true)?;
    let unit = unit.unwrap_or_default();
    if !frm.test_system() {
        frm.set_system(sys)?;
    }
    let mut cfrm = frm.clone();
    Frame::set_unit(&mut cfrm, 1, &unit)?;
    let mut new = interval_or_everywhere(Box::new(cfrm), &[lolimit], &[hilimit])?;
    adopt_units(frm, new.as_mut(), &unit, 1)?;
    fill_and_lims(chan, elem, new.as_mut())?;
    Ok(new)
}

// The captured values are written as the .native files give them, with 17
// significant digits, so each can be found there, a value of pi / 2 among
// them.
#[cfg(test)]
#[allow(clippy::excessive_precision, clippy::approx_constant)]
mod tests {
    use super::super::frames::{
        redshift_frame_reader, space_frame_reader, spectral_frame_reader, time_frame_reader,
    };
    use super::super::tests::{element, fixture};
    use super::*;
    use crate::frames::axis_format::sprintf_double;
    use crate::frames::{BasicFrameBuilder, SpecSystem, TimeSystem};
    use crate::regions::{Circle, CmpRegion, Ellipse, Interval, NullRegion, Polygon};
    use crate::test_inputs::corpus_value_eq;

    /// `content` inside a wrapper declaring the STC-X 1.20 namespace, so
    /// that its elements are in it.
    fn in_stc(content: &str) -> String {
        format!("<w xmlns=\"http://www.ivoa.net/xml/STC/stc-v1.20.xsd\">{content}</w>")
    }

    /// The defining points of `region`, each as a vector of its axis values.
    fn points(region: &dyn Region) -> Vec<Vec<f64>> {
        let ps = region.base_points().expect("points");
        (0..ps.npoint()).map(|i| ps.point(i).to_vec()).collect()
    }

    /// A 2-D Frame with no units set.
    fn plain_frame(naxes: usize) -> DynFrame {
        Box::new(BasicFrameBuilder::new(naxes).build().unwrap())
    }

    const BAD: f64 = BAD_VALUE;

    // teststc-eg1.native, the TimeFrame: System "MJD" at line 62, TmOrg
    // 51382.666666666664 at line 69, Epoch 1999.556924480934 at line 61;
    // the Interval's time axis is 0 from that origin with no upper limit
    // (X3 = 0 at line 113, no X7).
    #[test]
    fn eg1_time_interval_bounds() {
        let doc = fixture("teststc-eg1.xml");
        let mut chan = XmlChan::new();
        let mut frm = time_frame_reader(&mut chan, &element(&doc, "TimeFrame")).unwrap();
        let elem = element(&doc, "TimeInterval");
        let region = time_interval_reader(&mut chan, &elem, &mut frm).expect("TimeInterval");
        assert!((*region).as_any().is::<Interval>());
        assert_eq!(points(region.as_ref()), [[0.0], [BAD]]);
        assert_eq!(frm.system(), TimeSystem::Mjd);
        assert_eq!(frm.time_origin(), 51382.666666666664);
        assert_eq!(
            sprintf_double("%.16g", crate::pal::epj(Frame::epoch_mjd(&frm))),
            "1999.556924480934"
        );
        assert!(chan.base.warnings.is_empty());
    }

    // teststc-eg1.native: the SpecFrame takes System "ENER" (line 76) and
    // Unit "keV" (line 79), and the Interval's spectral axis runs from 0.12
    // (X4, line 114) to 10 (X8, line 115).
    #[test]
    fn eg1_spectral_interval_bounds() {
        let doc = fixture("teststc-eg1.xml");
        let mut chan = XmlChan::new();
        let mut frm = spectral_frame_reader(&mut chan, &element(&doc, "SpectralFrame")).unwrap();
        let elem = element(&doc, "SpectralInterval");
        let region =
            spectral_interval_reader(&mut chan, &elem, &mut frm).expect("SpectralInterval");
        assert!((*region).as_any().is::<Interval>());
        assert_eq!(points(region.as_ref()), [[0.12], [10.0]]);
        assert_eq!(frm.system(), SpecSystem::Energy);
        assert_eq!(Frame::unit(&frm, 1).unwrap(), "keV");
        assert_eq!(Frame::unit(region.as_ref(), 1).unwrap(), "keV");
        assert!(chan.base.warnings.is_empty());
    }

    // jniast-m81kpno.native: C simplifies the Interval to a Box whose corner
    // is the upper limits, 2.6108067866647069 and 1.2097800324747003
    // (lines 162-163), and whose centre, the midpoint of the limits, is
    // 2.5985894819007465 and 1.2054167093447146 (lines 160-161).
    #[test]
    fn m81_position_interval_and_coord2vec_interval() {
        let doc = fixture("jniast-m81kpno.xml");
        let mut chan = XmlChan::new();
        let mut frm = space_frame_reader(&mut chan, &element(&doc, "SpaceFrame")).unwrap();
        // The SpaceFrame's own warning (of the height it ignores) is not
        // the reader's.
        let warned = chan.base.warnings.len();
        let elem = element(&doc, "PositionInterval");
        let region =
            position_interval_reader(&mut chan, &elem, &mut frm).expect("PositionInterval");
        assert!((*region).as_any().is::<Interval>());
        let p = points(region.as_ref());
        assert_eq!(p[1], [2.6108067866647069, 1.2097800324747003]);
        assert_eq!(
            [0.5 * (p[0][0] + p[1][0]), 0.5 * (p[0][1] + p[1][1])],
            [2.5985894819007465, 1.2054167093447146]
        );
        assert_eq!(chan.base.warnings.len(), warned);
    }

    // teststc-eg2.native: the redshift SpecFrame is System "VOPT" (line 99)
    // with Unit "km/s" (line 102), and the Interval's redshift axis has no
    // lower limit (no X5) and the upper limit 10000 (X10, line 145).
    #[test]
    fn eg2_redshift_interval() {
        let doc = fixture("teststc-eg2.xml");
        let mut chan = XmlChan::new();
        let mut frm = redshift_frame_reader(&mut chan, &element(&doc, "RedshiftFrame")).unwrap();
        let elem = element(&doc, "RedshiftInterval");
        let region =
            redshift_interval_reader(&mut chan, &elem, &mut frm).expect("RedshiftInterval");
        assert!((*region).as_any().is::<Interval>());
        assert_eq!(points(region.as_ref()), [[BAD], [10000.0]]);
        assert_eq!(frm.system(), SpecSystem::Voptical);
        assert_eq!(Frame::unit(&frm, 1).unwrap(), "km/s");
        assert!(chan.base.warnings.is_empty());
    }

    // teststc-eg4.native: the Circle's centre is 2.5987952562195566,
    // 1.2060225131280815 and its point on the circumference
    // 2.6965053717930951, 1.2049976384016876 (lines 153-156).
    #[test]
    fn a_circle_from_the_row_that_holds_one() {
        let doc = fixture("teststc-eg4.xml");
        let mut chan = XmlChan::new();
        let mut frm = space_frame_reader(&mut chan, &element(&doc, "SpaceFrame")).unwrap();
        let elem = element(&doc, "Region");
        let region = stc_region_reader(&mut chan, &elem, &mut frm).expect("Circle");
        assert!((*region).as_any().is::<Circle>());
        // The point on the circumference comes from spherical trigonometry,
        // so it is held to the captured dump within libm rounding.
        let want = [
            [2.5987952562195566, 1.2060225131280815],
            [2.6965053717930951, 1.2049976384016876],
        ];
        let got = points(region.as_ref());
        assert!(
            got.len() == want.len()
                && got.iter().zip(&want).all(|(g, w)| {
                    g.len() == w.len() && g.iter().zip(w).all(|(a, b)| corpus_value_eq(*a, *b))
                }),
            "{got:?}"
        );
        assert!(chan.base.warnings.is_empty());
    }

    // teststc-eg7.xml's Circle has unit="deg deg", which the unit mapper
    // reads whole, as deg^2, and maps to rad through
    // `rad = sqrt(0.00030461741978670857 * deg^2)`. The values are those
    // of C's `astUnitMapper("deg deg", "rad")` applied out of place: 90 ->
    // 0.16557647109660167 and 2 -> 0.024682682989768698. C applies it in
    // place, where its MathMap gives 0.00030461741978670857 for every
    // input, which the port does not mirror (docs/issues/c-library-quirks.md).
    #[test]
    fn a_deg_deg_circle_takes_the_out_of_place_unit_mapping() {
        let doc = fixture("teststc-eg7.xml");
        let mut chan = XmlChan::new();
        let mut frm = space_frame_reader(&mut chan, &element(&doc, "SpaceFrame")).unwrap();
        let elem = element(&doc, "Region");
        let region = stc_region_reader(&mut chan, &elem, &mut frm).expect("Circle");
        let circle = (*region)
            .as_any()
            .downcast_ref::<Circle>()
            .expect("a Circle");
        let (centre, radius, _) = circle.circle_pars().unwrap();
        assert_eq!(centre, [0.0, 0.16557647109660167]);
        assert!(
            (radius - 0.024682682989768698).abs() < 1e-15,
            "radius {radius}"
        );
    }

    // The CoordScalarInterval elements of teststc-eg5.xml (lines 98-101)
    // are inside a PixelSpace, which no reader reads, so the values are
    // derived from the C code, not captured: an Interval from the LoLimit
    // to the HiLimit, in a copy of the Frame with the unit given, which the
    // Frame takes as it has none.
    #[test]
    fn a_coord_scalar_interval_from_eg5() {
        let doc = fixture("teststc-eg5.xml");
        let mut chan = XmlChan::new();
        let mut frm = plain_frame(1);
        let elem = element(&doc, "CoordScalarInterval");
        let region = coord_scalar_interval_reader(&mut chan, &elem, "pixel", frm.as_mut())
            .expect("CoordScalarInterval");
        assert!((*region).as_any().is::<Interval>());
        assert_eq!(region.naxes(), 1);
        assert_eq!(points(region.as_ref()), [[1.0], [1024.0]]);
        assert_eq!(frm.unit(1).unwrap(), "pixel");
        assert_eq!(region.unit(1).unwrap(), "pixel");
    }

    // teststc-eg10.native: the Box of teststc-eg10.xml (lines 12-15), of
    // centre 143 42 and size 1 1 degrees, is a Polygon in the SkyFrame
    // (line 46) with the vertices, in radians, 2.4870941840919194
    // 0.72431163957764677, 2.4870941840919194 0.74176493209759009,
    // 2.5045474766118629 0.74176493209759009 and 2.5045474766118629
    // 0.72431163957764677 (lines 67-74).
    #[test]
    fn eg10_box_center_and_size() {
        let doc = fixture("teststc-eg10.xml");
        let mut chan = XmlChan::new();
        let mut frm = space_frame_reader(&mut chan, &element(&doc, "SpaceFrame")).unwrap();
        let elem = element(&doc, "Box");
        let region = region_reader(&mut chan, &elem, &mut frm).expect("Box");
        assert!((*region).as_any().is::<Polygon>());
        assert_eq!(
            points(region.as_ref()),
            [
                [2.4870941840919194, 0.72431163957764677],
                [2.4870941840919194, 0.74176493209759009],
                [2.5045474766118629, 0.74176493209759009],
                [2.5045474766118629, 0.72431163957764677]
            ]
        );
        // Outside a SkyFrame the vertices go round the other way, and stay
        // in the units given (derived from the C code, not captured).
        let mut frm = plain_frame(2);
        let region = box_reader(&mut chan, &elem, frm.as_mut()).expect("Box");
        assert_eq!(
            points(region.as_ref()),
            [[143.5, 41.5], [143.5, 42.5], [142.5, 42.5], [142.5, 41.5]]
        );
        assert_eq!(frm.unit(1).unwrap(), "deg");
        assert_eq!(frm.unit(2).unwrap(), "deg");
        assert!(chan.base.warnings.is_empty());
    }

    // teststc-eg2.native: the Polygon of teststc-eg2.xml (lines 89-104), of
    // four vertices whose second and fourth have a SmallCircle, so that its
    // edges keep the longitude and latitude constant in turn, is a Box,
    // which C simplifies into the Interval of the Region (line 112) whose
    // sky axes run from 1.5707963267948966 0.34906585039886595 (X1 and X2,
    // lines 137-138) to 4.7123889803846897 1.2217304763960306 (X6 and X7,
    // lines 141-142): 90 to 270 degrees and 20 to 70 degrees.
    #[test]
    fn a_polygon_from_the_row_that_holds_one() {
        let doc = fixture("teststc-eg2.xml");
        let mut chan = XmlChan::new();
        let mut frm = space_frame_reader(&mut chan, &element(&doc, "SpaceFrame")).unwrap();
        let warned = chan.base.warnings.len();
        let elem = element(&doc, "Polygon");
        let region = region_reader(&mut chan, &elem, &mut frm).expect("Polygon");
        assert!((*region).as_any().is::<crate::regions::BoxRegion>());
        let (lbnd, ubnd) = region.get_region_bounds().unwrap();
        assert_eq!(lbnd, [1.5707963267948966, 0.34906585039886595]);
        assert_eq!(ubnd, [4.7123889803846897, 1.2217304763960306]);
        assert_eq!(chan.base.warnings.len(), warned);
    }

    // Derived from the C code, not captured: a Vertex gives its Position
    // and the count of its SmallCircle, and a Pole in the SmallCircle is
    // warned of on the SmallCircle, as AST does not support poles.
    #[test]
    fn ungated_vertex_pole_warns() {
        let text = in_stc(
            "<Vertex><Position>1 2</Position><SmallCircle><Pole>0 0 1</Pole></SmallCircle>\
             </Vertex>",
        );
        let elem = element(&text, "Vertex");
        let mut chan = XmlChan::new();
        assert_eq!(vertex_reader(&mut chan, &elem).unwrap(), (1, 1.0, 2.0));
        assert_eq!(
            chan.base.warnings,
            [
                "astRead(XmlChan): Warning whilst reading a SmallCircle element: contains a \
                 <Pole> tag (poles are not supported by AST)"
            ]
        );
    }

    // Derived from the C code, not captured: outside a SkyFrame, three
    // vertices make a Polygon through them in a copy of the Frame with the
    // units given, which the Frame takes as it has none, and four vertices
    // on edges of constant axis value make a Box.
    #[test]
    fn ungated_polygon_and_box_outside_a_sky_frame() {
        let text = in_stc(
            "<Polygon unit=\"m\"><Vertex><Position>0 0</Position></Vertex>\
             <Vertex><Position>1 0</Position></Vertex><Vertex><Position>0 1</Position>\
             </Vertex></Polygon>",
        );
        let elem = element(&text, "Polygon");
        let mut chan = XmlChan::new();
        let mut frm = plain_frame(2);
        let region = region_reader(&mut chan, &elem, frm.as_mut()).expect("Polygon");
        assert!((*region).as_any().is::<Polygon>());
        assert_eq!(
            points(region.as_ref()),
            [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]
        );
        assert_eq!(region.unit(1).unwrap(), "m");
        assert_eq!(frm.unit(2).unwrap(), "m");
        let text = in_stc(
            "<Polygon unit=\"m\"><Vertex><Position>0 0</Position></Vertex>\
             <Vertex><Position>2 0</Position></Vertex><Vertex><Position>2 1</Position>\
             </Vertex><Vertex><Position>0 1</Position></Vertex></Polygon>",
        );
        let elem = element(&text, "Polygon");
        let region = polygon_reader(&mut chan, &elem, frm.as_mut()).expect("Box");
        assert!((*region).as_any().is::<crate::regions::BoxRegion>());
        let (lbnd, ubnd) = region.get_region_bounds().unwrap();
        assert_eq!((lbnd, ubnd), (vec![0.0, 0.0], vec![2.0, 1.0]));
        assert!(chan.base.warnings.is_empty());
    }

    // Derived from the C code, not captured: the radii and centre in the
    // units given, and a position angle of 30 degrees from the first axis
    // (the default reference X) is 60 degrees from the second.
    #[test]
    fn ungated_ellipse() {
        let text = in_stc(
            "<Ellipse unit=\"m\" fill_factor=\"0.5\"><Center>1 2</Center><Radius>4</Radius>\
             <MinorRadius>3</MinorRadius><PosAngle>30</PosAngle></Ellipse>",
        );
        let elem = element(&text, "Ellipse");
        let mut chan = XmlChan::new();
        let mut frm = plain_frame(2);
        let region = region_reader(&mut chan, &elem, frm.as_mut()).expect("Ellipse");
        let ellipse = (*region)
            .as_any()
            .downcast_ref::<Ellipse>()
            .expect("Ellipse");
        let pars = ellipse.ellipse_pars().unwrap();
        assert_eq!(pars.centre, [1.0, 2.0]);
        assert!((pars.a - 4.0).abs() < 1e-12 && (pars.b - 3.0).abs() < 1e-12);
        let expected = std::f64::consts::FRAC_PI_2 - 30.0 * 0.017_453_292_519_943_295;
        assert!((pars.angle - expected).abs() < 1e-12);
        assert_eq!(region.fill_factor(), 0.5);
        assert_eq!(frm.unit(1).unwrap(), "m");
    }

    // teststc-eg1.native: the AllSky of teststc-eg1.xml (line 64) leaves the
    // sky axes of the Interval of the Region (line 89) without limits (no X1,
    // X2, X5 or X6 among the points of lines 111-115), so it is everywhere
    // in the SkyFrame, and gives it the fill factor 0.02 (line 107).
    #[test]
    fn an_all_sky_from_the_row_that_holds_one() {
        let doc = fixture("teststc-eg1.xml");
        let mut chan = XmlChan::new();
        let mut frm = space_frame_reader(&mut chan, &element(&doc, "SpaceFrame")).unwrap();
        let elem = element(&doc, "AllSky");
        let region = region_reader(&mut chan, &elem, &mut frm).expect("AllSky");
        assert!((*region).as_any().is::<NullRegion>());
        assert!(region.is_negated());
        assert_eq!(region.fill_factor(), 0.02);
        assert!(region.point_in_region(&[1.0, 0.5]).unwrap());
    }

    // Derived from the C code, not captured: a Sphere is a Circle in a
    // 3-D Frame, its radius converted from the radius_unit to the unit of
    // the centre; in a Frame without 3 axes it is an internal error.
    #[test]
    fn ungated_sphere() {
        let text = in_stc(
            "<Sphere unit=\"m\" radius_unit=\"km\"><Center>1 2 3</Center>\
             <Radius>0.5</Radius></Sphere>",
        );
        let elem = element(&text, "Sphere");
        let mut chan = XmlChan::new();
        let mut frm = plain_frame(3);
        let region = sphere_reader(&mut chan, &elem, frm.as_mut()).expect("Sphere");
        let circle = (*region).as_any().downcast_ref::<Circle>().expect("Circle");
        assert_eq!(circle.naxes(), 3);
        let (centre, radius, _) = circle.circle_pars().unwrap();
        assert_eq!(centre, [1.0, 2.0, 3.0]);
        assert!((radius - 500.0).abs() < 1e-9);
        assert_eq!(frm.unit(3).unwrap(), "m");
        let err = sphere_reader(&mut chan, &elem, plain_frame(2).as_mut()).expect_err("2-D");
        assert_eq!(err.code(), ErrorCode::Inter);
        assert_eq!(
            err.message(),
            "SphereReader(XmlChan): Supplied Frame does not have 3 axes (internal AST \
             programming error )."
        );
    }

    // Derived from the C code, not captured: the Constraint's vector is the
    // north pole and its offset the cosine of the radius, so the Circle is
    // centred on the pole with a radius of 60 degrees; the unit is warned
    // of.
    #[test]
    fn ungated_convex_with_one_constraint() {
        let doc = fixture("teststc-eg1.xml");
        let mut chan = XmlChan::new();
        let mut frm = space_frame_reader(&mut chan, &element(&doc, "SpaceFrame")).unwrap();
        let text = in_stc(
            "<Convex unit=\"deg\"><Constraint><Vector>0 0 1</Vector><Offset>0.5</Offset>\
             </Constraint></Convex>",
        );
        let elem = element(&text, "Convex");
        let region = region_reader(&mut chan, &elem, &mut frm).expect("Convex");
        let circle = (*region).as_any().downcast_ref::<Circle>().expect("Circle");
        let (centre, radius, _) = circle.circle_pars().unwrap();
        assert_eq!(centre, [0.0, std::f64::consts::FRAC_PI_2]);
        assert!((radius - crate::math::acos(0.5)).abs() < 1e-12);
        assert_eq!(
            chan.base.warnings,
            [
                "astRead(XmlChan): Warning whilst reading a Convex element: contains \
                 unnecessary unit attribute"
            ]
        );
    }

    // Derived from the C code, not captured: Union and Intersection nest
    // their members from the left in OR and AND CmpRegions, and Negation
    // negates its one member.
    #[test]
    fn ungated_union_intersection_negation_nest() {
        let circle = |x: f64| {
            format!("<Circle unit=\"m\"><Center>{x} 0</Center><Radius>1</Radius></Circle>")
        };
        let text = in_stc(&format!(
            "<Union><Intersection>{}{}</Intersection><Negation>{}</Negation>{}</Union>",
            circle(0.0),
            circle(1.0),
            circle(5.0),
            circle(9.0)
        ));
        let elem = element(&text, "Union");
        let mut chan = XmlChan::new();
        let mut frm = plain_frame(2);
        let region = region_reader(&mut chan, &elem, frm.as_mut()).expect("Union");
        let outer = (*region)
            .as_any()
            .downcast_ref::<CmpRegion>()
            .expect("CmpRegion");
        assert_eq!(outer.operator(), CmpOperator::Or);
        assert!(outer.region2().as_any().is::<Circle>());
        let inner = outer
            .region1()
            .as_any()
            .downcast_ref::<CmpRegion>()
            .expect("CmpRegion");
        assert_eq!(inner.operator(), CmpOperator::Or);
        let intersection = inner
            .region1()
            .as_any()
            .downcast_ref::<CmpRegion>()
            .expect("CmpRegion");
        assert_eq!(intersection.operator(), CmpOperator::And);
        assert!(inner.region2().is_negated());
        assert!(region.point_in_region(&[0.5, 0.0]).unwrap());
        assert!(region.point_in_region(&[3.0, 0.0]).unwrap());
        assert!(!region.point_in_region(&[5.0, 0.0]).unwrap());
        // An Intersection needs two members.
        let text = in_stc(&format!("<Intersection>{}</Intersection>", circle(0.0)));
        let elem = element(&text, "Intersection");
        let err = region_reader(&mut chan, &elem, frm.as_mut()).expect_err("one member");
        assert_eq!(
            err.message(),
            "astRead(XmlChan): Failed to read <Intersection> element: contains 1 \
             <Intersection|Union|Negation|AllSky|Circle|Ellipse|Polygon|Convex|Box> element \
             but at least 2 are needed"
        );
    }

    // Derived from the C code, not captured: the limits on three axes, a
    // missing limit left bad, and only the first axis given the unit, in
    // the copy of the Frame and in the Frame, as C sets it.
    #[test]
    fn ungated_coord3vec_interval() {
        let text = in_stc(
            "<PositionInterval unit=\"m\"><Coord3VecInterval><LoLimit3Vec>1 2 3</LoLimit3Vec>\
             </Coord3VecInterval></PositionInterval>",
        );
        let elem = element(&text, "PositionInterval");
        let mut chan = XmlChan::new();
        let mut frm = plain_frame(3);
        let region = position_interval_reader(&mut chan, &elem, frm.as_mut()).expect("3-D");
        assert!((*region).as_any().is::<Interval>());
        assert_eq!(points(region.as_ref()), [[1.0, 2.0, 3.0], [BAD, BAD, BAD]]);
        assert_eq!(frm.unit(1).unwrap(), "m");
        assert!(!frm.test_unit(2).unwrap());
        assert_eq!(region.unit(1).unwrap(), "m");
        assert!(!region.test_unit(3).unwrap());
    }
}
