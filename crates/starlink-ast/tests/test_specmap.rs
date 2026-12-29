// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Tests for SpecMap — spectral coordinate conversion mapping.
//!
//! Port of relevant tests from `reference/starlink-ast/ast_tester/testspecmap.c`.

use crate::common::native_dump;
use starlink_ast::AnyObject;
use starlink_ast::channel::Channel;
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::fitschan::FitsChan;
use starlink_ast::mappings::{Mapping, SpecCvtType, SpecMap};

const C_LIGHT: f64 = 2.99792458e8;
const H_PLANCK: f64 = 6.6260755e-34;

/// Helper: transform a single value forward through a SpecMap.
fn transform_fwd(spec: &SpecMap, val: f64) -> f64 {
    let pts = PointSet::from_rows([[val]]);
    let out = spec.transform(&pts, true).unwrap();
    out.point(0)[0]
}

/// Helper: transform a single value inverse through a SpecMap.
fn transform_inv(spec: &SpecMap, val: f64) -> f64 {
    let pts = PointSet::from_rows([[val]]);
    let out = spec.transform(&pts, false).unwrap();
    out.point(0)[0]
}

/// Frequency to vacuum wavelength: lambda = c / f.
#[test]
fn freq_to_wavelength() {
    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::FrToWv, &[]).unwrap();

    let freq = 5.0e14; // Hz
    let wv = transform_fwd(&spec, freq);
    let expected = C_LIGHT / freq;
    assert!(
        (wv - expected).abs() < 1e-20,
        "FrToWv: got {wv}, expected {expected}"
    );
}

/// Frequency to energy: E = h * f.
#[test]
fn freq_to_energy() {
    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::FrToEn, &[]).unwrap();

    let freq = 5.0e14;
    let energy = transform_fwd(&spec, freq);
    let expected = H_PLANCK * freq;
    assert!(
        (energy - expected).abs() / expected < 1e-10,
        "FrToEn: got {energy}, expected {expected}"
    );
}

/// Energy to frequency: f = E / h.
#[test]
fn energy_to_freq() {
    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::EnToFr, &[]).unwrap();

    let energy = 3.313e-19;
    let freq = transform_fwd(&spec, energy);
    let expected = energy / H_PLANCK;
    assert!(
        (freq - expected).abs() / expected < 1e-10,
        "EnToFr: got {freq}, expected {expected}"
    );
}

/// Round-trip: frequency -> wavelength -> frequency = identity.
#[test]
fn roundtrip_freq_wavelength() {
    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::FrToWv, &[]).unwrap();
    spec.add(SpecCvtType::WvToFr, &[]).unwrap();

    let freq = 4.567e14;
    let result = transform_fwd(&spec, freq);
    assert!(
        (result - freq).abs() / freq < 1e-12,
        "Round-trip freq->wv->freq: got {result}, expected {freq}"
    );
}

/// Round-trip: frequency -> velocity -> frequency = identity (with rest frequency).
#[test]
fn roundtrip_freq_velocity() {
    let rest_freq = 1.42e9; // 21cm hydrogen line
    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::FrToVl, &[rest_freq]).unwrap();
    spec.add(SpecCvtType::VlToFr, &[rest_freq]).unwrap();

    let freq = 1.41e9; // slightly shifted
    let result = transform_fwd(&spec, freq);
    assert!(
        (result - freq).abs() / freq < 1e-12,
        "Round-trip freq->vel->freq: got {result}, expected {freq}"
    );
}

/// Frequency to wave number: wn = f / c.
#[test]
fn freq_to_wavenum() {
    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::FrToWn, &[]).unwrap();

    let freq = 3.0e14;
    let wn = transform_fwd(&spec, freq);
    let expected = freq / C_LIGHT;
    assert!(
        (wn - expected).abs() / expected < 1e-12,
        "FrToWn: got {wn}, expected {expected}"
    );
}

/// Wave number to frequency: f = wn * c.
#[test]
fn wavenum_to_freq() {
    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::WnToFr, &[]).unwrap();

    let wn = 1.0e6; // 1 million cycles/m
    let freq = transform_fwd(&spec, wn);
    let expected = wn * C_LIGHT;
    assert!(
        (freq - expected).abs() / expected < 1e-12,
        "WnToFr: got {freq}, expected {expected}"
    );
}

/// Beta factor to relativistic velocity.
#[test]
fn beta_to_velocity() {
    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::BtToVl, &[]).unwrap();

    let beta = 0.5;
    let vel = transform_fwd(&spec, beta);
    let expected = beta * C_LIGHT;
    assert!(
        (vel - expected).abs() < 1.0,
        "BtToVl: got {vel}, expected {expected}"
    );
}

/// Relativistic velocity to beta factor.
#[test]
fn velocity_to_beta() {
    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::VlToBt, &[]).unwrap();

    let vel = 1.5e8; // 0.5c
    let beta = transform_fwd(&spec, vel);
    let expected = vel / C_LIGHT;
    assert!(
        (beta - expected).abs() < 1e-12,
        "VlToBt: got {beta}, expected {expected}"
    );
}

/// `astRate` on a single-step wavelength->frequency SpecMap uses the analytic
/// derivative `d(f)/d(wave) = -c/wave^2`, mirroring the SpecMap `Rate`
/// override in `reference/starlink-ast/src/specmap.c:2717`. The base-class
/// finite-difference estimator drifts from this by ~5e-10 relative, so the
/// override is required for FITS-WCS paper III non-linear spectral
/// linearization to match C bit-for-bit.
#[test]
fn rate_wvtofr_is_analytic() {
    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::WvToFr, &[]).unwrap();

    let wave = 0.21106199521261618_f64; // metres
    let rate = spec.rate(&[wave], 1, 1).unwrap();
    let expected = -C_LIGHT / (wave * wave);
    assert!(
        (rate - expected).abs() <= 1e-12 * expected.abs(),
        "WvToFr rate: got {rate:.17e}, expected analytic {expected:.17e}"
    );
}

/// The analytic `-c/at^2` derivative is inversion-symmetric (both freq->wave
/// and wave->freq are reciprocal relations), so C reads the raw first
/// conversion type and ignores the invert flag (specmap.c:2713). A
/// frequency->wavelength SpecMap therefore yields the same analytic form
/// evaluated at the supplied frequency.
#[test]
fn rate_frtowv_is_analytic() {
    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::FrToWv, &[]).unwrap();

    let freq = 1.4204e9_f64; // Hz
    let rate = spec.rate(&[freq], 1, 1).unwrap();
    let expected = -C_LIGHT / (freq * freq);
    assert!(
        (rate - expected).abs() <= 1e-12 * expected.abs(),
        "FrToWv rate: got {rate:.17e}, expected analytic {expected:.17e}"
    );
}

/// Redshift to relativistic velocity and back.
#[test]
fn roundtrip_redshift_velocity() {
    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::ZoToVl, &[]).unwrap();
    spec.add(SpecCvtType::VlToZo, &[]).unwrap();

    let z = 0.1;
    let result = transform_fwd(&spec, z);
    assert!(
        (result - z).abs() < 1e-12,
        "Round-trip z->v->z: got {result}, expected {z}"
    );
}

/// Radio velocity to relativistic velocity and back.
#[test]
fn roundtrip_radio_velocity() {
    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::VrToVl, &[]).unwrap();
    spec.add(SpecCvtType::VlToVr, &[]).unwrap();

    let vr = 1.0e7; // 10 km/s in m/s... actually 10000 km/s
    let result = transform_fwd(&spec, vr);
    assert!(
        (result - vr).abs() / vr.abs() < 1e-12,
        "Round-trip vr->vl->vr: got {result}, expected {vr}"
    );
}

/// Optical velocity to relativistic velocity and back.
#[test]
fn roundtrip_optical_velocity() {
    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::VoToVl, &[]).unwrap();
    spec.add(SpecCvtType::VlToVo, &[]).unwrap();

    let vo = 5.0e7;
    let result = transform_fwd(&spec, vo);
    assert!(
        (result - vo).abs() / vo.abs() < 1e-12,
        "Round-trip vo->vl->vo: got {result}, expected {vo}"
    );
}

/// Air wavelength: forward and inverse are consistent.
#[test]
fn roundtrip_air_wavelength() {
    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::FrToAw, &[]).unwrap();
    spec.add(SpecCvtType::AwToFr, &[]).unwrap();

    let freq = 5.0e14; // visible light
    let result = transform_fwd(&spec, freq);
    assert!(
        (result - freq).abs() / freq < 1e-10,
        "Round-trip freq->air_wv->freq: got {result}, expected {freq}"
    );
}

/// Frequency to relativistic velocity (FrToVl).
#[test]
fn freq_to_velocity() {
    let rest_freq = 1.42e9; // 21cm line
    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::FrToVl, &[rest_freq]).unwrap();

    // At rest frequency, velocity should be 0
    let vel = transform_fwd(&spec, rest_freq);
    assert!(
        vel.abs() < 1.0e-5,
        "FrToVl at rest freq should be ~0, got {vel}"
    );

    // At half the rest frequency:
    // v = c * (rf^2 - f^2) / (rf^2 + f^2) = c * (1 - 0.25) / (1 + 0.25) = c * 0.6
    let vel2 = transform_fwd(&spec, rest_freq / 2.0);
    let expected = C_LIGHT * 0.6;
    assert!(
        (vel2 - expected).abs() / expected < 1e-10,
        "FrToVl at rf/2: got {vel2}, expected {expected}"
    );
}

/// Velocity to frequency (VlToFr).
#[test]
fn velocity_to_freq() {
    let rest_freq = 1.42e9;
    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::VlToFr, &[rest_freq]).unwrap();

    // At zero velocity, should give rest frequency
    let freq = transform_fwd(&spec, 0.0);
    assert!(
        (freq - rest_freq).abs() / rest_freq < 1e-12,
        "VlToFr at v=0: got {freq}, expected {rest_freq}"
    );
}

/// LSRK correction: non-zero Doppler shift for arbitrary RA/Dec.
#[test]
fn lsrk_correction() {
    let ra = std::f64::consts::PI / 4.0; // 45 degrees
    let dec = std::f64::consts::PI / 6.0; // 30 degrees

    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::LkF2Hl, &[ra, dec]).unwrap();

    let freq = 1.42e9;
    let shifted = transform_fwd(&spec, freq);

    // The shift should be non-zero (LSR correction exists for any position)
    assert!(
        (shifted - freq).abs() > 1.0,
        "LSRK correction should produce non-zero shift, got diff = {}",
        (shifted - freq).abs()
    );

    // The shift should be small compared to the frequency (< 0.1%)
    assert!(
        (shifted - freq).abs() / freq < 0.001,
        "LSRK correction too large: {:.6e}",
        (shifted - freq).abs() / freq
    );
}

/// LSRK round-trip: LkF2Hl then HlF2Lk should be identity.
#[test]
fn lsrk_roundtrip() {
    let ra = 1.0;
    let dec = 0.5;

    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::LkF2Hl, &[ra, dec]).unwrap();
    spec.add(SpecCvtType::HlF2Lk, &[ra, dec]).unwrap();

    let freq = 1.42e9;
    let result = transform_fwd(&spec, freq);
    assert!(
        (result - freq).abs() / freq < 1e-12,
        "LSRK round-trip: got {result}, expected {freq}, diff = {}",
        (result - freq).abs()
    );
}

/// LSRD round-trip.
#[test]
fn lsrd_roundtrip() {
    let ra = 2.0;
    let dec = -0.3;

    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::LdF2Hl, &[ra, dec]).unwrap();
    spec.add(SpecCvtType::HlF2Ld, &[ra, dec]).unwrap();

    let freq = 5.0e14;
    let result = transform_fwd(&spec, freq);
    assert!(
        (result - freq).abs() / freq < 1e-12,
        "LSRD round-trip: got {result}, expected {freq}"
    );
}

/// Local Group round-trip.
#[test]
fn lg_roundtrip() {
    let ra = 0.5;
    let dec = 0.8;

    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::LgF2Hl, &[ra, dec]).unwrap();
    spec.add(SpecCvtType::HlF2Lg, &[ra, dec]).unwrap();

    let freq = 1.0e10;
    let result = transform_fwd(&spec, freq);
    assert!(
        (result - freq).abs() / freq < 1e-12,
        "LG round-trip: got {result}, expected {freq}"
    );
}

/// Galactic round-trip.
#[test]
fn galactic_roundtrip() {
    let ra = 3.0;
    let dec = -1.0;

    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::GlF2Hl, &[ra, dec]).unwrap();
    spec.add(SpecCvtType::HlF2Gl, &[ra, dec]).unwrap();

    let freq = 2.0e9;
    let result = transform_fwd(&spec, freq);
    assert!(
        (result - freq).abs() / freq < 1e-12,
        "Galactic round-trip: got {result}, expected {freq}"
    );
}

/// Geocentric round-trip.
#[test]
fn geocentric_roundtrip() {
    let epoch = 53000.0; // MJD
    let ra = 1.5;
    let dec = 0.3;

    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::GeF2Hl, &[epoch, ra, dec]).unwrap();
    spec.add(SpecCvtType::HlF2Ge, &[epoch, ra, dec]).unwrap();

    let freq = 1.42e9;
    let result = transform_fwd(&spec, freq);
    assert!(
        (result - freq).abs() / freq < 1e-12,
        "Geocentric round-trip: got {result}, expected {freq}"
    );
}

/// Barycentric round-trip.
#[test]
fn barycentric_roundtrip() {
    let epoch = 53000.0;
    let ra = 2.5;
    let dec = -0.5;

    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::ByF2Hl, &[epoch, ra, dec]).unwrap();
    spec.add(SpecCvtType::HlF2By, &[epoch, ra, dec]).unwrap();

    let freq = 1.42e9;
    let result = transform_fwd(&spec, freq);
    assert!(
        (result - freq).abs() / freq < 1e-12,
        "Barycentric round-trip: got {result}, expected {freq}"
    );
}

/// Topocentric round-trip.
#[test]
fn topocentric_roundtrip() {
    let obslon = -0.1; // radians east
    let obslat = 0.9; // radians
    let obsalt = 100.0; // metres
    let epoch = 53000.0; // MJD
    let ra = 1.0;
    let dec = 0.5;

    let mut spec = SpecMap::new();
    spec.add(
        SpecCvtType::TpF2Hl,
        &[obslon, obslat, obsalt, epoch, ra, dec],
    )
    .unwrap();
    spec.add(
        SpecCvtType::HlF2Tp,
        &[obslon, obslat, obsalt, epoch, ra, dec],
    )
    .unwrap();

    let freq = 1.42e9;
    let result = transform_fwd(&spec, freq);
    assert!(
        (result - freq).abs() / freq < 1e-10,
        "Topocentric round-trip: got {result}, expected {freq}, diff = {:.3e}",
        (result - freq).abs() / freq
    );
}

/// User-defined frame round-trip.
#[test]
fn user_defined_roundtrip() {
    let voff = 30000.0; // 30 km/s in m/s
    let ra = 1.0;
    let dec = 0.5;

    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::UsF2Hl, &[voff, ra, dec]).unwrap();
    spec.add(SpecCvtType::HlF2Us, &[voff, ra, dec]).unwrap();

    let freq = 1.42e9;
    let result = transform_fwd(&spec, freq);
    assert!(
        (result - freq).abs() / freq < 1e-12,
        "User-defined round-trip: got {result}, expected {freq}"
    );
}

/// Inversion: inverted SpecMap should produce inverse transform.
#[test]
fn inversion() {
    let rest_freq = 1.42e9;
    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::FrToVl, &[rest_freq]).unwrap();

    let freq = 1.41e9;

    // Forward
    let vel = transform_fwd(&spec, freq);

    // Inverse should recover original
    let recovered = transform_inv(&spec, vel);
    assert!(
        (recovered - freq).abs() / freq < 1e-12,
        "Inversion: got {recovered}, expected {freq}"
    );

    // Invert the map and check forward = old inverse
    let mut spec2 = spec.clone();
    spec2.invert();
    let result = transform_fwd(&spec2, vel);
    assert!(
        (result - freq).abs() / freq < 1e-12,
        "Inverted forward: got {result}, expected {freq}"
    );
}

/// Multi-step chain: freq -> wavelength -> air_wavelength works.
#[test]
fn multistep_chain() {
    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::FrToWv, &[]).unwrap(); // freq -> vacuum wavelength
    // vacuum wavelength is NOT directly available as air wavelength conversion...
    // but we can go freq -> air wavelength via FrToAw
    let mut spec2 = SpecMap::new();
    spec2.add(SpecCvtType::FrToAw, &[]).unwrap();

    let freq = 5.0e14;
    let air_wv = transform_fwd(&spec2, freq);
    let vac_wv = transform_fwd(&spec, freq);

    // Air wavelength should be slightly less than vacuum wavelength (n > 1)
    assert!(
        air_wv < vac_wv,
        "Air wavelength ({air_wv}) should be less than vacuum ({vac_wv})"
    );
    // Difference should be small (refractive index ~ 1.0003 for visible)
    let ratio = vac_wv / air_wv;
    assert!(
        (ratio - 1.0).abs() < 0.001,
        "Refractive index ratio: {ratio}"
    );
}

/// Serialization round-trip.
#[test]
fn serialisation_roundtrip() {
    use starlink_ast::{AnyObject, from_native_string};

    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::FrToWv, &[]).unwrap();
    spec.add(SpecCvtType::WvToFr, &[]).unwrap();
    spec.add(SpecCvtType::FrToVl, &[1.42e9]).unwrap();
    spec.add(SpecCvtType::LkF2Hl, &[1.0, 0.5]).unwrap();

    let native = native_dump(&AnyObject::SpecMap(spec.clone())).unwrap();

    // Parse back
    let obj = from_native_string(&native).unwrap();
    let spec2 = match obj {
        AnyObject::SpecMap(s) => s,
        _ => panic!("Expected SpecMap from deserialisation"),
    };

    // Should have same number of conversions
    assert_eq!(spec.len(), spec2.len());

    // Should produce same results
    let freq = 1.42e9;
    let r1 = transform_fwd(&spec, freq);
    let r2 = transform_fwd(&spec2, freq);
    assert!(
        (r1 - r2).abs() < 1e-6,
        "Serialisation round-trip: {r1} vs {r2}"
    );
}

/// SpecCvtType::from_code and code_string are consistent.
#[test]
fn code_roundtrip() {
    for i in 1..=34 {
        let cvt = SpecCvtType::from_int(i).unwrap();
        let code = cvt.code_string();
        let recovered = SpecCvtType::from_code(code).unwrap();
        assert_eq!(cvt, recovered, "Code round-trip failed for {code}");
    }
}

/// SpecCvtType::inverse is consistent.
#[test]
fn inverse_pairs() {
    for i in 1..=34 {
        let cvt = SpecCvtType::from_int(i).unwrap();
        let inv = cvt.inverse();
        let inv_inv = inv.inverse();
        assert_eq!(cvt, inv_inv, "Double inverse failed for {:?}", cvt);
    }
}

/// BAD_VALUE input propagates to BAD_VALUE output.
#[test]
fn bad_value_propagation() {
    use starlink_ast::constants::BAD_VALUE;

    let mut spec = SpecMap::new();
    spec.add(SpecCvtType::FrToWv, &[]).unwrap();

    let result = transform_fwd(&spec, BAD_VALUE);
    assert_eq!(result, BAD_VALUE, "BAD input should produce BAD output");
}

/// Equality test.
#[test]
fn equality() {
    let mut spec1 = SpecMap::new();
    spec1.add(SpecCvtType::FrToWv, &[]).unwrap();
    spec1.add(SpecCvtType::LkF2Hl, &[1.0, 0.5]).unwrap();

    let mut spec2 = SpecMap::new();
    spec2.add(SpecCvtType::FrToWv, &[]).unwrap();
    spec2.add(SpecCvtType::LkF2Hl, &[1.0, 0.5]).unwrap();

    assert!(spec1.equal(&spec2));

    // Different args
    let mut spec3 = SpecMap::new();
    spec3.add(SpecCvtType::FrToWv, &[]).unwrap();
    spec3.add(SpecCvtType::LkF2Hl, &[2.0, 0.5]).unwrap();

    assert!(!spec1.equal(&spec3));
}

/// Adjacent SpecMaps should always merge (concatenating step lists) even when
/// no steps cancel. This matches C specmap.c:2259-2288 and enables future
/// simplification when a third SpecMap appears.
#[test]
fn specmap_always_merges_adjacent() {
    // Two SpecMaps with non-cancelling steps should still merge.
    let mut sm1 = SpecMap::new();
    sm1.add(SpecCvtType::FrToWv, &[]).unwrap();
    let mut sm2 = SpecMap::new();
    sm2.add(SpecCvtType::VrToVl, &[]).unwrap();

    let merged = sm1.try_merge(&sm2, true, false, false);
    assert!(merged.is_some(), "Adjacent SpecMaps should always merge");
    // Result should be a SpecMap with both steps.
    let m = merged.unwrap();
    assert!(m.as_any().is::<SpecMap>());
}

/// Topocentric to heliocentric frequency, from `testspecmap.c`'s
/// `check_topocentric_frequency`, with its wanted value. The observer's
/// Earth-rotation velocity comes from PAL in au/s and is converted back to
/// km/s with the au PAL used, ERFA's `ERFA_DAU`; a different au leaves the
/// velocity too small by 4.7e-9 of itself, 6.9e-6 Hz here.
#[test]
// The RA argument, 1.570796326794896, is the C test's: close to pi/2 but
// not it.
#[allow(clippy::approx_constant)]
fn topocentric_to_heliocentric_frequency() {
    let mut spec = SpecMap::new();
    // OBSLON, OBSLAT, OBSALT, EPOCH, RA, DEC.
    spec.add(
        SpecCvtType::TpF2Hl,
        &[-2.71, 0.34, 4200.0, 60000.0, 1.570796326794896, 0.1],
    )
    .unwrap();
    let out = transform_fwd(&spec, 1.0e9);
    let want = 1000085270.7870382;
    assert!(
        (out - want).abs() <= 2.0e-6,
        "TPF2HL gives {out:.17e} Hz, expected {want:.17e}"
    );
}

// -----------------------------------------------------------------------
// `rate` is exact for every conversion, in either direction and in any
// combination.
// -----------------------------------------------------------------------

/// The rest frequency, in hertz.
const F0: f64 = 1.42e9;

/// A step of a SpecMap: a conversion and its arguments.
type Step = (SpecCvtType, &'static [f64]);

fn spec_map(steps: &[Step]) -> SpecMap {
    let mut map = SpecMap::new();
    for (cvt, args) in steps {
        map.add(*cvt, args).unwrap();
    }
    map
}

/// Estimate the rate of change of a one-dimensional Mapping from its values at
/// eight points around `x`. The error is of order h^8 for a step `h` that is
/// small compared with the scale on which the function changes.
fn estimated_rate(map: &SpecMap, x: f64, h: f64) -> f64 {
    const C: [f64; 4] = [4.0 / 5.0, -1.0 / 5.0, 4.0 / 105.0, -1.0 / 280.0];
    let mut sum = 0.0;
    for (i, c) in C.iter().enumerate() {
        let step = (i + 1) as f64 * h;
        sum += c * (transform_fwd(map, x + step) - transform_fwd(map, x - step));
    }
    sum / h
}

/// Check `rate` for a SpecMap made of `steps`, at `x` and, for the inverted
/// SpecMap, at the corresponding output value. `h` is the step to use for the
/// estimate.
fn check_rate(steps: &[Step], x: f64, h: f64) {
    let mut map = spec_map(steps);
    let y = transform_fwd(&map, x);
    let rate = map.rate(&[x], 1, 1).unwrap();
    let close =
        |got: f64, want: f64| got != BAD_VALUE && (got - want).abs() <= 2.0e-11 * want.abs();

    let want = estimated_rate(&map, x, h);
    assert!(
        close(rate, want),
        "{steps:?}: rate is {rate:e}, expected {want:e}"
    );
    map.invert();
    let got = map.rate(&[y], 1, 1).unwrap();
    let want = estimated_rate(&map, y, (h * rate).abs());
    assert!(
        close(got, want),
        "{steps:?} inverted: rate is {got:e}, expected {want:e}"
    );
}

#[test]
fn rate_is_exact_for_every_conversion() {
    use SpecCvtType::*;
    let one: [(Step, f64, f64); 27] = [
        ((FrToVl, &[F0]), 1.40e9, 2.0e7),
        ((VlToFr, &[F0]), 0.0, 3.0e6),
        ((VlToFr, &[F0]), -1.0e8, 2.0e6),
        ((EnToFr, &[]), 9.4e-25, 1.0e-26),
        ((FrToEn, &[]), 1.4e9, 1.0e7),
        ((WnToFr, &[]), 5.0, 0.1),
        ((FrToWn, &[]), 1.4e9, 1.0e7),
        ((WvToFr, &[]), 5.0e-7, 1.0e-8),
        ((FrToWv, &[]), 6.0e14, 1.0e13),
        ((AwToFr, &[]), 5.0e-7, 1.0e-8),
        ((FrToAw, &[]), 6.0e14, 1.0e13),
        ((VrToVl, &[]), 0.0, 3.0e6),
        ((VlToVr, &[]), 1.0e8, 2.0e6),
        ((VoToVl, &[]), 0.0, 3.0e6),
        ((VlToVo, &[]), -1.0e8, 2.0e6),
        ((ZoToVl, &[]), 0.5, 0.02),
        ((VlToZo, &[]), 1.0e8, 2.0e6),
        ((BtToVl, &[]), 0.1, 0.01),
        ((VlToBt, &[]), 1.0e7, 1.0e6),
        ((UsF2Hl, &[3.0e4, 1.5, 0.1]), 1.4e9, 1.0e7),
        (
            (TpF2Hl, &[-2.71, 0.34, 4200.0, 60000.0, 1.5, 0.1]),
            1.4e9,
            1.0e7,
        ),
        ((GeF2Hl, &[60000.0, 1.5, 0.1]), 1.4e9, 1.0e7),
        ((ByF2Hl, &[60000.0, 1.5, 0.1]), 1.4e9, 1.0e7),
        ((LkF2Hl, &[1.5, 0.1]), 1.4e9, 1.0e7),
        ((LdF2Hl, &[1.5, 0.1]), 1.4e9, 1.0e7),
        ((LgF2Hl, &[1.5, 0.1]), 1.4e9, 1.0e7),
        ((GlF2Hl, &[1.5, 0.1]), 1.4e9, 1.0e7),
    ];
    for (step, x, h) in one {
        check_rate(&[step], x, h);
    }

    // Optical velocity to radio velocity in another rest frame, and wavelength
    // in air to redshift.
    let vopt: [Step; 5] = [
        (VoToVl, &[]),
        (VlToFr, &[F0]),
        (LkF2Hl, &[1.5, 0.1]),
        (FrToVl, &[F0]),
        (VlToVr, &[]),
    ];
    check_rate(&vopt, 0.0, 3.0e6);
    check_rate(&vopt, 5.0e7, 3.0e6);
    let awav: [Step; 3] = [(AwToFr, &[]), (FrToVl, &[4.6e14]), (VlToZo, &[])];
    check_rate(&awav, 7.0e-7, 1.0e-8);
}

/// The rate is bad where the output value is bad or the rate is infinite.
#[test]
fn rate_is_bad_where_there_is_none() {
    use SpecCvtType::*;
    let none: [(Step, f64); 8] = [
        ((WvToFr, &[]), 0.0),
        ((VlToFr, &[F0]), C_LIGHT),
        ((VlToFr, &[F0]), -C_LIGHT),
        ((VlToFr, &[F0]), 2.0 * C_LIGHT),
        ((VlToVo, &[]), C_LIGHT),
        ((VlToVr, &[]), -C_LIGHT),
        ((FrToVl, &[F0]), BAD_VALUE),
        ((BtToVl, &[]), BAD_VALUE),
    ];
    for (step, x) in none {
        let rate = spec_map(&[step]).rate(&[x], 1, 1).unwrap();
        assert_eq!(rate, BAD_VALUE, "{step:?} at {x:e}");
    }
    assert_eq!(SpecMap::new().rate(&[BAD_VALUE], 1, 1).unwrap(), BAD_VALUE);
}

/// A SpecMap with three axes copies the sky position, and uses it to find the
/// change of rest frame.
#[test]
fn rate_of_a_three_dimensional_specmap() {
    let at = [1.4e9, 1.5, 0.1];
    for converts in [false, true] {
        let mut map = SpecMap::with_nin(3).unwrap();
        if converts {
            map.add(
                SpecCvtType::TpF2Hl,
                &[-2.71, 0.34, 4200.0, 60000.0, 0.5, 0.2],
            )
            .unwrap();
        }
        for _ in 0..2 {
            let out = map.transform(&PointSet::from_rows([at]), true).unwrap();
            let want = out.point(0)[0] / at[0];
            let rate = map.rate(&at, 1, 1).unwrap();
            assert!((rate - want).abs() <= 1.0e-15, "{rate:e}, not {want:e}");
            for (out, inp) in (1..=3).flat_map(|o| (1..=3).map(move |i| (o, i))) {
                if (out, inp) == (1, 1) || (converts && out == 1) {
                    continue;
                }
                let rate = map.rate(&at, out, inp).unwrap();
                let want = if out == inp { 1.0 } else { 0.0 };
                assert_eq!(rate, want, "output {out} with input {inp}");
            }
            map.invert();
        }

        // The frequency also depends on the sky position.
        if converts {
            let rate = map.rate(&at, 1, 2).unwrap();
            assert!(rate != BAD_VALUE && rate != 0.0, "{rate:e}");
        }
    }
}

/// A FITS spectral axis that is not linear has the right scale, since the rate
/// of change of a SpecMap is exact. The axis is linear in the last letter of its
/// `CTYPE` value, and its rate of change at the reference point is `CDELT`. At
/// zero velocity the rate of change of any type of velocity with any other is
/// one.
#[test]
fn nonlinear_spectral_axes_have_the_right_scale() {
    let v = -511.5e3;
    let vrad = C_LIGHT * (1.0 - ((C_LIGHT - v) / (C_LIGHT + v)).sqrt());
    // The frequency, as a fraction of the rest frequency.
    let f = 1.0 + 511.5e6 / C_LIGHT;
    let vopt = C_LIGHT * (1.0 / f - 1.0);
    for (ctype, cunit, cdelt, want, tol) in [
        ("VRAD-V2F", "m/s", 1.0e3, vrad, 1.0e-6),
        ("VRAD-V2F", "km/s", 1.0, vrad / 1.0e3, 1.0e-9),
        ("VOPT-F2W", "m/s", 1.0e6, vopt, 1.0e-3),
        ("VOPT-F2W", "km/s", 1.0e3, vopt / 1.0e3, 1.0e-6),
    ] {
        let mut fc = FitsChan::from_header(&format!(
            "NAXIS   = 1\n\
             NAXIS1  = 1024\n\
             CTYPE1  = '{ctype}'\n\
             CUNIT1  = '{cunit}'\n\
             CRVAL1  = 0.0\n\
             CRPIX1  = 512.5\n\
             CDELT1  = {cdelt:?}\n\
             RESTFRQ = 1.4204E9\n\
             SPECSYS = 'LSRK'"
        ))
        .unwrap();
        let Some(AnyObject::FrameSet(fs)) = fc.read().unwrap() else {
            panic!("{ctype} in {cunit}: the header was not read");
        };
        let out = fs.transform(&PointSet::from_rows([[1.0]]), true).unwrap();
        let found = out.point(0)[0];
        assert!(
            (found - want).abs() <= tol,
            "{ctype} in {cunit} is {found:e}, not {want:e}"
        );
    }
}
