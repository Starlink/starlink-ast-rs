// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Cutting text at the byte positions the C library cuts it at.
//!
//! The C library counts columns and lengths in bytes. The port keeps those
//! counts, and where one falls inside a character of a `str` the cut moves
//! back to the start of that character, so no character is split.
//!
//! It also reads numbers from text as the C library reads them.

use crate::attributes::scan_whole;
use crate::constants::BAD_VALUE;

/// The number `s` holds, ignoring white space before and after it, or
/// [`BAD_VALUE`] if `s` is not a number.
///
/// `s` is read as C's `sscanf` reads a `%lg` field, so an infinity, a NaN and
/// a hexadecimal constant are numbers.
/// An integer followed by a `.` (`"1."`) is a number too.
// C: memory.c astChr2Double. Its second scan runs whatever the first gave
// (`if( 1 || result == AST__BAD )`), so "1." takes the integer's value from it.
pub(crate) fn chr2double(s: &str) -> f64 {
    let mut result = match scan_whole(s, " %lg %n", 1) {
        Some(scan) => scan.double(0),
        None => BAD_VALUE,
    };
    if let Some(scan) = scan_whole(s, " %d. %n", 1) {
        result = f64::from(scan.int(0));
    }
    result
}

/// The largest index no greater than `i` that starts a character of `s`, or
/// the length of `s` if `i` is beyond it.
pub(crate) fn floor_char_boundary(s: &str, i: usize) -> usize {
    let mut i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::{chr2double, floor_char_boundary};
    use crate::constants::BAD_VALUE;

    #[test]
    fn chr2double_reads_numbers_as_c_does() {
        assert_eq!(chr2double("1.5"), 1.5);
        assert_eq!(chr2double("  -3  "), -3.0);
        assert_eq!(chr2double("1e3"), 1000.0);
        assert_eq!(chr2double("1."), 1.0);
        assert_eq!(chr2double(" 7. "), 7.0);
        assert_eq!(chr2double("0x10"), 16.0);
        assert_eq!(chr2double("inf"), f64::INFINITY);
        assert!(chr2double("nan").is_nan());
        assert_eq!(chr2double("1.5\t\n"), 1.5);
    }

    #[test]
    fn chr2double_refuses_what_is_not_a_number() {
        assert_eq!(chr2double(""), BAD_VALUE);
        assert_eq!(chr2double("   "), BAD_VALUE);
        assert_eq!(chr2double("abc"), BAD_VALUE);
        assert_eq!(chr2double("1.5 x"), BAD_VALUE);
        assert_eq!(chr2double("3m"), BAD_VALUE);
        assert_eq!(chr2double("1.2.3"), BAD_VALUE);
        assert_eq!(chr2double("<bad>"), BAD_VALUE);
        assert_eq!(chr2double(".inf"), BAD_VALUE);
    }

    #[test]
    fn a_cut_inside_a_character_moves_to_its_start() {
        let s = "ab\u{e9}c";
        assert_eq!(floor_char_boundary(s, 2), 2);
        assert_eq!(floor_char_boundary(s, 3), 2);
        assert_eq!(floor_char_boundary(s, 4), 4);
        assert_eq!(floor_char_boundary(s, 99), 5);
    }
}
