// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! What a JavaScript graphics backend sees: the attribute, primitive and
//! capability names it is called with, the two-character justification
//! codes, and the values it returns checked and converted to the library's.

use starlink_ast::grf::{GrfAttr, GrfCap, GrfPrimitive, Justification, TextBox, TextBox3d};

use crate::fault::{Fault, Outcome};

/// The name a backend's `attr` is given for `attr`.
pub fn attr_name(attr: GrfAttr) -> &'static str {
    match attr {
        GrfAttr::Style => "style",
        GrfAttr::Width => "width",
        GrfAttr::Size => "size",
        GrfAttr::Font => "font",
        GrfAttr::Colour => "colour",
    }
}

/// The name a backend's `attr` is given for `prim`.
pub fn prim_name(prim: GrfPrimitive) -> &'static str {
    match prim {
        GrfPrimitive::Text => "text",
        GrfPrimitive::Line => "line",
        GrfPrimitive::Mark => "mark",
    }
}

/// The name a backend's `cap` is given for `cap`.
pub fn cap_name(cap: GrfCap) -> &'static str {
    match cap {
        GrfCap::Escapes => "escapes",
        GrfCap::MJust => "mjust",
        GrfCap::Scales => "scales",
        GrfCap::Unicode => "unicode",
        // A capability added to the library after this binding has no
        // name a backend knows; one it cannot recognise is answered false.
        _ => "unknown",
    }
}

/// The justification as its two C characters: one of `M`, `B`, `C`, `T`,
/// then one of `L`, `C`, `R`.
pub fn just_code(just: Justification) -> String {
    just.code().iter().map(|&c| char::from(c)).collect()
}

/// The corners a backend's `textExtent` returned, as the library's box.
///
/// Each of `x` and `y` must hold four numbers; any number is taken, the
/// library deciding what a box with a non-finite corner means.
pub fn text_box(x: &[f64], y: &[f64]) -> Outcome<TextBox> {
    let corners = |values: &[f64]| -> Option<[f32; 4]> {
        let values: &[f64; 4] = values.try_into().ok()?;
        Some(values.map(|v| v as f32))
    };
    match (corners(x), corners(y)) {
        (Some(x), Some(y)) => Ok(TextBox { x, y }),
        _ => Err(Fault::Type(format!(
            "textExtent must return {{ x, y }} with four numbers in each, not {} and {}",
            x.len(),
            y.len()
        ))),
    }
}

/// The corners and baseline a 3-D backend's `textExtent` returned, as the
/// library's box.
///
/// Each of `x`, `y` and `z` must hold four numbers and `baseline` three; any
/// number is taken, as [`text_box`] takes them.
pub fn text_box3d(x: &[f64], y: &[f64], z: &[f64], baseline: &[f64]) -> Outcome<TextBox3d> {
    fn numbers<const N: usize>(values: &[f64]) -> Option<[f32; N]> {
        let values: &[f64; N] = values.try_into().ok()?;
        Some(values.map(|v| v as f32))
    }
    match (numbers(x), numbers(y), numbers(z), numbers(baseline)) {
        (Some(x), Some(y), Some(z), Some(baseline)) => Ok(TextBox3d { x, y, z, baseline }),
        _ => Err(Fault::Type(format!(
            "textExtent must return {{ x, y, z, baseline }} with four numbers in each of x, y \
             and z and three in baseline, not {}, {}, {} and {}",
            x.len(),
            y.len(),
            z.len(),
            baseline.len()
        ))),
    }
}

/// The two numbers a backend's `method` returned, as the library's pair.
pub fn pair(values: &[f64], method: &str) -> Outcome<[f32; 2]> {
    match values {
        &[a, b] => Ok([a as f32, b as f32]),
        _ => Err(Fault::Type(format!(
            "{method} must return two numbers, not {}",
            values.len()
        ))),
    }
}
