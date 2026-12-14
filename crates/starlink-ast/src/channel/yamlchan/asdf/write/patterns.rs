// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The sequences of Mappings in a CmpMap that one ASDF transform describes:
//! an `affine` (a MatrixMap and a ShiftMap), a `rotate3d` (a SphMap, a
//! MatrixMap and a SphMap) and a `divide` (the Mappings a `divide` is read
//! as).
//!
//! The matching is not done yet: every CmpMap is taken to match no
//! sequence, and is written as the `compose` or `concatenate` of its two
//! components.

// C: yamlchan.c at 86c640e6: `IsAsdfTransform` (:5936) and, called from it,
// `FindRotate3d` (:2891), `FindAffine` (:2659), `FindDivide` (:3082) and
// `SetNotAsdf` (:12535). When they are ported, a CmpMap that is one of the
// sequences is written here, and one that holds some among other Mappings is
// rebuilt as a chain in which each such sequence is a CmpMap of its own,
// whose components `write_cmpmap` then writes.

use super::{Inverse, Proxy, Writer};
use crate::error::AstResult;
use crate::keymap::KeyMap;
use crate::mappings::CmpMap;

/// The KeyMap of the one ASDF transform that describes the CmpMap `map`,
/// with the custom inverse `mapinv` and the name `name`, or `None` if no
/// transform does.
///
/// A CmpMap whose [`Proxy`] is [`Proxy::NotAsdf`] matches nothing.
// C: IsAsdfTransform (:5936), without the matching.
pub(super) fn is_asdf_transform(
    _w: &mut Writer,
    _map: &CmpMap,
    _proxy: Proxy,
    _mapinv: &Inverse<'_>,
    _name: Option<&str>,
) -> AstResult<Option<KeyMap>> {
    Ok(None)
}
