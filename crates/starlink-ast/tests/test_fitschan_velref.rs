// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The VELREF keyword of an AIPS header.
//!
//! It gives the standard of rest of a spectral axis, and says whether a
//! velocity follows the radio or the optical definition.
//!
//! C ancestor: `reference/starlink-ast/ast_tester/testfitschan.c`, function
//! `testvelref`, whose cases and tolerance these are.

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::frames::{FrameSet, SpecFrame, SpecSystem, StdOfRest};
use starlink_ast::mappings::Mapping;
use starlink_ast::{AnyObject, Channel, Encoding, FitsChan};

/// The FrameSet in a FitsChan, read from its start.
fn read(fc: &mut FitsChan) -> FrameSet {
    fc.clear_card().unwrap();
    match fc.read().unwrap() {
        Some(AnyObject::FrameSet(fs)) => fs,
        _ => panic!("no FrameSet can be read"),
    }
}

/// The third axis of a FrameSet, if it is a spectral axis: its system, and its
/// standard of rest if that is set.
fn spectral(fs: &FrameSet) -> Option<(SpecSystem, Option<StdOfRest>)> {
    let (frame, _) = fs.current().primary_frame(2);
    let spec: &SpecFrame = frame.as_any().downcast_ref()?;
    let rest = spec.test_std_of_rest().then(|| spec.std_of_rest());
    Some((spec.system(), rest))
}

/// The value of the third axis at one pixel.
fn value(fs: &FrameSet) -> f64 {
    let pts = PointSet::from_rows([[20.0, 30.0, 40.0]]);
    fs.transform(&pts, true).unwrap().point(0)[2]
}

/// VELREF is used with the same precedence as in WCSLIB (SPECSYS, then VELREF,
/// and then a standard of rest in CTYPE), and a header written in an AIPS
/// encoding has the VELREF value that other software needs.
#[test]
fn velref_gives_the_standard_of_rest_and_the_velocity_definition() {
    use SpecSystem::{Freq, Voptical, Vradio, Vrel, Wavelen};
    use StdOfRest::{Barycentric, Galactic, Geocentric, Lsrd, Lsrk, Source, Topocentric};

    // The CTYPE3, VELREF and SPECSYS values, the system and standard of rest
    // of the axis read, and the VELREF value in an AIPS header written from it,
    // or zero if there is no such header.
    type Case = (
        &'static str,
        Option<i32>,
        Option<&'static str>,
        Option<(SpecSystem, Option<StdOfRest>)>,
        i32,
    );
    let cases: &[Case] = &[
        ("FREQ", None, None, Some((Freq, None)), 0),
        ("FREQ", Some(0), None, Some((Freq, None)), 0),
        ("FREQ", Some(1), None, Some((Freq, Some(Lsrk))), 1),
        ("FREQ", Some(257), None, Some((Freq, Some(Lsrk))), 1),
        ("FREQ", Some(2), None, Some((Freq, Some(Barycentric))), 2),
        ("FREQ", Some(3), None, Some((Freq, Some(Topocentric))), 0),
        ("FREQ", Some(4), None, Some((Freq, Some(Lsrd))), 4),
        ("FREQ", Some(5), None, Some((Freq, Some(Geocentric))), 5),
        ("FREQ", Some(6), None, Some((Freq, Some(Source))), 0),
        ("FREQ", Some(7), None, Some((Freq, Some(Galactic))), 0),
        ("FREQ-HEL", Some(1), None, Some((Freq, Some(Lsrk))), 1),
        (
            "FREQ-HEL",
            Some(0),
            None,
            Some((Freq, Some(Barycentric))),
            2,
        ),
        (
            "FREQ",
            Some(1),
            Some("BARYCENT"),
            Some((Freq, Some(Barycentric))),
            2,
        ),
        ("FREQ", Some(1), Some(" "), Some((Freq, Some(Lsrk))), 1),
        (
            "FREQ-LSR",
            None,
            Some("BARYCENT"),
            Some((Freq, Some(Barycentric))),
            2,
        ),
        ("VELO", None, None, Some((Vrel, None)), 0),
        ("VELO", Some(256), None, Some((Vrel, None)), 0),
        ("VELO", Some(1), None, Some((Voptical, Some(Lsrk))), 1),
        ("VELO", Some(257), None, Some((Vradio, Some(Lsrk))), 257),
        (
            "VELO",
            Some(257),
            Some("LSRK"),
            Some((Vradio, Some(Lsrk))),
            257,
        ),
        (
            "VELO-HEL",
            Some(2),
            None,
            Some((Voptical, Some(Barycentric))),
            2,
        ),
        (
            "VELO-HEL",
            Some(0),
            None,
            Some((Voptical, Some(Barycentric))),
            2,
        ),
        (
            "VELO-HEL",
            Some(258),
            None,
            Some((Vradio, Some(Barycentric))),
            258,
        ),
        (
            "VELO-HEL",
            Some(256),
            None,
            Some((Vradio, Some(Barycentric))),
            258,
        ),
        ("VELO-LSR", None, None, Some((Vradio, Some(Lsrk))), 257),
        ("FELO", None, None, Some((Voptical, None)), 0),
        (
            "FELO",
            Some(2),
            None,
            Some((Voptical, Some(Barycentric))),
            2,
        ),
        ("FELO", Some(257), None, Some((Voptical, Some(Lsrk))), 1),
        (
            "FELO-HEL",
            None,
            None,
            Some((Voptical, Some(Barycentric))),
            2,
        ),
        // Values that are not defined are ignored.
        ("FREQ", Some(8), None, Some((Freq, None)), 0),
        ("FREQ", Some(-1), Some("LSRK"), Some((Freq, Some(Lsrk))), 1),
        (
            "VELO-HEL",
            Some(514),
            None,
            Some((Vradio, Some(Barycentric))),
            258,
        ),
        // Other types of axis are not affected.
        ("VRAD", Some(1), None, Some((Vradio, None)), 0),
        ("WAVE", Some(1), None, Some((Wavelen, None)), 0),
        ("STOKES", Some(1), None, None, 0),
    ];
    for &(ctype, velref, specsys, expected, written) in cases {
        let what = format!("{ctype}, VELREF {velref:?}, SPECSYS {specsys:?}");
        let (crval, cdelt) = match ctype {
            "WAVE" => (0.21, 1.0e-5),
            _ if ctype.starts_with("FREQ") => (1.42033693682e9, 2.44140625e4),
            _ => (1.5e6, 5.0e3),
        };
        let mut fc = FitsChan::new().unwrap();
        for card in ["CTYPE1  = 'RA---SIN'", "CTYPE2  = 'DEC--SIN'"] {
            fc.put_fits(card, false).unwrap();
        }
        fc.set_fits_s("CTYPE3", ctype, "", false).unwrap();
        fc.set_fits_f("CRVAL3", crval, "", false).unwrap();
        fc.set_fits_f("CDELT3", cdelt, "", false).unwrap();
        for card in [
            "CRVAL1  = 267.25",
            "CRVAL2  = 70.125",
            "CRPIX1  = 50.0",
            "CRPIX2  = 60.0",
            "CRPIX3  = 1.0",
            "CDELT1  = -8.0E-4",
            "CDELT2  = 8.0E-4",
            "CROTA2  = 0.0",
            "RESTFREQ= 1.420405752E9",
            "EPOCH   = 2000.0",
        ] {
            fc.put_fits(card, false).unwrap();
        }
        if let Some(velref) = velref {
            fc.set_fits_i("VELREF", velref, "", false).unwrap();
        }
        if let Some(specsys) = specsys {
            fc.set_fits_s("SPECSYS", specsys, "", false).unwrap();
        }
        let fs = read(&mut fc);
        assert_eq!(spectral(&fs), expected, "{what}");
        if expected.is_none() {
            continue;
        }

        // Write the axis in the encodings that use VELREF, over a header that
        // already has another value for it.
        let a = value(&fs);
        for encoding in [Encoding::FitsAips, Encoding::FitsAipsPP] {
            let what = format!("{what} in {encoding:?}");
            let mut fc = FitsChan::new().unwrap();
            fc.set_encoding(encoding);
            fc.set_fits_digits(17);
            fc.put_fits("VELREF  = 99", false).unwrap();
            fc.put_fits("NAXIS1  = 100", false).unwrap();
            if fc.write(&AnyObject::FrameSet(fs.clone())).unwrap() == 0 {
                assert_eq!(written, 0, "{what} is not written");
                continue;
            }
            assert_ne!(written, 0, "{what} is written");
            fc.clear_card().unwrap();
            assert_eq!(
                fc.get_fits_i(Some("VELREF")).unwrap(),
                Some(written),
                "{what}"
            );
            fc.clear_encoding();
            let back = read(&mut fc);
            assert_eq!(spectral(&back), expected, "{what}");
            let b = value(&back);
            assert!(
                b != BAD_VALUE && (b - a).abs() < 1.0e-9 * a.abs(),
                "{what}: {b}, not {a}"
            );
        }
    }
}

/// VELREF is removed with the other WCS cards, since it changes the meaning of
/// a VELO axis.
#[test]
fn velref_is_a_wcs_keyword() {
    let mut fc = FitsChan::new().unwrap();
    for card in [
        "CTYPE1  = 'VRAD'",
        "CRVAL1  = 1.5E6",
        "CRPIX1  = 1.0",
        "CDELT1  = 5.0E3",
        "SPECSYS = 'LSRK'",
        "VELREF  = 257",
        "OBJECT  = 'M31'",
    ] {
        fc.put_fits(card, false).unwrap();
    }
    fc.purge_wcs().unwrap();
    assert_eq!(fc.get_fits_i(Some("VELREF")).unwrap(), None);
    assert_eq!(fc.ncard().unwrap(), 1);
}
