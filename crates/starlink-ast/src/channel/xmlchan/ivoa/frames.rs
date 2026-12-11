// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The readers of the STC-X coordinate system: the `AstroCoordSystem`
//! element and the `TimeFrame`, `SpaceFrame`, `SpectralFrame` and
//! `RedshiftFrame` elements inside it, each made into the Frame that
//! describes it, and the spectral and redshift systems the coordinate
//! readers find from units.
//!
//! An `AstroCoordSystem` of one sub-frame element is that sub-frame's
//! Frame; of more, it is a CmpFrame of them in the order SpaceFrame,
//! TimeFrame, SpectralFrame, RedshiftFrame.

// C: xmlchan.c `AstroCoordSystemReader` (:1769-1922), `TimeFrameReader`
// (:11107-11199), `SpaceFrameReader` (:9498-9700), `SpectralFrameReader`
// (:10122-10232), `RedshiftFrameReader` (:8101-8255), `TimeScaleReader`
// (:11634-11727), `SpecSys` (:9701-9800) and `RedshiftSys` (:8701-8806).
//
// C makes each Frame with `astTimeFrame( "unit=d" )`, `astSkyFrame(
// "system=%s" )`, `astSpecFrame( "StdOfRest=%s" )` and `astSpecFrame(
// "Domain=REDSHIFT,System=%s,StdOfRest=%s" )`; the readers call the
// constructor and typed setters those settings name, in the same order, a
// constructor without a System setting being the one that leaves the
// System unset.
//
// `SpaceFrameReader`, `SpectralFrameReader` and `RedshiftFrameReader` set
// the Title from a `<Name>` element without testing that it holds
// character data, which in C passes NULL to `astSetTitle` and crashes in
// its `strlen`; these readers leave the Title unset instead (see
// docs/issues/c-library-quirks.md). `TimeFrameReader` tests it.

use super::super::XmlChan;
use super::super::tree::XmlElement;
use super::{Severity, c_buffer, find_element, scan_ivoa_element};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::frames::date_time::read_date_time_checked;
use crate::frames::{
    CmpFrame, DynFrame, Frame, SkyFrame, SkySystem, SpecFrame, SpecSystem, StdOfRest, TimeFrame,
    TimeScale,
};
use crate::serial::AnyObject;
use crate::units::unit_mapper;

/// The Frame an `AstroCoordSystem` element describes: the Frame of its one
/// `SpaceFrame`, `TimeFrame`, `SpectralFrame` or `RedshiftFrame`, or a
/// CmpFrame of those it holds, in that order, nested from the left, with
/// the Ident of the element's `ID` attribute.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], when the element
/// holds none of the four, and the errors of the sub-frame readers.
// C: xmlchan.c `AstroCoordSystemReader` (:1769-1922). C shuffles the
// Frames it read to the front of a four-element array and joins two,
// three or four of them as CmpFrame( CmpFrame( CmpFrame( c0, c1 ), c2 ),
// c3 ), which the fold over the Frames read gives.
pub(crate) fn astro_coord_system_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
) -> AstResult<DynFrame> {
    let names = ["SpaceFrame", "TimeFrame", "SpectralFrame", "RedshiftFrame"];
    let scan = scan_ivoa_element(chan, elem, &names, &[0, 0, 0, 0], &[1, 1, 1, 1])?;
    let mut comp: Vec<DynFrame> = Vec::with_capacity(4);
    if scan.count(0) > 0 {
        comp.push(Box::new(space_frame_reader(chan, scan.el[0][0])?));
    }
    if scan.count(1) > 0 {
        comp.push(Box::new(time_frame_reader(chan, scan.el[1][0])?));
    }
    if scan.count(2) > 0 {
        comp.push(Box::new(spectral_frame_reader(chan, scan.el[2][0])?));
    }
    if scan.count(3) > 0 {
        comp.push(Box::new(redshift_frame_reader(chan, scan.el[3][0])?));
    }
    let mut comp = comp.into_iter();
    let Some(mut new) = comp.next() else {
        chan.report(
            elem,
            Severity::Failure,
            "contains no usable coordinate axes",
        )?;
        unreachable!("a reported failure is an error");
    };
    for frame in comp {
        new = Box::new(CmpFrame::new(new, frame)?);
    }
    if let Some(id) = elem.attribute("ID") {
        new.set_ident(id)?;
    }
    Ok(new)
}

/// [`astro_coord_system_reader`] for the reader table: its Frame as an
/// Object.
///
/// # Errors
///
/// The errors of [`astro_coord_system_reader`].
pub(super) fn astro_coord_system_object(
    chan: &mut XmlChan,
    elem: &XmlElement,
) -> AstResult<AnyObject> {
    let frame = astro_coord_system_reader(chan, elem)?;
    let any = frame.as_any();
    if let Some(f) = any.downcast_ref::<CmpFrame>() {
        Ok(AnyObject::CmpFrame(f.clone()))
    } else if let Some(f) = any.downcast_ref::<SkyFrame>() {
        Ok(AnyObject::SkyFrame(f.clone()))
    } else if let Some(f) = any.downcast_ref::<TimeFrame>() {
        Ok(AnyObject::TimeFrame(f.clone()))
    } else if let Some(f) = any.downcast_ref::<SpecFrame>() {
        Ok(AnyObject::SpecFrame(f.clone()))
    } else {
        unreachable!("an AstroCoordSystem is a CmpFrame, SkyFrame, TimeFrame or SpecFrame")
    }
}

/// The TimeFrame a `TimeFrame` element describes: its Unit days, its
/// TimeScale that of the `TimeScale` (or `Timescale`) element, and its
/// Title the text of any `Name` element.
///
/// The System and the other attributes are left unset for the time value
/// readers to set.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], when the element has
/// no time scale, and the errors of [`time_scale_reader`].
// C: xmlchan.c `TimeFrameReader` (:11107-11199).
pub(crate) fn time_frame_reader(chan: &mut XmlChan, elem: &XmlElement) -> AstResult<TimeFrame> {
    let names = ["Name", "TOPOCENTER", "TimeScale|Timescale"];
    let scan = scan_ivoa_element(chan, elem, &names, &[0, 0, 1], &[1, 1, 1])?;
    let mut new = TimeFrame::unset_system();
    Frame::set_unit(&mut new, 1, "d")?;
    new.set_timescale(time_scale_reader(chan, scan.el[2][0])?)?;
    if scan.count(0) > 0
        && let Some(text) = scan.el[0][0].text()
    {
        new.set_title(text);
    }
    Ok(new)
}

/// [`time_frame_reader`] for the reader table: its TimeFrame as an Object.
///
/// # Errors
///
/// The errors of [`time_frame_reader`].
pub(super) fn time_frame_object(chan: &mut XmlChan, elem: &XmlElement) -> AstResult<AnyObject> {
    Ok(AnyObject::TimeFrame(time_frame_reader(chan, elem)?))
}

/// The time scale a `TimeScale` element names.
///
/// `TT` and `TDT` are TT, `TAI` and `IAT` are TAI, and `LST` is LMST;
/// `TDB`, `TCG`, `TCB` and `UTC` are themselves; `ET` is TT, with a
/// warning.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], for any other name,
/// and [`ErrorCode::Attin`] when the element does not hold character data.
// C: xmlchan.c `TimeScaleReader` (:11634-11727). The failure message is
// formatted into an 80-byte buffer. For an element without character data
// C returns AST__BADTS without an error, and each of its two callers
// (`TimeFrameReader` :11180 and `AstronTimeReader` :2017) passes it at
// once to `astSetTimeScale` on a TimeFrame, which reports AST__ATTIN (C
// timeframe.c `SetTimeScale`, :4934-4937); that error is given here.
pub(crate) fn time_scale_reader(chan: &mut XmlChan, elem: &XmlElement) -> AstResult<TimeScale> {
    let Some(tstxt) = elem.text() else {
        return Err(AstError::new(
            ErrorCode::Attin,
            "astSetTimeScale(TimeFrame): Bad value (0) given for TimeScale attribute.",
        ));
    };
    let result = match tstxt {
        "TT" => TimeScale::Tt,
        "TDT" => TimeScale::Tt,
        "ET" => {
            chan.report(elem, Severity::Warning, "TT will be used in place of ET")?;
            TimeScale::Tt
        }
        "TDB" => TimeScale::Tdb,
        "TCG" => TimeScale::Tcg,
        "TCB" => TimeScale::Tcb,
        "TAI" => TimeScale::Tai,
        "IAT" => TimeScale::Tai,
        "UTC" => TimeScale::Utc,
        "LST" => TimeScale::Lmst,
        _ => {
            let buff = c_buffer(format!("contains unsupported timescale {tstxt}"), 80);
            chan.report(elem, Severity::Failure, &buff)?;
            unreachable!("a reported failure is an error");
        }
    };
    Ok(result)
}

/// The SkyFrame a `SpaceFrame` element describes.
///
/// The element names the system by an `ICRS`, `GALACTIC_II`,
/// `SUPER_GALACTIC`, `HEE`, `FK4`, `FK5`, `ECLIPTIC`, `GEO_C` or `GEO_D`
/// element, and must hold a `TOPOCENTER` element and a `SPHERICAL`
/// element of two axes without velocity; its `Name` element is the Title.
/// An FK4, FK5 or ecliptic system takes its Equinox from an `Equinox`
/// element inside the system's element, or, warning that there is none,
/// keeps the default.
/// A geocentric or geodetic system is a SkyFrame of unknown System with
/// the Domain `GEO_C` or `GEO_D` and longitude and latitude Labels; for
/// these a third, height, axis is ignored with a warning, and so is any
/// reference spheroid of the geodetic system.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], for coordinates that
/// are not spherical, have three axes or have velocities, and
/// [`ErrorCode::Attin`] for an Equinox that is not a date.
// C: xmlchan.c `SpaceFrameReader` (:9498-9700). C sets the Equinox with
// `astSetC( new, "Equinox", eq )`, which skyframe.c `SetAttrib`
// (:9087-9102) reads with `astReadDateTime`.
pub(crate) fn space_frame_reader(chan: &mut XmlChan, elem: &XmlElement) -> AstResult<SkyFrame> {
    let names = [
        "ICRS|GALACTIC_II|SUPER_GALACTIC|HEE|FK4|FK5|ECLIPTIC|GEO_C|GEO_D",
        "TOPOCENTER",
        "Name",
        "SPHERICAL|CARTESIAN|UNITSPHERE|POLAR",
    ];
    let scan = scan_ivoa_element(chan, elem, &names, &[1, 1, 0, 1], &[1, 1, 1, 1])?;
    let sys_elem = scan.el[0][0];
    let axes_elem = scan.el[3][0];
    let name = sys_elem.name.as_str();
    let mut dom = None;
    let mut ignore_h = false;
    let isgeod = name == "GEO_D";
    let isgeoc = name == "GEO_C";
    if isgeod || isgeoc {
        if super::attr_value_i(chan, axes_elem, "coord_naxes", 2)? != 2 {
            chan.report(
                elem,
                Severity::Warning,
                "contains 3D spherical spatial coords (unsupported by AST - height \
                 information will be ignored)",
            )?;
            ignore_h = true;
        }
        if isgeod && !sys_elem.attrs.is_empty() {
            chan.report(
                elem,
                Severity::Warning,
                "contains reference spheroid (unsupported by AST - default values \
                 will be used)",
            )?;
        }
    }
    let (sys, need_eq) = if axes_elem.name != "SPHERICAL" {
        chan.report(
            elem,
            Severity::Failure,
            "contains non-spherical spatial coords (currently unsupported by AST)",
        )?;
        unreachable!("a reported failure is an error");
    } else if !ignore_h && super::attr_value_i(chan, axes_elem, "coord_naxes", 2)? != 2 {
        chan.report(
            elem,
            Severity::Failure,
            "contains 3D spherical spatial coords (currently unsupported by AST)",
        )?;
        unreachable!("a reported failure is an error");
    } else if super::attr_value_b(chan, axes_elem, "coord_vel", false)? {
        chan.report(elem, Severity::Failure, "contains velocity coords")?;
        unreachable!("a reported failure is an error");
    } else if name == "GALACTIC_II" {
        (SkySystem::Galactic, false)
    } else if name == "SUPER_GALACTIC" {
        (SkySystem::Supergalactic, false)
    } else if name == "HEE" {
        (SkySystem::Helioecliptic, false)
    } else if name == "FK4" {
        (SkySystem::Fk4, true)
    } else if name == "FK5" {
        (SkySystem::Fk5, true)
    } else if name == "ECLIPTIC" {
        (SkySystem::Ecliptic, true)
    } else if isgeoc {
        dom = Some("GEO_C");
        (SkySystem::Unknown, false)
    } else if isgeod {
        dom = Some("GEO_D");
        (SkySystem::Unknown, false)
    } else {
        (SkySystem::Icrs, false)
    };
    let eq = if need_eq {
        match find_element(chan, sys_elem, "Equinox")? {
            Some(el) => {
                let eq = el.text();
                if eq.is_none() {
                    chan.report(
                        sys_elem,
                        Severity::Warning,
                        "contains an <Equinox> element which is not simply character \
                         data. The AST default (B1950 or J2000) will be used",
                    )?;
                }
                eq
            }
            None => {
                chan.report(
                    sys_elem,
                    Severity::Warning,
                    "contains no <Equinox> element. The AST default (B1950 or J2000) \
                     will be used",
                )?;
                None
            }
        }
    } else {
        None
    };
    let mut new = SkyFrame::new(sys);
    if let Some(eq) = eq {
        match read_date_time_checked(eq) {
            Ok(mjd) => new.set_equinox_mjd(mjd),
            Err(first) => {
                return Err(AstError::new(ErrorCode::Attin, first).with_context(format!(
                    "astSetAttrib(SkyFrame): Invalid equinox value \"{eq}\" given for sky \
                     coordinate system."
                )));
            }
        }
    }
    if let Some(dom) = dom {
        new.set_domain(dom);
    }
    if isgeod {
        new.set_label(1, "Geodetic longitude")?;
        new.set_label(2, "Geodetic latitude")?;
    } else if isgeoc {
        new.set_label(1, "Geocentric longitude")?;
        new.set_label(2, "Geocentric latitude")?;
    }
    if scan.count(2) > 0
        && let Some(text) = scan.el[2][0].text()
    {
        new.set_title(text);
    }
    Ok(new)
}

/// [`space_frame_reader`] for the reader table: its SkyFrame as an Object.
///
/// # Errors
///
/// The errors of [`space_frame_reader`].
pub(super) fn space_frame_object(chan: &mut XmlChan, elem: &XmlElement) -> AstResult<AnyObject> {
    Ok(AnyObject::SkyFrame(space_frame_reader(chan, elem)?))
}

/// The spectral system the units `unit` measure: frequency when they
/// convert to `Hz`, else wavelength for `m`, energy for `J` and wave
/// number for `m^-1`, and `None` when they convert to none of them.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], for units that give
/// no system when `report` is set, and the error of reading the units.
// C: xmlchan.c `SpecSys` (:9701-9800). The failure message is formatted
// into a 200-byte buffer; `None` is C's AST__BADSYSTEM.
pub(crate) fn spec_sys(
    chan: &mut XmlChan,
    elem: &XmlElement,
    unit: &str,
    report: bool,
) -> AstResult<Option<SpecSystem>> {
    let mut sys = None;
    if unit_mapper(unit, "Hz")?.is_some() {
        sys = Some(SpecSystem::Freq);
    } else if unit_mapper(unit, "m")?.is_some() {
        sys = Some(SpecSystem::Wavelen);
    } else if unit_mapper(unit, "J")?.is_some() {
        sys = Some(SpecSystem::Energy);
    } else if unit_mapper(unit, "m^-1")?.is_some() {
        sys = Some(SpecSystem::Wavenum);
    } else if report {
        let buff = c_buffer(
            format!("contains unsupported spectral units \"{unit}\""),
            200,
        );
        chan.report(elem, Severity::Failure, &buff)?;
    }
    Ok(sys)
}

/// The standard of rest an STC-X reference position element names, the
/// local group being `local_group` (`LOCAL_GROUP` in a `SpectralFrame`,
/// `LOCAL_GROUP_CENTER` in a `RedshiftFrame`); `None` for any other name.
// C: xmlchan.c:10187-10208 and :8172-8193, the two chains of strcmp.
fn std_of_rest_of(name: &str, local_group: &str) -> Option<StdOfRest> {
    if name == "TOPOCENTER" {
        Some(StdOfRest::Topocentric)
    } else if name == "BARYCENTER" {
        Some(StdOfRest::Barycentric)
    } else if name == "GEOCENTER" {
        Some(StdOfRest::Geocentric)
    } else if name == "LSR" || name == "LSRK" {
        Some(StdOfRest::Lsrk)
    } else if name == "LSRD" {
        Some(StdOfRest::Lsrd)
    } else if name == "GALACTIC_CENTER" {
        Some(StdOfRest::Galactic)
    } else if name == local_group {
        Some(StdOfRest::LocalGroup)
    } else if name == "HELIOCENTER" {
        Some(StdOfRest::Heliocentric)
    } else {
        None
    }
}

/// The SpecFrame a `SpectralFrame` element describes: its StdOfRest that
/// of the reference position element, its Title the text of any `Name`
/// element, and its System left unset for the spectral value readers.
///
/// A `PlanetaryEphem` element inside the reference position is ignored
/// with a warning.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], when the element has
/// no reference position.
// C: xmlchan.c `SpectralFrameReader` (:10122-10232).
pub(crate) fn spectral_frame_reader(chan: &mut XmlChan, elem: &XmlElement) -> AstResult<SpecFrame> {
    let names = [
        "TOPOCENTER|BARYCENTER|HELIOCENTER|GEOCENTER|LSR|LSRK|GALACTIC_CENTER|LOCAL_GROUP|LSRD",
        "Name",
    ];
    let scan = scan_ivoa_element(chan, elem, &names, &[1, 0], &[1, 1])?;
    let pos = scan.el[0][0];
    let Some(sor) = std_of_rest_of(&pos.name, "LOCAL_GROUP") else {
        return Err(AstError::new(
            ErrorCode::Inter,
            format!(
                "SpectralFrameReader(XmlChan): Unknown standard of rest {} (internal AST \
                 programming error).",
                pos.name
            ),
        ));
    };
    if find_element(chan, pos, "PlanetaryEphem")?.is_some() {
        chan.report(
            pos,
            Severity::Warning,
            "contains a <PlanetaryEphem> element which will be ignored",
        )?;
    }
    let mut new = SpecFrame::unset_system();
    new.set_std_of_rest(sor)?;
    if scan.count(1) > 0
        && let Some(text) = scan.el[1][0].text()
    {
        new.set_title(text);
    }
    Ok(new)
}

/// [`spectral_frame_reader`] for the reader table: its SpecFrame as an Object.
///
/// # Errors
///
/// The errors of [`spectral_frame_reader`].
pub(super) fn spectral_frame_object(chan: &mut XmlChan, elem: &XmlElement) -> AstResult<AnyObject> {
    Ok(AnyObject::SpecFrame(spectral_frame_reader(chan, elem)?))
}

/// The SpecFrame a `RedshiftFrame` element describes: Domain `REDSHIFT`,
/// its StdOfRest that of the reference position element, its Title the
/// text of any `Name` element, and its System that of the
/// `DopplerDefinition` element.
///
/// With the `value_type` attribute `REDSHIFT` the System is redshift, for
/// which the definition must be `OPTICAL`; otherwise (the default
/// `VELOCITY`) `OPTICAL`, `RADIO` and `RELATIVISTIC` are optical, radio
/// and relativistic velocity.
/// A `PlanetaryEphem` element inside the reference position is ignored
/// with a warning.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], when the element has
/// no reference position or Doppler definition, or a definition it does
/// not support.
// C: xmlchan.c `RedshiftFrameReader` (:8101-8255).
pub(crate) fn redshift_frame_reader(chan: &mut XmlChan, elem: &XmlElement) -> AstResult<SpecFrame> {
    let names = [
        "TOPOCENTER|BARYCENTER|HELIOCENTER|GEOCENTER|LSR|LSRK|GALACTIC_CENTER|\
         LOCAL_GROUP_CENTER|LSRD",
        "DopplerDefinition",
        "Name",
    ];
    let scan = scan_ivoa_element(chan, elem, &names, &[1, 1, 0], &[1, 1, 1])?;
    let pos = scan.el[0][0];
    let Some(sor) = std_of_rest_of(&pos.name, "LOCAL_GROUP_CENTER") else {
        return Err(AstError::new(
            ErrorCode::Inter,
            format!(
                "RedshiftFrameReader(XmlChan): Unknown standard of rest {} (internal AST \
                 programming error).",
                pos.name
            ),
        ));
    };
    if find_element(chan, pos, "PlanetaryEphem")?.is_some() {
        chan.report(
            pos,
            Severity::Warning,
            "contains a <PlanetaryEphem> element which will be ignored",
        )?;
    }
    let type_ = elem.attribute("value_type").unwrap_or("VELOCITY");
    let sys = if type_ == "REDSHIFT" {
        if scan.el[1][0].text() == Some("OPTICAL") {
            SpecSystem::Redshift
        } else {
            chan.report(
                elem,
                Severity::Failure,
                "specifies dimensionless redshift (z) but has non-optical \
                 <DopplerDefinition>",
            )?;
            unreachable!("a reported failure is an error");
        }
    } else {
        match scan.el[1][0].text() {
            None => {
                chan.report(
                    elem,
                    Severity::Failure,
                    "contains a <DopplerDefinition> element which is not simply \
                     character data",
                )?;
                unreachable!("a reported failure is an error");
            }
            Some("OPTICAL") => SpecSystem::Voptical,
            Some("RADIO") => SpecSystem::Vradio,
            Some("RELATIVISTIC") => SpecSystem::Vrel,
            Some(_) => {
                chan.report(
                    elem,
                    Severity::Failure,
                    "contains unsupported Doppler definition",
                )?;
                unreachable!("a reported failure is an error");
            }
        }
    };
    let mut new = SpecFrame::new(sys);
    new.set_domain("REDSHIFT");
    new.set_std_of_rest(sor)?;
    if scan.count(2) > 0
        && let Some(text) = scan.el[2][0].text()
    {
        new.set_title(text);
    }
    Ok(new)
}

/// [`redshift_frame_reader`] for the reader table: its SpecFrame as an Object.
///
/// # Errors
///
/// The errors of [`redshift_frame_reader`].
pub(super) fn redshift_frame_object(chan: &mut XmlChan, elem: &XmlElement) -> AstResult<AnyObject> {
    Ok(AnyObject::SpecFrame(redshift_frame_reader(chan, elem)?))
}

/// The redshift system, and the units, the `unit` and `vel_time_unit`
/// attributes of `elem` describe: radio velocity in `<unit>/<vel_time_unit>`
/// when it has both, and dimensionless redshift without units otherwise.
///
/// # Errors
///
/// When `report` is set, [`ErrorCode::Badin`], through
/// [`XmlChan::report`], for an empty `unit`, and for one of the two
/// attributes without the other.
// C: xmlchan.c `RedshiftSys` (:8701-8806). C tests the position unit for
// a linear measure with `strstr( "m", punit )` and the like, the arguments
// the other way round, which holds only for an empty unit; the test is
// kept as C has it (see docs/issues/c-library-quirks.md).
pub(crate) fn redshift_sys(
    chan: &mut XmlChan,
    elem: &XmlElement,
    report: bool,
) -> AstResult<(SpecSystem, Option<String>)> {
    let mut unit = None;
    let punit = elem.attribute("unit");
    if let Some(punit) = punit
        && ["m", "km", "mm", "AU", "kpc", "Mpc", "lyr"]
            .iter()
            .all(|linear| linear.contains(punit))
        && report
    {
        chan.report(
            elem,
            Severity::Failure,
            "contains an angular unit attribute",
        )?;
    }
    let tunit = elem.attribute("vel_time_unit");
    if let Some(tunit) = tunit {
        match punit {
            None => {
                if report {
                    chan.report(
                        elem,
                        Severity::Failure,
                        "contains time units but not position units - assuming Z",
                    )?;
                }
            }
            Some(punit) => unit = Some(format!("{punit}/{tunit}")),
        }
    } else if punit.is_some() && report {
        chan.report(
            elem,
            Severity::Failure,
            "contains position units but not time units - assuming Z",
        )?;
    }
    let sys = if punit.is_some() && tunit.is_some() {
        SpecSystem::Vradio
    } else {
        SpecSystem::Redshift
    };
    Ok((sys, unit))
}
#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::super::tests::{element, fixture};
    use super::*;
    use crate::frames::CmpFrame;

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

    // teststc-eg1.native, the TimeFrame (FrameB of the inner CmpFrame):
    // Title "Time" at line 59, Unit "d" at line 65, TmScl "TT" at line 68.
    #[test]
    fn eg1_time_frame_is_tt() {
        let elem = element(&fixture("teststc-eg1.xml"), "TimeFrame");
        let mut chan = XmlChan::new();
        let frame = time_frame_reader(&mut chan, &elem).expect("TimeFrame");
        assert_eq!(frame.timescale(), TimeScale::Tt);
        assert_eq!(frame.title().expect("title"), "Time");
        assert_eq!(Frame::unit(&frame, 1).expect("unit"), "d");
        // The System is left to the AstronTime reader.
        assert!(!frame.test_system());
        assert!(chan.base.warnings.is_empty());
    }

    // teststc-eg1.native, the SkyFrame (FrameA of the inner CmpFrame):
    // Title "Space" at line 45, Naxes 2 at line 46, System "ICRS" at line 48.
    #[test]
    fn eg1_space_frame_is_icrs_spherical() {
        let elem = element(&fixture("teststc-eg1.xml"), "SpaceFrame");
        let mut chan = XmlChan::new();
        let frame = space_frame_reader(&mut chan, &elem).expect("SpaceFrame");
        assert_eq!(frame.system(), SkySystem::Icrs);
        assert_eq!(frame.naxes(), 2);
        assert_eq!(frame.title().expect("title"), "Space");
        assert!(!frame.test_domain());
        assert!(chan.base.warnings.is_empty());
    }

    // teststc-eg2.native, the SkyFrame of the first AstroCoordSystem:
    // Title "PosEq" at line 52, System "FK4" at line 55, Eqnox 1950
    // (Besselian) at line 63; the document gives `<Equinox>B1950.0`.
    #[test]
    fn eg2_space_frame_is_fk4_with_its_equinox() {
        let elem = element(&fixture("teststc-eg2.xml"), "SpaceFrame");
        let mut chan = XmlChan::new();
        let frame = space_frame_reader(&mut chan, &elem).expect("SpaceFrame");
        assert_eq!(frame.system(), SkySystem::Fk4);
        assert_eq!(frame.equinox_mjd(), crate::pal::epb2d(1950.0));
        assert_eq!(frame.title().expect("title"), "PosEq");
        assert!(chan.base.warnings.is_empty());
    }

    // teststc-eg1.native, the SpecFrame (FrameB of the outer CmpFrame):
    // SoR "Topocentric" at line 82; its System "ENER" at line 76 and Unit
    // "keV" at line 79 come from `<crd:Spectral unit="keV">` through
    // SpecSys. The Title is the document's `<Name>Energy</Name>`.
    #[test]
    fn eg1_spectral_frame_system_and_unit() {
        let text = fixture("teststc-eg1.xml");
        let elem = element(&text, "SpectralFrame");
        let mut chan = XmlChan::new();
        let frame = spectral_frame_reader(&mut chan, &elem).expect("SpectralFrame");
        assert_eq!(frame.std_of_rest(), StdOfRest::Topocentric);
        assert_eq!(frame.title().expect("title"), "Energy");
        assert!(!frame.test_system());
        let spectral = element(&text, "Spectral");
        let unit = spectral.attribute("unit").expect("unit");
        assert_eq!(unit, "keV");
        assert_eq!(
            spec_sys(&mut chan, &spectral, unit, true).expect("keV"),
            Some(SpecSystem::Energy)
        );
        assert_eq!(
            spec_sys(&mut chan, &spectral, "deg", false).expect("deg"),
            None
        );
        let err = spec_sys(&mut chan, &spectral, "deg", true).expect_err("deg");
        assert_eq!(err.code(), ErrorCode::Badin);
        assert!(
            err.message()
                .ends_with("element: contains unsupported spectral units \"deg\""),
            "{}",
            err.message()
        );
        assert!(chan.base.warnings.is_empty());
    }

    // teststc-eg2.native, the SpecFrame of the RedshiftFrame (FrameB of the
    // outer CmpFrame): Title "DopplerVelocity" at line 95, Domain
    // "REDSHIFT" at line 97, System "VOPT" at line 99, Unit "km/s" at line
    // 102, SoR "Barycentric" at line 105. The unit comes from
    // `<crd:Redshift unit="km" vel_time_unit="s">` through RedshiftSys.
    #[test]
    fn eg2_redshift_frame_doppler_definition() {
        let text = fixture("teststc-eg2.xml");
        let elem = element(&text, "RedshiftFrame");
        let mut chan = XmlChan::new();
        let frame = redshift_frame_reader(&mut chan, &elem).expect("RedshiftFrame");
        assert_eq!(frame.system(), SpecSystem::Voptical);
        assert_eq!(frame.domain(), "REDSHIFT");
        assert_eq!(frame.std_of_rest(), StdOfRest::Barycentric);
        assert_eq!(frame.title().expect("title"), "DopplerVelocity");
        let redshift = element(&text, "Redshift");
        assert_eq!(
            redshift_sys(&mut chan, &redshift, true).expect("Redshift"),
            (SpecSystem::Vradio, Some("km/s".to_string()))
        );
        assert!(chan.base.warnings.is_empty());
    }

    // jniast-m81kpno.native, the SkyFrame of the observatory location
    // (FrameA from line 471): Title "GeoLongLatAlt" at line 472, Domain
    // "GEO_D" at line 474, System "Unknown" at line 475, Labels at lines
    // 478 and 483; the warning is line 2 of jniast-m81kpno.warnings.
    #[test]
    fn m81_geo_d_space_frame_ignores_its_height() {
        let elem = element(&fixture("jniast-m81kpno.xml"), "SpaceFrame");
        let mut chan = XmlChan::new();
        let frame = space_frame_reader(&mut chan, &elem).expect("SpaceFrame");
        assert_eq!(frame.title().expect("title"), "GeoLongLatAlt");
        assert_eq!(frame.domain(), "GEO_D");
        assert_eq!(frame.system(), SkySystem::Unknown);
        assert_eq!(frame.label(1).expect("label"), "Geodetic longitude");
        assert_eq!(frame.label(2).expect("label"), "Geodetic latitude");
        assert_eq!(
            chan.base.warnings,
            [lines("jniast-m81kpno.warnings")[1].as_str()]
        );
    }

    // teststc-eg1.native, the CmpFrame from line 22: Ident "ICRS-TT-CXO" at
    // line 23, Naxes 4 at line 26, Domain "SKY-TIME-SPECTRUM" at line 27,
    // Lbl1 and Lbl2 at lines 29-30; FrameA the CmpFrame of the SkyFrame
    // (line 44, Title "Space") and the TimeFrame (line 58, Title "Time"),
    // FrameB the SpecFrame (line 73).
    #[test]
    fn eg1_astro_coord_system_is_the_4_axis_cmpframe() {
        let elem = element(&fixture("teststc-eg1.xml"), "AstroCoordSystem");
        let mut chan = XmlChan::new();
        let frame = astro_coord_system_reader(&mut chan, &elem).expect("AstroCoordSystem");
        assert_eq!(frame.naxes(), 4);
        assert_eq!(frame.ident(), "ICRS-TT-CXO");
        assert_eq!(frame.domain(), "SKY-TIME-SPECTRUM");
        assert_eq!(frame.label(1).expect("label"), "Right ascension");
        assert_eq!(frame.label(2).expect("label"), "Declination");
        let outer = frame
            .as_any()
            .downcast_ref::<CmpFrame>()
            .expect("a CmpFrame");
        let inner = outer
            .frame1()
            .as_any()
            .downcast_ref::<CmpFrame>()
            .expect("a CmpFrame");
        let sky = inner
            .frame1()
            .as_any()
            .downcast_ref::<SkyFrame>()
            .expect("a SkyFrame");
        assert_eq!(sky.title().expect("title"), "Space");
        let time = inner
            .frame2()
            .as_any()
            .downcast_ref::<TimeFrame>()
            .expect("a TimeFrame");
        assert_eq!(time.title().expect("title"), "Time");
        assert!(outer.frame2().as_any().is::<SpecFrame>());
        assert!(chan.base.warnings.is_empty());
        let object = astro_coord_system_object(&mut chan, &elem).expect("AstroCoordSystem");
        assert!(matches!(object, AnyObject::CmpFrame(_)));
    }

    // rejected/stc-long-timescale.error: the TimeScale of 300 characters is
    // reported in a buffer of 80 bytes, so the message is cut at 79.
    #[test]
    fn a_time_frame_with_a_300_character_time_scale_fails_as_badin() {
        let elem = element(&rejected("stc-long-timescale.xml"), "TimeFrame");
        let mut chan = XmlChan::new();
        let err = time_frame_reader(&mut chan, &elem).expect_err("TimeScale");
        let expected = rejected("stc-long-timescale.error");
        let expected: Vec<&str> = expected.lines().collect();
        assert_eq!(expected[0], "AST__BADIN");
        assert_eq!(err.code(), ErrorCode::Badin);
        assert_eq!(err.message(), expected[1]);
    }

    #[test]
    fn an_astro_coord_system_with_no_frames_fails() {
        let elem = element(
            "<w xmlns=\"http://www.ivoa.net/xml/STC/stc-v1.20.xsd\">\
             <AstroCoordSystem ID=\"X\"/></w>",
            "AstroCoordSystem",
        );
        let mut chan = XmlChan::new();
        let err = astro_coord_system_reader(&mut chan, &elem).expect_err("no frames");
        assert_eq!(err.code(), ErrorCode::Badin);
        assert_eq!(
            err.message(),
            "astRead(XmlChan): Failed to read <AstroCoordSystem ID=\"X\"/> element: \
             contains no usable coordinate axes"
        );
    }
}
