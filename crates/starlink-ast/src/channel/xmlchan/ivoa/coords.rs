// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The readers of STC-X coordinate values that the Region readers need: an
//! `AstronTime` element (a `StartTime`, `StopTime` or time value) read into
//! a TimeFrame, a time converted to the Modified Julian Date of an Epoch,
//! and a `PosAngle` element.

// C: xmlchan.c `AstronTimeReader` (:1923-2248), `MakeMJD` (:5444-5515) and
// `PosAngleReader` (:6450-6541).

use super::super::XmlChan;
use super::super::tree::XmlElement;
use super::frames::time_scale_reader;
use super::{Severity, c_buffer, elem_value_d, scan_ivoa_element};
use crate::constants::BAD_VALUE;
use crate::error::AstResult;
use crate::frames::find_frame::convert;
use crate::frames::{Frame, TimeFrame, TimeScale, TimeSystem};
use crate::mappings::Mapping;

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

#[cfg(test)]
mod tests {
    use super::super::tests::{element, fixture};
    use super::*;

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
}
