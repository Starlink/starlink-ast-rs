// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Whole numbers from JavaScript numbers.
//!
//! wasm-bindgen converts a JavaScript number given for an integer type by
//! truncating and wrapping it: 1.5 becomes 1, `NaN` 0 and -1 4294967295. So
//! every count, axis index and PermMap entry crosses as an `f64`, and is
//! converted here; a number that is not a whole number of the integer type is
//! a [`Fault::Range`], before the library is called.

use crate::fault::{Fault, Outcome};
use crate::objects::{AttrValue, attr_text};

/// `x`, named `what` in a fault, as a count or an axis index: a whole number
/// from 0 to `usize::MAX`.
pub fn to_usize(x: f64, what: &str) -> Outcome<usize> {
    // 2^BITS is exact as an f64, where usize::MAX may round up to it.
    let end = 2f64.powi(usize::BITS as i32);
    if x.fract() == 0.0 && x >= 0.0 && x < end {
        Ok(x as usize)
    } else {
        Err(Fault::Range(format!(
            "{what} {} is not a whole number from 0 to {}",
            attr_text(AttrValue::Number(x)),
            usize::MAX
        )))
    }
}

/// Each of `xs`, named `what` in a fault, as a count or an axis index.
pub fn to_usizes(xs: &[f64], what: &str) -> Outcome<Vec<usize>> {
    xs.iter()
        .enumerate()
        .map(|(i, &x)| to_usize(x, &format!("{what}[{i}]")))
        .collect()
}

/// Each of `xs`, named `what` in a fault, as a whole number from `i64::MIN`
/// to `i64::MAX`.
pub fn to_i64s(xs: &[f64], what: &str) -> Outcome<Vec<i64>> {
    // -2^63 and 2^63 are exact as f64s.
    let end = 2f64.powi(63);
    xs.iter()
        .enumerate()
        .map(|(i, &x)| {
            if x.fract() == 0.0 && x >= -end && x < end {
                Ok(x as i64)
            } else {
                Err(Fault::Range(format!(
                    "{what}[{i}] {} is not a whole number from {} to {}",
                    attr_text(AttrValue::Number(x)),
                    i64::MIN,
                    i64::MAX
                )))
            }
        })
        .collect()
}

/// `x`, named `what` in a fault, as a whole number from `i32::MIN` to
/// `i32::MAX`, the C library's `int`.
pub fn to_i32(x: f64, what: &str) -> Outcome<i32> {
    if x.fract() == 0.0 && x >= f64::from(i32::MIN) && x <= f64::from(i32::MAX) {
        Ok(x as i32)
    } else {
        Err(Fault::Range(format!(
            "{what} {} is not a whole number from {} to {}",
            attr_text(AttrValue::Number(x)),
            i32::MIN,
            i32::MAX
        )))
    }
}
