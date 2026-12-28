// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Tier-1 hand-curated tests for the unit mapper. Tier-4 oracle
//! tests against the C `astUnitMapper_` live under
//! `crates/ast-oracle-tests/`.
//!
//! Each ZoomMap test verifies that the returned mapping's forward
//! direction transforms `1.0` into the expected scale factor (i.e.
//! `1 in_unit = factor out_unit`).

#![cfg(test)]

use crate::coords::PointSet;
use crate::mappings::{Mapping, UnitMap, ZoomMap};

use super::mapper::unit_mapper;

/// Drive a sample value through the returned mapping (forward
/// direction) and return its image.
fn forward_one(map: &dyn Mapping, x: f64) -> f64 {
    let pts = PointSet::from_rows([[x]]);
    let out = map.transform(&pts, true).expect("forward transform");
    out.point(0)[0]
}

/// Assert the mapping is a `ZoomMap` and its forward image of 1.0
/// is `expected` to within a tight relative tolerance.
fn assert_zoom_factor(map: &dyn Mapping, expected: f64) {
    let got = forward_one(map, 1.0);
    let tol = expected.abs() * 1e-12;
    assert!(
        (got - expected).abs() <= tol,
        "expected zoom factor {expected}, got {got} (tol {tol})"
    );
}

#[test]
fn identity_returns_unitmap() {
    let map = unit_mapper("Hz", "Hz")
        .unwrap()
        .expect("Hz → Hz should produce a mapping");
    assert!(map.as_any().is::<UnitMap>(), "expected UnitMap for Hz → Hz");
}

#[test]
fn mhz_to_hz_zoom_1e6() {
    let map = unit_mapper("MHz", "Hz")
        .unwrap()
        .expect("MHz → Hz should produce a mapping");
    assert!(
        map.as_any().is::<ZoomMap>(),
        "expected ZoomMap for MHz → Hz"
    );
    assert_zoom_factor(&*map, 1.0e6);
}

#[test]
fn km_to_m_zoom_1000() {
    let map = unit_mapper("km", "m")
        .unwrap()
        .expect("km → m should produce a mapping");
    assert_zoom_factor(&*map, 1.0e3);
}

#[test]
fn arcsec_to_rad() {
    let map = unit_mapper("arcsec", "rad")
        .unwrap()
        .expect("arcsec → rad should produce a mapping");
    let expected = std::f64::consts::PI / 648000.0;
    assert_zoom_factor(&*map, expected);
}

#[test]
fn ev_to_joule() {
    let map = unit_mapper("eV", "J")
        .unwrap()
        .expect("eV → J should produce a mapping");
    assert_zoom_factor(&*map, 1.60217733e-19);
}

#[test]
fn jansky_decomposed() {
    // 1 Jy = 1e-26 W/m^2/Hz.
    let map = unit_mapper("Jy", "W/m**2/Hz")
        .unwrap()
        .expect("Jy → W/m^2/Hz");
    assert_zoom_factor(&*map, 1.0e-26);
}

#[test]
fn au_to_metre() {
    let map = unit_mapper("AU", "m").unwrap().expect("AU → m");
    assert_zoom_factor(&*map, 1.49598e11);
}

#[test]
fn ms_to_kms() {
    // 1 m/s = 1e-3 km/s.
    let map = unit_mapper("m/s", "km/s").unwrap().expect("m/s → km/s");
    assert_zoom_factor(&*map, 1.0e-3);
}

#[test]
fn kg_per_m2_to_g_per_cm2() {
    // 1 kg/m^2 = 1000 g / 10000 cm^2 = 0.1 g/cm^2.
    let map = unit_mapper("kg/m**2", "g/cm**2")
        .unwrap()
        .expect("kg/m^2 → g/cm^2");
    assert_zoom_factor(&*map, 0.1);
}

#[test]
fn unknown_unit_returns_none() {
    assert!(unit_mapper("xyzzy", "bar").unwrap().is_none());
}

/// A units string that holds no units is an error, reported by every function
/// that reads one but `norm_unit`, which returns a string it cannot parse
/// unchanged.
// ast_tester/testunit.c, test_no_units.
#[test]
fn units_with_nothing_in_the_parentheses_are_an_error() {
    let badun =
        |err: crate::error::AstError| assert_eq!(err.code(), crate::error::ErrorCode::Badun);
    for bad in [
        "()", "( )", " () ", "(())", "( ( ) )", "m()", "()m", "sqrt()", "()**2",
    ] {
        badun(unit_mapper(bad, "m").unwrap_err());
        badun(unit_mapper("m", bad).unwrap_err());
        badun(unit_mapper(bad, "").unwrap_err());
        badun(super::unit_normaliser(bad).unwrap_err());
        badun(super::parser::create_tree(bad, true).unwrap_err());
        assert_eq!(super::norm_unit(bad), bad);
    }
}

/// There is no Mapping between blank and other units, but it is not an error
/// to ask for one.
#[test]
fn blank_units_are_not_an_error() {
    assert!(unit_mapper(" ", "m").unwrap().is_none());
    assert!(unit_mapper("m", "").unwrap().is_none());
    let map = unit_mapper(" ", "").unwrap().unwrap();
    assert!(map.as_any().is::<UnitMap>());
}

#[test]
fn incompatible_dimensions_return_none() {
    assert!(unit_mapper("m", "s").unwrap().is_none());
}

#[test]
fn alias_sec_equals_s() {
    // "sec" is an alias for "s".
    let map = unit_mapper("sec", "s").unwrap().expect("sec → s");
    assert!(
        map.as_any().is::<UnitMap>(),
        "sec → s should be UnitMap (alias resolves to canonical s)"
    );
}

#[test]
fn alias_meter_equals_m() {
    let map = unit_mapper("meter", "m").unwrap().expect("meter → m");
    assert!(map.as_any().is::<UnitMap>());
}

#[test]
fn micron_to_metre() {
    let map = unit_mapper("micron", "m").unwrap().expect("micron → m");
    assert_zoom_factor(&*map, 1.0e-6);
}

#[test]
fn angstrom_to_metre() {
    let map = unit_mapper("Angstrom", "m").unwrap().expect("Angstrom → m");
    assert_zoom_factor(&*map, 1.0e-10);
}

#[test]
fn nm_prefix_unit() {
    // nano-meter: 1 nm = 1e-9 m.
    let map = unit_mapper("nm", "m").unwrap().expect("nm → m");
    assert_zoom_factor(&*map, 1.0e-9);
}

#[test]
fn parsec_to_metre() {
    let map = unit_mapper("pc", "m").unwrap().expect("pc → m");
    assert_zoom_factor(&*map, 3.0867e16);
}

#[test]
fn hz_to_inverse_s_is_unitmap() {
    // Hz is defined as 1/s, so after RemakeTree the trees are
    // dimensionally equivalent and the factor is 1.0.
    let map = unit_mapper("Hz", "1/s").unwrap().expect("Hz → 1/s");
    assert!(
        map.as_any().is::<UnitMap>(),
        "Hz → 1/s should reduce to UnitMap"
    );
}

#[test]
fn ang_alias_to_metre() {
    // "Ang" is an alias for Angstrom.
    let map = unit_mapper("Ang", "m").unwrap().expect("Ang → m");
    assert_zoom_factor(&*map, 1.0e-10);
}

// The micro sign and Greek mu, and the Angstrom sign and A with ring above,
// as scientific plots write them. The C library, written before Unicode,
// knows only "u" and "Angstrom".
#[test]
fn unicode_micro_and_angstrom() {
    for micro in ["\u{b5}m", "\u{3bc}m"] {
        let map = unit_mapper(micro, "m")
            .unwrap()
            .unwrap_or_else(|| panic!("{micro} → m"));
        assert_zoom_factor(&*map, 1.0e-6);
        let map = unit_mapper(micro, "um")
            .unwrap()
            .unwrap_or_else(|| panic!("{micro} → um"));
        assert!(map.as_any().is::<UnitMap>(), "{micro} → um");
    }
    for angstrom in ["\u{c5}", "\u{212b}"] {
        let map = unit_mapper(angstrom, "m")
            .unwrap()
            .unwrap_or_else(|| panic!("{angstrom} → m"));
        assert_zoom_factor(&*map, 1.0e-10);
        let map = unit_mapper(&format!("n{angstrom}"), "m")
            .unwrap()
            .expect("a prefixed Angstrom");
        assert_zoom_factor(&*map, 1.0e-19);
    }
    let map = unit_mapper("\u{3bc}Jy/beam", "Jy/beam")
        .unwrap()
        .expect("μJy/beam");
    assert_zoom_factor(&*map, 1.0e-6);
}

#[test]
fn ghz_to_hz() {
    let map = unit_mapper("GHz", "Hz").unwrap().expect("GHz → Hz");
    assert_zoom_factor(&*map, 1.0e9);
}

#[test]
fn arcmin_to_arcsec() {
    let map = unit_mapper("arcmin", "arcsec")
        .unwrap()
        .expect("arcmin → arcsec");
    assert_zoom_factor(&*map, 60.0);
}

// ---------------------------------------------------------------------
// Non-linear (MathMap) cases — commit 2.
// ---------------------------------------------------------------------

use crate::mappings::MathMap;

/// Drive a sample through the mapping (forward dir) and return its
/// image. Helper used by the MathMap tests.
fn forward_sample(map: &dyn Mapping, x: f64) -> f64 {
    forward_one(map, x)
}

#[test]
fn log_hz_to_hz_is_mathmap() {
    let map = unit_mapper("log(Hz)", "Hz").unwrap().expect("log(Hz) → Hz");
    assert!(
        map.as_any().is::<MathMap>(),
        "expected MathMap for log(Hz) → Hz"
    );
    // Forward: input is in log10(Hz); output is in Hz. Forward(0) =
    // 10^0 = 1.
    let y0 = forward_sample(&*map, 0.0);
    assert!((y0 - 1.0).abs() < 1e-12, "log(Hz)→Hz forward(0) = {}", y0);
    // Forward(2) = 10^2 = 100.
    let y2 = forward_sample(&*map, 2.0);
    assert!((y2 - 100.0).abs() < 1e-9, "log(Hz)→Hz forward(2) = {}", y2);
}

#[test]
fn sqrt_hz_to_hz_is_mathmap() {
    let map = unit_mapper("sqrt(Hz)", "Hz")
        .unwrap()
        .expect("sqrt(Hz) → Hz");
    assert!(
        map.as_any().is::<MathMap>(),
        "expected MathMap for sqrt(Hz) → Hz"
    );
    // Forward: input is in sqrt(Hz); output is Hz. Forward(2) = 4.
    let y2 = forward_sample(&*map, 2.0);
    assert!((y2 - 4.0).abs() < 1e-12, "sqrt(Hz)→Hz forward(2) = {}", y2);
}

#[test]
fn log_kms_to_ms_is_mathmap() {
    let map = unit_mapper("log(km/s)", "m/s")
        .unwrap()
        .expect("log(km/s) → m/s");
    assert!(
        map.as_any().is::<MathMap>(),
        "expected MathMap for log(km/s) → m/s"
    );
    // Forward(0) = 10^0 km/s = 1 km/s = 1000 m/s.
    let y0 = forward_sample(&*map, 0.0);
    assert!(
        (y0 - 1000.0).abs() < 1e-9,
        "log(km/s)→m/s forward(0) = {}",
        y0
    );
}

#[test]
fn hz_to_log_hz_is_mathmap() {
    let map = unit_mapper("Hz", "log(Hz)").unwrap().expect("Hz → log(Hz)");
    assert!(
        map.as_any().is::<MathMap>(),
        "expected MathMap for Hz → log(Hz)"
    );
    // Forward: input is Hz, output is log10(Hz). Forward(100) =
    // log10(100) = 2.
    let y100 = forward_sample(&*map, 100.0);
    assert!(
        (y100 - 2.0).abs() < 1e-12,
        "Hz→log(Hz) forward(100) = {}",
        y100
    );
}
