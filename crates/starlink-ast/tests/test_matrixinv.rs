// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Whether a matrix can be inverted does not depend on the units of its axes.
//!
//! The elements of a MatrixMap's matrix carry the units of the axes that it
//! connects. A cube with a pixel of 0.2 arcseconds and a channel of 0.25
//! nanometres has elements of order 1.0e-6 (radians) and 2.5e-10 (meters),
//! so its determinant is of order 1.0e-22, yet its inverse is as well defined
//! as that of the same cube described in nanometres.
//!
//! C ancestor: `reference/starlink-ast/ast_tester/testmatrixinv.c`, whose
//! functions are the tests here. Its options strings are typed setters, and
//! each of its reported failures is an assertion.

use ndarray::Array2;
use starlink_ast::AnyObject;
use starlink_ast::channel::{Channel, NativeChannel};
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::fitschan::{Encoding, FitsChan};
use starlink_ast::frames::FrameSet;
use starlink_ast::mappings::rebin::{
    RebinInput, RebinOutput, RebinSeqFlags, RebinSeqOptions, Spread, rebin_seq,
};
use starlink_ast::mappings::resample::{
    Interp, ResampleFlags, ResampleInput, ResampleOptions, ResampleOutput, resample,
};
use starlink_ast::mappings::{
    ChebyMap, CmpMap, Composition, DynMapping, Mapping, MatrixMap, PermMap, PolyMap, PolyTerm,
    ShiftMap, SplineMap, UnitMap,
};

/// The greatest acceptable error in a recovered pixel position.
const PIXTOL: f64 = 1.0e-6;

/// The greatest acceptable error in a world coordinate found from a header
/// that has been written and read back, as a fraction of the range of the
/// axis. CRPIX is written to the nearest millionth of a pixel, which is less
/// than this fraction of the range of any axis used here.
const WORLDTOL: f64 = 1.0e-7;

/// The rounding error allowed in a world coordinate, as a fraction of its
/// value.
const ROUNDTOL: f64 = 1.0e-14;

/// One position through `map`.
fn tran(map: &dyn Mapping, point: &[f64], forward: bool) -> Vec<f64> {
    let columns: Vec<&[f64]> = point.chunks(1).collect();
    map.transform(&PointSet::from_columns(&columns).unwrap(), forward)
        .unwrap()
        .point(0)
        .to_vec()
}

/// The grid of 27 pixel positions the checks use, cut or extended to `n`
/// axes, any axis after the third being 1.
fn pixels(n: usize) -> impl Iterator<Item = Vec<f64>> {
    (0..27).map(move |k| {
        let mut p = vec![
            1.0 + 19.5 * f64::from(k % 3),
            1.0 + 9.5 * f64::from((k / 3) % 3),
            1.0 + 49.5 * f64::from(k / 9),
        ];
        p.resize(n, 1.0);
        p
    })
}

/// Read a FrameSet from a list of cards.
fn read_cards<S: AsRef<str>>(cards: &[S]) -> FrameSet {
    let mut fc = FitsChan::new().unwrap();
    for card in cards {
        fc.put_fits(card.as_ref(), false).unwrap();
    }
    fc.clear_card().unwrap();
    match fc.read().unwrap() {
        Some(AnyObject::FrameSet(fs)) => fs,
        other => panic!("not a FrameSet: {other:?}"),
    }
}

/// Check that a Mapping from pixels has an inverse and that it recovers a
/// grid of pixel positions.
fn check_inverse(test: &str, map: &dyn Mapping) {
    assert!(
        map.has_inverse(),
        "{test}: there is no inverse transformation"
    );
    for pixel in pixels(map.nin()) {
        let back = tran(map, &tran(map, &pixel, true), false);
        for (b, p) in back.iter().zip(&pixel) {
            assert!(
                (b - p).abs() <= PIXTOL,
                "{test}: the inverse gives {back:?}, not {pixel:?}"
            );
        }
    }
}

/// Write a FrameSet as FITS-WCS, read it back, and find the ways in which the
/// result does not give the original world coordinates. Pixel axes that the
/// original does not have are given the value 1. The difference on each WCS
/// axis is compared with the range of values on that axis, or with the
/// rounding error in the values if the axis is degenerate.
fn write_errors(fs: &FrameSet) -> Vec<String> {
    let (nin, nout) = (fs.nin(), fs.nout());
    let mut fc = FitsChan::new().unwrap();
    fc.set_encoding(Encoding::FitsWcs);
    match fc.write(&AnyObject::FrameSet(fs.clone())) {
        Ok(1) => (),
        other => return vec![format!("the FrameSet could not be written: {other:?}")],
    }
    fc.clear_card().unwrap();
    let fs2 = match fc.read() {
        Ok(Some(AnyObject::FrameSet(fs2))) if (fs2.nin(), fs2.nout()) == (nout, nout) => fs2,
        Err(e) => return vec![format!("the header written cannot be read back: {e:?}")],
        Ok(_) => return vec!["the header written cannot be read back".into()],
    };

    let mut lo = vec![f64::INFINITY; nout];
    let mut hi = vec![f64::NEG_INFINITY; nout];
    let mut worst = vec![0.0_f64; nout];
    for mut pixel in pixels(nin) {
        let out = tran(fs, &pixel, true);
        pixel.resize(nout, 1.0);
        let out2 = tran(&fs2, &pixel, true);
        for i in 0..nout {
            lo[i] = lo[i].min(out[i]);
            hi[i] = hi[i].max(out[i]);
            let error = (out2[i] - out[i]).abs();
            if error.is_nan() || error > worst[i] {
                worst[i] = error;
            }
        }
    }
    (0..nout)
        .filter(|&i| {
            let tol = WORLDTOL * (hi[i] - lo[i]) + ROUNDTOL * hi[i].abs();
            worst[i].is_nan() || worst[i] > tol
        })
        .map(|i| {
            format!(
                "the header written is wrong by {:.2e} on axis {}, which has a range of {:.2e}",
                worst[i],
                i + 1,
                hi[i] - lo[i]
            )
        })
        .collect()
}

/// Check that a FrameSet written as FITS-WCS and read back gives the original
/// world coordinates.
fn check_write(test: &str, fs: &FrameSet) {
    let errors = write_errors(fs);
    assert!(errors.is_empty(), "{test}: {}", errors.join("; "));
}

/// The spectral axis of a cube: its CTYPE, CUNIT, CRVAL and CDELT.
type Spectral = (&'static str, &'static str, f64, f64);

/// A cube rotated by 30 degrees on the sky, with square pixels of the given
/// size in degrees and the given spectral axis. The spectral axis is FITS
/// axis `spec`, and the sky axes are the other two.
fn cube(pixel: f64, spec: usize, (ctype, cunit, crval, cdelt): Spectral) -> FrameSet {
    let lon = if spec == 1 { 2 } else { 1 };
    let lat = if spec == 3 { 2 } else { 3 };
    read_cards(&[
        format!("CTYPE{lon}  = 'RA---TAN'"),
        format!("CTYPE{lat}  = 'DEC--TAN'"),
        format!("CTYPE{spec}  = '{ctype}'"),
        format!("CUNIT{lon}  = 'deg'"),
        format!("CUNIT{lat}  = 'deg'"),
        format!("CUNIT{spec}  = '{cunit}'"),
        format!("CRPIX{lon}  = 20.5"),
        format!("CRPIX{lat}  = 10.5"),
        format!("CRPIX{spec}  = 50.0"),
        format!("CRVAL{lon}  = 150.125"),
        format!("CRVAL{lat}  = 2.2"),
        format!("CRVAL{spec}  = {crval:E}"),
        format!("CDELT{lon}  = {:E}", -pixel),
        format!("CDELT{lat}  = {pixel:E}"),
        format!("CDELT{spec}  = {cdelt:E}"),
        format!("PC{lon}_{lon}   = 0.866025403784439"),
        format!("PC{lon}_{lat}   = -0.5"),
        format!("PC{lat}_{lon}   = 0.5"),
        format!("PC{lat}_{lat}   = 0.866025403784439"),
        "RADESYS = 'ICRS'".into(),
        "SPECSYS = 'BARYCENT'".into(),
        "DATE-OBS= '2026-01-15T03:00:00'".into(),
    ])
}

/// Call `check` on the same cube with its spectral axis in different units,
/// on each axis, with pixels of three sizes. The energies in joules are the
/// photon energies of the wavelengths.
fn each_cube(check: impl Fn(&str, &FrameSet)) {
    let spectral: [Spectral; 4] = [
        ("WAVE", "m", 6.563e-7, 2.5e-10),
        ("WAVE", "nm", 656.3, 0.25),
        ("FREQ", "Hz", 4.5679e14, -1.74e11),
        ("ENER", "J", 3.02675e-19, -1.153e-22),
    ];
    for spec in spectral {
        for pixel in [2.778e-4, 5.556e-5, 1.111e-6] {
            for axis in 1..=3 {
                let test = format!(
                    "{} cube in {} on axis {axis}, pixel {pixel} deg",
                    spec.0, spec.1
                );
                check(&test, &cube(pixel, axis, spec));
            }
        }
    }
}

#[test]
fn a_rotated_cube_has_an_inverse_whatever_its_spectral_unit() {
    each_cube(|test, fs| check_inverse(test, fs));
}

#[test]
fn a_rotated_cube_is_written_whatever_its_spectral_unit() {
    each_cube(check_write);
}

/// An integral-field image: the wavelength depends on both pixel axes.
const IFU: [&str; 17] = [
    "WCSAXES = 3",
    "CTYPE1  = 'RA---TAN'",
    "CTYPE2  = 'DEC--TAN'",
    "CTYPE3  = 'WAVE'",
    "CUNIT3  = 'm'",
    "CRPIX1  = 20.5",
    "CRPIX2  = 10.5",
    "CRVAL1  = 150.125",
    "CRVAL2  = 2.2",
    "CRVAL3  = 6.563E-7",
    "CDELT1  = -5.556E-5",
    "CDELT2  = 5.556E-5",
    "CDELT3  = 2.5E-10",
    "PC3_1   = 1.0",
    "PC3_2   = 0.2",
    "RADESYS = 'ICRS'",
    "SPECSYS = 'BARYCENT'",
];

/// A cube with a fourth WCS axis that depends on the third pixel axis, so
/// that the missing column of the matrix has to be found from the other
/// three.
const FOUR: [&str; 21] = [
    "WCSAXES = 4",
    "CTYPE1  = 'RA---TAN'",
    "CTYPE2  = 'DEC--TAN'",
    "CTYPE3  = 'WAVE'",
    "CTYPE4  = 'OFFSET'",
    "CUNIT3  = 'm'",
    "CUNIT4  = 'm'",
    "CRPIX1  = 20.5",
    "CRPIX2  = 10.5",
    "CRPIX3  = 50.0",
    "CRVAL1  = 150.125",
    "CRVAL2  = 2.2",
    "CRVAL3  = 6.563E-7",
    "CRVAL4  = 0.0",
    "CDELT1  = -1.111E-6",
    "CDELT2  = 1.111E-6",
    "CDELT3  = 2.5E-10",
    "CDELT4  = 1.0E-10",
    "PC4_3   = 1.0",
    "RADESYS = 'ICRS'",
    "SPECSYS = 'BARYCENT'",
];

#[test]
fn an_integral_field_image_has_an_inverse_and_is_written() {
    let fs = read_cards(&IFU);
    check_inverse("integral-field image", &fs);
    check_write("integral-field image", &fs);
}

#[test]
fn a_cube_with_four_wcs_axes_has_an_inverse_and_is_written() {
    let fs = read_cards(&FOUR);
    check_inverse("cube with four WCS axes", &fs);
    check_write("cube with four WCS axes", &fs);
}

/// An integral-field image in which the spectral axis varies across the image
/// at an angle to the pixel axes, with and without a rotation on the sky. The
/// header written has a third pixel axis, and the matrix elements for that
/// must not be so large that the others on the same row are lost.
#[test]
fn a_tilted_integral_field_image_is_written_whatever_its_spectral_unit() {
    let spectral: [Spectral; 5] = [
        ("WAVE", "m", 6.563e-7, 2.5e-10),
        ("WAVE", "nm", 656.3, 0.25),
        ("FREQ", "Hz", 4.5679e14, -1.74e11),
        ("FREQ", "Hz", 1.4e9, 1.0e4),
        ("ENER", "J", 3.02675e-19, -1.153e-22),
    ];
    let mut images = 0;
    let mut failures = Vec::new();
    for (ctype, cunit, crval, cdelt) in spectral {
        for pixel in [2.778e-4, 5.556e-5, 1.111e-6] {
            for (c, s) in [(1.0, 0.0), (0.8, 0.6)] {
                for tilt in [[1.0, 0.2], [0.23, -0.028], [-0.6, 1.3], [0.0, 1.0]] {
                    let fs = read_cards(&[
                        "NAXIS   = 2".into(),
                        "NAXIS1  = 40".into(),
                        "NAXIS2  = 20".into(),
                        "WCSAXES = 3".into(),
                        "CTYPE1  = 'RA---TAN'".into(),
                        "CTYPE2  = 'DEC--TAN'".into(),
                        format!("CTYPE3  = '{ctype}'"),
                        format!("CUNIT3  = '{cunit}'"),
                        "CRPIX1  = 20.5".into(),
                        "CRPIX2  = 10.5".into(),
                        "CRVAL1  = 150.125".into(),
                        "CRVAL2  = 2.2".into(),
                        format!("CRVAL3  = {crval:E}"),
                        format!("CDELT1  = {:E}", -pixel),
                        format!("CDELT2  = {pixel:E}"),
                        format!("CDELT3  = {cdelt:E}"),
                        format!("PC1_1   = {c:E}"),
                        format!("PC1_2   = {:E}", -s),
                        format!("PC2_1   = {s:E}"),
                        format!("PC2_2   = {c:E}"),
                        format!("PC3_1   = {:E}", tilt[0]),
                        format!("PC3_2   = {:E}", tilt[1]),
                        "RADESYS = 'ICRS'".into(),
                        "SPECSYS = 'BARYCENT'".into(),
                    ]);
                    images += 1;
                    failures.extend(write_errors(&fs).into_iter().map(|e| {
                        format!(
                            "{ctype} image in {cunit} from {crval:e}, pixel {pixel:e} deg, tilt \
                             {tilt:?}, rotation ({c}, {s}): {e}"
                        )
                    }));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures in {images} images\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// The path of a fixture.
fn fixture(name: &str) -> String {
    format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// A fixture that has more WCS axes than pixel axes: an integral-field image.
#[test]
fn an_integral_field_fixture_is_written() {
    let mut fc = FitsChan::new().unwrap();
    fc.set_source_file(&fixture("ifu.head")).unwrap();
    fc.clear_card().unwrap();
    let Some(AnyObject::FrameSet(fs)) = fc.read().unwrap() else {
        panic!("ifu.head: the fixture cannot be read");
    };
    check_write("ifu.head", &fs);
}

/// A fixture that has more WCS axes than pixel axes, one of which is degenerate.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn a_fixture_with_degenerate_axes_is_written() {
    let mut ch = NativeChannel::new();
    ch.set_source_file(&fixture("wcsconv/inputs/degen1.ast"));
    let Some(AnyObject::FrameSet(fs)) = ch.read().unwrap() else {
        panic!("degen1.ast: the fixture cannot be read");
    };
    check_write("degen1.ast", &fs);
}

/// A rotation followed by a scaling into radians and meters. Both have an
/// inverse, so the CmpMap does, and so must its simplification.
#[test]
fn simplifying_two_matrixmaps_keeps_the_inverse() {
    let rotation = matrix(&[0.8, -0.6, 0.0, 0.6, 0.8, 0.0, 0.0, 0.0, 1.0]);
    let scale = MatrixMap::diagonal(3, 3, &[-9.7e-7, 9.7e-7, 2.5e-10]).unwrap();
    let map = CmpMap::new(Box::new(rotation), Box::new(scale), Composition::Series).unwrap();
    check_inverse("rotation and scaling", &map);
    let simple = <dyn Mapping>::simplify(&map).unwrap();
    assert!(
        simple.as_any().is::<MatrixMap>(),
        "the MatrixMaps did not merge"
    );
    check_inverse("simplified rotation and scaling", simple.as_ref());
}

/// The MatrixMap of a square matrix given by rows.
fn matrix(elements: &[f64]) -> MatrixMap {
    let n = elements.len().isqrt();
    MatrixMap::new(Array2::from_shape_vec((n, n), elements.to_vec()).unwrap()).unwrap()
}

/// The rounding error in an element of the product of a matrix and its
/// inverse is a small fraction of the terms that are added to form it, and
/// these may be many orders of magnitude larger than the diagonal elements if
/// the axes have different units. The two matrices belong to different
/// MatrixMaps, as they do when two arrays are aligned, and the elements of the
/// second one may have been rounded, as in a FITS header.
#[test]
fn a_matrix_cancels_with_its_inverse_whatever_its_units() {
    for i in 0..10 {
        let (a, b) = (0.1 + 0.37 * f64::from(i), 0.2 + 0.41 * f64::from(i));
        for unit in [1.0, 1.0e-3, 1.0e-6, 1.0e-9, 1.0e-12] {
            #[rustfmt::skip]
            let m1 = [
                a.cos(), -a.sin(), 0.0,
                a.sin() * b.cos(), a.cos() * b.cos(), -b.sin(),
                a.sin() * b.sin() * unit, a.cos() * b.sin() * unit, b.cos() * unit,
            ];
            for rounded in [false, true] {
                let m2 = if rounded {
                    m1.map(|v| format!("{v:.13e}").parse().unwrap())
                } else {
                    m1
                };
                let map1 = matrix(&m1);
                let mut map2 = matrix(&m2);
                map2.invert();
                for (first, second) in [(&map1, &map2), (&map2, &map1)] {
                    assert!(
                        merged(first, second).as_any().is::<UnitMap>(),
                        "matrix {i} with a unit of {unit:e}, rounded: {rounded}"
                    );
                }
            }
        }
    }
}

/// A rotation of the sky by a few milliarcseconds may be a large part of a
/// pixel, or many pixels, although it is only about 1.0e-8 radians.
#[test]
fn a_very_small_rotation_is_kept() {
    let rotation = |t: f64| matrix(&[t.cos(), -t.sin(), t.sin(), t.cos()]);
    for t in [1.0e-6, 1.0e-8, 1.0e-10, 1.0e-12] {
        let created = rotation(t);
        let simplified = <dyn Mapping>::simplify(&created).unwrap();
        let two = merged(&rotation(0.7 + t), &rotation(-0.7));
        let maps: [(&str, &dyn Mapping); 3] = [
            ("created", &created),
            ("simplified", simplified.as_ref()),
            ("merged", two.as_ref()),
        ];
        for (what, map) in maps {
            let out = tran(map, &[0.0, 1.0], true);
            assert!(
                (out[0] + t.sin()).abs() < 1.0e-15,
                "a rotation by {t:e} is lost when the MatrixMap is {what}"
            );
        }
    }
}

/// One axis of the matrix is fed with a constant, and contributes to another
/// axis that has small units. Swapping the PermMap that supplies the constant
/// with the MatrixMap would lose that contribution. The PermMap is used both
/// before the MatrixMap and, when inverted, after it.
#[test]
fn simplifying_a_matrixmap_fed_with_a_constant_keeps_its_contribution() {
    for s in [1.0, 1.0e-9, 1.0e-17, 1.0e-23, 1.0e-30] {
        for inverse in [false, true] {
            let mut perm = PermMap::new(&[1, 2], &[1, 2, -1], &[4.7]).unwrap();
            let mut mm = matrix(&[1.0, 0.0, 0.0, 0.0, -3.9 * s, 1.7 * s, 0.0, 0.0, 0.6]);
            let series =
                |a: DynMapping, b: DynMapping| CmpMap::new(a, b, Composition::Series).unwrap();
            let map = if inverse {
                perm.invert();
                mm.invert();
                let mut map = series(Box::new(mm), Box::new(perm));
                map.invert();
                map
            } else {
                series(Box::new(perm), Box::new(mm))
            };
            let input = [12.0, 3.0];
            let out = tran(&map, &input, true);
            let simple = <dyn Mapping>::simplify(&map).unwrap();
            for (got, want) in tran(simple.as_ref(), &input, true).iter().zip(&out) {
                assert!(
                    (got - want).abs() <= 1.0e-12 * want.abs(),
                    "a matrix scaled by {s:e}, inverted: {inverse}: {got} for {want}"
                );
            }
        }
    }
}

/// The simplification of two MatrixMaps in series.
fn merged(first: &MatrixMap, second: &MatrixMap) -> DynMapping {
    let map = CmpMap::new(
        Box::new(first.clone()),
        Box::new(second.clone()),
        Composition::Series,
    )
    .unwrap();
    <dyn Mapping>::simplify(&map).unwrap()
}

/// Matrices from world coordinates to pixels, in which the columns carry the
/// units. In the first, the first row couples a sky axis in radians to an
/// energy in joules. The others describe an image with pixels of 0.2
/// arcseconds and 1 meV, in which the energy in joules is mixed with one sky
/// axis, and the same image with the axes in another order. They contain
/// zeros, so scaling each row and then each column by its largest element does
/// not remove the units.
#[test]
fn a_matrix_whose_inputs_have_different_units_has_an_inverse() {
    let cases = [
        (
            [1.0e6, 0.0, 8.7e21, 0.0, -1.0e6, 0.0, 2.0e5, 0.0, 8.7e21],
            [3.0e-6, 2.0e-6, 1.0e-21],
        ),
        (
            [6.2e21, 1.0e6, 0.0, 6.2e21, -1.0e6, 0.0, 0.0, 1.0e6, 1.0e6],
            [1.0e-21, 3.0e-6, 2.0e-6],
        ),
        (
            [1.0e6, 1.0e6, 0.0, 0.0, -1.0e6, 6.2e21, 0.0, 1.0e6, 6.2e21],
            [3.0e-6, 2.0e-6, 1.0e-21],
        ),
    ];
    for (elements, input) in cases {
        let mm = matrix(&elements);
        assert!(mm.has_inverse(), "{elements:?}");
        let back = tran(&mm, &tran(&mm, &input, true), false);
        for (b, x) in back.iter().zip(input) {
            assert!((b - x).abs() <= 1.0e-9 * x, "{elements:?}: {back:?}");
        }
    }
}

/// The first world axis depends only on the first pixel axis, so the position
/// on that pixel axis must not depend on the second world axis. The values on
/// the second world axis are 1.0e15 times larger than its pixels, so a
/// rounding error in the inverse matrix could be significant.
#[test]
fn an_inverse_does_not_connect_unrelated_axes() {
    let mm = matrix(&[
        0.0011434105703382626,
        0.0,
        -5.744333940281236e-15,
        5.744333940281236e-15,
    ]);
    assert_eq!(tran(&mm, &[0.0, 4.4], false)[0], 0.0);
}

/// Matrices that are singular, at several scales.
#[test]
fn a_singular_matrix_has_no_inverse_at_any_scale() {
    let matrices = [
        [1.0, 2.0, 3.0, 2.0, 4.0, 6.0, 1.0, 0.0, 1.0],
        [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0],
        [0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9],
        [1.0, 2.0, 3.0, 0.0, 0.0, 0.0, 4.0, 5.0, 7.0],
        [1.0, 0.0, 3.0, 2.0, 0.0, 5.0, 4.0, 0.0, 7.0],
        [1.0, 3.0, 0.0, 1.0 / 3.0, 1.0, 0.0, 0.0, 1.0, 1.0],
        [0.1, 0.0, 0.0, 0.3, 0.0, 0.0, 0.7, 0.1, 0.3],
    ];
    for elements in matrices {
        for scale in [1.0, 1.0e-3, 1.0e-6, 1.0e-20, 1.0e20] {
            assert!(
                !matrix(&elements.map(|v| v * scale)).has_inverse(),
                "{elements:?} at scale {scale:e} has an inverse"
            );
        }
    }
}

/// The terms of a PolyMap or ChebyMap from rows of a coefficient, a 1-based
/// output and a power for each input.
fn terms(nin: usize, rows: &[f64]) -> Vec<PolyTerm> {
    rows.chunks(2 + nin)
        .map(|c| PolyTerm {
            coeff: c[0],
            out_axis: c[1] as usize,
            powers: c[2..].iter().map(|&p| p as usize).collect(),
        })
        .collect()
}

/// A PolyMap with as many outputs as inputs, whose inverse is iterative.
fn iterative_polymap(n: usize, rows: &[f64]) -> PolyMap {
    let mut pm = PolyMap::new(n, n, &terms(n, rows), None).unwrap();
    pm.set_iter_inverse(true).unwrap();
    pm.set_niter_inverse(20);
    pm.set_tol_inverse(1.0e-10).unwrap();
    pm
}

/// Factors by which the outputs of a PolyMap or SplineMap may be multiplied
/// without changing its iterative inverse.
const SCALES: [f64; 7] = [1.0, 1.0e-6, 1.0e-11, 1.0e-20, 1.0e-120, 1.0e6, 1.0e120];

/// The coefficients of a distorted image whose outputs are scaled by `s`.
fn distorted(s: f64) -> PolyMap {
    #[rustfmt::skip]
    let rows = [
        s,          1.0, 1.0, 0.0,
        0.3 * s,    1.0, 0.0, 1.0,
        1.0e-4 * s, 1.0, 2.0, 0.0,
        -0.3 * s,   2.0, 1.0, 0.0,
        s,          2.0, 0.0, 1.0,
        2.0e-4 * s, 2.0, 1.0, 1.0,
    ];
    iterative_polymap(2, &rows)
}

#[test]
fn a_polymaps_iterative_inverse_does_not_depend_on_its_units() {
    // A distorted cube with sky axes in radians and wavelength in meters.
    #[rustfmt::skip]
    let cube = [
        5.0e-6,  1.0, 1.0, 0.0, 0.0,
        2.0e-6,  1.0, 0.0, 1.0, 0.0,
        1.0e-9,  1.0, 2.0, 0.0, 0.0,
        -2.0e-6, 2.0, 1.0, 0.0, 0.0,
        5.0e-6,  2.0, 0.0, 1.0, 0.0,
        6.0e-7,  3.0, 0.0, 0.0, 0.0,
        1.0e-12, 3.0, 1.0, 0.0, 0.0,
        5.0e-11, 3.0, 0.0, 0.0, 1.0,
    ];
    check_inverse(
        "PolyMap in radians and meters",
        &iterative_polymap(3, &cube),
    );
    for s in SCALES {
        check_inverse(&format!("PolyMap scaled by {s:e}"), &distorted(s));
    }
}

#[test]
fn a_bad_output_of_a_polymap_has_no_input_position() {
    for s in SCALES {
        let poly = distorted(s);
        for bad in [[BAD_VALUE, 5.0 * s], [5.0 * s, BAD_VALUE]] {
            assert_eq!(
                tran(&poly, &bad, false),
                [BAD_VALUE; 2],
                "scaled by {s:e}, output {bad:?}"
            );
        }
    }
}

#[test]
fn a_splinemaps_iterative_inverse_does_not_depend_on_its_units() {
    let knots = |top: f64| vec![0.0, 0.0, 0.0, 0.0, top, top, top, top];
    for s in SCALES {
        // The first coefficients of each pair are those of a linear function.
        let (mut cu, mut cv) = (Vec::new(), Vec::new());
        for i in 0..4 {
            for j in 0..4 {
                let (i, j) = (f64::from(i), f64::from(j));
                let (x, y) = (40.0 * i / 3.0, 20.0 * j / 3.0);
                cu.push(s * (x + 0.3 * y + 1.0e-3 * i * i));
                cv.push(s * (y - 0.3 * x + 2.0e-3 * i * j));
            }
        }
        let mut spline = SplineMap::new(4, 4, 4, 4, knots(40.0), knots(20.0), cu, cv).unwrap();
        spline.set_inv_niter(20);
        spline.set_inv_tol(1.0e-10);
        check_inverse(&format!("SplineMap scaled by {s:e}"), &spline);
    }
}

/// If the outputs of a PolyMap are not independent, its Jacobian is singular
/// everywhere, and no position has an inverse.
#[test]
fn a_polymap_with_dependent_outputs_has_no_input_positions() {
    for n in 2..=4 {
        for scale in [1.0, 1.0e-6, 1.0e-20, 1.0e-120, 1.0e120] {
            // The last output is the sum of the others.
            let element = |i: usize, j: usize| {
                if j == i { 0.7 } else { 0.1 * (j as f64 + 1.0) }
            };
            let mut rows = Vec::new();
            for i in 0..n {
                for j in 0..n {
                    let v = if i == n - 1 {
                        (0..n - 1).fold(0.0, |sum, k| sum + element(k, j))
                    } else {
                        element(i, j)
                    };
                    rows.extend([v * scale, i as f64 + 1.0]);
                    rows.extend((0..n).map(|k| f64::from(u8::from(k == j))));
                }
            }
            let mut map = PolyMap::new(n, n, &terms(n, &rows), None).unwrap();
            map.set_iter_inverse(true).unwrap();
            let input: Vec<f64> = (0..n).map(|i| 3.0 + i as f64).collect();
            assert_eq!(
                tran(&map, &tran(&map, &input, true), false),
                vec![BAD_VALUE; n],
                "{n}-D PolyMap scaled by {scale:e}"
            );
        }
    }
}

/// The Jacobian of this ChebyMap is singular at the middle of its box, where
/// the iterative inverse starts. That is recognized whatever the ratio
/// between the units of the two outputs.
#[test]
fn a_chebymaps_singular_start_is_recognized_whatever_its_units() {
    for k in 1..=12 {
        let k = f64::from(k);
        #[rustfmt::skip]
        let rows = [
            0.3,      1.0, 1.0, 0.0,
            0.7,      1.0, 0.0, 1.0,
            -0.1,     1.0, 2.0, 0.0,
            0.3 * k,  2.0, 1.0, 0.0,
            0.7 * k,  2.0, 0.0, 1.0,
            -0.1 * k, 2.0, 0.0, 2.0,
        ];
        let mut map = ChebyMap::new(
            2,
            2,
            &terms(2, &rows),
            None,
            &[0.0, 0.0],
            &[40.0, 20.0],
            None,
            None,
        )
        .unwrap();
        map.set_iter_inverse(true).unwrap();
        map.set_niter_inverse(50);
        map.set_tol_inverse(1.0e-10).unwrap();
        let out = tran(&map, &[33.0, 17.0], true);
        let back = tran(&map, &out, false);
        assert!(
            !back.contains(&BAD_VALUE),
            "output 2 scaled by {k}: the inverse was not found"
        );
        let out2 = tran(&map, &back, true);
        assert!(
            (out2[0] - out[0]).abs() <= 1.0e-8 && (out2[1] - out[1]).abs() <= 1.0e-8 * k,
            "output 2 scaled by {k}: the inverse is wrong"
        );
    }
}

/// A 3-D rotation and scaling by `s`, then a shift that puts the pixels of
/// the fine grid on both sides of a boundary between two coarse pixels.
fn fine_to_coarse(s: f64) -> CmpMap {
    let rotation = matrix(&[0.8 * s, 0.6 * s, 0.0, -0.6 * s, 0.8 * s, 0.0, 0.0, 0.0, s]);
    let shift = ShiftMap::new(vec![0.5, 0.5, 0.0]).unwrap();
    CmpMap::new(Box::new(rotation), Box::new(shift), Composition::Series).unwrap()
}

const FINE: ([i64; 3], [i64; 3], usize) = ([1; 3], [8; 3], 8 * 8 * 8);
const COARSE: ([i64; 3], [i64; 3], usize) = ([-20; 3], [20; 3], 41 * 41 * 41);

/// Flux is conserved by multiplying by the determinant of the matrix that
/// relates the two grids, which is tiny if one is much finer than the other.
/// A coarse pixel has the volume of `1/s**3` fine pixels, so has that many
/// times the value of each.
#[test]
fn rebinning_conserves_flux_whatever_the_ratio_of_the_pixel_sizes() {
    for s in [1.0, 1.0e-3, 1.0e-7, 1.0e-9] {
        let fine = vec![1.0; FINE.2];
        let mut coarse = vec![0.0; COARSE.2];
        let mut weights = vec![0.0; COARSE.2];
        let mut nused = 0;
        rebin_seq(
            &fine_to_coarse(s),
            Some(&RebinInput {
                lbnd: &FINE.0,
                ubnd: &FINE.1,
                region_lbnd: &FINE.0,
                region_ubnd: &FINE.1,
                data: &fine,
                var: None,
            }),
            &mut RebinOutput {
                lbnd: &COARSE.0,
                ubnd: &COARSE.1,
                data: &mut coarse,
                var: None,
            },
            Some(&mut weights),
            Some(&mut nused),
            &RebinSeqOptions {
                spread: Spread::Nearest,
                params: &[],
                flags: RebinSeqFlags {
                    rebin_init: true,
                    rebin_end: true,
                    conserve_flux: true,
                    ..RebinSeqFlags::default()
                },
                tol: 0.1,
                maxpix: 100,
                wlim: 0.0,
            },
            BAD_VALUE,
        )
        .unwrap_or_else(|e| panic!("scale {s:e}: {e}"));
        let good: Vec<f64> = coarse.into_iter().filter(|&v| v != BAD_VALUE).collect();
        assert!(!good.is_empty(), "scale {s:e}: every pixel is bad");
        for v in good {
            assert!((v * s * s * s - 1.0).abs() <= 1.0e-6, "scale {s:e}: {v}");
        }
    }
}

/// In the other direction, a fine pixel has `s**3` of the value of the coarse
/// pixel that it falls in.
#[test]
fn resampling_conserves_flux_whatever_the_ratio_of_the_pixel_sizes() {
    for s in [1.0, 1.0e-3, 1.0e-7, 1.0e-9] {
        let coarse = vec![1.0; COARSE.2];
        let mut fine = vec![0.0; FINE.2];
        let mut map = fine_to_coarse(s);
        map.invert();
        resample(
            &map,
            &ResampleInput {
                lbnd: &COARSE.0,
                ubnd: &COARSE.1,
                data: &coarse,
                var: None,
            },
            &mut ResampleOutput {
                lbnd: &FINE.0,
                ubnd: &FINE.1,
                region_lbnd: &FINE.0,
                region_ubnd: &FINE.1,
                data: &mut fine,
                var: None,
            },
            &ResampleOptions {
                interp: Interp::Nearest,
                params: &[],
                flags: ResampleFlags {
                    conserve_flux: true,
                    ..ResampleFlags::default()
                },
                tol: 0.1,
                maxpix: 100,
            },
            BAD_VALUE,
        )
        .unwrap_or_else(|e| panic!("scale {s:e}: {e}"));
        for v in fine {
            assert!((v / (s * s * s) - 1.0).abs() <= 1.0e-6, "scale {s:e}: {v}");
        }
    }
}

/// A quadratic Mapping is fitted exactly, whatever the size of the region
/// and however far it is from the origin.
#[test]
fn a_quadratic_fit_does_not_depend_on_the_size_or_origin_of_the_region() {
    for h in [10.0, 1.0e-3, 1.0e-6, 1.0e6] {
        for offset in [0.0, 10.0, 1.0e3, 1.0e4] {
            let test = format!("a region of {h:e} at {offset:e} times its size");
            let x0 = h * offset;
            let y0 = -0.5 * x0;
            #[rustfmt::skip]
            let rows = [
                1.0 / h,       1.0, 1.0, 0.0,
                0.2 / h,       1.0, 0.0, 1.0,
                0.1 / (h * h), 1.0, 2.0, 0.0,
                1.0 / h,       2.0, 0.0, 1.0,
                0.1 / (h * h), 2.0, 1.0, 1.0,
                0.3 / (h * h), 2.0, 0.0, 2.0,
            ];
            let map = CmpMap::new(
                Box::new(ShiftMap::new(vec![-x0, -y0]).unwrap()),
                Box::new(PolyMap::new(2, 2, &terms(2, &rows), None).unwrap()),
                Composition::Series,
            )
            .unwrap();
            let fit = map
                .quad_approx([x0 - h, y0 - h], [x0 + h, y0 + h], 10, 10)
                .unwrap();
            assert!(fit.fitted, "{test}: there is no fit");
            assert!(fit.rms <= 1.0e-6, "{test}: RMS residual {}", fit.rms);
            for i in 0..25 {
                let x = x0 + 0.5 * h * f64::from(i % 5 - 2);
                let y = y0 + 0.5 * h * f64::from(i / 5 - 2);
                let out = tran(&map, &[x, y], true);
                for (f, want) in fit.coeffs.chunks(6).zip(out) {
                    let got =
                        f[0] + f[1] * x + f[2] * y + f[3] * x * y + f[4] * x * x + f[5] * y * y;
                    assert!((got - want).abs() <= 1.0e-6, "{test}: {got}, not {want}");
                }
            }
        }
    }
}
