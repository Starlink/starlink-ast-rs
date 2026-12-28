// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! A SphMap gives the C library's results, and the same results however many
//! points it transforms at once.
//!
//! Ancestor: `ast_tester/testsphmapblock.c`. `common/blocks.rs` lists what
//! the Rust test cannot check. Two results differ from C's by design:
//!
//! - a negative zero in a vector counts as a positive one, so the longitude
//!   of (-1, -0, 0) is pi, where C gives -pi;
//! - an output that is not a number is bad, where `astTranP` returns NaN.

use std::f64::consts::{FRAC_PI_2, PI};

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::mappings::{Mapping, SphMap};

use crate::common::blocks::{check_agree, tran};
use crate::common::kernels_are_fused;

const NP: usize = 1100;

/// Directions as longitudes and latitudes, and as vectors of several lengths.
struct TestPoints {
    sph: [Vec<f64>; 2],
    cart: [Vec<f64>; 3],
}

fn points() -> TestPoints {
    let mut sph = [vec![0.0; NP], vec![0.0; NP]];
    let mut cart = [vec![0.0; NP], vec![0.0; NP], vec![0.0; NP]];
    for i in 0..NP {
        let r = [1.0, 1000.0, 0.02][i % 3];
        let lon = -3.1 + 6.2 * (i as f64 + 0.5) / NP as f64;
        let lat = -1.55 + 3.1 * (((37 * i) % NP) as f64 + 0.5) / NP as f64;
        (sph[0][i], sph[1][i]) = (lon, lat);
        cart[0][i] = r * lon.cos() * lat.cos();
        cart[1][i] = r * lon.sin() * lat.cos();
        cart[2][i] = r * lat.sin();
    }
    TestPoints { sph, cart }
}

fn assert_bits(what: &str, point: usize, got: f64, want: f64) {
    assert_eq!(
        got.to_bits(),
        want.to_bits(),
        "{what} of point {point} is {got:e}, expected {want:e}"
    );
}

/// `got` is within `nulp` ULP of a power of two of `want`.
fn assert_near(what: &str, point: usize, got: f64, want: f64, nulp: f64) {
    assert!(
        (got - want).abs() <= nulp * f64::EPSILON * want.abs(),
        "{what} of point {point} is {got:e}, expected {want:e}"
    );
}

/// The C library's results, bit for bit. It has two sets of them, one from
/// arithmetic without fused multiply-adds and one with, for the processors
/// that have the instruction.
#[test]
fn results_are_those_of_the_c_library() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/vmath/sphmap.txt"
    );
    let text = std::fs::read_to_string(path).unwrap();
    // The records of one direction, as one array per value.
    let columns = |kind: &str, n: usize| -> Vec<Vec<f64>> {
        let mut columns = vec![Vec::new(); n];
        for line in text.lines().filter(|l| l.starts_with(kind)) {
            let values: Vec<&str> = line.split(' ').skip(1).collect();
            assert_eq!(values.len(), n, "{line}");
            for (column, hex) in columns.iter_mut().zip(values) {
                column.push(f64::from_bits(u64::from_str_radix(hex, 16).unwrap()));
            }
        }
        assert_eq!(columns[0].len(), 300);
        columns
    };
    let map = SphMap::new();
    let (f, i) = (columns("F", 7), columns("I", 8));
    let lonlat = tran(&map, &f[..3], true, 300);
    let xyz = tran(&map, &i[..2], false, 300);

    let (want_lonlat, want_xyz) = if kernels_are_fused() {
        (&f[5..7], &i[5..8])
    } else {
        (&f[3..5], &i[2..5])
    };
    for (got, want) in [(&lonlat[..], want_lonlat), (&xyz[..], want_xyz)] {
        for (axis, (got, want)) in got.iter().zip(want).enumerate() {
            for (point, (&got, &want)) in got.iter().zip(want).enumerate() {
                assert_bits(&format!("output {}", axis + 1), point, got, want);
            }
        }
    }
}

/// The same points in one call and in calls of 1, 7 and 256 points, with
/// special points at the edges of the blocks of 256 that C uses.
#[test]
fn any_number_of_points() {
    let TestPoints { mut sph, mut cart } = points();
    cart[0][0] = BAD_VALUE;
    (cart[0][255], cart[1][255], cart[2][255]) = (0.0, 0.0, -1.0);
    cart[2][256] = 0.0;
    cart[1][1099] = BAD_VALUE;
    sph[0][0] = BAD_VALUE;
    sph[1][255] = 0.0;
    sph[0][256] = -0.0;
    sph[1][1099] = BAD_VALUE;
    let map = SphMap::new();
    for chunk in [1, 7, 256] {
        check_agree("forward", &map, &cart, true, chunk);
        check_agree("inverse", &map, &sph, false, chunk);
    }
}

/// Points whose results do not depend on the accuracy of the arithmetic,
/// among others that the vectorized loop deals with.
#[test]
fn special_points() {
    const INF: f64 = f64::INFINITY;
    const NAN: f64 = f64::NAN;
    const BAD: f64 = BAD_VALUE;
    let mut map = SphMap::new();
    map.set_polar_long(0.25);

    let forward = [
        ([BAD, 1.0, 1.0], [BAD, BAD]),
        ([1.0, BAD, 1.0], [BAD, BAD]),
        ([1.0, 1.0, BAD], [BAD, BAD]),
        ([0.0, 0.0, 1.0], [0.25, FRAC_PI_2]),
        ([0.0, 0.0, -2.0], [0.25, -FRAC_PI_2]),
        ([1.0e-14, -1.0e-14, 1.0], [0.25, FRAC_PI_2]),
        ([0.0, 0.0, 0.0], [0.0, 0.0]),
        ([-0.0, -0.0, -0.0], [0.0, 0.0]),
        ([1.0, 0.0, 0.0], [0.0, 0.0]),
        // C gives a longitude of -0.
        ([1.0, -0.0, -0.0], [0.0, 0.0]),
        ([-1.0, 0.0, 0.0], [PI, 0.0]),
        // C gives a longitude of -pi.
        ([-1.0, -0.0, 0.0], [PI, 0.0]),
        ([0.0, 1.0, 0.0], [FRAC_PI_2, 0.0]),
        ([-0.0, -1.0, 0.0], [-FRAC_PI_2, 0.0]),
        ([INF, 1.0, 1.0], [0.0, 0.0]),
        ([-INF, 1.0, 1.0], [PI, 0.0]),
        ([1.0, INF, 1.0], [FRAC_PI_2, 0.0]),
        ([1.0, 1.0, INF], [0.25, FRAC_PI_2]),
        // C gives NaN.
        ([NAN, 1.0, 1.0], [BAD, BAD]),
        ([1.0, NAN, 1.0], [BAD, BAD]),
    ];
    let TestPoints { mut sph, mut cart } = points();
    for (i, (xyz, _)) in forward.iter().enumerate() {
        for (axis, v) in cart.iter_mut().zip(xyz) {
            axis[250 + i] = *v;
        }
    }
    let out = tran(&map, &cart, true, 300);
    for (i, (_, want)) in forward.iter().enumerate() {
        assert_bits("longitude", i, out[0][250 + i], want[0]);
        assert_bits("latitude", i, out[1][250 + i], want[1]);
    }

    let inverse = [
        ([BAD, 1.0], [BAD, BAD, BAD]),
        ([1.0, BAD], [BAD, BAD, BAD]),
        ([0.0, 0.0], [1.0, 0.0, 0.0]),
        ([-0.0, 0.0], [1.0, -0.0, 0.0]),
        ([0.0, -0.0], [1.0, 0.0, -0.0]),
        // C gives NaN where these are bad. A longitude that is not a number
        // is bad on input, and so makes every output bad.
        ([INF, 0.0], [BAD, BAD, 0.0]),
        ([0.0, INF], [BAD, BAD, BAD]),
        ([NAN, 0.0], [BAD, BAD, BAD]),
        ([0.0, NAN], [BAD, BAD, BAD]),
    ];
    for (i, (lonlat, _)) in inverse.iter().enumerate() {
        for (axis, v) in sph.iter_mut().zip(lonlat) {
            axis[250 + i] = *v;
        }
    }
    let out = tran(&map, &sph, false, 300);
    for (i, (_, want)) in inverse.iter().enumerate() {
        for (axis, want) in want.iter().enumerate() {
            assert_bits(
                &format!("output {}", axis + 1),
                i,
                out[axis][250 + i],
                *want,
            );
        }
    }
}

/// A zero coordinate does not change how the others are found: a point on the
/// equator has the longitude of the same direction away from it.
#[test]
fn zero_coordinate() {
    let TestPoints { mut sph, mut cart } = points();
    for i in 0..200 {
        cart[0][i + 200] = cart[0][i];
        cart[1][i + 200] = cart[1][i];
        cart[2][i] = 0.0;
        cart[2][i + 200] = 0.5;
        sph[0][i + 200] = sph[0][i];
        sph[1][i] = 0.0;
        // The cosine of this is exactly one.
        sph[1][i + 200] = 1.0e-20;
    }
    let map = SphMap::new();
    let lonlat = tran(&map, &cart, true, NP);
    let xyz = tran(&map, &sph, false, NP);
    for i in 0..200 {
        assert_bits("latitude", i, lonlat[1][i], 0.0);
        assert_bits("longitude", i, lonlat[0][i], lonlat[0][i + 200]);
        assert_bits("x", i, xyz[0][i], xyz[0][i + 200]);
        assert_bits("y", i, xyz[1][i], xyz[1][i + 200]);
        assert_bits("z", i, xyz[2][i], 0.0);
        assert_near("x", i, xyz[0][i], sph[0][i].cos(), 2.0);
        assert_near("y", i, xyz[1][i], sph[0][i].sin(), 2.0);
    }
}

/// Angles too large for the vectorized functions.
#[test]
fn large_angles() {
    let angles = vec![1.0e7, -1.0e7, 1.0e9, 1000001.0];
    let xyz = tran(
        &SphMap::new(),
        &[angles.clone(), vec![0.5; 4]],
        false,
        angles.len(),
    );
    for (i, angle) in angles.iter().enumerate() {
        assert_near("x", i, xyz[0][i], angle.cos() * 0.5f64.cos(), 4.0);
        assert_near("y", i, xyz[1][i], angle.sin() * 0.5f64.cos(), 4.0);
        assert_near("z", i, xyz[2][i], 0.5f64.sin(), 4.0);
    }
}

/// PolarLong and Invert apply to every point.
#[test]
fn attributes() {
    let mut map = SphMap::new();
    map.set_polar_long(1.5);
    let TestPoints { sph, mut cart } = points();
    let is_pole = |i: usize| i % 256 == 10;
    for i in (0..NP).filter(|&i| is_pole(i)) {
        (cart[0][i], cart[1][i]) = (0.0, 0.0);
    }
    let out = tran(&map, &cart, true, NP);
    map.invert();
    let inverted = tran(&map, &cart, false, NP);
    for i in 0..NP {
        let (lon, lat) = if is_pole(i) {
            (1.5, FRAC_PI_2.copysign(cart[2][i]))
        } else {
            (sph[0][i], sph[1][i])
        };
        assert!((out[0][i] - lon).abs() <= 1.0e-13, "longitude {i}");
        assert!((out[1][i] - lat).abs() <= 1.0e-13, "latitude {i}");
        assert_bits("inverted longitude", i, inverted[0][i], out[0][i]);
        assert_bits("inverted latitude", i, inverted[1][i], out[1][i]);
    }
}
