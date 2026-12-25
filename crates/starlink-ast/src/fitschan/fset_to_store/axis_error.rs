// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Port of `fitschan.c::AxisError`: the rounding error to expect in an
//! intermediate world coordinate.

use crate::coords::PointSet;
use crate::error::AstResult;
use crate::frames::{Frame, SkyFrame, SpecSystem};

use super::spectral_axes::{SPEED_OF_LIGHT, spec_or_inner};

/// Estimate the largest rounding error likely to be present in an
/// intermediate world coordinate (IWC) value `iwc` on 0-based axis `iax` of
/// the WCS Frame `frame`, in the units `unit` of the IWC axis. A smaller
/// change in the value has no significance.
///
/// Celestial IWC axes are in degrees. The spherical trigonometry used to find
/// them gives errors of about 1.0E-13 for most projections, and a few times
/// 1.0E-12 for some others.
///
/// Other IWC values are the difference between the WCS value and `crval`, so
/// the error is a small multiple of the rounding error in those two. A
/// velocity is found from the ratio of two frequencies or wavelengths, as the
/// difference between two terms that may each be as large as the speed of
/// light, so its error does not become smaller if the velocity does. The same
/// is true of a redshift or beta factor, for which the speed of light is one.
pub(super) fn axis_error(
    frame: &dyn Frame,
    iax: usize,
    unit: Option<&str>,
    crval: f64,
    iwc: f64,
) -> AstResult<f64> {
    let (primary, _) = frame.primary_frame(iax);
    if primary.as_any().is::<SkyFrame>() {
        return Ok(1.0e-11);
    }

    // The speed of light in the units of the axis if it is a velocity.
    let mut clight = 0.0;
    if let Some(spec) = spec_or_inner(primary) {
        match spec.system() {
            SpecSystem::Redshift | SpecSystem::Beta => clight = 1.0,
            SpecSystem::Vradio | SpecSystem::Voptical | SpecSystem::Vrel => {
                if let Some(unit) = unit
                    && let Some(to_unit) = crate::units::unit_mapper("m/s", unit)?
                {
                    let out = to_unit.transform(&PointSet::from_rows([[SPEED_OF_LIGHT]]), true)?;
                    clight = out.point(0)[0];
                }
            }
            _ => {}
        }
    }
    Ok(4.0 * f64::EPSILON * (crval.abs() + iwc.abs() + clight))
}
