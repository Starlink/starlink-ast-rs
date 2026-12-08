// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Tests for GrismMap.
//!
//! Ported from `reference/starlink-ast/ast_tester/testgrismmap.c`, whose
//! checks follow the "Ported from testgrismmap.c" banner below, with the
//! port's own tests of the transforms, serialization round-trip, `equal`
//! and the merge rules before it.
//!
//! Divergences from the C: attributes are set with the typed setters rather
//! than `astSet` strings; a copy is `clone`; the three dispersers are checked
//! in a loop inside one test where the C calls a check once per disperser.

use crate::common::native_dump;
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::mappings::{DynMapping, GrismMap, Mapping, UnitMap, ZoomMap};
use starlink_ast::{AnyObject, from_native_string};

/// Helper: check if a value is BAD_VALUE.
fn is_bad(v: f64) -> bool {
    v == BAD_VALUE
}

// ===========================================================================
// Construction and attributes
// ===========================================================================

#[test]
fn default_grismmap_attributes() {
    let gm = GrismMap::default_map();
    assert_eq!(gm.nin(), 1);
    assert_eq!(gm.nout(), 1);
    assert_eq!(gm.grism_nr(), 1.0);
    assert_eq!(gm.grism_nrp(), 0.0);
    assert_eq!(gm.grism_wave_r(), 5000.0);
    assert_eq!(gm.grism_alpha(), 0.0);
    assert_eq!(gm.grism_g(), 0.0);
    assert_eq!(gm.grism_m(), 0);
    assert_eq!(gm.grism_eps(), 0.0);
    assert_eq!(gm.grism_theta(), 0.0);
    assert!(!gm.is_inverted());
}

#[test]
fn custom_grismmap_attributes() {
    let gm = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, 1, 0.02, 0.03);
    assert_eq!(gm.grism_nr(), 1.5);
    assert_eq!(gm.grism_nrp(), -1e-6);
    assert_eq!(gm.grism_wave_r(), 5000.0);
    assert_eq!(gm.grism_alpha(), 0.1);
    assert_eq!(gm.grism_g(), 2e-4);
    assert_eq!(gm.grism_m(), 1);
    assert_eq!(gm.grism_eps(), 0.02);
    assert_eq!(gm.grism_theta(), 0.03);
}

// ===========================================================================
// Transform tests
// ===========================================================================

#[test]
fn forward_transform_typical_grism() {
    // A typical grism configuration
    let gm = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, 1, 0.02, 0.03);

    // Transform a single grism parameter value
    let input = PointSet::from_rows(vec![vec![0.0]]);
    let output = gm.transform(&input, true).unwrap();
    let wavelength = output.point(0)[0];

    // The output should be a valid wavelength (not BAD)
    assert!(!is_bad(wavelength));
    // For a typical grism, the reference wavelength should be close to
    // the output when the grism parameter is near zero.
    assert!(wavelength > 0.0, "wavelength should be positive");
}

#[test]
fn forward_inverse_roundtrip() {
    let gm = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, 1, 0.02, 0.03);

    // Forward: grism parameter → wavelength
    let grism_params = PointSet::from_rows(vec![vec![0.0], vec![0.01], vec![-0.01], vec![0.05]]);
    let wavelengths = gm.transform(&grism_params, true).unwrap();

    // Inverse: wavelength → grism parameter
    let recovered = gm.transform(&wavelengths, false).unwrap();

    // Check round-trip accuracy
    for i in 0..4 {
        let orig = grism_params.point(i)[0];
        let back = recovered.point(i)[0];
        assert!(!is_bad(back), "point {i}: inverse returned BAD");
        let diff = (orig - back).abs();
        assert!(
            diff < 1e-12,
            "point {i}: roundtrip error {diff} (orig={orig}, back={back})"
        );
    }
}

#[test]
fn inverse_forward_roundtrip() {
    let gm = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, 1, 0.02, 0.03);

    // Start with wavelength values, apply inverse then forward
    let wavelengths =
        PointSet::from_rows(vec![vec![4900.0], vec![5000.0], vec![5100.0], vec![5200.0]]);
    let grism_params = gm.transform(&wavelengths, false).unwrap();
    let recovered = gm.transform(&grism_params, true).unwrap();

    for i in 0..4 {
        let orig = wavelengths.point(i)[0];
        let back = recovered.point(i)[0];
        assert!(!is_bad(back), "point {i}: forward returned BAD");
        let diff = (orig - back).abs();
        assert!(
            diff < 1e-10,
            "point {i}: roundtrip error {diff} (orig={orig}, back={back})"
        );
    }
}

#[test]
fn bad_value_propagation() {
    let gm = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, 1, 0.02, 0.03);

    let input = PointSet::from_rows(vec![vec![BAD_VALUE], vec![0.0]]);
    let output = gm.transform(&input, true).unwrap();
    assert!(is_bad(output.point(0)[0]));
    assert!(!is_bad(output.point(1)[0]));
}

#[test]
fn degenerate_params_produce_bad() {
    // Default GrismMap has k2=0 which makes forward output BAD
    let gm = GrismMap::default_map();

    let input = PointSet::from_rows(vec![vec![0.0], vec![0.5]]);
    let output = gm.transform(&input, true).unwrap();
    assert!(is_bad(output.point(0)[0]));
    assert!(is_bad(output.point(1)[0]));
}

#[test]
fn inverted_grismmap_swaps_directions() {
    let mut gm = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, 1, 0.02, 0.03);

    // Forward of non-inverted
    let input = PointSet::from_rows(vec![vec![0.0]]);
    let fwd_result = gm.transform(&input, true).unwrap();

    gm.invert();
    assert!(gm.is_inverted());

    // Forward of inverted = inverse of original
    let inv_fwd_result = gm.transform(&input, true).unwrap();
    // Inverse of inverted = forward of original
    let inv_inv_result = gm.transform(&input, false).unwrap();

    // inv_inv_result should match original fwd_result
    let diff = (fwd_result.point(0)[0] - inv_inv_result.point(0)[0]).abs();
    assert!(
        diff < 1e-15,
        "inverted inverse should match forward: diff={diff}"
    );

    // inv_fwd_result should be the inverse transform
    let recovered = gm.transform(&inv_fwd_result, false).unwrap();
    let diff2 = (input.point(0)[0] - recovered.point(0)[0]).abs();
    assert!(
        diff2 < 1e-12,
        "roundtrip through inverted map failed: diff={diff2}"
    );
}

// ===========================================================================
// equal() tests
// ===========================================================================

#[test]
fn equal_same_params() {
    let gm1 = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, 1, 0.02, 0.03);
    let gm2 = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, 1, 0.02, 0.03);
    assert!(gm1.equal(&gm2));
}

#[test]
fn not_equal_different_nr() {
    let gm1 = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, 1, 0.02, 0.03);
    let gm2 = GrismMap::new(1.6, -1e-6, 5000.0, 0.1, 2e-4, 1, 0.02, 0.03);
    assert!(!gm1.equal(&gm2));
}

#[test]
fn not_equal_different_m() {
    let gm1 = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, 1, 0.02, 0.03);
    let gm2 = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, -1, 0.02, 0.03);
    assert!(!gm1.equal(&gm2));
}

#[test]
fn not_equal_different_inversion() {
    let gm1 = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, 1, 0.02, 0.03);
    let mut gm2 = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, 1, 0.02, 0.03);
    gm2.invert();
    assert!(!gm1.equal(&gm2));
}

// ===========================================================================
// Serialization round-trip
// ===========================================================================

#[test]
fn native_serialization_roundtrip() {
    let gm = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, 1, 0.02, 0.03);
    let obj = AnyObject::GrismMap(gm.clone());
    let text = native_dump(&obj).unwrap();

    // Parse back
    let parsed = from_native_string(&text).unwrap();
    let mapping = parsed.as_mapping().unwrap();

    // Should be equal
    assert!(gm.equal(mapping));

    // Should produce same transform results
    let input = PointSet::from_rows(vec![vec![0.0], vec![0.01], vec![-0.01]]);
    let out_orig = gm.transform(&input, true).unwrap();
    let out_parsed = mapping.transform(&input, true).unwrap();
    for i in 0..3 {
        let diff = (out_orig.point(i)[0] - out_parsed.point(i)[0]).abs();
        assert!(
            diff < 1e-15,
            "transform mismatch after roundtrip at point {i}"
        );
    }
}

#[test]
fn native_serialization_roundtrip_inverted() {
    let mut gm = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, 1, 0.02, 0.03);
    gm.invert();
    let obj = AnyObject::GrismMap(gm.clone());
    let text = native_dump(&obj).unwrap();
    let parsed = from_native_string(&text).unwrap();
    let mapping = parsed.as_mapping().unwrap();
    assert!(gm.equal(mapping));
}

#[test]
fn native_serialization_roundtrip_defaults() {
    let gm = GrismMap::default_map();
    let obj = AnyObject::GrismMap(gm.clone());
    let text = native_dump(&obj).unwrap();
    let parsed = from_native_string(&text).unwrap();
    let mapping = parsed.as_mapping().unwrap();
    assert!(gm.equal(mapping));
}

// ===========================================================================
// Simplification tests
// ===========================================================================

#[test]
fn same_grism_in_opposite_directions_cancels() {
    // grismmap.c CanMerge: a GrismMap followed by the inverse of one that
    // describes the same grism is the identity.
    let gm1 = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, 1, 0.02, 0.03);
    let gm2 = gm1.clone();
    let result = gm1.try_merge(&gm2 as &dyn Mapping, true, false, true);
    let merged = result.expect("GrismMap + inverse of the same GrismMap should cancel");
    assert_eq!(merged.nin(), 1);
    assert_eq!(merged.nout(), 1);
    let input = PointSet::from_rows(vec![vec![42.0]]);
    let output = merged.transform(&input, true).unwrap();
    assert_eq!(output.point(0)[0], 42.0);
}

#[test]
fn a_different_order_does_not_cancel() {
    // Opposite directions, every attribute equal but GrismM: not inverses
    // of each other.
    let gm1 = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, 1, 0.02, 0.03);
    let gm2 = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, -1, 0.02, 0.03);
    let result = gm1.try_merge(&gm2 as &dyn Mapping, true, false, true);
    assert!(result.is_none(), "a different GrismM should not cancel");
}

#[test]
fn no_cancel_same_direction() {
    // Same M, same direction — should NOT cancel
    let gm1 = GrismMap::default_map();
    let gm2 = GrismMap::default_map();
    let result = gm1.try_merge(&gm2 as &dyn Mapping, true, false, false);
    assert!(result.is_none(), "same direction should not cancel");
}

#[test]
fn no_cancel_different_attrs() {
    // Different NR values — should not cancel even with opposite direction
    let gm1 = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, 1, 0.02, 0.03);
    let gm2 = GrismMap::new(1.6, -1e-6, 5000.0, 0.1, 2e-4, -1, 0.02, 0.03);
    let result = gm1.try_merge(&gm2 as &dyn Mapping, true, false, true);
    assert!(result.is_none(), "different attrs should not cancel");
}

#[test]
fn no_merge_parallel() {
    // GrismMaps cannot merge in parallel
    let gm1 = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, 1, 0.02, 0.03);
    let gm2 = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, -1, 0.02, 0.03);
    let result = gm1.try_merge(&gm2 as &dyn Mapping, false, false, true);
    assert!(result.is_none(), "parallel merge should not be supported");
}

// ===========================================================================
// Rate test
// ===========================================================================

#[test]
fn rate_at_zero() {
    let gm = GrismMap::new(1.5, -1e-6, 5000.0, 0.1, 2e-4, 1, 0.02, 0.03);
    let rate = gm.rate(&[0.0], 1, 1).unwrap();
    // Rate should be finite and non-zero for a valid grism
    assert!(rate.is_finite());
    assert!(rate != 0.0);
}

/// A GrismMap made with no attribute values leaves every attribute unset, as
/// C's `astGrismMap("")` does, so its dump writes the defaults commented out.
/// The expected dump is C's.
#[test]
fn default_grismmap_dumps_as_c_does() {
    let want = [
        " Begin GrismMap \t# Map 1-d coordinates using a spectral disperser",
        "    Nin = 1 \t# Number of input coordinates",
        " IsA Mapping \t# Mapping between coordinate systems",
        "#   GrmNR = 1 \t# Refractive index at the ref. wavelength",
        "#   GrmNRP = 0 \t# Rate of change of refractive index",
        "#   GrmWR = 5000 \t# Ref. wavelength",
        "#   GrmAlp = 0 \t# Angle of incidence of incoming light",
        "#   GrmG = 0 \t# Grating ruling density",
        "#   GrmM = 0 \t# The interference order",
        "#   GrmEps = 0 \t# Angle between grating normal and dispersion plane",
        "#   GrmTh = 0 \t# Angle between detector normal and reference ray",
        " End GrismMap",
    ]
    .join("\n")
        + "\n";
    let got = native_dump(&starlink_ast::AnyObject::GrismMap(GrismMap::default_map())).unwrap();
    assert_eq!(got, want);
}

// ===========================================================================
// Ported from testgrismmap.c
// ===========================================================================

const DEG2RAD: f64 = std::f64::consts::PI / 180.0;

/// The parameters of one disperser (testgrismmap.c `Disperser`).
struct Disperser {
    name: &'static str,
    /// Ruling density (m^-1).
    g: f64,
    /// Order.
    m: i32,
    /// Angle of incidence (rad).
    alpha: f64,
    /// Refractive index at the reference wavelength.
    nr: f64,
    /// dn/dwave at the reference wavelength (m^-1).
    nrp: f64,
    /// Grating tilt (rad).
    eps: f64,
    /// Detector tilt (rad).
    theta: f64,
    /// Reference wavelength (m).
    waver: f64,
    /// Half-width of the sampled range of diffracted angle about the
    /// reference ray (rad).
    dgam: f64,
}

const DISPERSERS: [Disperser; 3] = [
    Disperser {
        name: "MARS grism",
        g: 4.5e5,
        m: 1,
        alpha: 27.0 * DEG2RAD,
        nr: 1.765,
        nrp: -1.077e6,
        eps: 3.0 * DEG2RAD,
        theta: 5.0 * DEG2RAD,
        waver: 7.2452e-7,
        dgam: 0.3,
    },
    Disperser {
        name: "Hydra echelle",
        g: 3.16e5,
        m: 11,
        alpha: 64.8 * DEG2RAD,
        nr: 1.0,
        nrp: 0.0,
        eps: 0.0,
        theta: 0.0,
        waver: 5.1368e-7,
        dgam: 0.3,
    },
    Disperser {
        name: "order -1 grating",
        g: 3.0e5,
        m: -1,
        alpha: 0.1,
        nr: 1.0,
        nrp: 0.0,
        eps: 0.0,
        theta: 0.02,
        waver: 5.0e-7,
        dgam: 0.1,
    },
];

fn make_grismmap(d: &Disperser) -> GrismMap {
    GrismMap::new(d.nr, d.nrp, d.waver, d.alpha, d.g, d.m, d.eps, d.theta)
}

/// Grism parameter values sampled for a disperser: those for which the
/// diffracted angle lies within `dgam` of the reference ray.
const NG: usize = 13;
fn sample_g(d: &Disperser) -> Vec<f64> {
    (0..NG)
        .map(|i| (d.dgam * (2.0 * i as f64 / (NG as f64 - 1.0) - 1.0) - d.theta).tan())
        .collect()
}

/// Paper III eq. (71): the diffracted angle of the reference ray.
fn ref_gamma(d: &Disperser) -> f64 {
    (d.g * f64::from(d.m) * d.waver / d.eps.cos() - d.nr * d.alpha.sin()).asin()
}

/// Paper III eq. (81): dg/dwave at the reference wavelength.
fn eq81(d: &Disperser) -> f64 {
    (d.g * f64::from(d.m) / d.eps.cos() - d.nrp * d.alpha.sin())
        / (ref_gamma(d).cos() * d.theta.cos() * d.theta.cos())
}

/// Richardson-extrapolated central difference of a 1-D Mapping.
fn numerical_rate(map: &dyn Mapping, x: f64, h: f64) -> f64 {
    let y = map
        .tran1(&[x - h, x + h, x - 0.5 * h, x + 0.5 * h], true)
        .unwrap();
    (4.0 * (y[3] - y[2]) / h - (y[1] - y[0]) / (2.0 * h)) / 3.0
}

fn close_rel(a: f64, b: f64, tol: f64) -> bool {
    a != BAD_VALUE && b != BAD_VALUE && (a - b).abs() <= tol * b.abs()
}

fn rate(map: &dyn Mapping, x: f64) -> f64 {
    map.rate(&[x], 1, 1).unwrap()
}

fn simplify(m: &dyn Mapping) -> DynMapping {
    m.simplify().unwrap()
}

/// `simp` transforms as `map` does at the supplied inputs
/// (testgrismmap.c `check_same_transform`).
fn check_same_transform(map: &dyn Mapping, simp: &dyn Mapping, input: &[f64], what: &str) {
    let out1 = map.tran1(input, true).unwrap();
    let out2 = simp.tran1(input, true).unwrap();
    for (i, x) in input.iter().enumerate() {
        if out1[i] == BAD_VALUE && out2[i] == BAD_VALUE {
            continue;
        }
        assert!(
            close_rel(out2[i], out1[i], 1.0e-12) || (out2[i] - out1[i]).abs() <= 1.0e-14,
            "{what}: simplified Mapping gives {:.17e} at {x}, original {:.17e}",
            out2[i],
            out1[i]
        );
    }
}

/// testgrismmap.c `check_attributes`.
#[test]
fn attributes_default_set_and_clear() {
    let mut map = GrismMap::default_map();
    let tests = [
        map.test_grism_nr(),
        map.test_grism_nrp(),
        map.test_grism_wave_r(),
        map.test_grism_alpha(),
        map.test_grism_g(),
        map.test_grism_m(),
        map.test_grism_eps(),
        map.test_grism_theta(),
    ];
    assert!(
        tests.iter().all(|t| !t),
        "an attribute is set on a new GrismMap"
    );
    assert_eq!(map.grism_nr(), 1.0);
    assert_eq!(map.grism_nrp(), 0.0);
    assert_eq!(map.grism_wave_r(), 5000.0);
    assert_eq!(map.grism_alpha(), 0.0);
    assert_eq!(map.grism_g(), 0.0);
    assert_eq!(map.grism_m(), 0);
    assert_eq!(map.grism_eps(), 0.0);
    assert_eq!(map.grism_theta(), 0.0);

    map.set_grism_g(3.0e5);
    map.set_grism_m(-2);
    map.set_grism_theta(0.05);
    assert!(
        map.test_grism_g() && map.grism_g() == 3.0e5,
        "GrismG not set"
    );
    assert_eq!(map.grism_m(), -2);
    map.clear_grism_theta();
    assert!(
        !map.test_grism_theta() && map.grism_theta() == 0.0,
        "GrismTheta not cleared"
    );
    assert_eq!((map.nin(), map.nout()), (1, 1), "GrismMap is not 1-D");
}

/// testgrismmap.c `check_transform`, over the three dispersers.
#[test]
fn transforms_satisfy_the_grating_equation() {
    for d in &DISPERSERS {
        let map = make_grismmap(d);
        let g = sample_g(d);
        let wave = map.tran1(&g, true).unwrap();
        let gback = map.tran1(&wave, false).unwrap();
        let waveback = map.tran1(&gback, true).unwrap();

        // Each output must satisfy the grating equation (eq. (68)) with the
        // refractive index of eq. (69) and the diffracted angle of eq. (83).
        let gr = ref_gamma(d);
        for i in 0..NG {
            assert!(
                wave[i] != BAD_VALUE && wave[i] > 0.0,
                "{}: g = {} gives wavelength {}",
                d.name,
                g[i],
                wave[i]
            );
            let gam = g[i].atan() + gr + d.theta;
            let n = d.nr + d.nrp * (wave[i] - d.waver);
            let lhs = d.g * f64::from(d.m) * wave[i] / d.eps.cos();
            let rhs = n * d.alpha.sin() + gam.sin();
            assert!(
                (lhs - rhs).abs() <= 1.0e-14,
                "{}: g = {}, wavelength {:.17e} violates the grating equation by {}",
                d.name,
                g[i],
                wave[i],
                lhs - rhs
            );
            assert!(
                close_rel(gback[i], g[i], 1.0e-12) || (gback[i] - g[i]).abs() <= 1.0e-14,
                "{}: g = {:.17e} round-trips to {:.17e}",
                d.name,
                g[i],
                gback[i]
            );
            assert!(
                close_rel(waveback[i], wave[i], 1.0e-14),
                "{}: wavelength {:.17e} round-trips to {:.17e}",
                d.name,
                wave[i],
                waveback[i]
            );
        }

        // Eq. (76): the grism parameter at the reference wavelength.
        let gref = map.tran1(&[d.waver], false).unwrap()[0];
        assert!(
            (gref + d.theta.tan()).abs() <= 1.0e-14,
            "{}: g at the reference wavelength is {:.17e}, expected {:.17e}",
            d.name,
            gref,
            -d.theta.tan()
        );
    }
}

/// testgrismmap.c `check_bad`.
#[test]
fn bad_and_undispersed_inputs_give_bad_outputs() {
    let d = &DISPERSERS[0];
    let mut map = make_grismmap(d);

    assert_eq!(map.tran1(&[BAD_VALUE], true).unwrap()[0], BAD_VALUE);
    assert_eq!(map.tran1(&[BAD_VALUE], false).unwrap()[0], BAD_VALUE);
    assert_eq!(
        rate(&map, BAD_VALUE),
        BAD_VALUE,
        "rate at a bad grism parameter is not bad"
    );

    // 10 microns is not diffracted by 450 lines/mm in first order at this
    // angle of incidence: the sine of the diffracted angle exceeds 1.
    let input = 1.0e-5;
    assert_eq!(
        map.tran1(&[input], false).unwrap()[0],
        BAD_VALUE,
        "undispersed wavelength"
    );
    map.invert();
    assert_eq!(
        rate(&map, input),
        BAD_VALUE,
        "rate at an undispersed wavelength is not bad"
    );

    // Nor is a reference wavelength of 10 microns, and without a reference
    // ray no wavelength has a position, so both directions give BAD.
    let mut map = make_grismmap(d);
    map.set_grism_wave_r(1.0e-5);
    assert_eq!(map.tran1(&[0.1], true).unwrap()[0], BAD_VALUE);
    assert_eq!(map.tran1(&[d.waver], false).unwrap()[0], BAD_VALUE);

    // With the default GrismG and GrismM there is no dispersion, so no
    // wavelength can be found.
    let map = GrismMap::default_map();
    assert_eq!(map.tran1(&[0.1], true).unwrap()[0], BAD_VALUE);
    assert_eq!(
        rate(&map, 0.1),
        BAD_VALUE,
        "rate of the default GrismMap is not bad"
    );
}

/// The relative tolerance for a rate that is found analytically in two
/// ways, for a ray diffracted at angle `beta` (testgrismmap.c `rate_tol`).
fn rate_tol(beta: f64) -> f64 {
    let c = beta.cos();
    16.0 * f64::EPSILON / (c * c)
}

/// testgrismmap.c `check_rate`, over the three dispersers.
#[test]
fn rates_are_analytic_and_reciprocal() {
    for d in &DISPERSERS {
        let mut map = make_grismmap(d);
        let g = sample_g(d);
        let wave = map.tran1(&g, true).unwrap();

        for i in 0..NG {
            let dwdg = rate(&map, g[i]);
            let num = numerical_rate(&map, g[i], 1.0e-4);
            assert!(
                close_rel(dwdg, num, 1.0e-9),
                "{}: dwave/dg at g = {} is {:.17e}, numerically {:.17e}",
                d.name,
                g[i],
                dwdg,
                num
            );

            map.invert();
            let dgdw = rate(&map, wave[i]);
            let h = 1.0e-4 / dgdw;
            let num = numerical_rate(&map, wave[i], h);
            assert!(
                close_rel(dgdw, num, 1.0e-9),
                "{}: dg/dwave at {} m is {:.17e}, numerically {:.17e}",
                d.name,
                wave[i],
                dgdw,
                num
            );
            map.invert();

            let beta = g[i].atan() + ref_gamma(d) + d.theta;
            assert!(
                close_rel(dwdg * dgdw, 1.0, rate_tol(beta)),
                "{}: rates at g = {} are not reciprocal (product {:.17e})",
                d.name,
                g[i],
                dwdg * dgdw
            );
        }

        // Eq. (81) at the reference wavelength.
        map.invert();
        let dgdw = rate(&map, d.waver);
        assert!(
            close_rel(dgdw, eq81(d), rate_tol(ref_gamma(d))),
            "{}: dg/dwave at the reference wavelength is {:.17e}, eq. (81) gives {:.17e}",
            d.name,
            dgdw,
            eq81(d)
        );
    }
}

/// testgrismmap.c `check_simplify`.
#[test]
fn a_grismmap_and_its_inverse_cancel_and_a_zoommap_is_absorbed() {
    let d = &DISPERSERS[0];
    let g = sample_g(d);
    let g1 = make_grismmap(d);
    let wave = g1.tran1(&g, true).unwrap();

    // A GrismMap followed by its own inverse is a UnitMap.
    let mut g2 = make_grismmap(d);
    g2.invert();
    let cm = g1.clone().then(Box::new(g2.clone())).unwrap();
    let simp = simplify(&cm);
    assert!(
        simp.as_any().is::<UnitMap>(),
        "GrismMap followed by its inverse does not simplify to a UnitMap"
    );
    check_same_transform(&cm, simp.as_ref(), &g, "GrismMap then its inverse");

    // The same with the inverse first.
    let cm = g2.clone().then(Box::new(g1.clone())).unwrap();
    let simp = simplify(&cm);
    assert!(
        simp.as_any().is::<UnitMap>(),
        "inverse GrismMap followed by the GrismMap does not simplify to a UnitMap"
    );
    check_same_transform(&cm, simp.as_ref(), &wave, "inverse GrismMap then GrismMap");

    // GrismMaps that differ only in their order, or only in another
    // attribute, are not inverses of each other, so must not cancel. The
    // last has a reference wavelength 9e-13 m longer, which moves every
    // grism parameter by about 1e-6.
    type Change = fn(&mut GrismMap);
    let changes: [(&str, Change); 5] = [
        ("GrismM=2", |m| m.set_grism_m(2)),
        ("GrismM=-1", |m| m.set_grism_m(-1)),
        ("GrismG=4.6E5", |m| m.set_grism_g(4.6e5)),
        ("GrismTheta=0.1", |m| m.set_grism_theta(0.1)),
        ("GrismWaveR=7.245209E-7", |m| {
            m.set_grism_wave_r(7.245209e-7)
        }),
    ];
    for (text, change) in changes {
        let mut g2 = make_grismmap(d);
        change(&mut g2);
        g2.invert();
        let cm = g1.clone().then(Box::new(g2)).unwrap();
        let simp = simplify(&cm);
        let what = format!("GrismMap then inverse with {text}");
        assert!(
            !simp.as_any().is::<UnitMap>(),
            "{what} simplifies to a UnitMap"
        );
        check_same_transform(&cm, simp.as_ref(), &g, &what);
    }

    // A ZoomMap rescaling the wavelength after a forward GrismMap, or before
    // an inverse one, is absorbed into the GrismMap's length attributes.
    let mut zm = ZoomMap::new(1, 1.0e10).unwrap();
    let cm = g1.clone().then(Box::new(zm.clone())).unwrap();
    let simp = simplify(&cm);
    assert!(
        simp.as_any().is::<GrismMap>(),
        "GrismMap then ZoomMap does not simplify to a GrismMap"
    );
    check_same_transform(&cm, simp.as_ref(), &g, "GrismMap then ZoomMap");

    let mut g2 = g1.clone();
    g2.invert();
    zm.invert();
    let cm = zm.then(Box::new(g2)).unwrap();
    let simp = simplify(&cm);
    assert!(
        simp.as_any().is::<GrismMap>(),
        "ZoomMap then inverse GrismMap does not simplify to a GrismMap"
    );
    let ang: Vec<f64> = wave.iter().map(|w| w * 1.0e10).collect();
    check_same_transform(&cm, simp.as_ref(), &ang, "ZoomMap then inverse GrismMap");
}

/// testgrismmap.c `check_simplify_undefined`: a GrismMap that gives no
/// values is not undone by its inverse. The first has the default
/// attributes, and so no dispersion; the reference ray of the second is
/// not diffracted.
#[test]
fn a_grismmap_with_no_values_is_not_cancelled_by_its_inverse() {
    type Setting = fn() -> GrismMap;
    let settings: [(&str, Setting); 2] = [
        (" ", GrismMap::default_map),
        ("GrismG=3.0E6,GrismWaveR=5.0E-7", || {
            let mut m = GrismMap::default_map();
            m.set_grism_g(3.0e6);
            m.set_grism_wave_r(5.0e-7);
            m
        }),
    ];
    let input = [0.1, 4.0e-7, 6.0e-7];
    for (text, make) in settings {
        let g1 = make();
        let mut g2 = g1.clone();
        g2.invert();
        for after in [false, true] {
            let cm = if after {
                g2.clone().then(Box::new(g1.clone())).unwrap()
            } else {
                g1.clone().then(Box::new(g2.clone())).unwrap()
            };
            let out = cm.tran1(&input, true).unwrap();
            for (x, o) in input.iter().zip(&out) {
                assert_eq!(
                    *o,
                    BAD_VALUE,
                    "GrismMap \"{text}\" {} its inverse gives {o:.17e} at {x}, not BAD",
                    if after { "after" } else { "before" }
                );
            }
            let simp = simplify(&cm);
            assert!(
                !simp.as_any().is::<UnitMap>(),
                "GrismMap \"{text}\" {} its inverse simplifies to a UnitMap",
                if after { "after" } else { "before" }
            );
            check_same_transform(&cm, simp.as_ref(), &input, "GrismMap with no values");
        }
    }
}

/// testgrismmap.c `check_constant_inverse`: with no grating order and no
/// prism dispersion the inverse sends every wavelength to one grism
/// parameter and its rate is zero wherever it gives one, while the forward
/// transformation and its rate are BAD. The first two sets of parameters
/// have n*sin(alpha) = +/-1, so the diffracted ray grazes the grism.
#[test]
fn no_dispersion_gives_a_constant_inverse_with_zero_rate() {
    let alpha = [
        std::f64::consts::FRAC_PI_2,
        -std::f64::consts::FRAC_PI_2,
        0.3046926540153975,
    ];
    let nr = [1.0, 1.0, 1.5];
    for k in 0..3 {
        let mut map = GrismMap::default_map();
        map.set_grism_m(0);
        map.set_grism_nr(nr[k]);
        map.set_grism_alpha(alpha[k]);
        map.set_grism_g(4.2e5);
        map.set_grism_wave_r(5.5e-7);
        let nsa = nr[k] * alpha[k].sin();

        let wave: Vec<f64> = (0..5)
            .map(|i| 5.5e-7 * (1.0 + 0.05 * (i as f64 - 2.0)))
            .collect();
        let g = map.tran1(&wave, false).unwrap();
        for (w, gi) in wave.iter().zip(&g) {
            assert!(
                *gi != BAD_VALUE && *gi == g[0],
                "no dispersion, n*sin(alpha) = {nsa}: wavelength {w} gives g = {gi}"
            );
        }

        map.invert();
        for w in &wave {
            let r = rate(&map, *w);
            assert_eq!(
                r, 0.0,
                "no dispersion, n*sin(alpha) = {nsa}: dg/dwave at {w} m is {r}"
            );
        }
        map.invert();
        assert_eq!(
            rate(&map, g[0]),
            BAD_VALUE,
            "no dispersion, n*sin(alpha) = {nsa}: forward rate is not bad"
        );
    }
}

/// testgrismmap.c `check_copy_equal_dump`.
#[test]
fn copy_equality_and_dump_round_trip() {
    let d = &DISPERSERS[1];
    let map = make_grismmap(d);
    let g = sample_g(d);

    let mut copy = map.clone();
    assert!(map.equal(&copy), "copy of a GrismMap is not equal");
    copy.set_grism_nr(1.5);
    assert!(
        !map.equal(&copy),
        "GrismMaps with different GrismNR are equal"
    );
    let mut copy = map.clone();
    copy.invert();
    assert!(!map.equal(&copy), "a GrismMap equals its inverse");

    let text = native_dump(&AnyObject::GrismMap(map.clone())).unwrap();
    let parsed = from_native_string(&text).unwrap();
    let back = parsed
        .as_mapping()
        .expect("the dump reads back as a Mapping");
    let back_grism = back
        .as_any()
        .downcast_ref::<GrismMap>()
        .expect("the dump reads back as a GrismMap");
    assert!(
        map.equal(back),
        "GrismMap read back from its dump is not equal"
    );
    assert!(
        back_grism.grism_m() == d.m && back_grism.grism_wave_r() == d.waver,
        "GrismMap attributes not preserved by its dump"
    );
    check_same_transform(&map, back, &g, "GrismMap read back from its dump");
}
