// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The projections that each FITS encoding can describe.
//!
//! An encoding other than FITS-WCS can describe only some projections, or
//! gives a projection code another meaning. A header has to be read with the
//! meaning its own encoding gives it, and an image must not be written in an
//! encoding that would describe a different image. The projections concerned
//! are GLS, which is the AIPS projection of that name in some headers and
//! another name for SFL in others, and any with a fiducial point that is not
//! in the usual place, or a graticule rotated by LONPOLE or LATPOLE.
//!
//! C ancestor: `reference/starlink-ast/ast_tester/testfitschan.c`, of whose
//! functions `testgls`, `testglssfl`, `testshifted`, `testfiducialpoint`,
//! `testzerofiducial`, `testequator`, `testclass`, `testclassref` and
//! `testclassaxes` are the tests here, in that order. The cases, positions and
//! tolerances are C's.
//!
//! Divergences from the C test:
//! - A test makes all its checks and then reports every failure, where C stops
//!   at the first.
//! - `testgls` and `testglssfl` give some headers a different CTYPE. C puts the
//!   new CTYPE cards over the first cards of the header, and leaves the old
//!   ones where they are, so that the header has two cards for the keyword.
//!   [`set_ctype`] replaces the old card.
//! - The Mapping to the sky from one plane of a cube is not put into a
//!   FrameSet.

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::error::ErrorCode;
use starlink_ast::frames::{FrameRef, FrameSet, SkyFrame, SpecFrame, StdOfRest};
use starlink_ast::mappings::{CmpMap, Composition, Mapping, PermMap};
use starlink_ast::{AnyObject, Channel, Encoding, FitsChan, from_native_string};

/// The checks a test has made, whose failures are reported together.
#[derive(Default)]
struct Checks {
    made: usize,
    failed: Vec<String>,
}

impl Checks {
    /// Count a check of `what`, and keep the failure if there is one.
    fn add(&mut self, what: &str, result: Result<(), String>) {
        self.made += 1;
        if let Err(failure) = result {
            self.failed.push(format!("{what}: {failure}"));
        }
    }

    /// Fail the test if any of its checks failed.
    fn finish(self) {
        assert!(
            self.failed.is_empty(),
            "{} of {} checks failed\n{}",
            self.failed.len(),
            self.made,
            self.failed.join("\n")
        );
    }
}

/// `Ok` if `condition` holds, and `failure` otherwise.
fn ensure(condition: bool, failure: impl FnOnce() -> String) -> Result<(), String> {
    if condition { Ok(()) } else { Err(failure()) }
}

/// Append cards to a FitsChan that is at its end.
fn put(fc: &mut FitsChan, cards: &[&str]) {
    for card in cards {
        fc.put_fits(card, false).unwrap();
    }
}

/// Move a FitsChan to its end, and append cards.
fn append(fc: &mut FitsChan, cards: &[&str]) {
    let end = fc.ncard().unwrap() + 1;
    fc.set_card(end.try_into().unwrap()).unwrap();
    put(fc, cards);
}

/// Give a keyword that is in a header a different value.
fn set_ctype(fc: &mut FitsChan, name: &str, value: &str) {
    fc.clear_card().unwrap();
    assert!(fc.find_fits(name, false).unwrap().is_some(), "no {name}");
    fc.set_fits_s(name, value, "", true).unwrap();
}

/// The FrameSet that the cards of a FitsChan describe.
fn read(fc: &mut FitsChan) -> Result<FrameSet, String> {
    fc.clear_card().unwrap();
    match fc.read() {
        Ok(Some(AnyObject::FrameSet(fs))) => Ok(fs),
        Ok(_) => Err("no FrameSet can be read".into()),
        Err(e) => Err(format!("the read reports {:?}, {}", e.code(), e.message())),
    }
}

/// Write a FrameSet to a FitsChan. The result says if it was written.
fn write(fc: &mut FitsChan, fs: &FrameSet) -> Result<bool, String> {
    fc.write(&AnyObject::FrameSet(fs.clone()))
        .map(|n| n != 0)
        .map_err(|e| format!("the write reports {:?}, {}", e.code(), e.message()))
}

/// The dimensions of the images here.
const IMAGE: (u32, u32) = (100, 80);

/// The header written for an image in the given encoding, or `None` if the
/// encoding cannot describe it.
fn write_image(fs: &FrameSet, encoding: Encoding) -> Result<Option<FitsChan>, String> {
    let mut fc = FitsChan::new().unwrap();
    fc.set_encoding(encoding);
    put(&mut fc, &["NAXIS   = 2", "NAXIS1  = 100", "NAXIS2  = 80"]);
    Ok(write(&mut fc, fs)?.then_some(fc))
}

/// The header written for an image, as [`write_image`], and an error unless it
/// is written just when `expected` says.
fn write_if(fs: &FrameSet, encoding: Encoding, expected: bool) -> Result<Option<FitsChan>, String> {
    let written = write_image(fs, encoding)?;
    ensure(written.is_some() == expected, || {
        if expected {
            "not written".into()
        } else {
            "written as a different projection".into()
        }
    })?;
    Ok(written)
}

/// The FrameSet that a header describes, with its encoding found from its
/// contents.
fn read_any(mut fc: FitsChan) -> Result<FrameSet, String> {
    fc.clear_encoding();
    read(&mut fc)
}

/// Pixels across an image with the given dimensions.
fn pixels((nx, ny): (u32, u32)) -> Vec<[f64; 2]> {
    (1..=nx)
        .step_by(33)
        .flat_map(|x| (1..=ny).step_by(26).map(move |y| [x.into(), y.into()]))
        .collect()
}

/// The position that a Mapping gives for a pixel.
fn position(map: &dyn Mapping, pixel: &[f64]) -> Vec<f64> {
    map.transform(&PointSet::from_rows([pixel]), true)
        .unwrap()
        .point(0)
        .to_vec()
}

/// Whether two celestial positions, in radians, agree to `tol` radians.
fn agree(a: &[f64], b: &[f64], tol: f64) -> bool {
    ((0.5 * (b[0] - a[0])).sin() * a[1].cos()).abs() <= tol && (b[1] - a[1]).abs() <= tol
}

/// An error unless two Mappings give the same positions for the pixels of an
/// image with the given dimensions.
fn same_positions(want: &dyn Mapping, got: &dyn Mapping, dims: (u32, u32)) -> Result<(), String> {
    for pixel in pixels(dims) {
        let (a, b) = (position(want, &pixel), position(got, &pixel));
        ensure(
            a[0] != BAD_VALUE && b[0] != BAD_VALUE && agree(&a, &b, 1.0e-11),
            || format!("pixel {pixel:?} is at {b:?}, not {a:?}"),
        )?;
    }
    Ok(())
}

/// The remainder of `x` divided by `y`, of the least magnitude.
fn remainder(x: f64, y: f64) -> f64 {
    x - y * (x / y).round_ties_even()
}

/// An error unless a Mapping from pixels to the sky is the GLS projection as
/// AIPS defines it: the declination is offset from the reference value by `y`,
/// and the right ascension by `x/cos(dec)`.
fn gls_positions(map: &dyn Mapping, [crval1, crval2]: [f64; 2]) -> Result<(), String> {
    for [x, y] in pixels(IMAGE) {
        let dec = crval2 + 0.25 * (y - 40.0);
        let cos = dec.to_radians().cos();
        let ra = crval1 - 0.25 * (x - 50.0) / cos;

        // Skip pixels that are beyond a pole, or beyond the edge of the
        // projection.
        if dec.abs() > 90.0 || (ra - crval1).abs() > 180.0 {
            continue;
        }
        let out = position(map, &[x, y]);
        let (a, b) = (out[0].to_degrees(), out[1].to_degrees());
        let dra = if out[0] == BAD_VALUE {
            1.0
        } else {
            remainder(a - ra, 360.0)
        };
        ensure(
            out[1] != BAD_VALUE && dra.abs() * cos <= 1.0e-9 && (b - dec).abs() <= 1.0e-9,
            || format!("pixel ({x}, {y}) is at ({a}, {b}), not ({ra}, {dec})"),
        )?;
    }
    Ok(())
}

/// The header of an image with the given projection and reference position.
/// `alt` is the version of that description. If there is one, the primary
/// description is a TAN projection with a reference latitude of 20 degrees.
fn header(prj: &str, [crval1, crval2]: [f64; 2], alt: Option<char>) -> FitsChan {
    let mut fc = FitsChan::new().unwrap();
    put(&mut fc, &["NAXIS   = 2", "NAXIS1  = 100", "NAXIS2  = 80"]);
    let mut describe = |prj: &str, crval2: f64, version: &str| {
        for (name, axis) in [("CTYPE1", "RA---"), ("CTYPE2", "DEC--")] {
            let key = format!("{name}{version}");
            put(&mut fc, &[&format!("{key:<8}= '{axis}{prj}'")]);
        }
        for (name, value) in [
            ("CRPIX1", 50.0),
            ("CRPIX2", 40.0),
            ("CDELT1", -0.25),
            ("CDELT2", 0.25),
            ("CRVAL1", crval1),
            ("CRVAL2", crval2),
        ] {
            let key = format!("{name}{version}");
            put(&mut fc, &[&format!("{key:<8}= {value}")]);
        }
    };
    if let Some(alt) = alt {
        describe("TAN", 20.0, "");
        describe(prj, crval2, &alt.to_string());
    } else {
        describe(prj, crval2, "");
    }
    put(&mut fc, &["EQUINOX = 2000.0"]);
    fc
}

/// Encodings that can describe the SFL projection, of which AIPS GLS is a
/// special case. The first two call it SFL, and use GLS only for the AIPS
/// projection. The next two call it GLS. The last has only the AIPS projection.
const GLS_ENCODINGS: [Encoding; 5] = [
    Encoding::FitsWcs,
    Encoding::FitsAipsPP,
    Encoding::FitsPc,
    Encoding::FitsIraf,
    Encoding::FitsAips,
];

/// Check that a header with the AIPS GLS projection is read correctly, and
/// that the same positions are read back from each header that is written for
/// it. FITS-PC and FITS-IRAF can only describe it if the reference latitude is
/// zero, so nothing must be written otherwise. The encoding of each header is
/// found from its contents when it is read.
fn check_gls_encodings(checks: &mut Checks, what: &str, fc: &mut FitsChan, crval: [f64; 2]) {
    let what = format!("{what} at {crval:?}");
    let fs = match read(fc) {
        Ok(fs) => fs,
        Err(e) => return checks.add(&what, Err(e)),
    };
    checks.add(&what, gls_positions(&fs, crval));
    for encoding in GLS_ENCODINGS {
        let described =
            !matches!(encoding, Encoding::FitsPc | Encoding::FitsIraf) || crval[1] == 0.0;
        checks.add(
            &format!("{what} written as {encoding:?}"),
            write_if(&fs, encoding, described).and_then(|out| match out {
                Some(out) => gls_positions(&read_any(out)?, crval),
                None => Ok(()),
            }),
        );
    }
}

/// A header with the AIPS GLS projection has a graticule that is not rotated,
/// whatever its reference latitude (FITS-WCS paper II section 6.1.4). It is
/// read so, and the headers written for it describe it.
#[test]
fn the_aips_gls_projection_is_read_and_written() {
    let mut checks = Checks::default();
    for lat in [0.0, 5.0, 45.0, -33.7, 62.93279, -71.123456789] {
        for (lon, both) in [(80.0, false), (180.0, true)] {
            let crval = [lon, lat];
            check_gls_encodings(&mut checks, "GLS", &mut header("GLS", crval, None), crval);

            // CLASS uses the same projection if its header does not name one,
            // for either or both of the axes.
            let mut fc = header("GLS", crval, None);
            if both {
                set_ctype(&mut fc, "CTYPE1", "RA--    ");
            }
            set_ctype(&mut fc, "CTYPE2", "DEC-    ");
            fc.set_fits_f("RESTFREQ", 1.1e11, "", false).unwrap();
            fc.set_encoding(Encoding::FitsClass);
            check_gls_encodings(&mut checks, "CLASS with no projection", &mut fc, crval);
        }
    }

    // It must not do so if the header names another projection for one axis.
    let mut fc = header("TAN", [80.0, 45.0], None);
    set_ctype(&mut fc, "CTYPE2", "DEC-    ");
    fc.set_fits_f("RESTFREQ", 1.1e11, "", false).unwrap();
    fc.set_encoding(Encoding::FitsClass);
    fc.clear_card().unwrap();
    let code = fc.read().map_err(|e| e.code()).err();
    checks.add(
        "CLASS with different projections on two axes",
        ensure(code == Some(ErrorCode::Bdfts), || {
            format!("not refused: the error is {code:?}")
        }),
    );

    // The reference point can be at a pole.
    for lon in [80.0, 180.0] {
        for crval in [[lon, 90.0], [lon, -90.0]] {
            check_gls_encodings(&mut checks, "GLS", &mut header("GLS", crval, None), crval);
        }
    }

    // The reference latitude is that of the description that has the GLS
    // projection.
    let crval = [80.0, 45.0];
    let mut fc = header("GLS", crval, Some('A'));
    fc.set_encoding(Encoding::FitsWcs);
    checks.add(
        "alternate GLS description",
        read(&mut fc).and_then(|mut fs| {
            let alternate = (1..=fs.nframe())
                .map(FrameRef::Index)
                .find(|&i| fs.frame(i).unwrap().ident() == "A")
                .ok_or("there is no Frame for it")?;
            fs.set_current(alternate).unwrap();
            gls_positions(&fs, crval)
        }),
    );
    checks.finish();
}

/// The projection code in the CTYPE1 card of a header.
fn projection_code(fc: &mut FitsChan) -> Option<String> {
    fc.clear_card().unwrap();
    let ctype = fc.get_fits_s(Some("CTYPE1")).unwrap()?;
    ctype.get(5..8).map(String::from)
}

/// Software that describes the rotation of an image with `CDi_j` or `PCiiijjj`
/// keywords uses GLS as another name for the SFL projection, in which the
/// graticule is rotated unless the reference latitude is zero. IRAF defines it
/// so (in the file wfgls.x), as did the draft of FITS-WCS paper II which the
/// FITS-PC encoding follows. The AIPS convention has no such keywords. These
/// headers are read as SFL, and an SFL projection is written with the code
/// which each encoding uses, or is not written if FITS-AIPS cannot describe
/// it. A WcsMap can also have the type GLS, which is another name for SFL.
#[test]
fn gls_is_another_name_for_sfl_in_some_headers() {
    let rotations = [
        ["CD1_1   = -0.25", "CD2_2   = 0.25"],
        ["CD001001= -0.25", "CD002002= 0.25"],
        ["PC001001= 1.0", "PC002002= 1.0"],
        // The start of a secondary axis description, as in the FITS-PC
        // encoding.
        ["C1VAL1  = 10.0", "C1VAL2  = 20.0"],
    ];
    let mut checks = Checks::default();
    for lat in [0.0, 45.0, -33.7] {
        // Galactic coordinates need no keyword to say which equinox is used,
        // and there is then less in a header to show which encoding it has.
        for galactic in [false, true] {
            let image = |prj: &str| {
                let mut fc = header(prj, [80.0, lat], None);
                if galactic {
                    set_ctype(&mut fc, "CTYPE1", &format!("GLON-{prj}"));
                    set_ctype(&mut fc, "CTYPE2", &format!("GLAT-{prj}"));
                }
                fc
            };
            let place = format!("latitude {lat}{}", if galactic { ", Galactic" } else { "" });
            let sfl = match read(&mut image("SFL")) {
                Ok(fs) => fs,
                Err(e) => {
                    checks.add(&format!("SFL, {place}"), Err(e));
                    continue;
                }
            };

            // Read the equivalent GLS headers.
            for cards in rotations {
                let mut fc = image("GLS");
                append(&mut fc, &cards);
                checks.add(
                    &format!("GLS with {}, {place}", &cards[0][..8]),
                    read(&mut fc).and_then(|gls| same_positions(&sfl, &gls, IMAGE)),
                );
            }

            // Make a copy in which the WcsMap has the type GLS.
            let dump = sfl.to_native_string().unwrap();
            let gls = dump.replacen("Type = \"SFL\"", "Type = \"GLS\"", 1);
            assert_ne!(gls, dump, "SFL, {place}: no SFL WcsMap");
            let gls = match from_native_string(&gls) {
                Ok(AnyObject::FrameSet(fs)) => fs,
                other => panic!("SFL, {place}: no FrameSet with a GLS WcsMap: {other:?}"),
            };

            // Write the SFL projection in each encoding, and read it back.
            for (name, fs) in [("SFL", &sfl), ("GLS WcsMap", &gls)] {
                for encoding in GLS_ENCODINGS {
                    let what = format!("{name} in {encoding:?}, {place}");
                    let described = encoding != Encoding::FitsAips || lat == 0.0;
                    let written = write_if(fs, encoding, described);
                    let Ok(Some(mut out)) = written else {
                        checks.add(&what, written.map(drop));
                        continue;
                    };
                    let want = match encoding {
                        Encoding::FitsWcs | Encoding::FitsAipsPP => "SFL",
                        _ => "GLS",
                    };
                    let code = projection_code(&mut out);
                    checks.add(
                        &what,
                        ensure(code.as_deref() == Some(want), || {
                            format!("the projection code is {code:?}, not {want}")
                        }),
                    );
                    checks.add(
                        &what,
                        read_any(out).and_then(|back| same_positions(fs, &back, IMAGE)),
                    );
                }
            }
        }
    }
    checks.finish();
}

/// An image whose fiducial point, which has the celestial coordinates given by
/// CRVAL, is at given native coordinates.
struct Shifted {
    prj: &'static str,
    /// Any other parameter that is needed.
    param: Option<&'static str>,
    /// The celestial latitude of the fiducial point.
    crval2: f64,
    /// The native coordinates of the fiducial point.
    native: [f64; 2],
    /// Any other card.
    card: Option<&'static str>,
    /// The encodings that must describe it, as well as FITS-WCS.
    written: &'static [Encoding],
}

/// A [`Shifted`] image with no other parameter.
const fn shifted(
    prj: &'static str,
    crval2: f64,
    native: [f64; 2],
    card: Option<&'static str>,
    written: &'static [Encoding],
) -> Shifted {
    Shifted {
        prj,
        param: None,
        crval2,
        native,
        card,
        written,
    }
}

/// A [`Shifted`] image with a COE projection at a latitude of 35 degrees, whose
/// standard parallels have a mean of 40 degrees.
const fn shifted_coe(theta0: f64, written: &'static [Encoding]) -> Shifted {
    Shifted {
        prj: "COE",
        param: Some("PV2_1   = 40.0"),
        crval2: 35.0,
        native: [0.0, theta0],
        card: None,
        written,
    }
}

/// An error unless two FrameSets give the same positions for some pixels, or
/// neither gives one.
fn same_shifted_positions(want: &FrameSet, got: &FrameSet) -> Result<(), String> {
    for x in [20.0, 50.0, 80.0] {
        for y in [10.0, 25.0, 40.0, 55.0, 70.0] {
            let (a, b) = (position(want, &[x, y]), position(got, &[x, y]));
            let bad = a[0] == BAD_VALUE;
            ensure(
                bad == (b[0] == BAD_VALUE) && (bad || agree(&a, &b, 1.0e-10)),
                || format!("pixel ({x}, {y}) is at {b:?}, not {a:?}"),
            )?;
        }
    }
    Ok(())
}

/// The fiducial point of an image, which has the celestial coordinates given
/// by CRVAL, is at the native coordinates given by projection parameters
/// `PV1_1` and `PV1_2`, instead of at the usual position for the projection.
/// Only FITS-WCS can describe this, except that FITS-AIPS and FITS-AIPS++ have
/// a code for the AIPS GLS projection. The other encodings must not write a
/// header that describes a different image.
#[test]
fn a_shifted_fiducial_point_is_not_written_as_a_different_image() {
    use Encoding::{Dss, FitsAips, FitsAipsPP, FitsIraf, FitsPc, FitsWcs};
    const SIN: &[Encoding] = &[FitsPc, FitsAipsPP, FitsIraf, FitsAips];
    const TAN: &[Encoding] = &[FitsPc, FitsAipsPP, Dss];
    const GLS: &[Encoding] = &[FitsAipsPP, FitsAips];
    let cases = [
        // These are the usual positions, so the parameters have no effect.
        shifted("CAR", 35.0, [0.0, 0.0], None, &[FitsPc, FitsAipsPP]),
        shifted("TAN", 35.0, [0.0, 90.0], None, TAN),
        shifted("SIN", 35.0, [0.0, 90.0], None, SIN),
        shifted_coe(40.0, &[FitsPc, FitsAipsPP]),
        // So are these, since a native pole has no definite longitude. But
        // PV1_1 is included in the default value of LONPOLE, so the image is
        // rotated by 10 degrees if LONPOLE is not given. A DSS header cannot
        // describe that.
        shifted("TAN", 35.0, [10.0, 90.0], Some("LONPOLE = 180.0"), TAN),
        shifted("TAN", 35.0, [10.0, 90.0], None, &[FitsPc, FitsAipsPP]),
        shifted(
            "SIN",
            35.0,
            [10.0, 90.0],
            Some("LONPOLE = 180.0"),
            &[FitsPc, FitsAipsPP],
        ),
        shifted("SIN", 35.0, [10.0, 90.0], None, SIN),
        // Shifted fiducial points.
        shifted("CAR", 35.0, [0.0, 20.0], None, &[]),
        shifted("CAR", 35.0, [10.0, 0.0], None, &[]),
        shifted("TAN", 35.0, [0.0, 70.0], None, &[]),
        shifted("TAN", 35.0, [10.0, 70.0], None, &[]),
        shifted("SIN", 35.0, [0.0, 70.0], None, &[]),
        shifted("SIN", 35.0, [10.0, 70.0], None, &[]),
        shifted_coe(30.0, &[]),
        shifted("SFL", 35.0, [0.0, 20.0], None, &[]),
        shifted("SFL", 35.0, [10.0, 35.0], None, &[]),
        // The fiducial point is at a celestial pole, and so close to a native
        // pole that the two are taken to be the same.
        shifted("CAR", 90.0, [0.0, 89.9999999], None, &[]),
        shifted("CAR", 90.0, [0.0, 89.9999999], Some("LONPOLE = 50.0"), &[]),
        // An SFL projection that is the same as AIPS GLS. LONPOLE has no effect
        // on it unless the fiducial point is at a pole.
        shifted("SFL", 35.0, [0.0, 35.0], None, GLS),
        shifted("SFL", 35.0, [0.0, 35.0], Some("LONPOLE = 180.0"), GLS),
        shifted("SFL", 35.0, [0.0, 35.0], Some("LONPOLE = 30.0"), GLS),
        shifted("SFL", 90.0, [0.0, 90.0], Some("LONPOLE = 180.0"), GLS),
        shifted("SFL", -90.0, [0.0, -90.0], Some("LONPOLE = 180.0"), GLS),
        // SFL projections that have the fiducial point of an AIPS GLS
        // projection, but a graticule that is rotated by LONPOLE or LATPOLE.
        shifted("SFL", 35.0, [0.0, 35.0], Some("LATPOLE = -20.0"), &[]),
        shifted("SFL", 90.0, [0.0, 90.0], None, &[]),
        shifted("SFL", -90.0, [0.0, -90.0], None, &[]),
        // AIPS GLS, but in an image with shear. FITS-AIPS++ needs CDi_j
        // keywords for this, and GLS does not mean the AIPS projection in a
        // header that has them.
        shifted("SFL", 35.0, [0.0, 35.0], Some("PC1_2   = 0.1"), &[]),
        // If the usual position is at the celestial north pole, the default
        // LONPOLE is zero. The formulae for a DSS image are those for a value
        // of 180 degrees.
        shifted("TAN", 90.0, [0.0, 90.0], None, &[FitsPc, FitsAipsPP]),
        shifted("TAN", 90.0, [0.0, 90.0], Some("LONPOLE = 180.0"), TAN),
    ];

    let mut checks = Checks::default();
    for case in cases {
        let what = format!(
            "{} CRVAL2={} at native {:?} {}",
            case.prj,
            case.crval2,
            case.native,
            case.card.unwrap_or_default()
        );
        let mut fc = header(case.prj, [80.0, case.crval2], None);
        append(&mut fc, case.param.as_slice());
        append(&mut fc, case.card.as_slice());
        let [phi0, theta0] = case.native;
        append(
            &mut fc,
            &[
                "PV1_0   = 1.0",
                &format!("PV1_1   = {phi0}"),
                &format!("PV1_2   = {theta0}"),
            ],
        );
        let fs = match read(&mut fc) {
            Ok(fs) => fs,
            Err(e) => {
                checks.add(&what, Err(e));
                continue;
            }
        };
        for encoding in [FitsWcs, FitsPc, FitsAipsPP, FitsIraf, FitsAips, Dss] {
            // FITS-AIPS++ headers are read without their projection parameters.
            if case.param.is_some() && encoding == FitsAipsPP {
                continue;
            }
            let required = encoding == FitsWcs || case.written.contains(&encoding);
            checks.add(
                &format!("{what} in {encoding:?}"),
                write_image(&fs, encoding).and_then(|out| match out {
                    Some(mut out) => same_shifted_positions(&fs, &read(&mut out)?),
                    None => ensure(!required, || "not written".into()),
                }),
            );
        }
    }
    checks.finish();
}

/// Append the projection parameters `PV1_0`, `PV1_1` and `PV1_2` that are
/// given to a header, for the description with version `alt`.
fn append_pv(fc: &mut FitsChan, values: [Option<f64>; 3], alt: &str) {
    for (m, value) in values.into_iter().enumerate() {
        if let Some(value) = value {
            let key = format!("PV1_{m}{alt}");
            append(fc, &[&format!("{key:<8}= {value:?}")]);
        }
    }
}

/// The number of `ASTWARN` cards in a header that contain `text`.
fn warning_cards(fc: &mut FitsChan, text: &str) -> usize {
    fc.clear_card().unwrap();
    let mut n = 0;
    while let Some(card) = fc.find_fits("ASTWARN", true).unwrap() {
        n += usize::from(card.contains(text));
    }
    n
}

/// Projection parameters `PV1_1` and `PV1_2` give the native coordinates of the
/// point that has the celestial coordinates given by CRVAL. That point is at
/// CRPIX only if `PV1_0` is not zero. Check the position of pixel (17,61) in
/// images whose fiducial point is moved by them, and in the header written from
/// each.
#[test]
fn projection_parameters_of_the_longitude_axis_move_the_fiducial_point() {
    // The projection, CRVAL2, the parameters, LONPOLE and the position in
    // degrees. The positions are those of WCSLIB 8.10, except for a fiducial
    // point close to a native pole.
    type Case = (&'static str, f64, [Option<f64>; 3], Option<f64>, [f64; 2]);
    let cases: &[Case] = &[
        // The default LONPOLE is PV1_1.
        (
            "SFL",
            50.0,
            [Some(1.0), Some(20.0), Some(35.0)],
            None,
            [96.348738725995, 54.798634508919],
        ),
        // The default LONPOLE is PV1_1 + 180.
        (
            "SFL",
            20.0,
            [Some(1.0), Some(20.0), Some(35.0)],
            None,
            [90.359776048258, 25.536406049679],
        ),
        (
            "CAR",
            -10.0,
            [Some(1.0), Some(-30.0), Some(20.0)],
            None,
            [87.480026386975, -4.480987251662],
        ),
        (
            "ARC",
            20.0,
            [Some(1.0), Some(20.0), Some(35.0)],
            None,
            [88.854976582527, 21.461018979403],
        ),
        // PV1_1 and PV1_2 are used without PV1_0.
        (
            "SFL",
            50.0,
            [None, Some(20.0), Some(35.0)],
            None,
            [67.580554310569, 19.922463094004],
        ),
        (
            "SFL",
            20.0,
            [None, Some(20.0), Some(35.0)],
            None,
            [68.17222173288, -9.438021474197],
        ),
        (
            "TAN",
            45.0,
            [None, Some(0.0), Some(60.0)],
            None,
            [120.212816073974, 77.300156949126],
        ),
        (
            "TAN",
            45.0,
            [Some(0.0), None, Some(60.0)],
            None,
            [120.212816073974, 77.300156949126],
        ),
        (
            "SIN",
            45.0,
            [None, Some(20.0), Some(60.0)],
            None,
            [117.21584397669, 74.006459973584],
        ),
        (
            "ARC",
            20.0,
            [None, Some(20.0), Some(35.0)],
            None,
            [117.055514433508, 74.025569313846],
        ),
        (
            "CAR",
            35.0,
            [None, Some(0.0), Some(20.0)],
            None,
            [88.751283022061, 20.087199067345],
        ),
        (
            "CAR",
            35.0,
            [None, Some(10.0), None],
            None,
            [77.71716458069, 40.230004406451],
        ),
        (
            "SFL",
            35.0,
            [None, Some(0.0), Some(0.0)],
            None,
            [90.76468364952, 39.804000450865],
        ),
        // PV1_1 on its own rotates a zenithal projection.
        (
            "TAN",
            45.0,
            [None, Some(20.0), None],
            None,
            [93.749565517564, 46.279321931204],
        ),
        (
            "TAN",
            45.0,
            [Some(1.0), Some(20.0), Some(90.0)],
            None,
            [93.749565517564, 46.279321931204],
        ),
        // A latitude of zero is used if PV1_0 is set.
        (
            "ARC",
            20.0,
            [Some(1.0), Some(0.0), Some(0.0)],
            None,
            [86.102281105523, 24.748203225936],
        ),
        // LONPOLE is given.
        (
            "SFL",
            20.0,
            [Some(1.0), Some(20.0), Some(35.0)],
            Some(100.0),
            [75.790313948796, 30.359048640748],
        ),
        // Fiducial point at the native south pole.
        (
            "SFL",
            -90.0,
            [Some(1.0), Some(0.0), Some(-90.0)],
            None,
            [350.162339426458, -84.75],
        ),
        (
            "SFL",
            90.0,
            [Some(1.0), Some(0.0), Some(-90.0)],
            None,
            [349.837660573542, 84.75],
        ),
        (
            "SFL",
            -90.0,
            [Some(1.0), Some(30.0), Some(-90.0)],
            None,
            [320.162339426458, -84.75],
        ),
        (
            "SFL",
            -89.99,
            [Some(1.0), Some(0.0), Some(-90.0)],
            None,
            [170.053510192157, -84.75001883643],
        ),
        (
            "SFL",
            35.0,
            [Some(1.0), Some(0.0), Some(-90.0)],
            None,
            [86.399126288125, 34.817048069156],
        ),
        (
            "CAR",
            -90.0,
            [None, Some(0.0), Some(-90.0)],
            None,
            [268.25, 5.25],
        ),
        (
            "SFL",
            -90.0,
            [Some(1.0), Some(0.0), Some(-90.0)],
            Some(180.0),
            [170.162339426458, -84.75],
        ),
        // Fiducial point close to a native pole. These values were calculated
        // from the equations in FITS-WCS paper II with 60 digits.
        (
            "SFL",
            45.0,
            [Some(1.0), Some(20.0), Some(-89.9998)],
            None,
            [87.19122785534443, 46.56029061307436],
        ),
        (
            "SFL",
            -89.9999,
            [Some(1.0), Some(0.0), Some(-89.9998)],
            None,
            [170.1600026656826, -84.7497997216927],
        ),
        (
            "SFL",
            -90.0,
            [Some(1.0), Some(0.0), Some(-89.9998)],
            None,
            [170.161090911777, -84.74979944148606],
        ),
        (
            "SFL",
            45.0,
            [Some(1.0), Some(20.0), Some(-89.99999999)],
            None,
            [87.19106271494053, 46.56020272046301],
        ),
        (
            "ARC",
            45.0,
            [Some(1.0), Some(0.0), Some(89.9998)],
            None,
            [92.7676069355632, 49.57991066335691],
        ),
        (
            "ARC",
            45.0,
            [Some(1.0), Some(0.0), Some(89.9998)],
            Some(60.0),
            [66.78362002869363, 48.79368445067003],
        ),
        (
            "ARC",
            45.0,
            [Some(1.0), Some(20.0), Some(89.99999999)],
            Some(60.0),
            [66.78360557783701, 48.79365489568052],
        ),
        (
            "TAN",
            45.0,
            [Some(1.0), Some(20.0), Some(89.9998)],
            None,
            [93.74956728439283, 46.27932198700906],
        ),
        (
            "TAN",
            45.0,
            [Some(1.0), Some(0.0), Some(89.9998)],
            Some(100.0),
            [73.74939639966068, 53.7998376825136],
        ),
        (
            "TAN",
            89.9999,
            [Some(1.0), Some(0.0), Some(89.9998)],
            None,
            [202.4706979715659, 80.31457039513452],
        ),
        (
            "TAN",
            89.99999,
            [Some(1.0), Some(0.0), Some(89.9999)],
            None,
            [202.4711428591364, 80.31452359624755],
        ),
        (
            "CAR",
            10.0,
            [Some(1.0), Some(0.0), Some(-89.9997)],
            None,
            [80.7796026781843, 15.19462401877117],
        ),
    ];

    let mut checks = Checks::default();
    for &(prj, crval2, pv, lonpole, [lon, lat]) in cases {
        let what = format!("{prj} CRVAL2={crval2} PV1_m={pv:?} LONPOLE={lonpole:?}");
        let mut fc = header(prj, [80.0, crval2], None);
        append_pv(&mut fc, pv, "");
        if let Some(lonpole) = lonpole {
            append(&mut fc, &[&format!("LONPOLE = {lonpole:?}")]);
        }
        let check = |fs: &FrameSet| {
            let p = position(fs, &[17.0, 61.0]);
            let (dlon, lat) = (p[0] - lon.to_radians(), lat.to_radians());
            ensure(
                p[0] != BAD_VALUE
                    && ((0.5 * dlon).sin() * lat.cos()).abs() < 1.0e-12
                    && (p[1] - lat).abs() < 1.0e-12,
                || {
                    let p = [p[0].to_degrees(), p[1].to_degrees()];
                    format!("pixel (17, 61) is at {p:?} degrees")
                },
            )
        };
        let fs = match read(&mut fc) {
            Ok(fs) => fs,
            Err(e) => {
                checks.add(&what, Err(e));
                continue;
            }
        };
        checks.add(&what, check(&fs));
        checks.add(
            &format!("warnings for {what}"),
            ensure(warning_cards(&mut fc, "PV1_1") == 0, || {
                "there is a warning about PV1_1".into()
            }),
        );

        // Read the header written from it.
        let mut out = match write_if(&fs, Encoding::FitsWcs, true) {
            Ok(out) => out.expect("a header is written"),
            Err(e) => {
                checks.add(&format!("{what} written"), Err(e));
                continue;
            }
        };
        checks.add(
            &format!("{what} written"),
            read(&mut out).and_then(|fs| check(&fs)),
        );

        // Software may take the default LONPOLE to be 0 or 180 degrees, as
        // FITS-WCS paper II does, without adding PV1_1 as the FITS Standard
        // does. So there must be a value if they differ.
        let mut out = write_image(&fs, Encoding::FitsWcs).unwrap().unwrap();
        let phi0 = out.get_fits_f(Some("PV1_1")).unwrap().unwrap_or(0.0);
        let lonpole = out.get_fits_f(Some("LONPOLE")).unwrap();
        checks.add(
            &format!("LONPOLE for {what}"),
            ensure(phi0 == 0.0 || lonpole.is_some(), || {
                format!("PV1_1 is {phi0} and there is no LONPOLE")
            }),
        );
    }
    checks.finish();
}

/// A value of zero for `PV1_2` without `PV1_0` puts the fiducial point of a
/// zenithal projection 90 degrees from the image. It is found in headers in
/// which the parameters have no meaning, or hold the coefficients of a
/// polynomial, so it is ignored, with a warning.
#[test]
fn a_native_latitude_of_zero_is_ignored_for_a_zenithal_projection() {
    let zero = [
        [None, Some(0.0), Some(0.0)],
        [Some(0.0), Some(0.0), Some(0.0)],
        [None, Some(1.0), Some(0.0)],
        [None, None, Some(0.0)],
    ];
    let mut checks = Checks::default();
    for prj in ["TAN", "SIN", "ARC", "STG", "ZEA", "ZPN"] {
        for alt in [None, Some('B')] {
            let version = alt.map(String::from).unwrap_or_default();
            // The FrameSet, whose current Frame is that of the description
            // under test, the position of a pixel and the number of warnings.
            let describe = |pv: [Option<f64>; 3]| -> Result<_, String> {
                let mut fc = header(prj, [80.0, 45.0], alt);
                if prj == "ZPN" {
                    let key = format!("PV2_1{version}");
                    append(&mut fc, &[&format!("{key:<8}= 1.0")]);
                }
                append_pv(&mut fc, pv, &version);
                let mut fs = read(&mut fc)?;
                if alt.is_some() {
                    let index = (1..=fs.nframe())
                        .rev()
                        .map(FrameRef::Index)
                        .find(|&i| fs.frame(i).unwrap().ident() == version)
                        .ok_or("there is no Frame for the description")?;
                    fs.set_current(index).unwrap();
                }
                let p = position(&fs, &[17.0, 61.0]);
                Ok((fs, p, warning_cards(&mut fc, &format!("PV1_1{version}"))))
            };
            let without = describe([None; 3]);
            for pv in zero {
                let what = format!("{prj}{version} PV1_m={pv:?}");
                let result = without.clone().and_then(|(_, want, n)| {
                    ensure(n == 0, || format!("{n} warnings without the parameters"))?;
                    let (fs, p, n) = describe(pv)?;
                    ensure(want[0] != BAD_VALUE && agree(&want, &p, 1.0e-12), || {
                        format!("the pixel is at {p:?}, not {want:?}")
                    })?;
                    ensure(n == 1, || format!("{n} warnings, not 1"))?;
                    // Other software does not ignore them, so they must not be
                    // written.
                    let mut out = write_image(&fs, Encoding::FitsWcs)?.ok_or("not written")?;
                    for m in [1, 2] {
                        let key = format!("PV1_{m}{version}");
                        let value = out.get_fits_f(Some(&key)).unwrap();
                        ensure(value.is_none(), || format!("{key} is written"))?;
                    }
                    Ok(())
                });
                checks.add(&what, result);
            }
        }
    }
    checks.finish();
}

/// If the reference point of a cylindrical projection is on the celestial
/// equator, the celestial poles are at the native poles, and LONPOLE has no
/// effect. Such an image can be written in the encodings that have no LONPOLE
/// keyword, whatever its reference longitude, and the others do not include
/// it.
#[test]
fn lonpole_is_not_needed_for_a_reference_point_on_the_equator() {
    let mut checks = Checks::default();
    for lon in [0.0, 80.0, 180.0, 266.4] {
        let fs = read(&mut header("CAR", [lon, 0.0], None));
        for encoding in [
            Encoding::FitsWcs,
            Encoding::FitsPc,
            Encoding::FitsIraf,
            Encoding::FitsAips,
            Encoding::FitsAipsPP,
        ] {
            let what = format!("CAR in {encoding:?}, longitude {lon}");
            let written = fs
                .as_ref()
                .map_err(String::clone)
                .and_then(|fs| Ok((fs, write_if(fs, encoding, true)?)));
            let (fs, mut out) = match written {
                Ok((fs, Some(out))) => (fs, out),
                Ok((_, None)) => unreachable!("write_if requires a header"),
                Err(e) => {
                    checks.add(&what, Err(e));
                    continue;
                }
            };
            out.clear_card().unwrap();
            let lonpole = ["LONPOLE", "LONGPOLE"]
                .into_iter()
                .find_map(|name| out.get_fits_f(Some(name)).unwrap());
            checks.add(
                &what,
                ensure(lonpole.is_none(), || {
                    format!("unnecessary LONPOLE of {lonpole:?}")
                }),
            );
            checks.add(
                &what,
                read(&mut out).and_then(|back| same_positions(fs, &back, IMAGE)),
            );
        }
    }
    checks.finish();
}

/// The Mapping from the spatial pixel axes of a cube, which are the second and
/// third, to celestial longitude and latitude, in one channel.
fn sky_plane(fs: &FrameSet) -> Result<CmpMap, String> {
    ensure((fs.nin(), fs.nout()) == (3, 3), || "not a cube".into())?;

    // Find the celestial axes.
    let mut inperm = [0; 3];
    let mut outperm = [0; 2];
    for (axis, sky) in (1..).zip(&mut inperm) {
        let (frame, sky_axis) = fs.current().primary_frame(axis - 1);
        if frame.as_any().is::<SkyFrame>() {
            *sky = i64::try_from(sky_axis).unwrap() + 1;
            outperm[sky_axis] = i64::try_from(axis).unwrap();
        }
    }
    ensure(!outperm.contains(&0), || "no celestial axes".into())?;

    // Select these axes, and one plane of the cube.
    let series = |a, b| CmpMap::new(a, b, Composition::Series).unwrap();
    let plane = PermMap::new(&[2, 3], &[-1, 1, 2], &[512.0]).unwrap();
    let cube = fs.mapping(FrameRef::Base, FrameRef::Current).unwrap();
    let sky = PermMap::new(&inperm, &outperm, &[]).unwrap();
    Ok(series(
        Box::new(series(Box::new(plane), cube)),
        Box::new(sky),
    ))
}

/// CLASS has no projection parameters or LONPOLE, its GLS code is the AIPS GLS
/// projection, and its AIT projection can only have its reference point at the
/// origin. An image that it cannot describe must not be written, unless there
/// is a single spatial pixel. That pixel is then the reference pixel, so only
/// an AIT projection cannot be used.
#[test]
fn a_class_header_is_written_only_for_a_projection_that_class_has() {
    /// Whether a cube must be written, and whether a single pixel must be.
    type Written = [bool; 2];
    const BOTH: Written = [true, true];
    const CUBE: Written = [true, false];
    const SINGLE: Written = [false, true];
    const NEITHER: Written = [false, false];

    // The projection code, the celestial coordinates of the fiducial point, its
    // native latitude if that is not the usual one, any other card, and what
    // must be written.
    type Case = (
        &'static str,
        [f64; 2],
        Option<f64>,
        Option<&'static str>,
        Written,
    );
    let cases: [Case; 27] = [
        ("TAN", [80.0, 35.0], None, None, BOTH),
        ("SIN", [80.0, 35.0], None, None, BOTH),
        ("ARC", [80.0, 35.0], None, None, BOTH),
        ("STG", [80.0, 35.0], None, None, BOTH),
        ("AIT", [0.0, 0.0], None, None, CUBE),
        ("AIT", [80.0, 35.0], None, None, NEITHER),
        // The AIPS projection, at any reference point.
        ("GLS", [0.0, 0.0], None, None, BOTH),
        ("GLS", [80.0, 0.0], None, None, BOTH),
        ("GLS", [80.0, 45.0], None, None, BOTH),
        ("GLS", [180.0, -33.7], None, None, BOTH),
        ("GLS", [80.0, 90.0], None, None, BOTH),
        ("GLS", [80.0, -90.0], None, None, BOTH),
        ("SFL", [80.0, 0.0], None, None, BOTH),
        ("SFL", [80.0, 35.0], Some(35.0), None, BOTH),
        // An SFL projection with a graticule that is rotated.
        ("SFL", [80.0, 35.0], None, None, SINGLE),
        (
            "SFL",
            [80.0, 35.0],
            Some(35.0),
            Some("LATPOLE = -20.0"),
            SINGLE,
        ),
        // Shifted fiducial points.
        ("TAN", [80.0, 35.0], Some(70.0), None, SINGLE),
        ("SIN", [80.0, 35.0], Some(70.0), None, SINGLE),
        ("ARC", [80.0, 35.0], Some(70.0), None, SINGLE),
        ("STG", [80.0, 35.0], Some(70.0), None, SINGLE),
        ("AIT", [0.0, 0.0], Some(20.0), None, NEITHER),
        ("SFL", [0.0, 0.0], Some(20.0), None, SINGLE),
        // The default LONPOLE is 180 degrees, except at the celestial north
        // pole.
        ("TAN", [80.0, 35.0], None, Some("LONPOLE = 180.0"), BOTH),
        ("TAN", [80.0, 35.0], None, Some("LONPOLE = -180.0"), BOTH),
        ("TAN", [80.0, 35.0], None, Some("LONPOLE = 90.0"), SINGLE),
        ("TAN", [80.0, 90.0], None, None, BOTH),
        ("TAN", [80.0, 90.0], None, Some("LONPOLE = 180.0"), SINGLE),
    ];

    let mut checks = Checks::default();
    for (prj, crval, theta0, card, written) in cases {
        for (single, expected) in [false, true].into_iter().zip(written) {
            let what = format!(
                "{} {prj} {crval:?} theta0 {theta0:?} {}",
                if single { "single" } else { "cube" },
                card.unwrap_or_default()
            );
            let dims = if single { (1, 1) } else { IMAGE };
            let set_dims = |fc: &mut FitsChan| {
                for (name, dim) in [("NAXIS2", dims.0), ("NAXIS3", dims.1)] {
                    fc.set_fits_i(name, dim.try_into().unwrap(), "", false)
                        .unwrap();
                }
            };

            let mut fc = FitsChan::new().unwrap();
            put(
                &mut fc,
                &[
                    "NAXIS   = 3",
                    "NAXIS1  = 1024",
                    "CTYPE1  = 'FREQ'",
                    "CRPIX1  = 512.0",
                    "CRVAL1  = 1.102E11",
                    "CDELT1  = 39062.5",
                    "CUNIT1  = 'Hz'",
                    "SPECSYS = 'SOURCE'",
                    "RESTFRQ = 1.10201354E11",
                    "CRPIX2  = 50.0",
                    "CDELT2  = -0.25",
                    "CDELT3  = 0.25",
                    "EQUINOX = 2000.0",
                ],
            );
            set_dims(&mut fc);
            for (name, value) in [
                ("CTYPE2", format!("RA---{prj}")),
                ("CTYPE3", format!("DEC--{prj}")),
            ] {
                fc.set_fits_s(name, &value, "", false).unwrap();
            }
            // A single pixel must not be beyond the pole.
            let south = crval[1] < 0.0;
            let mut values = vec![
                ("CRVAL2", crval[0]),
                ("CRVAL3", crval[1]),
                ("CRPIX3", if single && south { -40.0 } else { 40.0 }),
            ];
            if let Some(theta0) = theta0 {
                values.extend([("PV2_0", 1.0), ("PV2_1", 0.0), ("PV2_2", theta0)]);
            }
            for (name, value) in values {
                fc.set_fits_f(name, value, "", false).unwrap();
            }
            put(&mut fc, card.as_slice());
            let (fs, sky) = match read(&mut fc).and_then(|fs| sky_plane(&fs).map(|sky| (fs, sky))) {
                Ok(both) => both,
                Err(e) => {
                    checks.add(&what, Err(e));
                    continue;
                }
            };

            // See if it is written as FITS-CLASS.
            let mut out = FitsChan::new().unwrap();
            out.set_encoding(Encoding::FitsClass);
            put(&mut out, &["NAXIS   = 3", "NAXIS1  = 1024"]);
            set_dims(&mut out);
            let written = write(&mut out, &fs);
            checks.add(
                &what,
                written.clone().and_then(|written| {
                    ensure(written == expected, || {
                        if written {
                            "written as a different projection".into()
                        } else {
                            "not written".into()
                        }
                    })
                }),
            );
            if !expected || written != Ok(true) {
                continue;
            }

            // If so, check that each pixel still has the same position. That of
            // a pixel in a GLS projection is given by a formula.
            let back = read(&mut out).and_then(|fs| sky_plane(&fs));
            if single || prj != "GLS" {
                checks.add(
                    &format!("{what}, read back"),
                    back.and_then(|back| same_positions(&sky, &back, dims)),
                );
            } else {
                checks.add(&what, gls_positions(&sky, crval));
                checks.add(
                    &format!("{what}, read back"),
                    back.and_then(|back| gls_positions(&back, crval)),
                );
            }
        }
    }
    checks.finish();
}

/// The SpecFrame on a 1-based axis of the current Frame.
fn spectral(fs: &FrameSet, axis: usize) -> Result<&SpecFrame, String> {
    let (frame, _) = fs.current().primary_frame(axis - 1);
    frame
        .as_any()
        .downcast_ref()
        .ok_or_else(|| format!("axis {axis} is not a spectral axis"))
}

/// The header of a typical spectrum, as given in the CLASS manual, with the
/// keyword VLSR that some versions of CLASS use.
const CLASS_SPECTRUM: [&str; 24] = [
    "NAXIS   = 3",
    "NAXIS1  = 921",
    "NAXIS2  = 1",
    "NAXIS3  = 1",
    "CTYPE1  = 'FREQ'",
    "CRVAL1  = 0.0",
    "CDELT1  = 39062.5",
    "CRPIX1  = 578.812988281",
    "CTYPE2  = 'RA---GLS'",
    "CRVAL2  = 315.384333333",
    "CDELT2  = 0.00835555750817",
    "CRPIX2  = 0.0",
    "CTYPE3  = 'DEC--GLS'",
    "CRVAL3  = 68.174875",
    "CDELT3  = 0.00505729609368",
    "CRPIX3  = 0.0",
    "RADESYS = 'FK5'",
    "EQUINOX = 2000.0",
    "RESTFREQ= 110201354300.0",
    "VELO-LSR= 2500.0",
    "VLSR    = 2500.0",
    "SPECSYS = 'LSRK'",
    "DELTAV  = -106.265872717",
    "DATE-OBS= '2009-09-07T18:47:46.352'",
];

/// A FITS-CLASS header gives the reference frequency as an offset from the
/// rest frequency. If a FrameSet is written into the FitsChan from which it was
/// read, the original reference channel is used again, so the offset has to be
/// allowed for. None of the CLASS velocity keywords are left if another
/// encoding is used, since the header would then be read as FITS-CLASS. The
/// source velocity cannot be found from some headers.
#[test]
fn a_class_spectrum_keeps_its_reference_channel_and_source_velocity() {
    let mut checks = Checks::default();
    for encoding in [Encoding::FitsClass, Encoding::FitsWcs] {
        let what = format!("CLASS spectrum written as {encoding:?}");
        let mut fc = FitsChan::new().unwrap();
        put(&mut fc, &CLASS_SPECTRUM);
        let fs = read(&mut fc).and_then(|fs| {
            fc.set_encoding(encoding);
            ensure(write(&mut fc, &fs)?, || "not written".into())?;
            Ok(fs)
        });
        let fs = match fs {
            Ok(fs) => fs,
            Err(e) => {
                checks.add(&what, Err(e));
                continue;
            }
        };
        fc.clear_card().unwrap();
        let crpix = fc.get_fits_f(Some("CRPIX1")).unwrap();
        checks.add(
            &what,
            ensure(crpix.is_some_and(|c| (c - 578.8).abs() <= 1.0), || {
                format!("the reference channel is {crpix:?}")
            }),
        );
        fc.clear_card().unwrap();
        fc.clear_encoding();
        let found = fc.encoding().unwrap();
        checks.add(
            &what,
            ensure(found == encoding, || {
                format!("the header is read as {found:?}")
            }),
        );
        let back = match read(&mut fc) {
            Ok(back) => back,
            Err(e) => {
                checks.add(&what, Err(e));
                continue;
            }
        };
        let (a, b) = (position(&fs, &[1.0; 3]), position(&back, &[1.0; 3]));
        checks.add(
            &what,
            ensure(
                (a[0] - b[0]).abs() <= 1.0e-12 * a[0]
                    && (a[1] - b[1]).abs() <= 1.0e-11
                    && (a[2] - b[2]).abs() <= 1.0e-11,
                || format!("{a:?} is now {b:?}"),
            ),
        );
        let velocity = |fs| Ok(spectral(fs, 1)?.source_vel_cur());
        checks.add(
            &what,
            velocity(&fs).and_then(|a| {
                let b = velocity(&back)?;
                ensure((a - b).abs() <= 1.0e-9, || {
                    format!("a source velocity of {a} km/s is now {b}")
                })
            }),
        );
    }

    // The source velocity cannot be found from these headers. The first has a
    // reference channel at a frequency close to zero, as AST V9.6.0 may write.
    let near_zero = [
        "CRPIX1  = -2820642.0",
        "CRVAL1  = -110201347656.25",
        "VELO-LSR= 299792440.06560808",
        "VLSR    = 299792440.06560808",
        "DELTAV  = -106.390605032444",
    ];
    let meaningless: [&[&str]; 3] = [
        &near_zero,
        &["RESTFREQ= 0.0", "CRVAL1  = 1.0E6"],
        &["VELO-LSR= 299792458.0"],
    ];
    for cards in meaningless {
        let what = format!("CLASS spectrum with {}", cards[0]);
        let mut fc = FitsChan::new().unwrap();
        for card in CLASS_SPECTRUM {
            let changed = cards.iter().find(|c| c[..8] == card[..8]);
            put(&mut fc, &[changed.unwrap_or(&card)]);
        }
        let fs = read(&mut fc).and_then(|fs| {
            let spec = spectral(&fs, 1)?;
            ensure(!spec.test_source_vel(), || {
                format!(
                    "a source velocity of {} km/s is found from a meaningless header",
                    spec.source_vel_cur()
                )
            })?;
            Ok(fs)
        });
        let read_ok = fs.as_ref().map(drop).map_err(String::clone);
        checks.add(&what, read_ok);

        // The source is then taken to be at rest in the standard of rest that
        // the keyword name gives. A FITS-WCS header needs to say that too.
        let Ok(fs) = fs else { continue };
        if cards != near_zero {
            continue;
        }
        let mut fc = FitsChan::new().unwrap();
        fc.set_encoding(Encoding::FitsWcs);
        let back = write(&mut fc, &fs).and_then(|written| {
            ensure(written, || "not written as FITS-WCS".into())?;
            read(&mut fc)
        });
        checks.add(
            &what,
            back.and_then(|back| {
                let spec = spectral(&back, 1)?;
                let (vel, vrf) = (spec.source_vel_cur(), spec.source_vrf());
                ensure(vel == 0.0 && vrf == StdOfRest::Lsrk, || {
                    format!(
                        "the source has a velocity of {vel} km/s in the {vrf:?} rest frame in a \
                         FITS-WCS header"
                    )
                })
            }),
        );
    }
    checks.finish();
}

/// A FITS-CLASS header may have no celestial axes, and its axes may be in any
/// order. Read some that have other axes beside the spectral axis, or none. The
/// frequency at the reference channel is the sum of CRVAL and RESTFREQ. The
/// last cannot be read, since AST does not support a CLASS cube with a velocity
/// axis.
#[test]
fn the_axes_of_a_class_header_can_be_in_any_order() {
    let headers: [&[&str]; 11] = [
        &["FREQ"],
        &["VELO"],
        &["FREQ", "STOKES"],
        &["STOKES", "FREQ"],
        &["FREQ", "RA---GLS", "DEC--GLS"],
        &["RA---GLS", "FREQ", "DEC--GLS"],
        &["RA---GLS", "DEC--GLS", "FREQ"],
        &["FREQ", "RA---GLS", "DEC--GLS", "STOKES"],
        &["STOKES", "FREQ", "RA---GLS", "DEC--GLS"],
        &["RA---GLS", "DEC--GLS", "STOKES", "FREQ"],
        &["VELO", "RA---GLS", "DEC--GLS"],
    ];
    let mut checks = Checks::default();
    for ctypes in headers {
        let what = format!("CLASS header with axes {ctypes:?}");
        let naxes = ctypes.len();
        let is_spectral = |ctype: &str| ctype == "FREQ" || ctype == "VELO";
        let spec = ctypes.iter().position(|c| is_spectral(c)).unwrap();
        let freq = ctypes[spec] == "FREQ";

        let mut fc = FitsChan::new().unwrap();
        let mut pixel = Vec::new();
        for (i, ctype) in (1..).zip(ctypes) {
            let (crpix, crval) = if is_spectral(ctype) {
                (512.5, 1.0e6)
            } else {
                (1.0, 10.0)
            };
            pixel.push(crpix);
            put(
                &mut fc,
                &[
                    &format!("CTYPE{i}  = '{ctype}'"),
                    &format!("CRPIX{i}  = {crpix:.1}"),
                    &format!("CRVAL{i}  = {crval:.1}"),
                    &format!("CDELT{i}  = 1.0"),
                ],
            );
        }
        put(
            &mut fc,
            &[
                "RESTFREQ= 110201354300.0",
                "VELO-LSR= 2500.0",
                "DELTAV  = -0.0027204",
            ],
        );
        fc.clear_card().unwrap();
        let encoding = fc.encoding().unwrap();
        let fs = if encoding == Encoding::FitsClass {
            read(&mut fc)
        } else {
            Err(format!("the encoding is {encoding:?}"))
        };
        if !freq && naxes > 1 {
            checks.add(
                &what,
                ensure(fs.is_err(), || "a cube with a velocity axis is read".into()),
            );
            continue;
        }
        let fs = fs.and_then(|fs| {
            ensure((fs.nin(), fs.nout()) == (naxes, naxes), || {
                format!("it has {} pixel and {} WCS axes", fs.nin(), fs.nout())
            })?;
            Ok(fs)
        });
        checks.add(&what, fs.as_ref().map(drop).map_err(String::clone));
        let Ok(fs) = fs else { continue };

        // The source velocity can only be found from a frequency.
        let (value, vel) = if freq {
            let value = 1.0e6 + 110201354300.0;
            let vel = 299792.458 * (1.0 - (1.0 - 2.5 / 299792.458) * 110201354300.0 / value);
            (value, vel)
        } else {
            (1.0e6, 0.0)
        };
        let got = position(&fs, &pixel)[spec];
        checks.add(
            &what,
            spectral(&fs, spec + 1).and_then(|frame| {
                let (found, set) = (frame.source_vel_cur(), frame.test_source_vel());
                ensure(
                    (got - value).abs() <= 1.0e-3 && set == freq && (found - vel).abs() <= 1.0e-3,
                    || {
                        format!(
                            "{got} with a source velocity of {found} km/s (set: {set}), not \
                             {value} with {vel}"
                        )
                    },
                )
            }),
        );
    }
    checks.finish();
}
