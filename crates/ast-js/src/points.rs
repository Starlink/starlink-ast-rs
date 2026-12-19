// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Transforming points: one array per axis in, one per axis out.
//!
//! A bad value is NaN in both directions. The points go through
//! [`Mapping::transform_into_nan`], which takes NaN as bad on input and writes
//! NaN for a bad result, so no value is converted on the way in or out.

use starlink_ast::coords::{Points, PointsMut};
use starlink_ast::mappings::Mapping;

use crate::fault::{Fault, Outcome};

/// The most coordinates each way that [`tran_point`] holds on the stack.
const STACK_AXES: usize = 8;

/// The number of arrays [`tran`] takes and returns in that direction.
pub fn tran_counts(mapping: &dyn Mapping, forward: bool) -> (usize, usize) {
    if forward {
        (mapping.nin(), mapping.nout())
    } else {
        (mapping.nout(), mapping.nin())
    }
}

/// `n` of `what`, in the singular for one.
fn count(n: usize, what: &str) -> String {
    if n == 1 {
        format!("1 {what}")
    } else {
        format!("{n} {what}s")
    }
}

fn direction(forward: bool) -> &'static str {
    if forward { "forward" } else { "inverse" }
}

/// Transform `inputs` (one slice per axis, `NaN` for bad) into `outputs`.
///
/// There must be as many input and output arrays as the transformation in
/// that direction takes and gives, all of one length; anything else is a
/// [`Fault::Range`], raised before the Mapping is called.
pub fn tran(
    mapping: &dyn Mapping,
    inputs: &[&[f64]],
    forward: bool,
    outputs: &mut [&mut [f64]],
) -> Outcome<()> {
    let (nin, nout) = tran_counts(mapping, forward);
    let way = direction(forward);
    if inputs.len() != nin {
        return Err(Fault::Range(format!(
            "{} given, where the {way} transformation takes {nin}",
            count(inputs.len(), "input array")
        )));
    }
    if outputs.len() != nout {
        return Err(Fault::Range(format!(
            "{} given, where the {way} transformation gives {nout}",
            count(outputs.len(), "output array")
        )));
    }
    let npoint = inputs.first().map_or(0, |a| a.len());
    for (i, input) in inputs.iter().enumerate().skip(1) {
        if input.len() != npoint {
            return Err(Fault::Range(format!(
                "input array {} holds {}, where the first holds {npoint}",
                i + 1,
                count(input.len(), "value")
            )));
        }
    }
    for (i, output) in outputs.iter().enumerate() {
        if output.len() != npoint {
            return Err(Fault::Range(format!(
                "output array {} holds {}, where the input arrays hold {npoint}",
                i + 1,
                count(output.len(), "value")
            )));
        }
    }
    let pts = Points::new(inputs.iter().copied())?;
    let out = PointsMut::new(outputs.iter_mut().map(|a| &mut **a))?;
    mapping.transform_into_nan(pts, forward, out)?;
    Ok(())
}

/// Transform one point, `NaN` for a bad coordinate, into `out`.
///
/// The point and `out` must have as many coordinates as the transformation
/// in that direction takes and gives; anything else is a [`Fault::Range`].
/// Up to eight coordinates each way are held on the stack.
pub fn tran_point(
    mapping: &dyn Mapping,
    point: &[f64],
    forward: bool,
    out: &mut [f64],
) -> Outcome<()> {
    let (nin, nout) = tran_counts(mapping, forward);
    let way = direction(forward);
    if point.len() != nin {
        return Err(Fault::Range(format!(
            "the point has {}, where the {way} transformation takes {nin}",
            count(point.len(), "coordinate")
        )));
    }
    if out.len() != nout {
        return Err(Fault::Range(format!(
            "the output has room for {}, where the {way} transformation gives {nout}",
            count(out.len(), "coordinate")
        )));
    }
    if nin <= STACK_AXES && nout <= STACK_AXES {
        let inputs: [&[f64]; STACK_AXES] =
            std::array::from_fn(|j| point.get(j..j + 1).unwrap_or(&[]));
        let mut outputs: [&mut [f64]; STACK_AXES] = Default::default();
        for (slot, value) in outputs.iter_mut().zip(out.chunks_mut(1)) {
            *slot = value;
        }
        tran(mapping, &inputs[..nin], forward, &mut outputs[..nout])
    } else {
        let inputs: Vec<&[f64]> = point.chunks(1).collect();
        let mut outputs: Vec<&mut [f64]> = out.chunks_mut(1).collect();
        tran(mapping, &inputs, forward, &mut outputs)
    }
}
