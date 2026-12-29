// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The units of celestial axes in FITS headers.
//!
//! The CUNIT keywords of a celestial axis give the units of its CRVAL, CDELT
//! and CD keywords, which are converted to degrees. A header is always written
//! in degrees, and must not keep the units of an older header.
//!
//! C ancestor: `reference/starlink-ast/ast_tester/testfitschan.c`, functions
//! `testcelestialunits`, `testtabunits` and `testunitsoverwritten`. The
//! headers and the tolerance are C's.

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::error::ErrorCode;
use starlink_ast::frames::{BasicFrameBuilder, FrameRef, FrameSet, SkyFrame};
use starlink_ast::mappings::{CmpMap, Composition, LutMap, Mapping};
use starlink_ast::{AnyObject, Channel, Encoding, FitsChan};

const SIZE: &[&str] = &[
    "NAXIS   = 2",
    "NAXIS1  = 100",
    "NAXIS2  = 100",
    "CRPIX1  = 50",
    "CRPIX2  = 50",
    "RADESYS = 'ICRS'",
];
const TAN: &[&str] = &["CTYPE1  = 'RA---TAN'", "CTYPE2  = 'DEC--TAN'"];
const DEG: &[&str] = &[
    "CRVAL1  = 10",
    "CRVAL2  = 20",
    "CDELT1  = -0.001",
    "CDELT2  = 0.001",
];
/// The values of [`DEG`] in arcseconds.
const ARCSEC: &[&str] = &[
    "CRVAL1  = 36000",
    "CRVAL2  = 72000",
    "CDELT1  = -3.6",
    "CDELT2  = 3.6",
    "CUNIT1  = 'arcsec'",
    "CUNIT2  = 'arcsec'",
];
/// The values of [`DEG`] with the latitude axis in arcseconds.
const MIXED: &[&str] = &[
    "CRVAL1  = 10",
    "CRVAL2  = 72000",
    "CDELT1  = -0.001",
    "CDELT2  = 3.6",
    "CUNIT2  = 'arcsec'",
];
/// An alternate description in arcseconds, of the image that [`SIZE`],
/// [`TAN`] and [`DEG`] describe.
const ALTERNATE: &[&str] = &[
    "CRPIX1A = 50",
    "CRPIX2A = 50",
    "CTYPE1A = 'RA---TAN'",
    "CTYPE2A = 'DEC--TAN'",
    "CRVAL1A = 36000",
    "CRVAL2A = 72000",
    "CDELT1A = -3.6",
    "CDELT2A = 3.6",
    "CUNIT1A = 'arcsec'",
    "CUNIT2A = 'arcsec'",
];

/// Append cards to a FitsChan and rewind it.
fn put(fc: &mut FitsChan, cards: &[&[&str]]) {
    for card in cards.iter().flat_map(|c| c.iter()) {
        fc.put_fits(card, false).unwrap();
    }
    fc.clear_card().unwrap();
}

/// An empty FitsChan with the given encoding.
fn fitschan(encoding: Encoding) -> FitsChan {
    let mut fc = FitsChan::new().unwrap();
    fc.set_encoding(encoding);
    fc
}

/// The FrameSet in a FitsChan, read from its start.
fn read(fc: &mut FitsChan) -> FrameSet {
    fc.clear_card().unwrap();
    match fc.read().unwrap() {
        Some(AnyObject::FrameSet(fs)) => fs,
        _ => panic!("no FrameSet can be read"),
    }
}

/// The FrameSet that some cards describe, and the FitsChan it was read from.
fn readcards(cards: &[&[&str]]) -> (FrameSet, FitsChan) {
    let mut fc = fitschan(Encoding::FitsWcs);
    fc.set_warning_conditions("BadUnit").unwrap();
    put(&mut fc, cards);
    (read(&mut fc), fc)
}

/// Write a FrameSet to the end of a FitsChan's other cards.
#[track_caller]
fn write(fc: &mut FitsChan, fs: &FrameSet, what: &str) {
    fc.clear_card().unwrap();
    let n = fc.write(&AnyObject::FrameSet(fs.clone())).unwrap();
    assert_eq!(n, 1, "{what}: not written");
    fc.clear_card().unwrap();
}

/// The CUNIT cards of a header.
fn cunits(fc: &mut FitsChan) -> Vec<String> {
    fc.clear_card().unwrap();
    let mut cards = Vec::new();
    while let Some(card) = fc.find_fits("%f", true).unwrap() {
        if card.starts_with("CUNIT") {
            cards.push(card);
        }
    }
    cards
}

/// Check that two FrameSets put three pixels at the same sky positions. `lon`
/// and `lat` are the zero-based indices of the celestial axes, of `naxis`.
#[track_caller]
fn same_sky(fs: &FrameSet, want: &FrameSet, what: &str, naxis: usize, [lon, lat]: [usize; 2]) {
    for pixel in [[1.0, 1.0], [50.0, 50.0], [100.0, 20.0]] {
        let mut input = vec![1.0; naxis];
        input[lon] = pixel[0];
        input[lat] = pixel[1];
        let pts = PointSet::from_rows([input]);
        let got = fs.transform(&pts, true).unwrap();
        let want = want.transform(&pts, true).unwrap();
        for axis in [lon, lat] {
            let (got, want) = (got.point(0)[axis], want.point(0)[axis]);
            assert!(
                want != BAD_VALUE && (got - want).abs() <= 1.0e-13,
                "{what}: axis {axis} of pixel {pixel:?} is {got}, not {want}"
            );
        }
    }
}

/// Make the alternate description "A" the current Frame.
#[track_caller]
fn select_alternate(fs: &mut FrameSet) {
    let index = (2..=fs.nframe())
        .rev()
        .map(FrameRef::Index)
        .find(|&i| fs.frame(i).unwrap().ident() == "A")
        .expect("the alternate description is read");
    fs.set_current(index).unwrap();
}

/// CRVAL, CDELT and the CD matrix of a celestial axis are in the units of its
/// CUNIT keyword. Units that are not angles are ignored, with a warning.
#[test]
fn cunit_gives_the_units_of_a_celestial_axis() {
    const NCP: &[&str] = &["CTYPE1  = 'RA---NCP'", "CTYPE2  = 'DEC--NCP'"];
    const GLS: &[&str] = &["CTYPE1  = 'RA---GLS'", "CTYPE2  = 'DEC--GLS'"];
    // The reference pixel is far enough outside the image for a CDELT taken to
    // be in degrees to move it by a whole turn.
    const CAR: &[&str] = &[
        "NAXIS   = 2",
        "NAXIS1  = 100",
        "NAXIS2  = 100",
        "CRPIX1  = -1000",
        "CRPIX2  = 50",
        "CTYPE1  = 'GLON-CAR'",
        "CTYPE2  = 'GLAT-CAR'",
    ];
    const ARCMIN_CD: &[&str] = &[
        "CRVAL1  = 600",
        "CRVAL2  = 1200",
        "CD1_1   = -0.06",
        "CD2_2   = 0.06",
        "CUNIT1  = 'arcmin'",
        "CUNIT2  = 'arcmin'",
    ];
    const DEGREES: &[&str] = &["CUNIT1  = 'DEGREES'", "CUNIT2  = 'DEGREES'"];
    const EMPTY: &[&str] = &["CUNIT1  = ''", "CUNIT2  = ''"];
    const CROTA: &[&str] = &["CROTA2  = 30"];
    let degrees: &[&[&str]] = &[SIZE, TAN, DEG];

    // Each header, one in degrees for the same image, and the number of
    // warnings.
    type Row<'a> = (&'a str, &'a [&'a [&'a str]], &'a [&'a [&'a str]], usize);
    let rows: [Row; 12] = [
        ("arcsec", &[SIZE, TAN, ARCSEC], degrees, 0),
        ("arcmin CD matrix", &[SIZE, TAN, ARCMIN_CD], degrees, 0),
        ("arcsec latitude", &[SIZE, TAN, MIXED], degrees, 0),
        ("DEGREES", &[SIZE, TAN, DEG, DEGREES], degrees, 0),
        (
            "furlong",
            &[SIZE, TAN, DEG, &["CUNIT1  = 'furlong'"]],
            degrees,
            1,
        ),
        (
            "log(deg)",
            &[SIZE, TAN, DEG, &["CUNIT2  = 'log(deg)'"]],
            degrees,
            1,
        ),
        (
            "empty CUNIT",
            &[SIZE, TAN, DEG, &["CUNIT1  = ''"]],
            degrees,
            0,
        ),
        // Projections whose translation on reading uses CRVAL or CDELT.
        (
            "empty CUNIT with NCP",
            &[SIZE, NCP, DEG, EMPTY],
            &[SIZE, NCP, DEG],
            0,
        ),
        ("NCP in arcsec", &[SIZE, NCP, ARCSEC], &[SIZE, NCP, DEG], 0),
        ("GLS in arcsec", &[SIZE, GLS, ARCSEC], &[SIZE, GLS, DEG], 0),
        ("CAR in arcsec", &[CAR, ARCSEC], &[CAR, DEG], 0),
        (
            "CROTA with mixed units",
            &[SIZE, TAN, MIXED, CROTA],
            &[SIZE, TAN, DEG, CROTA],
            0,
        ),
    ];
    for (what, cards, reference, nwarn) in rows {
        let (fs, fc) = readcards(cards);
        let warnings = fc.warnings().map_or(0, |map| map.map_size());
        assert_eq!(warnings, nwarn, "warnings for {what}");
        same_sky(&fs, &readcards(reference).0, what, 2, [0, 1]);
    }
}

/// A CUNIT card with no value is an error.
#[test]
fn a_cunit_card_with_no_value_is_an_error() {
    let mut fc = fitschan(Encoding::FitsWcs);
    put(&mut fc, &[SIZE, TAN, DEG, &["CUNIT1  ="]]);
    let code = fc.read().map_err(|e| e.code()).err();
    assert_eq!(code, Some(ErrorCode::Fundef));
}

/// A FitsChan whose Warnings attribute is unset puts the warning about units
/// that are not angles in its cards.
#[test]
fn unusable_units_give_a_warning_by_default() {
    let mut fc = FitsChan::new().unwrap();
    put(&mut fc, &[SIZE, TAN, DEG, &["CUNIT1  = 'furlong'"]]);
    read(&mut fc);
    fc.clear_card().unwrap();
    let mut n = 0;
    while let Some(card) = fc.find_fits("ASTWARN", true).unwrap() {
        n += usize::from(card.contains("furlong"));
    }
    assert_eq!(n, 1);
}

/// The units of the primary and of an alternate description are separate.
#[test]
fn an_alternate_description_has_its_own_units() {
    let (mut fs, _) = readcards(&[SIZE, TAN, DEG, ALTERNATE]);
    let (want, _) = readcards(&[SIZE, TAN, DEG]);
    same_sky(&fs, &want, "primary beside alternate", 2, [0, 1]);
    select_alternate(&mut fs);
    same_sky(&fs, &want, "alternate", 2, [0, 1]);
}

/// The celestial axes need not be adjacent, nor in the usual order.
#[test]
fn celestial_axes_of_a_cube_have_units_in_any_order() {
    const CUBE: &[&str] = &[
        "NAXIS   = 3",
        "NAXIS1  = 100",
        "NAXIS2  = 10",
        "NAXIS3  = 100",
        "CRPIX1  = 50",
        "CRPIX2  = 1",
        "CRPIX3  = 50",
        "CTYPE1  = 'DEC--TAN'",
        "CTYPE2  = 'WAVE'",
        "CTYPE3  = 'RA---TAN'",
        "CRVAL2  = 5.0E-7",
        "CDELT2  = 1.0E-9",
        "CUNIT2  = 'm'",
        "RADESYS = 'ICRS'",
    ];
    let (want, _) = readcards(&[
        CUBE,
        &[
            "CRVAL1  = 20",
            "CDELT1  = 0.001",
            "CRVAL3  = 10",
            "CDELT3  = -0.001",
        ],
    ]);
    let (fs, _) = readcards(&[
        CUBE,
        &[
            "CRVAL1  = 72000",
            "CDELT1  = 3.6",
            "CRVAL3  = 36000",
            "CDELT3  = -3.6",
            "CUNIT1  = 'arcsec'",
            "CUNIT3  = 'arcsec'",
        ],
    ]);
    same_sky(&fs, &want, "latitude, wavelength, longitude", 3, [2, 0]);
}

/// A header written back to the FitsChan it was read from does not mix the new
/// values, in degrees, with the old units.
#[test]
fn a_header_is_written_back_in_degrees() {
    let (want, _) = readcards(&[SIZE, TAN, DEG]);
    for (what, cards, alternate) in [
        ("arcsec", [SIZE, TAN, ARCSEC, &[]], false),
        ("alternate", [SIZE, TAN, DEG, ALTERNATE], true),
    ] {
        let (fs, mut fc) = readcards(&cards);
        write(&mut fc, &fs, what);
        for card in cunits(&mut fc) {
            assert!(!card.contains("arcsec"), "{what}: {card}");
        }
        let mut fs = read(&mut fc);
        same_sky(&fs, &want, what, 2, [0, 1]);
        if alternate {
            select_alternate(&mut fs);
            same_sky(&fs, &want, what, 2, [0, 1]);
        }
    }
}

/// CUNIT describes the look-up table of a `-TAB` axis, and does not rescale
/// the values that index the table.
#[test]
fn cunit_does_not_rescale_the_index_of_a_tab_axis() {
    let lon = LutMap::new(&[0.10, 0.11, 0.13, 0.16, 0.20], 1.0, 1.0).unwrap();
    let lat = LutMap::new(&[0.30, 0.31, 0.33, 0.36, 0.40], 1.0, 1.0).unwrap();
    let map = CmpMap::new(Box::new(lon), Box::new(lat), Composition::Parallel).unwrap();
    let grid = BasicFrameBuilder::new(2).domain("GRID").build().unwrap();
    let mut fs = FrameSet::new(Box::new(grid));
    fs.add_frame(
        FrameRef::Base,
        Box::new(map),
        Box::new(SkyFrame::unset_system()),
    )
    .unwrap();

    let mut fc = fitschan(Encoding::FitsWcs);
    fc.set_tab_ok(1);
    put(&mut fc, &[&["NAXIS1  = 5", "NAXIS2  = 5"]]);
    write(&mut fc, &fs, "-TAB");
    let want = read(&mut fc);
    write(&mut fc, &fs, "-TAB");
    for name in ["CUNIT1", "CUNIT2"] {
        fc.set_fits_s(name, "arcsec", "", true).unwrap();
    }
    same_sky(&read(&mut fc), &want, "-TAB with CUNIT", 2, [0, 1]);

    // A CROTA rotation, which is read only in the absence of a PC or CD
    // matrix, uses the ratio of the CDELT values.
    let mut with_crota = |cunit: Option<&str>| {
        write(&mut fc, &fs, "-TAB with CROTA");
        while fc.find_fits("PC%1d_%1d", false).unwrap().is_some() {
            fc.del_fits().unwrap();
        }
        fc.set_fits_f("CROTA2", 30.0, "", true).unwrap();
        if let Some(cunit) = cunit {
            fc.set_fits_s("CUNIT2", cunit, "", true).unwrap();
        }
        read(&mut fc)
    };
    let want = with_crota(None);
    let fs = with_crota(Some("arcsec"));
    same_sky(&fs, &want, "-TAB with CROTA", 2, [0, 1]);
}

const IMAGE: &[&str] = &[
    "NAXIS   = 2",
    "NAXIS1  = 100",
    "NAXIS2  = 100",
    "CRPIX1  = 50",
    "CRPIX2  = 50",
    "CTYPE1  = 'RA---TAN'",
    "CTYPE2  = 'DEC--TAN'",
    "EQUINOX = 2000.0",
];

/// Write `fs` over the cards of `over`, and check that the header reads back
/// to the same sky positions.
#[track_caller]
fn write_over(
    encoding: Encoding,
    fs: &FrameSet,
    over: &[&[&str]],
    what: &str,
    (alternate, naxis, axes): (bool, usize, [usize; 2]),
) {
    let what = format!("{encoding:?} over {what}");
    let mut fc = fitschan(encoding);
    put(&mut fc, over);
    write(&mut fc, fs, &what);
    let mut back = read(&mut fc);
    same_sky(&back, fs, &what, naxis, axes);
    if alternate {
        select_alternate(&mut back);
        same_sky(&back, fs, &what, naxis, axes);
    }
}

/// A header written over one which has not been read does not leave the units
/// of the old header beside values in degrees.
#[test]
fn a_header_written_over_another_does_not_keep_its_units() {
    const NO_VALUE: &[&str] = &[
        "CRVAL1  = 36000",
        "CRVAL2  = 72000",
        "CDELT1  = -3.6",
        "CDELT2  = 3.6",
        "CUNIT1  =",
        "CUNIT2  =",
    ];
    let (fs, _) = readcards(&[IMAGE, DEG]);
    for encoding in [
        Encoding::FitsWcs,
        Encoding::FitsPc,
        Encoding::FitsIraf,
        Encoding::FitsAips,
        Encoding::FitsAipsPP,
    ] {
        let sky = (false, 2, [0, 1]);
        write_over(encoding, &fs, &[IMAGE, ARCSEC], "arcsec", sky);
        write_over(encoding, &fs, &[IMAGE, NO_VALUE], "blank units", sky);

        // Writing back to the FitsChan a header was read from does not bring
        // back the cards which were read.
        let mut fc = fitschan(encoding);
        put(&mut fc, &[IMAGE, ARCSEC]);
        let back = read(&mut fc);
        write(&mut fc, &back, &format!("{encoding:?} written back"));
        let cards = cunits(&mut fc);
        assert!(cards.is_empty(), "{encoding:?} brought back {cards:?}");

        // No card is added to a header which had none.
        let mut fc = fitschan(encoding);
        write(&mut fc, &fs, &format!("{encoding:?}"));
        let cards = cunits(&mut fc);
        assert!(cards.is_empty(), "{encoding:?} added {cards:?}");
    }
}

/// As the last test, for the units of an alternate description.
#[test]
fn an_alternate_written_over_another_does_not_keep_its_units() {
    // FITS-PC writes an alternate only if it shares the primary equinox, so
    // these headers use ICRS, which has none.
    const ICRS: &[&str] = &[
        "NAXIS   = 2",
        "NAXIS1  = 100",
        "NAXIS2  = 100",
        "CRPIX1  = 50",
        "CRPIX2  = 50",
        "CTYPE1  = 'RA---TAN'",
        "CTYPE2  = 'DEC--TAN'",
        "RADESYS = 'ICRS'",
        "RADESYSA= 'ICRS'",
    ];
    const IN_DEGREES: &[&str] = &[
        "CRPIX1A = 50",
        "CRPIX2A = 50",
        "CTYPE1A = 'RA---TAN'",
        "CTYPE2A = 'DEC--TAN'",
        "CRVAL1A = 10",
        "CRVAL2A = 20",
        "CDELT1A = -0.001",
        "CDELT2A = 0.001",
    ];
    // The names which FITS-PC gives to the units of an alternate.
    const PC_NAMES: &[&str] = &["C1NIT1  = 'arcsec'", "C1NIT2  = 'arcsec'"];
    let (fs, _) = readcards(&[ICRS, DEG, IN_DEGREES]);
    let sky = (true, 2, [0, 1]);
    for encoding in [Encoding::FitsWcs, Encoding::FitsPc] {
        write_over(encoding, &fs, &[ICRS, ALTERNATE], "an alternate", sky);
    }
    write_over(Encoding::FitsPc, &fs, &[ICRS, PC_NAMES], "C1NITi", sky);
}

/// As the last tests, for a FITS-CLASS header.
#[test]
fn a_class_header_written_over_another_does_not_keep_its_units() {
    const AXES: &[&str] = &[
        "NAXIS1  = 1024",
        "NAXIS2  = 100",
        "NAXIS3  = 100",
        "CTYPE1  = 'FREQ'",
        "CTYPE2  = 'RA---TAN'",
        "CTYPE3  = 'DEC--TAN'",
        "CRVAL1  = 1.420405752E9",
        "CRPIX1  = 513.0",
        "CRPIX2  = 50.0",
        "CRPIX3  = 50.0",
        "CDELT1  = 1.0E6",
        "CUNIT1  = 'Hz'",
        "RESTFRQ = 1.420405752E9",
        "SPECSYS = 'BARYCENT'",
        "RADESYS = 'FK5'",
        "EQUINOX = 2000.0",
    ];
    let (fs, _) = readcards(&[
        AXES,
        &[
            "CRVAL2  = 100.0",
            "CRVAL3  = 45.0",
            "CDELT2  = -0.01",
            "CDELT3  = 0.01",
        ],
    ]);
    let arcsec: &[&str] = &[
        "CRVAL2  = 360000",
        "CRVAL3  = 162000",
        "CDELT2  = -36",
        "CDELT3  = 36",
        "CUNIT2  = 'arcsec'",
        "CUNIT3  = 'arcsec'",
    ];
    let over = [AXES, arcsec];
    write_over(
        Encoding::FitsClass,
        &fs,
        &over,
        "arcsec",
        (false, 3, [1, 2]),
    );
}
