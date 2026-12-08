// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later
//
// Derived from PAL: Copyright Science and Technology Facilities Council, Rutherford Appleton Laboratory, Tim Jenness and Patrick T. Wallace; GNU Lesser General Public License version 3 or later.
//
// Ported from PAL palPrec (pal/palPrec.c), PAL v0.9.10-9-g75017db as vendored at reference/starlink-ast f1473813,
// with the 2026-11-05 change that always forms PB(EP1) * transpose( PB(EP0) ).

use crate::erfa::{self, ERFA_DJ00, ERFA_DJY, M3};

/// The Julian (FK5) precession matrix from Julian epoch `ep0` to Julian epoch
/// `ep1`, from the IAU 2006 model.
///
/// The matrix is formed from the IAU 2006 bias-precession matrices for the
/// two epochs, from GCRS to the mean equator and equinox of each, as
/// `PB(ep1) * transpose(PB(ep0))`. The frame bias cancels, so the result is
/// precession alone, and the identity matrix when the two epochs are equal.
pub(crate) fn prec(ep0: f64, ep1: f64) -> M3 {
    // Convert supplied dates to days since J2000.
    let ep0_days = (ep0 - 2000.0) * ERFA_DJY;
    let ep1_days = (ep1 - 2000.0) * ERFA_DJY;

    // The bias-precession matrices from GCRS to the mean equator and equinox
    // of each epoch. Each includes the frame bias, which is all of the matrix
    // at J2000.
    let rmatq = erfa::pmat06(ERFA_DJ00, ep0_days);
    let rmatp = erfa::pmat06(ERFA_DJ00, ep1_days);

    // Rotate from the mean of ep0 to GCRS (the transpose of the first matrix)
    // and then from GCRS to the mean of ep1. The frame bias cancels.
    erfa::rxr(&rmatp, &erfa::tr(&rmatq))
}
